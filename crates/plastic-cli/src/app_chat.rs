use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT: u32 = 300;
const POLL: Duration = Duration::from_millis(50);
const PROBE: Duration = Duration::from_millis(250);
const MODEL_POLL: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, clap::ValueEnum)]
enum Agent { Claude, Codex }

#[derive(clap::Args)]
#[command(args_conflicts_with_subcommands = true)]
pub(crate) struct Args {
    #[arg(value_parser = crate::library::resolve_project)]
    project: Option<PathBuf>,
    prompt: Option<String>,
    #[command(subcommand)]
    action: Option<Action>,
    /// Stop the active turn.
    #[arg(long, conflicts_with_all = ["prompt", "agent", "model", "effort", "wait"])]
    stop: bool,
    /// Answer the question Chat is waiting on. A text that matches an option
    /// label (ignoring case) selects it; other text is the free-text answer.
    /// Repeat once per part when the question has several parts.
    #[arg(long, value_name = "TEXT", conflicts_with_all = ["prompt", "stop", "agent", "model", "effort"])]
    answer: Vec<String>,
    #[arg(long)]
    agent: Option<Agent>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    effort: Option<String>,
    /// Wait for model discovery and the final turn report. Returns early with
    /// status awaiting_answer when Chat asks a question; reply with --answer.
    #[arg(long)]
    wait: bool,
    /// Seconds to wait for model discovery and the turn.
    #[arg(long, value_name = "SECS", default_value_t = DEFAULT_TIMEOUT)]
    timeout: u32,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Read the current Chat turn and its tool progress.
    Status { #[arg(value_parser = crate::library::resolve_project)] project: PathBuf },
}

impl Args {
    pub(crate) fn run(self) -> Result<Value> {
        if let Some(Action::Status { project }) = self.action {
            ensure!(self.project.is_none() && self.prompt.is_none() && !self.stop && self.answer.is_empty(),
                "Use app chat status <project>.");
            return status(Some(project));
        }
        let project = self.project.context("Chat needs a project.")?;
        if self.stop { return stop(Some(project)); }
        if !self.answer.is_empty() { return answer(Some(project), self.answer, self.wait, self.timeout); }
        let prompt = self.prompt.context("Chat needs a prompt.")?;
        let mut command = json!({"cmd": "chat", "prompt": prompt});
        if let Some(agent) = self.agent {
            command["agent"] = json!(match agent { Agent::Claude => "claude", Agent::Codex => "codex" });
        }
        if let Some(model) = self.model { command["model"] = json!(model); }
        if let Some(effort) = self.effort { command["effort"] = json!(effort); }
        submit(Some(project), command, self.wait, self.timeout)
    }
}

pub(super) fn mcp(a: super::Input<'_>) -> Result<Value> {
    let project = a.text("project")?
        .map(|name| crate::library::resolve_arg(&crate::shellexpand_home(&name))).transpose()?;
    match a.0["cmd"].as_str() {
        Some("chat_stop") => return stop(project),
        Some("chat_status") => return status(project),
        Some("chat_answer") => {
            let answers = a.0["answers"].as_array().context("chat_answer needs answers")?.iter()
                .map(|answer| answer.as_str().map(str::to_owned).context("each answer must be text"))
                .collect::<Result<_>>()?;
            let wait = a.0.get("wait").is_none() || a.flag("wait")?;
            return answer(project, answers, wait, a.u32("timeout")?.unwrap_or(DEFAULT_TIMEOUT));
        }
        _ => {}
    }
    let mut command = json!({"cmd":"chat", "prompt": a.required("prompt")?});
    if let Some(agent) = a.choice("agent", &["claude", "codex"])? { command["agent"] = json!(agent); }
    for key in ["model", "effort"] {
        if let Some(value) = a.text(key)? { command[key] = json!(value); }
    }
    let wait = a.0.get("wait").is_none() || a.flag("wait")?;
    submit(project, command, wait, a.u32("timeout")?.unwrap_or(DEFAULT_TIMEOUT))
}

fn status(project: Option<PathBuf>) -> Result<Value> {
    let project = crate::app_windows::target(project)?;
    let state = crate::app_state(&project)?;
    ensure!(state["chat_session"].is_string(), "This editor does not support app chat.");
    Ok(chat_status(&state))
}

fn chat_status(state: &Value) -> Value {
    state.get("chat_status").or_else(|| state.get("chat_result")).cloned()
        .unwrap_or_else(|| json!({"status": "idle", "running_tools": []}))
}

fn stop(project: Option<PathBuf>) -> Result<Value> {
    let project = crate::app_windows::target(project)?;
    let app = crate::app_state(&project)?;
    let session = app["chat_session"].as_str().context("This editor does not support app chat.")?;
    let ack = crate::app_command(&project, json!({"cmd":"chat_stop", "chat_session":session}))?;
    if let Some(error) = ack["command_error"].as_str() { bail!("Editor refused chat stop: {error}"); }
    Ok(chat_status(&ack))
}

fn build_answer_command(app: &Value, session: &str, answers: Vec<String>) -> Value {
    let mut command = json!({"cmd": "chat_answer", "chat_session": session, "answers": answers});
    if app["chat_status"]["status"] == "awaiting_answer"
        && let Some(question_id) = app["chat_status"]["pending_question"]["id"]
            .as_str()
            .filter(|id| !id.trim().is_empty())
    {
        command["question_id"] = json!(question_id);
        if let Some(turn_id) = app["chat_status"]["turn_id"]
            .as_str()
            .filter(|id| !id.trim().is_empty())
        {
            command["turn_id"] = json!(turn_id);
        }
    }
    command
}

fn answer_wait_outcome(state: &Value, turn: &Value) -> Option<Value> {
    if !turn.is_null() && state["chat_result"]["turn_id"] == *turn {
        return Some(state["chat_result"].clone());
    }
    match state.get("chat_status").filter(|status| !status.is_null()) {
        Some(status) if !turn.is_null() && status["turn_id"] != *turn => {
            Some(json!({"status": "idle", "running_tools": []}))
        }
        Some(status) if status["status"] == "awaiting_answer" => Some(status.clone()),
        Some(_) => None,
        None => Some(json!({"status": "idle", "running_tools": []})),
    }
}

fn answer(project: Option<PathBuf>, answers: Vec<String>, wait: bool, timeout: u32) -> Result<Value> {
    ensure!(timeout > 0, "Chat timeout must be greater than zero.");
    let deadline = Instant::now() + Duration::from_secs(u64::from(timeout));
    let project = crate::app_windows::target(project)?;
    let app = crate::app_state(&project)?;
    let session = app["chat_session"].as_str().context("This editor does not support app chat.")?;
    let initial_turn = if app["chat_status"]["status"] == "awaiting_answer" {
        app["chat_status"]["turn_id"].clone()
    } else {
        Value::Null
    };
    let command = build_answer_command(&app, session, answers);
    let ack = crate::live_look::command_with_deadline(&project, command, Some(deadline))?;
    if let Some(error) = ack["command_error"].as_str() { bail!("Editor refused chat answer: {error}"); }
    if !wait { return Ok(chat_status(&ack)); }
    let turn = if initial_turn.is_null() { ack["chat_status"]["turn_id"].clone() } else { initial_turn };
    if let Some(outcome) = answer_wait_outcome(&ack, &turn) {
        return Ok(outcome);
    }
    loop {
        let now = Instant::now();
        ensure!(now < deadline, "Chat wait timed out after {timeout} s. The editor can continue the turn; check Chat before retrying.");
        std::thread::sleep(POLL.min(deadline - now));
        let state = crate::app_state(&project).context("The editor closed while waiting for Chat.")?;
        ensure!(state["chat_session"] == session, "The editor window changed while waiting for Chat.");
        if let Some(outcome) = answer_wait_outcome(&state, &turn) {
            return Ok(outcome);
        }
    }
}

fn submit(project: Option<PathBuf>, mut command: Value, wait: bool, timeout: u32) -> Result<Value> {
    ensure!(timeout > 0, "Chat timeout must be greater than zero.");
    let deadline = Instant::now() + Duration::from_secs(u64::from(timeout));
    let project = crate::app_windows::target(project)?;
    let state = project.join(".plastic");
    ensure!(state.symlink_metadata()?.is_dir(), "Project state must be a real directory.");
    let app = crate::app_state(&project)?;
    let session = app["chat_session"].as_str().context("This editor does not support app chat.")?;
    command["chat_session"] = json!(session);
    loop {
        let report = submit_once(&project, &state, command.clone(), session, wait, deadline, timeout)?;
        if report["code"] != "models_loading" || report["status"] != "retryable" || !wait {
            return Ok(report);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(!remaining.is_zero(), "Chat models did not load within {timeout} s. No prompt was submitted.");
        std::thread::sleep(MODEL_POLL.min(remaining));
        ensure!(Instant::now() < deadline, "Chat models did not load within {timeout} s. No prompt was submitted.");
    }
}

fn submit_once(project: &Path, state: &Path, mut command: Value, session: &str, wait: bool, deadline: Instant, timeout: u32) -> Result<Value> {
    let receipt = crate::TempDir::new_in(state)?;
    for name in ["started.json", "result.json"] {
        OpenOptions::new().write(true).create_new(true).mode(0o600).open(receipt.0.join(name))?;
    }
    let receipt_name = receipt.0.file_name().and_then(|name| name.to_str()).context("Chat receipt name is missing")?;
    command["receipt"] = json!(receipt_name);
    let ack = crate::live_look::command_with_deadline(project, command, Some(deadline))?;
    if let Some(error) = ack["command_error"].as_str() {
        // Older editors returned a refusal before publishing private receipts.
        if error == "Chat is loading models. Retry shortly." {
            return Ok(json!({"status": "retryable", "code": "models_loading", "error": error}));
        }
        bail!("Editor refused chat: {error}");
    }
    let id = ack["last_command"].as_u64().context("Editor did not acknowledge the chat turn")?.to_string();
    let turn = TurnWait { id: &id, session, wait, deadline, timeout };
    wait_for_turn(
        &turn,
        &ack,
        |name| read_receipt(&receipt.0, name, &id),
        || crate::app_state(project),
        Instant::now,
        std::thread::sleep,
    )
}

struct TurnWait<'a> {
    id: &'a str,
    session: &'a str,
    wait: bool,
    deadline: Instant,
    timeout: u32,
}

fn pending_question_for_turn(state: &Value, id: &str) -> Option<Value> {
    let status = state.get("chat_status")?;
    (status["turn_id"] == id && status["status"] == "awaiting_answer").then(|| status.clone())
}

fn wait_for_turn(
    turn: &TurnWait<'_>,
    ack: &Value,
    mut read_receipt: impl FnMut(&str) -> Result<Option<Value>>,
    mut read_state: impl FnMut() -> Result<Value>,
    mut now: impl FnMut() -> Instant,
    mut sleep: impl FnMut(Duration),
) -> Result<Value> {
    if turn.wait
        && let Some(question) = pending_question_for_turn(ack, turn.id)
    {
        return Ok(question);
    }
    let mut next_probe = (now() + PROBE).min(turn.deadline);
    loop {
        if !turn.wait
            && let Some(mut started) = read_receipt("started.json")?
        {
            if let Ok(state) = read_state()
                && state["chat_session"] == turn.session
                && state["chat_status"]["turn_id"] == turn.id
            {
                started["running_tools"] = state["chat_status"]["running_tools"].clone();
            }
            return Ok(started);
        }
        if let Some(report) = read_receipt("result.json")? {
            if turn.wait || (report["status"] == "retryable" && report["code"] == "models_loading") {
                return Ok(report);
            }
            if let Some(started) = read_receipt("started.json")? {
                return Ok(started);
            }
            bail!(
                "Chat turn {} did not start: {}",
                turn.id,
                report["error"].as_str().unwrap_or("The turn ended."),
            );
        }
        let current = now();
        if current >= next_probe {
            let state = read_state().with_context(|| {
                format!("The editor closed while waiting for Chat turn {}.", turn.id)
            })?;
            ensure!(
                state["chat_session"] == turn.session,
                "The editor window changed while waiting for Chat turn {}.",
                turn.id,
            );
            if turn.wait
                && let Some(question) = pending_question_for_turn(&state, turn.id)
            {
                return Ok(question);
            }
            next_probe = (current + PROBE).min(turn.deadline);
        }
        ensure!(
            current < turn.deadline,
            "Chat wait timed out after {} s (turn {}). The editor can continue the turn; check Chat before retrying.",
            turn.timeout,
            turn.id,
        );
        sleep(POLL.min(turn.deadline - current));
    }
}

fn read_receipt(dir: &Path, name: &str, id: &str) -> Result<Option<Value>> {
    let bytes = std::fs::read(dir.join(name))?;
    // The editor writes once to the existing file. An empty or partial
    // document is not a receipt.
    let Ok(report) = serde_json::from_slice::<Value>(&bytes) else { return Ok(None) };
    ensure!(report["turn_id"] == id, "Chat receipt does not match turn {id}.");
    Ok(Some(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn answer_wait_outcome_prefers_matching_result_over_later_turn_status() {
        let turn = json!("41");
        let finished = json!({"turn_id": "41", "status": "done", "reply": "Done"});
        let next_running = json!({"turn_id": "42", "status": "running", "running_tools": []});
        let next_question = json!({
            "turn_id": "42",
            "status": "awaiting_answer",
            "pending_question": {"id": "claude:q2", "questions": []},
        });

        assert_eq!(
            answer_wait_outcome(&json!({"chat_status": next_running, "chat_result": finished}), &turn),
            Some(finished.clone()),
        );
        assert_eq!(
            answer_wait_outcome(&json!({"chat_status": next_question, "chat_result": finished}), &turn),
            Some(finished),
        );
    }

    #[test]
    fn answer_wait_outcome_tracks_follow_up_questions_and_ignores_other_turns() {
        let turn = json!("41");
        let follow_up = json!({
            "turn_id": "41",
            "status": "awaiting_answer",
            "pending_question": {"id": "claude:q2", "questions": []},
        });
        assert_eq!(
            answer_wait_outcome(&json!({"chat_status": follow_up}), &turn),
            Some(follow_up),
        );
        assert_eq!(
            answer_wait_outcome(
                &json!({"chat_status": {"turn_id": "41", "status": "running"}}),
                &turn,
            ),
            None,
        );

        let other_question = json!({
            "turn_id": "42",
            "status": "awaiting_answer",
            "pending_question": {"id": "claude:other", "questions": []},
        });
        assert_eq!(
            answer_wait_outcome(&json!({"chat_status": other_question}), &turn),
            Some(json!({"status": "idle", "running_tools": []})),
        );
        assert_eq!(
            answer_wait_outcome(
                &json!({"chat_status": {"turn_id": null, "status": "awaiting_answer"}}),
                &turn,
            ),
            Some(json!({"status": "idle", "running_tools": []})),
        );
    }

    #[test]
    fn build_answer_command_attaches_question_and_turn_ids_when_present() {
        let waiting = json!({
            "chat_status": {
                "turn_id": "42",
                "status": "awaiting_answer",
                "pending_question": {"id": "claude:ask-1", "questions": []},
            }
        });
        assert_eq!(
            build_answer_command(&waiting, "sess", vec!["Desktop".into()]),
            json!({
                "cmd": "chat_answer",
                "chat_session": "sess",
                "answers": ["Desktop"],
                "question_id": "claude:ask-1",
                "turn_id": "42",
            }),
        );

        let manual = json!({
            "chat_status": {
                "turn_id": null,
                "status": "awaiting_answer",
                "pending_question": {"id": "codex:num:1", "questions": []},
            }
        });
        assert_eq!(
            build_answer_command(&manual, "sess", vec!["Picture".into()]),
            json!({
                "cmd": "chat_answer",
                "chat_session": "sess",
                "answers": ["Picture"],
                "question_id": "codex:num:1",
            }),
        );

        assert_eq!(
            build_answer_command(&json!({}), "sess", vec!["Desktop".into()]),
            json!({
                "cmd": "chat_answer",
                "chat_session": "sess",
                "answers": ["Desktop"],
            }),
        );

        let stale_stopping = json!({
            "chat_status": {"turn_id": "41", "status": "stopping"}
        });
        assert_eq!(
            build_answer_command(&stale_stopping, "sess", vec!["Desktop".into()]),
            json!({
                "cmd": "chat_answer",
                "chat_session": "sess",
                "answers": ["Desktop"],
            }),
        );
    }

    #[test]
    fn wait_for_turn_probes_awaiting_answer_within_one_second_timeout() -> Result<()> {
        let start = Instant::now();
        let deadline = start + Duration::from_secs(1);
        let clock = Cell::new(start + Duration::from_millis(200));
        let probes = Cell::new(0_usize);
        let question = json!({
            "status": "awaiting_answer",
            "turn_id": "42",
            "agent": "claude",
            "running_tools": [],
            "pending_question": {"id": "claude:q1", "questions": []},
        });
        let turn = TurnWait { id: "42", session: "sess", wait: true, deadline, timeout: 1 };
        let ack = json!({"last_command": 42, "chat_session": "sess"});

        let observed = wait_for_turn(
            &turn,
            &ack,
            |_| Ok(None),
            || {
                probes.set(probes.get() + 1);
                if clock.get() >= start + Duration::from_millis(400) {
                    Ok(json!({"chat_session": "sess", "chat_status": question}))
                } else {
                    Ok(json!({"chat_session": "sess", "chat_status": {"status": "running", "turn_id": "42"}}))
                }
            },
            || clock.get(),
            |delay| clock.set(clock.get() + delay),
        )?;
        assert_eq!(observed, question);
        assert_eq!(probes.get(), 1);
        assert_eq!(clock.get().duration_since(start), Duration::from_millis(450));

        let clock = Cell::new(start + Duration::from_millis(900));
        let at_deadline = wait_for_turn(
            &turn,
            &ack,
            |_| Ok(None),
            || {
                if clock.get() >= start + Duration::from_millis(980) {
                    Ok(json!({"chat_session": "sess", "chat_status": question}))
                } else {
                    Ok(json!({"chat_session": "sess", "chat_status": {"status": "running", "turn_id": "42"}}))
                }
            },
            || clock.get(),
            |delay| clock.set(clock.get() + delay),
        )?;
        assert_eq!(at_deadline, question);
        assert_eq!(clock.get().duration_since(start), Duration::from_secs(1));

        let ack_question = json!({"last_command": 42, "chat_session": "sess", "chat_status": question});
        let immediate = wait_for_turn(
            &turn,
            &ack_question,
            |_| Ok(None),
            || panic!("should not poll app_state when ack already reports awaiting_answer"),
            || start,
            |_| panic!("should not sleep when ack already reports awaiting_answer"),
        )?;
        assert_eq!(immediate, question);
        Ok(())
    }
}

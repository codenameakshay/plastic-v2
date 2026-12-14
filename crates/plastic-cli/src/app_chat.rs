use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT: u32 = 300;
const POLL: Duration = Duration::from_millis(50);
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

fn answer(project: Option<PathBuf>, answers: Vec<String>, wait: bool, timeout: u32) -> Result<Value> {
    ensure!(timeout > 0, "Chat timeout must be greater than zero.");
    let deadline = Instant::now() + Duration::from_secs(u64::from(timeout));
    let project = crate::app_windows::target(project)?;
    let app = crate::app_state(&project)?;
    let session = app["chat_session"].as_str().context("This editor does not support app chat.")?;
    let turn = app["chat_status"]["turn_id"].clone();
    let ack = crate::app_command(&project, json!({"cmd":"chat_answer", "chat_session":session, "answers":answers}))?;
    if let Some(error) = ack["command_error"].as_str() { bail!("Editor refused chat answer: {error}"); }
    if !wait { return Ok(chat_status(&ack)); }
    loop {
        let state = crate::app_state(&project).context("The editor closed while waiting for Chat.")?;
        ensure!(state["chat_session"] == session, "The editor window changed while waiting for Chat.");
        match state.get("chat_status") {
            Some(status) if status["status"] == "awaiting_answer" => return Ok(status.clone()),
            Some(_) => {}
            None if !turn.is_null() && state["chat_result"]["turn_id"] == turn => return Ok(state["chat_result"].clone()),
            None => return Ok(json!({"status": "idle", "running_tools": []})),
        }
        let now = Instant::now();
        ensure!(now < deadline, "Chat wait timed out after {timeout} s. The editor can continue the turn; check Chat before retrying.");
        std::thread::sleep(POLL.min(deadline - now));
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
    let mut next_probe = Instant::now() + Duration::from_secs(1);
    loop {
        if !wait && let Some(mut started) = read_receipt(&receipt.0, "started.json", &id)? {
            if let Ok(state) = crate::app_state(project)
                && state["chat_session"] == session && state["chat_status"]["turn_id"] == id
            {
                started["running_tools"] = state["chat_status"]["running_tools"].clone();
            }
            return Ok(started);
        }
        if let Some(report) = read_receipt(&receipt.0, "result.json", &id)? {
            if wait || (report["status"] == "retryable" && report["code"] == "models_loading") {
                return Ok(report);
            }
            if let Some(started) = read_receipt(&receipt.0, "started.json", &id)? {
                return Ok(started);
            }
            bail!("Chat turn {id} did not start: {}", report["error"].as_str().unwrap_or("The turn ended."));
        }
        let now = Instant::now();
        ensure!(now < deadline,
            "Chat wait timed out after {timeout} s (turn {id}). The editor can continue the turn; check Chat before retrying.");
        if now >= next_probe {
            let state = crate::app_state(project).with_context(|| format!("The editor closed while waiting for Chat turn {id}."))?;
            ensure!(state["chat_session"] == session, "The editor window changed while waiting for Chat turn {id}.");
            // A question blocks the turn until someone answers it with --answer.
            if wait && state["chat_status"]["turn_id"] == id && state["chat_status"]["status"] == "awaiting_answer" {
                return Ok(state["chat_status"].clone());
            }
            next_probe = now + Duration::from_secs(1);
        }
        // Another command can run during this wait. Only the private receipt
        // for this turn can satisfy it.
        std::thread::sleep(POLL.min(deadline - now));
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

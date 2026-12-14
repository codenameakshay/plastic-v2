use super::*;
use plastic_core::time::Time;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

struct Editor {
    scratch: super::super::tests::Scratch,
    project: PathBuf,
    cli: PathBuf,
    control: mpsc::Sender<Control>,
    worker: Option<JoinHandle<Result<()>>>,
}

const PROMPT: &str = "Move the title\nOne second later";

enum Control { StopTurn, Shutdown, ModelsReady(bool) }

impl Editor {
    fn new() -> Result<Self> {
        Self::with_fake(include_str!("../tests/chat/fake-agent.sh"))
    }

    fn with_fake(script: &str) -> Result<Self> {
        let scratch = super::super::tests::Scratch::new();
        let project = scratch.0.canonicalize()?.join("Headless chat fixture.plastic");
        let mut baseline = crate::tests::project();
        baseline.tracks[0].items[0].content = plastic_core::model::Content::Text {
            text: "Fixture title".into(), style: Default::default(), look: Default::default(),
        };
        baseline.save(&project)?;
        let state = project.join(".plastic");
        fs::create_dir_all(&state)?;
        for name in ["home", "library", "tmp"] { fs::create_dir(scratch.0.join(name))?; }
        fs::write(state.join("chat-proof-preset"), "")?;
        let agent = scratch.0.join("fake-claude");
        fs::write(&agent, script)?;
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o700))?;
        let bin_dir = std::env::var_os("PLASTIC_BF6_TEST_BIN_DIR").map(PathBuf::from)
            .unwrap_or_else(|| crate::repo_root().join("target/release"));
        let cli = bin_dir.join("plastic").canonicalize().context("Build plastic for the headless chat test")?;
        let supervisor = bin_dir.join("plastic-preview").canonicalize().context("Build plastic-preview for the chat supervisor")?;
        let (control, messages) = mpsc::channel();
        let worker = {
            let cli = cli.clone();
            let project = project.clone();
            thread::spawn(move || mailbox(&project, &cli, &supervisor, agent, messages))
        };
        let editor = Self { scratch, project, cli, control, worker: Some(worker) };
        editor.until(|| editor.state("chat_session").is_string());
        editor.move_to(1)?;
        Ok(editor)
    }

    fn state(&self, key: &str) -> serde_json::Value {
        fs::read(self.project.join(".plastic/app.json")).ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .map(|report| report[key].clone()).unwrap_or_default()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.project.join(".plastic").join(name)
    }

    fn move_to(&self, seconds: i64) -> Result<()> {
        let start = Time::from_millis(seconds * 1000).0;
        fs::write(self.file("chat-proof-ops.json"), json!([{"op":"move","item":"clip","start":start}]).to_string())?;
        Ok(())
    }

    fn until(&self, ready: impl Fn() -> bool) {
        self.until_within(Duration::from_secs(12), ready);
    }

    fn until_within(&self, duration: Duration, ready: impl Fn() -> bool) {
        let deadline = Instant::now() + duration;
        while !ready() {
            assert!(Instant::now() < deadline, "headless chat did not reach the expected state");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn cli(&self) -> Command {
        let mut cli = Command::new(&self.cli);
        cli.env("HOME", self.scratch.0.join("home"))
            .env("PLASTIC_LIBRARY", self.scratch.0.join("library"))
            .env("TMPDIR", self.scratch.0.join("tmp"))
            .env("PLASTIC_MCP_TIMEOUT_SECS", "15");
        cli
    }

    fn chat(&self, prompt: &str, options: &[&str]) -> Result<Output> {
        Ok(self.cli().args(["app", "chat"]).arg(&self.project).arg(prompt)
            .args(["--agent", "claude"]).args(options).output()?)
    }

    fn chat_status(&self) -> Result<serde_json::Value> {
        json_output(self.cli().args(["app", "chat", "status"]).arg(&self.project).output()?)
    }

    fn mcp(&self, args: serde_json::Value) -> Result<serde_json::Value> {
        let mut child = self.cli().arg("mcp")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let mut stdin = child.stdin.take().context("MCP stdin")?;
        writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))?;
        writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"app_command","arguments":args}}))?;
        drop(stdin);
        let output = child.wait_with_output()?;
        anyhow::ensure!(output.status.success(), "MCP failed: {}", String::from_utf8_lossy(&output.stderr));
        let stdout = std::str::from_utf8(&output.stdout)?;
        let mut lines = stdout.lines().map(serde_json::from_str::<serde_json::Value>);
        let list = lines.next().context("MCP tool list")??;
        let tool = list["result"]["tools"].as_array().context("MCP tool array")?.iter()
            .find(|tool| tool["name"] == "app_command").context("app_command tool")?;
        let properties = &tool["inputSchema"]["properties"];
        for cmd in ["chat", "chat_status", "chat_stop", "chat_answer"] {
            assert!(properties["cmd"]["enum"].as_array().unwrap().iter().any(|value| value == cmd));
        }
        assert_eq!(properties["wait"]["default"], true);
        assert_eq!(properties["answers"]["minItems"], 1);
        for key in ["prompt", "agent", "model", "effort", "answers", "timeout"] { assert!(!properties[key].is_null(), "{key}"); }
        let response = lines.next().context("MCP tool result")??;
        Ok(response["result"].clone())
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.control.send(Control::Shutdown);
        let result = self.worker.take().unwrap().join();
        if !thread::panicking() { result.unwrap().unwrap(); }
    }
}

fn mailbox(
    project: &Path, cli: &Path, supervisor: &Path, agent: PathBuf, messages: mpsc::Receiver<Control>,
) -> Result<()> {
    let (mut files, _) = app::AppFiles::open(project)?;
    // An explicit agent must reach Claude, even though Codex is selected.
    let mut chat = Conversation::new(Some(Provider::Codex));
    let providers = [(Provider::Claude, agent)];
    let catalog = models::Catalog::fallback(Provider::Claude);
    let mut models_ready = true;
    let mut loading_attempts = 0;
    loop {
        let result = match files.command() {
            Ok(Some(app::Command::Chat(input))) => chat.submit_app_chat(input, &files, Target {
                dir: project, playhead: 1.25, selection: vec!["clip".into()],
                providers: &providers,
                catalogs: PROVIDERS.map(|provider| (provider == Provider::Claude && models_ready).then_some(&catalog)),
                skills: vec![],
            }, |request| process::run_turn_for_test(request, cli.into(), supervisor.into())).map(|started| {
                if !started { loading_attempts += 1; }
            }),
            Ok(Some(app::Command::ChatStop)) => chat.stop_app_chat(),
            Ok(Some(app::Command::ChatAnswer(answer))) => chat.answer_app_chat(&answer),
            Ok(None) => Ok(()),
            Ok(Some(other)) => anyhow::bail!("Unexpected headless request: {other:?}"),
            Err(error) => Err(error),
        };
        if let Err(error) = result { files.command_error = Some(format!("{error:#}")); }
        let (_, disk) = chat.drain(project);
        if let Some(disk) = disk {
            let (project, revision) = *disk;
            files.observe_disk(project, revision);
        }
        if let Some(report) = chat.app_finished.take() {
            report.publish(&mut files);
        }
        files.chat_status = chat.app_status();
        files.publish(json!({"pid": std::process::id(), "project": project,
            "last_command": files.last_command, "command_error": files.command_error, "revision": files.revision,
            "models_ready": models_ready, "loading_attempts": loading_attempts,
            "stopped_note": chat.model.rows.iter().any(|row| matches!(row, Row::Note(note) if note == "Stopped")),
            "error_rows": chat.model.rows.iter().filter_map(|row| match row { Row::Error(error) => Some(error), _ => None }).collect::<Vec<_>>(),
            "undo_chip": chat.model.rows.iter().any(|row| matches!(row, Row::Edits { count: 1, undo: EditUndo::Available(_) })),
            "activity_labels": chat.activity.report().iter().map(activity::label).collect::<Vec<_>>(),
        }))?;
        match messages.recv_timeout(Duration::from_millis(15)) {
            Ok(Control::StopTurn) => chat.stop_turn(),
            Ok(Control::ModelsReady(ready)) => {
                files.chat_models = json!({"claude": {"model": "sonnet"}});
                models_ready = ready;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            _ => break,
        }
    }
    if let Some(active) = chat.active { active.into_job().reap(); }
    Ok(())
}

fn json_output(output: Output) -> Result<serde_json::Value> {
    anyhow::ensure!(output.status.success(), "command failed: {}", String::from_utf8_lossy(&output.stderr));
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn verify_edit(editor: &Editor, before: &str, report: &serde_json::Value, seconds: i64) -> Result<String> {
    let (project, after) = Project::load_revision(&editor.project)?;
    assert_ne!(before, after, "{report}");
    assert_eq!(report["revision_before"], before, "{report}");
    assert_eq!(report["revision_after"], after, "{report}");
    assert_eq!(report["edit_count"], 1, "{report}");
    assert_eq!(report["status"], "done", "{report}");
    assert_eq!(report["reply"], "I will move the title.\nMoved the title one second later.");
    assert_eq!(report["tool_calls"], json!([
        {"name":"plastic edit","arguments":"plastic edit . --ops .plastic/chat-proof-ops.json"}
    ]));
    assert_eq!(project.tracks[0].items[0].start, Time::from_millis(seconds * 1000));
    Ok(after)
}

fn verify_provider(editor: &Editor, prompt: &str, model: &str, effort: &str) -> Result<()> {
    let args = fs::read_to_string(editor.file("chat-proof-args"))?;
    let args: Vec<_> = args.split('\0').collect();
    assert!(args.windows(2).any(|pair| pair == ["--model", model]), "{args:?}");
    assert!(args.windows(2).any(|pair| pair == ["--effort", effort]), "{args:?}");
    assert!(!args.contains(&"--resume"), "different options must start a new provider session");
    let wire: serde_json::Value = serde_json::from_slice(&fs::read(editor.file("chat-proof-prompt"))?)?;
    assert_eq!(wire["message"]["content"][0]["text"], prompt);
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn bf11_app_chat_waits_for_models_without_sending_the_prompt_twice() -> Result<()> {
    let editor = Editor::new()?;
    editor.control.send(Control::ModelsReady(false))?;
    editor.until(|| editor.state("models_ready") == false);
    let (_, before) = Project::load_revision(&editor.project)?;
    let retry = json_output(editor.chat("Do not send", &["--timeout", "5"])?)?;
    assert_eq!(retry["status"], "retryable", "{retry}");
    assert_eq!(retry["code"], "models_loading", "{retry}");
    assert!(!editor.file("chat-proof-prompt").exists());

    let started = Instant::now();
    let timed = editor.chat("Also do not send", &["--wait", "--timeout", "1"])?;
    assert!(!timed.status.success(), "{timed:?}");
    assert!(String::from_utf8(timed.stderr)?.contains("Chat models did not load within 1 s"));
    assert!(started.elapsed() < Duration::from_secs(3), "wait exceeded its deadline");
    assert!(!editor.file("chat-proof-prompt").exists());

    let attempts = editor.state("loading_attempts").as_u64().context("model retry count")?;
    let child = editor.cli().args(["app", "chat"]).arg(&editor.project).arg(PROMPT)
        .args(["--agent", "claude", "--wait", "--timeout", "12"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    editor.until(|| editor.state("loading_attempts").as_u64().is_some_and(|count| count > attempts));
    assert!(!editor.file("chat-proof-prompt").exists());
    editor.control.send(Control::ModelsReady(true))?;
    let report = json_output(child.wait_with_output()?)?;
    verify_edit(&editor, &before, &report, 1)?;
    let wire: serde_json::Value = serde_json::from_slice(&fs::read(editor.file("chat-proof-prompt"))?)?;
    assert_eq!(wire["message"]["content"][0]["text"], PROMPT);
    let history = json_output(editor.cli().args(["history", "--json"]).arg(&editor.project).output()?)?;
    assert_eq!(history["revisions"].as_array().context("revision history")?.len(), 1, "{history}");
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn cli_and_mcp_app_chat_return_the_fake_agents_reply_tools_and_revisions() -> Result<()> {
    let editor = Editor::new()?;
    let (_, before) = Project::load_revision(&editor.project)?;
    let cli = json_output(editor.chat(PROMPT, &["--model", "fixture-model", "--effort", "high", "--wait", "--timeout", "8"])?)?;
    let after_cli = verify_edit(&editor, &before, &cli, 1)?;
    verify_provider(&editor, PROMPT, "fixture-model", "high")?;

    editor.move_to(2)?;
    let mcp_prompt = "Move the title farther";
    let result = editor.mcp(json!({"cmd":"chat","project":editor.project,"prompt":mcp_prompt,
        "agent":"claude","model":"fixture-model-2","effort":"low","timeout":8}))?;
    assert_eq!(result["isError"], false, "{result}");
    let mcp: serde_json::Value = serde_json::from_str(result["content"][0]["text"].as_str().context("MCP chat report")?)?;
    assert_ne!(cli["turn_id"], mcp["turn_id"]);
    verify_edit(&editor, &after_cli, &mcp, 2)?;
    verify_provider(&editor, mcp_prompt, "fixture-model-2", "low")?;
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn app_chat_timeout_does_not_cancel_and_busy_chat_does_not_replace_the_turn() -> Result<()> {
    let editor = Editor::new()?;
    let (_, before) = Project::load_revision(&editor.project)?;
    let gate = editor.file("chat-proof-wait");
    fs::write(&gate, "")?;
    // 3 s leaves room for the provider to start on a loaded machine; the gate still holds the turn.
    let result = editor.chat(PROMPT, &["--wait", "--timeout", "3"])?;
    let error = String::from_utf8(result.stderr)?;
    assert!(!result.status.success() && error.contains("Chat wait timed out after 3 s"), "{error}");
    assert!(editor.file("chat-proof-agent").is_file(), "provider never received the first prompt");
    assert_eq!(Project::load_revision(&editor.project)?.1, before);

    let busy = editor.mcp(json!({"cmd":"chat","project":editor.project,"prompt":"Do not replace the turn",
        "agent":"claude","wait":false,"timeout":2}))?;
    assert_eq!(busy["isError"], true, "{busy}");
    assert!(busy["content"][0]["text"].as_str().unwrap().contains("Chat is busy"), "{busy}");
    let wire: serde_json::Value = serde_json::from_slice(&fs::read(editor.file("chat-proof-prompt"))?)?;
    assert_eq!(wire["message"]["content"][0]["text"], PROMPT);
    fs::remove_file(&gate)?;
    editor.until(|| editor.state("chat_result")["status"] == "done");
    let report = editor.state("chat_result");
    assert!(error.contains(report["turn_id"].as_str().context("turn ID after timeout")?));
    let after = verify_edit(&editor, &before, &report, 1)?;

    editor.move_to(2)?;
    fs::write(&gate, "")?;
    let started = json_output(editor.chat("Move it once more", &["--timeout", "5"])?)?;
    assert_eq!(started["status"], "started");
    assert_ne!(started["turn_id"], report["turn_id"]);
    assert_eq!(Project::load_revision(&editor.project)?.1, after, "no-wait returned only after editing");
    fs::remove_file(&gate)?;
    editor.until(|| editor.state("chat_result")["turn_id"] == started["turn_id"]);
    verify_edit(&editor, &after, &editor.state("chat_result"), 2)?;
    assert!(!fs::read_dir(editor.project.join(".plastic"))?.any(|entry| {
        entry.unwrap().file_name().to_string_lossy().starts_with("plastic-cli-")
    }), "finished and timed-out clients left chat receipts behind");
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn app_chat_reports_provider_failure_and_editor_cancellation() -> Result<()> {
    let editor = Editor::new()?;
    let (_, before) = Project::load_revision(&editor.project)?;
    fs::write(editor.file("chat-proof-ops.json"), "invalid edit")?;
    let failed = json_output(editor.chat(PROMPT, &["--wait", "--timeout", "8"])?)?;
    assert_eq!(failed["status"], "error", "{failed}");
    assert!(failed["error"].as_str().is_some_and(|error| !error.is_empty()), "{failed}");
    assert_eq!(failed["reply"], "I will move the title.");
    assert_eq!(failed["revision_before"], before);
    assert_eq!(failed["revision_after"], before);

    editor.move_to(1)?;
    fs::write(editor.file("chat-proof-wait"), "")?;
    let result = editor.mcp(json!({"cmd":"chat","project":editor.project,"prompt":"Stop this turn from the editor",
        "agent":"claude","wait":false,"timeout":5}))?;
    assert_eq!(result["isError"], false, "{result}");
    let started: serde_json::Value = serde_json::from_str(result["content"][0]["text"].as_str().context("MCP chat start")?)?;
    assert_eq!(started["status"], "started");
    editor.control.send(Control::StopTurn)?;
    editor.until(|| editor.state("chat_result")["turn_id"] == started["turn_id"]);
    let cancelled = editor.state("chat_result");
    assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
    assert_eq!(cancelled["revision_before"], before);
    assert_eq!(cancelled["revision_after"], before);
    assert_eq!(cancelled["edit_count"], 0);
    assert_eq!(Project::load_revision(&editor.project)?.1, before);
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn app_chat_exit_130_and_143_show_stopped_and_real_failures_keep_the_hint() -> Result<()> {
    let editor = Editor::with_fake("#!/bin/sh\nset -eu\nIFS= read -r prompt\nexit \"$(cat .plastic/fake-exit)\"\n")?;
    for (exit, status) in [("42", "error"), ("130", "cancelled"), ("143", "cancelled")] {
        fs::write(editor.file("fake-exit"), exit)?;
        let report = json_output(editor.chat("Test interruption", &["--model", "test", "--wait"])?)?;
        assert_eq!(report["status"], status, "{report}");
        editor.until(|| editor.state("chat_result")["turn_id"] == report["turn_id"]);
        assert_eq!(editor.state("stopped_note"), exit != "42");
        if exit == "42" {
            assert!(report["error"].as_str().unwrap().contains("CLI is installed and signed in"), "{report}");
        } else {
            assert!(report["error"].is_null(), "{report}");
        }
    }
    assert_eq!(editor.state("error_rows").as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn app_chat_stop_kills_the_provider_mcp_server_and_tool_tree_but_keeps_edits() -> Result<()> {
    let original = include_str!("../tests/chat/fake-agent.sh");
    let marker = "plastic edit \"$PWD\" --ops .plastic/chat-proof-ops.json >/dev/null";
    let (prefix, _) = original.split_once(marker).context("fake editing command")?;
    let editor = Editor::with_fake(&format!("{prefix}{marker}\n{}", include_str!("chat/fake-tool-tree.sh")))?;
    let bin = editor.file("bin");
    fs::create_dir(&bin)?;
    let ffmpeg = bin.join("ffmpeg");
    fs::write(&ffmpeg, r#"#!/bin/bash
set -euo pipefail
test "$1" = -nostdin
/bin/sleep 25 &
printf '%s %s %s\n' "$PPID" "$$" "$!" > .plastic/tool-pids
wait
printf 'orphan' > .plastic/tool-survived
exit 7
"#)?;
    fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o700))?;
    fs::write(editor.project.join("sample.wav"), "fixture")?;
    let (_, before) = Project::load_revision(&editor.project)?;
    let started = json_output(editor.chat("Edit and start a long tool", &["--model", "test"])?)?;
    editor.until(|| fs::read_to_string(editor.file("tool-pids")).is_ok_and(|pids| pids.split_whitespace().count() == 3)
        && editor.state("chat_status")["running_tools"].as_array().is_some_and(|tools| {
            tools.iter().any(|tool| tool["name"] == "plastic · transcribe_media")
        }));
    let status = editor.chat_status()?;
    let running = status["running_tools"].as_array().context("running tools")?;
    assert!(running.iter().any(|tool| tool["name"] == "plastic · transcribe_media"), "{status}");

    let mut pids = Vec::new();
    for file in ["chat-proof-agent", "mcp-pid", "tool-pids"] {
        for pid in fs::read_to_string(editor.file(file))?.split_whitespace() {
            pids.push(pid.parse::<u32>()?.to_string());
        }
    }
    let live = |pid: &str| {
        let output = Command::new("/bin/ps").args(["-o", "stat=", "-p", pid]).output().unwrap();
        output.status.success() && !String::from_utf8_lossy(&output.stdout).trim().starts_with('Z')
    };
    assert_eq!(pids.len(), 5);
    assert!(pids.iter().all(|pid| live(pid)), "{pids:?}");
    let stop = json_output(editor.cli().args(["app", "chat", "--stop"]).arg(&editor.project).output()?)?;
    assert_eq!(stop["turn_id"], started["turn_id"]);
    editor.until_within(Duration::from_secs(4), || pids.iter().all(|pid| !live(pid)));
    editor.until(|| editor.state("chat_result")["turn_id"] == started["turn_id"]);
    let stopped = editor.chat_status()?;
    assert_eq!(stopped["status"], "cancelled", "{stopped}");
    assert_eq!(stopped["revision_before"], before);
    assert_ne!(stopped["revision_after"], before);
    assert_eq!(stopped["edit_count"], 1);
    assert_eq!(editor.state("undo_chip"), true);
    assert_eq!(editor.state("stopped_note"), true);
    assert!(!editor.file("tool-survived").exists());
    assert_eq!(Project::load(&editor.project)?.tracks[0].items[0].start, Time::from_millis(1000));
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn app_chat_status_shows_elapsed_and_progress_until_tool_finishes() -> Result<()> {
    let editor = Editor::with_fake(include_str!("chat/fake-tool-progress.sh"))?;
    fs::write(editor.file("finish-tool"), "")?;
    let started = json_output(editor.chat("Run verify", &["--model", "test"])?)?;
    assert!(started["running_tools"].is_array(), "{started}");
    editor.until(|| editor.state("chat_status")["running_tools"][0]["elapsed_seconds"].as_u64().is_some_and(|s| s >= 1));
    let status = editor.chat_status()?;
    assert_eq!(status["turn_id"], started["turn_id"]);
    let tool = &status["running_tools"][0];
    assert_eq!(tool["name"], "plastic · verify", "{status}");
    assert_eq!(tool["progress"]["progress"], 2.0);
    assert_eq!(tool["progress"]["total"], 7.0);
    assert_eq!(tool["progress"]["message"], "Checking audio joins");
    let labels = editor.state("activity_labels");
    let elapsed = labels[0].as_str().unwrap().split(" · ").nth(2).context("elapsed label")?;
    assert_ne!(elapsed, "0:00", "{labels}");
    assert!(labels[0].as_str().unwrap().contains("Checking audio joins"), "{labels}");
    let mcp = editor.mcp(json!({"cmd":"chat_status", "project":editor.project}))?;
    assert_eq!(mcp["isError"], false, "{mcp}");
    let mcp: serde_json::Value = serde_json::from_str(mcp["content"][0]["text"].as_str().context("MCP chat status")?)?;
    assert_eq!(mcp["running_tools"][0]["progress"], tool["progress"]);

    fs::remove_file(editor.file("finish-tool"))?;
    editor.until(|| editor.state("chat_status")["running_tools"] == json!([]));
    assert_eq!(editor.chat_status()?["status"], "running");
    let stop = editor.mcp(json!({"cmd":"chat_stop", "project":editor.project}))?;
    assert_eq!(stop["isError"], false, "{stop}");
    editor.until(|| editor.state("chat_result")["status"] == "cancelled");
    assert_eq!(editor.state("stopped_note"), true);
    Ok(())
}

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn verify_streams_progress_on_mcp_and_to_the_editor() -> Result<()> {
    use std::net::{Ipv4Addr, UdpSocket};

    let editor = Editor::new()?;
    let activity = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    activity.set_nonblocking(true)?;
    let mut child = editor.cli().arg("mcp")
        .env("PLASTIC_CHAT_ACTIVITY_PORT", activity.local_addr()?.port().to_string())
        .env(plastic_core::history::WRITER_ENV, "chat:test-verify-progress")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut input = child.stdin.take().context("MCP stdin")?;
    let mut request = json!({"jsonrpc":"2.0","id":17,"method":"tools/call",
        "params":{"name":"verify","arguments":{"project":editor.project}}});
    writeln!(input, "{request}")?;
    request["id"] = json!(18);
    request["params"]["_meta"] = json!({"progressToken":"verify-fixture"});
    writeln!(input, "{request}")?;
    drop(input);
    let output = child.wait_with_output()?;
    anyhow::ensure!(output.status.success(), "MCP failed: {}", String::from_utf8_lossy(&output.stderr));
    let replies = std::str::from_utf8(&output.stdout)?.lines()
        .map(serde_json::from_str::<serde_json::Value>).collect::<std::result::Result<Vec<_>, _>>()?;
    assert_eq!(replies.len(), 6, "{replies:?}");
    assert_eq!(replies[0]["id"], 17, "no unsolicited progress on stdio");
    assert_eq!(replies[0]["result"]["isError"], false);
    assert_eq!(replies[5]["id"], 18);
    assert_eq!(replies[5]["result"]["isError"], false);
    let mut bytes = [0; 4096];
    let mut events = vec![];
    while let Ok(size) = activity.recv(&mut bytes) {
        events.push(serde_json::from_slice::<serde_json::Value>(&bytes[..size])?);
    }
    assert_eq!(events.len(), 12, "{events:?}");
    assert_eq!(events[0]["event"], "start");
    assert_eq!(events[5]["event"], "end");
    for (step, message) in ["Checking project structure", "Checking audio joins",
        "Checking graphics", "Verification complete"].into_iter().enumerate()
    {
        assert_eq!(replies[step + 1]["method"], "notifications/progress");
        assert_eq!(replies[step + 1]["params"],
            json!({"progress":step,"total":3,"message":message,"progressToken":"verify-fixture"}));
        assert_eq!(events[step + 1]["id"], events[0]["id"]);
        assert_eq!(events[step + 1]["writer"], "chat:test-verify-progress");
        assert_eq!(events[step + 1]["params"]["message"], message);
    }
    Ok(())
}

const ASKING_FAKE: &str = r#"#!/bin/sh
set -eu
IFS= read -r prompt
printf '%s\n' '{"type":"system","subtype":"init","session_id":"fake-session"}' \
    '{"type":"control_request","request_id":"ask-export","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"header":"Export","question":"Where is the round 2 export file?","multiSelect":false,"options":[{"label":"Desktop","description":"The usual export folder"},{"label":"Downloads","description":"Where the browser saved it"}]}]}}}'
IFS= read -r answer
printf '%s\n' "$answer" > .plastic/chat-proof-answer
printf '%s\n' '{"type":"stream_event","event":{"type":"message_start"}}' \
    '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Found the export."}}}' \
    '{"type":"result","subtype":"success","is_error":false,"result":"Found the export."}'
"#;

#[test]
#[ignore = "build plastic and plastic-preview; no window is opened"]
fn app_chat_reports_a_pending_question_and_answer_resumes_the_turn() -> Result<()> {
    let editor = Editor::with_fake(ASKING_FAKE)?;
    let answer = |args: &[&str]| editor.cli().args(["app", "chat"]).arg(&editor.project).args(args).output();
    let idle = answer(&["--answer", "Desktop"])?;
    assert!(!idle.status.success(), "{idle:?}");
    assert!(String::from_utf8(idle.stderr)?.contains("Chat is not waiting for an answer."));

    // --wait returns on the question instead of blocking until the timeout.
    let started = Instant::now();
    let waited = json_output(editor.chat("Find the export", &["--model", "test", "--wait", "--timeout", "30"])?)?;
    assert!(started.elapsed() < Duration::from_secs(15), "wait blocked on the question");
    assert_eq!(waited["status"], "awaiting_answer", "{waited}");
    assert_eq!(waited["pending_question"], json!({"id": "claude:ask-export", "questions": [{
        "header": "Export", "question": "Where is the round 2 export file?", "multiSelect": false, "isOther": true,
        "options": [{"label": "Desktop", "description": "The usual export folder"},
            {"label": "Downloads", "description": "Where the browser saved it"}],
    }]}));
    let status = editor.chat_status()?;
    assert_eq!(status["status"], "awaiting_answer");
    assert_eq!(status["turn_id"], waited["turn_id"]);
    assert_eq!(status["pending_question"], waited["pending_question"]);

    let done = json_output(answer(&["--answer", "downloads", "--wait", "--timeout", "10"])?)?;
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["turn_id"], waited["turn_id"]);
    assert_eq!(done["reply"], "Found the export.");
    let wire: serde_json::Value = serde_json::from_slice(&fs::read(editor.file("chat-proof-answer"))?)?;
    assert_eq!(wire["response"]["response"]["updatedInput"]["answers"],
        json!({"Where is the round 2 export file?": "Downloads"}));

    // Free text goes through MCP as the Other answer.
    let started = json_output(editor.chat("Find it again", &["--model", "test"])?)?;
    editor.until(|| editor.state("chat_status")["status"] == "awaiting_answer");
    let result = editor.mcp(json!({"cmd": "chat_answer", "project": editor.project,
        "answers": ["On the shared drive"], "timeout": 10}))?;
    assert_eq!(result["isError"], false, "{result}");
    let report: serde_json::Value = serde_json::from_str(result["content"][0]["text"].as_str().context("MCP answer")?)?;
    assert_eq!(report["status"], "done", "{report}");
    assert_eq!(report["turn_id"], started["turn_id"]);
    let wire: serde_json::Value = serde_json::from_slice(&fs::read(editor.file("chat-proof-answer"))?)?;
    assert_eq!(wire["response"]["response"]["updatedInput"]["answers"],
        json!({"Where is the round 2 export file?": "On the shared drive"}));
    Ok(())
}

#[test]
fn app_chat_answer_rejects_stale_question_and_turn_ids() -> Result<()> {
    let scratch = super::super::tests::Scratch::new();
    let project = scratch.0.join("stale-answer.plastic");
    let mut baseline = crate::tests::project();
    baseline.tracks[0].items[0].content = plastic_core::model::Content::Text {
        text: "Fixture title".into(), style: Default::default(), look: Default::default(),
    };
    baseline.save(&project)?;
    let (mut files, _) = app::AppFiles::open(&project)?;
    let turn = |files: &mut app::AppFiles, id: u64| -> Result<app_chat::Turn> {
        files.last_command = Some(id);
        app_chat::Turn::new(files, &project, None)
    };
    let decode = |id: f2_questions::RequestId, question: &str| -> Arc<f2_questions::Question> {
        let input = json!({"questions": [{"id": "choice", "question": question,
            "options": [{"label": "Desktop"}, {"label": "Downloads"}]}]});
        let f2_questions::Incoming::Ask(question) = f2_questions::Question::decode(id, &input) else {
            panic!("question did not decode");
        };
        Arc::new(question)
    };

    let q1 = decode(f2_questions::RequestId::Claude("q1".into()), "First?");
    let q2 = decode(f2_questions::RequestId::Claude("q2".into()), "Second?");
    let mut chat = Conversation::new(Some(Provider::Claude));
    chat.app_turn = Some(turn(&mut files, 42)?);
    chat.questions = vec![PendingQuestion::new(q1.clone()), PendingQuestion::new(q2.clone())];

    let wrong_head = app::ChatAnswer {
        answers: vec!["Desktop".into()],
        question_id: Some(q2.id.token()),
        turn_id: Some("42".into()),
    };
    assert_eq!(
        chat.answer_app_chat(&wrong_head).unwrap_err().to_string(),
        "That question is no longer waiting for an answer.",
    );
    assert_eq!(chat.questions.len(), 2);

    chat.questions.remove(0);
    let stale_q1 = app::ChatAnswer {
        answers: vec!["Desktop".into()],
        question_id: Some(q1.id.token()),
        turn_id: Some("42".into()),
    };
    assert_eq!(
        chat.answer_app_chat(&stale_q1).unwrap_err().to_string(),
        "That question is no longer waiting for an answer.",
    );
    assert_eq!(chat.questions.len(), 1);
    assert_eq!(chat.questions[0].request.id, q2.id);

    let reused = decode(f2_questions::RequestId::CodexNumber(1), "New turn?");
    chat.app_turn = Some(turn(&mut files, 43)?);
    chat.questions = vec![PendingQuestion::new(reused.clone())];
    let stale_turn = app::ChatAnswer {
        answers: vec!["Desktop".into()],
        question_id: Some(reused.id.token()),
        turn_id: Some("42".into()),
    };
    assert_eq!(
        chat.answer_app_chat(&stale_turn).unwrap_err().to_string(),
        "That question is no longer waiting for an answer.",
    );
    assert_eq!(chat.questions.len(), 1);

    let current = app::ChatAnswer {
        answers: vec!["Desktop".into()],
        question_id: Some(reused.id.token()),
        turn_id: Some("43".into()),
    };
    assert_eq!(
        chat.answer_app_chat(&current).unwrap_err().to_string(),
        "This turn has ended.",
    );

    chat.app_turn = None;
    assert_eq!(
        chat.answer_app_chat(&stale_turn).unwrap_err().to_string(),
        "That question is no longer waiting for an answer.",
    );
    let manual_turn = app::ChatAnswer {
        answers: vec!["Desktop".into()],
        question_id: Some(reused.id.token()),
        turn_id: None,
    };
    assert_eq!(
        chat.answer_app_chat(&manual_turn).unwrap_err().to_string(),
        "This turn has ended.",
    );
    Ok(())
}

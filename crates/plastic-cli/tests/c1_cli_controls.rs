#![cfg(target_os = "macos")]

#[allow(dead_code)]
mod n1_support;
#[path = "support/c1_cli_preview.rs"]
mod preview;
#[path = "../../../parity/contracts/support.rs"]
mod support;

use preview::{executable, stub_cli, stub_preview};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use support::{Fixture, parse_json, passed, run};

fn record_swift(f: &Fixture) {
    executable(
        f,
        "bin/swift",
        r#"#!/bin/bash
set -euo pipefail
case "$2" in
  list) [ "$#" = 2 ]; /bin/cat "$HOME/windows.json" ;;
  focus) [ "$#" = 4 ]; shift; printf '%s\n' "$@" >> "$HOME/focus-requests" ;;
  *) exit 2 ;;
esac
"#,
    );
}

fn state(project: &Path, data: Value) {
    let ipc = project.join(".plastic");
    fs::create_dir_all(&ipc).unwrap();
    let tmp = ipc.join("next-state");
    fs::write(&tmp, data.to_string()).unwrap();
    fs::rename(tmp, ipc.join("app.json")).unwrap();
}

fn next_request(project: &Path, cmd: &str, at: Option<f64>) -> Value {
    next_request_with_rate(project, cmd, at, None)
}

fn next_request_with_rate(project: &Path, cmd: &str, at: Option<f64>, rate: Option<f64>) -> Value {
    let path = project.join(".plastic/command.json");
    let deadline = Instant::now() + Duration::from_secs(6);
    let bytes = loop {
        match fs::read(&path) {
            Ok(bytes) => break bytes,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("no {cmd} request for {}: {error}", project.display()),
        }
    };
    fs::remove_file(path).unwrap();
    let request: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(request["cmd"], cmd);
    assert_eq!(request["pid"], std::process::id());
    assert_eq!(request["at"], json!(at));
    if let Some(rate) = rate {
        assert_eq!(request["rate"], json!(rate));
    } else {
        assert!(request.get("rate").is_none(), "unexpected rate in {request}");
    }
    assert!(request["id"].as_u64().is_some());
    request["id"].clone()
}

#[test]
fn cli_open_starts_the_editor_outside_the_callers_process_group() {
    // An agent harness kills the process group of a finished shell command; the editor must not be in it.
    let f = Fixture::new();
    stub_preview(&f);
    executable(&f, "bin/plastic-preview", r#"#!/bin/bash
set -euo pipefail
# Supports --no-activate; never talks to the desktop.
g=$(/bin/ps -o pgid= -p $$)
printf '%s %s\n' "$$" "${g// /}" > "$1/launch-group"
printf '{"pid":%s}\n' "$$" > "$1/.plastic/stub-state"
/bin/mv "$1/.plastic/stub-state" "$1/.plastic/app.json"
i=0
while [ -d "$1" ] && [ "$i" -lt 200 ] && [ ! -f "$1/stub-stop" ]; do /bin/sleep 0.05; i=$((i+1)); done
"#);
    let project = f.project.to_str().unwrap();
    passed(run(stub_cli(&f).args(["--json", "app", "open", project]), None));
    let group = fs::read_to_string(f.project.join("launch-group")).unwrap();
    let (pid, pgid) = group.trim().split_once(' ').unwrap();
    fs::write(f.project.join("stub-stop"), "").unwrap();
    assert_eq!(pid, pgid, "the editor must lead its own process group, not join the caller's");
}

#[test]
fn cli_open_and_create_send_only_the_requested_focus() {
    let f = Fixture::new();
    stub_preview(&f);
    record_swift(&f);
    let cli = |args: &[&str]| parse_json(&passed(run(stub_cli(&f).arg("--json").args(args), None)));
    let project = f.project.to_str().unwrap();
    let created = f.path("Named Edit.plastic");
    let named = created.to_str().unwrap();
    let focus = f.path("home/focus-requests");

    executable(
        &f,
        "bin/plastic-preview",
        "#!/bin/bash\nset -euo pipefail\n: > \"$1/legacy-started\"\n",
    );
    let refused = run(stub_cli(&f).args(["app", "open", project]), None);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--no-activate"));
    assert!(!f.project.join("legacy-started").exists());
    stub_preview(&f);

    let started = cli(&["app", "open", project, "--at", "2.5"]);
    assert_eq!(started["project"], json!(f.project));
    let app = parse_json(&fs::read_to_string(f.project.join(".plastic/app.json")).unwrap());
    assert_eq!(started["started_pid"], app["pid"]);
    assert_eq!(
        fs::read_to_string(f.project.join("launch-args")).unwrap(),
        format!("{project}\n--at\n2.5\n--no-activate\n")
    );
    assert!(!focus.exists());
    fs::write(f.project.join("stub-stop"), "").unwrap();

    let created_report = cli(&["project", "create", "Named Edit", "--out", named, "--focus"]);
    assert_eq!(created_report["project"], json!(created));
    assert!(created.join("project.json").is_file());
    assert_eq!(
        fs::read_to_string(created.join("launch-args")).unwrap(),
        format!("{named}\n")
    );
    fs::write(created.join("stub-stop"), "").unwrap();

    // Publish a known non-GUI process as the already open project.
    let pid = std::process::id();
    state(&f.project, json!({"pid":pid}));
    for entry in ["app", "project"] {
        assert_eq!(cli(&[entry, "open", project])["already_open"], true);
        assert_eq!(
            cli(&[entry, "open", project, "--focus"])["already_open"],
            true
        );
    }
    assert_eq!(
        fs::read_to_string(focus).unwrap(),
        format!("focus\n{pid}\n{project}\n").repeat(2)
    );
}

#[test]
fn project_reveal_requests_the_resolved_bundle_without_running_finder() {
    let f = Fixture::new();
    let name = f.path("Alias with spaces.plastic");
    std::os::unix::fs::symlink(&f.project, &name).unwrap();
    let recorder = f.path("record-reveal.dylib");
    passed(run(
        Command::new("/usr/bin/clang")
            .env("HOME", f.path("home"))
            .env("PLASTIC_LIBRARY", f.path("library"))
            .args(["-Wall", "-Wextra", "-Werror", "-dynamiclib"])
            .arg(support::repo().join("tools/gui-proof/critical-gui-record-reveal.c"))
            .arg("-o")
            .arg(&recorder),
        None,
    ));
    let binary = Path::new(env!("CARGO_BIN_EXE_plastic"))
        .canonicalize()
        .unwrap();
    // Fail closed even if dyld interposition is unavailable. This sandbox
    // cannot send Apple events or execute /usr/bin/open.
    let allowed = [json!(binary), json!("/usr/bin/env"), json!("/usr/bin/true")]
        .map(|path| format!("(literal {path})"))
        .join(" ");
    let profile = format!(
        "(version 1)(allow default)(deny appleevent-send)(deny process-exec (require-not (require-any {allowed})))"
    );
    let witness = f.path("reveal-request");
    let result = run(
        Command::new("/usr/bin/sandbox-exec")
            .env("HOME", f.path("home"))
            .env("PLASTIC_LIBRARY", f.path("library"))
            .args(["-p", &profile, "/usr/bin/env"])
            .arg(format!("DYLD_INSERT_LIBRARIES={}", recorder.display()))
            .arg(format!("PLASTIC_GUI_REVEAL_REQUEST={}", witness.display()))
            .arg(&binary)
            .args(["--json", "project", "reveal"])
            .arg(name),
        None,
    );
    parse_json(&passed(result));
    assert_eq!(
        fs::read_to_string(witness).unwrap(),
        format!(
            "/usr/bin/open\n/usr/bin/open\n-R\n{}\n",
            f.project.display()
        )
    );
}

fn mcp(f: &Fixture, name: &str, args: Value) -> Value {
    let mut cli = stub_cli(f);
    cli.env("PLASTIC_MCP_TIMEOUT_SECS", "20");
    n1_support::mcp_call_with(cli, name, args)
}

fn mcp_report(reply: &Value) -> Value {
    assert_eq!(reply["isError"], false, "{reply}");
    parse_json(reply["content"][0]["text"].as_str().unwrap())
}

#[test]
fn mcp_open_waits_for_the_requested_project_and_leaves_focus_alone_by_default() {
    let f = Fixture::new();
    stub_preview(&f);
    record_swift(&f);
    let focus = f.path("home/focus-requests");
    let report = mcp_report(&mcp(
        &f,
        "open_in_app",
        json!({"project":f.project,"at":1.25}),
    ));
    assert_eq!(report["project"], json!(f.project));
    let app = parse_json(&fs::read_to_string(f.project.join(".plastic/app.json")).unwrap());
    assert_eq!(report["started_pid"], app["pid"]);
    let args = f.project.join("launch-args");
    let launch = format!("{}\n--at\n1.25\n--no-activate\n", f.project.display());
    assert_eq!(fs::read_to_string(&args).unwrap(), launch);
    // The tool call's own temp folder is gone by now. An editor that kept it cannot draw code graphics.
    let tmpdir = fs::read_to_string(f.project.join("launch-tmpdir")).unwrap();
    assert_eq!(Path::new(&tmpdir), f.dir.0, "the editor must get the MCP server's temp folder");

    let reopened = mcp_report(&mcp(&f, "open_in_app", json!({"project":f.project})));
    assert_eq!(reopened["already_open"], true);
    assert!(!focus.exists());

    let focused = mcp_report(&mcp(
        &f,
        "open_in_app",
        json!({"project":f.project,"focus":true}),
    ));
    assert_eq!(focused["already_open"], true);
    assert_eq!(
        fs::read_to_string(focus).unwrap(),
        format!("focus\n{}\n{}\n", app["pid"], f.project.display())
    );
    assert_eq!(fs::read_to_string(args).unwrap(), launch);
    fs::write(f.project.join("stub-stop"), "").unwrap();
}

#[test]
fn mcp_playback_targets_the_named_or_front_project_and_returns_its_ack() {
    let f = Fixture::new();
    stub_preview(&f);
    record_swift(&f);
    let front = &f.project;
    let back = f.path("Back Project.plastic");
    f.json(&[
        "project",
        "create",
        "Back Project",
        "--out",
        back.to_str().unwrap(),
    ]);
    let pid = std::process::id();
    for project in [front, &back] {
        state(
            project,
            json!({"pid":pid,"project":project,"playhead":1.0,"playing":false}),
        );
    }
    f.write(
        "home/windows.json",
        &json!([
            {"project":front,"pid":pid}, {"project":back,"pid":pid}
        ])
        .to_string(),
    );
    let before = fs::read(front.join("project.json")).unwrap();
    let before_back = fs::read(back.join("project.json")).unwrap();

    thread::scope(|scope| {
        let editor = scope.spawn(|| {
            for (project, cmd, at, playing) in [
                (&back, "seek", Some(1.75), false),
                (front, "play", None, true),
                (front, "pause", None, false),
            ] {
                let id = next_request(project, cmd, at);
                state(project, json!({"pid":pid,"project":project,"last_command":id,"playhead":at.unwrap_or(1.0),"playing":playing}));
            }
        });
        let seek = mcp_report(&mcp(&f, "seek", json!({"project":back,"seconds":1.75})));
        assert_eq!(seek["project"], json!(back));
        assert_eq!(seek["playhead"], 1.75);
        let play = mcp_report(&mcp(&f, "play", json!({})));
        assert_eq!(play["project"], json!(front));
        assert_eq!(play["playing"], true);
        let pause = mcp_report(&mcp(&f, "pause", json!({"project":front})));
        assert_eq!(pause["project"], json!(front));
        assert_eq!(pause["playing"], false);
        assert_ne!(play["last_command"], pause["last_command"]);
        editor.join().unwrap();
    });
    assert_eq!(fs::read(front.join("project.json")).unwrap(), before);
    assert_eq!(fs::read(back.join("project.json")).unwrap(), before_back);
    assert!(!f.path("home/focus-requests").exists());
}

#[test]
fn cli_and_mcp_playback_rate_contract_is_numeric_and_omission_preserves_rate() {
    let f = Fixture::new();
    stub_preview(&f);
    record_swift(&f);
    let project = &f.project;
    let pid = std::process::id();
    state(project, json!({"pid":pid,"project":project,"playhead":1.0,"playing":false}));
    f.write("home/windows.json", &json!([{"project":project,"pid":pid}]).to_string());

    thread::scope(|scope| {
        let editor = scope.spawn(|| {
            for rate in [Some(1.5), Some(1.25), Some(2.0), None] {
                let id = next_request_with_rate(project, "play", None, rate);
                state(project, json!({"pid":pid,"project":project,"last_command":id,"playhead":1.0,"playing":true}));
            }
        });

        let mut cli = stub_cli(&f);
        cli.args([
            "--json",
            "app",
            "play",
            project.to_str().unwrap(),
            "--rate",
            "1.5",
        ]);
        assert_eq!(parse_json(&passed(run(&mut cli, None)))["playing"], true);
        let direct_play = mcp_report(&mcp(&f, "play", json!({"rate":1.25})));
        assert_eq!(direct_play["playing"], true);
        let app_command_play = mcp_report(&mcp(&f, "app_command", json!({"cmd":"play","rate":2})));
        assert_eq!(app_command_play["playing"], true);
        let app_command_default = mcp_report(&mcp(&f, "app_command", json!({"cmd":"play"})));
        assert_eq!(app_command_default["playing"], true);
        editor.join().unwrap();
    });

    let bad_cli = run(stub_cli(&f).args(["--json", "app", "play", "--rate", "1.1"]), None);
    assert!(!bad_cli.status.success());
    assert!(!project.join(".plastic/command.json").exists());
    for (name, args) in [
        ("play", json!({"rate":1.1})),
        ("play", json!({"rate":"1.5"})),
        ("app_command", json!({"cmd":"play","rate":1.1})),
        ("app_command", json!({"cmd":"pause","rate":1.5})),
    ] {
        let reply = mcp(&f, name, args);
        assert_eq!(reply["isError"], true, "{name}: {reply}");
    }
}

#[test]
fn mcp_playback_does_not_report_success_for_an_editor_refusal() {
    let f = Fixture::new();
    stub_preview(&f);
    let pid = std::process::id();
    let project = &f.project;
    state(project, json!({"pid":pid,"project":project}));
    for cmd in ["seek", "play", "pause"] {
        let at = (cmd == "seek").then_some(1.25);
        let mut args = json!({"project":project});
        if let Some(at) = at {
            args["seconds"] = json!(at);
        }
        let reply = thread::scope(|scope| {
            scope.spawn(|| {
                let id = next_request(project, cmd, at);
                state(project, json!({"pid":pid,"project":project,"last_command":id,"command_error":"Resolve the startup dialog first."}));
            });
            mcp(&f, cmd, args)
        });
        assert_eq!(reply["isError"], true, "{cmd}: {reply}");
        assert!(
            reply["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Resolve the startup dialog first.")
        );
    }
}

#[test]
fn mcp_screenshot_sends_the_native_capture_only_to_the_requested_window() {
    let f = Fixture::new();
    stub_preview(&f);
    let pid = std::process::id();
    state(&f.project, json!({"pid":pid,"project":f.project}));
    f.write("home/capture-pid", &pid.to_string());
    executable(
        &f,
        "bin/swift",
        r#"#!/bin/bash
set -euo pipefail
[[ "$#" == 3 && "$1" == "$PLASTIC_HOME/tools/gui-proof/drive.swift" && "$2" == bounds ]]
[[ "$3" == "$(/bin/cat "$HOME/capture-pid")" ]]
printf '10 20 16 12 734\n'
"#,
    );
    executable(
        &f,
        "bin/screencapture",
        r#"#!/bin/bash
set -euo pipefail
[[ "$#" == 4 && "$1" == -x && "$2" == -o && "$3" == -l734 ]]
printf '%s\n' "$3" >> "$HOME/capture-requests"
/bin/cp -- "$HOME/../still.png" "$4"
"#,
    );
    let capture = || mcp(&f, "screenshot", json!({"project":f.project}));
    let reply = capture();
    assert_eq!(mcp_report(&reply), json!({"pid":pid,"window":734}));
    assert_eq!(reply["content"][1]["mimeType"], "image/png");
    let encoded = passed(run(
        Command::new("/usr/bin/base64")
            .env("HOME", f.path("home"))
            .env("PLASTIC_LIBRARY", f.path("library"))
            .arg("-i")
            .arg(f.path("still.png")),
        None,
    ));
    assert_eq!(reply["content"][1]["data"], encoded.trim());

    fs::remove_file(f.project.join(".plastic/app.json")).unwrap();
    let closed = capture();
    assert_eq!(closed["isError"], true, "{closed}");
    assert_eq!(closed["content"].as_array().unwrap().len(), 1);
    assert_eq!(
        fs::read_to_string(f.path("home/capture-requests")).unwrap(),
        "-l734\n"
    );
}

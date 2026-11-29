use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let output = Command::new("mktemp").args(["-d", "n3_windows.XXXXXXXX"])
            .current_dir(std::env::temp_dir()).output().unwrap();
        assert!(output.status.success());
        let root = std::env::temp_dir().join(String::from_utf8(output.stdout).unwrap().trim());
        let f = Self(root.canonicalize().unwrap());
        for name in ["home", "library"] {
            fs::create_dir(f.0.join(name)).unwrap();
        }
        let swift = f.0.join("swift");
        fs::write(&swift, r#"#!/bin/zsh
set -euo pipefail
shift
case "$1" in
  list) printf '%s' "$N3_TEST_WINDOWS" ;;
  focus) printf '%s\n' "$@" > "$N3_TEST_ROOT/focus" ;;
  *) exit 7 ;;
esac
"#).unwrap();
        fs::set_permissions(swift, fs::Permissions::from_mode(0o700)).unwrap();
        f
    }

    fn cli(&self) -> Command {
        self.cli_at(Path::new(env!("CARGO_BIN_EXE_plastic")))
    }

    fn cli_at(&self, path: &Path) -> Command {
        let mut cmd = Command::new(path);
        let path = std::env::join_paths(std::iter::once(self.0.clone()).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        )).unwrap();
        cmd.current_dir(&self.0).env("HOME", self.0.join("home"))
            .env("PLASTIC_LIBRARY", self.0.join("library")).env("PATH", path)
            .env("N3_TEST_ROOT", &self.0).env("N3_TEST_WINDOWS", "[]");
        cmd
    }

    fn project(&self, name: &str, fields: Value) -> PathBuf {
        let path = self.0.join(format!("{name}.plastic"));
        json_output(self.cli().args(["project", "create", name, "--out"]).arg(&path).output().unwrap());
        fs::create_dir_all(path.join(".plastic")).unwrap();
        let mut state = fields;
        state["pid"] = json!(std::process::id());
        state["project"] = json!(path);
        fs::write(path.join(".plastic/app.json"), state.to_string()).unwrap();
        path
    }

    fn app_tool(&self, args: Value) -> Value {
        let mut child = self.cli().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        writeln!(child.stdin.take().unwrap(), "{}", json!({
            "jsonrpc":"2.0", "id":1, "method":"tools/call",
            "params":{"name":"app_command","arguments":args}
        })).unwrap();
        let reply = json_output(child.wait_with_output().unwrap());
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn json_output(output: Output) -> Value {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

fn acknowledge(project: &Path, reply: impl FnOnce(&Value, &mut Value) + Send + 'static) -> std::thread::JoinHandle<Value> {
    let dir = project.join(".plastic");
    std::thread::spawn(move || {
        let mailbox = dir.join("command.json");
        let deadline = Instant::now() + Duration::from_secs(10);
        let cmd: Value = loop {
            if let Ok(bytes) = fs::read(&mailbox) {
                break serde_json::from_slice(&bytes).unwrap();
            }
            assert!(Instant::now() < deadline, "no mailbox command at {mailbox:?}");
            std::thread::sleep(Duration::from_millis(10));
        };
        fs::remove_file(mailbox).unwrap();
        let app = dir.join("app.json");
        let mut state: Value = serde_json::from_slice(&fs::read(&app).unwrap()).unwrap();
        state["last_command"] = cmd["id"].clone();
        reply(&cmd, &mut state);
        fs::write(dir.join("state.tmp"), state.to_string()).unwrap();
        fs::rename(dir.join("state.tmp"), app).unwrap();
        cmd
    })
}

#[test]
fn n3_windows_context_wakes_only_the_requested_window_and_switch_requests_focus() {
    let f = Fixture::new();
    let front = f.project("front", json!({"name":"front","asleep":false}));
    let back = f.project("back", json!({"name":"back","asleep":true,"sleep_reason":"inactive"}));
    let windows = json!([{"pid":std::process::id(),"project":front},{"pid":std::process::id(),"project":back}]);
    let list = json_output(f.cli().args(["app", "context"]).env("N3_TEST_WINDOWS", windows.to_string()).output().unwrap());
    assert_eq!(list["project"], json!(front));
    assert_eq!(list["windows"][1]["asleep"], true);
    assert!(!back.join(".plastic/command.json").exists());
    let wake = acknowledge(&back, |_, state| state["asleep"] = json!(false));
    let context = json_output(f.cli().args(["app", "context"]).arg(&back).output().unwrap());
    assert_eq!(wake.join().unwrap()["cmd"], "wake");
    assert_eq!(context["asleep"], false);
    assert!(!front.join(".plastic/command.json").exists());
    assert!(!f.0.join("focus").exists());

    let switched = f.app_tool(json!({"cmd":"switch","project":back}));
    assert_eq!(switched["focus_requested"], true);
    assert_eq!(fs::read_to_string(f.0.join("focus")).unwrap(),
        format!("focus\n{}\n{}\n", std::process::id(), back.display()));
    let opened = json_output(f.cli().args(["open"]).arg(&back).output().unwrap());
    assert_eq!(opened["already_open"], true);
}

#[test]
fn n3_windows_export_targets_live_mailbox_and_reports_duplicate_rejection() {
    let f = Fixture::new();
    let project = f.project("back", json!({"asleep":false}));
    let expected = f.0.join("background.mp4");
    let out = expected.clone();
    let ack = acknowledge(&project, move |cmd, state| {
        state["exporting"] = json!({"command_id":cmd["id"], "out":out});
    });
    let started = f.app_tool(json!({"cmd":"export","project":project,"out":"background","noWait":true}));
    let cmd = ack.join().unwrap();
    assert_eq!(cmd["cmd"], "export");
    assert_eq!(cmd["out"], json!(expected));
    assert_eq!(started["command_id"], cmd["id"]);
    assert_eq!(started["state"], "running");
    assert!(!f.0.join("focus").exists());
    let duplicate = acknowledge(&project, |_, state| {
        state["command_error"] = json!("export already running for this project");
    });
    let rejected = f.cli().args(["app", "export", "second", "--no-wait"]).arg(&project).output().unwrap();
    assert_eq!(duplicate.join().unwrap()["cmd"], "export");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("export already running"));
    assert!(!f.0.join("second.mp4").exists());
}

#[test]
fn concurrent_open_reuses_a_window_while_the_first_launch_is_starting() {
    let f = Fixture::new();
    let project = f.0.join("starting.plastic");
    json_output(f.cli().args(["project", "create", "starting", "--out"]).arg(&project).output().unwrap());
    let cli = f.0.join("plastic");
    fs::hard_link(env!("CARGO_BIN_EXE_plastic"), &cli)
        .or_else(|_| fs::copy(env!("CARGO_BIN_EXE_plastic"), &cli).map(|_| ())).unwrap();
    let preview = f.0.join("plastic-preview");
    fs::write(&preview, r#"#!/bin/zsh
set -euo pipefail
[[ "$2" = "--no-activate" ]]
printf '%s\n' "$$" >> "$N3_TEST_ROOT/started"
for attempt in {1..200}; do
    if [[ -e "$N3_TEST_ROOT/ready" ]]; then
        mkdir -p "$1/.plastic"
        printf '{"pid":%s,"asleep":false}\n' "$$" > "$1/.plastic/state.$$"
        mv "$1/.plastic/state.$$" "$1/.plastic/app.json"
        for tick in {1..200}; do
            if [[ -e "$N3_TEST_ROOT/done" ]]; then
                touch "$N3_TEST_ROOT/exited"
                exit 0
            fi
            sleep 0.02
        done
        exit 0
    fi
    sleep 0.02
done
exit 9
"#).unwrap();
    fs::set_permissions(&preview, fs::Permissions::from_mode(0o700)).unwrap();
    let spawn = || {
        // Use the copied executable's sibling preview without invoking a real GUI.
        f.cli_at(&cli).args(["app", "open"]).arg(&project)
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    };
    let first = spawn();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !f.0.join("started").exists() {
        assert!(Instant::now() < deadline, "the first launcher never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    let second = spawn();
    // Hold the first window before its mailbox exists while the second CLI starts.
    std::thread::sleep(Duration::from_millis(300));
    fs::write(f.0.join("ready"), []).unwrap();
    let first = first.wait_with_output().unwrap();
    let second = second.wait_with_output().unwrap();
    fs::write(f.0.join("done"), []).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !f.0.join("exited").exists() {
        assert!(Instant::now() < deadline, "stub editor never stopped");
        std::thread::sleep(Duration::from_millis(10));
    }
    let first = json_output(first);
    let second = json_output(second);
    assert!(first["started_pid"].is_number(), "{first}");
    assert_eq!(second["already_open"], true, "{second}");
    assert_eq!(fs::read_to_string(f.0.join("started")).unwrap().lines().count(), 1);
}

#[test]
fn legacy_mcp_app_commands_still_target_the_explicit_project() {
    let f = Fixture::new();
    let project = f.project("back", json!({"asleep":false}));
    for (request, key, value) in [
        (json!({"cmd":"seek", "at":1.25}), "at", json!(1.25)),
        (json!({"cmd":"select", "item":"clip-1"}), "item", json!("clip-1")),
        (json!({"cmd":"play"}), "item", Value::Null),
        (json!({"cmd":"pause"}), "item", Value::Null),
        (json!({"cmd":"reload"}), "item", Value::Null),
        (json!({"cmd":"sleep"}), "item", Value::Null),
        (json!({"cmd":"wake"}), "item", Value::Null),
    ] {
        let ack = acknowledge(&project, |cmd, state| {
            match cmd["cmd"].as_str() {
                Some("sleep") => state["asleep"] = json!(true),
                Some("wake") => state["asleep"] = json!(false),
                _ => {}
            }
        });
        let mut arguments = request.clone();
        arguments["project"] = json!(project);
        let result = f.app_tool(arguments);
        let command = ack.join().unwrap();
        assert_eq!(command["cmd"], request["cmd"]);
        assert_eq!(command[key], value);
        if request["cmd"] == "sleep" || request["cmd"] == "wake" {
            assert_eq!(result["asleep"], request["cmd"] == "sleep");
        } else {
            assert_eq!(result["last_command"], command["id"]);
        }
    }
    assert!(!f.0.join("focus").exists());
}

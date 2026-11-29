#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use support::{Fixture, parse_json, passed, run};

struct Worker(Child);

impl Drop for Worker {
    fn drop(&mut self) {
        if self.0.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn fake_whisper(f: &Fixture) -> std::ffi::OsString {
    f.write("bin/whisper-cli", r#"#!/bin/bash
set -euo pipefail
while [ "$1" != -of ]; do shift; done
if [ -n "${TEST_RECOGNITION_INTERRUPT:-}" ]; then exit 1; fi
if [ -n "${TEST_RECOGNITION_GATE:-}" ]; then
    : > "$TEST_RECOGNITION_GATE/started"
    for ((i=0; i<400; i++)); do
        if [ -f "$TEST_RECOGNITION_GATE/release" ]; then break; fi
        /bin/sleep 0.05
    done
    [ -f "$TEST_RECOGNITION_GATE/release" ]
fi
printf '%s' '{"result":{"language":"es"},"transcription":[{"text":"hola","offsets":{"from":10,"to":100}}]}' > "$2.json"
"#);
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o700)).unwrap();
    std::env::join_paths(
        std::iter::once(f.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap()
}

fn speech_fixture(f: &Fixture) {
    passed(run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "sine=d=0.5"])
            .arg(f.path("voice.wav")),
        None,
    ));
    fs::copy(f.path("voice.wav"), f.path("other.wav")).unwrap();
    f.json(&[
        "media",
        "add",
        "$project",
        "voice.wav",
        "other.wav",
        "still.png",
    ]);
}

fn row(report: &Value, id: &str) -> Value {
    report["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
        .clone()
}

fn recognize(f: &Fixture, path: &std::ffi::OsStr, id: &str) -> Command {
    let mut cmd = f.command();
    cmd.env("PATH", path)
        .args(["--json", "audio", "transcribe"])
        .arg(&f.project)
        // The input language and the recognizer's returned language differ.
        .args([id, "--language", "fr"]);
    cmd
}

fn gated_recognition(f: &Fixture, path: &std::ffi::OsStr, id: &str) -> Worker {
    fs::create_dir(f.path(id)).unwrap();
    Worker(
        recognize(f, path, id)
            .env("TEST_RECOGNITION_GATE", f.path(id))
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap(),
    )
}

fn wait_for_recognizer(f: &Fixture, id: &str, worker: &mut Worker) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !f.path(&format!("{id}/started")).is_file() {
        assert!(Instant::now() < deadline, "{id} recognition never started");
        assert!(
            worker.0.try_wait().unwrap().is_none(),
            "recognizer exited early"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn transcript_status_uses_requested_language_identity_and_live_media_lock() {
    let f = Fixture::new();
    speech_fixture(&f);
    let path = fake_whisper(&f);
    let listing = || f.json(&["media", "ls", "$project"]);
    let status = |id| row(&listing(), id)["transcript"].clone();
    let missing = json!({"state": "missing", "language": null});
    assert_eq!(status("voice"), missing);
    assert_eq!(status("still")["state"], "not_applicable");

    let mut worker = gated_recognition(&f, &path, "voice");
    wait_for_recognizer(&f, "voice", &mut worker);
    let active = listing();
    assert_eq!(row(&active, "voice")["transcript"]["state"], "pending");
    assert_eq!(row(&active, "other")["transcript"], missing);
    let mut other = gated_recognition(&f, &path, "other");
    wait_for_recognizer(&f, "other", &mut other);
    assert_eq!(status("voice")["state"], "pending");
    assert_eq!(status("other")["state"], "pending");
    f.write("voice/release", "");
    assert!(worker.0.wait().unwrap().success());
    assert_eq!(status("voice"), json!({"state": "ready", "language": "es"}));
    assert_eq!(status("other")["state"], "pending");
    f.write("other/release", "");
    assert!(other.0.wait().unwrap().success());
    assert_eq!(status("other"), json!({"state": "ready", "language": "es"}));
    assert_eq!(
        parse_json(&passed(run(&mut recognize(&f, &path, "voice"), None)))["cached"],
        true
    );
    let listed = row(&listing(), "voice");
    assert!(listed["items"].is_number());
    fs::write(
        Path::new(listed["path"].as_str().unwrap()),
        b"different source",
    )
    .unwrap();
    assert_eq!(status("voice"), missing);
    assert_eq!(status("other"), json!({"state": "ready", "language": "es"}));
    let interrupted = run(
        recognize(&f, &path, "other")
            .arg("--force")
            .env("TEST_RECOGNITION_INTERRUPT", "1"),
        None,
    );
    assert!(!interrupted.status.success());
    assert!(String::from_utf8_lossy(&interrupted.stderr).contains("whisper-cli failed"));
    assert_eq!(status("other"), missing);
    passed(run(&mut recognize(&f, &path, "other"), None));
    assert_eq!(status("other"), json!({"state": "ready", "language": "es"}));
    // Words without a current source identity cannot establish readiness.
    fs::remove_dir_all(f.project.join(".plastic/transcripts")).unwrap();
    assert_eq!(status("other"), missing);
}

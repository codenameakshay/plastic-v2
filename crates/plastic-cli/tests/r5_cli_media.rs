#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use support::{Fixture, passed};

struct Recognition(Child);

impl Drop for Recognition {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn assert_transcript_cell(table: &str, id: &str, expected: &str) {
    let mut lines = table.lines();
    let header = lines.next().unwrap();
    let column = |name: &str| header.find(name).unwrap();
    let cell = |line: &str, from: &str, to: &str| {
        line.chars()
            .skip(column(from))
            .take(column(to) - column(from))
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    let row = lines
        .find(|line| line.split_whitespace().next() == Some(id))
        .unwrap_or_else(|| panic!("no row for {id} in {table}"));
    assert_eq!(cell(row, "ID", "NAME"), id, "{table}");
    assert_eq!(cell(row, "TRANSCRIPT", "ITEMS"), expected, "{table}");
    assert!(
        row.chars().nth(column("ITEMS")).unwrap().is_ascii_digit(),
        "{table}"
    );
    assert!(
        !table.contains('\t'),
        "tabs do not align long fields: {table}"
    );
}

#[test]
fn media_list_text_shows_ready_pending_and_missing_per_asset() {
    let f = Fixture::new();
    passed(
        Command::new("ffmpeg")
            .env("HOME", f.path("home"))
            .env("PLASTIC_LIBRARY", f.path("library"))
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "sine=d=0.5"])
            .arg(f.path("voice.wav"))
            .output()
            .unwrap(),
    );
    fs::copy(f.path("voice.wav"), f.path("waiting.wav")).unwrap();
    let long_name = "A very long café name for a reference still with spaces.png";
    fs::copy(f.path("still.png"), f.path(long_name)).unwrap();
    let added = f.json(&[
        "media",
        "add",
        "$project",
        "voice.wav",
        "waiting.wav",
        long_name,
    ]);
    assert_eq!(added["added"].as_array().unwrap().len(), 3, "{added}");
    f.write("bin/whisper-cli", r#"#!/bin/bash
set -euo pipefail
while [ "$1" != -of ]; do shift; done
if [ -n "${R5_RECOGNITION_GATE:-}" ]; then
    : > started
    for ((i=0; i<400; i++)); do
        if [ -f release ]; then break; fi
        /bin/sleep 0.05
    done
    [ -f release ]
fi
printf '%s' '{"result":{"language":"es"},"transcription":[{"text":"hola","offsets":{"from":10,"to":100}}]}' > "$2.json"
"#);
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(f.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let recognize = |id: &str| {
        let mut command = f.command();
        command
            .env("PATH", &path)
            .args(["--json", "audio", "transcribe"])
            .arg(&f.project)
            .args([id, "--language", "fr"]);
        command
    };
    let list = || passed(f.output(&["media", "ls", "$project"], None));
    assert_transcript_cell(&list(), "voice", "-");
    passed(recognize("voice").output().unwrap());
    let mut waiting = Recognition(
        recognize("waiting")
            .env("R5_RECOGNITION_GATE", "1")
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let deadline = Instant::now() + Duration::from_secs(15);
    while !f.path("started").is_file() {
        assert!(Instant::now() < deadline, "recognition never started");
        assert!(
            waiting.0.try_wait().unwrap().is_none(),
            "recognition exited early"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let table = list();
    let json = f.json(&["media", "ls", "$project"]);
    let rows = json["media"].as_array().unwrap();
    let row = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap();
    let still = rows.iter().find(|row| row["name"] == long_name).unwrap();
    f.write("release", "");
    assert!(waiting.0.wait().unwrap().success());

    assert_transcript_cell(&table, "voice", "✓ es");
    assert_transcript_cell(&table, "waiting", "pending");
    assert_transcript_cell(&table, still["id"].as_str().unwrap(), "-");
    assert!(table.contains(long_name), "{table}");
    assert_eq!(
        row("voice")["transcript"],
        serde_json::json!({"state":"ready","language":"es"})
    );
    assert_eq!(
        row("waiting")["transcript"],
        serde_json::json!({"state":"pending","language":null})
    );
    assert_eq!(
        still["transcript"],
        serde_json::json!({"state":"not_applicable","language":null})
    );
    assert_eq!(still["kind"]["type"], "image");
    assert_eq!(still["exists"], true);
    assert_transcript_cell(&list(), "waiting", "✓ es");
}

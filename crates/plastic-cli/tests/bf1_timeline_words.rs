#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use support::{Fixture, parse_json, passed};

#[test]
fn bf1_timeline_word_uses_largest_sliver_but_preserves_replays() {
    let report = project_word("0.35s", "0.58s");
    let words = report["words"].as_array().unwrap();
    assert_eq!(words.len(), 2, "{words:?}");
    assert_eq!(report["text"].as_str().unwrap().trim(), "Congrats! Congrats!");
    assert!((words[0]["start"].as_f64().unwrap() - 0.3).abs() < 1e-8);
    assert!((words[0]["end"].as_f64().unwrap() - 0.5).abs() < 1e-8);
    assert!((words[1]["start"].as_f64().unwrap() - 1.25).abs() < 1e-8);
}

#[test]
fn adjacent_clips_that_rewind_preserve_both_word_occurrences() {
    let report = project_word("0.28s", "0.51s");
    let words = report["words"].as_array().unwrap();
    assert_eq!(words.len(), 3, "{words:?}");
    assert_eq!(report["text"].as_str().unwrap().trim(), "Congrats! Congrats! Congrats!");
    assert!((words[0]["start"].as_f64().unwrap() - 0.25).abs() < 1e-8);
    assert!((words[0]["end"].as_f64().unwrap() - 0.3).abs() < 1e-8);
    assert!((words[1]["start"].as_f64().unwrap() - 0.3).abs() < 1e-8);
    assert!((words[1]["end"].as_f64().unwrap() - 0.5).abs() < 1e-8);
    assert!((words[2]["start"].as_f64().unwrap() - 1.25).abs() < 1e-8);
}

fn project_word(second_in: &str, third_in: &str) -> serde_json::Value {
    let f = Fixture::new();
    let mut source = f.source();
    let clips = &mut source["project"]["tracks"][1]["items"];
    let original = clips[0].clone();
    let clip = |id: &str, start: &str, end: &str, src: &str| {
        let mut item = original.clone();
        item["id"] = json!(id);
        item["start"] = json!(start);
        item["end"] = json!(end);
        item["src_in"] = json!(src);
        item
    };
    *clips = json!([
        clip("a", "0s", "0.3s", "0s"),
        clip("b", "0.3s", "0.5s", second_in),
        clip("c", "0.5s", "0.7s", third_in),
        clip("replay", "1s", "2s", "0s")
    ]);
    f.write("cuts.json", &source.to_string());
    f.json(&["source", "apply", "$project", "cuts.json"]);
    f.write(
        "bin/whisper-cli",
        r#"#!/bin/bash
set -euo pipefail
while [[ "$1" != "-of" ]]; do shift; done
printf '%s\n' '{"result":{"language":"en"},"transcription":[{"text":"Congrats!","offsets":{"from":250,"to":605}}]}' > "$2.json"
"#,
    );
    let executable = f.path("bin/whisper-cli");
    fs::set_permissions(executable, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(f.path("bin")).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )),
    )
    .unwrap();
    let mut cmd = f.command();
    cmd.env("PATH", path)
        .args(["--json", "audio", "transcribe"])
        .arg(&f.project)
        .args(["source", "--timeline"]);
    parse_json(&passed(cmd.output().unwrap()))
}

#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Output;
use support::{Fixture, parse_json, passed, run};

const MODEL: &str = "home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin";

fn fixture() -> Fixture {
    let f = Fixture::new();
    f.write(MODEL, "first model");
    f.write(
        "bin/whisper-cli",
        r#"#!/bin/bash
set -euo pipefail
trap 'echo "whisper fixture failed at line $LINENO" >&2' ERR
while [[ $# -gt 0 ]]; do
  case "$1" in
    -m) model=$2; shift ;;
    -l) language=$2; shift ;;
    -of) output=$2; shift ;;
  esac
  shift
done
if [[ -n "${PLASTIC_CACHE_TEST_INTERRUPT:-}" ]]; then
  printf '{"unfinished":' > "${output}.json"
  kill -KILL "$$"
fi
if [[ -n "${PLASTIC_CACHE_TEST_REPLACE:-}" ]]; then
  ln -s "$PWD/replacement.mp4" "$PWD/next-link"
  mv -fh "$PWD/next-link" "$PWD/clip.mp4"
fi
if [[ -n "${PLASTIC_CACHE_TEST_EMPTY:-}" ]]; then
  entries=''
else
  if [[ "$language" = en ]]; then label=$(cat "$model"); else label="words in $language"; fi
  entries=$(printf '{"text":"%s","offsets":{"from":250,"to":500}}' "$label")
fi
printf '{"result":{"language":"%s"},"transcription":[%s]}\n' "$language" "$entries" > "${output}.json"
"#,
    );
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o755)).unwrap();
    f
}

fn transcribe(f: &Fixture, force: bool, control: Option<&str>) -> Output {
    transcribe_language(f, "en", force, control)
}

fn transcribe_language(f: &Fixture, language: &str, force: bool, control: Option<&str>) -> Output {
    let path = std::env::join_paths(std::iter::once(f.path("bin")).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let mut cmd = f.command();
    cmd.env("PATH", path)
        .env_remove("PLASTIC_CACHE_TEST_REPLACE")
        .env_remove("PLASTIC_CACHE_TEST_EMPTY")
        .env_remove("PLASTIC_CACHE_TEST_INTERRUPT")
        .args(["--json", "audio", "transcribe"])
        .arg(&f.project)
        .args(["source", "--language", language]);
    if force {
        cmd.arg("--force");
    }
    if let Some(control) = control {
        cmd.env(control, "1");
    }
    run(&mut cmd, None)
}

fn result(out: Output) -> Value {
    parse_json(&passed(out))
}

#[test]
fn switching_back_to_a_language_does_not_reuse_the_other_languages_words() {
    let f = fixture();
    assert_eq!(result(transcribe(&f, false, None))["words"][0]["text"], "first model");
    let french = result(transcribe_language(&f, "fr", false, None));
    assert_eq!(french["words"][0]["text"], "words in fr");
    assert_eq!(french["language"], "fr");
    let english = result(transcribe(&f, false, None));
    assert_eq!(english["words"][0]["text"], "first model");
    assert_eq!(english["language"], "en");
}

#[test]
fn interrupted_force_leaves_the_sidecar_but_not_the_old_cache() {
    let f = fixture();
    assert_eq!(result(transcribe(&f, false, None))["words"][0]["text"], "first model");
    let sidecar = f.project.join("transcript.json");
    let saved = fs::read(&sidecar).unwrap();
    let interrupted = transcribe(&f, true, Some("PLASTIC_CACHE_TEST_INTERRUPT"));
    assert!(!interrupted.status.success());
    assert!(String::from_utf8_lossy(&interrupted.stderr).contains("whisper-cli failed"));
    assert_eq!(fs::read(sidecar).unwrap(), saved);

    let retried = result(transcribe(&f, false, Some("PLASTIC_CACHE_TEST_EMPTY")));
    assert_eq!(retried["cached"], false);
    assert_eq!(retried["words"], json!([]));
}

#[test]
fn a_replaced_source_and_a_truncated_entry_are_both_cache_misses() {
    let f = fixture();
    assert_eq!(result(transcribe(&f, false, None))["words"][0]["text"], "first model");
    fs::copy(f.path("clip.mp4"), f.path("replacement.mp4")).unwrap();
    fs::rename(f.path("replacement.mp4"), f.path("clip.mp4")).unwrap();
    assert_eq!(result(transcribe(&f, false, None))["cached"], false);
    assert_eq!(result(transcribe(&f, false, None))["cached"], true);

    for entry in fs::read_dir(f.project.join(".plastic/transcripts")).unwrap() {
        fs::write(entry.unwrap().path(), b"[\"truncated").unwrap();
    }
    let repaired = result(transcribe(&f, false, None));
    assert_eq!(repaired["cached"], false);
    assert_eq!(repaired["words"][0]["text"], "first model");
    assert_eq!(result(transcribe(&f, false, None))["cached"], true);
}

#[test]
fn replacing_the_whisper_model_retranscribes_the_same_source() {
    let f = fixture();
    let first = result(transcribe(&f, false, None));
    assert_eq!(first["words"][0]["text"], "first model");
    assert_eq!(result(transcribe(&f, false, None))["cached"], true);

    f.write(MODEL, "new model weights");
    let fresh = result(transcribe(&f, false, None));
    assert_eq!(fresh["words"][0]["text"], "new model weights");
    assert_eq!(fresh["cached"], false);
}

#[test]
fn rewriting_model_weights_with_the_same_size_and_mtime_is_not_a_cache_hit() {
    let f = fixture();
    assert_eq!(result(transcribe(&f, false, None))["words"][0]["text"], "first model");
    let model = f.path(MODEL);
    let mtime = fs::metadata(&model).unwrap().modified().unwrap();
    f.write(MODEL, "other model");
    fs::File::options().write(true).open(&model).unwrap()
        .set_times(fs::FileTimes::new().set_modified(mtime)).unwrap();
    assert_eq!(fs::metadata(&model).unwrap().modified().unwrap(), mtime);
    let fresh = result(transcribe(&f, false, None));
    assert_eq!(fresh["cached"], false);
    assert_eq!(fresh["words"][0]["text"], "other model");
}

#[test]
fn retargeting_the_source_symlink_does_not_publish_stale_words() {
    let f = fixture();
    fs::rename(f.path("clip.mp4"), f.path("original.mp4")).unwrap();
    fs::copy(f.path("original.mp4"), f.path("replacement.mp4")).unwrap();
    symlink(f.path("original.mp4"), f.path("clip.mp4")).unwrap();

    let rejected = transcribe(&f, false, Some("PLASTIC_CACHE_TEST_REPLACE"));
    assert_eq!(
        fs::read_link(f.path("clip.mp4")).unwrap(),
        f.path("replacement.mp4")
    );
    assert!(!rejected.status.success(), "published stale words");
    let error = String::from_utf8_lossy(&rejected.stderr);
    assert!(error.contains("changed while transcribing"), "{error}");
    assert!(!f.project.join("transcript.json").exists());
    let retry = result(transcribe(&f, false, None));
    assert_eq!(retry["words"][0]["text"], "first model");
    assert_eq!(retry["cached"], false);
}

#[test]
fn forced_empty_recognition_does_not_keep_stale_or_empty_cache_entries() {
    let f = fixture();
    assert_eq!(
        result(transcribe(&f, false, None))["words"][0]["text"],
        "first model"
    );
    let empty = result(transcribe(&f, true, Some("PLASTIC_CACHE_TEST_EMPTY")));
    assert_eq!(empty["words"], json!([]));
    assert_eq!(
        parse_json(&fs::read_to_string(f.project.join("transcript.json")).unwrap()),
        json!([])
    );

    let retried = result(transcribe(&f, false, None));
    assert_eq!(retried["words"][0]["text"], "first model");
    assert_eq!(retried["cached"], false);
}

#[test]
fn failed_forced_eviction_leaves_the_transcript_untouched() {
    let f = fixture();
    assert_eq!(
        result(transcribe(&f, false, None))["words"][0]["text"],
        "first model"
    );
    let sidecar = f.project.join("transcript.json");
    let saved = fs::read(&sidecar).unwrap();
    let cache = fs::read_dir(f.project.join(".plastic/transcripts"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::remove_file(&cache).unwrap();
    fs::create_dir(&cache).unwrap();

    let rejected = transcribe(&f, true, Some("PLASTIC_CACHE_TEST_EMPTY"));
    assert!(
        !rejected.status.success(),
        "published without invalidating its cache"
    );
    assert_eq!(fs::read(sidecar).unwrap(), saved);
}

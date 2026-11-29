#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{CaptionStyle, Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind, Word};
use plastic_core::time::Time;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Fixture, parse_json, passed};

fn ms(value: i64) -> Time { Time::from_millis(value) }

fn timed_word(text: &str, start: i64, end: i64) -> Word {
    Word { text: text.into(), start: ms(start), end: ms(end) }
}

fn setup(f: &Fixture) -> Project {
    let audio = f.path("speech-like.wav");
    // Deterministic speech-shaped tones with a quiet 20s region where the
    // second-pass chunker can put a boundary without splitting active audio.
    let signal = r"aevalsrc=0.0002*sin(2*PI*300*t)*(1-between(t\,20\,20.105))+0.22*sin(2*PI*440*t)*(between(t\,0.10\,0.90)+between(t\,25.10\,26.50)+between(t\,32.10\,33.00)):s=48000:d=35";
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", signal, "-c:a", "pcm_f32le"])
        .arg(&audio).output().unwrap());
    let mut p = Project::load(&f.project).unwrap();
    p.canvas.sample_rate = 48_000;
    p.media.insert("speech".into(), Media {
        name: "Speech-like fixture".into(), path: audio,
        kind: MediaKind::Audio { duration: ms(35_000) },
    });
    let audio_track = Track {
        id: "dialogue".into(), name: "Dialogue".into(), kind: TrackKind::Audio,
        items: vec![Item {
            id: "take".into(), name: "Take".into(), start: ms(0), end: ms(35_000), hidden: false,
            z_index: 0.0, unsupported: Default::default(),
            content: Content::Audio { media: "speech".into(), src_in: ms(0), gain: Gain::UNITY, speed: Default::default() },
        }], visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
    };
    let script = Track {
        id: "captions".into(), name: "Captions".into(), kind: TrackKind::Caption,
        items: vec![Item {
            id: "line".into(), name: "Line".into(), start: ms(0), end: ms(35_000), hidden: false,
            z_index: 0.0, unsupported: Default::default(),
            content: Content::Caption {
                text: "We ship the feature today".into(),
                style: CaptionStyle {
                    preset: "classic".into(), position: None, transform: None, opacity: 1.0,
                    segments: Vec::new(), highlight: "#ffffff".into(), overrides: Default::default(),
                },
                words: vec![
                    timed_word("We", 100, 250), timed_word("ship", 300, 500), timed_word("the", 550, 700),
                    timed_word("feature", 25_470, 25_700), timed_word("today", 26_000, 26_300),
                ],
            },
        }], visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
    };
    p.tracks = vec![audio_track, script];
    p.save(&f.project).unwrap();
    p
}

fn decoder(f: &Fixture) -> std::ffi::OsString {
    f.write("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin", "fixture model");
    f.write("bin/whisper-cli", r#"#!/bin/bash
set -euo pipefail
out_prefix=''
previous=''
for arg in "$@"; do
  if [[ "$previous" == "-of" ]]; then out_prefix="$arg"; fi
  previous="$arg"
done
check_duration() {
  local input="$1" lower="$2" upper="$3"
  local duration
  duration=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$input")
  awk -v d="$duration" -v lo="$lower" -v hi="$upper" 'BEGIN {exit !(d > lo && d < hi)}' || {
    echo "unexpected rendered/window duration $duration for $input" >&2; exit 1;
  }
}
check_loud() {
  local input="$1" start="$2" length="$3"
  local loud
  loud=$(ffmpeg -nostdin -v error -ss "$start" -i "$input" -t "$length" -f s16le - | od -An -v -td2 | awk '{for(i=1;i<=NF;i++) if ($i > 100 || $i < -100) loud=1} END {print loud+0}')
  [[ "$loud" == 1 ]] || { echo "rendered fixture is silent in expected speech window: $input @ $start" >&2; exit 1; }
}
for input in "$@"; do
  case "$input" in
    */raw.wav)
      check_duration "$input" 34.9 35.1
      check_loud "$input" 0.1 0.3
      if [[ "${BF16_LEADING:-0}" == 1 ]]; then
        words='{"text":"Split","offsets":{"from":0,"to":180}},{"text":"work","offsets":{"from":190,"to":360}},{"text":"by","offsets":{"from":370,"to":470}},{"text":"three","offsets":{"from":480,"to":650}},{"text":"We","offsets":{"from":700,"to":850}},{"text":"ship","offsets":{"from":900,"to":1100}},{"text":"the","offsets":{"from":1150,"to":1300}},{"text":"feature","offsets":{"from":25200,"to":25600}},{"text":"today","offsets":{"from":26000,"to":26300}}'
      else
        words='{"text":"We","offsets":{"from":100,"to":250}},{"text":"ship","offsets":{"from":300,"to":500}},{"text":"the","offsets":{"from":550,"to":700}},{"text":"feature","offsets":{"from":25200,"to":25600}},{"text":"today","offsets":{"from":26000,"to":26300}}'
      fi ;;
    */raw-0.wav)
      check_duration "$input" 20 30
      check_loud "$input" 0.1 0.3
      words='{"text":"We","offsets":{"from":100,"to":250}},{"text":"ship","offsets":{"from":300,"to":500}},{"text":"the","offsets":{"from":550,"to":700}}' ;;
    */raw-1.wav)
      check_duration "$input" 5 15
      check_loud "$input" 5.05 0.3
      if [[ "${BF16_LEADING:-0}" == 1 ]]; then
        words='{"text":"feature","offsets":{"from":5200,"to":5600}},{"text":"today","offsets":{"from":6000,"to":6300}}'
      else
        words='{"text":"feature","offsets":{"from":5200,"to":5400}},{"text":"feature","offsets":{"from":5420,"to":5600}},{"text":"today","offsets":{"from":6000,"to":6300}}'
      fi ;;
    *.wav) echo "unexpected audio input $input" >&2; exit 1 ;;
    *) continue ;;
  esac
  out="$input.json"
  if [[ -n "$out_prefix" ]]; then out="$out_prefix.json"; fi
  printf '{"result":{"language":"en"},"transcription":[%s]}\n' "$words" > "$out"
done
"#);
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o700)).unwrap();
    std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap()
}

fn verify(f: &Fixture, path: &std::ffi::OsStr, args: &[&str]) -> serde_json::Value {
    let output = passed(f.command().env("PATH", path).arg("--json").args(args).arg(&f.project).output().unwrap());
    parse_json(&output)
}

fn verify_leading(f: &Fixture, path: &std::ffi::OsStr, args: &[&str]) -> serde_json::Value {
    let output = passed(f.command().env("PATH", path).env("BF16_LEADING", "1")
        .arg("--json").args(args).arg(&f.project).output().unwrap());
    parse_json(&output)
}

#[test]
fn bf16_second_pass_catches_false_start_and_fix_joins_never_cuts_script_span() {
    let f = Fixture::new();
    let original = setup(&f);
    let path = decoder(&f);
    let report = verify(&f, &path, &["verify", "--no-retakes", "--script-diff"]);
    let diff = &report["script_diff"];
    assert_eq!(diff["script_words"], 5, "{report}");
    assert_eq!(diff["passes"][0]["name"], "whole", "{report}");
    assert_eq!(diff["passes"][1]["name"], "chunked", "{report}");
    let findings = diff["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{report}");
    assert_eq!(findings[0]["heard"][0]["word"], "feature", "{report}");
    assert_eq!(findings[0]["passes"], serde_json::json!(["chunked"]), "whole pass intentionally misses this false start");
    assert!(findings[0]["exact_following_duplicate"].as_bool().unwrap(), "{report}");
    assert!(report["findings"].as_array().unwrap().iter().any(|finding| {
        finding["message"].as_str().unwrap().contains("script diff")
            && finding["severity"] == "warning"
            && finding["message"].as_str().unwrap().contains("proposed cut")
    }), "{report}");

    let fixed = verify(&f, &path, &["verify", "--no-retakes", "--fix-joins", "--script-diff"]);
    assert_eq!(fixed["script_diff"]["findings"].as_array().unwrap().len(), 1, "{fixed}");
    assert_eq!(Project::load(&f.project).unwrap(), original, "script-diff spans are report-only, even with --fix-joins");
}

#[test]
fn bf16_skips_clearly_when_no_timed_caption_words_exist() {
    let f = Fixture::new();
    let mut p = setup(&f);
    if let Content::Caption { words, .. } = &mut p.tracks[1].items[0].content { words.clear(); }
    p.save(&f.project).unwrap();
    let system_path = std::env::var_os("PATH").unwrap();
    let report = verify(&f, &system_path, &["verify", "--no-retakes", "--script-diff"]);
    assert!(report["script_diff"]["skipped"].as_str().unwrap().contains("no timed caption words"), "{report}");
    assert!(!f.path("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin").exists());
    assert!(!f.path("bin/whisper-cli").exists());
}

#[test]
fn bf16_unions_a_leading_false_start_found_only_by_whole_pass() {
    let f = Fixture::new();
    setup(&f);
    let path = decoder(&f);
    let report = verify_leading(&f, &path, &["verify", "--no-retakes", "--script-diff"]);
    let findings = report["script_diff"]["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{report}");
    assert_eq!(findings[0]["heard"][0]["word"], "Split", "{report}");
    assert_eq!(findings[0]["passes"], serde_json::json!(["whole"]), "chunked pass intentionally misses it");
    assert!(!findings[0]["exact_following_duplicate"].as_bool().unwrap(), "{report}");
    assert!(findings[0]["proposed_cut"]["start"].as_f64().unwrap() < 0.02, "leading false start keeps its original timeline time: {report}");
}

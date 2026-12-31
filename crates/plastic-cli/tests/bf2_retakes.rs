#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Canvas, Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use support::{Scratch, parse_json, passed};

struct Edit {
    root: Scratch,
    path: PathBuf,
}

impl Edit {
    fn new(skipped: bool) -> Self {
        let root = Scratch::new();
        let file = |name: &str| root.0.join(name);
        for name in ["home", "library", "bin"] {
            fs::create_dir(file(name)).unwrap();
        }
        let model = file("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin");
        fs::create_dir_all(model.parent().unwrap()).unwrap();
        fs::write(model, b"offline recognizer fixture").unwrap();
        let cmd = |name: &str| {
            let mut cmd = Command::new(name);
            cmd.env("HOME", file("home")).env("PLASTIC_LIBRARY", file("library")).env("TMPDIR", &root.0);
            cmd
        };
        passed(cmd("say").args(["-v", "Samantha", "-r", "240", "-o"])
            .arg(file("phrase.aiff")).arg("Then the goal.").output().unwrap());
        passed(cmd("say").args(["-v", "Samantha", "-r", "240", "-o"])
            .arg(file("aside.aiff")).arg("A separate line.").output().unwrap());
        let (filter, right_source, right_len) = if skipped {
            // Two candidates in the skipped span. Only the last can win.
            ("[0:a]asplit=3[a][b][c];[a]adelay=350[a0];[b]adelay=2250[b0];[c]adelay=4400[c0];[1:a]adelay=6200[d0];aevalsrc=0.007:s=48000:d=8[floor];[a0][b0][c0][d0][floor]amix=5:normalize=0,apad",
                6000, 1500)
        } else {
            ("[0:a]asplit=2[a][b];[a]adelay=350[a0];[b]adelay=2550[b0];[a0][b0]amix=2:normalize=0,apad",
                2200, 2000)
        };
        passed(cmd("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(file("phrase.aiff"))
            .arg("-i").arg(file("aside.aiff")).args(["-filter_complex", filter, "-ac", "1",
                "-ar", "48000", "-t", "8"]).arg(file("voice.wav")).output().unwrap());
        // Model the observed decoder failure: a long pass yields one copy, while
        // each independently decoded short interval includes its own spoken take.
        fs::write(file("bin/whisper-cli"), r#"#!/bin/bash
set -euo pipefail
trap 'echo "fixture recognizer failed on line $LINENO" >&2' ERR
if [[ "${BF2_REJECT_WINDOW_READ:-}" == "1" ]]; then exit 7; fi
phrase() {
    printf '{"text":"Then","offsets":{"from":%s,"to":%s}},{"text":"the","offsets":{"from":%s,"to":%s}},{"text":"goal","offsets":{"from":%s,"to":%s}}' "$1" "$(($1 + 180))" "$(($1 + 180))" "$(($1 + 350))" "$(($1 + 350))" "$(($1 + 900))"
}
while (( $# )); do
  case "$1" in
    -m|-l|-ml|--max-context|--entropy-thold|--logprob-thold|--no-speech-thold|--temperature|--temperature-inc)
      shift ;;
    -f) ;;
    -of) whole=$2; shift ;;
    *.wav)
      samples=$(ffprobe -v error -select_streams a:0 -show_entries stream=duration_ts -of csv=p=0 "$1")
      case "$samples" in
        32000) words=$(phrase 350) ;;
        64000) words="$(phrase 250),$(phrase 2400)" ;;
        32800) words=$(phrase 350) ;; # The whole source, without its pauses.
        24000) words='{"text":"aside","offsets":{"from":200,"to":1000}}' ;;
        *) echo "unexpected recognizer window: $samples samples" >&2; exit 9 ;;
      esac
      printf '{"result":{"language":"en"},"transcription":[%s]}\n' "$words" > "$1.json"
      echo "$samples" >> "${0%/*}/pieces.log"
      last=$1 ;;
    -sow|-ojf|-np|--suppress-nst) ;;
    *) echo "unexpected recognizer arg: $1" >&2; exit 9 ;;
  esac
  shift
done
if [[ -n "${whole:-}" ]]; then cp "$last.json" "$whole.json"; fi
"#).unwrap();
        fs::set_permissions(file("bin/whisper-cli"), fs::Permissions::from_mode(0o755)).unwrap();
        let item = |id: &str, start, end, src_in| Item {
            id: id.into(), name: id.into(), start: Time::from_millis(start), end: Time::from_millis(end),
            content: Content::Audio { media: "voice".into(), src_in: Time::from_millis(src_in),
                gain: Gain::UNITY, speed: Default::default() },
            hidden: false, z_index: 0.0, unsupported: Default::default(),
        };
        let path = file("library/edit.plastic");
        Project {
            id: "p".into(), name: "Retakes".into(), canvas: Canvas {
                width: 32, height: 32, fps: 30, sample_rate: 48_000,
            },
            media: [("voice".into(), Media { name: "voice".into(), path: file("voice.wav"),
                kind: MediaKind::Audio { duration: Time::from_millis(8000) } })].into(),
            tracks: vec![Track {
                id: "dialogue".into(), name: "Dialogue".into(), kind: TrackKind::Audio,
                items: vec![item("earlier", 0, 2000, 0), item("right", 2000, 2000 + right_len, right_source)],
                visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
            }],
            provenance: None, markers: Vec::new(),
        }.save(&path).unwrap();
        fs::write(path.join("transcript.json"), serde_json::to_vec(&json!([
            {"text":"Then","start":0.35,"end":0.55,"media":"voice","src":[0.35,0.55]},
            {"text":"the","start":0.55,"end":0.7,"media":"voice","src":[0.55,0.7]},
            {"text":"goal.","start":0.7,"end":1.2,"media":"voice","src":[0.7,1.2]}
        ])).unwrap()).unwrap();
        Self { root, path }
    }

    fn cli(&self, command: &str, args: &[&str], cache_only: bool) -> Value {
        self.run(&[command], args, cache_only)
    }

    fn run(&self, command: &[&str], args: &[&str], cache_only: bool) -> Value {
        let path = std::env::join_paths(std::iter::once(self.root.0.join("bin")).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        )).unwrap();
        let executable = std::env::var_os("PLASTIC_BF2_TEST_BIN")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_plastic").into());
        parse_json(&passed(Command::new(executable)
            .env("HOME", self.root.0.join("home")).env("PLASTIC_LIBRARY", self.root.0.join("library"))
            .env("TMPDIR", &self.root.0).env("PATH", path)
            .env("BF2_REJECT_WINDOW_READ", if cache_only { "1" } else { "0" })
            .arg("--json").args(command).arg(&self.path).args(args).output().unwrap()))
    }

    fn saved(&self) -> Project {
        Project::load(&self.path).unwrap()
    }
}

fn duplicate_findings(report: &Value) -> Vec<&str> {
    report["findings"].as_array().unwrap().iter().filter_map(|f| f["message"].as_str())
        // PR #144 labels a repeat the viewer hears "duplicate at join" and a skipped later take
        // "later take available"; both are retake findings.
        .filter(|m| m.contains("duplicate at join") || m.contains("later take available")).collect()
}

#[test]
fn bf2_finds_the_lost_repeat_and_keeps_the_right_take() {
    let edit = Edit::new(false);
    let before = edit.saved();
    let transcript = fs::read(edit.path.join("transcript.json")).unwrap();
    let verify = edit.cli("verify", &[], false);
    let findings = duplicate_findings(&verify);
    assert_eq!(findings.len(), 1, "{verify}");
    assert!(findings[0].contains("\"Then the goal\" in voice at 0.350"));
    assert!(findings[0].contains("last take voice at 2.550"));
    let args = ["--retakes", "--min-silence", "20"];
    let dry = edit.cli("jumpcut", &[&args[..], &["--dry-run"]].concat(), true);
    assert_eq!(dry["retake_check_errors"], json!({}), "{dry}");
    assert_eq!(dry["retake_choices"][0]["status"], "cut", "{dry}");
    assert_eq!(dry["retake_choices"][0]["take"]["evidence"], "across_join");
    assert_eq!(edit.saved(), before);
    let applied = edit.cli("jumpcut", &args, true);
    assert_eq!(applied["cuts"], dry["cuts"]);
    let after = edit.saved();
    assert_eq!(after.tracks[0].items.last().unwrap().content.sound().unwrap().1, Time::from_millis(2200));
    assert!(after.duration().secs() < 2.5);
    assert!(duplicate_findings(&edit.cli("verify", &[], false)).is_empty());
    assert_eq!(fs::read(edit.path.join("transcript.json")).unwrap(), transcript);
    edit.cli("undo", &[], false);
    assert_eq!(edit.saved(), before);
}

#[test]
fn bf2_retakes_leave_an_overlapping_speaker_intact() {
    let edit = Edit::new(false);
    let mut before = edit.saved();
    let aside = edit.root.0.join("aside.wav");
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"])
        .arg(edit.root.0.join("aside.aiff"))
        .args(["-af", "apad", "-ac", "1", "-ar", "48000", "-t", "1"])
        .arg(&aside).output().unwrap());
    before.media.insert("aside".into(), Media {
        name: "Second speaker".into(), path: aside,
        kind: MediaKind::Audio { duration: Time::from_millis(1000) },
    });
    let mut track = before.tracks[0].clone();
    track.id = "aside-track".into();
    track.name = "Second speaker".into();
    track.items = vec![Item {
        id: "aside".into(), name: "Second speaker".into(),
        start: Time::from_millis(850), end: Time::from_millis(1850),
        content: Content::Audio { media: "aside".into(), src_in: Time::ZERO,
            gain: Gain::UNITY, speed: Default::default() },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }];
    before.tracks.push(track);
    before.save(&edit.path).unwrap();

    let args = ["--retakes", "--min-silence", "20"];
    let dry = edit.cli("jumpcut", &[&args[..], &["--dry-run"]].concat(), false);
    assert_eq!(edit.saved(), before, "dry-run wrote to the timeline");
    let applied = edit.cli("jumpcut", &args, true);
    let after = edit.saved();
    assert_eq!(after.tracks[1].items, before.tracks[1].items, "{applied}");
    assert_eq!(after, before, "{applied}");
    assert_eq!(applied["retake_choices"], dry["retake_choices"]);
    assert_eq!(applied["retake_choices"][0]["status"], "kept", "{applied}");
    assert_eq!(applied["cuts"], json!([]));
}

#[test]
fn bf2_selects_the_latest_complete_take_in_a_forward_gap() {
    let edit = Edit::new(true);
    let verify = edit.cli("verify", &[], false);
    let findings = duplicate_findings(&verify);
    assert_eq!(findings.len(), 1, "{verify}");
    assert!(findings[0].contains("last take voice at 4.400"), "{verify}");
    assert!(findings[0].contains("in the skipped source"), "{verify}");
    let before = edit.saved();
    let dry = edit.cli("jumpcut", &["--retakes", "--min-silence", "20", "--dry-run"], true);
    let choice = &dry["retake_choices"][0];
    assert_eq!(choice["status"], "replace", "{dry}");
    assert_eq!(choice["take"]["evidence"], "skipped_source");
    assert_eq!(edit.saved(), before);
    let applied = edit.cli("jumpcut", &["--retakes", "--min-silence", "20"], true);
    assert_eq!(applied["retake_choices"], dry["retake_choices"]);
    let after = edit.saved();
    let voice = &after.tracks[0].items;
    assert_eq!(voice.len(), 3, "{after:?}");
    assert_eq!(voice[0].content.sound().unwrap().1, Time::ZERO);
    assert!(voice[1].content.sound().unwrap().1.secs() > 4.2);
    assert_eq!(voice[2].content.sound().unwrap().1, Time::from_millis(6000));
    assert_eq!(voice[1].end, voice[2].start);
    assert!(after.duration() < before.duration());
    edit.cli("undo", &[], false);
    assert_eq!(edit.saved(), before);
}

#[test]
fn a_longer_context_is_read_only_after_the_skipped_source_repeats_words() {
    let edit = Edit::new(true);
    let check = |gap_end| {
        let mut project = edit.saved();
        let [earlier, right] = &mut project.tracks[0].items[..] else { panic!("expected two clips") };
        earlier.end = Time::from_millis(4000);
        right.start = Time::from_millis(4000);
        right.end = Time::from_millis(5500);
        let Content::Audio { src_in, .. } = &mut right.content else { panic!("expected sound") };
        *src_in = Time::from_millis(gap_end);
        project.save(&edit.path).unwrap();
        let _ = fs::remove_file(edit.root.0.join("bin/pieces.log"));
        let findings = duplicate_findings(&edit.cli("verify", &[], false)).len();
        let pieces = fs::read_to_string(edit.root.0.join("bin/pieces.log")).unwrap();
        (findings, pieces.lines().any(|samples| samples == "64000"))
    };
    // The skipped second and a half holds other words, so four seconds of context cannot matter.
    assert_eq!(check(5500), (0, false));
    assert_eq!(check(6000), (1, true));
}

#[test]
fn a_copied_source_keeps_its_transcribed_windows_and_language() {
    let edit = Edit::new(false);
    let voice = edit.root.0.join("voice.wav");
    edit.run(&["audio", "transcribe"], &["voice"], false);
    let first = edit.cli("verify", &[], false);
    assert_eq!(duplicate_findings(&first).len(), 1, "{first}");
    let copy = edit.root.0.join("copy.wav");
    fs::write(&copy, fs::read(&voice).unwrap()).unwrap();
    fs::rename(&copy, &voice).unwrap();
    assert_eq!(edit.cli("verify", &[], true), first);

    // Other sound in a file of the same length is not the same source.
    let mut bytes = fs::read(&voice).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&voice, bytes).unwrap();
    let changed = edit.cli("verify", &[], true).to_string();
    assert!(changed.contains("could not check retakes"), "{changed}");
}

#[test]
fn unreadable_right_source_is_still_reported_when_left_cannot_repeat() {
    let edit = Edit::new(true);
    let right = edit.root.0.join("right.wav");
    fs::copy(edit.root.0.join("voice.wav"), &right).unwrap();
    fs::set_permissions(&right, fs::Permissions::from_mode(0o000)).unwrap();
    let mut project = edit.saved();
    project.media.insert("right".into(), Media {
        name: "right".into(), path: right.clone(),
        kind: MediaKind::Audio { duration: Time::from_millis(8000) },
    });
    let [left, next] = &mut project.tracks[0].items[..] else { panic!("expected two clips") };
    // 1.5 s (24000 samples) yields only one word ("aside"), so left cannot repeat.
    left.end = Time::from_millis(1500);
    next.start = Time::from_millis(1500);
    next.end = Time::from_millis(3000);
    let Content::Audio { media, src_in, .. } = &mut next.content else { panic!("expected sound") };
    *media = "right".into();
    *src_in = Time::ZERO;
    project.save(&edit.path).unwrap();

    let report = edit.cli("verify", &[], false).to_string();
    fs::set_permissions(&right, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(report.contains("could not check retakes for right"), "{report}");
}

#[test]
fn read_only_project_does_not_transcribe_skipped_window_twice() {
    let edit = Edit::new(true);
    let mut project = edit.saved();
    let [earlier, right] = &mut project.tracks[0].items[..] else { panic!("expected two clips") };
    earlier.end = Time::from_millis(4000);
    right.start = Time::from_millis(4000);
    right.end = Time::from_millis(5500);
    let Content::Audio { src_in, .. } = &mut right.content else { panic!("expected sound") };
    *src_in = Time::from_millis(6000);
    project.save(&edit.path).unwrap();

    fs::set_permissions(&edit.path, fs::Permissions::from_mode(0o555)).unwrap();
    let _ = fs::remove_file(edit.root.0.join("bin/pieces.log"));
    let report = edit.cli("verify", &[], false);
    fs::set_permissions(&edit.path, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(duplicate_findings(&report).len(), 1, "{report}");
    let pieces = fs::read_to_string(edit.root.0.join("bin/pieces.log")).unwrap();
    // 2s left_window (32000), 2s skipped (32000), 1.5s right_window (24000), 4s left_context (64000).
    let counts = pieces.lines().count();
    assert_eq!(counts, 4, "expected 4 window reads without duplicating skipped: {pieces}");
}

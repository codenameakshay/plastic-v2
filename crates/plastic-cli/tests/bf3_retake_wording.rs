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

type Word = (&'static str, u32, u32);

const PAUSE_PLAYED: &[Word] = &[
    ("Run", 960, 1250), ("them", 1260, 1570), ("at", 1580, 1810),
    ("the", 1830, 1960), ("same", 1980, 2250), ("time", 2260, 2630),
    ("2a", 2720, 2990), ("and", 3020, 3210), ("2b.", 3230, 3690),
];
const PAUSE_LATER: &[Word] = &[
    ("Run", 4960, 5240), ("them", 5250, 5470), ("at", 5480, 5600),
    ("the", 5620, 5750), ("same", 5760, 6010), ("time", 6020, 6290),
    ("2a", 6300, 6650), ("and", 9050, 9290), ("2b.", 9300, 9750),
];
const WORDING_PLAYED: &[Word] = &[
    ("And", 430, 680), ("the", 690, 810), ("big", 820, 1010), ("one,", 1020, 1270),
    ("one", 1700, 1850), ("owner", 1860, 2130), ("per", 2140, 2390), ("file.", 2400, 2970),
];
const WORDING_LATER: &[Word] = &[
    ("Let", 4000, 4180), ("me", 4190, 4260), ("explain", 4270, 4700),
    ("one", 4710, 4900), ("owner", 4910, 5150), ("per", 5160, 5330), ("file.", 5340, 5650),
    ("Let", 6510, 6700), ("me", 6710, 6820), ("explain", 6830, 7200),
    ("one", 7210, 7370), ("owner", 7380, 7630), ("per", 7640, 7790), ("file.", 7800, 8240),
];
const SHORT_PLAYED: &[Word] = &[("Then", 350, 530), ("the", 530, 700), ("goal.", 700, 1250)];
const SHORT_AUDIBLE: &[Word] = &[("Then", 2550, 2730), ("the", 2730, 2900), ("goal.", 2900, 3450)];
const SHORT_LATER: &[Word] = &[
    ("Then", 2250, 2430), ("the", 2430, 2600), ("goal.", 2600, 3150),
    ("Then", 4400, 4580), ("the", 4580, 4750), ("goal.", 5750, 6300),
];

struct Edit {
    root: Scratch,
    path: PathBuf,
}

impl Edit {
    fn new(kept: (u32, u32), right: u32, played: &[Word], skipped: &[Word], next: &[Word]) -> Self {
        let root = Scratch::new();
        let file = |name: &str| root.0.join(name);
        for name in ["home", "library", "bin", "recognitions"] {
            fs::create_dir(file(name)).unwrap();
        }
        let model = file("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin");
        fs::create_dir_all(model.parent().unwrap()).unwrap();
        fs::write(model, b"synthetic recognizer fixture").unwrap();

        // Give the audio checks real, deterministic signal: a quiet floor and speech bursts
        // at the word timings. The floor also keeps the decoder's input clock uncompressed.
        let voice = file("voice.wav");
        let (sample_rate, duration) = (48_000u32, 13_000u32);
        let samples = duration * (sample_rate / 1000);
        let bytes = samples * 2;
        let mut wav = Vec::with_capacity(44 + bytes as usize);
        wav.extend(b"RIFF");
        wav.extend((bytes + 36).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(sample_rate.to_le_bytes());
        wav.extend((sample_rate * 2).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(bytes.to_le_bytes());
        let spoken: Vec<_> = [played, skipped, next].concat();
        for i in 0..samples {
            let ms = i / (sample_rate / 1000);
            let amplitude = if spoken.iter().any(|&(_, a, b)| a <= ms && ms < b) { 6800.0 } else { 0.0 };
            let sample = 230.0 + amplitude * (f64::from(i) * std::f64::consts::TAU / 192.0).sin();
            wav.extend((sample as i16).to_le_bytes());
        }
        fs::write(&voice, wav).unwrap();

        let windows = [
            (kept.0.max(kept.1.saturating_sub(2000)), kept.1, played),
            (kept.0, kept.1, played),
            (kept.1, right, skipped),
            (right, right + 1500, next),
        ];
        for (from, to, words) in windows {
            let tokens: Vec<_> = words.iter().filter(|&&(_, _, end)| end > from)
                .map(|&(word, a, b)| json!({"text":word,"offsets":{"from":a.max(from)-from,"to":b-from}}))
                .collect();
            fs::write(file(&format!("recognitions/{}.json", (to - from).max(250) * 16)),
                serde_json::to_vec(&json!({"result":{"language":"en"},"transcription":tokens})).unwrap()).unwrap();
        }
        fs::write(file("bin/whisper-cli"), r#"#!/bin/bash
set -euo pipefail
trap 'echo "fixture recognizer failed on line $LINENO" >&2' ERR
for input in "$@"; do
    case "$input" in
        *.wav)
            samples=$(ffprobe -v error -select_streams a:0 -show_entries stream=duration_ts -of csv=p=0 "$input")
            cp "$BF3_RECOGNITIONS/$samples.json" "$input.json"
            ;;
    esac
done
"#).unwrap();
        fs::set_permissions(file("bin/whisper-cli"), fs::Permissions::from_mode(0o755)).unwrap();
        let item = |id: &str, start, end, src_in| Item {
            id: id.into(), name: id.into(), start: time(start), end: time(end),
            content: Content::Audio { media: "voice".into(), src_in: time(src_in),
                gain: Gain::UNITY, speed: Default::default() },
            hidden: false, z_index: 0.0, unsupported: Default::default(),
        };
        let path = file("library/edit.plastic");
        let join = kept.1 - kept.0;
        Project {
            id: "p".into(), name: "Retake wording".into(), canvas: Canvas {
                width: 32, height: 32, fps: 30, sample_rate,
            },
            media: [("voice".into(), Media { name: "voice".into(), path: voice,
                kind: MediaKind::Audio { duration: time(duration) } })].into(),
            tracks: vec![Track {
                id: "dialogue".into(), name: "Dialogue".into(), kind: TrackKind::Audio,
                items: vec![item("played", 0, join, kept.0), item("right", join, join + 1500, right)],
                visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
            }],
            provenance: None, markers: Vec::new(),
        }.save(&path).unwrap();
        // Model the long transcript containing only the take that was kept.
        let transcript: Vec<_> = played.iter().map(|&(word, a, b)| json!({
            "text": word, "start": time(a - kept.0).secs(), "end": time(b - kept.0).secs(),
            "media": "voice", "src": [time(a).secs(), time(b).secs()],
        })).collect();
        fs::write(path.join("transcript.json"), serde_json::to_vec(&transcript).unwrap()).unwrap();
        Self { root, path }
    }

    fn cli(&self, args: &[&str]) -> Value {
        let path = std::env::join_paths(std::iter::once(self.root.0.join("bin")).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        )).unwrap();
        let executable = std::env::var_os("PLASTIC_BF3_TEST_BIN")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_plastic").into());
        parse_json(&passed(Command::new(executable)
            .env("HOME", self.root.0.join("home")).env("PLASTIC_LIBRARY", self.root.0.join("library"))
            .env("TMPDIR", &self.root.0).env("PATH", path)
            .env("BF3_RECOGNITIONS", self.root.0.join("recognitions"))
            .args(args).arg(&self.path).arg("--json").output().unwrap()))
    }

    fn saved(&self) -> Project {
        Project::load(&self.path).unwrap()
    }

    fn assert_keeps_played_take(&self, evidence: &[&str]) {
        let before = self.saved();
        let transcript = fs::read(self.path.join("transcript.json")).unwrap();
        let verify = self.cli(&["verify"]);
        let findings = retake_findings(&verify);
        assert_eq!(findings.len(), 1, "{verify}");
        assert!(findings[0].starts_with("later take available at "), "{verify}");
        for expected in evidence {
            assert!(findings[0].contains(expected), "{verify}");
        }
        let dry = self.cli(&["jumpcut", "--retakes", "--min-silence", "20", "--dry-run"]);
        assert_eq!(dry["retake_check_errors"], json!({}), "{dry}");
        let choices = dry["retake_choices"].as_array().unwrap();
        assert_eq!(choices.len(), 1, "{dry}");
        let choice = &choices[0];
        assert_eq!(choice["finding"], "later take available", "{dry}");
        assert_eq!(choice["status"], "kept", "{dry}");
        let reason = choice["reason"].as_str().unwrap();
        for expected in evidence {
            assert!(reason.contains(expected), "{dry}");
        }
        assert_eq!(dry["cuts"], json!([]), "{dry}");
        assert_eq!(self.saved(), before);
        let applied = self.cli(&["jumpcut", "--retakes", "--min-silence", "20"]);
        assert_eq!(applied["retake_choices"], dry["retake_choices"], "{applied}");
        assert_eq!(applied["cuts"], json!([]), "{applied}");
        assert_eq!(self.saved(), before);
        assert_eq!(fs::read(self.path.join("transcript.json")).unwrap(), transcript);
    }
}

fn time(ms: u32) -> Time {
    Time::from_millis(ms.into())
}

fn retake_findings(report: &Value) -> Vec<&str> {
    report["findings"].as_array().unwrap().iter().filter_map(|f| f["message"].as_str())
        .filter(|m| m.contains("duplicate at join") || m.contains("later take available")).collect()
}

#[test]
fn bf3_later_take_with_internal_pause_keeps_the_played_take() {
    // The 279.447s join in Run the Kitchen, with the recording clock offset by 1209s.
    let edit = Edit::new((940, 3980), 10600, PAUSE_PLAYED, PAUSE_LATER, &[]);
    edit.assert_keeps_played_take(&["2.400s internal pause", "6.650–9.050s", "between \"2a\" and \"and\""]);
}

#[test]
fn bf3_later_take_with_different_intro_keeps_the_played_take() {
    // The 388.049s join in Run the Kitchen, with the recording clock offset by 1518s.
    let edit = Edit::new((400, 3400), 9800, WORDING_PLAYED, WORDING_LATER, &[]);
    edit.assert_keeps_played_take(&["different wording", "\"And the big one,\"", "\"Let me explain\""]);
}

#[test]
fn bf3_both_played_copies_are_a_duplicate_at_the_join() {
    let edit = Edit::new((0, 2000), 2200, SHORT_PLAYED, &[], SHORT_AUDIBLE);
    let verify = edit.cli(&["verify"]);
    let findings = retake_findings(&verify);
    assert_eq!(findings.len(), 1, "{verify}");
    assert!(findings[0].contains("duplicate at join 2.000s"), "{verify}");
    assert!(findings[0].contains("0.350–1.250s"), "{verify}");
    assert!(findings[0].contains("2.550–3.450s"), "{verify}");
    let applied = edit.cli(&["jumpcut", "--retakes", "--min-silence", "20"]);
    assert_eq!(applied["retake_choices"][0]["finding"], "duplicate at join", "{applied}");
    assert_eq!(applied["retake_choices"][0]["status"], "cut", "{applied}");
    let saved = edit.saved();
    let voice = &saved.tracks[0].items;
    assert_eq!(voice.last().unwrap().content.sound().unwrap().1, time(2200));
    assert!(voice[..voice.len() - 1].iter().all(|item| item.end <= time(350)), "{saved:?}");
}

#[test]
fn bf3_latest_same_wording_with_a_one_second_pause_can_replace() {
    let edit = Edit::new((0, 2000), 7100, SHORT_PLAYED, SHORT_LATER, &[]);
    let before = edit.saved();
    let verify = edit.cli(&["verify"]);
    let findings = retake_findings(&verify);
    assert_eq!(findings.len(), 1, "{verify}");
    assert!(findings[0].starts_with("later take available at "), "{verify}");
    assert!(findings[0].contains("4.400–6.300s"), "{verify}");
    assert!(!findings[0].contains("internal pause"), "{verify}");
    let applied = edit.cli(&["jumpcut", "--retakes", "--min-silence", "20"]);
    let choice = &applied["retake_choices"][0];
    assert_eq!(choice["finding"], "later take available", "{applied}");
    assert_eq!(choice["status"], "replace", "{applied}");
    let saved = edit.saved();
    assert_ne!(saved, before);
    assert!(saved.tracks[0].items.iter().any(|item|
        (4.15..=4.4).contains(&item.content.sound().unwrap().1.secs())), "{saved:?}");
}

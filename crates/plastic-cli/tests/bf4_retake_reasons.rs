#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Canvas, Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use support::{Scratch, parse_json, passed};

type Word = (&'static str, u32, u32);

fn time(ms: u32) -> Time {
    Time::from_millis(ms.into())
}

fn write_wav(path: &Path, words: &[Word]) {
    const RATE: u32 = 16_000;
    let samples = 13_500 * (RATE / 1000);
    let bytes = samples * 2;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend(b"RIFF");
    wav.extend((bytes + 36).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(bytes.to_le_bytes());
    for i in 0..samples {
        let ms = i / (RATE / 1000);
        // The quiet floor retains source time in Whisper's input, but is below the silence detector.
        let sample: i16 = if !words.iter().any(|&(_, a, b)| a <= ms && ms < b) {
            230
        } else if i % 64 < 32 {
            6_800
        } else {
            -6_800
        };
        wav.extend(sample.to_le_bytes());
    }
    fs::write(path, wav).unwrap();
}

fn reasons(played: &[Word], audio: &[Word], decoded: &[Word], probes: &[(u32, u32, &[Word])]) -> (String, Value) {
    let root = Scratch::new();
    let file = |name: &str| root.0.join(name);
    for name in ["home", "library", "bin", "recognitions"] {
        fs::create_dir(file(name)).unwrap();
    }
    let model = file("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin");
    fs::create_dir_all(model.parent().unwrap()).unwrap();
    fs::write(model, b"synthetic recognizer fixture").unwrap();
    let voice = file("voice.wav");
    write_wav(&voice, &[played, audio].concat());
    let recognition = |from, to, words: &[Word]| {
        let tokens: Vec<_> = words.iter().filter(|&&(_, _, end)| end > from)
            .map(|&(text, a, b)| json!({"text": text, "offsets": {"from": a.max(from) - from, "to": b - from}}))
            .collect();
        fs::write(file(&format!("recognitions/{}.json", (to - from) * 16)),
            serde_json::to_vec(&json!({"result": {"language": "en"}, "transcription": tokens})).unwrap()).unwrap();
    };
    recognition(0, 3000, played);
    recognition(1000, 3000, played);
    recognition(3000, 12000, decoded);
    recognition(12000, 13500, &[]);
    for &(from, to, words) in probes {
        recognition(from, to, words);
    }
    let whisper = file("bin/whisper-cli");
    fs::write(&whisper, r#"#!/bin/bash
set -euo pipefail
trap 'echo "fixture recognizer failed on line $LINENO" >&2' ERR
for input in "$@"; do
    case "$input" in
        *.wav)
            samples=$(ffprobe -v error -select_streams a:0 -show_entries stream=duration_ts -of csv=p=0 "$input")
            cp "$BF4_RECOGNITIONS/$samples.json" "$input.json"
            ;;
    esac
done
"#).unwrap();
    fs::set_permissions(&whisper, fs::Permissions::from_mode(0o755)).unwrap();
    let item = |id: &str, start, end, src_in| Item {
        id: id.into(), name: id.into(), start: time(start), end: time(end),
        content: Content::Audio { media: "voice".into(), src_in: time(src_in),
            gain: Gain::UNITY, speed: Default::default() },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    };
    let project = file("library/edit.plastic");
    let original = Project {
        id: "p".into(), name: "Retake reason drift".into(),
        canvas: Canvas { width: 32, height: 32, fps: 30, sample_rate: 16_000 },
        media: [("voice".into(), Media { name: "voice".into(), path: voice,
            kind: MediaKind::Audio { duration: time(13_500) } })].into(),
        tracks: vec![Track {
            id: "dialogue".into(), name: "Dialogue".into(), kind: TrackKind::Audio,
            items: vec![item("played", 0, 3000, 0), item("right", 3000, 4500, 12000)],
            visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
        }],
        provenance: None, markers: Vec::new(),
    };
    original.save(&project).unwrap();
    let transcript: Vec<_> = played.iter().map(|&(text, from, to)| json!({
        "text": text, "start": time(from).secs(), "end": time(to).secs(),
        "media": "voice", "src": [time(from).secs(), time(to).secs()],
    })).collect();
    fs::write(project.join("transcript.json"), serde_json::to_vec(&transcript).unwrap()).unwrap();
    let path = std::env::join_paths(std::iter::once(file("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap();
    let executable = std::env::var_os("PLASTIC_BF4_TEST_BIN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_plastic").into());
    let cli = |args: &[&str]| parse_json(&passed(Command::new(&executable)
        .env("HOME", file("home")).env("PLASTIC_LIBRARY", file("library"))
        .env("TMPDIR", &root.0).env("PATH", &path).env("BF4_RECOGNITIONS", file("recognitions"))
        .args(args).arg(&project).arg("--json").output().unwrap()));
    let verify = cli(&["verify"]);
    let findings: Vec<_> = verify["findings"].as_array().unwrap().iter()
        .filter_map(|f| f["message"].as_str())
        .filter(|m| m.contains("duplicate at join") || m.contains("later take available")).collect();
    assert_eq!(findings.len(), 1, "{verify}");
    assert!(findings[0].starts_with("later take available at 3.000s"), "{verify}");
    let dry = cli(&["jumpcut", "--retakes", "--min-silence", "20", "--dry-run"]);
    assert_eq!(dry["retake_check_errors"], json!({}), "{dry}");
    let choices = dry["retake_choices"].as_array().unwrap();
    assert_eq!(choices.len(), 1, "{dry}");
    assert_eq!(choices[0]["finding"], "later take available", "{dry}");
    assert_eq!(Project::load(&project).unwrap(), original);
    (findings[0].into(), choices[0].clone())
}

#[test]
fn bf4_later_take_starts_at_the_first_spoken_word_before_the_pause() {
    let played = &[("2a,", 1600, 1840), ("and", 1860, 2000), ("merge.", 2030, 2470)];
    let before_pause = &[("2c,", 5300, 5600), ("2a,", 5620, 5900)];
    let after_pause = &[("and", 8300, 8600), ("merge.", 8650, 9000)];
    let audio = &[before_pause.as_slice(), after_pause].concat();
    let broad = &[("2c,", 5300, 5960), ("2a,", 8250, 8580), ("and", 8580, 8670), ("merge.", 8670, 9000)];
    let (finding, choice) = reasons(played, audio, broad, &[(3650, 6150, before_pause), (8300, 10050, after_pause)]);
    assert!(finding.contains("5.620–9.000s"), "{finding}");
    assert_eq!(choice["take"]["last"]["source_from"], 5.620, "{choice}");
    assert_eq!(choice["status"], "kept", "{choice}");
    let reason = choice["reason"].as_str().unwrap();
    assert!(reason.contains("2.400s internal pause"), "{reason}");
    assert!(reason.contains("5.900–8.300s between \"2a,\" and \"and\""), "{reason}");
    assert!(finding.contains(reason), "{finding}");
}

#[test]
fn bf4_drifted_last_word_does_not_make_trailing_silence_internal() {
    let played = &[("Assign", 1420, 1670), ("one", 1700, 1850), ("owner", 1860, 2130),
        ("per", 2140, 2390), ("file.", 2400, 2770)];
    let before_pause = &[("Explain", 5100, 5650), ("1", 5680, 5910), ("owner", 5930, 6190),
        ("per", 6200, 6430), ("file.", 6440, 6800)];
    let audio = &[before_pause.as_slice(), &[("Next.", 10550, 10930)]].concat();
    let broad = &[("Explain", 5100, 5650), ("1", 5680, 5910), ("owner", 5930, 6190),
        ("per", 6200, 6920), ("file.", 10600, 10940)];
    let (finding, choice) = reasons(played, audio, broad, &[(4550, 7050, before_pause)]);
    assert!(finding.contains("5.100–6.800s"), "{finding}");
    assert!(finding.contains("Explain 1 owner per file."), "{finding}");
    assert_eq!(choice["take"]["last"]["source_to"], 6.800, "{choice}");
    assert_eq!(choice["status"], "kept", "{choice}");
    let reason = choice["reason"].as_str().unwrap();
    assert!(reason.starts_with("different wording:"), "{reason}");
    assert!(!finding.contains("internal pause") && !reason.contains("internal pause"), "{finding}: {reason}");
    assert!(finding.contains(reason), "{finding}");
}

#[test]
fn bf4_wording_comes_first_and_every_internal_pause_is_reported() {
    let played = &[("Review", 1230, 1480), ("one", 1500, 1640), ("owner", 1650, 1980),
        ("per", 2000, 2120), ("long", 2150, 2280), ("file", 2300, 2450), ("now.", 2480, 2700)];
    let later = &[("Compare", 5010, 5320), ("one", 5340, 5490), ("owner", 6820, 7160),
        ("per", 7180, 7320), ("long", 9050, 9230), ("file", 9250, 9490), ("now.", 9510, 9790)];
    let (finding, choice) = reasons(played, later, later, &[]);
    assert_eq!(choice["status"], "kept", "{choice}");
    let reason = choice["reason"].as_str().unwrap();
    assert!(reason.starts_with("different wording: played \"Review\"; later \"Compare\""), "{reason}");
    assert_eq!(reason.matches("internal pause").count(), 2, "{reason}");
    assert!(reason.contains("between \"one\" and \"owner\""), "{reason}");
    assert!(reason.contains("between \"per\" and \"long\""), "{reason}");
    assert!(finding.contains(reason), "{finding}");
}

#[test]
fn bf4_a_real_leading_pause_is_not_added_to_the_take() {
    let played = &[("2a,", 1600, 1840), ("and", 1860, 2000), ("merge.", 2030, 2470)];
    let before_pause = &[("2a.", 5300, 5900)];
    let after_pause = &[("2a,", 8300, 8550), ("and", 8560, 8670), ("merge.", 8670, 9000)];
    let later = &[before_pause.as_slice(), after_pause].concat();
    let (finding, choice) = reasons(played, later, later, &[(3650, 6150, before_pause), (8300, 10050, after_pause)]);
    assert!(finding.contains("8.300–9.000s"), "{finding}");
    assert!(!finding.contains("internal pause"), "{finding}");
    assert_eq!(choice["status"], "replace", "{choice}");
}

#[test]
fn bf4_a_real_pause_before_the_last_word_still_counts() {
    let played = &[("Assign", 1420, 1670), ("one", 1700, 1850), ("owner", 1860, 2130),
        ("per", 2140, 2390), ("file.", 2400, 2770)];
    let before_pause = &[("Explain", 5100, 5650), ("1", 5680, 5910), ("owner", 5930, 6190),
        ("per", 6200, 6800)];
    let later = &[before_pause.as_slice(), &[("file.", 10550, 10930)]].concat();
    let (finding, choice) = reasons(played, later, later, &[(4550, 7050, before_pause)]);
    assert!(finding.contains("5.100–10.930s"), "{finding}");
    assert_eq!(choice["status"], "kept", "{choice}");
    let reason = choice["reason"].as_str().unwrap();
    assert!(reason.starts_with("different wording:"), "{reason}");
    assert!(reason.contains("3.750s internal pause at source 6.800–10.550s between \"per\" and \"file.\""), "{reason}");
    assert!(finding.contains(reason), "{finding}");
}

#[test]
fn bf5_later_take_starts_at_resumed_speech_not_inside_the_leading_pause() {
    let played = &[("2a,", 1600, 1840), ("and", 1860, 2000), ("merge.", 2030, 2470)];
    let before_pause = &[("2c.", 5300, 5900)];
    let after_pause = &[("2a,", 8300, 8550), ("and", 8560, 8670), ("merge.", 8670, 9000)];
    let audio = &[before_pause.as_slice(), after_pause].concat();
    let broad = &[("2c.", 5300, 5960), ("2a,", 8250, 8550), ("and", 8560, 8670), ("merge.", 8670, 9000)];
    let (finding, choice) = reasons(played, audio, broad, &[(3650, 6150, before_pause), (8300, 10050, after_pause)]);
    assert!(finding.contains("8.300–9.000s"), "{finding}");
    assert!(finding.contains("2.400s pause at source 5.900–8.300s before \"2a,\" (outside the later take)"), "{finding}");
    assert!(!finding.contains("internal pause"), "{finding}");
    assert_eq!(choice["take"]["last"]["source_from"], 8.300, "{choice}");
    assert_eq!(choice["status"], "replace", "{choice}");
}

#[test]
fn bf5_first_word_in_skipped_audio_keeps_the_pause_inside_the_take() {
    let played = &[("2a,", 1600, 1840), ("and", 1860, 2000), ("merge.", 2030, 2470)];
    let before_pause = &[("2a,", 3270, 3460)];
    let after_pause = &[("and", 5850, 6050), ("merge.", 6230, 6600)];
    let audio = &[before_pause.as_slice(), after_pause].concat();
    let broad = &[("2c.", 3260, 3510), ("2a,", 5800, 6050), ("and", 6050, 6220), ("merge.", 6230, 6600)];
    let (finding, choice) = reasons(played, audio, broad,
        &[(1250, 3750, played), (3000, 3750, before_pause), (5850, 7600, after_pause)]);
    assert!(finding.contains("3.270–6.600s"), "{finding}");
    assert!(finding.contains("2.390s internal pause at source 3.460–5.850s between \"2a,\" and \"and\""), "{finding}");
    assert_eq!(choice["take"]["last"]["source_from"], 3.270, "{choice}");
    assert_eq!(choice["status"], "kept", "{choice}");
    assert!(finding.contains(choice["reason"].as_str().unwrap()), "{finding}");
}

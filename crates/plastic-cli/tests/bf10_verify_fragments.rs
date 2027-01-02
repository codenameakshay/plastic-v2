#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Canvas, Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Scratch, parse_json, passed};

fn verify(kind: &str) -> Vec<Value> {
    let root = Scratch::new();
    let file = |name: &str| root.0.join(name);
    for name in ["home", "library", "bin"] {
        fs::create_dir(file(name)).unwrap();
    }
    let model = file("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin");
    fs::create_dir_all(model.parent().unwrap()).unwrap();
    fs::write(model, b"synthetic recognizer fixture").unwrap();

    let (start, end) = match kind {
        "yes" => ("1.23", "1.41"),
        "breath" => ("1.21", "1.41"),
        _ => ("1.00", "1.41"),
    };
    let voice = if kind == "breath" { "2*random(1)-1" } else { "sin(2*PI*440*t)" };
    // Keep the source window clock intact through Whisper's long-pause packing.
    let source = format!(r"0.0006*sin(2*PI*1200*t)+0.25*({voice})*between(t\,{start}\,{end})+0.25*sin(2*PI*400*t)*(between(t\,0.40\,0.65)+between(t\,2.30\,2.65))");
    let context = r"0.0006*sin(2*PI*1200*t)+0.25*sin(2*PI*300*t)*(between(t\,0.25\,0.95)+between(t\,2.05\,2.90))";
    for (media, signal) in [("source", source.as_str()), ("context", context)] {
        passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
            &format!("aevalsrc={signal}:s=48000:d=3.26"), "-c:a", "pcm_f32le"])
            .arg(file(&format!("{media}.wav"))).output().unwrap());
    }

    let whisper = file("bin/whisper-cli");
    fs::write(&whisper, r#"#!/bin/bash
set -euo pipefail
for input in "$@"; do
    case "$input" in
        *.wav)
            samples=$(ffprobe -v error -select_streams a:0 -show_entries stream=duration_ts -of csv=p=0 "$input")
            case "$samples" in
                47360)
                    case "$BF10_SPEECH" in
                        yes) words='{"text":"yes","offsets":{"from":1230,"to":1410}}' ;;
                        breath) words='{"text":"(breath)","offsets":{"from":1180,"to":1410}}' ;;
                        *) words='{"text":"separate","offsets":{"from":1000,"to":1410}}' ;;
                    esac ;;
                52160)
                    # Read the actual edit PCM: it should only have a strong signal here with the short clip present.
                    loud=$(ffmpeg -nostdin -v error -ss 1.55 -i "$input" -t 0.06 -f s16le - | od -An -v -td2 | awk '{for(i=1;i<=NF;i++) if ($i > 2000 || $i < -2000) loud=1} END {print loud+0}')
                    before='{"text":"Day eight.","offsets":{"from":250,"to":950}}'
                    after='{"text":"Next","offsets":{"from":2050,"to":2450}}'
                    case "$BF10_SPEECH:$loud" in
                        fragment:1) words="$before,"'{"text":"rate","offsets":{"from":1510,"to":1730}}'",$after" ;;
                        stitched:1) words="$before,"'{"text":"Then","offsets":{"from":1680,"to":2070}}'",$after" ;;
                        stitched:0) words="$before,"'{"text":"then,","offsets":{"from":1760,"to":2070}}'",$after" ;;
                        *) words="$before,$after" ;;
                    esac ;;
                *) echo "unexpected Whisper window: $samples samples" >&2; exit 1 ;;
            esac
            printf '{"result":{"language":"en"},"transcription":[%s]}\n' "$words" > "$input.json"
            ;;
    esac
done
"#).unwrap();
    fs::set_permissions(&whisper, fs::Permissions::from_mode(0o755)).unwrap();

    let time = Time::from_millis;
    let item = |id: &str, media: &str, start, end, src_in| Item {
        id: id.into(), name: id.into(), start: time(start), end: time(end),
        content: Content::Audio { media: media.into(), src_in: time(src_in), gain: Gain::UNITY, speed: Default::default() },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    };
    let track = |id: &str, item| Track {
        id: id.into(), name: id.into(), kind: TrackKind::Audio, items: vec![item],
        visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
    };
    let project = Project {
        id: "p".into(), name: "Orphan syllable".into(),
        canvas: Canvas { width: 32, height: 32, fps: 30, sample_rate: 48_000 },
        media: ["source", "context"].into_iter().map(|id| (id.into(), Media {
            name: id.into(), path: file(&format!("{id}.wav")), kind: MediaKind::Audio { duration: time(3260) },
        })).collect(),
        tracks: vec![track("cut", item("candidate", "source", 1500, 1760, 1200)),
            track("dialogue", item("background", "context", 0, 3260, 0))],
        provenance: None, markers: Vec::new(),
    };
    let bundle = file("library/edit.plastic");
    project.save(&bundle).unwrap();
    let path = std::env::join_paths(std::iter::once(file("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap();
    let executable = std::env::var_os("PLASTIC_BF10_TEST_BIN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_plastic").into());
    let check = || {
        let output = Command::new(&executable)
            .env("HOME", file("home")).env("PLASTIC_LIBRARY", file("library"))
            .env("TMPDIR", &root.0).env("PATH", &path).env("BF10_SPEECH", kind)
            .args(["verify", "--json"]).arg(&bundle).output().unwrap();
        assert!(!String::from_utf8_lossy(&output.stderr).contains("could not check fragment"), "{output:?}");
        parse_json(&passed(output))
    };
    let report = check();
    // An unchanged edit is not transcribed again.
    fs::write(&whisper, "#!/bin/bash\nexit 7\n").unwrap();
    assert_eq!(check()["findings"], report["findings"]);
    assert_eq!(Project::load(&bundle).unwrap(), project);
    report["findings"].as_array().unwrap().iter().filter(|finding| {
        finding["message"].as_str().unwrap().starts_with("fragment plays part of a word")
    }).cloned().collect()
}

#[test]
fn bf10_reports_an_orphan_syllable() {
    let findings = verify("fragment");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["item"], "candidate");
    assert_eq!(findings[0]["severity"], "warning");
    let fix = findings[0]["fix"].as_str().unwrap();
    assert!(fix.contains("fill from the neighbours' silence") && fix.contains("use the full word from one take"));
}

#[test]
fn bf10_reports_a_word_stitched_from_two_takes_even_with_the_same_text() {
    assert_eq!(verify("stitched").len(), 1);
}

#[test]
fn bf10_keeps_a_short_whole_word() {
    assert!(verify("yes").is_empty());
}

#[test]
fn bf10_ignores_a_loud_breath_without_lexical_evidence() {
    assert!(verify("breath").is_empty());
}

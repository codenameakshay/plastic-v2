use plastic_core::model::{
    Canvas, Content, Gain, Item, Media, MediaKind, Project, Speed, Track, TrackKind,
};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "plastic-joins-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn cli(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        cmd.env("HOME", &self.0).env("TMPDIR", &self.0);
        if std::env::var_os("PLASTIC_CHROME").is_none()
            && let Some(home) = std::env::var_os("HOME")
        {
            let chrome = PathBuf::from(home).join(
                "Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell",
            );
            if chrome.is_file() {
                cmd.env("PLASTIC_CHROME", chrome);
            }
        }
        cmd
    }

    fn report(&self, args: &[&str], project: &Path) -> Value {
        report(
            self.cli()
                .args(args)
                .arg(project)
                .arg("--json")
                .output()
                .unwrap(),
        )
    }

    fn mcp(&self, name: &str, args: Value) -> Value {
        let mut child = self
            .cli()
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":name,"arguments":args}});
        writeln!(child.stdin.take().unwrap(), "{req}").unwrap();
        let reply = report(child.wait_with_output().unwrap());
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn report(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn prompting_habits_obligations_are_workflow_critical() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let critical: Value =
        serde_json::from_slice(&fs::read(root.join("parity/workflow-critical.json")).unwrap())
            .unwrap();
    for (ledger, id) in [
        ("audio-joins", "cli.jumpcut.fillers.energy-crossfade"),
        ("audio-joins", "verify.fix-joins.flagged-only"),
        ("cli", "cli.source.apply.caption-spelling"),
    ] {
        let obligations: Vec<Value> = serde_json::from_slice(
            &fs::read(root.join(format!("parity/obligations/{ledger}.json"))).unwrap(),
        )
        .unwrap();
        assert!(
            obligations.iter().any(|row| row["id"] == id
                && row["status"] != "excluded"
                && row["status"] != "deliberate"
                && row["verifiers"].as_array().is_some_and(|v| !v.is_empty())),
            "{id} must have a parity verifier"
        );
        assert!(
            critical["ids"][id]
                .as_str()
                .is_some_and(|reason| !reason.trim().is_empty()),
            "{id} must count toward workflow-critical parity"
        );
    }
}

fn time(s: f64) -> Time {
    Time::try_from_secs(s).unwrap()
}

fn item(id: &str, start: f64, end: f64, content: Content) -> Item {
    Item {
        id: id.into(),
        name: id.into(),
        start: time(start),
        end: time(end),
        content,
        unsupported: Default::default(),
        hidden: false,
        z_index: 0.0,
    }
}

fn audio(id: &str, start: f64, end: f64, src_in: f64) -> Item {
    item(
        id,
        start,
        end,
        Content::Audio {
            media: "voice".into(),
            src_in: time(src_in),
            gain: Gain::UNITY,
            speed: Speed::default(),
        },
    )
}

fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    Track {
        unsupported: Default::default(),
        id: id.into(),
        name: id.into(),
        kind,
        items,
        visible: true,
        muted: false,
        locked: false,
        solo: false,
    }
}

fn project(path: &Path, seconds: f64, items: Vec<Item>) -> Project {
    Project {
        id: "p".into(),
        name: "Joins".into(),
        canvas: Canvas {
            width: 32,
            height: 32,
            fps: 30,
            sample_rate: 48_000,
        },
        media: [(
            "voice".into(),
            Media {
                name: "voice".into(),
                path: path.to_owned(),
                kind: MediaKind::Audio {
                    duration: time(seconds),
                },
            },
        )]
        .into(),
        tracks: vec![track("audio", TrackKind::Audio, items)],
        provenance: None,
        markers: vec![],
    }
}

fn wav(path: &Path, millis: u32, speech: &[(u32, u32)]) {
    wav_levels(
        path,
        millis,
        &speech
            .iter()
            .map(|&(a, b)| (a, b, 4000))
            .collect::<Vec<_>>(),
    );
}

fn wav_levels(path: &Path, millis: u32, levels: &[(u32, u32, i16)]) {
    wav_channels(path, millis, &[levels]);
}

fn wav_channels(path: &Path, millis: u32, levels: &[&[(u32, u32, i16)]]) {
    wav_with_shape(path, millis, levels, |n| if n % 2 == 0 { 1.0 } else { -1.0 });
}

fn wav_with_shape(
    path: &Path,
    millis: u32,
    levels: &[&[(u32, u32, i16)]],
    shape: impl Fn(u32) -> f64,
) {
    // Each active range has known, constant RMS independent of the sample window.
    let frame_bytes = 2 * levels.len() as u16;
    let size = millis * 48 * u32::from(frame_bytes);
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    bytes.extend((levels.len() as u16).to_le_bytes());
    bytes.extend(48_000_u32.to_le_bytes());
    bytes.extend((48_000 * u32::from(frame_bytes)).to_le_bytes());
    bytes.extend(frame_bytes.to_le_bytes());
    bytes.extend(b"\x10\0data");
    bytes.extend(size.to_le_bytes());
    for n in 0..millis * 48 {
        for channel in levels {
            let peak = channel
                .iter()
                .find(|&&(a, b, _)| a * 48 <= n && n < b * 48)
                .map_or(0, |&(_, _, peak)| peak);
            let s = (f64::from(peak) * shape(n)).round() as i16;
            bytes.extend(s.to_le_bytes());
        }
    }
    fs::write(path, bytes).unwrap();
}

fn transcript(project: &Path, words: &[(&str, f64, f64)]) {
    let words: Vec<_> = words
        .iter()
        .map(|&(text, a, b)| {
            json!({
                "media": "voice", "text": text, "start": a, "end": b, "src": [a, b]
            })
        })
        .collect();
    fs::write(
        project.join("transcript.json"),
        serde_json::to_vec(&words).unwrap(),
    )
    .unwrap();
}

fn seconds(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.000_05,
        "{actual} != {expected}"
    );
}

fn remove_crossfade_metadata(path: &Path) {
    let mut p = Project::load(path).unwrap();
    for item in p.tracks.iter_mut().flat_map(|t| &mut t.items) {
        if let Some(cuts) = item.unsupported.get_mut("plastic_jumpcut").and_then(Value::as_array_mut) {
            for row in cuts {
                row.as_object_mut().unwrap().remove("crossfade");
            }
        }
    }
    p.save(path).unwrap();
}

#[test]
fn source_apply_caption_spelling_survives_rebuild_and_undo() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(300, 1600)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("voice", 0.0, 2.0, 0.0)])
        .save(&path).unwrap();
    transcript(&path, &[("use", 0.3, 0.45), ("clod", 0.51, 0.71), ("code", 0.75, 0.9),
        ("test", 0.95, 1.08), ("flight", 1.36, 1.55)]);
    let original = fs::read(path.join("transcript.json")).unwrap();
    s.report(&["captions", "--words", "5"], &path);
    let tsx = s.report(&["source", "print", "--tsx"], &path);
    let before = tsx["source"].as_str().unwrap();
    let after = before.replace("captionText=\"use clod code test flight\"", "captionText=\"use Claude Code TestFlight\"");
    assert_ne!(before, after);
    let file = path.join("edit.tsx");
    fs::write(&file, after).unwrap();
    let apply = || report(s.cli().args(["source", "apply"]).arg(&path).arg(&file)
        .args(["--expect-rev", tsx["revision"].as_str().unwrap(), "--json"]).output().unwrap());
    assert_eq!(apply()["applied"], true);

    let assert_caption = || {
        let p = Project::load(&path).unwrap();
        let caption = &p.tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap().items[0];
        let Content::Caption { text, words, .. } = &caption.content else { panic!() };
        assert_eq!(text, "use Claude Code TestFlight");
        assert_eq!(words.iter().map(|w| (w.text.as_str(), caption.start + w.start, caption.start + w.end)).collect::<Vec<_>>(),
            [("use", time(0.3), time(0.45)), ("Claude", time(0.51), time(0.71)),
            ("Code", time(0.75), time(0.9)), ("TestFlight", time(0.95), time(1.55))]);
    };
    let corrected: Value = serde_json::from_slice(&fs::read(path.join("transcript.json")).unwrap()).unwrap();
    assert_eq!(corrected[1]["text"], "Claude");
    assert_eq!(corrected[3]["text"], "TestFlight");
    assert_eq!(corrected[3]["src"], json!([0.95, 1.55]));
    assert_caption();
    let history = s.report(&["history"], &path);
    let source_revision = history["revisions"][0]["rev"].as_u64().unwrap();
    s.report(&["captions", "--words", "6"], &path);
    assert_caption();
    report(s.cli().arg("undo").arg(&path).arg(source_revision.to_string()).arg("--json").output().unwrap());
    assert_eq!(fs::read(path.join("transcript.json")).unwrap(), original);
    // Undo records the state it leaves, so restoring that revision is redo.
    s.report(&["undo"], &path);
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(path.join("transcript.json")).unwrap()).unwrap(), corrected);
    assert_caption();
}

#[test]
fn source_apply_caption_spelling_handles_token_count_changes() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(100, 1550)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("voice", 0.0, 2.0, 0.0)])
        .save(&path).unwrap();
    transcript(&path, &[("try", 0.1, 0.3), ("cloudy", 0.31, 0.6), ("then", 0.61, 0.7),
        ("potato", 0.71, 0.85), ("poteto", 0.86, 1.0), ("mode", 1.01, 1.2), ("today", 1.21, 1.55)]);
    s.report(&["captions", "--words", "10"], &path);
    let printed = s.report(&["source", "print", "--tsx"], &path);
    let tsx = printed["source"].as_str().unwrap();
    let edit = tsx.replace("captionText=\"try cloudy then potato poteto mode today\"", "captionText=\"try Claude Code then poteto poteto mode today\"");
    assert_ne!(tsx, edit);
    let edit_file = path.join("edit.tsx");
    fs::write(&edit_file, edit).unwrap();
    assert_eq!(report(s.cli().args(["source", "apply"]).arg(&path).arg(&edit_file)
        .arg("--json").output().unwrap())["applied"], true);
    let rows = || serde_json::from_slice::<Value>(&fs::read(path.join("transcript.json")).unwrap()).unwrap();
    let assert_words = |rows: Value, expected: &[(&str, f64, f64)]| {
        let actual: Vec<_> = rows.as_array().unwrap().iter()
            .map(|w| (w["text"].as_str().unwrap(), seconds(&w["src"][0]), seconds(&w["src"][1])))
            .collect();
        assert_eq!(actual, expected);
    };
    assert_words(rows(), &[("try", 0.1, 0.3), ("Claude Code", 0.31, 0.6), ("then", 0.61, 0.7),
        ("poteto", 0.71, 0.85), ("poteto", 0.86, 1.0), ("mode", 1.01, 1.2), ("today", 1.21, 1.55)]);
    s.report(&["captions", "--words", "10"], &path);
    let rebuilt = s.report(&["source", "print", "--tsx"], &path);
    assert!(rebuilt["source"].as_str().unwrap().contains("captionText=\"try Claude Code then poteto poteto mode today\""));
}

#[test]
fn source_apply_caption_spelling_survives_transcript_replacement() {
    use plastic_core::history;
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(100, 1550)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("voice", 0.0, 2.0, 0.0)])
        .save(&path).unwrap();
    transcript(&path, &[("use", 0.1, 0.3), ("test", 0.31, 0.5), ("flight", 0.51, 0.7),
        ("today", 0.71, 0.9), ("test", 1.01, 1.2), ("flight", 1.21, 1.4)]);
    s.report(&["captions", "--words", "10"], &path);
    let printed = s.report(&["source", "print", "--tsx"], &path);
    let tsx = printed["source"].as_str().unwrap();
    let edit = tsx.replace("captionText=\"use test flight today test flight\"", "captionText=\"use TestFlight today test flight\"");
    assert_ne!(tsx, edit);
    let edit_file = path.join("edit.tsx");
    fs::write(&edit_file, edit).unwrap();
    assert_eq!(report(s.cli().args(["source", "apply"]).arg(&path).arg(&edit_file)
        .arg("--json").output().unwrap())["applied"], true);
    let (_, revision) = Project::load_revision(&path).unwrap();
    let snapshot = history::read_sidecar(&path, "transcript.json").unwrap().unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&snapshot).unwrap()[1]["text"], "TestFlight");
    let raw = json!([
        {"text":"use","start":0.12,"end":0.29,"media":"voice","src":[0.12,0.29]},
        {"text":"test","start":0.32,"end":0.48,"media":"voice","src":[0.32,0.48]},
        {"text":"flight","start":0.50,"end":0.69,"media":"voice","src":[0.50,0.69]},
        {"text":"today","start":0.72,"end":0.92,"media":"voice","src":[0.72,0.92]},
        {"text":"test","start":1.01,"end":1.21,"media":"voice","src":[1.01,1.21]},
        {"text":"flight","start":1.22,"end":1.42,"media":"voice","src":[1.22,1.42]}
    ]);
    // Publish the result of a fresh recognition through the media transcribe writer.
    for _ in 0..2 {
        let snapshot = history::read_sidecar(&path, "transcript.json").unwrap().unwrap();
        history::write_sidecar_if_revision(&path, "transcript.json", &serde_json::to_vec(&raw).unwrap(),
            &revision, Some(&snapshot)).unwrap();
        let refreshed: Value = serde_json::from_slice(&fs::read(path.join("transcript.json")).unwrap()).unwrap();
        assert_eq!(refreshed[0], raw[0]);
        assert_eq!(refreshed[1]["text"], "TestFlight");
        assert_eq!(refreshed[1]["src"], json!([0.32, 0.69]));
        assert_eq!(refreshed[2], raw[3]);
        assert_eq!(refreshed[3], raw[4]);
        assert_eq!(refreshed[4], raw[5]);
    }
    s.report(&["captions", "--words", "10"], &path);
    let rebuilt = s.report(&["source", "print", "--tsx"], &path);
    assert!(rebuilt["source"].as_str().unwrap().contains("captionText=\"use TestFlight today test flight\""));
}

#[test]
fn jumpcut_fillers_snap_or_keep_and_undo_as_one_edit() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(
        &source,
        3200,
        &[
            (0, 380),
            (600, 720),
            (950, 1750),
            (2020, 2140),
            (2370, 3200),
        ],
    );
    let path = s.0.join("test.plastic");
    project(&source, 3.2, vec![audio("speech", 0.0, 3.2, 0.0)])
        .save(&path)
        .unwrap();
    transcript(
        &path,
        &[
            ("lead", 0.10, 0.38),
            ("Basically,", 0.62, 0.68),
            ("next", 0.99, 1.12),
            ("um", 1.31, 1.46),
            ("keep", 1.54, 1.70),
            ("you", 2.04, 2.07),
            ("know.", 2.08, 2.12),
            ("last", 2.40, 2.58),
        ],
    );
    let dry = s.report(&["jumpcut", "--fillers", "--dry-run"], &path);
    let cut = &dry["cuts"][0];
    assert_eq!(dry["cuts"].as_array().unwrap().len(), 3);
    assert_eq!(cut["reason"], "filler");
    near(seconds(&cut["from"]), 0.585);
    near(seconds(&cut["to"]), 0.735);
    near(seconds(&dry["cuts"][1]["from"]), 1.31);
    near(seconds(&dry["cuts"][1]["to"]), 1.46);
    near(seconds(&dry["cuts"][2]["from"]), 2.005);
    near(seconds(&dry["cuts"][2]["to"]), 2.155);
    assert_eq!(dry["kept"], json!([]));
    let over_mcp = s.mcp(
        "remove_words",
        json!({"project":path,"words":"basically","dryRun":true}),
    );
    assert_eq!(over_mcp["cuts"], json!([cut]));
    assert_eq!(over_mcp["kept"], json!([]));

    let result = s.report(&["jumpcut", "--fillers"], &path);
    near(seconds(&result["duration"]), 2.75);
    let saved = Project::load(&path).unwrap();
    let clips = &saved.tracks[0].items;
    assert_eq!(clips.len(), 4);
    near(clips[0].end.secs(), 0.585);
    near(clips[1].content.sound().unwrap().1.secs(), 0.735);
    near(clips[2].content.sound().unwrap().1.secs(), 1.46);
    near(clips[3].content.sound().unwrap().1.secs(), 2.155);
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));
    s.report(&["undo"], &path);
    let restored = Project::load(&path).unwrap();
    assert_eq!(restored.tracks[0].items.len(), 1);
    assert_eq!(restored.duration(), time(3.2));
}

#[test]
fn jumpcut_crossfades_loud_filler_joins_in_preview_and_export() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_with_shape(
        &source,
        2100,
        &[
            &[(0, 565, 6000), (565, 595, 1300), (595, 715, 8000)],
            &[(715, 805, 8000), (805, 835, 1300), (835, 2100, 6000)],
        ],
        |n| (std::f64::consts::TAU * f64::from(n) / 48.0).sin(),
    );
    let path = s.0.join("test.plastic");
    project(&source, 2.1, vec![audio("voice", 0.0, 2.1, 0.0)]).save(&path).unwrap();
    transcript(&path, &[
        ("skills", 0.10, 0.22), ("like", 0.22, 0.33), ("superpowers", 0.33, 0.55),
        ("um", 0.58, 0.82), ("right", 0.85, 0.97), ("now", 0.97, 1.05),
        ("how", 1.05, 1.12), ("I", 1.12, 1.17), ("like", 1.17, 1.25),
        ("my", 1.25, 1.30), ("PR", 1.30, 1.4), ("press", 1.4, 1.47),
        ("the", 1.47, 1.52), ("like", 1.52, 1.62), ("button", 1.62, 1.75),
        ("turn", 1.75, 1.83), ("right", 1.83, 1.92), ("so", 1.92, 1.99),
        ("you", 1.99, 2.03), ("can", 2.03, 2.06), ("see", 2.06, 2.09),
    ]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    assert_eq!(cut["cuts"].as_array().unwrap().len(), 1, "{cut}");
    let join = seconds(&cut["cuts"][0]["from"]);
    let resume = seconds(&cut["cuts"][0]["to"]);
    near(join, 0.58);
    near(resume, 0.82);
    let saved = Project::load(&path).unwrap();
    let fades = plastic_core::plan::audio_crossfades_with_solo(&saved);
    let span = &fades[0].samples;
    assert_eq!(span.end - span.start, 720, "full overlap when both handles are safe");
    assert_eq!(cut["filler_removed"][0]["text"], "um");
    assert_eq!(cut["filler_removed"][0]["energy_dip"], true);
    assert_eq!(cut["kept_context"].as_array().unwrap().len(), 5);
    assert!(cut["kept_context"].as_array().unwrap().iter().any(|keep|
        keep["context"].as_str().is_some_and(|context| context.contains("the like button"))));
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));

    let ffmpeg = Command::new("which").arg("ffmpeg").output().unwrap();
    assert!(ffmpeg.status.success());
    let ffmpeg = String::from_utf8(ffmpeg.stdout).unwrap();
    let wrapper = s.0.join("ffmpeg");
    // Preview and export use different codecs. Capture the exact PCM each muxer receives.
    fs::write(&wrapper, r#"#!/bin/bash
set -euo pipefail
for arg do
    case "$arg" in */mix.wav) cp "$arg" "$CAPTURE_MIX";; esac
done
exec "$REAL_FFMPEG" "$@"
"#).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let bin_path = std::env::join_paths(std::iter::once(s.0.clone())
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    for (cmd, name) in [("export", "out.mov"), ("preview", "review.mp4")] {
        let dest = s.0.join(name);
        let mut export = s.cli();
        export.env("PATH", &bin_path).env("REAL_FFMPEG", ffmpeg.trim())
            .env("CAPTURE_MIX", s.0.join(format!("{cmd}-mix.wav")));
        if cmd == "export" {
            export.arg(cmd).arg(&path).arg(&dest).args(["--codec", "pro_res"]);
        } else {
            export.args([cmd, "--out"]).arg(&dest).arg(&path);
        }
        export.arg("--json");
        report(export.output().unwrap());
        let decoded = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"])
            .arg(&dest).args(["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"])
            .output().unwrap();
        assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
        let pcm: Vec<_> = decoded.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let frame = |secs: f64| (secs * 48_000.0).round() as usize;
        let rms = |lo: f64, hi: f64, channel: usize| {
            let lo = frame(join + lo);
            let hi = frame(join + hi);
            ((lo..hi).map(|i| pcm[i * 2 + channel].powi(2)).sum::<f32>() / (hi - lo) as f32).sqrt()
        };
        assert!(rms(-0.03, -0.02, 0) > 0.08 && rms(-0.03, -0.02, 1) < 0.006, "{cmd}: left word");
        assert!(rms(0.02, 0.03, 1) > 0.08 && rms(0.02, 0.03, 0) < 0.006, "{cmd}: right word");
        for ch in [0, 1] {
            assert!(rms(-0.0015, 0.0015, ch) > 0.012, "{cmd}: missing channel {ch} in crossfade");
        }
    }
    assert!(
        fs::read(s.0.join("preview-mix.wav")).unwrap() == fs::read(s.0.join("export-mix.wav")).unwrap(),
        "preview and export sent different PCM to their encoders"
    );
    // A real overlap can still be unsafe: coherent sources can add up above
    // full scale. Do not hide that overload because metadata says "crossfade".
    wav_with_shape(&source, 2100, &[&[(0, 2100, 29_000)]], |_| 1.0);
    let warnings = s.report(&["verify"], &path);
    assert_eq!(warnings["joins"].as_array().unwrap().len(), 2, "{warnings}");
    assert_eq!(warnings["join_check_errors"], json!({}));
}

#[test]
fn jumpcut_snaps_to_the_nearest_crossing_inside_the_word_bounds() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    let levels = &[(0, 457, 6000), (457, 464, 1400), (464, 652, 6000),
        (652, 659, 1400), (659, 1000, 6000)];
    wav_with_shape(&source, 1000, &[levels, levels], |n| {
        if (474 * 48..645 * 48).contains(&n) { -1.0 } else { 1.0 }
    });
    let path = s.0.join("test.plastic");
    project(&source, 1.0, vec![audio("voice", 0.0, 1.0, 0.0)]).save(&path).unwrap();
    transcript(&path, &[("before", 0.33, 0.46), ("um", 0.46, 0.66), ("after", 0.66, 0.76)]);
    let report = s.report(&["jumpcut", "--fillers", "--dry-run"], &path);
    assert_eq!(report["cuts"].as_array().unwrap().len(), 1, "{report}");
    assert_eq!(report["filler_removed"][0]["energy_dip"], true);
    near(seconds(&report["cuts"][0]["from"]), 0.474);
    near(seconds(&report["cuts"][0]["to"]), 0.645);
}

#[test]
fn jumpcut_limits_crossfade_handles_to_the_energy_dips() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    let levels = &[(0, 490, 6000), (490, 505, 1400), (505, 745, 22_000),
        (745, 760, 1400), (760, 1200, 6000)];
    wav_with_shape(&source, 1200, &[levels, levels], |n| {
        (std::f64::consts::TAU * f64::from(n) / 48.0).sin()
    });
    let path = s.0.join("test.plastic");
    project(&source, 1.2, vec![audio("voice", 0.0, 1.2, 0.0)]).save(&path).unwrap();
    transcript(&path, &[("before", 0.26, 0.48), ("um", 0.5, 0.75), ("after", 0.78, 1.02)]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    let from = seconds(&cut["cuts"][0]["from"]);
    let to = seconds(&cut["cuts"][0]["to"]);
    near(from, 0.5);
    near(to, 0.75);
    assert_eq!(cut["filler_removed"][0]["energy_dip"], true);
    let p = Project::load(&path).unwrap();
    near(p.duration().secs(), 1.2 - (to - from));
    assert_eq!(p.tracks[0].items[1].content.sound().unwrap().1, time(to));
    let fades = plastic_core::plan::audio_crossfades_with_solo(&p);
    assert_eq!(fades.len(), 1);
    let fade = &fades[0];
    let join = time(from).sample_ceil(48_000);
    let pre = join - fade.samples.start;
    let post = fade.samples.end - join;
    assert!((24..=240).contains(&pre) && pre == post,
        "the overlap reads into the loud filler: {pre} samples before, {post} after");
    assert!(fade.segments[1].src_start >= time(0.745).sample_ceil(48_000));
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));
}

#[test]
fn jumpcut_uses_edge_fades_at_an_authored_fade_without_moving_the_edit() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 1500, &[(0, 1500, 7000)]);
    let path = s.0.join("test.plastic");
    project(&source, 1.5, vec![audio("voice", 0.0, 1.5, 0.0)]).save(&path).unwrap();
    transcript(&path, &[("before", 0.26, 0.48), ("um", 0.5, 0.75), ("after", 0.78, 1.02)]);
    s.report(&["jumpcut", "--fillers"], &path);
    let mut p = Project::load(&path).unwrap();
    let Content::Audio { gain, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
    gain.fade_out = Some(time(0.040));
    p.save(&path).unwrap();
    let rendered = plastic_core::plan::audio_segments_with_solo(&p);
    let trims = plastic_core::plan::audio_clips_with_solo(&p);
    assert_eq!((rendered[0].dst_end, rendered[1].dst_start, rendered[1].src_start),
        (trims[0].dst_end, trims[1].dst_start, trims[1].src_start));
    assert_eq!(rendered[0].fade_out, 1920, "keep the authored fade");
    assert_eq!(rendered[1].fade_in, 360, "fade the opposite edge at the splice");
    assert_eq!(p.duration(), time(1.25));
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));
}

#[test]
fn jumpcut_does_not_read_a_handle_from_an_existing_source_gap() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 2000, &[
        (0, 488, 10_000), (488, 500, 1500), (500, 1000, 30_000),
        (1000, 1015, 1500), (1015, 1183, 10_000), (1183, 1217, 1500), (1217, 2000, 10_000),
    ]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("left", 0.0, 0.5, 0.0), audio("right", 0.5, 1.5, 1.0)])
        .save(&path).unwrap();
    transcript(&path, &[("before", 0.30, 0.48), ("um", 1.0, 1.2), ("after", 1.24, 1.40)]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    assert_eq!(cut["filler_removed"][0]["text"], "um", "{cut}");
    assert_eq!(cut["filler_removed"][0]["energy_dip"], true, "{cut}");
    near(seconds(&cut["cuts"][0]["from"]), 0.5);
    near(seconds(&cut["cuts"][0]["to"]), 0.7);

    let p = Project::load(&path).unwrap();
    let wav = s.0.join("splice.wav");
    let segs = plastic_core::plan::audio_segments_with_solo(&p);
    let stats = plastic_media::audio::mix_to_wav(&segs, &|id| p.media_path(&path, id),
        plastic_core::plan::sample_count(&p), 48_000, &wav, &mut |_| {},
        &plastic_media::cancel::Cancel::new()).unwrap();
    assert!(stats.peak <= 10_000.0 / 32768.0, "the splice replayed the old gap: {stats:?}");
    assert_eq!((segs[0].dst_end, segs[1].dst_start), (24_000, 24_000));
}

#[test]
fn jumpcut_does_not_overlap_sustained_loud_audio_without_a_dip() {
    check_loud_handles(false);
}

#[test]
fn jumpcut_does_not_treat_canceling_tracks_as_quiet_handles() {
    check_loud_handles(true);
}

fn check_loud_handles(cancel_with_second_track: bool) {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 1500, &[(0, 1500, 30_000)]);
    let path = s.0.join("test.plastic");
    let mut p = project(&source, 1.5, vec![audio("voice", 0.0, 1.5, 0.0)]);
    if cancel_with_second_track {
        let inverted = s.0.join("inverted.wav");
        wav_levels(&inverted, 1500, &[(0, 1500, -30_000)]);
        let mut media = p.media["voice"].clone();
        media.path = inverted;
        p.media.insert("inverted".into(), media);
        let mut clip = audio("inverted", 0.0, 1.5, 0.0);
        let Content::Audio { media, .. } = &mut clip.content else { unreachable!() };
        *media = "inverted".into();
        p.tracks.push(track("inverted", TrackKind::Audio, vec![clip]));
    }
    p.save(&path).unwrap();
    transcript(&path, &[("before", 0.26, 0.48), ("um", 0.5, 0.75), ("after", 0.78, 1.02)]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    assert_eq!(cut["filler_removed"][0]["text"], "um", "{cut}");
    assert_eq!(cut["filler_removed"][0]["energy_dip"], true, "{cut}");
    let mut p = Project::load(&path).unwrap();
    p.tracks[0].solo = true;
    let segs = plastic_core::plan::audio_segments_with_solo(&p);
    let wav = s.0.join("splice.wav");
    let stats = plastic_media::audio::mix_to_wav(&segs, &|id| p.media_path(&path, id),
        plastic_core::plan::sample_count(&p), 48_000, &wav, &mut |_| {},
        &plastic_media::cancel::Cancel::new()).unwrap();
    assert_eq!(stats.over_unity, 0, "sustained peaks overlapped with no quiet handle: {stats:?}");
    assert_eq!((segs[0].dst_end, segs[1].dst_start), (24_000, 24_000));
}

#[test]
fn jumpcut_preserves_overlapping_neighbor_timings_and_groups_adjacent_fillers() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 1500, &[(0, 1500, 7000)]);
    let path = s.0.join("test.plastic");
    project(&source, 1.5, vec![audio("voice", 0.0, 1.5, 0.0)]).save(&path).unwrap();
    transcript(&path, &[
        ("before", 0.24, 0.52), ("uh", 0.48, 0.64), ("um", 0.645, 0.84),
        ("after", 0.81, 1.02),
    ]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    assert_eq!(cut["cuts"].as_array().unwrap().len(), 1, "{cut}");
    assert_eq!(cut["filler_removed"].as_array().unwrap().len(), 2, "{cut}");
    let clips = Project::load(&path).unwrap().tracks.remove(0).items;
    assert_eq!(clips.len(), 2);
    assert!(clips[0].end.secs() >= 0.52, "{cut}");
    assert!(clips[1].content.sound().unwrap().1.secs() <= 0.81, "{cut}");
}

#[test]
fn jumpcut_keeps_meaningful_actually_and_okay_by_default() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 3000, &[(0, 3000, 7000)]);
    let path = s.0.join("test.plastic");
    project(&source, 3.0, vec![audio("voice", 0.0, 3.0, 0.0)]).save(&path).unwrap();
    transcript(&path, &[
        ("I", 0.20, 0.28), ("actually", 0.30, 0.48), ("disagree.", 0.50, 0.74),
        ("It's", 0.80, 0.94), ("okay.", 0.95, 1.15),
        ("Okay,", 1.50, 1.69), ("let's", 1.72, 1.86), ("go.", 1.87, 2.03),
        ("Actually,", 2.23, 2.40), ("uh", 2.42, 2.54), ("wait.", 2.56, 2.75),
    ]);
    let run = |extra: &[&str]| {
        let mut args = vec!["jumpcut", "--fillers", "--dry-run"];
        args.extend_from_slice(extra);
        s.report(&args, &path)
    };
    let automatic = run(&[]);
    let removed = |r: &Value| r["filler_removed"].as_array().unwrap().iter()
        .map(|entry| entry["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(removed(&automatic), ["Okay,", "Actually,", "uh"], "{automatic}");
    let explicit = run(&["--words", "actually,okay"]);
    assert_eq!(removed(&explicit), ["actually", "okay.", "Okay,", "Actually,"], "{explicit}");
}

#[test]
fn jumpcut_explicit_filler_list_keeps_context_for_like_and_right() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 5200, &[(0, 5200, 7000)]);
    let path = s.0.join("test.plastic");
    project(&source, 5.2, vec![audio("voice", 0.0, 5.2, 0.0)])
        .save(&path)
        .unwrap();
    transcript(&path, &[
        ("skills", 0.1, 0.2), ("like", 0.22, 0.32), ("superpowers.", 0.34, 0.52),
        ("right", 0.58, 0.68), ("now.", 0.70, 0.82),
        ("how", 0.9, 1.0), ("I", 1.02, 1.12), ("like", 1.14, 1.24),
        ("my", 1.26, 1.36), ("PR.", 1.38, 1.52),
        ("Like,", 1.62, 1.75), ("we", 1.78, 1.90), ("left.", 1.92, 2.06),
        ("Right,", 2.16, 2.28), ("I", 2.32, 2.42), ("actually", 2.44, 2.58),
        ("think", 2.60, 2.75), ("it's", 2.78, 2.92), ("okay.", 2.94, 3.06),
        ("I", 3.15, 3.23), ("would", 3.26, 3.38), ("say", 3.40, 3.51),
        ("yes,", 3.55, 3.65), ("you", 3.68, 3.78), ("know.", 3.80, 3.95),
        ("uh", 4.05, 4.18), ("um", 4.25, 4.38), ("basically", 4.45, 4.62), ("yeah", 4.72, 4.84),
    ]);
    let result = s.report(&["jumpcut", "--fillers", "--words",
        "uh,um,basically,actually,okay,yeah,you know,I would say,like,right"], &path);
    let words = |key: &str| result[key].as_array().unwrap().iter()
        .map(|entry| entry["text"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(words("filler_removed"),
        ["Like,", "Right,", "actually", "okay.", "I would say", "you know.", "uh", "um", "basically", "yeah"], "{result}");
    assert_eq!(words("kept_context"), ["like", "right", "like"], "{result}");
    assert_eq!(result["kept"], json!([]));
    let saved = Project::load(&path).unwrap();
    near(saved.duration().secs(), 5.2 - seconds(&result["removed_seconds"]));
}

#[test]
fn jumpcut_empty_or_unknown_filler_list_does_not_edit() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 1500, &[(0, 1500, 7000)]);
    let path = s.0.join("test.plastic");
    project(&source, 1.5, vec![audio("voice", 0.0, 1.5, 0.0)]).save(&path).unwrap();
    transcript(&path, &[("before", 0.26, 0.48), ("um", 0.5, 0.75), ("after", 0.78, 1.02)]);
    let before = fs::read(path.join("project.json")).unwrap();
    for list in ["", ",", "um,  "] {
        let output = s.cli().args(["jumpcut", "--fillers", "--words", list]).arg(&path)
            .output().unwrap();
        assert!(!output.status.success(), "accepted empty entry in {list:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("--words needs comma-separated words or phrases"));
        assert_eq!(fs::read(path.join("project.json")).unwrap(), before);
    }
    let unknown = s.report(&["jumpcut", "--fillers", "--words", "not-in-this-transcript"], &path);
    assert_eq!(unknown["cuts"], json!([]));
    assert_eq!(unknown["removed_seconds"], 0.0);
    assert_eq!(fs::read(path.join("project.json")).unwrap(), before);
    assert_eq!(s.report(&["jumpcut", "--fillers", "--dry-run"], &path)["filler_removed"][0]["text"], "um");
}

#[test]
fn jumpcut_does_not_borrow_a_filler_cue_from_across_a_source_cut() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 2000, &[(0, 2000, 7000)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0,
        vec![audio("left", 0.0, 0.6, 0.0), audio("right", 0.6, 1.3, 1.2)])
        .save(&path).unwrap();
    transcript(&path, &[("that's", 0.20, 0.34), ("exactly", 0.34, 0.40),
        ("right", 0.42, 0.56), ("so", 1.22, 1.32), ("it", 1.35, 1.45)]);
    let result = s.report(&["jumpcut", "--fillers", "--words", "like,right"], &path);
    assert_eq!(result["cuts"], json!([]), "{result}");
    assert_eq!(result["kept_context"][0]["text"], "right", "{result}");
}

#[test]
fn jumpcut_distinguishes_like_after_a_hesitation() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 2500, &[(0, 2500, 7000)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.5, vec![audio("voice", 0.0, 2.5, 0.0)]).save(&path).unwrap();
    transcript(&path, &[
        ("give", 0.10, 0.35), ("the", 0.35, 0.52), ("uh", 0.54, 0.72),
        ("like", 0.73, 0.87), ("fix", 0.90, 1.10), ("directly", 1.12, 1.37),
        ("the", 1.54, 1.67), ("um", 1.68, 1.81), ("like", 1.83, 1.97),
        ("button", 1.98, 2.20),
    ]);
    let cut = s.report(&["jumpcut", "--fillers", "--dry-run"], &path);
    let removed = cut["filler_removed"].as_array().unwrap().iter()
        .map(|r| r["text"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(removed, ["uh", "like", "um"], "{cut}");
    near(seconds(&cut["kept_context"][0]["from"]), 1.83);
}

#[test]
fn jumpcut_keeps_stereo_fillers_without_a_shared_zero_crossing() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_with_shape(&source, 1500, &[&[(0, 1500, 7000)], &[(0, 1500, 6000)]], |n| {
        if n.is_multiple_of(2) { 1.0 } else { -1.0 }
    });
    let path = s.0.join("test.plastic");
    project(&source, 1.5, vec![audio("voice", 0.0, 1.5, 0.0)]).save(&path).unwrap();
    transcript(&path, &[("before", 0.26, 0.48), ("um", 0.5, 0.75), ("after", 0.78, 1.02)]);
    let run = || s.report(&["jumpcut", "--fillers", "--dry-run"], &path);
    assert_eq!(run()["filler_removed"][0]["text"], "um");
    // Make the quieter channel positive DC; only the louder channel crosses.
    let mut bytes = fs::read(&source).unwrap();
    for frame in bytes[44..].as_chunks_mut::<4>().0 {
        frame[2..].copy_from_slice(&6000_i16.to_le_bytes());
    }
    fs::write(&source, &bytes).unwrap();
    let kept = run();
    assert_eq!(kept["cuts"], json!([]), "{kept}");
    assert_eq!(kept["kept"][0]["text"], "um");

    for (n, frame) in bytes[44..].as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let left: i16 = if n % 4 < 2 { 7000 } else { -7000 };
        let right: i16 = if (n + 1) % 4 < 2 { 6000 } else { -6000 };
        frame[..2].copy_from_slice(&left.to_le_bytes());
        frame[2..].copy_from_slice(&right.to_le_bytes());
    }
    fs::write(&source, bytes).unwrap();
    let staggered = run();
    assert_eq!(staggered["cuts"], json!([]), "{staggered}");
    assert_eq!(staggered["kept"][0]["text"], "um");
}

#[test]
fn jumpcut_uses_linked_audio_clock_across_a_continuous_picture_split() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 2000, &[(0, 2000, 7000)]);
    let path = s.0.join("test.plastic");
    let picture = |id, a, b, at| item(id, a, b, Content::Video {
        media: "picture".into(),
        src_in: time(at),
        audio: Some(Gain::UNITY),
        audio_source: Some("voice".into()),
        look: Default::default(),
        speed: Speed::default(),
    });
    let mut p = project(&source, 2.0, vec![]);
    p.media.insert("picture".into(), Media {
        name: "picture".into(),
        path: s.0.join("unused.mov"),
        kind: MediaKind::Video {
            width: 32, height: 32, duration: time(2.0), has_audio: false,
        },
    });
    p.tracks[0] = track("camera", TrackKind::Video, vec![
        picture("first", 0.0, 0.75, 0.30),
        picture("second", 0.75, 1.5, 1.05),
    ]);
    p.save(&path).unwrap();
    transcript(&path, &[("before", 0.64, 0.88), ("um", 0.90, 1.20), ("after", 1.22, 1.46)]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    near(seconds(&cut["cuts"][0]["from"]), 0.60);
    near(seconds(&cut["cuts"][0]["to"]), 0.90);
    let saved = Project::load(&path).unwrap();
    let clips = &saved.tracks[0].items;
    assert_eq!(clips.len(), 2);
    let (media, start, _, _) = clips[1].content.sound().unwrap();
    assert_eq!((media, start), ("voice", time(1.20)));
    let fades = plastic_core::plan::audio_crossfades_with_solo(&saved);
    assert_eq!(fades.len(), 1);
    assert_eq!(fades[0].cut.media, "voice");
}

#[test]
fn verify_flags_filler_crossfade_that_overloads_with_the_bed() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(&source, 1500, &[(0, 488, 14_750), (488, 512, 1300), (512, 738, 14_750),
        (738, 762, 1300), (762, 1500, 14_750)]);
    let path = s.0.join("test.plastic");
    project(&source, 1.5, vec![audio("voice", 0.0, 1.5, 0.0)]).save(&path).unwrap();
    transcript(&path, &[("before", 0.26, 0.48), ("um", 0.5, 0.75), ("after", 0.78, 1.02)]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    near(seconds(&cut["cuts"][0]["from"]), 0.5);
    wav_with_shape(&source, 1500, &[&[(0, 1500, 14_750)]], |_| 1.0);
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));
    let mut saved = Project::load(&path).unwrap();
    saved.tracks.push(track("bed", TrackKind::Audio, vec![audio("bed", 0.0, 1.0, 0.0)]));
    saved.save(&path).unwrap();
    let report = s.report(&["verify"], &path);
    let at_join = report["joins"].as_array().unwrap().iter()
        .filter(|j| seconds(&j["timeline_time"]) == 0.5).count();
    assert_eq!(at_join, 2, "{report}");
    assert_eq!(report["join_check_errors"], json!({}));
}

#[test]
fn retakes_snap_before_the_repeated_phrase() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 3000, &[(400, 900), (1300, 1800), (2200, 3000)]);
    let path = s.0.join("test.plastic");
    project(&source, 3.0, vec![audio("speech", 0.0, 3.0, 0.0)])
        .save(&path)
        .unwrap();
    transcript(
        &path,
        &[
            ("one", 0.45, 0.53),
            ("two", 0.54, 0.64),
            ("three.", 0.65, 0.85),
            ("one", 1.35, 1.43),
            ("two", 1.44, 1.54),
            ("three.", 1.55, 1.75),
        ],
    );
    let r = s.report(&["jumpcut", "--retakes", "--min-silence", "4"], &path);
    assert_eq!(r["cuts"].as_array().unwrap().len(), 1);
    assert_eq!(r["cuts"][0]["reason"], "retake");
    near(seconds(&r["cuts"][0]["from"]), 0.385);
    near(seconds(&r["cuts"][0]["to"]), 1.285);
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));
    let cut = Project::load(&path).unwrap();
    let provenance = &cut.tracks[0].items[0].unsupported["plastic_jumpcut"][0];
    assert_eq!(provenance["reason"], "retake");
    assert_eq!(provenance["words"], json!(["one", "two", "three."]));
    let fixed = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(fixed["healed_joins"], json!([]));
    assert_eq!(Project::load(&path).unwrap(), cut);
}

#[test]
fn retakes_keep_the_intervening_sentence() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 3000, &[(400, 900), (1300, 1700), (2200, 2700)]);
    let path = s.0.join("test.plastic");
    project(&source, 3.0, vec![audio("speech", 0.0, 3.0, 0.0)])
        .save(&path)
        .unwrap();
    transcript(
        &path,
        &[
            ("one", 0.45, 0.53),
            ("two", 0.54, 0.64),
            ("three.", 0.65, 0.85),
            ("Keep", 1.35, 1.45),
            ("this", 1.45, 1.55),
            ("sentence.", 1.55, 1.65),
            ("one", 2.25, 2.33),
            ("two", 2.34, 2.44),
            ("three.", 2.45, 2.65),
        ],
    );
    let result = s.report(&["jumpcut", "--retakes", "--min-silence", "4"], &path);
    assert_eq!(result["cuts"].as_array().unwrap().len(), 1);
    near(seconds(&result["cuts"][0]["from"]), 0.385);
    near(seconds(&result["cuts"][0]["to"]), 0.915);
    assert_eq!(
        Project::load(&path).unwrap().tracks[0].items[1]
            .content
            .sound()
            .unwrap()
            .1,
        time(0.915)
    );
}

#[test]
fn mcp_retakes_only_does_not_remove_unrelated_silence() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(500, 950), (1500, 2000)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("clip", 0.0, 2.0, 0.0)])
        .save(&path)
        .unwrap();
    transcript(&path, &[("once", 0.55, 0.85)]);
    let cli = s.report(&["jumpcut", "--retakes", "--dry-run"], &path);
    assert_eq!(cli["cuts"][0]["reason"], "silence");
    let mcp = s.mcp(
        "remove_words",
        json!({"project":path,"fillers":false,"retakes":true}),
    );
    assert_eq!(mcp["cuts"], json!([]));
    assert_eq!(mcp["duration"], 2.0);
}

#[test]
fn filler_search_uses_timeline_radius_for_fast_clips() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 1800, &[(0, 650), (800, 1000), (1250, 1800)]);
    let path = s.0.join("test.plastic");
    let mut clip = audio("fast", 0.0, 0.9, 0.0);
    let Content::Audio { speed, .. } = &mut clip.content else {
        unreachable!()
    };
    speed.rate = 2.0;
    project(&source, 1.8, vec![clip]).save(&path).unwrap();
    transcript(
        &path,
        &[("lead", 0.1, 0.2), ("um", 0.38, 1.10), ("next", 1.30, 1.50)],
    );
    let result = s.report(&["jumpcut", "--fillers"], &path);
    assert_eq!(result["cuts"].as_array().unwrap().len(), 1, "{result}");
    near(seconds(&result["cuts"][0]["from"]), 0.3325);
    near(seconds(&result["cuts"][0]["to"]), 0.55);
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));
}

#[test]
fn filler_ripple_moves_markers_and_preserves_ambiguous_words_by_default() {
    use plastic_core::model::Marker;
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2400, &[(300, 500), (900, 1100), (1500, 1700)]);
    let path = s.0.join("test.plastic");
    let mut p = project(&source, 2.4, vec![audio("voice", 0.0, 2.4, 0.0)]);
    p.markers.push(Marker {
        id: "next".into(),
        name: "next".into(),
        at: time(1.5),
    });
    p.save(&path).unwrap();
    transcript(
        &path,
        &[
            ("like", 0.35, 0.45),
            ("um", 0.95, 1.05),
            ("right", 1.55, 1.65),
        ],
    );
    let before = fs::read(path.join("project.json")).unwrap();
    let custom = s.report(
        &["jumpcut", "--fillers", "--words", "like,right", "--dry-run"],
        &path,
    );
    assert_eq!(custom["cuts"], json!([]));
    assert_eq!(custom["kept_context"].as_array().unwrap().len(), 2);
    let result = s.report(&["jumpcut", "--fillers"], &path);
    assert_eq!(result["cuts"].as_array().unwrap().len(), 1);
    near(seconds(&result["cuts"][0]["from"]), 0.885);
    near(seconds(&result["cuts"][0]["to"]), 1.115);
    assert_eq!(Project::load(&path).unwrap().markers[0].at, time(1.27));
    s.report(&["undo"], &path);
    assert_eq!(fs::read(path.join("project.json")).unwrap(), before);
}

fn animated_title() -> Item {
    use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack, Look};
    item(
        "animated",
        0.0,
        1.6,
        Content::Text {
            text: "title".into(),
            style: Default::default(),
            look: Look {
                keyframes: vec![KeyframeTrack {
                    property: KeyProp::X,
                    ease_in_out: true,
                    keyframes: vec![
                        Keyframe {
                            time: time(0.0),
                            value: 0.0,
                            ease: None,
                        },
                        Keyframe {
                            time: time(1.0),
                            value: 100.0,
                            ease: None,
                        },
                    ],
                    repeat: None,
                }],
                ..Default::default()
            },
        },
    )
}

fn animated_x(p: &Project, at: f64) -> f64 {
    let at = time(at);
    let title = p.tracks[1]
        .items
        .iter()
        .find(|i| i.start <= at && at < i.end)
        .unwrap();
    let Content::Text { look, .. } = &title.content else {
        unreachable!()
    };
    f64::from(plastic_core::motion::animate(look, at - title.start).x)
}

#[test]
fn filler_ripple_keeps_animation_on_its_original_clock() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(500, 600)]);
    let path = s.0.join("test.plastic");
    let mut p = project(&source, 2.0, vec![audio("voice", 0.0, 2.0, 0.0)]);
    p.tracks
        .push(track("titles", TrackKind::Video, vec![animated_title()]));
    p.save(&path).unwrap();
    transcript(&path, &[("um", 0.52, 0.58)]);
    let result = s.report(&["jumpcut", "--fillers"], &path);
    near(seconds(&result["removed_seconds"]), 0.130);
    let saved = Project::load(&path).unwrap();
    near(animated_x(&saved, 0.25), 12.5);
    near(animated_x(&saved, 0.62), 87.5);
}

#[test]
fn join_ripple_preserves_eased_animation_on_both_sides() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 650)]);
    let path = s.0.join("test.plastic");
    let mut p = project(&source, 2.0, vec![audio("voice", 0.0, 0.5, 0.0)]);
    p.tracks
        .push(track("titles", TrackKind::Video, vec![animated_title()]));
    p.save(&path).unwrap();
    let before = fs::read(path.join("project.json")).unwrap();
    let result = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(result["fixed_joins"][0]["added_seconds"], 0.15);
    let saved = Project::load(&path).unwrap();
    near(animated_x(&saved, 0.25), 12.5);
    near(animated_x(&saved, 0.55), 50.0);
    near(animated_x(&saved, 0.90), 87.5);
    s.report(&["undo"], &path);
    assert_eq!(fs::read(path.join("project.json")).unwrap(), before);
}

#[test]
fn join_repair_does_not_run_past_linked_picture_media() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 1200, &[(0, 650)]);
    let path = s.0.join("test.plastic");
    let picture = s.0.join("picture.mp4");
    assert!(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=s=32x32:r=30:d=0.5",
                "-c:v",
                "libx264",
            ])
            .arg(&picture)
            .status()
            .unwrap()
            .success()
    );
    let mut p = project(&source, 1.2, vec![audio("voice", 0.0, 0.5, 0.0)]);
    p.media.insert(
        "picture".into(),
        Media {
            name: "picture".into(),
            path: picture,
            kind: MediaKind::Video {
                width: 32,
                height: 32,
                duration: time(0.5),
                has_audio: false,
            },
        },
    );
    p.tracks.push(track(
        "camera",
        TrackKind::Video,
        vec![item(
            "linked",
            0.0,
            0.5,
            Content::Video {
                media: "picture".into(),
                src_in: time(0.0),
                audio: None,
                audio_source: None,
                look: Default::default(),
                speed: Default::default(),
            },
        )],
    ));
    p.save(&path).unwrap();
    let result = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(result["duration"], 0.5, "{result}");
    assert_eq!(result["faded_joins"][0]["item"], "voice");
    assert!(
        result["joins"][0]["kept_reason"]
            .as_str()
            .unwrap()
            .contains("linked picture linked")
    );
    assert_eq!(Project::load(&path).unwrap().tracks[1], p.tracks[1]);
}

#[test]
fn verify_mcp_finds_both_edges_and_uses_video_audio_and_override() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(300, 700), (1000, 1400)]);
    let movie = s.0.join("picture.mov");
    let encode = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:s=32x32:r=30:d=3",
            "-i",
        ])
        .arg(&source)
        .args(["-c:v", "libx264", "-c:a", "pcm_s16le"])
        .arg(&movie)
        .output()
        .unwrap();
    assert!(
        encode.status.success(),
        "{}",
        String::from_utf8_lossy(&encode.stderr)
    );
    let override_wav = s.0.join("override.wav");
    wav(&override_wav, 3000, &[(1800, 2200)]);
    let path = s.0.join("test.plastic");
    let mut p = project(&source, 2.0, vec![audio("voice", 0.2, 0.9, 0.5)]);
    p.media.insert(
        "picture".into(),
        Media {
            name: "picture".into(),
            path: movie,
            kind: MediaKind::Video {
                width: 32,
                height: 32,
                duration: time(3.0),
                has_audio: true,
            },
        },
    );
    p.media.insert(
        "override".into(),
        Media {
            name: "override".into(),
            path: override_wav,
            kind: MediaKind::Audio {
                duration: time(3.0),
            },
        },
    );
    let video = |id, start, end, src_in, override_id| {
        item(
            id,
            start,
            end,
            Content::Video {
                media: "picture".into(),
                src_in: time(src_in),
                audio: Some(Gain::UNITY),
                audio_source: override_id,
                look: Default::default(),
                speed: Speed {
                    rate: 2.0,
                    ..Speed::default()
                },
            },
        )
    };
    let mut hidden = video("hidden", 0.0, 0.4, 0.5, None);
    hidden.hidden = true;
    p.tracks.push(track(
        "video",
        TrackKind::Video,
        vec![
            hidden,
            video("embedded", 1.5, 1.85, 0.5, None),
            video("replacement", 2.2, 2.55, 2.0, Some("override".into())),
        ],
    ));
    p.save(&path).unwrap();

    let baseline = s.mcp("verify_timeline", json!({"project":path}));
    let joins = baseline["joins"].as_array().unwrap();
    let details: Vec<_> = joins
        .iter()
        .map(|j| [&j["item"], &j["side"], &j["media"]])
        .collect();
    assert_eq!(
        serde_json::to_value(details).unwrap(),
        json!([
            ["voice", "in", "voice"],
            ["voice", "out", "voice"],
            ["embedded", "in", "picture"],
            ["embedded", "out", "picture"],
            ["replacement", "in", "override"]
        ])
    );
    assert_eq!(joins[4]["source_time"], 2.0);
    assert_eq!(joins[4]["timeline_time"], 2.2);
    assert_eq!(
        joins[4]["fix"],
        json!({"source_time":1.8,"added_seconds":(2.0 - 1.8) / 2.0})
    );

    let fixed = s.mcp("verify_timeline", json!({"project":path,"fixJoins":true}));
    assert_eq!(fixed["fixed_joins"].as_array().unwrap().len(), 5, "{fixed}");
    assert_eq!(fixed["joins"], json!([]));
    s.report(&["undo"], &path);
    assert_eq!(s.report(&["verify"], &path)["joins"], baseline["joins"]);
}

#[test]
fn snap_joins_restores_both_words_and_ripples_caption_layout_and_keyframes() {
    use plastic_core::model::{CaptionStyle, KeyProp, Keyframe, KeyframeTrack, Look, Word};
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2800, &[(0, 900), (1250, 1800), (2300, 2800)]);
    let path = s.0.join("test.plastic");
    let mut p = project(
        &source,
        2.8,
        vec![audio("left", 0.0, 0.5, 0.0), audio("right", 0.5, 1.0, 1.6)],
    );
    let words = vec![
        Word {
            text: "first".into(),
            start: time(0.0),
            end: time(0.25),
        },
        Word {
            text: "second".into(),
            start: time(0.30),
            end: time(0.55),
        },
    ];
    let style: CaptionStyle =
        serde_json::from_value(json!({"preset":"classic","position":null,"highlight":""})).unwrap();
    p.tracks.push(track(
        "captions",
        TrackKind::Caption,
        vec![item(
            "caption",
            0.25,
            0.8,
            Content::Caption {
                text: "first second".into(),
                style,
                words,
            },
        )],
    ));
    let look = Look {
        keyframes: vec![KeyframeTrack {
            property: KeyProp::X,
            keyframes: vec![Keyframe {
                time: time(0.4),
                value: 80.0,
                ease: None,
            }],
            ease_in_out: false,
            repeat: None,
        }],
        ..Look::default()
    };
    p.tracks.push(track(
        "graphics",
        TrackKind::Video,
        vec![item(
            "title",
            0.2,
            0.85,
            Content::Text {
                text: "title".into(),
                style: Default::default(),
                look,
            },
        )],
    ));
    p.tracks.push(track(
        "layout",
        TrackKind::Layout,
        vec![item(
            "window",
            0.55,
            0.95,
            Content::LayoutZoom {
                zoom: Default::default(),
            },
        )],
    ));
    p.save(&path).unwrap();
    transcript(&path, &[("first", 0.25, 0.87), ("second", 1.27, 1.80)]);

    let r = s.report(&["jumpcut", "--snap-joins"], &path);
    assert_eq!(r["joins"], json!([]));
    assert_eq!(r["fixed_joins"].as_array().unwrap().len(), 2);
    near(seconds(&r["duration_before"]), 1.0);
    near(seconds(&r["duration"]), 1.75);
    let fixed = Project::load(&path).unwrap();
    let voice = &fixed.tracks[0].items;
    assert_eq!(voice[0].end, time(0.9));
    assert_eq!(voice[1].start, voice[0].end, "no voice overlap or gap");
    assert_eq!(voice[1].content.sound().unwrap().1, time(1.25));
    assert_eq!(
        s.report(&["verify", "--fix-joins"], &path)["fixed_joins"],
        json!([])
    );
    let caption = &fixed.tracks[1].items[0];
    let Content::Caption { words, .. } = &caption.content else {
        panic!()
    };
    assert_eq!(caption.start + words[0].end, time(0.5));
    assert_eq!(caption.start + words[1].start, time(1.30));
    assert_eq!(caption.start + words[1].end, time(1.55));
    let title = &fixed.tracks[2].items[0];
    let Content::Text { look, .. } = &title.content else {
        panic!()
    };
    assert_eq!(
        title.start + look.keyframes[0].keyframes[0].time,
        time(1.35)
    );
    assert_eq!(title.end, time(1.60));
    let window = &fixed.tracks[3].items[0];
    assert_eq!((window.start, window.end), (time(1.30), time(1.70)));
    s.report(&["undo"], &path);
    assert_eq!(Project::load(&path).unwrap(), p);
}

#[test]
fn heal_rejoins_source_and_ripples_words_graphics_and_markers_in_one_undo() {
    use plastic_core::model::{CaptionStyle, KeyProp, Keyframe, KeyframeTrack, Look, Marker, Word};
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 1350)]);
    let path = s.0.join("test.plastic");
    let mut p = project(
        &source,
        2.0,
        vec![audio("a", 0.0, 0.5, 0.0), audio("b", 0.5, 1.0, 0.9)],
    );
    let style: CaptionStyle =
        serde_json::from_value(json!({"preset":"classic","position":null,"highlight":""})).unwrap();
    p.tracks.push(track(
        "captions",
        TrackKind::Caption,
        vec![item(
            "caption",
            0.3,
            0.9,
            Content::Caption {
                text: "next".into(),
                style,
                words: vec![Word {
                    text: "next".into(),
                    start: time(0.3),
                    end: time(0.5),
                }],
            },
        )],
    ));
    let look = Look {
        keyframes: vec![KeyframeTrack {
            property: KeyProp::X,
            keyframes: vec![Keyframe {
                time: time(0.4),
                value: 80.0,
                ease: None,
            }],
            ease_in_out: false,
            repeat: None,
        }],
        ..Look::default()
    };
    p.tracks.push(track(
        "graphics",
        TrackKind::Video,
        vec![item(
            "title",
            0.2,
            0.8,
            Content::Text {
                text: "title".into(),
                style: Default::default(),
                look,
            },
        )],
    ));
    p.markers.push(Marker {
        id: "mark".into(),
        name: "mark".into(),
        at: time(0.5),
    });
    p.save(&path).unwrap();
    transcript(&path, &[("basically", 0.4, 0.75)]);

    let result = s.report(&["verify", "--fix-joins", "--allow-heal"], &path);
    assert_eq!(result["fixed_joins"], json!([]));
    assert_eq!(result["joins"], json!([]));
    let heal = &result["healed_joins"][0];
    assert_eq!(heal["item"], "a");
    assert_eq!(heal["joined_item"], "b");
    assert_eq!(heal["edges"], json!(["a:out", "b:in"]));
    assert_eq!(heal["words"][0]["text"], "basically");
    near(seconds(&heal["source_start"]), 0.5);
    near(seconds(&heal["source_end"]), 0.9);
    let saved = Project::load(&path).unwrap();
    assert_eq!(saved.tracks[0].items, vec![audio("a", 0.0, 1.4, 0.0)]);
    let caption = &saved.tracks[1].items[0];
    let Content::Caption { words, .. } = &caption.content else {
        panic!()
    };
    assert_eq!(caption.start + words[0].start, time(1.0));
    assert_eq!(caption.end, time(1.3));
    let title = &saved.tracks[2].items[0];
    let Content::Text { look, .. } = &title.content else {
        panic!()
    };
    assert_eq!(title.start + look.keyframes[0].keyframes[0].time, time(1.0));
    assert_eq!(saved.markers[0].at, time(0.9));
    s.report(&["undo"], &path);
    assert_eq!(Project::load(&path).unwrap(), p);
}

#[test]
fn fix_joins_heals_a_recorded_filler_but_keeps_a_later_manual_split() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(500, 600)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("voice", 0.0, 2.0, 0.0)]).save(&path).unwrap();
    transcript(&path, &[("um", 0.52, 0.58)]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    near(seconds(&cut["removed_seconds"]), 0.130);
    let p = Project::load(&path).unwrap();
    let items = &p.tracks[0].items;
    assert_eq!(items.len(), 2);
    let mark = &items[0].unsupported["plastic_jumpcut"][0];
    assert_eq!(mark, &items[1].unsupported["plastic_jumpcut"][0]);
    assert_eq!(mark["reason"], "filler");
    assert_eq!(mark["words"], json!(["um"]));
    near(seconds(&mark["from"]), 0.485);
    near(seconds(&mark["to"]), 0.615);

    // Reproduce a recorded cut from before crossfades. Only its right edge is flagged.
    remove_crossfade_metadata(&path);
    wav(&source, 2000, &[(570, 750)]);
    assert_eq!(s.report(&["verify"], &path)["joins"][0]["side"], "in");
    let ops = s.0.join("split.json");
    fs::write(&ops, serde_json::to_vec(&json!([
        {"op":"split","item":items[0].id,"at":"0.2s"},
        {"op":"trim_end","item":items[1].id,"end":"1.8s"}
    ])).unwrap()).unwrap();
    let split = report(s.cli().args(["edit", "--ops"]).arg(&ops).arg(&path).arg("--json").output().unwrap());
    assert_eq!(split["applied"], 2);
    let cut_bytes = fs::read(path.join("project.json")).unwrap();
    let fixed = s.mcp("verify_timeline", json!({"project":path,"fixJoins":true}));
    assert_eq!(fixed["healed_joins"].as_array().unwrap().len(), 1, "{fixed}");
    near(seconds(&fixed["healed_joins"][0]["added_seconds"]), 0.130);
    near(seconds(&fixed["duration"]), 1.93);
    let healed = Project::load(&path).unwrap();
    assert_eq!(healed.tracks[0].items.len(), 2);
    assert_eq!(healed.tracks[0].items[0].end, time(0.2));
    assert_eq!(healed.tracks[0].items[1].content.sound().unwrap().1, time(0.2));
    s.report(&["undo"], &path);
    assert_eq!(fs::read(path.join("project.json")).unwrap(), cut_bytes);
}

#[test]
fn fix_joins_keeps_unflagged_recorded_fillers_cut() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 4000, &[(500, 600), (1500, 1600), (2500, 2600)]);
    let path = s.0.join("test.plastic");
    project(&source, 4.0, vec![audio("voice", 0.0, 4.0, 0.0)])
        .save(&path).unwrap();
    transcript(&path, &[("um", 0.52, 0.58), ("uh", 1.52, 1.58), ("yeah", 2.52, 2.58)]);
    let cut = s.report(&["jumpcut", "--fillers"], &path);
    assert_eq!(cut["cuts"].as_array().unwrap().len(), 3);
    remove_crossfade_metadata(&path);
    assert_eq!(s.report(&["verify"], &path)["joins"], json!([]));
    let clean = fs::read(path.join("project.json")).unwrap();
    let untouched = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(untouched["healed_joins"], json!([]));
    assert_eq!(untouched["fixed_joins"], json!([]));
    assert_eq!(untouched["faded_joins"], json!([]));
    assert_eq!(fs::read(path.join("project.json")).unwrap(), clean);
    wav(&source, 4000, &[(500, 600), (1570, 1750), (2500, 2600)]);
    let report = s.report(&["verify"], &path);
    assert_eq!(report["joins"].as_array().unwrap().len(), 1);
    assert_eq!(report["joins"][0]["side"], "in");
    near(seconds(&report["joins"][0]["source_time"]), 1.615);

    let fixed = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(fixed["healed_joins"].as_array().unwrap().len(), 1, "{fixed}");
    near(seconds(&fixed["healed_joins"][0]["added_seconds"]), 0.130);
    assert_eq!(fixed["joins"], json!([]));
    let saved = Project::load(&path).unwrap();
    assert_eq!(saved.duration(), time(3.740));
    let clips = &saved.tracks[0].items;
    assert_eq!(clips.len(), 3);
    assert_eq!(clips[0].end, time(0.485));
    assert_eq!(clips[1].content.sound().unwrap().1, time(0.615));
    assert_eq!(clips[1].end, time(2.355));
    assert_eq!(clips[2].content.sound().unwrap().1, time(2.615));
}

#[test]
fn fix_joins_repairs_outer_flag_after_healing_its_clip() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(500, 600), (1000, 1100)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("voice", 0.0, 1.5, 0.0)])
        .save(&path).unwrap();
    transcript(&path, &[("um", 0.52, 0.58), ("uh", 1.02, 1.08)]);
    assert_eq!(s.report(&["jumpcut", "--fillers"], &path)["cuts"].as_array().unwrap().len(), 2);
    remove_crossfade_metadata(&path);
    wav(&source, 2000, &[(570, 750), (1070, 1250), (1400, 1600)]);
    let before = s.report(&["verify"], &path);
    let edges = |report: &Value| report["joins"].as_array().unwrap().iter()
        .map(|j| (j["side"].as_str().unwrap().to_owned(), seconds(&j["source_time"])))
        .collect::<Vec<_>>();
    assert_eq!(edges(&before), [("in".into(), 0.615), ("in".into(), 1.115), ("out".into(), 1.5)]);

    let repaired = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(repaired["healed_joins"].as_array().unwrap().len(), 2, "{repaired}");
    assert_eq!(repaired["fixed_joins"].as_array().unwrap().len(), 1, "{repaired}");
    assert_eq!(repaired["joins"], json!([]));
    let saved = Project::load(&path).unwrap();
    assert_eq!(saved.tracks[0].items.len(), 1);
    near(saved.duration().secs(), 1.6);
    let bytes = fs::read(path.join("project.json")).unwrap();
    let rerun = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(rerun["revision"], repaired["revision"]);
    assert_eq!(fs::read(path.join("project.json")).unwrap(), bytes);
}

#[test]
fn fix_joins_does_not_heal_an_unclassified_deletion() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 1350)]);
    let path = s.0.join("test.plastic");
    let p = project(
        &source,
        2.0,
        vec![audio("left", 0.0, 0.5, 0.0), audio("right", 0.5, 1.0, 0.9)],
    );
    p.save(&path).unwrap();
    let before = fs::read(path.join("project.json")).unwrap();
    let result = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(result["healed_joins"], json!([]));
    assert_eq!(result["duration"], 1.0);
    assert_eq!(result["faded_joins"][0]["item"], "left");
    assert_eq!(result["faded_joins"][0]["fade_seconds"], 0.015);
    let saved = Project::load(&path).unwrap();
    assert_eq!(
        saved.tracks[0].items[1].content.sound().unwrap().1,
        time(0.9)
    );
    assert_eq!(saved.tracks[0].items[0].end, time(0.5));
    assert_eq!(
        saved.tracks[0].items[0].content.sound().unwrap().2.fade_out,
        Some(time(0.015))
    );
    let second = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(
        second["faded_joins"],
        json!([]),
        "do not reapply the same fade"
    );
    assert_eq!(second["revision"], result["revision"]);
    assert_eq!(Project::load(&path).unwrap(), saved);
    s.report(&["undo"], &path);
    assert_eq!(fs::read(path.join("project.json")).unwrap(), before);
}

#[test]
fn an_unknown_provenance_reason_cannot_authorize_healing() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 1350)]);
    let path = s.0.join("test.plastic");
    let mut p = project(
        &source, 2.0,
        vec![audio("left", 0.0, 0.5, 0.0), audio("right", 0.5, 1.0, 0.9)],
    );
    let media = p.tracks[0].items[0].content.sound().unwrap().0.to_owned();
    for item in &mut p.tracks[0].items {
        item.unsupported.insert("plastic_jumpcut".into(), json!([
            {"media":media,"from":0.5,"to":0.9,"reason":"manual","words":[]}
        ]));
    }
    p.save(&path).unwrap();
    let result = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(result["healed_joins"], json!([]));
    let saved = Project::load(&path).unwrap();
    assert_eq!(saved.tracks[0].items.len(), 2);
    assert_eq!(saved.tracks[0].items[1].content.sound().unwrap().1, time(0.9));
}

#[test]
fn recorded_audio_cannot_authorize_an_unrecorded_picture_cut() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    let picture = s.0.join("picture.mp4");
    wav(&source, 2000, &[(500, 600)]);
    assert!(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=32x32:r=30:d=2", "-c:v", "libx264",
    ]).arg(&picture).status().unwrap().success());
    let video = |id, start, end, src| item(id, start, end, Content::Video {
        media: "picture".into(), src_in: time(src), audio: None, audio_source: None,
        look: Default::default(), speed: Default::default(),
    });
    for recorded in [true, false] {
        let path = s.0.join(format!("picture-{recorded}.plastic"));
        let mut p = project(&source, 2.0, vec![audio("voice", 0.0, 2.0, 0.0)]);
        p.media.insert("picture".into(), Media {
            name: "picture".into(), path: picture.clone(),
            kind: MediaKind::Video { width: 32, height: 32, duration: time(2.0), has_audio: false },
        });
        if recorded {
            p.tracks.push(track("camera", TrackKind::Video, vec![video("camera", 0.0, 2.0, 0.0)]));
        }
        p.save(&path).unwrap();
        transcript(&path, &[("um", 0.52, 0.58)]);
        s.report(&["jumpcut", "--fillers"], &path);
        let mut cut = Project::load(&path).unwrap();
        if !recorded {
            cut.tracks.push(track("camera", TrackKind::Video, vec![
                video("picture-left", 0.0, 0.485, 0.0),
                video("picture-right", 0.485, 1.87, 0.615),
            ]));
            cut.save(&path).unwrap();
        }
        remove_crossfade_metadata(&path);
        wav(&source, 2000, &[(0, 2000)]);
        let result = s.report(&["verify", "--fix-joins"], &path);
        let saved = Project::load(&path).unwrap();
        if recorded {
            assert_eq!(result["healed_joins"].as_array().unwrap().len(), 1, "{result}");
            assert_eq!(saved.tracks[1], p.tracks[1]);
        } else {
            assert_eq!(result["healed_joins"], json!([]), "{result}");
            assert_eq!(saved.tracks[1], cut.tracks[1]);
        }
        wav(&source, 2000, &[(500, 600)]);
    }
}

#[test]
fn clean_extension_takes_priority_over_healing() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 750), (1000, 1300)]);
    let path = s.0.join("test.plastic");
    project(
        &source,
        2.0,
        vec![audio("left", 0.0, 0.5, 0.0), audio("right", 0.5, 1.0, 0.9)],
    )
    .save(&path)
    .unwrap();
    let baseline = s.report(&["verify"], &path);
    near(seconds(&baseline["joins"][0]["fix"]["source_time"]), 0.75);

    // Even when the operator authorizes healing, this join only needs the gap.
    let result = s.mcp(
        "verify_timeline",
        json!({"project":path,"fixJoins":true,"allowHeal":true}),
    );
    assert_eq!(result["healed_joins"], json!([]));
    assert_eq!(result["fixed_joins"][0]["item"], "left");
    assert_eq!(result["joins"], json!([]));
    let saved = Project::load(&path).unwrap();
    assert_eq!(
        saved.tracks[0].items,
        vec![
            audio("left", 0.0, 0.75, 0.0),
            audio("right", 0.75, 1.25, 0.9)
        ]
    );
}

#[test]
fn authorized_heal_does_not_duplicate_source_played_on_another_track() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 1350)]);
    let path = s.0.join("test.plastic");
    let mut p = project(
        &source,
        2.0,
        vec![audio("left", 0.0, 0.5, 0.0), audio("right", 0.5, 1.0, 0.9)],
    );
    p.tracks.push(track(
        "second",
        TrackKind::Audio,
        vec![audio("already-played", 0.5, 0.65, 0.6)],
    ));
    p.save(&path).unwrap();
    let result = s.report(&["verify", "--fix-joins", "--allow-heal"], &path);
    assert_eq!(result["healed_joins"], json!([]), "{result}");
    assert_eq!(result["duration"], 1.0);
    let left = result["joins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|join| join["item"] == "left")
        .unwrap();
    assert_eq!(
        left["kept_reason"],
        "restored source already plays elsewhere"
    );
    let saved = Project::load(&path).unwrap();
    assert_eq!(saved.tracks[0].items.len(), 2);
    assert_eq!(saved.tracks[1].items[0].start, time(0.5));
}

#[test]
fn repair_does_not_ripple_a_locked_track() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 1800, &[(0, 650)]);
    let path = s.0.join("test.plastic");
    let mut p = project(&source, 1.8, vec![audio("voice", 0.0, 0.5, 0.0)]);
    let mut locked = track(
        "titles",
        TrackKind::Video,
        vec![item(
            "locked",
            0.6,
            1.0,
            Content::Text {
                text: "locked".into(),
                style: Default::default(),
                look: Default::default(),
            },
        )],
    );
    locked.locked = true;
    p.tracks.push(locked);
    p.save(&path).unwrap();
    let result = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(result["duration"], 1.0);
    assert_eq!(
        result["joins"][0]["kept_reason"],
        "ripple would change a locked track"
    );
    assert_eq!(result["faded_joins"][0]["item"], "voice");
    assert_eq!(Project::load(&path).unwrap().tracks[1], p.tracks[1]);
}

#[test]
fn verify_does_not_fade_a_continuous_source_split() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 950)]);
    let path = s.0.join("test.plastic");
    let mut tiny = audio("sub-sample", 1.1, 1.2, 0.5);
    tiny.start = time(1.1) + Time(1);
    tiny.end = tiny.start + Time(1);
    project(
        &source,
        2.0,
        vec![
            audio("left", 0.0, 0.5, 0.0),
            audio("right", 0.5, 1.0, 0.5),
            tiny,
        ],
    )
    .save(&path)
    .unwrap();
    let before = fs::read(path.join("project.json")).unwrap();
    let result = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(result["joins"], json!([]));
    assert_eq!(result["faded_joins"], json!([]));
    assert_eq!(fs::read(path.join("project.json")).unwrap(), before);
}

#[test]
fn heal_from_cut_in_restores_the_matching_picture_and_voice() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(420, 1200)]);
    let path = s.0.join("test.plastic");
    let mut p = project(
        &source,
        2.0,
        vec![audio("a", 0.0, 0.5, 0.0), audio("b", 0.5, 1.0, 0.8)],
    );
    let picture = s.0.join("picture.mp4");
    let encode = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=32x32:r=30:d=2",
            "-c:v",
            "libx264",
        ])
        .arg(&picture)
        .output()
        .unwrap();
    assert!(
        encode.status.success(),
        "{}",
        String::from_utf8_lossy(&encode.stderr)
    );
    p.media.insert(
        "cam".into(),
        Media {
            name: "cam".into(),
            path: picture,
            kind: MediaKind::Video {
                width: 32,
                height: 32,
                duration: time(2.0),
                has_audio: false,
            },
        },
    );
    let video = |id, start, end, src_in| {
        item(
            id,
            start,
            end,
            Content::Video {
                media: "cam".into(),
                src_in: time(src_in),
                speed: Speed::default(),
                audio: None,
                audio_source: None,
                look: Default::default(),
            },
        )
    };
    p.tracks.push(track(
        "picture",
        TrackKind::Video,
        vec![video("cam-a", 0.0, 0.5, 0.0), video("cam-b", 0.5, 1.0, 0.8)],
    ));
    // The screen clock rounds the source gap 0.1 ms shorter than the voice.
    // Keep the framing edit and the original start of the right shot.
    let mut screen_b = video("screen-b", 0.5, 1.0, 0.7999);
    if let Content::Video { look, .. } = &mut screen_b.content {
        look.transform.scale = 1.5;
    }
    p.tracks.push(track(
        "screen",
        TrackKind::Video,
        vec![video("screen-a", 0.0, 0.5, 0.0), screen_b.clone()],
    ));
    p.save(&path).unwrap();

    let result = s.report(&["verify", "--fix-joins", "--allow-heal"], &path);
    assert_eq!(result["healed_joins"][0]["edges"], json!(["a:out", "b:in"]));
    assert_eq!(result["joins"], json!([]));
    let saved = Project::load(&path).unwrap();
    assert_eq!(saved.tracks[0].items, vec![audio("a", 0.0, 1.3, 0.0)]);
    assert_eq!(saved.tracks[1].items, vec![video("cam-a", 0.0, 1.3, 0.0)]);
    screen_b.start = time(0.8);
    screen_b.end = time(1.3);
    assert_eq!(
        saved.tracks[2].items,
        vec![video("screen-a", 0.0, 0.8, 0.0), screen_b]
    );
}

#[test]
fn fix_joins_keeps_edges_blocked_by_retakes_source_bounds_and_extension_cap() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 6000, &[(0, 500), (1000, 2000), (2700, 5500)]);
    let path = s.0.join("test.plastic");
    let p = project(
        &source,
        6.0,
        vec![
            audio("media-start", 0.0, 0.7, 0.25),
            audio("retake-left", 0.7, 1.2, 1.0),
            // Overlapping source makes this a retake, not a removed interval.
            audio("retake-right", 1.2, 1.9, 1.45),
            audio("over-cap", 1.9, 2.3, 2.6),
        ],
    );
    p.save(&path).unwrap();
    let r = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(r["fixed_joins"], json!([]));
    let joins = r["joins"].as_array().unwrap();
    assert_eq!(joins.len(), 4, "{joins:?}");
    for (id, reason) in [
        ("media-start", "source media boundary before a clean gap"),
        ("retake-left", "retake boundary"),
        ("retake-right", "retake boundary"),
        ("over-cap", "no clean gap within 1.5 s"),
    ] {
        let join = joins.iter().find(|j| j["item"] == id).unwrap();
        assert!(join["fix"].is_null());
        assert!(
            join["kept_reason"].as_str().unwrap().contains(reason),
            "{join}"
        );
    }
    assert_eq!(r["faded_joins"].as_array().unwrap().len(), 4);
    s.report(&["undo"], &path);
    assert_eq!(Project::load(&path).unwrap(), p);
}

#[test]
fn fix_joins_does_not_extend_into_another_audible_track() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(0, 650), (1200, 1800)]);
    let path = s.0.join("test.plastic");
    let mut p = project(&source, 2.0, vec![audio("cut", 0.0, 0.5, 0.0)]);
    p.tracks.push(track(
        "other",
        TrackKind::Audio,
        vec![audio("crosses", 0.1, 0.9, 1.1)],
    ));
    p.save(&path).unwrap();
    let report = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(report["fixed_joins"], json!([]));
    assert_eq!(
        report["joins"][0]["kept_reason"],
        "another audible clip crosses the ripple point"
    );
    assert_eq!(report["faded_joins"][0]["item"], "cut");
    s.report(&["undo"], &path);
    assert_eq!(Project::load(&path).unwrap(), p);
}

#[test]
fn fix_joins_uses_source_words_to_skip_a_quiet_dip_inside_the_word() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 1800, &[(0, 600), (680, 1080), (1500, 1800)]);
    let path = s.0.join("test.plastic");
    project(&source, 1.8, vec![audio("word", 0.0, 0.5, 0.0)])
        .save(&path)
        .unwrap();

    let before = s.report(&["verify"], &path);
    near(seconds(&before["joins"][0]["fix"]["source_time"]), 0.6);
    transcript(&path, &[("whole", 0.2, 1.0)]);
    let after = s.report(&["verify", "--fix-joins"], &path);
    near(seconds(&after["fixed_joins"][0]["source_time"]), 1.08);
    near(Project::load(&path).unwrap().duration().secs(), 1.08);
    assert_eq!(after["joins"], json!([]));
}

#[test]
fn fix_joins_restores_padded_transcript_edges_beyond_the_gap_search() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(
        &source,
        6000,
        &[(0, 2000, 4000), (2000, 4000, 500), (4000, 6000, 4000)],
    );
    for (id, side, start, end, word, expected) in [
        ("out", "out", 0.0, 0.5, ("long", 0.2, 2.0), 2.02),
        ("in", "in", 5.5, 6.0, ("word", 4.0, 5.8), 3.98),
    ] {
        let path = s.0.join(format!("{id}.plastic"));
        project(&source, 6.0, vec![audio(id, 0.0, end - start, start)])
            .save(&path)
            .unwrap();
        let before = s.report(&["verify"], &path);
        assert_eq!(before["joins"][0]["side"], side);
        assert!(before["joins"][0]["fix"].is_null());
        transcript(&path, &[word]);

        let result = s.report(&["verify", "--fix-joins"], &path);
        assert_eq!(result["joins"], json!([]));
        assert_eq!(result["faded_joins"], json!([]));
        assert_eq!(result["fixed_joins"][0]["side"], side);
        near(seconds(&result["fixed_joins"][0]["source_time"]), expected);
        let saved = Project::load(&path).unwrap();
        let clip = &saved.tracks[0].items[0];
        near(clip.end.secs(), 2.02);
        near(
            clip.content.sound().unwrap().1.secs(),
            if side == "in" { 3.98 } else { 0.0 },
        );
    }
}

#[test]
fn fix_joins_reports_a_fade_without_hiding_a_mid_speech_source_cut() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 4000, &[(0, 4000)]);
    let path = s.0.join("test.plastic");
    let p = project(&source, 4.0, vec![audio("voice", 0.0, 0.5, 0.0)]);
    p.save(&path).unwrap();
    transcript(&path, &[("whole", 0.2, 1.8)]);

    let result = s.report(&["verify", "--fix-joins"], &path);
    assert_eq!(result["fixed_joins"], json!([]));
    let fade = &result["faded_joins"][0];
    assert_eq!(fade["item"], "voice");
    assert_eq!(fade["side"], "out");
    near(seconds(&fade["source_time"]), 1.82);
    near(seconds(&fade["fade_seconds"]), 0.015);
    let gain = Project::load(&path).unwrap().tracks[0].items[0]
        .content
        .sound()
        .unwrap()
        .2;
    assert_eq!(gain.fade_out, Some(time(0.015)));
    let recheck = s.report(&["verify"], &path);
    assert_eq!(recheck["joins"][0]["message"], "mid-speech join");
    near(seconds(&recheck["joins"][0]["source_time"]), 1.82);
    s.report(&["undo"], &path);
    assert_eq!(Project::load(&path).unwrap(), p);
}

#[test]
fn verify_detects_quieter_in_points_but_still_requires_sound_on_both_sides() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav_levels(
        &source,
        2000,
        &[
            (240, 360, 200),    // sustained below −42 dBFS
            (440, 560, 750),    // between the new in-point and legacy thresholds
            (940, 1060, 900),   // sustained at −31.2 dBFS
            (1470, 1530, 900),  // same peak, but only 30 ms on each side
            (1750, 1800, 4000), // loud audio only after the cut
        ],
    );
    let path = s.0.join("test.plastic");
    project(
        &source,
        2.0,
        vec![
            audio("below-floor", 0.8, 0.95, 0.3),
            audio("quiet", 0.0, 0.15, 0.5),
            audio("speech", 0.2, 0.35, 1.0),
            audio("short", 0.4, 0.55, 1.5),
            audio("one-sided", 0.6, 0.75, 1.75),
        ],
    )
    .save(&path)
    .unwrap();
    let r = s.report(&["verify"], &path);
    let joins = r["joins"].as_array().unwrap();
    assert_eq!(joins.len(), 3, "{r}");
    assert_eq!(joins[0]["item"], "quiet");
    assert_eq!(joins[0]["message"], "mid-speech in-point (IN_MID)");
    assert_eq!(joins[1]["item"], "speech");
    assert_eq!(joins[2]["item"], "short");
    assert_eq!(joins[2]["message"], "mid-speech in-point (IN_MID)");
    assert!(joins.iter().all(|join| join["side"] == "in"), "{r}");
}

#[test]
fn verify_hears_single_channel_and_antiphase_stereo() {
    let s = Scratch::new();
    let stereo = s.0.join("voice.wav");
    wav_channels(
        &stereo,
        1600,
        &[&[(400, 600, 900), (900, 1100, 900)], &[(900, 1100, -900)]],
    );
    let path = s.0.join("test.plastic");
    project(
        &stereo,
        1.6,
        vec![
            audio("left-only", 0.0, 0.2, 0.5),
            audio("antiphase", 0.3, 0.5, 1.0),
        ],
    )
    .save(&path)
    .unwrap();
    let result = s.report(&["verify"], &path);
    let flags: Vec<_> = result["joins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| (&j["item"], &j["side"]))
        .collect();
    assert_eq!(
        json!(flags),
        json!([["left-only", "in"], ["antiphase", "in"]])
    );
}

#[test]
fn export_warns_and_still_writes_video_with_join_details() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 2000, &[(300, 700)]);
    let path = s.0.join("test.plastic");
    project(&source, 2.0, vec![audio("speech", 0.0, 0.5, 0.5)])
        .save(&path)
        .unwrap();
    let out = s.0.join("export.mp4");
    let output = s
        .cli()
        .arg("export")
        .arg(&path)
        .arg(&out)
        .args(["--json", "--no-mattes"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("warning: mid-speech join at 0.000s (speech In)"),
        "{stderr}"
    );
    let result = report(output);
    assert_eq!(result["joins"][0]["item"], "speech");
    assert_eq!(result["joins"][0]["side"], "in");
    assert_eq!(result["joins"][0]["timeline_time"], 0.0);
    assert!(fs::metadata(out).unwrap().len() > 0);
}

#[test]
fn range_render_reports_only_joins_in_the_export() {
    let s = Scratch::new();
    let source = s.0.join("voice.wav");
    wav(&source, 1000, &[(0, 1000)]);
    let path = s.0.join("test.plastic");
    project(
        &source,
        1.0,
        vec![
            audio("before", 0.25, 0.75, 0.15),
            audio("inside", 1.25, 1.75, 0.15),
            audio("after", 2.25, 2.75, 0.15),
        ],
    )
    .save(&path)
    .unwrap();
    let verified = s.report(&["verify"], &path);
    let output = s.cli().arg("render").arg(&path).arg("--out").arg(s.0.join("range.mp4"))
        .args(["--from", "1", "--to", "2", "--json", "--no-mattes"]).output().unwrap();
    let rendered = report(output);
    let times = |report: &Value| {
        report["joins"].as_array().unwrap().iter()
            .map(|join| join["timeline_time"].as_f64().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(times(&verified), [0.25, 0.75, 1.25, 1.75, 2.25, 2.75]);
    assert_eq!(times(&rendered), [1.25, 1.75]);
}

#[test]
fn agent_docs_publish_the_join_workflow() {
    let s = Scratch::new();
    let read = |topic| {
        let output = s.cli().args(["docs", topic]).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let skill = read("skill");
    assert!(skill.contains("Do not write scripts that cut at transcript timestamps."));
    assert!(skill.contains("after word removal and fix each mid-speech join before export"));
    let audio = read("audio");
    let remove = audio
        .find("plastic jumpcut ./demo.plastic --fillers --retakes --dry-run")
        .unwrap();
    let fix = audio
        .find("plastic verify ./demo.plastic --fix-joins")
        .unwrap();
    let verify = audio.find("plastic verify ./demo.plastic\n").unwrap();
    assert!(remove < fix && fix < verify);
    let verify = read("verify");
    assert!(
        verify.contains("trim_start")
            && verify.contains("trim_end")
            && verify.contains("fixJoins: true")
    );
}

fn replay() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.local/fixtures/replay-prompting-habits")
}

fn replay_verify(s: &Scratch, path: &Path, fix: bool) -> Value {
    let mut cmd = s.cli();
    cmd.arg("verify").arg(path).arg("--json");
    if fix {
        cmd.args(["--fix-joins", "--allow-heal"]);
    }
    let output = cmd.output().unwrap();
    let result: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|err| panic!("{err}: {}", String::from_utf8_lossy(&output.stderr)));
    if !output.status.success() {
        let errors: Vec<_> = result["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["severity"] == "error")
            .collect();
        // This fixture checks audio joins, not Chromium draw speed under load.
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(result["problems"], json!([]));
        assert!(
            !errors.is_empty()
                && errors.iter().all(|f| f["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("code draw check timed out ("))),
            "{errors:?}"
        );
        eprintln!("{} unrelated graphics draw timeouts", errors.len());
    }
    result
}

#[test]
fn replay_excerpt_detects_the_cut_inside_basically() {
    let voice = replay().join("work/assets/cam_audio_proc.wav");
    if !voice.is_file() {
        eprintln!("skip: replay fixture is not installed");
        return;
    }
    let s = Scratch::new();
    let excerpt = s.0.join("excerpt.wav");
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", "79.5", "-i"])
        .arg(voice)
        .args(["-t", "2", "-map", "0:a:0", "-c:a", "pcm_s16le"])
        .arg(&excerpt)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = s.0.join("test.plastic");
    project(
        &excerpt,
        2.0,
        vec![audio("item-64455-1386", 17.29, 18.07, 0.06)],
    )
    .save(&path)
    .unwrap();
    let r = s.report(&["verify"], &path);
    let join = r["joins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["side"] == "out")
        .unwrap();
    assert_eq!(join["item"], "item-64455-1386");
    near(seconds(&join["timeline_time"]), 18.07);
    near(seconds(&join["source_time"]), 0.84);
    let fixed = s.report(&["verify", "--fix-joins"], &path);
    assert!(
        fixed["joins"]
            .as_array()
            .unwrap()
            .iter()
            .all(|j| j["side"] != "out")
    );
    let out = fixed["fixed_joins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["side"] == "out")
        .unwrap();
    let restored = seconds(&out["source_time"]) - 0.84;
    assert!((0.38..0.42).contains(&restored), "{out}");
}

#[test]
#[ignore = "requires the local replay project and its source recordings"]
fn replay_reports_all_known_cut_outs_and_fixes_available_gaps() {
    let s = Scratch::new();
    let path = s.0.join("replay.plastic");
    fs::create_dir(&path).unwrap();
    for file in ["project.json", "transcript.json"] {
        fs::copy(
            replay().join("library/prompting-habits.plastic").join(file),
            path.join(file),
        )
        .unwrap();
    }
    let before = replay_verify(&s, &path, false);
    let joins = before["joins"].as_array().unwrap();
    for expected in [
        14.43, 18.07, 41.93, 91.95, 121.48, 178.66, 223.19, 233.75, 239.42, 252.07, 306.63, 319.19,
        410.22, 415.54, 449.18, 468.71, 501.23, 503.92, 541.49, 573.51, 592.39, 706.55, 829.83,
        856.42, 857.00, 887.16, 905.45, 906.70, 943.52, 966.01, 1003.89, 1094.70, 1135.85,
    ] {
        assert!(
            joins.iter().any(|j| j["side"] == "out"
                && j["media"] == "camaudio"
                && (seconds(&j["timeline_time"]) - expected).abs() <= 1.0 / 30.0),
            "missing cut-out at {expected:.2}s"
        );
    }
    let in_count = joins.iter().filter(|j| j["side"] == "in").count();
    assert_eq!(in_count, 68, "cut-ins must be reported too");
    assert_eq!(joins.len() - in_count, 33);
    let after = replay_verify(&s, &path, true);
    assert_eq!(before["join_check_errors"], json!({}));
    assert_eq!(after["join_check_errors"], json!({}));
    assert_eq!(after["joins"], json!([]));
    assert_eq!(after["faded_joins"], json!([]));
    let repaired = after["fixed_joins"].as_array().unwrap();
    let healed = after["healed_joins"].as_array().unwrap();
    let basically = repaired
        .iter()
        .find(|j| j["item"] == "item-64455-1386" && j["side"] == "out")
        .unwrap();
    assert!((80.70..81.22).contains(&seconds(&basically["source_time"])));
    assert!(repaired.iter().all(|j| seconds(&j["added_seconds"]) > 0.0));
    let project = Project::load(&path).unwrap();
    let voice = plastic_core::plan::audio_segments_with_solo(&project);
    assert!(
        voice
            .windows(2)
            .all(|pair| pair[0].dst_end <= pair[1].dst_start)
    );
    assert_eq!(
        joins.len(),
        repaired.len()
            + healed
                .iter()
                .map(|j| j["edges"].as_array().unwrap().len())
                .sum::<usize>()
    );
    eprintln!(
        "{} cut-ins, {} cut-outs, {} extensions and {} heals",
        in_count,
        joins.len() - in_count,
        repaired.len(),
        healed.len(),
    );
}

#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;
use support::{Fixture, ffprobe, run};

const MEDIA: &str = include_str!("../../../skills/plastic/commands/media.md");
const AUDIO: &str = include_str!("../../../skills/plastic/commands/audio.md");

fn example<'a>(guide: &'a str, heading: &str) -> Vec<&'a str> {
    let code = guide
        .split_once(heading)
        .unwrap()
        .1
        .split_once("```sh\n")
        .unwrap()
        .1;
    let mut args = code.lines().next().unwrap().split_whitespace();
    assert_eq!(args.next(), Some("plastic"));
    args.map(|arg| {
        if arg == "./demo.plastic" {
            "$project"
        } else {
            arg
        }
    })
    .collect()
}

fn ffmpeg(f: &Fixture, args: &[&str]) -> Vec<u8> {
    let out = run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args(["-nostdin", "-v", "error"])
            .args(args),
        None,
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[test]
fn subject_guide_exports_a_silent_h264_mask_on_the_source_clock() {
    let f = Fixture::new();
    let portrait =
        support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png");
    ffmpeg(
        &f,
        &[
            "-loop",
            "1",
            "-framerate",
            "24",
            "-i",
            portrait.to_str().unwrap(),
            "-f",
            "lavfi",
            "-i",
            "sine=d=0.5",
            "-t",
            "0.5",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "1",
            "interview.mp4",
        ],
    );
    assert_eq!(ffprobe(&f.path("interview.mp4"))["streams"][1]["codec_type"], "audio");
    f.json(&["media", "add", "$project", "interview.mp4"]);
    let args = example(MEDIA, "### Write an MP4 mask");
    let report = f.json(&args);
    assert_eq!(report["first"], 0.125);
    assert_eq!(report["frames"], 4);
    assert_eq!(report["subjectShare"], 1.0);
    assert_eq!(report["cached"], false);
    let info = ffprobe(&f.path("mask.mp4"));
    assert!(
        info["format"]["format_name"]
            .as_str()
            .unwrap()
            .split(',')
            .any(|x| x == "mp4")
    );
    let streams = info["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0]["codec_name"], "h264");
    assert_eq!(streams[0]["r_frame_rate"], "24/1");
    assert_eq!(streams[0]["start_time"], "0.000000");
    let pixels = ffmpeg(
        &f,
        &[
            "-i", "mask.mp4", "-f", "rawvideo", "-pix_fmt", "gray", "-threads", "1", "-",
        ],
    );
    let (frames, tail) = pixels.as_chunks::<{ 320 * 180 }>();
    assert_eq!(frames.len(), 4);
    assert!(tail.is_empty());
    for frame in frames {
        assert_eq!(frame[95 * 320 + 150], 255);
        assert_eq!(frame[90 * 320 + 10], 0);
    }
    assert_eq!(f.json(&args)["cached"], true);
}

#[test]
fn audio_process_rejects_an_overlong_range_before_processing() {
    let f = Fixture::new();
    ffmpeg(
        &f,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=d=601:r=8000",
            "-threads",
            "1",
            "interview.wav",
        ],
    );
    f.json(&["media", "add", "$project", "interview.wav"]);
    let before = f.source();
    for range in [&[][..], &["--from", "0", "--to", "600.5"][..]] {
        let mut args = vec![
            "audio",
            "process",
            "$project",
            "interview",
            "--workflow",
            "voice-cleanup",
            "--deecho",
        ];
        args.extend_from_slice(range);
        let result = f.output(&args, None);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("up to ten minutes"));
    }
    assert_eq!(f.source(), before);
    let allowed = f.json(&[
        "audio",
        "process",
        "$project",
        "interview",
        "--workflow",
        "voice-cleanup",
        "--from",
        "0",
        "--to",
        "600",
    ]);
    assert_eq!(allowed["stems"].as_array().unwrap().len(), 2);
    assert_eq!(f.source()["project"]["tracks"], before["project"]["tracks"]);
}

#[test]
fn deecho_guide_imports_a_voice_and_its_removed_audio_at_excerpt_zero() {
    let f = Fixture::new();
    let local = plastic_media::separate::root();
    assert!(
        plastic_media::separate::is_ready(),
        "install the separator in the scratch HOME before this contract"
    );
    let model = f.path("home/Library/Application Support/plastic/separation");
    fs::create_dir_all(model.parent().unwrap()).unwrap();
    support::passed(run(
        Command::new("/bin/cp")
            .args(["-c", "-R"])
            .arg(local)
            .arg(model),
        None,
    ));
    support::passed(run(
        Command::new("/usr/bin/say")
            .args(["-v", "Samantha", "-o"])
            .arg(f.path("dry.aiff"))
            .arg("Follow the river home, across the fields, and home again.")
            .env("HOME", f.path("home"))
            .env("TMPDIR", &f.dir.0),
        None,
    ));
    ffmpeg(
        &f,
        &[
            "-i",
            "dry.aiff",
            "-af",
            "aecho=0.8:0.7:180|330:0.4|0.25",
            "-ac",
            "2",
            "-ar",
            "48000",
            "interview.wav",
        ],
    );
    f.json(&["media", "add", "$project", "interview.wav"]);
    let before = f.source();
    let original = fs::read(f.path("interview.wav")).unwrap();
    let args = example(AUDIO, "### Reduce echo in an excerpt");
    let report = f.json(&args);
    assert_eq!(report["clips_placed"], 0);
    let stems = report["stems"].as_array().unwrap();
    assert_eq!(
        stems
            .iter()
            .map(|s| s["label"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["voice", "no_voice"]
    );
    let listing = f.json(&["media", "ls", "$project"]);
    let stem_path = |stem: &Value| -> &Path {
        let row = listing["media"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == stem["id"])
            .unwrap();
        Path::new(row["path"].as_str().unwrap())
    };
    let samples = |name: &Path, range: &[&str]| {
        let mut args = vec!["-i", name.to_str().unwrap()];
        args.extend_from_slice(range);
        args.extend(["-f", "f32le", "-"]);
        ffmpeg(&f, &args)
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect::<Vec<_>>()
    };
    let voice = samples(stem_path(&stems[0]), &[]);
    let removed = samples(stem_path(&stems[1]), &[]);
    let excerpt = samples(Path::new("interview.wav"), &["-ss", "1", "-t", "1.5"]);
    for stem in stems {
        let info = ffprobe(stem_path(stem));
        assert_eq!(info["streams"][0]["duration_ts"], 72_000);
    }
    assert_eq!(voice.len(), 144_000);
    assert_eq!(removed.len(), voice.len());
    assert_eq!(excerpt.len(), voice.len());
    assert!(voice.iter().any(|x| x.abs() > 0.01));
    assert!(removed.iter().any(|x| x.abs() > 0.01));
    assert!(
        voice
            .iter()
            .zip(&removed)
            .zip(&excerpt)
            .all(|((v, r), src)| (v + r - src).abs() < 0.0001)
    );
    let noise_cleanup = f.json(
        &args
            .into_iter()
            .filter(|arg| *arg != "--deecho")
            .collect::<Vec<_>>(),
    );
    let clean = noise_cleanup["stems"][0]["id"].as_str().unwrap();
    let listing = f.json(&["media", "ls", "$project"]);
    let clean_path = listing["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == clean)
        .unwrap()["path"]
        .as_str()
        .unwrap();
    let clean = samples(Path::new(clean_path), &[]);
    assert_eq!(clean.len(), voice.len());
    assert!(
        voice
            .iter()
            .zip(clean)
            .any(|(deecho, cleanup)| (deecho - cleanup).abs() > 0.01),
        "--deecho must actually change the voice treatment"
    );
    assert_eq!(f.source()["project"]["tracks"], before["project"]["tracks"]);
    assert_eq!(fs::read(f.path("interview.wav")).unwrap(), original);
}

#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
use std::process::Command;
use support::{Fixture, ffprobe, passed, run};

const W: usize = 320;
const H: usize = 180;
const FACE: usize = 95 * W + 150;
const BACKGROUND: usize = 90 * W + 55;

fn portrait() -> std::path::PathBuf {
    support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png")
}

fn decode(f: &Fixture, file: &str, pixels: &str) -> Vec<u8> {
    let result = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(f.path(file))
            .args(["-pix_fmt", pixels, "-f", "rawvideo", "-threads", "1", "-"]),
        None,
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    result.stdout
}

#[test]
fn video_occlusion_mp4_tracks_the_person_and_clears_on_the_cut() {
    let f = Fixture::new();
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-loop",
                "1",
                "-framerate",
                "8",
                "-t",
                "0.5",
                "-i",
            ])
            .arg(portrait())
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=black:s=320x180:r=8:d=0.5",
                "-filter_complex_threads",
                "1",
                "-filter_complex",
                "[0:v]format=yuv420p,setsar=1[p];[p][1:v]concat=n=2:v=1:a=0",
                "-an",
                "-r",
                "8",
                "-c:v",
                "libx264",
                "-threads",
                "1",
            ])
            .arg(f.path("cut.mp4")),
        None,
    ));
    let report = f.json(&[
        "media",
        "matte",
        "$project",
        "cut.mp4",
        "--from",
        "0.25",
        "--to",
        "0.875",
        "--occlusion",
        "--out",
        "mask.mp4",
    ]);
    assert_eq!(report["first"], 0.25);
    assert_eq!(report["frames"], 6);
    assert!((report["subjectShare"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-12);
    let stream = ffprobe(&f.path("mask.mp4"))["streams"][0].clone();
    assert_eq!(stream["codec_name"], "h264");
    assert_eq!(stream["r_frame_rate"], "8/1");
    assert_eq!(stream["nb_frames"], "6");
    let mask = decode(&f, "mask.mp4", "gray");
    let (frames, tail) = mask.as_chunks::<{ W * H }>();
    assert!(tail.is_empty());
    assert_eq!(frames.len(), 6);
    for (i, pixels) in frames.iter().enumerate() {
        assert_eq!(pixels[FACE], if i < 2 { 255 } else { 0 });
        assert_eq!(pixels[BACKGROUND], 0);
        assert!(
            pixels
                .iter()
                .all(|&alpha| alpha == 0 || (i < 2 && alpha == 255))
        );
    }
}

#[test]
fn still_cutout_keeps_source_colors_and_has_a_transparent_background() {
    let f = Fixture::new();
    fs::copy(portrait(), f.path("portrait.png")).unwrap();
    let source = decode(&f, "portrait.png", "rgba");
    let cutout = f.json(&[
        "media",
        "cutout",
        "$project",
        "portrait.png",
        "--out",
        "subject.png",
    ]);
    assert_eq!(cutout["frames"], 1);
    assert_eq!(cutout["cached"], false);
    let png = decode(&f, "subject.png", "rgba");
    assert_eq!(png.len(), W * H * 4);
    let pixels = |pos| pos * 4..pos * 4 + 3;
    assert_eq!(&png[pixels(FACE)], &source[pixels(FACE)]);
    assert!(png[FACE * 4 + 3] >= 240);
    assert!(png[BACKGROUND * 4 + 3] <= 5);
    let cached = f.json(&[
        "media",
        "cutout",
        "$project",
        "portrait.png",
        "--out",
        "again.png",
    ]);
    assert_eq!(cached["cached"], true);
    assert_eq!(
        fs::read(f.path("subject.png")).unwrap(),
        fs::read(f.path("again.png")).unwrap()
    );

    let video = f.output(
        &[
            "media",
            "cutout",
            "$project",
            "clip.mp4",
            "--out",
            "rejected.png",
        ],
        None,
    );
    assert!(!video.status.success());
    assert!(String::from_utf8_lossy(&video.stderr).contains("requires a still image"));
    assert!(!f.path("rejected.png").exists());
}

#[test]
fn fast_video_matte_uses_a_distinct_usable_mask_and_caches_by_mode() {
    let f = Fixture::new();
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-loop",
                "1",
                "-framerate",
                "8",
                "-i",
            ])
            .arg(portrait())
            .args([
                "-frames:v",
                "3",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-threads",
                "1",
            ])
            .arg(f.path("portrait.mp4")),
        None,
    ));
    f.json(&[
        "media",
        "add",
        "$project",
        "portrait.mp4",
        "--id",
        "portrait",
    ]);
    let matte = |out, flags: &[&str]| {
        let mut args = vec!["media", "matte", "$project", "portrait", "--out", out];
        args.extend_from_slice(flags);
        f.json(&args)
    };
    for (out, flags) in [("soft.mkv", &[][..]), ("fast.mkv", &["--fast"][..])] {
        let report = matte(out, flags);
        assert_eq!(report["frames"], 3);
        assert_eq!(report["cached"], false);
    }
    let soft = decode(&f, "soft.mkv", "gray");
    let fast = decode(&f, "fast.mkv", "gray");
    for mask in [&soft, &fast] {
        assert_eq!(mask.len(), 3 * W * H);
        assert!(mask[FACE] >= 240);
        assert!(mask[BACKGROUND] <= 10);
    }
    assert_ne!(
        soft, fast,
        "fast and default produced identical mask pixels"
    );
    let again = matte("cached-fast.mkv", &["--fast"]);
    assert_eq!(again["cached"], true);
    assert_eq!(decode(&f, "cached-fast.mkv", "gray"), fast);
}

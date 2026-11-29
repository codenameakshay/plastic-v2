#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use support::{Fixture, ffprobe, parse_json, passed, run};

fn video(f: &Fixture, name: &str, color: &str, size: &str, codec: &str) {
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color={color}:s={size}:r=24:d=0.5"),
                "-c:v",
                codec,
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(f.path(name)),
        None,
    ));
}

fn proxy_stream(status: &Value) -> Value {
    assert_eq!(status["state"], "ready", "{status}");
    ffprobe(Path::new(status["path"].as_str().unwrap()))["streams"][0].clone()
}

#[test]
fn portrait_presets_and_compatible_sources_keep_originals() {
    let f = Fixture::new();
    // Use an incompatible codec so the source also needs a proxy at 1080p.
    video(&f, "portrait.mkv", "red", "1080x1920", "ffv1");
    video(&f, "small.mp4", "black", "360x640", "libx264");
    let original = fs::read(f.path("portrait.mkv")).unwrap();
    for (id, preset, width, height) in [
        ("small-proxy", "720p", 720, 1280),
        ("large-proxy", "1080p", 1080, 1920),
    ] {
        let add = f.json(&[
            "media",
            "add",
            "$project",
            "portrait.mkv",
            "--copy",
            "--id",
            id,
            "--res",
            preset,
        ]);
        let stream = proxy_stream(&add["proxy_status"]);
        assert_eq!(stream["width"], width);
        assert_eq!(stream["height"], height);
    }
    let report = f.json(&["media", "add", "$project", "small.mp4", "--res", "720p"]);
    assert!(report["proxy_status"].is_null(), "{report}");
    assert_eq!(fs::read(f.path("portrait.mkv")).unwrap(), original);
}

#[test]
fn landscape_preset_preserves_the_long_edge_and_import_derivatives() {
    let f = Fixture::new();
    let source = f.path("camera.mp4");
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=1280x800:r=24:d=0.5",
                "-f",
                "lavfi",
                "-i",
                "sine=d=0.5",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-threads",
                "1",
            ])
            .arg(&source),
        None,
    ));
    let original = fs::read(&source).unwrap();
    let row = f.json(&[
        "media",
        "add",
        "$project",
        "camera.mp4",
        "--copy",
        "--res",
        "720p",
    ]);
    let status = &row["proxy_status"];
    assert_eq!(status["resolution"], 720);
    let proxy = ffprobe(Path::new(status["path"].as_str().unwrap()));
    let streams = proxy["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 1, "preview must not replace source audio");
    let video = &streams[0];
    assert_eq!(video["codec_name"], "prores");
    assert_eq!(video["width"], 1280);
    assert_eq!(video["height"], 800);

    let listing = f.json(&["media", "ls", "$project"]);
    let media = listing["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "camera")
        .unwrap();
    let copy = Path::new(media["path"].as_str().unwrap());
    assert_ne!(copy, source.as_path());
    assert_eq!(fs::read(copy).unwrap(), original);
    assert_eq!(fs::read(source).unwrap(), original);
    for (key, size) in [("poster", (320, 200)), ("waveform", (320, 64))] {
        let path = media["derivatives"][key].as_str().unwrap();
        let file = std::io::BufReader::new(fs::File::open(path).unwrap());
        let mut png = png::Decoder::new(file).read_info().unwrap();
        let mut pixels = vec![0; png.output_buffer_size().unwrap()];
        let info = png.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), size);
        assert!(
            pixels[..info.buffer_size()]
                .windows(2)
                .any(|w| w[0] != w[1]),
            "flat {key}"
        );
    }
}

#[test]
fn cli_defaults_skip_direct_play_and_cap_without_inventing_frames() {
    let f = Fixture::new();
    video(&f, "compatible.mp4", "black", "320x180", "libx264");
    f.json(&["media", "add", "$project", "compatible.mp4"]);
    let original = fs::read(f.path("compatible.mp4")).unwrap();
    let proxy = |id, flags: &[&str]| {
        let mut args = vec!["media", "proxy", "$project", id];
        args.extend_from_slice(flags);
        f.json(&args)["media"][0]["proxy_status"].clone()
    };
    assert_eq!(proxy("compatible", &[])["state"], "none");
    assert_eq!(proxy("compatible", &["--fps", "60"])["state"], "none");
    let forced = proxy("compatible", &["--force", "--fps", "60"]);
    assert_eq!(forced["resolution"], 1080);
    let stream = proxy_stream(&forced);
    assert_eq!(stream["r_frame_rate"], "24/1");
    assert_eq!(stream["nb_frames"], "12");
    let capped = proxy("compatible", &["--fps", "12"]);
    assert_eq!(capped["resolution"], 1080);
    let stream = proxy_stream(&capped);
    assert_eq!(stream["r_frame_rate"], "12/1");
    assert_eq!(stream["nb_frames"], "6");
    assert_eq!(stream["duration"], "0.500000");
    assert_eq!(fs::read(f.path("compatible.mp4")).unwrap(), original);
}

#[test]
fn variable_rate_cap_drops_burst_frames_without_filling_gaps() {
    let f = Fixture::new();
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=24:d=1.5",
                "-vf",
                "select=not(between(n\\,4\\,28))",
                "-fps_mode",
                "passthrough",
                "-c:v",
                "libx264",
                "-threads",
                "1",
            ])
            .arg(f.path("bursts.mp4")),
        None,
    ));
    let row = f.json(&["media", "add", "$project", "bursts.mp4", "--fps", "12"]);
    let stream = proxy_stream(&row["proxy_status"]);
    assert_eq!(stream["nb_frames"], "6");
    let source = plastic_media::probe::pts_index(&f.path("bursts.mp4")).unwrap();
    let path = Path::new(row["proxy_status"]["path"].as_str().unwrap());
    let proxy = plastic_media::probe::pts_index(path).unwrap();
    assert_eq!(source.len(), 11);
    let seconds = |clock: &plastic_media::probe::PtsIndex| {
        (0..clock.len())
            .map(|i| clock.time(i).secs())
            .collect::<Vec<_>>()
    };
    let source = seconds(&source);
    let proxy = seconds(&proxy);
    assert!(proxy.iter().all(|time| source.contains(time)));
    assert!(
        proxy
            .windows(2)
            .all(|pair| pair[1] - pair[0] >= 1.0 / 12.0 - 1e-6)
    );
    assert!(proxy.windows(2).any(|pair| pair[1] - pair[0] > 1.0));
}

#[test]
fn identical_imports_reuse_encoded_proxy_with_independent_lifetimes() {
    let f = Fixture::new();
    video(&f, "first.mkv", "red", "320x180", "ffv1");
    fs::copy(f.path("first.mkv"), f.path("second.mkv")).unwrap();
    let first = f.json(&[
        "media",
        "add",
        "$project",
        "first.mkv",
        "--id",
        "first",
        "--copy",
    ]);
    let first_proxy = first["proxy_status"]["path"].as_str().unwrap();
    let expected = fs::read(first_proxy).unwrap();

    let ffmpeg = passed(run(Command::new("/usr/bin/which").arg("ffmpeg"), None));
    f.write(
        "bin/ffmpeg",
        r#"#!/bin/bash
set -euo pipefail
for arg in "$@"; do
  case "$arg" in
    prores_videotoolbox|prores_ks) exit 80 ;;
  esac
done
exec "$REAL_FFMPEG" "$@"
"#,
    );
    fs::set_permissions(f.path("bin/ffmpeg"), fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(f.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let add = |file, id| {
        parse_json(&passed(run(
            f.command()
                .env("PATH", &path)
                .env("REAL_FFMPEG", ffmpeg.trim())
                .args(["--json", "media", "add"])
                .arg(&f.project)
                .args([file, "--id", id, "--copy"]),
            None,
        )))
    };
    let second = add("second.mkv", "second");
    assert_eq!(
        proxy_stream(&second["proxy_status"])["codec_name"],
        "prores"
    );
    let second_proxy = second["proxy_status"]["path"].as_str().unwrap();
    assert_eq!(fs::read(second_proxy).unwrap(), expected);

    // A different bundle may explicitly use this generated file as its source.
    f.json(&["new", "$clip", "--out", "$dir/other.plastic"]);
    f.json(&[
        "media",
        "relink",
        "$dir/other.plastic",
        "source",
        first_proxy,
    ]);
    assert_eq!(
        f.json(&["media", "probe", "$dir/other.plastic", "source"])["video"]["codec"],
        "prores"
    );
    f.json(&["media", "rm", "$project", "first"]);
    assert_eq!(
        f.json(&["media", "probe", "$dir/other.plastic", "source"])["video"]["codec"],
        "prores"
    );
    assert_eq!(fs::read(second_proxy).unwrap(), expected);

    video(&f, "different.mkv", "blue", "320x180", "ffv1");
    assert_eq!(
        add("different.mkv", "different")["proxy_status"]["state"],
        "unavailable"
    );
}

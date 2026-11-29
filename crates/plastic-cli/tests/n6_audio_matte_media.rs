#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use support::{Fixture, ffprobe, parse_json, passed, run};

const W: usize = 320;
const H: usize = 180;
const FACE: usize = 95 * W + 150;
const BACKGROUND: usize = 90 * W + 55;

fn portrait(f: &Fixture) -> PathBuf {
    let copy = f.path("portrait.png");
    fs::copy(
        support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png"),
        &copy,
    )
    .unwrap();
    copy
}

fn clip(f: &Fixture, portrait: &Path) -> PathBuf {
    let video = f.path("portrait-cut.mp4");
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
            .arg(portrait)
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
                "-crf",
                "0",
                "-threads",
                "1",
            ])
            .arg(&video),
        None,
    ));
    video
}

fn decode(file: &Path, format: &str) -> Vec<u8> {
    let output = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(file)
            .args([
                "-an",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                format,
                "-threads",
                "1",
                "-",
            ]),
        None,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn call(f: &Fixture, args: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"matte_media","arguments":args
    }});
    let output = passed(run(
        f.command()
            .arg("mcp")
            .env("PLASTIC_MCP_TIMEOUT_SECS", "420"),
        Some(&format!("{request}\n")),
    ));
    let reply = parse_json(&output);
    let result = &reply["result"];
    assert_eq!(result["isError"], false, "{reply}");
    result["content"].clone()
}

fn report(content: &Value) -> Value {
    parse_json(content[0]["text"].as_str().unwrap())
}

#[test]
fn mcp_cutout_returns_an_alpha_png_at_the_requested_video_time() {
    let f = Fixture::new();
    let video = clip(&f, &portrait(&f));
    let original = fs::read(&video).unwrap();
    let before = f.source();
    let content = call(&f, json!({
        "project": f.project, "media": video, "cutout": true, "from": 0.25,
    }));
    let report = report(&content);
    assert_eq!(report["first"], 0.25);
    assert_eq!(report["frames"], 1);
    assert_eq!(report["cutout"], true);
    assert!(report.get("out").is_none());
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["mimeType"], "image/png");
    let image = run(
        Command::new("/usr/bin/base64").arg("-D"),
        content[1]["data"].as_str(),
    );
    assert!(image.status.success());
    let (w, h, pixels) = support::png_pixels(&image.stdout);
    assert_eq!((w as usize, h as usize, pixels.len()), (W, H, W * H * 4));
    assert!(pixels[FACE * 4 + 3] >= 240 && pixels[BACKGROUND * 4 + 3] <= 5);
    assert_eq!(fs::read(video).unwrap(), original);
    assert_eq!(f.source(), before);
}

#[test]
fn mcp_delivers_real_subject_pngs_and_a_timed_h264_mask() {
    let f = Fixture::new();
    let portrait = portrait(&f);
    clip(&f, &portrait);
    for (file, id) in [("portrait.png", "portrait"), ("portrait-cut.mp4", "cut")] {
        f.json(&["media", "add", "$project", file, "--copy", "--id", id]);
    }
    let before = f.source();
    let src = decode(&portrait, "rgba");
    for cutout in [false, true] {
        let content = call(
            &f,
            json!({"project":f.project,"media":"portrait","cutout":cutout}),
        );
        let report = report(&content);
        assert_eq!(report["frames"], 1);
        assert_eq!(report["cutout"], cutout);
        assert!(
            report.get("out").is_none(),
            "embedded delivery must not return a dead path"
        );
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/png");
        let image = run(
            Command::new("/usr/bin/base64").arg("-D"),
            content[1]["data"].as_str(),
        );
        assert!(image.status.success());
        let (w, h, pixels) = support::png_pixels(&image.stdout);
        assert_eq!((w as usize, h as usize), (W, H));
        if cutout {
            assert_eq!(pixels.len(), W * H * 4);
            assert_eq!(pixels[FACE * 4..FACE * 4 + 3], src[FACE * 4..FACE * 4 + 3]);
            assert!(pixels[FACE * 4 + 3] >= 240 && pixels[BACKGROUND * 4 + 3] <= 5);
        } else {
            assert_eq!(pixels.len(), W * H);
            assert!(pixels[FACE] >= 240 && pixels[BACKGROUND] <= 5);
        }
    }
    let out = f.path("delivery.mp4");
    let content = call(
        &f,
        json!({"project":f.project,"media":"cut","from":0.25,"to":0.875,
        "occlusion":true,"out":out}),
    );
    let video = report(&content);
    assert_eq!(video["out"], json!(out));
    assert_eq!(video["first"], 0.25);
    assert_eq!(video["frames"], 6);
    assert!((video["subjectShare"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-9);
    let probe = ffprobe(&out);
    let streams = probe["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 1, "video matte must be silent");
    assert_eq!(streams[0]["codec_name"], "h264");
    assert_eq!(streams[0]["r_frame_rate"], "8/1");
    assert_eq!(streams[0]["duration"], "0.750000");
    let pixels = decode(&out, "gray");
    let (frames, tail) = pixels.as_chunks::<{ W * H }>();
    assert!(tail.is_empty());
    assert_eq!(frames.len(), 6);
    for (i, frame) in frames.iter().enumerate() {
        assert_eq!(
            (frame[FACE], frame[BACKGROUND]),
            (if i < 2 { 255 } else { 0 }, 0)
        );
        if i >= 2 {
            assert!(
                frame.iter().all(|&value| value == 0),
                "the old mask leaked across the cut"
            );
        }
    }
    assert_eq!(
        f.source(),
        before,
        "matte delivery must not change the timeline or media table"
    );
}

#[test]
fn fast_video_reuses_static_masks_without_skipping_output_frames() {
    let f = Fixture::new();
    let input = clip(&f, &portrait(&f));
    let report = f.json(&[
        "media",
        "matte",
        "$project",
        "portrait-cut.mp4",
        "--out",
        "fast.mp4",
        "--fast",
        "--occlusion",
        "--from",
        "0.25",
        "--to",
        "0.875",
    ]);
    assert_eq!(report["first"], 0.25);
    assert_eq!(report["frames"], 6);
    assert!((report["subjectShare"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-9);
    let mut command = fast_helper(&f, &input, "0.25", "1");
    let raw = run(command.env("PLASTIC_MATTE_OCCLUSION", "1"), None);
    assert!(raw.status.success(), "{raw:?}");
    let log = String::from_utf8(raw.stderr).unwrap();
    assert!(log.lines().any(|line| line == "reused 4"), "{log}");
    assert!(
        log.lines()
            .any(|line| line == "first 0.25 frames 6 subjects 2"),
        "{log}"
    );
    let video = decode(&f.path("fast.mp4"), "gray");
    assert_eq!(video.len(), 6 * W * H);
    assert_eq!(raw.stdout, video);
    let (frames, _) = video.as_chunks::<{ W * H }>();
    assert_eq!(frames[0], frames[1]);
    assert_eq!((frames[0][FACE], frames[0][BACKGROUND]), (255, 0));
    assert!(frames[2..].iter().all(|f| f.iter().all(|&v| v == 0)));

    let soft = run(command.env("PLASTIC_MATTE_OCCLUSION", "0"), None);
    assert!(soft.status.success(), "{soft:?}");
    let log = String::from_utf8(soft.stderr).unwrap();
    assert!(log.lines().any(|line| line == "reused 4"), "{log}");
    assert!(
        log.lines().any(|line| line == "first 0.25 frames 6"),
        "{log}"
    );
    let (frames, tail) = soft.stdout.as_chunks::<{ W * H }>();
    assert!(tail.is_empty());
    assert_eq!(frames.len(), 6);
    assert_eq!(frames[0], frames[1]);
    assert!(frames[0][FACE] >= 240 && frames[0][BACKGROUND] <= 5);
    assert!(
        frames[2..]
            .iter()
            .all(|frame| frame.iter().all(|&a| a <= 5))
    );
}

fn fast_helper(f: &Fixture, input: &Path, from: &str, to: &str) -> Command {
    let helper = fs::read_dir(f.path("home/Library/Caches/plastic/matte"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|p| {
            p.is_file()
                && p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("matte-")
        })
        .expect("compiled Vision helper");
    let mut command = Command::new(helper);
    command
        .arg(input)
        .args([from, to, "320", "180"])
        .env("HOME", f.path("home"))
        .env("TMPDIR", &f.dir.0)
        .env("PLASTIC_LIBRARY", f.path("library"))
        .env("PLASTIC_MATTE_FAST", "1")
        .env("PLASTIC_MATTE_STILL", "0")
        .env("PLASTIC_MATTE_REPORT_REUSE", "1");
    command
}

fn frame_times(file: &Path) -> Vec<String> {
    let json = passed(run(
        Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_frames",
                "-show_entries",
                "frame=best_effort_timestamp_time",
                "-of",
                "json",
            ])
            .arg(file),
        None,
    ));
    parse_json(&json)["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| {
            frame["best_effort_timestamp_time"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn fast_video_invalidates_on_motion_and_preserves_variable_frame_times() {
    let f = Fixture::new();
    let input = f.path("motion.mp4");
    passed(run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-loop", "1", "-framerate", "8", "-i"])
            .arg(portrait(&f))
            .args([
                "-f", "lavfi", "-i", "color=black:s=320x180:r=8:d=0.25",
                "-filter_complex_threads", "1", "-filter_complex",
                concat!(
                    "[0:v]format=yuv420p,setsar=1,split=2[a][b];",
                    "[a]trim=end_frame=3,drawbox=x=0:y=0:w=2:h=2:color=white:t=fill:enable='eq(n,2)'[left];",
                    "[b]trim=end_frame=2,crop=216:180:0:0,pad=320:180:104:0[right];",
                    "[left][right][1:v]concat=n=3:v=1:a=0,settb=1/1000,",
                    "setpts='125*N+35*gte(N,3)+40*gte(N,5)'"
                ),
                "-an", "-c:v", "libx264", "-crf", "0", "-threads", "1",
                "-fps_mode", "passthrough", "-enc_time_base", "1/1000",
                "-video_track_timescale", "1000",
            ])
            .arg(&input),
        None,
    ));
    let expected = [
        "0.000000", "0.125000", "0.250000", "0.410000", "0.535000", "0.700000", "0.825000",
    ];
    assert_eq!(frame_times(&input), expected);
    let report = f.json(&[
        "media",
        "matte",
        "$project",
        "motion.mp4",
        "--out",
        "motion-mask.mkv",
        "--fast",
        "--occlusion",
        "--to",
        "0.825",
    ]);
    assert_eq!(report["first"], 0.0);
    assert_eq!(report["frames"], 7);
    assert_eq!(frame_times(&f.path("motion-mask.mkv")), expected);
    let soft = f.json(&[
        "media",
        "matte",
        "$project",
        "motion.mp4",
        "--out",
        "motion-soft.mp4",
        "--fast",
        "--to",
        "0.825",
    ]);
    assert_eq!(soft["first"], 0.0);
    assert_eq!(soft["frames"], 7);
    assert_eq!(frame_times(&f.path("motion-soft.mp4")), expected);
    let raw = run(
        fast_helper(&f, &input, "0", "1").env("PLASTIC_MATTE_OCCLUSION", "1"),
        None,
    );
    assert!(
        raw.status.success(),
        "{}",
        String::from_utf8_lossy(&raw.stderr)
    );
    let log = String::from_utf8(raw.stderr).unwrap();
    // The third frame changes pixels between the cut detector's sample points.
    assert!(log.lines().any(|line| line == "reused 3"), "{log}");
    let mask = decode(&f.path("motion-mask.mkv"), "gray");
    assert_eq!(mask, raw.stdout);
    let (frames, tail) = mask.as_chunks::<{ W * H }>();
    assert!(tail.is_empty());
    assert_eq!(frames.len(), 7);
    for (i, frame) in frames.iter().enumerate() {
        assert_eq!(
            (frame[FACE], frame[FACE + 104]),
            if i < 3 {
                (255, 0)
            } else if i < 5 {
                (0, 255)
            } else {
                (0, 0)
            },
            "stale or missing subject on frame {i}",
        );
    }
    assert!(
        frames[5..]
            .iter()
            .all(|frame| frame.iter().all(|&a| a == 0))
    );
}

#[test]
fn fast_still_keeps_the_subject_with_a_distinct_coarse_alpha() {
    let f = Fixture::new();
    let picture = portrait(&f);
    let original = decode(&picture, "rgba");
    let cut = |out, flags: &[&str]| {
        let mut args = vec!["media", "cutout", "$project", "portrait.png", "--out", out];
        args.extend_from_slice(flags);
        f.json(&args)
    };
    assert_eq!(cut("soft.png", &[])["cached"], false);
    assert_eq!(cut("fast.png", &["--fast"])["cached"], false);
    let soft = decode(&f.path("soft.png"), "rgba");
    let fast = decode(&f.path("fast.png"), "rgba");
    assert_eq!(fast.len(), W * H * 4);
    assert_eq!(soft.len(), fast.len());
    assert_eq!(
        fast[FACE * 4..FACE * 4 + 3],
        original[FACE * 4..FACE * 4 + 3]
    );
    assert!(fast[FACE * 4 + 3] >= 240 && fast[BACKGROUND * 4 + 3] <= 5);
    assert!(
        fast.as_chunks::<4>()
            .0
            .iter()
            .zip(soft.as_chunks::<4>().0)
            .any(|(fast, soft)| fast[3].abs_diff(soft[3]) >= 16)
    );
    assert_eq!(cut("again.png", &["--fast"])["cached"], true);
    assert_eq!(decode(&f.path("again.png"), "rgba"), fast);
}

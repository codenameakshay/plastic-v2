#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::process::Command;
use support::{Fixture, run};

fn ffmpeg(cmd: &mut Command) -> Vec<u8> {
    let result = run(cmd, None);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    result.stdout
}

#[test]
fn video_matte_starts_at_the_selected_shot_and_fits_the_mp4_bounds() {
    let f = Fixture::new();
    let portrait =
        support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png");
    ffmpeg(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=black:s=2048x1152:r=8:d=0.25",
                "-framerate",
                "8",
                "-loop",
                "1",
                "-t",
                "0.25",
                "-i",
            ])
            .arg(portrait)
            .args([
                "-filter_complex_threads",
                "1",
                "-filter_complex",
                "[1:v]scale=2048:1152,setsar=1,format=yuv420p[p];[0:v][p]concat=n=2:v=1:a=0",
                "-r",
                "8",
                "-an",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "shots.mp4",
            ])
            .current_dir(&f.dir.0),
    );
    let report = f.json(&[
        "media",
        "matte",
        "$project",
        "shots.mp4",
        "--fast",
        "--occlusion",
        "--from",
        "0.25",
        "--to",
        "0.375",
        "--out",
        "selected.mp4",
    ]);
    assert_eq!(report["first"], 0.25);
    assert_eq!(report["frames"], 2);
    let mask = f.path("selected.mp4");
    let info = support::ffprobe(&mask);
    assert!(
        info["format"]["format_name"]
            .as_str()
            .unwrap()
            .split(',')
            .any(|format| format == "mp4")
    );
    let streams = info["streams"].as_array().unwrap();
    let [stream] = streams.as_slice() else {
        panic!("{streams:?}")
    };
    assert_eq!(stream["codec_name"], "h264");
    assert_eq!(stream["width"], 1920);
    assert_eq!(stream["height"], 1080);
    assert_eq!(stream["r_frame_rate"], "8/1");
    let pixels = ffmpeg(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(mask)
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "-threads", "1", "-"]),
    );
    let (frames, tail) = pixels.as_chunks::<{ 1920 * 1080 }>();
    assert!(tail.is_empty());
    assert_eq!(frames.len(), 2);
    for frame in frames {
        assert_eq!(frame[(95 * 1920 + 150) * 6], 255);
        assert_eq!(frame[(90 * 1920 + 10) * 6], 0);
    }
    let source = f.path("shots.mp4");
    let before = fs::read(&source).unwrap();
    let overwrite = f.output(
        &[
            "media",
            "matte",
            "$project",
            "shots.mp4",
            "--fast",
            "--occlusion",
            "--from",
            "0.25",
            "--to",
            "0.375",
            "--out",
            "shots.mp4",
        ],
        None,
    );
    assert!(!overwrite.status.success());
    assert_eq!(fs::read(source).unwrap(), before);
}

fn frame_times(path: &Path) -> Vec<f64> {
    let report = support::parse_json(&support::passed(run(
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
            .arg(path),
        None,
    )));
    report["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| {
            frame["best_effort_timestamp_time"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect()
}

fn vfr_matte(f: &Fixture, width: u32, height: u32) {
    let portrait =
        support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png");
    let filter = format!("scale={width}:{height},settb=1/30000,setpts='N*3003+mod(N,2)*997'");
    ffmpeg(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-framerate",
                "30000/1001",
                "-loop",
                "1",
                "-i",
            ])
            .arg(portrait)
            .args([
                "-vf",
                &filter,
                "-frames:v",
                "8",
                "-fps_mode",
                "passthrough",
                "-enc_time_base",
                "1:30000",
                "-c:v",
                "prores_ks",
                "-profile:v",
                "4",
                "-pix_fmt",
                "yuv444p10le",
                "-threads",
                "1",
                "source.mov",
            ]),
    );
    let source = frame_times(&f.path("source.mov"));
    assert_eq!(source.len(), 8);
    assert!(
        ((source[1] - source[0]) - (source[2] - source[1])).abs() > 0.02,
        "{source:?}"
    );
    let report = f.json(&[
        "media",
        "matte",
        "$project",
        "source.mov",
        "--fast",
        "--occlusion",
        "--from",
        "0.13",
        "--to",
        "0.43",
        "--out",
        "mask.mp4",
    ]);
    let output = f.path("mask.mp4");
    let mask = frame_times(&output);
    let expected = &source[1..5];
    assert_eq!(report["frames"], expected.len());
    assert!((report["first"].as_f64().unwrap() - expected[0]).abs() < 0.000_002);
    assert_eq!(mask.len(), expected.len());
    for (actual, source) in mask.into_iter().zip(expected) {
        assert!(
            (actual - (source - expected[0])).abs() < 0.000_002,
            "PTS: {actual} vs {}",
            source - expected[0]
        );
    }
    let info = support::ffprobe(&output);
    let stream = &info["streams"][0];
    assert_eq!(stream["codec_name"], "h264");
    assert_eq!(stream["width"], width & !1);
    assert_eq!(stream["height"], height & !1);
    let duration: f64 = stream["duration"].as_str().unwrap().parse().unwrap();
    assert!(
        (duration - (source[5] - expected[0])).abs() < 0.000_002,
        "duration: {duration}"
    );
}

#[test]
fn video_matte_preserves_selected_vfr_timestamps() {
    vfr_matte(&Fixture::new(), 320, 180);
}

#[test]
fn video_matte_supports_odd_source_sizes() {
    vfr_matte(&Fixture::new(), 321, 181);
}

// Same synthetic apple as r2_core_matte's Vision test, driven through media matte.
fn apple_fixture(f: &Fixture) {
    let mut ppm = b"P6\n320 180\n255\n".to_vec();
    for y in 0..180 {
        for x in 0..320 {
            let (x, y) = (f64::from(x), f64::from(y));
            let oval = |cx: f64, cy: f64, rx: f64, ry: f64| ((x - cx) / rx).hypot((y - cy) / ry);
            let body = oval(135., 91., 40., 52.).min(oval(179., 93., 40., 54.));
            let shine = (-oval(133., 61., 15., 21.).powi(2)).exp();
            ppm.extend_from_slice(&if (150. ..156.).contains(&(x - (y - 52.) / 4.))
                && (27. ..52.).contains(&y)
            {
                [72, 37, 13]
            } else if oval(171. + (88. - y) * 0.4, 37., 25., 9.) < 1. {
                [52, 111, 21]
            } else if body < 1. {
                [
                    (132. + 60. * (1. - body) + 56. * shine).round() as u8,
                    (15. + 50. * shine).round() as u8,
                    (26. + 45. * shine).round() as u8,
                ]
            } else {
                [57, 123, 176]
            });
        }
    }
    fs::write(f.path("apple.ppm"), ppm).unwrap();
    ffmpeg(Command::new("ffmpeg").current_dir(&f.dir.0).args([
        "-nostdin",
        "-v",
        "error",
        "-i",
        "apple.ppm",
        "-vf",
        "scale=2048:1152",
        "-update",
        "1",
        "-threads",
        "1",
        "apple.png",
    ]));
}

fn gray_png(path: &Path) -> Vec<u8> {
    let decoder = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (1920, 1080));
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    pixels
}

#[test]
fn matte_outputs_a_bounded_grayscale_png_of_a_non_person_subject() {
    let f = Fixture::new();
    apple_fixture(&f);
    let args = [
        "media",
        "matte",
        "$project",
        "apple.png",
        "--out",
        "apple-mask.png",
    ];
    let first = f.json(&args);
    assert_eq!(first["first"], 0.0);
    assert_eq!(first["frames"], 1);
    assert_eq!(first["cached"], false);
    let output = f.path("apple-mask.png");
    let pixels = gray_png(&output);
    assert!(pixels[(90 * 1920 + 155) * 6] >= 240);
    assert!(pixels[(20 * 1920 + 20) * 6] <= 5);
    assert!(pixels[(90 * 1920 + 25) * 6] <= 5);
    assert!((9_000 * 36..15_000 * 36).contains(&pixels.iter().filter(|&&v| v >= 230).count()));
    let before = fs::read(&output).unwrap();
    assert_eq!(f.json(&args)["cached"], true);
    assert_eq!(fs::read(&output).unwrap(), before);
    let force = [args.as_slice(), &["--force"]].concat();
    assert_eq!(f.json(&force)["cached"], false);
    assert!(gray_png(&output)[(90 * 1920 + 155) * 6] >= 240);
}

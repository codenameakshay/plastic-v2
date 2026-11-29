#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::path::Path;
use std::process::Command;
use support::{Fixture, Scratch, passed, repo, run};

const W: usize = 320;
const H: usize = 180;
const FACE: usize = 95 * W + 150;
const BG: usize = 90 * W + 55;

fn portrait() -> std::path::PathBuf {
    repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png")
}

fn gray(path: &Path) -> Vec<u8> {
    let result = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args([
                "-an", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-",
            ]),
        None,
    );
    assert!(result.status.success(), "{:?}", result.stderr);
    result.stdout
}

#[test]
fn occlusion_is_black_from_the_first_frame_after_a_hard_cut() {
    let f = Fixture::new();
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-framerate",
                "24",
                "-loop",
                "1",
                "-t",
                "0.5",
                "-i",
            ])
            .arg(portrait())
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=black:s=320x180:r=24:d=0.5",
                "-filter_complex_threads",
                "1",
                "-filter_complex",
                "[0:v]eq=brightness=0.24:enable='between(n,4,7)',setsar=1[a];[a][1:v]concat=n=2:v=1:a=0",
                "-an",
                "-r",
                "24",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(f.path("hard-cut.mp4")),
        None,
    ));
    for (from, count, subject) in [("0.375", 7, 3), ("0.5", 4, 0)] {
        let report = f.json(&[
            "media",
            "matte",
            "$project",
            "hard-cut.mp4",
            "--fast",
            "--occlusion",
            "--from",
            from,
            "--to",
            "0.625",
            "--out",
            "mask.mkv",
            "--force",
        ]);
        assert_eq!(report["frames"], count, "{report}");
        assert_eq!(report["first"], from.parse::<f64>().unwrap(), "{report}");
        let share = report["subjectShare"].as_f64().unwrap();
        assert!(
            (share - subject as f64 / count as f64).abs() < 1e-12,
            "{report}"
        );
        let pixels = gray(&f.path("mask.mkv"));
        let (frames, tail) = pixels.as_chunks::<{ W * H }>();
        assert!(tail.is_empty());
        assert_eq!(frames.len(), count);
        for (i, frame) in frames.iter().enumerate() {
            if i < subject {
                assert_eq!((frame[FACE], frame[BG]), (255, 0));
                assert!(frame.iter().all(|&a| a == 0 || a == 255));
            } else {
                assert!(
                    frame.iter().all(|&a| a == 0),
                    "stale mask on frame {i} at {from}"
                );
            }
        }
    }
    let helpers: Vec<_> = std::fs::read_dir(f.path("home/Library/Caches/plastic/matte"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let [helper] = helpers.as_slice() else {
        panic!("expected one CLI helper: {helpers:?}")
    };
    let raw = run(
        Command::new(helper)
            .env("PLASTIC_MATTE_REPORT_CUTS", "1")
            .env("PLASTIC_MATTE_FAST", "1")
            .env("PLASTIC_MATTE_OCCLUSION", "1")
            .arg(f.path("hard-cut.mp4"))
            .args(["0", "0.625", "320", "180"]),
        None,
    );
    assert!(raw.status.success(), "{:?}", raw.stderr);
    let diagnostics = String::from_utf8(raw.stderr).unwrap();
    let cuts: Vec<_> = diagnostics
        .lines()
        .filter(|line| line.starts_with("shot-cut "))
        .collect();
    assert_eq!(
        cuts,
        ["shot-cut 0.5"],
        "a lighting change is not a shot boundary"
    );
    let (frames, tail) = raw.stdout.as_chunks::<{ W * H }>();
    assert!(tail.is_empty());
    assert_eq!(frames.len(), 15);
    for (i, mask) in frames.iter().enumerate() {
        if i < 12 {
            assert_eq!(mask[FACE], 255, "subject lost on frame {i}");
        } else {
            assert!(mask.iter().all(|&a| a == 0), "stale mask on frame {i}");
        }
    }
}

fn compile_helper(scratch: &Scratch) -> std::path::PathBuf {
    let helper = scratch.0.join("matte");
    passed(run(
        Command::new("swiftc")
            .args(["-suppress-warnings", "-module-cache-path"])
            .arg(scratch.0.join("swift-module-cache"))
            .arg(repo().join("tools/matte/matte.swift"))
            .arg("-o")
            .arg(&helper),
        None,
    ));
    helper
}

#[test]
fn still_helper_isolates_an_apple_without_a_person() {
    let scratch = Scratch::new();
    let input = scratch.0.join("apple.mov");
    let ppm = scratch.0.join("apple.ppm");
    let mut pixels = format!("P6\n{W} {H}\n255\n").into_bytes();
    for y in 0..H {
        for x in 0..W {
            let (x, y) = (x as f64, y as f64);
            let ellipse = |cx: f64, cy: f64, rx: f64, ry: f64| ((x - cx) / rx).hypot((y - cy) / ry);
            let body = ellipse(135., 91., 40., 52.).min(ellipse(179., 93., 40., 54.));
            let shine = (-ellipse(133., 61., 15., 21.).powi(2)).exp();
            let stem = x - (y - 52.) / 4.;
            pixels.extend_from_slice(
                &if (150. ..156.).contains(&stem) && (27. ..52.).contains(&y) {
                    [72, 37, 13]
                } else if ellipse(171. + (88. - y) * 0.4, 37., 25., 9.) < 1. {
                    [52, 111, 21]
                } else if body < 1. {
                    [
                        (132. + 60. * (1. - body) + 56. * shine).round() as u8,
                        (15. + 50. * shine).round() as u8,
                        (26. + 45. * shine).round() as u8,
                    ]
                } else {
                    [57, 123, 176]
                },
            );
        }
    }
    std::fs::write(&ppm, pixels).unwrap();
    passed(run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&ppm)
            .args(["-threads", "1", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&input),
        None,
    ));
    let helper = compile_helper(&scratch);
    let make_mask = |still| {
        let result = run(
            Command::new(&helper)
                .env("PLASTIC_MATTE_STILL", still)
                .env_remove("PLASTIC_MATTE_OCCLUSION")
                .env_remove("PLASTIC_MATTE_FAST")
                .arg(&input)
                .args(["0", "0.04", "320", "180"]),
            None,
        );
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(result.stdout.len(), W * H);
        result.stdout
    };
    let mask = make_mask("1");
    assert!(mask[90 * W + 155] >= 240);
    assert!(mask[20 * W + 20] <= 5 && mask[90 * W + 25] <= 5);
    assert!((9_000..15_000).contains(&mask.iter().filter(|&&a| a >= 230).count()));
    assert!(make_mask("0").iter().all(|&a| a <= 5));
}

#[test]
fn soft_matte_recovers_hair_strands_and_a_known_motion_blur_ramp() {
    const EDGES: [usize; 16] = [
        165, 167, 169, 169, 170, 171, 172, 173, 174, 174, 175, 176, 178, 179, 181, 182,
    ];
    let f = Fixture::new();
    let result = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(portrait())
            .args(["-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]),
        None,
    );
    assert!(result.status.success(), "{:?}", result.stderr);
    let mut rgb = result.stdout;
    assert_eq!(rgb.len(), W * H * 3);
    let ramp = |dx: i32| ((5 - dx) as f32 / 8.0).clamp(0.0, 1.0);
    let pixel = |y: usize, dx: i32| y * W + EDGES[y - 43].checked_add_signed(dx as isize).unwrap();
    let mut motion = Vec::new();
    // Composite a narrow hair tip and eight-pixel exposure ramp using local hair and wall colors.
    // The rest of the portrait stays intact so Vision must still locate the person.
    for y in 43..=58 {
        let (inside, outside) = (pixel(y, -5) * 3, pixel(y, 8) * 3);
        for dx in -4..=7 {
            let index = pixel(y, dx);
            let alpha = if (50..=56).contains(&y) {
                let alpha = ramp(dx);
                if (-1..=5).contains(&dx) {
                    motion.push((index, alpha * 255.0));
                }
                alpha
            } else if (0..=3).contains(&dx) {
                match y {
                    46 => [0.93, 0.82, 0.68, 0.34][dx as usize],
                    47 => [0.43, 0.50, 0.48, 0.19][dx as usize],
                    _ => 0.0,
                }
            } else if dx < 0 {
                1.0
            } else {
                0.0
            };
            for c in 0..3 {
                rgb[index * 3 + c] = (f32::from(rgb[inside + c]) * alpha
                    + f32::from(rgb[outside + c]) * (1.0 - alpha))
                    .round() as u8;
            }
        }
    }
    std::fs::write(f.path("portrait.rgb"), rgb).unwrap();
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgb24",
                "-video_size",
                "320x180",
                "-framerate",
                "25",
                "-i",
            ])
            .arg(f.path("portrait.rgb"))
            .args([
                "-threads", "1", "-c:v", "libx264", "-crf", "12", "-pix_fmt", "yuv420p",
            ])
            .arg(f.path("fine-edge.mov")),
        None,
    ));
    let report = f.json(&[
        "media",
        "matte",
        "$project",
        "fine-edge.mov",
        "--to",
        "0.01",
        "--out",
        "soft.mkv",
    ]);
    assert_eq!(report["frames"], 1, "{report}");
    let mask = gray(&f.path("soft.mkv"));
    assert_eq!(mask.len(), W * H);
    assert!(mask[FACE] >= 250 && mask[BG] <= 5);
    for (y, range) in [(46, 135..=210), (47, 98..=150)] {
        let hair = mask[pixel(y, 2)];
        assert!(range.contains(&hair), "faded hair tip at row {y}: {hair}");
    }
    for y in [45, 48] {
        assert!(
            mask[pixel(y, 2)] <= 16,
            "matte filled a gap beside the hair at row {y}"
        );
    }
    let error = motion
        .iter()
        .map(|&(i, expected)| (f32::from(mask[i]) - expected).abs())
        .sum::<f32>()
        / motion.len() as f32;
    assert!(error < 21.0, "motion-blur alpha error: {error} gray levels");
}

#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use support::{Fixture, passed, run};

fn listed(f: &Fixture, id: &str) -> Value {
    f.json(&["media", "ls", "$project"])["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
        .clone()
}

#[test]
fn import_thumbnail_strip_samples_both_sides_of_a_cut_and_is_shared() {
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
                "color=red:s=160x80:r=8:d=1",
                "-f",
                "lavfi",
                "-i",
                "color=blue:s=160x80:r=8:d=1",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "cut.mp4",
            ])
            .current_dir(&f.dir.0),
        None,
    ));
    fs::copy(f.path("cut.mp4"), f.path("same.mp4")).unwrap();
    f.json(&["media", "add", "$project", "cut.mp4", "same.mp4"]);
    let first = listed(&f, "cut");
    let second = listed(&f, "same");
    let strip = PathBuf::from(first["derivatives"]["thumbnail_strip"].as_str().unwrap());
    assert_eq!(
        second["derivatives"]["thumbnail_strip"],
        first["derivatives"]["thumbnail_strip"]
    );
    assert_ne!(first["path"], second["path"]);
    let info = support::ffprobe(&strip);
    let stream = &info["streams"][0];
    assert_eq!(stream["width"], 480);
    assert_eq!(stream["height"], 60);
    let decoded = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&strip)
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-threads", "1", "-"]),
        None,
    );
    assert!(
        decoded.status.success(),
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    for (tile, expected_channel) in [0, 0, 2, 2].into_iter().enumerate() {
        let pixel = (30 * 480 + tile * 120 + 60) * 3;
        let rgb = &decoded.stdout[pixel..pixel + 3];
        assert!(
            rgb[expected_channel] > 220 && rgb[2 - expected_channel] < 30,
            "{rgb:?}"
        );
    }
    f.json(&["media", "rm", "$project", "cut"]);
    assert!(strip.is_file());
    assert_eq!(
        listed(&f, "same")["derivatives"]["thumbnail_strip"],
        first["derivatives"]["thumbnail_strip"]
    );
    for row in [first, second] {
        assert!(Path::new(row["path"].as_str().unwrap()).is_file());
    }
}

#[test]
fn removing_the_last_local_import_keeps_a_strip_used_by_another_project() {
    let f = Fixture::new();
    f.json(&["media", "add", "$project", "clip.mp4", "--id", "local"]);
    let row = listed(&f, "local");
    let strip = row["derivatives"]["thumbnail_strip"].as_str().unwrap();
    let bytes = fs::read(strip).unwrap();
    // Register the strip as a linked source in a project outside the library.
    // The first project's cache cannot see that reference.
    f.json(&["project", "create", "Outside", "--out", "outside.plastic"]);
    f.json(&[
        "media",
        "add",
        "./outside.plastic",
        "still.png",
        "--id",
        "linked",
    ]);
    f.json(&["media", "relink", "./outside.plastic", "linked", strip]);
    let media = || f.json(&["media", "ls", "./outside.plastic"])["media"][0].clone();
    assert_eq!(media()["path"], strip);
    f.json(&["media", "rm", "$project", "local"]);
    assert_eq!(media()["exists"], true);
    assert_eq!(fs::read(strip).unwrap(), bytes);
    f.json(&["media", "add", "$project", "clip.mp4", "--id", "again"]);
    assert_eq!(listed(&f, "again")["derivatives"]["thumbnail_strip"], strip);
}

#[test]
fn concurrent_imports_commit_and_share_one_complete_strip() {
    let f = Fixture::new();
    let children = ["first", "second"].map(|id| {
        f.command()
            .args(["--json", "media", "add"])
            .arg(&f.project)
            .args(["clip.mp4", "--id", id])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    });
    for child in children {
        let row = support::parse_json(&passed(child.wait_with_output().unwrap()));
        assert!(row["derivative_error"].is_null(), "{row}");
    }
    let first = listed(&f, "first");
    let second = listed(&f, "second");
    let strip = first["derivatives"]["thumbnail_strip"].as_str().unwrap();
    assert_eq!(second["derivatives"]["thumbnail_strip"], strip);
    assert_eq!(
        support::ffprobe(Path::new(strip))["streams"][0]["codec_name"],
        "png"
    );
    f.json(&["media", "rm", "$project", "first"]);
    assert_eq!(
        listed(&f, "second")["derivatives"]["thumbnail_strip"],
        strip
    );
}

#[test]
fn import_thumbnail_strip_keeps_a_pixel_for_a_thin_source() {
    let f = Fixture::new();
    passed(run(
        Command::new("ffmpeg").current_dir(&f.dir.0).args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=1024x2:r=8:d=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "1",
            "thin.mp4",
        ]),
        None,
    ));
    f.json(&["media", "add", "$project", "thin.mp4"]);
    let row = listed(&f, "thin");
    let strip = Path::new(row["derivatives"]["thumbnail_strip"].as_str().unwrap());
    let info = support::ffprobe(strip);
    assert_eq!(info["streams"][0]["width"], 240);
    assert_eq!(info["streams"][0]["height"], 1);
}

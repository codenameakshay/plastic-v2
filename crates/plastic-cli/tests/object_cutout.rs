#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;
use support::{Fixture, parse_json, passed, run};

const W: usize = 320;
const H: usize = 180;
const APPLE_CENTER: usize = 90 * W + 155;
const BG: usize = 20 * W + 20;

fn write_apple_ppm(path: &Path) {
    let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
    for y in 0..H {
        for x in 0..W {
            let (x, y) = (x as f64, y as f64);
            let ellipse = |cx: f64, cy: f64, rx: f64, ry: f64| ((x - cx) / rx).hypot((y - cy) / ry);
            let body = ellipse(135., 91., 40., 52.).min(ellipse(179., 93., 40., 54.));
            let shine = (-ellipse(133., 61., 15., 21.).powi(2)).exp();
            let stem = x - (y - 52.) / 4.;
            let color = if (150. ..156.).contains(&stem) && (27. ..52.).contains(&y) {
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
            };
            ppm.extend_from_slice(&color);
        }
    }
    fs::write(path, ppm).unwrap();
}

fn make_apple_assets(f: &Fixture) {
    let ppm = f.path("apple.ppm");
    write_apple_ppm(&ppm);
    passed(run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args([
                "-nostdin", "-v", "error", "-y", "-i", "apple.ppm", "-threads", "1", "apple.png",
            ]),
        None,
    ));
    passed(run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args([
                "-nostdin", "-v", "error", "-y", "-loop", "1", "-framerate", "8", "-i",
                "apple.png", "-frames:v", "4", "-c:v", "libx264", "-crf", "12", "-pix_fmt",
                "yuv420p", "-threads", "1", "apple.mp4",
            ]),
        None,
    ));
    passed(run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                "color=c=0x397bb0:s=320x180:r=8:d=0.5", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                "-threads", "1", "blank.mp4",
            ]),
        None,
    ));
    passed(run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args([
                "-nostdin", "-v", "error", "-y", "-i", "blank.mp4", "-frames:v", "1", "-update",
                "1", "-threads", "1", "blank.png",
            ]),
        None,
    ));
}

fn decode_raw(path: &Path, pix_fmt: &str) -> Vec<u8> {
    let out = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args(["-an", "-f", "rawvideo", "-pix_fmt", pix_fmt, "-threads", "1", "-"]),
        None,
    );
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

#[test]
fn cutout_object_isolates_video_subject_roundtrips_tsx_and_rejects_empty_or_bad_subject() {
    let f = Fixture::new();
    make_apple_assets(&f);
    f.json(&["media", "add", "$project", "apple.mp4", "--id", "apple"]);
    f.json(&["media", "add", "$project", "blank.mp4", "--id", "blank"]);
    f.write(
        "timeline.tsx",
        r#"<timeline>
            <track id="video" kind="video">
                <clip id="apple-clip" src="apple" start={0} end={0.5} />
                <clip id="blank-clip" src="blank" start={0.5} end={1.0} />
            </track>
        </timeline>"#,
    );
    f.json(&["source", "apply", "$project", "timeline.tsx"]);

    // Bad --subject value must fail with an error naming the field.
    let bad = f.output(&["cutout", "$project", "apple-clip", "--subject", "banana"], None);
    assert!(!bad.status.success());
    let bad_err = String::from_utf8_lossy(&bad.stderr);
    assert!(bad_err.contains("subject"), "{bad_err}");

    // Empty clip with --subject object must fail cleanly without mutating the project.
    let before = fs::read(f.project.join("project.json")).unwrap();
    let empty = f.output(&["cutout", "$project", "blank-clip", "--subject", "object"], None);
    assert!(!empty.status.success());
    let empty_err = String::from_utf8_lossy(&empty.stderr);
    assert!(empty_err.contains("no foreground object found"), "{empty_err}");
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), before);

    // Object cutout on apple clip isolates the apple and prints/re-applies through TSX cleanly.
    let report = f.json(&["cutout", "$project", "apple-clip", "--subject", "object"]);
    assert_eq!(report["subject"], "object", "{report}");
    let matte_id = report["matte"].as_str().unwrap();
    let matte_file = f.project.join("mattes").join(format!("{matte_id}.mkv"));
    assert!(matte_file.is_file(), "missing matte {}", matte_file.display());
    let gray = decode_raw(&matte_file, "gray");
    assert_eq!(gray.len(), W * H * 4);
    assert!(gray[APPLE_CENTER] >= 220, "apple center alpha {}", gray[APPLE_CENTER]);
    assert!(gray[BG] <= 20, "background alpha {}", gray[BG]);

    let tsx = f.tsx();
    assert!(tsx.contains(report["tsx"]["attribute"].as_str().unwrap()), "{tsx}");
    f.write("roundtrip.tsx", &tsx);
    let applied = f.json(&["source", "apply", "$project", "roundtrip.tsx"]);
    assert_eq!(applied["conflicts"], json!([]), "{applied}");
    assert_eq!(applied["diagnostics"], json!([]), "{applied}");
    assert_eq!(applied["ops"], json!([]), "{applied}");
    assert_eq!(f.tsx(), tsx);
}

#[test]
fn media_matte_and_cutout_separate_person_and_object_caches_and_reject_empty_object() {
    let f = Fixture::new();
    make_apple_assets(&f);
    f.json(&["media", "add", "$project", "apple.mp4", "--id", "apple"]);
    f.json(&["media", "add", "$project", "apple.png", "--id", "apple-still"]);
    f.json(&["media", "add", "$project", "blank.png", "--id", "blank-still"]);

    // Video .mkv cache separation between person and object.
    let person_1 = f.json(&[
        "media", "matte", "$project", "apple", "--subject", "person", "--out", "person-1.mkv",
    ]);
    assert_eq!(person_1["cached"], false, "{person_1}");
    let object_1 = f.json(&[
        "media", "matte", "$project", "apple", "--subject", "object", "--out", "object-1.mkv",
    ]);
    assert_eq!(object_1["cached"], false, "object must not reuse person cache: {object_1}");
    assert_eq!(object_1["subject"], "object", "{object_1}");

    let person_mask = decode_raw(&f.path("person-1.mkv"), "gray");
    let object_mask = decode_raw(&f.path("object-1.mkv"), "gray");
    assert!(person_mask[APPLE_CENTER] <= 20, "person mask should not isolate apple");
    assert!(object_mask[APPLE_CENTER] >= 220, "object mask should isolate apple");
    assert!(object_mask[BG] <= 20);

    let object_2 = f.json(&[
        "media", "matte", "$project", "apple", "--subject", "object", "--out", "object-2.mkv",
    ]);
    assert_eq!(object_2["cached"], true, "{object_2}");
    assert_eq!(fs::read(f.path("object-1.mkv")).unwrap(), fs::read(f.path("object-2.mkv")).unwrap());

    let person_2 = f.json(&[
        "media", "matte", "$project", "apple", "--subject", "person", "--out", "person-2.mkv",
    ]);
    assert_eq!(person_2["cached"], true, "{person_2}");
    assert_eq!(fs::read(f.path("person-1.mkv")).unwrap(), fs::read(f.path("person-2.mkv")).unwrap());

    // Project-cached video MP4 delivery separates person and object cache keys.
    let mp4_person = f.json(&["media", "matte", "$project", "apple", "--subject", "person"]);
    let mp4_object = f.json(&["media", "matte", "$project", "apple", "--subject", "object"]);
    assert_eq!(mp4_person["cached"], false, "{mp4_person}");
    assert_eq!(mp4_object["cached"], false, "{mp4_object}");
    assert_ne!(mp4_person["out"], mp4_object["out"]);

    // Still media matte and cutout separate person and object caches, and fail on blank object.
    let still_person = f.json(&["media", "matte", "$project", "apple-still", "--subject", "person"]);
    let still_object = f.json(&["media", "matte", "$project", "apple-still", "--subject", "object"]);
    assert_eq!(still_person["cached"], false);
    assert_eq!(still_object["cached"], false);
    assert_ne!(still_person["out"], still_object["out"]);

    let cut_person = f.json(&[
        "media", "cutout", "$project", "apple-still", "--subject", "person", "--out", "cut-p.png",
    ]);
    let cut_object = f.json(&[
        "media", "cutout", "$project", "apple-still", "--subject", "object", "--out", "cut-o.png",
    ]);
    assert_eq!(cut_person["cached"], false);
    assert_eq!(cut_object["cached"], false);
    assert_eq!(cut_object["subject"], "object");

    let empty_cut = f.output(
        &[
            "media", "cutout", "$project", "blank-still", "--subject", "object", "--out",
            "empty-cut.png",
        ],
        None,
    );
    assert!(!empty_cut.status.success());
    let err = String::from_utf8_lossy(&empty_cut.stderr);
    assert!(err.contains("no foreground object found"), "{err}");
    assert!(!f.path("empty-cut.png").exists());
}

#[test]
fn mcp_matte_media_supports_object_subject_and_rejects_invalid_subject() {
    let f = Fixture::new();
    make_apple_assets(&f);
    f.json(&["media", "add", "$project", "apple.mp4", "--id", "apple"]);

    let call = |args: Value| -> Value {
        let req = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "matte_media", "arguments": args }
        });
        let output = passed(run(
            f.command().arg("mcp").env("PLASTIC_MCP_TIMEOUT_SECS", "420"),
            Some(&format!("{req}\n")),
        ));
        parse_json(&output)["result"].clone()
    };

    // Invalid subject gives an error naming "subject".
    let bad = call(json!({ "project": f.project, "media": "apple", "subject": "invalid" }));
    assert_eq!(bad["isError"], true, "{bad}");
    assert!(bad["content"][0]["text"].as_str().unwrap().contains("subject"), "{bad}");

    // Object cutout from video via MCP returns a PNG isolating the apple.
    let cut_out = f.path("mcp-apple-cutout.png");
    let res = call(json!({
        "project": f.project, "media": "apple", "cutout": true, "subject": "object",
        "out": cut_out
    }));
    assert_eq!(res["isError"], false, "{res}");
    let report = parse_json(res["content"][0]["text"].as_str().unwrap());
    assert_eq!(report["subject"], "object", "{report}");
    let rgba = decode_raw(&cut_out, "rgba");
    assert_eq!(rgba.len(), W * H * 4);
    assert!(rgba[APPLE_CENTER * 4 + 3] >= 220);
    assert!(rgba[BG * 4 + 3] <= 20);
}

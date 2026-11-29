#[path = "support/n4_cli_scratch.rs"]
mod scratch;

use plastic_core::model::{Content, MatteBinding, MatteRef, Project};
use plastic_core::time::Time;
use scratch::{Scratch, json_output};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn video(s: &Scratch, color: &str, name: &str) {
    let out = Command::new("ffmpeg")
        .env("HOME", s.path("home"))
        .env("PLASTIC_LIBRARY", s.path("library"))
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            &format!("color={color}:s=320x180:r=30:d=2"),
            "-c:v",
            "libx264",
            "-threads",
            "1",
        ])
        .arg(s.path(name))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn pixels(path: &Path) -> Vec<u8> {
    let mut decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut rgba = vec![0; decoder.output_buffer_size().unwrap()];
    let frame = decoder.next_frame(&mut rgba).unwrap();
    assert_eq!(
        (frame.width, frame.height, frame.color_type),
        (320, 180, png::ColorType::Rgba)
    );
    rgba
}

#[test]
fn look_draws_captions_in_front_when_a_bound_matte_file_is_missing() {
    let s = Scratch::new();
    let run = |args: &[&str]| json_output(s.cli().args(args).output().unwrap());
    let dir = s.path("test.plastic");
    let matte_path = dir.join("matte.mkv");
    video(&s, "0x234567", "plate.mp4");
    run(&["new", "plate.mp4", "--out", "test.plastic"]);
    let ops = json!([{"op":"insert", "track":"Captions", "item":{
        "id":"caption", "name":"Caption", "start":705600000, "end":1411200000, "type":"caption",
        "text":"FALLBACK", "style":{"preset":"landmark", "highlight":""},
        "words":[{"text":"FALLBACK","start":0,"end":705600000}]
    }}]);
    fs::write(s.path("caption.json"), ops.to_string()).unwrap();
    run(&["edit", "test.plastic", "--ops", "caption.json"]);
    let look = |out: &str| {
        s.cli()
            .args([
                "look",
                "test.plastic",
                "--at",
                "0.5,1.5",
                "--out",
                out,
                "--compare",
            ])
            .output()
            .unwrap()
    };
    let frame = |report: &Value, i: usize, field: &str| {
        pixels(&s.path(report["frames"][i][field].as_str().unwrap()))
    };
    let report = json_output(look("front"));
    let bare = frame(&report, 0, "frame");
    let front = frame(&report, 1, "frame");
    assert_ne!(front, bare, "the reference frame must have visible text");

    video(&s, "white", "test.plastic/matte.mkv");
    let mut p = Project::load(&dir).unwrap();
    p.tracks
        .iter_mut()
        .flat_map(|track| &mut track.items)
        .find(|item| item.id == "caption")
        .unwrap()
        .unsupported
        .insert(
            "captionComposition".into(),
            json!({"mode":"behind-subject", "fallback":"front"}),
        );
    let mut cutout = p
        .tracks
        .iter()
        .find(|track| {
            track
                .items
                .iter()
                .any(|item| matches!(item.content, Content::Video { .. }))
        })
        .unwrap()
        .clone();
    cutout.id = "cutout-track".into();
    let clip = &mut cutout.items[0];
    let clip_id = std::mem::replace(&mut clip.id, "cutout".into());
    let Content::Video {
        media,
        look: cutout_look,
        audio,
        ..
    } = &mut clip.content
    else {
        panic!("expected a video clip")
    };
    *audio = None;
    let mut matte = p.media[media].clone();
    matte.path = "matte.mkv".into();
    p.media.insert("matte".into(), matte);
    cutout_look.matte = Some(MatteRef {
        media: "matte".into(),
        first: Time::ZERO,
        invert: false,
    });
    cutout_look.matte_binding = Some(MatteBinding {
        clip: clip_id.clone(),
        from: Time::ZERO,
        to: clip.end,
    });
    p.tracks.insert(0, cutout);
    p.save(&dir).unwrap();

    let covered = json_output(look("covered"));
    let masked = frame(&covered, 1, "frame");
    let plate = masked.first_chunk::<4>().unwrap();
    assert!(
        masked.as_chunks::<4>().0.iter().all(|pixel| pixel == plate),
        "the full matte must hide the text over the solid plate"
    );
    assert!(
        masked[..4]
            .iter()
            .zip(&bare[..4])
            .all(|(left, right)| left.abs_diff(*right) <= 3),
        "the full matte must still show the plate"
    );
    fs::rename(&matte_path, s.path("offline.mkv")).unwrap();
    let manifest = fs::read(dir.join("project.json")).unwrap();
    let source = fs::read(dir.join("timeline.tsx")).unwrap();
    let absent = look("missing");
    let stderr = String::from_utf8_lossy(&absent.stderr);
    assert!(
        stderr.contains("missing bound matte test.plastic/matte.mkv"),
        "{stderr}"
    );
    assert!(stderr.contains("using the caption fallback"), "{stderr}");
    let fallback = json_output(absent);
    assert_eq!(covered["matte_fallbacks"], json!([]));
    assert_eq!(
        fallback["matte_fallbacks"],
        json!([{
            "cutout":"cutout", "clip":clip_id, "media":"matte", "path":"test.plastic/matte.mkv"
        }])
    );
    assert_eq!(frame(&fallback, 0, "frame"), bare);
    assert_eq!(frame(&fallback, 1, "frame"), front);
    assert_eq!(frame(&fallback, 1, "before"), front);
    let outside = run(&["look", "test.plastic", "--at", "0.5", "--out", "outside"]);
    assert_eq!(outside["matte_fallbacks"], json!([]));
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), manifest);
    assert!(!matte_path.exists());

    for args in [&[][..], &["--no-mattes"][..]] {
        let strict = s
            .cli()
            .args([
                "export",
                "test.plastic",
                "strict.mp4",
                "--from",
                "1.25",
                "--to",
                "1.75",
            ])
            .args(args)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&strict.stderr);
        assert!(
            !strict.status.success() && stderr.contains("matte.mkv"),
            "{stderr}"
        );
        assert!(!s.path("strict.mp4").exists());
        assert!(!matte_path.exists());
    }

    fs::write(&matte_path, "not a video").unwrap();
    let broken = look("broken");
    let stderr = String::from_utf8_lossy(&broken.stderr);
    assert!(
        !broken.status.success() && stderr.contains("matte.mkv"),
        "{stderr}"
    );
    assert!(!stderr.contains("using the caption fallback"), "{stderr}");
    assert_eq!(fs::read(&matte_path).unwrap(), b"not a video");
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), manifest);
    assert_eq!(fs::read(dir.join("timeline.tsx")).unwrap(), source);
}

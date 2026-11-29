#![cfg(target_os = "macos")]

// Exercise the real headless renderer with the CLI's release dependencies.
use plastic_core::model::{Look, Project};
use plastic_core::time::Time;
use plastic_render::export::Frames;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const TEST: &str = "r6_caption_retry_asks_for_a_fresh_mask";
const CHILD: &str = "PLASTIC_R6_MATTE_TEST_ROOT";
const APP_TEST: &str = "r6_downloaded_app_uses_its_bundled_matte_detector";

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove matte retry fixture");
    }
}

// Emit valid image bytes on every request. The first target response has a
// misplaced first timestamp, so the cached window cannot serve frame zero.
const DETECTOR: &str = r#"
import Foundation

let args = CommandLine.arguments
let media = URL(fileURLWithPath: args[1])
let from = Double(args[2])!
let to = Double(args[3])!
let width = Int(args[4])!
let height = Int(args[5])!
let count = Int(((to - from) * 4).rounded())
let log = media.appendingPathExtension("matte-runs")
let previous = (try? String(contentsOf: log, encoding: .utf8)) ?? ""
let request = "request \(Int(from))\n"
try (previous + request).write(to: log, atomically: true, encoding: .utf8)
let first = media.lastPathComponent == "target.mp4" && from == 0 && !previous.contains(request)
    ? from + 0.25 : from
FileHandle.standardOutput.write(Data(repeating: 255, count: width * height * count))
FileHandle.standardError.write(Data("first \(first) frames \(count)\n".utf8))
"#;

#[test]
fn r6_caption_retry_asks_for_a_fresh_mask() {
    run_test_harness(TEST, false);
}

#[test]
fn r6_downloaded_app_uses_its_bundled_matte_detector() {
    run_test_harness(APP_TEST, true);
}

fn run_test_harness(test: &str, relocated_app: bool) {
    if let Some(root) = std::env::var_os(CHILD) {
        render_retry(Path::new(&root));
        return;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "plastic-r6-matte-{}-{n}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    let scratch = Scratch(path);
    let current_exe = std::env::current_exe().unwrap();
    let (executable, runtime_root) = if relocated_app {
        let contents = scratch.0.join("Plastic.app/Contents");
        let executable = contents.join("MacOS/r6_caption_matte");
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        fs::copy(current_exe, &executable).unwrap();
        let resources = contents.join("Resources");
        fs::create_dir_all(resources.join("tools/code-render")).unwrap();
        fs::write(resources.join("tools/code-render/render.mjs"), "").unwrap();
        (executable, resources)
    } else {
        (current_exe, scratch.0.clone())
    };
    fs::create_dir_all(runtime_root.join("tools/matte")).unwrap();
    fs::write(runtime_root.join("tools/matte/matte.swift"), DETECTOR).unwrap();
    for dir in ["fixtures", "home", "library", "tmp", "cache"] {
        fs::create_dir_all(scratch.0.join(dir)).unwrap();
    }
    let mut command = Command::new(executable);
    command
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, scratch.0.join("fixtures"))
        .env("HOME", scratch.0.join("home"))
        .env("PLASTIC_LIBRARY", scratch.0.join("library"))
        .env("TMPDIR", scratch.0.join("tmp"))
        .env("PLASTIC_CODE_CACHE", scratch.0.join("cache"));
    if relocated_app {
        command.env_remove("PLASTIC_HOME");
    } else {
        command.env("PLASTIC_HOME", runtime_root);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

fn render_retry(root: &Path) {
    for id in ["control", "target"] {
        let duration = if id == "target" {
            "color=red:s=32x32:r=4:d=12"
        } else {
            "color=red:s=32x32:r=4:d=1"
        };
        let output = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-f", "lavfi", "-i", duration, "-threads", "1", "-c:v",
                "libx264", "-pix_fmt", "yuv420p",
            ])
            .arg(root.join(format!("{id}.mp4")))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    let second = Time::of_frame(4, 4);
    let target_duration = Time::of_frame(48, 4);
    let end = second + target_duration;
    let mut look = serde_json::to_value(Look::default()).unwrap();
    look["source_mattes"] = json!({"subject_occlusion": {"enabled": true, "status": "ready"}});
    fs::write(root.join("broken-mask.mkv"), b"invalid saved matte").unwrap();
    let mut control_look = look.clone();
    control_look["source_mattes"]["subject_occlusion"]["matteVideoPath"] = json!("broken-mask.mkv");
    let clip = |id: &str, start: Time, end: Time| {
        json!({
            "id":id, "name":id, "type":"video", "media":id,
            "start":start, "end":end, "src_in":0,
            "look":if id == "control" { &control_look } else { &look },
        })
    };
    let media = |id: &str| {
        json!({
            "name":id, "path":format!("{id}.mp4"), "type":"video",
            "width":32, "height":32, "duration":if id == "target" { target_duration } else { second }, "has_audio":false,
        })
    };
    let project: Project = serde_json::from_value(json!({
        "id":"r6", "name":"Caption retry", "canvas": {"width":32,"height":32,"fps":4,"sample_rate":48000},
        "media":{"control":media("control"), "target":media("target")},
        "tracks":[
            {"id":"caption", "name":"Caption", "kind":"caption", "visible":true, "muted":false,
             "items":[{"id":"caption-1", "name":"Caption", "type":"caption", "start":0,
                "end":end, "text":"Retry", "words":[],
                "style":{"preset":"classic","highlight":"#FFFFFF"},
                "unsupported":{"captionComposition":{"mode":"behind-subject","fallback":"front"}}}]},
            {"id":"video", "name":"Video", "kind":"video", "visible":true, "muted":false,
             "items":[clip("control", Time::ZERO, second), clip("target", second, end)]}
        ]
    })).unwrap();
    let project = Arc::new(project);
    let mut frames = Frames::new(project.clone(), root, 32, 32).unwrap();
    let requests = |id| {
        let path = root.join(format!("{id}.mp4.matte-runs"));
        fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!("read fixture detector log {}: {error}", path.display())
        })
    };

    frames.render(0).unwrap();
    assert_eq!(requests("control"), "request 0\n");
    frames.render(44).unwrap();
    assert_eq!(requests("target"), "request 10\n");
    let failure = frames.render(4).unwrap_err();
    assert!(
        format!("{failure:#}").contains("Vision matte starts after the source frame"),
        "{failure:#}"
    );
    assert_eq!(requests("target"), "request 10\nrequest 0\n");

    // This is the same project resubmission and frame request as editor Retry.
    frames.set_project(project);
    assert_eq!(frames.render(4).unwrap().len(), 32 * 32 * 4);
    frames.render(44).unwrap();
    assert_eq!(requests("target"), "request 10\nrequest 0\nrequest 0\n");
    frames.render(0).unwrap();
    assert_eq!(requests("control"), "request 0\n");
}

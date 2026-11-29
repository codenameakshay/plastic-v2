mod n1_support;
#[path = "../../../parity/contracts/support.rs"]
mod support;

use n1_support::{Running, mcp_json};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use support::{Fixture, ffprobe, passed, run};

fn make_clip(f: &Fixture, name: &str, codec: &str) {
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x90:r=24:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=d=1",
                "-c:v",
                codec,
                "-c:a",
                "aac",
                "-threads",
                "1",
            ])
            .arg(f.path(name)),
        None,
    ));
}

fn listed(f: &Fixture, id: &str) -> Value {
    f.json(&["media", "ls", "$project"])["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .expect("imported media in listing")
        .clone()
}

fn assert_proxy(row: &Value, fps: &str, frames: &str) {
    assert_eq!(row["state"], "ready", "{row}");
    let info = ffprobe(Path::new(row["path"].as_str().unwrap()));
    assert_eq!(info["streams"].as_array().unwrap().len(), 1);
    assert_eq!(info["streams"][0]["codec_name"], "prores");
    assert_eq!(info["streams"][0]["r_frame_rate"], fps);
    assert_eq!(info["streams"][0]["nb_frames"], frames);
    let seconds: f64 = info["streams"][0]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((seconds - 1.0).abs() <= 0.002, "{info}");
}

fn assert_preview(row: &Value, key: &str, expected: (u32, u32)) {
    let bytes = fs::read(row["derivatives"][key].as_str().unwrap()).unwrap();
    let (w, h, pixels) = support::png_pixels(&bytes);
    assert_eq!((w, h), expected, "{key}");
    let channels = pixels.len() / (w as usize * h as usize);
    assert!(
        (1..=4).contains(&channels),
        "{key}: unexpected pixel format"
    );
    assert!(
        pixels
            .chunks_exact(channels)
            .any(|pixel| pixel != &pixels[..channels]),
        "{key} was flat"
    );
}

#[test]
fn import_and_rebuild_apply_proxy_frame_rate_without_retiming_original() {
    let f = Fixture::new();
    make_clip(&f, "camera.mkv", "ffv1");
    let bytes = fs::read(f.path("camera.mkv")).unwrap();
    let row = f.json(&["media", "add", "$project", "camera.mkv", "--fps", "12"]);
    assert_proxy(&row["proxy_status"], "12/1", "12");
    let before = listed(&f, "camera");
    let replacement = f.json(&["media", "proxy", "$project", "camera", "--fps", "8"]);
    let proxy = &replacement["media"][0]["proxy_status"];
    assert_proxy(proxy, "8/1", "8");
    assert_ne!(proxy["path"], before["proxy_status"]["path"]);
    let after = listed(&f, "camera");
    let owned = after["path"].as_str().unwrap();
    assert_eq!(after["path"], before["path"]);
    assert!(Path::new(owned).starts_with(&f.project));
    assert_eq!(fs::read(owned).unwrap(), bytes);
    let info = ffprobe(Path::new(owned));
    assert_eq!(info["streams"][0]["r_frame_rate"], "24/1");
    assert_eq!(info["streams"][1]["codec_type"], "audio");
}

#[test]
fn no_wait_emits_with_poster_before_blocked_proxy_then_finishes() {
    let f = Fixture::new();
    make_clip(&f, "waiting.mkv", "ffv1");
    let real = passed(run(Command::new("/usr/bin/which").arg("ffmpeg"), None));
    f.write(
        "bin/ffmpeg",
        r#"#!/bin/sh
set -eu
for arg do
    case "$arg" in
        *.partial.mov)
            touch "$N1_PROXY_STARTED"
            for i in $(seq 1 300); do
                if [ -e "$N1_RELEASE_PROXY" ]; then
                    exec "$N1_REAL_FFMPEG" "$@"
                fi
                sleep 0.1
            done
            exit 1;;
    esac
done
exec "$N1_REAL_FFMPEG" "$@"
"#,
    );
    fs::set_permissions(f.path("bin/ffmpeg"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(f.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut child = Running(
        f.command()
            .args(["--json", "media", "add"])
            .arg(&f.project)
            .args(["waiting.mkv", "--no-wait"])
            .env("PATH", path)
            .env("N1_REAL_FFMPEG", real.trim())
            .env("N1_PROXY_STARTED", f.path("proxy-started"))
            .env("N1_RELEASE_PROXY", f.path("release-proxy"))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let out = child.0.stdout.take().unwrap();
    let (send, recv) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut stdout = BufReader::new(out);
        let mut line = String::new();
        let _ = send.send(stdout.read_line(&mut line).map(|_| line));
        stdout
    });
    let line = recv.recv_timeout(Duration::from_secs(15));
    let early = line
        .as_ref()
        .ok()
        .and_then(|line| line.as_ref().ok())
        .and_then(|line| serde_json::from_str::<Value>(line).ok())
        .map(|result| (result, listed(&f, "waiting")));
    fs::write(f.path("release-proxy"), []).unwrap();
    let mut rest = String::new();
    assert_eq!(
        reader.join().unwrap().read_line(&mut rest).unwrap(),
        0,
        "{rest}"
    );
    assert!(child.0.wait().unwrap().success());
    let (result, before) = early.unwrap_or_else(|| panic!("no early receipt: {line:?}"));
    assert_eq!(result["media"], "waiting");
    assert!(result["derivative_error"].is_null(), "{result}");
    assert_preview(&before, "poster", (320, 180));
    assert!(before["derivatives"]["waveform"].is_null(), "{before}");
    assert_ne!(before["proxy_status"]["state"], "ready");
    assert!(f.path("proxy-started").is_file());
    let after = listed(&f, "waiting");
    assert_preview(&after, "waveform", (320, 64));
    assert_proxy(&after["proxy_status"], "24/1", "24");
}

#[test]
fn mcp_add_prepares_proxy_poster_and_waveform_from_bundle_copy() {
    let f = Fixture::new();
    make_clip(&f, "interview.mkv", "ffv1");
    let original = fs::read(f.path("interview.mkv")).unwrap();
    let result = mcp_json(
        &f,
        "add_media",
        json!({
            "project":f.project,"file":"interview.mkv","copy":true
        }),
    );
    assert_eq!(result["added"][0]["media"], "interview");
    let row = listed(&f, "interview");
    assert_eq!(row["items"], 0);
    let path = Path::new(row["path"].as_str().unwrap());
    assert!(path.starts_with(&f.project));
    fs::remove_file(f.path("interview.mkv")).unwrap();
    assert_eq!(fs::read(path).unwrap(), original);
    assert_preview(&row, "poster", (320, 180));
    assert_preview(&row, "waveform", (320, 64));
    assert_preview(&row, "thumbnail_strip", (360, 68));
    assert_proxy(&row["proxy_status"], "24/1", "24");
}

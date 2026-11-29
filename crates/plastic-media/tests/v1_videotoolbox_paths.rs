use plastic_core::model::{Canvas, Media, MediaKind, Project};
use plastic_core::time::Time;
use plastic_media::{encode::h264_file, probe::pts_index, proxy};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let output = checked(Command::new("mktemp").args(["-d", "-t", "plastic-v1-videotoolbox"]));
        let path = PathBuf::from(String::from_utf8(output.stdout).unwrap().trim());
        for dir in ["home", "library", "bin", "project.plastic"] {
            fs::create_dir(path.join(dir)).unwrap();
        }
        Self(path)
    }

    fn command(&self, executable: &str) -> Command {
        let mut cmd = Command::new(executable);
        cmd.env("HOME", self.0.join("home"))
            .env("PLASTIC_LIBRARY", self.0.join("library"));
        cmd
    }

    fn source(&self) -> PathBuf {
        let input = self.0.join("source.mov");
        checked(
            self.command("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=320x180:r=12:d=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=48000:duration=1",
                    "-vf",
                    "select='not(eq(n,2)+eq(n,5))'",
                    "-fps_mode",
                    "vfr",
                    "-c:v",
                    "libx264",
                    "-threads",
                    "2",
                    "-c:a",
                    "pcm_s16le",
                ])
                .arg(&input),
        );
        input
    }

    fn shim(&self) -> PathBuf {
        let real = checked(self.command("/bin/sh").args(["-c", "command -v ffmpeg"]));
        let shim = self.0.join("bin/ffmpeg");
        fs::write(self.0.join("real-ffmpeg"), real.stdout).unwrap();
        fs::write(&shim, r#"#!/bin/bash
set -euo pipefail
IFS= read -r real < "$V1_VT_ROOT/real-ffmpeg"
for arg in "$@"; do
    case "$arg" in
        *_videotoolbox)
            "$real" -nostdin -v error -y -i "$V1_VT_ROOT/source.mov" -frames:v 2 -an -c:v copy -f mov "${!#}"
            test -s "${!#}"
            printf '%s\n' "$arg" >> "$V1_VT_ROOT/interrupted"
            if [ "$V1_VT_MODE" = "short" ]; then exit 0; fi
            exit 23 ;;
        prores_ks)
            if [ "$V1_VT_MODE" = "fail-both" ]; then exit 24; fi ;;
    esac
done
exec "$real" "$@"
"#).unwrap();
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o700)).unwrap();
        shim
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn checked(cmd: &mut Command) -> Output {
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn streams(scratch: &Scratch, path: &Path) -> Value {
    let output = checked(
        scratch
            .command("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,profile,pix_fmt,nb_frames,sample_rate,duration:stream_tags=encoder",
                "-of",
                "json",
            ])
            .arg(path),
    );
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["streams"].clone()
}

#[test]
fn v1_videotoolbox_capped_proxy_keeps_the_final_sample_duration() {
    let scratch = Scratch::new();
    let source = scratch.0.join("capped-source.mov");
    checked(
        scratch
            .command("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                "testsrc2=s=320x180:r=24:d=0.5", "-c:v", "libx264", "-threads", "2",
            ])
            .arg(&source),
    );
    let dir = scratch.0.join("project.plastic");
    let project = project(source.clone());
    let proxy::ProxyStatus::Ready { path, .. } =
        proxy::build_with_fps(&project, &dir, "source", 720, Some(12), true).unwrap()
    else {
        panic!("proxy not ready")
    };
    let original = clock(&source);
    assert_eq!(original.len(), 12);
    assert_eq!(clock(&path), original.into_iter().step_by(2).collect::<Vec<_>>());
    assert_eq!(streams(&scratch, &source)[0]["duration"], "0.500000");
    assert_eq!(streams(&scratch, &path)[0]["duration"], "0.500000");
}

fn clock(path: &Path) -> Vec<Time> {
    let index = pts_index(path).unwrap();
    (0..index.len()).map(|i| index.time(i)).collect()
}

fn project(source: PathBuf) -> Project {
    Project {
        id: "v1-proxy".into(),
        name: "Proxy test".into(),
        canvas: Canvas {
            width: 320,
            height: 180,
            fps: 12,
            sample_rate: 48000,
        },
        media: [(
            "source".into(),
            Media {
                name: "source.mov".into(),
                path: source,
                kind: MediaKind::Video {
                    width: 320,
                    height: 180,
                    duration: Time::from_millis(1000),
                    has_audio: true,
                },
            },
        )]
        .into(),
        tracks: vec![],
        markers: vec![],
        provenance: None,
    }
}

#[test]
#[cfg(target_os = "macos")]
fn v1_videotoolbox_proxy_retries_before_publication() {
    if let Some(root) = std::env::var_os("V1_VT_ROOT") {
        let root = PathBuf::from(root);
        let dir = root.join("project.plastic");
        let source = root.join("source.mov");
        let project = project(source.clone());
        let status = proxy::build(&project, &dir, "source", 720, true);
        if std::env::var("V1_VT_MODE").unwrap() == "fail-both" {
            assert!(status.is_err(), "published a failed encode");
        } else {
            let proxy::ProxyStatus::Ready { path, .. } = status.unwrap() else {
                panic!("proxy not ready")
            };
            assert_eq!(clock(&path), clock(&source));
        }
        return;
    }

    let scratch = Scratch::new();
    let source = scratch.source();
    let dir = scratch.0.join("project.plastic");
    let project = project(source.clone());
    let proxy::ProxyStatus::Ready { path, .. } =
        proxy::build(&project, &dir, "source", 720, true).unwrap()
    else {
        panic!("proxy not ready")
    };
    assert_eq!(clock(&source).len(), 10);
    assert_eq!(clock(&path), clock(&source));
    let spec = streams(&scratch, &path);
    assert_eq!(
        spec.as_array().unwrap().len(),
        1,
        "proxy must discard audio"
    );
    assert_eq!(spec[0]["profile"], "Proxy");
    assert_eq!(spec[0]["pix_fmt"], "yuv422p10le");

    scratch.shim();
    let exe = std::env::current_exe().unwrap();
    let search = std::env::split_paths(&std::env::var_os("PATH").unwrap()).collect::<Vec<_>>();
    let path_env =
        std::env::join_paths(std::iter::once(scratch.0.join("bin")).chain(search)).unwrap();
    for mode in ["interrupted", "short", "fail-both"] {
        let previous = fs::read(&path).unwrap();
        checked(
            scratch
                .command(exe.to_str().unwrap())
                .env("PATH", &path_env)
                .env("V1_VT_ROOT", &scratch.0)
                .env("V1_VT_MODE", mode)
                .args([
                    "--exact",
                    "v1_videotoolbox_proxy_retries_before_publication",
                ]),
        );
        if mode == "fail-both" {
            assert_eq!(
                fs::read(&path).unwrap(),
                previous,
                "failed rebuild replaced the prior proxy"
            );
        } else {
            assert_eq!(clock(&path), clock(&source));
            assert!(
                streams(&scratch, &path)[0]["tags"]["encoder"]
                    .as_str()
                    .unwrap()
                    .ends_with("prores_ks")
            );
        }
        let files = fs::read_dir(path.parent().unwrap()).unwrap();
        assert!(
            files
                .map(|entry| entry.unwrap().file_name())
                .all(|name| !name.to_string_lossy().contains(".partial"))
        );
    }
    assert_eq!(
        fs::read_to_string(scratch.0.join("interrupted")).unwrap(),
        "prores_videotoolbox\n".repeat(3)
    );
}

#[test]
fn v1_videotoolbox_h264_preserves_decoded_frames_and_audio() {
    let scratch = Scratch::new();
    let input = scratch.source();
    let command = |program: &str| {
        let mut cmd = scratch.command(program);
        cmd.args(["-nostdin", "-v", "error", "-i"])
            .arg(&input)
            .args([
                "-map",
                "0:v:0",
                "-map",
                "0:a:0?",
                "-threads",
                "2",
                "-vf",
                "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-f",
                "mp4",
            ]);
        cmd
    };
    let software = scratch.0.join("software.mp4");
    checked(command("ffmpeg").args(["-c:v", "libx264"]).arg(&software));
    let output = scratch.0.join("converted.mp4");
    h264_file(&output, || Ok(command("ffmpeg"))).unwrap();
    let spec = streams(&scratch, &output);
    assert_eq!(spec.as_array().unwrap().len(), 2);
    assert_eq!(spec[0]["codec_name"], "h264");
    assert_eq!(spec[0]["pix_fmt"], "yuv420p");
    assert_eq!(spec[1]["codec_name"], "aac");
    assert_eq!(spec[1]["sample_rate"], "48000");
    assert_eq!(clock(&output), clock(&software));
    let decode_audio = |path: &Path| {
        checked(
            scratch
                .command("ffmpeg")
                .args(["-nostdin", "-v", "error", "-i"])
                .arg(path)
                .args(["-map", "0:a:0", "-f", "s16le", "-"]),
        )
        .stdout
    };
    assert_eq!(decode_audio(&output), decode_audio(&software));
    let compare = checked(
        scratch
            .command("ffmpeg")
            .args(["-nostdin", "-v", "info", "-i"])
            .arg(&output)
            .arg("-i")
            .arg(&software)
            .args(["-lavfi", "psnr=shortest=1", "-an", "-f", "null", "-"]),
    );
    let log = String::from_utf8_lossy(&compare.stderr);
    let psnr: f64 = log
        .lines()
        .find_map(|line| line.split_once(" average:"))
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(psnr > 35.0, "decoded H.264 PSNR was {psnr} dB");

    if cfg!(target_os = "macos") {
        let shim = scratch.shim();
        let retried = scratch.0.join("retried.mp4");
        h264_file(&retried, || {
            let mut cmd = command(shim.to_str().unwrap());
            cmd.env("V1_VT_ROOT", &scratch.0)
                .env("V1_VT_MODE", "interrupted");
            Ok(cmd)
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(scratch.0.join("interrupted")).unwrap(),
            "h264_videotoolbox\n"
        );
        assert_eq!(clock(&retried), clock(&software));
        assert_eq!(decode_audio(&retried), decode_audio(&software));
    }
}

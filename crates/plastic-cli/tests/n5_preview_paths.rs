use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);

impl Fixture {
    fn new(video: &str, tone: bool) -> Self {
        // A per-process counter too: parallel tests can read the same nanosecond on macOS.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "n5-preview-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let f = Self(dir.canonicalize().unwrap());
        fs::create_dir(f.0.join("home")).unwrap();
        fs::create_dir(f.0.join("library")).unwrap();
        f.video(video, "source.mp4", tone);
        f.cli(&["new", "source.mp4", "--out", "edit.plastic"]);
        f
    }

    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(&self.0)
            .env("HOME", self.0.join("home"))
            .env("PLASTIC_LIBRARY", self.0.join("library"))
            .env("TMPDIR", &self.0);
        cmd
    }

    fn cli(&self, args: &[&str]) -> Value {
        let raw = checked(self.command(env!("CARGO_BIN_EXE_plastic")).arg("--json").args(args));
        serde_json::from_slice(&raw).unwrap()
    }

    fn cli_with_encoder(&self, args: &[&str], encoder: &str) -> Value {
        let raw = checked(self.command(env!("CARGO_BIN_EXE_plastic"))
            .env("PLASTIC_H264_ENCODER", encoder)
            .arg("--json")
            .args(args));
        serde_json::from_slice(&raw).unwrap()
    }

    fn video(&self, video: &str, out: &str, tone: bool) {
        let mut cmd = self.command("ffmpeg");
        cmd.args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", video]);
        if tone {
            cmd.args(["-f", "lavfi", "-i", "sine=frequency=440", "-shortest"]);
        }
        checked(cmd.args(["-pix_fmt", "yuv420p", "-y", out]));
    }

    fn decode(&self, path: &str, video: bool) -> Vec<u8> {
        let mut cmd = self.command("ffmpeg");
        cmd.args(["-nostdin", "-v", "error", "-i", path]);
        if video {
            cmd.args(["-an", "-vf", "scale=32:24", "-pix_fmt", "rgb24", "-f", "rawvideo"]);
        } else {
            cmd.args(["-map", "0:a:0", "-f", "s16le"]);
        }
        checked(cmd.arg("pipe:1"))
    }

    fn frame_hashes(&self, path: &str) -> Vec<u8> {
        checked(self.command("ffmpeg").args([
            "-nostdin", "-v", "error", "-i", path, "-map", "0:v:0",
            "-fps_mode", "passthrough", "-f", "framehash", "pipe:1",
        ]))
    }

    fn preview(&self, out: &str) -> Value {
        self.cli(&["preview", "edit.plastic", "--out", out])
    }

    fn preview_with_encoder(&self, out: &str, encoder: &str) -> Value {
        self.cli_with_encoder(&["preview", "edit.plastic", "--out", out], encoder)
    }

    fn encoder_available(&self, encoder: &str) -> bool {
        let out = self.0.join(format!("encoder-probe-{encoder}.mp4"));
        let result = self.command("ffmpeg")
            .args([
                "-nostdin", "-hide_banner", "-v", "error", "-f", "lavfi", "-i",
                "color=black:size=32x32:rate=30:duration=0.1", "-frames:v", "2", "-c:v", encoder,
                "-pix_fmt", "nv12", "-y",
            ])
            .arg(&out)
            .output()
            .is_ok_and(|result| result.status.success());
        let _ = fs::remove_file(out);
        result
    }

    fn output_encoder(&self, path: &str) -> String {
        let raw = checked(self.command("ffprobe").args([
            "-v", "error", "-select_streams", "v:0", "-show_entries", "stream_tags=encoder",
            "-of", "json", path,
        ]));
        let probe: Value = serde_json::from_slice(&raw).unwrap();
        probe["streams"][0]["tags"]["encoder"].as_str().unwrap()
            .split_whitespace().last().unwrap().to_string()
    }

    fn export(&self, out: &str) -> Vec<u8> {
        self.cli(&["export", "edit.plastic", out, "--size", "96x64", "--fps", "30"]);
        fs::read(self.0.join(out)).unwrap()
    }

    fn timeline(&self, clips: &str) {
        self.tracks(&format!(r#"<track id="Video" kind="video">{clips}</track>"#));
    }

    fn tracks(&self, tracks: &str) {
        fs::write(self.0.join("edit.tsx"), format!("export default (<timeline>{tracks}</timeline>);")).unwrap();
        self.cli(&["source", "apply", "edit.plastic", "edit.tsx"]);
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn checked(cmd: &mut Command) -> Vec<u8> {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

fn work(report: &Value) -> (u64, u64, u64) {
    (report["segments"].as_u64().unwrap(), report["rendered"].as_u64().unwrap(),
        report["reused"].as_u64().unwrap())
}

#[test]
fn n5_preview_uses_proxy_picture_but_original_audio_and_export() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", true);
    let before = f.export("before.mov");
    let original_report = f.preview("original.mp4");
    assert_eq!(work(&original_report), (1, 1, 0));
    let original_pixels = f.decode("original.mp4", true);
    assert!(original_pixels[0] > 200 && original_pixels[2] < 50);
    let original_audio = f.decode("original.mp4", false);
    assert!(original_audio.as_chunks::<2>().0.iter().any(|&sample| i16::from_le_bytes(sample) > 500));

    let made = f.cli(&["media", "proxy", "edit.plastic", "source", "--res", "720", "--force"]);
    let ready = &made["media"][0]["proxy_status"];
    assert_eq!(ready["state"], "ready");
    let proxy = ready["path"].as_str().unwrap();
    // Use distinct, silent proxy pixels so re-encoding the original cannot pass.
    f.video("color=blue:size=96x64:rate=30:duration=1", proxy, false);
    let proxied = f.preview("proxy.mp4");
    let proxy_pixels = f.decode("proxy.mp4", true);
    assert!(proxy_pixels[0] < 50 && proxy_pixels[2] > 200, "preview did not decode the blue proxy");
    assert_eq!(work(&proxied), (1, 1, 0));
    assert_eq!(f.decode("proxy.mp4", false), original_audio);
    assert_eq!(work(&f.preview("warm.mp4")), (1, 0, 1));
    assert_eq!(f.decode("warm.mp4", true), proxy_pixels);
    assert!(f.export("after.mov") == before, "a playback proxy changed delivery bytes");

    f.video("color=green:size=96x64:rate=30:duration=1", proxy, false);
    assert_eq!(work(&f.preview("rebuilt.mp4")), (1, 1, 0));
    let rebuilt = f.decode("rebuilt.mp4", true);
    assert!(rebuilt[0] < 50 && rebuilt[1] > 100 && rebuilt[2] < 50);

    f.cli(&["media", "proxy", "edit.plastic", "source", "--remove"]);
    assert_eq!(work(&f.preview("removed.mp4")), (1, 0, 1));
    assert_eq!(f.decode("removed.mp4", true), original_pixels);

    let remade = f.cli(&["media", "proxy", "edit.plastic", "source", "--res", "720", "--force"]);
    let stale = remade["media"][0]["proxy_status"]["path"].as_str().unwrap();
    f.video("color=blue:size=96x64:rate=30:duration=1", stale, false);
    f.video("color=yellow:size=96x64:rate=30:duration=1", "replacement.mp4", true);
    fs::rename(f.0.join("replacement.mp4"), f.0.join("source.mp4")).unwrap();
    assert!(f.0.join(stale).exists(), "replacement should leave a stale proxy on disk");
    assert_eq!(work(&f.preview("replaced.mp4")), (1, 1, 0));
    let yellow = f.decode("replaced.mp4", true);
    assert!(yellow[0] > 200 && yellow[1] > 200 && yellow[2] < 50, "preview selected a stale proxy");
}

#[test]
fn n5_preview_cache_separates_h264_encoders_and_reuses_each_choice() {
    let f = Fixture::new("testsrc2=size=96x64:rate=30:duration=1", false);
    for encoder in ["libx264", "h264_videotoolbox"] {
        if !f.encoder_available(encoder) {
            eprintln!("skipping encoder-cache switch: {encoder} is unavailable");
            return;
        }
    }

    let software = f.preview_with_encoder("software.mp4", "software");
    assert_eq!(work(&software), (1, 1, 0));
    assert_eq!(f.output_encoder("software.mp4"), "libx264");

    let hardware = f.preview_with_encoder("hardware.mp4", "hardware");
    assert_eq!(work(&hardware), (1, 1, 0), "changing encoder must invalidate the segment key");
    assert_eq!(f.output_encoder("hardware.mp4"), "h264_videotoolbox");

    let software_warm = f.preview_with_encoder("software-warm.mp4", "software");
    assert_eq!(work(&software_warm), (1, 0, 1), "switching back should reuse the software segment");
    assert_eq!(f.output_encoder("software-warm.mp4"), "libx264");

    let hardware_warm = f.preview_with_encoder("hardware-warm.mp4", "hardware");
    assert_eq!(work(&hardware_warm), (1, 0, 1), "switching back should reuse the hardware segment");
    assert_eq!(f.output_encoder("hardware-warm.mp4"), "h264_videotoolbox");
}

#[test]
fn n5_preview_ripple_renders_only_the_changed_segment() {
    let f = Fixture::new("testsrc2=size=96x64:rate=30:duration=6", true);
    f.timeline(r#"
      <clip id="head" src="source" start={0} end={0.71} />
      <clip id="remove" src="source" start={0.71} end={1.11} in={0.71} />
      <clip id="tail-a" src="source" start={1.11} end={3.41} in={1.11} />
      <clip id="tail-b" src="source" start={3.41} end={5.11} in={3.41} />
    "#);
    let before = f.preview("before.mp4");

    // Remove 12 frames and shorten the head by three. The following clips move
    // by 15 frames, retaining their IDs and their source spans.
    let edited = r#"
      <clip id="head" src="source" start={0} end={0.61} />
      <clip id="tail-a" src="source" start={0.61} end={2.91} in={1.11} />
      <clip id="tail-b" src="source" start={2.91} end={4.61} in={3.41} />
    "#;
    f.timeline(edited);
    let warm = f.preview("ripple.mp4");
    assert_eq!(work(&warm), (4, 1, 3), "ripple did not reuse the three downstream segments");
    assert_eq!(work(&before), (5, 5, 0));

    // A separate, cold project must produce the same frames at the same times.
    let fresh = Fixture::new("testsrc2=size=96x64:rate=30:duration=6", true);
    fresh.timeline(edited);
    assert_eq!(work(&fresh.preview("cold.mp4")), (4, 4, 0));
    let warm_pixels = f.decode("ripple.mp4", true);
    assert_eq!(warm_pixels.len(), 139 * 32 * 24 * 3);
    assert!(f.frame_hashes("ripple.mp4") == fresh.frame_hashes("cold.mp4"), "reused frames differ from cold render");
    let samples = f.decode("ripple.mp4", false);
    assert!(samples.iter().any(|&byte| byte != 0), "fixture audio is silent");
    assert!(samples == fresh.decode("cold.mp4", false), "warm audio differs from cold render");
    let raw = checked(f.command("ffprobe").args([
        "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=avg_frame_rate,nb_frames",
        "-of", "json", "ripple.mp4"
    ]));
    let probe: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(probe["streams"][0], json!({"avg_frame_rate": "30/1", "nb_frames": "139"}));
    eprintln!("ripple: cold {before}; warm {warm}");
}

#[test]
fn n5_preview_edit_variants_match_cold_pixels_and_audio() {
    let video = "testsrc2=size=96x64:rate=30:duration=5";
    let warm = Fixture::new(video, true);
    let cold = Fixture::new(video, true);
    let timelines = |head: f64, cut: f64, middle: &str, lead: &str, caption: bool, audio: &str| {
        let end = cut + 1.0;
        let caps = if caption {
            let a = cut - 0.2;
            let b = cut + 0.2;
            format!(r#"<caption id="caption" start={{{a:.2}}} end={{{b:.2}}} captionText="Across the cut"
                    captionPresetId="classic" captionPosition="center" captionFontSize={{7}} zIndex={{10}}
                    captionWordTimings={{[{{word:"Across",start:{a:.2},end:{cut:.2}}},
                    {{word:"the cut",start:{cut:.2},end:{b:.2}}}]}} />"#)
        } else {
            String::new()
        };
        format!(r#"<track id="Captions" kind="caption">{caps}</track><track id="Video" kind="video">
            <clip id="head" src="source" start={{0}} end={{{head:.2}}} {lead} {audio} />
            <clip id="middle" src="source" start={{{head:.2}}} end={{{cut:.2}}} in={{1}} {middle} {audio} />
            <clip id="tail" src="source" start={{{cut:.2}}} end={{{end:.2}}} in={{3}} {audio} />
            </track>"#)
    };
    let fade_out = r#"transitionOut={{presetId:"fade",duration:0.2}}"#;
    let fade_in = r#"playbackSpeed={1.25} transitionIn={{presetId:"fade",duration:0.2}}"#;
    let keyed = format!(r#"{fade_in} keyframeTracks={{[{{property:"opacity",keyframes:[
        {{time:0,value:0.4}},{{time:0.8,value:1}}]}}]}}"#);
    warm.tracks(&timelines(0.6, 1.6, "", "", false, ""));
    assert_eq!(work(&warm.preview("warm.mp4")), (3, 3, 0));
    let mut previous_audio = warm.decode("warm.mp4", false);
    let mut previous_pixels = warm.frame_hashes("warm.mp4");
    for (label, timeline, expected) in [
        ("trim", timelines(0.4, 1.4, "", "", false, ""), (3, 1, 2)),
        ("speed and downstream shift", timelines(0.4, 1.2, "playbackSpeed={1.25}", "", false, ""), (3, 1, 2)),
        ("transition preroll", timelines(0.4, 1.2, fade_in, fade_out, false, ""), (3, 2, 1)),
        ("keyframe edit", timelines(0.4, 1.2, &keyed, fade_out, false, ""), (3, 2, 1)),
        ("caption across cut", timelines(0.4, 1.2, &keyed, fade_out, true, ""), (3, 2, 1)),
        ("shift caption, transition and keyframes", timelines(0.3, 1.1, &keyed, fade_out, true, ""), (3, 1, 2)),
        ("audio only", timelines(0.3, 1.1, &keyed, fade_out, true, "muted"), (3, 0, 3)),
    ] {
        warm.tracks(&timeline);
        cold.tracks(&timeline);
        let cache = cold.0.join("edit.plastic/.plastic/preview-cache");
        if cache.exists() {
            fs::remove_dir_all(cache).unwrap();
        }
        assert_eq!(work(&warm.preview("warm.mp4")), expected, "{label}");
        assert_eq!(work(&cold.preview("cold.mp4")), (3, 3, 0), "{label}");
        let pixels = warm.frame_hashes("warm.mp4");
        let audio = warm.decode("warm.mp4", false);
        assert!(pixels == cold.frame_hashes("cold.mp4"), "{label}: wrong reused pixels");
        assert!(audio == cold.decode("cold.mp4", false), "{label}: wrong audio mix");
        assert_eq!(pixels == previous_pixels, label == "audio only", "{label}: fixture did not exercise a picture change");
        if label == "audio only" {
            assert!(audio != previous_audio && audio.iter().all(|&sample| sample == 0));
        }
        previous_pixels = pixels;
        previous_audio = audio;
    }
}

#[test]
fn n5_preview_tail_placeholder_keeps_its_blank_frames() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    f.timeline(r#"
        <clip id="ready" src="source" start={0} end={1} />
        <text id="pending" start={1} end={2} textContent="Not ready" pending />
    "#);
    f.preview("pending.mp4");
    let pixels = f.decode("pending.mp4", true);
    assert_eq!(pixels.len(), 60 * 32 * 24 * 3);
    assert!(pixels[0] > 200);
    assert!(pixels[pixels.len() - 32 * 24 * 3..].iter().all(|&channel| channel < 4));

    f.tracks(r#"<track id="Video" kind="video"></track>"#);
    let out = f.command(env!("CARGO_BIN_EXE_plastic"))
        .args(["preview", "edit.plastic", "--out", "empty.mp4"]).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("is empty; the project has 0 frames"));
    assert!(!f.0.join("empty.mp4").exists());
}

#[test]
fn n5_preview_rechecks_saved_authored_mask_pixels() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    f.timeline(r#"<clip id="masked" src="source" start={0} end={1}
        backgroundRemoval={{enabled:true,status:"ready",matteVideoPath:"mask.mp4",
            sourceRange:{startTime:0,endTime:1}}} />"#);
    f.video("color=white:size=96x64:rate=30:duration=1", "edit.plastic/mask.mp4", false);
    f.preview("white.mp4");
    assert!(f.decode("white.mp4", true)[0] > 200);
    f.video("color=black:size=96x64:rate=30:duration=1", "edit.plastic/mask.mp4", false);
    f.preview("black.mp4");
    assert!(f.decode("black.mp4", true).iter().all(|&channel| channel < 4),
        "the previous mask's pixels survived replacement");
}

#[test]
fn n5_preview_uses_original_matte_even_with_its_own_proxy() {
    use plastic_core::model::{Content, MatteRef, Project};
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    f.video("color=white:size=96x64:rate=30:duration=1", "mask.mp4", false);
    let path = f.0.join("edit.plastic");
    let mut p = Project::load(&path).unwrap();
    let mut mask = p.media["source"].clone();
    mask.name = "mask.mp4".into();
    mask.path = f.0.join("mask.mp4");
    p.media.insert("mask".into(), mask);
    let Content::Video { look, .. } = &mut p.tracks[1].items[0].content else { unreachable!() };
    look.matte = Some(MatteRef { media: "mask".into(), first: Default::default(), invert: false });
    p.save(&path).unwrap();
    f.preview("original.mp4");
    let original = f.decode("original.mp4", true);
    assert!(original[0] > 200);
    let made = f.cli(&["media", "proxy", "edit.plastic", "mask", "--res", "720", "--force"]);
    let proxy = made["media"][0]["proxy_status"]["path"].as_str().unwrap();
    f.video("color=black:size=96x64:rate=30:duration=1", proxy, false);
    f.preview("with-proxy.mp4");
    assert!(f.decode("with-proxy.mp4", true) == original, "a proxy replaced the original alpha matte");
}

#[test]
fn n5_preview_finishes_if_the_selected_proxy_is_removed_mid_render() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    let made = f.cli(&["media", "proxy", "edit.plastic", "source", "--res", "720", "--force"]);
    let proxy = made["media"][0]["proxy_status"]["path"].as_str().unwrap();
    f.video("color=blue:size=96x64:rate=30:duration=1", proxy, false);

    let ffprobe = checked(f.command("/usr/bin/which").arg("ffprobe"));
    let bin = f.0.join("bin");
    fs::create_dir(&bin).unwrap();
    let wrapper = bin.join("ffprobe");
    fs::write(&wrapper, r#"#!/bin/zsh
set -euo pipefail
for input in "$@"; do
    if [[ "$input" = "$N5_PROXY" || "${input:t}" = proxy-*.mov ]]; then
        printf 'probe\n' > "$N5_PROBING"
        while [ ! -f "$N5_RELEASE" ]; do sleep 0.02; done
    fi
done
exec "$N5_REAL_FFPROBE" "$@"
"#).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let probing = f.0.join("probing");
    let release = f.0.join("release");
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let mut mcp = Mcp::start(f.command(env!("CARGO_BIN_EXE_plastic"))
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("PLASTIC_MCP_TIMEOUT_SECS", "1")
        .env("N5_REAL_FFPROBE", std::str::from_utf8(&ffprobe).unwrap().trim())
        .env("N5_PROXY", proxy)
        .env("N5_PROBING", &probing)
        .env("N5_RELEASE", &release));
    let request = json!({"name":"preview", "arguments":{"project":"edit.plastic","out":"snapshot.mp4"}});
    let pending = mcp.call(1, "tools/call", request.clone());
    assert_eq!(job(&pending)["status"], "running", "{pending}");
    wait_for_file(&probing);
    fs::remove_file(proxy).unwrap();
    fs::write(&release, "").unwrap();
    let done = (2..12).map(|id| mcp.call(id, "tools/call", request.clone()))
        .find(|result| job(result)["status"] != "running").expect("preview stayed pending");
    assert_eq!(done["isError"], false, "{done}");
    assert!(f.decode("snapshot.mp4", true)[2] > 200);
    f.preview("missing.mp4");
    assert!(f.decode("missing.mp4", true)[0] > 200);
}

struct Mcp {
    child: Child,
    reader: BufReader<std::process::ChildStdout>,
}

impl Mcp {
    fn start(cmd: &mut Command) -> Self {
        let mut child = cmd.arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Self { child, reader }
    }

    fn call(&mut self, id: u32, method: &str, params: Value) -> Value {
        self.send(id, method, params);
        self.reply(id)
    }

    fn send(&mut self, id: u32, method: &str, params: Value) {
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.child.stdin.as_mut().unwrap(), "{request}").unwrap();
    }

    fn reply(&mut self, id: u32) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        reply["result"].clone()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

fn blocked_mcp(f: &Fixture) -> (Mcp, PathBuf, PathBuf) {
    gated_mcp(f, "mux")
}

fn gated_mcp(f: &Fixture, stage: &str) -> (Mcp, PathBuf, PathBuf) {
    let ffmpeg = checked(f.command("/usr/bin/which").arg("ffmpeg"));
    let bin = f.0.join("bin");
    fs::create_dir(&bin).unwrap();
    let wrapper = bin.join("ffmpeg");
    fs::write(&wrapper, r#"#!/bin/zsh
set -euo pipefail
case "$N5_STAGE: $* " in
  mux:*" -f concat "* | segment:*" -map 0:v:0 -c copy -f mp4 "* | detached:*" -f concat "*)
    if [ "$N5_STAGE" = segment ]; then
        printf 'unfinished' > "${argv[-1]}"
    fi
    if [ "$N5_STAGE" = detached ]; then
        node -e '
            const { spawn } = require("node:child_process");
            const profile = process.env.TMPDIR + "/playwright_chromiumdev_profile-n5-stand-in";
            const child = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)", "--",
                "--user-data-dir=" + profile], { detached:true, stdio:"ignore" });
            require("node:fs").writeFileSync(process.env.N5_BROWSER, String(child.pid));
            child.unref();
        '
    fi
    printf 'mux\n' >> "$N5_MUX_LOG"
    while [ ! -f "$N5_RELEASE" ]; do sleep 0.02; done
    ;;
esac
exec "$N5_REAL_FFMPEG" "$@"
"#).unwrap();
    fs::set_permissions(wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let log = f.0.join("mux.log");
    let release = f.0.join("release");
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let mcp = Mcp::start(f.command(env!("CARGO_BIN_EXE_plastic"))
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("PLASTIC_MCP_TIMEOUT_SECS", "1")
        .env("N5_STAGE", stage)
        .env("N5_BROWSER", f.0.join("browser.pid"))
        .env("N5_REAL_FFMPEG", std::str::from_utf8(&ffmpeg).unwrap().trim())
        .env("N5_MUX_LOG", &log)
        .env("N5_RELEASE", &release));
    (mcp, log, release)
}

fn wait_for_file(path: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !path.is_file() {
        assert!(Instant::now() < deadline, "preview did not create {}", path.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn job(result: &Value) -> &Value {
    &result["structuredContent"]["job"]
}

#[test]
fn n5_preview_mcp_timeout_rejoins_the_same_worker() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    let (mut mcp, log, release) = blocked_mcp(&f);
    let output = f.0.join("mcp.mp4");
    let request = json!({"name": "preview", "arguments": {"project": "edit.plastic", "out": &output}});
    let pending = mcp.call(1, "tools/call", request.clone());
    assert_eq!(pending["isError"], false, "{pending}");
    assert_eq!(job(&pending)["status"], "running");
    assert!(job(&pending)["id"].as_str().is_some_and(|id| !id.is_empty()));
    assert!(!output.exists(), "preview published before encoding finished");

    wait_for_file(&log);
    assert_eq!(mcp.call(2, "ping", json!({})), json!({}));
    let still_pending = mcp.call(3, "tools/call", request.clone());
    assert_eq!(job(&still_pending), job(&pending));
    assert!(!output.exists());
    fs::write(&release, "").unwrap();

    wait_for_file(&output);
    let done = (4..14).map(|id| mcp.call(id, "tools/call", request.clone()))
        .find(|reply| job(reply)["status"] != "running").expect("preview stayed pending");
    assert_eq!(job(&done)["id"], job(&pending)["id"]);
    assert_eq!(job(&done)["status"], "succeeded", "{done}");
    let report: Value = serde_json::from_str(done["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["out"], json!(output));
    assert_eq!(work(&report), (1, 1, 0));
    assert_eq!(fs::read_to_string(log).unwrap(), "mux\n", "the retry started another mux");
    assert!(f.decode("mcp.mp4", true)[0] > 200);
    eprintln!("MCP preview: {}; {}", job(&pending), job(&done));

    // Closing the same session with a different preview still pending must abort it.
    fs::remove_file(&release).unwrap();
    let abandoned = f.0.join("abandoned.mp4");
    let result = mcp.call(14, "tools/call", json!({
        "name": "preview", "arguments": {"project": "edit.plastic", "out": &abandoned}
    }));
    assert_eq!(job(&result)["status"], "running", "{result}");
    drop(mcp);
    assert!(!abandoned.exists());
    assert!(!fs::read_dir(&f.0).unwrap().any(|entry|
        entry.unwrap().file_name().to_string_lossy().starts_with("plastic-cli-")));
}

#[test]
fn n5_preview_mcp_jobs_are_bound_to_resolved_projects_and_sessions() {
    let red = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    let blue = Fixture::new("color=blue:size=96x64:rate=30:duration=1", false);
    let alias = red.0.join("alias.plastic");
    std::os::unix::fs::symlink(red.0.join("edit.plastic"), &alias).unwrap();
    let (mut mcp, log, release) = blocked_mcp(&red);
    let request = json!({"name": "preview", "arguments": {"project": &alias}});
    mcp.send(1, "tools/call", request.clone());
    mcp.send(2, "tools/call", json!({"name": "preview", "arguments": {"project": "edit.plastic"}}));
    let first = mcp.reply(1);
    let id = &job(&first)["id"];
    assert_eq!(job(&first)["status"], "running");
    assert_eq!(&job(&mcp.reply(2))["id"], id, "aliases should join one worker");
    wait_for_file(&log);

    let cancel = json!({"name":"cancel_job", "arguments":{"job_id":id}});
    let status = json!({"name":"job_status", "arguments":{"job_id":id,"wait":false}});
    let mut other = Mcp::start(red.command(env!("CARGO_BIN_EXE_plastic")).env("PLASTIC_MCP_TIMEOUT_SECS", "1"));
    assert_eq!(other.call(3, "tools/call", cancel)["isError"], true);
    assert_eq!(other.call(4, "tools/call", status.clone())["isError"], true);
    let conflict = other.call(7, "tools/call", json!({
        "name":"preview", "arguments":{"project":"edit.plastic","to":0.5}
    }));
    assert_eq!(conflict["isError"], true, "a second session wrote to the same output");
    assert!(conflict["content"][0]["text"].as_str().unwrap().contains("already writing"));

    fs::write(&release, "").unwrap();
    wait_for_file(&red.0.join("edit.plastic/.plastic/preview.mp4"));
    fs::remove_file(&alias).unwrap();
    std::os::unix::fs::symlink(blue.0.join("edit.plastic"), &alias).unwrap();
    let new = mcp.call(5, "tools/call", request.clone());
    assert_ne!(&job(&new)["id"], id, "a rebound alias picked up the old project's reply");
    wait_for_file(&blue.0.join("edit.plastic/.plastic/preview.mp4"));
    assert!(blue.decode("edit.plastic/.plastic/preview.mp4", true)[2] > 200);
    let done = mcp.call(6, "tools/call", status);
    assert_eq!(&job(&done)["id"], id);
    assert_eq!(job(&done)["status"], "succeeded");
    assert_eq!(fs::read_to_string(log).unwrap(), "mux\nmux\n");
}

#[test]
fn n5_preview_mcp_cancel_stops_a_pending_job_without_publishing() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    f.preview("keep.mp4");
    let kept = fs::read(f.0.join("keep.mp4")).unwrap();
    let (mut mcp, log, release) = blocked_mcp(&f);
    let req = json!({"name":"preview","arguments":{"project":"edit.plastic","out":"keep.mp4"}});
    let pending = mcp.call(1, "tools/call", req.clone());
    wait_for_file(&log);
    let id = &job(&pending)["id"];
    let conflict = mcp.call(9, "tools/call", json!({
        "name":"preview", "arguments":{"project":"edit.plastic","out":"./keep.mp4","to":0.5}
    }));
    assert_eq!(conflict["isError"], true);
    assert!(conflict["content"][0]["text"].as_str().unwrap().contains("already writing"));
    let cancelled = mcp.call(2, "tools/call", json!({"name":"cancel_job","arguments":{"job_id":id}}));
    assert_eq!(job(&cancelled)["status"], "cancelled", "{cancelled}");
    let status = mcp.call(3, "tools/call", json!({"name":"job_status","arguments":{"job_id":id}}));
    assert_eq!(job(&status), job(&cancelled));
    assert_eq!(fs::read(f.0.join("keep.mp4")).unwrap(), kept);
    assert!(!fs::read_dir(&f.0).unwrap().flatten().any(|entry|
        entry.file_name().to_string_lossy().starts_with("plastic-cli-")));

    fs::write(&release, "").unwrap();
    let next = mcp.call(4, "tools/call", req);
    assert_ne!(&job(&next)["id"], id, "a new preview reattached to a cancelled job");
}

#[test]
fn n5_preview_mcp_abandon_during_segment_write_leaves_no_partial() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    let (mut mcp, log, _) = gated_mcp(&f, "segment");
    let req = json!({"name":"preview","arguments":{"project":"edit.plastic","out":"abandoned.mp4"}});
    let pending = mcp.call(1, "tools/call", req);
    assert_eq!(job(&pending)["status"], "running");
    wait_for_file(&log);
    drop(mcp);
    assert!(!f.0.join("abandoned.mp4").exists());
    assert!(!fs::read_dir(f.0.join("edit.plastic/.plastic/preview-cache")).unwrap().flatten().any(|entry|
        entry.file_name().to_string_lossy().contains(".partial-")), "abandoned segment remained in the bundle");
}

#[test]
fn n5_preview_mcp_abandon_reaps_detached_code_browser() {
    let f = Fixture::new("color=red:size=96x64:rate=30:duration=1", false);
    let (mut mcp, log, _) = gated_mcp(&f, "detached");
    let req = json!({"name":"preview","arguments":{"project":"edit.plastic","out":"abandoned.mp4"}});
    let pending = mcp.call(1, "tools/call", req);
    assert_eq!(job(&pending)["status"], "running");
    wait_for_file(&log);
    let pid = fs::read_to_string(f.0.join("browser.pid")).unwrap();
    let same_process = || {
        let result = Command::new("/bin/ps").args(["-ww", "-p", &pid, "-o", "command="]).output().unwrap();
        let command = String::from_utf8_lossy(&result.stdout);
        result.status.success() && command.contains(&*f.0.to_string_lossy())
            && command.contains("playwright_chromiumdev_profile-n5-stand-in")
    };
    assert!(same_process(), "test sidecar did not start");
    drop(mcp);
    let deadline = Instant::now() + Duration::from_secs(3);
    while same_process() {
        if Instant::now() >= deadline {
            let _ = Command::new("/bin/kill").args(["-KILL", "--", &pid]).status();
            panic!("the detached browser survived preview session close");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

use plastic_core::model::{Look, Project};
use serde_json::{Value, json};
use std::fs;
use std::io::{Cursor, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("plastic-r4-cli-{}-{n}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let fixture = Self(dir);
        let swift = fixture.0.join("swift");
        fs::write(&swift, "#!/bin/zsh\nset -euo pipefail\n[[ $2 == list ]]\nprint -r -- \"$PLASTIC_R4_WINDOWS\"\n").unwrap();
        fs::set_permissions(swift, fs::Permissions::from_mode(0o700)).unwrap();
        fixture
    }

    fn plastic(&self, windows: serde_json::Value) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        let paths = std::env::join_paths(std::iter::once(self.0.clone()).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        ))
        .unwrap();
        cmd.env("PATH", paths)
            .env("PLASTIC_R4_WINDOWS", windows.to_string());
        cmd
    }
}

fn passed(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn mcp(fixture: &Fixture, request: Value) -> Value {
    let reply = mcp_reply(fixture, request);
    assert_eq!(reply["isError"], false, "{reply}");
    reply
}

fn mcp_reply(fixture: &Fixture, request: Value) -> Value {
    let mut child = fixture
        .plastic(json!([]))
        .arg("mcp")
        .env("PLASTIC_MCP_TIMEOUT_SECS", "20")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({
            "jsonrpc":"2.0", "id":1, "method":"tools/call", "params":request,
        })
    )
    .unwrap();
    let reply: Value = serde_json::from_slice(&passed(child.wait_with_output().unwrap())).unwrap();
    reply["result"].clone()
}

fn publish(ipc: &Path, ack: Value) {
    let next = ipc.join("next-state.json");
    fs::write(
        &next,
        json!({
            "pid":std::process::id(), "live_look":true, "last_command":ack,
            "project":ipc.parent().unwrap().canonicalize().unwrap(),
        })
        .to_string(),
    )
    .unwrap();
    fs::rename(next, ipc.join("app.json")).unwrap();
}

fn reply_snapshot(ipc: &Path, project: &Project) {
    reply_snapshot_with(ipc, project, |_| {});
}

fn reply_snapshot_with(ipc: &Path, project: &Project, frames: impl FnOnce(&Path)) {
    let command = ipc.join("command.json");
    let start = Instant::now();
    let bytes = loop {
        match fs::read(&command) {
            Ok(bytes) => break bytes,
            Err(err)
                if err.kind() == std::io::ErrorKind::NotFound
                    && start.elapsed() < Duration::from_secs(4) =>
            {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(err) => panic!("waiting for snapshot request: {err}"),
        }
    };
    let request: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(request["cmd"], "snapshot");
    let id = request["id"].as_u64().unwrap();
    fs::remove_file(command).unwrap();
    let reply = ipc.join(format!("live-look-{id}"));
    fs::write(
        reply.join("snapshot.json"),
        serde_json::to_vec(&(1.25, project)).unwrap(),
    )
    .unwrap();
    frames(&reply);
    publish(ipc, json!(id));
}

fn rgb_at_center(bytes: &[u8]) -> [u8; 3] {
    let mut decoder = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
    let frame = decoder.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (64, 36));
    let center = 18 * frame.line_size + 32 * frame.color_type.samples();
    pixels[center..center + 3].try_into().unwrap()
}

fn decoded_pixels(bytes: &[u8]) -> Vec<u8> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
    let frame = decoder.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (320, 180));
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    pixels.truncate(frame.buffer_size());
    pixels
}

fn pixel_difference_count(left: &[u8], right: &[u8]) -> usize {
    assert_eq!(left.len(), right.len());
    left.as_chunks::<4>().0.iter()
        .zip(right.as_chunks::<4>().0)
        .filter(|(left, right)| left != right)
        .count()
}

#[test]
fn cli_and_mcp_render_live_pixels_using_the_project_directory() {
    let fixture = Fixture::new();
    let project = fixture.0.join("edit.plastic");
    let ipc = project.join(".plastic");
    fs::create_dir_all(project.join("media")).unwrap();
    fs::create_dir(&ipc).unwrap();
    for (name, rgb) in [("red", [255, 0, 0]), ("green", [0, 255, 0])] {
        let mut png = png::Encoder::new(
            fs::File::create(project.join(format!("media/{name}.png"))).unwrap(),
            64,
            36,
        );
        png.set_color(png::ColorType::Rgb);
        png.write_header()
            .unwrap()
            .write_image_data(&rgb.repeat(64 * 36))
            .unwrap();
    }
    let saved: Project = serde_json::from_value(json!({
        "id":"test", "name":"Saved", "canvas":{"width":64,"height":36,"fps":24,"sample_rate":48000},
        "media":{"still":{"name":"still","path":"media/red.png","type":"image","width":64,"height":36}},
        "tracks":[{"id":"picture","name":"Picture","kind":"video","visible":true,"muted":false,
            "items":[{"id":"image","name":"Image","start":0,"end":"2s","type":"image","media":"still","look":Look::default()}]}],
    })).unwrap();
    saved.save(&project).unwrap();
    let mut live = saved.clone();
    live.media.get_mut("still").unwrap().path = "media/green.png".into();

    let cli = |dir: &str| -> (Value, Vec<u8>) {
        let output = fixture
            .plastic(json!([]))
            .arg("look")
            .arg(&project)
            .arg("--out")
            .arg(fixture.0.join(dir))
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&passed(output)).unwrap();
        let bytes = fs::read(report["frames"][0]["frame"].as_str().unwrap()).unwrap();
        (report, bytes)
    };
    let (report, bytes) = cli("closed");
    assert_eq!(report["rendered_state"], "saved");
    assert_eq!(rgb_at_center(&bytes), [255, 0, 0]);

    publish(&ipc, Value::Null);
    let (report, bytes) = std::thread::scope(|scope| {
        scope.spawn(|| reply_snapshot(&ipc, &live));
        cli("live")
    });
    assert_eq!(report["rendered_state"], "live");
    assert_eq!(report["frames"][0]["at"], 1.25);
    assert_eq!(rgb_at_center(&bytes), [0, 255, 0]);
    let reply = std::thread::scope(|scope| {
        scope.spawn(|| reply_snapshot(&ipc, &live));
        mcp(
            &fixture,
            json!({"name":"look","arguments":{"project":project,"width":64}}),
        )
    });
    assert_eq!(reply["structuredContent"]["rendered_state"], "live");
    assert_eq!(reply["content"][0]["text"], "frame at 1.25s");
    assert_eq!(reply["content"][1]["mimeType"], "image/png");
    let mut decode = Command::new("/usr/bin/base64")
        .arg("-D")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    decode
        .stdin
        .take()
        .unwrap()
        .write_all(reply["content"][1]["data"].as_str().unwrap().as_bytes())
        .unwrap();
    assert_eq!(
        rgb_at_center(&passed(decode.wait_with_output().unwrap())),
        [0, 255, 0]
    );
    assert_eq!(Project::load(&project).unwrap(), saved);
}

#[test]
fn look_live_frame_does_not_depend_on_legacy_editor_preview_cache() {
    let f = Fixture::new();
    let project = f.0.join("title.plastic");
    let ipc = project.join(".plastic");
    fs::create_dir_all(&ipc).unwrap();
    let saved: Project = serde_json::from_value(json!({
        "id":"title", "name":"Saved", "canvas":{"width":320,"height":180,"fps":24,"sample_rate":48000},
        "media":{},
        "tracks":[{"id":"picture","name":"Picture","kind":"video","visible":true,"muted":false,
            "items":[{"id":"title-item","name":"Title","start":0,"end":"2s","type":"text","text":"Saved title",
                "style":{"font_size":72,"font_weight":700,"color":"#ff0000"},"look":Look::default()}]}],
    })).unwrap();
    saved.save(&project).unwrap();
    let mut live = saved.clone();
    live.tracks[0].items[0].content = serde_json::from_value(json!({
        "type":"text", "text":"Unsaved live title",
        "style":{"font_size":72,"font_weight":700,"color":"#00ff00"},"look":Look::default()
    })).unwrap();
    let mut preview = plastic_render::export::Frames::new(Arc::new(live.clone()), &project, 960, 540).unwrap();
    let mut preview_bgra = preview.render(30).unwrap().to_vec();
    assert_eq!(preview_bgra.len(), 960 * 540 * 4);
    for pixel in preview_bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let warm_editor = || reply_snapshot_with(&ipc, &live, |dir| {
        let frames_path = dir.join("frames.json");
        if !frames_path.exists() {
            return;
        }
        assert_eq!(serde_json::from_slice::<Value>(&fs::read(frames_path).unwrap()).unwrap(), json!([1.25]));
        let mut file = fs::OpenOptions::new().write(true).truncate(true).open(dir.join("frames.bgra")).unwrap();
        file.write_all(&960u32.to_le_bytes()).unwrap();
        file.write_all(&540u32.to_le_bytes()).unwrap();
        file.write_all(&30u64.to_le_bytes()).unwrap();
        file.write_all(&preview_bgra).unwrap();
    });
    let cli = |name: &str, fresh: bool| -> (Value, Vec<u8>) {
        let mut cmd = f.plastic(json!([]));
        cmd.arg("look").arg(&project)
            .args(["--at", "1.25", "--width", "320", "--out"]).arg(f.0.join(name));
        let output = if fresh { cmd.arg("--fresh").output().unwrap() } else { cmd.output().unwrap() };
        let report: Value = serde_json::from_slice(&passed(output)).unwrap();
        let pixels = decoded_pixels(&fs::read(report["frames"][0]["frame"].as_str().unwrap()).unwrap());
        (report, pixels)
    };
    let live_cli = |name: &str, with_cache: bool| {
        std::thread::scope(|scope| {
            scope.spawn(|| if with_cache { warm_editor() } else { reply_snapshot(&ipc, &live) });
            cli(name, false)
        })
    };
    let (closed, closed_pixels) = cli("closed", false);
    assert_eq!(closed["rendered_state"], "saved");
    publish(&ipc, Value::Null);
    let (warm, warm_pixels) = live_cli("warm", true);
    let (cold, cold_pixels) = live_cli("cold", false);
    let mcp_live = |with_cache: bool| {
        std::thread::scope(|scope| {
            scope.spawn(|| if with_cache { warm_editor() } else { reply_snapshot(&ipc, &live) });
            mcp(&f, json!({"name":"look", "arguments":{"project":project,"at":[1.25],"width":320}}))
        })
    };
    let warm_reply = mcp_live(true);
    let cold_reply = mcp_live(false);
    let mcp_pixels = |reply: &Value| {
        let mut decode = Command::new("/usr/bin/base64").arg("-D").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        decode.stdin.take().unwrap().write_all(reply["content"][1]["data"].as_str().unwrap().as_bytes()).unwrap();
        decoded_pixels(&passed(decode.wait_with_output().unwrap()))
    };
    let warm_mcp_pixels = mcp_pixels(&warm_reply);
    let cold_mcp_pixels = mcp_pixels(&cold_reply);
    let cli_pixel_diffs = pixel_difference_count(&warm_pixels, &cold_pixels);
    let mcp_pixel_diffs = pixel_difference_count(&warm_mcp_pixels, &cold_mcp_pixels);
    assert!(cli_pixel_diffs == 0 && mcp_pixel_diffs == 0,
        "legacy preview cache changed pixels: CLI {cli_pixel_diffs}, MCP {mcp_pixel_diffs}");
    assert_eq!(warm["rendered_state"], "live");
    assert_eq!(cold["rendered_state"], "live");
    assert_eq!(warm["frames"][0]["source"], "live-fresh");
    assert_eq!(cold["frames"][0]["source"], "live-fresh");
    assert_eq!(warm_reply["structuredContent"]["rendered_state"], "live");
    assert_eq!(cold_reply["structuredContent"]["rendered_state"], "live");
    assert_eq!(warm_reply["structuredContent"]["frames"][0]["source"], "live-fresh");
    assert_eq!(cold_reply["structuredContent"]["frames"][0]["source"], "live-fresh");

    let (fresh, fresh_pixels) = cli("fresh", true);
    assert_eq!(fresh["rendered_state"], "saved");
    assert_eq!(fresh_pixels, closed_pixels);
    assert_ne!(cold_pixels, closed_pixels, "the unsaved live title was not rendered");
    assert!(!ipc.join("command.json").exists(), "fresh look contacted the editor");
    let saved_reply = mcp(&f, json!({"name":"look", "arguments":{"project":project,"at":[1.25],"width":320,"fresh":true}}));
    assert_eq!(mcp_pixels(&saved_reply), closed_pixels);
    assert_eq!(saved_reply["structuredContent"]["rendered_state"], "saved");
    assert!(!ipc.join("command.json").exists(), "fresh MCP look contacted the editor");
}

#[test]
fn look_uses_saved_pixels_at_zero_when_the_open_editor_does_not_reply() {
    let fixture = Fixture::new();
    let project = fixture.0.join("stalled.plastic");
    let manifest: plastic_core::model::Project = serde_json::from_value(json!({
        "id":"test", "name":"Saved", "canvas":{"width":64,"height":36,"fps":24,"sample_rate":48000},
        "media":{}, "tracks":[]
    }))
    .unwrap();
    manifest.save(&project).unwrap();
    let grab = |name| {
        let output = fixture
            .plastic(json!([]))
            .arg("look")
            .arg(&project)
            .arg("--out")
            .arg(fixture.0.join(name))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["rendered_state"], "saved");
        assert_eq!(report["frames"][0]["at"], 0.0);
        fs::read(report["frames"][0]["frame"].as_str().unwrap()).unwrap()
    };
    let closed = grab("closed");
    assert!(closed.starts_with(b"\x89PNG\r\n\x1a\n"));
    let ipc = project.join(".plastic");
    fs::create_dir_all(&ipc).unwrap();
    publish(&ipc, Value::Null);
    assert_eq!(grab("unresponsive"), closed);
    assert!(!ipc.join("command.json").exists());

    let reply = mcp(
        &fixture,
        json!({"name":"look","arguments":{"project":project,"width":64}}),
    );
    assert_eq!(reply["structuredContent"]["rendered_state"], "saved");
    assert_eq!(reply["content"][0]["text"], "frame at 0.0s");
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn sleep_and_wake_distinguish_closed_editor_from_an_unopened_project() {
    let fixture = Fixture::new();
    let closed = fixture
        .plastic(json!([]))
        .args(["app", "sleep"])
        .output()
        .unwrap();
    assert_eq!(closed.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&closed.stderr).contains("Plastic is not running."));

    let open = fixture.0.join("open.plastic");
    let target = fixture.0.join("target.plastic");
    fs::create_dir_all(open.join(".plastic")).unwrap();
    fs::create_dir(&target).unwrap();
    let pid = std::process::id();
    fs::write(
        open.join(".plastic/app.json"),
        json!({"pid":pid}).to_string(),
    )
    .unwrap();
    let not_open = fixture
        .plastic(json!([{"project":open,"pid":pid}]))
        .args(["app", "wake"])
        .arg(&target)
        .output()
        .unwrap();
    assert_eq!(not_open.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&not_open.stderr).contains("is not open in a window"));
    assert!(
        !open.join(".plastic/command.json").exists(),
        "explicit project command fell through to a different window"
    );
    assert!(
        !target.join(".plastic").exists(),
        "a missing window was opened"
    );
}

#[test]
fn sleep_refusal_is_an_error_in_both_cli_and_mcp() {
    let fixture = Fixture::new();
    let project = fixture.0.join("busy.plastic");
    let ipc = project.join(".plastic");
    fs::create_dir_all(&ipc).unwrap();
    publish(&ipc, Value::Null);
    let refuse = |reason: &str| {
        let path = ipc.join("command.json");
        let start = Instant::now();
        let request = loop {
            if let Ok(bytes) = fs::read(&path) {
                break serde_json::from_slice::<Value>(&bytes).unwrap();
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "waiting for sleep"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(request["cmd"], "sleep");
        fs::remove_file(path).unwrap();
        let tmp = ipc.join("next-state.json");
        fs::write(
            &tmp,
            json!({"pid":std::process::id(), "asleep":false,
            "last_command":request["id"], "status":reason})
            .to_string(),
        )
        .unwrap();
        fs::rename(tmp, ipc.join("app.json")).unwrap();
    };
    let output = std::thread::scope(|scope| {
        scope.spawn(|| refuse("Cannot sleep while exporting"));
        fixture
            .plastic(json!([]))
            .args(["app", "sleep"])
            .arg(&project)
            .output()
            .unwrap()
    });
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Cannot sleep while exporting"));
    let reply = std::thread::scope(|scope| {
        scope.spawn(|| refuse("Cannot sleep while playing"));
        mcp_reply(
            &fixture,
            json!({"name":"app_command","arguments":{"project":project,"cmd":"sleep"}}),
        )
    });
    assert_eq!(reply["isError"], true);
    assert!(
        reply["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Cannot sleep while playing")
    );
}

use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Fixture {
    root: PathBuf,
    original: Vec<u8>,
}

impl Fixture {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "dl1-export-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
        ));
        fs::create_dir(&root).unwrap();
        let mut fixture = Self { root: root.canonicalize().unwrap(), original: Vec::new() };
        fs::create_dir(fixture.root.join("home")).unwrap();
        fs::create_dir(fixture.root.join("library")).unwrap();
        checked(fixture.command("ffmpeg").args([
            "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=red:size=96x64:rate=30:duration=0.3",
            "-pix_fmt", "yuv420p", "source.mp4",
        ]));
        fixture.original = fs::read(fixture.source()).unwrap();
        checked(fixture.cli().args(["new", "source.mp4", "--out", "edit.plastic"]));
        let project = plastic_core::model::Project::load(&fixture.root.join("edit.plastic")).unwrap();
        assert!(project.media.values().any(|media| media.path == fixture.source()), "fixture must link the original");
        fixture
    }

    fn source(&self) -> PathBuf {
        self.root.join("source.mp4")
    }

    fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(&self.root)
            .env("HOME", self.root.join("home"))
            .env("PLASTIC_LIBRARY", self.root.join("library"))
            .env("TMPDIR", &self.root);
        cmd
    }

    fn cli(&self) -> Command {
        self.command(env!("CARGO_BIN_EXE_plastic"))
    }

    fn instrument(&self, cmd: &mut Command, phase: &str) {
        let real_ffmpeg = checked(self.command("/usr/bin/which").arg("ffmpeg"));
        let bin = self.root.join("bin");
        fs::create_dir(&bin).unwrap();
        let script = bin.join("ffmpeg");
        fs::write(&script, r#"#!/bin/zsh
set -euo pipefail
test "$1" = -nostdin
case "$DL1_PHASE: $* " in
  preflight:*) : > "$DL1_ENCODING" ;;
  preview:*" -f concat "* | export:*" -f rawvideo "*" -i pipe:0 "*)
    "$DL1_FFMPEG" "$@"
    /bin/ln "$DL1_SOURCE" "$DL1_LATE_OUTPUT"
    exit 0
    ;;
esac
exec "$DL1_FFMPEG" "$@"
"#).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let paths = [bin].into_iter().chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()).collect::<Vec<_>>());
        cmd.env("PATH", std::env::join_paths(paths).unwrap())
            .env("DL1_PHASE", phase)
            .env("DL1_FFMPEG", std::str::from_utf8(&real_ffmpeg).unwrap().trim())
            .env("DL1_ENCODING", self.root.join("encoding"))
            .env("DL1_SOURCE", self.source())
            .env("DL1_LATE_OUTPUT", self.root.join("late.mp4"));
    }

    fn preview(&self, cmd: &mut Command, out: &str) -> Output {
        cmd.args(["preview", "edit.plastic", "--to", "0.1", "--out", out]).output().unwrap()
    }

    fn mcp(&self, cmd: &mut Command, name: &str, arguments: Value) -> Value {
        let mut child = cmd.arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        writeln!(child.stdin.take().unwrap(), "{}", json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        })).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(reply["result"].is_object(), "{reply}");
        reply["result"].clone()
    }

    fn export(&self, cmd: &mut Command, out: &str, queued: bool) -> Value {
        let reply = self.mcp(cmd, "export_video", json!({
            "project": "edit.plastic", "out": out, "size": "96x64",
            "from": 0, "to": 0.1, "noWait": queued,
        }));
        let Some(id) = reply["structuredContent"]["job"]["id"].as_str() else { return reply };
        assert!(queued, "synchronous export returned a job: {reply}");
        let deadline = Instant::now() + Duration::from_secs(35);
        loop {
            let status = self.mcp(&mut self.cli(), "job_status", json!({"job_id": id, "wait": false}));
            match status["structuredContent"]["job"]["status"].as_str() {
                Some("done" | "failed") => return status,
                Some("running") if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                _ => panic!("export did not finish: {status}"),
            }
        }
    }

    fn assert_refusal(&self, error: &str) {
        assert!(error.contains("aliases project input") && error.contains("source.mp4"), "{error}");
        assert_eq!(fs::read(self.source()).unwrap(), self.original, "linked source changed");
    }

    fn assert_delivery(&self, out: &str) {
        let frames = checked(self.command("ffprobe").args([
            "-v", "error", "-select_streams", "v:0", "-count_frames",
            "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0", out,
        ]));
        assert_eq!(std::str::from_utf8(&frames).unwrap().trim(), "3");
        assert_eq!(fs::read(self.source()).unwrap(), self.original, "linked source changed");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn checked(cmd: &mut Command) -> Vec<u8> {
    let output = cmd.output().unwrap();
    assert!(output.status.success(), "{cmd:?}: {}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

#[test]
fn dl1_cli_preview_refuses_linked_source_paths() {
    let f = Fixture::new();
    symlink(f.source(), f.root.join("symbolic.mp4")).unwrap();
    fs::hard_link(f.source(), f.root.join("hard.mp4")).unwrap();
    for path in ["symbolic.mp4", "hard.mp4", "source.mp4"] {
        let result = f.preview(&mut f.cli(), path);
        assert!(!result.status.success(), "preview accepted {path}: {result:?}");
        f.assert_refusal(&String::from_utf8_lossy(&result.stderr));
        assert_eq!(fs::read(f.root.join(path)).unwrap(), f.original, "preview replaced {path}");
    }
    assert!(!f.root.join("edit.plastic/.plastic/preview-cache").exists(), "preview rendered before rejecting the destination");
    assert_eq!(fs::read_link(f.root.join("symbolic.mp4")).unwrap(), f.source());
    assert!(f.preview(&mut f.cli(), "delivery.mp4").status.success());
    f.assert_delivery("delivery.mp4");
}

#[test]
fn dl1_cli_preview_refuses_project_files_and_unused_media() {
    let f = Fixture::new();
    let bundle = f.root.join("edit.plastic");
    fs::write(bundle.join("transcript.json"), b"[]").unwrap();
    let unused = f.root.join("unused.mp4");
    fs::copy(f.source(), &unused).unwrap();
    let mut project = plastic_core::model::Project::load(&bundle).unwrap();
    let mut media = project.media["source"].clone();
    media.path = unused;
    project.media.insert("unused".into(), media);
    project.save(&bundle).unwrap();

    for out in ["edit.plastic/project.json", "edit.plastic/timeline.tsx", "edit.plastic/transcript.json", "unused.mp4"] {
        let path = f.root.join(out);
        let bytes = fs::read(&path).unwrap();
        let result = f.preview(&mut f.cli(), out);
        assert!(!result.status.success(), "preview accepted {out}: {result:?}");
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(error.contains("aliases project input") && error.contains(out), "{error}");
        assert_eq!(fs::read(path).unwrap(), bytes, "preview replaced {out}");
    }
    assert!(!bundle.join(".plastic/preview-cache").exists(), "preview rendered before rejecting the destination");
    assert!(f.preview(&mut f.cli(), "delivery.mp4").status.success());
    f.assert_delivery("delivery.mp4");
}

fn assert_late_alias_intact(f: &Fixture) {
    use std::os::unix::fs::MetadataExt as _;
    let late = f.root.join("late.mp4");
    assert_eq!(fs::read(&late).unwrap(), f.original, "export replaced the new alias");
    assert_eq!(fs::metadata(&late).unwrap().ino(), fs::metadata(f.source()).unwrap().ino());
}

#[test]
fn dl1_cli_preview_rechecks_the_destination_after_muxing() {
    let f = Fixture::new();
    let mut cmd = f.cli();
    f.instrument(&mut cmd, "preview");
    let result = f.preview(&mut cmd, "late.mp4");
    assert!(!result.status.success(), "preview published over a late alias: {result:?}");
    f.assert_refusal(&String::from_utf8_lossy(&result.stderr));
    assert_late_alias_intact(&f);
    assert!(f.preview(&mut f.cli(), "delivery.mp4").status.success());
    f.assert_delivery("delivery.mp4");
}

fn assert_mcp_refusal(f: &Fixture, reply: &Value) {
    assert_eq!(reply["isError"], true, "{reply}");
    f.assert_refusal(reply["content"][0]["text"].as_str().unwrap());
}

fn check_mcp_preflight(queued: bool) {
    let f = Fixture::new();
    let mut cmd = f.cli();
    f.instrument(&mut cmd, "preflight");
    let reply = f.mcp(&mut cmd, "export_video", json!({
        "project": "edit.plastic", "out": "source.mp4", "size": "96x64",
        "from": 0, "to": 0.1, "noWait": queued,
    }));
    assert_mcp_refusal(&f, &reply);
    assert!(reply["structuredContent"]["job"]["id"].is_null(), "{reply}");
    assert!(!f.root.join("encoding").exists(), "MCP rendered before rejecting the destination");
    let delivery = f.export(&mut f.cli(), "delivery.mp4", queued);
    assert_eq!(delivery["isError"], false, "{delivery}");
    f.assert_delivery("delivery.mp4");
}

#[test]
fn dl1_mcp_sync_export_refuses_a_linked_source_before_rendering() {
    check_mcp_preflight(false);
}

#[test]
fn dl1_mcp_queued_export_refuses_a_linked_source_before_scheduling() {
    check_mcp_preflight(true);
}

fn check_mcp_publication(queued: bool) {
    let f = Fixture::new();
    let mut cmd = f.cli();
    f.instrument(&mut cmd, "export");
    let reply = f.export(&mut cmd, "late.mp4", queued);
    assert_mcp_refusal(&f, &reply);
    if queued {
        assert_eq!(reply["structuredContent"]["job"]["status"], "failed", "{reply}");
    }
    assert_late_alias_intact(&f);
    let delivery = f.export(&mut f.cli(), "delivery.mp4", queued);
    assert_eq!(delivery["isError"], false, "{delivery}");
    f.assert_delivery("delivery.mp4");
}

#[test]
fn dl1_mcp_sync_export_rechecks_the_destination_before_publication() {
    check_mcp_publication(false);
}

#[test]
fn dl1_mcp_queued_export_rechecks_the_destination_before_publication() {
    check_mcp_publication(true);
}

#[test]
fn dl1_mcp_preview_rechecks_its_own_final_destination() {
    let f = Fixture::new();
    let mut cmd = f.cli();
    f.instrument(&mut cmd, "preview");
    let reply = f.mcp(&mut cmd, "preview", json!({"project": "edit.plastic", "to": 0.1, "out": "late.mp4"}));
    assert_mcp_refusal(&f, &reply);
    assert_late_alias_intact(&f);
    let delivery = f.mcp(&mut f.cli(), "preview", json!({"project": "edit.plastic", "to": 0.1, "out": "delivery.mp4"}));
    assert_eq!(delivery["isError"], false, "{delivery}");
    f.assert_delivery("delivery.mp4");
}

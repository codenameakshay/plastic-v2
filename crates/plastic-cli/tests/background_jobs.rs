use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

#[test]
fn p3_code_prerender_reports_live_unique_frame_progress() {
    use plastic_core::model::{Content, Item, Media, MediaKind, Project, Track, TrackKind};
    use plastic_core::time::Time;

    let fixture = Fixture::new();
    let project = fixture.0.join("edit.plastic");
    let mut edit = Project::load(&project).unwrap();
    edit.media.clear();
    for (id, source) in [
        ("animated", r##"export default ({ time, height }) => <div style={{width: 8 + time * 16, height, background: "#ce5632"}} />"##),
        ("still", r##"export default ({ width, height }) => <div style={{width, height, background: "#123456"}} />"##),
    ] {
        edit.media.insert(id.into(), Media {
            name: id.into(), path: PathBuf::new(),
            kind: MediaKind::Code { source: source.into(), width: 96, height: 64, assets: Default::default() },
        });
    }
    edit.tracks = [("front", "animated"), ("duplicate", "animated"), ("back", "still")]
        .into_iter().map(|(id, media)| Track {
            id: id.into(), name: id.into(), kind: TrackKind::Video, visible: true, muted: false,
            locked: false, solo: false, unsupported: Default::default(),
            items: vec![Item {
                id: format!("{id}-clip"), name: id.into(), start: Time::ZERO,
                end: Time::of_frame(60, 30),
                content: Content::Code { media: media.into(), src_in: Time::ZERO, look: Default::default() },
                hidden: false, z_index: 0.0, unsupported: Default::default(),
            }],
        }).collect();
    edit.save(&project).unwrap();

    let start = fixture.command_json(fixture.cli()
        .env("PLASTIC_CODE_CACHE", fixture.0.join("code-cache"))
        .args(["export", "edit.plastic", "out.mp4", "--no-wait", "--code-workers", "1", "--fps", "30", "--size", "96x64"]));
    let id = start["jobId"].as_str().unwrap();
    let log = Path::new(start["logPath"].as_str().unwrap());
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut saw_live = false;
    let mut last_done = 0;
    loop {
        let status = fixture.json(&["jobs", "status", id]);
        let code = &status["codePrerender"];
        if let Some(done) = code["framesDone"].as_u64() {
            assert_eq!(code["framesTotal"], 61, "60 timed frames plus one shared still");
            assert!(done >= last_done && done <= 61, "nonmonotonic progress: {status}");
            last_done = done;
            if status["state"] == "running" && status["stage"] == "code" && (1..61).contains(&done) {
                assert!(code["framesPerSecond"].as_f64().is_some_and(|n| n > 0.0));
                assert!(code["etaSeconds"].as_f64().is_some_and(|n| n > 0.0));
                assert!(status["status"].as_str().unwrap().contains(&format!("{done}/61 frames")));
                saw_live = true;
            }
        }
        if status["state"] == "done" {
            assert!(saw_live, "no measurable progress was visible during prerender");
            assert_eq!(status["progress"], 100);
            assert_eq!(status["result"]["stats"]["code_frames_rendered"], 61);
            assert_eq!(code["framesDone"], 61);
            assert_eq!(code["etaSeconds"].as_f64(), Some(0.0));
            let saved: Value = serde_json::from_slice(&fs::read(log.with_file_name("job.json")).unwrap()).unwrap();
            assert_eq!(saved["codePrerender"], *code);
            break;
        }
        assert!(status["state"] == "running" && Instant::now() < deadline,
            "job did not finish: {status}\n{}", fs::read_to_string(log).unwrap());
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "plastic-background-jobs-{}-{n}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let setup = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=red:size=96x64:rate=30:duration=1",
                "-pix_fmt",
                "yuv420p",
                "source.mp4",
            ])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            setup.status.success(),
            "{}",
            String::from_utf8_lossy(&setup.stderr)
        );
        let f = Self(root);
        f.json(&["new", "source.mp4", "--out", "edit.plastic"]);
        f
    }

    fn cli(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        cmd.current_dir(&self.0)
            .env("HOME", &self.0)
            .env("TMPDIR", &self.0);
        cmd
    }

    fn json(&self, args: &[&str]) -> Value {
        self.command_json(self.cli().args(args))
    }

    fn command_json(&self, cmd: &mut Command) -> Value {
        let result = cmd.arg("--json").output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice(&result.stdout).unwrap()
    }

    fn await_file(&self, path: &Path) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !path.is_file() {
            assert!(
                Instant::now() < deadline,
                "{} was not created",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn mcp(&self, name: &str, arguments: Value) -> Value {
        self.mcp_cmd(&mut self.cli(), name, arguments)
    }

    fn mcp_cmd(&self, cmd: &mut Command, name: &str, arguments: Value) -> Value {
        let mut child = cmd
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            })
        )
        .unwrap();
        let reply = child.wait_with_output().unwrap();
        assert!(reply.status.success());
        serde_json::from_slice::<Value>(&reply.stdout).unwrap()["result"].clone()
    }
}

#[test]
fn slow_mcp_export_returns_a_live_job_without_no_wait() {
    let f = Fixture::new();
    fs::write(f.0.join("keep.mp4"), b"existing video").unwrap();
    fs::create_dir(f.0.join("bin")).unwrap();
    let ffmpeg = f.0.join("bin/ffmpeg");
    fs::write(&ffmpeg, "#!/bin/sh\nset -eu\ntest \"$1\" = -nostdin\nprintf '%s' $$ > \"$HOME/encoder-pid\"\nexec /bin/sleep 60\n").unwrap();
    fs::set_permissions(ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![f.0.join("bin")];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let reply = f.mcp_cmd(
        f.cli()
            .env("PATH", std::env::join_paths(paths).unwrap())
            .env_remove("PLASTIC_MCP_TIMEOUT_SECS"),
        "export_video",
        json!({"project":"edit.plastic","out":"keep.mp4"}),
    );
    assert_eq!(reply["isError"], false, "{reply}");
    assert_eq!(reply["structuredContent"]["job"]["status"], "running");
    let id = reply["structuredContent"]["job"]["id"].as_str().unwrap();
    f.await_file(&f.0.join("encoder-pid"));
    let pid = fs::read_to_string(f.0.join("encoder-pid")).unwrap();
    let alive = || {
        Command::new("/bin/kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    assert!(alive(), "encoder exited when the MCP server exited");
    let canceled = f.mcp("cancel_job", json!({"job_id":id}));
    assert_eq!(
        canceled["structuredContent"]["job"]["status"], "cancelled",
        "{canceled}"
    );
    assert!(!alive(), "encoder survived cancellation");
    assert_eq!(fs::read(f.0.join("keep.mp4")).unwrap(), b"existing video");
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn detached_export_completes_after_launching_cli_exits() {
    let f = Fixture::new();
    let started = f.json(&["export", "edit.plastic", "delivered.webm", "--no-wait"]);
    assert_eq!(started["state"], "running");
    let id = started["jobId"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let finished = loop {
        let job = f.json(&["jobs", "status", id]);
        if job["state"] != "running" {
            break job;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(30));
    };
    assert_eq!(finished["state"], "done", "{finished}");
    assert_eq!(finished["progress"], 100);
    assert_eq!(
        finished["result"]["out"],
        json!(f.0.canonicalize().unwrap().join("delivered.webm"))
    );
    let ffprobe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
            "delivered.webm",
        ])
        .current_dir(&f.0)
        .output()
        .unwrap();
    assert!(ffprobe.status.success());
    assert_eq!(ffprobe.stdout, b"vp9\n");
    assert_eq!(f.json(&["jobs", "list"])["jobs"][0]["jobId"], id);
    let end = f.mcp("job_status", json!({"job_id": id}));
    assert_eq!(end["structuredContent"]["job"]["status"], "done", "{end}");
    assert_eq!(end["structuredContent"]["job"]["firstEnd"], true);
    let repeated = f.mcp("job_status", json!({"job_id": id}));
    assert_eq!(repeated["structuredContent"]["job"]["firstEnd"], false);
    let late = f.mcp("cancel_job", json!({"job_id": id}));
    assert_eq!(late["structuredContent"]["job"]["status"], "done");
    assert_eq!(
        late["content"][0]["text"],
        format!("Job {id} already finished.")
    );
}

#[test]
fn listing_reconciles_a_crashed_export_without_touching_its_destination() {
    fn parent(pid: &str) -> String {
        let output = Command::new("/bin/ps")
            .args(["-o", "ppid=", "-p", pid])
            .output()
            .unwrap();
        assert!(output.status.success(), "no parent for PID {pid}");
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    let f = Fixture::new();
    let dest = f.0.join("delivery");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("keep.mp4"), b"original delivery").unwrap();
    fs::create_dir(f.0.join("bin")).unwrap();
    let ffmpeg = f.0.join("bin/ffmpeg");
    fs::write(&ffmpeg, "#!/bin/sh\nset -eu\ntest \"$1\" = -nostdin\nprintf '%s\\n' $$ > \"$HOME/encoder-pid\"\nexec /bin/sleep 60\n").unwrap();
    fs::set_permissions(ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![f.0.join("bin")];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let started = f.command_json(
        f.cli()
            .env("PATH", std::env::join_paths(paths).unwrap())
            .args(["export", "edit.plastic", "delivery/keep.mp4", "--no-wait"]),
    );
    let id = started["jobId"].as_str().unwrap();
    let marker = f.0.join("encoder-pid");
    f.await_file(&marker);
    let pid = fs::read_to_string(marker).unwrap();
    let render = parent(pid.trim());
    let supervisor = parent(&render);
    let command = Command::new("/bin/ps")
        .args(["-o", "command=", "-p", &supervisor])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&command.stdout).contains("--job-worker "));
    assert_eq!(f.json(&["jobs", "status", id])["state"], "running");
    assert!(
        Command::new("/bin/kill")
            .args(["-KILL", &supervisor])
            .status()
            .unwrap()
            .success()
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    let failed = loop {
        let job = f.json(&["jobs", "list"])["jobs"][0].clone();
        if job["state"] != "running" || Instant::now() >= deadline {
            break job;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(failed["state"], "failed", "{failed}");
    assert_eq!(
        failed["error"],
        "export worker exited before completing the job"
    );
    assert_eq!(f.json(&["jobs", "cancel", id]), failed);
    assert_eq!(
        fs::read(dest.join("keep.mp4")).unwrap(),
        b"original delivery"
    );
    assert_eq!(
        fs::read_dir(&dest).unwrap().count(),
        1,
        "staging survived the crash"
    );
}

#[test]
fn different_projects_render_concurrently_but_cannot_start_twice() {
    let f = Fixture::new();
    f.json(&["new", "source.mp4", "--out", "other.plastic"]);
    fs::create_dir(f.0.join("bin")).unwrap();
    let ffmpeg = f.0.join("bin/ffmpeg");
    fs::write(&ffmpeg, "#!/bin/sh\nset -eu\ntest \"$1\" = -nostdin\nprintf '%s\\n' $$ > \"$PLASTIC_TEST_ENCODER_PID\"\nexec /bin/sleep 60\n").unwrap();
    fs::set_permissions(ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![f.0.join("bin")];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(paths).unwrap();
    let first_pid = f.0.join("first-pid");
    let second_pid = f.0.join("second-pid");
    let launch = |project, out, marker: &Path| {
        f.command_json(
            f.cli()
                .env("PATH", &path)
                .env("PLASTIC_TEST_ENCODER_PID", marker)
                .args(["export", project, out, "--no-wait"]),
        )
    };
    let first = launch("edit.plastic", "first.mp4", &first_pid);
    let second = launch("other.plastic", "second.mp4", &second_pid);
    f.await_file(&first_pid);
    f.await_file(&second_pid);
    let duplicate = f
        .cli()
        .env("PATH", &path)
        .args(["export", "./edit.plastic", "duplicate.mp4", "--no-wait"])
        .output()
        .unwrap();
    let foreground = f
        .cli()
        .args(["export", "./edit.plastic", "foreground.mp4"])
        .output()
        .unwrap();
    let foreground_mcp = f.mcp(
        "export_video",
        json!({"project":"./edit.plastic","out":"foreground-mcp.mp4","noWait":false}),
    );

    let first_id = first["jobId"].as_str().unwrap();
    let second_id = second["jobId"].as_str().unwrap();
    assert_eq!(f.json(&["jobs", "cancel", first_id])["state"], "cancelled");
    assert_eq!(f.json(&["jobs", "status", second_id])["state"], "running");
    let pid = fs::read_to_string(&second_pid).unwrap();
    assert!(
        Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(f.json(&["jobs", "cancel", second_id])["state"], "cancelled");
    // Clean up an unexpected third worker on the old implementation so the
    // red regression run cannot leave a live process behind.
    if duplicate.status.success() {
        let third: Value = serde_json::from_slice(&duplicate.stdout).unwrap();
        f.json(&["jobs", "cancel", third["jobId"].as_str().unwrap()]);
    }
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("already running"));
    assert!(!foreground.status.success(), "{foreground:?}");
    assert!(String::from_utf8_lossy(&foreground.stderr).contains("already running"));
    assert_eq!(foreground_mcp["isError"], true, "{foreground_mcp}");
    assert!(
        foreground_mcp["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("already running")
    );
    assert!(!f.0.join("foreground.mp4").exists());
    assert!(!f.0.join("foreground-mcp.mp4").exists());
    let retry = launch("edit.plastic", "retry.mp4", &first_pid);
    assert_eq!(
        f.json(&["jobs", "cancel", retry["jobId"].as_str().unwrap()])["state"],
        "cancelled"
    );
}

#[test]
fn cancel_kills_the_render_and_preserves_the_existing_destination() {
    let f = Fixture::new();
    let dest = f.0.join("delivery");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("keep.webm"), b"old destination").unwrap();
    fs::create_dir(f.0.join("bin")).unwrap();
    let fake = f.0.join("bin/ffmpeg");
    fs::write(&fake, "#!/bin/sh\nset -eu\ntest \"$1\" = -nostdin\nprintf '%s' $$ > \"$PLASTIC_JOB_MARKER\"\nexec /bin/sleep 60\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let marker = f.0.join("render-started");
    let mut path = vec![f.0.join("bin")];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let mut cmd = f.cli();
    cmd.env("PATH", std::env::join_paths(path).unwrap())
        .env("PLASTIC_JOB_MARKER", &marker);
    let started =
        f.command_json(cmd.args(["export", "edit.plastic", "delivery/keep.webm", "--no-wait"]));
    let id = started["jobId"].as_str().unwrap();
    f.await_file(&marker);
    let pending = f.mcp("job_status", json!({"job_id": id, "wait": false}));
    assert_eq!(
        pending["structuredContent"]["job"]["status"], "running",
        "{pending}"
    );
    let cancelled = f.mcp("cancel_job", json!({"job_id": id}));
    assert_eq!(
        cancelled["structuredContent"]["job"]["status"], "cancelled",
        "{cancelled}"
    );
    assert_eq!(f.json(&["jobs", "cancel", id])["state"], "cancelled");
    assert_eq!(
        fs::read(dest.join("keep.webm")).unwrap(),
        b"old destination"
    );
    assert_eq!(
        fs::read_dir(&dest).unwrap().count(),
        1,
        "staging survived cancel"
    );
    let pid = fs::read_to_string(marker).unwrap();
    assert!(
        !Command::new("/bin/kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
}

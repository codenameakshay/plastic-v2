use plastic_media::code::chrome_path;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "plastic-agents-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn path(&self, relative: &str) -> PathBuf {
        self.0.join(relative)
    }
    fn cli(&self) -> Command {
        self.plastic(Path::new(env!("CARGO_BIN_EXE_plastic")))
    }
    fn plastic(&self, binary: &Path) -> Command {
        let mut cmd = Command::new(binary);
        cmd.current_dir(&self.0)
            .env("HOME", &self.0)
            .env("CLAUDE_CONFIG_DIR", self.path("claude profile"))
            .env("CODEX_HOME", self.path("codex profile"))
            .env("PLASTIC_LIBRARY", self.path("library"))
            .env("TMPDIR", &self.0);
        cmd
    }
    fn write(&self, relative: &str, body: &str) -> PathBuf {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn passed(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "status {}; stdout: {}; stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn json_cli(cmd: &mut Command) -> Value {
    serde_json::from_slice(&passed(cmd.arg("--json").output().unwrap())).unwrap()
}

fn mcp_image_matches(s: &Scratch, tool: &str, args: Value, file: &str) {
    let expected = passed(Command::new("/usr/bin/base64").arg("-i").arg(s.path(file)).output().unwrap());
    let expected: String = String::from_utf8(expected).unwrap().chars().filter(|c| !c.is_whitespace()).collect();
    let response = mcp_script(&mut s.cli(), &[request(1, tool, args)]);
    let result = &response[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["content"][1]["mimeType"], "image/png");
    assert_eq!(result["content"][1]["data"], expected);
}

#[test]
fn mcp_search_voices_filters_the_local_catalog() {
    let s = Scratch::new();
    executable(&s, "bin/say", "#!/bin/sh\nprintf '%s\\n' 'Ava (Premium) en_US # Hello' 'Ava en_GB # Hello' 'Amélie fr_CA # Bonjour'\n");
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let responses = mcp_script(s.cli().env("PATH", path), &[
        request(1, "search_voices", json!({"query":"AVA","language":"en","limit":1})),
        request(2, "search_voices", json!({"language":"fr"})),
        request(3, "search_voices", json!({})),
    ]);
    let voices = |i: usize| {
        let r = &responses[i]["result"];
        assert_eq!(r["isError"], false, "{r}");
        serde_json::from_str::<Value>(r["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(voices(0)["voices"], json!([
        {"name":"Ava (Premium)","language":"en_US","quality":"premium","sample":"Hello"}
    ]));
    assert_eq!(voices(1)["voices"][0]["name"], "Amélie");
    assert_eq!(responses[2]["result"]["isError"], true);
}

#[test]
fn export_quality_presets_change_video_and_mkv_has_the_requested_geometry() {
    let s = Scratch::new();
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "testsrc2=s=640x360:r=30:d=1,noise=alls=75:allf=t+u", "-f", "lavfi", "-i",
        "sine=frequency=440:sample_rate=48000:duration=1",
        "-c:v", "libx264", "-crf", "10", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k"])
        .arg(s.path("source.mp4")).output().unwrap());
    json_cli(s.cli().args(["new", "source.mp4", "--out", "edit.plastic"]));
    json_cli(s.cli().args(["export", "./edit.plastic", "small.mkv", "--res", "720p",
        "--fps", "24", "--quality", "very low"]));
    let responses = mcp_script(&mut s.cli(), &[request(1, "export_video", json!({
        "project":"./edit.plastic","out":"large","resolution":"720p","frameRate":24,
        "quality":"very high","format":"mkv","targetLufs":-14,
        "limiterCeilingDbtp":-1,"noWait":false
    }))]);
    assert_eq!(responses[0]["result"]["isError"], false, "{responses:?}");
    let report: Value = serde_json::from_str(responses[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!((report["audio"]["loudness"]["integrated_lufs"].as_f64().unwrap() + 14.0).abs() < 0.6, "{report}");
    assert!(report["audio"]["loudness"]["true_peak_dbtp"].as_f64().unwrap() <= -0.8, "{report}");
    let small = s.path("small.mkv");
    let large = s.path("large.mkv");
    assert!(fs::metadata(&large).unwrap().len() > fs::metadata(&small).unwrap().len());
    for file in [&small, &large] {
        let output = passed(Command::new("ffprobe").args(["-v", "error", "-select_streams",
            "v:0", "-show_entries", "stream=codec_name,width,height,avg_frame_rate:format=format_name",
            "-of", "json"]).arg(file).output().unwrap());
        let probe: Value = serde_json::from_slice(&output).unwrap();
        assert!(probe["format"]["format_name"].as_str().unwrap().contains("matroska"));
        assert_eq!(probe["streams"][0], json!({
            "codec_name":"h264","width":1280,"height":720,"avg_frame_rate":"24/1"
        }));
    }
}

#[test]
fn export_video_writes_edited_srt_and_clean_video() {
    let s = Scratch::new();
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=blue:s=320x180:r=30:d=1", "-f", "lavfi", "-i",
        "sine=frequency=440:sample_rate=48000:duration=1", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(s.path("source.mp4")).output().unwrap());
    json_cli(s.cli().args(["new", "source.mp4", "--out", "edit.plastic"]));
    let mut project = plastic_core::model::Project::load(&s.path("edit.plastic")).unwrap();
    project.tracks.push(plastic_core::model::Track {
        unsupported: Default::default(), id: "captions".into(), name: "Captions".into(),
        kind: plastic_core::model::TrackKind::Caption, visible: true, muted: false,
        items: vec![plastic_core::model::Item {
            id: "cue".into(), name: "Cue".into(), start: plastic_core::time::Time::from_millis(100),
            end: plastic_core::time::Time::from_millis(900),
            content: plastic_core::model::Content::Caption {
                text: "Edited subtitle".into(), style: plastic_core::model::CaptionStyle {
                    preset: "classic-v2".into(), position: None, transform: None,
                    opacity: 1.0, segments: vec![], highlight: String::new(), overrides: Default::default(),
                }, words: vec![],
            }, hidden: false, z_index: 0.0, unsupported: Default::default(),
        }], locked: false, solo: false,
    });
    project.save(&s.path("edit.plastic")).unwrap();
    let cli_report = json_cli(s.cli().args(["export", "./edit.plastic", "cli.mp4", "--size", "320x180",
        "--clean", "--srt", "--target-lufs", "-14", "--limiter-ceiling-dbtp", "-1.5"]));
    assert_eq!(fs::read_to_string(s.path("cli.srt")).unwrap(),
        "1\n00:00:00,100 --> 00:00:00,900\nEdited subtitle\n\n");
    assert_eq!(cli_report["audio"]["target_met"], true, "{cli_report}");
    assert_eq!(cli_report["audio"]["limiter_met"], true, "{cli_report}");
    let (burned_path, clean_path) = (s.path("burned.mp4"), s.path("clean.mp4"));

    let replies = mcp_script(&mut s.cli(), &[
        request(1, "export_video", json!({
            "project":"./edit.plastic", "out":burned_path,
            "size":"320x180",
            "from":0.2, "to":0.6, "noWait":false
        })),
        request(2, "export_video", json!({
            "project":"./edit.plastic", "out":clean_path,
            "size":"320x180",
            "from":0.2, "to":0.6, "srt":true, "clean":true, "noWait":false
        })),
    ]);
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    let clean: Value = serde_json::from_str(replies[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let sidecar = PathBuf::from(clean["srt"].as_str().unwrap());
    assert_eq!(sidecar, clean_path.with_extension("srt"), "{clean}");
    assert_eq!(fs::read_to_string(sidecar).unwrap(),
        "1\n00:00:00,000 --> 00:00:00,400\nEdited subtitle\n\n");

    assert!(fs::metadata(&burned_path).unwrap().len() > 0);
    assert!(fs::metadata(&clean_path).unwrap().len() > 0);
}

#[test]
fn media_add_copy_owns_its_bytes_and_rolls_back_a_rejected_import() {
    let s = Scratch::new();
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=blue:s=96x64:r=24:d=1", "-pix_fmt", "yuv420p"])
        .arg(s.path("source.mp4")).output().unwrap());
    let original = fs::read(s.path("source.mp4")).unwrap();
    json_cli(s.cli().args(["project", "create", "Copy test", "--out", "edit.plastic"]));
    let copied = json_cli(s.cli().args(["media", "add", "./edit.plastic", "source.mp4", "--copy"]));
    assert_eq!(copied["storage"], "bundle");
    assert_eq!(fs::read(s.path("edit.plastic/media/source.mp4")).unwrap(), original);
    let refused = s.cli().args(["media", "add", "./edit.plastic", "source.mp4",
        "--id", "source", "--copy"]).output().unwrap();
    assert!(!refused.status.success());
    assert_eq!(fs::read_dir(s.path("edit.plastic/media")).unwrap().count(), 1);
    fs::rename(s.path("source.mp4"), s.path("moved.mp4")).unwrap();
    assert_eq!(fs::read(s.path("moved.mp4")).unwrap(), original);
    let found = json_cli(s.cli().args(["media", "probe", "./edit.plastic", "source"]));
    assert_eq!(found["video"]["width"], 96);
    let p = plastic_core::model::Project::load(&s.path("edit.plastic")).unwrap();
    assert_eq!(p.media["source"].path, Path::new("media/source.mp4"));

    let mcp = mcp_script(&mut s.cli(), &[request(1, "add_media", json!({
        "project":"./edit.plastic","file":"moved.mp4"
    }))]);
    let result = &mcp[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    let report: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["added"][0]["storage"], "bundle");
    assert_eq!(fs::read(s.path("edit.plastic/media/moved.mp4")).unwrap(), original);
    let p = plastic_core::model::Project::load(&s.path("edit.plastic")).unwrap();
    assert_eq!(p.media["moved"].path, Path::new("media/moved.mp4"));
}

#[test]
fn editor_open_passes_the_focus_choice_and_refuses_legacy_background_launch() {
    let s = Scratch::new();
    let binary = s.path("bin/plastic");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_plastic"), &binary).unwrap();
    let editor = executable(&s, "bin/plastic-preview", "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$1/args\"\n");
    json_cli(s.cli().args(["project", "create", "Draft", "--out", "draft.plastic"]));
    let refused = s.plastic(&binary).args(["app", "open", "./draft.plastic"]).output().unwrap();
    assert!(!refused.status.success());
    assert!(!s.path("draft.plastic/args").exists());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--no-activate"));
    ready_preview(&s, "bin/plastic-preview", r#"printf '%s\n' "$@" > "$1/args""#);
    assert!(editor.is_file());
    let args = |project: &str| fs::read_to_string(s.path(project).join("args")).unwrap();
    let source_manifest = s.path("draft.plastic/project.json");
    let source_bytes = fs::read(&source_manifest).unwrap();
    let opened = json_cli(s.plastic(&binary).args(["project", "open", "./draft.plastic"]));
    let imported = s.path("library/draft.plastic").canonicalize().unwrap();
    assert_eq!(opened["project"], json!(imported));
    let record = args("library/draft.plastic");
    assert_eq!(record.lines().collect::<Vec<_>>(), [imported.to_str().unwrap(), "--no-activate"]);
    fs::write(imported.join(".plastic/stub-stop"), "").unwrap();
    assert_eq!(fs::read(&source_manifest).unwrap(), source_bytes);
    assert!(!s.path("draft.plastic/args").exists());
    json_cli(s.plastic(&binary).args(["project", "create", "New", "--out", "new.plastic", "--focus"]));
    let created = s.path("new.plastic").canonicalize().unwrap();
    assert_eq!(args("new.plastic"), format!("{}\n", created.display()));
    fs::write(created.join(".plastic/stub-stop"), "").unwrap();

    // Use a different project so this exercises launch, not native focus of an existing window.
    let mcp = mcp_script(s.plastic(&binary).env("PATH", s.path("bin")), &[request(1, "open_in_app",
        json!({"project":"./draft.plastic","focus":true,"at":2.0}))]);
    assert_eq!(mcp[0]["result"]["isError"], false, "{mcp:?}");
    let draft = s.path("draft.plastic").canonicalize().unwrap();
    assert_eq!(args("draft.plastic"), format!("{}\n--at\n2\n", draft.display()));
    fs::write(draft.join(".plastic/stub-stop"), "").unwrap();
}

#[test]
fn front_editor_commands_target_the_first_live_window_in_native_order() {
    use std::time::{Duration, Instant};
    let s = Scratch::new();
    let pid = std::process::id();
    let front = s.path("First Project.plastic");
    let back = s.path("Second Project.plastic");
    let fixture = json!([
        {"project":s.path("closed.plastic"),"pid":2},
        {"project":front,"pid":pid},
        {"project":back,"pid":pid}
    ]);
    s.write("windows.json", &fixture.to_string());
    executable(&s, "bin/swift", "#!/bin/sh\nset -eu\ntest \"$2\" = list\n/bin/cat \"$HOME/windows.json\"\n");
    s.write("First Project.plastic/.plastic/app.json", &json!({"pid":pid,"playhead":1}).to_string());
    s.write("Second Project.plastic/.plastic/app.json", &json!({"pid":pid,"playhead":7}).to_string());
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let cli = || {
        let mut cli = s.cli();
        cli.env("PATH", &path);
        cli
    };
    let context = json_cli(cli().args(["app", "context"]));
    assert_eq!(context["project"], json!(front));
    assert_eq!(context["windows"][1]["project"], json!(back));
    assert_eq!(json_cli(cli().args(["app", "context", back.to_str().unwrap()]))["playhead"], 7);
    let control = front.join(".plastic");
    let fake = std::thread::spawn(move || {
        for kind in ["seek", "play", "pause"] {
            let deadline = Instant::now() + Duration::from_secs(8);
            let command_file = control.join("command.json");
            while !command_file.is_file() {
                assert!(Instant::now() < deadline, "command {kind} did not reach the front window");
                std::thread::sleep(Duration::from_millis(10));
            }
            let command: Value = serde_json::from_slice(&fs::read(&command_file).unwrap()).unwrap();
            assert_eq!(command["cmd"], kind);
            if kind == "seek" { assert_eq!(command["at"], 3.5); }
            fs::remove_file(command_file).unwrap();
            fs::write(control.join("state.tmp"), json!({
                "pid":pid,"last_command":command["id"],"playhead":3.5,"playing":kind == "play"
            }).to_string()).unwrap();
            fs::rename(control.join("state.tmp"), control.join("app.json")).unwrap();
        }
    });
    assert_eq!(json_cli(cli().args(["app", "seek", "3.5"]))["playhead"], 3.5);
    assert_eq!(json_cli(cli().args(["app", "play"]))["playing"], true);
    let mcp = mcp_script(&mut cli(), &[request(1, "pause", json!({}))]);
    let result = &mcp[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    let report: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["playing"], false);
    fake.join().unwrap();
    assert!(!back.join(".plastic/command.json").exists());
}

#[test]
fn explicit_app_controls_never_replace_an_unacknowledged_command() {
    let s = Scratch::new();
    let project = s.path("draft.plastic");
    let state = json!({
        "pid": std::process::id(), "last_command": 50, "frame": 42, "playhead": 1.4,
        "selection": "title", "playing": false
    });
    let file = s.write("draft.plastic/.plastic/app.json", &state.to_string());
    let pending = json!({"cmd":"seek","at":8.0,"id":51}).to_string();
    let inbox = s.write("draft.plastic/.plastic/command.json", &pending);
    let path = project.to_str().unwrap();
    let context = json_cli(s.cli().args(["app", "context", path]));
    assert_eq!(context["frame"], 42);
    assert_eq!(context["selection"], "title");
    assert_eq!(context["last_command"], 50);
    for args in [
        vec!["app", "seek", "2.0", path],
        vec!["app", "play", path],
        vec!["app", "pause", path],
    ] {
        let output = s.cli().args(args).output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("unacknowledged command"));
        assert_eq!(fs::read_to_string(&inbox).unwrap(), pending);
    }
    let replies = mcp_script(&mut s.cli(), &[
        request(1, "app_context", json!({"project":project})),
        request(2, "seek", json!({"project":project,"seconds":3.0})),
        request(3, "play", json!({"project":project})),
        request(4, "pause", json!({"project":project})),
    ]);
    let report: Value = serde_json::from_str(replies[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["frame"], 42);
    assert_eq!(report["selection"], "title");
    for reply in &replies[1..] {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("unacknowledged command"), "{reply}");
    }
    assert_eq!(fs::read_to_string(inbox).unwrap(), pending);
    assert_eq!(fs::read_to_string(file).unwrap(), state.to_string());
}

const MANAGED_YTDLP: &str = "Library/Application Support/plastic/bin/yt-dlp";
const VIDEO_URL: &str = "https://example.invalid/watch";

fn executable(s: &Scratch, path: &str, script: &str) -> PathBuf {
    let path = s.write(path, script);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn ready_preview(s: &Scratch, path: &str, record: &str) {
    // Since #102, a launch succeeds only after the spawned PID publishes its window.
    let script = format!(
        r#"#!/bin/bash
set -euo pipefail
# supports --no-activate
{record}
printf '{{"pid":%s}}\n' "$$" > "$1/.plastic/stub-state"
/bin/mv "$1/.plastic/stub-state" "$1/.plastic/app.json"
i=0
while [ -d "$1" ] && [ "$i" -lt 100 ] && [ ! -f "$1/.plastic/stub-stop" ]; do
    /bin/sleep 0.05
    i=$((i+1))
done
"#,
    );
    executable(s, path, &script);
}

fn update_checkout(s: &Scratch) -> PathBuf {
    let repo = s.path("checkout");
    s.write("checkout/.gitignore", "/out/\n/tools/code-render/node_modules/\n");
    s.write("checkout/tools/code-render/package-lock.json", "{\"version\":1}\n");
    update_git(&repo, &["init", "--initial-branch=main"]);
    update_git(&repo, &["add", "."]);
    update_git(&repo, &["commit", "-m", "fixture"]);
    repo
}

fn update_git(repo: &Path, args: &[&str]) {
    passed(Command::new("git").current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid"])
        .args(args).output().unwrap());
}

#[test]
fn update_refuses_dirty_checkouts_wrong_branches_and_invalid_home() {
    let s = Scratch::new();
    let repo = update_checkout(&s);
    let lockfile = "tools/code-render/package-lock.json";
    let install_root = s.path("Library/Application Support/plastic");
    let reject = |cmd: &mut Command, args: &[&str], expected: &str| {
        let out = cmd.env("PLASTIC_HOME", &repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1")
            .arg("update").args(args).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && err.contains(expected), "{err}");
    };
    reject(s.cli().env_remove("HOME"), &[], "HOME is not set");
    reject(s.cli().env("HOME", "relative"), &[], "HOME must be an absolute path");
    assert!(!install_root.exists());
    s.write("checkout/tools/code-render/package-lock.json", "dirty");
    reject(&mut s.cli(), &[], "uncommitted changes");
    update_git(&repo, &["restore", lockfile]);
    update_git(&repo, &["config", "status.showUntrackedFiles", "no"]);
    let untracked = s.write("checkout/untracked", "not ignored");
    reject(&mut s.cli(), &["--no-pull"], "uncommitted changes");
    fs::remove_file(untracked).unwrap();
    update_git(&repo, &["switch", "-c", "other"]);
    reject(&mut s.cli(), &[], "is not on main; switch to main");
    update_git(&repo, &["switch", "--detach"]);
    reject(&mut s.cli(), &["--no-pull"], "is not on a branch");
    // #106 serializes foreground updates before it validates the checkout.
    assert_eq!(
        fs::read_dir(&install_root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>(),
        [std::ffi::OsStr::new("update.lock")],
    );
    assert!(install_root.join("update.lock").is_file());
}

#[test]
fn update_replaces_running_copy_and_registers_from_the_new_binary() {
    let s = Scratch::new();
    let repo = update_checkout(&s);
    let bin = s.path("Library/Application Support/plastic/bin");
    let cli = bin.join("plastic");
    let preview = bin.join("plastic-preview");
    let old = executable(&s, "old/plastic", "#!/bin/sh\nexit 1\n");
    let real_cli = Path::new(env!("CARGO_BIN_EXE_plastic"));
    let old_editor = "old editor\n";
    fs::create_dir_all(&bin).unwrap();
    fs::copy(real_cli, &cli).unwrap();
    fs::write(&preview, old_editor).unwrap();
    json_cli(s.cli().args(["skills", "install", "--agent", "all"]));
    json_cli(s.cli().args(["mcp", "install", "--agent", "all"]));
    let link = s.path(".local/bin/plastic");
    assert_eq!(fs::read_link(&link).unwrap(), real_cli.canonicalize().unwrap());
    use std::os::unix::fs::MetadataExt;
    let old_inode = fs::metadata(&cli).unwrap().ino();
    let editor = executable(&s, "editor", "#!/bin/sh\nprintf 'new editor\\n'\n");
    executable(&s, "bin/npm", r#"#!/bin/sh
set -eu
test "$*" = "ci --no-audit --no-fund"
/bin/mkdir -p node_modules
/usr/bin/touch node_modules/.package-lock.json
printf 'installed packages\n'
"#);
    executable(&s, "bin/cargo", r#"#!/bin/sh
set -eu
test "$*" = "build --release -p plastic-cli -p plastic-preview --message-format=json-render-diagnostics"
dest=$CARGO_TARGET_DIR/native/release
/bin/mkdir -p "$dest"
/bin/cp "$TEST_CLI" "$dest/plastic"
report() {
    printf '{"reason":"compiler-artifact","target":{"name":"%s"},"executable":"%s/%s"}\n' "$1" "$dest" "$1"
}
report plastic
if [ "${TEST_FAIL_BUILD:-}" = 1 ]; then
    /bin/cp "$TEST_FAILED_CLI" "$dest/plastic"
    exit 71
fi
/bin/cp "$TEST_PREVIEW" "$dest/plastic-preview"
report plastic-preview
"#);
    let run = |target: &Path, args: &[&str]| {
        let mut cmd = s.plastic(&cli);
        cmd.env("PLASTIC_HOME", &repo).env("CARGO_TARGET_DIR", target)
            .env("PATH", std::env::join_paths([s.path("bin"), PathBuf::from("/usr/bin"), PathBuf::from("/bin")]).unwrap())
            .env("TEST_CLI", real_cli).env("TEST_PREVIEW", &editor).env("TEST_FAILED_CLI", &old)
            .env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1")
            .arg("update").args(args);
        cmd
    };
    let relative = Path::new("out");
    let failed = run(relative, &["--no-pull"]).env("TEST_FAIL_BUILD", "1").output().unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("cargo build failed"));
    assert_eq!(fs::read_to_string(&preview).unwrap(), old_editor);
    assert_eq!(fs::metadata(&cli).unwrap().ino(), old_inode);
    assert_eq!(fs::read_link(&link).unwrap(), real_cli.canonicalize().unwrap());

    let lockfile = s.write("checkout/tools/code-render/package-lock.json", "{\"version\":2}\n");
    let stamp = s.path("checkout/tools/code-render/node_modules/.package-lock.json");
    passed(Command::new("/usr/bin/touch").args(["-t", "200001010000"]).arg(&lockfile).output().unwrap());
    assert!(fs::metadata(&lockfile).unwrap().modified().unwrap() < fs::metadata(&stamp).unwrap().modified().unwrap());
    update_git(&repo, &["commit", "-am", "new renderer lock"]);
    update_git(&repo, &["tag", "main"]);
    let result = json_cli(&mut run(relative, &["--no-pull"]));
    assert_eq!(result["npm_ci"], true);
    assert_eq!(result["installed"], json!([cli, preview]));
    assert_ne!(fs::metadata(&cli).unwrap().ino(), old_inode);
    assert_eq!(fs::read_link(&link).unwrap(), cli.canonicalize().unwrap());
    assert!(fs::read_to_string(s.path("codex profile/config.toml")).unwrap()
        .contains(cli.canonicalize().unwrap().to_str().unwrap()));
    assert_eq!(passed(Command::new(&preview).output().unwrap()), b"new editor\n");
    #[cfg(target_os = "macos")]
    passed(Command::new("/usr/bin/codesign").args(["--verify", "--strict"]).arg(&cli).output().unwrap());

    let upstream = s.path("upstream");
    update_git(&s.0, &["clone", "-q", "checkout", "upstream"]);
    s.write("upstream/README.md", "upstream change");
    update_git(&upstream, &["add", "README.md"]);
    update_git(&upstream, &["commit", "-m", "upstream change"]);
    update_git(&repo, &["remote", "add", "origin", upstream.to_str().unwrap()]);
    let result = json_cli(&mut run(&repo.join("out"), &[]));
    assert_eq!(result["npm_ci"], false);
    assert_eq!(fs::read_to_string(repo.join("README.md")).unwrap(), "upstream change");
    // Give the installed binary its own sidecar so TMPDIR can be nested in a checkout.
    let renderer = bin.parent().unwrap().join("tools/code-render");
    fs::create_dir_all(&renderer).unwrap();
    fs::write(renderer.join("render.mjs"), "export {};\n").unwrap();
    fs::write(renderer.join("package.json"), r#"{"dependencies":{}}"#).unwrap();
    let diagnosis = Command::new(link).current_dir(&s.0).env("HOME", &s.0)
        .env_remove("PLASTIC_HOME").args(["doctor", "--json"]).output().unwrap();
    let diagnosis: Value = serde_json::from_slice(&diagnosis.stdout).unwrap();
    assert_eq!(diagnosis["code_renderer"]["path"], json!(renderer.canonicalize().unwrap()));
    assert_eq!(diagnosis["code_renderer"]["present"], true);
}

fn path_ytdlp(s: &Scratch, body: &str) -> PathBuf {
    executable(s, "bin/yt-dlp", &format!(
        "#!/bin/sh\nfor arg do\n  case \"$arg\" in\n    --version) echo 2026.02.03; exit ;;\n    *'%(title)'*) dir=${{arg%/*}} ;;\n  esac\ndone\n{body}\n"
    ))
}

fn ytdlp_release(s: &Scratch) {
    use sha2::{Digest, Sha256};

    let asset = r#"#!/bin/sh
set -eu
for arg do
    case "$arg" in
        --version) printf '2026.01.02\n'; exit ;;
        *'%(title)'*) dir=${arg%/*} ;;
    esac
done
test "$arg" = https://example.invalid/watch
/bin/cp "$HOME/fixture.wav" "$dir/managed.wav"
printf '%s\n' "$dir/managed.wav"
"#;
    s.write("release/yt-dlp_macos", asset);
    let sum = Sha256::digest(asset.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
    s.write("release/SHA2-256SUMS", &format!("{sum}  yt-dlp_macos\n"));
    s.write("release/latest", "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.01.02");
    s.write("release/next-asset", asset);
    executable(s, "bin/curl", r#"#!/bin/sh
set -eu
for url do :; done
case "$url" in
    */releases/latest) file=latest ;;
    */releases/download/2026.01.02/*) file=${url##*/} ;;
    */releases/latest/download/SHA2-256SUMS) file=SHA2-256SUMS ;;
    */releases/latest/download/yt-dlp_macos) file=next-asset ;;
    *) exit 42 ;;
esac
if [ "${PLASTIC_TEST_COLLISION:-}" ] && [ "${url##*/}" = yt-dlp_macos ]; then
    dir="$HOME/Library/Application Support/plastic/bin"
    /bin/mkdir -p "$dir"
    printf 'old staging file\n' > "$dir/.yt-dlp.$PPID.part"
fi
exec /usr/bin/curl -q -fsS --proto '=file' "file://$PLASTIC_TEST_RELEASE/$file"
"#);
}

fn ytdlp_cli(s: &Scratch) -> Command {
    let mut cmd = s.cli();
    cmd.env("PATH", s.path("bin"))
        .env("PLASTIC_TEST_RELEASE", s.path("release"));
    cmd
}

#[test]
fn ytdlp_update_pins_one_release_and_rejects_a_partial_asset() {
    let s = Scratch::new();
    ytdlp_release(&s);
    s.write("release/next-asset", "another release");
    let updated = json_cli(ytdlp_cli(&s).args(["download", "--update"]));
    assert_eq!(updated, json!({"yt_dlp": s.path(MANAGED_YTDLP), "version": "2026.01.02"}));
    let working = fs::read(s.path(MANAGED_YTDLP)).unwrap();
    fs::write(s.path("release/yt-dlp_macos"), &working[..20]).unwrap();

    let failed = ytdlp_cli(&s).args(["download", "--update", "https://example.invalid/watch"]).output().unwrap();
    assert!(!failed.status.success());
    let error = String::from_utf8_lossy(&failed.stderr);
    assert!(error.contains("checksum mismatch") && error.contains("plastic download --update"), "{error}");
    assert_eq!(fs::read(s.path(MANAGED_YTDLP)).unwrap(), working);
    assert!(!s.path("managed.wav").exists());
    assert_eq!(passed(Command::new(s.path(MANAGED_YTDLP)).arg("--version").output().unwrap()), b"2026.01.02\n");

    s.write("release/latest", "https://example.invalid/releases/tag/2026.01.02");
    let failed = ytdlp_cli(&s).args(["download", "--update"]).output().unwrap();
    let error = String::from_utf8_lossy(&failed.stderr);
    assert!(!failed.status.success() && error.contains("did not return a yt-dlp release tag") && error.contains("plastic download --update"), "{error}");
    assert_eq!(fs::read(s.path(MANAGED_YTDLP)).unwrap(), working);
}

#[test]
fn ytdlp_requires_an_absolute_home_only_when_installing() {
    let s = Scratch::new();
    ytdlp_release(&s);
    let managed = executable(&s, MANAGED_YTDLP, "#!/bin/sh\necho relative-home >&2\nexit 1\n");
    let path = path_ytdlp(&s, "printf 'from PATH' > \"$dir/path.wav\"; printf '%s\\n' \"$dir/path.wav\"");
    for home in [None, Some(""), Some("relative")] {
        let cli = || {
            let mut cmd = ytdlp_cli(&s);
            if let Some(home) = home {
                cmd.env("HOME", home);
            } else {
                cmd.env_remove("HOME");
            }
            cmd
        };
        let out = format!("out-{}", home.unwrap_or("unset"));
        let result = json_cli(cli().args(["download", VIDEO_URL, "--out", &out]));
        assert_eq!(result["files"], json!([format!("{out}/path.wav")]));
        let failed = cli().args(["download", "--update"]).output().unwrap();
        assert!(!failed.status.success());
        let error = String::from_utf8_lossy(&failed.stderr);
        assert!(error.contains("HOME") && error.contains("absolute"), "{error}");
    }
    assert!(fs::read_to_string(managed).unwrap().contains("relative-home"));
    fs::remove_file(path).unwrap();
    let output = ytdlp_cli(&s).env_remove("HOME").args(["doctor", "--json"]).output().unwrap();
    let doctor: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doctor["yt_dlp"], json!({"path": null, "managed": false,
        "fix": "Set HOME to an absolute home directory to install yt-dlp, or add yt-dlp to PATH."}));
}

#[test]
fn ytdlp_update_downloads_the_requested_link_with_the_new_binary() {
    let s = Scratch::new();
    ytdlp_release(&s);
    let stale = executable(&s, MANAGED_YTDLP, "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 2025.01.01; exit; fi\nexit 42\n");
    let wav = b"RIFF\x34\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x80\x3e\x00\x00\x02\x00\x10\x00data\x10\x00\x00\x00";
    let bytes = [wav.as_slice(), &[0; 16]].concat();
    fs::write(s.path("fixture.wav"), &bytes).unwrap();

    let result = json_cli(ytdlp_cli(&s).args(["download", "--update", VIDEO_URL]));
    assert_eq!(result["files"], json!([s.0.canonicalize().unwrap().join("managed.wav")]));
    assert_eq!(fs::read(s.path("managed.wav")).unwrap(), bytes);
    assert_eq!(fs::read(stale).unwrap(), fs::read(s.path("release/yt-dlp_macos")).unwrap());
}

#[test]
fn ytdlp_repairs_without_path_and_is_shared_by_media_callers() {
    let s = Scratch::new();
    ytdlp_release(&s);
    let managed = executable(&s, MANAGED_YTDLP, "#!/bin/sh\nexit 3\n");
    let path = path_ytdlp(&s, "printf 'from PATH' > \"$dir/path.wav\"; printf '%s\\n' \"$dir/path.wav\"");
    let result = json_cli(ytdlp_cli(&s).args(["download", VIDEO_URL]));
    assert_eq!(result["files"], json!([s.0.canonicalize().unwrap().join("path.wav")]));
    assert_eq!(fs::read_to_string(&managed).unwrap(), "#!/bin/sh\nexit 3\n");
    fs::remove_file(&path).unwrap();
    // A short mono PCM WAV, without an ffmpeg fixture process.
    let mut wav = b"RIFF\x34\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x80\x3e\x00\x00\x02\x00\x10\x00data\x10\x00\x00\x00".to_vec();
    wav.extend([0; 16]);
    fs::write(s.path("fixture.wav"), &wav).unwrap();

    let result = json_cli(ytdlp_cli(&s).args(["download", VIDEO_URL]));
    assert_eq!(result["files"], json!([s.0.canonicalize().unwrap().join("managed.wav")]));
    assert_eq!(fs::read(s.path("managed.wav")).unwrap(), wav);
    assert_eq!(fs::read(managed).unwrap(), fs::read(s.path("release/yt-dlp_macos")).unwrap());
    executable(&s, "bin/yt-dlp", "#!/bin/sh\nexit 19\n");
    executable(&s, "bin/curl", "#!/bin/sh\nexit 42\n");
    let system_path = std::env::var_os("PATH").unwrap();
    let ffprobe = std::env::split_paths(&system_path).map(|dir| dir.join("ffprobe")).find(|path| path.is_file()).unwrap();
    std::os::unix::fs::symlink(ffprobe, s.path("bin/ffprobe")).unwrap();

    let project = "./edit.plastic";
    json_cli(s.cli().args(["project", "create", "edit", "--out", project]));
    let added = json_cli(ytdlp_cli(&s).args(["media", "add", project, VIDEO_URL]));
    assert_eq!(added["media"], "managed");
    let replies = mcp_script(&mut ytdlp_cli(&s), &[
        request(1, "download_media", json!({"project": project, "url": VIDEO_URL})),
        request(2, "add_media", json!({"project": project, "file": VIDEO_URL, "id": "mcp-import"})),
    ]);
    let result = |i: usize| {
        let reply = &replies[i]["result"];
        assert_eq!(reply["isError"], false, "{reply}");
        serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(result(0)["media"], "managed-2");
    assert_eq!(result(1)["added"][0]["media"], "mcp-import");
    assert_eq!(fs::read(s.path("edit.plastic/media/managed.wav")).unwrap(), wav);
}

#[test]
fn ytdlp_update_rejects_download_only_options() {
    let s = Scratch::new();
    ytdlp_release(&s);
    let failed = ytdlp_cli(&s).args(["download", "--update", "--audio-only"]).output().unwrap();
    let error = String::from_utf8_lossy(&failed.stderr);
    assert!(!failed.status.success());
    assert!(error.contains("cannot be used with") && error.contains("--audio-only"), "{error}");
}

#[test]
fn ytdlp_download_reports_how_to_recover_from_downloader_errors() {
    let s = Scratch::new();
    for (body, expected) in [
        ("echo bad-link >&2; exit 7", "bad-link"),
        ("exit 0", "did not report a file"),
        ("echo missing.wav", "did not create missing.wav"),
    ] {
        path_ytdlp(&s, body);
        let failed = ytdlp_cli(&s).args(["download", VIDEO_URL]).output().unwrap();
        let error = String::from_utf8_lossy(&failed.stderr);
        assert!(!failed.status.success() && error.contains(expected) && error.contains("plastic download --update"), "{error}");
    }
}

#[test]
fn ytdlp_concurrent_updates_leave_old_staging_files_untouched() {
    let s = Scratch::new();
    ytdlp_release(&s);
    // Both installs use the same destination. Each starts with its legacy PID-based path occupied.
    let spawn = || ytdlp_cli(&s)
        .env("PLASTIC_TEST_COLLISION", "1")
        .args(["download", "--update", "--json"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    let children = [spawn(), spawn()];
    let pids = children.each_ref().map(std::process::Child::id);
    let outputs = children.map(|child| child.wait_with_output().unwrap());
    for output in outputs {
        let reported: Value = serde_json::from_slice(&passed(output)).unwrap();
        assert_eq!(reported["version"], "2026.01.02");
    }
    let dest = s.path(MANAGED_YTDLP);
    assert_eq!(fs::read(&dest).unwrap(), fs::read(s.path("release/yt-dlp_macos")).unwrap());
    let bin = dest.parent().unwrap();
    for pid in pids {
        assert_eq!(fs::read_to_string(bin.join(format!(".yt-dlp.{pid}.part"))).unwrap(), "old staging file\n");
    }
    assert_eq!(fs::read_dir(bin).unwrap().count(), 3, "staging directories were cleaned up");
}

fn request(id: u32, tool: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}})
}

fn mcp_script(cmd: &mut Command, messages: &[Value]) -> Vec<Value> {
    let mut child = cmd
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for message in messages {
        writeln!(input, "{message}").unwrap();
    }
    drop(input);
    String::from_utf8(passed(child.wait_with_output().unwrap()))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn fake_claude(s: &Scratch) -> PathBuf {
    let file = s.write("bin/claude", r#"#!/bin/sh
set -eu
test "$1" = mcp
cfg="$CLAUDE_CONFIG_DIR/registered-command"
case "$2" in
  get)
    test "$3" = plastic
    test -f "$cfg" || exit 1
    printf 'plastic:\n  Scope: User config (available in all projects)\n  Command: %s\n  Args: mcp\n' "$(/bin/cat "$cfg")"
    ;;
  add)
    test "$3 $4 $5 $6 $8" = '--scope user plastic -- mcp'
    test ! -e "$cfg"
    /bin/mkdir -p "$CLAUDE_CONFIG_DIR"
    printf '%s\n' "$7" > "$cfg"
    ;;
  remove)
    test "$3 $4 $5" = '--scope user plastic'
    /bin/rm "$cfg"
    ;;
  *) exit 8 ;;
esac
"#);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    file
}

#[test]
fn rejected_batch_preserves_every_config() {
    let s = Scratch::new();
    let claude = s.write("claude profile/.claude.json", r#"{"other":true}"#);
    let codex = s.write("codex profile/config.toml", "# keep me\r\nmodel = 'demo'");
    let cursor = s.write(".cursor/mcp.json", "{broken");
    let fake = fake_claude(&s);
    let try_install = |args: &[&str]| {
        s.cli()
            .env("PATH", fake.parent().unwrap())
            .args(args)
            .output()
            .unwrap()
    };
    assert!(!try_install(&["mcp", "install"]).status.success());
    assert_eq!(fs::read_to_string(claude).unwrap(), r#"{"other":true}"#);
    assert_eq!(
        fs::read_to_string(codex).unwrap(),
        "# keep me\r\nmodel = 'demo'"
    );
    assert_eq!(fs::read_to_string(cursor).unwrap(), "{broken");
    assert!(!s.path("claude profile/registered-command").exists());
}

#[test]
fn uninstall_does_not_remove_an_unowned_codex_table() {
    let s = Scratch::new();
    let original = "[mcp_servers.plastic]\r\ncommand = 'other' # keep\r\nextra = { custom = true }";
    let config = s.write("codex profile/config.toml", original);
    let output = s
        .cli()
        .args(["mcp", "install", "--agent", "codex"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    json_cli(
        s.cli()
            .args(["mcp", "install", "--agent", "codex", "--uninstall"]),
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    let bin = fs::canonicalize(env!("CARGO_BIN_EXE_plastic")).unwrap();
    let matching = format!(
        "[mcp_servers.plastic]\ncommand = {} # keep\nargs = [\"mcp\"]\nstartup_timeout_sec = 20",
        json!(bin)
    );
    fs::write(&config, &matching).unwrap();
    assert_eq!(
        json_cli(s.cli().args(["mcp", "install", "--agent", "codex"]))["targets"][0]["status"],
        "unchanged"
    );
    json_cli(
        s.cli()
            .args(["mcp", "install", "--agent", "codex", "--uninstall"]),
    );
    assert_eq!(fs::read_to_string(config).unwrap(), matching);
}

#[test]
fn skills_install_the_rendered_caption_gallery_beside_its_guides() {
    let s = Scratch::new();
    let gallery = "techniques/previews/caption-presets.jpg";
    let root = s.path(".agents/skills/plastic");
    let report = json_cli(s.cli().args(["skills", "install", "--agent", "agents"]));
    assert!(report["targets"][0]["files"].as_array().unwrap().contains(&json!(root.join(gallery))));
    let shipped = fs::read(root.join(gallery)).unwrap();
    assert_eq!(shipped, include_bytes!("../../../skills/plastic/techniques/previews/caption-presets.jpg"));
    assert!(shipped.starts_with(&[0xff, 0xd8]) && shipped.ends_with(&[0xff, 0xd9]));
    for topic in ["synced-captions", "behind-subject-compositing"] {
        let guide = fs::read_to_string(root.join(format!("techniques/{topic}.md"))).unwrap();
        assert!(guide.contains("(previews/caption-presets.jpg)"));
    }
    json_cli(s.cli().args(["skills", "install", "--agent", "agents", "--uninstall"]));
    assert!(!root.join(gallery).exists());
}

#[test]
fn installers_target_temp_home_preserve_other_settings_and_repeat() {
    let s = Scratch::new();
    let fake = fake_claude(&s);
    let path =
        std::env::join_paths([fake.parent().unwrap().to_owned(), s.path(".local/bin")]).unwrap();
    let install = |kind: &str, extra: &[&str]| {
        json_cli(
            s.cli()
                .env("PATH", &path)
                .args([kind, "install"])
                .args(extra),
        )
    };
    let original_codex = "# global\nmodel = \"sample\"\n\n[mcp_servers.other] # keep header\ncommand = \"keep#value\"\n# keep this comment\n\n[profiles.test]\nmodel = \"profile\"\n";
    let codex = s.write("codex profile/config.toml", original_codex);
    let original_cursor = json!({ "feature": {"enabled": true}, "mcpServers": {"other": {"command": "keep", "args": ["--safe"]}} });
    let cursor = s.write(".cursor/mcp.json", &original_cursor.to_string());
    let registration = s.path("claude profile/.claude.json");
    let skill_roots = [
        "claude profile/skills/plastic",
        "codex profile/skills/plastic",
        ".cursor/skills/plastic",
        ".agents/skills/plastic",
    ];
    let link = s.path(".local/bin/plastic");
    assert_eq!(install("skills", &["--dry-run"])["on_path"], true);
    assert!(!link.exists());
    install("mcp", &["--dry-run"]);
    assert_eq!(fs::read_to_string(&codex).unwrap(), original_codex);
    assert_eq!(
        fs::read_to_string(&cursor).unwrap(),
        original_cursor.to_string()
    );
    assert!(!registration.exists());

    let bin = Path::new(env!("CARGO_BIN_EXE_plastic"))
        .canonicalize()
        .unwrap();
    for _ in 0..2 {
        install("skills", &[]);
        install("mcp", &[]);
        for root in skill_roots {
            let skill = fs::read_to_string(s.path(root).join("SKILL.md")).unwrap();
            assert!(skill.starts_with("---\nname: plastic\n"));
            assert!(s.path(root).join("techniques/synced-captions.md").is_file());
            assert!(s.path(root).join("commands/code.md").is_file());
        }
        assert_eq!(fs::read_link(&link).unwrap(), bin);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&registration).unwrap()).unwrap(),
            json!({"mcpServers": {"plastic": {"type": "stdio", "command": bin, "args": ["mcp"], "env": {}}}})
        );
        assert_eq!(
            fs::read_to_string(&codex).unwrap(),
            format!(
                "{original_codex}\n[mcp_servers.plastic]\ncommand = {}\nargs = [\"mcp\"]\n",
                json!(bin)
            )
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&cursor).unwrap()).unwrap(),
            json!({
                "feature": {"enabled": true},
                "mcpServers": { "other": {"command": "keep", "args": ["--safe"]}, "plastic": {"command": bin, "args": ["mcp"]} }
            })
        );
    }
    let user_file = s.write(".agents/skills/plastic/my-notes.md", "unrelated notes");
    install("skills", &["--agent", "codex", "--uninstall"]);
    assert!(!s.path(skill_roots[1]).join("SKILL.md").exists());
    assert_eq!(fs::read_link(&link).unwrap(), bin);
    for _ in 0..2 {
        install("skills", &["--uninstall"]);
        install("mcp", &["--uninstall"]);
        assert!(!link.exists() && !registration.exists());
        assert!(
            skill_roots
                .iter()
                .all(|root| !s.path(root).join("SKILL.md").exists())
        );
        assert_eq!(fs::read_to_string(&user_file).unwrap(), "unrelated notes");
        assert_eq!(
            fs::read_to_string(&codex).unwrap().trim_end(),
            original_codex.trim_end()
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&cursor).unwrap()).unwrap(),
            original_cursor
        );
    }
    assert!(!s.path("claude profile/registered-command").exists());
}

#[test]
fn claude_installs_without_the_cli_and_skills_report_missing_path() {
    let s = Scratch::new();
    let report = json_cli(
        s.cli()
            .env("PATH", "/usr/bin:/bin")
            .args(["mcp", "install", "--agent", "claude"]),
    );
    assert_eq!(report["targets"][0]["status"], "registered");
    let config: Value =
        serde_json::from_slice(&fs::read(s.path("claude profile/.claude.json")).unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["plastic"]["args"], json!(["mcp"]));
    let report = json_cli(
        s.cli()
            .env("PATH", "/usr/bin:/bin")
            .args(["skills", "install", "--agent", "agents"]),
    );
    assert_eq!(report["on_path"], false);
    assert!(s.path(".agents/skills/plastic/SKILL.md").is_file());
    assert!(!s.path(".cursor").exists());
    let report = json_cli(
        s.cli()
            .env("CODEX_HOME", "relative-profile")
            .args(["mcp", "install", "--agent", "codex"]),
    );
    assert_eq!(report["targets"][0]["status"], "registered");
    assert!(
        fs::read_to_string(s.path("relative-profile/config.toml"))
            .unwrap()
            .contains("[mcp_servers.plastic]")
    );
}

#[test]
fn codex_preserves_crlf_and_missing_newline_next_to_inline_tables() {
    let s = Scratch::new();
    let original = "# comment\r\n[mcp_servers]\r\nother = { command = 'other' } # inline\r\n[profiles.work]\r\nmodel = 'demo'";
    let path = s.write("config/profile.toml", original);
    fs::create_dir_all(s.path("codex profile")).unwrap();
    let link = s.path("codex profile/config.toml");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    json_cli(s.cli().args(["mcp", "install", "--agent", "codex"]));
    let installed = fs::read_to_string(&path).unwrap();
    assert!(installed.starts_with(&format!("{original}\r\n\r\n[mcp_servers.plastic]\r\n")));
    assert!(!installed.replace("\r\n", "").contains('\n'));
    json_cli(
        s.cli()
            .args(["mcp", "install", "--agent", "codex", "--uninstall"]),
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert_eq!(fs::read_link(&link).unwrap(), path);
    json_cli(s.cli().args(["mcp", "install", "--agent", "codex"]));
    fs::write(&path, original).unwrap(); // An editor removed the registered table.
    assert_eq!(
        json_cli(s.cli().args(["mcp", "install", "--agent", "codex"]))["targets"][0]["status"],
        "registered"
    );
    json_cli(
        s.cli()
            .args(["mcp", "install", "--agent", "codex", "--uninstall"]),
    );
    let inline = "mcp_servers = { other = { command = 'other' } }";
    fs::write(&path, inline).unwrap();
    let output = s
        .cli()
        .args(["mcp", "install", "--agent", "codex"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), inline);
}

#[test]
fn concurrent_installs_merge_json_and_keep_customizations() {
    let s = Scratch::new();
    let projects = "x".repeat(512 * 1024);
    let initial = json!({"projects": {"/work": {"history": projects}}, "mcpServers": {"other": {"command": "leave-me"}}});
    let raw = initial
        .to_string()
        .replacen('{', "{\"counter\":18446744073709551617,", 1);
    let claude = s.write(".claude.json", &raw);
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o640)).unwrap();
    let fake = fake_claude(&s);
    let args = ["mcp", "install", "--agent", "claude"];
    let launch = || {
        s.cli()
            .env_remove("CLAUDE_CONFIG_DIR")
            .env("PATH", fake.parent().unwrap())
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let first = launch();
    let second = launch();
    passed(first.wait_with_output().unwrap());
    passed(second.wait_with_output().unwrap());
    let raw = fs::read_to_string(&claude).unwrap();
    assert!(
        raw.contains("\"counter\": 18446744073709551617"),
        "large integer lost precision"
    );
    let mut installed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(installed["projects"], initial["projects"]);
    assert_eq!(
        installed["mcpServers"]["other"],
        initial["mcpServers"]["other"]
    );
    assert_eq!(installed["mcpServers"]["plastic"]["args"], json!(["mcp"]));
    assert_eq!(
        fs::metadata(&claude).unwrap().permissions().mode() & 0o777,
        0o640
    );
    installed["mcpServers"]["plastic"]["env"]["LOCAL_CUSTOM"] = json!("keep");
    fs::write(&claude, installed.to_string()).unwrap();
    json_cli(
        s.cli()
            .env_remove("CLAUDE_CONFIG_DIR")
            .env("PATH", fake.parent().unwrap())
            .args(["mcp", "install", "--agent", "claude", "--uninstall"]),
    );
    assert_eq!(fs::read_to_string(&claude).unwrap(), installed.to_string());
}

#[test]
fn skills_keep_user_files_and_refuse_to_replace_a_foreign_executable() {
    let s = Scratch::new();
    let bin = s.write(".local/bin/plastic", "not Plastic");
    let skill = s.path(".agents/skills/plastic/SKILL.md");
    let cmd = || {
        let mut cli = s.cli();
        cli.args(["skills", "install", "--agent", "agents"]);
        cli
    };
    assert!(!cmd().output().unwrap().status.success());
    assert_eq!(fs::read_to_string(&bin).unwrap(), "not Plastic");
    assert!(!skill.exists());
    fs::remove_file(&bin).unwrap();
    json_cli(&mut cmd());
    assert!(bin.is_symlink());
    fs::write(&skill, "my customized skill").unwrap();
    json_cli(cmd().arg("--uninstall"));
    assert_eq!(fs::read_to_string(skill).unwrap(), "my customized skill");
    assert!(!bin.is_symlink());
}

#[test]
#[cfg(target_os = "macos")]
fn bundled_cli_finds_homebrew_ffmpeg_on_the_gui_path() {
    let Some(ffmpeg) = ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"].into_iter()
        .find(|path| Path::new(path).is_file()) else {
        eprintln!("Homebrew ffmpeg unavailable; skipping bundle PATH check");
        return;
    };
    let s = Scratch::new();
    let binary = s.path("Plastic.app/Contents/MacOS/plastic");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_plastic"), &binary).unwrap();
    let output = s.plastic(&binary)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("PLASTIC_HOME")
        .args(["doctor", "--json"])
        .output().unwrap();
    let diagnosis: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(diagnosis["tools"]["ffmpeg"], json!(ffmpeg), "{diagnosis}");
}

#[test]
fn doctor_uses_the_relocated_binarys_sidecars_even_through_a_link() {
    let s = Scratch::new();
    let checkout = s.path("relocated worktree");
    let dist = checkout.join("target/release");
    fs::create_dir_all(&dist).unwrap();
    let binary = dist.join("plastic");
    fs::copy(env!("CARGO_BIN_EXE_plastic"), &binary).unwrap();
    let link = s.path(".local/bin/plastic");
    let install_from = |exe: &Path| {
        for kind in ["skills", "mcp"] {
            json_cli(
                s.plastic(exe)
                    .env_remove("PLASTIC_HOME")
                    .args([kind, "install", "--agent", "codex"]),
            );
        }
    };
    install_from(&binary);
    assert_eq!(
        fs::read_link(&link).unwrap(),
        binary.canonicalize().unwrap()
    );
    s.write("relocated worktree/tools/code-render/render.mjs", "");
    s.write(
        "relocated worktree/tools/code-render/package.json",
        r#"{"dependencies":{"react":"19", "playwright-core":"1"}}"#,
    );
    let diagnosis = || {
        let output = s.plastic(&link)
            .env_remove("PLASTIC_HOME")
            .args(["doctor", "--json"])
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let first = diagnosis();
    assert_eq!(
        first["code_renderer"]["path"],
        json!(checkout.canonicalize().unwrap().join("tools/code-render"))
    );
    assert_eq!(
        first["code_renderer"]["missing_dependencies"],
        json!(["playwright-core", "react"])
    );
    assert_eq!(first["code_renderer"]["dependencies_present"], false);
    assert!(
        first["code_renderer"]["fix"]
            .as_str()
            .unwrap()
            .contains("npm ci --prefix tools/code-render")
    );
    s.write(
        "relocated worktree/tools/code-render/node_modules/playwright-core/package.json",
        "{}",
    );
    assert_eq!(
        diagnosis()["code_renderer"]["missing_dependencies"],
        json!(["react"])
    );
    s.write(
        "relocated worktree/tools/code-render/node_modules/react/package.json",
        "{}",
    );
    assert_eq!(diagnosis()["code_renderer"]["dependencies_present"], true);

    let output = s.plastic(&link)
        .env_remove("PLASTIC_HOME")
        .args([
            "project",
            "create",
            "draft",
            "--out",
            "./draft.plastic",
            "--open",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("build plastic-preview next to plastic")
    );
    assert!(!s.path("draft.plastic").exists());

    ready_preview(
        &s,
        "relocated worktree/target/release/plastic-preview",
        r#"printf '%s' "$PLASTIC_HOME" > "$1/preview-root"
printf '%s' "${PLASTIC_WRITER-unset}" > "$1/preview-writer""#,
    );
    json_cli(
        s.cli()
            .args(["project", "create", "draft", "--out", "./draft.plastic"]),
    );
    passed(
        s.plastic(&link)
            .env_remove("PLASTIC_HOME")
            .env("PLASTIC_WRITER", "chat:inherited")
            .args(["open", "./draft.plastic"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        fs::read_to_string(s.path("draft.plastic/preview-root")).unwrap(),
        checkout.canonicalize().unwrap().to_str().unwrap()
    );
    assert_eq!(fs::read_to_string(s.path("draft.plastic/preview-writer")).unwrap(), "unset");

    json_cli(s.cli().args(["project", "create", "app-draft", "--out", "./app-draft.plastic"]));
    let launched = json_cli(s.plastic(&link)
        .env_remove("PLASTIC_HOME")
        .env("PLASTIC_WRITER", "chat:inherited")
        .args(["app", "open", "./app-draft.plastic"]));
    assert!(launched["started_pid"].is_number(), "{launched}");
    assert_eq!(fs::read_to_string(s.path("app-draft.plastic/preview-writer")).unwrap(), "unset");
    fs::write(s.path("app-draft.plastic/.plastic/stub-stop"), "").unwrap();
    let moved = s.path("moved again");
    fs::rename(&checkout, &moved).unwrap();
    assert!(!link.exists() && link.is_symlink());
    let moved_binary = moved.join("target/release/plastic").canonicalize().unwrap();
    install_from(&moved_binary);
    assert_eq!(fs::read_link(link).unwrap(), moved_binary);
    let config = fs::read_to_string(s.path("codex profile/config.toml")).unwrap();
    assert!(config.contains(&format!("command = {}", json!(moved_binary))));
    assert!(!config.contains("relocated worktree"));
}

#[test]
fn stdio_images_edit_history_and_undo() {
    let s = Scratch::new();
    passed(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x90:rate=30:duration=2",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(s.path("sample.mp4"))
            .output()
            .unwrap(),
    );
    json_cli(s.cli().args(["new", "sample.mp4", "--out", "edit.plastic"]));
    let p = "./edit.plastic";
    let writer = format!("chat:\"\\\n\u{1b}{}", "é".repeat(70));
    let mut child = s
        .cli()
        .env("PLASTIC_WRITER", &writer)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut send = |id, method, params: Value| {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )
        .unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], json!(id), "{response}");
        assert!(response.get("error").is_none(), "{response}");
        assert_ne!(response["result"]["isError"], true, "{response}");
        response["result"].clone()
    };
    assert_eq!(
        send(1, "initialize", json!({}))["serverInfo"]["name"],
        "plastic"
    );
    let mut call = |id, name, arguments| {
        send(
            id,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    };
    let page = call(
        2,
        "print_timeline",
        json!({ "project": p, "from": 4, "lines": 1 }),
    );
    let revision = page["content"][0]["text"]
        .as_str()
        .unwrap()
        .strip_prefix("// plastic:rev ")
        .unwrap()
        .trim();
    assert!(
        page["content"][1]["text"]
            .as_str()
            .unwrap()
            .contains("Continue with from: 5.")
    );
    let image = call(
        3,
        "grab_frame",
        json!({ "project": p, "media": "source", "at": 0.25, "width": 80 }),
    );
    assert_eq!(image["content"][1]["mimeType"], "image/png");
    let data = image["content"][1]["data"].as_str().unwrap();
    let mut decode = Command::new("/usr/bin/base64")
        .arg("-D")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    decode.stdin.take().unwrap().write_all(data.as_bytes()).unwrap();
    let bytes = passed(decode.wait_with_output().unwrap());
    let mut png = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; png.output_buffer_size().unwrap()];
    let frame = png.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (80, 45));

    let saved = fs::read(s.path("edit.plastic/project.json")).unwrap();
    let edit = call(
        4,
        "apply_timeline",
        json!({ "project": p, "rev": revision,
        "edits": [{ "oldText": "opacity={1.0}", "newText": "opacity={0.5}" }] }),
    );
    let text = |reply: &Value| -> Value {
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(text(&edit)["applied"], true);
    let pinned = call(
        8,
        "print_timeline",
        json!({ "project": p, "from": 4, "lines": 1, "rev": revision }),
    );
    assert_eq!(
        pinned["content"][0]["text"],
        format!("// plastic:rev {revision}\n")
    );
    let page = call(5, "print_timeline", json!({ "project": p }));
    assert!(
        page["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("opacity={0.5}")
    );
    let revisions = text(&call(6, "timeline_history", json!({ "project": p })));
    assert_eq!(revisions["revisions"][0]["label"], "source apply (1 ops)");
    assert_eq!(revisions["revisions"][0]["writer"], writer.chars().take(64).collect::<String>());
    assert_eq!(json_cli(s.cli().args(["history", p])), revisions);
    let rev = revisions["revisions"][0]["rev"].as_u64().unwrap();
    assert_eq!(
        text(&call(
            7,
            "undo_timeline",
            json!({ "project": p, "rev": rev })
        ))["restored"],
        rev
    );
    assert_eq!(
        fs::read(s.path("edit.plastic/project.json")).unwrap(),
        saved
    );
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn caption_correction_regenerates_from_the_transcript_and_undo_restores_bytes() {
    let s = Scratch::new();
    let project = "./caption.plastic";
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error",
        "-f", "lavfi", "-i", "color=s=96x64:r=24:d=1",
        "-f", "lavfi", "-i", "sine=frequency=500:duration=1",
        "-c:v", "libx264", "-c:a", "aac"]).arg(s.path("caption.mp4")).output().unwrap());
    json_cli(s.cli().args(["new", "caption.mp4", "--out", project]));
    for anchored in [false, true] {
        let p = plastic_core::model::Project::load(&s.path("caption.plastic")).unwrap();
        let media = p.media.keys().next().unwrap();
        let word = if anchored {
            format!(r#"{{ "text":"wrong", "start":0.2, "end":0.4, "media":{media:?}, "src":[0.2,0.4], "confidence":0.9 }}"#)
        } else {
            r#"{ "text":"wrong", "start":0.2, "end":0.4 }"#.into()
        };
        let original = format!("[\n  {word}\n]\n");
        let path = s.write("caption.plastic/transcript.json", &original);
        json_cli(s.cli().args(["audio", "captions", project, "--apply"]));
        let p = plastic_core::model::Project::load(&s.path("caption.plastic")).unwrap();
        let caption = p.tracks.iter().flat_map(|t| &t.items)
            .find(|i| matches!(i.content, plastic_core::model::Content::Caption { .. })).unwrap();
        let correction = if anchored {
            r#"{"text":"right","words":[{"text":"right","start":"0.05s","end":"0.17s"}]}"#
        } else {
            r#"{"text":"right","words":[{"text":"right","start":0,"end":"0.2s"}]}"#
        };
        json_cli(s.cli().args(["set", project, &caption.id, correction]));
        let words: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(words[0]["text"], "right", "anchored={anchored}");
        assert_eq!(words[0]["start"], 0.2);
        assert_eq!(words[0]["end"], 0.4);
        if anchored {
            assert_eq!(words[0]["confidence"], 0.9);
            assert_eq!(words[0]["src"], json!([0.2, 0.4]));
        }
        let captions = json_cli(s.cli().args(["audio", "captions", project]));
        assert!(captions["source"].as_str().unwrap().contains("captionText=\"right\""));
        if anchored {
            let undo = mcp_script(&mut s.cli(), &[request(1, "undo_timeline", json!({"project":project}))]);
            assert_eq!(undo[0]["result"]["isError"], false, "{}", undo[0]);
        } else {
            json_cli(s.cli().args(["undo", project]));
        }
        assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
    }
}

#[test]
fn transcribe_ranges_filter_words_without_slicing_the_source_clock() {
    let s = Scratch::new();
    json_cli(s.cli().args(["project", "create", "draft", "--out", "./draft.plastic"]));
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "sine=frequency=500:duration=1"]).arg(s.path("source.wav")).output().unwrap());
    json_cli(s.cli().args(["media", "add", "./draft.plastic", "source.wav"]));
    executable(&s, "bin/whisper-cli", r#"#!/bin/sh
set -eu
while [ "$1" != "-of" ]; do shift; done
printf '%s' '{"result":{"language":"en"},"transcription":[{"text":"before","offsets":{"from":100,"to":200}},{"text":"inside","offsets":{"from":300,"to":400}},{"text":"too","offsets":{"from":300,"to":400}},{"text":"after","offsets":{"from":500,"to":600}}]}' > "$2.json"
"#);
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let range = ["audio", "transcribe", "./draft.plastic", "source", "--from", "0.2", "--to", "0.5"];
    let expected = json!([{"text":"inside","start":0.3,"end":0.4},{"text":"too","start":0.3,"end":0.4}]);
    let result = json_cli(s.cli().env("PATH", &path).args(range));
    assert_eq!(result["words"], expected);
    assert_eq!(result["text"], "inside too\n");
    let result = mcp_script(s.cli().env("PATH", path), &[request(1, "transcribe_media",
        json!({"project":"./draft.plastic","media":"source","from":0.2,"to":0.5}))]);
    let result = &result[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    let report: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["cached"], true);
    assert_eq!(report["words"], expected);
    let saved: Vec<Value> = serde_json::from_slice(&fs::read(s.path("draft.plastic/transcript.json")).unwrap()).unwrap();
    assert_eq!(saved.iter().map(|word| word["text"].as_str().unwrap()).collect::<Vec<_>>(),
        ["before", "inside", "too", "after"]);
}

#[test]
fn transcribe_removes_its_wav_after_sigint_to_the_cli() {
    let s = Scratch::new();
    json_cli(s.cli().args(["project", "create", "draft", "--out", "./draft.plastic"]));
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "sine=frequency=500:duration=1"]).arg(s.path("source.wav")).output().unwrap());
    executable(&s, "bin/whisper-cli", r#"#!/bin/sh
set -eu
while [ "$1" != "-f" ]; do shift; done
test -s "$2"
printf '%s' "$2" > "$HOME/wav-started.tmp"
mv "$HOME/wav-started.tmp" "$HOME/wav-started"
exec /bin/sleep 30
"#);
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let mut child = s.cli().env("PATH", path)
        .args(["audio", "transcribe", "./draft.plastic", "source.wav"]).spawn().unwrap();
    let marker = s.path("wav-started");
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !marker.is_file() {
        if std::time::Instant::now() >= limit || child.try_wait().unwrap().is_some() {
            let _ = child.kill();
            let _ = child.wait();
            panic!("recognizer never opened its WAV");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let wav = PathBuf::from(fs::read_to_string(&marker).unwrap());
    assert!(wav.is_file());
    assert!(Command::new("/bin/kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    assert_eq!(child.wait().unwrap().code(), Some(130));
    assert!(!wav.exists(), "temporary WAV survived SIGINT");
    assert!(!fs::read_dir(&s.0).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("plastic-cli-")));
}

#[test]
fn source_print_returns_exact_one_based_pages() {
    let s = Scratch::new();
    json_cli(s.cli().args(["project", "create", "Page source"]));
    let full = passed(s.cli().args(["source", "print", "Page source", "--tsx"]).output().unwrap());
    let full = std::str::from_utf8(&full).unwrap();
    let lines: Vec<_> = full.split_inclusive('\n').collect();
    assert!(lines.len() > 4);
    let page = passed(s.cli().args(["source", "print", "Page source", "--from", "2", "--lines", "2"]).output().unwrap());
    assert_eq!(page, lines[1..3].concat().as_bytes());
    let head = json_cli(s.cli().args(["source", "print", "Page source", "--lines", "1"]));
    assert_eq!(head["source"], lines[0]);
    assert_eq!(head["from"], 1);
    assert_eq!(head["to"], 1);
    assert_eq!(head["lines"], lines.len());
    let tail = passed(s.cli().args(["source", "print", "Page source", "--from", "3"]).output().unwrap());
    assert_eq!(tail, lines[2..].concat().as_bytes());
    let bad = s.cli().args(["source", "print", "Page source", "--from", "0"]).output().unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("--from"));
}

#[test]
fn skills_install_dir_targets_only_explicit_roots() {
    let s = Scratch::new();
    let temp = s.0.canonicalize().unwrap();
    let first = temp.join("first skills/plastic");
    let second = temp.join("second skills/plastic");
    let args = ["skills", "install", "--dir", "first skills/plastic", "second skills/plastic"];
    let dry = json_cli(s.cli().args(args).arg("--dry-run"));
    assert_eq!(dry["targets"][0]["path"], json!(first));
    assert!(!first.exists());
    let installed = json_cli(s.cli().args(args));
    assert_eq!(installed["targets"][1]["path"], json!(second));
    assert_eq!(
        fs::read_to_string(first.join("SKILL.md")).unwrap(),
        include_str!("../../../skills/plastic/SKILL.md")
    );
    assert_eq!(
        fs::read_to_string(second.join("commands/media.md")).unwrap(),
        include_str!("../../../skills/plastic/commands/media.md")
    );
    for untouched in [".local/bin/plastic", ".agents/skills/plastic", "codex profile/skills/plastic"] {
        assert!(!s.path(untouched).exists(), "wrote {untouched}");
    }
    fs::write(second.join("SKILL.md"), "user edit").unwrap();
    json_cli(s.cli().args(args).arg("--uninstall"));
    assert!(!first.join("SKILL.md").exists());
    assert_eq!(fs::read_to_string(second.join("SKILL.md")).unwrap(), "user edit");
}

#[test]
fn project_aliases_manage_real_files_without_deleting_sources() {
    let s = Scratch::new();
    let created = json_cli(s.cli().args(["project", "create", "First draft"]));
    let path = s.path("library/First draft.plastic");
    assert_eq!(created["project"], json!(path));
    json_cli(
        s.cli()
            .args(["project", "rename", "First draft", "Second draft"]),
    );
    let show = json_cli(s.cli().args(["project", "show", "First draft"]));
    assert_eq!(show["name"], "Second draft");
    assert_eq!(show["path"], json!(path.canonicalize().unwrap()));
    let listed = json_cli(s.cli().args(["project", "list"]));
    assert_eq!(listed["projects"][0]["name"], "Second draft");
    json_cli(
        s.cli()
            .args(["project", "save-as", "First draft", "./copy.plastic"]),
    );
    assert_eq!(
        json_cli(s.cli().args(["project", "show", "./copy.plastic"]))["name"],
        "Second draft"
    );
    let refused = s
        .cli()
        .args(["project", "rm", "First draft"])
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("pass --yes"));
    assert!(path.join("project.json").is_file());
}

#[test]
fn grab_outputs_raw_ranges_exact_crops_and_encoded_quality() {
    let s = Scratch::new();
    let input = s.path("colors.mp4");
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error",
        "-f", "lavfi", "-i", "color=c=red:s=96x64:r=24:d=1",
        "-f", "lavfi", "-i", "color=c=blue:s=96x64:r=24:d=1",
        "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0", "-pix_fmt", "yuv420p"])
        .arg(&input).output().unwrap());
    let batch = json_cli(s.cli().args(["media", "frames", "colors.mp4", "--fps", "4", "--from", "0.5",
        "--to", "1.5", "--crop", "8,8,32,32", "--height", "8", "--filter", "area", "--out", "rgb.raw"]));
    assert_eq!(batch["from"], 0.5);
    assert_eq!(batch["fps"], 4.0);
    assert_eq!(batch["count"], 4);
    assert_eq!((batch["width"].as_u64(), batch["height"].as_u64()), (Some(8), Some(8)));
    let bytes = fs::read(s.path("rgb.raw")).unwrap();
    assert_eq!(bytes.len(), 4 * 8 * 8 * 3);
    for frame in 0..4 {
        let pixel = &bytes[(frame * 8 * 8 * 3)..][..3];
        if frame < 2 {
            assert!(pixel[0] > 225 && pixel[2] < 15, "{pixel:?}");
        } else {
            assert!(pixel[2] > 225 && pixel[0] < 15, "{pixel:?}");
        }
    }
    let raw = passed(s.cli().args(["media", "frame", "colors.mp4", "--at", "4",
        "--format", "rgba", "--width", "2", "--height", "2", "--out", "-"]).output().unwrap());
    assert_eq!(raw.len(), 16);
    assert!(raw.as_chunks::<4>().0.iter().all(|p| p[2] > 225 && p[0] < 15 && p[3] == 255), "{raw:?}");
    json_cli(s.cli().args(["new", "colors.mp4", "--out", "edit.plastic"]));
    json_cli(s.cli().args(["media", "grab", "./edit.plastic", "source", "--at", "1.25",
        "--width", "24", "--out", "frame.png"]));
    mcp_image_matches(&s, "grab_frame", json!({"project":"./edit.plastic","media":"source","at":1.25,"width":24}), "frame.png");
    let measured = json_cli(s.cli().args(["media", "measure", "./edit.plastic", "source", "--at", "0.5", "--points", "0,0", "--box", "0,0,4,4"]));
    assert_eq!(measured["bounds"]["width"], 4, "{measured}");
    assert!(measured["mean_color"].as_str().unwrap().starts_with('#'), "{measured}");
    let reply = mcp_script(&mut s.cli(), &[request(1, "measure_frame", json!({"project":"./edit.plastic","media":"source","at":0.5,"points":"0,0","box":"0,0,4,4"}))]);
    assert_eq!(reply[0]["result"]["isError"], false, "{}", reply[0]);
    let via_mcp: Value = serde_json::from_str(reply[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(via_mcp["mean_color"], measured["mean_color"]);
    assert_eq!(via_mcp["points"], measured["points"]);
    let count = json_cli(s.cli().args(["media", "grab", "colors.mp4", "--fps", "4", "--count", "3",
        "--format", "gray", "--width", "6", "--out", "gray.raw"]));
    assert_eq!(count["count"], 3);
    assert_eq!(fs::metadata(s.path("gray.raw")).unwrap().len(), 72);

    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=c=red:s=96x64:r=1:d=1,drawbox=x=48:y=0:w=48:h=64:color=blue:t=fill",
        "-pix_fmt", "yuv420p"]).arg(s.path("crop.mp4")).output().unwrap());
    let crop = |x: &str| passed(s.cli().args(["media", "grab", "crop.mp4", "--crop",
        &format!("{x},8,16,16"), "--width", "2", "--format", "rgb", "--out", "-"]).output().unwrap());
    let left = crop("8");
    let right = crop("56");
    assert_eq!(left.len(), 2 * 2 * 3);
    assert_eq!(right.len(), left.len());
    assert!(left.as_chunks::<3>().0.iter().all(|p| p[0] > 225 && p[2] < 15));
    assert!(right.as_chunks::<3>().0.iter().all(|p| p[2] > 225 && p[0] < 15));

    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "testsrc2=s=96x64:r=24:d=1", "-pix_fmt", "yuv420p"]).arg(s.path("pattern.mp4")).output().unwrap());
    let encode = |out, quality| json_cli(s.cli().args(["media", "grab", "pattern.mp4",
        "--width", "51", "--filter", "lanczos", "--format", "jpeg", "--quality", quality, "--out", out]));
    let low = encode("low.jpg", "0");
    let high = encode("high.jpg", "1");
    assert!(high["bytes"].as_u64() > low["bytes"].as_u64());
    assert_eq!(&fs::read(s.path("high.jpg")).unwrap()[..2], &[0xff, 0xd8]);
    let resize = |filter| passed(s.cli().args([
        "media", "grab", "pattern.mp4", "--width", "17", "--format", "rgb",
        "--filter", filter, "--out", "-",
    ]).output().unwrap());
    let area = resize("area");
    let lanczos = resize("lanczos");
    assert_eq!(area.len(), 17 * 11 * 3);
    assert_eq!(lanczos.len(), area.len());
    assert_ne!(area, lanczos, "the selected filter must change resampled pixels");
}

#[test]
fn media_sheet_tiles_a_single_frame_image_that_reports_a_duration() {
    let s = Scratch::new();
    // A one-frame GIF with a 5 s delay probes as an image of 5 s; seeking to 2.5 s skips its only frame.
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=red:s=64x64:r=0.2",
        "-frames:v", "1"]).arg(s.path("still.gif")).output().unwrap());
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=96x64:r=24:d=1",
        "-pix_fmt", "yuv420p"]).arg(s.path("clip.mp4")).output().unwrap());
    json_cli(s.cli().args(["new", "clip.mp4", "--out", "edit.plastic"]));
    json_cli(s.cli().args(["media", "add", "./edit.plastic", "still.gif"]));
    let sheet = json_cli(s.cli().args(["media", "sheet", "./edit.plastic", "still", "source", "--columns", "2", "--out", "sheet.png"]));
    assert_eq!(sheet["media"], json!(["still.gif", "clip.mp4"]));
}

#[test]
fn media_sheet_levels_and_filmstrip_use_source_pixels_and_tile_width() {
    let s = Scratch::new();
    for name in ["black", "white"] {
        passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
            &format!("color=c={name}:s=96x64:r=24:d=1"), "-pix_fmt", "yuv420p"])
            .arg(s.path(&format!("{name}.mp4"))).output().unwrap());
    }
    json_cli(s.cli().args(["new", "black.mp4", "--out", "edit.plastic"]));
    json_cli(s.cli().args(["media", "add", "./edit.plastic", "white.mp4"]));
    let black = json_cli(s.cli().args(["media", "levels", "./edit.plastic", "source", "--at", "0.4"]));
    assert_eq!(black["at"], 0.4);
    assert_eq!(black["deciles"], json!(vec![0.0; 11]));
    let white = json_cli(s.cli().args(["media", "levels", "./edit.plastic", "white"]));
    assert_eq!(white["at"], 0.5);
    assert_eq!(white["deciles"], json!(vec![1.0; 11]));
    let sheet = |output, grid| {
        let mut cmd = s.cli();
        cmd.args(["media", "sheet", "./edit.plastic", "--columns", "2", "--tile-width", "60", "--out", output]);
        if grid { cmd.arg("--grid"); }
        json_cli(&mut cmd)
    };
    let tiled = sheet("plain.png", false);
    assert_eq!(tiled["media"], json!(["black.mp4", "white.mp4"]));
    assert_eq!(tiled["columns"], 2);
    assert_eq!(tiled["rows"], 1);
    sheet("grid.png", true);
    assert_ne!(fs::read(s.path("plain.png")).unwrap(), fs::read(s.path("grid.png")).unwrap());
    let width = |path| png::Decoder::new(BufReader::new(fs::File::open(s.path(path)).unwrap()))
        .read_info().unwrap().info().width;
    assert_eq!(width("grid.png"), 120);
    // A busy JPEG probes as a 0.04 s image2 stream, like most stock photos.
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=96x64",
        "-frames:v", "1"]).arg(s.path("photo.jpeg")).output().unwrap());
    json_cli(s.cli().args(["media", "add", "./edit.plastic", "photo.jpeg"]));
    let photo = json_cli(s.cli().args(["media", "sheet", "./edit.plastic", "photo", "--tile-width", "60", "--out", "photo.png"]));
    assert_eq!(photo["media"], json!(["photo.jpeg"]));
    let strip = json_cli(s.cli().args(["media", "filmstrip", "./edit.plastic", "white",
        "--count", "2", "--tile-width", "42", "--out", "strip.png"]));
    assert_eq!(strip["times"], json!([0.25, 0.75]));
    assert_eq!(width("strip.png"), 84);
    mcp_image_matches(&s, "filmstrip", json!({"project":"./edit.plastic","media":"white","count":2,"tileWidth":42}), "strip.png");
}

#[test]
fn folder_relink_updates_only_missing_media_with_one_exact_match() {
    let s = Scratch::new();
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=c=red:s=96x64:r=24:d=1", "-pix_fmt", "yuv420p"])
        .arg(s.path("template.mp4")).output().unwrap());
    for dir in ["old", "found/a", "found/b"] {
        fs::create_dir_all(s.path(dir)).unwrap();
    }
    for file in ["old/unique.mp4", "old/ambiguous.mp4", "old/present.mp4",
        "found/a/unique.mp4", "found/a/present.mp4", "found/a/ambiguous.mp4", "found/b/ambiguous.mp4"] {
        fs::copy(s.path("template.mp4"), s.path(file)).unwrap();
    }
    json_cli(s.cli().args(["new", "old/present.mp4", "--out", "edit.plastic"]));
    json_cli(s.cli().args(["media", "add", "./edit.plastic", "old/unique.mp4", "old/ambiguous.mp4"]));
    json_cli(s.cli().args(["media", "relink", "./edit.plastic", "unique", "old/unique.mp4"]));
    json_cli(s.cli().args(["media", "relink", "./edit.plastic", "ambiguous", "old/ambiguous.mp4"]));
    fs::remove_file(s.path("old/unique.mp4")).unwrap();
    fs::remove_file(s.path("old/ambiguous.mp4")).unwrap();
    let fixed = json_cli(s.cli().args(["media", "relink", "./edit.plastic", "--folder", "./found"]));
    assert_eq!(fixed["relinked"], json!([{"id":"unique","path":s.path("found/a/unique.mp4").canonicalize().unwrap()}]));
    assert_eq!(fixed["skipped"], json!([{"ids":["ambiguous"],"name":"ambiguous.mp4","reason":"ambiguous file name"}]));
    let p = plastic_core::model::Project::load(&s.path("edit.plastic")).unwrap();
    assert_eq!(p.media["source"].path, s.path("old/present.mp4").canonicalize().unwrap());
    assert!(p.media["ambiguous"].path.ends_with("old/ambiguous.mp4"));
    assert_eq!(p.media["unique"].path, s.path("found/a/unique.mp4").canonicalize().unwrap());
}

#[test]
fn media_defaults_leave_real_images_and_batch_reports_partial_results() {
    let s = Scratch::new();
    passed(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x90:rate=30:duration=2",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(s.path("source.mp4"))
            .output()
            .unwrap(),
    );
    json_cli(s.cli().args(["new", "source.mp4", "--out", "edit.plastic"]));
    let mut add = s.cli();
    let result = add
        .args([
            "media",
            "add",
            "./edit.plastic",
            "missing.mp4",
            "source.mp4",
            "--no-copy",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["skipped"][0]["input"], "missing.mp4");
    assert_eq!(report["added"][0]["media"], "source-2");
    let probed = json_cli(
        s.cli()
            .args(["media", "probe", "./edit.plastic", "source-2"]),
    );
    assert_eq!(probed["video"]["width"], 160);
    assert_eq!(
        probed["path"],
        json!(s.path("edit.plastic/media/source.mp4").canonicalize().unwrap())
    );
    let look = json_cli(s.cli().args([
        "look",
        "./edit.plastic",
        "--width",
        "80",
        "--format",
        "jpeg",
    ]));
    let image = fs::read(look["frames"][0]["frame"].as_str().unwrap()).unwrap();
    assert_eq!(look["frames"][0]["at"], 0.0);
    assert_eq!(&image[..2], b"\xff\xd8");
    let strip = json_cli(s.cli().args([
        "media",
        "filmstrip",
        "./edit.plastic",
        "source",
        "--at",
        "0.25,1.25",
        "--columns",
        "2",
        "--tile-width",
        "80",
    ]));
    assert_eq!(strip["times"], json!([0.25, 1.25]));
    let image = fs::File::open(strip["out"].as_str().unwrap()).unwrap();
    let png = png::Decoder::new(BufReader::new(image))
        .read_info()
        .unwrap();
    assert_eq!((png.info().width, png.info().height), (160, 46));
    json_cli(s.cli().args([
        "media",
        "filmstrip",
        "source.mp4",
        "--count",
        "2",
        "--width",
        "80",
        "-o",
        "legacy.bmp",
    ]));
    let legacy = fs::read(s.path("legacy.bmp")).unwrap();
    assert_eq!(&legacy[..2], b"BM");
    assert_eq!(i32::from_le_bytes(legacy[18..22].try_into().unwrap()), 160);
    assert_eq!(
        json_cli(s.cli().args(["media", "rm", "./edit.plastic", "source-2"]))["removed"],
        "source-2"
    );
    assert!(s.path("source.mp4").is_file());
}

#[test]
fn capture_passes_the_resolved_browser_to_its_sidecar() {
    let s = Scratch::new();
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/code-render");
    fs::create_dir_all(s.path("tools/code-render")).unwrap();
    for file in ["browser.mjs", "capture.mjs"] {
        fs::copy(renderer.join(file), s.path("tools/code-render").join(file)).unwrap();
    }
    let cache = s.path("browser cache");
    let platform = if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") { "mac-arm64" } else { "mac-x64" }
    } else if cfg!(target_arch = "aarch64") {
        "linux-arm64"
    } else {
        "linux64"
    };
    let browser = s.write(
        &format!("browser cache/chromium_headless_shell-1255/chrome-headless-shell-{platform}/chrome-headless-shell"),
        "#!/bin/sh\n[ \"$1\" = --headless ] || exit 64\nprintf 'fixture image' > \"$2\"\n",
    );
    fs::set_permissions(&browser, fs::Permissions::from_mode(0o700)).unwrap();
    s.write(
        "tools/capture/capture.mjs",
        r#"
import { execFileSync } from "node:child_process";
import { resolveBrowser } from "../code-render/browser.mjs";
if (process.env.PLASTIC_CHROME !== undefined) {
    throw new Error("capture injected a Chromium override instead of letting the sidecar resolve it");
}
const browser = resolveBrowser({
    appDirs: [],
    install() { throw new Error("the fixture browser must already be installed"); },
});
if (browser.path !== process.env.GUI3_EXPECTED_BROWSER) {
    throw new Error(`fixture browser was not resolved: ${browser.path}`);
}
execFileSync(browser.path, ["--headless", process.argv[3]]);
console.log(JSON.stringify({ status: 200, title: "fixture", browser }));
"#,
    );
    let report = json_cli(
        s.cli()
            .env("PLASTIC_HOME", &s.0)
            .env_remove("PLASTIC_CHROME")
            .env("PLAYWRIGHT_BROWSERS_PATH", cache)
            .env("GUI3_EXPECTED_BROWSER", &browser)
            .args(["capture", "http://127.0.0.1", "--out", "proof.png"]),
    );
    assert_eq!(report["status"], 200);
    assert_eq!(report["browser"]["path"], json!(browser));
    assert_eq!(report["browser"]["revision"], "1255");
    assert_eq!(fs::read(s.path("proof.png")).unwrap(), b"fixture image");
}

#[test]
fn capture_batch_keeps_normal_motion_only_when_requested() {
    use std::io::{BufRead, Read};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::sync::{Arc, atomic::AtomicBool};
    use std::time::Duration;

    let s = Scratch::new();
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = server.local_addr().unwrap();
    let url = format!("http://{address}");
    server.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_server = stop.clone();
    let serve = std::thread::spawn(move || {
        while !stop_server.load(Ordering::Relaxed) {
            match server.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                    // A single read can stop before the final header. Closing
                    // with unread request bytes can reset Chromium's socket.
                    let mut reader = BufReader::new(&mut stream);
                    let mut line = Vec::new();
                    let complete = loop {
                        line.clear();
                        match reader.read_until(b'\n', &mut line) {
                            Ok(0) => break false,
                            Ok(_) if line == b"\r\n" => break true,
                            Ok(_) => {}
                            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock |
                                std::io::ErrorKind::TimedOut | std::io::ErrorKind::ConnectionReset) => break false,
                            Err(e) => panic!("read capture request: {e}"),
                        }
                    };
                    if !complete {
                        continue;
                    }
                    let body = r#"<style>body { background: blue }
@media (prefers-reduced-motion: reduce) { body { background: red } }</style>
<script>document.title = matchMedia("(prefers-reduced-motion: reduce)").matches ? "reduced" : "normal";</script>"#;
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => panic!("{e}"),
            }
        }
    });
    let mut partial = TcpStream::connect(address).unwrap();
    partial.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    partial.write_all(b"GET /truncated HTTP/1.1\r\nHost: fixture\r\n").unwrap();
    partial.shutdown(Shutdown::Write).unwrap();
    let mut response = Vec::new();
    partial.read_to_end(&mut response).unwrap();
    let reduced = s.cli().env("PLASTIC_CHROME", chrome_path()).args(["capture", &url,
        "--width", "48", "--height", "32", "--scale", "1", "--out", "reduced.png", "--json"]).output().unwrap();
    let batch = s.cli().env("PLASTIC_CHROME", chrome_path()).args(["capture", &format!("{url}/first"),
        &format!("{url}/second"), "--width", "48", "--height", "32", "--scale", "2",
        "--out", "batch.with.dot/", "--full-motion", "--json"]).output().unwrap();
    let mcp = mcp_script(s.cli().env("PLASTIC_CHROME", chrome_path()), &[request(1, "capture_web_page",
        json!({"url":url,"width":48,"height":32,"scale":1,"fullMotion":true}))]);
    stop.store(true, Ordering::Relaxed);
    serve.join().unwrap();
    assert!(response.is_empty(), "replied before receiving complete headers: {response:?}");
    let reduced: Value = serde_json::from_slice(&passed(reduced)).unwrap();
    assert_eq!(reduced["title"], "reduced");
    let batch: Value = serde_json::from_slice(&passed(batch)).unwrap();
    let shots = batch["captures"].as_array().unwrap();
    assert_eq!(shots.len(), 2);
    assert_ne!(shots[0]["path"], shots[1]["path"]);
    for (shot, suffix) in shots.iter().zip(["-first.png", "-second.png"]) {
        assert_eq!(shot["title"], "normal");
        assert_eq!((shot["width"].as_u64(), shot["height"].as_u64()), (Some(96), Some(64)));
        let path = Path::new(shot["path"].as_str().unwrap());
        assert_eq!(path.parent(), Some(Path::new("batch.with.dot")));
        assert!(path.file_name().unwrap().to_str().unwrap().ends_with(suffix));
    }
    let pixel = |shot: &Value| {
        let file = fs::File::open(s.path(shot["path"].as_str().unwrap())).unwrap();
        let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut bytes).unwrap();
        bytes[..3].to_vec()
    };
    assert_eq!(pixel(&reduced), [255, 0, 0]);
    for shot in shots {
        assert_eq!(pixel(shot), [0, 0, 255]);
    }
    let result = &mcp[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    let report: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["title"], "normal");
    assert_eq!(result["content"][1]["mimeType"], "image/png");
}

#[test]
fn mcp_capture_loads_its_node_modules_with_spaces_in_the_checkout_path() {
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let s = Scratch::new();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let root = s.path("checkout with spaces");
    fs::create_dir_all(root.join("tools/capture")).unwrap();
    fs::create_dir_all(root.join("tools/code-render")).unwrap();
    fs::copy(
        repo.join("tools/capture/capture.mjs"),
        root.join("tools/capture/capture.mjs"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        repo.join("tools/code-render/node_modules"),
        root.join("tools/code-render/node_modules"),
    )
    .unwrap();
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    let serve = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            match server.accept() {
                Ok((mut stream, _)) => {
                    use std::io::Read;
                    stream
                        .set_read_timeout(Some(Duration::from_secs(1)))
                        .unwrap();
                    let _ = stream.read(&mut [0; 4096]);
                    let body = "<html><title>Local capture fixture</title><h1>Test</h1></html>";
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                    return;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(e) => panic!("{e}"),
            }
        }
    });
    let replies = mcp_script(
        s.cli()
            .env("PLASTIC_HOME", root)
            .env("PLASTIC_CHROME", chrome_path())
            .env_remove("NODE_PATH")
            .env("PLASTIC_MCP_TIMEOUT_SECS", "12"),
        &[request(
            1,
            "capture_web_page",
            json!({"url": url, "width": 120, "height": 80, "scale": 1}),
        )],
    );
    serve.join().unwrap();
    let reply = &replies[0]["result"];
    assert_eq!(reply["isError"], false, "{reply}");
    let report: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["title"], "Local capture fixture");
    assert_eq!(reply["content"][1]["type"], "image");
    assert_eq!(reply["content"][1]["mimeType"], "image/png");
}

#[test]
fn mcp_matte_cutout_embeds_the_png() {
    let s = Scratch::new();
    let mut png = png::Encoder::new(fs::File::create(s.path("sample.png")).unwrap(), 160, 90);
    png.set_color(png::ColorType::Rgb);
    png.write_header().unwrap().write_image_data(&[19, 83, 211].repeat(160 * 90)).unwrap();
    let mask: Vec<u8> = (0..160 * 90).map(|i| if i % 160 < 80 { 255 } else { 0 }).collect();
    fs::write(s.path("mask.gray"), &mask).unwrap();
    json_cli(s.cli().args(["project", "create", "Cutout", "--out", "./edit.plastic"]));
    json_cli(s.cli().args(["media", "add", "./edit.plastic", "sample.png", "--id", "source"]));
    s.write(
        "checkout/tools/matte/matte.swift",
        "// deterministic mask fixture",
    );
    let swift = s.write(
        "bin/swiftc",
        r#"#!/bin/bash
set -euo pipefail
while [[ "$1" != -o ]]; do shift; done
/bin/cp "$PLASTIC_FAKE_MATTE" "$2"
"#,
    );
    let matte = s.write(
        "bin/matte-fixture",
        r#"#!/bin/bash
set -euo pipefail
test "$PLASTIC_MATTE_STILL" = 1
[[ "$4" = 160 && "$5" = 90 ]]
/bin/cat "$PLASTIC_FAKE_MASK"
printf 'first %s frames 1\n' "$2" >&2
"#,
    );
    for program in [&swift, &matte] {
        fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = std::env::join_paths(
        std::iter::once(s.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let replies = mcp_script(
        s.cli()
            .env("PATH", path)
            .env("PLASTIC_HOME", s.path("checkout"))
            .env("PLASTIC_FAKE_MASK", s.path("mask.gray"))
            .env("PLASTIC_FAKE_MATTE", matte),
        &[request(
            1,
            "matte_media",
            json!({"project": "./edit.plastic", "media": "source", "cutout": true}),
        )],
    );
    let result = &replies[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["content"][1]["type"], "image");
    assert_eq!(result["content"][1]["mimeType"], "image/png");
    let mut decode = Command::new("/usr/bin/base64")
        .arg("-D").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    decode.stdin.take().unwrap()
        .write_all(result["content"][1]["data"].as_str().unwrap().as_bytes()).unwrap();
    let bytes = passed(decode.wait_with_output().unwrap());
    let mut png = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; png.output_buffer_size().unwrap()];
    let frame = png.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height, frame.color_type), (160, 90, png::ColorType::Rgba));
    assert_eq!(frame.bit_depth, png::BitDepth::Eight);
    let (rgba, remainder) = pixels[..frame.buffer_size()].as_chunks::<4>();
    assert!(remainder.is_empty());
    assert_eq!(rgba.len(), mask.len());
    for (i, (pixel, alpha)) in rgba.iter().zip(mask).enumerate() {
        assert_eq!(*pixel, [19, 83, 211, alpha], "pixel {i}");
    }
}

#[test]
fn matte_fast_occlusion_writes_a_hard_mask_and_force_replaces_its_cache() {
    let s = Scratch::new();
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=c=black:s=96x64:r=24:d=1", "-pix_fmt", "yuv420p"])
        .arg(s.path("picture.mp4")).output().unwrap());
    json_cli(s.cli().args(["new", "picture.mp4", "--out", "./edit.plastic"]));
    let run = |out, force| {
        let mut cli = s.cli();
        cli.args(["media", "matte", "./edit.plastic", "source", "--from", "0.125", "--to", "0.25",
            "--fast", "--occlusion", "--out", out]);
        if force { cli.arg("--force"); }
        json_cli(&mut cli)
    };
    let made = run("first.mkv", false);
    assert_eq!(made["cached"], false);
    assert_eq!(made["first"], 0.125);
    assert_eq!(made["frames"], 4);
    assert_eq!(made["subjectShare"], 0.0);
    let black = fs::read(s.path("first.mkv")).unwrap();
    let decoded = passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"])
        .arg(s.path("first.mkv")).args(["-pix_fmt", "gray", "-f", "rawvideo", "-"]).output().unwrap());
    assert_eq!(decoded.len(), 96 * 64 * 4);
    assert!(decoded.iter().all(|px| *px == 0));
    let cached = run("cached.mkv", false);
    assert_eq!(cached["cached"], true);
    assert_eq!(fs::read(s.path("cached.mkv")).unwrap(), black);
    let result = mcp_script(&mut s.cli(), &[request(1, "matte_media", json!({
        "project":"./edit.plastic","media":"source","from":0.125,"to":0.25,
        "fast":true,"occlusion":true,"force":true,"out":"fresh.mkv"
    }))]);
    let reply = &result[0]["result"];
    assert_eq!(reply["isError"], false, "{reply}");
    assert_eq!(reply["content"].as_array().unwrap().len(), 1);
    let fresh: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(fresh, json!({
        "out":"fresh.mkv", "source":made["source"], "first":0.125, "frames":4,
        "fast":true, "occlusion":true, "cutout":false, "cached":false, "subjectShare":0.0
    }));
    assert_eq!(plastic_media::probe::pts_index(&s.path("fresh.mkv")).unwrap().len(), 4);
    let mcp_pixels = passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"])
        .arg(s.path("fresh.mkv")).args(["-pix_fmt", "gray", "-f", "rawvideo", "-"]).output().unwrap());
    assert_eq!(mcp_pixels, decoded);
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"])
        .arg(s.path("picture.mp4")).args(["-frames:v", "1"]).arg(s.path("still.png")).output().unwrap());
    json_cli(s.cli().args(["media", "add", "./edit.plastic", "still.png"]));
    let cutout = |out, force| {
        let mut cli = s.cli();
        cli.args(["media", "cutout", "./edit.plastic", "still", "--fast", "--out", out]);
        if force { cli.arg("--force"); }
        json_cli(&mut cli)
    };
    let cut = cutout("cut.png", false);
    assert_eq!(cut["fast"], true);
    assert_eq!(cut["cached"], false);
    assert_eq!(cutout("cut-cached.png", false)["cached"], true);
    assert_eq!(cutout("cut-forced.png", true)["cached"], false);
    assert_eq!(fs::read(s.path("cut-cached.png")).unwrap(), fs::read(s.path("cut.png")).unwrap());
    assert_eq!(fs::read(s.path("cut-forced.png")).unwrap(), fs::read(s.path("cut.png")).unwrap());
    let mut png = png::Decoder::new(BufReader::new(fs::File::open(s.path("cut.png")).unwrap())).read_info().unwrap();
    let mut rgba = vec![0; png.output_buffer_size().unwrap()];
    assert_eq!(png.next_frame(&mut rgba).unwrap().color_type, png::ColorType::Rgba);
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
}

#[test]
fn code_check_can_compile_stdin_without_drawing_frames() {
    let s = Scratch::new();
    let mut child = s
        .cli()
        .env("PLASTIC_CHROME", chrome_path())
        .args([
            "--json",
            "code",
            "check",
            "-",
            "--no-render",
            "--width",
            "160",
            "--height",
            "90",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"export default function Graphic({ time }) { return <div>{time}</div>; }")
        .unwrap();
    let report: Value = serde_json::from_slice(&passed(child.wait_with_output().unwrap())).unwrap();
    let retries = report["retries"].as_u64().expect("compile check retry count");
    assert!(retries <= 2, "compile check exceeded three attempts: {report}");
    assert_eq!(
        report,
        json!({ "ok": true, "file": "-", "findings": [], "compiled": true, "retries": retries })
    );
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 0);
}

#[test]
fn mcp_timeout_reaps_a_hung_transcode_and_answers_the_next_request() {
    let s = Scratch::new();
    s.write("sample.wav", "fixture");
    json_cli(
        s.cli()
            .args(["project", "create", "draft", "--out", "./draft.plastic"]),
    );
    // Room for the pipeline to reach the transcoder under machine load; the transcoder outlives the deadline either way.
    let fake = s.write("bin/ffmpeg", "#!/bin/sh\nset -eu\ntest \"$1\" = -nostdin\nprintf 'started' > transcoding\n/bin/sleep 12\nexit 7\n");
    fs::set_permissions(fake, fs::Permissions::from_mode(0o755)).unwrap();
    let replies = mcp_script(
        s.cli()
            .env("PATH", s.path("bin"))
            .env("PLASTIC_MCP_TIMEOUT_SECS", "4"),
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05"}}),
            request(
                2,
                "transcribe_media",
                json!({"project": "./draft.plastic", "media": "sample.wav"}),
            ),
            json!({"jsonrpc": "2.0", "id": 3, "method": "ping"}),
        ],
    );
    assert_eq!(
        fs::read_to_string(s.path("transcoding")).unwrap(),
        "started"
    );
    assert_eq!(replies[0]["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(replies[1]["result"]["isError"], true);
    assert!(
        replies[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("timed out after 4s")
    );
    assert_eq!(replies[2]["result"], json!({}));
    assert!(!s.path("draft.plastic/transcript.json").exists());
    assert!(!fs::read_dir(&s.0).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("plastic-cli-")
    }));
}

#[test]
fn export_timeout_during_mix_and_encode_preserves_destination_and_reaps_workers() {
    let real_ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("ffmpeg"))
        .find(|p| p.is_file())
        .unwrap();
    for phase in ["f32le", "rawvideo"] {
        let s = Scratch::new();
        let input = s.path("fixture.mov");
        passed(Command::new(&real_ffmpeg)
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=96x64:r=30:d=0.6",
                "-f", "lavfi", "-i", "sine=frequency=360:duration=0.6", "-c:v", "libx264", "-c:a", "pcm_s16le"])
            .arg(&input).output().unwrap());
        let project = "./draft.plastic";
        json_cli(s.cli().args(["new", "fixture.mov", "--out", project]));
        let sentinel = "existing destination, do not replace\n";
        let destination = s.write("deliveries/existing.mov", sentinel);
        executable(&s, "bin/ffmpeg", r#"#!/bin/sh
set -eu
test "$1" = -nostdin
for arg do
    if [ "$arg" = "$PLASTIC_BLOCK_PHASE" ] && [ ! -e "$HOME/entered-phase" ]; then
        printf '%s %s %s\n' "$arg" "$PPID" "$$" > "$HOME/entered-phase"
        exec /bin/sleep 30
    fi
done
exec "$PLASTIC_REAL_FFMPEG" "$@"
"#);
        let path = std::env::join_paths(std::iter::once(s.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
        let replies = mcp_script(
            s.cli().env("PATH", path).env("PLASTIC_REAL_FFMPEG", &real_ffmpeg)
                .env("PLASTIC_BLOCK_PHASE", phase).env("PLASTIC_MCP_TIMEOUT_SECS", "3"),
            &[
                request(1, "export_video", json!({"project":project, "out":"deliveries/existing.mov"})),
                request(2, "export_video", json!({"project":project, "out":"deliveries/followup.mov"})),
            ],
        );
        let marker = fs::read_to_string(s.path("entered-phase")).unwrap();
        let mut observed = marker.split_whitespace();
        assert_eq!(observed.next(), Some(phase));
        assert_eq!(replies[0]["result"]["isError"], true);
        assert!(replies[0]["result"]["content"][0]["text"].as_str().unwrap().contains("timed out after 3s"));
        assert_eq!(replies[1]["result"]["isError"], false, "{}", replies[1]);
        let report: Value = serde_json::from_str(replies[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["out"], "deliveries/followup.mov");
        assert_eq!(fs::read_to_string(destination).unwrap(), sentinel);
        let mut files = fs::read_dir(s.path("deliveries")).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        files.sort();
        assert_eq!(files, ["existing.mov", "followup.mov"].map(std::ffi::OsString::from));
        assert!(!fs::read_dir(&s.0).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("plastic-cli-")));
        for pid in observed {
            let status = Command::new("/bin/ps").args(["-p", pid, "-o", "pid="]).output().unwrap();
            assert!(status.stdout.is_empty(), "{phase} process {pid} survived cancellation");
        }
    }
}

#[test]
fn matte_timeout_after_partial_write_preserves_destination_and_allows_retry() {
    let real_ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("ffmpeg")).find(|p| p.is_file()).unwrap();
    for absolute in [false, true] {
        let s = Scratch::new();
        passed(Command::new(&real_ffmpeg)
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=0.6",
                "-c:v", "libx264"]).arg(s.path("fixture.mov")).output().unwrap());
        json_cli(s.cli().args(["new", "fixture.mov", "--out", "./draft.plastic"]));
        let sentinel = "existing matte destination\n";
        let destination = s.write("deliveries/existing.mkv", sentinel);
        let output = if absolute { destination.to_str().unwrap() } else { "deliveries/existing.mkv" };
        executable(&s, "bin/ffmpeg", r#"#!/bin/sh
set -eu
test "$1" = -nostdin
for last do :; done
case "$last" in
    *.mkv.partial)
        printf 'partial matte bytes' > "$last"
        if [ "${PLASTIC_FAIL_MATTE:-}" = 1 ]; then
            n=0
            until [ -s "$HOME/vision-started" ]; do
                n=$((n+1))
                [ "$n" -lt 100 ] || exit 2
                /bin/sleep 0.02
            done
            printf 'encoder rejected matte\n' >&2
            exit 1
        fi
        printf '%s\n' "$last" "$PPID" "$$" > "$HOME/matte-started"
        /bin/ps -axo pid=,ppid=,comm= | /usr/bin/awk -v p="$PPID" '$2 == p && $3 ~ /\/matte-[[:xdigit:]]+$/ {print $1}' >> "$HOME/matte-started"
        exec /bin/sleep 30
        ;;
esac
exec "$PLASTIC_REAL_FFMPEG" "$@"
"#);
        let path = std::env::join_paths(std::iter::once(s.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
        let call = || request(1, "matte_media", json!({"project":"./draft.plastic", "media":"source", "out":output, "force":true}));
        // HOME is the scratch dir, so the Vision helper is compiled fresh here. Build it outside the timed
        // calls; it must then be reused from the user cache dir even though each MCP call gets a new TMPDIR.
        let warm = mcp_script(&mut s.cli(), &[request(1, "matte_media", json!({"project":"./draft.plastic", "media":"source", "out":"warm.mkv"}))]);
        assert_eq!(warm[0]["result"]["isError"], false, "{}", warm[0]);
        fs::remove_file(s.path("warm.mkv")).unwrap();
        let compiler = executable(&s, "bin/swiftc", "#!/bin/sh\nprintf 'unexpected rebuild\\n' >&2\nexit 7\n");
        let replies = mcp_script(s.cli().env("PATH", &path).env("PLASTIC_REAL_FFMPEG", &real_ffmpeg)
            .env("PLASTIC_MCP_TIMEOUT_SECS", "5"), &[call()]);
        fs::remove_file(&compiler).unwrap();
        assert_eq!(replies[0]["result"]["isError"], true);
        assert!(replies[0]["result"]["content"][0]["text"].as_str().unwrap().contains("timed out after 5s"), "{}", replies[0]);
        let marker = fs::read_to_string(s.path("matte-started")).unwrap_or_else(|e| panic!("{e}: {replies:?}"));
        let mut observed = marker.lines();
        let partial = std::path::Path::new(observed.next().unwrap());
        assert!(!s.0.join(partial).exists(), "matte partial survived: {partial:?}");
        let pids: Vec<_> = observed.collect();
        assert_eq!(pids.len(), 3, "expected worker, encoder and Vision helper: {marker}");
        for pid in pids {
            let status = Command::new("/bin/ps").args(["-p", pid, "-o", "pid="]).output().unwrap();
            assert!(status.stdout.is_empty(), "matte process {pid} survived cancellation");
        }
        assert_eq!(fs::read_to_string(&destination).unwrap(), sentinel);
        assert_eq!(fs::read_dir(s.path("deliveries")).unwrap().count(), 1);
        assert!(!fs::read_dir(&s.0).unwrap().any(|e| {
            let name = e.unwrap().file_name();
            let name = name.to_string_lossy();
            name.starts_with("plastic-cli-") || name.starts_with("plastic-matte")
        }));
        if !absolute {
            // Force a rebuild through the stalled fake, so Vision really hangs while the encoder fails.
            let helper = fs::read_dir(s.path("Library/Caches/plastic/matte")).unwrap().map(|e| e.unwrap().path())
                .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("matte-"))
                .expect("compiled matte helper");
            let real_helper = helper.with_extension("real");
            fs::rename(&helper, &real_helper).unwrap();
            executable(&s, "bin/swiftc", r#"#!/bin/sh
set -eu
for last do :; done
/bin/cp "$HOME/stalled-vision" "$last"
"#);
            executable(&s, "stalled-vision", "#!/bin/sh\nprintf '%s\\n' \"$$\" > \"$HOME/vision-started\"\nexec /bin/sleep 30\n");
            let failed = mcp_script(s.cli().env("PATH", &path).env("PLASTIC_REAL_FFMPEG", &real_ffmpeg)
                // The encoder fails at once while Vision hangs for 30 s; a 10 s deadline leaves room for the
                // failure to arrive first under machine load and still bounds a hung helper.
                .env("PLASTIC_FAIL_MATTE", "1").env("PLASTIC_MCP_TIMEOUT_SECS", "10"), &[call()]);
            let error = failed[0]["result"]["content"][0]["text"].as_str().unwrap();
            assert!(error.contains("encoder rejected matte"), "{error}");
            let pid = fs::read_to_string(s.path("vision-started")).unwrap();
            let status = Command::new("/bin/ps").args(["-p", pid.trim(), "-o", "pid="]).output().unwrap();
            assert!(status.stdout.is_empty(), "stalled Vision helper {pid} survived encoder failure");
            assert_eq!(fs::read_to_string(&destination).unwrap(), sentinel);
            assert_eq!(fs::read_dir(s.path("deliveries")).unwrap().count(), 1);
            fs::remove_file(s.path("bin/swiftc")).unwrap();
            fs::rename(&real_helper, &helper).unwrap();
        }
        let retry = mcp_script(&mut s.cli(), &[call()]);
        assert_eq!(retry[0]["result"]["isError"], false, "{}", retry[0]);
        let report: Value = serde_json::from_str(retry[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["out"], output);
        assert_eq!(plastic_media::probe::pts_index(&destination).unwrap().len(), 18);
        assert_eq!(fs::read_dir(s.path("deliveries")).unwrap().count(), 1);
    }
}

#[test]
fn audio_sync_recovers_offset_and_drift_and_retimes_the_second_recording() {
    let s = Scratch::new();
    let ffmpeg = |args: &[&str]| {
        passed(Command::new("ffmpeg").current_dir(&s.0)
            .args(["-nostdin", "-v", "error"]).args(args).output().unwrap());
    };
    ffmpeg(&["-f", "lavfi", "-i", "anoisesrc=color=white:amplitude=1:sample_rate=48000:duration=75:seed=132",
        "-af", "lowpass=f=1300,aeval=val(0)*(0.4+0.2*sin(3*t*t)+0.18*sin(t*11+2*cos(t*17)))",
        "-c:a", "pcm_s24le", "a.wav"]);
    ffmpeg(&["-i", "a.wav", "-f", "lavfi", "-i", "anoisesrc=amplitude=0.02:sample_rate=48000:seed=52",
        "-filter_complex", "[0:a]asetrate=47996,aresample=48000,adelay=1373[shift];[shift][1:a]amix=inputs=2:duration=first:normalize=0,aresample=44100,pan=stereo|c0=c0|c1=-1*c0",
        "-c:a", "pcm_s24le", "b.wav"]);
    let project = "./draft.plastic";
    let dir = s.path("draft.plastic");
    json_cli(s.cli().args(["project", "create", "draft", "--out", project]));
    json_cli(s.cli().args(["media", "add", project, "a.wav", "--id", "a"]));
    json_cli(s.cli().args(["media", "add", project, "b.wav", "--id", "b"]));
    s.write("sync.tsx", r#"export default (
      <timeline aspect="16:9">
        <track kind="audio" name="Reference">
          <audio id="reference" src="a" start={10} end={75} in={3} />
        </track>
        <track kind="audio" name="Other">
          <audio id="other" src="b" start={0} end={62} in={4} />
        </track>
      </timeline>
    );"#);
    json_cli(s.cli().args(["source", "apply", project, "sync.tsx"]));
    let before = fs::read(dir.join("project.json")).unwrap();
    let measured = json_cli(s.cli().args(["audio", "sync", project, "a", "b"]));
    let expected_ppm = (48_000.0 / 47_996.0 - 1.0) * 1e6;
    assert!((measured["offset_seconds"].as_f64().unwrap() - 1.373).abs() < 1.0/30.0, "{measured}");
    assert!((measured["drift_ppm"].as_f64().unwrap() - expected_ppm).abs() < 10.0, "{measured}");
    assert!(measured["confidence"].as_f64().unwrap() > 0.7, "{measured}");
    let swapped = json_cli(s.cli().args(["audio", "sync", project, "b", "a"]));
    assert!((swapped["offset_seconds"].as_f64().unwrap() + 1.373).abs() < 1.0/30.0, "{swapped}");
    assert!((swapped["drift_ppm"].as_f64().unwrap() + expected_ppm).abs() < 10.0, "{swapped}");
    ffmpeg(&["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=8", "silent.wav"]);
    ffmpeg(&["-i", "a.wav", "-t", "8", "head.wav"]);
    ffmpeg(&["-ss", "7.5", "-i", "a.wav", "-t", "8", "tail.wav"]);
    for (a, b) in [("a", "silent.wav"), ("head.wav", "tail.wav")] {
        let output = s.cli().args(["audio", "sync", project, a, b]).output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("unambiguous audio matches"));
    }
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), before);
    let replies = mcp_script(&mut s.cli(), &[request(1, "sync_audio", json!({"project": project, "mediaA":"a", "mediaB":"b", "apply":true}))]);
    assert_eq!(replies[0]["result"]["isError"], false, "{}", replies[0]);
    let report: Value = serde_json::from_str(replies[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["items"], json!(["other"]));
    let p = plastic_core::model::Project::load(&dir).unwrap();
    let item = |id| p.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == id).unwrap();
    assert_eq!(item("reference").start.secs(), 10.0);
    let b = item("other");
    assert!((b.start.secs() - 9.626_8).abs() < 1.0/30.0, "{}", b.start.secs());
    assert!((b.end.secs() - 71.621_6).abs() < 1.0/30.0, "{}", b.end.secs());
    let plastic_core::model::Content::Audio { src_in, speed, .. } = &b.content else { panic!("expected audio") };
    assert_eq!(src_in.secs(), 4.0);
    assert_eq!(speed.source_end.unwrap().secs(), 66.0);
    assert!(((f64::from(speed.rate) - 1.0) * 1e6 - expected_ppm).abs() < 10.0);
    let history = json_cli(s.cli().args(["history", project]));
    assert_eq!(history["revisions"][0]["label"], "audio sync");
    json_cli(s.cli().args(["undo", project, &history["revisions"][0]["rev"].to_string()]));
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), before);

    ffmpeg(&["-f", "lavfi", "-i", "color=s=32x32:r=10:d=77", "-i", "b.wav",
        "-c:v", "libx264", "-c:a", "copy", "b.mov"]);
    json_cli(s.cli().args(["media", "add", project, "b.mov", "--id", "camera"]));
    s.write("camera.tsx", r#"export default (
      <timeline aspect="16:9">
        <track kind="audio" name="Reference">
          <audio id="reference" src="a" start={10} end={75} in={3} />
        </track>
        <track kind="video" name="Camera">
          <clip id="picture" src="camera" start={0} end={62} in={4} volume={100} />
        </track>
      </timeline>
    );"#);
    json_cli(s.cli().args(["source", "apply", project, "camera.tsx"]));
    json_cli(s.cli().args(["audio", "compress", project, "camera", "--replace"]));
    let linked = json_cli(s.cli().args(["audio", "sync", project, "a", "camera-compressed", "--apply"]));
    assert_eq!(linked["items"], json!(["picture"]));
    let p = plastic_core::model::Project::load(&dir).unwrap();
    let picture = p.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == "picture").unwrap();
    let segments = plastic_core::plan::audio_segments(&p);
    assert_eq!(segments.len(), 2);
    let sound = segments.iter().find(|s| s.media == "camera-compressed").unwrap();
    let sr = p.canvas.sample_rate;
    assert_eq!((sound.dst_start, sound.dst_end), (picture.start.sample_ceil(sr), picture.end.sample_ceil(sr)));
    assert!((sound.src_start as i64 - i64::from(sr) * 4).abs() <= 1);
    assert!(((f64::from(sound.rate) - 1.0) * 1e6 - expected_ppm).abs() < 10.0);
    s.write("move.json", r#"[{"op":"move","item":"picture","start":"11s"}]"#);
    json_cli(s.cli().args(["edit", project, "--ops", "move.json"]));
    let moved = plastic_core::model::Project::load(&dir).unwrap();
    let moved_audio = plastic_core::plan::audio_segments(&moved);
    let sound = moved_audio.iter().find(|seg| seg.media == "camera-compressed").unwrap();
    assert_eq!(sound.dst_start, u64::from(sr) * 11);
}

#[test]
fn override_transcript_does_not_follow_other_sound_from_the_same_picture() {
    let s = Scratch::new();
    passed(Command::new("ffmpeg").current_dir(&s.0)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=32x32:r=30:d=3",
            "-f", "lavfi", "-i", "sine=f=440:d=3", "-c:v", "libx264", "-c:a", "pcm_s16le", "camera.mov"])
        .output().unwrap());
    passed(Command::new("ffmpeg").current_dir(&s.0)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "sine=f=880:d=3", "voice.wav"])
        .output().unwrap());
    let project = "./draft.plastic";
    json_cli(s.cli().args(["new", "camera.mov", "--out", project]));
    json_cli(s.cli().args(["media", "add", project, "voice.wav", "--id", "voice"]));
    s.write("voice.tsx", r#"<timeline><track id="Video" kind="video" name="Video">
        <clip id="replaced" src="source" audioSrc="voice" start={0} end={1} />
        <clip id="native" src="source" start={1} end={2} />
    </track></timeline>"#);
    json_cli(s.cli().args(["source", "apply", project, "voice.tsx"]));
    executable(&s, "bin/whisper-cli", r#"#!/bin/bash
set -euo pipefail
while [ "$1" != -of ]; do shift; done
printf '{"transcription":[{"text":"%s","offsets":{"from":250,"to":500}}]}\n' \
    "${PLASTIC_TEST_RECOGNIZED_WORD:-replacement}" > "$2.json"
"#);
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    json_cli(s.cli().env("PATH", &path).args(["transcribe", project]));
    let words: Value = serde_json::from_slice(&fs::read(s.path("draft.plastic/transcript.json")).unwrap()).unwrap();
    assert_eq!(words[0]["media"], "voice");
    let search_for = |word| json_cli(s.cli().args(["audio", "search", project, word]));
    let search = || search_for("replacement");
    assert_eq!(search()["timeline"], json!([{"start":0.25,"end":0.5,"text":"replacement"}]));
    // Caption generation fills the native clip's missing transcript with its own words.
    let captions = json_cli(s.cli().env("PATH", &path).env("PLASTIC_TEST_RECOGNIZED_WORD", "native")
        .args(["audio", "captions", project, "--apply"]));
    assert_eq!(captions["caption_lines"], 2);
    assert_eq!(search()["timeline"], json!([{"start":0.25,"end":0.5,"text":"replacement"}]));
    assert_eq!(search_for("native")["timeline"], json!([{"start":1.25,"end":1.5,"text":"native"}]));
    let saved = plastic_core::model::Project::load(&s.path("draft.plastic")).unwrap();
    let captions: Vec<_> = saved.tracks.iter().flat_map(|track| &track.items)
        .filter_map(|item| match &item.content {
            plastic_core::model::Content::Caption { text, .. } => Some((item.start.secs(), text.as_str())),
            _ => None,
        }).collect();
    assert_eq!(captions, [(0.25, "replacement"), (1.25, "native")]);

    // Process the currently audible media, not the picture. Its words stay
    // attached without becoming words for the audible native copy.
    let cleaned = json_cli(s.cli().args(["audio", "clean", project, "voice", "--replace"]));
    assert_eq!(cleaned["items_switched"], 1);
    assert_eq!(search()["timeline"], json!([{"start":0.25,"end":0.5,"text":"replacement"}]));
    let compressed = json_cli(s.cli().args(["audio", "compress", project, "voice-clean", "--replace"]));
    assert_eq!(compressed["items_switched"], 1);
    assert_eq!(search()["timeline"], json!([{"start":0.25,"end":0.5,"text":"replacement"}]));
    let replacement = compressed["media"].as_str().unwrap();
    json_cli(s.cli().args(["media", "relink", project, replacement, "voice.wav"]));
    assert_eq!(search()["timeline"], json!([]));

    // The separation engine is a sidecar. Stub it to return an aligned copy
    // without installing models; the CLI still places and resolves the stem.
    let separator = "Library/Application Support/plastic/separation/venv";
    s.write(&format!("{separator}/installed-requirements.txt"), include_str!("../../../tools/separate/requirements.txt"));
    executable(&s, &format!("{separator}/bin/python"), r#"#!/bin/sh
set -eu
if [ "$3" = setup ]; then exit 0; fi
test "$3" = run && test "$6" = deecho
/bin/cp "$4" "$5/cleaned.wav"
printf '{"cleaned":"%s/cleaned.wav"}\n' "$5"
"#);
    json_cli(s.cli().args(["audio", "separate", "--setup"]));
    let placed = json_cli(s.cli().args(["audio", "separate", project, replacement, "--mode", "deecho", "--place"]));
    assert_eq!(placed["clips_placed"], 1);
    let dir = s.path("draft.plastic");
    let p = plastic_core::model::Project::load(&dir).unwrap();
    let segments = plastic_core::plan::audio_segments(&p);
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].media, format!("{replacement}-deecho"));
    assert_eq!(segments[1].media, "source");
    json_cli(s.cli().env("PATH", &path).args(["audio", "transcribe", project, "source", "--format", "json", "--timeline"]));
    assert_eq!(search()["timeline"], json!([{"start":1.25,"end":1.5,"text":"replacement"}]));
}

#[test]
fn override_drives_mix_analysis_and_copies_with_the_project() {
    use plastic_core::{model::Project, plan::audio_segments};

    let s = Scratch::new();
    passed(Command::new("ffmpeg").current_dir(&s.0)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=32x32:r=30:d=3",
            "-f", "lavfi", "-i", "sine=f=440:d=3", "-c:v", "libx264", "-c:a", "pcm_s16le", "camera.mov"])
        .output().unwrap());
    passed(Command::new("ffmpeg").current_dir(&s.0)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
            r"aevalsrc=0.6*sin(2*PI*880*t)*not(between(t\,1\,2)):s=48000:d=3", "voice.wav"])
        .output().unwrap());
    let project = "./draft.plastic";
    json_cli(s.cli().args(["new", "camera.mov", "--out", project]));
    let loudness = || json_cli(s.cli().args(["audio", "loudness", project]));
    let native = loudness()["integrated_lufs"].as_f64().unwrap();
    json_cli(s.cli().args(["media", "add", project, "voice.wav", "--id", "voice"]));
    s.write("voice.tsx", r#"<timeline><track id="Video" kind="video" name="Video" solo>
        <clip id="clip" src="source" audioSrc="voice" start={0} end={3} />
    </track><track id="other" kind="video" name="Not soloed">
        <clip id="other-native" src="source" start={0} end={3} />
    </track></timeline>"#);
    json_cli(s.cli().args(["source", "apply", project, "voice.tsx"]));
    let mix = loudness();
    assert!(mix["integrated_lufs"].as_f64().unwrap() > native + 8.0, "{mix}");
    let silence = json_cli(s.cli().args(["audio", "silence", project, "voice"]));
    let jumpcut = json_cli(s.cli().args(["jumpcut", project, "--dry-run"]));
    assert_eq!(jumpcut["cuts"].as_array().unwrap().len(), 1);
    for field in ["from", "to"] {
        let cut = jumpcut["cuts"][0][field].as_f64().unwrap();
        let detected = silence["cuts"][0][field].as_f64().unwrap();
        assert!((cut - detected).abs() < 0.01, "{jumpcut}, {silence}");
    }
    let normalized = json_cli(s.cli().args(["audio", "normalize", project, "--target", "-24"]));
    assert_eq!(normalized["before"], mix);
    assert!((normalized["after"]["integrated_lufs"].as_f64().unwrap() + 24.0).abs() < 1.0, "{normalized}");
    let saved = Project::load(&s.path("draft.plastic")).unwrap();
    assert_eq!(saved.tracks[1].items[0].content.sound().unwrap().2.volume, 100);

    json_cli(s.cli().args(["package", project, "--out", "package.plastic"]));
    json_cli(s.cli().args(["project", "save-as", project, "copy.plastic"]));
    let bytes = fs::read(s.path("voice.wav")).unwrap();
    fs::remove_file(s.path("voice.wav")).unwrap();
    for name in ["package.plastic", "copy.plastic"] {
        let dir = s.path(name);
        let p = Project::load(&dir).unwrap();
        assert_eq!(audio_segments(&p)[0].media, "voice");
        let media = p.media_path(&dir, "voice").unwrap();
        assert!(media.starts_with(&dir));
        assert_eq!(fs::read(media).unwrap(), bytes);
    }
}

#[test]
fn compressed_voice_replaces_video_sound_and_limits_the_export() {
    let s = Scratch::new();
    let video = s.path("voice.mov");
    passed(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=96x64:r=30:d=4",
            "-f", "lavfi", "-i",
            r"aevalsrc=sin(2*PI*650*t)*(0.10+0.89*lt(mod(t\,1.1)\,0.006)):s=48000:d=4",
            "-c:v", "libx264", "-c:a", "pcm_s24le"])
        .arg(&video).output().unwrap());
    let original = fs::read(&video).unwrap();
    let project = "./draft.plastic";
    json_cli(s.cli().args(["new", "voice.mov", "--out", project]));
    let render = |file| {
        json_cli(s.cli().args(["render", project, "--out", file, "--codec", "pro_res"]));
    };
    render("before.mov");
    let real_ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|path| path.join("ffmpeg")).find(|path| path.is_file()).unwrap();
    executable(&s, "bin/ffmpeg", r#"#!/bin/sh
set -eu
test "$1" = -nostdin
for arg do
    case "$arg" in
        *alimiter=*) printf '%s\n' started > "$HOME/compression-started"; exec /bin/sleep 30 ;;
    esac
done
exec "$PLASTIC_REAL_FFMPEG" "$@"
"#);
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let before = fs::read(s.path("draft.plastic/project.json")).unwrap();
    let call = |id| request(id, "compress_audio", json!({"project":project, "media":"source", "replace":true, "ceiling":-6.0}));
    let halted = mcp_script(s.cli().env("PATH", path).env("PLASTIC_REAL_FFMPEG", real_ffmpeg)
        .env("PLASTIC_MCP_TIMEOUT_SECS", "2"), &[call(1)]);
    assert!(s.path("compression-started").is_file());
    assert_eq!(halted[0]["result"]["isError"], true);
    assert!(halted[0]["result"]["content"][0]["text"].as_str().unwrap().contains("timed out after 2s"));
    assert_eq!(fs::read(s.path("draft.plastic/project.json")).unwrap(), before);
    assert!(!s.path("draft.plastic/media").exists());
    let replies = mcp_script(&mut s.cli(), &[call(2)]);
    let reply = &replies[0]["result"];
    assert_eq!(reply["isError"], false, "{reply}");
    let report: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["items_switched"], 1);
    let retry = s.cli().args(["audio", "compress", project, "source", "--replace"]).output().unwrap();
    assert!(!retry.status.success());
    assert!(String::from_utf8_lossy(&retry.stderr).contains("no timeline items use this source's sound"));
    assert_eq!(fs::read_dir(s.path("draft.plastic/media")).unwrap().count(), 1);
    assert_eq!(fs::read(&video).unwrap(), original);
    let p = plastic_core::model::Project::load(&s.path("draft.plastic")).unwrap();
    let plan = plastic_core::plan::audio_segments_with_solo(&p);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].media, "source-compressed");
    assert_eq!((plan[0].dst_start, plan[0].dst_end), (0, 192_000));
    render("after.mov");
    let stats = |file| {
        let path = s.path(file);
        let peak = plastic_media::loudness::loudness(&path, None).unwrap().true_peak_dbtp;
        let rms = plastic_media::loudness::levels(&path, None, 1).unwrap()[0];
        (peak, rms)
    };
    let (peak_before, rms_before) = stats("before.mov");
    let (peak_after, rms_after) = stats("after.mov");
    assert!(peak_before > -1.0 && (-15.0..=-6.0).contains(&peak_after), "{peak_before}, {peak_after}");
    assert!(peak_after - rms_after < peak_before - rms_before - 3.0,
        "crest factor: {} → {}", peak_before - rms_before, peak_after - rms_after);
}

#[test]
fn replacement_voice_follows_cli_edits_in_the_cli_and_mcp_mix() {
    use plastic_core::{model::Project, plan::audio_segments};

    let s = Scratch::new();
    passed(Command::new("ffmpeg").current_dir(&s.0)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=96x64:r=30:d=7",
            "-f", "lavfi", "-i", "aevalsrc=0.35*sin(2*PI*650*t):s=48000:d=7",
            "-c:v", "libx264", "-c:a", "pcm_s16le", "voice.mov"]).output().unwrap());
    let project = "./draft.plastic";
    json_cli(s.cli().args(["new", "voice.mov", "--out", project]));
    s.write("trim.tsx", r#"<timeline><track id="Video" kind="video" name="Video">
        <clip id="voice" src="source" start={1} end={5} in={1} />
    </track></timeline>"#);
    json_cli(s.cli().args(["source", "apply", project, "trim.tsx"]));
    let compressed = json_cli(s.cli().args(["audio", "compress", project, "source", "--replace", "--ceiling", "-20"]));
    assert_eq!(compressed["items_switched"], 1);

    let call = |name, args| {
        let replies = mcp_script(&mut s.cli(), &[request(1, name, args)]);
        let reply = &replies[0]["result"];
        assert_eq!(reply["isError"], false, "{reply}");
        reply["content"][0]["text"].as_str().unwrap().to_owned()
    };
    let mcp_json = |name, args| serde_json::from_str::<Value>(&call(name, args)).unwrap();
    let check_mix = |expected: &[(u64, u64, u64)]| {
        // One bin per 30 fps frame. Check both quiet gaps and the level of the
        // limited waveform, so neither detached nor native sound can pass.
        let points = expected.last().unwrap().1;
        let cli = json_cli(s.cli().args(["audio", "levels", project, "--points", &points.to_string()]));
        let mcp = mcp_json("waveform_levels", json!({"project":project, "points":points}));
        assert_eq!(mcp, cli);
        let bins = cli["dbfs"].as_array().unwrap();
        assert_eq!(bins.len(), points as usize);
        for (frame, level) in bins.iter().enumerate() {
            let frame = frame as u64;
            let level = level.as_f64().unwrap();
            if expected.iter().any(|&(a, b, _)| a < frame && frame + 1 < b) {
                assert!((-31.0..-20.0).contains(&level), "voice at frame {frame}: {level}");
            } else if !expected.iter().any(|&(a, b, _)| a.saturating_sub(1) <= frame && frame <= b) {
                assert!(level < -85.0, "sound outside the edit at frame {frame}: {level}");
            }
        }
        let project = Project::load(&s.path("draft.plastic")).unwrap();
        let audio = audio_segments(&project);
        assert_eq!(audio.len(), expected.len());
        for (segment, &(start, end, source)) in audio.iter().zip(expected) {
            assert_eq!(segment.media, "source-compressed");
            assert_eq!((segment.dst_start, segment.dst_end, segment.src_start),
                (start * 1_600, end * 1_600, source * 1_600));
        }
    };
    let edit = |op: Value| {
        s.write("edit.json", &json!([op]).to_string());
        json_cli(s.cli().args(["edit", project, "--ops", "edit.json"]))
    };
    check_mix(&[(30, 150, 30)]);
    edit(json!({"op":"move","item":"voice","start":"2s"}));
    check_mix(&[(60, 180, 30)]);
    let split = edit(json!({"op":"split","item":"voice","at":"4s"}));
    let right = split["selected"][0].as_str().unwrap();
    check_mix(&[(60, 120, 30), (120, 180, 90)]);
    edit(json!({"op":"trim_start","item":right,"start":"4.5s"}));
    check_mix(&[(60, 120, 30), (135, 180, 105)]);
    edit(json!({"op":"ripple_delete","ranges":[["0s","0.5s"]]}));
    check_mix(&[(45, 105, 30), (120, 165, 105)]);
    mcp_json("undo_timeline", json!({"project":project}));
    check_mix(&[(60, 120, 30), (135, 180, 105)]);

    let printed = call("print_timeline", json!({"project":project}));
    assert_eq!(printed.matches(r#"audioSrc="source-compressed""#).count(), 2);
    let before = fs::read(s.path("draft.plastic/project.json")).unwrap();
    s.write("roundtrip.tsx", &printed);
    json_cli(s.cli().args(["source", "apply", project, "roundtrip.tsx"]));
    assert_eq!(fs::read(s.path("draft.plastic/project.json")).unwrap(), before);
    let apply = |source| mcp_json("apply_timeline", json!({"project":project, "source":source}));
    let cleared = printed.replace(r#" audioSrc="source-compressed""#, "");
    assert_eq!(apply(&cleared)["conflicts"], json!([]));
    let native = json_cli(s.cli().args(["audio", "levels", project, "--from", "2.1", "--to", "2.2", "--points", "1"]));
    assert!(native["dbfs"][0].as_f64().unwrap() > -17.0, "{native}");
    // A fresh revision is needed after clearing the override.
    let current = call("print_timeline", json!({"project":project}));
    let current_rev = current.lines().find(|line| line.starts_with("// plastic:rev ")).unwrap();
    let restored = printed.lines().map(|line| if line.starts_with("// plastic:rev ") { current_rev } else { line })
        .collect::<Vec<_>>().join("\n");
    assert_eq!(apply(&restored)["conflicts"], json!([]));
    check_mix(&[(60, 120, 30), (135, 180, 105)]);

    let usage = json_cli(s.cli().args(["media", "ls", project]));
    assert_eq!(usage["media"].as_array().unwrap().iter().find(|m| m["id"] == "source-compressed").unwrap()["items"], 2);
    let rm = s.cli().args(["media", "rm", project, "source-compressed"]).output().unwrap();
    assert!(!rm.status.success());
    assert!(String::from_utf8_lossy(&rm.stderr).contains("used by item voice"));
    fs::remove_file(s.path("draft.plastic/media/source-compressed.wav")).unwrap();
    let verified = mcp_json("verify", json!({"project":project}));
    assert_eq!(verified["ok"], false);
    assert!(verified["findings"].as_array().unwrap().iter().any(|f| f["item"] == "voice"
        && f["message"].as_str().unwrap().contains("missing media source-compressed")));
    fs::create_dir(s.path("draft.plastic/media/source-compressed.wav")).unwrap();
    let verified = mcp_json("verify", json!({"project":project}));
    assert_eq!(verified["ok"], false, "a directory cannot supply replacement audio: {verified}");
}

#[test]
fn compression_keeps_video_trim_and_export_uses_the_editor_solo_mix() {
    use plastic_core::model::{Content, Project};

    let s = Scratch::new();
    passed(Command::new("ffmpeg").current_dir(&s.0)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=96x64:r=30:d=4",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2",
            "-c:v", "libx264", "-c:a", "pcm_s16le", "source.mov"]).output().unwrap());
    passed(Command::new("ffmpeg").current_dir(&s.0)
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "aevalsrc=0.9*sin(2*PI*300*t):s=48000:d=4",
            "other.wav"]).output().unwrap());
    let project = "./draft.plastic";
    json_cli(s.cli().args(["new", "source.mov", "--out", project]));
    json_cli(s.cli().args(["media", "add", project, "other.wav", "--id", "other"]));
    s.write("solo.tsx", r#"export default (
      <timeline aspect="16:9">
        <track kind="video" name="Camera" solo>
          <clip id="camera" src="source" start={0} end={3.5} in={0.5} out={4} volume={100} audioFadeOut={{ duration: 0.75 }} />
        </track>
        <track kind="audio" name="Other">
          <audio id="other" src="other" start={0} end={3.5} />
        </track>
      </timeline>
    );"#);
    json_cli(s.cli().args(["source", "apply", project, "solo.tsx"]));
    let dir = s.path("draft.plastic");
    let before = Project::load(&dir).unwrap();
    let original = before.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == "camera").unwrap();
    let Content::Video { src_in, audio: Some(gain), speed, .. } = &original.content else { panic!("expected source audio") };
    json_cli(s.cli().args(["audio", "compress", project, "source", "--replace"]));
    let after = Project::load(&dir).unwrap();
    assert_eq!(after.item_count(), before.item_count());
    let item = after.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == "camera").unwrap();
    assert_eq!((item.start, item.end), (original.start, original.end));
    assert_eq!(item.content.media(), Some("source"));
    assert_eq!(item.content.sound(), Some(("source-compressed", *src_in, *gain, *speed)));
    let solo = plastic_core::plan::audio_segments_with_solo(&after);
    assert_eq!(solo.iter().map(|seg| seg.media.as_str()).collect::<Vec<_>>(), ["source-compressed"]);
    json_cli(s.cli().args(["export", project, "solo.mov"]));
    let level = plastic_media::loudness::levels(&s.path("solo.mov"), Some((2.0, 3.0)), 1).unwrap();
    assert_eq!(level, [-96.0], "non-solo sound leaked into the export");
    json_cli(s.cli().args(["preview", project, "--from", "2", "--to", "3", "--out", "solo-preview.mp4"]));
    let level = plastic_media::loudness::levels(&s.path("solo-preview.mp4"), None, 1).unwrap();
    assert_eq!(level, [-96.0], "non-solo sound leaked into the preview");

    executable(&s, "bin/whisper-cli", r#"#!/bin/sh
set -eu
while [ "$1" != -of ]; do shift; done
printf '%s\n' '{"transcription":[{"text":"hello","offsets":{"from":750,"to":1000}}]}' > "$2.json"
"#);
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let native = json_cli(s.cli().env("PATH", &path)
        .args(["audio", "transcribe", project, "source", "--format", "json", "--timeline"]));
    assert_eq!(native["words"], json!([]));
    let source = json_cli(s.cli().env("PATH", &path)
        .args(["audio", "transcribe", project, "source-compressed", "--format", "json", "--timeline"]));
    assert_eq!(source["words"], json!([{"text":"hello", "start":0.25, "end":0.5}]));
    json_cli(s.cli().env("PATH", &path).args(["transcribe", project]));
    let words: Value = serde_json::from_slice(&fs::read(dir.join("transcript.json")).unwrap()).unwrap();
    assert_eq!(words[0]["media"], "source-compressed");
    assert_eq!(words[0]["src"], json!([1.25, 1.5]));
    let captions = json_cli(s.cli().args(["audio", "captions", project, "--apply"]));
    assert_eq!(captions["caption_lines"], 1);
    let p = Project::load(&dir).unwrap();
    let caption = p.tracks.iter().flat_map(|t| &t.items).find(|i| matches!(i.content, Content::Caption { .. })).unwrap();
    assert_eq!(caption.start.secs(), 0.75);
}

#[test]
fn caption_presets_build_and_reuse_a_bound_matte_that_occludes_text_in_look() {
    let s = Scratch::new();
    let source = s.path("camera.mp4");
    let mask = s.path("mask.gray");
    let (width, height) = (320, 180);
    let project = "./draft.plastic";
    passed(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=0x234567:s=320x180:r=30:d=2", "-c:v", "libx264"])
        .arg(&source).output().unwrap());
    json_cli(s.cli().args(["new", "camera.mp4", "--out", project]));
    let look = |out| {
        let result = json_cli(s.cli().args(["look", project, "--at", "0.5", "--out", out]));
        let path = s.path(result["frames"][0]["frame"].as_str().unwrap());
        let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap())).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (width as u32, height as u32, png::ColorType::Rgba));
        data
    };
    let bare = look("bare");
    let ops = json!([
        {"op":"insert", "track":"Captions", "item":{
            "id":"seed", "name":"Seed caption", "start":0, "end":705600000, "type":"caption",
            "text":"OCCLUSION", "style":{"preset":"poster-stack","highlight":""},
            "words":[{"text":"OCCLUSION","start":0,"end":705600000}]
        }},
        {"op":"insert", "track":"Captions", "item":{
            "id":"second", "name":"Second caption", "start":846720000, "end":1270080000, "type":"caption",
            "text":"AGAIN", "style":{"preset":"poster-stack","highlight":""},
            "words":[{"text":"AGAIN","start":0,"end":423360000}]
        }}
    ]);
    s.write("seed.json", &ops.to_string());
    json_cli(s.cli().args(["edit", project, "--ops", "seed.json"]));
    let front = look("front");

    // Stub only the Vision helper with a known left-half mask. The command must
    // still render and bind the timed matte, and the real renderer must use it.
    fs::write(&mask, (0..width * height).map(|n| if n % width < width / 2 { 255 } else { 0 }).collect::<Vec<u8>>()).unwrap();
    let vision = executable(&s, "fixture-vision", r#"#!/bin/sh
set -eu
if [ "${PLASTIC_BLOCK_MATTE:-}" = 1 ]; then
    printf '%s\n' started > "$HOME/matte-started"
    exec /bin/sleep 30
fi
count=$(/usr/bin/awk -v a="$2" -v b="$3" 'BEGIN { print int((b-a)*30+0.5) }')
n=0
while [ "$n" -lt "$count" ]; do
    /bin/cat "$PLASTIC_TEST_MASK"
    n=$((n+1))
done
printf 'first %s frames %s\n' "$2" "$count" >&2
"#);
    executable(&s, "bin/swiftc", r#"#!/bin/sh
set -eu
for last do :; done
/bin/cp "$PLASTIC_TEST_VISION" "$last"
"#);
    let path = std::env::join_paths(std::iter::once(s.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let cli = || {
        let mut command = s.cli();
        command.env("PATH", &path).env("PLASTIC_TEST_MASK", &mask).env("PLASTIC_TEST_VISION", &vision);
        command
    };
    let request_caption = |i, preset, apply| request(i, "caption_from_transcript",
        json!({"project":project,"preset":preset,"apply":apply,"wordsPerCaption":1}));
    let before = fs::read(s.path("draft.plastic/project.json")).unwrap();
    // The helper blocks for 30 s, so a deadline with room for matte setup under load still proves the timeout.
    let replies = mcp_script(cli().env("PLASTIC_BLOCK_MATTE", "1").env("PLASTIC_MCP_TIMEOUT_SECS", "8"),
        &[request_caption(1, "poster-stack", true)]);
    assert!(s.path("matte-started").is_file());
    assert_eq!(replies[0]["result"]["isError"], true);
    assert!(replies[0]["result"]["content"][0]["text"].as_str().unwrap().contains("timed out after 8s"));
    assert_eq!(fs::read(s.path("draft.plastic/project.json")).unwrap(), before);
    assert!(!s.path("draft.plastic/mattes").exists());
    let reports = mcp_script(&mut cli(), &[
        request_caption(1, "poster-stack", false),
        request_caption(2, "poster-stack", true),
        request_caption(3, "behind-subject", true),
        request_caption(4, "poster-stack", true),
    ]);
    let report = |i: usize| {
        let reply = &reports[i]["result"];
        assert_eq!(reply["isError"], false, "{reply}");
        serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let dry_run = &reports[0]["result"];
    assert_eq!(dry_run["isError"], false, "{dry_run}");
    assert!(dry_run["content"][0]["text"].as_str().unwrap().contains("captionComposition="));
    assert_eq!(report(1)["mattes"].as_array().unwrap().len(), 1);
    assert_eq!(report(1)["caption_lines"], 2);
    assert_eq!(report(2)["mattes"], json!([]));
    assert_eq!(report(3)["mattes"], json!([]));
    let behind = look("behind");
    let mut occluded = 0;
    let mut uncovered = 0;
    let (bare, front, behind) = (bare.as_chunks::<4>().0, front.as_chunks::<4>().0, behind.as_chunks::<4>().0);
    for (i, ((bare, front), pixel)) in bare.iter().zip(front).zip(behind).enumerate() {
        if bare == front { continue; }
        if i % width < width/2 && pixel == bare { occluded += 1; }
        if i % width >= width/2 && pixel == front { uncovered += 1; }
    }
    assert!(occluded > 100 && uncovered > 100, "occluded text pixels {occluded}, visible text pixels {uncovered}");
    assert_eq!(fs::read_dir(s.path("draft.plastic/mattes")).unwrap().count(), 1);
    let history = json_cli(s.cli().args(["history", project]));
    json_cli(s.cli().args(["undo", project, &history["revisions"][0]["rev"].to_string()]));
    let restored = plastic_core::model::Project::load(&s.path("draft.plastic")).unwrap();
    assert_eq!(restored.tracks.iter().filter(|t| t.kind == plastic_core::model::TrackKind::Caption)
        .flat_map(|t| &t.items).filter(|i| matches!(&i.content, plastic_core::model::Content::Caption { style, .. } if style.preset == "behind-subject")).count(), 2);
    let path = s.path("draft.plastic/mattes");
    fs::remove_file(fs::read_dir(&path).unwrap().next().unwrap().unwrap().path()).unwrap();
    let output = cli().args(["audio", "captions", project, "--preset", "poster-stack", "--apply", "--json"]).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("preparing 1 behind-subject matte range(s) over 1.8 source seconds"), "{stderr}");
    let result: Value = serde_json::from_slice(&passed(output)).unwrap();
    assert_eq!(result["mattes"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read_dir(path).unwrap().count(), 1);
}

#[test]
fn mcp_server_death_closes_its_tool_worker_and_children() {
    use std::time::{Duration, Instant};

    let s = Scratch::new();
    s.write("sample.wav", "fixture");
    json_cli(s.cli().args(["project", "create", "draft", "--out", "./draft.plastic"]));
    executable(&s, "bin/ffmpeg", "#!/bin/sh\nset -eu\ntest \"$1\" = -nostdin\n/bin/mkdir transcoding\n/bin/sleep 3\nprintf 'orphan' > survived\nexit 7\n");
    let mut child = s.cli().env("PATH", s.path("bin")).arg("mcp")
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().unwrap();
    writeln!(child.stdin.as_mut().unwrap(), "{}", request(1, "transcribe_media", json!({
        "project": "./draft.plastic", "media": "sample.wav"
    }))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !s.path("transcoding").is_dir() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(s.path("transcoding").is_dir(), "the fake transcode did not start");
    assert!(!output.status.success());
    assert!(!s.path("survived").exists(), "tool child survived its MCP server");
    assert!(!s.path("draft.plastic/transcript.json").exists());
}

#[test]
fn mcp_rejects_wrong_input_without_adding_media_and_handles_empty_search() {
    let s = Scratch::new();
    let path = s.path("draft.plastic");
    json_cli(
        s.cli()
            .args(["project", "create", "draft", "--out", "./draft.plastic"]),
    );
    let before = fs::read(path.join("project.json")).unwrap();
    s.write("sample.wav", "fixture");
    let replies = mcp_script(
        &mut s.cli(),
        &[
            request(
                1,
                "download_media",
                json!({"project": path, "url": "sample.wav"}),
            ),
            request(
                2,
                "add_media",
                json!({"project": path, "file": "sample.wav", "paths": []}),
            ),
            request(
                3,
                "add_media",
                json!({"project": path, "paths": ["missing.wav", "also-missing.wav"]}),
            ),
            request(
                4,
                "filmstrip",
                json!({"project": path, "media": "sample.wav", "at": []}),
            ),
            request(
                5,
                "search_transcript",
                json!({"project": path, "phrase": "not present"}),
            ),
            request(
                6,
                "process_audio",
                json!({"project": path, "media": "sample.wav", "workflow": "voice-cleanup", "replace": true}),
            ),
            request(
                7,
                "export_video",
                json!({"project": path, "out": "bad.mp4", "codec": "vp9"}),
            ),
        ],
    );
    for (index, expected) in [
        (0, "HTTP(S) or local file URL"),
        (1, "give file or paths, not both"),
        (2, "also-missing.wav"),
        (3, "at must contain at least one source second"),
        (5, "add the source to the project"),
        (6, "does not match the .mp4 container"),
    ] {
        assert_eq!(
            replies[index]["result"]["isError"], true,
            "{}",
            replies[index]
        );
        assert!(
            replies[index]["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{}",
            replies[index]
        );
    }
    assert_eq!(replies[4]["result"]["isError"], false);
    let text = replies[4]["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(text).unwrap(),
        json!({"source": [], "timeline": []})
    );
    assert_eq!(fs::read(path.join("project.json")).unwrap(), before);
    assert!(!s.path("bad.mp4").exists());
    assert_eq!(
        json_cli(s.cli().args(["docs", "agents"]))["markdown"]
            .as_str()
            .unwrap()
            .lines()
            .next(),
        Some("# Agent setup")
    );
}

#[test]
fn mcp_oversize_timeline_line_has_a_cli_fallback() {
    let s = Scratch::new();
    json_cli(s.cli().args([
        "project",
        "create",
        &"a".repeat(61_000),
        "--out",
        "./draft.plastic",
    ]));
    let arguments = json!({"project": "./draft.plastic"});
    let replies = mcp_script(
        &mut s.cli(),
        &[
            request(1, "print_timeline", arguments),
            request(
                2,
                "print_timeline",
                json!({"project": "./draft.plastic", "from": 2, "lines": 1}),
            ),
        ],
    );
    let first = &replies[0]["result"];
    assert_eq!(first["isError"], true);
    assert!(
        first["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("use plastic source print --tsx")
    );
    assert_eq!(replies[1]["result"]["isError"], false);
    assert!(
        replies[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("// Comments are not kept.")
    );
}

#[test]
fn captions_do_not_replace_an_existing_track_when_the_transcript_is_empty() {
    let s = Scratch::new();
    json_cli(
        s.cli()
            .args(["project", "create", "draft", "--out", "./draft.plastic"]),
    );
    let edit = s.write("edit.tsx", r#"<timeline><track id="Captions" kind="caption"><caption id="manual" start={0} end={1} text="Keep these captions"/></track></timeline>"#);
    json_cli(
        s.cli()
            .args(["source", "apply", "./draft.plastic"])
            .arg(edit),
    );
    let path = s.path("draft.plastic/project.json");
    let before = fs::read(&path).unwrap();
    assert!(String::from_utf8_lossy(&before).contains("Keep these captions"));
    s.write("draft.plastic/transcript.json", "[]");
    let result = s
        .cli()
        .args(["audio", "captions", "./draft.plastic", "--apply"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no timed speech for captions"));
    assert_eq!(fs::read(path).unwrap(), before);
}

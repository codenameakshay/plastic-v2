#[path = "support/n4_cli_scratch.rs"]
mod scratch;

use scratch::{Scratch, json_output};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const EDITOR: &str = "Contents/MacOS/plastic-preview";

struct Fixture {
    scratch: Scratch,
    repo: PathBuf,
    bundle: PathBuf,
    bin: PathBuf,
    path: std::ffi::OsString,
    artifacts: PathBuf,
}

fn passed(out: Output) -> String {
    assert!(out.status.success(), "{}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/bash\nset -euo pipefail\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

impl Fixture {
    fn new() -> Self {
        let scratch = Scratch::new();
        let repo = scratch.path("checkout");
        let renderer = repo.join("tools/code-render");
        let modules = renderer.join("node_modules");
        fs::create_dir_all(&modules).unwrap();
        fs::write(repo.join(".gitignore"), "/tools/code-render/node_modules/\n").unwrap();
        for path in [renderer.join("package-lock.json"), modules.join(".package-lock.json"), modules.join(".plastic-package-lock.json")] {
            fs::write(path, "{}\n").unwrap();
        }
        let shims = scratch.path("shims");
        fs::create_dir(&shims).unwrap();
        script(&shims.join("cargo"), "/bin/cat \"$BF7_BUILD_ARTIFACTS\"");
        let path = std::env::join_paths([shims, "/usr/bin".into(), "/bin".into()]).unwrap();
        let fixture = Self {
            bundle: scratch.path("home/Applications/Plastic.app"),
            bin: scratch.path("home/Library/Application Support/plastic/bin"),
            artifacts: scratch.path("cargo-artifacts.jsonl"),
            scratch, repo, path,
        };
        fixture.git(&["init", "-q", "-b", "main"]);
        fixture.git(&["config", "user.name", "BF7 fixture"]);
        fixture.git(&["config", "user.email", "bf7@example.invalid"]);
        fixture.git(&["add", "."]);
        fixture.git(&["commit", "-qm", "first build"]);
        fixture.git(&["clone", "-q", "--bare", ".", "../remote.git"]);
        fixture.git(&["remote", "add", "origin", "../remote.git"]);
        fixture
    }

    fn git(&self, args: &[&str]) -> String {
        passed(Command::new("/usr/bin/git")
            .current_dir(&self.repo)
            .env("HOME", self.scratch.path("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(args).output().unwrap())
    }

    fn build(&self, preview: &Path) {
        let artifacts = [("plastic", Path::new(env!("CARGO_BIN_EXE_plastic"))), ("plastic-preview", preview)];
        let messages: Vec<_> = artifacts.into_iter().map(|(name, exe)| {
            json!({"reason": "compiler-artifact", "target": {"name": name}, "executable": exe}).to_string()
        }).collect();
        fs::write(&self.artifacts, messages.join("\n")).unwrap();
    }

    fn cli(&self, mut cmd: Command) -> Command {
        cmd.env("PATH", &self.path)
            .env("PLASTIC_HOME", &self.repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("BF7_BUILD_ARTIFACTS", &self.artifacts);
        cmd
    }

    fn installed_cli(&self) -> Command {
        self.cli(self.scratch.command(self.bin.join("plastic")))
    }

    fn update_cmd(&self) -> Command {
        let mut cmd = self.cli(self.scratch.cli());
        cmd.args(["update", "--no-pull", "--no-register"]);
        cmd
    }

    fn update(&self) -> Value {
        json_output(self.update_cmd().output().unwrap())
    }

    fn check(&self) -> Value {
        json_output(self.installed_cli().args(["update", "--check"]).output().unwrap())
    }

    fn plist(&self, key: &str) -> String {
        passed(Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", &format!("Print :{key}")])
            .arg(self.bundle.join("Contents/Info.plist"))
            .output().unwrap())
    }

    fn project(&self) -> PathBuf {
        let project = self.scratch.path("library/BF7 proof.plastic");
        json_output(self.installed_cli()
            .args(["project", "create", "BF7 proof", "--out"]).arg(&project).output().unwrap());
        project
    }
}

#[test]
fn bf7_update_installs_a_signed_bundle_and_keeps_the_legacy_path() {
    let f = Fixture::new();
    // Use a real Mach-O even when only the CLI is built. When the editor is
    // available, smoke-test its headless fingerprint entry point instead.
    let preview = std::env::var_os("BF7_PREVIEW_BINARY").map(PathBuf::from);
    let artifact = preview.as_deref().unwrap_or_else(|| Path::new(env!("CARGO_BIN_EXE_plastic")));
    f.build(artifact);
    assert_eq!(f.update()["app_bundle"], json!(f.bundle));
    for (key, expected) in [
        ("CFBundleIdentifier", "dev.plastic.editor"),
        ("CFBundleDisplayName", "Plastic"),
        ("CFBundleName", "Plastic"),
        ("CFBundleExecutable", "plastic-preview"),
        ("CFBundlePackageType", "APPL"),
        ("LSMinimumSystemVersion", "11.0"),
        ("NSHighResolutionCapable", "true"),
        ("CFBundleShortVersionString", env!("CARGO_PKG_VERSION")),
    ] {
        assert_eq!(f.plist(key), expected, "{key}");
    }
    let revision = f.git(&["rev-parse", "HEAD"]);
    assert_eq!(f.plist("PlasticBuildRevision"), revision);
    let version = f.plist("CFBundleVersion");
    let parts: Vec<u16> = version.split('.').map(|n| n.parse().unwrap()).collect();
    assert!(matches!(parts[..], [1..=9999, 0..=99, 0..=99]), "{version}");
    passed(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"])
        .arg(&f.bundle).output().unwrap());
    let signature = Command::new("/usr/bin/codesign").args(["--display", "--verbose=2"])
        .arg(&f.bundle).output().unwrap();
    let details = String::from_utf8_lossy(&signature.stderr);
    assert!(signature.status.success(), "{details}");
    assert!(details.lines().any(|line| line == "Identifier=dev.plastic.editor"), "{details}");
    assert!(details.lines().any(|line| line == "Signature=adhoc"), "{details}");
    let legacy = f.bin.join("plastic-preview");
    assert_eq!(legacy.canonicalize().unwrap(), f.bundle.join(EDITOR));
    let version = |path| passed(Command::new(path).arg("--version")
        .env("HOME", f.scratch.path("home")).env("PATH", "/usr/bin:/bin").output().unwrap());
    let original = version(f.bin.join("plastic"));
    if let Some(preview) = preview {
        assert_eq!(preview_fingerprint(&f, &legacy), preview_fingerprint(&f, &preview));
    } else {
        assert_eq!(version(legacy), original);
    }
    assert_eq!(version(f.bundle.join("Contents/MacOS/plastic")), original);
}

fn preview_fingerprint(f: &Fixture, exe: &Path) -> String {
    let fingerprint = passed(Command::new(exe).args(["--proof-build-fingerprint", "--no-activate"])
        .env("HOME", f.scratch.path("home")).env("PLASTIC_PROOF_CAPTURE_ONLY", "1")
        .env_remove("PLASTIC_PROOF_INPUT_FD").env_remove("PLASTIC_PROOF_STDIN_LEASE")
        .output().unwrap());
    assert!(fingerprint.len() == 64 && fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "expected a build fingerprint, got {fingerprint:?}");
    fingerprint
}

#[test]
fn bf7_reinstall_replaces_the_complete_bundle_without_removing_its_path() {
    let f = Fixture::new();
    let preview = f.scratch.path("editor-artifact");
    script(&preview, "printf 'first\\n'");
    f.build(&preview);
    f.update();
    let inode = f.bundle.metadata().unwrap().ino();
    let old_revision = f.plist("PlasticBuildRevision");
    let old_version = f.plist("CFBundleVersion");
    f.git(&["commit", "--allow-empty", "-qm", "second build"]);
    script(&preview, "printf 'second\\n'");
    let (ready, watching) = mpsc::channel();
    let (stop, done) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let exe = f.bundle.join(EDITOR);
        let watcher = scope.spawn(move || {
            let mut samples = 0;
            loop {
                let bytes = fs::read(&exe).expect("the editor path disappeared during reinstall");
                assert!(bytes.ends_with(b"printf 'first\\n'\n") || bytes.ends_with(b"printf 'second\\n'\n"));
                samples += 1;
                if samples == 1 {
                    ready.send(()).unwrap();
                }
                if !matches!(done.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    return samples;
                }
                std::thread::yield_now();
            }
        });
        watching.recv().unwrap();
        let update = f.update_cmd().output();
        drop(stop);
        assert!(watcher.join().unwrap() > 1);
        json_output(update.unwrap());
    });
    assert_ne!(f.bundle.metadata().unwrap().ino(), inode, "the updater modified the old bundle in place");
    assert_ne!(f.plist("PlasticBuildRevision"), old_revision);
    assert_ne!(f.plist("CFBundleVersion"), old_version);
    assert_eq!(f.plist("PlasticBuildRevision"), f.git(&["rev-parse", "HEAD"]));
    assert_eq!(passed(Command::new(f.bin.join("plastic-preview")).output().unwrap()), "second");
}

#[test]
fn bf7_check_reports_a_missing_bundle_even_when_main_has_no_new_commits() {
    let f = Fixture::new();
    let preview = f.scratch.path("editor-artifact");
    script(&preview, "exit 0");
    f.build(&preview);
    f.update();
    assert_eq!(f.check()["update_available"], false);
    fs::rename(&f.bundle, f.scratch.path("moved.app")).unwrap();
    let legacy = f.bin.join("plastic-preview");
    fs::remove_file(&legacy).unwrap();
    fs::copy(&preview, &legacy).unwrap();
    let check = f.check();
    assert_eq!(check["commits_available"], 0);
    assert_eq!(check["update_available"], true);
    assert_eq!(check["app_bundle_needs_reinstall"], json!(f.bundle));
    assert!(!f.bundle.exists());
    assert!(legacy.symlink_metadata().unwrap().is_file());
    f.update();
    assert_eq!(f.check()["update_available"], false);
}

#[test]
fn bf7_update_does_not_replace_a_foreign_bundle() {
    let f = Fixture::new();
    let preview = f.scratch.path("editor-artifact");
    script(&preview, "exit 0");
    f.build(&preview);
    fs::create_dir_all(&f.bundle).unwrap();
    fs::write(f.bundle.join("personal-file"), "untouched").unwrap();
    let out = f.update_cmd().output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("refusing to replace"));
    assert_eq!(fs::read_to_string(f.bundle.join("personal-file")).unwrap(), "untouched");
    assert!(!f.bin.exists());
}

#[test]
fn bf7_app_open_executes_the_bundle_binary_with_background_arguments() {
    let f = Fixture::new();
    let preview = f.scratch.path("editor-artifact");
    script(&preview, r#"
[[ "$4" == --no-activate ]]
printf '%s\n' "$0" "$@" > "$HOME/launch-args"
/bin/mkdir -p "$1/.plastic"
printf '{"pid":%d}\n' $$ > "$1/.plastic/app.json"
/bin/sleep 2
"#);
    f.build(&preview);
    f.update();
    let project = f.project();
    let reply = json_output(f.installed_cli()
        .args(["app", "open"]).arg(&project).args(["--at", "0.25"]).output().unwrap());
    assert!(reply["started_pid"].is_number(), "{reply}");
    let args = fs::read_to_string(f.scratch.path("home/launch-args")).unwrap();
    assert_eq!(args.lines().collect::<Vec<_>>(), [
        f.bundle.join(EDITOR).to_str().unwrap(), project.to_str().unwrap(), "--at", "0.25", "--no-activate",
    ]);
}

struct ProofEditor(Child);

impl Drop for ProofEditor {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "requires BF7_PREVIEW_BINARY and an idle macOS desktop"]
fn bf7_invisible_proof_editor_reports_its_bundle_id() {
    let preview = PathBuf::from(std::env::var_os("BF7_PREVIEW_BINARY")
        .expect("set BF7_PREVIEW_BINARY to a plastic-preview build with invisible proof support"));
    let f = Fixture::new();
    let home = f.scratch.path("home");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let probe = f.scratch.path("bf7-bundle-identity");
    passed(Command::new("/usr/bin/xcrun").arg("swiftc")
        .arg(repo.join("crates/plastic-cli/tests/support/bf7_bundle_identity.swift"))
        .arg("-module-cache-path").arg(f.scratch.path("tmp"))
        .arg("-o").arg(&probe).env("HOME", &home).output().unwrap());
    f.build(&preview);
    f.update();
    let project = f.project();

    assert_eq!(preview_fingerprint(&f, &f.bundle.join(EDITOR)), preview_fingerprint(&f, &preview));
    let disk = passed(Command::new("/bin/df").arg("-g").arg(&home).output().unwrap());
    let available: u64 = disk.lines().nth(1).unwrap().split_whitespace().nth(3).unwrap().parse().unwrap();
    assert!(available >= 33, "the proof editor needs at least 33 GiB free");
    let idle = passed(Command::new("/usr/sbin/ioreg")
        .args(["-r", "-c", "IOHIDSystem", "-d", "1"]).output().unwrap());
    let idle_ns: u64 = idle.lines().find_map(|line| {
        line.split_once("\"HIDIdleTime\" = ").and_then(|(_, value)| value.trim().parse().ok())
    }).expect("could not read HID idle time");
    assert!(idle_ns >= 600_000_000_000, "the desktop is active; the proof editor was not launched");
    assert!(!repo.join(".local/quiet.flag").exists(), "the quiet flag prevents editor launch");
    let log = f.scratch.path("proof-editor.log");
    let mut editor = ProofEditor(Command::new(f.bundle.join(EDITOR)).arg(&project).arg("--no-activate")
        .env("PLASTIC_PROOF_CAPTURE_ONLY", "1").env("PLASTIC_PROOF_STDIN_LEASE", "1")
        .env_remove("PLASTIC_PROOF_INPUT_FD").env_remove("PLASTIC_PROOF_CHAT_FIXTURE")
        .env("HOME", &home).env("CFFIXED_USER_HOME", &home).env("TMPDIR", f.scratch.path("tmp"))
        .env("PLASTIC_LIBRARY", f.scratch.path("library")).env("PLASTIC_HOME", &repo)
        .current_dir(f.scratch.path("")).process_group(0)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(fs::File::create(&log).unwrap())
        .spawn().unwrap());
    let pid = editor.0.id();
    let state_path = project.join(".plastic/app.json");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(bytes) = fs::read(&state_path)
            && let Ok(state) = serde_json::from_slice::<Value>(&bytes)
            && state["pid"] == pid
        {
            break;
        }
        assert!(editor.0.try_wait().unwrap().is_none() && Instant::now() < deadline,
            "editor did not publish app state: {}", fs::read_to_string(&log).unwrap());
        std::thread::sleep(Duration::from_millis(50));
    }
    let bundle_id = passed(Command::new(probe).arg(pid.to_string()).arg(&f.bundle).output().unwrap());
    assert_eq!(bundle_id, "dev.plastic.editor");
}

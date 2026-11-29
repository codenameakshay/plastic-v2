use plastic_core::model::{Canvas, Project};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "plastic-writer-protocol-{name}-{}-{n}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn command(args: &[&str], path: &Path) -> std::process::Output {
    Command::new(plastic_binary())
        .args(args)
        .arg(path)
        .output()
        .unwrap()
}

fn plastic_binary() -> PathBuf {
    std::env::var_os("PLASTIC_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_plastic")))
}

fn wait_for_exit(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_path(path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    path.exists()
}

fn empty_project() -> Project {
    Project {
        id: "writer-protocol".into(),
        name: "Writer protocol".into(),
        canvas: Canvas {
            width: 16,
            height: 16,
            fps: 30,
            sample_rate: 48_000,
        },
        media: BTreeMap::new(),
        tracks: Vec::new(),
        provenance: None,
        markers: Vec::new(),
    }
}

#[test]
fn cli_undo_reports_unverified_open_editor_without_mutating_project() {
    let scratch = Scratch::new("open-editor-writer-guard");
    let project = scratch.path().join("project.plastic");
    let original = empty_project();
    original.save_new(&project).unwrap();
    let mut changed = original.clone();
    changed.name = "Changed".into();
    plastic_core::history::save_with_history(&changed, &project, "edit").unwrap();
    let before = std::fs::read(project.join("project.json")).unwrap();
    let history_before = plastic_core::history::list(&project).unwrap();

    let control = project.join(".plastic");
    let editor_lock = std::fs::OpenOptions::new().read(true).write(true)
        .open(control.join("editor.lock")).unwrap();
    editor_lock.lock().unwrap();
    std::fs::write(control.join("app.json"), serde_json::json!({
        "pid": u32::MAX,
        "project": project.canonicalize().unwrap().to_string_lossy(),
        "writer_build_id": plastic_core::external_writer::BUILD_ID,
        "read_only": false,
    }).to_string()).unwrap();

    let result = command(&["undo"], &project);

    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("older, different, or unverified") && stderr.contains("restart Plastic") && stderr.contains("close the editor"), "{stderr}");
    assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before);
    assert_eq!(plastic_core::history::list(&project).unwrap(), history_before);
}

#[test]
fn cli_sfx_refuses_an_unverified_editor_without_publishing_then_succeeds_after_release() {
    let scratch = Scratch::new("sfx-editor-write-guard");
    let project = scratch.path().join("project.plastic");
    empty_project().save_new(&project).unwrap();
    let control = project.join(".plastic");
    let editor_lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(control.join("editor.lock"))
        .unwrap();
    editor_lock.lock().unwrap();
    std::fs::write(
        control.join("app.json"),
        serde_json::json!({
            "pid": u32::MAX,
            "project": project.canonicalize().unwrap().to_string_lossy(),
            "writer_build_id": plastic_core::external_writer::BUILD_ID,
            "read_only": false,
        })
        .to_string(),
    )
    .unwrap();

    let blocked = Command::new(plastic_binary())
        .args(["--json", "sfx"])
        .arg(&project)
        .arg("hit")
        .output()
        .unwrap();
    assert!(!blocked.status.success(), "{blocked:?}");
    assert!(
        String::from_utf8_lossy(&blocked.stderr).contains("older, different, or unverified"),
        "{blocked:?}"
    );
    assert!(
        !project.join("media/sfx-hit-1.wav").exists(),
        "refused asset write left an orphan WAV"
    );
    assert!(!project.join("media").exists(), "refusal created the media directory");

    drop(editor_lock);
    let retry = Command::new(plastic_binary())
        .args(["--json", "sfx"])
        .arg(&project)
        .arg("hit")
        .output()
        .unwrap();
    assert!(retry.status.success(), "{retry:?}");
    assert!(project.join("media/sfx-hit-1.wav").is_file());
    let saved = Project::load(&project).unwrap();
    assert!(saved.media.contains_key("sfx-hit-1"));
}

#[test]
fn second_app_sender_preserves_an_unacknowledged_command() {
    let scratch = Scratch::new("app-command");
    let project = scratch.path().join("project.plastic");
    let control = project.join(".plastic");
    std::fs::create_dir_all(&control).unwrap();
    std::fs::write(
        control.join("app.json"),
        serde_json::to_vec(&serde_json::json!({
            "pid": i64::from(std::process::id()),
            "last_command": 41
        }))
        .unwrap(),
    )
    .unwrap();
    let command_path = control.join("command.json");
    let pending = serde_json::json!({ "id": 42, "cmd": "seek", "at": 3.5 });
    let pending_bytes = serde_json::to_vec(&pending).unwrap();
    std::fs::write(&command_path, &pending_bytes).unwrap();

    let result = command(&["app", "pause"], &project);

    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("unacknowledged command"));
    assert_eq!(std::fs::read(&command_path).unwrap(), pending_bytes);
}

#[test]
fn package_refuses_existing_empty_and_nonempty_destinations_without_changes() {
    let scratch = Scratch::new("package");
    let project = scratch.path().join("source.plastic");
    empty_project().save_new(&project).unwrap();

    let empty = scratch.path().join("empty-output");
    std::fs::create_dir(&empty).unwrap();
    let result = Command::new(plastic_binary())
        .arg("package")
        .arg(&project)
        .arg("--out")
        .arg(&empty)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);
    assert!(!empty.join("project.json").exists());

    let occupied = scratch.path().join("occupied-output");
    std::fs::create_dir(&occupied).unwrap();
    let sentinel = occupied.join("keep.txt");
    std::fs::write(&sentinel, b"valuable destination data").unwrap();
    let result = Command::new(plastic_binary())
        .arg("package")
        .arg(&project)
        .arg("--out")
        .arg(&occupied)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"valuable destination data");
    assert_eq!(std::fs::read_dir(&occupied).unwrap().count(), 1);
}

#[test]
fn concurrent_package_writers_cannot_both_claim_one_destination() {
    let scratch = Scratch::new("package-race");
    let project = scratch.path().join("source.plastic");
    empty_project().save_new(&project).unwrap();
    std::fs::write(project.join("asset.txt"), b"original asset").unwrap();
    let contender = scratch.path().join("contender.plastic");
    let mut other = empty_project();
    other.id = "contender".into();
    other.save_new(&contender).unwrap();
    std::fs::write(contender.join("asset.txt"), b"contender asset").unwrap();
    let out = scratch.path().join("portable.plastic");
    // Hold a source write open so the first packager claims the destination
    // but cannot read the project until the second packager has tried it.
    let source_writer = std::fs::File::options().read(true).write(true)
        .open(project.join(".project.lock")).unwrap();
    source_writer.lock().unwrap();
    let mut first = Command::new(plastic_binary())
        .arg("package")
        .arg(&project)
        .arg("--out")
        .arg(&out)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();

    if !wait_for_path(&out, Duration::from_secs(5)) {
        let _ = first.kill();
        let _ = first.wait();
        panic!("the first package writer did not claim the destination");
    }

    let second = Command::new(plastic_binary())
        .arg("package")
        .arg(&contender)
        .arg("--out")
        .arg(&out)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let second_result = second.map(|mut child| {
        let status = wait_for_exit(&mut child, Duration::from_secs(5));
        (status, child.wait_with_output().unwrap())
    });
    let published_while_locked = out.join("project.json").exists();
    drop(source_writer);
    let first_status = wait_for_exit(&mut first, Duration::from_secs(5));

    let (second_status, second) = second_result.unwrap();
    assert!(!second_status.expect("the second package writer hung").success(), "both writers claimed the destination");
    let error = String::from_utf8_lossy(&second.stderr);
    assert!(error.contains("package output already exists"), "{error}");
    assert!(!published_while_locked, "a package copied while the source was locked");
    assert!(first_status.expect("the first package writer hung").success());
    assert_eq!(Project::load(&out).unwrap().id, "writer-protocol");
    assert_eq!(std::fs::read(out.join("project.json")).unwrap(), std::fs::read(project.join("project.json")).unwrap());
    assert_eq!(std::fs::read(out.join("asset.txt")).unwrap(), b"original asset");
}

#[path = "../src/live_look.rs"]
mod live_look;

use anyhow::{Result, ensure};
use plastic_core::model::Project;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// The adapter is platform-specific; these tests drive the real mailbox with
// controlled app-state responses rather than querying the user's windows.
fn app_state(project: &Path) -> Result<Value> {
    let state: Value = serde_json::from_slice(&fs::read(project.join(".plastic/app.json"))?)?;
    ensure!(state["pid"].as_u64().is_some(), "editor closed");
    Ok(state)
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "plastic-r4-live-{}-{n}.plastic",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let fixture = Self(dir);
        fs::create_dir(fixture.0.join(".plastic")).unwrap();
        let project: Project =
            serde_json::from_value(json!({"id":"test", "name":"saved", "canvas": {
            "width":320, "height":180, "fps":24, "sample_rate":48000
        }, "media":{}, "tracks":[]}))
            .unwrap();
        project.save(&fixture.0).unwrap();
        fixture
    }

    fn state(&self, last_command: Value) {
        let tmp = self.0.join(".plastic/next-state.json");
        fs::write(
            &tmp,
            json!({"pid":std::process::id(), "live_look":true, "last_command":last_command,
                "project":self.0.canonicalize().unwrap()})
            .to_string(),
        )
        .unwrap();
        fs::rename(tmp, self.0.join(".plastic/app.json")).unwrap();
    }

    fn receive(&self, command: &str) -> u64 {
        let path = self.0.join(".plastic/command.json");
        let start = Instant::now();
        let bytes = loop {
            match fs::read(&path) {
                Ok(bytes) => break bytes,
                Err(err)
                    if err.kind() == std::io::ErrorKind::NotFound
                        && start.elapsed() < Duration::from_secs(2) =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(err) => panic!("waiting for {command}: {err}"),
            }
        };
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["cmd"], command);
        assert_eq!(value["pid"], std::process::id());
        fs::remove_file(path).unwrap();
        value["id"].as_u64().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn loads_the_acknowledged_snapshot_and_preserves_the_saved_project() {
    let fixture = Fixture::new();
    fixture.state(Value::Null);
    let path = fixture.0.join("project.json");
    let saved = fs::read(&path).unwrap();
    std::thread::scope(|scope| {
        let editor = scope.spawn(|| {
            let id = fixture.receive("snapshot");
            let dir = fixture.0.join(format!(".plastic/live-look-{id}"));
            assert_eq!(
                fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
            let snapshot = dir.join("snapshot.json");
            assert_eq!(
                fs::metadata(&snapshot).unwrap().permissions().mode() & 0o777,
                0o600
            );
            let mut project = Project::load(&fixture.0).unwrap();
            project.name = "unsaved".into();
            let reply = serde_json::to_vec(&(3.25, project)).unwrap();
            fs::write(snapshot, reply).unwrap();
            fixture.state(json!(id));
            dir
        });
        let (project, playhead, source) = live_look::load(&fixture.0).unwrap();
        assert_eq!(
            (project.name.as_str(), playhead, source),
            ("unsaved", 3.25, "live")
        );
        assert!(
            !editor.join().unwrap().exists(),
            "reply directory was retained"
        );
    });
    assert_eq!(fs::read(path).unwrap(), saved);
}

#[test]
fn falls_back_when_closed_or_unresponsive_without_jamming_the_mailbox() {
    let fixture = Fixture::new();
    let (project, playhead, source) = live_look::load(&fixture.0).unwrap();
    assert_eq!(
        (project.name.as_str(), playhead, source),
        ("saved", 0., "saved")
    );
    fixture.state(Value::Null);
    let (project, playhead, source) = live_look::load(&fixture.0).unwrap();
    assert_eq!(
        (project.name.as_str(), playhead, source),
        ("saved", 0., "saved")
    );
    assert!(!fixture.0.join(".plastic/command.json").exists());
    assert!(
        fs::read_dir(fixture.0.join(".plastic"))
            .unwrap()
            .all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("live-look-"))
    );

    std::thread::scope(|scope| {
        scope.spawn(|| {
            let id = fixture.receive("pause");
            fixture.state(json!(id));
        });
        assert!(
            live_look::command(&fixture.0, json!({"cmd":"pause"})).unwrap()["last_command"]
                .is_u64()
        );
    });
}

#[test]
fn a_busy_command_lock_does_not_block_saved_fallback() {
    let fixture = Fixture::new();
    fixture.state(Value::Null);
    std::thread::scope(|scope| {
        let (locked, ready) = std::sync::mpsc::channel();
        let (finished, reply) = std::sync::mpsc::channel();
        let dir = &fixture.0;
        let locker = scope.spawn(move || {
            let lock = fs::File::create(dir.join(".plastic/command.lock")).unwrap();
            lock.lock().unwrap();
            locked.send(()).unwrap();
            reply.recv_timeout(Duration::from_secs(4)).is_ok()
        });
        ready.recv().unwrap();
        let source = live_look::load(&fixture.0).unwrap().2;
        let _ = finished.send(());
        assert!(
            locker.join().unwrap(),
            "look waited for the editor command lock"
        );
        assert_eq!(source, "saved");
    });
    assert!(!fixture.0.join(".plastic/command.json").exists());
}

#[test]
fn a_copied_app_state_does_not_send_a_request_to_the_wrong_project() {
    let target = Fixture::new();
    let other = Fixture::new();
    other.state(Value::Null);
    fs::copy(
        other.0.join(".plastic/app.json"),
        target.0.join(".plastic/app.json"),
    )
    .unwrap();
    assert_eq!(live_look::load(&target.0).unwrap().2, "saved");
    assert!(!target.0.join(".plastic/command.lock").exists());
    assert!(!other.0.join(".plastic/command.json").exists());
}

#[test]
fn a_window_that_closes_during_the_request_cleans_up_the_reply() {
    let fixture = Fixture::new();
    fixture.state(Value::Null);
    std::thread::scope(|scope| {
        let editor = scope.spawn(|| {
            let id = fixture.receive("snapshot");
            fs::remove_file(fixture.0.join(".plastic/app.json")).unwrap();
            fixture.0.join(format!(".plastic/live-look-{id}"))
        });
        let (project, at, provenance) = live_look::load(&fixture.0).unwrap();
        assert_eq!(
            (project.name.as_str(), at, provenance),
            ("saved", 0., "saved")
        );
        assert!(!editor.join().unwrap().exists());
    });
}

#[test]
fn a_quick_reply_is_seen_quickly() {
    let fixture = Fixture::new();
    fixture.state(Value::Null);
    // The best of a few tries: a busy computer can delay any one of them.
    let fastest = (0..8).map(|_| {
        let start = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| fixture.state(json!(fixture.receive("pause"))));
            live_look::command(&fixture.0, json!({"cmd":"pause"})).unwrap();
        });
        start.elapsed()
    }).min().unwrap();
    assert!(fastest < Duration::from_millis(45), "{fastest:?}");
}

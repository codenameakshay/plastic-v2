#[path = "../src/app.rs"]
mod app;

use anyhow::{Result, ensure};
use app::{AppFiles, Command, atomic_json};
use plastic_core::model::Project;
use serde_json::json;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

// As in the editor, reject files that cannot be placed on a frame clock.
fn validate_fps(fps: u32) -> Result<()> {
    ensure!(
        fps > 0 && plastic_core::time::FLICKS_PER_SEC % i64::from(fps) == 0,
        "invalid frame rate"
    );
    Ok(())
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "plastic-r4-mailbox-{}-{n}.plastic",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        let fixture = Self(path);
        let project: Project =
            serde_json::from_value(json!({"id":"p", "name":"On disk", "canvas":{
            "width":320, "height":180, "fps":24, "sample_rate":48000
        }, "media":{}, "tracks":[]}))
            .unwrap();
        project.save(&fixture.0).unwrap();
        fixture
    }

    fn send(&self, value: serde_json::Value) {
        atomic_json(&self.0.join(".plastic/command.json"), &value).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn snapshot_serializes_the_given_editor_model_without_saving_or_publishing_it() {
    let fixture = Fixture::new();
    let (mut app, mut editor) = AppFiles::open(&fixture.0).unwrap();
    let path = fixture.0.join("project.json");
    let saved = std::fs::read(&path).unwrap();
    editor.name = "Unsaved draft".into();
    fixture.send(json!({"id":48, "pid":std::process::id(), "cmd":"snapshot"}));
    assert_eq!(app.command().unwrap(), Some(Command::Snapshot));
    let dir = fixture.0.join(".plastic/live-look-48");
    assert!(
        app.reply_snapshot(&editor, 1.25).is_err(),
        "a timed out caller left no reply directory"
    );
    assert!(!dir.exists());
    std::fs::DirBuilder::new().mode(0o755).create(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(app.reply_snapshot(&editor, 1.25).is_err());
    assert!(!dir.join("snapshot.json").exists());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        app.reply_snapshot(&editor, 1.25).is_err(),
        "the client has removed the reply file"
    );
    assert!(!dir.join("snapshot.json").exists());
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join("snapshot.json"))
        .unwrap();
    app.reply_snapshot(&editor, 1.25).unwrap();
    assert_eq!(
        std::fs::metadata(dir.join("snapshot.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let reply = std::fs::read(dir.join("snapshot.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<(f64, Project)>(&reply).unwrap(),
        (1.25, editor)
    );
    assert_eq!(std::fs::read(path).unwrap(), saved);
    assert!(!fixture.0.join(".plastic/app.json").exists());
}

#[test]
fn normal_app_mailbox_rejects_the_proof_edit() {
    let fixture = Fixture::new();
    let (mut app, _) = AppFiles::open(&fixture.0).unwrap();
    app.enable_proof_edits(false);
    fixture.send(json!({"id":48, "pid":std::process::id(), "cmd":"proof_add_title"}));
    assert!(
        app.command()
            .unwrap_err()
            .to_string()
            .contains("unknown app command")
    );
}

#[test]
fn lifecycle_commands_are_typed_and_ignore_a_previous_editor_pid() {
    for (name, expected) in [("sleep", Command::Sleep), ("wake", Command::Wake)] {
        let fixture = Fixture::new();
        let (mut app, _) = AppFiles::open(&fixture.0).unwrap();
        fixture.send(json!({"id":30, "pid":0, "cmd":name}));
        assert_eq!(app.command().unwrap(), None);
        assert_eq!(app.last_command, None);
        std::thread::sleep(std::time::Duration::from_millis(110));
        fixture.send(json!({"id":30, "pid":std::process::id(), "cmd":name}));
        assert_eq!(app.command().unwrap(), Some(expected));
        assert_eq!(app.last_command, Some(30));
    }
}

#[test]
fn an_unchanged_context_still_respects_the_publication_interval() {
    let fixture = Fixture::new();
    let (mut app, _) = AppFiles::open(&fixture.0).unwrap();
    let state = json!({"frame": 25});
    app.publish(state.clone()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(260));
    assert!(app.publish_due());
    app.publish(state).unwrap();
    assert!(
        !app.publish_due(),
        "unchanged resource counters would be recomputed every UI tick"
    );
}

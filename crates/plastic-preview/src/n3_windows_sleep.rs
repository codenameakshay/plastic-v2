use super::{sleep_blocker, sleep_candidates, sleep_target};
use serde_json::json;

#[test]
fn n3_windows_sleep_only_evicts_oldest_eligible_renderers_above_four() {
    let windows = [
        (1, 50, false, true, false, 100),
        (2, 100, false, false, false, 100),
        (3, 700, false, false, false, 100),
        (4, 900, true, false, false, 100),
        (5, 0, false, false, false, 9_500),
        (6, 0, false, false, true, 100),
    ];
    let states = || windows.into_iter().map(|(pid, active_at, active, pinned, asleep, targeted)| {
        (pid, json!({"last_active": active_at, "last_targeted": targeted,
            "active": active, "keep_awake": pinned, "asleep": asleep}))
    });
    assert!(sleep_candidates(states().take(4), 10_000).is_empty());
    assert_eq!(sleep_candidates(states(), 10_000), vec![2]);
    assert_eq!(sleep_candidates(states(), 12_000), vec![5]);
}

#[test]
fn automatic_sleep_keeps_the_requested_frame_if_picture_is_behind() {
    assert_eq!(sleep_target(72, Some(48), true), 72);
    assert_eq!(sleep_target(72, Some(48), false), 48);
    assert_eq!(sleep_target(72, None, false), 72);
}

#[test]
fn sleep_refuses_caption_jobs_and_source_previews() {
    assert_eq!(sleep_blocker(false, false, true, false),
        Some("Cannot sleep while generating captions"));
    assert_eq!(sleep_blocker(false, false, false, true),
        Some("Close the source preview before sleeping"));
    assert_eq!(sleep_blocker(false, false, false, false), None);
}

pub(crate) struct Scratch(std::path::PathBuf);

impl Scratch {
    pub(crate) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("plastic-window-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn the_same_project_cannot_hold_two_editor_leases() {
    let scratch = Scratch::new();
    let project = scratch.path().join("project.plastic");
    std::fs::create_dir(&project).unwrap();
    let (first_window, first_session, first_build) =
        plastic_core::external_writer::register_window(&project).unwrap();
    assert!(plastic_core::external_writer::has_live_window_lease(&project.join(".plastic")));
    assert!(plastic_core::external_writer::register_window(&project).is_err(),
        "modern editor singleton lease must remain exclusive");
    let other = scratch.path().join("other.plastic");
    std::fs::create_dir(&other).unwrap();
    assert!(plastic_core::external_writer::register_window(&other).is_ok());
    drop((first_window, first_session, first_build));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        if !plastic_core::external_writer::has_live_window_lease(&project.join(".plastic"))
            && plastic_core::external_writer::register_window(&project).is_ok()
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the released leases never became available");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn window_registration_waits_for_writer_admission_section() {
    use std::fs::OpenOptions;

    let scratch = Scratch::new();
    let project = scratch.path().join("project.plastic");
    std::fs::create_dir(&project).unwrap();
    let lock = OpenOptions::new().write(true).create(true).truncate(false)
        .open(project.join(".project.lock")).unwrap();
    lock.lock().unwrap();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (registered_tx, registered_rx) = std::sync::mpsc::channel();
    let worker_project = project.clone();
    let worker = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        let result = plastic_core::external_writer::register_window(&worker_project);
        registered_tx.send(result.is_ok()).unwrap();
    });

    started_rx.recv().unwrap();
    assert!(registered_rx.recv_timeout(std::time::Duration::from_millis(50)).is_err(),
        "window registration passed a writer-held project lock");
    lock.unlock().unwrap();
    assert!(registered_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap());
    worker.join().unwrap();
}

#[test]
fn window_registration_waits_for_a_normal_external_writer() {
    use std::fs::OpenOptions;

    let scratch = Scratch::new();
    let project = scratch.path().join("project.plastic");
    std::fs::create_dir(&project).unwrap();
    let project_lock = OpenOptions::new().write(true).create(true).truncate(false)
        .open(project.join(".project.lock")).unwrap();
    project_lock.lock().unwrap();
    std::fs::create_dir(project.join(".plastic")).unwrap();
    let editor_lock = OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(project.join(".plastic/editor.lock")).unwrap();
    editor_lock.lock().unwrap();

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (registered_tx, registered_rx) = std::sync::mpsc::channel();
    let worker_project = project.clone();
    let worker = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        let result = plastic_core::external_writer::register_window(&worker_project);
        registered_tx.send(result.is_ok()).unwrap();
    });

    started_rx.recv().unwrap();
    assert!(registered_rx.recv_timeout(std::time::Duration::from_millis(50)).is_err(),
        "registration must wait for the writer's project lock");
    editor_lock.unlock().unwrap();
    project_lock.unlock().unwrap();
    assert!(registered_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
        "registration should succeed once the writer has finished");
    worker.join().unwrap();
}

#[test]
fn window_registration_rejects_a_project_bundle_replaced_while_waiting() {
    use std::fs::OpenOptions;

    let scratch = Scratch::new();
    let project = scratch.path().join("project.plastic");
    std::fs::create_dir(&project).unwrap();
    let project_lock = OpenOptions::new().write(true).create(true).truncate(false)
        .open(project.join(".project.lock")).unwrap();
    project_lock.lock().unwrap();

    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (registered_tx, registered_rx) = std::sync::mpsc::channel();
    let worker_project = project.clone();
    let worker = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        let result = plastic_core::external_writer::register_window(&worker_project);
        registered_tx.send(result.is_ok()).unwrap();
    });

    started_rx.recv().unwrap();
    assert!(registered_rx.recv_timeout(std::time::Duration::from_millis(50)).is_err(),
        "registration must wait for the original bundle's project lock");
    let moved = scratch.path().join("moved.plastic");
    std::fs::rename(&project, &moved).unwrap();
    std::fs::create_dir(&project).unwrap();
    project_lock.unlock().unwrap();
    assert!(!registered_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
        "registration must reject a different bundle now occupying the original path");
    worker.join().unwrap();
}

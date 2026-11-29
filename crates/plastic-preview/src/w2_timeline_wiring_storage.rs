use super::*;
use plastic_core::model::{Media, MediaKind};
use plastic_core::time::Time;

#[test]
fn library_move_picker_and_completion_are_rejected_after_read_only_or_close() {
    assert!(!library_move_allowed(true, false, false, true));
    assert!(!library_move_allowed(false, false, false, false));
    assert!(!library_move_allowed(false, true, false, true));
    assert!(!library_move_allowed(false, false, true, true));
    assert!(library_move_allowed(false, false, false, true));
}

#[test]
fn closing_storage_panel_cancels_and_joins_its_move_worker() {
    let cancel = Cancel::default();
    let worker_cancel = cancel.clone();
    let (send, recv) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        while !worker_cancel.is_cancelled() { std::thread::yield_now(); }
        send.send(()).unwrap();
    });
    let panel = StoragePanel { open: true, job: Some((cancel, channel().1, worker)), status: None };
    drop(panel);
    recv.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
}

fn storage_fixture(name: &str) -> Result<(StagedLibrary, PathBuf, PathBuf, PathBuf, Project)> {
    let home = std::env::temp_dir().join(format!("w2-storage-{}-{name}", std::process::id()));
    fs::create_dir(&home)?;
    let cleanup = StagedLibrary(Some(home.clone()));
    let old = configured_path(&home);
    let bundle = old.join("cut.plastic");
    fs::create_dir_all(bundle.join("media"))?;
    let dest = home.join("dest");
    fs::create_dir(&dest)?;
    let mut project = crate::tests::project();
    project.media.insert("media".into(), Media {
        name: "Original".into(), path: "media/source.mp4".into(),
            kind: MediaKind::Video {
                width: 32,
                height: 16,
                duration: Time::from_millis(2500),
                has_audio: false,
            },
        },
    );
    project.save(&bundle)?;
    fs::write(bundle.join("media/source.mp4"), b"original media bytes")?;
    fs::write(old.join("library-assets.json"), b"library metadata")?;
    Ok((cleanup, home, old, dest, project))
}

#[test]
fn storage_switches_only_after_verified_copy_and_keeps_source() -> Result<()> {
    let (_cleanup, home, old, dest, project) = storage_fixture("success")?;
    let next = move_library(&home, &old, &dest, &Cancel::default())?;
    assert_eq!(configured_path(&home), next);
    let path = next.join("cut.plastic");
    let source = old.join("cut.plastic");
    assert_eq!(Project::load(&path)?, project);
    assert_eq!(fs::read(source.join("project.json"))?, fs::read(path.join("project.json"))?);
    assert_eq!(fs::read(project.media_path(&path, "media").unwrap())?, b"original media bytes");
    assert_eq!(
        fs::read(project.media_path(&source, "media").unwrap())?,
        b"original media bytes"
    );
    assert_eq!(
        fs::read(next.join("library-assets.json"))?,
        b"library metadata"
    );
    assert!(move_library(&home, &old, &dest, &Cancel::default()).is_err());
    Ok(())
}

#[test]
fn storage_rejects_symlink_and_cancel_without_publishing() -> Result<()> {
    let (_cleanup, home, old, dest, _) = storage_fixture("failure")?;
    fs::rename(old.join("cut.plastic/.plastic"), home.join("legacy-state"))?;
    let outside = home.join("outside");
    fs::write(&outside, b"not part of a project")?;
    std::os::unix::fs::symlink(&outside, old.join("cut.plastic/media/escape"))?;
    let error = move_library(&home, &old, &dest, &Cancel::default()).unwrap_err();
    assert!(format!("{error:#}").contains("Cannot safely move"));
    assert!(!settings(&home).exists());
    assert!(!old.join("cut.plastic/.plastic").exists());
    assert_eq!(fs::read_dir(&dest)?.count(), 0);
    let cancel = Cancel::default();
    cancel.cancel();
    assert!(move_library(&home, &old, &dest, &cancel).is_err());
    assert_eq!(fs::read_dir(dest)?.count(), 0);
    assert_eq!(fs::read(outside)?, b"not part of a project");
    Ok(())
}

#[test]
fn storage_rejects_symlinked_source_and_destination_roots() -> Result<()> {
    let (_cleanup, home, old, dest, _) = storage_fixture("root-links")?;
    let linked_dest = home.join("linked-dest");
    std::os::unix::fs::symlink(&dest, &linked_dest)?;
    assert!(move_library(&home, &old, &linked_dest, &Cancel::default()).is_err());
    assert_eq!(fs::read_dir(&dest)?.count(), 0);

    let real = home.join("real-library");
    fs::create_dir(&real)?;
    let linked_old = home.join("linked-library");
    std::os::unix::fs::symlink(&real, &linked_old)?;
    fs::write(settings(&home), serde_json::to_vec(&linked_old)?)?;
    assert!(move_library(&home, &linked_old, &dest, &Cancel::default()).is_err());
    assert_eq!(fs::read_dir(&dest)?.count(), 0);
    Ok(())
}

#[test]
fn storage_refuses_relative_media_that_escapes_library_without_creating_state() -> Result<()> {
    let (_cleanup, home, old, dest, mut project) = storage_fixture("relative-escape")?;
    project.media.get_mut("media").unwrap().path = PathBuf::from("../../outside.mp4");
    project.save(old.join("cut.plastic").as_path())?;
    fs::rename(old.join("cut.plastic/.plastic"), home.join("legacy-state"))?;

    assert!(move_library(&home, &old, &dest, &Cancel::default()).is_err());
    assert!(!settings(&home).exists());
    assert!(!old.join("cut.plastic/.plastic").exists());
    assert_eq!(
        fs::read(old.join("library-assets.json"))?,
        b"library metadata"
    );
    Ok(())
}

#[test]
fn storage_refuses_open_projects_and_leaves_their_state_untouched() -> Result<()> {
    let (_cleanup, home, old, dest, _) = storage_fixture("active-editor")?;
    let bundle = old.join("cut.plastic");
    let editor_lock = fs::OpenOptions::new()
        .write(true)
        .open(bundle.join(".plastic/editor.lock"))?;
    editor_lock.try_lock()?;

    assert!(move_library(&home, &old, &dest, &Cancel::default()).is_err());
    assert!(bundle.join(".plastic/editor.lock").is_file());
    assert_eq!(fs::read_dir(&dest)?.count(), 0);
    Ok(())
}

#[test]
fn storage_refuses_unresolved_draft_without_moving_it() -> Result<()> {
    let (_cleanup, home, old, dest, _) = storage_fixture("draft")?;
    let state = old.join("cut.plastic/.plastic");
    fs::create_dir_all(&state)?;
    fs::write(state.join("editor-recovery.json"), b"unresolved draft")?;

    assert!(move_library(&home, &old, &dest, &Cancel::default()).is_err());
    assert_eq!(
        fs::read(state.join("editor-recovery.json"))?,
        b"unresolved draft"
    );
    assert!(!settings(&home).exists());
    assert_eq!(fs::read_dir(&dest)?.count(), 0);
    Ok(())
}

#[test]
fn storage_preserves_relative_media_that_resolves_elsewhere_in_library() -> Result<()> {
    let (_cleanup, home, old, dest, mut project) = storage_fixture("shared-relative")?;
    project.media.get_mut("media").unwrap().path = PathBuf::from("../shared.mp4");
    project.save(&old.join("cut.plastic"))?;
    fs::write(old.join("shared.mp4"), b"shared library media")?;

    let next = move_library(&home, &old, &dest, &Cancel::default())?;
    assert_eq!(
        fs::read(
            project
                .media_path(&next.join("cut.plastic"), "media")
                .unwrap()
        )?,
        b"shared library media"
    );
    assert_eq!(fs::read(old.join("shared.mp4"))?, b"shared library media");
    Ok(())
}

#[test]
fn storage_identity_detects_same_size_replacement() -> Result<()> {
    let root = std::env::temp_dir()
        .canonicalize()?
        .join(format!("w2-storage-identity-{}", std::process::id()));
    fs::create_dir(&root)?;
    let cleanup = StagedLibrary(Some(root.clone()));
    let file = root.join("same-size.bin");
    fs::write(&file, b"old!")?;
    let mut shape = Manifest::new();
    shape.insert(PathBuf::from("same-size.bin"), Some(4));
    let before = tree_identities(&root, &shape)?;

    let replacement = root.join("replacement");
    fs::write(&replacement, b"new!")?;
    fs::rename(&replacement, &file)?;
    assert_ne!(tree_identities(&root, &shape)?, before);
    drop(cleanup);
    Ok(())
}

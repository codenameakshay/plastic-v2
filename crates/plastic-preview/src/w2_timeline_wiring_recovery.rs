use super::*;
use plastic_core::model::{Media, MediaKind};
use plastic_core::time::Time;

#[test]
fn draft_revision_and_locked_tracks_are_required_for_recovery() {
    let project_dir = std::path::Path::new("/projects/original");
    let mut original = crate::tests::project();
    original.media.insert("media".into(), Media {
        name: "Original".into(), path: "media.mp4".into(),
        kind: MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(2500), has_audio: false },
    });
    original.tracks[0].locked = true;
    let mut revised = original.clone();
    revised.name = "Recovered draft".into();
    let mut draft = DraftRecovery {
        project: revised, revision: "revision-a".into(), project_dir: Some(project_dir.into()),
        fingerprint: "draft-fingerprint".into(),
    };
    assert!(draft.usable(&original, "revision-a", project_dir));
    assert!(!draft.usable(&original, "revision-a", std::path::Path::new("/projects/copied")));
    assert!(!draft.usable(&original, "revision-b", project_dir));
    draft.project.tracks[0].items[0].name = "Changed locked clip".into();
    assert!(!draft.usable(&original, "revision-a", project_dir));
}

#[test]
fn a_draft_still_applies_after_edits_from_a_phone() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("plastic-draft-{}-{}", std::process::id(), crate::u5_projects::unique_suffix()));
    std::fs::create_dir(&dir)?;
    let result = (|| {
        let mut project = crate::tests::project();
        project.media.insert("media".into(), Media {
            name: "Original".into(), path: "media.mp4".into(),
            kind: MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(2500), has_audio: false },
        });
        project.save(&dir)?;
        let (saved, revision) = crate::app::read_project(&dir)?;
        let mut unsaved = saved.clone();
        unsaved.tracks[0].items[0].name = "Named in the window".into();
        let draft = DraftRecovery {
            project: unsaved, revision, project_dir: Some(dir.canonicalize()?), fingerprint: String::new(),
        };
        assert!(draft.onto(&dir, &saved)?.1.is_empty());

        let mut phone = saved.clone();
        phone.name = "Renamed on the phone".into();
        plastic_core::history::save_with_history(&phone, &dir, "phone edit")?;
        let (merged, conflicts) = draft.onto(&dir, &phone)?;
        assert!(conflicts.is_empty());
        assert_eq!((merged.name.as_str(), merged.tracks[0].items[0].name.as_str()), ("Renamed on the phone", "Named in the window"));

        phone.tracks[0].items[0].name = "Named on the phone".into();
        plastic_core::history::save_with_history(&phone, &dir, "phone edit")?;
        let (merged, conflicts) = draft.onto(&dir, &phone)?;
        assert_eq!((conflicts, merged.tracks[0].items[0].name.as_str()), (vec![phone.tracks[0].items[0].id.clone()], "Named in the window"));

        let lost = DraftRecovery { revision: "gone".into(), ..draft };
        assert!(lost.onto(&dir, &phone).is_err());
        Ok(())
    })();
    std::fs::remove_dir_all(&dir)?;
    result
}

#[test]
fn mailbox_cannot_confirm_recovery_discard_before_arming_confirmation() {
    use crate::app::{Command, EditorAction};
    let confirm = Command::EditorAction(EditorAction::ActivateControl { control: "recovery_discard_confirm".into() });
    assert!(!Preview::startup_command_allowed(&confirm, false));
    assert!(Preview::startup_command_allowed(&confirm, true));
    let first_step = Command::EditorAction(EditorAction::ActivateControl { control: "recovery_discard".into() });
    assert!(Preview::startup_command_allowed(&first_step, false));
}

#[test]
fn missing_repair_refuses_locked_uses_and_keeps_other_media() -> Result<()> {
    let mut project = crate::tests::project();
    for id in ["media", "untouched"] {
        project.media.insert(id.into(), Media {
            name: id.into(), path: format!("{id}.mp4").into(),
            kind: MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(2500), has_audio: false },
        });
    }
    project.tracks[0].locked = true;
    let missing = BTreeSet::from(["media".into()]);
    assert!(without_missing(&project, &missing).is_err());
    project.tracks[0].locked = false;
    let repaired = without_missing(&project, &missing)?;
    assert!(repaired.tracks[0].items.is_empty() && project.tracks[0].items.len() == 1);
    assert_eq!(repaired.media.keys().collect::<Vec<_>>(), ["untouched"]);
    Ok(())
}

#[test]
fn removing_a_missing_matte_keeps_the_available_image_and_its_other_edits() -> Result<()> {
    use plastic_core::model::{Look, MatteRef};
    let mut project = crate::tests::project();
    project.media.insert("image".into(), Media {
        name: "Still".into(), path: "still.png".into(), kind: MediaKind::Image { width: 32, height: 16 },
    });
    project.media.insert("mask".into(), Media {
        name: "Mask".into(), path: "mask.mp4".into(),
        kind: MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(2500), has_audio: false },
    });
    let still = &mut project.tracks[0].items[0];
    still.content = Content::Image { media: "image".into(), look: Look::default() };
    let expected_item = still.clone();
    let Content::Image { look, .. } = &mut still.content else { unreachable!() };
    look.matte = Some(MatteRef { media: "mask".into(), first: Time::ZERO, invert: false });
    let fixed = without_missing(&project, &BTreeSet::from(["mask".into()]))?;
    assert_eq!(fixed.tracks[0].items, [expected_item]);
    assert!(fixed.media.contains_key("image") && !fixed.media.contains_key("mask"));
    Ok(())
}

#[test]
fn only_absent_regular_media_is_marked_missing_and_existing_code_dependents_are_preserved() -> Result<()> {
    let dir = RecoveryTestDir::new()?;
    std::fs::create_dir_all(dir.0.join("media"))?;
    std::fs::write(dir.0.join("media/present.mp4"), b"fixture")?;
    std::fs::create_dir(dir.0.join("media/not-a-file"))?;
    let mut project = crate::tests::project();
    let video = Media {
        name: "present".into(), path: "media/present.mp4".into(),
        kind: MediaKind::Video { width: 32, height: 16, duration: Time::from_millis(2500), has_audio: false },
    };
    let missing = Media { path: "media/absent.mp4".into(), ..video.clone() };
    let directory = Media { path: "media/not-a-file".into(), ..video.clone() };
    project.media.insert("present".into(), video);
    project.media.insert("missing".into(), missing);
    project.media.insert("directory".into(), directory);
    assert!(missing_media(&project, &dir.0).is_err(), "directories are not missing media");
    let mut invalid = project.clone();
    invalid.media.remove("directory");
    assert_eq!(missing_media(&invalid, &dir.0)?, BTreeSet::from(["missing".into()]));

    let assets = std::collections::BTreeMap::from([("plate".into(), plastic_core::model::AssetRef::new("missing", 0., false))]);
    project.media.insert("graphic".into(), Media {
        name: "graphic".into(), path: "".into(),
        kind: MediaKind::Code { source: "".into(), width: 32, height: 16, assets },
    });
    let missing = BTreeSet::from(["missing".into()]);
    assert!(without_missing(&project, &missing).is_err());
    assert!(project.media.contains_key("graphic"));
    Ok(())
}

#[test]
fn dropping_recovery_writer_does_not_delete_live_draft() -> Result<()> {
    let dir = RecoveryTestDir::new()?;
    std::fs::create_dir_all(dir.0.join(".plastic"))?;
    let project = crate::tests::project();
    {
        let mut file = DraftFile::new(&dir.0);
        file.write(&project, "revision-a")?;
    }
    assert!(dir.0.join(".plastic/editor-recovery.json").is_file());
    Ok(())
}

#[test]
fn clearing_undoed_session_draft_removes_only_its_own_version() -> Result<()> {
    let dir = RecoveryTestDir::new()?;
    std::fs::create_dir_all(dir.0.join(".plastic"))?;
    let first_project = crate::tests::project();
    let mut first = DraftFile::new(&dir.0);
    first.write(&first_project, "revision-a")?;
    first.clear_owned()?;
    assert!(!dir.0.join(".plastic/editor-recovery.json").exists());

    first.write(&first_project, "revision-a")?;
    let mut other_session = DraftFile::new(&dir.0);
    other_session.read()?;
    let mut current_session = first_project.clone();
    current_session.name = "Current session update".into();
    first.write(&current_session, "revision-a")?;
    let mut stale_session = first_project.clone();
    stale_session.name = "Stale session must not overwrite".into();
    assert!(other_session.write(&stale_session, "revision-a").is_err());

    let mut foreign_session = DraftFile::new(&dir.0);
    foreign_session.read()?;
    let mut newer = first_project.clone();
    newer.name = "Newer session".into();
    foreign_session.write(&newer, "revision-a")?;
    first.clear_owned()?;
    let current = DraftFile::new(&dir.0).read()?.context("newer draft disappeared")?;
    assert_eq!(current.project.name, "Newer session");
    Ok(())
}

#[test]
fn unreadable_recovery_file_is_not_claimed_or_overwritten() -> Result<()> {
    let dir = RecoveryTestDir::new()?;
    std::fs::create_dir_all(dir.0.join(".plastic"))?;
    let path = dir.0.join(".plastic/editor-recovery.json");
    std::fs::write(&path, b"not valid recovery data")?;
    let mut file = DraftFile::new(&dir.0);
    assert!(file.read().is_err());
    assert!(file.write(&crate::tests::project(), "revision-a").is_err());
    assert_eq!(std::fs::read(path)?, b"not valid recovery data");
    Ok(())
}

#[test]
fn incompatible_recovery_project_is_refused_without_rewriting_the_draft() -> Result<()> {
    let dir = RecoveryTestDir::new()?;
    std::fs::create_dir_all(dir.0.join(".plastic"))?;
    let path = dir.0.join(".plastic/editor-recovery.json");
    let project = crate::tests::project();
    let mut draft = DraftFile::new(&dir.0);
    draft.write(&project, "revision-a")?;
    let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    value["project"]["tracks"][0]["items"][0]["look"]["futureNativeLook"] =
        serde_json::json!({"mode":"cinematic"});
    let bytes = serde_json::to_vec_pretty(&value)?;
    std::fs::write(&path, &bytes)?;

    let mut recovery = DraftFile::new(&dir.0);
    let error = match recovery.read() {
        Err(error) => error,
        Ok(_) => panic!("incompatible recovery draft must be refused"),
    };
    assert!(format!("{error:#}").contains("futureNativeLook"), "{error:#}");
    assert!(error.chain().any(|cause| cause.is::<plastic_core::compat::IncompatibleProject>()), "{error:#}");
    assert!(recovery.observed_fingerprint.is_none(), "rejected drafts must remain unclaimed");
    assert_eq!(std::fs::read(path)?, bytes);
    Ok(())
}

struct RecoveryTestDir(std::path::PathBuf);

impl RecoveryTestDir {
    fn new() -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("plastic-recovery-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for RecoveryTestDir {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

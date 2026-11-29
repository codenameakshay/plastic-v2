#[path = "../src/app.rs"]
#[expect(dead_code, reason = "this target does not use the live-look snapshot reply")]
mod app;

use anyhow::{Result, ensure};
use app::{AppFiles, Command, EditorAction, atomic_json};
use plastic_core::model::Project;
use serde_json::json;
use std::path::PathBuf;

fn validate_fps(fps: u32) -> Result<()> {
    ensure!([24, 25, 30, 50, 60].contains(&fps), "invalid frame rate");
    Ok(())
}

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn r5_editor_actions_claim_only_the_addressed_session_and_preserve_payloads() -> Result<()> {
    let root = std::env::temp_dir().join(format!("plastic-r5-mailbox-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let fixture = Fixture(root);
    let project: Project = serde_json::from_value(json!({
        "id":"p","name":"Fixture","canvas":{"width":320,"height":180,"fps":24,"sample_rate":48000},
        "media":{},"tracks":[]
    }))?;
    project.save(&fixture.0)?;
    let (mut mailbox, _) = AppFiles::open(&fixture.0)?;
    let inbox = fixture.0.join(".plastic/command.json");
    let mut write = json!({"id":3,"pid":0,"cmd":"editor_action","action":"relink_media",
        "media":"video","path":"new/source.mp4"});
    atomic_json(&inbox, &write)?;
    assert_eq!(mailbox.command()?, None);
    assert_eq!(mailbox.last_command, None);
    assert!(!inbox.exists());

    write["pid"] = json!(std::process::id());
    std::thread::sleep(std::time::Duration::from_millis(110));
    atomic_json(&inbox, &write)?;
    assert!(mailbox.command().unwrap_err().to_string().contains("unknown app command"));
    assert_eq!(mailbox.last_command, Some(3));

    write["id"] = json!(4);
    mailbox.enable_proof_edits(true);
    std::thread::sleep(std::time::Duration::from_millis(110));
    atomic_json(&inbox, &write)?;
    if !app::proof_build() {
        assert!(mailbox.command().unwrap_err().to_string().contains("unknown app command"));
        assert_eq!(Project::load(&fixture.0)?, project);
        return Ok(());
    }
    assert_eq!(mailbox.command()?, Some(Command::EditorAction(EditorAction::RelinkMedia {
        id: "video".into(), path: "new/source.mp4".into(),
    })));
    assert_eq!(mailbox.last_command, Some(4));
    assert!(!inbox.exists());

    std::thread::sleep(std::time::Duration::from_millis(110));
    atomic_json(&inbox, &json!({"id":5,"cmd":"editor_action","action":"save"}))?;
    assert!(mailbox.command().unwrap_err().to_string().contains("needs the proof editor pid"));

    std::thread::sleep(std::time::Duration::from_millis(110));
    atomic_json(&inbox, &json!({"id":6,"pid":std::process::id(),"cmd":"editor_action",
        "action":"caption_word_end","item":"cap","index":-1,"seconds":0.2}))?;
    assert!(mailbox.command().unwrap_err().to_string().contains("unsigned integer"));
    assert_eq!(mailbox.last_command, Some(6));
    for (id, action) in [
        (7, "frame_shortcut"),
        (8, "frame_viewer_button"),
        (9, "frame_file_menu"),
    ] {
        std::thread::sleep(std::time::Duration::from_millis(110));
        atomic_json(&inbox, &json!({"id":id,"pid":std::process::id(),"cmd":"editor_action","action":action}))?;
        assert!(mailbox.command().unwrap_err().to_string().contains("unknown editor action"));
    }
    std::thread::sleep(std::time::Duration::from_millis(110));
    atomic_json(&inbox, &json!({"id":10,"pid":std::process::id(),"cmd":"editor_action","action":"export_frame"}))?;
    assert_eq!(mailbox.command()?, Some(Command::EditorAction(EditorAction::ExportFrame)));
    assert_eq!(Project::load(&fixture.0)?, project);
    Ok(())
}

use crate::app::AppFiles;
use anyhow::Result;
use plastic_core::model::Project;

pub(super) fn publish(
    app: &AppFiles,
    project: &Project,
    draft: Option<&Project>,
    target: u64,
    fps: u32,
) -> Result<()> {
    let picture = draft.unwrap_or(project);
    app.reply_snapshot(picture, target as f64 / f64::from(fps))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PreviewCache, app};
    use plastic_core::model::Canvas;
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::path::Path;
    use std::time::Duration;

    fn request(app: &mut AppFiles, dir: &Path, id: u64) -> anyhow::Result<std::path::PathBuf> {
        let mailbox = dir.join(".plastic");
        let reply = mailbox.join(format!("live-look-{id}"));
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&reply)?;
        let path = reply.join("snapshot.json");
        fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        app::atomic_json(&mailbox.join("command.json"), &serde_json::json!({
            "id": id, "pid": std::process::id(), "cmd": "snapshot",
        }))?;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(command) = app.command()? {
                assert_eq!(command, app::Command::Snapshot);
                return Ok(path);
            }
            anyhow::ensure!(std::time::Instant::now() < deadline, "snapshot command was not claimed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn d1b_editor_replies_with_unsaved_draft_and_playhead() -> anyhow::Result<()> {
        let scratch = PreviewCache::new(true)?;
        let dir = scratch.path.join("live.plastic");
        let saved = Project {
            id: "live".into(), name: "Saved".into(),
            canvas: Canvas { width: 160, height: 90, fps: 24, sample_rate: 48_000 },
            tracks: Vec::new(), media: Default::default(), markers: Vec::new(), provenance: None,
        };
        saved.save_new(&dir)?;
        let (mut app, mut project) = AppFiles::open(&dir)?;
        project.name = "Unsaved edit".into();
        let mut draft = project.clone();
        draft.name = "Drag in progress".into();
        let output = request(&mut app, &dir, 1)?;
        publish(&app, &project, Some(&draft), 30, 24)?;
        assert_eq!(serde_json::from_slice::<(f64, Project)>(&fs::read(output)?)?, (1.25, draft));
        let output = request(&mut app, &dir, 2)?;
        publish(&app, &project, None, 12, 24)?;
        assert_eq!(serde_json::from_slice::<(f64, Project)>(&fs::read(output)?)?, (0.5, project));
        assert_eq!(Project::load(&dir)?, saved);
        Ok(())
    }
}

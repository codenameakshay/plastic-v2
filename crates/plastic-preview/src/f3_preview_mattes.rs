use super::{Job, Prepared, SavedSource};
use crate::{PreviewCache, repo_root};
use anyhow::{Context, Result};
use plastic_core::{history, matte::unprepared_behind_subject, model::Project, tsx};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn fixture() -> Result<(PreviewCache, Project)> {
    let dir = PreviewCache::new(true)?;
    let image = repo_root().join("crates/plastic-render/tests/fixtures/source-matte-person.png");
    let video = dir.path.join("interview.mp4");
    let made = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-loop", "1", "-framerate", "12", "-i"])
        .arg(image)
        .args(["-t", "2", "-threads", "1", "-pix_fmt", "yuv420p"])
        .arg(&video)
        .output()?;
    anyhow::ensure!(made.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&made.stderr));
    let base: Project = serde_json::from_value(json!({
        "id": "f3", "name": "Interview",
        "canvas": {"width": 320, "height": 180, "fps": 24, "sample_rate": 48000},
        "media": {"interview": {"name": "Interview", "path": video, "type": "video",
            "width": 320, "height": 180, "duration": "2s", "has_audio": false}},
        "tracks": []
    }))?;
    let project = tsx::apply(None, &base, r#"
        <timeline>
          <track id="words" kind="caption">
            <caption id="caption" start={0} end={0.5} captionText="Opening"
              captionComposition={{mode:"behind-subject",fallback:"front"}} />
          </track>
          <track id="graphics">
            <code id="graphic" start={1} end={1.5}
              captionComposition={{mode:"behind-subject",fallback:"front"}}
              codeComposition={{width:320,height:180,source:"export default function Graphic() { return null; }"}} />
          </track>
          <track id="footage"><clip id="clip" src="interview" start={0} end={2} /></track>
        </timeline>
    "#, &dir.path, false)?.project;
    project.save(&dir.path)?;
    let saved = Project::load(&dir.path)?;
    Ok((dir, saved))
}

fn wait_for_job(project: &Project, dir: &Path) -> Result<Prepared> {
    let mut job = Job::start(1, Arc::new(project.clone()), dir.to_path_buf(), repo_root())
        .context("did not start the missing mattes")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        if let Some(result) = job.poll() {
            return result?.context("no masks were made");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    anyhow::bail!("matte job did not finish")
}

#[test]
fn f3_preview_reuses_caption_and_code_mattes_after_reload() -> Result<()> {
    let (dir, base) = fixture()?;
    assert_eq!(unprepared_behind_subject(&base), ["caption", "graphic"]);
    drop(wait_for_job(&base, &dir.path)?);
    let saved = Project::load(&dir.path)?;
    assert!(unprepared_behind_subject(&saved).is_empty(), "saved bindings must cover both items");
    let bindings: Vec<_> = saved.tracks.iter().flat_map(|track| &track.items)
        .filter_map(|item| item.bound_matte()).collect();
    assert_eq!(bindings.len(), 2);
    for (binding, matte) in bindings {
        assert_eq!(binding.clip, "clip");
        let path = saved.media_path(&dir.path, &matte.media).context("missing bound matte")?;
        assert!(path.starts_with(dir.path.join("mattes")));
        assert!(plastic_media::probe::probe(&path)?.video.is_some());
    }
    assert!(Job::start(2, Arc::new(saved), dir.path.clone(), repo_root()).is_none());
    Ok(())
}

#[test]
fn f3_preview_stale_mattes_leave_newer_source_and_revision_untouched() -> Result<()> {
    let (dir, base) = fixture()?;
    let snapshot = SavedSource::capture(&dir.path, &base)?.context("saved source")?;
    let source = dir.path.join("timeline.tsx");
    let draft = format!("{}\n// a newer unsaved edit\n", snapshot.source);
    fs::write(&source, &draft)?;
    let prepared = wait_for_job(&base, &dir.path)?;
    assert_eq!(fs::read_to_string(&source)?, draft);
    assert_eq!(Project::load(&dir.path)?, base);
    assert!(!dir.path.join("mattes").exists(), "the unsaved draft must not get durable masks");

    let new_media: Vec<_> = prepared.project.media.keys().filter(|id| !base.media.contains_key(*id)).cloned().collect();
    assert_eq!(new_media.len(), 2);
    assert!(snapshot.publish(&dir.path, &prepared.project, &new_media).is_err());
    assert_eq!(fs::read_to_string(&source)?, draft, "the source changed after capture");
    assert_eq!(Project::load(&dir.path)?, base);
    assert!(fs::read_dir(dir.path.join("mattes"))?.next().is_none());

    let mut newer = base;
    newer.name = "A newer saved edit".into();
    history::save_with_history(&newer, &dir.path, "new edit")?;
    let newer_source = fs::read_to_string(&source)?;
    assert!(snapshot.publish(&dir.path, &prepared.project, &new_media).is_err());
    assert_eq!(Project::load(&dir.path)?, newer);
    assert_eq!(fs::read_to_string(&source)?, newer_source);
    assert!(fs::read_dir(dir.path.join("mattes"))?.next().is_none());
    assert_eq!(history::list(&dir.path)?.len(), 1);
    Ok(())
}

#[test]
fn f3_preview_keeps_legacy_words_and_chat_history_intact() -> Result<()> {
    let (dir, base) = fixture()?;
    let transcript = dir.path.join("transcript.json");
    let words = br#"[{"text":"Opening","start":0.0,"end":0.25}]"#;
    fs::write(&transcript, words)?;
    let legacy = wait_for_job(&base, &dir.path)?;
    assert!(unprepared_behind_subject(&legacy.project).is_empty(), "preview still gets the masks");
    assert_eq!(fs::read(&transcript)?, words);
    assert_eq!(Project::load(&dir.path)?, base, "no derived revision can invalidate legacy words");

    fs::remove_file(transcript)?;
    let mut chat_edit = base;
    chat_edit.name = "Saved by chat".into();
    let (_, revision) = Project::load_revision(&dir.path)?;
    history::save_with_history_if_revision_as(&chat_edit, &dir.path, "chat edit", Some(&revision), Some("chat:f3"))?;
    let prepared = wait_for_job(&chat_edit, &dir.path)?;
    assert!(unprepared_behind_subject(&prepared.project).is_empty());
    assert_eq!(Project::load(&dir.path)?, chat_edit, "do not add an unattributed edit after chat");
    assert_eq!(history::list(&dir.path)?.len(), 1);
    Ok(())
}

#[test]
fn f3_preview_keeps_catalog_only_chat_history_intact() -> Result<()> {
    let (dir, mut base) = fixture()?;
    let mut extra = base.media["interview"].clone();
    extra.name = "Additional camera".into();
    base.media.insert("camera-b".into(), extra);
    let (_, revision) = Project::load_revision(&dir.path)?;
    history::save_with_history_if_revision_as(&base, &dir.path, "add camera", Some(&revision), Some("chat:f3"))?;
    assert!(history::list(&dir.path)?.is_empty(), "this edit only changes the media catalog");
    assert_eq!(history::load_with_history(&dir.path)?.history.len(), 1);
    let prepared = wait_for_job(&base, &dir.path)?;
    assert!(unprepared_behind_subject(&prepared.project).is_empty(), "preview still gets the masks");
    assert!(Project::load(&dir.path)? == base, "do not add an unattributed edit after a catalog-only chat edit");
    assert_eq!(history::load_with_history(&dir.path)?.history.len(), 1);
    Ok(())
}

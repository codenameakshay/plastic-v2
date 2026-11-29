use super::*;
use std::{fs, process::Command};

fn linked_still(root: &Path) -> Result<(Project, PathBuf)> {
    let still = root.join("linked-original.png");
    image::RgbaImage::from_pixel(96, 64, image::Rgba([220, 30, 30, 255])).save(&still)?;
    let model = serde_json::from_value(serde_json::json!({
        "id": "dl1", "name": "Export safety",
        "canvas": { "width": 96, "height": 64, "fps": 30, "sample_rate": 48000 },
        "media": {
            "still": { "name": "Linked original", "path": &still, "type": "image", "width": 96, "height": 64 }
        },
        "tracks": [{
            "id": "picture", "name": "Picture", "kind": "video", "visible": true, "muted": false,
            "items": [{
                "id": "clip", "name": "Still", "type": "image",
                "start": "0s", "end": "0.1s", "media": "still", "look": plastic_core::model::Look::default()
            }]
        }]
    }))?;
    Ok((model, still))
}

fn finish(project: Project, dir: &Path, out: PathBuf) -> Result<ExportReport> {
    let opts = ExportOptions {
        out, frames: None, bitrate_mbps: 4, repo_root: repo_root(), code_workers: 1,
        cancel: Default::default(), codec: Codec::H264, size: None, fps: None,
    };
    let mut job = ExportJob::start(project, dir.to_owned(), opts, true, ExportMode::default());
    job.worker.take().unwrap().join().expect("export worker panicked");
    job.report().context("no export report")
}

#[test]
fn dl1_editor_export_reports_an_alias_without_replacing_the_linked_source() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let (project, still) = linked_still(&scratch.path)?;
    let bundle = scratch.path.join("edit.plastic");
    project.save(&bundle)?;
    let original = fs::read(&still)?;
    let rejected = finish(project.clone(), &bundle, still.clone())?;
    let message = rejected.result.expect_err("editor accepted its linked media as the destination");
    assert!(message.contains("aliases project input") && message.contains("linked-original.png"), "{message}");
    assert_eq!(fs::read(&still)?, original);
    let log = fs::read_to_string(rejected.diagnostics.log.context("missing export log")?)?;
    assert!(!log.contains("Stage: Encoding video"), "editor encoded before rejecting the destination: {log}");

    let delivery = scratch.path.join("delivery.mp4");
    assert_eq!(finish(project, &bundle, delivery.clone())?.result, Ok(delivery.clone()));
    let probe = Command::new("ffprobe").args([
        "-v", "error", "-select_streams", "v:0", "-count_frames",
        "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0",
    ]).arg(&delivery).output()?;
    assert!(probe.status.success(), "{probe:?}");
    assert_eq!(std::str::from_utf8(&probe.stdout)?.trim(), "3");
    assert_eq!(fs::read(&still)?, original);
    Ok(())
}

#[test]
fn dl1_editor_export_rechecks_after_encoding() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let (project, still) = linked_still(&scratch.path)?;
    let bundle = scratch.path.join("edit.plastic");
    project.save(&bundle)?;
    let original = fs::read(&still)?;
    let out = scratch.path.join("late.mp4");
    let cancel = Default::default();
    let error = export_progress::run_project(&project, &bundle, &out, true, &cancel, |staged| {
        fs::write(staged, b"new delivery")?;
        fs::hard_link(&still, &out)?;
        Ok(())
    }).expect_err("editor published over a late alias");
    assert!(error.to_string().contains("linked-original.png"), "{error:#}");
    assert_eq!(fs::read(&out)?, original);
    assert_eq!(fs::read(&still)?, original);

    let delivery = scratch.path.join("separate.mp4");
    export_progress::run_project(&project, &bundle, &delivery, true, &cancel, |staged| {
        Ok(fs::write(staged, b"new delivery")?)
    })?;
    assert_eq!(fs::read(&delivery)?, b"new delivery");
    assert_eq!(fs::read(&still)?, original);
    Ok(())
}

#[test]
fn dl1_editor_export_protects_media_linked_after_render_started() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let (project, still) = linked_still(&scratch.path)?;
    let bundle = scratch.path.join("edit.plastic");
    project.save(&bundle)?;
    let out = scratch.path.join("later-linked.png");
    fs::copy(&still, &out)?;
    let original = fs::read(&out)?;
    let error = export_progress::run_project(&project, &bundle, &out, true, &Default::default(), |staged| {
        fs::write(staged, b"new delivery")?;
        let mut updated = project.clone();
        let mut imported = updated.media["still"].clone();
        imported.path = out.clone();
        updated.media.insert("imported".into(), imported);
        updated.save(&bundle)
    }).expect_err("editor replaced media linked during export");
    assert!(error.to_string().contains("later-linked.png"), "{error:#}");
    assert_eq!(fs::read(&out)?, original);

    let delivery = scratch.path.join("separate.mp4");
    export_progress::run_project(&project, &bundle, &delivery, true, &Default::default(), |staged| {
        Ok(fs::write(staged, b"new delivery")?)
    })?;
    assert_eq!(fs::read(&delivery)?, b"new delivery");
    assert_eq!(fs::read(&out)?, original);
    Ok(())
}

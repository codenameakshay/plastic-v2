use super::*;
use plastic_core::model::{Content, Media, MediaKind};
use plastic_core::time::Time;
use plastic_media::encode::Codec;
use serde_json::json;

#[test]
fn r5_gui_displayed_playhead_excludes_frames_hidden_by_render_errors() {
    assert_eq!(displayed_playhead(true, 96, 24, false), Some(4.0));
    assert_eq!(displayed_playhead(true, 96, 24, true), None);
    assert_eq!(displayed_playhead(true, u64::MAX, 24, false), None);
    assert_eq!(displayed_playhead(false, 96, 24, false), None);
}

#[test]
fn r5_gui_relink_history_changes_the_rendered_source() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let dir = &scratch.path;
    let original = dir.join("original.png");
    let replacement = dir.join("replacement.png");
    image::RgbImage::from_pixel(32, 32, image::Rgb([20, 200, 40])).save(&replacement)?;
    let mut project = tests::project();
    (project.canvas.width, project.canvas.height) = (32, 32);
    project.media.insert("picture".into(), Media { name: "Picture".into(),
        path: original.clone(), kind: MediaKind::Image { width: 32, height: 32 } });
    project.tracks[0].items[0].content = Content::Image { media: "picture".into(), look: Default::default() };
    assert_eq!(relink::missing_export_media(&project, dir), ["picture"]);
    let before = project.clone();
    let next = relink::relink_snapshot(&project, [("picture".into(), replacement.clone())])?;
    let mut selected = None;
    let mut history = UndoSteps::default();
    let mut future = UndoSteps::default();
    assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future,
        HistoryState { project: next, selected: None }));
    assert!(relink::missing_export_media(&project, dir).is_empty());
    let rgb = |project: &Project| -> Result<[u8; 3]> {
        let mut frames = Frames::new(Arc::new(project.clone()), dir, 32, 32)?;
        let pixels = frames.render(0)?;
        Ok(pixels[4 * (16 * 32 + 16)..][..3].try_into()?)
    };
    let moved = rgb(&project)?;
    assert!(moved[1] > 170 && moved[0].max(moved[2]) < 70, "{moved:?}");

    image::RgbImage::from_pixel(32, 32, image::Rgb([240, 10, 10])).save(&original)?;
    assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
    assert_eq!(project, before);
    let undone = rgb(&project)?;
    assert_ne!(undone, moved);
    assert!(undone[1] < 40);
    assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
    assert_eq!(rgb(&project)?, moved);
    assert_eq!(image::open(replacement)?.into_rgb8().get_pixel(0, 0).0, [20, 200, 40]);
    Ok(())
}

#[test]
fn r5_gui_caption_restyle_retime_and_save_keep_the_neighbor() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let mut project = tests::project();
    project.tracks[0].kind = plastic_core::model::TrackKind::Caption;
    let item = &mut project.tracks[0].items[0];
    item.id = "words".into();
    item.start = Time::ZERO;
    item.end = Time::from_millis(1000);
    item.content = serde_json::from_value(json!({
        "type": "caption", "text": "one two",
        "style": {"preset": "classic", "position": "bottom", "highlight": "#FFFFFF"},
        "words": [{"text": "one", "start": "0.1s", "end": "0.4s"},
                  {"text": "two", "start": "0.5s", "end": "0.9s"}]
    }))?;
    let word_list = |p: &Project| -> Vec<plastic_core::model::Word> {
        let Content::Caption { words, .. } = &p.tracks[0].items[0].content else { unreachable!() };
        words.clone()
    };
    let original = word_list(&project);
    let styled = prepare_project_edit(&project, &Op::Patch {
        item: "words".into(), set: json!({"style": {"highlight": "#00FF00"}}),
    })?.project;
    assert_eq!(word_list(&styled), original);
    let set = workflow::retime_word(&styled.tracks[0].items[0], 0, true, Time::from_millis(-100))?;
    let edited = prepare_project_edit(&styled, &Op::Patch { item: "words".into(), set })?.project;
    edited.save(&scratch.path)?;
    let reopened = Project::load(&scratch.path)?;
    let Content::Caption { style, .. } = &reopened.tracks[0].items[0].content else {
        anyhow::bail!("reopened item is not a caption");
    };
    assert_eq!(style.highlight, "#00FF00");
    let new_words = word_list(&reopened);
    assert_eq!(new_words[0].end, Time::from_millis(300));
    assert_eq!(new_words[0].start, original[0].start);
    assert_eq!(new_words[1], original[1]);
    assert_eq!(reopened, edited);
    Ok(())
}

#[test]
fn r5_gui_export_diary_keeps_boot_attempts_and_failure_outcome() -> Result<()> {
    use export_progress::{Diagnostics, Diary};
    use plastic_render::export::CodeSandboxBoot;

    let scratch = PreviewCache::new(true)?;
    let out = scratch.path.join("movie.mp4");
    let diary = Diary::new();
    let mut phase = None;
    diary.stage("code", &mut phase);
    diary.stage("code", &mut phase);
    diary.sandbox_boot(CodeSandboxBoot { media: "title", elapsed_ms: 12, outcome: "succeeded" });
    diary.sandbox_boot(CodeSandboxBoot { media: "overlay", elapsed_ms: 34, outcome: "failed" });
    let error = Err(anyhow::anyhow!("sandbox could not open overlay"));
    let report = Diagnostics::write(&scratch.path, &out, &error, None, Codec::H264, diary);
    let log = std::fs::read_to_string(report.log.context("missing export log")?)?;
    assert!(log.contains("Encoder: H264") && log.contains("Export failed: sandbox could not open overlay"));
    assert_eq!(log.matches("Stage: Preparing graphics").count(), 1);
    for (media, elapsed, outcome) in [("title", 12, "succeeded"), ("overlay", 34, "failed")] {
        let event = json!({"event": "export.code_sandbox.boot", "media": media,
            "elapsed_ms": elapsed, "outcome": outcome});
        assert!(log.contains(&event.to_string()), "{log}");
    }
    assert!(!log.contains("Export complete"));
    assert!(!out.exists());
    Ok(())
}

#[test]
fn r5_gui_export_diary_records_clipping_on_success() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let out = scratch.path.join("movie.mp4");
    let stats = plastic_render::export::ExportStats {
        frames: 24, seconds: 0.5, fps: 48.0, code_frames_rendered: 0,
        audio_peak: 2.0, audio_over_unity: 25, decoder_restarts: 0,
    };
    let report = export_progress::Diagnostics::write(&scratch.path, &out, &Ok(()), Some(stats),
        Codec::H264, export_progress::Diary::new());
    assert_eq!(report.warnings, ["Audio exceeded full scale at 25 samples (peak 2.00)."]);
    let log = std::fs::read_to_string(report.log.context("missing export log")?)?;
    assert!(log.contains("Frames: 24"));
    assert!(log.contains(&report.warnings[0]));
    assert!(log.ends_with("Export complete\n"));
    Ok(())
}

use super::*;
use crate::{HistoryState, UndoSteps, commit_history, commit_project_edit};
use plastic_core::model::{Canvas, Look, Media, Track, TrackKind};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_render::code_check::changed_draws;
use plastic_render::export::{CodeFrameWorker, Frames};
use std::path::PathBuf;
use std::sync::Arc;

fn project(template: &str) -> Project {
    let graphic = templates::Template::find(template)
        .unwrap()
        .build(&Default::default(), 3.)
        .unwrap();
    let item = |id: &str, at: f64| Item {
        id: id.into(),
        name: "Title".into(),
        start: Time::from_secs_ms(at),
        end: Time::from_secs_ms(at + 3.),
        content: Content::Code {
            media: "title".into(),
            src_in: Time::ZERO,
            look: Look::default(),
        },
        hidden: false,
        z_index: 0.,
        unsupported: Default::default(),
    };
    Project {
        id: "test".into(),
        name: "Test".into(),
        canvas: Canvas {
            width: 320,
            height: 180,
            fps: 30,
            sample_rate: 48000,
        },
        media: [(
            "title".into(),
            Media {
                name: "Title".into(),
                path: Default::default(),
                kind: MediaKind::Code {
                    source: graphic.source,
                    width: 320,
                    height: 180,
                    assets: Default::default(),
                },
            },
        )]
        .into(),
        tracks: vec![Track {
            id: "graphics".into(),
            name: "Graphics".into(),
            kind: TrackKind::Video,
            visible: true,
            locked: false,
            solo: false,
            muted: false,
            items: vec![item("first", 0.), item("copy", 4.)],
            unsupported: Default::default(),
        }],
        provenance: None,
        markers: Vec::new(),
    }
}

#[test]
fn m5_motion_field_edit_undo_redo_is_one_step_and_does_not_change_a_copy() -> Result<()> {
    let base = project("equation-derivation");
    let source = |p: &Project, index: usize| {
        composition(p, &p.tracks[0].items[index])
            .unwrap()
            .1
            .to_owned()
    };
    let before = source(&base, 0);
    let (_, data) = templates::restore(&before).unwrap();
    let mut project = base.clone();
    let mut selected = Some("first".into());
    let mut history = UndoSteps::default();
    let mut future = UndoSteps::default();

    let path = std::env::temp_dir().join(format!("plastic-m5-inspector-{}", std::process::id()));
    std::fs::create_dir(&path)?;
    let scratch = Scratch(path);
    let root = crate::repo_root();
    let cancel = Cancel::new();
    let mut frames = Frames::new(Arc::new(project.clone()), &scratch.0, 320, 180)?;
    frames.use_preview_code_renderer(&root, scratch.0.join("cache"))?;
    let mut worker = CodeFrameWorker::default();
    let selected_frame = 45;
    let copy_frame = 165;
    let jobs = frames.missing_code_jobs(selected_frame)?;
    assert_eq!(jobs.len(), 1);
    worker.render_preview(&jobs[0], &root, &cancel)?;
    let before_pixels = frames.render(selected_frame)?.to_vec();
    assert!(frames.missing_code_jobs(copy_frame)?.is_empty());
    assert_eq!(frames.render(copy_frame)?, before_pixels);

    let raw = r#"[{"latex":"x=2+2","caption":"Add"},{"latex":"x=\\frac{8}{2}"}]"#;
    let next = prepare_change(&project, "first", &data, "steps", raw)?;
    let draws = changed_draws(Some(&project), &next);
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].item.as_deref(), Some("first"));
    graphic_edit::validate(
        &root,
        &scratch.0,
        &graphic_edit::changed_sources(&project, &next),
        &cancel,
    )?;
    assert!(commit_project_edit(
        &mut project,
        &mut selected,
        &mut history,
        &mut future,
        HistoryState {
            project: next,
            selected: Some("first".into())
        }
    ));
    let after = source(&project, 0);
    assert_ne!(before, after);
    assert_eq!(
        templates::restore(&after).unwrap().1["params"]["steps"],
        serde_json::from_str::<Value>(raw)?
    );
    assert_eq!(source(&project, 1), before);
    assert_eq!(
        project.tracks[0].items[0].start,
        base.tracks[0].items[0].start
    );
    assert_eq!(project.tracks[0].items[0].end, base.tracks[0].items[0].end);
    let edited = project.clone();
    frames.set_project(Arc::new(edited.clone()));
    assert!(frames.missing_code_jobs(copy_frame)?.is_empty());
    assert_eq!(frames.render(copy_frame)?, before_pixels);
    let jobs = frames.missing_code_jobs(selected_frame)?;
    assert_eq!(jobs.len(), 1);
    worker.render_preview(&jobs[0], &root, &cancel)?;
    let after_pixels = frames.render(selected_frame)?.to_vec();
    assert_ne!(before_pixels, after_pixels);

    assert!(commit_history(
        &mut project,
        &mut selected,
        &mut history,
        &mut future
    ));
    assert_eq!(project, base);
    assert!(history.is_empty());
    assert_eq!(selected.as_deref(), Some("first"));
    frames.set_project(Arc::new(project.clone()));
    assert!(frames.missing_code_jobs(selected_frame)?.is_empty());
    assert_eq!(frames.render(selected_frame)?, before_pixels);
    assert!(commit_history(
        &mut project,
        &mut selected,
        &mut future,
        &mut history
    ));
    assert_eq!(project, edited);
    frames.set_project(Arc::new(project));
    assert!(frames.missing_code_jobs(selected_frame)?.is_empty());
    assert_eq!(frames.render(selected_frame)?, after_pixels);
    assert_eq!(frames.render(copy_frame)?, before_pixels);
    Ok(())
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn m5_motion_field_edit_rejects_stale_invalid_or_locked_changes() -> Result<()> {
    let mut project = project("explainer-title");
    let base = templates::restore(
        composition(&project, &project.tracks[0].items[0])
            .unwrap()
            .1,
    )
    .unwrap()
    .1;
    assert_eq!(
        prepare_change(&project, "first", &base, "title", "Field notes")?,
        project
    );
    assert!(prepare_change(&project, "first", &base, "accent", "url(https://invalid)").is_err());
    let changed = prepare_change(&project, "first", &base, "title", "Other edit")?;
    assert!(prepare_change(&changed, "first", &base, "title", "Stale draft").is_err());
    project.tracks[0].locked = true;
    assert!(prepare_change(&project, "first", &base, "title", "Locked").is_err());
    Ok(())
}

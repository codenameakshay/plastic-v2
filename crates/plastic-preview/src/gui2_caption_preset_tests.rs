use super::*;
use plastic_render::caption::{CaptionInput, CaptionPainter};
use serde_json::json;

fn fixture() -> Project {
    let caption = |id, start| {
        json!({
            "id": id, "name": id, "type": "caption", "start": start,
            "end": start + 1_411_200_000i64, "text": "Hello again", "words": [],
            "style": {"preset": "classic", "highlight": "#FFFFFF"}
        })
    };
    serde_json::from_value(json!({
        "id": "preset-proof", "name": "Preset proof",
        "canvas": {"width": 320, "height": 180, "fps": 30, "sample_rate": 48000},
        "media": {},
        "tracks":[
            {"id":"c", "name":"Captions", "kind":"caption", "visible":true, "muted":false,
             "items":[caption("first", 0), caption("second", 1_411_200_000i64)]},
            {"id":"locked", "name":"Locked", "kind":"caption", "visible":true, "muted":false,
             "locked":true, "items":[caption("locked-caption", 0)]}
        ]
    }))
    .unwrap()
}

fn paint(item: &Item, painter: &mut CaptionPainter) -> (Vec<u8>, f32, f32) {
    let Content::Caption { text, words, style } = &item.content else {
        panic!("expected caption")
    };
    let frame = painter
        .paint(
            &CaptionInput {
                text,
                words,
                style,
                since_start: Time::from_millis(500),
                project_height: 180,
            },
            320,
            180,
        )
        .unwrap();
    let (pixels, trailing) = frame.raster.rgba.as_chunks::<4>();
    assert!(trailing.is_empty());
    assert!(pixels.iter().any(|pixel| pixel[3] > 0));
    (frame.raster.rgba.clone(), frame.x, frame.y)
}

#[test]
fn scopes_render_real_subject_presets_without_restylizing_locked_captions() {
    let base = fixture();
    let landmark = "landmark";
    let mut painter = CaptionPainter::new();
    let before = paint(&base.tracks[0].items[0], &mut painter);
    let (all, count) = preset_edit(&base, "second", true, landmark);
    assert_eq!(count, 2);
    let all = prepare_project_edit(&base, &all).unwrap().project;
    let rendered = paint(&all.tracks[0].items[0], &mut painter);
    assert_ne!(rendered, before);
    assert_eq!(paint(&all.tracks[0].items[1], &mut painter), rendered);
    assert!(all.tracks[0].items.iter().all(Item::behind_subject));
    assert_eq!(all.tracks[1], base.tracks[1]);

    let (one, count) = preset_edit(&base, "second", false, landmark);
    assert_eq!(count, 1);
    let one = prepare_project_edit(&base, &one).unwrap().project;
    assert_eq!(paint(&one.tracks[0].items[0], &mut painter), before);
    assert_eq!(paint(&one.tracks[0].items[1], &mut painter), rendered);
    assert!(!one.tracks[0].items[0].behind_subject());
    assert!(one.tracks[0].items[1].behind_subject());
    let (other, _) = preset_edit(&base, "second", false, "poster-stack");
    let other = prepare_project_edit(&base, &other).unwrap().project;
    assert!(other.tracks[0].items[1].behind_subject());
    assert_ne!(paint(&other.tracks[0].items[1], &mut painter), rendered);
}

#[test]
fn post_apply_narrowing_and_undo_restore_captions_and_their_video_mattes() {
    let mut base = fixture();
    let video = |id, start| {
        json!({"id":id, "name":id, "type":"video", "start":start,
               "end":start + 1_411_200_000i64, "media":"speaker","src_in":0,
               "look":plastic_core::model::Look::default()})
    };
    base.tracks.push(serde_json::from_value(json!({
        "id":"video", "name":"Video", "kind":"video", "visible":true, "muted":false,
        "items":[video("video-first", 0), video("video-second", 1_411_200_000i64)]
    })).unwrap());
    base.media.insert("speaker".into(), serde_json::from_value(json!({
        "name":"Speaker", "path":"speaker.mp4", "type":"video",
        "width":320, "height":180, "duration":1_411_200_000i64, "has_audio":false
    })).unwrap());
    let mut project = base.clone();
    let mut selected = Some("second".into());
    let (mut history, mut future) = (UndoSteps::default(), UndoSteps::default());
    let (op, count) = preset_edit(&project, "second", true, "landmark");
    let mut next = prepare_project_edit(&project, &op).unwrap();
    next.selected.clone_from(&selected);
    assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future, next));
    let all = project.clone();
    let matte = |item: &Item| matches!(&item.content, Content::Video { look, .. }
        if look.source_mattes.as_ref().is_some_and(|settings| settings.subject_occlusion.is_some()));
    assert!(all.tracks[2].items.iter().all(matte));
    assert_eq!(all.tracks[1], base.tracks[1]);

    assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
    assert_eq!(project, base);
    assert_eq!(selected.as_deref(), Some("second"));
    assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
    assert_eq!(project, all);

    let receipt = Receipt { version: 1, item: "second".into(), preset: "landmark".into(), count };
    assert!(keep_only_selected(&mut project, &mut history, &receipt));
    assert_eq!(project.tracks[0].items[0], base.tracks[0].items[0]);
    assert_eq!(project.tracks[0].items[1], all.tracks[0].items[1]);
    assert_eq!(project.tracks[1], base.tracks[1]);
    assert_eq!(project.tracks[2].items[0], base.tracks[2].items[0]);
    assert_eq!(project.tracks[2].items[1], all.tracks[2].items[1]);
    let only = project.clone();
    assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
    assert_eq!(project, base);
    assert!(history.is_empty());
    assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
    assert_eq!(project, only);
}

#[test]
fn applying_a_plain_preset_all_clears_only_preset_owned_subject_layers() {
    let base = fixture();
    let (subject, _) = preset_edit(&base, "second", false, "landmark");
    let subject = prepare_project_edit(&base, &subject).unwrap().project;
    let manual = Op::Batch { ops: caption_layer::composition_edits(&subject, &["first".into()], true) };
    let mixed = prepare_project_edit(&subject, &manual).unwrap().project;
    assert!(mixed.tracks[0].items.iter().all(Item::behind_subject));

    let (plain, _) = preset_edit(&mixed, "first", true, "classic");
    let plain = prepare_project_edit(&mixed, &plain).unwrap().project;
    assert!(plain.tracks[0].items[0].behind_subject(), "manual layering was lost");
    assert!(!plain.tracks[0].items[1].behind_subject(), "old subject preset left its layering behind");
    assert_eq!(plain.tracks[1], base.tracks[1]);
}

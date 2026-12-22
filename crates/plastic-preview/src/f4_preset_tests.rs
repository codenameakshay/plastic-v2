use super::*;
use crate::f4_presets::{Sample, look_edit, look_edits, looks};
use crate::panels::u1_inspector_color::{Scratch, fixture};
use serde_json::json;

fn plates(dir: &Path) -> Project {
    for (name, color) in [("red", [180, 50, 70]), ("blue", [45, 80, 190])] {
        image::RgbImage::from_pixel(96, 54, image::Rgb(color))
            .save(dir.join(format!("{name}.png"))).unwrap();
    }
    let clip = |id, begin, end| json!({"id": id, "name": id, "type": "image", "media": id,
        "start": Time::from_millis(begin), "end": Time::from_millis(end), "look": Look::default()});
    let media = |name: &str| json!({"name": name, "type": "image", "path": format!("{name}.png"),
        "width": 96, "height": 54});
    fixture(json!([{"id": "stills", "name": "Stills", "kind": "video", "visible": true, "muted": false,
        "items": [clip("red", 0, 1000), clip("blue", 1000, 4000)]}]),
        json!({"red": media("red"), "blue": media("blue")}))
}

const W: u32 = 320;
const H: u32 = 180;

fn frames(project: &Project, dir: &Path) -> Frames {
    Frames::new(Arc::new(project.clone()), dir, W, H).unwrap()
}

fn preview_then_reopen(project: &Project, scratch: &Scratch, edit: &Op, at: Time) -> (Vec<u8>, Project) {
    let dir = scratch.path();
    project.save(dir).unwrap();
    let frame = Sample::new(project, at, edit).unwrap().rgba(dir, W, H).unwrap();
    assert_eq!(Project::load(dir).unwrap(), *project, "preview must not save the edit");
    let applied = prepare_project_edit(project, edit).unwrap().project;
    applied.save(dir).unwrap();
    let reopened = Project::load(dir).unwrap();
    let i = at.frame_ceil(project.canvas.fps);
    assert!(frames(&reopened, dir).render(i).unwrap() == frame, "preview and saved frame must match");
    let original = frames(project, dir).render(i).unwrap().to_vec();
    assert!(original != frame, "the preview must show the proposed change");
    (frame, reopened)
}

#[test]
fn f4_title_preview_matches_reopened_lower_third() {
    let scratch = Scratch::new();
    let project = plates(scratch.path());
    let mut titles = title_catalog("inter lower");
    let chosen = titles.next().unwrap();
    assert!(titles.next().is_none());
    let at = Time::from_millis(500);
    let edit = title_insert(&project, at, chosen);
    let (frame, reopened) = preview_then_reopen(&project, &scratch, &edit, at);
    let white_by_region = |rows: std::ops::Range<usize>| {
        frame.as_chunks::<{ W as usize * 4 }>().0[rows].iter()
            .flat_map(|row| row.as_chunks::<4>().0)
            .filter(|pixel| pixel[..3].iter().all(|&value| value > 220)).count()
    };
    assert_eq!(white_by_region(0..110), 0, "lower third must not land in the center");
    assert!(white_by_region(110..180) > 5, "lower third text must be visible");
    let mut baseline = frames(&project, scratch.path());
    let mut edited = frames(&reopened, scratch.path());
    for time in [0, 110] {
        assert_eq!(baseline.render(time).unwrap(), edited.render(time).unwrap());
    }
}

#[test]
fn f4_transition_preview_matches_reopened_cut() {
    let scratch = Scratch::new();
    let project = plates(scratch.path());
    let mut matches = transition_catalog("simple dissolve");
    let preset = matches.next().unwrap();
    assert!(matches.next().is_none());
    let (edit, sample) = panels::transition_catalog_edit(&project, 0, Time::from_millis(1015),
        Time::from_millis(60), preset.id).unwrap();
    assert!(sample > Time::from_millis(400) && sample < Time::from_millis(1000));
    let (frame, reopened) = preview_then_reopen(&project, &scratch, &edit, sample);
    let center = (usize::try_from(W * (H / 2) + W / 2).unwrap()) * 4;
    assert!(frame[center] > 75 && frame[center + 2] > 75, "the dissolve must mix both plates");
    let mut baseline = frames(&project, scratch.path());
    let mut edited = frames(&reopened, scratch.path());
    for time in [0, 80] {
        assert_eq!(baseline.render(time).unwrap(), edited.render(time).unwrap());
    }
}

#[test]
fn f4_look_preview_matches_reopened_clip_and_none_restores_pixels() {
    let scratch = Scratch::new();
    let mut project = plates(scratch.path());
    let edit = Op::Patch { item: "blue".into(), set: json!({"look": {"color": {"sliders": {
        "exposure": 0.25
    }}}}) };
    ops::apply(&mut project, &edit).unwrap();
    let mut matches = looks("MONOCHROME black");
    let chosen = matches.next().unwrap();
    assert!(matches.next().is_none());
    let (edit, at) = look_edit(&project, "blue", chosen, Time::ZERO).unwrap();
    assert_eq!(at, Time::from_millis(1000), "sample the selected clip, not the previous shot");
    let (rendered, reopened) = preview_then_reopen(&project, &scratch, &edit, at);
    let [r, g, b] = rendered[..3] else { unreachable!() };
    assert!(r.abs_diff(g) <= 2 && r.abs_diff(b) <= 2, "a black and white look must remove chroma");
    assert!(r > 45, "the color grade must not blank the image");
    let (remove, _) = look_edit(&reopened, "blue", looks("none").next().unwrap(), at).unwrap();
    let cleared = prepare_project_edit(&reopened, &remove).unwrap().project;
    assert_eq!(cleared, project, "removing the look must preserve the existing grade");
    let mut source = frames(&project, scratch.path());
    let mut graded = frames(&reopened, scratch.path());
    assert_eq!(source.render(15).unwrap(), graded.render(15).unwrap(), "the other shot must not change");
    assert_eq!(source.render(45).unwrap(), frames(&cleared, scratch.path()).render(45).unwrap());
    project.tracks[0].locked = true;
    assert!(look_edit(&project, "blue", chosen, at).is_none());
}

#[test]
fn a_look_applies_to_every_selected_unlocked_clip_in_one_undo_step() {
    use crate::fx_inspector::tests::{commit, project};
    let project = project();
    let chosen = looks("cinematic").next().unwrap();
    let ids = ["a", "b", "img", "locked"].map(String::from);
    let (op, at, clips) = look_edits(&project, &ids, chosen, Time::from_millis(1500)).unwrap();
    let edited = commit(&project, &op);
    assert_eq!((at, clips), (Time::from_millis(1500), 3), "preview the clip under the playhead");
    assert!(edited.tracks[0].items.iter().all(|item| panels::look_of(item).unwrap().color.lut.is_some()));
    assert_eq!(edited.tracks[1], project.tracks[1]);
    assert!(look_edits(&project, &ids[3..], chosen, at).is_none());
}

#[test]
fn a_library_shader_changes_the_picture_it_covers() {
    let scratch = Scratch::new();
    let project = plates(scratch.path());
    let vhs = plastic_core::shader_presets::get("vhs").unwrap();
    let (edit, at, _) = crate::shader_ui::shader_layer(&project, Time::from_millis(500), Some("red"), vhs).unwrap();
    preview_then_reopen(&project, &scratch, &edit, at);
}

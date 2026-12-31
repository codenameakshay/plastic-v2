use super::*;
use crate::layout_slots::bind_slot;
use crate::panels::u1_inspector_color::{Scratch, fixture};
use plastic_media::encode::Codec;
use plastic_render::export::{ExportOptions, export};
use serde_json::json;
use std::path::Path;

const W: u32 = 96;
const H: u32 = 54;
const FRAME_BYTES: usize = (W * H * 4) as usize;
const RED: [u8; 3] = [192, 45, 55];
const BLUE: [u8; 3] = [36, 78, 210];
const GREEN: [u8; 3] = [42, 168, 79];
const YELLOW: [u8; 3] = [226, 182, 30];
const BLACK: [u8; 3] = [0; 3];

fn fixture_with_layout(dir: &Path) -> Project {
    let mut screen = image::RgbImage::from_pixel(W, H, image::Rgb(RED));
    for (x, _, pixel) in screen.enumerate_pixels_mut() {
        if x >= 53 { *pixel = image::Rgb(YELLOW); }
    }
    screen.save(dir.join("screen.png")).unwrap();
    image::RgbImage::from_pixel(W, H, image::Rgb(BLUE)).save(dir.join("camera.png")).unwrap();
    let image = |id: &str| json!({"name": id, "path": format!("{id}.png"), "type": "image", "width": W, "height": H});
    fixture(json!([
        {"id": "layout", "kind": "layout", "name": "Layout", "visible": true, "muted": false, "items": [{
            "id": "split", "name": "Screen and camera", "type": "layout_switch", "start": Time::from_millis(500),
            "end": Time::from_millis(4500), "preset": "split-horizontal", "slots": [{"slotIndex":0,"trackId":"screen"}]
        }]},
        {"id": "screen", "kind": "video", "name": "Screen", "visible": true, "muted": false, "items": [{
            "id": "screen-clip", "name": "Screen", "type": "image", "media": "screen", "start": Time::ZERO,
            "end": Time::from_millis(5000), "look": plastic_core::model::Look::default()
        }]},
        {"id": "alternate", "kind": "video", "name": "Alternate", "visible": true, "muted": false, "items": []}
    ]), json!({"screen": image("screen"), "camera": image("camera")}))
}

fn target() -> SlotTarget {
    SlotTarget { layout: "split".into(), index: 1 }
}

fn apply(project: &Project, op: &Op) -> Project {
    prepare_project_edit(project, op).unwrap().project
}

fn load_saved(project: &Project, dir: &Path) -> Project {
    project.save(dir).unwrap();
    Project::load(dir).unwrap()
}

fn pixel(frame: &[u8], x: u32, y: u32) -> [u8; 3] {
    let offset = ((y * W + x) * 4) as usize;
    frame[offset..offset + 3].try_into().unwrap()
}

fn at(project: &Project, dir: &Path, index: u64) -> Vec<u8> {
    let mut preview = Frames::new(Arc::new(project.clone()), dir, W, H).unwrap();
    preview.render(index).unwrap().to_vec()
}

fn matches_export(project: &Project, dir: &Path, name: &str, indices: &[u64], samples: &[(u32, u32)]) {
    let start = indices[0];
    let end = indices.last().unwrap() + 1;
    let out = dir.join(format!("{name}.mov"));
    let stats = export(project, dir, &ExportOptions {
        out: out.clone(), frames: Some(start..end), bitrate_mbps: 4, repo_root: repo_root(),
        code_workers: 1, cancel: Default::default(), codec: Codec::ProRes, size: Some((W, H)), fps: None,
    }, &mut |_, _, _| {}).unwrap();
    assert_eq!(stats.frames, end - start);
    let decoded = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-threads", "1", "-i"]).arg(out)
        .args(["-map", "0:v:0", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .output().unwrap();
    assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
    assert_eq!(decoded.stdout.len(), FRAME_BYTES * (end - start) as usize);
    for &index in indices {
        let preview = at(project, dir, index);
        let start = (index - start) as usize * FRAME_BYTES;
        let exported = &decoded.stdout[start..start + FRAME_BYTES];
        for &(x, y) in samples {
            let (left, right) = (pixel(&preview, x, y), pixel(exported, x, y));
            assert!(left.into_iter().zip(right).all(|(a, b)| a.abs_diff(b) <= 8),
                "preview/export differ at frame {index} ({x}, {y}): {left:?} vs {right:?}");
        }
    }
}

#[test]
fn f4_library_slot_fill_and_clear_render_after_reopen_and_history() {
    let scratch = Scratch::new();
    let dir = scratch.path();
    let base = fixture_with_layout(dir);
    let fill = fill_slot(&base, &target(), "camera").unwrap().unwrap();
    let mut project = base.clone();
    let mut selection = Some("split".into());
    let mut undo = UndoSteps::default();
    let mut redo = UndoSteps::default();
    let commit = |project: &mut Project, selection: &mut Option<String>, undo: &mut UndoSteps, redo: &mut UndoSteps, op| {
        let next = HistoryState { project: apply(project, op), selected: selection.clone() };
        assert!(commit_project_edit(project, selection, undo, redo, next));
    };
    commit(&mut project, &mut selection, &mut undo, &mut redo, &fill);
    let filled = load_saved(&project, dir);
    let index = 60;
    let read = |p: &Project| pixel(&at(p, dir, index), 68, 27);
    assert_eq!(read(&base), BLACK, "empty right slot");
    assert_eq!(read(&filled), BLUE, "fill must show the library image in the right slot");
    assert_eq!(pixel(&at(&filled, dir, index), 6, 27), RED, "screen must stay on the left");
    for outside in [1, 145] {
        assert!(at(&base, dir, outside) == at(&filled, dir, outside), "fill is limited to the layout window");
    }
    assert!(fill_slot(&filled, &target(), "camera").unwrap().is_none());
    let clear = bind_slot(&project, "split", 1, None).unwrap();
    commit(&mut project, &mut selection, &mut undo, &mut redo, &clear);
    let cleared = load_saved(&project, dir);
    assert_eq!(read(&cleared), BLACK);
    assert_eq!(cleared, base, "clearing removes the generated timeline clip, not its library file");
    assert!(dir.join("camera.png").is_file());
    assert!(commit_history(&mut project, &mut selection, &mut undo, &mut redo));
    let undo_clear = load_saved(&project, dir);
    assert_eq!(read(&undo_clear), BLUE);
    assert!(commit_history(&mut project, &mut selection, &mut redo, &mut undo));
    assert_eq!(read(&project), BLACK);
    assert_eq!(selection.as_deref(), Some("split"));
    for (name, p) in [("slot-filled", &filled), ("slot-cleared", &cleared), ("slot-undo", &undo_clear), ("slot-redo", &project)] {
        matches_export(p, dir, name, &[index], &[(6, 27), (68, 27)]);
    }
}

#[test]
fn f4_existing_track_replaces_a_library_slot_without_editing_the_track() {
    let scratch = Scratch::new();
    let dir = scratch.path();
    let mut base = fixture_with_layout(dir);
    let fill = fill_slot(&base, &target(), "camera").unwrap().unwrap();
    base = apply(&base, &fill);
    image::RgbImage::from_pixel(W, H, image::Rgb(GREEN)).save(dir.join("alternate.png")).unwrap();
    let mut media = base.media["camera"].clone();
    media.name = "Alternate camera".into();
    media.path = "alternate.png".into();
    base.media.insert("alternate-camera".into(), media);
    let alternate = base.tracks.iter().position(|track| track.id == "alternate").unwrap();
    let mut clip = base.tracks.iter().find(|track| generated_source(track)).unwrap().items[0].clone();
    clip.id = "alternate-clip".into();
    clip.content = Content::Image { media: "alternate-camera".into(), look: Default::default() };
    // An authored track can sit below the other footage. It is revealed by the slot binding.
    base.tracks[alternate].items.push(clip);
    let filled = load_saved(&base, dir);
    let chosen = bind_slot(&base, "split", 1, Some("alternate")).unwrap();
    let rebound = load_saved(&apply(&base, &chosen), dir);
    let source_tracks = |project: &Project| project.tracks.iter()
        .filter(|t| matches!(t.id.as_str(), "screen" | "alternate")).cloned().collect::<Vec<_>>();
    assert_eq!(source_tracks(&filled), source_tracks(&rebound));
    assert_eq!(plastic_core::layout::Frame::at(&rebound, Time::from_millis(2000)).slot("alternate"),
        Some(Slot([0.5, 0., 0.5, 1.])));
    assert_eq!(pixel(&at(&filled, dir, 60), 68, 27), BLUE);
    assert_eq!(pixel(&at(&rebound, dir, 60), 68, 27), GREEN, "the existing track must replace the library clip");
    matches_export(&rebound, dir, "slot-rebound", &[60], &[(6, 27), (68, 27)]);
}

#[test]
fn f4_arrangement_preview_puts_the_library_camera_in_the_inset() {
    let scratch = Scratch::new();
    let dir = scratch.path();
    let base = fixture_with_layout(dir);
    let fill = fill_slot(&base, &target(), "camera").unwrap().unwrap();
    let filled = apply(&base, &fill);
    let time = Time::from_millis(2000);
    let (edit, sample) = LayoutChoice::Arrangement(Preset::PipBottomRight).edit(&filled, time).unwrap();
    let preview = crate::f4_presets::Sample::new(&filled, sample, &edit).unwrap().rgba(dir, W, H).unwrap();
    let reopened = load_saved(&apply(&filled, &edit), dir);
    let index = sample.frame_ceil(reopened.canvas.fps);
    let frame = plastic_core::layout::Frame::at(&reopened, sample);
    assert_eq!(frame.slot("screen"), Some(Slot([0., 0., 1., 1.])), "the card must preserve the chosen screen track");
    assert_eq!(frame.slot("alternate"), None, "the unassigned track must not move into the screen slot");
    assert!(preview == at(&reopened, dir, index), "card preview and reopened layout must agree");
    assert_eq!(pixel(&at(&filled, dir, index), 80, 18), BLUE, "camera originally fills the right half");
    assert_eq!(pixel(&preview, 80, 18), YELLOW, "screen fills the canvas outside the inset");
    assert_eq!(pixel(&preview, 80, 44), BLUE, "the inset must be in front of the screen");
}

#[test]
fn f4_dynamic_zoom_changes_framing_in_preview_and_export_through_undo_redo() {
    let scratch = Scratch::new();
    let dir = scratch.path();
    let base = fixture_with_layout(dir);
    let fill = fill_slot(&base, &target(), "camera").unwrap().unwrap();
    let original = apply(&base, &fill);
    let mut project = original.clone();
    let mut selected = Some("split".into());
    let mut undo = UndoSteps::default();
    let mut redo = UndoSteps::default();
    let time = Time::from_millis(1500);
    let (zoom, sample) = LayoutChoice::DynamicZoom.edit(&project, time).unwrap();
    assert_eq!(sample, Time::from_millis(2500));
    let next = prepare_project_edit(&project, &zoom).unwrap();
    assert!(commit_project_edit(&mut project, &mut selected, &mut undo, &mut redo, next));
    let zoomed = load_saved(&project, dir);
    let index = sample.frame_ceil(project.canvas.fps);
    let x = 24;
    assert_eq!(pixel(&at(&original, dir, index), x, 26), RED);
    assert_eq!(pixel(&at(&zoomed, dir, index), x, 26), YELLOW, "zoom scales screen framing about the canvas center");
    assert_eq!(pixel(&at(&zoomed, dir, index), 68, 26), BLUE, "zoom preserves the camera assignment");
    for outside in [45, 105] {
        assert!(at(&original, dir, outside) == at(&zoomed, dir, outside), "motion starts and ends at normal framing");
    }
    assert!(commit_history(&mut project, &mut selected, &mut undo, &mut redo));
    let undone = load_saved(&project, dir);
    assert!(at(&undone, dir, index) == at(&original, dir, index));
    assert!(commit_history(&mut project, &mut selected, &mut redo, &mut undo));
    let redone = load_saved(&project, dir);
    assert!(at(&redone, dir, index) == at(&zoomed, dir, index));
    for (name, state) in [("zoom-applied", zoomed), ("zoom-undone", undone), ("zoom-redone", redone)] {
        matches_export(&state, dir, name, &[45, index, 105], &[(x, 26), (68, 26)]);
    }
}

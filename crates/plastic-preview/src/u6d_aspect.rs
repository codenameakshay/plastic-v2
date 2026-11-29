use plastic_core::model::{Canvas, Project};

pub(crate) const ASPECTS: [(&str, u32, u32); 6] = [
    ("16:9", 1920, 1080), ("9:16", 1080, 1920), ("1:1", 1080, 1080),
    ("4:5", 1080, 1350), ("4:3", 1440, 1080), ("3:4", 1080, 1440),
];

const LONG_EDGE: u64 = 960;

pub(crate) fn raster(canvas: &Canvas) -> (u32, u32) {
    let longest = u64::from(canvas.width.max(canvas.height).max(1));
    let scale = |side| ((u64::from(side) * LONG_EDGE + longest / 2) / longest).max(1) as u32;
    (scale(canvas.width), scale(canvas.height))
}

pub(crate) fn label(canvas: &Canvas) -> Option<&'static str> {
    ASPECTS.iter().find_map(|&(label, width, height)| {
        (u64::from(canvas.width) * u64::from(height) == u64::from(canvas.height) * u64::from(width))
            .then_some(label)
    })
}

pub(crate) fn change(project: &Project, label: &str) -> Option<Project> {
    let (_, width, height) = ASPECTS.iter().find(|(name, _, _)| *name == label)?;
    if self::label(&project.canvas) == Some(label) { return None; }
    let mut next = project.clone();
    next.canvas.width = *width;
    next.canvas.height = *height;
    Some(next)
}

#[test]
fn u6d_aspect_switch_preserves_project_and_matches_preview_raster() {
    let old: Project = serde_json::from_value(serde_json::json!({
        "id":"p", "name":"Project", "canvas":{"width":1280,"height":720,"fps":60,"sample_rate":44100},
        "media":{}, "tracks":[], "markers":[{"id":"intro","at":0,"name":"Intro"}]
    })).unwrap();
    assert_eq!(label(&old.canvas), Some("16:9"));
    assert_eq!(raster(&old.canvas), (960, 540));
    assert!(change(&old, "16:9").is_none());
    assert!(change(&old, "2:1").is_none());
    let portrait = change(&old, "9:16").unwrap();
    assert_eq!((portrait.canvas.width, portrait.canvas.height), (1080, 1920));
    assert_eq!(raster(&portrait.canvas), (540, 960));
    assert_eq!(raster(&change(&portrait, "4:5").unwrap().canvas), (768, 960));
    let mut restored = portrait;
    restored.canvas.width = old.canvas.width;
    restored.canvas.height = old.canvas.height;
    assert_eq!(restored, old);
}

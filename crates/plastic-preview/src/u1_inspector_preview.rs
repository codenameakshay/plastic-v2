use plastic_core::model::{Content, Item, Project};
use plastic_core::time::Time;

pub(super) fn without_grade(project: &Project, id: &str) -> Option<Project> {
    let (track, item) = plastic_core::ops::find(project, id)?;
    let look = super::panels::look_of(&project.tracks[track].items[item])?;
    if look.grade.is_none() && look.color.is_empty() {
        return None;
    }
    // This copy is sent only to the preview renderer, never to save, history
    // or export. Keep the clip's framing, transitions, mattes and opacity.
    let mut preview = project.clone();
    let look = match &mut preview.tracks[track].items[item].content {
        Content::Video { look, .. } | Content::Image { look, .. }
        | Content::Text { look, .. } | Content::Code { look, .. } => look,
        _ => return None,
    };
    look.grade = None;
    look.color = Default::default();
    Some(preview)
}

pub(super) fn source_endpoint(item: &Item, outgoing: bool, fps: u32) -> Option<(&str, Time)> {
    let Content::Video { media, src_in, speed, .. } = &item.content else { return None };
    if item.end <= item.start {
        return None;
    }
    let first = item.start.frame_ceil(fps);
    let after_last = item.end.frame_ceil(fps);
    let frame = if outgoing { after_last.checked_sub(1)? } else { first };
    let at = if frame < first || frame >= after_last { item.start } else { Time::of_frame(frame, fps) };
    Some((media, plastic_core::motion::source_time(*speed, *src_in, item.start, item.end, at)))
}

#[cfg(test)]
#[path = "w1_ui_wiring_inspector.rs"]
mod w1_ui_wiring_inspector;

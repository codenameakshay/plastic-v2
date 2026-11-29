use plastic_core::{
    layout,
    model::{MediaKind, Project},
    plan::{Source, frame_count, plan_code_frame},
    time::Time,
};
use std::collections::BTreeMap;

pub(super) fn retain_unchanged(
    cache: &mut BTreeMap<u64, Vec<u8>>,
    before: &Project,
    after: &Project,
) {
    let picture_settings = |p: &Project| (p.canvas.width, p.canvas.height, p.canvas.fps);
    if picture_settings(before) != picture_settings(after) {
        cache.clear();
        return;
    }
    if cache.is_empty() || before == after {
        return;
    }
    let media_changed = before.media != after.media;
    let layout_changed = layout::has_controls(before) || layout::has_controls(after);
    let total = frame_count(after);
    cache.retain(|&frame, _| {
        if frame >= total {
            return false;
        }
        // Compare only resident frames. The plan includes both extents, the exact end
        // sample and neighboring transitions, including pre-roll outside an item's span.
        // The warmup plan also includes layers that need an authored subject mask to draw.
        let old = plan_code_frame(before, frame);
        let new = plan_code_frame(after, frame);
        if old != new {
            return false;
        }
        if media_changed && new.iter().any(|layer| {
            let changed = |id| before.media.get(id) != after.media.get(id);
            let source_changed = match layer.source {
                Source::Video { media, .. } | Source::Image { media } => changed(media),
                Source::Code { media, .. } => changed(media)
                    || matches!(after.media.get(media).map(|entry| &entry.kind),
                        Some(MediaKind::Code { assets, .. }) if assets.values().any(|asset| changed(asset.media()))),
                _ => false,
            };
            source_changed || layer.matte.is_some_and(|matte| changed(&matte.media))
        }) {
            return false;
        }
        if layout_changed && !new.is_empty() {
            let at = Time::of_frame(frame, after.canvas.fps);
            let a = layout::Frame::at(before, at);
            let b = layout::Frame::at(after, at);
            if a.zoom != b.zoom || a.dim != b.dim
                || new.iter().any(|layer| a.slot(layer.track_id) != b.slot(layer.track_id))
            {
                return false;
            }
        }
        true
    });
}

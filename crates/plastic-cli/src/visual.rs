use plastic_core::model::{Content, Item, Look, Track};
use plastic_core::motion;
use plastic_core::plan::shows_at_end;
use plastic_core::time::Time;
use std::ops::Range;

pub(crate) struct DrawWindow<'a> {
    pub index: usize,
    pub item: &'a Item,
    pub span: Range<Time>,
    pub transition_in_enabled: bool,
}

/// A bound matte can only duplicate a source clip's coverage. Keep hidden items
/// in the sort because the frame planner uses them to find neighbors.
pub(crate) fn draw_windows(track: &Track) -> impl Iterator<Item = DrawWindow<'_>> {
    let mut items: Vec<_> = track.items.iter().enumerate().filter(|(_, item)| item.bound_matte().is_none()).collect();
    let span_key = |item: &Item| (item.start, item.end);
    items.sort_by_key(|(_, item)| span_key(item));
    let mut last = None;
    let mut previous = None;
    items.into_iter().map(move |(index, item)| {
        if last.is_some_and(|other| span_key(other) < span_key(item)) {
            previous = last;
        }
        last = Some(item);
        let pre_roll = motion::preroll(previous, item).unwrap_or(Time::ZERO);
        let connected_glitch = matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Text { .. })
            && look(item).and_then(|l| l.transition_in.as_ref()).is_some_and(|tr| tr.preset == "glitch")
            && previous.is_some_and(|p| !p.hidden && (p.end - item.start).0.abs() <= Time::from_millis(1).0
                && look(p).is_some_and(|l| l.transition_out.is_some()));
        let end = Time(item.end.0.saturating_add(i64::from(shows_at_end(track, item))));
        DrawWindow { index, item, span: item.start - pre_roll..end, transition_in_enabled: !connected_glitch }
    })
}

pub(crate) fn look(item: &Item) -> Option<&Look> {
    match &item.content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

#[derive(serde::Serialize)]
pub(crate) struct LookWarning {
    pub item: String,
    pub graphic: String,
    pub error: String,
}

/// Render a saved frame. Retry each graphic on its own if prerendering fails.
/// Export continues to use the strict prerender path.
pub(crate) fn render_look_frame(
    frames: &mut plastic_render::export::Frames,
    frame: u64,
    root: &std::path::Path,
) -> anyhow::Result<(Vec<u8>, Vec<LookWarning>)> {
    use plastic_core::plan::{Source, plan_code_frame};
    use plastic_media::cancel::Cancel;
    use plastic_render::export::prerender_code;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    let cancel = Cancel::new();
    plastic_render::export::prerender_retime(frames, frame..frame + 1, &cancel)?;
    let warm = |frames: &mut _| prerender_code(frames, frame..frame + 1, root, 1, &cancel);
    if warm(frames).is_ok() {
        return Ok((frames.render(frame)?.to_vec(), Vec::new()));
    }
    let original = frames.project.clone();
    let mut graphics = BTreeMap::<_, Vec<_>>::new();
    for layer in plan_code_frame(&original, frame) {
        if let Source::Code { media, at } = layer.source {
            graphics.entry((media, at)).or_default().push(layer.item.id.as_str());
        }
    }
    let select = |hide: &dyn Fn(&str) -> bool| {
        let mut project = (*original).clone();
        for item in project.tracks.iter_mut().flat_map(|track| &mut track.items) {
            if matches!(item.content, Content::Code { .. }) && hide(&item.id) {
                item.hidden = true;
            }
        }
        Arc::new(project)
    };
    let mut omitted = BTreeSet::new();
    let mut warnings = Vec::new();
    for ((media, _), items) in graphics {
        // Identical media at identical graphic times share a cache entry.
        frames.set_project(select(&|id| id != items[0]));
        if let Err(error) = warm(frames) {
            let graphic = original.media.get(media).map_or(media, |entry| &entry.name);
            let error = format!("{error:#}");
            for item in items {
                omitted.insert(item);
                warnings.push(LookWarning { item: item.into(), graphic: graphic.into(), error: error.clone() });
            }
        }
    }
    frames.set_project(select(&|id| omitted.contains(id)));
    let result = frames.render(frame).map(|rgba| (rgba.to_vec(), warnings));
    frames.set_project(original);
    result
}

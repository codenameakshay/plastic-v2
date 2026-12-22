use crate::theme;
use plastic_core::model::{Content, Item, Project, Track, TrackKind};
use plastic_core::ops::Op;
use plastic_core::time::Time;

pub use theme::{LABEL_W, RULER_H};
#[path = "u3_clip_edits.rs"]
pub(crate) mod clip_edits;
#[path = "u3_track_edits.rs"]
pub(crate) mod track_edits;

pub const MIN_ZOOM: f32 = 0.01;
pub const MAX_ZOOM: f32 = 2000.;

#[derive(Clone, Copy, PartialEq)]
pub enum Density {
    Compact,
    Standard,
}

impl Density {
    pub fn for_height(height: f32) -> Self {
        if height <= 620. { Self::Compact } else { Self::Standard }
    }
}

pub fn row_height(track: &Track, density: Density) -> f32 {
    if track.items.is_empty() {
        return 8.;
    }
    crate::pro_timeline::track_size().row(medium_row_height(track, density))
}

fn medium_row_height(track: &Track, density: Density) -> f32 {
    if matches!(density, Density::Compact) {
        return theme::ROW_H;
    }
    if track.kind == TrackKind::Audio {
        theme::AUDIO_ROW_H
    } else if track.kind == TrackKind::Video
        && track.items.iter().any(|item| matches!(item.content, Content::Video { .. }))
    {
        theme::VIDEO_ROW_H
    } else {
        theme::STANDARD_ROW_H
    }
}

pub fn height(p: &Project, density: Density) -> f32 {
    RULER_H + tracks_height(p, density)
}

pub fn tracks_height(p: &Project, density: Density) -> f32 {
    p.tracks.iter().map(|track| row_height(track, density)).sum()
}

pub fn rows(p: &Project, density: Density) -> impl Iterator<Item = (f32, f32)> + '_ {
    p.tracks.iter().scan(0., move |top, track| {
        let h = row_height(track, density);
        let row = (*top, h);
        *top += h;
        Some(row)
    })
}

pub fn marker_order(p: &Project) -> Vec<usize> {
    let mut order: Vec<_> = (0..p.markers.len()).collect();
    order.sort_by_key(|&i| p.markers[i].at);
    order
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragMode {
    Move,
    TrimStart,
    TrimEnd,
}

/// An item being dragged: where it started and how far the mouse has gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    pub item: String,
    pub mode: DragMode,
    pub track: usize,
    pub start: Time,
    pub end: Time,
    pub origin_x: f32,
    pub dx: f32,
    pub row: usize,
}

/// Horizontal mapping between timeline seconds and window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Pixels per second.
    pub zoom: f32,
    /// Seconds at the left edge of the lanes.
    pub scroll: f64,
}

impl View {
    pub fn fitted(duration: f64, width: f32) -> Self {
        Self { zoom: (width.max(1.) as f64 / duration.max(0.001)).min(MAX_ZOOM as f64) as f32, scroll: 0. }
    }

    pub fn x_of(&self, t: Time) -> f32 {
        LABEL_W + ((t.secs() - self.scroll) * self.zoom as f64) as f32
    }

    pub fn secs_at(&self, x: f32) -> f64 {
        ((x - LABEL_W) as f64 / self.zoom as f64 + self.scroll).max(0.0)
    }

    pub fn time_at(&self, x: f32) -> Time {
        Time::from_secs_ms(self.secs_at(x))
    }

    /// Seconds shown across `lane_w` pixels.
    pub fn span(&self, lane_w: f32) -> f64 {
        lane_w as f64 / self.zoom as f64
    }

    pub fn visible_times(&self, width: f32) -> (f64, f64) {
        (self.scroll, self.scroll + self.span((width - LABEL_W).max(1.)))
    }

    pub fn playhead_x(&self, at: Time, width: f32) -> Option<f32> {
        let x = self.x_of(at);
        (LABEL_W..width).contains(&x).then_some(x)
    }

    /// Show the destination and as many trim edges of the selected clip as fit.
    pub fn reveal_seek(&mut self, at: Time, width: f32, selected: Option<&Item>) {
        let in_view = self.playhead_x(at, width).is_some();
        let span = self.span((width - LABEL_W).max(1.));
        let margin = self.span(8.).min(span * 0.1);
        let at = at.secs();
        let window = |first: f64, last: f64| {
            (first.min(at), last.max(at))
        };
        let fits = |(first, last): (f64, f64)| last - first <= span - 2. * margin;
        let bounds = selected.and_then(|item| {
            let (start, end) = (item.start.secs(), item.end.secs());
            let full = window(start, end);
            if fits(full) {
                Some(full)
            } else {
                let edge = if (at - start).abs() <= (at - end).abs() { start } else { end };
                let adjacent = window(edge, edge);
                fits(adjacent).then_some(adjacent)
            }
        });
        if let Some((first, last)) = bounds {
            let left = (last + margin - span).max(0.);
            let right = (first - margin).max(left);
            let preferred = if in_view { self.scroll } else { at - span * 0.1 };
            self.scroll = preferred.clamp(left, right);
        } else if !in_view {
            self.scroll = (at - span * 0.1).max(0.);
        }
    }

    /// Scrolls so `t` stays on screen, paging when it runs off the right edge.
    pub fn follow(&mut self, t: Time, lane_w: f32) {
        let s = t.secs();
        let span = self.span(lane_w);
        if s < self.scroll || s > self.scroll + span * 0.95 {
            self.scroll = (s - span * 0.1).max(0.0);
        }
    }

    /// Zooms by `factor` keeping the time under `x` fixed.
    pub fn zoom_at(&mut self, factor: f32, x: f32) {
        let anchor = self.secs_at(x);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = (anchor - (x - LABEL_W) as f64 / self.zoom as f64).max(0.0);
    }
}

pub struct Scrub {
    pub mapping: ScrubMapping,
    pub resume_playback: bool,
}

#[derive(Clone, Copy)]
pub enum ScrubMapping {
    Overview { width: f32, total: u64 },
    Ruler { view: View, width: f32, total: u64 },
}

impl ScrubMapping {
    pub fn is_overview(self) -> bool {
        matches!(self, Self::Overview { .. })
    }

    pub fn frame_at(self, x: f32, fps: u32) -> u64 {
        let frame = match self {
            Self::Overview { width, total } => {
                (f64::from((x / width.max(1.)).clamp(0., 1.)) * total as f64) as u64
            }
            Self::Ruler { view, width, .. } => view.time_at(x.clamp(LABEL_W, width.max(LABEL_W))).frame_ceil(fps),
        };
        frame.min(self.total().saturating_sub(1))
    }

    fn total(self) -> u64 {
        match self {
            Self::Overview { total, .. } | Self::Ruler { total, .. } => total,
        }
    }
}

pub fn scroll_to_row(scroll: f32, (top, height): (f32, f32), lanes: f32, max: f32) -> f32 {
    let offset = if top < scroll {
        top
    } else if top + height > scroll + lanes {
        top + height - lanes
    } else {
        scroll
    };
    offset.clamp(0., max)
}

/// Fit draws time coverage, not individual clip boxes. Do not expand each cut
/// into a minimum-width clip: that paints over gaps in a long project.
pub fn overview_spans(track: &Track, view: View, width: f32) -> Vec<(f32, f32, u32)> {
    let right = LABEL_W + width;
    let mut spans: Vec<(f32, f32, u32)> = Vec::new();
    for item in &track.items {
        let left = view.x_of(item.start).max(LABEL_W) - LABEL_W;
        let end = view.x_of(item.end).min(right) - LABEL_W;
        if left >= end {
            continue;
        }
        let fill = if item.hidden { theme::DISABLED } else { color(&item.content) };
        if let Some(last) = spans.last_mut()
            && last.2 == fill && left >= last.0 && left <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            spans.push((left, end, fill));
        }
    }
    spans
}

/// Track row under panel-relative `y` (0 = top of the timeline panel), if any.
pub fn row_at(p: &Project, y: f32, density: Density) -> Option<usize> {
    let y = y - RULER_H;
    rows(p, density).position(|(top, h)| y >= top && y < top + h)
}

/// The item under `x` on track `row` and what grabbing it there does. The item drawn on top wins.
pub fn hit(p: &Project, view: &View, row: usize, x: f32) -> Option<(usize, DragMode)> {
    hit_in(p, view, row, x, false)
}

pub fn overview_hit(p: &Project, view: &View, row: usize, x: f32) -> Option<(usize, DragMode)> {
    hit_in(p, view, row, x, true)
}

fn hit_in(p: &Project, view: &View, row: usize, x: f32, overview: bool) -> Option<(usize, DragMode)> {
    let track = p.tracks.get(row)?;
    track.items.iter().enumerate().rev().find_map(|(index, item)| {
        let (left, width) = if overview {
            let left = view.x_of(item.start).max(LABEL_W);
            (left, view.x_of(item.end) - left)
        } else {
            clip_pixels(view, item, f32::INFINITY)?
        };
        let right = left + width;
        if !(left..right).contains(&x) {
            return None;
        }
        let edge = crate::theme::TRIM_HANDLE_W.min(width / 3.0);
        let mode = if item.start.secs() >= view.scroll && x - left <= edge {
            DragMode::TrimStart
        } else if right - x <= edge {
            DragMode::TrimEnd
        } else {
            DragMode::Move
        };
        Some((index, mode))
    })
}

pub fn clip_pixels(view: &View, item: &Item, viewport_right: f32) -> Option<(f32, f32)> {
    let start = view.x_of(item.start);
    let end = view.x_of(item.end);
    if end <= LABEL_W || start >= viewport_right {
        return None;
    }
    let left = start.max(LABEL_W);
    Some((left, (end.min(viewport_right) - left - 1.).max(2.)))
}

fn shift(t: Time, dx: f32, view: &View) -> Time {
    let secs = (t.secs() + dx as f64 / view.zoom as f64).max(0.0);
    Time::from_secs_ms(secs)
}

/// The edit a finished drag makes, or None for a click that did not move.
pub fn drag_op(d: &Drag, view: &View, p: &Project) -> Option<Op> {
    let row = drag_row(d, p);
    let to_track = (d.mode == DragMode::Move && row != d.track).then(|| p.tracks[row].id.clone());
    if d.dx.abs() < 1.0 && to_track.is_none() {
        return None;
    }
    let item = d.item.clone();
    Some(match d.mode {
        DragMode::Move => Op::Move {
            item,
            start: shift(d.start, d.dx, view),
            to_track,
        },
        DragMode::TrimStart => Op::TrimStart {
            item,
            start: shift(d.start, d.dx, view),
        },
        DragMode::TrimEnd => Op::TrimEnd {
            item,
            end: shift(d.end, d.dx, view),
        },
    })
}

/// Return the boundary the actual trim operation will commit, with the same
/// one-frame minimum and source limits that apply when the pointer is released.
pub fn trim_preview(d: &Drag, view: &View, p: &Project) -> Option<(Time, Time)> {
    if d.mode == DragMode::Move {
        return None;
    }
    let op = drag_op(d, view, p)?;
    let track = p.tracks.get(d.track)?;
    let item = track.items.iter().find(|i| i.id == d.item)?;
    let mut scratch = Project {
        id: String::new(), name: String::new(), canvas: p.canvas,
        media: item.content.media_sources().filter_map(|id| p.media.get(id).map(|m| (id.into(), m.clone()))).collect(),
        tracks: vec![Track { id: track.id.clone(), name: track.name.clone(), kind: track.kind,
            visible: track.visible, muted: track.muted, locked: track.locked, solo: track.solo,
            items: vec![item.clone()], unsupported: track.unsupported.clone() }],
        provenance: None, markers: vec![],
    };
    plastic_core::ops::apply(&mut scratch, &op).ok()?;
    let next = &scratch.tracks[0].items[0];
    let (old, new) = if d.mode == DragMode::TrimStart { (item.start, next.start) } else { (item.end, next.end) };
    Some((new, new - old))
}

pub fn split_preview(p: &Project, view: View, row: usize, x: f32, overview: bool) -> Option<(String, Time)> {
    let (index, _) = hit_in(p, &view, row, x, overview)?;
    let track = &p.tracks[row];
    let item = &track.items[index];
    let at = Time::of_frame(view.time_at(x).frame_ceil(p.canvas.fps), p.canvas.fps);
    let min = Time::of_frame(1, p.canvas.fps);
    (!track.locked && at > item.start + min && at < item.end - min)
        .then(|| (item.id.clone(), at))
}

/// Pulls the dragged edge(s) onto the nearest item edge, marker or the playhead within `SNAP_PX`.
/// `selection` moves with the dragged item, so its old edges do not count.
pub fn snap(d: &mut Drag, view: &View, p: &Project, playhead: Time, selection: &std::collections::BTreeSet<String>) -> Option<f32> {
    const SNAP_PX: f32 = 8.0;
    let mut edges: Vec<f32> = vec![view.x_of(playhead)];
    edges.extend(p.markers.iter().map(|marker| view.x_of(marker.at)));
    let together = d.mode == DragMode::Move && selection.contains(&d.item);
    for tr in &p.tracks {
        for i in tr.items.iter().filter(|i| i.id != d.item && !(together && selection.contains(&i.id))) {
            edges.push(view.x_of(i.start));
            edges.push(view.x_of(i.end));
        }
    }
    let (a, b) = (view.x_of(d.start), view.x_of(d.end));
    let moving: Vec<f32> = match d.mode {
        DragMode::Move => vec![a, b],
        DragMode::TrimStart => vec![a],
        DragMode::TrimEnd => vec![b],
    };
    let dx = d.dx;
    let best = moving
        .iter()
        .flat_map(|m| edges.iter().map(move |e| (*e, e - (m + dx))))
        .filter(|(_, delta)| delta.abs() <= SNAP_PX)
        .min_by(|(_, x), (_, y)| x.abs().total_cmp(&y.abs()));
    best.map(|(edge, delta)| {
        d.dx += delta;
        edge
    })
}

/// Row and pixel span of the outline drawn while dragging.
pub fn ghost(d: &Drag, view: &View, p: &Project, trim: Option<Time>) -> (usize, f32, f32) {
    let dx = d.dx;
    let (a, b) = (view.x_of(d.start), view.x_of(d.end));
    match d.mode {
        DragMode::Move => (drag_row(d, p), a + dx, b + dx),
        DragMode::TrimStart => (d.track, trim.map_or(a, |at| view.x_of(at)), b),
        DragMode::TrimEnd => (d.track, a, trim.map_or(b, |at| view.x_of(at))),
    }
}

fn drag_row(d: &Drag, p: &Project) -> usize {
    match (p.tracks.get(d.track), p.tracks.get(d.row)) {
        (Some(from), Some(to)) if from.kind == to.kind => d.row,
        _ => d.track,
    }
}

/// Fill colour of an item block, by what it holds.
pub fn color(c: &Content) -> u32 {
    match c {
        Content::Video { .. } => theme::VIDEO,
        Content::Image { .. } => theme::IMAGE,
        Content::Code { .. } => theme::CODE,
        Content::Audio { .. } => theme::AUDIO,
        Content::Caption { .. } => theme::CAPTION,
        Content::Text { .. } => theme::TITLE,
        Content::Adjustment { .. } => theme::ADJUSTMENT,
        Content::LayoutSwitch { .. } | Content::LayoutZoom { .. } => theme::ZOOM,
        Content::Shader(_) => theme::ZOOM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn project() -> Project {
        let item = |id: &str, s, e| Item {
            id: id.into(),
            name: id.into(),
            start: Time::from_millis(s),
            end: Time::from_millis(e),
            content: Content::Video {
                audio_source: None,
                media: "m".into(),
                src_in: Time::ZERO,
                audio: None,
                look: Look::default(),
                speed: Default::default(),
            },
            unsupported: BTreeMap::new(),
            hidden: Default::default(),
            z_index: Default::default(),
        };
        let track = |id: &str, kind, items| Track {
            id: id.into(),
            name: id.into(),
            kind,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            items,
            unsupported: Default::default(),
        };
        Project {
            id: "p".into(),
            name: "p".into(),
            canvas: Canvas {
                width: 1920,
                height: 1080,
                fps: 60,
                sample_rate: 48_000,
            },
            media: BTreeMap::new(),
            tracks: vec![
                track(
                    "v1",
                    TrackKind::Video,
                    vec![item("a", 0, 2000), item("b", 1000, 3000)],
                ),
                track("v2", TrackKind::Video, vec![]),
                track("au", TrackKind::Audio, vec![]),
            ],
            provenance: None,
            markers: vec![],
        }
    }

    const VIEW: View = View {
        zoom: 100.0,
        scroll: 0.0,
    };

    #[test]
    fn maps_time_and_pixels_both_ways() {
        assert_eq!(VIEW.x_of(Time::from_millis(1500)), LABEL_W + 150.0);
        assert_eq!(VIEW.time_at(LABEL_W + 150.0), Time::from_millis(1500));
        assert_eq!(VIEW.time_at(0.0), Time::ZERO);
    }

    #[test]
    fn empty_tracks_collapse_without_changing_the_next_rows_hit_target() {
        let mut p = project();
        let mut empty = p.tracks[0].clone();
        empty.items.clear();
        p.tracks.insert(0, empty);
        for height in [560., 900.] {
            let density = Density::for_height(height);
            assert_eq!(row_at(&p, RULER_H + 7., density), Some(0));
            assert_eq!(row_at(&p, RULER_H + 8., density), Some(1));
        }
    }

    #[test]
    fn fit_coalesces_contiguous_cuts_without_filling_a_gap() {
        let mut p = project();
        let a = p.tracks[0].items[0].clone();
        p.tracks[0].items = [(0, 500), (500, 2_000), (3_000, 4_000)].into_iter()
            .map(|(s, e)| Item { start: Time::from_millis(s), end: Time::from_millis(e), ..a.clone() })
            .collect();
        let view = View::fitted(4., 40.);
        assert_eq!(overview_spans(&p.tracks[0], view, 40.), vec![(0., 20., theme::VIDEO), (30., 40., theme::VIDEO)]);
    }

    #[test]
    fn split_preview_matches_the_frame_that_will_commit() {
        let p = project();
        let (item, at) = split_preview(&p, VIEW, 0, LABEL_W + 51., false).unwrap();
        assert_eq!((item.as_str(), at), ("a", Time::of_frame(31, 60)));
        let mut committed = p.clone();
        plastic_core::ops::apply(&mut committed, &Op::Split { item, at }).unwrap();
        assert_eq!(committed.tracks[0].items[0].end, Time::of_frame(31, 60));
        assert_eq!(committed.tracks[0].items[1].start, Time::of_frame(31, 60));
        assert_eq!(split_preview(&p, VIEW, 0, LABEL_W, false), None);
    }

    #[test]
    fn fit_hit_testing_leaves_drawn_gaps_clickable_as_empty_space() {
        let mut p = project();
        p.tracks[0].items.truncate(1);
        p.tracks[0].items[0].end = Time::from_millis(1_000);
        let view = View::fitted(2., 1.0);
        assert!(overview_hit(&p, &view, 0, LABEL_W + 0.25).is_some());
        assert_eq!(overview_hit(&p, &view, 0, LABEL_W + 0.75), None);
    }

    #[test]
    fn trim_preview_matches_the_clamped_one_frame_boundary() {
        let p = project();
        let drag = Drag { item: "a".into(), mode: DragMode::TrimEnd, track: 0, row: 0,
            start: Time::ZERO, end: Time::from_millis(2_000), origin_x: LABEL_W + 198., dx: -250. };
        let boundary = Time::of_frame(1, 60);
        assert_eq!(trim_preview(&drag, &VIEW, &p), Some((boundary, boundary - Time::from_millis(2_000))));
        let mut committed = p;
        let preview = trim_preview(&drag, &VIEW, &committed).map(|(at, _)| at);
        let (_, _, edge) = ghost(&drag, &VIEW, &committed, preview);
        let op = drag_op(&drag, &VIEW, &committed).unwrap();
        plastic_core::ops::apply(&mut committed, &op).unwrap();
        assert_eq!(edge, VIEW.x_of(committed.tracks[0].items[0].end));
    }

    #[test]
    fn unsorted_markers_keep_project_order_and_draw_in_time_order() {
        use plastic_core::model::Marker;
        let mut p = project();
        p.markers = [("end", 5000), ("start", 1000), ("cut", 2000)].into_iter()
            .map(|(id, ms)| Marker { id: id.into(), name: id.into(), at: Time::from_millis(ms) })
            .collect();
        let band: Vec<_> = marker_order(&p).iter().map(|&i| p.markers[i].id.as_str()).collect();
        assert_eq!(band, ["start", "cut", "end"]);
        assert_eq!(p.markers[0].id, "end");
    }

    #[test]
    fn compact_lanes_fit_the_voice_row_in_an_eight_track_edit() {
        let mut p = project();
        let video = p.tracks[0].clone();
        let mut caption = video.clone();
        caption.kind = TrackKind::Caption;
        let mut empty = video.clone();
        empty.items.clear();
        let mut voice = video.clone();
        voice.kind = TrackKind::Audio;
        p.tracks = vec![caption, video.clone(), video.clone(), empty, video.clone(), video.clone(), video, voice];
        let compact = Density::for_height(560.);
        assert!(height(&p, compact) <= crate::timeline_ui::COMPACT_TIMELINE_MAX);
        assert_eq!(row_at(&p, height(&p, compact) - 1., compact), Some(7));
    }

    #[test]
    fn hit_prefers_the_top_item_and_finds_edges() {
        let p = project();
        assert_eq!(
            hit(&p, &VIEW, 0, LABEL_W + 150.0),
            Some((1, DragMode::Move))
        );
        assert_eq!(hit(&p, &VIEW, 0, LABEL_W + 50.0), Some((0, DragMode::Move)));
        assert_eq!(
            hit(&p, &VIEW, 0, LABEL_W + 101.0),
            Some((1, DragMode::TrimStart))
        );
        assert_eq!(
            hit(&p, &VIEW, 0, LABEL_W + 298.0),
            Some((1, DragMode::TrimEnd))
        );
        assert_eq!(hit(&p, &VIEW, 0, LABEL_W - 1.0), None);
        assert_eq!(hit(&p, &VIEW, 1, LABEL_W + 50.0), None);
        let density = Density::Standard;
        assert_eq!(row_at(&p, RULER_H + row_height(&p.tracks[0], density) + row_height(&p.tracks[1], density) / 2., density), Some(1));
        assert_eq!(row_at(&p, 5.0, density), None);
    }

    #[test]
    fn the_pixels_before_a_cut_still_grab_the_left_clip() {
        let mut p = project();
        p.tracks[0].items[0].end = p.tracks[0].items[1].start;
        assert_eq!(hit(&p, &VIEW, 0, LABEL_W + 98.5), Some((0, DragMode::TrimEnd)));
        assert_eq!(hit(&p, &VIEW, 0, LABEL_W + 100.5), Some((1, DragMode::TrimStart)));
    }

    #[test]
    fn scrolling_past_the_start_does_not_create_a_trim_edge() {
        let p = project();
        let scrolled = View { scroll: 1.5, ..VIEW };
        assert_eq!(hit(&p, &scrolled, 0, LABEL_W + 2.), Some((1, DragMode::Move)));
    }

    #[test]
    fn hit_uses_the_drawn_minimum_width_for_a_single_frame_item() {
        let mut p = project();
        p.tracks[0].items = vec![Item {
            id: "one-frame".into(),
            name: "one-frame".into(),
            start: Time::ZERO,
            end: Time::of_frame(1, 60),
            content: Content::Video {
                audio_source: None,
                media: "m".into(),
                src_in: Time::ZERO,
                audio: None,
                look: Look::default(),
                speed: Default::default(),
            },
            hidden: false,
            z_index: 0.0,
            unsupported: BTreeMap::new(),
        }];
        let zoomed_out = View {
            zoom: 0.5,
            scroll: 0.0,
        };

        assert_eq!(
            hit(&p, &zoomed_out, 0, LABEL_W + 0.9),
            Some((0, DragMode::Move))
        );
    }

    #[test]
    fn hit_ignores_items_scrolled_completely_out_of_view() {
        let p = project();
        let scrolled = View {
            zoom: 100.0,
            scroll: 10.0,
        };

        assert_eq!(hit(&p, &scrolled, 0, LABEL_W + 1.0), None);
    }

    #[test]
    fn wrong_kind_drag_ghost_matches_the_same_track_move() {
        let p = project();
        let drag = Drag {
            item: "b".into(),
            mode: DragMode::Move,
            track: 0,
            start: Time::from_millis(1000),
            end: Time::from_millis(3000),
            origin_x: 0.0,
            dx: 50.0,
            row: 2,
        };
        assert_eq!(
            drag_op(&drag, &VIEW, &p),
            Some(Op::Move {
                item: "b".into(),
                start: Time::from_millis(1500),
                to_track: None
            })
        );
        assert_eq!(ghost(&drag, &VIEW, &p, None).0, 0);
    }

    #[test]
    fn drags_become_ops() {
        let p = project();
        let base = Drag {
            item: "b".into(),
            mode: DragMode::Move,
            track: 0,
            start: Time::from_millis(1000),
            end: Time::from_millis(3000),
            origin_x: 0.0,
            dx: 50.0,
            row: 0,
        };
        assert_eq!(
            drag_op(&base, &VIEW, &p),
            Some(Op::Move {
                item: "b".into(),
                start: Time::from_millis(1500),
                to_track: None
            })
        );
        let other_track = Drag {
            row: 1,
            dx: 0.0,
            ..base.clone()
        };
        assert_eq!(
            drag_op(&other_track, &VIEW, &p),
            Some(Op::Move {
                item: "b".into(),
                start: Time::from_millis(1000),
                to_track: Some("v2".into())
            })
        );
        let wrong_kind = Drag {
            row: 2,
            dx: 0.0,
            ..base.clone()
        };
        assert_eq!(drag_op(&wrong_kind, &VIEW, &p), None);
        let trim = Drag {
            mode: DragMode::TrimEnd,
            dx: -100.0,
            ..base.clone()
        };
        assert_eq!(
            drag_op(&trim, &VIEW, &p),
            Some(Op::TrimEnd {
                item: "b".into(),
                end: Time::from_millis(2000)
            })
        );
        let click = Drag { dx: 0.4, ..base };
        assert_eq!(drag_op(&click, &VIEW, &p), None);
    }

    #[test]
    fn snapping_pulls_edges_onto_neighbours_and_the_playhead() {
        let p = project();
        let mut d = Drag {
            item: "b".into(),
            mode: DragMode::Move,
            track: 0,
            start: Time::from_millis(1000),
            end: Time::from_millis(3000),
            origin_x: 0.0,
            dx: 105.0,
            row: 0,
        };
        // b would start at 2050 ms; a ends at 2000 ms, 5 px away at 100 px/s.
        assert_eq!(snap(&mut d, &VIEW, &p, Time::from_millis(9000), &BTreeSet::new()), Some(VIEW.x_of(Time::from_millis(2000))));
        assert_eq!(d.dx, 100.0);
        let mut far = Drag {
            dx: 130.0,
            ..d.clone()
        };
        assert_eq!(snap(&mut far, &VIEW, &p, Time::from_millis(9000), &BTreeSet::new()), None);
        assert_eq!(far.dx, 130.0);
        let mut trim = Drag {
            mode: DragMode::TrimEnd,
            dx: -3.0,
            ..d
        };
        assert_eq!(snap(&mut trim, &VIEW, &p, Time::from_millis(2950), &BTreeSet::new()), Some(VIEW.x_of(Time::from_millis(2950))));
        assert!((trim.dx - -5.0).abs() < 1e-3, "{}", trim.dx);

        let selection = BTreeSet::from(["a".to_owned(), "b".to_owned()]);
        let mut both = Drag { mode: DragMode::Move, dx: 105.0, ..trim };
        assert_eq!(snap(&mut both, &VIEW, &p, Time::from_millis(9000), &selection), None, "a moves along with b");
        let mut marked = p.clone();
        marked.markers.push(Marker { id: "beat".into(), at: Time::from_millis(2100), name: "Beat".into() });
        assert_eq!(snap(&mut both, &VIEW, &marked, Time::from_millis(9000), &selection), Some(VIEW.x_of(Time::from_millis(2100))));
    }

    #[test]
    fn follow_pages_and_zoom_keeps_anchor() {
        let mut v = VIEW;
        v.follow(Time::from_millis(20_000), 800.0);
        assert!((v.scroll - 19.2).abs() < 1e-9);
        let x = LABEL_W + 200.0;
        let before = v.secs_at(x);
        v.zoom_at(2.0, x);
        assert!((v.secs_at(x) - before).abs() < 1e-9);
    }
}

use super::*;
use crate::chrome::{flex_row, text_button};
use crate::icons::Icon;
use crate::source_preview::{NativeFullscreen, can_toggle_source_fullscreen};
use crate::{theme as t, timeline::Density};
use crate::timeline::{clip_edits, track_edits};
use gpui::{AnyElement, Div, Pixels, Point, Stateful, canvas, point};
use plastic_core::model::{Content, Track, TrackKind};
use plastic_core::time::Time;

const ZOOM_W: f32 = 74.;
const COMPACT_ZOOM_W: f32 = 50.;
const FIT_W: f32 = 52.;
const TOGGLE_W: f32 = 112.;
const MUTE_W: f32 = 68.;
const DIVIDER_W: f32 = 1. + t::XS;
const OVERVIEW_H: f32 = 12.;
pub(crate) const COMPACT_TIMELINE_MAX: f32 = 240.;
const TRACK_CONTROL_W: f32 = t::TRACK_TARGET;
const TRACK_CONTROL_GAP: f32 = 1.;
const TRACK_RIGHT: f32 = 5.;
const TRACK_ACTIONS: [&str; 6] = ["up", "down", "solo", "lock", "mute", "hide"];

fn request_viewer_fullscreen(no_activate: bool, window: &mut impl NativeFullscreen) {
    if can_toggle_source_fullscreen(no_activate, window.is_window_active()) {
        window.toggle_fullscreen();
    }
}

impl Preview {
    pub(crate) fn toggle_viewer_fullscreen(&self, window: &mut Window) {
        request_viewer_fullscreen(self.no_activate, window);
    }
}

#[test]
fn u6d_viewer_fullscreen_requests_entry_and_exit_only_when_active() {
    #[derive(Default)]
    struct RecordingWindow {
        active: bool,
        fullscreen: bool,
        requests: Vec<bool>,
    }
    impl NativeFullscreen for RecordingWindow {
        fn is_window_active(&self) -> bool { self.active }
        fn is_fullscreen(&self) -> bool { self.fullscreen }
        fn toggle_fullscreen(&mut self) {
            self.fullscreen = !self.is_fullscreen();
            self.requests.push(self.fullscreen);
        }
    }
    let mut window = RecordingWindow { active: true, ..Default::default() };
    request_viewer_fullscreen(false, &mut window);
    request_viewer_fullscreen(true, &mut window);
    window.active = false;
    request_viewer_fullscreen(false, &mut window);
    window.active = true;
    request_viewer_fullscreen(false, &mut window);
    assert_eq!(window.requests, [true, false]);
}

fn zoom_slider(zoom: f32, width: f32, measured: &crate::chrome::Measured) -> Stateful<Div> {
    div().id("zoom-slider").relative().w(t::ui(width)).h(t::ui(t::CONTROL_TARGET)).flex_none()
        .flex().items_center().cursor_pointer()
        .tooltip(t::measured_tip("Timeline zoom (+ / −)", measured))
        .child(div().w_full().h(t::ui(2.)).bg(rgb(t::ACCENT)).child(
            div().w(gpui::relative(zoom)).h_full().bg(rgb(t::TERTIARY)),
        ))
        .child(div().absolute().left(gpui::relative(zoom)).top(gpui::relative(0.5))
            .ml(t::ui(-4.5)).mt(t::ui(-4.5)).size(t::ui(9.)).rounded_full().bg(rgb(t::WHITE)))
        .child(measured.mark("timeline_zoom"))
}

fn timeline_toggle(open: bool, compact: bool, measured: &crate::chrome::Measured) -> Stateful<Div> {
    let (label, icon) = if open { ("Hide timeline", Icon::Collapse) } else { ("Show timeline", Icon::Expand) };
    t::keyboard_button(flex_row().id("toggle-timeline").flex_none()
        .h(t::ui(t::CONTROL_TARGET)).min_w(t::ui(t::CONTROL_TARGET)).px(t::ui(t::SM))
        .justify_center().rounded(t::ui(t::SM)).bg(rgb(t::ELEVATED))
        .hover(|s| s.bg(rgb(t::ACCENT))).cursor_pointer().tooltip(t::measured_tip(label, measured))
        .child(icon.draw(rgb(t::SECONDARY), 12.))
        .when(!compact, |button| button.child(label)))
}

#[test]
fn u4b_timeline_zoom_and_toggle_have_28_point_targets() {
    let measured = crate::chrome::Measured::default();
    let mut slider = zoom_slider(0.5, ZOOM_W, &measured);
    let mut toggle = timeline_toggle(false, true, &measured);
    let min_target = Some(t::ui(28.).into());

    assert_eq!(slider.style().size.height, min_target, "zoom slider hit height");
    assert_eq!(toggle.style().size.height, min_target, "timeline toggle hit height");
    assert_eq!(toggle.style().min_size.width, min_target, "icon-only toggle hit width");
}

struct ToolbarLayout {
    // Horizontal bounds of the edit, playback and view groups, in paint order.
    groups: [(f32, f32); 3],
    rows: [u8; 3],
    compact: bool,
    zoom: f32,
    mute: bool,
    detach: bool,
}

impl ToolbarLayout {
    fn new(width: f32, keyframes: bool, mute: bool, detach: bool) -> Self {
        let icon = t::CONTROL_TARGET;
        let gap = 2. * t::XS;
        let transport = 3. * icon + 2. * t::XS;
        let clock = crate::pro_transport::CLOCK_W;
        let playback = transport + crate::playback_rate::PICKER_WIDTH + clock + 2. * t::XS;
        let measure = |compact: bool| {
            let (zoom, toggle) = if compact {
                (COMPACT_ZOOM_W, icon)
            } else {
                (ZOOM_W, TOGGLE_W)
            };
            let edit = crate::pro_tools::palette_width(compact) + icon * (6 + usize::from(keyframes)) as f32
                + DIVIDER_W + t::XS * (6 + usize::from(keyframes)) as f32;
            let view = 4. * icon + toggle + FIT_W + zoom + DIVIDER_W + 7. * t::XS;
            (edit, view, zoom)
        };
        let available = width - 2. * t::MD - 2. * gap - playback;
        let (wide_edit, wide_view, _) = measure(false);
        let audio = |mute: bool, detach: bool| {
            let mute = if mute { MUTE_W + t::XS } else { 0. };
            let detach = if detach { icon + t::XS } else { 0. };
            mute + detach
        };
        let compact = width < 980. || wide_edit + wide_view + audio(mute, detach) > available;
        let (edit, view, zoom) = measure(compact);
        let mute = mute && edit + view + audio(true, false) <= available;
        let detach = detach && edit + view + audio(mute, true) <= available;
        let edit_right = t::MD + edit + audio(mute, detach);
        let view_left = width - t::MD - view;
        let play_min = edit_right + gap;
        let play_max = view_left - gap - playback;
        let (play_left, rows) = if play_max >= play_min {
            (((width - transport) / 2.).clamp(play_min, play_max), [0, 0, 0])
        } else if view_left >= t::MD + playback + gap {
            (t::MD, [0, 1, 1])
        } else {
            (t::MD, [0, 1, 2])
        };
        Self {
            groups: [(t::MD, edit_right), (play_left, play_left + playback), (view_left, width - t::MD)],
            rows, compact, zoom, mute, detach,
        }
    }

    fn height(&self) -> f32 {
        f32::from(self.rows[2] + 1) * t::TOOLBAR_H
    }

    fn group(&self, index: usize) -> Div {
        let (left, right) = self.groups[index];
        flex_row().absolute().left(t::ui(left)).top(t::ui(f32::from(self.rows[index]) * t::TOOLBAR_H))
            .h(t::ui(t::TOOLBAR_H)).w(t::ui(right - left)).gap(t::ui(t::XS))
    }
}

#[test]
fn f1_transport_rectangles_do_not_overlap_at_supported_widths() {
    for width in 840..=1280 {
        let width = width as f32;
        let layout = ToolbarLayout::new(width, true, true, true);
        let [edit, playback, view] = layout.groups;
        assert!(0. <= edit.0 && view.1 <= width);
        assert_eq!(layout.rows, [0, 0, 0], "{width}: toolbar should not wrap");
        assert!(edit.1 + 2. * t::XS <= playback.0, "{width}: {edit:?} vs {playback:?}");
        assert!(playback.1 + 2. * t::XS <= view.0, "{width}: {playback:?} vs {view:?}");
        if width == 840. {
            assert!(layout.compact);
        }
        if width == 1280. {
            assert!(!layout.compact && layout.mute && layout.detach);
            assert_eq!(playback.0 + 46., width / 2.);
        }
    }
}

#[test]
fn zoomed_transport_wraps_before_controls_overlap() {
    for ticks in [-6, 6] {
        let scale = crate::editor_zoom::EditorZoom::from_ticks(ticks).scale();
        for width in [840., 1280.] {
            let width = width / scale;
            let layout = ToolbarLayout::new(width, true, true, true);
            for (index, &(left, right)) in layout.groups.iter().enumerate() {
                assert!(0. <= left && right <= width);
                for after in index + 1..3 {
                    if layout.rows[index] == layout.rows[after] {
                        assert!(right + 2. * t::XS <= layout.groups[after].0);
                    }
                }
            }
        }
    }
}

#[test]
fn minimum_window_keeps_the_rate_picker_on_the_baseline_toolbar_rows() {
    for ticks in crate::editor_zoom::MIN_LEVEL_TICKS..=crate::editor_zoom::MAX_LEVEL_TICKS {
        let scale = crate::editor_zoom::EditorZoom::from_ticks(ticks).scale();
        let layout = ToolbarLayout::new(840. / scale, true, true, true);
        let (left, right) = layout.groups[1];
        assert_eq!(right, left + 244., "transport width at zoom tick {ticks}");
        let expected_rows = match ticks {
            ..=0 => [0, 0, 0],
            1..=4 => [0, 1, 1],
            _ => [0, 1, 2],
        };
        assert_eq!(layout.rows, expected_rows, "minimum width at zoom tick {ticks}");
    }
}

fn track_control_x(n: usize) -> f32 {
    t::LABEL_W
        - TRACK_RIGHT
        - (TRACK_ACTIONS.len() - n - 1) as f32 * (TRACK_CONTROL_W + TRACK_CONTROL_GAP)
        - TRACK_CONTROL_W / 2.
}

fn track_control_left(n: usize) -> f32 {
    track_control_x(n) - TRACK_CONTROL_W / 2.
}

struct TrackHeaderLayout {
    name: (f32, f32),
    menu: f32,
    inline_order: bool,
}

impl TrackHeaderLayout {
    fn new(empty: bool, keyframes: bool) -> Self {
        let menu = if empty {
            track_control_left(0) - TRACK_CONTROL_W - TRACK_CONTROL_GAP
        } else {
            track_control_left(1)
        };
        let left = t::SM + if keyframes { t::CONTROL_TARGET + t::XS } else { 0. };
        Self { name: (left, menu - t::XS), menu, inline_order: empty }
    }
}

fn track_name_tooltip(name: &str, layout: bool) -> String {
    if layout {
        format!("{name} · Select Layout or double-click to rename")
    } else {
        format!("{name} · Rename track")
    }
}

#[test]
fn f1_track_header_keeps_a_stable_name_before_its_controls() {
    for keyframes in [false, true] {
        let layout = TrackHeaderLayout::new(false, keyframes);
        let (left, right) = layout.name;
        assert!(!layout.inline_order);
        assert!(right - left >= 56., "selected track name is squeezed: {left}..{right}");
        assert!(right <= layout.menu && layout.menu + TRACK_CONTROL_W <= track_control_left(2));
    }
    let empty = TrackHeaderLayout::new(true, false);
    assert!(empty.inline_order && empty.name.1 - empty.name.0 >= t::TRACK_TARGET);
    let full = "Captions — interview with a long name";
    assert!(track_name_tooltip(full, false).starts_with(full));
    assert!(track_name_tooltip(full, true).starts_with(full));
}

pub(crate) fn timecode(frame: u64, fps: u32) -> String {
    crate::chrome::timecode_secs(frame as f64 / f64::from(fps))
}

fn ruler_step(zoom: f32) -> f64 {
    [
        0.05, 0.1, 0.25, 0.5, 1., 2., 5., 10., 15., 30., 60., 120., 300., 600., 1800.,
    ]
    .into_iter()
    .find(|step| *step * zoom as f64 >= 102.)
    .unwrap_or_else(|| (102. / (f64::from(zoom) * 3600.)).ceil() * 3600.)
}

const PLAYHEAD_CUE_W: f32 = 96.;

fn ruler_label_range(width: f32, cue_left: Option<bool>) -> std::ops::Range<f32> {
    let reserved = PLAYHEAD_CUE_W + t::XS + t::SM;
    match cue_left {
        Some(true) => reserved..width,
        Some(false) => 0.0..(width - reserved),
        None => 0.0..width,
    }
}

#[test]
fn ruler_labels_stay_out_of_both_playhead_cue_slots() {
    let width = 1032.;
    let label_fits = |x, end| {
        let range = ruler_label_range(width, end);
        x >= range.start && x + t::TIME_W <= range.end
    };
    assert!(label_fits(94., None));
    assert!(!label_fits(94., Some(true)));
    assert!(label_fits(114., Some(true)));
    assert!(label_fits(883., None));
    assert!(!label_fits(883., Some(false)));
    assert!(label_fits(820., Some(false)));
}

pub(crate) fn timeline_panel_height(
    viewport_h: f32, resized: Option<f32>, full_height: impl FnOnce() -> f32,
    row_bottoms: impl Iterator<Item = f32>, keyframes_open: bool,
) -> f32 {
    let min = t::RULER_H + 48.;
    let max = (viewport_h * 0.55 - t::TOOLBAR_H).max(min);
    resized.unwrap_or_else(|| {
        if matches!(Density::for_height(viewport_h), Density::Compact) {
            return full_height().min(COMPACT_TIMELINE_MAX);
        }
        let preferred = viewport_h * if viewport_h <= 680. { 0.24 } else { 0.29 };
        row_bottoms.take_while(|height| *height <= preferred + 22.)
            .min_by(|a, b| (a - preferred).abs().total_cmp(&(b - preferred).abs()))
            .unwrap_or(if keyframes_open { preferred } else { min })
    }).clamp(min, max)
}

pub(crate) fn timeline_region_height(panel: Option<f32>, toolbar: f32, scale: f32) -> f32 {
    panel.map_or(0., |height| height + t::TIMELINE_HANDLE_H * scale)
        + (toolbar + OVERVIEW_H) * scale
}

#[test]
fn four_standard_tracks_take_spare_viewer_height() {
    let viewport = (1280., 901.);
    let heights = [t::STANDARD_ROW_H, t::STANDARD_ROW_H, t::VIDEO_ROW_H, t::AUDIO_ROW_H];
    let bottom = heights.into_iter().scan(t::RULER_H, |bottom, height| {
        *bottom += height;
        Some(*bottom)
    });
    let minimum = t::RULER_H + heights.iter().sum::<f32>();
    let panel = timeline_panel_height(viewport.1, None, || minimum, bottom, false);
    assert_eq!(panel, minimum, "all four tracks fit without scrolling");
    let region = timeline_region_height(Some(panel), t::TOOLBAR_H, 1.);
    assert_eq!(region, 245.);

    let studio_width = viewport.0 - t::RAIL_W - t::LIBRARY_W - t::INSPECTOR_W;
    let stage = |timeline| crate::canvas::fitted_stage(gpui::Bounds {
        origin: point(px(0.), px(0.)),
        size: gpui::size(px(studio_width), px(viewport.1 - t::TITLE_H - timeline)),
    }, false, (1920, 1080)).size;
    assert_eq!(stage(region), stage(timeline_region_height(None, t::TOOLBAR_H, 1.)), "the stage uses only spare matte");
}

impl Preview {
    pub(crate) fn timeline_height(&self, viewport_h: f32) -> f32 {
        let density = Density::for_height(viewport_h);
        let row_bottoms = self.timeline_rows(density).zip(&self.project.tracks)
            .map(|((top, height), track)| t::RULER_H + top + height + self.keyframe_lane_height(track));
        timeline_panel_height(viewport_h, self.chrome.timeline_height, || self.timeline_full_height(density),
            row_bottoms, !self.chrome.expanded_keyframes.is_empty())
    }

    pub fn reveal_selected_track(&mut self, window: &Window) {
        let Some((row, _)) = self.selected.as_deref().and_then(|id| ops::find(&self.project, id)) else {
            return;
        };
        self.reveal_timeline_row(row, f32::from(window.viewport_size().height));
    }

    fn reveal_timeline_row(&mut self, row: usize, viewport: f32) {
        let Some((top, height)) = self.timeline_rows(Density::for_height(viewport)).nth(row) else { return };
        self.chrome.track_scroll = timeline::scroll_to_row(self.track_scroll(viewport), (top, height),
            self.timeline_height(viewport) - t::RULER_H, self.track_scroll_max(viewport));
    }

    pub fn reveal_pending_seek(&mut self, width: f32, height: f32) {
        if !std::mem::take(&mut self.chrome.seek_reveal_pending) {
            return;
        }
        let selection = self.selected.as_deref().and_then(|id| ops::find(&self.project, id));
        if self.chrome.fit_previous.is_none() {
            self.view.reveal_seek(self.playhead(), width,
                selection.map(|(row, item)| &self.project.tracks[row].items[item]));
        }
        if let Some((row, item)) = selection
            && timeline::clip_pixels(&self.view, &self.project.tracks[row].items[item], width).is_some()
        {
            self.reveal_timeline_row(row, height);
        }
    }

    pub fn auxiliary_height(&self, width: f32, height: f32) -> f32 {
        height * 0.78 - self.chrome.title_bar_height() - self.timeline_extent(width, height)
    }

    pub fn timeline_extent(&self, width: f32, height: f32) -> f32 {
        timeline_region_height(self.chrome.timeline.then(|| self.timeline_height(height)),
            self.toolbar_layout(width).height(), self.chrome.editor_zoom.scale())
    }

    pub fn track_scroll(&self, viewport_h: f32) -> f32 {
        self.chrome.track_scroll.clamp(0., self.track_scroll_max(viewport_h))
    }

    pub(crate) fn blocked_row(&self, height: f32) -> Option<usize> {
        let (id, note) = self.blocked_edit.as_ref()?;
        if !self.chrome.timeline || self.note.as_ref() != Some(note) {
            return None;
        }
        let scroll = self.track_scroll(height);
        let end = scroll + self.timeline_height(height) - t::RULER_H;
        self.project.tracks.iter().zip(self.timeline_rows(Density::for_height(height)))
            .position(|(track, (top, h))| &track.id == id && track.locked && top < end && top + h > scroll)
    }

    fn track_scroll_max(&self, viewport_h: f32) -> f32 {
        (self.timeline_full_height(Density::for_height(viewport_h)) - self.timeline_height(viewport_h)).max(0.)
    }

    pub fn timeline_y(&self, y: Pixels, window: &Window) -> f32 {
        let h = f32::from(window.viewport_size().height);
        let local = f32::from(y) - (h - self.timeline_height(h));
        local
            + if local >= t::RULER_H {
                self.track_scroll(h)
            } else {
                0.
            }
    }

    pub fn editor_geometry(&self, window: &Window) -> serde_json::Value {
        let viewport = window.viewport_size();
        let h = f32::from(viewport.height);
        let rows_h = self.timeline_height(h) - t::RULER_H;
        let scroll = self.track_scroll(h);
        let rows: Vec<_> = self.timeline_rows(Density::for_height(h))
            .map(|(top, height)| rows_h - (top + height / 2. - scroll))
            .collect();
        let header = TrackHeaderLayout::new(false, false);
        let (name_left, name_right) = header.name;
        let controls: serde_json::Map<_, _> = TRACK_ACTIONS
            .into_iter()
            .enumerate()
            .skip(2)
            .map(|(n, name)| (name.into(), serde_json::json!(track_control_x(n))))
            .chain([
                ("name".into(), serde_json::json!((name_left + name_right) / 2.)),
                ("menu".into(), serde_json::json!(header.menu + TRACK_CONTROL_W / 2.)),
            ])
            .collect();
        let picture = self.picture_bounds.get().map(|b| {
            [
                f32::from(b.origin.x),
                h - f32::from(b.origin.y + b.size.height),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ]
        });
        let width = f32::from(viewport.width);
        let drawn_zoom = crate::editor_zoom::EditorZoom::from_rendered_rem_size(f32::from(window.rem_size()));
        let scale = drawn_zoom.scale();
        let (ruler_from, ruler_to) = self.view.visible_times(width);
        let drawer = self.chrome.measured.bounds("drawer").map(|bounds| {
            [f32::from(bounds.origin.x), f32::from(bounds.origin.x + bounds.size.width)]
        });
        let waves = self.no_activate.then(|| self.waveform_evidence(width));
        serde_json::json!({
            "viewport": [f32::from(viewport.width), h],
            "picture": picture,
            "editor_zoom": {
                "ticks": drawn_zoom.ticks(),
                "scale": scale,
                "rem_size_px": drawn_zoom.rem_size_px(),
                "measurements": self.chrome.measured.target_sizes(&[
                    "title_export", "toggle_library", "toggle_inspector", "toggle_timeline", "timeline_play", "rail_0",
                ]),
            },
            "drawer_x": drawer, "waveforms": waves, "shader_draft": self.shader_draft_value(),
            "chat_draft_len": self.no_activate.then(|| self.chat_draft_len()).flatten(),
            "chat_scroll": self.no_activate.then(|| self.chat_scroll_position()).flatten(),
            "targets": self.chrome.measured.points(h),
            "timeline": {
                "visible": self.chrome.timeline,
                "label_width": t::LABEL_W, "scroll": self.view.scroll, "zoom": self.view.zoom,
                "ruler_from": ruler_from, "ruler_to": ruler_to,
                "playhead_x": self.chrome.timeline.then(|| self.view.playhead_x(self.playhead(), width)).flatten(),
                "ruler_y": rows_h + t::RULER_H / 2., "rows_y": rows,
                "track_scroll": scroll, "height": self.timeline_height(h),
                "track_controls_x": controls,
                "track_target_sizes": self.no_activate.then(|| self.chrome.measured.track_target_sizes()),
                "fit": self.chrome.fit_previous.is_some(), "split_mode": self.chrome.split_mode,
                "split_preview": self.chrome.split_hover.as_ref().map(|(row, id, at)| serde_json::json!({"row":row,"item":id,"at":at.secs()})),
                "trim_preview": self.drag.as_ref().and_then(|drag| timeline::trim_preview(drag, &self.view, &self.project))
                    .map(|(at, delta)| serde_json::json!({"at":at.secs(), "delta":delta.secs()})),
            }
        })
    }

    fn zoom_slider_at(&mut self, x: f32, left: f32, width: f32, window: &Window) {
        self.chrome.fit_previous = None;
        let fraction = ((x - left) / width).clamp(0., 1.);
        let zoom = timeline::MIN_ZOOM * (timeline::MAX_ZOOM / timeline::MIN_ZOOM).powf(fraction);
        self.view
            .zoom_at(zoom / self.view.zoom, self.zoom_anchor(window));
    }

    fn toggle_fit(&mut self, window: &Window) {
        let lane = Self::lane_width(window);
        if let Some(previous) = self.chrome.fit_previous.take() {
            self.view = previous;
            self.view.follow(self.playhead(), lane);
        } else {
            self.chrome.fit_previous = Some(self.view);
            self.view = View::fitted(self.total as f64 / self.fps as f64, lane - 8.);
            self.chrome.track_scroll = 0.;
        }
    }

    pub fn toggle_split_mode(&mut self) {
        self.chrome.split_mode = !self.chrome.split_mode;
        self.chrome.split_hover = None;
    }

    pub fn timeline_overview(&self) -> bool {
        self.chrome.fit_previous.is_some() || self.view.zoom < 1.
    }

    fn begin_timeline_scrub(&mut self, mapping: timeline::ScrubMapping, x: f32) {
        if self.timeline_scrub.is_some() || self.drag.is_some() {
            return;
        }
        self.timeline_scrub = Some(timeline::Scrub { mapping, resume_playback: self.playing.is_some() });
        let audio = self.audio.take();
        self.pause();
        self.chrome.seek_reveal_pending = false;
        self.seek_with_reveal(mapping.frame_at(x, self.fps), mapping.is_overview());
        if let Some(audio) = audio {
            audio.set_picture_end(0, self.fps);
            retire_edit_audio(audio);
        }
    }

    fn update_timeline_scrub(&mut self, mapping: timeline::ScrubMapping, x: f32) {
        let frame = mapping.frame_at(x, self.fps);
        if frame != self.target {
            self.seek_with_reveal(frame, false);
        }
    }

    fn finish_timeline_scrub(&mut self, x: Option<f32>) {
        let Some(scrub) = self.timeline_scrub.take() else { return; };
        if let Some(x) = x {
            self.update_timeline_scrub(scrub.mapping, x);
        }
        self.chrome.seek_reveal_pending = true;
        if scrub.resume_playback && self.playing.is_none() {
            self.toggle();
        }
    }

    pub(crate) fn timeline_scrub_events(&self, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let mover = entity.clone();
                window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture && let Some(entity) = mover.upgrade() {
                        entity.update(cx, |this, cx| {
                            let Some(scrub) = this.timeline_scrub.as_ref() else { return; };
                            if ev.pressed_button == Some(MouseButton::Left) {
                                this.update_timeline_scrub(scrub.mapping, f32::from(ev.position.x));
                            } else {
                                this.finish_timeline_scrub(None);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        });
                    }
                });
                let release = entity.clone();
                window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture && ev.button == MouseButton::Left
                        && let Some(entity) = release.upgrade()
                    {
                        entity.update(cx, |this, cx| {
                            if this.timeline_scrub.is_some() {
                                this.finish_timeline_scrub(Some(f32::from(ev.position.x)));
                                cx.stop_propagation();
                                cx.notify();
                            }
                        });
                    }
                });
            },
        ).absolute().size(px(0.))
    }

    pub fn move_split_preview(&mut self, position: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if !self.chrome.split_mode {
            return;
        }
        let x = f32::from(position.x);
        let y = self.timeline_y(position.y, window);
        let h = f32::from(window.viewport_size().height);
        let local = f32::from(position.y) - (h - self.timeline_height(h));
        let next = (self.chrome.timeline && x >= t::LABEL_W && local >= t::RULER_H && local < self.timeline_height(h))
            .then(|| self.timeline_row_at(y, Density::for_height(h)))
            .flatten()
            .and_then(|row| timeline::split_preview(&self.project, self.view, row, x, self.timeline_overview()).map(|(item, at)| (row, item, at)));
        if next != self.chrome.split_hover {
            self.chrome.split_hover = next;
            cx.notify();
        }
    }

    fn zoom_anchor(&self, window: &Window) -> f32 {
        self.view
            .x_of(self.playhead())
            .clamp(t::LABEL_W, t::LABEL_W + Self::lane_width(window))
    }

    pub fn move_timeline_controls(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((start, height)) = self.chrome.resize_timeline {
            self.chrome.timeline_height = Some(height + start - f32::from(position.y));
            cx.notify();
        }
        if let Some((left, width)) = self.chrome.drag_zoom {
            self.zoom_slider_at(f32::from(position.x), left, width, window);
            cx.notify();
        }
    }

    pub(crate) fn trim_to_head(&mut self, incoming: bool) {
        let head = self.playhead();
        let Some(item) = self
            .selected_item()
            .filter(|item| item.start < head && head < item.end)
        else {
            self.note = Some("Select a clip and put the playhead inside it to trim.".into());
            return;
        };
        let item = item.id.clone();
        self.edit(if incoming {
            Op::TrimStart { item, start: head }
        } else {
            Op::TrimEnd { item, end: head }
        });
    }

    fn save_snapshot(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(frame) = self.image.clone().filter(|_| self.shown != u64::MAX) else {
            return;
        };
        let suggested = format!("frame-{}.png", self.shown);
        let directory = self.dir.parent().unwrap_or(&self.dir);
        let path = cx.prompt_for_new_path(directory, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = path.await {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let (bgra, (width, height)) = crate::frame_export::frame_pixels(&frame)?;
                        let mut pixels = bgra.to_vec();
                        for pixel in pixels.as_chunks_mut::<4>().0 {
                            pixel.swap(0, 2);
                        }
                        image::save_buffer_with_format(
                            path,
                            &pixels,
                            width,
                            height,
                            image::ColorType::Rgba8,
                            image::ImageFormat::Png,
                        )?;
                        Ok::<_, anyhow::Error>(())
                    })
                    .await;
                let _ = this.update_in(cx, |this, _, cx| {
                    this.note = Some(result.map_or_else(
                        |err| format!("Snapshot failed: {err:#}"),
                        |()| "Snapshot saved".into(),
                    ));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn toolbar_layout(&self, width: f32) -> ToolbarLayout {
        let ids = self.selection_ids();
        let mute = clip_edits::mute_intent(&self.project, &ids);
        let detach = clip_edits::can_detach(&self.project, &ids);
        ToolbarLayout::new(self.chrome.layout_width(width), self.has_keyframe_lanes(), mute.is_some(), detach)
    }

    fn timeline_toolbar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = self.playing.is_some() || self.buffering.is_some();
        let zoom = (self.view.zoom / timeline::MIN_ZOOM).ln()
            / (timeline::MAX_ZOOM / timeline::MIN_ZOOM).ln();
        let keyframes = self.has_keyframe_lanes();
        let mute = clip_edits::mute_intent(&self.project, &self.selection_ids());
        let layout = self.toolbar_layout(width);
        let zoom_width = self.chrome.zoomed_ui_width(layout.zoom);
        use crate::w2_timeline_wiring::Shortcut as TimelineShortcut;
        use crate::x2_bindings::{Command as ShortcutCommand, tip_for};
        flex_row()
            .relative()
            .w_full()
            .h(t::ui(layout.height()))
            .flex_none()
            .bg(rgb(t::BACKGROUND))
            .text_size(t::ui(t::META))
            .child(
                layout.group(0)
                    .child(self.tool_palette(layout.compact, cx))
                    .child(divider())
                    .child(
                        self.chrome.measured.target(t::keyboard_button(t::icon_control("split", Icon::Split, false))
                            .tooltip(t::measured_tip(&tip_for("Split at playhead", ShortcutCommand::Split, cx), &self.chrome.measured)), "split_tool")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.split_at_playhead();
                                cx.notify();
                            })),
                    )
                    .child(
                        self.chrome.measured.target(t::icon_button("trim-start", Icon::TrimIn, &tip_for("Trim start to playhead", ShortcutCommand::TrimStart, cx), false), "trim_start")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trim_to_head(true);
                                cx.notify();
                            })),
                    )
                    .child(
                        self.chrome.measured.target(t::icon_button("trim-end", Icon::TrimOut, &tip_for("Trim end to playhead", ShortcutCommand::TrimEnd, cx), false), "trim_end")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trim_to_head(false);
                                cx.notify();
                            })),
                    )
                    .child(
                        t::icon_button("ripple", Icon::Ripple, &tip_for("Ripple delete", ShortcutCommand::RippleDelete, cx), false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ripple_delete_selected();
                                cx.notify();
                            })),
                    )
                    .child(
                        self.chrome.measured.target(t::icon_button("snap", Icon::Snap,
                            if self.chrome.snap { "Snapping on: clip edges, playhead and markers · Click to turn off" } else { "Snapping off · Click to turn on" },
                            self.chrome.snap), "timeline_snap")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.chrome.snap = !this.chrome.snap;
                                cx.notify();
                            })),
                    )
                    .child(self.chrome.measured.editor_action(
                        t::icon_button("cut-transition", Icon::Effects, &tip_for("Add or edit transition at playhead", ShortcutCommand::Timeline(TimelineShortcut::Transition), cx), false),
                        "timeline_transition_at_playhead", cx, |this, window, cx| {
                            this.transition_at_playhead(window);
                            cx.notify();
                        },
                    ))
                    .when(keyframes, |row| row.child(self.chrome.measured.editor_action(
                        t::icon_button("keyframe-lanes", Icon::Expand, &tip_for("Toggle keyframe lanes", ShortcutCommand::Timeline(TimelineShortcut::KeyframeLanes), cx),
                            !self.chrome.expanded_keyframes.is_empty()),
                        "timeline_keyframe_toggle", cx, |this, _, cx| {
                            this.toggle_keyframe_lanes();
                            cx.notify();
                        },
                    )))
                    .children(mute.filter(|_| layout.mute).map(|mute| self.chrome.measured.editor_action(
                        t::keyboard_button(text_button("clip-mute", if mute { "Mute" } else { "Unmute" }))
                            .w(t::ui(MUTE_W)).justify_center()
                            .tooltip(t::tip(tip_for(
                                if mute { "Mute selected clips" } else { "Unmute selected clips" },
                                ShortcutCommand::Timeline(TimelineShortcut::Mute),
                                cx,
                            ))),
                        "timeline_mute_selected", cx, |this, _, cx| {
                            this.clip_audio_action(None, false);
                            cx.notify();
                        },
                    )))
                    .when(layout.detach, |row| row.child(self.chrome.measured.editor_action(
                        t::icon_button("clip-detach", Icon::Audio, "Detach audio from selected clips", false),
                        "timeline_detach_audio", cx, |this, _, cx| {
                            this.clip_audio_action(None, true);
                            cx.notify();
                        },
                    ))),
            )
            .child(
                layout.group(1)
                    .child(
                        t::icon_button("back", Icon::Previous, &tip_for("Back 5 seconds", ShortcutCommand::SeekBack, cx), false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.seek(this.target.saturating_sub(u64::from(this.fps) * 5));
                                cx.notify();
                            })),
                    )
                    .child(
                        self.chrome.measured.target(t::icon_button(
                            "play",
                            if playing { Icon::Pause } else { Icon::Play },
                            &tip_for(if playing { "Pause" } else { "Play" }, ShortcutCommand::Play, cx),
                            false,
                        ), "timeline_play")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle();
                            cx.notify();
                        })),
                    )
                    .child(self.rate_picker(cx))
                    .child(
                        t::icon_button("forward", Icon::Next, &tip_for("Forward 5 seconds", ShortcutCommand::SeekForward, cx), false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.seek(this.target + u64::from(this.fps) * 5);
                                cx.notify();
                            })),
                    )
                    .child(self.transport_clock(cx)),
            )
            .child(
                layout.group(2)
                    .child(
                        t::icon_button("zoom-out", Icon::Minus, &tip_for("Zoom out", ShortcutCommand::ZoomOut, cx), false).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.chrome.fit_previous = None;
                                this.view.zoom_at(1. / 1.5, this.zoom_anchor(window));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        zoom_slider(zoom, layout.zoom, &self.chrome.measured)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                    if let Some(center) = this.chrome.measured.x("timeline_zoom") {
                                        let left = center - zoom_width / 2.;
                                        this.chrome.drag_zoom = Some((left, zoom_width));
                                        this.zoom_slider_at(f32::from(ev.position.x), left, zoom_width, window);
                                        cx.notify();
                                    }
                                }),
                            ),
                    )
                    .child(
                        t::icon_button("zoom-in", Icon::Plus, &tip_for("Zoom in", ShortcutCommand::ZoomIn, cx), false).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.chrome.fit_previous = None;
                                this.view.zoom_at(1.5, this.zoom_anchor(window));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        self.chrome.measured.target(t::keyboard_button(text_button("fit", if self.chrome.fit_previous.is_some() { "Fitted" } else { "Fit" }))
                            .w(t::ui(FIT_W)).justify_center()
                            .when(self.chrome.fit_previous.is_some(), |b| b.bg(rgb(t::ACCENT)).text_color(rgb(t::TEXT)))
                            .tooltip(t::tip(if self.chrome.fit_previous.is_some() { "Restore editing zoom" } else { "Fit the entire timeline" })), "timeline_fit")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_fit(window);
                                cx.notify();
                            })),
                    )
                    .child(divider())
                    .child(
                        t::icon_button(
                            "snapshot",
                            Icon::Camera,
                            "Save current frame as PNG",
                            false,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.save_snapshot(window, cx)),
                        ),
                    )
                    .child(
                        t::icon_button("fullscreen", Icon::Fullscreen, "Toggle fullscreen (F)", false)
                            .on_click(cx.listener(|this, _, window, _| this.toggle_viewer_fullscreen(window))),
                    )
                    .child(
                        self.chrome.measured.editor_action(
                            timeline_toggle(self.chrome.timeline, layout.compact, &self.chrome.measured)
                                .w(t::ui(if layout.compact { t::CONTROL_TARGET } else { TOGGLE_W })),
                            "toggle_timeline", cx, |this, _, cx| {
                                this.chrome.timeline = !this.chrome.timeline;
                                cx.notify();
                            }),
                    ),
            )
    }

    pub(crate) fn transition_at_playhead(&mut self, window: &Window) {
        let tolerance = Time::from_secs_ms(8. / f64::from(self.view.zoom)).max(Time::of_frame(1, self.fps));
        let Some((focus, add)) = track_edits::transition_at_playhead(
            &self.project, self.playhead(), tolerance, &self.selection_ids(),
        ) else {
            self.note = Some("Put the playhead on a cut between two clips".into());
            return;
        };
        if let Some(op) = add {
            self.edit_with_selection(op, true);
        }
        self.selection.clear();
        self.select_item(focus, false, false);
        self.panel = Some(panels::Panel::Motion);
        self.chrome.set_panel(chrome::SidePanel::Inspector, f32::from(window.viewport_size().width), true);
    }

    fn apply_transition_preset(&mut self, row: Option<usize>, at: Time, preset: browser::TransitionPreset) {
        let tolerance = Time::from_secs_ms(12. / f64::from(self.view.zoom)).min(Time::from_millis(500));
        if let Some(op) = row.and_then(|row| panels::transition_drop_edit(&self.project, row, at, tolerance, preset.id)) {
            self.edit(op);
        } else {
            self.note = Some("Choose an unlocked video track and a cut between clips".into());
        }
    }

    pub(crate) fn apply_transition_preset_at_playhead(&mut self, preset: browser::TransitionPreset) {
        let row = self.selected.as_deref().and_then(|id| ops::find(&self.project, id)).map(|(row, _)| row)
            .or_else(|| self.layout_track.as_ref().and_then(|id| self.project.tracks.iter().position(|track| &track.id == id)));
        self.apply_transition_preset(row, self.playhead(), preset);
    }

    pub fn timeline_area(
        &self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .w_full()
            .when(self.chrome.timeline, |column| {
                column.child(
                    div()
                        .id("timeline-resizer")
                        .relative()
                        .h(t::ui(t::TIMELINE_HANDLE_H))
                        .w_full()
                        .flex_none()
                        .bg(rgb(t::SUNKEN))
                        .hover(|s| s.bg(rgb(t::ACCENT)))
                        .cursor(gpui::CursorStyle::ResizeUpDown)
                        .flex().items_center().justify_center()
                    .child(div().w(t::ui(36.)).h(t::ui(2.)).rounded_full().bg(rgb(t::DISABLED)))
                        .child(self.chrome.measured.mark("timeline_resize"))
                        .tooltip(t::tip("Drag to resize timeline"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                this.chrome.resize_timeline =
                                    Some((f32::from(ev.position.y), this.timeline_height(height)));
                                cx.notify();
                            }),
                        ),
                )
            })
            .child(self.timeline_toolbar(width, cx))
            .child(self.overview(width, cx))
            .when(self.chrome.timeline, |column| {
                column.child(
                    div().flex().w_full().flex_none()
                        .child(div().flex_1().min_w(px(0.))
                            .child(self.timeline_panel(width - pro_meters::METER_W, height, cx)))
                        .child(self.meter_column(self.timeline_height(height))),
                )
            })
    }

    pub(crate) fn clip_audio_ids(&self, context_item: Option<&str>) -> Vec<String> {
        let ids = self.selection_ids();
        match context_item {
            Some(id) if !ids.iter().any(|selected| selected == id) => vec![id.into()],
            _ => ids,
        }
    }

    pub(crate) fn clip_audio_action(&mut self, context_item: Option<&str>, detach: bool) {
        let ids = self.clip_audio_ids(context_item);
        let op = if detach {
            clip_edits::detach_op(&self.project, &ids)
        } else {
            clip_edits::mute_op(&self.project, &ids)
        };
        if let Some(op) = op {
            self.edit_with_selection(op, true);
        } else if detach && clip_edits::can_detach(&self.project, &ids) {
            self.note = Some("Select both clips at each audio crossfade before detaching".into());
        }
    }

    pub fn clip_menu(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::chrome::{menu_row, menu_separator, menu_surface};
        let (id, at) = self.chrome.clip_menu.as_ref()?;
        let (row, index) = ops::find(&self.project, id)?;
        let item = &self.project.tracks[row].items[index];
        let hidden = !item.hidden;
        let silence = self.silence_control(id, cx);
        let processed_audio = self.processed_audio_controls(id, cx);
        let replace = self.can_replace_clip(item).then(|| {
            let id = id.clone();
            self.chrome.measured.editor_action(
                menu_row("clip-replace", Icon::Ripple, "Replace…", "", false),
                "timeline_replace_clip", cx, move |this, window, cx| {
                    this.begin_clip_replacement(&id, window);
                    cx.notify();
                })
        });
        let download = crate::w2_media_save::MediaSave::clip(&self.project, &self.dir, item)
            .map(|save| {
                self.chrome.measured.editor_action(
                    menu_row("clip-download", Icon::Download, "Download clip…", "", false),
                    "timeline_download_clip", cx, move |this, window, cx| {
                        this.chrome.clip_menu = None;
                        save.clone().prompt(this, window, cx);
                        cx.notify();
                    })
            });
        let ids = self.clip_audio_ids(Some(id));
        let audio_actions = [
            clip_edits::mute_intent(&self.project, &ids)
                .map(|mute| ("clip-menu-mute", if mute { "Mute" } else { "Unmute" }, false)),
            clip_edits::can_detach(&self.project, &ids)
                .then_some(("clip-menu-detach", "Detach audio", true)),
        ];
        let can_delete = !self.project.tracks[row].locked;
        let paste_effects = (can_delete && !self.clipboard.is_empty() && crate::fx_inspector::fx_json(item, crate::fx_inspector::Root::Look).is_some())
            .then(|| {
                let ids = ids.clone();
                let key = cx.global::<crate::x2_bindings::Bindings>().label(crate::x2_bindings::Command::PasteEffects);
                self.chrome.measured.editor_action(
                    menu_row("clip-paste-effects", Icon::Effects, "Paste effects", &key, false),
                    "timeline_paste_effects", cx, move |this, window, cx| {
                        this.chrome.clip_menu = None;
                        this.paste_effects(&ids);
                        window.focus(&this.focus);
                        cx.notify();
                    })
            });
        let split_markers = editing::split_at_markers_op(&self.project, id).map(|_| {
            let id = id.clone();
            self.chrome.measured.editor_action(
                menu_row("clip-split-markers", Icon::Split, "Split at markers", "", false),
                "timeline_split_at_markers", cx, move |this, window, cx| {
                    this.chrome.clip_menu = None;
                    this.split_at_markers(&id);
                    window.focus(&this.focus);
                    cx.notify();
                })
        });
        let label_row = can_delete.then(|| self.clip_label_row(&item.id, item.color_label(), cx));
        let menu_h = 10. + t::MENU_ROW + if can_delete { t::MENU_ROW } else { 0. } + if can_delete { t::MENU_ROW + 9. } else { 0. }
            + if processed_audio.is_empty() { 0. } else { 24. }
            + t::MENU_ROW * (audio_actions.iter().flatten().count()
            + usize::from(paste_effects.is_some()) + usize::from(split_markers.is_some())
            + usize::from(download.is_some()) + usize::from(replace.is_some()) + usize::from(silence.is_some())
            + processed_audio.len()) as f32;
        let audio_buttons = audio_actions.into_iter().flatten().map(|(key, label, detach)| {
            let id = id.clone();
            menu_row(key, Icon::Audio, label, "", false)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.chrome.clip_menu = None;
                    this.clip_audio_action(Some(&id), detach);
                    window.focus(&this.focus);
                    cx.notify();
                }))
        }).collect::<Vec<_>>();
        let id = id.clone();
        let delete_id = id.clone();
        let dismiss = |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.chrome.clip_menu = None;
            cx.notify();
        };
        let button = self.chrome.measured.target(
            menu_row("clip-menu-visibility", if hidden { Icon::EyeOff } else { Icon::Eye },
                if hidden { "Hide clip" } else { "Show clip" }, "", false),
            if hidden { "clip_menu_hide" } else { "clip_menu_show" },
        ).on_click(cx.listener(move |this, _, window, cx| {
            this.chrome.clip_menu = None;
            if !editing::track_locked(&this.project, &id) {
                this.edit_with_selection(Op::Patch { item: id.clone(), set: serde_json::json!({"hidden": hidden}) }, true);
            }
            window.focus(&this.focus);
            cx.notify();
        }));
        Some(div().absolute().size_full()
            .child(div().id("clip-menu-dismiss").absolute().size_full().occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
                .on_mouse_down(MouseButton::Right, cx.listener(dismiss)))
            .child(menu_surface("timeline-clip-popover").absolute()
                .left(at.x.clamp(px(t::MD), px((width - t::MENU_W - t::MD).max(t::MD))))
                .top(at.y.clamp(px(t::MD), px((height - menu_h - t::MD).max(t::MD))))
                .child(button).children(label_row).children(paste_effects).children(split_markers).children(audio_buttons).children(silence).children(replace).children(download)
                .when(!processed_audio.is_empty(), |menu| menu.child(div().px(t::ui(t::MD)).h(t::ui(24.))
                    .text_color(rgb(t::SECONDARY)).child("Clean up audio")).children(processed_audio))
                .when(can_delete, |menu| menu.child(menu_separator())
                    .child(menu_row("clip-menu-delete", Icon::Delete, "Delete clip", "⌫", true)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.chrome.clip_menu = None;
                            this.edit(Op::Delete { item: delete_id.clone() });
                            window.focus(&this.focus);
                            cx.notify();
                        })))))
            .into_any_element())
    }

    pub(crate) fn marker_menu(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::chrome::{menu_row, menu_separator, menu_surface};
        let (id, at) = self.chrome.marker_menu.as_ref()?;
        let marker = self.project.markers.iter().find(|marker| marker.id == *id)?;
        let row = |key: &'static str, icon, label, destructive, action: fn(&mut Self, String, String)| {
            let (id, name) = (marker.id.clone(), marker.name.clone());
            self.chrome.measured.editor_action(menu_row(key, icon, label, "", destructive), key, cx, move |this, window, cx| {
                this.chrome.marker_menu = None;
                action(this, id.clone(), name.clone());
                window.focus(&this.focus);
                cx.notify();
            })
        };
        let rename = row("marker_menu_rename", Icon::Text, "Rename marker…", false,
            |this, id, name| this.ask("Marker name", &name, id, crate::DialogEdit::MarkerName));
        let delete = row("marker_menu_delete", Icon::Delete, "Delete marker", true, |this, id, _| this.edit(Op::RemoveMarker { id }));
        let delete_all = row("marker_menu_delete_all", Icon::Delete, "Delete all markers", true, |this, _, _| {
            let ops = this.project.markers.iter().map(|marker| Op::RemoveMarker { id: marker.id.clone() }).collect();
            this.edit_with_selection(Op::Batch { ops }, true);
        });
        let menu_h = 3. * t::MENU_ROW + 20.;
        Some(menu_surface("timeline-marker-popover").absolute()
            .left(at.x.clamp(px(t::MD), px((width - t::MENU_W - t::MD).max(t::MD))))
            .top(at.y.clamp(px(t::MD), px((height - menu_h - t::MD).max(t::MD))))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.chrome.marker_menu = None;
                cx.notify();
            }))
            .child(rename).child(menu_separator()).child(delete)
            .when(self.project.markers.len() > 1, |menu| menu.child(delete_all))
            .into_any_element())
    }

    fn overview(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let fraction = self.target as f32 / self.total.max(1) as f32;
        let duration = self.total.max(1) as f64 / f64::from(self.fps);
        let left = (self.view.scroll / duration).clamp(0., 1.) as f32;
        let span = (self.view.span(width - t::LABEL_W) / duration).clamp(0., 1. - f64::from(left)) as f32;
        div().id("overview-scrub").relative().w_full().h(t::ui(OVERVIEW_H)).flex_none()
            .bg(rgb(t::SUNKEN)).hover(|s| s.bg(rgb(t::RAISED))).cursor_pointer()
            .tooltip(t::tip("Project overview · Click or drag to seek across the whole edit"))
            .child(self.chrome.measured.mark("timeline_overview"))
                .child(div().absolute().top(t::ui(4.)).left_0().right_0().h(t::ui(4.)).bg(rgb(t::TRACK)))
            .child(div().absolute().top(t::ui(3.)).left(gpui::relative(left))
                .w(px((width * span).max(4.))).h(t::ui(6.)).rounded(t::ui(2.)).bg(rgb(t::DISABLED)))
            .child(div().absolute().top(t::ui(5.)).left_0().w(gpui::relative(fraction))
                .h(t::ui(2.)).bg(rgb(t::SELECTION)))
            .child(div().absolute().top(t::ui(3.)).left(gpui::relative(fraction))
                .w(t::ui(3.)).h(t::ui(6.)).rounded(t::ui(1.)).bg(rgb(t::WHITE)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                let width = f32::from(window.viewport_size().width).max(1.);
                if !ev.modifiers.platform && !ev.modifiers.control && !ev.modifiers.alt && !ev.modifiers.shift {
                    this.begin_timeline_scrub(timeline::ScrubMapping::Overview { width, total: this.total }, f32::from(ev.position.x));
                    cx.notify();
                    return;
                }
                let fraction = (f32::from(ev.position.x) / width).clamp(0., 1.);
                this.seek((f64::from(fraction) * this.total as f64) as u64);
                cx.notify();
            }))
    }

    fn timeline_panel(&self, width: f32, height: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let panel_h = self.timeline_height(height);
        let scroll = self.track_scroll(height);
        let track_area = panel_h - t::RULER_H;
        let (from, to) = self.view.visible_times(width);
        let mut lanes = div()
            .relative()
            .flex_none()
            .h(px(track_area))
            .w_full()
            .overflow_hidden()
            .bg(rgb(t::BACKGROUND))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    // Timeline time-to-x mapping is in viewport points; the label
                    // column shares that coordinate system and must not be scaled
                    // independently from the timeline geometry.
                    .w(px(t::LABEL_W))
                    .h_full()
                    .bg(rgb(t::HEADER_COLUMN)),
            );
        let overview = self.timeline_overview();
        let mut blocked = None;
        let blocked_row = self.blocked_row(height);
        let at = self.playhead();
        let selected_track = self
            .selected
            .as_deref()
            .and_then(|id| ops::find(&self.project, id))
            .map(|(n, _)| n)
            .or_else(|| self.layout_track.as_ref().and_then(|id| self.project.tracks.iter().position(|track| &track.id == id)));
        for (n, (track, (top, h))) in self
            .project
            .tracks
            .iter()
            .zip(self.timeline_rows(Density::for_height(height)))
            .enumerate()
        {
            let y = top - scroll;
            lanes = lanes.children(self.render_keyframe_lanes(track, n, y + h, width, track_area, cx));
            if y + h <= 0. || y >= track_area {
                continue;
            }
            if blocked_row == Some(n) {
                blocked = Some((n, y.clamp(0., (track_area - 23.).max(0.))));
            }
            let mut lane = div()
                .absolute()
                .left(px(t::LABEL_W))
                .right_0()
                .top(px(y))
                .h(px(h - 1.))
                .bg(rgb(if track.items.is_empty() {
                    t::BACKGROUND
                } else {
                    t::TRACK
                }));
            if self.selected.is_none() && self.selection.is_empty()
                && let Some(gap) = self.chrome.selected_gap.as_ref().filter(|gap| gap.track == track.id)
            {
                let left = self.view.x_of(gap.range.0).max(t::LABEL_W);
                let right = self.view.x_of(gap.range.1).min(width);
                if right > left {
                    lane = lane.child(div().absolute().left(px(left - t::LABEL_W)).top_0()
                        .w(px(right - left)).h_full().rounded(t::ui(t::XS))
                        .bg(gpui::rgba(0x80aaff22)).border_1().border_color(rgb(t::SELECTION)));
                }
            }
            let coverage = overview.then(|| self.chrome.timeline_art.coverage(
                track, self.view, width - t::LABEL_W, h - 5., cx,
            ));
            let mut indices = None;
            if let Some(coverage) = coverage {
                lane = lane.child(coverage.layer());
                let mut selected: Vec<_> = self.selection.iter().map(String::as_str).chain(self.selected.as_deref())
                    .filter_map(|id| coverage.items.get(id).copied()).collect();
                selected.sort_unstable();
                selected.dedup();
                indices = Some(selected);
            }
            let items = indices.is_none().then(|| track.items.iter()).into_iter().flatten()
                .chain(indices.into_iter().flatten().map(|i| &track.items[i]));
            let mut previous: Option<(&str, f32)> = None;
            let mut reading_caption = None;
            for item in items.filter(|i| i.end.secs() >= from && i.start.secs() <= to) {
                if let Some((x0, w)) = timeline::clip_pixels(&self.view, item, width) {
                    let media_clip = matches!(item.content, Content::Video { .. } | Content::Audio { .. });
                    let repeated = media_clip && previous.is_some_and(|(label, end)| {
                        label == item.name && (end - x0).abs() < 4.
                    });
                    lane = lane.child(self.timeline_clip(item, (x0, w), h, !repeated, track.locked, cx));
                    if !overview && !track.locked && !self.chrome.split_mode && w >= 15.
                        && previous.is_some_and(|(_, end)| (x0 - end - 1.).abs() < 0.15)
                    {
                        lane = lane.child(div().id(gpui::SharedString::from(format!("cut:{}", item.id)))
                            .absolute().left(px(x0 - t::LABEL_W - 3.)).top(px(h / 2. - 4.))
                            .size(px(8.)).rounded_full().bg(rgb(t::PAGE)).border_1()
                            .border_color(gpui::rgba(t::BORDER_STRONG))
                            .cursor(gpui::CursorStyle::ResizeLeftRight)
                            .tooltip(t::tip("Cut point · Trim either side"))
                            .hover(|cue| cue.border_color(rgb(t::SELECTION))));
                    }
                    if w <= 24.
                        && item.start <= at && at < item.end
                        && let Content::Caption { text, .. } = &item.content
                    {
                        reading_caption = Some((text, x0));
                    }
                    previous = Some((&item.name, x0 + w));
                }
            }
            if let Some((text, x)) = reading_caption {
                let available = (width - t::LABEL_W - 20.).max(0.);
                let label_width = available.min(224.);
                let left = (x - t::LABEL_W + 8.).min((available - label_width).max(0.));
                lane = lane.child(div().absolute().left(px(left)).top(px(1.)).h(px(h - 3.))
                    .max_w(px(label_width)).rounded(t::ui(t::XS)).px(t::ui(t::XS))
                    .flex().items_center().bg(rgb(t::CAPTION)).text_color(rgb(t::WHITE))
                    .child(div().truncate().child(t::fit_words(text, label_width - 8., &self.chrome.fonts.ui, cx))));
            }
            if !self.chrome.split_mode && self.drag.is_none()
                && self.playing.is_none() && self.buffering.is_none()
                && self.selected.is_none() && self.selection.is_empty()
                && y >= 0. && y + h <= track_area + 0.1
                && let Some(gap) = self.chrome.selected_gap.as_ref().filter(|gap| gap.track == track.id).map(|gap| gap.range)
            {
                let left = self.view.x_of(gap.0).max(t::LABEL_W);
                let right = self.view.x_of(gap.1).min(width);
                if right - left >= 28. {
                    let button_w = if right - left >= 92. { 88. } else { 24. };
                    let button = if button_w == 24. {
                        t::icon_button(("delete-gap", n), Icon::Ripple, "Delete gap on this track", false)
                    } else {
                        t::keyboard_button(text_button(("delete-gap", n), "Delete gap"))
                            .tooltip(t::tip("Delete gap on this track"))
                    }.w(px(button_w)).h(px(22.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                    let button = self.chrome.measured.editor_action(button, "timeline_delete_gap", cx,
                        |this, _, cx| {
                            this.close_selected_gap();
                            cx.notify();
                        });
                    lane = lane.child(div().absolute()
                        .left(px((left + right - button_w) / 2. - t::LABEL_W))
                        .top(px((h - 22.) / 2.)).child(button));
                }
            }
            lanes = lanes.child(lane);
            if !track.items.is_empty() && y >= 0. && y + h <= track_area + 0.1 {
                lanes = lanes.child(self.track_header(n, track, y, h, selected_track == Some(n), cx));
            } else {
                // Empty lanes stay eight points tall. Their actions live in the
                // Empty tracks popover instead of clipped hit areas.
                lanes = lanes.child(div().absolute().left_0().top(px(y))
                    .w(px(t::LABEL_W)).h(px(h - 1.)).overflow_hidden()
                    .bg(rgb(if track.items.is_empty() { t::HEADER_COLUMN } else { t::TRACK_HEADER }))
                    .when(!track.items.is_empty(), |header| header.child(
                        div().id(("partial-track-name", n)).px(t::ui(t::SM)).truncate()
                            .tooltip(t::tip(track.name.clone())).child(track.name.clone())
                    )));
            }
        }
        if self.project.tracks.is_empty() {
            lanes = lanes.child(
                div()
                    .absolute()
                    .left(px(t::LABEL_W))
                    .right_0()
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(t::TERTIARY))
                    .child("Drop media to start"),
            );
        }
        let max_scroll = self.track_scroll_max(height);
        if max_scroll > 0. {
            let thumb_h = (track_area * track_area / (track_area + max_scroll)).max(18.);
            lanes = lanes.child(div().absolute().right(px(2.))
                .top(px((track_area - thumb_h) * scroll / max_scroll))
                .w(px(3.)).h(px(thumb_h)).rounded_full().bg(gpui::rgba(0xffffff33)));
        }
        let mut feedback = None;
        if let Some(drag) = &self.drag {
            let trim = timeline::trim_preview(drag, &self.view, &self.project);
            let (row, x0, x1) = timeline::ghost(drag, &self.view, &self.project, trim.map(|(at, _)| at));
            if let Some((top, h)) = self.timeline_rows(Density::for_height(height)).nth(row) {
                let x0 = x0.max(t::LABEL_W);
                let snap = self.chrome.snap_edge.filter(|edge|
                    [x0, x1].into_iter().any(|x| (x - edge).abs() <= 0.75)
                        && timeline::drag_op(drag, &self.view, &self.project).is_some());
                lanes = lanes.child(
                    div()
                        .absolute()
                        .left(px(x0))
                        .top(px(top - scroll + 1.))
                        .w(px((x1 - x0).max(2.)))
                        .h(px(h - 2.))
                        .border_1()
                        .border_color(rgb(t::SECONDARY))
                        .rounded(t::ui(t::XS)),
                );
                if let Some((at, delta)) = trim {
                    let sign = if delta < Time::ZERO { "−" } else { "+" };
                    let x = self.view.x_of(at);
                    feedback = Some((x, EditCue::Trim, format!("{sign}{:.3} s", delta.secs().abs())));
                    lanes = lanes.child(edit_guide(x, top - scroll, h, width, EditCue::Trim)
                        .child(self.chrome.measured.mark("timeline_edit_trim")));
                }
                if let Some(edge) = snap {
                    let label = feedback.take().map_or_else(
                        || crate::chrome::timecode_secs(self.view.time_at(edge).secs()),
                        |(_, _, label)| label,
                    );
                    feedback = Some((edge, EditCue::Snap, label));
                    lanes = lanes.child(edit_guide(edge, 0., track_area, width, EditCue::Snap)
                        .child(self.chrome.measured.mark("timeline_edit_snap")));
                }
            }
        }
        if let Some((row, _, at)) = &self.chrome.split_hover
            && let Some((top, h)) = self.timeline_rows(Density::for_height(height)).nth(*row)
        {
            let x = self.view.x_of(*at);
            feedback = Some((x, EditCue::Split, crate::chrome::timecode_secs(at.secs())));
            lanes = lanes.child(edit_guide(x, top - scroll, h, width, EditCue::Split)
                .child(self.chrome.measured.mark("timeline_edit_split")));
        }
        if let Some((row, y)) = blocked {
            let detail = self.note.as_deref().unwrap_or("The edit would change a locked track.");
            let notice = div().id("locked-lane-notice").absolute().left(px(t::LABEL_W + t::SM))
                .w(px(250.)).p(t::ui(t::XS)).rounded(t::ui(t::SM)).occlude()
                .border_1().border_color(rgb(t::CONFLICT)).bg(rgb(t::DIALOG))
                .when(y + 128. > track_area, |p| p.bottom(px((track_area - y - 21.).max(0.))))
                .when(y + 128. <= track_area, |p| p.top(px(y)))
                .child(flex_row().justify_between().text_color(rgb(t::WARNING)).child("Track locked")
                    .child(self.chrome.measured.target(t::keyboard_button(text_button("unlock-lane", "Unlock track").h(px(20.))), "unlock_track")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.track_action(row, "lock");
                            window.focus(&this.focus);
                            cx.notify();
                        })))
                    .child(self.notice_details_button("track", detail, cx)))
                .when(self.details_open("track", detail), |n| n.child(self.notice_detail(detail)));
            lanes = lanes.child(notice);
        }
        let head = self.view.playhead_x(self.playhead(), width);
        let cue_left = head.is_none().then(|| self.playhead().secs() < from);
        div()
            .id("timeline")
            .relative()
            .w_full()
            .h(px(panel_h))
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(t::GUTTER))
            .text_size(t::ui(t::META))
            .child(self.ruler(from..to, feedback, cue_left, cx))
            .child(lanes)
            .children(self.range_overlay(from, to, width, panel_h))
            .children(self.tool_overlay(width, panel_h, cx))
            .when_some(head, |panel, head| {
                panel.child(playhead(head))
            })
            .when_some(cue_left, |panel, left| {
                let icon = if left { Icon::Previous } else { Icon::Next };
                panel.child(t::keyboard_button(text_button("reveal-playhead", "")
                    .child(icon.draw(rgb(t::SELECTION), 14.)).child("Playhead"))
                    .tooltip(t::tip("Reveal playhead"))
                    .w(px(PLAYHEAD_CUE_W)).justify_center()
                    .absolute().top_0()
                    .when(left, |b| b.left(px(t::LABEL_W + t::XS)))
                    .when(!left, |b| b.right(t::ui(t::XS)))
                    .bg(rgb(t::INTERACTION_TINT))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.view.follow(this.playhead(), Self::lane_width(window));
                        cx.notify();
                    })))
            })
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if ev.pressed_button == Some(MouseButton::Left) {
                    if let Some(drag) = this.fade_drag.as_mut() {
                        drag.fade = drag.to(f32::from(ev.position.x));
                        cx.notify();
                    }
                } else if this.fade_drag.is_some() {
                    this.finish_fade_drag();
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                if this.fade_drag.is_some() {
                    this.finish_fade_drag();
                    cx.notify();
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                if this.fade_drag.is_some() {
                    this.finish_fade_drag();
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, preset: &browser::TransitionPreset, window, cx| {
                if this.editor_modal_open() || this.prompt.is_some() { return; }
                let position = window.mouse_position();
                let x = f32::from(position.x);
                let height = f32::from(window.viewport_size().height);
                let local_y = f32::from(position.y) - (height - this.timeline_height(height));
                if x >= t::LABEL_W && local_y >= t::RULER_H {
                    let row = this.timeline_row_at(this.timeline_y(position.y, window), Density::for_height(height));
                    this.apply_transition_preset(row, this.view.time_at(x), *preset);
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                let x = f32::from(ev.position.x);
                if x < t::LABEL_W {
                    return;
                }
                let height = f32::from(window.viewport_size().height);
                let row = this.timeline_row_at(this.timeline_y(ev.position.y, window), Density::for_height(height));
                let hit = if this.timeline_overview() { timeline::overview_hit } else { timeline::hit };
                this.chrome.gap_menu = None;
                this.chrome.track_menu = None;
                this.chrome.clip_menu = None;
                if let Some(row) = row.filter(|row| !this.project.tracks[*row].locked) {
                    if let Some((index, _)) = hit(&this.project, &this.view, row, x) {
                        this.chrome.clip_menu = Some((this.project.tracks[row].items[index].id.clone(), ev.position));
                    } else if !this.chrome.split_mode {
                        this.select_timeline_gap(row, this.view.time_at(x), Some(ev.position));
                    }
                    window.focus(&this.focus);
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    let x = f32::from(ev.position.x);
                    let viewport = window.viewport_size();
                    let height = f32::from(viewport.height);
                    let local_y = f32::from(ev.position.y) - (height - this.timeline_height(height));
                    if x >= t::LABEL_W && (0. ..t::RULER_H).contains(&local_y)
                        && !ev.modifiers.platform && !ev.modifiers.control && !ev.modifiers.alt && !ev.modifiers.shift
                    {
                        this.chrome.snap_edge = None;
                        this.chrome.selected_gap = None;
                        this.chrome.gap_menu = None;
                        this.begin_timeline_scrub(
                            timeline::ScrubMapping::Ruler { view: this.view, width: f32::from(viewport.width), total: this.total },
                            x,
                        );
                        cx.notify();
                        return;
                    }
                    if x >= t::LABEL_W {
                        this.timeline_down(
                            x,
                            this.timeline_y(ev.position.y, window),
                            Density::for_height(height),
                            ev.modifiers.platform,
                            ev.modifiers.shift,
                        );
                        cx.notify();
                    }
                }),
            )
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                let viewport_h = f32::from(window.viewport_size().height);
                let (dx, dy) = match ev.delta {
                    ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                    ScrollDelta::Lines(l) => (l.x * 20., l.y * 20.),
                };
                if ev.modifiers.platform {
                    this.chrome.fit_previous = None;
                    this.view.zoom_at(
                        if dy > 0. { 1.1 } else { 1. / 1.1 },
                        f32::from(ev.position.x),
                    );
                } else if this.track_scroll_max(viewport_h) > 0.
                    && (ev.modifiers.shift
                        || (f32::from(ev.position.x) < t::LABEL_W && dy.abs() > dx.abs()))
                {
                    this.chrome.track_scroll -= if dy.abs() > dx.abs() { dy } else { dx };
                    this.chrome.track_scroll = this.track_scroll(viewport_h);
                } else if this.chrome.fit_previous.is_none() {
                    let d = if dx.abs() > dy.abs() { -dx } else { -dy };
                    this.view.scroll = (this.view.scroll + f64::from(d / this.view.zoom)).max(0.);
                }
                cx.notify();
            }))
    }

    fn ruler(&self, visible: std::ops::Range<f64>, feedback: Option<(f32, EditCue, String)>,
        cue_left: Option<bool>, cx: &mut Context<Self>) -> impl IntoElement {
        let (from, to) = (visible.start, visible.end);
        let view = self.view;
        let step = ruler_step(view.zoom);
        let minor = step
            / if step * f64::from(view.zoom) >= 160. {
                20.
            } else {
                10.
            };
        let px_at = move |s: f64| ((s - view.scroll) * f64::from(view.zoom)) as f32;
        let mut ticks = div()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, (), window, _| {
                        let mut n = (from / minor).ceil() as u64;
                        let last = (to / minor).floor() as u64;
                        let group = (step / minor).round() as u64;
                        while n <= last {
                            let x = px_at(n as f64 * minor);
                            let h = if n.is_multiple_of(group) { 6. } else { 3. };
                            window.paint_quad(gpui::fill(
                                Bounds {
                                    origin: bounds.origin + point(px(x.floor()), px(0.)),
                                    size: size(px(1.), px(h)),
                                },
                                gpui::rgba(t::BORDER_STRONG),
                            ));
                            n += 1;
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        let labels = ruler_label_range(px_at(to), cue_left);
        let badge = feedback.and_then(|(x, cue, label)| {
            let width = label.chars().count() as f32 * 7.25 + 30.;
            let limits = (labels.start + 8.)..(labels.end - 8.);
            edit_badge_left(x - t::LABEL_W, width, limits).map(|left| (left, width, cue, label))
        });
        let mut at = (from / step).ceil() * step;
        while at <= to {
            let left = px_at(at) + 3.;
            let label = crate::chrome::timecode_secs(at);
            let width = t::TIME_W + label.len().saturating_sub(12) as f32 * t::META;
            if left + width + t::XS > labels.end { break; }
            if left >= labels.start && !badge.as_ref().is_some_and(|(edge, span, _, _)|
                left < edge + span + 4. && left + width + 4. > *edge) {
                ticks = ticks.child(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(6.))
                        .line_height(px(14.))
                        .text_size(t::ui(t::META))
                        .font_family(self.chrome.fonts.mono.clone())
                        .text_color(rgb(t::SECONDARY))
                        .child(label),
                );
            }
            at += step;
        }
        let mut markers = self.marker_order.iter().copied()
            .map(|i| (i, &self.project.markers[i]))
            .skip_while(|(_, m)| m.at.secs() < from)
            .take_while(|(_, m)| m.at.secs() <= to)
            .peekable();
        while let Some((i, marker)) = markers.next() {
            let x = px_at(marker.at.secs());
            if x < labels.start { continue; }
            let next = markers.peek().map_or(labels.end, |(_, marker)| px_at(marker.at.secs()).min(labels.end));
            let next = badge.as_ref().map_or(next, |(edge, span, _, _)| {
                if x < *edge { next.min(*edge) } else if x < edge + span { x } else { next }
            });
            let width = (next - x - 3.).clamp(0., 150.);
            if width < 4. { continue; }
            ticks = ticks.child(
                flex_row()
                    .id(("marker-label", i))
                    .absolute()
                    .left(px(x))
                    .top(px(16.))
                    .w(px(width))
                    .h(px(12.))
                    .gap(px(3.))
                    .overflow_hidden()
                    .line_height(px(12.))
                    .text_size(t::ui(t::BADGE_TEXT))
                    .text_color(rgb(t::WARNING))
                    .tooltip(t::tip(marker.name.clone()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, cx.listener({
                        let id = marker.id.clone();
                        move |this, ev: &MouseDownEvent, _, cx| {
                            this.chrome.clip_menu = None;
                            this.chrome.gap_menu = None;
                            this.chrome.track_menu = None;
                            this.chrome.marker_menu = Some((id.clone(), ev.position));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener({
                        let at = marker.at;
                        move |this, _, _, cx| {
                            this.seek(at.frame_ceil(this.fps));
                            cx.notify();
                        }
                    }))
                    .child(div().flex_none().w(px(2.)).h(px(8.)).rounded_full().bg(rgb(t::WARNING)))
                    .when(width > 20., |marker_label| {
                        marker_label.child(div().truncate().child(marker.name.clone()))
                    }),
            );
        }
        if let Some((left, width, cue, label)) = badge {
            let mark = match cue {
                EditCue::Split => Icon::Scissors.draw(rgb(t::TEXT), 12.).into_any_element(),
                EditCue::Trim => Icon::TrimIn.draw(rgb(t::TEXT), 12.).into_any_element(),
                EditCue::Snap => diamond().into_any_element(),
            };
            ticks = ticks.child(flex_row().absolute().left(px(left)).bottom_0().w(px(width)).h(px(21.))
                .px(px(6.)).gap(px(5.)).rounded(t::ui(t::XS)).bg(rgb(t::DIALOG))
                .border_1().border_color(gpui::rgba(t::BORDER_STRONG))
                .child(mark).child(div().font_family(self.chrome.fonts.mono.clone()).child(label)));
        }
        let compact_header = self.chrome.layout_width(t::LABEL_W) < 200.;
        flex_row()
            .h(px(t::RULER_H))
            .gap_0()
            .flex_none()
            .bg(rgb(t::ELEVATED))
            .border_b_1()
            .border_color(rgb(t::BACKGROUND))
            .child(
                flex_row()
                    .relative()
                    .h_full()
                    .w(px(t::LABEL_W))
                    .flex_none()
                    .px(t::ui(if compact_header { t::SM } else { t::MD }))
                    .when(compact_header, |header| header.gap_0())
                    .justify_between()
                    .border_r_1()
                    .border_color(gpui::rgba(t::BORDER))
                    .child(crate::chrome::section_heading("Tracks").min_w(px(0.)).truncate()
                        .text_color(rgb(t::SECONDARY)))
                    .child(
                        flex_row()
                            .gap_0()
                            .children(self.track_size_buttons(cx))
                            .when(self.project.tracks.iter().any(|track| track.items.is_empty()), |row| {
                                let button = t::icon_button("empty-tracks", Icon::Panel, "Empty tracks", self.chrome.empty_tracks_open);
                                row.child(button.h(t::ui(t::TRACK_TARGET)).max_h(px(t::RULER_H)).relative()
                                    .child(self.chrome.measured.mark_track_button("track:empty-toggle"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.chrome.empty_tracks_open = !this.chrome.empty_tracks_open;
                                        cx.notify();
                                    })))
                            })
                            .child(
                                t::icon_button(
                                    "add-video-track",
                                    Icon::Video,
                                    "Add video track",
                                    false,
                                )
                                .max_h(px(t::RULER_H)).relative()
                                .child(self.chrome.measured.mark_track_button("track:add-video"))
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.add_track(TrackKind::Video);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                t::icon_button(
                                    "add-audio-track",
                                    Icon::Audio,
                                    "Add audio track",
                                    false,
                                )
                                .max_h(px(t::RULER_H)).relative()
                                .child(self.chrome.measured.mark_track_button("track:add-audio"))
                                .child(self.chrome.measured.mark("add_audio_track"))
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.add_track(TrackKind::Audio);
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .child(ticks)
    }

    fn finish_fade_drag(&mut self) {
        let Some(drag) = self.fade_drag.take() else { return };
        if editing::track_locked(&self.project, &drag.item) {
            return;
        }
        if let Some((row, index)) = ops::find(&self.project, &drag.item)
            && let Some(op) = pro_timeline::fade_op_for_revision(
                &drag, &self.project.tracks[row].items[index], self.project_edit_version,
            )
        {
            self.edit_with_selection(op, true);
        }
    }

    fn track_size_buttons(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let current = pro_timeline::track_size();
        pro_timeline::TrackSize::ALL.into_iter().map(|(size, label, hint)| {
            let button = t::keyboard_button(text_button(size.id(), label)).tooltip(t::tip(hint))
                .w(t::ui(22.)).h(t::ui(t::TRACK_TARGET)).max_h(px(t::RULER_H)).px_0().justify_center()
                .bg(gpui::rgba(t::CLEAR)).text_color(rgb(if size == current { t::TEXT } else { t::SECONDARY }))
                .when(size == current, |button| button.bg(rgb(t::ACCENT)));
            self.chrome.measured.editor_action(button, size.id(), cx, move |this, _, cx| {
                pro_timeline::set_track_size(size);
                this.chrome.timeline_art.project_changed();
                cx.notify();
            })
        }).collect()
    }

    fn clip_label_row(&self, id: &str, current: Option<&str>, cx: &mut Context<Self>) -> Div {
        let swatch = |name: Option<&'static str>, color: Option<u32>| {
            let id = id.to_owned();
            let on = name == current;
            let slug = name.unwrap_or("none");
            self.chrome.measured.target(
                div().id(gpui::SharedString::from(format!("clip-label-{slug}"))).flex_none()
                    .size(t::ui(16.)).rounded_full().cursor_pointer().border_1()
                    .border_color(if on { gpui::rgba(0xffffffff) } else { gpui::rgba(t::BORDER_STRONG) })
                    .bg(color.map_or(gpui::rgba(t::CLEAR), |c| gpui::rgba(c << 8 | 0xff)))
                    .hover(|s| s.border_color(rgb(t::SECONDARY)))
                    .tooltip(t::tip(name.unwrap_or("No label"))),
                format!("clip_label_{slug}"),
            ).on_click(cx.listener(move |this, _, window, cx| {
                this.chrome.clip_menu = None;
                if !editing::track_locked(&this.project, &id) {
                    this.edit_with_selection(pro_timeline::label_op(&id, name), true);
                }
                window.focus(&this.focus);
                cx.notify();
            }))
        };
        flex_row().h(t::ui(t::MENU_ROW)).px(t::ui(t::MD)).gap(t::ui(t::SM))
            .child(div().flex_1().text_color(rgb(t::SECONDARY)).child("Label"))
            .child(swatch(None, None))
            .children(pro_timeline::LABELS.iter().map(|(name, color)| swatch(Some(*name), Some(*color))).collect::<Vec<_>>())
    }

    pub(crate) fn empty_tracks_popover(&self, height: f32, cx: &mut Context<Self>) -> Option<Div> {
        if !self.chrome.timeline || !self.chrome.empty_tracks_open {
            return None;
        }
        let rows: Vec<_> = self.project.tracks.iter().enumerate().filter(|(_, track)| track.items.is_empty()).collect();
        if rows.is_empty() {
            return None;
        }
        let rows_h = rows.len() as f32 * t::ROW_H;
        Some(div().absolute().left_0().bottom(px(self.timeline_height(height) + t::SM))
            .w(px(t::LABEL_W)).bg(rgb(t::DIALOG)).rounded(t::ui(t::XS)).shadow_lg().occlude()
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if !this.chrome.measured.contains("track:empty-toggle", &event.position) {
                    this.chrome.empty_tracks_open = false;
                    window.focus(&this.focus);
                    cx.notify();
                }
            }))
            .child(div().px(t::ui(t::SM)).py(t::ui(t::XS)).text_size(t::ui(t::META)).child("Empty tracks"))
            .child(div().id("empty-tracks-list").max_h(px(5. * t::ROW_H)).overflow_y_scroll()
                .child(div().relative().h(px(rows_h)).children(rows.into_iter().enumerate().map(|(row, (n, track))| {
                    self.track_header(n, track, row as f32 * t::ROW_H, t::ROW_H, false, cx)
                })))))
    }

    fn track_header(
        &self,
        n: usize,
        track: &Track,
        y: f32,
        height: f32,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let icon = match track.kind {
            TrackKind::Video => {
                track
                    .items
                    .first()
                    .map_or(Icon::Video, |item| match item.content {
                        Content::Text { .. } => Icon::Text,
                        Content::Code { .. } => Icon::Code,
                        Content::Image { .. } => Icon::Image,
                        Content::Shader(_) => Icon::Effects,
                        _ => Icon::Video,
                    })
            }
            TrackKind::Audio => Icon::Audio,
            TrackKind::Caption => Icon::Caption,
            TrackKind::Adjustment | TrackKind::Layout => Icon::Effects,
        };
        let layout = (track.kind == TrackKind::Layout).then(|| track.id.clone());
        let keyframes = self.keyframe_track_toggle(track, n, cx);
        let geometry = TrackHeaderLayout::new(track.items.is_empty(), keyframes.is_some());
        let (name_left, name_right) = geometry.name;
        let name_width = name_right - name_left;
        let mut header = flex_row()
            .group("track-header")
            .absolute()
            .left_0()
            .top(px(y))
            .w(px(t::LABEL_W))
            .h(px(height - 1.))
            .pl(t::ui(t::SM))
            .pr(px(TRACK_RIGHT))
            .gap(px(TRACK_CONTROL_GAP))
            .text_color(rgb(t::SECONDARY))
            .bg(rgb(t::TRACK_HEADER))
            .when(selected, |header| {
                header.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(4.))
                        .bottom(px(4.))
                        .w(px(2.))
                        .rounded_full()
                        .bg(rgb(t::SELECTION)),
                )
            })
            .child(
                t::keyboard_button(flex_row()
                    .id(("track-name", n))
                    .absolute()
                    .left(px(name_left))
                    .top_0()
                    .w(px(name_width))
                    .h_full()
                    .gap(t::ui(t::XS))
                    .cursor_pointer())
                    .child(icon.draw(rgb(t::TERTIARY), 14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(track.name.clone()),
                    )
                    .child(self.chrome.measured.mark_track_button(format!("track:{n}:name")))
                    .tooltip(t::tip(track_name_tooltip(&track.name, layout.is_some())))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if let Some(id) = &layout && event.click_count() == 1 {
                            this.selected = None;
                            this.selection.clear();
                            this.layout_track = Some(id.clone());
                        } else {
                            this.track_action(n, "rename");
                        }
                        this.chrome.empty_tracks_open = false;
                        window.focus(&this.focus);
                        cx.notify();
                    })),
            )
            .children(keyframes.map(|button| div().absolute().left(t::ui(t::XS)).child(button)));
        for (i, (action, on, icon, label)) in [
            ("up", false, Some(Icon::Up), "Move track up"),
            ("down", false, Some(Icon::Down), "Move track down"),
            ("solo", track.solo, None, if track.solo { "Clear solo" } else { "Solo track" }),
            ("lock", track.locked, Some(Icon::Lock), if track.locked { "Unlock track" } else { "Lock track" }),
            ("mute", track.muted, None, if track.muted { "Unmute track" } else { "Mute track" }),
            (
                "hide",
                !track.visible,
                Some(if track.visible {
                    Icon::Eye
                } else {
                    Icon::EyeOff
                }),
                if track.visible { "Hide track" } else { "Show track" },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if i < 2 && !geometry.inline_order {
                continue;
            }
            let unavailable = (action == "up" && n == 0)
                || (action == "down" && n + 1 == self.project.tracks.len());
            let color = rgb(if unavailable { t::DISABLED } else if on { t::SELECTION } else { t::SECONDARY });
            let control_h = t::TRACK_TARGET;
            let button = t::keyboard_button(div()
                .id(("track-control", 2 * (n * TRACK_ACTIONS.len() + i) + usize::from(on)))
                .absolute()
                .left(px(track_control_left(i)))
                .top(px((height - 1. - control_h) / 2.))
                .flex_none()
                .w(px(TRACK_CONTROL_W))
                .h(px(control_h))
                .flex()
                .items_center()
                .justify_center()
                .text_color(color)
                .rounded(t::ui(t::XS))
                .when(!unavailable, |s| s.cursor_pointer()))
                .when(!unavailable, |s| s.hover(|s| s.bg(rgb(t::ACCENT))))
                .when(i < 2, |s| {
                    s.opacity(0.).group_hover("track-header", |s| s.opacity(1.))
                        .focus(|s| s.opacity(1.).bg(rgb(t::ELEVATED)).border_color(rgb(t::RING)))
                })
                .when(on, |s| s.bg(rgb(t::ELEVATED)))
                .child(self.chrome.measured.mark_track_button(format!("track:{n}:{action}")))
                .tooltip(t::measured_tip(label, &self.chrome.measured))
                .child(if let Some(icon) = icon {
                    icon.draw(color, 14.).into_any_element()
                } else {
                    div()
                        .text_size(t::ui(t::BADGE_TEXT))
                        .child(if action == "mute" { "M" } else { "S" })
                        .into_any_element()
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.track_action(n, action);
                    this.chrome.empty_tracks_open = false;
                    window.focus(&this.focus);
                    cx.notify();
                }));
            header = header.child(button);
        }
        if !track.locked || !geometry.inline_order {
            let id = track.id.clone();
            let open_menu = move |this: &mut Self, at: Point<Pixels>, cx: &mut Context<Self>| {
                this.chrome.clip_menu = None;
                this.chrome.gap_menu = None;
                this.chrome.track_menu = Some((id.clone(), at));
                cx.notify();
            };
            let button = t::keyboard_button(text_button(("track-actions", n), "⋯"))
                .px(px(0.)).size(px(TRACK_CONTROL_W)).justify_center()
                .tooltip(t::tip(format!("Track actions: {}", track.name)))
                .text_color(rgb(t::TERTIARY))
                .hover(|s| s.text_color(rgb(t::TEXT)))
                .when(!selected && geometry.inline_order, |s| s.opacity(0.).group_hover("track-header", |s| s.opacity(1.))
                    .focus(|s| s.opacity(1.)));
            let button = if selected {
                self.chrome.measured.editor_action(button, "timeline_delete_track", cx,
                    move |this, window, cx| {
                        let at = this.chrome.measured.bounds("timeline_delete_track")
                            .map_or_else(|| window.mouse_position(), |bounds| bounds.origin);
                        open_menu(this, at, cx);
                    })
            } else {
                button.on_click(cx.listener(move |this, _, window, cx| open_menu(this, window.mouse_position(), cx)))
            };
            header = header.child(div().absolute()
                .left(px(geometry.menu))
                .top(px((height - 1. - TRACK_CONTROL_W) / 2.))
                .child(button));
        }
        header
    }

    pub(crate) fn populated_track_menu(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.chrome.gap_menu.is_some() {
            return None;
        }
        let (id, at) = self.chrome.track_menu.as_ref()?;
        let row = self.project.tracks.iter().position(|track| &track.id == id && !track.items.is_empty())?;
        let locked = self.project.tracks[row].locked;
        let buttons = [
            ("up", "Move track up", row > 0),
            ("down", "Move track down", row + 1 < self.project.tracks.len()),
            ("rename", "Rename track…", true),
        ].into_iter().filter(|(_, _, enabled)| *enabled).map(|(action, label, _)| {
            let id = id.clone();
            t::keyboard_button(text_button(action, label)).w_full()
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(row) = this.project.tracks.iter().position(|track| track.id == id) {
                        this.track_action(row, action);
                    }
                    this.chrome.track_menu = None;
                    window.focus(&this.focus);
                    cx.notify();
                }))
        }).collect::<Vec<_>>();
        let count = buttons.len() + usize::from(!locked);
        let menu_w = 157.;
        let menu_h = 2. * t::XS + count as f32 * 26. + count.saturating_sub(1) as f32 * t::XS;
        let id = id.clone();
        Some(div().id("populated-track-menu").absolute()
            .left(at.x.min(px((width - menu_w).max(0.))))
            .top(at.y.min(px((height - menu_h).max(0.))))
            .w(px(menu_w)).p(t::ui(t::XS)).bg(rgb(t::DIALOG)).rounded(t::ui(t::XS)).shadow_lg().occlude()
            .flex().flex_col().gap(t::ui(t::XS))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.chrome.track_menu = None;
                cx.notify();
            }))
            .children(buttons)
            .when(!locked, |menu| menu.child(self.chrome.measured.editor_action(
                t::keyboard_button(text_button("timeline_track_menu_delete", "Delete track…")).w_full(),
                "timeline_track_menu_delete", cx, move |this, window, cx| {
                    this.chrome.track_menu = None;
                    this.chrome.delete_track_pending = this.project.tracks.iter()
                        .find(|track| track.id == id && !track.locked).cloned();
                    window.focus(&this.focus);
                    cx.notify();
                },
            )))
            .into_any_element())
    }

    fn fade_handles(
        &self,
        mut block: gpui::Stateful<Div>,
        item: &plastic_core::model::Item,
        (x0, width): (f32, f32),
        h: f32,
        grab: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let zoom = self.view.zoom;
        for incoming in [true, false] {
            let fade = pro_timeline::shown_fade(item, incoming, self.fade_drag.as_ref());
            let edge = self.view.x_of(if incoming { item.start } else { item.end });
            let reach = fade.secs() as f32 * zoom;
            if fade > Time::ZERO && reach >= 1. {
                let (left, right) = if incoming { (edge, edge + reach) } else { (edge - reach, edge) };
                let (left, right) = ((left - x0).clamp(0., width), (right - x0).clamp(0., width));
                if right > left {
                    block = block.child(canvas(|_, _, _| (), move |bounds: Bounds<Pixels>, (), window, _| {
                        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
                        let mut path = gpui::PathBuilder::fill();
                        if incoming {
                            path.move_to(at(left, 0.));
                            path.line_to(at(right, 0.));
                            path.line_to(at(left, h));
                        } else {
                            path.move_to(at(right, 0.));
                            path.line_to(at(left, 0.));
                            path.line_to(at(right, h));
                        }
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, gpui::rgba(0x00000066));
                        }
                    }).absolute().top_0().left_0().size_full());
                }
            }
            let live = self.fade_drag.as_ref().is_some_and(|drag| drag.item == item.id && drag.incoming == incoming);
            if width < 48. || !(grab || live) {
                continue;
            }
            let dot = 9.;
            let inset = (t::TRIM_HANDLE_W + 2.).max(reach).min((width - dot - 2.).max(0.));
            let (duration, other) = (item.end - item.start, pro_timeline::stored_fade(item, !incoming));
            let id = item.id.clone();
            let start_fade = pro_timeline::stored_fade(item, incoming);
            block = block.child(div().id(gpui::SharedString::from(format!("fade-{}:{}", if incoming { "in" } else { "out" }, item.id)))
                .absolute().top(px(1.)).size(px(dot)).rounded_full().bg(rgb(t::WHITE))
                .border_1().border_color(rgb(t::GUTTER)).cursor(gpui::CursorStyle::ResizeLeftRight)
                .when(incoming, |dot| dot.left(px(inset)))
                .when(!incoming, |dot| dot.right(px(inset)))
                .hover(|dot| dot.bg(rgb(t::SELECTION)))
                .child(self.chrome.measured.mark(if incoming { "timeline_fade_in" } else { "timeline_fade_out" }))
                .tooltip(t::tip(if incoming { "Fade in · Drag to set" } else { "Fade out · Drag to set" }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.fade_drag = Some(pro_timeline::FadeDrag {
                        item: id.clone(), incoming, fade: start_fade,
                        edge_x: edge, zoom, duration, other, revision: this.project_edit_version,
                    });
                    cx.notify();
                })));
        }
        block
    }

    fn timeline_clip(
        &self,
        item: &plastic_core::model::Item,
        (x0, width): (f32, f32),
        row_h: f32,
        show_label: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let h = row_h - 3.;
        let selected =
            self.selection.contains(&item.id) || self.selected.as_deref() == Some(item.id.as_str());
        let pending = crate::graphic_edit::pending(item);
        let muted = item.content.sound().is_some_and(|(_, _, gain, _)| gain.muted == Some(true));
        let missing = !pending && item.content.media_sources().any(|id| {
            self.media_cache.missing.contains(id) || !self.project.media.contains_key(id)
        });
        let art = (!pending && !missing && matches!(item.content, Content::Video { .. } | Content::Audio { .. }))
            .then(|| self.chrome.timeline_art.clip(&item.id, cx, || self.timeline_clip_art(item, x0, width, h)))
            .flatten();
        let has_thumbnails = art.as_ref().is_some_and(|(_, tiles)| *tiles);
        let label: gpui::SharedString = match (&item.content, pending, missing) {
            (_, true, _) => format!("Pending · {}", item.name).into(),
            (_, _, true) => format!("Missing · {}", item.name).into(),
            (Content::Caption { text, .. }, _, _) => gpui::SharedString::new(text.as_str()),
            _ if muted => format!("Muted · {}", item.name).into(),
            _ => gpui::SharedString::new(item.name.as_str()),
        };
        let mut block = div()
            .id(gpui::SharedString::from(format!("timeline-clip:{}", item.id)))
            .tooltip(t::tip(label.clone()))
            .border_1()
            .border_color(rgb(t::GUTTER))
            .when(!locked, |clip| clip.hover(|clip| clip.border_color(gpui::rgba(0xffffff88))))
            .absolute()
            .left(px(x0 - t::LABEL_W))
            .top(px(1.))
            .w(px(width))
            .h(px(h))
            .rounded(t::ui(t::XS))
            .overflow_hidden()
            .cursor(if locked { gpui::CursorStyle::OperationNotAllowed } else if self.chrome.split_mode { gpui::CursorStyle::Crosshair } else { gpui::CursorStyle::OpenHand })
            .bg(rgb(if pending { t::ACCENT } else if missing { t::CONFLICT } else { timeline::color(&item.content) }))
            .text_color(rgb(t::WHITE))
            .text_size(t::ui(t::META))
            .when_some(art, |block, (art, _)| block.child(art))
            .when(has_thumbnails, |block| block.child(div().absolute().inset_0().rounded(px(3.))
                .border_1().border_color(gpui::rgba(t::MEDIA_EDGE))));
        let audio = matches!(item.content, Content::Audio { .. });
        if audio && !missing && !pending {
            block = block.child(div().absolute().left_0().right_0().top_0()
                .h(t::ui(t::AUDIO_LABEL_H)).bg(rgb(t::AUDIO_LABEL_BG)));
        }
        if !locked && !self.chrome.split_mode && width >= 9. {
            let edge = |id, incoming| div().id(id).absolute().top_0().bottom_0().w(px((width / 3.).min(t::TRIM_HANDLE_W)))
                .flex().justify_center().items_center()
                .when(incoming, |e| e.left_0().cursor(gpui::CursorStyle::ResizeLeft))
                .when(!incoming, |e| e.right_0().cursor(gpui::CursorStyle::ResizeRight))
                .hover(|e| e.bg(gpui::rgba(0xffffff44)))
                .when(selected, |e| e.child(div().w(px(6.)).h(px(12.)).rounded(px(2.))
                    .bg(rgb(t::SELECTION)).border_1().border_color(rgb(t::WHITE))));
            if item.start.secs() >= self.view.scroll {
                block = block.child(edge("trim-incoming", true));
            }
            if self.view.x_of(item.end) <= x0 + width + 1.1 {
                block = block.child(edge("trim-outgoing", false));
            }
        }
        if width > 24. && (show_label || selected || missing || pending || muted) {
            let symbol = matches!(item.content, Content::Code { .. }).then_some(Icon::Code);
            let symbol = symbol.filter(|_| width > 31.);
            let label_width =
                (width - 3. - t::XS * 2. - if selected { 12. } else { 0. }
                    - if symbol.is_some() { 10. + t::XS } else { 0. }).max(0.);
            let caption = matches!(item.content, Content::Caption { .. });
            let text = if caption && h >= 29. {
                let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
                let fitted = t::fit_words(&label, label_width, &self.chrome.fonts.ui, cx);
                let more = fitted.strip_suffix('…').filter(|prefix| !prefix.is_empty() && fitted.as_ref() != label)
                    .and_then(|first| label.strip_prefix(first).map(|rest| (first, rest.trim_start())));
                let stack = div().w(px(label_width)).flex().flex_col().line_height(px(13.));
                if let Some((first, rest)) = more {
                    stack.child(div().whitespace_nowrap().child(first.to_owned()))
                        .child(div().whitespace_nowrap().child(t::fit_words(rest, label_width, &self.chrome.fonts.ui, cx)))
                } else {
                    stack.child(div().whitespace_nowrap().child(fitted))
                }
            } else {
                div().max_w(px(label_width)).truncate().child((if caption { t::fit_words } else { t::fit_label })(
                    &label, label_width, &self.chrome.fonts.ui, cx,
                ))
            };
            block = block.child(
                flex_row()
                    .absolute().top(px(1.)).left(px(1.))
                    .when(selected, |label| label.left(px(8.)).right(px(8.))
                        .bg(rgb(t::SELECTION)).rounded(px(2.)).text_color(rgb(t::PRIMARY_INK)))
                    .when(audio, |label| label.h(px(t::AUDIO_LABEL_H - 2.)).line_height(px(13.)))
                    .max_w_full()
                    .px(t::ui(t::XS))
                    .gap(t::ui(t::XS))
                    .when_some(clip_label_scrim(&item.content).filter(|_| !selected), |label, scrim| {
                        label.bg(gpui::rgba(scrim)).rounded(px(2.)).text_size(t::ui(t::BADGE_TEXT))
                    })
                    .when_some(symbol, |label, icon| {
                        label.child(icon.draw(rgb(t::WHITE), 10.))
                    })
                    .child(text),
            );
        }
        if let Some(color) = item.color_label().and_then(pro_timeline::label_color) {
            block = block.child(div().absolute().top_0().left_0().right_0().h(px(3.)).bg(rgb(color)));
        }
        if item.content.sound().is_some() && !pending && !missing {
            block = self.fade_handles(block, item, (x0, width), h, selected && !locked && !self.chrome.split_mode, cx);
        }
        let stabilized = crate::bf22_stabilize::settings_of(item).is_some();
        let effects = crate::fx_inspector::names(item);
        if (stabilized || !effects.is_empty()) && width > 40. {
            let badge = |id: String, tip: String, mark: String, label: &'static str| div().id(gpui::SharedString::from(id))
                .h(px(13.)).px(px(3.)).rounded(px(2.))
                .bg(gpui::rgba(t::BADGE)).text_color(rgb(t::TEXT)).text_size(t::ui(9.)).line_height(px(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD).tooltip(t::tip(tip))
                .child(self.chrome.measured.mark(mark))
                .child(label);
            // Both badges need room; a narrow clip keeps only STAB, as before.
            let fx = !effects.is_empty() && (!stabilized || width > 72.);
            block = block.child(div().absolute().top(px(2.)).right(px(3.)).flex().gap(px(2.))
                .when(fx, |row| row.child(badge(format!("fx-badge-{}", item.id), effects.join(", "),
                    format!("fx_badge:{}", item.id), "FX")))
                .when(stabilized, |row| row.child(badge(format!("stabilized-badge-{}", item.id), "Stabilized".into(),
                    format!("stabilized_badge:{}", item.id), "STAB"))));
        }
        if let Some(look) = panels::look_of(item) {
            for key in look.keyframes.iter().flat_map(|track| &track.keyframes) {
                let x = self.view.x_of(item.start + key.time) - x0;
                if (0. ..=width).contains(&x) {
                    block = block.child(
                        div()
                            .absolute()
                            .left(px(x))
                            .bottom(px(1.))
                            .w(px(2.))
                            .h(px(6.))
                            .bg(rgb(t::WARNING)),
                    );
                }
            }
        }
        if has_thumbnails && width > 26. && self.view.secs_at(x0) <= item.start.secs() + 0.001 {
            block = block.child(
                div()
                    .absolute()
                    .left(px(1.))
                    .top(px(h * 0.5 - 3.))
                    .size(px(6.))
                    .rounded_full()
                    .bg(rgb(t::GUTTER))
                    .border_1()
                    .border_color(gpui::rgba(t::BORDER_STRONG)),
            );
        }
        if selected {
            block = block.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(t::ui(t::XS))
                    .border_1()
                    .border_color(rgb(t::GUTTER))
                    .child(div().size_full().rounded(px(3.)).border_2().border_color(rgb(t::SELECTION))),
            );
        }
        block
    }
}

pub(crate) fn clip_label_scrim(content: &Content) -> Option<u32> {
    matches!(content, Content::Video { .. }).then_some(t::CLIP_LABEL)
}

fn divider() -> Div {
    div()
        .flex_none()
        .w(t::ui(1.))
        .h(t::ui(14.))
        .mx(t::ui(t::XS / 2.))
        .bg(gpui::rgba(t::BORDER))
}

#[derive(Copy, Clone)]
enum EditCue { Trim, Snap, Split }

fn edit_badge_left(x: f32, width: f32, limits: std::ops::Range<f32>) -> Option<f32> {
    (limits.end - limits.start >= width)
        .then(|| (x - width / 2.).clamp(limits.start, limits.end - width))
}

#[test]
fn edit_badge_keeps_clearance_at_both_edges() {
    assert_eq!(edit_badge_left(1., 104., 8. ..488.), Some(8.));
    assert_eq!(edit_badge_left(497., 104., 8. ..488.), Some(384.));
    assert_eq!(edit_badge_left(250., 104., 8. ..488.), Some(198.));
    assert_eq!(edit_badge_left(40., 104., 8. ..72.), None);
}

fn diamond() -> Div {
    div().size(px(10.)).child(canvas(|_, _, _| (), |bounds, (), window, _| {
        let mut path = gpui::PathBuilder::fill();
        for (i, (x, y)) in [(5., 0.), (10., 5.), (5., 10.), (0., 5.)].into_iter().enumerate() {
            let p = bounds.origin + point(px(x), px(y));
            if i == 0 { path.move_to(p); } else { path.line_to(p); }
        }
        path.close();
        if let Ok(path) = path.build() { window.paint_path(path, rgb(t::WHITE)); }
    }).size_full())
}

fn edit_guide(x: f32, y: f32, h: f32, width: f32, cue: EditCue) -> Div {
    let x = x.clamp(t::LABEL_W, (width - 2.).max(t::LABEL_W));
    let guide = div().absolute().left(px(x)).top(px(y)).h(px(h)).w(px(2.));
    match cue {
        EditCue::Split => (0..(h / 8.).ceil() as usize).fold(guide, |guide, n| guide.child(
            div().absolute().top(px(n as f32 * 8.)).w_full().h(px(4.)).bg(rgb(t::WHITE)))),
        EditCue::Snap => guide.bg(rgb(t::WHITE)).child(
            div().absolute().left(px(-4.)).top(px(1.)).child(diamond())),
        EditCue::Trim => guide.bg(rgb(t::SELECTION))
            .child(div().absolute().top_0().left(px(-3.)).w(px(8.)).h(px(2.)).bg(rgb(t::SELECTION)))
            .child(div().absolute().bottom_0().left(px(-3.)).w(px(8.)).h(px(2.)).bg(rgb(t::SELECTION))),
    }
}

fn playhead(x: f32) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left(px(x.floor()))
        .h_full()
        .w(px(2.))
        .bg(rgb(t::INTERACTION))
        .child(
            canvas(
                |_, _, _| (),
                |bounds: Bounds<Pixels>, (), window, _| {
                    let mut head = gpui::PathBuilder::fill();
                    let at = |x, y| bounds.origin + point(px(x), px(y));
                    head.move_to(at(0., 0.));
                    head.line_to(at(12., 0.));
                    head.line_to(at(12., 3.));
                    head.line_to(at(6., 9.));
                    head.line_to(at(0., 3.));
                    head.close();
                    if let Ok(path) = head.build() {
                        window.paint_path(path, rgb(t::INTERACTION));
                    }
                },
            )
            .absolute()
            .left(px(-5.))
            .top_0()
            .w(px(12.))
            .h(px(9.)),
        )
        .into_any_element()
}

#[test]
fn fitted_ruler_keeps_labels_readable_on_a_very_long_project() {
    let view = View::fitted(365. * 24. * 3600., 720.);
    assert!(view.span(720.) / ruler_step(view.zoom) <= 8.);
}

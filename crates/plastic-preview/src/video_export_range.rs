use super::*;
use crate::{chrome::{flex_row, meta_text}, panels::{ExportRate, button}, theme as t};
use gpui::{ObjectFit, relative, rgba};
use plastic_core::time::Time;
use std::ops::Range;

const THUMBNAILS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Entire,
    Selection,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) start: Time,
    pub(crate) end: Time,
}

impl Span {
    pub(crate) fn from_frames(frames: Range<u64>, fps: u32) -> Self {
        Self { start: Time::of_frame(frames.start, fps), end: Time::of_frame(frames.end, fps) }
    }

    pub(crate) fn frames(self, duration: Time, fps: u32) -> Range<u64> {
        plastic_render::delivery::video_frames(duration, Some(self.start), Some(self.end), fps)
    }

    pub(crate) fn label(self) -> String {
        format!("{} – {}", time_label(self.start), time_label(self.end))
    }
}

#[derive(Default)]
pub(crate) struct SavedRange {
    pub(crate) mode: Mode,
    pub(crate) custom: Option<Span>,
}

impl SavedRange {
    pub(super) fn from_json(value: &serde_json::Value) -> Self {
        let custom = &value["custom"];
        let custom = custom["start"].as_i64().zip(custom["end"].as_i64())
            .filter(|&(start, end)| start >= 0 && start < end)
            .map(|(start, end)| Span { start: Time(start), end: Time(end) });
        let mode = match value["mode"].as_str() {
            Some("selection") => Mode::Selection,
            Some("custom") => Mode::Custom,
            _ => Mode::Entire,
        };
        Self { mode, custom }
    }

    pub(super) fn to_json(&self) -> serde_json::Value {
        let mode = match self.mode {
            Mode::Entire => "entire",
            Mode::Selection => "selection",
            Mode::Custom => "custom",
        };
        serde_json::json!({
            "mode": mode,
            "custom": self.custom.map(|span| serde_json::json!({"start": span.start.0, "end": span.end.0})),
        })
    }
}

#[derive(Default)]
pub(super) struct VideoRange {
    pub(super) saved: SavedRange,
    viewport: Option<Span>,
    drag: Option<DragSession>,
    auto_read: Option<(u64, Receiver<u32>)>,
    auto_value: Option<(u64, u32)>,
}

impl VideoRange {
    pub(super) fn close(&mut self) {
        self.drag = None;
        self.viewport = None;
    }
}

struct DragSession {
    operation: Drag,
    preview: Option<Span>,
}

#[derive(Clone, Copy)]
pub(super) enum Edge { In, Out }

enum Drag {
    Draw { anchor: u64 },
    Trim { edge: Edge, other: u64 },
    Move { anchor: u64, range: Range<u64> },
}

impl Drag {
    fn frames(&self, at: u64, total: u64) -> Range<u64> {
        match self {
            Self::Draw { anchor } => {
                let start = (*anchor).min(at).min(total - 1);
                start..(*anchor).max(at).max(start + 1)
            }
            Self::Trim { edge: Edge::In, other } => at.min(other - 1)..*other,
            Self::Trim { edge: Edge::Out, other } => *other..at.max(other + 1),
            Self::Move { anchor, range } => {
                let len = range.end - range.start;
                let start = (range.start as i128 + at as i128 - *anchor as i128)
                    .clamp(0, (total - len) as i128) as u64;
                start..start + len
            }
        }
    }
}

pub(crate) fn time_label(time: Time) -> String {
    let secs = time.secs();
    let whole = secs as u64;
    format!("{:02}:{:02}:{:09.6}", whole / 3600, whole / 60 % 60, secs % 60.)
}

pub(crate) fn inclusive_to_half_open((first, last): (u64, u64)) -> Range<u64> {
    first..last + 1
}

pub(crate) fn parse_time(text: &str) -> Option<f64> {
    let parts: Vec<_> = text.trim().split(':').collect();
    let seconds = match parts.as_slice() {
        [seconds] => seconds.trim().trim_end_matches('s').trim().parse().ok()?,
        [hours, minutes, seconds] => {
            let (hours, minutes, seconds) = (hours.parse::<u64>().ok()?, minutes.parse::<u64>().ok()?, seconds.parse::<f64>().ok()?);
            if minutes >= 60 || !(0. ..60.).contains(&seconds) { return None; }
            hours as f64 * 3600. + minutes as f64 * 60. + seconds
        }
        _ => return None,
    };
    (seconds.is_finite() && seconds >= 0.).then_some(seconds)
}

pub(crate) fn edit_edge(frames: Range<u64>, edge: Edge, text: &str, total: u64, fps: u32) -> Option<Range<u64>> {
    let time = parse_time(text)?;
    if time > Time::of_frame(total, fps).secs() + 0.000_001 { return None; }
    let frame = (time * f64::from(fps)).round() as u64;
    let frames = match edge { Edge::In => frame..frames.end, Edge::Out => frames.start..frame };
    (frames.start < frames.end && frames.end <= total).then_some(frames)
}

fn zoomed(frames: &Range<u64>, total: u64) -> Range<u64> {
    let len = frames.end - frames.start;
    let width = len.saturating_mul(2).max(48).min(total);
    let start = frames.start.saturating_sub((width - len) / 2).min(total - width);
    start..start + width
}

/// From the first start to the last end of the selected clips.
pub(crate) fn selection_span(project: &Project, ids: &[String]) -> Option<Span> {
    project.tracks.iter().flat_map(|track| &track.items)
        .filter(|item| ids.contains(&item.id) && item.start < item.end)
        .map(|item| Span { start: item.start, end: item.end })
        .reduce(|a, b| Span { start: a.start.min(b.start), end: a.end.max(b.end) })
}

/// The moments that a strip of `view` shows pictures of. `view` must not be empty.
pub(crate) fn strip_times(view: Range<u64>, fps: u32) -> impl Iterator<Item = Time> {
    (0..THUMBNAILS).map(move |index| {
        Time::of_frame(view.start + (view.end - view.start - 1) * (2 * index + 1) as u64 / (2 * THUMBNAILS) as u64, fps)
    })
}

impl Preview {
    pub(super) fn export_video_span(&self) -> Result<Option<Span>> {
        if self.export_settings.destination != u7b_export_dialog::Destination::Video { return Ok(None); }
        let settings = &self.export_settings.video_range.saved;
        match settings.mode {
            Mode::Entire => Ok(None),
            Mode::Selection => self.selected_export_span().map(Some).context("Select clips in the timeline, or choose another export range."),
            Mode::Custom => Ok(Some(settings.custom.unwrap_or(Span { start: Time::ZERO, end: self.project.duration() }))),
        }
    }

    fn selected_export_span(&self) -> Option<Span> {
        let ids = self.selection_ids();
        selection_span(&self.project, &ids)
    }

    fn range_fps(&self) -> Option<u32> {
        match self.export_settings.rate() {
            ExportRate::SameAsProject => Some(self.project.canvas.fps),
            ExportRate::Fixed(fps) => Some(fps),
            ExportRate::Auto => self.export_settings.video_range.auto_value
                .filter(|(version, _)| *version == self.project_edit_version).map(|(_, fps)| fps),
        }
    }

    pub(super) fn tick_export_range_rate(&mut self) -> bool {
        if !self.export_dialog || self.is_exporting() || self.export_settings.rate() != ExportRate::Auto
            || self.export_settings.destination != u7b_export_dialog::Destination::Video
            || self.export_settings.video_range.saved.mode == Mode::Entire || self.range_fps().is_some()
        { return false; }
        let state = &mut self.export_settings.video_range;
        if let Some((version, rx)) = &state.auto_read && *version == self.project_edit_version {
            match rx.try_recv() {
                Ok(fps) => { state.auto_value = Some((*version, fps)); state.auto_read = None; return true; }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {}
            }
        }
        let (tx, rx) = channel();
        let (project, dir) = (self.project.clone(), self.dir.clone());
        std::thread::spawn(move || { let _ = tx.send(bf18_verify::auto_delivery_fps(&project, &dir)); });
        state.auto_read = Some((self.project_edit_version, rx));
        false
    }

    /// Seconds and output frame rate of what the Video export will render.
    pub(super) fn export_range_estimate(&self) -> Option<(f64, u32)> {
        let fps = self.range_fps().unwrap_or(self.project.canvas.fps);
        let (frames, _) = self.range_frames(fps)?;
        Some(((frames.end - frames.start) as f64 / f64::from(fps), fps))
    }

    fn use_transport_range(&mut self) {
        let Some(marked) = self.transport.range() else { return };
        let state = &mut self.export_settings.video_range;
        state.saved.custom = Some(Span::from_frames(inclusive_to_half_open(marked), self.fps));
        state.saved.mode = Mode::Custom;
        state.close();
        self.save_video_range();
    }

    fn save_video_range(&mut self) {
        self.export_preflight = None;
        self.note = self.export_settings.save_for_project(&self.dir, self.read_only()).err()
            .map(|error| format!("Could not remember the export range: {error:#}"));
    }

    fn choose_video_range(&mut self, mode: Mode) {
        let state = &mut self.export_settings.video_range;
        state.saved.mode = mode;
        state.close();
        self.save_video_range();
    }

    fn range_frames(&self, fps: u32) -> Option<(Range<u64>, u64)> {
        let duration = self.project.duration();
        let total = plastic_core::plan::frames_before(duration, fps);
        if total == 0 { return None; }
        let draft = self.export_settings.video_range.drag.as_ref().and_then(|drag| drag.preview);
        let frames = match draft.or(self.export_video_span().ok()?) {
            Some(span) => span.frames(duration, fps),
            None => 0..total,
        };
        Some((frames, total))
    }

    pub(super) fn apply_video_boundary(&mut self, edge: Edge, text: &str) {
        let Some(fps) = self.range_fps() else { return };
        let Some((frames, total)) = self.range_frames(fps) else { return };
        if let Some(frames) = edit_edge(frames, edge, text, total, fps) {
            let state = &mut self.export_settings.video_range;
            state.saved.custom = Some(Span::from_frames(frames, fps));
            state.viewport = None;
            self.save_video_range();
        } else {
            self.note = Some("Enter a time within the timeline. In must be at least one frame before Out.".into());
        }
    }

    fn strip_view(&self, fps: u32, total: u64) -> Range<u64> {
        let duration = self.project.duration();
        self.export_settings.video_range.viewport
            .map(|span| span.frames(duration, fps)).filter(|range| !range.is_empty()).unwrap_or(0..total)
    }

    pub(super) fn video_range_thumbnail_keys(&self) -> impl Iterator<Item = crate::browser::CutThumbKey> + '_ {
        self.range_fps().and_then(|fps| self.range_frames(fps)
            .filter(|(frames, _)| !frames.is_empty()).map(|(_, total)| (fps, total)))
            .into_iter().flat_map(|(fps, total)| strip_times(self.strip_view(fps, total), fps))
            .filter_map(|at| {
                let (media, at) = self.export_strip_sample(at)?;
                self.video_thumb_key(media, at?)
            })
    }

    fn range_strip(&self, selected: &Range<u64>, view: Range<u64>, total: u64, fps: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let width_in_frames = view.end - view.start;
        let fraction = |frame: u64| frame.saturating_sub(view.start).min(width_in_frames) as f32 / width_in_frames as f32;
        let start = fraction(selected.start);
        let end = fraction(selected.end);
        let narrow = end - start < 0.05;
        let measure = &self.chrome.measured;
        let thumbs = strip_times(view.clone(), fps).map(|at| {
            let image = self.export_strip_sample(at).and_then(|(media, at)| {
                at.and_then(|at| self.video_thumb_key(media, at)).and_then(|key| self.video_thumb_image(&key))
                    .or_else(|| self.asset_thumb_image(media))
            });
            div().flex_1().min_w(px(0.)).h_full().overflow_hidden()
                .when_some(image, |slot, image| slot.child(img(image).size_full().object_fit(ObjectFit::Cover)))
        });
        let handle = |name| div().relative().w(px(10.)).h_full().bg(rgba(0x151515dd))
            .flex().items_center().justify_center().child(measure.mark(name))
            .child(div().w(px(2.)).h(px(14.)).rounded_full().bg(rgb(t::WHITE)));
        let frame_at = move |x: f32, width: f32| {
            view.start + ((f64::from(x) / f64::from(width)).clamp(0., 1.) * width_in_frames as f64).round() as u64
        };
        let selected = selected.clone();
        div().id("export-video-range-strip").relative().h(px(44.)).w_full().rounded(t::ui(t::XS))
            .overflow_hidden().bg(rgb(t::SUNKEN)).cursor_pointer()
            .child(measure.mark("export_video_strip"))
            .child(div().absolute().left_0().top_0().w(px(1.)).h_full().child(measure.mark("export_video_strip_left")))
            .child(div().absolute().right_0().top_0().w(px(1.)).h_full().child(measure.mark("export_video_strip_right")))
            .child(flex_row().absolute().size_full().gap_0().children(thumbs))
            .child(div().absolute().left_0().top_0().h_full().w(relative(start)).bg(rgba(0x00000099)))
            .child(div().absolute().right_0().top_0().h_full().w(relative(1. - end)).bg(rgba(0x00000099)))
            .child(div().absolute().top_0().left(relative(start)).h_full().w(relative(end - start))
                .min_w(px(2.)).border_1().border_color(rgb(t::PRIMARY_BUTTON)))
            .child(div().absolute().top_0().left(relative(start))
                .h(relative(if narrow { 0.5 } else { 1. })).child(handle("export_video_handle_in")))
            .child(div().absolute().bottom_0().right(relative(1. - end))
                .h(relative(if narrow { 0.5 } else { 1. })).child(handle("export_video_handle_out")))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                let Some(bounds) = this.chrome.measured.bounds("export_video_strip") else { return };
                let width = f32::from(bounds.size.width);
                if width <= 0. { return; }
                let x = f32::from(ev.position.x - bounds.origin.x);
                let at = frame_at(x, width);
                let distance_in = (x - (start * width + 5.)).abs();
                let distance_out = (x - (end * width - 5.)).abs();
                let top_half = ev.position.y < bounds.origin.y + bounds.size.height / 2.;
                let hit_in = distance_in <= 5. && (!narrow || top_half);
                let hit_out = distance_out <= 5. && (!narrow || !top_half);
                let drag = if hit_in { Drag::Trim { edge: Edge::In, other: selected.end } }
                    else if hit_out { Drag::Trim { edge: Edge::Out, other: selected.start } }
                    else if selected.start < at && at < selected.end && selected != (0..total) {
                        Drag::Move { anchor: at, range: selected.clone() }
                    } else { Drag::Draw { anchor: at } };
                this.export_settings.video_range.drag = Some(DragSession { operation: drag, preview: None });
            }))
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if ev.pressed_button != Some(MouseButton::Left) { return; }
                let Some(drag) = &mut this.export_settings.video_range.drag else { return };
                let Some(bounds) = this.chrome.measured.bounds("export_video_strip") else { return };
                let width = f32::from(bounds.size.width);
                if width <= 0. { return; }
                let at = frame_at(f32::from(ev.position.x - bounds.origin.x), width);
                drag.preview = Some(Span::from_frames(drag.operation.frames(at, total), fps));
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.finish_video_range_drag(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.finish_video_range_drag(cx)))
    }

    fn finish_video_range_drag(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.export_settings.video_range;
        if let Some(span) = state.drag.take().and_then(|drag| drag.preview) {
            state.saved.custom = Some(span);
            self.save_video_range();
            cx.notify();
        }
    }

    pub(super) fn video_export_range_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = &self.export_settings.video_range;
        let mode = state.saved.mode;
        let measure = &self.chrome.measured;
        let choices = [(Mode::Entire, "export_range_entire", "Entire timeline"),
            (Mode::Selection, "export_range_selection", "Timeline selection"), (Mode::Custom, "export_range_custom", "Custom in/out")];
        let mut group = div().flex().flex_col().gap(px(t::XS)).child(flex_row().flex_wrap()
            .child(meta_text("Range").w(px(76.)).flex_none())
            .children(choices.into_iter().map(|(choice, target, label)| {
                measure.target(t::keyboard_button(button(target, label).when(mode == choice, |b| b.bg(rgb(t::SELECTION)))), target)
                    .on_click(cx.listener(move |this, _, _, cx| { this.choose_video_range(choice); cx.notify(); }))
            }))
            .child(if self.transport.range().is_some() {
                measure.target(t::keyboard_button(button("export-use-inout", "Use In/Out")), "export_use_inout")
                    .on_click(cx.listener(|this, _, _, cx| { this.use_transport_range(); cx.notify(); }))
            } else {
                crate::chrome::disabled_button("export-use-inout", "Use In/Out")
                    .tooltip(t::tip("Mark In (I) and Out (O) on the timeline first"))
            }));
        if mode == Mode::Entire { return group; }
        if mode == Mode::Selection && self.selected_export_span().is_none() {
            return group.child(meta_text("Select one or more clips in the timeline."));
        }
        let Some(fps) = self.range_fps() else { return group.child(meta_text("Reading source frame rates…")) };
        let Some((frames, total)) = self.range_frames(fps) else { return group };
        if frames.is_empty() {
            return group.child(meta_text("This range has no frames at the current length and frame rate."))
                .when(mode == Mode::Custom, |group| group.child(flex_row()
                    .child(t::keyboard_button(button("export-range-reset", "Reset custom range"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.export_settings.video_range.saved.custom = None;
                            this.choose_video_range(Mode::Custom);
                            cx.notify();
                        })))));
        }
        let span = Span::from_frames(frames.clone(), fps);
        let count = format!("{} frames at {fps} fps", frames.end - frames.start);
        if mode == Mode::Selection { return group.child(meta_text(format!("{} · {count}", span.label()))); }
        let view = self.strip_view(fps, total);
        let view_times = Span::from_frames(view.clone(), fps);
        group = group.child(self.range_strip(&frames, view, total, fps, cx))
            .child(flex_row().justify_between().child(meta_text(time_label(view_times.start))).child(meta_text(time_label(view_times.end))));
        let field = |edge, id, label: &'static str, value: Time, cx: &mut Context<Self>| {
            let name = time_label(value);
            self.export_settings.reveal_on_focus(id, measure.target(t::keyboard_button(button(id, format!("{label}  {name}"))
                .font_family(self.chrome.fonts.mono.clone())), id), cx)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask(if matches!(edge, Edge::In) { "Export in (seconds or HH:MM:SS)" } else { "Export out (seconds or HH:MM:SS)" },
                        &name, String::new(),
                        move |value| DialogEdit::ExportVideoBoundary(edge, value));
                    window.focus(&this.focus);
                    cx.notify();
                }))
        };
        let zoom = Span::from_frames(zoomed(&frames, total), fps);
        group.child(flex_row().flex_wrap()
            .child(field(Edge::In, "export_range_in", "In", span.start, cx))
            .child(field(Edge::Out, "export_range_out", "Out", span.end, cx))
            .child(meta_text(count)))
            .child(flex_row().flex_wrap()
                .child(measure.target(t::keyboard_button(button("export-range-zoom", "Zoom to range")), "export_range_zoom")
                    .on_click(cx.listener(move |this, _, _, cx| { this.export_settings.video_range.viewport = Some(zoom); cx.notify(); })))
                .when(state.viewport.is_some(), |row| row.child(t::keyboard_button(button("export-range-overview", "Show full strip"))
                    .on_click(cx.listener(|this, _, _, cx| { this.export_settings.video_range.viewport = None; cx.notify(); }))))
                .child(meta_text("In and Out snap to output frames.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_seconds_and_timecode_use_the_same_half_open_grid() {
        let frames = edit_edge(0..38_400, Edge::In, "603.0", 38_400, 60).unwrap();
        let frames = edit_edge(frames, Edge::Out, "00:10:04.500000", 38_400, 60).unwrap();
        assert_eq!(frames, 36_180..36_270);
        let next = time_label(Time::of_frame(36_181, 60));
        assert_eq!(edit_edge(frames.clone(), Edge::In, &next, 38_400, 60), Some(36_181..36_270));
        assert!(edit_edge(frames.clone(), Edge::Out, "603", 38_400, 60).is_none());
        assert!(edit_edge(frames, Edge::Out, "NaN", 38_400, 60).is_none());
    }

    #[test]
    fn marked_in_out_frames_become_an_inclusive_output_span() {
        assert_eq!(inclusive_to_half_open((30, 59)), 30..60);
        assert_eq!(inclusive_to_half_open((0, 0)), 0..1);
        let span = Span::from_frames(inclusive_to_half_open((30, 59)), 30);
        assert_eq!(span.frames(Time::from_secs_ms(10.), 30), 30..60);
    }

    #[test]
    fn pointer_draw_trim_and_fit_preserve_exact_frame_boundaries() {
        let coarse = Drag::Draw { anchor: 36_000 }.frames(36_360, 38_400);
        assert_eq!(zoomed(&coarse, 38_400), 35_820..36_540);
        let first = Drag::Trim { edge: Edge::In, other: coarse.end }.frames(36_180, 38_400);
        let exact = Drag::Trim { edge: Edge::Out, other: first.start }.frames(36_270, 38_400);
        assert_eq!(exact, 36_180..36_270);
        assert_eq!(Span::from_frames(exact.clone(), 60).frames(Time::from_secs_ms(640.), 60), exact);
    }
}

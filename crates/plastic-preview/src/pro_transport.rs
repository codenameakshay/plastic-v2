use super::*;
use crate::chrome::flex_row;
use crate::icons::Icon;
use crate::theme as t;
use crate::x2_bindings::Command;
use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, px, rgba};
use plastic_core::model::{Content, Project, TrackKind};
use plastic_core::preview_rate::PreviewRate;
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::time::Duration;

pub(crate) const CLOCK_W: f32 = 112.;
const CLOCK_TEXT: f32 = if CLOCK_W >= 112. { 15. } else { 10. };
pub(crate) const MAX_REVERSE: u32 = 4;

type Marks = (Option<u64>, Option<u64>);

#[derive(Clone, Copy)]
struct Reverse {
    since: Instant,
    from: u64,
    speed: u32,
    shown: u64,
}

#[derive(Default)]
pub(crate) struct Transport {
    marks: Marks,
    last: u64,
    looping: bool,
    stop_at: Option<u64>,
    reverse: Option<Reverse>,
}

impl Transport {
    fn sync_total(&mut self, total: u64) {
        let last = total.saturating_sub(1);
        if self.last != last {
            self.last = last;
            if self.stop_at.is_some() {
                self.stop_at = Some(self.range().map_or(last, |(_, end)| end));
            }
        }
    }

    /// Inclusive frames.
    pub(crate) fn range(&self) -> Option<(u64, u64)> {
        let (start, end) = self.marks;
        if start.is_none() && end.is_none() {
            return None;
        }
        let (start, end) = (start.unwrap_or(0), end.unwrap_or(self.last).min(self.last));
        (start <= end).then_some((start, end))
    }

    fn playable_range(&self) -> Result<Option<(u64, u64)>, ()> {
        match (self.range(), self.marks) {
            (Some(range), _) => Ok(Some(range)),
            (None, (None, None)) => Ok(None),
            (None, _) => Err(()),
        }
    }

    pub(crate) fn loop_picture_end(&self) -> Option<u64> {
        self.looping.then(|| self.range().map(|(_, end)| end.saturating_add(1))).flatten()
    }

    pub(crate) fn playback_picture_end(&self) -> Option<u64> {
        if self.looping {
            self.loop_picture_end()
        } else {
            self.stop_at.map(|end| end.saturating_add(1))
        }
    }

    pub(crate) fn playback_loop_range(&self) -> Option<(u64, u64)> {
        self.looping.then(|| self.range()).flatten()
    }

    pub(crate) fn playback_stop_at(&self) -> Option<u64> {
        (!self.looping).then_some(self.stop_at).flatten()
    }

    pub(crate) fn playback_end(&self) -> Option<u64> {
        self.playback_loop_range().map(|(_, end)| end).or_else(|| self.playback_stop_at())
    }

    pub(crate) fn proof(&self) -> Value {
        json!({"range": self.range(), "looping": self.looping,
            "reverse": self.reverse.map(|r| r.speed)})
    }
}

fn set_mark(marks: Marks, frame: u64, out: bool) -> Marks {
    let (start, end) = marks;
    if out {
        (start.filter(|start| *start < frame), Some(frame))
    } else {
        (Some(frame), end.filter(|end| *end > frame))
    }
}

pub(crate) fn smpte(frame: u64, fps: u32) -> String {
    let fps = u64::from(fps.max(1));
    let seconds = frame / fps;
    format!("{:02}:{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60, frame % fps)
}

fn digits(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok()).flatten()
}

pub(crate) fn parse_timecode(text: &str, current: u64, fps: u32, total: u64) -> Result<u64, String> {
    let bad = || "Enter HH:MM:SS:FF, a frame number, or +n / -n frames.".to_owned();
    let text = text.trim();
    let fps = u64::from(fps.max(1));
    let frame = if let Some(rest) = text.strip_prefix('+') {
        current.saturating_add(digits(rest).ok_or_else(bad)?)
    } else if let Some(rest) = text.strip_prefix('-') {
        current.saturating_sub(digits(rest).ok_or_else(bad)?)
    } else if text.contains(':') {
        let weights = [1, fps, 60 * fps, 3600 * fps];
        let fields: Vec<&str> = text.split(':').collect();
        if fields.len() > weights.len() {
            return Err(bad());
        }
        let fields: Vec<u64> = fields.iter().map(|field| digits(field).ok_or_else(bad)).collect::<Result<_, _>>()?;
        let invalid_frames = fields.last().is_some_and(|frames| *frames >= fps);
        let invalid_seconds = fields.len() >= 2 && fields[fields.len() - 2] >= 60;
        let invalid_minutes = fields.len() >= 3 && fields[fields.len() - 3] >= 60;
        if invalid_frames || invalid_seconds || invalid_minutes {
            return Err(bad());
        }
        fields.iter().rev().zip(weights).fold(0u64, |sum, (field, weight)| {
            sum.saturating_add(field.saturating_mul(weight))
        })
    } else {
        digits(text).ok_or_else(bad)?
    };
    Ok(frame.min(total.saturating_sub(1)))
}

pub(crate) fn edit_points(project: &Project, fps: u32, total: u64) -> Vec<u64> {
    let last = total.saturating_sub(1);
    let mut points: Vec<u64> = project.tracks.iter()
        .filter(|track| track.visible && !matches!(track.kind, TrackKind::Caption))
        .flat_map(|track| &track.items)
        .filter(|item| !item.hidden && item.bound_matte().is_none()
            && !matches!(item.content, Content::Caption { .. }))
        .flat_map(|item| [item.start, item.end])
        .map(|time| time.frame_ceil(fps).min(last))
        .chain([0, last])
        .collect();
    points.sort_unstable();
    points.dedup();
    points
}

pub(crate) fn neighbor(points: &[u64], at: u64, forward: bool) -> Option<u64> {
    if forward {
        points.iter().copied().find(|point| *point > at)
    } else {
        points.iter().rev().copied().find(|point| *point < at)
    }
}

fn range_step(from: u64, elapsed: Duration, fps: u32, speed: u32) -> u64 {
    from.saturating_sub((elapsed.as_secs_f64() * f64::from(fps) * f64::from(speed)) as u64)
}

fn step_rate(rate: PreviewRate, faster: bool) -> PreviewRate {
    let all = PreviewRate::ALL;
    let index = all.iter().position(|candidate| *candidate == rate).unwrap_or(0);
    all[if faster { (index + 1).min(all.len() - 1) } else { index.saturating_sub(1) }]
}

/// From the current motion to the wanted one: forward at a rate, or backward at a speed, or stopped.
fn jog_next(command: Command, forward: Option<PreviewRate>, reverse: Option<u32>) -> (Option<PreviewRate>, Option<u32>) {
    match command {
        Command::JogForward if reverse.is_some() => (None, None),
        Command::JogForward => (Some(forward.map_or(PreviewRate::X1, |rate| step_rate(rate, true))), None),
        Command::JogReverse => match (reverse, forward) {
            (Some(speed), _) => (None, Some((speed * 2).min(MAX_REVERSE))),
            (None, Some(rate)) if rate != PreviewRate::X1 => (Some(step_rate(rate, false)), None),
            _ => (None, Some(1)),
        },
        _ => (None, None),
    }
}

impl Preview {
    pub(crate) fn sync_range_end(&mut self) {
        self.transport.sync_total(self.total);
    }

    pub(crate) fn jog(&mut self, command: Command) {
        let forward = self.playing.is_some().then_some(self.playback_rate);
        let reverse = self.transport.reverse.map(|r| r.speed);
        let (forward, reverse) = jog_next(command, forward, reverse);
        self.transport.stop_at = None;
        self.transport.reverse = None;
        if let Some(speed) = reverse {
            if self.playing.is_some() {
                self.pause();
            }
            self.set_playback_rate(PreviewRate::X1);
            if self.target > 0 {
                self.transport.reverse = Some(Reverse { since: Instant::now(), from: self.target, speed, shown: self.target });
            }
        } else if let Some(rate) = forward {
            self.set_playback_rate(rate);
            if self.playing.is_none() {
                self.toggle();
            }
        } else {
            if self.playing.is_some() {
                self.pause();
            }
            self.set_playback_rate(PreviewRate::X1);
        }
    }

    pub(crate) fn mark(&mut self, out: bool) {
        if self.source_mark(out) {
            return;
        }
        self.sync_range_end();
        self.transport.marks = set_mark(self.transport.marks, self.target, out);
    }

    pub(crate) fn clear_range(&mut self) {
        self.transport.marks = (None, None);
        self.transport.stop_at = None;
    }

    pub(crate) fn play_range(&mut self) {
        self.sync_range_end();
        let range = match self.transport.playable_range() {
            Ok(range) => range,
            Err(()) => {
                self.note = Some("The marked range is outside the current timeline".into());
                return;
            }
        };
        self.transport.reverse = None;
        self.transport.stop_at = range.map(|(_, end)| end);
        self.seek(range.map_or(0, |(start, _)| start));
        if self.playing.is_none() {
            self.toggle();
        }
    }

    pub(crate) fn toggle_loop(&mut self) {
        self.transport.looping = !self.transport.looping;
        self.note = Some(if self.transport.looping { "Loop on" } else { "Loop off" }.into());
    }

    pub(crate) fn jump_edit(&mut self, forward: bool) {
        let points = edit_points(&self.project, self.fps, self.total);
        if let Some(frame) = neighbor(&points, self.target, forward) {
            self.seek(frame);
        }
    }

    pub(crate) fn ask_timecode(&mut self) {
        let now = smpte(self.target, self.fps);
        self.ask("Go to timecode", &now, String::new(), DialogEdit::Timecode);
    }

    pub(crate) fn go_to_timecode(&mut self, text: &str) {
        match parse_timecode(text, self.target, self.fps, self.total) {
            Ok(frame) => self.seek(frame),
            Err(message) => self.note = Some(message),
        }
    }

    pub(crate) fn transport_tick(&mut self, cx: &mut Context<Self>) {
        if let Some(reverse) = self.transport.reverse {
            self.reverse_tick(reverse, cx);
            return;
        }
        if self.playing.is_none() {
            self.transport.stop_at = None;
            return;
        }
        self.sync_range_end();
    }

    fn reverse_tick(&mut self, reverse: Reverse, cx: &mut Context<Self>) {
        if self.playing.is_some() || self.target != reverse.shown {
            self.transport.reverse = None;
            return;
        }
        let frame = range_step(reverse.from, reverse.since.elapsed(), self.fps, reverse.speed);
        if frame == reverse.shown {
            return;
        }
        self.seek_with_reveal(frame, true);
        self.transport.reverse = (frame > 0).then_some(Reverse { shown: frame, ..reverse });
        cx.notify();
    }

    pub(crate) fn transport_clock(&self, cx: &mut Context<Self>) -> AnyElement {
        flex_row().id("transport-clock").relative().w(t::ui(CLOCK_W)).h(t::ui(24.)).flex_none().whitespace_nowrap()
            .justify_end().pr(t::ui(2.))
            .rounded(t::ui(t::CONTROL_RADIUS)).bg(rgb(t::SUNKEN))
            .font_family(self.chrome.fonts.mono.clone())
            .text_size(t::ui(CLOCK_TEXT))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(t::TEXT))
            .cursor_pointer()
            .tooltip(t::tip("Go to timecode (⌃P)"))
            .when(self.transport.looping, |clock| clock.child(
                div().absolute().left(t::ui(2.)).child(Icon::Loop.draw(rgb(t::INTERACTION), 6.))))
            .child(smpte(self.target, self.fps))
            .child(self.chrome.measured.mark("transport_clock"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.ask_timecode();
                window.focus(&this.focus);
                cx.notify();
            }))
            .into_any_element()
    }

    pub(crate) fn range_overlay(&self, _from: f64, _to: f64, width: f32, height: f32) -> Option<AnyElement> {
        let (first, last) = self.transport.range()?;
        let x = |frame: u64| self.view.x_of(Time::of_frame(frame, self.fps));
        let (in_x, out_x) = (x(first), x(last + 1));
        let (left, right) = (in_x.clamp(t::LABEL_W, width), out_x.clamp(t::LABEL_W, width));
        if right <= left {
            return None;
        }
        let edge = || div().absolute().top_0().w(px(1.)).h_full().bg(rgb(t::INTERACTION));
        Some(div().absolute().top_0().left(px(left)).w(px(right - left)).h(px(height))
            .child(div().absolute().top(px(t::RULER_H)).left_0().w_full().bottom_0()
                .bg(rgba(t::INTERACTION << 8 | 0x14)))
            .child(div().absolute().top_0().left_0().w_full().h(px(t::RULER_H))
                .bg(rgba(t::INTERACTION_TINT << 8 | 0xb0))
                .child(self.chrome.measured.mark("transport_range")))
            .when(in_x >= t::LABEL_W, |range| range.child(edge().left_0()))
            .when(out_x <= width, |range| range.child(edge().right_0()))
            .into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const X1: PreviewRate = PreviewRate::X1;

    fn two_clips() -> Project {
        let mut project = crate::tests::project();
        let first = project.tracks[0].items[0].clone();
        let mut second = first.clone();
        second.id = "second".into();
        second.start = Time::from_millis(3000);
        second.end = Time::from_millis(4000);
        let mut hidden = first.clone();
        hidden.id = "hidden".into();
        hidden.start = Time::from_millis(1000);
        hidden.end = Time::from_millis(1500);
        hidden.hidden = true;
        project.tracks[0].items.extend([second, hidden]);
        let mut caption = project.tracks[0].clone();
        caption.id = "captions".into();
        caption.kind = TrackKind::Caption;
        caption.items[0].end = Time::from_millis(500);
        project.tracks.push(caption);
        let mut off = project.tracks[0].clone();
        off.visible = false;
        off.items = vec![first];
        off.items[0].end = Time::from_millis(700);
        project.tracks.push(off);
        project
    }

    #[test]
    fn smpte_formats_frames_from_the_right() {
        assert_eq!(smpte(0, 30), "00:00:00:00");
        assert_eq!(smpte(1457, 24), "00:01:00:17");
        assert_eq!(smpte(24 * 7200 + 5, 24), "02:00:00:05");
    }

    #[test]
    fn timecode_entry_accepts_fields_frames_and_offsets() {
        assert_eq!(parse_timecode("00:00:03:00", 0, 24, 1000), Ok(72));
        assert_eq!(parse_timecode("3:12", 0, 24, 1000), Ok(84));
        assert_eq!(parse_timecode("1:00:00", 0, 24, 100_000), Ok(1440));
        assert_eq!(parse_timecode(" 90 ", 0, 24, 1000), Ok(90));
        assert_eq!(parse_timecode("+10", 100, 24, 1000), Ok(110));
        assert_eq!(parse_timecode("-10", 5, 24, 1000), Ok(0));
        assert_eq!(parse_timecode("5000", 0, 24, 1000), Ok(999));
        assert_eq!(parse_timecode("1:00:00:00", 0, 24, 1000), Ok(999));
        for text in ["", "abc", "+x", "1:2:3:4:5", "1::2", "-", "1.5",
            "00:00:00:24", "00:00:60:00", "00:60:00:00"] {
            assert!(parse_timecode(text, 0, 24, 1000).is_err(), "{text}");
        }
    }

    #[test]
    fn marks_clear_the_opposite_mark_they_cross() {
        assert_eq!(set_mark((None, None), 10, false), (Some(10), None));
        assert_eq!(set_mark((Some(10), Some(20)), 25, false), (Some(25), None));
        assert_eq!(set_mark((Some(10), Some(20)), 20, false), (Some(20), None));
        assert_eq!(set_mark((Some(10), Some(20)), 15, true), (Some(10), Some(15)));
        assert_eq!(set_mark((Some(10), Some(20)), 5, true), (None, Some(5)));
        assert_eq!(set_mark((Some(10), Some(20)), 10, true), (None, Some(10)));
    }

    #[test]
    fn open_ended_ranges_run_to_the_ends_and_clamp() {
        let at = |marks| Transport { marks, last: 99, ..Default::default() }.range();
        assert_eq!(at((None, None)), None);
        assert_eq!(at((Some(10), None)), Some((10, 99)));
        assert_eq!(at((None, Some(30))), Some((0, 30)));
        assert_eq!(at((Some(10), Some(500))), Some((10, 99)));
        assert_eq!(at((Some(150), None)), None);
    }

    #[test]
    fn stale_marked_ranges_are_not_treated_as_unmarked_playback() {
        let mut transport = Transport { marks: (Some(150), None), last: 99, ..Default::default() };
        assert_eq!(transport.playable_range(), Err(()));
        transport.marks = (None, None);
        assert_eq!(transport.playable_range(), Ok(None));
    }

    #[test]
    fn transport_ranges_follow_the_current_timeline_length() {
        let mut transport = Transport { marks: (None, Some(80)), last: 99, ..Default::default() };
        assert_eq!(transport.range(), Some((0, 80)));
        transport.sync_total(40);
        assert_eq!(transport.range(), Some((0, 39)));
        transport.sync_total(120);
        assert_eq!(transport.range(), Some((0, 80)));
    }

    #[test]
    fn active_play_range_moves_its_stop_when_the_timeline_changes() {
        let mut transport = Transport { marks: (Some(20), None), last: 39, stop_at: Some(39), ..Default::default() };
        transport.sync_total(120);
        assert_eq!(transport.playback_stop_at(), Some(119));

        transport.marks.1 = Some(80);
        transport.stop_at = Some(80);
        transport.sync_total(40);
        assert_eq!(transport.playback_stop_at(), Some(39));
        transport.sync_total(120);
        assert_eq!(transport.playback_stop_at(), Some(80));
    }

    #[test]
    fn edit_points_skip_hidden_captions_and_invisible_tracks() {
        assert_eq!(edit_points(&two_clips(), 60, 240), vec![0, 120, 180, 239]);
        assert_eq!(edit_points(&crate::tests::project(), 60, 120), vec![0, 119]);
    }

    #[test]
    fn jumping_between_edits_stops_at_both_ends() {
        let points = [0, 120, 180, 239];
        assert_eq!(neighbor(&points, 120, true), Some(180));
        assert_eq!(neighbor(&points, 120, false), Some(0));
        assert_eq!(neighbor(&points, 130, false), Some(120));
        assert_eq!(neighbor(&points, 0, false), None);
        assert_eq!(neighbor(&points, 239, true), None);
    }

    #[test]
    fn reverse_steps_back_by_wall_time_and_speed() {
        let half = Duration::from_millis(500);
        assert_eq!(range_step(100, half, 24, 1), 88);
        assert_eq!(range_step(100, half, 24, 4), 52);
        assert_eq!(range_step(5, Duration::from_secs(2), 24, 1), 0);
    }

    #[test]
    fn jog_keys_shuttle_between_forward_reverse_and_stop() {
        use Command::{JogForward as L, JogReverse as J, JogStop as K};
        assert_eq!(jog_next(L, None, None), (Some(X1), None));
        assert_eq!(jog_next(L, Some(X1), None), (Some(PreviewRate::X1_25), None));
        assert_eq!(jog_next(L, Some(PreviewRate::X2), None), (Some(PreviewRate::X2), None));
        assert_eq!(jog_next(L, None, Some(2)), (None, None));
        assert_eq!(jog_next(J, None, None), (None, Some(1)));
        assert_eq!(jog_next(J, Some(X1), None), (None, Some(1)));
        assert_eq!(jog_next(J, Some(PreviewRate::X2), None), (Some(PreviewRate::X1_5), None));
        assert_eq!(jog_next(J, None, Some(1)), (None, Some(2)));
        assert_eq!(jog_next(J, None, Some(4)), (None, Some(4)));
        assert_eq!(jog_next(K, Some(PreviewRate::X2), None), (None, None));
        assert_eq!(jog_next(K, None, Some(2)), (None, None));
    }
}

use super::{Context, Preview, Rendered, Window, div};
use crate::chrome::{menu_row, menu_surface, text_button};
use crate::{icons::Icon, theme as t};
use gpui::{Menu, MenuItem};
use gpui::prelude::*;
use plastic_core::preview_rate::PreviewRate;
use std::time::Duration;

pub(super) const PICKER_WIDTH: f32 = 32.;
const PICKER: &str = "timeline_rate";
const MAX_COMPOSE_FPS: f64 = 60.;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Cadence {
    #[default]
    EveryFrame,
    Alternate,
}

impl Cadence {
    pub(super) fn for_playback(rate: PreviewRate, fps: u32) -> Self {
        if rate != PreviewRate::default() && rate.multiplier() * f64::from(fps) > MAX_COMPOSE_FPS {
            Self::Alternate
        } else {
            Self::EveryFrame
        }
    }

    pub(super) fn next(self, frame: u64, total: u64) -> u64 {
        self.at_or_after(frame.saturating_add(1), total)
    }

    pub(super) fn at_or_after(self, frame: u64, total: u64) -> u64 {
        if self == Self::Alternate && frame < total.saturating_sub(1) {
            frame + frame % 2
        } else {
            frame
        }
    }

    fn due(self, frame: u64, from: u64, total: u64, ready: impl Fn(u64) -> bool) -> u64 {
        let next = self.at_or_after(frame, total);
        if next != frame && (frame == from || !ready(next)) {
            (frame - frame % 2).max(from)
        } else {
            next
        }
    }
}

pub(super) fn wall_frames(elapsed: Duration, fps: u32, rate: PreviewRate) -> u64 {
    (elapsed.as_secs_f64() * f64::from(fps) * rate.multiplier()) as u64
}

#[derive(gpui::Action, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[action(namespace = playback, no_json)]
pub(super) struct SetRate(pub PreviewRate);

pub(super) fn menu() -> Menu {
    Menu {
        name: "Playback".into(),
        items: PreviewRate::ALL.into_iter()
            .map(|rate| MenuItem::action(format!("Playback at {}", rate.label()), SetRate(rate)))
            .chain(std::iter::once(MenuItem::separator()))
            .chain(crate::preview_quality::items())
            .collect(),
    }
}

impl Preview {
    pub(super) fn set_playback_rate(&mut self, rate: PreviewRate) {
        self.rate_picker_open = false;
        if self.playback_rate == rate { return; }
        self.playback_rate = rate;
        if self.playing.is_some() {
            self.seek_with_reveal(self.target, false);
        }
    }

    pub(super) fn step_playback_rate(&mut self, faster: bool) {
        let index = PreviewRate::ALL.iter().position(|rate| *rate == self.playback_rate)
            .expect("all preview rates are listed");
        let index = if faster { (index + 1).min(PreviewRate::ALL.len() - 1) }
            else { index.saturating_sub(1) };
        self.set_playback_rate(PreviewRate::ALL[index]);
    }

    pub(super) fn playback_rate_menu(&mut self, rate: SetRate, cx: &mut Context<Self>) {
        if !self.editor_modal_open() && !self.capturing_binding() && !self.close_prompt.visible()
            && self.prompt.is_none() && !self.export_dialog
        {
            self.set_playback_rate(rate.0);
            cx.notify();
        }
    }

    pub(super) fn playback_picture(&self) -> u64 {
        let Some((_, from)) = self.playing.filter(|_| self.buffering.is_none()) else {
            return self.target;
        };
        let cadence = Cadence::for_playback(self.playback_rate, self.fps);
        let picture = cadence.due(self.target, from, self.total,
            |next| self.ahead.lock().is_ok_and(|a| a.cache.contains_key(&next)));
        if cadence == Cadence::Alternate && self.shown < self.total { picture.max(self.shown) } else { picture }
    }

    pub(super) fn refresh_playback_picture(&mut self, window: &mut Window) -> Option<u64> {
        let audio = self.audio.as_ref().map(|a| a.frame(self.fps));
        let cadence = Cadence::for_playback(self.playback_rate, self.fps);
        if let (Some(frame), Some((_, from)), None, Cadence::Alternate) =
            (audio, self.playing, self.buffering, cadence)
        {
            let shown = self.shown;
            let cached = self.ahead.lock().ok().and_then(|mut a| {
                let picture = cadence.due(frame.min(self.total.saturating_sub(1)), from,
                    self.total, |next| a.cache.contains_key(&next));
                (picture > shown && a.cache.contains_key(&picture)).then(|| a.hit(picture))
                    .flatten().map(|bgra| (picture, bgra))
            });
            if let Some((frame, bgra)) = cached {
                self.show(Rendered { frame, bgra, generation: self.generation, missing_graphics: false,
                    took: Duration::ZERO }, window);
            }
        }
        audio
    }

    pub(super) fn publish_rate_proof(&self, state: &mut serde_json::Value, audio: Option<u64>) {
        if crate::app::proof_build() && self.no_activate {
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            state["playback_sample_at"] = serde_json::json!(START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64());
            state["audio_frame"] = serde_json::json!(audio);
            state["audio_error"] = serde_json::json!(self.audio_error);
            state["playback_buffering"] = serde_json::json!(self.buffering.is_some());
        }
    }

    pub(super) fn rate_picker(&self, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let button = t::keyboard_button(text_button("preview-rate", self.playback_rate.label()))
            .w(t::ui(PICKER_WIDTH)).h(t::ui(t::CONTROL_TARGET)).px(t::ui(0.)).justify_center()
            .tooltip(t::measured_tip("Preview playback speed", &self.chrome.measured));
        let trigger = self.chrome.measured.editor_action(button, PICKER, cx, |this, window, cx| {
            this.rate_picker_open = !this.rate_picker_open;
            window.focus(&this.focus);
            cx.notify();
        });
        div().relative().flex_none().child(trigger).when(self.rate_picker_open, |root| {
            let popup = menu_surface("preview-rate-menu").w(t::ui(136.))
                .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    if !this.chrome.measured.contains(PICKER, &event.position) {
                        this.rate_picker_open = false;
                        cx.notify();
                    }
                }))
                .children(PreviewRate::ALL.into_iter().enumerate().map(|(index, rate)| {
                    let active = rate == self.playback_rate;
                    let choice = menu_row(("preview-rate-option", index), Icon::Play, rate.label(),
                        if active { "✓" } else { "" }, false);
                    self.chrome.measured.editor_action(choice, format!("{PICKER}:{}", rate.label()),
                        cx, move |this, window: &mut Window, cx| {
                            this.set_playback_rate(rate);
                            window.focus(&this.focus);
                            cx.notify();
                        })
                }));
            root.child(div().absolute().left_0().top_0().size(gpui::px(0.)).child(gpui::deferred(
                gpui::anchored().anchor(gpui::Corner::BottomLeft).snap_to_window().child(popup),
            ).priority(1)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_playback_keeps_a_picture_within_one_frame_of_its_clock() {
        let cadence = Cadence::for_playback(PreviewRate::ALL[3], 60);
        let (start, end) = (5, 7206);
        assert_eq!(cadence.next(start, end), 6);
        assert_eq!(cadence.next(6, end), 8);
        assert_eq!(cadence.next(7204, end), 7205);
        assert_eq!(cadence.next(7205, end), end);
        for frame in start..end {
            let picture = cadence.due(frame, start, end, |_| true);
            assert!((start..end).contains(&picture));
            assert!(frame.abs_diff(picture) <= 1);
        }
    }

    #[test]
    fn silent_preview_clock_advances_by_each_rate() {
        assert_eq!(PreviewRate::ALL.map(|rate| wall_frames(Duration::from_secs(60), 60, rate)),
            [3600, 4500, 5400, 7200]);
    }

    #[test]
    fn resumed_playback_keeps_the_exact_odd_seek_frame() {
        let cadence = Cadence::Alternate;
        assert_eq!(cadence.due(105, 105, 200, |_| true), 105);
        assert_eq!(cadence.due(106, 105, 200, |_| true), 106);
        assert_eq!(cadence.due(107, 105, 200, |_| false), 106);
        assert_eq!(cadence.due(107, 105, 200, |_| true), 108);
    }
}

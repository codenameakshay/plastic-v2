use super::*;
use crate::theme as t;
use gpui::{AnyElement, Div, rgba};
use serde_json::{Value, json};

pub(crate) const METER_W: f32 = 36.;

pub(crate) const FLOOR_DB: f32 = -60.;
pub(crate) const DECAY_DB_PER_S: f32 = 20.;
pub(crate) const HOLD_S: f32 = 1.5;
const REDRAW: Duration = Duration::from_millis(34);
pub(crate) const TICKS: [f32; 5] = [0., -6., -12., -24., -48.];
pub(crate) const WARN_DB: f32 = -12.;
pub(crate) const HOT_DB: f32 = -3.;

const BAR_W: f32 = 6.;
const LABEL_W: f32 = 15.;
const LIGHT_H: f32 = 4.;
const TOP: f32 = 7.;
const BOTTOM: f32 = 6.;
const LABEL_TEXT: f32 = 8.;

#[derive(Clone, Copy, PartialEq)]
struct Peak {
    db: f32,
    age: f32,
}

impl Default for Peak {
    fn default() -> Self {
        Self { db: FLOOR_DB, age: 0. }
    }
}

pub(crate) struct Meters {
    levels: [f32; 2],
    peaks: [Peak; 2],
    clip: [bool; 2],
    was_playing: bool,
    last_step: Option<Instant>,
    last_notify: Option<Instant>,
    dirty: bool,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            levels: [FLOOR_DB; 2],
            peaks: [Peak::default(); 2],
            clip: [false; 2],
            was_playing: false,
            last_step: None,
            last_notify: None,
            dirty: false,
        }
    }
}

fn amp_to_db(amplitude: f32) -> f32 {
    if amplitude > 0. { (20. * amplitude.log10()).max(FLOOR_DB) } else { FLOOR_DB }
}

fn fall(level: f32, input: f32, dt: f32) -> f32 {
    if input >= level { input } else { (level - DECAY_DB_PER_S * dt).max(input).max(FLOOR_DB) }
}

fn hold(peak: Peak, input: f32, level: f32, dt: f32) -> Peak {
    if input >= peak.db {
        return Peak { db: input, age: 0. };
    }
    let age = peak.age + dt;
    let released = (age - HOLD_S).clamp(0., dt);
    Peak { db: (peak.db - DECAY_DB_PER_S * released).max(level).max(FLOOR_DB), age }
}

fn y_of(db: f32, height: f32) -> f32 {
    -db.clamp(FLOOR_DB, 0.) / -FLOOR_DB * height
}

impl Meters {
    pub(crate) fn proof(&self) -> Value {
        json!({"levels": self.levels, "peak_hold": self.peaks.map(|p| p.db), "clip": self.clip})
    }

    fn step(&mut self, amplitude: [f32; 2], dt: f32, playing: bool) -> bool {
        let before = (self.levels, self.peaks.map(|peak| peak.db), self.clip);
        if playing && !self.was_playing {
            self.clip = [false; 2];
        }
        self.was_playing = playing;
        for (channel, &input) in amplitude.iter().enumerate() {
            let db = amp_to_db(input);
            self.levels[channel] = fall(self.levels[channel], db, dt);
            self.peaks[channel] = hold(self.peaks[channel], db, self.levels[channel], dt);
            self.clip[channel] |= input >= 1.;
        }
        before != (self.levels, self.peaks.map(|peak| peak.db), self.clip)
    }
}

impl Preview {
    pub(crate) fn meters_tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let amplitude = self.audio.as_ref().map_or([0.; 2], |audio| audio.take_peaks());
        let dt = self.meters.last_step.replace(now)
            .map_or(0., |last| now.duration_since(last).as_secs_f32().min(0.1));
        let playing = self.playing.is_some();
        self.meters.dirty |= self.meters.step(amplitude, dt, playing);
        let due = self.meters.last_notify.is_none_or(|last| now.duration_since(last) >= REDRAW);
        if self.meters.dirty && due {
            self.meters.dirty = false;
            self.meters.last_notify = Some(now);
            cx.notify();
        }
    }

    pub(crate) fn meter_column(&self, height: f32) -> AnyElement {
        let bar_h = (height - TOP - BOTTOM).max(1.);
        let meters = &self.meters;
        let labels = div().relative().flex_none().w(px(LABEL_W)).h(px(height)).children(TICKS.map(|db| {
            div().absolute().top(px(TOP + y_of(db, bar_h) - LABEL_TEXT / 2.)).right(px(0.))
                .h(px(LABEL_TEXT)).line_height(px(LABEL_TEXT)).whitespace_nowrap()
                .child(format!("{}", db as i32))
        }));
        div().flex().flex_none().w(px(METER_W)).h(px(height)).overflow_hidden().bg(rgb(t::SUNKEN))
            .border_l_1().border_color(rgba(t::BORDER)).pl(px(1.)).pr(px(3.)).gap(px(2.))
            .font_family(self.chrome.fonts.mono.clone())
            .text_size(px(LABEL_TEXT)).text_color(rgb(t::TERTIARY))
            .child(labels)
            .child(meter_bar(meters.levels[0], meters.peaks[0].db, meters.clip[0], bar_h))
            .child(meter_bar(meters.levels[1], meters.peaks[1].db, meters.clip[1], bar_h))
            .into_any_element()
    }
}

fn meter_bar(level: f32, peak: f32, clipped: bool, height: f32) -> Div {
    let (hot, warn) = (y_of(HOT_DB, height), y_of(WARN_DB, height));
    let zone = |top: f32, bottom: f32, color: u32| {
        div().absolute().top(px(top)).left(px(0.)).w_full().h(px(bottom - top)).bg(rgb(color))
    };
    let line = |y: f32, thickness: f32, color: u32| {
        div().absolute().top(px((y - thickness / 2.).max(0.))).left(px(0.)).w_full().h(px(thickness)).bg(rgb(color))
    };
    let peak_color = match peak {
        db if db > HOT_DB => t::ERROR,
        db if db > WARN_DB => t::WARNING,
        _ => t::WAVEFORM,
    };
    div().flex().flex_col().flex_none().w(px(BAR_W)).h_full().gap(px(TOP - LIGHT_H))
        .child(div().flex_none().w_full().h(px(LIGHT_H)).rounded(px(1.))
            .bg(rgb(if clipped { t::ERROR } else { t::ACCENT })))
        .child(div().relative().flex_none().w_full().h(px(height)).overflow_hidden()
            .child(zone(0., hot, t::ERROR))
            .child(zone(hot, warn, t::WARNING))
            .child(zone(warn, height, t::WAVEFORM))
            .child(div().absolute().top(px(0.)).left(px(0.)).w_full().h(px(y_of(level, height))).bg(rgb(t::SUNKEN)))
            .children(TICKS.map(|db| line(y_of(db, height), 1., t::SUNKEN)))
            .when(peak > FLOOR_DB, |bar| bar.child(line(y_of(peak, height), 2., peak_color))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "{a} != {b}");
    }

    #[test]
    fn amplitude_maps_to_dbfs_with_a_floor() {
        near(amp_to_db(1.), 0.);
        near(amp_to_db(0.5), -6.02);
        near(amp_to_db(0.1), -20.);
        assert_eq!(amp_to_db(0.), -60.);
        assert_eq!(amp_to_db(0.0001), -60.);
        assert_eq!(amp_to_db(f32::NAN), -60.);
    }

    #[test]
    fn level_rises_instantly_and_decays_twenty_db_a_second_to_the_floor() {
        assert_eq!(fall(-60., -10., 0.), -10.);
        near(fall(-10., -60., 0.5), -20.);
        assert_eq!(fall(-50., -60., 1.), -60.);
        assert_eq!(fall(-10., -15., 1.), -15.);
    }

    #[test]
    fn peak_holds_for_one_and_a_half_seconds_then_falls() {
        let peak = hold(Peak::default(), -6., -6., 0.);
        assert_eq!((peak.db, peak.age), (-6., 0.));
        let peak = hold(peak, -60., -26., 1.4);
        assert_eq!((peak.db, peak.age), (-6., 1.4));
        let peak = hold(peak, -60., -54., 0.3);
        near(peak.db, -10.);
        let peak = hold(peak, -60., -60., 5.);
        assert_eq!(peak.db, -60.);
        assert_eq!(hold(Peak { db: -20., age: 1. }, -10., -10., 0.1).db, -10.);
    }

    #[test]
    fn settled_silence_stops_requesting_meter_redraws() {
        let mut meters = Meters::default();
        assert!(meters.step([0.01; 2], 0., true));
        assert!(meters.step([0.; 2], 1.1, true));
        let age = meters.peaks[0].age;
        assert_eq!(meters.levels, [FLOOR_DB; 2]);
        assert_eq!(meters.peaks.map(|peak| peak.db), [-40.; 2]);
        assert!(!meters.step([0.; 2], 0.034, true));
        assert!(meters.peaks[0].age > age);
    }

    #[test]
    fn bars_hold_clip_until_the_next_play_start() {
        let mut meters = Meters::default();
        assert!(!meters.step([0.; 2], 0.002, false));
        assert!(meters.step([1., 0.5], 0., true));
        assert_eq!(meters.clip, [true, false]);
        near(meters.levels[1], -6.02);
        assert!(meters.step([0.; 2], 2., true));
        near(meters.levels[0], -40.);
        near(meters.levels[1], -46.02);
        near(meters.peaks[0].db, -10.);
        assert_eq!(meters.clip, [true, false]);
        meters.step([0.; 2], 2., false);
        near(meters.peaks[0].db, -50.);
        meters.step([0.; 2], 4., false);
        assert_eq!(meters.levels, [-60.; 2]);
        assert_eq!(meters.peaks.map(|p| p.db), [-60.; 2]);
        assert_eq!(meters.clip, [true, false]);
        assert!(meters.step([0.; 2], 0., true));
        assert_eq!(meters.clip, [false; 2]);
        assert!(!meters.step([0.; 2], 0.002, true));
    }

    #[test]
    fn scale_positions_run_from_zero_db_at_the_top() {
        assert_eq!(y_of(0., 120.), 0.);
        assert_eq!(y_of(-12., 120.), 24.);
        assert_eq!(y_of(-48., 120.), 96.);
        assert_eq!(y_of(-90., 120.), 120.);
        assert_eq!(y_of(5., 120.), 0.);
    }
}

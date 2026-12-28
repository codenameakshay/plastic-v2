//! Inspector controls for speed (interpolation, freeze frames, ramps) and audio effects.

use super::*;
use crate::chrome::{flex_row, meta_text};
use crate::fx_inspector::{Action, Root, effect_action, field, label_cell, note_row, targets};
use crate::theme as t;
use gpui::Div;
use plastic_core::fx::{Band, BandKind, DeEss, Delay, Duck, Interpolation, Keys, Reverb};
use plastic_core::model::{Content, Item, Keyframe, MediaKind, Speed};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::rc::Rc;

/// Editor-only: how long the next freeze frame holds. Not saved.
pub(crate) struct State {
    pub(crate) hold: f64,
}

impl Default for State {
    fn default() -> Self {
        State { hold: 1. }
    }
}

pub(crate) const RATE: &[&str] = &["editor", "speedRate"];
pub(crate) const HOLD: &[&str] = &["editor", "freezeHold"];

/// The hold length when `path` is the freeze-hold field.
pub(crate) fn hold_value(path: &[&str], set: &Value) -> Option<f64> {
    if path != HOLD { return None; }
    set["editor"]["freezeHold"].as_f64()
}

pub(crate) fn speed_of(item: &Item) -> Option<&Speed> {
    match &item.content {
        Content::Video { speed, .. } | Content::Audio { speed, .. } => Some(speed),
        _ => None,
    }
}

pub(crate) fn slowed(speed: &Speed) -> bool {
    speed.rate < 1. || speed.ramp.is_some_and(|keys| keys.as_slice().iter().any(|key| key.value < 1.))
}

/// Interpolation on every selected slowed video, as one undo step.
pub(crate) fn interpolation_edit(project: &Project, selection: &BTreeSet<String>, primary: &str, value: Interpolation) -> Op {
    let ops = targets(project, selection, primary)
        .filter(|item| matches!(item.content, Content::Video { .. }))
        .filter(|item| speed_of(item).is_some_and(|speed| slowed(speed) && speed.interpolation != value))
        .map(|item| Op::Patch { item: item.id.clone(), set: json!({"speed": {"interpolation": value}}) })
        .collect();
    Op::Batch { ops }
}

/// Removes the speed ramp of every selected clip. The clip keeps its length and plays at the mean rate.
pub(crate) fn clear_ramp_edit(project: &Project, selection: &BTreeSet<String>, primary: &str) -> Op {
    let ops = targets(project, selection, primary).filter_map(|item| {
        let speed = speed_of(item).filter(|speed| speed.ramp.is_some())?;
        let mut set = json!({"speed": {"ramp": null}});
        if speed.rate >= 1. && !speed.interpolation.is_nearest() {
            set["speed"]["interpolation"] = json!(Interpolation::Nearest);
        }
        Some(Op::Patch { item: item.id.clone(), set })
    }).collect();
    Op::Batch { ops }
}

/// The speeds with a button: target, label and rate.
pub(crate) const SPEEDS: [(&str, &str, f32); 6] = [("fx_speed_025", "0.25×", 0.25), ("fx_speed_05", "0.5×", 0.5), ("fx_speed_1", "1×", 1.),
    ("fx_speed_15", "1.5×", 1.5), ("fx_speed_2", "2×", 2.), ("fx_speed_4", "4×", 4.)];

pub(crate) const RAMPS: [(&str, &str, &[(f64, f32)]); 4] = [
    ("fx_ramp_into_slow", "Ease into slow", &[(0., 1.), (0.35, 1.), (0.65, 0.3)]),
    ("fx_ramp_out_of_slow", "Ease out of slow", &[(0., 0.3), (0.35, 0.3), (0.65, 1.)]),
    ("fx_ramp_hero", "Hero", &[(0., 1.), (0.3, 1.), (0.45, 0.25), (0.6, 0.25), (0.75, 1.)]),
    ("fx_ramp_bump", "Speed bump", &[(0., 1.), (0.3, 1.), (0.45, 3.), (0.6, 3.), (0.75, 1.)]),
];

#[derive(Clone, Copy)]
pub(crate) enum Pace {
    Constant(f32),
    /// An index in `RAMPS`.
    Ramp(usize),
    /// Rates at times in the clip.
    Custom(Keys<16>),
}

/// The patch that plays `item` at `pace`. The clip keeps its length and its first frame, so the
/// source it uses changes. None when the source is too short.
// ponytail: mirrors `set_ramp` in plastic-cli; share it once it lives in plastic-core.
fn retimed(project: &Project, item: &Item, pace: Pace) -> Option<Op> {
    let (Content::Video { media, src_in, speed, .. } | Content::Audio { media, src_in, speed, .. }) = &item.content else { return None };
    let available = match project.media.get(media).map(|media| &media.kind) {
        Some(MediaKind::Video { duration, .. } | MediaKind::Audio { duration }) => Some(*duration),
        _ => None,
    };
    let len = item.end - item.start;
    let mut next = Speed { ramp: None, ..*speed };
    match pace {
        Pace::Constant(rate) => next.rate = rate,
        Pace::Ramp(n) => {
            let keys: Vec<_> = RAMPS[n].2.iter()
                .map(|&(at, value)| Keyframe { time: Time((len.0 as f64 * at).round() as i64), value, ease: None }).collect();
            next.ramp = Some(Keys::new(&keys).ok()?);
            next.rate = next.mean_rate(len) as f32;
        }
        Pace::Custom(keys) => {
            next.ramp = Some(keys);
            next.rate = next.mean_rate(len) as f32;
        }
    }
    let played = next.source_offset(len);
    let (start, end) = if speed.reverse {
        let end = speed.source_end.unwrap_or(*src_in + speed.source_offset(len));
        (end - played, end)
    } else {
        (*src_in, *src_in + played)
    };
    if start < Time::ZERO || available.is_some_and(|available| end > available) { return None; }
    next.source_end = (next.ramp.is_some() || speed.source_end.is_some()).then_some(end);
    if !slowed(&next) { next.interpolation = Interpolation::Nearest; }
    // A patch merges objects, so name what the new speed no longer has.
    let mut set = json!({"src_in": start, "speed": {"ramp": null, "source_end": null, "interpolation": next.interpolation}});
    for (key, value) in json!(next).as_object()? { set["speed"][key] = value.clone(); }
    Some(Op::Patch { item: item.id.clone(), set })
}

/// `pace` on every selected clip with a source clock, as one undo step.
pub(crate) fn speed_edit(project: &Project, selection: &BTreeSet<String>, primary: &str, pace: Pace) -> Result<Op, String> {
    let ops = targets(project, selection, primary).filter(|item| speed_of(item).is_some())
        .map(|item| retimed(project, item, pace)).collect::<Option<Vec<_>>>();
    ops.map(|ops| Op::Batch { ops }).ok_or_else(|| {
        let name = match pace { Pace::Constant(rate) => format!("{rate}×"), Pace::Ramp(n) => RAMPS[n].1.to_owned(), Pace::Custom(_) => "this ramp".into() };
        format!("Not enough footage for {name}. Shorten the clip or choose a slower speed.")
    })
}

/// Holds the frame at timeline `at` for `hold` on every selected clip under it, as one undo step.
pub(crate) fn freeze_edit(project: &Project, selection: &BTreeSet<String>, primary: &str, at: Time, hold: Time) -> Option<Op> {
    let ops: Vec<Op> = targets(project, selection, primary)
        .filter(|item| speed_of(item).is_some() && item.start < at && at < item.end)
        .map(|item| Op::Freeze { item: item.id.clone(), at, hold })
        .collect();
    (!ops.is_empty()).then_some(Op::Batch { ops })
}

/// A hold of whole frames, at least one.
pub(crate) fn hold_time(seconds: f64, fps: u32) -> Time {
    Time::of_frame((seconds * f64::from(fps)).round().max(1.) as u64, fps)
}

pub(crate) const KINDS: [(BandKind, &str, &str); 5] = [
    (BandKind::HighPass, "highPass", "High-pass"),
    (BandKind::LowShelf, "lowShelf", "Low shelf"),
    (BandKind::Peak, "peak", "Peak"),
    (BandKind::HighShelf, "highShelf", "High shelf"),
    (BandKind::LowPass, "lowPass", "Low-pass"),
];
pub(crate) const BANDS: [&str; 4] = ["Band 1", "Band 2", "Band 3", "Band 4"];
const BAND_IDS: [[&str; 5]; 4] = [
    ["fx_eq_0_kind", "fx_eq_0_remove", "fx_eq_0_freq", "fx_eq_0_gain", "fx_eq_0_q"],
    ["fx_eq_1_kind", "fx_eq_1_remove", "fx_eq_1_freq", "fx_eq_1_gain", "fx_eq_1_q"],
    ["fx_eq_2_kind", "fx_eq_2_remove", "fx_eq_2_freq", "fx_eq_2_gain", "fx_eq_2_q"],
    ["fx_eq_3_kind", "fx_eq_3_remove", "fx_eq_3_freq", "fx_eq_3_gain", "fx_eq_3_q"],
];
pub(crate) const BAND_PATHS: [[&[&str]; 4]; 4] = [
    [&["sound", "fx", "eq", "0", "kind"], &["sound", "fx", "eq", "0", "freq"], &["sound", "fx", "eq", "0", "gainDb"], &["sound", "fx", "eq", "0", "q"]],
    [&["sound", "fx", "eq", "1", "kind"], &["sound", "fx", "eq", "1", "freq"], &["sound", "fx", "eq", "1", "gainDb"], &["sound", "fx", "eq", "1", "q"]],
    [&["sound", "fx", "eq", "2", "kind"], &["sound", "fx", "eq", "2", "freq"], &["sound", "fx", "eq", "2", "gainDb"], &["sound", "fx", "eq", "2", "q"]],
    [&["sound", "fx", "eq", "3", "kind"], &["sound", "fx", "eq", "3", "freq"], &["sound", "fx", "eq", "3", "gainDb"], &["sound", "fx", "eq", "3", "q"]],
];

fn band(kind: BandKind, freq: f64) -> Value {
    let q = if kind == BandKind::Peak { 1. } else { std::f64::consts::FRAC_1_SQRT_2 };
    json!(Band { kind, freq, gain_db: 0., q })
}

/// EQ on starts with a high-pass at 80 Hz; off clears every band.
pub(crate) fn eq_toggle(current: &Value, on: bool) -> Option<Value> {
    let active = current.as_array().is_some_and(|bands| !bands.is_empty());
    (active != on).then(|| if on { json!([band(BandKind::HighPass, 80.)]) } else { json!([]) })
}

pub(crate) fn eq_add(current: &Value) -> Option<Value> {
    let mut bands = current.as_array().cloned().unwrap_or_default();
    (bands.len() < 4).then(|| {
        bands.push(band(BandKind::Peak, 1000.));
        Value::Array(bands)
    })
}

pub(crate) fn eq_remove(current: &Value, index: usize) -> Option<Value> {
    let mut bands = current.as_array()?.clone();
    (index < bands.len()).then(|| {
        bands.remove(index);
        Value::Array(bands)
    })
}

pub(crate) fn default_sound(effect: &str) -> Value {
    match effect {
        "deEsser" => json!(DeEss { amount: 0.5, freq: 6500. }),
        "reverb" => json!(Reverb { mix: 0.3, decay: 1.5, pre_delay: 0. }),
        "delay" => json!(Delay { time: 0.25, feedback: 0.35, mix: 0.3 }),
        _ => json!(Duck { amount_db: -12., threshold_db: -35., attack: 0.15, release: 0.4 }),
    }
}

/// A step that changes the second significant digit, so 80 Hz moves by 1 and 6500 Hz by 100.
pub(crate) fn frequency_step(freq: f64) -> f64 {
    10f64.powf(freq.max(10.).log10().floor() - 1.)
}

impl Preview {
    pub(crate) fn set_speed(&mut self, pace: Pace) {
        let Some(primary) = self.selected.clone() else { return };
        match speed_edit(&self.project, &self.selection, &primary, pace) {
            Ok(op) => self.edit_with_selection(op, true),
            Err(note) => self.note = Some(note),
        }
    }

    fn freeze_at_playhead(&mut self) {
        let Some(primary) = self.selected.clone() else { return };
        let at = self.playhead();
        let hold = hold_time(self.fx.hold, self.project.canvas.fps);
        match freeze_edit(&self.project, &self.selection, &primary, at, hold) {
            Some(op) => self.edit_with_selection(op, true),
            None => self.note = Some("Move the playhead inside the clip to freeze a frame.".into()),
        }
    }

    /// The Clip tab's Speed section, for video and audio clips.
    pub(crate) fn speed_section(&self, item: &Item, cx: &mut Context<Self>) -> Option<Div> {
        let speed = *speed_of(item)?;
        let disabled = self.fx_disabled(item);
        let pace = |pace: Pace| -> Action { Rc::new(move |this: &mut Preview| this.set_speed(pace)) };
        let rate = field(if speed.ramp.is_some() { "Average" } else { "Speed" }, speed.rate.into(), 0.25, 0.05, 16., RATE);
        let mut section = crate::panels::section("Speed").child(self.chrome.measured.mark("fx_speed"))
            .child(self.choice_row(None, SPEEDS.into_iter().map(|(id, label, rate)| {
                (id, label, speed.ramp.is_none() && speed.rate == rate, pace(Pace::Constant(rate)))
            }).collect(), disabled, cx))
            .child(self.numeric_row(item, rate, "fx_speed_rate", false, cx))
            .child(self.choice_row(Some("Ramp"), RAMPS.into_iter().enumerate()
                .map(|(n, (id, label, _))| (id, label, false, pace(Pace::Ramp(n)))).collect(), disabled, cx))
            .child(meta_text("The clip keeps its length. Faster speeds use more of the source."));
        // Interpolation makes frames between source frames, so only a slowed video has it.
        if matches!(item.content, Content::Video { .. }) && slowed(&speed) {
            let choice = |id: &'static str, name: &'static str, value: Interpolation| {
                (id, name, speed.interpolation == value, op_action(move |p, s, primary| interpolation_edit(p, s, primary, value)))
            };
            section = section.child(self.choice_row(Some("Interpolate"), vec![
                choice("fx_speed_nearest", "Nearest", Interpolation::Nearest),
                choice("fx_speed_blend", "Blend", Interpolation::Blend),
                choice("fx_speed_flow", "Flow", Interpolation::Flow),
            ], disabled, cx));
        }
        if let Some(keys) = speed.ramp {
            let rates = keys.as_slice().iter().map(|key| key.value);
            let (low, high) = rates.fold((f32::MAX, f32::MIN), |(low, high), rate| (low.min(rate), high.max(rate)));
            section = section.child(note_row("Ramp", format!("{} keys, {low:.2}× to {high:.2}×. Edit the curve in TSX or with plastic retime.", keys.as_slice().len())))
                .child({
                    let clear = op_action(clear_ramp_edit);
                    self.stabilize_button("fx_speed_clear_ramp", "Clear ramp", false, disabled, cx, move |this| clear(this))
                });
        }
        let hold = field("Hold", self.fx.hold, 0.25, 0.05, 30., HOLD);
        let inside = item.start < self.playhead() && self.playhead() < item.end;
        section = section.child(self.numeric_row(item, hold, "fx_speed_hold", false, cx))
            .child(self.stabilize_button("fx_speed_freeze", "Freeze frame at playhead", false, disabled || !inside, cx,
                Preview::freeze_at_playhead)
                .tooltip(t::tip("Hold the frame under the playhead. The clip keeps its length.")));
        Some(section)
    }

    /// The Clip tab's audio effects, for clips with sound.
    pub(crate) fn audio_fx_section(&self, item: &Item, cx: &mut Context<Self>) -> Option<Div> {
        let (_, _, gain, _) = item.content.sound()?;
        let fx = gain.fx;
        let disabled = self.fx_disabled(item);
        let eq_on = !fx.eq.is_empty();
        let mut section = crate::panels::section("Audio effects")
            .child(self.numeric_row(item, field("Pan", fx.pan, 0.05, -1., 1., &["sound", "fx", "pan"]), "fx_pan", true, cx))
            .child(self.chip_row(vec![
                ("fx_eq", "EQ", eq_on, None, effect_action(Root::Sound, "eq", move |_, current| eq_toggle(current, !eq_on))),
                ("fx_de_esser", "De-esser", fx.de_esser.is_some(), None, sound_toggle("deEsser", fx.de_esser.is_none())),
                ("fx_duck", "Duck under speech", fx.duck.is_some(), None, sound_toggle("duck", fx.duck.is_none())),
                ("fx_reverb", "Reverb", fx.reverb.is_some(), None, sound_toggle("reverb", fx.reverb.is_none())),
                ("fx_delay", "Delay", fx.delay.is_some(), None, sound_toggle("delay", fx.delay.is_none())),
            ], disabled, cx));
        for (n, band) in fx.eq.as_slice().iter().enumerate() {
            let [kind_id, remove_id, freq_id, gain_id, q_id] = BAND_IDS[n];
            let [kind_path, freq_path, gain_path, q_path] = BAND_PATHS[n];
            let at = KINDS.iter().position(|(kind, ..)| *kind == band.kind).unwrap_or(2);
            let next = nested(kind_path, json!(KINDS[(at + 1) % KINDS.len()].1));
            section = section.child(flex_row().min_h(px(32.)).gap(px(t::MD)).child(label_cell(BANDS[n]))
                .child(self.stabilize_button(kind_id, format!("{} ›", KINDS[at].2), false, disabled, cx, move |this| {
                    if let Some(primary) = this.selected.clone() {
                        this.edit_inspector_property(&primary, kind_path, next.clone());
                    }
                }).tooltip(t::tip("Change the filter type")))
                .child({
                    let remove = effect_action(Root::Sound, "eq", move |_, current| eq_remove(current, n));
                    self.stabilize_button(remove_id, "Remove", false, disabled, cx, move |this| remove(this))
                }));
            section = section.child(self.numeric_row(item, field("Frequency", band.freq, frequency_step(band.freq), 20., 20000., freq_path), freq_id, false, cx));
            if !matches!(band.kind, BandKind::HighPass | BandKind::LowPass) {
                section = section.child(self.numeric_row(item, field("Band gain", band.gain_db, 0.5, -24., 24., gain_path), gain_id, false, cx));
            }
            section = section.child(self.numeric_row(item, field("Q", band.q, 0.1, 0.1, 10., q_path), q_id, false, cx));
        }
        if eq_on && fx.eq.as_slice().len() < 4 {
            let add = effect_action(Root::Sound, "eq", |_, current| eq_add(current));
            section = section.child(self.stabilize_button("fx_eq_add", "Add band", false, disabled, cx, move |this| add(this)));
        }
        if let Some(de_ess) = fx.de_esser {
            section = section
                .child(self.numeric_row(item, field("De-ess", de_ess.amount, 0.05, 0., 1., &["sound", "fx", "deEsser", "amount"]), "fx_de_ess_amount", true, cx))
                .child(self.numeric_row(item, field("Frequency", de_ess.freq, frequency_step(de_ess.freq), 1000., 16000., &["sound", "fx", "deEsser", "freq"]), "fx_de_ess_freq", false, cx));
        }
        if let Some(duck) = fx.duck {
            section = section
                .child(self.numeric_row(item, field("Duck by", duck.amount_db, 1., -40., 0., &["sound", "fx", "duck", "amountDb"]), "fx_duck_amount", false, cx))
                .child(self.numeric_row(item, field("Threshold", duck.threshold_db, 1., -70., 0., &["sound", "fx", "duck", "thresholdDb"]), "fx_duck_threshold", false, cx))
                .child(self.numeric_row(item, field("Attack", duck.attack, 0.05, 0., 2., &["sound", "fx", "duck", "attack"]), "fx_duck_attack", false, cx))
                .child(self.numeric_row(item, field("Release", duck.release, 0.05, 0., 5., &["sound", "fx", "duck", "release"]), "fx_duck_release", false, cx));
        }
        if let Some(reverb) = fx.reverb {
            section = section
                .child(self.numeric_row(item, field("Reverb mix", reverb.mix, 0.05, 0., 1., &["sound", "fx", "reverb", "mix"]), "fx_reverb_mix", true, cx))
                .child(self.numeric_row(item, field("Decay", reverb.decay, 0.1, 0.1, 8., &["sound", "fx", "reverb", "decay"]), "fx_reverb_decay", false, cx))
                .child(self.numeric_row(item, field("Pre-delay", reverb.pre_delay, 0.01, 0., 0.5, &["sound", "fx", "reverb", "preDelay"]), "fx_reverb_pre_delay", false, cx));
        }
        if let Some(delay) = fx.delay {
            section = section
                .child(self.numeric_row(item, field("Delay time", delay.time, 0.05, 0.01, 2., &["sound", "fx", "delay", "time"]), "fx_delay_time", false, cx))
                .child(self.numeric_row(item, field("Feedback", delay.feedback, 0.05, 0., 0.95, &["sound", "fx", "delay", "feedback"]), "fx_delay_feedback", true, cx))
                .child(self.numeric_row(item, field("Delay mix", delay.mix, 0.05, 0., 1., &["sound", "fx", "delay", "mix"]), "fx_delay_mix", true, cx));
        }
        if let Some(keys) = fx.volume_keyframes {
            section = section.child(note_row("Volume keys", format!("{} keys replace the volume. Edit them in TSX or with plastic audio fx.", keys.as_slice().len())));
        }
        if let Some(keys) = fx.low_pass_keyframes {
            section = section.child(note_row("Low-pass keys", format!("{} keys sweep the cutoff. Edit them in TSX or with plastic audio fx.", keys.as_slice().len())));
        }
        Some(section)
    }
}

fn op_action(f: impl Fn(&Project, &BTreeSet<String>, &str) -> Op + 'static) -> Action {
    Rc::new(move |this: &mut Preview| {
        let Some(primary) = this.selected.clone() else { return };
        let op = f(&this.project, &this.selection, &primary);
        this.edit_with_selection(op, true);
    })
}

fn sound_toggle(effect: &'static str, on: bool) -> Action {
    effect_action(Root::Sound, effect, move |_, current| crate::fx_inspector::toggle(current, on.then(|| default_sound(effect)).as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx_inspector::tests::{commit, project, select};
    use crate::fx_inspector::{effect_map, field_edit, toggle};
    use plastic_core::ops;

    fn sound(project: &Project, id: &str) -> Value {
        let (t, i) = ops::find(project, id).unwrap();
        crate::fx_inspector::fx_json(&project.tracks[t].items[i], Root::Sound).unwrap().1
    }

    fn speed(project: &Project, id: &str) -> Value {
        let (t, i) = ops::find(project, id).unwrap();
        json!(speed_of(&project.tracks[t].items[i]).unwrap())
    }

    fn secs(s: f64) -> Time { Time::from_secs_ms(s) }

    #[test]
    fn pan_and_eq_bands_write_audio_fx() {
        let base = project();
        let pan = field("Pan", 0., 0.05, -1., 1., &["sound", "fx", "pan"]);
        let panned = commit(&base, &field_edit(&base, &select(&["a", "b"]), "a", pan.path, &pan.patch(pan.offset(-6.))));
        assert_eq!((sound(&panned, "a"), sound(&panned, "b")), (json!({"pan": -0.3}), json!({"pan": -0.3})));
        let eq = commit(&panned, &effect_map(&panned, &select(&["a"]), "a", Root::Sound, "eq", |c| eq_toggle(c, true)));
        let added = commit(&eq, &effect_map(&eq, &select(&["a"]), "a", Root::Sound, "eq", eq_add));
        assert_eq!(sound(&added, "a")["eq"], json!([
            {"kind": "highPass", "freq": 80.0, "gainDb": 0.0, "q": std::f64::consts::FRAC_1_SQRT_2},
            {"kind": "peak", "freq": 1000.0, "gainDb": 0.0, "q": 1.0},
        ]));
        let freq = field("Frequency", 1000., frequency_step(1000.), 20., 20000., BAND_PATHS[1][1]);
        let tuned = commit(&added, &field_edit(&added, &select(&["a"]), "a", freq.path, &freq.patch(freq.offset(5.))));
        let gain = field("Band gain", 0., 0.5, -24., 24., BAND_PATHS[1][2]);
        let boosted = commit(&tuned, &field_edit(&tuned, &select(&["a"]), "a", gain.path, &gain.patch(gain.offset(6.))));
        let shelf = commit(&boosted, &field_edit(&boosted, &select(&["a"]), "a", BAND_PATHS[1][0],
            &nested(BAND_PATHS[1][0], json!("highShelf"))));
        assert_eq!(sound(&shelf, "a")["eq"][1], json!({"kind": "highShelf", "freq": 1500.0, "gainDb": 3.0, "q": 1.0}));
        assert_eq!(field_edit(&shelf, &select(&["a", "b"]), "a", freq.path, &freq.patch(2000.)),
            Op::Batch { ops: vec![Op::Patch { item: "a".into(), set: json!({"audio": {"fx": {"eq": [
                {"kind": "highPass", "freq": 80.0, "gainDb": 0.0, "q": std::f64::consts::FRAC_1_SQRT_2},
                {"kind": "highShelf", "freq": 2000.0, "gainDb": 3.0, "q": 1.0},
            ]}}}) }] }, "b has no second band");
        let removed = commit(&shelf, &effect_map(&shelf, &select(&["a"]), "a", Root::Sound, "eq", |c| eq_remove(c, 0)));
        assert_eq!(sound(&removed, "a")["eq"], json!([{"kind": "highShelf", "freq": 1500.0, "gainDb": 3.0, "q": 1.0}]));
        let off = commit(&removed, &effect_map(&removed, &select(&["a"]), "a", Root::Sound, "eq", |c| eq_toggle(c, false)));
        assert_eq!(sound(&off, "a"), json!({"pan": -0.3}));
        assert_eq!(frequency_step(80.), 1.);
        assert_eq!(frequency_step(6500.), 100.);
    }

    #[test]
    fn de_esser_and_duck_write_audio_fx() {
        let base = project();
        let ducked = commit(&base, &effect_map(&base, &select(&["a", "b"]), "a", Root::Sound, "duck",
            |c| toggle(c, Some(&default_sound("duck")))));
        assert_eq!(sound(&ducked, "b"), json!({"duck": {"amountDb": -12.0, "thresholdDb": -35.0, "attack": 0.15, "release": 0.4}}));
        let amount = field("Duck by", -12., 1., -40., 0., &["sound", "fx", "duck", "amountDb"]);
        let deeper = commit(&ducked, &field_edit(&ducked, &select(&["a"]), "a", amount.path, &amount.patch(amount.offset(-3.))));
        assert_eq!(sound(&deeper, "a")["duck"]["amountDb"], json!(-15.0));
        let de_ess = commit(&deeper, &effect_map(&deeper, &select(&["a"]), "a", Root::Sound, "deEsser",
            |c| toggle(c, Some(&default_sound("deEsser")))));
        let more = field("De-ess", 0.5, 0.05, 0., 1., &["sound", "fx", "deEsser", "amount"]);
        let stronger = commit(&de_ess, &field_edit(&de_ess, &select(&["a"]), "a", more.path, &more.patch(more.parse("70%").unwrap())));
        assert_eq!(sound(&stronger, "a"), json!({"deEsser": {"amount": 0.7, "freq": 6500.0},
            "duck": {"amountDb": -15.0, "thresholdDb": -35.0, "attack": 0.15, "release": 0.4}}));
        let off = commit(&stronger, &effect_map(&stronger, &select(&["a", "b"]), "a", Root::Sound, "duck", |c| toggle(c, None)));
        assert_eq!((sound(&off, "a"), sound(&off, "b")), (json!({"deEsser": {"amount": 0.7, "freq": 6500.0}}), json!({})));
    }

    #[test]
    fn reverb_and_delay_write_audio_fx_and_badge_names() {
        let base = project();
        let rev = commit(&base, &effect_map(&base, &select(&["a", "b"]), "a", Root::Sound, "reverb",
            |c| toggle(c, Some(&default_sound("reverb")))));
        assert_eq!(sound(&rev, "b"), json!({"reverb": {"mix": 0.3, "decay": 1.5}}));
        let pre = field("Pre-delay", 0., 0.01, 0., 0.5, &["sound", "fx", "reverb", "preDelay"]);
        let pre_delayed = commit(&rev, &field_edit(&rev, &select(&["a"]), "a", pre.path, &pre.patch(0.03)));
        assert_eq!(sound(&pre_delayed, "a")["reverb"], json!({"mix": 0.3, "decay": 1.5, "preDelay": 0.03}));
        let del = commit(&pre_delayed, &effect_map(&pre_delayed, &select(&["a"]), "a", Root::Sound, "delay",
            |c| toggle(c, Some(&default_sound("delay")))));
        let fb = field("Feedback", 0.35, 0.05, 0., 0.95, &["sound", "fx", "delay", "feedback"]);
        let more_fb = commit(&del, &field_edit(&del, &select(&["a"]), "a", fb.path, &fb.patch(0.6)));
        assert_eq!(sound(&more_fb, "a")["delay"], json!({"time": 0.25, "feedback": 0.6, "mix": 0.3}));
        let (t, i) = ops::find(&more_fb, "a").unwrap();
        assert_eq!(crate::fx_inspector::names(&more_fb.tracks[t].items[i]), ["Reverb", "Delay"]);
        let off = commit(&more_fb, &effect_map(&more_fb, &select(&["a", "b"]), "a", Root::Sound, "reverb", |c| toggle(c, None)));
        assert_eq!(sound(&off, "b"), json!({}));
    }

    #[test]
    fn speed_buttons_keep_the_length_and_refuse_missing_footage() {
        let base = project();
        let one = select(&["a"]);
        let clip = |p: &Project| { let (t, i) = ops::find(p, "a").unwrap(); p.tracks[t].items[i].clone() };
        let src_in = |item: &Item| match &item.content { Content::Video { src_in, .. } => *src_in, _ => panic!("not a video") };
        let shown = |p: &Project, ms| {
            let item = clip(p);
            plastic_core::motion::source_time(*speed_of(&item).unwrap(), src_in(&item), item.start, item.end, Time::from_millis(ms)).secs()
        };
        let fast = commit(&base, &speed_edit(&base, &select(&["a", "b"]), "a", Pace::Constant(2.)).unwrap());
        assert_eq!((clip(&fast).start, clip(&fast).end), (Time::ZERO, secs(1.)));
        assert!((shown(&fast, 500) - 1.).abs() < 0.001, "2× plays twice the source");
        assert_eq!(speed(&fast, "b")["rate"], json!(2.0));
        let error = speed_edit(&base, &one, "a", Pace::Constant(5.)).unwrap_err();
        assert_eq!(error, "Not enough footage for 5×. Shorten the clip or choose a slower speed.");

        let reversed = commit(&base, &Op::Patch { item: "a".into(), set: json!({"src_in": secs(2.), "speed": {"rate": 1.0, "reverse": true}}) });
        let quick = commit(&reversed, &speed_edit(&reversed, &one, "a", Pace::Constant(2.)).unwrap());
        assert!((shown(&quick, 0) - shown(&reversed, 0)).abs() < 0.001, "a reversed clip keeps its first frame");
        assert_eq!(src_in(&clip(&quick)), secs(1.));

        let slow = commit(&base, &speed_edit(&base, &one, "a", Pace::Ramp(2)).unwrap());
        assert_eq!(clip(&slow).end, secs(1.));
        assert!(speed_of(&clip(&slow)).unwrap().ramp.is_some());
        let blended = commit(&slow, &interpolation_edit(&slow, &one, "a", Interpolation::Blend));
        let normal = commit(&blended, &speed_edit(&blended, &one, "a", Pace::Constant(1.)).unwrap());
        assert_eq!(speed(&normal, "a"), json!({"rate": 1.0, "reverse": false, "source_end": secs(1.)}));
        for ramp in 0..RAMPS.len() { commit(&base, &speed_edit(&base, &one, "a", Pace::Ramp(ramp)).unwrap()); }
    }

    #[test]
    fn freeze_interpolation_and_clear_ramp_write_speed() {
        let base = project();
        assert!(freeze_edit(&base, &select(&["a"]), "a", Time::ZERO, secs(0.5)).is_none(), "the playhead must be inside the clip");
        let frozen = commit(&base, &freeze_edit(&base, &select(&["a", "b"]), "a", secs(0.5), hold_time(0.5, 30)).unwrap());
        assert_eq!(speed(&frozen, "a"), json!({"rate": 0.5, "reverse": false, "source_end": secs(0.5),
            "ramp": [{"time": 0, "value": 1.0}, {"time": secs(0.5), "value": 1.0}, {"time": secs(0.5), "value": 0.0},
                {"time": secs(1.0), "value": 0.0}, {"time": secs(1.0), "value": 1.0}]}));
        assert_eq!(speed(&frozen, "b"), speed(&base, "b"), "b is not under the playhead");
        let blended = commit(&frozen, &interpolation_edit(&frozen, &select(&["a", "b"]), "a", Interpolation::Blend));
        assert_eq!(speed(&blended, "a")["interpolation"], json!("blend"));
        assert_eq!(speed(&blended, "b"), speed(&base, "b"), "interpolation applies to slowed clips only");
        let cleared = commit(&blended, &clear_ramp_edit(&blended, &select(&["a"]), "a"));
        assert_eq!(speed(&cleared, "a"), json!({"rate": 0.5, "reverse": false, "source_end": secs(0.5), "interpolation": "blend"}));
        assert_eq!(hold_value(HOLD, &nested(HOLD, json!(2.5))), Some(2.5));
        assert_eq!(hold_value(&["look", "opacity"], &json!({"look": {"opacity": 1}})), None);
        assert_eq!(hold_time(0.01, 30), Time::of_frame(1, 30));
    }
}

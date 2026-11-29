use crate::model::{Easing, Item, MediaKind, Project};
use crate::plan::AudioSeg;
use crate::time::Time;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::Range;

pub const CUT_KEY: &str = "plastic_jumpcut";
pub const CROSSFADE_MS: i64 = 15;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedCut {
    pub media: String,
    pub from: f64,
    pub to: f64,
    pub reason: String,
    pub words: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crossfade: bool,
    /// Maximum source seconds after the left trim and before the right trim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_limits: Option<[f64; 2]>,
}

pub fn recorded_cuts(item: &Item) -> Vec<RecordedCut> {
    item.unsupported
        .get(CUT_KEY)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

pub fn same_source_time(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}

pub struct Crossfade<'a> {
    pub left: &'a str,
    pub right: &'a str,
    pub at: Time,
    pub samples: Range<u64>,
    pub segments: [AudioSeg; 2],
    pub cut: RecordedCut,
}

/// Add source handles and fade both streams across the same output samples.
/// The visible edit, source anchors, and project duration do not move.
pub(crate) fn crossfade_track<'a>(
    project: &Project,
    items: &[&'a Item],
    segs: &mut [AudioSeg],
    sr: u32,
) -> Vec<Crossfade<'a>> {
    if !items
        .iter()
        .any(|item| item.unsupported.contains_key(CUT_KEY))
    {
        return Vec::new();
    }
    let mut starts = BTreeMap::new();
    let mut ends = BTreeMap::new();
    let mut marks = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        starts
            .entry(item.start)
            .and_modify(|i| *i = None)
            .or_insert(Some(index));
        ends.entry(item.end)
            .and_modify(|i| *i = None)
            .or_insert(Some(index));
        if item.unsupported.contains_key(CUT_KEY) {
            let cuts: Vec<_> = recorded_cuts(item)
                .into_iter()
                .filter(|cut| cut.crossfade)
                .collect();
            if !cuts.is_empty() {
                marks.insert(index, cuts);
            }
        }
    }
    let mut blended = Vec::new();
    for (&li, left_cuts) in &marks {
        let left = items[li];
        let Some(&Some(ri)) = starts.get(&left.end) else {
            continue;
        };
        if ends.get(&left.end) != Some(&Some(li)) {
            continue;
        }
        let Some(right_cuts) = marks.get(&ri) else {
            continue;
        };
        let right = items[ri];
        let (media, src_in, gain, speed) = left.content.sound().unwrap();
        let (other, src_to, other_gain, other_speed) = right.content.sound().unwrap();
        if media != other || speed.rate != other_speed.rate || speed.constant(&left.id).is_err() || other_speed.constant(&right.id).is_err() {
            continue;
        }
        let rate = f64::from(segs[li].rate);
        let src_from = src_in.secs() + (left.end - left.start).secs() * rate;
        let src_to = src_to.secs();
        let Some(cut) = left_cuts.iter().find(|cut| {
            cut.media == media
                && same_source_time(cut.from, src_from)
                && same_source_time(cut.to, src_to)
                && right_cuts.contains(cut)
        }) else {
            continue;
        };
        let at = left.end.sample_ceil(sr);
        let nominal = Time::from_millis(CROSSFADE_MS).sample_ceil(sr) / 2;
        let left_room = (at - left.start.sample_ceil(sr)) / 2;
        let right_room = (right.end.sample_ceil(sr) - at) / 2;
        let [left_limit, right_limit] = cut.handle_limits.unwrap_or_default();
        let source_end = match project.media.get(media).map(|m| &m.kind) {
            Some(MediaKind::Audio { duration } | MediaKind::Video { duration, .. }) => duration.secs(),
            _ => src_from,
        };
        let sample_slop = (Time::of_sample(at, sr) - left.end).secs() * rate;
        let to_samples = |seconds: f64| (seconds / rate * f64::from(sr) + 1e-7).floor() as u64;
        let right_limit_sample = ((src_to - right_limit) * f64::from(sr) - 1e-7).ceil() as u64;
        let right_handle = segs[ri].src_start.saturating_sub(right_limit_sample);
        let half = nominal.min(left_room).min(right_room)
            .min(to_samples((src_to - src_from) / 2.0))
            .min(to_samples(left_limit.min(source_end - src_from) - sample_slop))
            .min((right_handle as f64 / rate).floor() as u64);

        let authored_out = gain.fade_out.is_some_and(|time| time > Time::ZERO);
        let authored_in = other_gain.fade_in.is_some_and(|time| time > Time::ZERO);
        if authored_out || authored_in || half < Time::from_millis(1).sample_ceil(sr) {
            let out = nominal.min(left_room);
            let input = nominal.min(right_room);
            if !authored_out {
                segs[li].fade_out = out;
                segs[li].fade_out_easing = Easing::EqualPower;
            }
            if !authored_in {
                segs[ri].fade_in = input;
                segs[ri].fade_in_easing = Easing::EqualPower;
            }
            blended.push((li, ri, at - out..at + input, cut.clone()));
            continue;
        }

        let a = &mut segs[li];
        a.dst_end += half;
        a.fade_len += half;
        a.fade_out = 2 * half;
        a.fade_out_easing = Easing::EqualPower;
        let b = &mut segs[ri];
        b.src_start -= (half as f64 * rate).round() as u64;
        b.dst_start -= half;
        b.fade_len += half;
        b.fade_in = 2 * half;
        b.fade_in_easing = Easing::EqualPower;
        blended.push((li, ri, at - half..at + half, cut.clone()));
    }
    blended
        .into_iter()
        .map(|(li, ri, samples, cut)| Crossfade {
            left: &items[li].id,
            right: &items[ri].id,
            at: items[li].end,
            samples,
            segments: [segs[li].clone(), segs[ri].clone()],
            cut,
        })
        .collect()
}

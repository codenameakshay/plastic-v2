pub(crate) use plastic_core::audio_join::CUT_KEY as KEY;
use plastic_core::audio_join::{RecordedCut as Cut, recorded_cuts as read, same_source_time as matches};
use plastic_core::model::{Content, Item, Project, Speed};
use plastic_core::time::Time;
use std::collections::BTreeMap;

use super::{Side, ripple};

pub struct Removal {
    pub from: Time,
    pub to: Time,
    pub reason: &'static str,
    pub words: Vec<String>,
    pub handle_limits: Option<[f64; 2]>,
    pub across_join: bool,
}

fn write(item: &mut Item, cuts: Vec<Cut>) {
    if cuts.is_empty() {
        item.unsupported.remove(KEY);
    } else {
        item.unsupported.insert(KEY.into(), serde_json::json!(cuts));
    }
}

fn source(item: &Item) -> Option<(&str, Time, Speed)> {
    if let Some((media, start, _, speed)) = item.content.sound() {
        speed.constant(&item.id).ok()?;
        Some((media, start, speed))
    } else if let Content::Video {
        media,
        src_in,
        speed,
        ..
    } = &item.content
    {
        speed.constant(&item.id).ok()?;
        Some((media, *src_in, *speed))
    } else {
        None
    }
}

fn pair_range<'a>(left: &'a Item, right: &Item) -> Option<(&'a str, f64, f64)> {
    let (media, _, speed) = source(left)?;
    let (other, to, other_speed) = source(right)?;
    let from = ripple::source_out(left)?;
    let to = to.secs();
    (left.end == right.start
        && media == other
        && speed.rate == other_speed.rate
        && !speed.reverse
        && !other_speed.reverse
        && to > from)
        .then_some((media, from, to))
}

fn paired(left: &Item, right: &Item) -> Vec<Cut> {
    let Some((media, from, to)) = pair_range(left, right) else {
        return vec![];
    };
    let right_cuts = read(right);
    read(left)
        .into_iter()
        .filter(|cut| {
            cut.media == media
                && matches(cut.from, from)
                && matches(cut.to, to)
                && right_cuts.contains(cut)
        })
        .collect()
}

pub(super) fn known(left: &Item, right: &Item) -> bool {
    paired(left, right)
        .iter()
        .any(|cut| matches!(cut.reason.as_str(), "filler" | "retake"))
}

pub(super) fn protects(item: &Item, ids: &[&str], from: f64, to: f64, retakes_only: bool) -> bool {
    read(item).iter().any(|cut| {
        (cut.reason == "retake" || (!retakes_only && cut.reason == "filler"))
            && ids.contains(&cut.media.as_str())
            && from < cut.to - Time(1).secs()
            && to > cut.from + Time(1).secs()
    })
}

pub(super) fn same_layer(left: &Item, right: &Item) -> bool {
    left.unsupported
        .iter()
        .filter(|(key, _)| *key != KEY)
        .eq(right.unsupported.iter().filter(|(key, _)| *key != KEY))
}

pub(super) fn merge(joined: &mut Item, left: &Item, right: &Item) {
    let consumed = paired(left, right);
    let mut remaining = Vec::new();
    for cut in read(left).into_iter().chain(read(right)) {
        if !consumed.contains(&cut) && !remaining.contains(&cut) {
            remaining.push(cut);
        }
    }
    write(joined, remaining);
}

pub(super) fn record_replacement(items: &mut [Item], id: &str, words: &[String]) {
    let Some(right) = items.iter().find(|item| item.id == id) else { return };
    let Some((left, _)) = ripple::pair(items, right, Side::In) else { return };
    let left = left.to_owned();
    let Some((media, from, to)) = pair_range(items.iter().find(|item| item.id == left).unwrap(), right) else {
        return;
    };
    let cut = Cut {
        media: media.into(), from, to, reason: "retake".into(), words: words.to_vec(),
        crossfade: false, handle_limits: None,
    };
    for item in items.iter_mut().filter(|item| item.id == left || item.id == id) {
        let mut cuts = read(item);
        if !cuts.contains(&cut) {
            cuts.push(cut.clone());
            write(item, cuts);
        }
    }
}

pub fn record(
    original: &Project,
    result: &mut Project,
    ranges: &[(Time, Time)],
    removals: &[Removal],
) {
    let solo = original.tracks.iter().any(|track| track.solo);
    let at: BTreeMap<_, _> = ranges
        .iter()
        .filter_map(|&(from, to)| {
            let here: Vec<_> = removals
                .iter()
                .filter(|r| from <= r.from && r.to <= to)
                .collect();
            let first = here.first()?;
            let reason = if here.iter().any(|r| r.reason == "retake") {
                "retake"
            } else {
                first.reason
            };
            let crossfade = here.iter().any(|r| r.reason == "filler");
            let handle = |edge, start_side| here.iter().filter_map(|r| {
                let [left, right] = r.handle_limits?;
                let (at, limit) = if start_side { (r.from, left) } else { (r.to, right) };
                (edge == at).then_some(limit)
            }).reduce(f64::min).unwrap_or(0.0);
            let limits = crossfade.then(|| [handle(from, true), handle(to, false)]);
            let words: Vec<_> = here.iter().flat_map(|r| r.words.iter().cloned()).collect();
            let across_join = here.iter().any(|r| r.across_join);
            Some((
                plastic_core::edit::map_time(ranges, from),
                (from, to, reason, words, limits, across_join),
            ))
        })
        .collect();
    let mut updates = Vec::new();
    for (index, track) in result.tracks.iter().enumerate() {
        for left in &track.items {
            if left.bound_matte().is_some() || source(left).is_none() {
                continue;
            }
            let Some((_, right_id)) = ripple::pair(&track.items, left, Side::Out) else {
                continue;
            };
            let right = track
                .items
                .iter()
                .find(|item| item.id == right_id)
                .expect("pair item");
            let Some((media, from, to)) = pair_range(left, right) else {
                continue;
            };
            if let Some((start, end, reason, words, limits, across_join)) = at.get(&left.end) {
                let owns = |item: &Item, t: Time, clock: f64, start_edge: bool| {
                    let Some((id, src, speed)) = source(item) else {
                        return false;
                    };
                    let at = |t: Time| src.secs() + (t - item.start).secs() * f64::from(speed.rate);
                    !item.hidden
                        && !speed.reverse
                        && item.bound_matte().is_none()
                        && id == media
                        && if start_edge {
                            item.start < t && t <= item.end
                        } else {
                            item.start <= t && t < item.end
                        }
                        && matches(at(t), clock)
                };
                let original_track = &original.tracks[index];
                let before = &original_track.items;
                let recorded = before
                    .iter()
                    .any(|item| owns(item, *start, from, true) && owns(item, *end, to, false))
                    || (*across_join && before.iter().any(|item| owns(item, *start, from, true))
                        && before.iter().any(|item| owns(item, *end, to, false)));
                // A filler can touch an existing cut. Fade it, but do not let
                // filler provenance authorize restoring the old source gap.
                let blend_only = limits.is_some()
                    && before.iter().any(|item| owns(item, *start, from, true))
                    && before.iter().any(|item| owns(item, *end, to, false));
                if recorded || blend_only {
                    let handle_limits = left.content.sound().zip(right.content.sound())
                        .and_then(|((_, _, _, speed), _)| {
                            // The energy search heard only the part inside the original
                            // trim. A handle at an older splice must not reopen that gap.
                            let measured_room = |at, clock, start_edge| {
                                before.iter().filter(|item| {
                                    original_track.visible && !original_track.muted
                                        && (!solo || original_track.solo)
                                        && item.content.sound().is_some_and(|(_, _, gain, _)| !gain.is_silent())
                                        && owns(item, at, clock, start_edge)
                                }).map(|item| {
                                    if start_edge { item.end - at } else { at - item.start }
                                }).max().unwrap_or(Time::ZERO).secs()
                            };
                            limits.map(|[left, right]| {
                                [
                                    left.min(measured_room(*start, from, true)),
                                    right.min(measured_room(*end, to, false)),
                                ].map(|sec| sec * f64::from(speed.rate))
                            })
                        });
                    updates.push((
                        left.id.clone(),
                        right.id.clone(),
                        Cut {
                            media: media.to_owned(),
                            from,
                            to,
                            reason: if recorded { *reason } else { "splice" }.into(),
                            words: words.clone(),
                            crossfade: handle_limits.is_some(),
                            handle_limits,
                        },
                    ));
                }
            }
        }
    }
    for (left, right, cut) in updates {
        for id in [left, right] {
            let (track, index) = plastic_core::ops::find(result, &id).expect("cut item");
            let item = &mut result.tracks[track].items[index];
            let mut cuts = read(item);
            if !cuts.contains(&cut) {
                cuts.push(cut.clone());
                write(item, cuts);
            }
        }
    }
}

use plastic_core::model::{Content, Easing, Item, Project, Track, TrackKind};
use plastic_core::ops::Op;
use plastic_core::time::Time;

/// A gap stops at the next clip. Empty lanes and the space after the last clip
/// do not have a closing edge.
pub(crate) fn gap_at(track: &Track, at: Time) -> Option<(Time, Time)> {
    if track.locked || at < Time::ZERO {
        return None;
    }
    let mut left = Time::ZERO;
    let mut right = None;
    for item in &track.items {
        if item.start <= at && at < item.end {
            return None;
        }
        if item.end <= at {
            left = left.max(item.end);
        } else if item.start > at {
            right = Some(right.map_or(item.start, |prior: Time| prior.min(item.start)));
        }
    }
    right.filter(|right| *right - left >= Time::from_millis(10)).map(|right| (left, right))
}

pub(crate) fn close_gap_op(track: &Track, at: Time, expected: (Time, Time)) -> Option<Op> {
    let (start, end) = gap_at(track, at)?;
    if (start, end) != expected {
        return None;
    }
    let len = end - start;
    Some(Op::Batch {
        ops: track.items.iter().filter(|item| item.start >= end)
            .map(|item| Op::Move { item: item.id.clone(), start: item.start - len, to_track: None })
            .collect(),
    })
}

pub(crate) fn delete_track(project: &Project, id: &str) -> Option<Project> {
    let row = project.tracks.iter().position(|track| track.id == id && !track.locked)?;
    let mut next = project.clone();
    next.tracks.remove(row);
    for track in &mut next.tracks {
        for item in &mut track.items {
            if let Content::LayoutSwitch { slots, .. } = &mut item.content
                && slots.iter().any(|slot| slot.track_id == id)
            {
                if track.locked {
                    return None;
                }
                slots.retain(|slot| slot.track_id != id);
            }
        }
    }
    Some(next)
}

pub(crate) fn transition_at_playhead(
    project: &Project,
    at: Time,
    tolerance: Time,
    selected: &[String],
) -> Option<(String, Option<Op>)> {
    let mut best: Option<((bool, u64, Time), &Item, &Item)> = None;
    for track in project.tracks.iter().filter(|t| t.kind == TrackKind::Video && t.visible && !t.locked) {
        let preferred = track.items.iter().any(|item| selected.contains(&item.id));
        let mut clips: Vec<_> = track.items.iter().filter(|item| item.bound_matte().is_none()).collect();
        clips.sort_by_key(|item| (item.start, item.end));
        let eligible = |item: &Item| !item.hidden
            && matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Text { .. });
        for pair in clips.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            let distance = left.end.0.abs_diff(at.0);
            let rank = (!preferred, distance, left.end);
            if left.end.0.abs_diff(right.start.0) >= Time::from_millis(10).0 as u64
                || distance > tolerance.0.unsigned_abs()
                || !eligible(left) || !eligible(right)
            {
                continue;
            }
            if best.as_ref().is_none_or(|(best_rank, ..)| rank < *best_rank) {
                best = Some((rank, left, right));
            }
        }
    }
    let (_, left, right) = best?;
    let left_has = crate::panels::look_of(left)?.transition_out.is_some();
    let right_has = crate::panels::look_of(right)?.transition_in.is_some();
    let focus = if left_has && !right_has { &left.id } else { &right.id };
    let add = (!left_has && !right_has).then(|| {
        let duration = Time::from_millis(600).min(left.end - left.start).min(right.end - right.start);
        let preset = serde_json::json!({"preset": "dissolve", "duration": duration, "easing": Easing::EaseInOut});
        Op::Batch { ops: vec![
            Op::Patch { item: left.id.clone(), set: serde_json::json!({"look": {"transition_out": preset}}) },
            Op::Patch { item: right.id.clone(), set: serde_json::json!({"look": {"transition_in": preset}}) },
        ] }
    });
    Some((focus.clone(), add))
}

#[cfg(test)]
#[path = "u3_media_timeline_tracks.rs"]
mod u3_media_timeline_tracks;

#[cfg(test)]
#[path = "w3_menus_transitions.rs"]
mod w3_menus_transitions;

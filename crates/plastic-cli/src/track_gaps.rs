use crate::inspect::Finding;
use plastic_core::model::{Content, Item, MediaKind, Project};
use plastic_core::ops;
use plastic_core::time::{FLICKS_PER_SEC, Time};
use std::ops::Range;

const BARE_EXPORT_FPS: u32 = 30;
const UNKNOWN_EXPORT_FPS: u32 = 60;

struct Gap<'a> {
    track: &'a str,
    left: &'a Item,
    to: Time,
    frame: Option<(u32, Time)>,
    locked: bool,
    /// A `gap-ok` timeline marker sits in the gap: the author left it on purpose.
    intended: bool,
}

/// A marker named `gap-ok` (or `gap-ok: why`) at or within a millisecond of the gap says it is deliberate.
fn marked_intended(p: &Project, from: Time, to: Time) -> bool {
    let slack = Time::from_millis(1);
    let lo = Time(from.0.saturating_sub(slack.0));
    let hi = Time(to.0.saturating_add(slack.0));
    p.markers.iter().any(|m| {
        let name = m.name.trim().to_ascii_lowercase();
        name.strip_prefix("gap-ok").is_some_and(|rest| rest.is_empty() || rest.starts_with(':') || rest.starts_with(char::is_whitespace))
            && lo <= m.at && m.at <= hi
    })
}

pub(crate) fn valid_fps(fps: u32) -> bool {
    fps != 0 && FLICKS_PER_SEC % i64::from(fps) == 0
}

fn frame_in_gap(from: Time, to: Time, fps: u32, range: Option<&Range<Time>>) -> Option<Time> {
    if !valid_fps(fps) {
        return None;
    }
    // Millisecond-authored cuts can round a 60 fps frame to 17 ms. Longer
    // holes can be intentional (e.g. captions) and are not rounding seams.
    let seam = Time::from_millis(i64::from(1000_u32.div_ceil(fps)));
    if to - from > seam {
        return None;
    }
    let from = range.map_or(from, |range| from.max(range.start));
    let to = range.map_or(to, |range| to.min(range.end));
    if from >= to {
        return None;
    }
    let frame = Time::of_frame(from.frame_ceil(fps), fps);
    (frame < to).then_some(frame)
}

fn gaps<'a>(p: &'a Project, range: Option<&Range<Time>>, export_fps: Option<u32>) -> Vec<Gap<'a>> {
    // Delivery and project frame grids need not nest (e.g. 24 and 60 fps).
    // Preserve the bare CLI export grid as well.
    let rates = [p.canvas.fps, BARE_EXPORT_FPS, export_fps.unwrap_or(UNKNOWN_EXPORT_FPS)];
    let solo = p.tracks.iter().any(|track| track.solo);
    let mut found = Vec::new();
    for track in p.tracks.iter().filter(|track| track.visible) {
        let audible = |item: &Item| !track.muted && (!solo || track.solo)
            && item.content.sound().is_some_and(|(id, _, gain, _)| !gain.is_silent()
                && p.media.get(id).is_some_and(|media| matches!(media.kind,
                    MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. })));
        let mut items: Vec<_> = track.items.iter()
            .filter(|item| !item.hidden && item.bound_matte().is_none() && item.start < item.end)
            .collect();
        items.sort_unstable_by_key(|item| (item.start, item.end, &item.id));
        let mut previous: Option<&Item> = None;
        for item in items {
            if let Some(left) = previous
                && left.end < item.start
            {
                let frame = rates.into_iter().find_map(|fps| {
                    frame_in_gap(left.end, item.start, fps, range).map(|frame| (fps, frame))
                });
                let duration = item.start - left.end;
                // A seam can drop audio samples even if every video frame is covered.
                // Ignore sub-millisecond numerical drift under half a millisecond.
                let audio_dropout = duration.0 >= FLICKS_PER_SEC / 2000
                    && duration <= Time::of_frame(1, UNKNOWN_EXPORT_FPS) + Time::from_millis(1)
                    && audible(left) && audible(item)
                    && range.is_none_or(|range| left.end < range.end && range.start < item.start);
                if frame.is_some() || audio_dropout {
                    found.push(Gap { track: &track.name, left, to: item.start, frame, locked: track.locked, intended: marked_intended(p, left.end, item.start) });
                }
            }
            if previous.is_none_or(|left| item.end > left.end) {
                previous = Some(item);
            }
        }
    }
    found
}

fn extended_out(p: &Project, item: &Item, to: Time) -> Option<(Item, Time)> {
    let mut extended = item.clone();
    let (src_in, speed) = match &mut extended.content {
        Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. } => (src_in, speed),
        _ => return None,
    };
    let rate = f64::from(speed.constant(&item.id).ok()?);
    if !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    let length = |end: Time| (end - item.start).secs() * rate;
    let old_out = Time::try_from_secs(src_in.secs() + length(item.end))?;
    if speed.source_end.is_some_and(|end| end < old_out - Time(1)) {
        return None; // The clip already holds at its authored source boundary.
    }
    let (out_point, lo, hi) = if speed.reverse {
        let endpoint = speed.source_end.unwrap_or(old_out);
        *src_in = Time::try_from_secs(endpoint.secs() - length(to))?;
        speed.source_end = Some(endpoint);
        (*src_in, *src_in, endpoint)
    } else {
        let end = Time::try_from_secs(src_in.secs() + length(to))?;
        if speed.source_end.is_some() {
            speed.source_end = Some(end);
        }
        (end, *src_in, end)
    };
    let in_bounds = lo >= Time::ZERO && item.content.media_sources().all(|id| {
        p.media.get(id).is_some_and(|media| match media.kind {
            MediaKind::Audio { duration } | MediaKind::Video { duration, .. } => hi <= duration,
            _ => false,
        })
    });
    extended.end = to;
    in_bounds.then_some((extended, out_point))
}

pub(crate) fn findings<'a>(p: &'a Project, range: Option<&Range<Time>>, export_fps: Option<u32>) -> impl Iterator<Item = Finding> + use<'a> {
    let gaps = gaps(p, range, export_fps);
    let ramped: std::collections::BTreeSet<&str> = gaps.iter().filter(|gap| !gap.intended && matches!(&gap.left.content,
        Content::Video { speed, .. } | Content::Audio { speed, .. } if speed.ramp.is_some())).map(|gap| gap.left.id.as_str()).collect();
    let skipped: Vec<_> = ramped.into_iter().map(|id| super::ramp_skipped(id, "track gap repair")).collect();
    gaps.into_iter().map(|gap| {
        let effect = match gap.frame {
            Some((fps, frame)) => format!("contains frame at {:.9}s ({fps} fps)", frame.secs()),
            None => "interrupts audio between video frames".into(),
        };
        Finding {
            severity: if gap.intended { "info" } else { "warning" },
            item: Some(gap.left.id.clone()),
            message: format!("track gap on {:?}: {:.9}s to {:.9}s, {effect}{}",
                gap.track, gap.left.end.secs(), gap.to.secs(), if gap.intended { " (marked gap-ok, intended)" } else { "" }),
            fix: if gap.intended {
                "None. A gap-ok marker marks this gap as deliberate.".into()
            } else if !gap.locked && extended_out(p, gap.left, gap.to).is_some() {
                format!("Run verify --fix-joins to extend {} to {:.9}s without moving other clips.",
                    gap.left.id, gap.to.secs())
            } else {
                "Review the gap. The earlier clip is locked or has no source to extend.".into()
            },
        }
    }).chain(skipped)
}

pub(crate) struct ClosedGap {
    pub item: String,
    pub from: Time,
    pub to: Time,
    pub source_time: f64,
}

pub(crate) fn repair(p: &mut Project, export_fps: Option<u32>, range: Option<&Range<Time>>) -> Vec<ClosedGap> {
    let candidates: Vec<_> = gaps(p, range, export_fps).into_iter()
        .filter(|gap| !gap.locked && !gap.intended)
        .filter_map(|gap| extended_out(p, gap.left, gap.to).map(|(item, source)| (item, gap.left.end, source)))
        .collect();
    candidates.into_iter().filter_map(|(extended, from, source)| {
        let (ti, ii) = ops::find(p, &extended.id)?;
        let closed = ClosedGap { item: extended.id.clone(), from, to: extended.end, source_time: source.secs() };
        p.tracks[ti].items[ii] = extended;
        Some(closed)
    }).collect()
}

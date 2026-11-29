use crate::model::{Content, Item, MatteBinding, MediaKind, Project, TrackKind};
use crate::motion::{source_span, source_time};
use crate::plan::layer_order;
use crate::time::Time;
use std::collections::{HashMap, HashSet};

/// The source clock interval for an authored matte. Disabled or not-ready masks do not draw.
pub fn authored_range(value: &serde_json::Value) -> anyhow::Result<Option<(Time, Time)>> {
    use anyhow::{Context, ensure};
    let object = value.as_object().context("matte settings must be an object")?;
    let enabled = object.get("enabled").map(|v| v.as_bool().context("enabled must be boolean")).transpose()?.unwrap_or(false);
    let ready = object.get("status").map(|v| v.as_str().context("status must be a string")).transpose()?.is_none_or(|status| status == "ready");
    let span = if let Some(range) = object.get("sourceRange") {
        let time = |key| range.get(key).and_then(serde_json::Value::as_f64).and_then(Time::try_from_secs).context("invalid sourceRange timestamp");
        let (from, to) = (time("startTime")?, time("endTime")?);
        ensure!(Time::ZERO <= from && from < to, "sourceRange must be nonnegative and nonempty");
        (from, to)
    } else {
        (Time::ZERO, Time(i64::MAX))
    };
    Ok((enabled && ready).then_some(span))
}

pub(crate) fn reserved_item_ids(p: &Project) -> impl Iterator<Item = &str> {
    p.tracks.iter().flat_map(|t| &t.items).flat_map(|item| {
        std::iter::once(item.id.as_str()).chain(item.bound_matte().map(|(binding, _)| binding.clip.as_str()))
    })
}

pub(crate) fn add_fragment_bindings(p: &mut Project, fragments: &HashMap<String, Vec<String>>) {
    if fragments.is_empty() { return; }
    let mut used_ids: HashSet<String> = reserved_item_ids(p).map(str::to_owned).collect();
    for track in &mut p.tracks {
        let mut added = Vec::new();
        for item in &track.items {
            let Some((binding, _)) = item.bound_matte() else { continue };
            let Some(ids) = fragments.get(&binding.clip) else { continue };
            for id in ids {
                let mut copy = item.clone();
                let Content::Video { look, .. } = &mut copy.content else { unreachable!() };
                look.matte_binding.as_mut().unwrap().clip.clone_from(id);
                copy.id = (2..).map(|n| format!("{}~{n}", item.id)).find(|id| used_ids.insert(id.clone())).unwrap();
                added.push(copy);
            }
        }
        if !added.is_empty() {
            track.items.extend(added);
            track.items.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
        }
    }
}

fn visible_items(p: &Project) -> impl Iterator<Item = (usize, &Item)> {
    p.tracks.iter().enumerate()
        .filter(|(_, t)| t.visible && matches!(t.kind, TrackKind::Video | TrackKind::Caption))
        .flat_map(|(ti, t)| t.items.iter().filter(|i| !i.hidden).map(move |i| (ti, i)))
}

/// Bind only generated cutouts that still match the source clip they were prepared over.
pub fn bind_legacy_mattes(p: &mut Project) -> usize {
    let titles: Vec<_> = visible_items(p).filter(|(_, i)| i.behind_subject()).collect();
    if titles.is_empty() { return 0; }
    let bindings: Vec<_> = visible_items(p).filter_map(|(ti, item)| {
        let Content::Video { media, src_in, audio: None, look, speed, .. } = &item.content else { return None };
        let matte = look.matte.as_ref()?;
        if look.matte_binding.is_some() || matte.invert || speed.reverse || item.start >= item.end { return None; }
        let track = &p.tracks[ti];
        if track.name != "Cutout" || !item.name.ends_with(" (cutout)") {
            return None;
        }
        let (clip_id, serial) = matte.media.strip_prefix("matte-")?.rsplit_once('-')?;
        if serial.parse::<u64>().ok()? == 0 { return None; }
        let mask = p.media.get(&matte.media)?;
        let filename = format!("{}.mkv", matte.media);
        if mask.path != std::path::Path::new("mattes").join(&filename) || mask.name != filename { return None; }
        let MediaKind::Video { width, height, has_audio: false, .. } = mask.kind else { return None };
        if !matches!(p.media.get(media)?.kind, MediaKind::Video { width: w, height: h, .. } if w == width && h == height) {
            return None;
        }
        let mut original_look = look.clone();
        original_look.matte = None;
        let span = (item.start, item.end);
        let (from, to) = source_span(*speed, *src_in, item.start, item.end, span);
        let mut sources = visible_items(p).filter(|&(si, source)| {
            let Content::Video { media: id, src_in, look, speed: rate, .. } = &source.content else { return false };
            id == media && *look == original_look && rate == speed
                && source.start <= item.start && item.end <= source.end
                && (source.start == item.start || look.keyframes.is_empty())
                && ((source.start, source.end) == span || (look.transition_in.is_none() && look.transition_out.is_none()))
                && source_span(*rate, *src_in, source.start, source.end, span) == (from, to)
                && titles.iter().any(|&(tj, title)| item.start < title.end && title.start < item.end
                    && layer_order((si, source), (tj, title)).is_lt() && layer_order((ti, item), (tj, title)).is_gt())
        });
        let (_, source) = sources.next()?;
        (source.id == clip_id && sources.next().is_none()).then(|| (item.id.clone(), MatteBinding { clip: clip_id.into(), from, to }))
    }).collect();
    for (id, binding) in &bindings {
        let (ti, ii) = crate::ops::find(p, id).unwrap();
        if let Content::Video { look, .. } = &mut p.tracks[ti].items[ii].content {
            look.matte_binding = Some(binding.clone());
        }
    }
    bindings.len()
}

pub fn unprepared_behind_subject(p: &Project) -> Vec<&str> {
    visible_items(p)
        .filter(|(_, i)| i.behind_subject())
        .filter(|(ti, i)| !uncovered_cutouts(p, *ti, i).is_empty())
        .map(|(_, i)| i.id.as_str())
        .collect()
}

/// Source ranges still needed for `title`, keyed by the clip being cut out.
pub fn uncovered_cutouts<'a>(p: &'a Project, ti: usize, title: &Item) -> Vec<(&'a str, Time, Time)> {
    let order = |index, clip: &Item| layer_order((index, clip), (ti, title));
    let mattes: Vec<_> = visible_items(p).filter(|(index, c)| order(*index, c).is_gt()).collect();
    let mut out = Vec::new();
    for (_, video) in visible_items(p).filter(|(index, c)| order(*index, c).is_lt()) {
        let Content::Video { media, src_in, speed, look, .. } = &video.content else { continue };
        // The authored setting owns this clip's subject mask. It can opt out of automatic cutouts.
        if look.matte.is_some() || look.source_mattes.as_ref().is_some_and(|m| m.subject_occlusion.is_some()) {
            continue;
        }
        let overlap = (video.start.max(title.start), video.end.min(title.end));
        if overlap.0 >= overlap.1 { continue; }
        let span = source_span(*speed, *src_in, video.start, video.end, overlap);
        let source = |at| source_time(*speed, *src_in, video.start, video.end, at);
        let covered: Vec<_> = mattes.iter().filter_map(|(_, matte)| {
            let Content::Video { media: other, src_in: matte_in, speed: matte_speed, look, .. } = &matte.content else { return None };
            if media != other || look.matte.as_ref().is_none_or(|m| m.invert) { return None; }
            if let Some((binding, _)) = matte.bound_matte() {
                return (binding.clip == video.id).then_some((binding.from, binding.to));
            }
            let (start, end) = (overlap.0.max(matte.start), overlap.1.min(matte.end));
            if start >= end { return None; }
            let aligned = |at| {
                let cutout = source_time(*matte_speed, *matte_in, matte.start, matte.end, at);
                cutout.0.abs_diff(source(at).0) <= Time::from_millis(1).0 as u64 / 2
            };
            let same_clock = speed.reverse == matte_speed.reverse && speed.rate == matte_speed.rate && speed.ramp == matte_speed.ramp
                && (speed.ramp.is_none() || video.start == matte.start);
            (same_clock && aligned(start) && aligned(end))
                .then(|| source_span(*speed, *src_in, video.start, video.end, (start, end)))
        }).collect();
        out.extend(subtract_spans(span, &covered).into_iter().map(|(a, b)| (video.id.as_str(), a, b)));
    }
    out
}

fn subtract_spans(span: (Time, Time), holes: &[(Time, Time)]) -> Vec<(Time, Time)> {
    let mut uncovered: Vec<_> = [span].into_iter().filter(|(a, b)| a < b).collect();
    for &(ha, hb) in holes {
        if ha < hb {
            uncovered = uncovered.into_iter().flat_map(|(a, b)| [(a, b.min(ha)), (a.max(hb), b)]).filter(|(a, b)| a < b).collect();
        }
    }
    uncovered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtract_spans_leaves_only_uncovered_parts_in_source_order() {
        let t = |s: i64| Time::from_millis(s * 100);
        assert_eq!(subtract_spans((t(0), t(9)), &[(t(0), t(6))]), [(t(6), t(9))]);
        assert_eq!(subtract_spans((t(0), t(9)), &[(t(4), t(6)), (t(3), t(5))]), [(t(0), t(3)), (t(6), t(9))]);
        assert!(subtract_spans((t(1), t(3)), &[(t(0), t(4))]).is_empty());
        assert_eq!(subtract_spans((t(0), t(3)), &[(t(1), t(1))]), [(t(0), t(3))]);
    }
}

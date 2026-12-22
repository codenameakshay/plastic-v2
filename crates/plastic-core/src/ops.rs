use crate::model::{CaptionStyle, Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind, Word};
use crate::time::Time;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Keep the duration; `to_track` None = same track.
    Move { item: String, start: Time, to_track: Option<String> },
    TrimStart { item: String, start: Time },
    TrimEnd { item: String, end: Time },
    /// Split into [start, at) keeping the id and [at, end) with a new unique id.
    Split { item: String, at: Time },
    Delete { item: String },
    /// Adds `item` to `track`. An empty id gets a fresh one from the item's name.
    Insert { track: String, item: Box<Item> },
    /// Deep-merges `set` into the item's JSON (objects merge, other values replace), e.g.
    /// `{"look": {"opacity": 0.5}}`, `{"text": "Hi", "style": {"color": "#ff0000"}}` or `{"gain": {"volume": 80}}`.
    /// The id and the kind of content cannot change.
    Patch { item: String, set: serde_json::Value },
    /// Adds a track at `index` (0 = top layer; past the end appends).
    AddTrack { id: String, name: String, kind: TrackKind, index: usize },
    /// Apply the complete selection as one transaction. Any failure rolls back every edit.
    Batch { ops: Vec<Op> },
    SetTrack {
        track: String,
        #[serde(default)] name: Option<String>,
        #[serde(default)] visible: Option<bool>,
        #[serde(default)] muted: Option<bool>,
        #[serde(default)] locked: Option<bool>,
        #[serde(default)] solo: Option<bool>,
        #[serde(default)] index: Option<usize>,
    },
    Marker { marker: crate::model::Marker },
    RemoveMarker { id: String },
    RippleDelete { ranges: Vec<(Time, Time)> },
    /// Holds the frame at timeline time `at` for `hold`; the clip keeps its length.
    Freeze { item: String, at: Time, hold: Time },
}

/// Applies `op`. Returns the id of the item the op leaves selected (the moved/trimmed item,
/// the right half of a split, or None after a delete). Errors leave `p` unchanged.
pub fn apply(p: &mut Project, op: &Op) -> Result<Option<String>> {
    let mut next = p.clone();
    let selected = apply_to(&mut next, op)?;
    *p = next;
    Ok(selected)
}

/// (track index, item index) of an item id.
pub fn find(p: &Project, item: &str) -> Option<(usize, usize)> {
    p.tracks.iter().enumerate().find_map(|(ti, t)| t.items.iter().position(|i| i.id == item).map(|ii| (ti, ii)))
}

fn apply_to(p: &mut Project, op: &Op) -> Result<Option<String>> {
    if p.canvas.fps == 0 || crate::time::FLICKS_PER_SEC % i64::from(p.canvas.fps) != 0 {
        bail!("project fps must be nonzero and divide the timebase");
    }
    let target_track = match op {
        Op::Move { item, .. } | Op::TrimStart { item, .. } | Op::TrimEnd { item, .. }
        | Op::Split { item, .. } | Op::Delete { item } | Op::Patch { item, .. } | Op::Freeze { item, .. } => Some(locate(p, item)?.0),
        Op::Insert { track, .. } => Some(track_index(p, track)?),
        _ => None,
    };
    if let Some(ti) = target_track {
        anyhow::ensure!(!p.tracks[ti].locked, "track {} is locked", p.tracks[ti].name);
    }
    // Trim and split do source arithmetic at any playback rate; refuse items whose source end is not representable.
    if let Op::TrimStart { item, .. } | Op::TrimEnd { item, .. } | Op::Split { item, .. } = op
        && let Some((ti, ii)) = find(p, item)
    {
        let it = &p.tracks[ti].items[ii];
        if let Some(s) = src_in(&it.content) {
            let span = offset(&it.content, checked_sub(it.end, it.start, "item duration")?)?;
            checked_add(s, span, "item source end")?;
        }
    }
    let min = Time::of_frame(1, p.canvas.fps);
    match op {
        Op::Move { item, start, to_track } => {
            let (ti, ii) = locate(p, item)?;
            let dest = match to_track {
                None => ti,
                Some(id) => {
                    let tj = track_index(p, id)?;
                    anyhow::ensure!(!p.tracks[tj].locked, "track {id} is locked");
                    if !p.tracks[tj].kind.accepts(&p.tracks[ti].items[ii].content) {
                        bail!("track {id} cannot hold {item}");
                    }
                    tj
                }
            };
            let mut it = p.tracks[ti].items.remove(ii);
            let len = checked_sub(it.end, it.start, "item duration")?;
            it.start = (*start).max(Time::ZERO);
            it.end = checked_add(it.start, len, "moved item end")?;
            p.tracks[dest].items.push(it);
            sort_items(&mut p.tracks[ti].items);
            sort_items(&mut p.tracks[dest].items);
            Ok(Some(item.clone()))
        }
        Op::TrimStart { item, start } => {
            let (ti, ii) = locate(p, item)?;
            let duration = media_duration(p, &p.tracks[ti].items[ii].content);
            let it = &mut p.tracks[ti].items[ii];
            let old = it.start;
            let reverse = playback(&it.content).1;
            let endpoint = source_end(&it.content, checked_sub(it.end, old, "item duration")?)?;
            let source_start = src_in(&it.content);
            let available = match source_start {
                Some(_) if reverse => Some(match duration.zip(endpoint) {
                    Some((d, end)) => checked_sub(d, end, "available source")?,
                    None => Time::ZERO,
                }),
                s => s,
            };
            let lo = match available {
                Some(s) => checked_sub(old, lead_timeline(&it.content, s)?, "earliest trim start")?.max(Time::ZERO),
                None => Time::ZERO,
            };
            let max_start = checked_sub(it.end, min, "minimum item duration")?;
            // An item too short to keep one frame with its source cannot be trimmed: refuse, change nothing.
            if lo > max_start {
                bail!("{item} cannot be trimmed: it would be shorter than one frame");
            }
            let new_start = (*start).max(lo).min(max_start);
            let d = checked_sub(new_start, old, "trim start offset")?;
            let shift = offset(&it.content, d)?;
            if !reverse && let Some(s) = src_in_mut(&mut it.content) {
                *s = checked_add(*s, shift, "trimmed source start")?.min(endpoint.unwrap_or(Time(i64::MAX)));
            }
            if reverse && let Some(end) = endpoint {
                set_source_end(&mut it.content, checked_sub(end, shift, "trimmed source end")?.max(source_start.unwrap_or(Time::ZERO)));
            }
            settle_ramp(&mut it.content, d, checked_sub(it.end, new_start, "trimmed item duration")?);
            it.start = new_start;
            if let Content::Caption { text, words, style } = &mut it.content {
                style.clip_segments(d, it.end - new_start);
                let kept = clip(words, d, it.end - new_start)?;
                *text = caption_text(text, &kept);
                *words = kept;
            }
            sort_items(&mut p.tracks[ti].items);
            Ok(Some(item.clone()))
        }
        Op::TrimEnd { item, end } => {
            let (ti, ii) = locate(p, item)?;
            let it = &p.tracks[ti].items[ii];
            let reverse = playback(&it.content).1;
            let endpoint = source_end(&it.content, checked_sub(it.end, it.start, "item duration")?)?;
            let min_end = checked_add(it.start, min, "minimum item end")?;
            let requested = checked_sub((*end).max(min_end), it.start, "trimmed item duration")?;
            let available = match (src_in(&it.content), media_duration(p, &it.content)) {
                (Some(_), _) if reverse => trail_timeline(&it.content, endpoint.context("reversed clip source end")?, requested)?,
                (Some(s), Some(d)) => trail_timeline(&it.content, checked_sub(d, s, "remaining media duration")?, requested)?,
                _ => None,
            };
            let hi = match available {
                Some(t) => checked_add(it.start, t, "media end on timeline")?,
                None => Time(i64::MAX),
            };
            if min_end > hi {
                bail!("{item} cannot be trimmed: less than one frame of source remains");
            }
            let new_end = (*end).max(min_end).min(hi);
            let len = checked_sub(new_end, it.start, "trimmed item duration")?;
            let it = &mut p.tracks[ti].items[ii];
            let played = offset(&it.content, len)?;
            if reverse && let Some(s) = src_in_mut(&mut it.content) {
                let boundary = checked_sub(endpoint.unwrap(), played, "trimmed source start")?;
                *s = if new_end <= it.end { boundary.max(*s) } else { boundary };
            }
            let forward_end = match src_in(&it.content) {
                Some(s) if !reverse => {
                    let boundary = checked_add(s, played, "trimmed source end")?;
                    Some(if new_end <= it.end { boundary.min(endpoint.unwrap_or(boundary)) } else { boundary })
                }
                _ => None,
            };
            if let Some(end) = if reverse { endpoint } else { forward_end } {
                set_source_end(&mut it.content, end);
            }
            settle_ramp(&mut it.content, Time::ZERO, len);
            it.end = new_end;
            if let Content::Caption { text, words, style } = &mut it.content {
                style.clip_segments(Time::ZERO, len);
                let kept = clip(words, Time::ZERO, len)?;
                *text = caption_text(text, &kept);
                *words = kept;
            }
            sort_items(&mut p.tracks[ti].items);
            Ok(Some(item.clone()))
        }
        Op::Split { item, at } => {
            let (ti, ii) = locate(p, item)?;
            let it = p.tracks[ti].items[ii].clone();
            if *at <= checked_add(it.start, min, "minimum split start")? || *at >= checked_sub(it.end, min, "minimum split end")? {
                bail!("split point for {item} is not strictly inside the item");
            }
            let right_id = {
                let used: HashSet<&str> = crate::matte::reserved_item_ids(p).collect();
                let mut n = 2;
                loop {
                    let candidate = format!("{}~{n}", it.id);
                    if !used.contains(candidate.as_str()) {
                        break candidate;
                    }
                    n += 1;
                }
            };
            let (lc, rc) = split_content(&it.content, checked_sub(*at, it.start, "split offset")?, checked_sub(it.end, *at, "right item duration")?)?;
            let mut left = it.clone();
            left.end = *at;
            left.content = lc;
            let mut right = it;
            right.id = right_id.clone();
            right.start = *at;
            right.content = rc;
            if let Some(g) = gain_mut(&mut left.content) {
                g.fade_out = None;
            }
            if let Some(g) = gain_mut(&mut right.content) {
                g.fade_in = None;
            }
            p.tracks[ti].items[ii] = left;
            p.tracks[ti].items.push(right);
            sort_items(&mut p.tracks[ti].items);
            let fragments = [(item.clone(), vec![right_id.clone()])].into();
            crate::matte::add_fragment_bindings(p, &fragments);
            crate::pin::follow_fragments(p, &fragments);
            Ok(Some(right_id))
        }
        Op::Delete { item } => {
            let (ti, ii) = locate(p, item)?;
            p.tracks[ti].items.remove(ii);
            Ok(None)
        }
        Op::Insert { track, item } => {
            let ti = track_index(p, track)?;
            if !p.tracks[ti].kind.accepts(&item.content) {
                bail!("track {track} cannot hold this item");
            }
            if item.end <= item.start || item.start < Time::ZERO {
                bail!("item needs 0 <= start < end");
            }
            if let Some(m) = item.content.media_sources().find(|m| !p.media.contains_key(*m)) {
                bail!("unknown media {m}");
            }
            let mut it = (**item).clone();
            let base = if it.id.is_empty() { slug(&it.name) } else { it.id.clone() };
            it.id = fresh_id(p, &base);
            let id = it.id.clone();
            p.tracks[ti].items.push(it);
            p.tracks[ti].items.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
            Ok(Some(id))
        }
        Op::Patch { item, set } => {
            let (ti, ii) = locate(p, item)?;
            let old = &p.tracks[ti].items[ii];
            let mut json = serde_json::to_value(old)?;
            // The TSX attribute is `transform={{x,y,scale,rotation}}`; in the model it lives in `look`.
            let mut set = set.clone();
            if json.get("look").is_some()
                && let Some(o) = set.as_object_mut()
                && o.contains_key("transform")
            {
                if o.get("look")
                    .and_then(serde_json::Value::as_object)
                    .and_then(|l| l.get("transform"))
                    .is_some()
                {
                    bail!("patch cannot specify both transform and look.transform");
                }
                if o.get("look").is_none_or(serde_json::Value::is_object)
                    && let Some(t) = o.remove("transform")
                    && let Some(look) = o.entry("look").or_insert_with(|| serde_json::json!({})).as_object_mut()
                {
                    look.insert("transform".into(), t);
                }
            }
            merge(&mut json, &set);
            let new: Item = serde_json::from_value(json).with_context(|| format!("patch does not fit item {item}"))?;
            if new.id != old.id {
                bail!("a patch cannot change an item's id");
            }
            if std::mem::discriminant(&new.content) != std::mem::discriminant(&old.content) {
                bail!("a patch cannot change what kind of item {item} is");
            }
            if new.end <= new.start || new.start < Time::ZERO {
                bail!("patched item {item} needs 0 <= start < end");
            }
            if let Content::LayoutZoom { zoom } = new.content { zoom.validate()?; }
            if let Some(m) = new.content.media_sources().find(|m| !p.media.contains_key(*m)) {
                bail!("unknown media {m}");
            }
            p.tracks[ti].items[ii] = new;
            let problems = p.problems();
            if !problems.is_empty() {
                bail!("patch would make the project invalid:\n{}", problems.join("\n"));
            }
            sort_items(&mut p.tracks[ti].items);
            Ok(Some(item.clone()))
        }
        Op::AddTrack { id, name, kind, index } => {
            if p.tracks.iter().any(|t| &t.id == id) {
                bail!("track {id} already exists");
            }
            let at = (*index).min(p.tracks.len());
            p.tracks.insert(at, Track { unsupported: Default::default(), id: id.clone(), name: name.clone(), kind: *kind, visible: true, muted: false, locked: false, solo: false, items: Vec::new() });
            Ok(None)
        }
        Op::Batch { ops } => {
            let mut selected = None;
            for op in ops { selected = apply_to(p, op)?; }
            Ok(selected)
        }
        Op::SetTrack { track, name, visible, muted, locked, solo, index } => {
            let ti = track_index(p, track)?;
            let t = &mut p.tracks[ti];
            if let Some(name) = name {
                anyhow::ensure!(!name.trim().is_empty(), "track name cannot be empty");
                t.name = name.clone();
            }
            if let Some(v) = visible { t.visible = *v; }
            if let Some(v) = muted { t.muted = *v; }
            if let Some(v) = locked { t.locked = *v; }
            if let Some(v) = solo { t.solo = *v; }
            if let Some(index) = index {
                let t = p.tracks.remove(ti);
                p.tracks.insert((*index).min(p.tracks.len()), t);
            }
            Ok(None)
        }
        Op::Marker { marker } => {
            anyhow::ensure!(!marker.id.is_empty() && marker.at >= Time::ZERO, "marker needs an id and nonnegative time");
            p.markers.retain(|m| m.id != marker.id);
            p.markers.push(marker.clone());
            p.markers.sort_by(|a,b| (a.at, &a.id).cmp(&(b.at, &b.id)));
            Ok(None)
        }
        Op::RemoveMarker { id } => {
            let index = p.markers.iter().position(|m| &m.id == id).context("unknown marker")?;
            p.markers.remove(index);
            Ok(None)
        }
        Op::RippleDelete { ranges } => {
            for &(start, end) in ranges {
                anyhow::ensure!(start >= Time::ZERO && end > start, "ripple range needs 0 <= start < end");
                anyhow::ensure!(!p.tracks.iter().any(|t| t.locked && t.items.iter().any(|i| i.end > start)), "ripple delete would change a locked track");
            }
            crate::edit::ripple_delete(p, ranges);
            Ok(None)
        }
        Op::Freeze { item, at, hold } => {
            let (ti, ii) = locate(p, item)?;
            let it = &mut p.tracks[ti].items[ii];
            let (local, len) = (checked_sub(*at, it.start, "freeze offset")?, checked_sub(it.end, it.start, "item duration")?);
            let (Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. }) = &mut it.content else {
                bail!("{item} has no source clock to freeze");
            };
            let mut frozen = crate::fx::freeze(speed, local, *hold, len)?;
            if speed.reverse {
                // A reversed clip keeps its first frame (the trim end) and drops play next to src_in.
                let end = speed.source_end.unwrap_or(*src_in + speed.source_offset(len));
                frozen.settle(Time::ZERO, len);
                frozen.source_end = Some(end);
                *src_in = end - frozen.source_offset(len);
            } else {
                frozen.settle(*src_in, len);
            }
            *speed = frozen;
            Ok(Some(item.clone()))
        }
    }
}

fn merge(base: &mut serde_json::Value, patch: &serde_json::Value) {
    match (base, patch) {
        (serde_json::Value::Object(b), serde_json::Value::Object(pm)) => {
            for (k, v) in pm {
                match b.get_mut(k) {
                    Some(slot) => merge(slot, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (slot, v) => *slot = v.clone(),
    }
}

fn slug(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "item".into() } else { s }
}

/// `base` if unused, else `base~2`, `base~3`, ...
fn fresh_id(p: &Project, base: &str) -> String {
    let used: HashSet<&str> = crate::matte::reserved_item_ids(p).collect();
    if !used.contains(base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base}~{n}")).find(|c| !used.contains(c.as_str())).unwrap_or_default()
}

/// Adds a media file entry; errors if `id` is taken.
pub fn add_media(p: &mut Project, id: &str, media: Media) -> Result<()> {
    if p.media.contains_key(id) {
        bail!("media {id} already exists");
    }
    p.media.insert(id.to_string(), media);
    Ok(())
}

/// Removes a media entry no item uses.
pub fn remove_media(p: &mut Project, id: &str) -> Result<()> {
    let uses = |i: &&crate::model::Item| {
        i.content.media_sources().any(|source| source == id) || matches!(&i.content, crate::model::Content::Video { look, .. } if look.matte.as_ref().is_some_and(|m| m.media == id))
    };
    if let Some(user) = p.tracks.iter().flat_map(|t| &t.items).find(uses) {
        bail!("media {id} is used by item {}", user.id);
    }
    if let Some((code_id, _)) = p.media.iter().find(|(_, media)| {
        matches!(&media.kind, MediaKind::Code { assets, .. } if assets.values().any(|asset| asset.media() == id))
    }) {
        bail!("media {id} is used by code media {code_id}");
    }
    p.media.remove(id).with_context(|| format!("unknown media {id}"))?;
    Ok(())
}

/// Points a media entry at a new file (same kind of media). Prepared mattes cut from the
/// old file no longer match, so they are dropped and the next render prepares fresh ones,
/// as transcript words of a relinked file are.
pub fn relink_media(p: &mut Project, id: &str, path: std::path::PathBuf) -> Result<()> {
    let media = p.media.get_mut(id).with_context(|| format!("unknown media {id}"))?;
    if media.path == path {
        return Ok(());
    }
    media.path = path;
    for track in &mut p.tracks {
        track.items.retain(|i| !(i.bound_matte().is_some() && matches!(&i.content, Content::Video { media, .. } if media == id)));
    }
    Ok(())
}

fn checked_add(a: Time, b: Time, label: &str) -> Result<Time> {
    a.0.checked_add(b.0).map(Time).ok_or_else(|| anyhow!("{label} overflows time range"))
}

fn checked_sub(a: Time, b: Time, label: &str) -> Result<Time> {
    a.0.checked_sub(b.0).map(Time).ok_or_else(|| anyhow!("{label} overflows time range"))
}

fn locate(p: &Project, item: &str) -> Result<(usize, usize)> {
    find(p, item).ok_or_else(|| anyhow!("no item {item}"))
}

fn track_index(p: &Project, id: &str) -> Result<usize> {
    p.tracks.iter().position(|t| t.id == id).ok_or_else(|| anyhow!("no track {id}"))
}

fn sort_items(items: &mut [Item]) {
    items.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
}

fn src_in(c: &Content) -> Option<Time> {
    match c {
        Content::Video { src_in, .. } | Content::Code { src_in, .. } | Content::Audio { src_in, .. } => Some(*src_in),
        _ => None,
    }
}

fn src_in_mut(c: &mut Content) -> Option<&mut Time> {
    match c {
        Content::Video { src_in, .. } | Content::Code { src_in, .. } | Content::Audio { src_in, .. } => Some(src_in),
        _ => None,
    }
}

fn playback(c: &Content) -> (f64, bool) {
    match c {
        Content::Video { speed, .. } | Content::Audio { speed, .. } => {
            let rate = if speed.rate.is_finite() && speed.rate > 0.0 { f64::from(speed.rate) } else { 1.0 };
            (rate, speed.reverse)
        }
        _ => (1.0, false),
    }
}

/// Source time the item plays in its first `local` of timeline (negative before its start).
fn offset(c: &Content, local: Time) -> Result<Time> {
    match c {
        Content::Video { speed, .. } | Content::Audio { speed, .. } => checked_flicks(speed.offset_flicks(local).round()),
        _ => Ok(local),
    }
}

/// Timeline span that `source` lasts at `rate`. Rounded down: rounding up would use source that is not there.
fn available_timeline(source: Time, rate: f64) -> Result<Time> {
    checked_flicks((source.0 as f64 / rate).floor())
}

/// Timeline span a start extension can take from `source`: it plays at the rate before the first key.
fn lead_timeline(c: &Content, source: Time) -> Result<Time> {
    match c {
        Content::Video { speed, .. } | Content::Audio { speed, .. } if speed.lead_rate() <= 0.0 => Ok(Time(i64::MAX)),
        Content::Video { speed, .. } | Content::Audio { speed, .. } => available_timeline(source, speed.lead_rate()),
        _ => Ok(source),
    }
}

/// Latest usable local time, including any hold once the source limit is reached.
fn trail_timeline(c: &Content, source: Time, requested: Time) -> Result<Option<Time>> {
    match c {
        Content::Video { speed, .. } | Content::Audio { speed, .. } if speed.ramp.is_some() => {
            if speed.offset_flicks(requested).round() <= source.0 as f64 {
                return Ok(None);
            }
            let (mut lo, mut hi) = (0, requested.0);
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if speed.offset_flicks(Time(mid)).round() <= source.0 as f64 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            Ok(Some(Time(lo)))
        }
        _ => available_timeline(source, playback(c).0).map(Some),
    }
}

/// Cuts a ramp and volume keys to the local window `[from, from + len)` and restores the ramp's mean rate and source end.
fn settle_ramp(c: &mut Content, from: Time, len: Time) {
    if let Content::Video { audio: Some(gain), .. } | Content::Audio { gain, .. } = c {
        *gain = gain.window(from, len);
    }
    if let Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. } = c
        && speed.ramp.is_some()
    {
        *speed = speed.window(from, len);
        speed.settle(*src_in, len);
    }
}

fn checked_flicks(flicks: f64) -> Result<Time> {
    if !flicks.is_finite() || flicks < i64::MIN as f64 || flicks >= -(i64::MIN as f64) {
        bail!("scaled time overflows time range");
    }
    Ok(Time(flicks as i64))
}

fn source_end(c: &Content, duration: Time) -> Result<Option<Time>> {
    match c {
        Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. } => Ok(Some(match speed.source_end {
            Some(end) => end,
            None => checked_add(*src_in, offset(c, duration)?, "item source end")?,
        })),
        _ => Ok(None),
    }
}

fn set_source_end(c: &mut Content, end: Time) {
    match c {
        Content::Video { speed, .. } | Content::Audio { speed, .. } => speed.source_end = Some(end),
        _ => {}
    }
}

fn gain_mut(c: &mut Content) -> Option<&mut Gain> {
    match c {
        Content::Video { audio, .. } => audio.as_mut(),
        Content::Audio { gain, .. } => Some(gain),
        _ => None,
    }
}

fn media_duration(p: &Project, c: &Content) -> Option<Time> {
    match &p.media.get(c.media()?)?.kind {
        MediaKind::Video { duration, .. } | MediaKind::Audio { duration } => Some(*duration),
        _ => None,
    }
}

/// Words shifted left by `shift`, dropped when they end at or before 0 or start at or after `len`, clamped into `[0, len]`.
fn clip(words: &[Word], shift: Time, len: Time) -> Result<Vec<Word>> {
    words.iter().try_fold(Vec::new(), |mut kept, w| {
        let (s, e) = (checked_sub(w.start, shift, "caption word start")?, checked_sub(w.end, shift, "caption word end")?);
        if e > Time::ZERO && s < len {
            kept.push(Word {
                text: w.text.clone(),
                start: s.max(Time::ZERO).min(len),
                end: e.max(Time::ZERO).min(len),
            });
        }
        Ok(kept)
    })
}

/// Rebuilt from the words when any remain; otherwise the original text is kept.
fn caption_text(old: &str, words: &[Word]) -> String {
    if words.is_empty() {
        old.to_string()
    } else {
        words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

fn split_content(c: &Content, cut: Time, right_len: Time) -> Result<(Content, Content)> {
    if let Content::Caption { text, style, words } = c {
        let (lw, rw): (Vec<Word>, Vec<Word>) = words.iter().cloned().partition(|w| w.start < cut);
        let (lw, rw) = (clip(&lw, Time::ZERO, cut)?, clip(&rw, cut, right_len)?);
        let mut left_style = style.clone();
        let mut right_style = style.clone();
        left_style.clip_segments(Time::ZERO, cut);
        right_style.clip_segments(cut, right_len);
        return Ok((caption_content(text, &left_style, lw), caption_content(text, &right_style, rw)));
    }
    let reverse = playback(c).1;
    let mut left = c.clone();
    let mut right = c.clone();
    if let Some(end) = source_end(c, checked_add(cut, right_len, "item duration")?)? {
        let start = src_in(c).unwrap();
        let offset = offset(c, cut)?;
        let boundary = (if reverse { checked_sub(end, offset, "split source boundary")? } else { checked_add(start, offset, "split source boundary")? })
            .clamp(start.min(end), start.max(end));
        if reverse {
            *src_in_mut(&mut left).unwrap() = boundary;
            set_source_end(&mut left, end);
            set_source_end(&mut right, boundary);
        } else {
            *src_in_mut(&mut right).unwrap() = boundary;
            set_source_end(&mut left, boundary);
            set_source_end(&mut right, end);
        }
    } else if let Some(s) = src_in_mut(&mut right) {
        *s = checked_add(*s, cut, "split source start")?;
    }
    settle_ramp(&mut left, Time::ZERO, cut);
    settle_ramp(&mut right, cut, right_len);
    crate::motion::window(&mut left, Time::ZERO, cut, true, false);
    crate::motion::window(&mut right, cut, right_len, false, true);
    Ok((left, right))
}

fn caption_content(text: &str, style: &CaptionStyle, words: Vec<Word>) -> Content {
    Content::Caption { text: caption_text(text, &words), style: style.clone(), words }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Canvas, CaptionPosition, Look, Media, Track, TrackKind};
    use std::collections::BTreeMap;

    fn ms(m: i64) -> Time {
        Time::from_millis(m)
    }

    #[test]
    fn track_metadata_reorders_and_locked_edits_are_atomic() {
        let mut p = project();
        apply(&mut p,&serde_json::from_value(serde_json::json!({"op":"set_track","track":"tv","locked":true,"solo":true,"name":"Camera","index":1})).unwrap()).unwrap();
        assert_eq!((p.tracks[1].id.as_str(),p.tracks[1].name.as_str(),p.tracks[1].solo),("tv","Camera",true));
        let before=p.clone();
        for op in [Op::Delete {item:"v".into()},Op::Move {item:"v".into(),start:ms(100),to_track:None},Op::Patch {item:"v".into(),set:serde_json::json!({"name":"bad"})},Op::Split {item:"v".into(),at:ms(1000)},Op::RippleDelete {ranges:vec![(ms(0),ms(1000))]}] {assert!(apply(&mut p,&op).is_err());assert_eq!(p,before);}
        let batch=Op::Batch {ops:vec![Op::Delete {item:"a".into()},Op::Delete {item:"v".into()}]};
        assert!(apply(&mut p,&batch).is_err());assert_eq!(p,before);
        apply(&mut p,&serde_json::from_value(serde_json::json!({"op":"set_track","track":"tv","locked":false})).unwrap()).unwrap();
        apply(&mut p,&batch).unwrap();
        assert!(find(&p,"a").is_none()&&find(&p,"v").is_none());
    }

    #[test]
    fn marker_add_update_remove_validates_without_partial_edits() {
        let mut p=project();
        let marker=crate::model::Marker {id:"m".into(),at:ms(2000),name:"Beat".into()};
        apply(&mut p,&Op::Marker {marker:marker.clone()}).unwrap();
        apply(&mut p,&Op::Marker {marker:crate::model::Marker {at:ms(3000),..marker}}).unwrap();
        assert_eq!(p.markers.len(),1);assert_eq!(p.markers[0].at,ms(3000));
        let before=p.clone();
        assert!(apply(&mut p,&Op::Marker {marker:crate::model::Marker {id:"bad".into(),at:ms(-1),name:"bad".into()}}).is_err());assert_eq!(p,before);
        apply(&mut p,&Op::RemoveMarker {id:"m".into()}).unwrap();assert!(p.markers.is_empty());
    }

    fn word(text: &str, start: i64, end: i64) -> Word {
        Word { text: text.into(), start: ms(start), end: ms(end) }
    }

    fn item(id: &str, start: i64, end: i64, content: Content) -> Item {
        Item { id: id.into(), name: id.into(), start: ms(start), end: ms(end), content, unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }
    }

    fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
        Track { unsupported: Default::default(), id: id.into(), name: id.into(), kind, visible: true, muted: false, locked: false, solo: false, items }
    }

    fn project() -> Project {
        let mut media = BTreeMap::new();
        media.insert("m".into(), Media {
            name: "cam.mov".into(),
            path: "/abs/cam.mov".into(),
            kind: MediaKind::Video { width: 1920, height: 1080, duration: ms(200_000), has_audio: true },
        });
        media.insert("music".into(), Media {
            name: "music.wav".into(),
            path: "/abs/music.wav".into(),
            kind: MediaKind::Audio { duration: ms(200_000) },
        });
        let style = CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Bottom), transform: None, opacity: 1.0, segments: vec![], highlight: "#FFFFFF".into(), overrides: Default::default() };
        Project {
            id: "p".into(),
            name: "P".into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 60, sample_rate: 48_000 },
            media,
            tracks: vec![
                track("tv", TrackKind::Video, vec![item("v", 0, 10_000, Content::Video {
                    audio_source: None,
                    media: "m".into(),
                    src_in: ms(100_000),
                    audio: None,
                    look: Look::default(), speed: Default::default(), })]),
                track("V2", TrackKind::Video, vec![]),
                track("ta", TrackKind::Audio, vec![item("a", 0, 10_000, Content::Audio {
                    media: "music".into(),
                    src_in: ms(0),
                    gain: Gain::UNITY, speed: Default::default(), })]),
                track("tc", TrackKind::Caption, vec![item("c", 2_000, 4_000, Content::Caption {
                    text: "one two three".into(),
                    style,
                    words: vec![word("one", 0, 500), word("two", 600, 1_000), word("three", 1_500, 2_000)],
                })]),
            ],
            provenance: None,
            markers: vec![],
        }
    }

    fn ramped() -> Project {
        let mut p = project();
        let Content::Video { src_in, speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        let key = |t: i64, value: f32| crate::model::Keyframe { time: ms(t), value, ease: None };
        speed.ramp = Some(crate::fx::Keys::new(&[key(0, 1.0), key(4_000, 0.5), key(10_000, 1.5)]).unwrap());
        speed.settle(*src_in, ms(10_000));
        p
    }

    fn clock(p: &Project, id: &str, t: i64) -> Time {
        let it = &p.tracks[0].items[find(p, id).unwrap().1];
        let Content::Video { src_in, speed, .. } = &it.content else { panic!() };
        crate::motion::source_time(*speed, *src_in, it.start, it.end, ms(t))
    }

    #[test]
    fn ramp_split_and_trims_keep_the_source_clock() {
        let whole = ramped();
        let Content::Video { speed, .. } = &whole.tracks[0].items[0].content else { panic!() };
        assert_eq!((speed.rate, speed.source_end), (0.9, Some(ms(109_000))));

        let mut split = whole.clone();
        apply(&mut split, &Op::Split { item: "v".into(), at: ms(2_000) }).unwrap();
        let [left, right] = &split.tracks[0].items[..] else { panic!() };
        let (Content::Video { speed: l, .. }, Content::Video { src_in: right_in, speed: r, .. }) = (&left.content, &right.content) else { panic!() };
        assert_eq!((l.source_end, *right_in, r.source_end), (Some(ms(101_750)), ms(101_750), Some(ms(109_000))));
        assert_eq!(r.ramp.unwrap().as_slice()[0].value, 0.75);
        for t in [500, 1_900, 2_000, 5_000, 9_500] {
            let piece = if t < 2_000 { "v" } else { "v~2" };
            assert_eq!(clock(&split, piece, t), clock(&whole, "v", t), "{t}");
        }

        let mut trimmed = whole.clone();
        apply(&mut trimmed, &Op::TrimEnd { item: "v".into(), end: ms(7_000) }).unwrap();
        let Content::Video { speed, .. } = &trimmed.tracks[0].items[0].content else { panic!() };
        assert_eq!((speed.source_end, speed.ramp.unwrap().as_slice().len()), (Some(ms(105_250)), 3));
        apply(&mut trimmed, &Op::TrimStart { item: "v".into(), start: ms(2_000) }).unwrap();
        let Content::Video { src_in, speed, .. } = &trimmed.tracks[0].items[0].content else { panic!() };
        assert_eq!((*src_in, speed.source_end), (ms(101_750), Some(ms(105_250))));
        assert_eq!(clock(&trimmed, "v", 5_000), clock(&whole, "v", 5_000));
    }

    #[test]
    fn review_trim_can_keep_part_of_a_freeze_at_end_of_media() {
        let mut p = project();
        let Content::Video { src_in, speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        let end = ms(110_000);
        let MediaKind::Video { duration, .. } = &mut p.media.get_mut("m").unwrap().kind else { panic!() };
        *duration = end;
        let key = |t, value| crate::model::Keyframe { time: ms(t), value, ease: None };
        speed.ramp = Some(crate::fx::Keys::new(&[key(0, 2.0), key(5_000, 2.0), key(5_000, 0.0)]).unwrap());
        speed.settle(*src_in, ms(10_000));
        apply(&mut p, &Op::TrimEnd { item: "v".into(), end: ms(8_000) }).unwrap();
        assert_eq!(p.tracks[0].items[0].end, ms(8_000));
        assert_eq!(clock(&p, "v", 7_000), end);
    }

    #[test]
    fn freeze_holds_the_frame_and_keeps_the_clip_length() {
        let mut p = project();
        apply(&mut p, &Op::Freeze { item: "v".into(), at: ms(3_000), hold: ms(1_000) }).unwrap();
        for t in [3_000, 3_500, 4_000] {
            assert_eq!(clock(&p, "v", t), ms(103_000), "{t}");
        }
        assert_eq!(clock(&p, "v", 5_000), ms(104_000));
        assert_eq!((p.tracks[0].items[0].end, clock(&p, "v", 10_000)), (ms(10_000), ms(109_000)));
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        assert!(apply(&mut p, &Op::Freeze { item: "c".into(), at: ms(3_000), hold: ms(100) }).is_err());

        let mut reversed = project();
        let Content::Video { speed, .. } = &mut reversed.tracks[0].items[0].content else { panic!() };
        speed.reverse = true;
        apply(&mut reversed, &Op::Freeze { item: "v".into(), at: ms(3_000), hold: ms(1_000) }).unwrap();
        for (t, source) in [(0, 110_000), (3_000, 107_000), (3_500, 107_000), (4_000, 107_000), (5_000, 106_000)] {
            // Reversed playback reads 1 µs (706 flicks) before the source time.
            assert_eq!(clock(&reversed, "v", t), ms(source) - Time(706), "{t}");
        }
        let Content::Video { src_in, speed, .. } = &reversed.tracks[0].items[0].content else { panic!() };
        assert_eq!((*src_in, speed.source_end), (ms(101_000), Some(ms(110_000))));
    }

    #[test]
    fn unrepresentable_scaled_source_span_is_refused_without_changes() {
        for op in [
            Op::TrimStart { item: "v".into(), start: ms(1000) },
            Op::TrimEnd { item: "v".into(), end: ms(9000) },
            Op::Split { item: "v".into(), at: ms(4000) },
        ] {
            let mut p = project();
            let Content::Video { src_in, speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
            *src_in = Time::ZERO;
            speed.rate = f32::MAX;
            let before = p.clone();
            assert!(apply(&mut p, &op).is_err(), "{op:?}");
            assert_eq!(p, before);
        }
    }

    #[test]
    fn patch_rejects_invalid_project_without_changes() {
        for set in [
            serde_json::json!({"media": "music"}),
            serde_json::json!({"src_in": -1}),
            serde_json::json!({"look": {"matte": {"media": "missing", "first": 0}}}),
            serde_json::json!({"look": {"matte": {"media": "music", "first": 0}}}),
        ] {
            let mut p = project();
            let before = p.clone();
            assert!(apply(&mut p, &Op::Patch { item: "v".into(), set: set.clone() }).is_err(), "accepted invalid patch {set}");
            assert_eq!(p, before);
        }
    }

    #[test]
    fn patch_rejects_source_times_that_overflow_the_frame_plan() {
        let mut p = project();
        p.tracks[3].visible = false;
        let before = p.clone();
        let result = apply(&mut p, &Op::Patch { item: "v".into(), set: serde_json::json!({"src_in": i64::MAX}) });
        if result.is_ok() {
            crate::plan::plan_at(&p, ms(1_000));
        }
        assert!(result.is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn trim_start_does_not_round_source_handle_past_zero() {
        let mut p = project();
        p.tracks[0].items[0].start = ms(1_000);
        let Content::Video { src_in, speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        *src_in = Time(1);
        speed.rate = 2.0;
        apply(&mut p, &Op::TrimStart { item: "v".into(), start: Time::ZERO }).unwrap();
        let Content::Video { src_in, .. } = &p.tracks[0].items[0].content else { panic!() };
        assert_eq!(*src_in, Time(1));
        assert_eq!(p.tracks[0].items[0].start, ms(1_000));
        assert!(p.problems().is_empty(), "{:?}", p.problems());
    }

    #[test]
    fn reverse_trim_end_does_not_round_past_source_zero() {
        let mut p = project();
        let Content::Video { src_in, speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        *src_in = Time::ZERO;
        *speed = crate::model::Speed { rate: 2.0, reverse: true, source_end: Some(Time::of_frame(2, 60) + Time(1)), ..Default::default() };
        apply(&mut p, &Op::TrimEnd { item: "v".into(), end: ms(20_000) }).unwrap();
        let Content::Video { src_in, .. } = &p.tracks[0].items[0].content else { panic!() };
        assert_eq!(*src_in, Time(1));
        assert_eq!(p.tracks[0].items[0].end, Time::of_frame(1, 60));
        assert!(p.problems().is_empty(), "{:?}", p.problems());
    }

    #[test]
    fn overflowing_move_errors_without_changing_project() {
        let mut p = project();
        let before = p.clone();
        let result = apply(&mut p, &Op::Move { item: "v".into(), start: Time(i64::MAX), to_track: None });
        assert!(result.is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn overflowing_split_source_time_errors_without_changing_project() {
        let mut p = project();
        if let Content::Video { src_in, .. } = &mut p.tracks[0].items[0].content {
            *src_in = Time(i64::MAX - 1);
        }
        let before = p.clone();
        let result = apply(&mut p, &Op::Split { item: "v".into(), at: ms(4000) });
        assert!(result.is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn invalid_fps_errors_without_changing_project() {
        let mut p = project();
        p.canvas.fps = 0;
        let before = p.clone();
        let result = apply(&mut p, &Op::Delete { item: "v".into() });
        assert!(result.is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn overflowing_trim_source_time_errors_without_changing_project() {
        let mut p = project();
        if let Content::Video { src_in, .. } = &mut p.tracks[0].items[0].content {
            *src_in = Time(i64::MAX);
        }
        let before = p.clone();
        let result = apply(&mut p, &Op::TrimStart { item: "v".into(), start: ms(1000) });
        assert!(result.is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn overflowing_caption_word_trim_errors_without_changing_project() {
        let mut p = project();
        let caption_track = p.tracks.len() - 1;
        p.tracks[caption_track].items.push(item("caption", 1000, 5000, Content::Caption {
            text: "word".into(),
            style: CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Bottom), transform: None, opacity: 1.0, segments: Vec::new(), highlight: "#FFFFFF".into(), overrides: Default::default() },
            words: vec![Word { text: "word".into(), start: Time(i64::MAX), end: Time(i64::MAX) }],
        }));
        let before = p.clone();
        let result = apply(&mut p, &Op::TrimStart { item: "caption".into(), start: Time::ZERO });
        assert!(result.is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn overflowing_trim_media_end_errors_without_changing_project() {
        let mut p = project();
        if let Content::Video { src_in, .. } = &mut p.tracks[0].items[0].content {
            *src_in = Time::ZERO;
        }
        p.tracks[0].items[0].start = ms(1000);
        p.tracks[0].items[0].end = ms(2000);
        if let MediaKind::Video { duration, .. } = &mut p.media.get_mut("m").unwrap().kind {
            *duration = Time(i64::MAX);
        }
        let before = p.clone();
        let result = apply(&mut p, &Op::TrimEnd { item: "v".into(), end: ms(1000) });
        assert!(result.is_err());
        assert_eq!(p, before);
    }

    fn spans(items: &[Item]) -> Vec<(&str, Time, Time)> {
        items.iter().map(|i| (i.id.as_str(), i.start, i.end)).collect()
    }

    #[test]
    fn trims_scale_source_offsets_and_bounds_by_playback_rate() {
        for id in ["v", "a"] {
            let mut p = project();
            let (ti, ii) = find(&p, id).unwrap();
            let it = &mut p.tracks[ti].items[ii];
            it.start = ms(5_000);
            it.end = ms(15_000);
            match &mut it.content {
                Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. } => {
                    *src_in = ms(2_000);
                    speed.rate = 2.0;
                }
                _ => unreachable!(),
            }
            apply(&mut p, &Op::TrimStart { item: id.into(), start: ms(0) }).unwrap();
            let it = &p.tracks[ti].items[0];
            assert_eq!((it.start, src_in(&it.content)), (ms(4_000), Some(ms(0))));
            apply(&mut p, &Op::TrimStart { item: id.into(), start: ms(6_000) }).unwrap();
            assert_eq!(src_in(&p.tracks[ti].items[0].content), Some(ms(4_000)));
            apply(&mut p, &Op::TrimEnd { item: id.into(), end: ms(200_000) }).unwrap();
            assert_eq!(p.tracks[ti].items[0].end, ms(104_000));
        }
    }

    #[test]
    fn split_scaled_media_keeps_source_continuity_and_allows_new_rate() {
        for id in ["v", "a"] {
            let mut p = project();
            let (ti, ii) = find(&p, id).unwrap();
            match &mut p.tracks[ti].items[ii].content {
                Content::Video { speed, .. } | Content::Audio { speed, .. } => speed.rate = 2.0,
                _ => unreachable!(),
            }
            apply(&mut p, &Op::Split { item: id.into(), at: ms(4_000) }).unwrap();
            let base = if id == "v" { 100_000 } else { 0 };
            assert_eq!(src_in(&p.tracks[ti].items[1].content), Some(ms(base + 8_000)));
            match &mut p.tracks[ti].items[1].content {
                Content::Video { speed, .. } | Content::Audio { speed, .. } => speed.rate = 0.5,
                _ => unreachable!(),
            }
            if id == "v" {
                let layers = crate::plan::plan_at(&p, ms(5_000));
                assert_eq!(layers[0].source, crate::plan::Source::Video { media: "m", at: ms(108_500) });
            } else {
                let segments = crate::plan::audio_segments(&p);
                assert_eq!((segments[1].src_start, segments[1].rate), (384_000, 0.5));
            }
        }
    }

    #[test]
    fn reverse_trim_and_split_preserve_the_played_source_window() {
        let mut p = project();
        p.tracks[3].visible = false;
        let Content::Video { speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        *speed = crate::model::Speed { rate: 2.0, reverse: true, source_end: None, ..Default::default() };
        apply(&mut p, &Op::TrimStart { item: "v".into(), start: ms(2_000) }).unwrap();
        assert_eq!(src_in(&p.tracks[0].items[0].content), Some(ms(100_000)));
        apply(&mut p, &Op::TrimEnd { item: "v".into(), end: ms(8_000) }).unwrap();
        assert_eq!(src_in(&p.tracks[0].items[0].content), Some(ms(104_000)));
        apply(&mut p, &Op::Split { item: "v".into(), at: ms(4_000) }).unwrap();
        assert_eq!(src_in(&p.tracks[0].items[0].content), Some(ms(112_000)));
        assert_eq!(src_in(&p.tracks[0].items[1].content), Some(ms(104_000)));
        let source = |at| crate::plan::plan_at(&p, ms(at))[0].source.clone();
        assert_eq!(source(3_000), crate::plan::Source::Video { media: "m", at: ms(114_000) - Time(706) });
        assert_eq!(source(5_000), crate::plan::Source::Video { media: "m", at: ms(110_000) - Time(706) });
    }

    #[test]
    fn explicit_reverse_endpoint_survives_trim_split_and_rate_change() {
        let mut p = project();
        p.tracks[3].visible = false;
        let Content::Video { speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        *speed = crate::model::Speed { rate: 2.0, reverse: true, source_end: Some(ms(120_000)), ..Default::default() };
        apply(&mut p, &Op::TrimStart { item: "v".into(), start: ms(2_000) }).unwrap();
        let Content::Video { speed, .. } = &p.tracks[0].items[0].content else { panic!() };
        assert_eq!(speed.source_end, Some(ms(116_000)));
        apply(&mut p, &Op::TrimEnd { item: "v".into(), end: ms(8_000) }).unwrap();
        apply(&mut p, &Op::Split { item: "v".into(), at: ms(4_000) }).unwrap();
        let Content::Video { speed, .. } = &mut p.tracks[0].items[1].content else { panic!() };
        assert_eq!(speed.source_end, Some(ms(112_000)));
        speed.rate = 0.5;
        assert_eq!(crate::plan::plan_at(&p, ms(5_000))[0].source, crate::plan::Source::Video { media: "m", at: ms(111_500) - Time(706) });
    }

    #[test]
    fn edits_preserve_freezes_at_stored_source_endpoints() {
        for reverse in [false, true] {
            for op in [Op::Split { item: "v".into(), at: ms(6_000) }, Op::TrimStart { item: "v".into(), start: ms(6_000) }, Op::TrimEnd { item: "v".into(), end: ms(8_000) }] {
                let mut p = project();
                p.tracks[3].visible = false;
                let Content::Video { speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
                *speed = crate::model::Speed { rate: 1.0, reverse, source_end: Some(ms(104_000)), ..Default::default() };
                apply(&mut p, &op).unwrap();
                assert_eq!(crate::plan::plan_at(&p, ms(7_000))[0].source, crate::plan::Source::Video { media: "m", at: ms(if reverse { 100_000 } else { 104_000 }) }, "{op:?} reverse={reverse}");
            }
        }
    }

    #[test]
    fn caption_segment_metadata_follows_trim_and_split() {
        for op in [Op::TrimStart { item:"c".into(), start:ms(3_000) }, Op::Split { item:"c".into(), at:ms(3_000) }] {
            let mut p = project();
            let Content::Caption { style, .. } = &mut p.tracks[3].items[0].content else { panic!() };
            style.segments = vec![
                crate::model::CaptionSegment { text:"First".into(), start:ms(0), end:ms(800), words:vec![word("First",0,500)] },
                crate::model::CaptionSegment { text:"Second".into(), start:ms(1200), end:ms(2000), words:vec![word("Second",1200,1800)] },
            ];
            let selected = apply(&mut p, &op).unwrap().unwrap();
            let (ti, ii) = find(&p, &selected).unwrap();
            let Content::Caption { style, .. } = &p.tracks[ti].items[ii].content else { panic!() };
            assert_eq!(style.segments, vec![crate::model::CaptionSegment { text:"Second".into(), start:ms(200), end:ms(1000), words:vec![word("Second",200,800)] }]);
        }
    }

    #[test]
    fn move_keeps_duration_and_clamps() {
        let mut p = project();
        apply(&mut p, &Op::Move { item: "v".into(), start: ms(-5_000), to_track: None }).unwrap();
        assert_eq!(spans(&p.tracks[0].items), vec![("v", ms(0), ms(10_000))]);
        apply(&mut p, &Op::Move { item: "v".into(), start: ms(3_000), to_track: None }).unwrap();
        assert_eq!(spans(&p.tracks[0].items), vec![("v", ms(3_000), ms(13_000))]);
    }

    #[test]
    fn move_to_other_track() {
        let mut p = project();
        apply(&mut p, &Op::Move { item: "v".into(), start: ms(1_000), to_track: Some("V2".into()) }).unwrap();
        assert!(p.tracks[0].items.is_empty());
        assert_eq!(spans(&p.tracks[1].items), vec![("v", ms(1_000), ms(11_000))]);

        let before = p.clone();
        let err = apply(&mut p, &Op::Move { item: "v".into(), start: ms(0), to_track: Some("ta".into()) });
        assert!(err.is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn trim_start_moves_source_in() {
        let mut p = project();
        apply(&mut p, &Op::TrimStart { item: "v".into(), start: ms(2_000) }).unwrap();
        let v = &p.tracks[0].items[0];
        assert_eq!((v.start, v.end), (ms(2_000), ms(10_000)));
        match &v.content {
            Content::Video { src_in, .. } => assert_eq!(*src_in, ms(102_000)),
            other => panic!("expected video, got {other:?}"),
        }

        let mut p = project();
        apply(&mut p, &Op::TrimStart { item: "v".into(), start: ms(-50_000) }).unwrap();
        let v = &p.tracks[0].items[0];
        assert_eq!(v.start, ms(0));
        match &v.content {
            Content::Video { src_in, .. } => assert_eq!(*src_in, ms(100_000)),
            other => panic!("expected video, got {other:?}"),
        }
    }

    #[test]
    fn trim_end_clamps_to_media() {
        let mut p = project();
        apply(&mut p, &Op::TrimEnd { item: "v".into(), end: ms(500_000) }).unwrap();
        assert_eq!(p.tracks[0].items[0].end, ms(100_000));
    }

    #[test]
    fn trim_caption_words() {
        let mut p = project();
        apply(&mut p, &Op::TrimStart { item: "c".into(), start: ms(2_600) }).unwrap();
        let c = &p.tracks[3].items[0];
        assert_eq!(c.start, ms(2_600));
        match &c.content {
            Content::Caption { text, words, .. } => {
                assert_eq!(text, "two three");
                assert_eq!(words, &vec![word("two", 0, 400), word("three", 900, 1_400)]);
            }
            other => panic!("expected caption, got {other:?}"),
        }
    }

    #[test]
    fn split_continues_picture_motion_and_leaves_entrances_and_exits_at_the_ends() {
        let mut p = project();
        let i = p.tracks.iter().position(|t| t.id == "tv").unwrap();
        let transition = Some(crate::model::Transition { preset: "fade".into(), duration: None, direction: None, easing: None });
        let Content::Video { look, .. } = &mut p.tracks[i].items[0].content else { unreachable!() };
        look.keyframes = vec![crate::model::KeyframeTrack { property: crate::model::KeyProp::X, ease_in_out: true, repeat: None,
            keyframes: vec![crate::model::Keyframe { time: ms(0), value: -100.0, ease: None }, crate::model::Keyframe { time: ms(4000), value: 100.0, ease: None }] }];
        (look.transition_in, look.transition_out) = (transition.clone(), transition);
        let item = p.tracks[i].items[0].clone();
        let whole = |t: Time| match &item.content { Content::Video { look, .. } => crate::motion::animate(look, t).x, _ => unreachable!() };
        let mut ripple = p.clone();
        apply(&mut p, &Op::Split { item: "v".into(), at: item.start + ms(1500) }).unwrap();
        apply(&mut ripple, &Op::RippleDelete { ranges: vec![(item.start + ms(1000), item.start + ms(1500))] }).unwrap();
        for (project, left_len) in [(&p, 1500), (&ripple, 1000)] {
            let looks: Vec<_> = project.tracks[i].items.iter().take(2).map(|item| match &item.content { Content::Video { look, .. } => look, _ => unreachable!() }).collect();
            assert!((crate::motion::animate(looks[0], ms(left_len - 100)).x - whole(ms(left_len - 100))).abs() < 0.01);
            for t in [0, 300] {
                assert!((crate::motion::animate(looks[1], ms(t)).x - whole(ms(1500 + t))).abs() < 0.01, "{t}");
            }
            assert!(looks[0].transition_in.is_some() && looks[0].transition_out.is_none());
            assert!(looks[1].transition_in.is_none() && looks[1].transition_out.is_some());
        }
    }

    #[test]
    fn split_cuts_volume_keys_so_both_halves_play_the_same_levels() {
        let mut p = project();
        let key = |t, value| crate::model::Keyframe { time: ms(t), value, ease: None };
        let Content::Video { audio, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        let mut gain = Gain::UNITY;
        gain.fx.volume_keyframes = Some(crate::fx::Keys::new(&[key(0, 100.0), key(8_000, 20.0)]).unwrap());
        *audio = Some(gain);
        apply(&mut p, &Op::Split { item: "v".into(), at: ms(4_000) }).unwrap();
        let keys = |i: usize| match &p.tracks[0].items[i].content {
            Content::Video { audio: Some(g), .. } => g.fx.volume_keyframes.unwrap().as_slice().to_vec(),
            other => panic!("expected video with audio, got {other:?}"),
        };
        assert_eq!(keys(0), vec![key(0, 100.0), key(4_000, 60.0)]);
        assert_eq!(keys(1), vec![key(0, 60.0), key(4_000, 20.0)]);
    }

    #[test]
    fn split_video_and_caption() {
        let mut p = project();
        assert_eq!(apply(&mut p, &Op::Split { item: "v".into(), at: ms(4_000) }).unwrap(), Some("v~2".into()));
        assert_eq!(spans(&p.tracks[0].items), vec![("v", ms(0), ms(4_000)), ("v~2", ms(4_000), ms(10_000))]);
        match &p.tracks[0].items[1].content {
            Content::Video { src_in, .. } => assert_eq!(*src_in, ms(104_000)),
            other => panic!("expected video, got {other:?}"),
        }

        let mut p = project();
        apply(&mut p, &Op::Split { item: "c".into(), at: ms(3_000) }).unwrap();
        let caps = &p.tracks[3].items;
        assert_eq!(spans(caps), vec![("c", ms(2_000), ms(3_000)), ("c~2", ms(3_000), ms(4_000))]);
        match (&caps[0].content, &caps[1].content) {
            (Content::Caption { text: lt, words: lw, .. }, Content::Caption { text: rt, words: rw, .. }) => {
                assert_eq!(lt, "one two");
                assert_eq!(lw, &vec![word("one", 0, 500), word("two", 600, 1_000)]);
                assert_eq!(rt, "three");
                assert_eq!(rw, &vec![word("three", 500, 1_000)]);
            }
            other => panic!("expected two captions, got {other:?}"),
        }

        let mut p = project();
        assert!(apply(&mut p, &Op::Split { item: "v".into(), at: ms(0) }).is_err());
    }

    #[test]
    fn split_ids_skip_existing() {
        let mut p = project();
        p.tracks[2].items[0].id = "v~2".into();
        assert_eq!(apply(&mut p, &Op::Split { item: "v".into(), at: ms(4_000) }).unwrap(), Some("v~3".into()));
    }

    #[test]
    fn splits_at_and_inside_a_freeze_leave_valid_hold_fragments() {
        let mut whole = project();
        apply(&mut whole, &Op::Freeze { item: "v".into(), at: ms(4_000), hold: ms(2_000) }).unwrap();
        let mut split = whole.clone();
        for at in [6_000, 5_000, 4_000] {
            apply(&mut split, &Op::Split { item: "v".into(), at: ms(at) }).unwrap();
        }
        assert_eq!(spans(&split.tracks[0].items), vec![("v", ms(0), ms(4_000)), ("v~4", ms(4_000), ms(5_000)),
            ("v~3", ms(5_000), ms(6_000)), ("v~2", ms(6_000), ms(10_000))]);
        assert_eq!(split.problems(), Vec::<String>::new());
        let dir = std::env::temp_dir().join(format!("plastic-hold-fragments-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        split.save(&dir).unwrap();
        let reloaded = Project::load(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(reloaded, split);
        let source = crate::tsx::print(&split, "r");
        assert_eq!(crate::tsx::apply(Some(&split), &split, &source, std::path::Path::new("."), true).unwrap().project, split);
        let at = |p: &Project, t: Time| {
            let item = p.tracks[0].items.iter().find(|i| i.start <= t && t < i.end).unwrap();
            let Content::Video { src_in, speed, .. } = &item.content else { panic!() };
            assert!(speed.rate.is_finite());
            crate::motion::source_time(*speed, *src_in, item.start, item.end, t)
        };
        for t in (0..10_000).step_by(250) {
            assert_eq!(at(&split, ms(t)), at(&whole, ms(t)), "timeline {t} ms");
        }
        assert_eq!(at(&split, ms(4_500)), ms(104_000));
    }

    #[test]
    fn split_and_ripple_delete_point_a_pin_at_the_piece_holding_its_seed() {
        let pinned = |at: i64| {
            let mut p = project();
            let mut look = Look::default();
            look.fx.pin = Some(crate::fx::Pin { clip: "v".into(), point: crate::fx::PointRef { at: ms(at), x: 0.5, y: 0.5, size: 0.05 }, offset: [0.0, 0.0] });
            p.tracks[1].items.push(item("b", 0, 10_000, Content::Video { audio_source: None, media: "m".into(), src_in: ms(0), audio: None, look, speed: Default::default() }));
            p
        };
        let clips = |p: &Project| p.tracks[1].items.iter().map(|i| match &i.content {
            Content::Video { look, .. } => look.fx.pin.as_ref().unwrap().clip.clone(),
            _ => panic!(),
        }).collect::<Vec<_>>();
        // v plays source 100 s..110 s; a split at 4 s gives v~2 104 s..110 s.
        for (at, want) in [(102_000, "v"), (104_000, "v~2"), (109_000, "v~2")] {
            let mut p = pinned(at);
            apply(&mut p, &Op::Split { item: "v".into(), at: ms(4_000) }).unwrap();
            assert_eq!(clips(&p), [want], "seed {at}");
            assert!(crate::pin::broken(&p).is_empty());
        }
        // Rippling out 2 s..3 s leaves v 100 s..102 s and v~2 103 s..110 s, and cuts b in two as well.
        for (at, want) in [(101_000, "v"), (105_000, "v~2"), (102_500, "v")] {
            let mut p = pinned(at);
            apply(&mut p, &Op::RippleDelete { ranges: vec![(ms(2_000), ms(3_000))] }).unwrap();
            assert_eq!(clips(&p), [want, want], "seed {at}");
        }
        let mut p = pinned(102_000);
        apply(&mut p, &Op::Delete { item: "v".into() }).unwrap();
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        assert_eq!(crate::pin::broken(&p), [("b".to_string(), "item b: pin targets missing clip v".to_string())]);
    }

    #[test]
    fn delete_removes() {
        let mut p = project();
        assert_eq!(apply(&mut p, &Op::Delete { item: "a".into() }).unwrap(), None);
        assert!(p.tracks[2].items.is_empty());
    }

    #[test]
    fn insert_and_media_management() {
        let mut p = project();
        let media = Media { name: "b.mov".into(), path: "/abs/b.mov".into(), kind: MediaKind::Video { width: 1920, height: 1080, duration: Time::from_millis(5_000), has_audio: false } };
        add_media(&mut p, "b", media.clone()).unwrap();
        assert!(add_media(&mut p, "b", media).is_err());
        let clip = Item {
            id: String::new(),
            name: "B roll".into(),
            start: Time::from_millis(1_000),
            end: Time::from_millis(3_000),
            content: Content::Video { audio_source: None, media: "b".into(), src_in: Time::ZERO, audio: None, look: Look::default(), speed: Default::default(), },
            unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), };
        let v2 = p.tracks[1].id.clone();
        assert_eq!(apply(&mut p, &Op::Insert { track: v2.clone(), item: Box::new(clip.clone()) }).unwrap(), Some("b-roll".into()));
        assert_eq!(apply(&mut p, &Op::Insert { track: v2.clone(), item: Box::new(clip.clone()) }).unwrap(), Some("b-roll~2".into()));
        let audio = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().id.clone();
        let before = p.clone();
        assert!(apply(&mut p, &Op::Insert { track: audio, item: Box::new(clip) }).is_err());
        assert_eq!(p, before);
        assert!(remove_media(&mut p, "b").is_err());
        apply(&mut p, &Op::AddTrack { id: "titles".into(), name: "Titles".into(), kind: TrackKind::Video, index: 0 }).unwrap();
        assert_eq!(p.tracks[0].id, "titles");
        assert!(apply(&mut p, &Op::AddTrack { id: "titles".into(), name: "x".into(), kind: TrackKind::Video, index: 0 }).is_err());
        relink_media(&mut p, "b", "/new/b.mov".into()).unwrap();
        assert_eq!(p.media["b"].path, std::path::PathBuf::from("/new/b.mov"));
    }

    #[test]
    fn matte_media_is_checked_and_kept() {
        let mut p = project();
        let video = |id: &str| Media { name: id.into(), path: format!("/abs/{id}").into(), kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(5_000), has_audio: false } };
        add_media(&mut p, "mt", video("mt.mkv")).unwrap();
        add_media(&mut p, "src", video("src.mov")).unwrap();
        let look = Look { matte: Some(crate::model::MatteRef { media: "mt".into(), first: Time::ZERO, invert: false }), ..Look::default() };
        let cut = Item {
            id: "cut".into(), name: "cut".into(), start: Time::ZERO, end: Time::from_millis(1_000),
            content: Content::Video { audio_source: None, media: "src".into(), src_in: Time::ZERO, audio: None, look, speed: Default::default() },
            unsupported: BTreeMap::new(), hidden: false, z_index: 0.0, };
        let v2 = p.tracks[1].id.clone();
        apply(&mut p, &Op::Insert { track: v2, item: Box::new(cut) }).unwrap();
        assert!(remove_media(&mut p, "mt").is_err());
        p.media.remove("mt");
        assert!(p.problems().iter().any(|e| e.contains("matte mt ")), "{:?}", p.problems());
    }

    #[test]
    fn relinking_drops_mattes_prepared_from_the_old_file() {
        let mut p = project();
        let video = |id: &str| Media { name: id.into(), path: format!("/abs/{id}").into(), kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(5_000), has_audio: false } };
        add_media(&mut p, "mt", video("mt.mkv")).unwrap();
        add_media(&mut p, "src", video("src.mov")).unwrap();
        add_media(&mut p, "other", video("other.mov")).unwrap();
        let cut = |id: &str, media: &str, bound: bool| Item {
            id: id.into(), name: id.into(), start: Time::ZERO, end: Time::from_millis(1_000),
            content: Content::Video { audio_source: None, media: media.into(), src_in: Time::ZERO, audio: None, speed: Default::default(), look: Look {
                matte: Some(crate::model::MatteRef { media: "mt".into(), first: Time::ZERO, invert: false }),
                matte_binding: bound.then(|| crate::model::MatteBinding { clip: "camera".into(), from: Time::ZERO, to: Time::from_millis(1_000) }),
                ..Look::default()
            } },
            unsupported: BTreeMap::new(), hidden: false, z_index: 0.0, };
        let v2 = p.tracks[1].id.clone();
        for item in [cut("bound", "src", true), cut("manual", "src", false), cut("elsewhere", "other", true)] {
            apply(&mut p, &Op::Insert { track: v2.clone(), item: Box::new(item) }).unwrap();
        }
        let ids = |p: &Project| p.tracks[1].items.iter().map(|i| i.id.clone()).collect::<HashSet<_>>();
        relink_media(&mut p, "src", "/abs/src.mov".into()).unwrap();
        assert!(ids(&p).contains("bound"), "relinking to the same file keeps its mattes");
        relink_media(&mut p, "src", "/new/src.mov".into()).unwrap();
        assert_eq!(ids(&p), ["manual", "elsewhere"].map(String::from).into(), "only mattes prepared from the replaced file go");
    }

    #[test]
    fn patch_merges_and_validates() {
        let mut p = project();
        let id = p.tracks[0].items[0].id.clone();
        apply(&mut p, &Op::Patch { item: id.clone(), set: serde_json::json!({"look": {"opacity": 0.5, "transform": {"x": 120.0}}, "name": "Renamed"}) }).unwrap();
        let it = &p.tracks[0].items[0];
        let Content::Video { look, .. } = &it.content else { panic!() };
        assert_eq!((look.opacity, look.transform.x, look.transform.scale, it.name.as_str()), (0.5, 120.0, 1.0, "Renamed"));
        let before = p.clone();
        assert!(apply(&mut p, &Op::Patch { item: id.clone(), set: serde_json::json!({"id": "other"}) }).is_err());
        assert!(apply(&mut p, &Op::Patch { item: id.clone(), set: serde_json::json!({"type": "image"}) }).is_err());
        assert!(apply(&mut p, &Op::Patch { item: id.clone(), set: serde_json::json!({"end": 0}) }).is_err());
        assert!(apply(&mut p, &Op::Patch { item: id, set: serde_json::json!({"look": {"opacity": "loud"}}) }).is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn patch_takes_transform_at_the_top_level_like_the_tsx_attribute() {
        let mut p = project();
        let id = p.tracks[0].items[0].id.clone();
        apply(&mut p, &Op::Patch { item: id, set: serde_json::json!({"transform": {"x": 40.0, "scale": 2.0}, "look": {"opacity": 0.5}}) }).unwrap();
        let Content::Video { look, .. } = &p.tracks[0].items[0].content else { panic!() };
        assert_eq!((look.transform.x, look.transform.scale, look.transform.y, look.opacity), (40.0, 2.0, 0.0, 0.5));
    }

    #[test]
    fn patch_rejects_conflicting_transform_and_non_object_look() {
        let mut p = project();
        let id = p.tracks[0].items[0].id.clone();
        let before = p.clone();
        let err = apply(
            &mut p,
            &Op::Patch {
                item: id.clone(),
                set: serde_json::json!({"transform": {"x": 40.0}, "look": {"transform": {"y": 20.0}}}),
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("both transform and look.transform"), "{err}");
        assert_eq!(p, before);

        assert!(
            apply(
                &mut p,
                &Op::Patch {
                    item: id,
                    set: serde_json::json!({"transform": {"x": 40.0}, "look": null}),
                },
            )
            .is_err()
        );
        assert_eq!(p, before);
    }

    #[test]
    fn remove_media_preserves_assets_referenced_by_code() {
        let mut p = project();
        p.media.insert("graphic".into(), Media {
            name: "Graphic".into(), path: Default::default(),
            kind: MediaKind::Code { source: "source".into(), width: 16, height: 16, assets: BTreeMap::from([("photo".into(), "m".into())]) },
        });
        apply(&mut p, &Op::Delete { item: "v".into() }).unwrap();
        let before = p.clone();
        assert!(remove_media(&mut p, "m").is_err());
        assert_eq!(p, before);
        p.media.remove("graphic");
        remove_media(&mut p, "m").unwrap();
        assert!(!p.media.contains_key("m"));
    }

    #[test]
    fn infeasible_trims_are_refused_without_changes() {
        let mut p = project();
        let id = p.tracks[0].items[0].id.clone();
        p.tracks[0].items[0].end = Time::from_millis(1);
        let before = p.clone();
        assert!(apply(&mut p, &Op::TrimStart { item: id.clone(), start: Time::ZERO }).is_err());
        assert_eq!(p, before);
        let mut q = project();
        let id = q.tracks[0].items[0].id.clone();
        if let Content::Video { src_in, .. } = &mut q.tracks[0].items[0].content {
            *src_in = Time::from_millis(200_000);
        }
        let before = q.clone();
        assert!(apply(&mut q, &Op::TrimEnd { item: id, end: Time::from_millis(5_000) }).is_err());
        assert_eq!(q, before);
    }
}

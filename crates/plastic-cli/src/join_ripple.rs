use super::{Clip, Side, clips, media_end};
use anyhow::{Context, Result, ensure};
use plastic_core::model::{Content, Gain, Item, Keyframe, Look, Project, Speed, TrackKind, Word};
use plastic_core::motion::{keyframe_value, source_span};
use plastic_core::ops::{self, Op};
use plastic_core::time::Time;
use std::collections::{HashMap, HashSet};

const FLICK_SLOP: f64 = 1e-8;
const PICTURE_CLOCK_SLOP: f64 = 0.001;

fn is_bed(project: &Project, clip: &Clip<'_>) -> bool {
    let track = &project.tracks[clip.track];
    track.kind == TrackKind::Audio && matches!(clip.item.content, Content::Audio { .. })
        && crate::inspect::has_role(&[&track.id, &track.name, clip.media], &["music", "bgm", "bed"])
}

pub(super) fn crosses_audio(project: &Project, clips: &[Clip<'_>], at: Time) -> bool {
    clips.iter().any(|clip| clip.item.start < at && at < clip.item.end && !is_bed(project, clip))
}

pub(super) fn changes_locked_track(project: &Project, at: Time) -> bool {
    project
        .tracks
        .iter()
        .any(|track| track.locked && track.items.iter().any(|item| item.end > at))
}

fn trim(item: &Item) -> Option<(Time, Speed)> {
    match &item.content {
        Content::Audio { src_in, speed, .. } | Content::Video { src_in, speed, .. } => {
            Some((*src_in, *speed))
        }
        _ => None,
    }
}

fn rate(speed: Speed) -> f64 {
    if speed.rate.is_finite() && speed.rate > 0.0 {
        f64::from(speed.rate)
    } else {
        1.0
    }
}

pub(super) fn source_out(item: &Item) -> Option<f64> {
    let (src, speed) = trim(item)?;
    speed.constant(&item.id).ok()?;
    Some(src.secs() + (item.end - item.start).secs() * rate(speed))
}

/// Keep the original timeline order and do not close an existing timeline gap.
pub(super) fn pair<'a>(track: &'a [Item], item: &Item, side: Side) -> Option<(&'a str, &'a str)> {
    let neighbors = track
        .iter()
        .filter(|other| other.id != item.id && other.bound_matte().is_none());
    let other = match side {
        Side::In => neighbors
            .filter(|o| (o.start, &o.id) < (item.start, &item.id))
            .max_by_key(|o| (o.start, &o.id))
            .filter(|o| o.end == item.start)?,
        Side::Out => neighbors
            .filter(|o| (o.start, &o.id) > (item.start, &item.id))
            .min_by_key(|o| (o.start, &o.id))
            .filter(|o| o.start == item.end)?,
    };
    let id = track.iter().find(|o| o.id == item.id)?.id.as_str();
    Some(match side {
        Side::In => (&other.id, id),
        Side::Out => (id, &other.id),
    })
}

pub(super) fn healable(track: &[Item], left: &str, right: &str) -> bool {
    // One second, with room for a frame of rounding at common frame rates.
    const MAX_HEAL_GAP: f64 = 1.05;
    let a = track.iter().find(|i| i.id == left).unwrap();
    let b = track.iter().find(|i| i.id == right).unwrap();
    a.content
        .sound()
        .zip(b.content.sound())
        .is_some_and(|(a_sound, b_sound)| {
            !a.hidden
                && !b.hidden
                && a_sound.0 == b_sound.0
                && ((-FLICK_SLOP..=MAX_HEAL_GAP)
                    .contains(&(b_sound.1.secs() - source_out(a).unwrap()))
                    || super::provenance::known(a, b))
        })
}

#[derive(serde::Serialize)]
pub(super) struct Restored {
    pub source_start: f64,
    pub source_end: f64,
    pub added_seconds: f64,
    #[serde(skip)]
    pub pairs: Vec<(String, String)>,
}

fn join_gain(left: &mut Gain, right: Gain) -> Result<()> {
    ensure!(
        left.volume == right.volume,
        "the clips have different audio levels"
    );
    left.fade_out = right.fade_out;
    left.fade_out_easing = right.fade_out_easing;
    Ok(())
}

fn combine(left: &Item, right: &Item, delta: Time) -> Result<Item> {
    let (src, l_speed) = trim(left).context("left clip has no source trim")?;
    let (_, r_speed) = trim(right).context("right clip has no source trim")?;
    l_speed.constant(&left.id)?;
    r_speed.constant(&right.id)?;
    ensure!(
        !l_speed.reverse && !r_speed.reverse && l_speed.rate == r_speed.rate,
        "the clips have different playback speeds or directions"
    );
    ensure!(
        left.z_index == right.z_index && super::provenance::same_layer(left, right),
        "the clips have different layer settings"
    );
    let mut joined = left.clone();
    joined.end = right.end + delta;
    let r_out = source_out(right).unwrap();
    ensure!(
        ((joined.end - joined.start).secs() * rate(l_speed) + src.secs() - r_out).abs()
            < FLICK_SLOP,
        "the clips do not share a continuous source clock"
    );
    let speed = match (&mut joined.content, &right.content) {
        (
            Content::Audio {
                media, gain, speed, ..
            },
            Content::Audio {
                media: r_media,
                gain: r_gain,
                ..
            },
        ) if media == r_media => {
            join_gain(gain, *r_gain)?;
            speed
        }
        (
            Content::Video {
                media,
                audio,
                audio_source,
                look,
                speed,
                ..
            },
            Content::Video {
                media: r_media,
                audio: r_audio,
                audio_source: r_audio_source,
                look: r_look,
                ..
            },
        ) if media == r_media && audio_source == r_audio_source => {
            ensure!(
                l_speed
                    .source_end
                    .is_none_or(|end| end.secs() + FLICK_SLOP >= source_out(left).unwrap()),
                "the left picture has a clamped source end"
            );
            let mut interior = r_look.clone();
            interior.transition_in.clone_from(&look.transition_in);
            interior.transition_out.clone_from(&look.transition_out);
            ensure!(
                *look == interior && look.keyframes.is_empty() && look.matte.is_none(),
                "the picture clips have different or animated looks"
            );
            match (audio, r_audio) {
                (Some(gain), Some(r_gain)) => join_gain(gain, *r_gain)?,
                (None, None) => (),
                _ => anyhow::bail!("the clips have different audio settings"),
            }
            look.transition_out.clone_from(&r_look.transition_out);
            speed
        }
        _ => anyhow::bail!("the clips do not use the same media"),
    };
    if speed.source_end.is_some() || r_speed.source_end.is_some() {
        speed.source_end = r_speed.source_end.or_else(|| Time::try_from_secs(r_out));
    }
    super::provenance::merge(&mut joined, left, right);
    Ok(joined)
}

pub(super) fn heal(project: &mut Project, left: &str, right: &str, allow_unrecorded: bool) -> Result<Restored> {
    let (ti, li) = ops::find(project, left).context("left clip disappeared")?;
    let (ri_track, ri) = ops::find(project, right).context("right clip disappeared")?;
    let track = &project.tracks[ti];
    ensure!(
        ti == ri_track && healable(&track.items, left, right),
        "not an adjacent source cut"
    );
    let (a, b) = (&track.items[li], &track.items[ri]);
    for item in [a, b] {
        trim(item).map(|(_, speed)| speed.constant(&item.id)).transpose()?;
    }
    ensure!(!track.locked, "track is locked");
    let cut = a.end;
    ensure!(b.start == cut, "the clips do not share an edit point");
    let (recording, _, _, speed) = a.content.sound().unwrap();
    let (_, b_in, _, _) = b.content.sound().unwrap();
    let from = source_out(a).unwrap();
    let to = b_in.secs();
    let gap = to - from;
    let delta =
        Time::try_from_secs(gap.max(0.0) / rate(speed)).context("invalid ripple duration")?;
    ensure!(
        (project.duration().0).checked_add(delta.0).is_some(),
        "invalid ripple duration"
    );
    let audible = clips(project);
    ensure!(
        !crosses_audio(project, &audible, cut),
        "another audible clip crosses the ripple point"
    );
    ensure!(
        gap <= FLICK_SLOP
            || !audible.iter().any(|clip| {
                clip.item.id != left
                    && clip.item.id != right
                    && same_recording(project, clip.media, recording)
                    && clip.source_in < to - FLICK_SLOP
                    && clip.source_at(clip.item.end.secs()) > from + FLICK_SLOP
            }),
        "restored source already plays elsewhere"
    );
    let mut replacements = vec![combine(a, b, delta)?];
    let mut removals = vec![(right.to_owned(), left.to_owned())];
    let is_audible = |id: &str| audible.iter().any(|c| c.item.id == id);
    for (index, picture) in project.tracks.iter().enumerate().filter(|(i, _)| *i != ti) {
        for l in picture.items.iter().filter(|item| {
            !item.hidden
                && item.bound_matte().is_none()
                && item.end == cut
                && matches!(item.content, Content::Video { .. })
        }) {
            let Some((_, id)) = pair(&picture.items, l, Side::Out) else {
                continue;
            };
            let r = picture.items.iter().find(|item| item.id == id).unwrap();
            let Some((r_in, r_speed)) = trim(r) else {
                continue;
            };
            if r.hidden || !matches!(r.content, Content::Video { .. }) {
                continue;
            }
            let (_, l_speed) = trim(l).unwrap();
            let picture_gap = (r_in.secs() - source_out(l).unwrap()) / rate(l_speed);
            if l.content.media() != r.content.media()
                || l_speed.reverse
                || r_speed.reverse
                || l_speed.rate != r_speed.rate
                || (picture_gap - delta.secs()).abs() > PICTURE_CLOCK_SLOP
            {
                continue;
            }
            ensure!(
                allow_unrecorded || super::provenance::known(l, r),
                "linked picture cut is not a recorded filler or retake"
            );
            ensure!(!picture.locked, "linked picture track is locked");
            if let Ok(joined) = combine(l, r, delta) {
                replacements.push(joined);
                removals.push((r.id.clone(), l.id.clone()));
            } else {
                ensure!(
                    !is_audible(&l.id) && !is_audible(&r.id),
                    "linked audible picture clips cannot be combined"
                );
                // Keep the visual edit if the looks differ. The source still
                // plays continuously across the two silent picture items.
                if delta > Time::ZERO {
                    replacements.push(extend(
                        project,
                        index,
                        l,
                        Side::Out,
                        delta,
                        None,
                        PICTURE_CLOCK_SLOP * rate(l_speed),
                    )?);
                }
            }
        }
    }
    ripple(project, cut, delta, &replacements, &removals)?;
    Ok(Restored {
        source_start: from,
        source_end: to,
        added_seconds: delta.secs(),
        pairs: removals,
    })
}

pub(super) fn same_recording(project: &Project, a: &str, b: &str) -> bool {
    a == b
        || project
            .media
            .get(a)
            .zip(project.media.get(b))
            .is_some_and(|(a, b)| a.path == b.path)
}

/// Source used on the opposite side of this edit is not available to extend into.
/// Check the next/previous item on the track and items touching the edit on other tracks.
pub(super) fn adjacent_source_room(
    project: &Project,
    ti: usize,
    item: &Item,
    side: Side,
    media: &str,
) -> f64 {
    let Some((src_in, speed)) = trim(item) else {
        return 0.0;
    };
    let cut = side.edge(item);
    let source = match side {
        Side::In => src_in.secs(),
        Side::Out => src_in.secs() + (item.end - item.start).secs() * rate(speed),
    };
    let opposite = |other: &Item| match side {
        Side::In => other.end,
        Side::Out => other.start,
    };
    let distance = |other: &Item| match side {
        Side::In => cut - opposite(other),
        Side::Out => opposite(other) - cut,
    };
    let neighboring = |other: &&Item| {
        other.id != item.id && other.bound_matte().is_none() && distance(other) >= Time::ZERO
    };
    let closest = project.tracks[ti]
        .items
        .iter()
        .filter(neighboring)
        .map(distance)
        .min();
    project
        .tracks
        .iter()
        .enumerate()
        .flat_map(|(index, track)| {
            track.items.iter().filter(neighboring).filter(move |other| {
                distance(other) == Time::ZERO || (index == ti && closest == Some(distance(other)))
            })
        })
        .filter_map(|other| {
            if !other
                .content
                .media_sources()
                .any(|id| same_recording(project, id, media))
            {
                return None;
            }
            let (src, speed) = trim(other)?;
            let (lo, hi) =
                source_span(speed, src, other.start, other.end, (other.start, other.end));
            match side {
                Side::Out if hi.secs() > source => Some((lo.secs() - source).max(0.0)),
                Side::In if lo.secs() < source => Some((source - hi.secs()).max(0.0)),
                _ => None,
            }
        })
        .fold(f64::INFINITY, f64::min)
}

fn extend(
    project: &Project,
    ti: usize,
    item: &Item,
    side: Side,
    delta: Time,
    desired: Option<f64>,
    source_slop: f64,
) -> Result<Item> {
    let (src_in, speed) = trim(item).context("clip has no source trim")?;
    speed.constant(&item.id)?;
    ensure!(!speed.reverse, "cannot extend reversed clip");
    let len = (item.end - item.start).secs();
    let source_delta = delta.secs() * rate(speed);
    let old_end = src_in.secs() + len * rate(speed);
    let (new_in, new_end) = match side {
        Side::In => (desired.unwrap_or(src_in.secs() - source_delta), old_end),
        Side::Out => (src_in.secs(), desired.unwrap_or(old_end + source_delta)),
    };
    for media in item.content.media_sources() {
        ensure!(
            new_in >= 0.0 && new_end <= media_end(project, media),
            "source media bounds"
        );
        let room = adjacent_source_room(project, ti, item, side, media);
        // Voice allows only flick conversion error. Paired silent picture
        // allows sub-frame rounding between different recording clocks.
        ensure!(
            source_delta <= room + source_slop,
            "adjacent clip already uses the source before a clean gap (retake boundary)"
        );
    }
    let mut item = item.clone();
    item.end = item.end + delta;
    let (src, speed) = match &mut item.content {
        Content::Audio { src_in, speed, .. } | Content::Video { src_in, speed, .. } => {
            (src_in, speed)
        }
        _ => unreachable!(),
    };
    *src = Time::try_from_secs(new_in).context("invalid source start")?;
    if speed.source_end.is_some() {
        speed.source_end = Some(Time::try_from_secs(new_end).context("invalid source end")?);
    }
    if side == Side::In {
        shift_local(&mut item, Time::ZERO, delta);
    }
    Ok(item)
}

/// Insert time at the edit, extending the selected edge into the insertion.
/// A cut-in stays at its old timeline start and its existing content shifts right.
pub(super) fn insert(
    project: &mut Project,
    id: &str,
    side: Side,
    source: f64,
    delta: Time,
) -> Result<()> {
    let (ti, ii) = ops::find(project, id).context("clip disappeared")?;
    let target = &project.tracks[ti].items[ii];
    let cut = side.edge(target);
    let audible = clips(project);
    ensure!(
        !crosses_audio(project, &audible, cut),
        "another audible clip crosses the ripple point"
    );
    ensure!(!project.tracks[ti].locked, "track is locked");
    ensure!(
        delta > Time::ZERO && (project.duration().0).checked_add(delta.0).is_some(),
        "invalid ripple duration"
    );
    let mut extended = vec![extend(
        project,
        ti,
        target,
        side,
        delta,
        Some(source),
        FLICK_SLOP,
    )?];
    let beds: HashSet<_> = audible.iter().filter(|clip| is_bed(project, clip))
        .filter(|clip| clip.item.start < cut && cut < clip.item.end)
        .map(|clip| clip.item.id.clone()).collect();
    let audible: HashSet<_> = audible.iter().map(|clip| clip.item.id.as_str()).collect();
    for (index, track) in project.tracks.iter().enumerate() {
        if !track.visible {
            continue;
        }
        for item in track.items.iter().filter(|item| {
            item.id != id
                && !item.hidden
                && item.bound_matte().is_none()
                && matches!(item.content, Content::Video { .. })
                && !audible.contains(item.id.as_str())
                && (item.start, item.end) == (target.start, target.end)
        }) {
            // Matching picture edits (e.g. a muted camera with a separate voice
            // recording) can fill the insertion without shifting their old frames.
            let (_, speed) = trim(item).unwrap();
            let picture = extend(
                project,
                index,
                item,
                side,
                delta,
                None,
                PICTURE_CLOCK_SLOP * rate(speed),
            )
            .with_context(|| format!("cannot extend linked picture {}", item.id))?;
            extended.push(picture);
        }
    }
    ripple(project, cut, delta, &extended, &[])?;

    // Other speech cannot enter the insertion. An authored music bed can.
    ensure!(
        clips(project).iter().all(|clip| clip.item.id == id || beds.contains(&clip.item.id)
            || clip.item.end <= cut
            || clip.item.start >= cut + delta),
        "join repair would introduce an audible overlap"
    );
    Ok(())
}

pub(super) fn fade(project: &mut Project, id: &str, side: Side) -> Result<(Time, bool)> {
    let (ti, ii) = ops::find(project, id).context("clip disappeared")?;
    let track = &mut project.tracks[ti];
    ensure!(!track.locked, "track is locked");
    let item = &mut track.items[ii];
    let len = item.end - item.start;
    let gain = match &mut item.content {
        Content::Audio { gain, .. } => gain,
        Content::Video {
            audio: Some(gain), ..
        } => gain,
        _ => anyhow::bail!("clip has no audio to fade"),
    };
    let edge = match side {
        Side::In => &mut gain.fade_in,
        Side::Out => &mut gain.fade_out,
    };
    let minimum = Time::from_millis(15).min(len);
    let duration = edge.unwrap_or(Time::ZERO).max(minimum);
    let changed = *edge != Some(duration);
    *edge = Some(duration);
    Ok((duration, changed))
}

fn ripple(
    project: &mut Project,
    cut: Time,
    delta: Time,
    extended: &[Item],
    removals: &[(String, String)],
) -> Result<()> {
    ensure!(
        delta == Time::ZERO || !changes_locked_track(project, cut),
        "ripple would change a locked track"
    );
    let mut spanning = HashMap::new();
    if delta > Time::ZERO {
        for (ti, track) in project.tracks.iter().enumerate() {
            let covers_seam = |item: &Item| matches!(item.content,
                Content::Code { .. } | Content::Image { .. } | Content::Text { .. } | Content::Video { audio: None, .. })
                && !item.hidden && item.bound_matte().is_none();
            let already_extended = track.items.iter().any(|item| extended.iter()
                .any(|replacement| item.id == replacement.id && replacement.start <= cut && replacement.end >= cut + delta));
            let keep_seam = !already_extended && track.items.iter().any(|item| item.start == cut && covers_seam(item));
            for item in track.items.iter().filter(|item| item.start < cut
                && (cut < item.end || (cut == item.end && keep_seam && covers_seam(item)))
                && item.bound_matte().is_none() && !extended.iter().any(|other| other.id == item.id))
            {
                let mut kept = item.clone();
                match item.content {
                    Content::Audio { .. } if !track.muted && track.visible && !item.hidden
                        && item.content.sound().is_some_and(|(_, _, gain, _)| !gain.is_silent()) => {
                        kept = extend(project, ti, item, Side::Out, delta, None, FLICK_SLOP)
                            .with_context(|| format!("cannot extend audio bed {}", item.id))?;
                    }
                    Content::Video { .. } => {
                        let Content::Video { media, src_in, speed, .. } = &mut kept.content else { unreachable!() };
                        if speed.source_end.is_none() {
                            let natural_end = media_end(project, media);
                            let old_out = src_in.secs() + (item.end - item.start).secs() * rate(*speed);
                            let new_out = old_out + delta.secs() * rate(*speed);
                            // Do not restart a reversed picture or read beyond the last frame.
                            if speed.reverse || new_out > natural_end {
                                speed.source_end = Time::try_from_secs(old_out.min(natural_end));
                            }
                        }
                    }
                    _ => {}
                }
                shift_local(&mut kept, cut - item.start, delta);
                kept.end = item.end + delta;
                spanning.insert(item.id.clone(), kept);
            }
        }
    }
    for track in &mut project.tracks {
        track
            .items
            .retain(|item| !removals.iter().any(|(id, _)| *id == item.id));
        for item in &mut track.items {
            if let Some((binding, _)) = item.bound_matte() {
                // Bound cutouts follow the source clip and its split bindings.
                if let Some((_, kept)) = removals.iter().find(|(id, _)| *id == binding.clip) {
                    look_mut(&mut item.content)
                        .unwrap()
                        .matte_binding
                        .as_mut()
                        .unwrap()
                        .clip
                        .clone_from(kept);
                }
                continue;
            }
            if let Some(replacement) = extended.iter().find(|other| other.id == item.id) {
                *item = replacement.clone();
            } else if item.start >= cut {
                item.start = item.start + delta;
                item.end = item.end + delta;
            } else if let Some(replacement) = spanning.remove(item.id.as_str()) {
                *item = replacement;
            }
        }
        track
            .items
            .sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    }
    for marker in &mut project.markers {
        if marker.at >= cut {
            marker.at = marker.at + delta;
        }
    }
    Ok(())
}

pub(crate) fn delete_ranges(
    original: &Project,
    project: &mut Project,
    mut ranges: Vec<(Time, Time)>,
) -> Result<()> {
    // The edit primitive allocates fragment IDs and preserves media clocks.
    // Rebase the copied visual keys onto each fragment's original local clock.
    ranges.retain(|(from, to)| from < to);
    ranges.sort_unstable();
    let mut merged: Vec<(Time, Time)> = Vec::new();
    for (from, to) in ranges {
        if let Some((_, end)) = merged.last_mut().filter(|(_, end)| from <= *end) {
            *end = (*end).max(to);
        } else {
            merged.push((from, to));
        }
    }
    for marker in &mut project.markers {
        marker.at = plastic_core::edit::map_time(&merged, marker.at);
    }
    let retained_start = |mut time: Time| {
        for &(from, to) in &merged {
            if time < from {
                break;
            }
            time = time + (to - from);
        }
        time
    };
    let old_items: HashMap<_, _> = original
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .map(|i| (i.id.as_str(), i.start))
        .collect();
    ops::apply(
        project,
        &Op::RippleDelete {
            ranges: merged.clone(),
        },
    )?;
    for item in project.tracks.iter_mut().flat_map(|track| &mut track.items) {
        let start = old_items.get(item.id.as_str()).or_else(|| {
            let (base, _) = item.id.rsplit_once('~')?;
            old_items.get(base)
        });
        if let Some(start) = start
            && item.bound_matte().is_none()
            && let Some(look) = look_mut(&mut item.content)
        {
            let offset = retained_start(item.start) - *start;
            offset_keys(look, |t| t - offset);
        }
    }
    Ok(())
}

pub(super) fn preserve_uncut_items(
    original: &Project, staged: &mut Project, cuts: &[(Time, Time)], removed: impl Fn(&str) -> bool,
) -> bool {
    let expected: HashMap<_, _> = original.tracks.iter().flat_map(|track| &track.items)
        .filter(|item| !removed(&item.id)).map(|item| (item.id.as_str(), item)).collect();
    let mut retained = 0;
    for item in staged.tracks.iter_mut().flat_map(|track| &mut track.items) {
        if let Some(original) = expected.get(item.id.as_str()) {
            retained += 1;
            if !cuts.iter().any(|&(from, to)| original.start < to && from < original.end) {
                item.content.clone_from(&original.content);
            }
        }
    }
    retained == expected.len()
}

pub(super) fn snap_graphic_ends(
    original: &Project,
    project: &mut Project,
    deleted: &[(Time, Time)],
    removed: &HashSet<&str>,
    fps: u32,
) {
    if !super::track_gaps::valid_fps(fps) {
        return;
    }
    let frame = Time::of_frame(1, fps);
    let map = |t| plastic_core::edit::map_time(deleted, t);
    let camera_tracks: Vec<_> = original.tracks.iter().enumerate().filter_map(|(ti, track)| {
        let spans: Vec<_> = track.items.iter().filter(|item| removed.contains(item.id.as_str())).collect();
        (!spans.is_empty()).then_some((ti, spans))
    }).collect();
    for (ti, track) in original.tracks.iter().enumerate().filter(|(_, track)| track.visible && !track.locked) {
        for item in &track.items {
            let Content::Code { src_in, look, .. } = &item.content else { continue };
            if item.hidden || look.transition_out.is_some()
                || deleted.iter().any(|&(from, to)| from < item.end && item.end <= to)
            {
                continue;
            }
            let end = map(item.end);
            let staged = &*project;
            let Some(cut) = camera_tracks.iter().filter(|(_, spans)| spans.iter().any(|flash| {
                item.start < flash.start && flash.end < item.end
            })).flat_map(|(camera, _)| {
                let track = &staged.tracks[*camera];
                track.items.iter().filter(move |next| {
                    !next.hidden && matches!(next.content, Content::Video { .. })
                        && end < next.start && next.start - end <= frame
                        && crate::inspect::inset_to_fullscreen_cut(staged, track, next.start)
                }).map(|next| next.start)
            }).min() else { continue };
            let tail_start = deleted.iter().filter_map(|&(_, to)| (item.start < to && to < item.end).then_some(to))
                .max().unwrap_or(item.start);
            let tail_in = *src_in + (tail_start - item.start);
            let track = &mut project.tracks[ti];
            if track.items.iter().any(|other| other.start < cut && end < other.end) {
                continue;
            }
            if let Some(tail) = track.items.iter_mut().find(|tail| {
                tail.end == end && tail.start == map(tail_start)
                    && (tail.id == item.id || tail.id.rsplit_once('~').is_some_and(|(base, _)| base == item.id))
                    && matches!(tail.content, Content::Code { src_in, .. } if src_in == tail_in)
            }) {
                tail.end = cut;
            }
        }
    }
}

fn shift_local(item: &mut Item, cut: Time, delta: Time) {
    let start = |t| if t >= cut { t + delta } else { t };
    let end = |t| if t > cut { t + delta } else { t };
    let shift_words = |words: &mut [Word]| {
        for word in words {
            if word.start >= cut {
                word.start = word.start + delta;
                word.end = word.end + delta;
            } else {
                word.end = end(word.end);
            }
        }
    };
    if let Some(look) = look_mut(&mut item.content) {
        for track in &mut look.keyframes {
            if track.keyframes.iter().any(|key| key.time < cut)
                && track.keyframes.iter().any(|key| key.time >= cut)
            {
                track.keyframes.sort_by_key(|key| key.time);
                let value = keyframe_value(track, cut).unwrap();
                if track.ease_in_out && !track.keyframes.iter().any(|key| key.time == cut) {
                    // A hold inside an eased segment cannot be represented by
                    // adding two eased keys. Sample the original curve instead.
                    let mut sampled = Vec::new();
                    for pair in track.keyframes.windows(2) {
                        sampled.push(pair[0]);
                        for step in 1..64 {
                            let offset = i128::from((pair[1].time - pair[0].time).0) * step / 64;
                            let time = pair[0].time + Time(offset as i64);
                            if time > sampled.last().unwrap().time && time < pair[1].time {
                                sampled.push(Keyframe { time, value: keyframe_value(track, time).unwrap(), ease: None });
                            }
                        }
                    }
                    sampled.extend(track.keyframes.last());
                    track.keyframes = sampled;
                    track.ease_in_out = false;
                }
                for key in &mut track.keyframes {
                    key.time = start(key.time);
                }
                track.keyframes.retain(|key| key.time != cut + delta);
                track.keyframes.extend([Keyframe { time: cut, value, ease: None }, Keyframe { time: cut + delta, value, ease: None }]);
                track.keyframes.sort_by_key(|key| key.time);
            } else {
                for key in &mut track.keyframes {
                    key.time = start(key.time);
                }
            }
        }
    } else if let Content::Caption { words, style, .. } = &mut item.content {
        shift_words(words);
        for segment in &mut style.segments {
            segment.start = start(segment.start);
            segment.end = end(segment.end);
            shift_words(&mut segment.words);
        }
    }
}

fn look_mut(content: &mut Content) -> Option<&mut Look> {
    match content {
        Content::Video { look, .. }
        | Content::Image { look, .. }
        | Content::Code { look, .. }
        | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

fn offset_keys(look: &mut Look, map: impl Fn(Time) -> Time) {
    for key in look.keyframes.iter_mut().flat_map(|k| &mut k.keyframes) {
        key.time = map(key.time);
    }
}

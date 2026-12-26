use super::{Clip, Side, clips, media_end};
use anyhow::{Context, Result, ensure};
use plastic_core::fx::{Mask, PathKey};
use plastic_core::model::{Content, Easing, Gain, Item, KeyProp, Keyframe, KeyframeTrack, Look, Project, Speed, TrackKind, Word};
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
        // The clip now starts earlier on the same motion clock.
        let len = item.end - item.start;
        plastic_core::motion::window(&mut item.content, Time(-delta.0), len, true, true);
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
    project: &mut Project,
    mut ranges: Vec<(Time, Time)>,
) -> Result<()> {
    // The edit primitive allocates fragment IDs and keeps each piece on its media and motion clock.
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
    ops::apply(project, &Op::RippleDelete { ranges: merged })?;
    Ok(())
}

/// Cuts out what was said, or the pauses between it, and lets the music play on.
pub(crate) fn cut_speech(project: &mut Project, ranges: &[(Time, Time)]) -> Result<()> {
    ensure!(!ranges.iter().any(|&(from, _)| changes_locked_track(project, from)), "ripple delete would change a locked track");
    plastic_core::edit::cut_speech(project, ranges);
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

/// Holds the value at `cut` for `delta`, then plays the rest of the track.
fn hold_track(track: &mut KeyframeTrack, cut: Time, delta: Time) {
    // A pause inside a loop would come back on every turn, so a loop keeps running.
    if track.repeat.is_some() { return; }
    track.keyframes.sort_by_key(|key| key.time);
    let next = track.keyframes.partition_point(|key| key.time < cut);
    let held = (0 < next && next < track.keyframes.len()).then(|| {
        let (from, to) = (track.keyframes[next - 1], track.keyframes[next]);
        let value = keyframe_value(track, cut).unwrap();
        if to.time == cut {
            return (value, track.keyframes.iter().rfind(|key| key.time == cut).unwrap().ease);
        }
        if matches!(track.ease_from(&from), Easing::Linear | Easing::Hold) { return (value, from.ease); }
        // No two eased keys can hold inside a curve, so follow this one with short lines.
        let mut sampled: Vec<_> = (1..64).map(|step| {
            let offset = i128::from((to.time - from.time).0) * step / 64;
            let time = from.time + Time(offset as i64);
            Keyframe { time, value: keyframe_value(track, time).unwrap(), ease: Some(Easing::Linear) }
        }).filter(|key| from.time < key.time).collect();
        sampled.dedup_by_key(|key| key.time);
        track.keyframes[next - 1].ease = Some(Easing::Linear);
        track.keyframes.splice(next..next, sampled);
        (value, Some(Easing::Linear))
    });
    for key in track.keyframes.iter_mut().filter(|key| key.time >= cut) {
        key.time = key.time + delta;
    }
    if let Some((value, ease)) = held {
        track.keyframes.retain(|key| key.time != cut + delta);
        track.keyframes.extend([Keyframe { time: cut, value, ease: None }, Keyframe { time: cut + delta, value, ease }]);
        track.keyframes.sort_by_key(|key| key.time);
    }
}

/// `hold_track` for a mask outline.
fn hold_path(mask: &mut Mask, cut: Time, delta: Time) {
    let inside = mask.path.first().is_some_and(|key| key.time < cut) && mask.path.last().is_some_and(|key| key.time >= cut);
    let held = mask.points_at(cut).filter(|_| inside);
    for key in mask.path.iter_mut().filter(|key| key.time >= cut) {
        key.time = key.time + delta;
    }
    if let Some(points) = held {
        mask.path.retain(|key| key.time != cut + delta);
        mask.path.extend([PathKey { time: cut, points: points.clone() }, PathKey { time: cut + delta, points }]);
        mask.path.sort_by_key(|key| key.time);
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
            hold_track(track, cut, delta);
        }
        let secondary = look.fx.secondary.iter_mut().filter_map(|secondary| secondary.window.as_mut());
        for mask in look.fx.mask.iter_mut().chain(secondary) {
            hold_path(mask, cut, delta);
        }
    } else if let Content::Shader(shader) = &mut item.content {
        for keys in shader.param_keys.values_mut() {
            let mut track = KeyframeTrack { property: KeyProp::X, keyframes: std::mem::take(keys), ease_in_out: false, repeat: None };
            hold_track(&mut track, cut, delta);
            *keys = track.keyframes;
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

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::fx::{Shake, Shape};
    use plastic_core::model::Repeat;

    fn ms(at: i64) -> Time { Time::from_millis(at) }

    fn track(ease: Option<Easing>, repeat: Option<Repeat>) -> KeyframeTrack {
        let key = |time, value| Keyframe { time: ms(time), value, ease };
        KeyframeTrack { property: KeyProp::X, ease_in_out: false, repeat, keyframes: vec![key(0, 0.0), key(1000, 100.0), key(2000, -50.0)] }
    }

    fn moved(look: Look, cut: Time, delta: Time) -> Look {
        let mut item = Item { id: "i".into(), name: "i".into(), start: Time::ZERO, end: ms(3000), hidden: false, z_index: 0.0,
            unsupported: Default::default(), content: Content::Image { media: "m".into(), look } };
        shift_local(&mut item, cut, delta);
        look_mut(&mut item.content).unwrap().clone()
    }

    #[test]
    fn time_added_inside_a_curve_holds_the_picture_and_then_continues_it() {
        for ease in [None, Some(Easing::BackOut), Some(Easing::ExpoInOut), Some(Easing::Hold)] {
            for cut in [300, 1000, 1400] {
                let whole = track(ease, None);
                let shifted = moved(Look { keyframes: vec![whole.clone()], ..Look::default() }, ms(cut), ms(500));
                let value = |track: &KeyframeTrack, t| keyframe_value(track, ms(t)).unwrap();
                for t in (0..3000).step_by(23) {
                    let want = value(&whole, t);
                    let got = value(&shifted.keyframes[0], if t < cut { t } else { t + 500 });
                    assert!((got - want).abs() < 0.6, "{ease:?} cut {cut} at {t}: {got} not {want}");
                }
                assert_eq!(value(&shifted.keyframes[0], cut + 250), value(&whole, cut), "{ease:?} cut {cut} does not hold");
            }
        }
    }

    #[test]
    fn time_added_to_a_loop_does_not_add_a_pause_to_every_turn() {
        let whole = track(None, Some(Repeat::Repeat));
        assert_eq!(moved(Look { keyframes: vec![whole.clone()], ..Look::default() }, ms(400), ms(500)).keyframes[0], whole);
    }

    #[test]
    fn time_added_before_a_mask_key_moves_the_outline_with_the_picture() {
        let path = |time, x| PathKey { time: ms(time), points: vec![[x, 0.0], [1.0, 0.0], [1.0, 1.0]] };
        let mut look = Look::default();
        look.fx.mask = Some(Mask { shape: Shape::Polygon { points: path(0, 0.0).points }, feather: 0.0, expand: 0.0, invert: false, track: None,
            path: vec![path(0, 0.0), path(1000, 1.0)] });
        let mask = moved(look, ms(400), ms(500)).fx.mask.unwrap();
        let x = |t| mask.points_at(ms(t)).unwrap()[0][0];
        assert!((x(400) - 0.4).abs() < 1e-6 && (x(700) - 0.4).abs() < 1e-6 && (x(1200) - 0.7).abs() < 1e-6 && x(1500) == 1.0);
    }

    #[test]
    fn a_start_pulled_earlier_shows_the_earlier_part_of_the_motion() {
        let mut look = Look { keyframes: vec![track(Some(Easing::BackOut), None)], ..Look::default() };
        look.fx.shake = Some(Shake { amount: 9.0, frequency: 8.0, rotation: 0.0, decay: 0.0, seed: 0.0, offset: 0.0 });
        let whole = look.clone();
        let project: Project = serde_json::from_value(serde_json::json!({"id": "p", "name": "p",
            "canvas": {"width": 64, "height": 36, "fps": 30, "sample_rate": 48000}, "tracks": [{"id": "t", "name": "t", "kind": "video", "visible": true, "muted": false, "items": []}],
            "media": {"m": {"name": "m", "path": "m.mp4", "type": "video", "duration": ms(5000), "width": 64, "height": 36, "has_audio": true}}})).unwrap();
        let mut item = Item { id: "i".into(), name: "i".into(), start: Time::ZERO, end: ms(3000), hidden: false, z_index: 0.0, unsupported: Default::default(),
            content: Content::Video { media: "m".into(), src_in: ms(700), audio: None, audio_source: None, look, speed: Speed::default() } };
        plastic_core::motion::window(&mut item.content, ms(700), ms(2300), false, true);
        item.end = ms(2300);
        let mut back = extend(&project, 0, &item, Side::In, ms(200), None, 1.0).unwrap();
        let back = look_mut(&mut back.content).unwrap();
        for t in (0..2400).step_by(37) {
            let (got, want) = (plastic_core::motion::animate(back, ms(t)), plastic_core::motion::animate(&whole, ms(t + 500)));
            assert!((got.x - want.x).abs() < 0.05, "at {t}: {} not {}", got.x, want.x);
        }
    }
}

//! Edits with "Close gaps" on: the main video stays in one piece. A clip that is dropped between others, trimmed or
//! deleted moves what comes after it, on every track, so captions and titles stay with what they belong to. Music plays on.
//! The phone makes the same guess in Magnet.swift.

use super::*;
use plastic_core::edit::{cut_around, is_music};
use plastic_core::model::{Content, Gain, Item, Look, MediaKind, Track, TrackKind};
use plastic_core::ops::{self, Op};
use plastic_core::time::Time;
use std::collections::HashSet;

pub(super) fn is_picture(item: &Item) -> bool {
    matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Code { .. })
}

/// Pictures of a visible track that overlap a stretch of time.
fn covers(track: &Track, from: Time, to: Time) -> bool {
    track.kind == TrackKind::Video && track.visible
        && track.items.iter().any(|item| is_picture(item) && !item.hidden && item.start < to && from < item.end)
}

/// True for a video track that holds titles (or was created for them), so pictures never mix into it.
fn is_title_track(track: &Track) -> bool {
    track.kind == TrackKind::Video && (
        track.items.iter().any(|item| matches!(item.content, Content::Text { .. }))
        || (!track.items.iter().any(is_picture)
            && (track.id == "titles" || track.id.starts_with("titles-") || track.name.eq_ignore_ascii_case("titles")))
    )
}

/// The track of the main video: the lowest one with pictures.
fn main_row(project: &Project) -> Option<usize> {
    project.tracks.iter().rposition(|track| track.kind == TrackKind::Video && track.items.iter().any(is_picture))
}

/// True when nothing else would show where this clip is.
pub(super) fn is_main(project: &Project, id: &str) -> bool {
    let Some((row, index)) = ops::find(project, id) else { return false };
    let item = &project.tracks[row].items[index];
    is_picture(item) && project.tracks[row].kind == TrackKind::Video
        && !project.tracks[row + 1..].iter().any(|track| covers(track, item.start, item.end))
}

/// The clip, when nothing else would show without it.
fn main_clip<'a>(project: &'a Project, id: &str) -> Result<(usize, &'a Item)> {
    let (row, index) = ops::find(project, id).context("That clip is no longer on the timeline.")?;
    let item = &project.tracks[row].items[index];
    anyhow::ensure!(is_picture(item) && project.tracks[row].kind == TrackKind::Video
        && !project.tracks[row + 1..].iter().any(|track| covers(track, item.start, item.end)),
        "That clip lies over the video, so there is no gap to close.");
    anyhow::ensure!(!project.tracks[row].locked, "Track \"{}\" is locked. Unlock it first.", project.tracks[row].name);
    Ok((row, item))
}

/// Narration: the voices of a track where one runs over a place that the edit touches. It was not made for that clip,
/// so nothing of it may go away or move. A tenth of a second more than the clip, as detached sound can have, is not that.
fn narration(project: &Project, places: &[Time]) -> HashSet<String> {
    let slack = Time::from_millis(100);
    project.tracks.iter().filter(|track| track.kind == TrackKind::Audio).flat_map(|track| {
        let voices: Vec<&Item> = track.items.iter().filter(|item| !is_music(&project.media, track, item)).collect();
        let runs = voices.iter().any(|item| {
            places.iter().any(|&place| item.start.0.saturating_add(slack.0) < place.0 && place.0.saturating_add(slack.0) < item.end.0)
        });
        voices.into_iter().filter(move |_| runs).map(|item| item.id.clone())
    }).collect()
}

/// Moves clips and markers in time. Music, narration and what is bound to a clip stay out of it.
fn shift(project: &mut Project, places: &[Time], to: impl Fn(Time) -> Result<Time>) -> Result<()> {
    let narration = narration(project, places);
    let stays: Vec<Vec<bool>> = project.tracks.iter()
        .map(|track| track.items.iter().map(|item| is_music(&project.media, track, item) || item.bound_matte().is_some() || narration.contains(&item.id)).collect()).collect();
    for (track, stays) in project.tracks.iter_mut().zip(stays) {
        for (item, stay) in track.items.iter_mut().zip(stays) {
            if stay { continue; }
            let start = to(item.start)?;
            if start == item.start { continue; }
            anyhow::ensure!(!track.locked, "Track \"{}\" is locked. Unlock it first.", track.name);
            anyhow::ensure!(start >= Time::ZERO, "There is no room before the first clip.");
            let end = start.0.checked_add(item.end.0 - item.start.0).context("The timeline would be too long.")?;
            (item.start, item.end) = (start, Time(end));
        }
        track.items.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    }
    for marker in &mut project.markers {
        let next = to(marker.at)?;
        anyhow::ensure!(next >= Time::ZERO, "There is no room before the first clip.");
        marker.at = next;
    }
    Ok(())
}

fn normalise_ranges(ranges: &[(Time, Time)]) -> Vec<(Time, Time)> {
    let mut sorted: Vec<(Time, Time)> = ranges.iter().copied().filter(|&(a, b)| b > a).collect();
    sorted.sort();
    let mut out: Vec<(Time, Time)> = Vec::new();
    for (a, b) in sorted {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

fn cut(project: &mut Project, ranges: &[(Time, Time)]) -> Result<()> {
    anyhow::ensure!(!ranges.is_empty(), "Select a clip first.");
    let ranges = normalise_ranges(ranges);
    let Some(&(first, _)) = ranges.first() else { return Ok(()); };
    let narration = narration(project, &ranges.iter().flat_map(|&(from, to)| [from, to]).collect::<Vec<_>>());
    if let Some(track) = project.tracks.iter().find(|track| track.locked && track.items.iter().any(|item| item.end > first && !narration.contains(&item.id))) {
        anyhow::bail!("Track \"{}\" is locked. Unlock it first.", track.name);
    }
    cut_around(project, &ranges, &narration);
    Ok(())
}

fn look_of(item: &Item) -> Option<&Look> {
    match &item.content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

fn look_mut(item: &mut Item) -> Option<&mut Look> {
    match &mut item.content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

fn is_fragment(id: &str, base: &str, before_ids: &HashSet<&str>) -> bool {
    if id == base { return true; }
    if before_ids.contains(id) { return false; }
    id.strip_prefix(base)
        .and_then(|rest| rest.strip_prefix('~'))
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

fn tail_of(after: &Project, base: &str, before_ids: &HashSet<&str>) -> Option<(usize, usize)> {
    after.tracks.iter().enumerate()
        .flat_map(|(row, track)| track.items.iter().enumerate().map(move |(index, item)| (row, index, item)))
        .filter(|(_, _, item)| is_fragment(&item.id, base, before_ids))
        .max_by_key(|(_, _, item)| item.end)
        .map(|(row, index, _)| (row, index))
}

/// A transition belongs to two clips that touch. Where they no longer do, each half would be a fade to black.
fn part_transitions(before: &Project, after: &mut Project) {
    let before_ids: HashSet<&str> = before.tracks.iter().flat_map(|track| &track.items).map(|item| item.id.as_str()).collect();
    for track in before.tracks.iter().filter(|track| track.kind == TrackKind::Video) {
        for left in track.items.iter().filter(|item| item.bound_matte().is_none() && look_of(item).is_some_and(|look| look.transition_out.is_some())) {
            for right in track.items.iter().filter(|item| item.id != left.id && item.bound_matte().is_none()
                && left.end == item.start && look_of(item).is_some_and(|look| look.transition_in.is_some()))
            {
                let left_after = tail_of(after, &left.id, &before_ids);
                let right_after = ops::find(after, &right.id);
                if let (Some((lr, li)), Some((rr, ri))) = (left_after, right_after)
                    && lr == rr && after.tracks[lr].items[li].end == after.tracks[rr].items[ri].start
                {
                    continue;
                }
                if let Some((row, index)) = left_after && !after.tracks[row].locked
                    && let Some(look) = look_mut(&mut after.tracks[row].items[index])
                {
                    look.transition_out = None;
                }
                if let Some((row, index)) = right_after && !after.tracks[row].locked
                    && let Some(look) = look_mut(&mut after.tracks[row].items[index])
                {
                    look.transition_in = None;
                }
            }
        }
    }
}

/// Takes clips of the main video out, with everything that belongs to that time.
pub(super) fn remove(project: &Project, ids: &[String]) -> Result<Project> {
    let ranges = ids.iter().map(|id| main_clip(project, id).map(|(_, item)| (item.start, item.end))).collect::<Result<Vec<_>>>()?;
    let mut next = project.clone();
    cut(&mut next, &ranges)?;
    part_transitions(project, &mut next);
    Ok(next)
}

/// Moves one end of a clip. What follows comes closer or makes room.
pub(super) fn trim(project: &Project, id: &str, start_edge: bool, to: Time) -> Result<Project> {
    let (row, item) = main_clip(project, id)?;
    let (start, end, frame) = (item.start, item.end, Time::of_frame(1, project.canvas.fps));
    let mut next = project.clone();
    let shorter = if start_edge { to > start } else { to < end };
    if shorter {
        let range = if start_edge { (start, to.min(end - frame)) } else { (to.max(start + frame), end) };
        if range.0 < range.1 {
            cut(&mut next, &[range])?;
            part_transitions(project, &mut next);
        }
        return Ok(next);
    }
    let wanted = if start_edge { start.0.checked_sub(to.0) } else { to.0.checked_sub(end.0) }.map(Time).context("Choose a valid time.")?;
    if wanted == Time::ZERO { return Ok(next); }
    // Probe how much footage is available on this clip alone so huge `to` values never overflow distant clips.
    let gained = {
        let mut probe = project.clone();
        let probe_by = wanted.0.min(i64::MAX - end.0);
        let op = if start_edge {
            let (_, index) = ops::find(&probe, id).context("That clip is no longer on the timeline.")?;
            let clip = &mut probe.tracks[row].items[index];
            clip.start = Time(start.0 + probe_by);
            clip.end = Time(end.0 + probe_by);
            Op::TrimStart { item: id.into(), start }
        } else {
            Op::TrimEnd { item: id.into(), end: Time(end.0 + probe_by) }
        };
        ops::apply(&mut probe, &op)?;
        let (r, index) = ops::find(&probe, id).context("That clip is no longer on the timeline.")?;
        let item = &probe.tracks[r].items[index];
        (item.end - item.start) - (end - start)
    };
    anyhow::ensure!(gained > Time::ZERO, "There is no more footage at this end of the clip.");
    let edge = if start_edge { start } else { end };
    shift(&mut next, &[edge], |time| {
        if time >= edge { time.0.checked_add(gained.0).map(Time).context("The timeline would be too long.") } else { Ok(time) }
    })?;
    let op = if start_edge {
        Op::TrimStart { item: id.into(), start }
    } else {
        Op::TrimEnd { item: id.into(), end: Time(end.0.checked_add(gained.0).context("The timeline would be too long.")?) }
    };
    ops::apply(&mut next, &op)?;
    part_transitions(project, &mut next);
    Ok(next)
}

/// Puts a clip of the main video before another one, or at the end.
pub(super) fn reorder(project: &Project, id: &str, before: Option<&str>) -> Result<Project> {
    let (row, item) = main_clip(project, id)?;
    let (start, end) = (item.start, item.end);
    let length = end - start;
    let target = match before {
        Some(other) => project.tracks[row].items.iter().find(|item| item.id == other && is_picture(item)).context("The clip it should go before is gone.")?.start,
        None => project.tracks[row].items.iter().filter(|item| is_picture(item)).map(|item| item.end).max().unwrap_or(end),
    };
    let mut next = project.clone();
    if start <= target && target <= end { return Ok(next); }
    let dest = if target < start { target } else { target - length };
    shift(&mut next, &[start, end, target], |time| {
        if start <= time && time < end { dest.0.checked_add(time.0 - start.0).map(Time).context("The timeline would be too long.") }
        else if target <= time && time < start { time.0.checked_add(length.0).map(Time).context("The timeline would be too long.") }
        else if end <= time && time < target { time.0.checked_sub(length.0).map(Time).context("There is no room before the first clip.") }
        else { Ok(time) }
    })?;
    part_transitions(project, &mut next);
    Ok(next)
}

/// Above every picture, and still under the titles and captions that lie above those.
pub(super) fn overlay_index(project: &Project) -> usize {
    project.tracks.iter().position(|track| track.kind == TrackKind::Video && track.items.iter().any(is_picture))
        .unwrap_or_else(|| {
            project.tracks.iter()
                .position(|track| track.kind == TrackKind::Audio || (track.kind == TrackKind::Video && !is_title_track(track)))
                .unwrap_or(project.tracks.len())
        })
}

/// The track for a picture over the main video, under titles and captions.
fn overlay_row(project: &mut Project, from: Time, to: Time) -> Result<String> {
    let top = overlay_index(project);
    let main = main_row(project).unwrap_or(top);
    let free = project.tracks[top..main.max(top)].iter().rev().find(|track| track.kind == TrackKind::Video
        && track.visible && !track.locked && !is_title_track(track)
        && !track.items.iter().any(|item| item.start < to && from < item.end));
    if let Some(track) = free { return Ok(track.id.clone()); }
    let id = (1..).map(|n| format!("overlay-{n}")).find(|id| project.tracks.iter().all(|track| &track.id != id)).expect("free track id");
    ops::apply(project, &Op::AddTrack { id: id.clone(), name: "Overlay".into(), kind: TrackKind::Video, index: top })?;
    Ok(id)
}

/// Lifts a clip off the main video, to show over what follows it.
pub(super) fn lift(project: &Project, id: &str) -> Result<Project> {
    let (row, item) = main_clip(project, id)?;
    let (start, end) = (item.start, item.end);
    let length = end - start;
    let limit = Time(end.0.saturating_add(length.0));
    anyhow::ensure!(
        project.tracks[row].visible
            && project.tracks[row].items.iter().any(|other| other.id != id && is_picture(other) && !other.hidden && other.start >= end && other.start < limit),
        "There is no clip after this one to show it over."
    );
    let mut next = project.clone();
    let track = overlay_row(&mut next, start, limit)?;
    ops::apply(&mut next, &Op::Move { item: id.into(), start, to_track: Some(track) })?;
    shift(&mut next, &[start, end], |time| if time >= end { Ok(time - length) } else { Ok(time) })?;
    part_transitions(project, &mut next);
    Ok(next)
}

/// Puts a file on the timeline. A picture where the main video already shows something goes over it, without its sound.
/// Everything else goes where the window puts it. Says whether it went over the video.
pub(super) fn place(project: &mut Project, id: &str, media: plastic_core::model::Media, at: Time, fps: u32) -> Result<(Option<String>, bool)> {
    let (mut content, len) = match media.kind {
        MediaKind::Audio { .. } => return Ok((browser::place_browser_media(project, id, media, at, fps)?, false)),
        MediaKind::Video { duration, has_audio, .. } => (
            Content::Video {
                audio_source: None, media: id.into(), src_in: Time::ZERO,
                audio: has_audio.then_some(Gain::UNITY), look: Default::default(), speed: Default::default(),
            },
            duration,
        ),
        MediaKind::Image { .. } => (Content::Image { media: id.into(), look: Default::default() }, Time::from_millis(5000)),
        MediaKind::Code { .. } => (Content::Code { media: id.into(), src_in: Time::ZERO, look: Default::default() }, Time::from_millis(5000)),
    };
    let end = Time(at.0.checked_add(len.max(Time::of_frame(1, fps)).0).context("The timeline would be too long.")?);
    let over = project.tracks.iter().any(|track| covers(track, at, end));
    let track = if over {
        overlay_row(project, at, end)?
    } else if let Some(row) = main_row(project) {
        anyhow::ensure!(!project.tracks[row].locked, "Track \"{}\" is locked. Unlock it first.", project.tracks[row].name);
        project.tracks[row].id.clone()
    } else if let Some(track) = project.tracks.iter().rev().find(|t| t.kind == TrackKind::Video && !t.locked && !is_title_track(t)) {
        track.id.clone()
    } else {
        let tid = (1..).map(|n| format!("video-{n}")).find(|tid| project.tracks.iter().all(|t| &t.id != tid)).expect("free track id");
        let index = overlay_index(project);
        ops::apply(project, &Op::AddTrack { id: tid.clone(), name: "Video".into(), kind: TrackKind::Video, index })?;
        tid
    };
    if over && let Content::Video { audio: Some(gain), .. } = &mut content { gain.muted = Some(true); }
    let item = Item { id: String::new(), name: media.name, start: at, end, content, hidden: false, z_index: 0., unsupported: Default::default() };
    let selected = ops::apply(project, &Op::Insert { track, item: Box::new(item) })?;
    Ok((selected, over))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Media, MediaKind, TextStyle};

    const S: i64 = 705_600_000;

    /// Three clips of 4 s from a 20 s file, each from its 2nd second on. A caption over each, a title over the second, music under all.
    fn project() -> Project {
        let clip = |id: &str, at: i64| json!({"id": id, "name": id, "type": "video", "media": "m", "src_in": 2 * S, "start": at * S, "end": (at + 4) * S, "audio": {"volume": 100}, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}});
        let caption = |id: &str, at: i64| json!({"id": id, "name": id, "type": "caption", "text": id, "style": {"preset": "classic", "highlight": ""}, "words": [], "start": (at + 1) * S, "end": (at + 2) * S});
        serde_json::from_value(json!({"id": "p", "name": "p", "canvas": {"width": 64, "height": 64, "fps": 30, "sample_rate": 48000},
            "media": {
                "m": {"type": "video", "name": "M", "path": "m.mp4", "duration": 20 * S, "width": 64, "height": 64, "has_audio": true},
                "song": {"type": "audio", "name": "song", "path": "s.m4a", "duration": 60 * S}
            },
            "markers": [{"id": "mk", "at": 9 * S, "name": "third"}],
            "tracks": [
                {"id": "t", "name": "Titles", "kind": "video", "visible": true, "muted": false, "items": [
                    {"id": "title", "name": "title", "type": "text", "text": "Hi", "style": TextStyle::default(), "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}, "start": 4 * S, "end": 5 * S}]},
                {"id": "cap", "name": "Captions", "kind": "caption", "visible": true, "muted": false, "items": [caption("c1", 0), caption("c2", 4), caption("c3", 8)]},
                {"id": "v", "name": "Video", "kind": "video", "visible": true, "muted": false, "items": [clip("a", 0), clip("b", 4), clip("c", 8)]},
                {"id": "mu", "name": "Music", "kind": "audio", "visible": true, "muted": false, "items": [
                    {"id": "song", "name": "song", "type": "audio", "media": "song", "src_in": 0, "gain": {"volume": 25}, "start": 0, "end": 12 * S}]}
            ]})).unwrap()
    }

    fn at(project: &Project, id: &str) -> (f64, f64) {
        let (row, index) = ops::find(project, id).unwrap();
        let item = &project.tracks[row].items[index];
        (item.start.secs(), item.end.secs())
    }

    #[test]
    fn a_clip_goes_between_others_with_its_caption() {
        let p = project();
        let next = reorder(&p, "c", Some("b")).unwrap();
        assert_eq!([at(&next, "a"), at(&next, "c"), at(&next, "b")], [(0., 4.), (4., 8.), (8., 12.)]);
        assert_eq!([at(&next, "c3"), at(&next, "c2"), at(&next, "song")], [(5., 6.), (9., 10.), (0., 12.)]);
        assert_eq!(at(&next, "title"), (8., 9.));
        assert_eq!(next.markers[0].at.secs(), 5.0);
        let last = reorder(&p, "a", None).unwrap();
        assert_eq!([at(&last, "b"), at(&last, "c"), at(&last, "a"), at(&last, "c1")], [(0., 4.), (4., 8.), (8., 12.), (9., 10.)]);
        assert_eq!(reorder(&p, "b", Some("c")).unwrap(), p, "it is there already");
        assert_eq!(reorder(&p, "b", Some("b")).unwrap(), p);
        let mut locked = p.clone();
        locked.tracks[1].locked = true;
        assert!(reorder(&locked, "c", Some("b")).unwrap_err().to_string().contains("Captions"));
    }

    #[test]
    fn a_deleted_or_shorter_clip_leaves_no_gap_and_a_longer_one_makes_room() {
        let p = project();
        let next = remove(&p, &["b".into()]).unwrap();
        assert_eq!([at(&next, "a"), at(&next, "c"), at(&next, "c3"), at(&next, "song")], [(0., 4.), (4., 8.), (5., 6.), (0., 8.)]);
        assert!(ops::find(&next, "c2").is_none() && ops::find(&next, "title").is_none());

        // A title that goes on after the clip gets shorter, and stays one title.
        let mut long = p.clone();
        let (row, index) = ops::find(&long, "title").unwrap();
        (long.tracks[row].items[index].start, long.tracks[row].items[index].end) = (Time(3 * S), Time(9 * S));
        let next = remove(&long, &["b".into()]).unwrap();
        assert_eq!((next.tracks[row].items.len(), at(&next, "title")), (1, (3., 5.)));

        let end = trim(&p, "a", false, Time(3 * S)).unwrap();
        assert_eq!([at(&end, "a"), at(&end, "b"), at(&end, "c2")], [(0., 3.), (3., 7.), (4., 5.)]);
        let start = trim(&p, "b", true, Time(5 * S)).unwrap();
        assert_eq!([at(&start, "b"), at(&start, "c"), at(&start, "c3")], [(4., 7.), (7., 11.), (8., 9.)]);

        let longer = trim(&p, "a", false, Time(6 * S)).unwrap();
        assert_eq!([at(&longer, "a"), at(&longer, "b"), at(&longer, "c2"), at(&longer, "song")], [(0., 6.), (6., 10.), (7., 8.), (0., 12.)]);
        // Only 2 s come before the part that plays.
        let front = trim(&p, "b", true, Time::ZERO).unwrap();
        assert_eq!([at(&front, "a"), at(&front, "b"), at(&front, "c"), at(&front, "c2")], [(0., 4.), (4., 10.), (10., 14.), (7., 8.)]);
        assert!(trim(&front, "b", true, Time(2 * S)).unwrap_err().to_string().contains("no more footage"));
        assert_eq!(at(&trim(&p, "a", false, Time::ZERO).unwrap(), "a").1, Time::of_frame(1, 30).secs(), "one frame stays");
    }

    #[test]
    fn a_picture_over_speech_goes_above_the_video_without_its_sound() {
        let mut p = project();
        let media = p.media["m"].clone();
        let (id, over) = place(&mut p, "m", media.clone(), Time(5 * S), 30).unwrap();
        let id = id.unwrap();
        assert!(over);
        let row = ops::find(&p, &id).unwrap().0;
        assert_eq!(p.tracks.iter().map(|track| track.name.as_str()).collect::<Vec<_>>(), ["Titles", "Captions", "Overlay", "Video", "Music"]);
        assert_eq!(p.tracks[row].name, "Overlay");
        assert!(matches!(&p.tracks[row].items[0].content, Content::Video { audio: Some(gain), .. } if gain.muted == Some(true)));
        assert!(main_clip(&p, &id).is_err() && main_clip(&p, "b").is_ok());

        // A free place on the same track is used again. After the video a clip belongs to the video.
        let still = Media { name: "s".into(), path: "s.png".into(), kind: MediaKind::Image { width: 4, height: 4 } };
        let (second, _) = place(&mut p, "m", still, Time::ZERO, 30).unwrap();
        assert_eq!(ops::find(&p, &second.unwrap()).unwrap().0, row);
        let end = p.duration();
        let (last, over) = place(&mut p, "m", media, end, 30).unwrap();
        assert!(!over);
        assert_eq!(p.tracks[ops::find(&p, &last.unwrap()).unwrap().0].name, "Video");
    }

    /// A voice over all clips, and a sound that belongs to the second one.
    #[test]
    fn narration_stays_whole_and_the_sound_of_a_clip_goes_with_it() {
        let mut p = project();
        let sound = |id: &str, start: i64, end: i64| json!({"id": id, "name": id, "type": "audio", "media": "m", "src_in": 0, "gain": {"volume": 100}, "start": start * S, "end": end * S});
        for (id, items) in [("voice", vec![sound("told", 0, 10), sound("more", 10, 12)]), ("fx", vec![sound("hit", 5, 6)])] {
            p.tracks.push(serde_json::from_value(json!({"id": id, "name": id, "kind": "audio", "visible": true, "muted": false, "items": items})).unwrap());
        }
        let told = |p: &Project| [at(p, "told"), at(p, "more")];
        let same = [(0., 10.), (10., 12.)];
        let without = remove(&p, &["b".into()]).unwrap();
        assert_eq!(told(&without), same);
        assert!(ops::find(&without, "hit").is_none() && ops::find(&without, "c2").is_none());
        let moved = reorder(&p, "a", None).unwrap();
        assert_eq!((told(&moved), at(&moved, "hit"), at(&moved, "a")), (same, (1., 2.), (8., 12.)));
        assert_eq!(told(&trim(&p, "a", false, Time(3 * S)).unwrap()), same);
        assert_eq!(told(&trim(&p, "a", false, Time(6 * S)).unwrap()), same);
        assert_eq!(told(&lift(&p, "b").unwrap()), same);
        // A locked voice is no reason to refuse, because nothing happens to it.
        p.tracks.iter_mut().find(|track| track.id == "voice").unwrap().locked = true;
        assert_eq!(told(&remove(&p, &["b".into()]).unwrap()), same);
    }

    #[test]
    fn multi_delete_narration_merges_adjacent_cuts_and_handles_extreme_times() {
        let sound = |id: &str, start: i64, end: i64| json!({"id": id, "name": id, "type": "audio", "media": "m", "src_in": 0, "gain": {"volume": 100}, "start": start, "end": end});
        // Voice [2s, 6s] sits wholly inside the deleted adjacent pair a+b ([0, 8s]); the interior join at 4s must not save it.
        let mut adj = project();
        adj.tracks.push(serde_json::from_value(json!({"id": "vo", "name": "Voice", "kind": "audio", "visible": true, "muted": false, "items": [sound("inside", 2 * S, 6 * S)]})).unwrap());
        let after_adj = remove(&adj, &["a".into(), "b".into()]).unwrap();
        assert!(ops::find(&after_adj, "inside").is_none(), "voice wholly inside adjacent deleted clips must be removed");

        // Disjoint cuts ["a", "c"] ([0, 4s] and [8s, 12s]): v1 crosses 4s so the whole Voice track stays in place.
        let mut disj = project();
        disj.tracks.push(serde_json::from_value(json!({"id": "vo", "name": "Voice", "kind": "audio", "visible": true, "muted": false, "items": [sound("v1", 0, 6 * S), sound("v2", 9 * S, 11 * S)]})).unwrap());
        let after_disj = remove(&disj, &["a".into(), "c".into()]).unwrap();
        assert_eq!([at(&after_disj, "v1"), at(&after_disj, "v2")], [(0., 6.), (9., 11.)]);

        // An audio clip starting near i64::MAX must not overflow or panic in narration().
        let mut far = project();
        far.tracks.push(serde_json::from_value(json!({"id": "far", "name": "Far", "kind": "audio", "visible": true, "muted": false, "items": [sound("huge", i64::MAX - 10, i64::MAX)]})).unwrap());
        let _ = remove(&far, &["b".into()]).unwrap();
    }

    #[test]
    fn a_transition_ends_when_its_two_clips_part() {
        let mut p = project();
        let row = p.tracks.iter().position(|track| track.id == "v").unwrap();
        let fade: plastic_core::model::Transition = serde_json::from_value(json!({"preset": "dissolve"})).unwrap();
        look_mut(&mut p.tracks[row].items[0]).unwrap().transition_out = Some(fade.clone());
        look_mut(&mut p.tracks[row].items[1]).unwrap().transition_in = Some(fade.clone());
        look_mut(&mut p.tracks[row].items[0]).unwrap().transition_in = Some(fade.clone());
        let edges = |p: &Project, id: &str| {
            let (row, index) = ops::find(p, id).unwrap();
            let look = look_mut(&mut p.tracks[row].items[index].clone()).unwrap().clone();
            (look.transition_in.is_some(), look.transition_out.is_some())
        };
        let parted = reorder(&p, "c", Some("b")).unwrap();
        assert_eq!((edges(&parted, "a"), edges(&parted, "b")), ((true, false), (false, false)), "a fade of its own stays");
        let along = reorder(&p, "c", Some("a")).unwrap();
        assert_eq!((edges(&along, "a"), edges(&along, "b")), ((true, true), (true, false)));
        assert_eq!(edges(&remove(&p, &["b".into()]).unwrap(), "a"), (true, false));

        // Trim parting two touching overlay clips clears both halves while keeping the main cut's transition.
        let mut over = p.clone();
        let oclip = |id: &str, start: i64, end: i64| json!({"id": id, "name": id, "type": "video", "media": "m", "src_in": 0, "start": start * S, "end": end * S, "audio": {"volume": 100}, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}});
        over.tracks.insert(2, serde_json::from_value(json!({"id": "o", "name": "Overlay", "kind": "video", "visible": true, "muted": false, "items": [oclip("o1", 0, 4), oclip("o2", 4, 8)]})).unwrap());
        look_mut(&mut over.tracks[2].items[0]).unwrap().transition_out = Some(fade.clone());
        look_mut(&mut over.tracks[2].items[1]).unwrap().transition_in = Some(fade.clone());
        let longer = trim(&over, "a", false, Time(6 * S)).unwrap();
        assert_eq!((edges(&longer, "a"), edges(&longer, "b")), ((true, true), (true, false)));
        assert_eq!((edges(&longer, "o1"), edges(&longer, "o2")), ((false, false), (false, false)), "overlay pair parted by trim");

        // Trim shortening a clip deletes o2 and clears o1's outgoing transition.
        let mut short_over = p.clone();
        short_over.tracks.insert(2, serde_json::from_value(json!({"id": "o", "name": "Overlay", "kind": "video", "visible": true, "muted": false, "items": [oclip("o1", 0, 2), oclip("o2", 2, 4)]})).unwrap());
        look_mut(&mut short_over.tracks[2].items[0]).unwrap().transition_out = Some(fade.clone());
        look_mut(&mut short_over.tracks[2].items[1]).unwrap().transition_in = Some(fade.clone());
        let shorter = trim(&short_over, "a", false, Time(2 * S)).unwrap();
        assert!(ops::find(&shorter, "o2").is_none());
        assert_eq!(edges(&shorter, "o1"), (false, false));

        // When left is split by a cut into left + left~2, its tail left~2 still touches right (keeps transition)
        // or clears left~2's transition_out if right is deleted.
        let mut split_over = p.clone();
        let clip_d = json!({"id": "d", "name": "d", "type": "video", "media": "m", "src_in": 2 * S, "start": 12 * S, "end": 16 * S, "audio": {"volume": 100}, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}});
        split_over.tracks[row].items.push(serde_json::from_value(clip_d).unwrap());
        split_over.tracks.insert(2, serde_json::from_value(json!({"id": "o", "name": "Overlay", "kind": "video", "visible": true, "muted": false, "items": [oclip("o1", 0, 12), oclip("o2", 12, 16)]})).unwrap());
        look_mut(&mut split_over.tracks[2].items[0]).unwrap().transition_out = Some(fade.clone());
        look_mut(&mut split_over.tracks[2].items[1]).unwrap().transition_in = Some(fade);
        let kept_join = remove(&split_over, &["b".into()]).unwrap();
        assert_eq!((edges(&kept_join, "o1"), edges(&kept_join, "o1~2"), edges(&kept_join, "o2")), ((false, false), (false, true), (true, false)));
        let lost_right = remove(&split_over, &["b".into(), "d".into()]).unwrap();
        assert!(ops::find(&lost_right, "o2").is_none());
        assert_eq!((edges(&lost_right, "o1"), edges(&lost_right, "o1~2")), ((false, false), (false, false)));
    }

    #[test]
    fn a_lifted_clip_shows_over_what_follows() {
        let p = project();
        let next = lift(&p, "b").unwrap();
        assert_eq!([at(&next, "a"), at(&next, "b"), at(&next, "c")], [(0., 4.), (4., 8.), (4., 8.)]);
        assert_eq!(next.tracks[ops::find(&next, "b").unwrap().0].name, "Overlay");
        assert!(lift(&next, "b").is_err());
        // An existing overlay clip after the lifted clip shifts left, so the lifted clip must not reuse that track and overlap it.
        let mut with_overlay = project();
        with_overlay.tracks.insert(2, serde_json::from_value(json!({"id": "o", "name": "Overlay", "kind": "video", "visible": true, "muted": false, "items": [
            {"id": "ov", "name": "ov", "type": "image", "media": "m", "start": 8 * S, "end": 12 * S, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}}
        ]})).unwrap());
        let lifted = lift(&with_overlay, "b").unwrap();
        assert_ne!(ops::find(&lifted, "b").unwrap().0, ops::find(&lifted, "ov").unwrap().0, "lifted clip must not overlap shifted overlay");
        assert_eq!((at(&lifted, "b"), at(&lifted, "ov")), ((4., 8.), (4., 8.)));
        // Last clip or sole clip has nothing following it to show over.
        assert!(lift(&p, "c").unwrap_err().to_string().contains("no clip after"));
        let mut single = p.clone();
        single.tracks[2].items.truncate(1);
        assert!(lift(&single, "a").is_err());
        let mut locked = p.clone();
        locked.tracks[2].locked = true;
        assert!(lift(&locked, "b").unwrap_err().to_string().contains("\"Video\""));
    }

    #[test]
    fn trim_extends_first_clip_at_zero_and_rejects_huge_times_without_panic() {
        let p = project();
        // Clip "a" starts at 0 with 2 s of head footage (src_in = 2 s).
        let extended = trim(&p, "a", true, Time(-3 * S)).unwrap();
        assert_eq!([at(&extended, "a"), at(&extended, "b"), at(&extended, "c1")], [(0., 6.), (6., 10.), (3., 4.)]);
        assert_eq!(extended.markers[0].at.secs(), 11.0);
        // Huge `to` value probes available footage without overflowing distant clips.
        let max_end = trim(&p, "a", false, Time(i64::MAX)).unwrap();
        assert_eq!(at(&max_end, "a"), (0., 18.));
        assert_eq!(at(&max_end, "b"), (18., 22.));
    }

    #[test]
    fn place_keeps_titles_separate_and_avoids_stray_tracks_when_main_is_locked() {
        // Project with only Titles, Captions, and Music (no pictures yet).
        let mut only_titles = project();
        only_titles.tracks.remove(2); // remove Video
        let media = only_titles.media["m"].clone();
        let (id, over) = place(&mut only_titles, "m", media.clone(), Time::ZERO, 30).unwrap();
        assert!(!over);
        let row = ops::find(&only_titles, &id.unwrap()).unwrap().0;
        assert_eq!(only_titles.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Titles", "Captions", "Video", "Music"]);
        assert_eq!(row, 2, "first video goes under Titles and Captions, never inside Titles");

        // Locked main video track: placing over it creates Overlay without leaking an empty Video track.
        let mut locked = project();
        locked.tracks.retain(|t| t.id == "v");
        locked.tracks[0].locked = true;
        let still = Media { name: "s".into(), path: "s.png".into(), kind: MediaKind::Image { width: 4, height: 4 } };
        let (over_id, is_over) = place(&mut locked, "m", still, Time(S), 30).unwrap();
        assert!(is_over);
        assert!(ops::find(&locked, &over_id.unwrap()).is_some());
        assert_eq!(locked.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Overlay", "Video"]);
        // Placing after the locked main video fails cleanly and leaves no extra tracks.
        let end = locked.duration();
        assert!(place(&mut locked, "m", media.clone(), end, 30).unwrap_err().to_string().contains("\"Video\""));
        assert_eq!(locked.tracks.len(), 2);

        // An existing Titles track between Overlay and Video is never reused for overlays.
        let mut sandwiched = project();
        let (_, _) = place(&mut sandwiched, "m", media.clone(), Time(S), 30).unwrap();
        let titles = sandwiched.tracks.remove(0);
        sandwiched.tracks.insert(2, titles); // [Captions, Overlay, Titles, Video, Music]
        let (second, _) = place(&mut sandwiched, "m", media, Time(S), 30).unwrap();
        let second_row = ops::find(&sandwiched, &second.unwrap()).unwrap().0;
        assert_ne!(sandwiched.tracks[second_row].name, "Titles");
    }
}

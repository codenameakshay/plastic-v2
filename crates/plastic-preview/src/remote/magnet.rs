//! Edits with "Close gaps" on: the main video stays in one piece. A clip that is dropped between others, trimmed or
//! deleted moves what comes after it, on every track, so captions and titles stay with what they belong to. Music plays on.
//! The phone makes the same guess in Magnet.swift.

use super::*;
use plastic_core::edit::{cut_speech, is_music};
use plastic_core::model::{Content, Item, Track, TrackKind};
use plastic_core::ops::{self, Op};
use plastic_core::time::Time;

pub(super) fn is_picture(item: &Item) -> bool {
    matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Code { .. })
}

/// Pictures of a visible track that overlap a stretch of time.
fn covers(track: &Track, from: Time, to: Time) -> bool {
    track.kind == TrackKind::Video && track.visible
        && track.items.iter().any(|item| is_picture(item) && !item.hidden && item.start < to && from < item.end)
}

/// The track of the main video: the lowest one with pictures.
fn main_row(project: &Project) -> Option<usize> {
    project.tracks.iter().rposition(|track| track.kind == TrackKind::Video && track.items.iter().any(is_picture))
}

/// The clip, when nothing else would show without it.
fn main_clip<'a>(project: &'a Project, id: &str) -> Result<(usize, &'a Item)> {
    let (row, index) = ops::find(project, id).context("That clip is no longer on the timeline.")?;
    let item = &project.tracks[row].items[index];
    anyhow::ensure!(is_picture(item) && project.tracks[row].kind == TrackKind::Video
        && !project.tracks[row + 1..].iter().any(|track| covers(track, item.start, item.end)),
        "That clip lies over the video, so there is no gap to close.");
    Ok((row, item))
}

/// Moves clips and markers in time. Music and what is bound to a clip stay out of it.
fn shift(project: &mut Project, to: impl Fn(Time) -> Time) -> Result<()> {
    let music: Vec<Vec<bool>> = project.tracks.iter()
        .map(|track| track.items.iter().map(|item| is_music(&project.media, track, item) || item.bound_matte().is_some()).collect()).collect();
    for (track, music) in project.tracks.iter_mut().zip(music) {
        for (item, stays) in track.items.iter_mut().zip(music) {
            let start = to(item.start);
            if stays || start == item.start { continue; }
            anyhow::ensure!(!track.locked, "Track \"{}\" is locked. Unlock it first.", track.name);
            anyhow::ensure!(start >= Time::ZERO, "There is no room before the first clip.");
            let end = start.0.checked_add(item.end.0 - item.start.0).context("The timeline would be too long.")?;
            (item.start, item.end) = (start, Time(end));
        }
        track.items.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    }
    for marker in &mut project.markers { marker.at = to(marker.at); }
    Ok(())
}

fn cut(project: &mut Project, ranges: &[(Time, Time)]) -> Result<()> {
    let first = ranges.iter().map(|range| range.0).min().context("Select a clip first.")?;
    if let Some(track) = project.tracks.iter().find(|track| track.locked && track.items.iter().any(|item| item.end > first)) {
        anyhow::bail!("Track \"{}\" is locked. Unlock it first.", track.name);
    }
    cut_speech(project, ranges);
    Ok(())
}

/// Takes clips of the main video out, with everything that belongs to that time.
pub(super) fn remove(project: &Project, ids: &[String]) -> Result<Project> {
    let ranges = ids.iter().map(|id| main_clip(project, id).map(|(_, item)| (item.start, item.end))).collect::<Result<Vec<_>>>()?;
    let mut next = project.clone();
    cut(&mut next, &ranges)?;
    Ok(next)
}

/// Moves one end of a clip. What follows comes closer or makes room.
pub(super) fn trim(project: &Project, id: &str, start_edge: bool, to: Time) -> Result<Project> {
    let (_, item) = main_clip(project, id)?;
    let (start, end, frame) = (item.start, item.end, Time::of_frame(1, project.canvas.fps));
    let to = to.max(Time::ZERO);
    let mut next = project.clone();
    let shorter = if start_edge { to > start } else { to < end };
    if shorter {
        let range = if start_edge { (start, to.min(end - frame)) } else { (to.max(start + frame), end) };
        if range.0 < range.1 { cut(&mut next, &[range])?; }
        return Ok(next);
    }
    // How much footage there is at this end decides how far the others move.
    let grown = |by: Time| -> Result<(Project, Time)> {
        let mut next = project.clone();
        let edge = if start_edge { start } else { end };
        shift(&mut next, |time| if time >= edge { time + by } else { time })?;
        let op = if start_edge { Op::TrimStart { item: id.into(), start } } else { Op::TrimEnd { item: id.into(), end: end + by } };
        ops::apply(&mut next, &op)?;
        let (row, index) = ops::find(&next, id).context("That clip is no longer on the timeline.")?;
        let item = &next.tracks[row].items[index];
        let length = item.end - item.start;
        Ok((next, length - (end - start)))
    };
    let wanted = if start_edge { start.0.checked_sub(to.0) } else { to.0.checked_sub(end.0) }.map(Time).context("Choose a valid time.")?;
    if wanted == Time::ZERO { return Ok(next); }
    let (tried, gained) = grown(wanted)?;
    anyhow::ensure!(gained > Time::ZERO, "There is no more footage at this end of the clip.");
    if gained == wanted { return Ok(tried); }
    Ok(grown(gained)?.0)
}

/// Puts a clip of the main video before another one, or at the end.
pub(super) fn reorder(project: &Project, id: &str, before: Option<&str>) -> Result<Project> {
    let (row, item) = main_clip(project, id)?;
    let (start, end) = (item.start, item.end);
    let length = end - start;
    let target = match before {
        Some(other) => project.tracks[row].items.iter().find(|item| item.id == other).context("The clip it should go before is gone.")?.start,
        None => project.tracks[row].items.iter().filter(|item| is_picture(item)).map(|item| item.end).max().unwrap_or(end),
    };
    let mut next = project.clone();
    if start <= target && target <= end { return Ok(next); }
    let dest = if target < start { target } else { target - length };
    shift(&mut next, |time| {
        if start <= time && time < end { dest + (time - start) }
        else if target <= time && time < start { time + length }
        else if end <= time && time < target { time - length }
        else { time }
    })?;
    Ok(next)
}

/// Above every picture, and still under the titles and captions that lie above those.
pub(super) fn overlay_index(project: &Project) -> usize {
    project.tracks.iter().position(|track| track.kind == TrackKind::Video && track.items.iter().any(is_picture)).unwrap_or(0)
}

/// The track for a picture over the main video, under titles and captions.
fn overlay_row(project: &mut Project, from: Time, to: Time) -> Result<String> {
    let top = overlay_index(project);
    let main = main_row(project).unwrap_or(0);
    let free = project.tracks[top..main.max(top)].iter().rev().find(|track| track.kind == TrackKind::Video && track.visible && !track.locked
        && !track.items.iter().any(|item| item.start < to && from < item.end));
    if let Some(track) = free { return Ok(track.id.clone()); }
    let id = (1..).map(|n| format!("overlay-{n}")).find(|id| project.tracks.iter().all(|track| &track.id != id)).expect("free track id");
    ops::apply(project, &Op::AddTrack { id: id.clone(), name: "Overlay".into(), kind: TrackKind::Video, index: top })?;
    Ok(id)
}

/// Lifts a clip off the main video, to show over what follows it.
pub(super) fn lift(project: &Project, id: &str) -> Result<Project> {
    let (_, item) = main_clip(project, id)?;
    let (start, end) = (item.start, item.end);
    let mut next = project.clone();
    let track = overlay_row(&mut next, start, end)?;
    ops::apply(&mut next, &Op::Move { item: id.into(), start, to_track: Some(track) })?;
    let length = end - start;
    shift(&mut next, |time| if time >= end { time - length } else { time })?;
    Ok(next)
}

/// Puts a file on the timeline. A picture where the main video already shows something goes over it, without its sound.
/// Everything else goes where the window puts it. Says whether it went over the video.
pub(super) fn place(project: &mut Project, id: &str, media: plastic_core::model::Media, at: Time, fps: u32) -> Result<(Option<String>, bool)> {
    let main = main_row(project).map(|row| project.tracks[row].id.clone());
    let selected = browser::place_browser_media(project, id, media, at, fps)?;
    let (Some(item_id), Some(main)) = (&selected, main) else { return Ok((selected, false)) };
    let (row, index) = ops::find(project, item_id).context("The clip was not added.")?;
    if !is_picture(&project.tracks[row].items[index]) { return Ok((selected, false)); }
    // The window puts it on the first video track, which can be the one with the titles. Off there, it counts for nothing below.
    let mut item = project.tracks[row].items.remove(index);
    let over = project.tracks.iter().any(|track| covers(track, item.start, item.end));
    let track = if over { overlay_row(project, item.start, item.end)? } else { main };
    if over && let Content::Video { audio: Some(gain), .. } = &mut item.content { gain.muted = Some(true); }
    let track = project.tracks.iter_mut().find(|other| other.id == track).context("The track is gone.")?;
    anyhow::ensure!(!track.locked, "Track \"{}\" is locked. Unlock it first.", track.name);
    track.items.push(item);
    track.items.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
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
        assert!(ops::find(&next, "c2").is_none());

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

    #[test]
    fn a_lifted_clip_shows_over_what_follows() {
        let next = lift(&project(), "b").unwrap();
        assert_eq!([at(&next, "a"), at(&next, "b"), at(&next, "c")], [(0., 4.), (4., 8.), (4., 8.)]);
        assert_eq!(next.tracks[ops::find(&next, "b").unwrap().0].name, "Overlay");
        assert!(lift(&next, "b").is_err());
    }
}

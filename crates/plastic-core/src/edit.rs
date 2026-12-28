use crate::model::{Content, Gain, Item, Project, Track, TrackKind, Word};
use crate::time::Time;
use std::collections::{HashMap, HashSet};

/// Removes the timeline ranges `cuts` from every track and closes the gaps (a ripple delete).
pub fn ripple_delete(p: &mut Project, cuts: &[(Time, Time)]) {
    ripple(p, &normalise(cuts), &HashSet::new(), |_, _, _| false);
}

/// A ripple delete of words that were said. Music under the cut, and titles and silent pictures over it, play on and end earlier,
/// because a jump in them is what people notice first. Markers stay with what they mark.
pub fn cut_speech(p: &mut Project, cuts: &[(Time, Time)]) {
    cut_around(p, cuts, &HashSet::new());
}

/// The same, but the clips in `untouched` stay as they are and where they are.
pub fn cut_around(p: &mut Project, cuts: &[(Time, Time)], untouched: &HashSet<String>) {
    let cuts = normalise(cuts);
    let over = overlays(p);
    ripple(p, &cuts, untouched, |media, track, item| {
        (over.contains(&item.id) || plays_on(media, track, item)) && map_norm(&cuts, item.start) < map_norm(&cuts, item.end)
    });
    for marker in &mut p.markers {
        marker.at = map_norm(&cuts, marker.at);
    }
}

/// Titles, and pictures without sound that lie over other pictures.
fn overlays(p: &Project) -> HashSet<String> {
    let picture = |item: &Item| matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Code { .. });
    let silent = |item: &Item| match &item.content {
        Content::Video { audio, speed, .. } => audio.as_ref().is_none_or(|gain| gain.muted == Some(true))
            && !speed.reverse && speed.constant(&item.id).is_ok(),
        Content::Image { .. } | Content::Code { .. } => true,
        _ => false,
    };
    p.tracks.iter().enumerate().filter(|(_, track)| track.kind == TrackKind::Video).flat_map(|(row, track)| {
        track.items.iter().filter(move |item| matches!(item.content, Content::Text { .. }) || picture(item) && silent(item)
            && p.tracks[row + 1..].iter().any(|under| under.kind == TrackKind::Video && under.visible
                && under.items.iter().any(|other| picture(other) && !other.hidden && other.start < item.end && item.start < other.end)))
            .map(|item| item.id.clone())
    }).collect()
}

/// A song or a bed under the video, as opposed to a voice or an effect.
pub fn is_music(media_lib: &std::collections::BTreeMap<String, crate::model::Media>, track: &Track, item: &Item) -> bool {
    let Content::Audio { media, .. } = &item.content else { return false };
    let media_name = media_lib.get(media).map_or("", |m| m.name.as_str());
    track.kind == TrackKind::Audio
        && has_role(&[&track.id, &track.name], &["music", "bgm", "bed"])
        && !has_role(&[&item.name, media, media_name], &["voice", "voiceover", "dialogue", "dialog", "narration", "speech", "sfx"])
        && !item.unsupported.contains_key("voiceoverText")
}

/// Music that can lose time at its end. Volume and filter keys belong to moments of the timeline, so a clip with keys is cut.
fn plays_on(media: &std::collections::BTreeMap<String, crate::model::Media>, track: &Track, item: &Item) -> bool {
    let Content::Audio { gain, speed, .. } = &item.content else { return false };
    is_music(media, track, item)
        && gain.fx.volume_keyframes.is_none() && gain.fx.low_pass_keyframes.is_none()
        && !speed.reverse && speed.constant(&item.id).is_ok()
}

/// Whether one word of a name is a role, for example the track "Background music".
pub fn has_role(names: &[&str], roles: &[&str]) -> bool {
    names.iter().flat_map(|name| name.split(|c: char| !c.is_alphanumeric()))
        .any(|word| roles.iter().any(|role| word.eq_ignore_ascii_case(role)))
}

fn ripple(
    p: &mut Project,
    cuts: &[(Time, Time)],
    untouched: &HashSet<String>,
    whole: impl Fn(&std::collections::BTreeMap<String, crate::model::Media>, &Track, &Item) -> bool,
) {
    let mut used_ids: HashSet<String> = crate::matte::reserved_item_ids(p).map(str::to_owned).collect();
    let mut fragments = HashMap::new();
    let media = &p.media;
    for track in &mut p.tracks {
        track.items = track.items.iter().flat_map(|item| {
            if item.bound_matte().is_some() || untouched.contains(&item.id) { return vec![item.clone()]; }
            if whole(media, track, item) {
                let (start, end) = (map_norm(cuts, item.start), map_norm(cuts, item.end));
                // Its own beginning, for as long as there is room.
                return part(item, &[], 0, item.start, item.start + (end - start), true).map(|part| Item { start, end, ..part }).into_iter().collect();
            }
            let parts = cut_item(item, cuts, &mut used_ids);
            if parts.len() > 1 && matches!(item.content, Content::Video { .. }) {
                fragments.insert(item.id.clone(), parts.iter().skip(1).map(|part| part.id.clone()).collect());
            }
            parts
        }).collect();
        track.items.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    }
    crate::matte::add_fragment_bindings(p, &fragments);
    crate::pin::follow_fragments(p, &fragments);
}

/// Where timeline time `t` lands after `cuts` are removed. A time inside a cut maps to that cut's start.
pub fn map_time(cuts: &[(Time, Time)], t: Time) -> Time {
    map_norm(&normalise(cuts), t)
}

fn normalise(cuts: &[(Time, Time)]) -> Vec<(Time, Time)> {
    let mut sorted: Vec<(Time, Time)> = cuts.iter().copied().filter(|&(a, b)| b > a).collect();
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

fn map_norm(cuts: &[(Time, Time)], t: Time) -> Time {
    let t = cuts.iter().find(|&&(a, b)| a <= t && t < b).map_or(t, |&(a, _)| a);
    let removed = cuts.iter().filter(|&&(_, b)| b <= t).fold(Time::ZERO, |acc, &(a, b)| acc + (b - a));
    t - removed
}

fn cut_item(item: &Item, cuts: &[(Time, Time)], used_ids: &mut HashSet<String>) -> Vec<Item> {
    let mut parts = Vec::new();
    let mut cursor = item.start;
    for &(a, b) in cuts {
        if b <= item.start || a >= item.end {
            continue;
        }
        if a > cursor {
            parts.push((cursor, a));
        }
        cursor = cursor.max(b);
    }
    if cursor < item.end {
        parts.push((cursor, item.end));
    }
    let n = parts.len();
    parts
        .iter()
        .enumerate()
        .filter_map(|(k, &(a, b))| part(item, cuts, k, a, b, k + 1 == n))
        .enumerate()
        .map(|(k, mut part)| {
            if k > 0 {
                let mut suffix = k + 1;
                loop {
                    let candidate = format!("{}~{suffix}", item.id);
                    if used_ids.insert(candidate.clone()) {
                        part.id = candidate;
                        break;
                    }
                    suffix += 1;
                }
            }
            part
        })
        .collect()
}

fn part(item: &Item, cuts: &[(Time, Time)], k: usize, a: Time, b: Time, last: bool) -> Option<Item> {
    if a == item.start && b == item.end {
        // Only its place changes. Building it again could lose what the parts below do not know.
        return Some(Item { start: map_norm(cuts, a), end: map_norm(cuts, b), ..item.clone() });
    }
    let first = k == 0;
    let d = a - item.start;
    let len = b - a;
    let scaled = |speed: &crate::model::Speed| speed.source_offset(if speed.reverse { item.end - b } else { d });
    let source_window = |src_in: Time, speed: crate::model::Speed| {
        let Some(end) = speed.source_end else { return (src_in + scaled(&speed), speed) };
        let at = |t: Time| {
            let elapsed = speed.source_offset(t - item.start);
            (if speed.reverse { end - elapsed } else { src_in + elapsed }).clamp(src_in.min(end), src_in.max(end))
        };
        let (new_in, new_end) = if speed.reverse { (at(b), at(a)) } else { (at(a), at(b)) };
        (new_in, crate::model::Speed { source_end: Some(new_end), ..speed.window(d, len) })
    };
    let mut content = match &item.content {
        Content::Video { media, src_in, audio, audio_source, look, speed } => {
            let (src_in, speed) = source_window(*src_in, *speed);
            Content::Video {
                media: media.clone(),
                src_in,
                audio: audio.as_ref().map(|g| fades(g.window(d, len), first, last)),
                audio_source: audio_source.clone(),
                look: look.clone(),
                speed,
            }
        },
        Content::Code { media, src_in, look } => {
            Content::Code { media: media.clone(), src_in: *src_in + d, look: look.clone() }
        }
        Content::Image { .. } | Content::Text { .. } | Content::Adjustment { .. } | Content::LayoutSwitch { .. }
        | Content::LayoutZoom { .. } | Content::Shader(_) => item.content.clone(),
        Content::Audio { media, src_in, gain, speed } => {
            let (src_in, speed) = source_window(*src_in, *speed);
            Content::Audio { media: media.clone(), src_in, gain: fades(gain.window(d, len), first, last), speed }
        }
        Content::Caption { text, style, words } if words.is_empty() => {
            let mut style = style.clone();
            style.clip_segments(d, len);
            Content::Caption { text: text.clone(), style, words: Vec::new() }
        }
        Content::Caption { style, words, .. } => {
            let kept: Vec<Word> = words
                .iter()
                // Speech recognition can give a word no length. It is still said, and it belongs where it is.
                .filter(|w| if w.start == w.end {
                    w.start >= d && (w.start < d + len || (b == item.end && w.start == d + len))
                } else {
                    w.start < w.end && w.start < d + len && w.end > d
                })
                .map(|w| Word {
                    text: w.text.clone(),
                    start: (w.start - d).max(Time::ZERO).min(len),
                    end: (w.end - d).max(Time::ZERO).min(len),
                })
                .collect();
            if kept.is_empty() {
                return None;
            }
            let text = kept.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let mut style = style.clone();
            style.clip_segments(d, len);
            Content::Caption { text, style, words: kept }
        }
    };
    crate::motion::window(&mut content, d, len, first, last);
    Some(Item {
        id: item.id.clone(),
        name: item.name.clone(),
        start: map_norm(cuts, a),
        end: map_norm(cuts, b),
        content,
        hidden: item.hidden,
        z_index: item.z_index,
        unsupported: item.unsupported.clone(),
    })
}

fn fades(g: Gain, first: bool, last: bool) -> Gain {
    Gain {
        fade_in: if first { g.fade_in } else { None },
        fade_out: if last { g.fade_out } else { None },
        ..g
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Canvas, CaptionPosition, CaptionStyle, Look, Track, TrackKind};
    use std::collections::BTreeMap;

    fn word(text: &str, start: i64, end: i64) -> Word {
        Word { text: text.into(), start: Time::from_millis(start), end: Time::from_millis(end) }
    }

    #[test]
    fn a_silent_picture_over_the_video_plays_on_and_one_with_sound_is_cut() {
        let ms = Time::from_millis;
        let clip = |id: &str, start: i64, end: i64, muted: bool| Item { id: id.into(), name: id.into(), start: ms(start), end: ms(end), hidden: false, z_index: 0.0, unsupported: Default::default(),
            content: Content::Video { media: "m".into(), src_in: ms(1_000), audio: Some(Gain { muted: Some(muted), ..Gain::UNITY }), audio_source: None, look: Look::default(),
                speed: crate::model::Speed { source_end: Some(ms(1_000 + end - start)), ..Default::default() } } };
        let mut p = project();
        let track = |id: &str, items| Track { id: id.into(), name: id.into(), kind: TrackKind::Video, items, ..p.tracks[1].clone() };
        p.tracks = vec![track("over", vec![clip("silent", 2_000, 6_000, true)]), track("loud", vec![clip("heard", 2_000, 6_000, false)]), track("main", vec![clip("v", 0, 10_000, false)])];
        cut_speech(&mut p, &[(ms(3_000), ms(4_000))]);
        assert_eq!(p.tracks.iter().map(|track| track.items.len()).collect::<Vec<_>>(), [1, 2, 2]);
        let item = &p.tracks[0].items[0];
        let Content::Video { src_in, speed, .. } = &item.content else { panic!("not a video") };
        assert_eq!((item.start, item.end, *src_in, speed.source_end), (ms(2_000), ms(5_000), ms(1_000), Some(ms(4_000))));
    }

    #[test]
    fn silent_reversed_or_over_hidden_video_is_cut_and_trimmed_music_plays_on() {
        let ms = Time::from_millis;
        let video = |id: &str, start: i64, end: i64, reverse: bool, hidden: bool| Item {
            id: id.into(), name: id.into(), start: ms(start), end: ms(end), hidden, z_index: 0.0, unsupported: Default::default(),
            content: Content::Video { media: "m".into(), src_in: ms(1_000), audio: None, audio_source: None, look: Look::default(),
                speed: crate::model::Speed { reverse, source_end: Some(ms(1_000 + end - start)), ..Default::default() } },
        };
        let mut p = project();
        let base = p.tracks[0].clone();
        let track = |id: &str, visible: bool, items| Track { id: id.into(), name: id.into(), kind: TrackKind::Video, visible, items, ..base.clone() };
        // Reversed silent video (audio: None) over visible video must be cut, not treated as a play-on overlay.
        p.tracks = vec![
            track("rev", true, vec![video("r", 2_000, 6_000, true, false)]),
            track("main", true, vec![video("v", 0, 10_000, false, false)]),
        ];
        cut_speech(&mut p, &[(ms(3_000), ms(4_000))]);
        assert_eq!(p.tracks[0].items.len(), 2, "reversed silent video must be cut");

        // Silent video above a hidden clip or hidden track is the main video, so trimming its start must advance src_in.
        let mut hidden_under = project();
        hidden_under.tracks = vec![
            track("top", true, vec![video("a", 0, 6_000, false, false)]),
            track("hidden-track", false, vec![video("h1", 0, 6_000, false, false)]),
            track("hidden-item", true, vec![video("h2", 0, 6_000, false, true)]),
        ];
        cut_speech(&mut hidden_under, &[(ms(0), ms(2_000))]);
        let Content::Video { src_in, speed, .. } = &hidden_under.tracks[0].items[0].content else { panic!() };
        assert_eq!((*src_in, speed.source_end), (ms(3_000), Some(ms(7_000))), "start cut must trim start, not end");

        // Trimmed music (with explicit source_end) still plays on over a speech cut and updates source_end.
        let mut music_proj = project();
        let mut song = music_proj.tracks[1].items[0].clone();
        song.id = "song".into();
        if let Content::Audio { speed, .. } = &mut song.content {
            speed.source_end = Some(ms(15_000));
        }
        music_proj.tracks[1].name = "Music".into();
        music_proj.tracks[1].items = vec![song];
        cut_speech(&mut music_proj, &[(ms(3_000), ms(5_000))]);
        assert_eq!(music_proj.tracks[1].items.len(), 1);
        let Content::Audio { src_in, speed, .. } = &music_proj.tracks[1].items[0].content else { panic!() };
        assert_eq!((music_proj.tracks[1].items[0].start, music_proj.tracks[1].items[0].end, *src_in, speed.source_end),
            (ms(0), ms(8_000), ms(5_000), Some(ms(13_000))));
    }

    #[test]
    fn music_plays_on_under_a_speech_cut() {
        let mut p = project();
        let (at, voice) = p.tracks.iter().enumerate().find_map(|(at, track)| track.items.iter()
            .find(|item| matches!(item.content, Content::Audio { .. })).map(|item| (at, item.clone()))).unwrap();
        let ms = Time::from_millis;
        let mut song = Item { id: "song".into(), name: "calm".into(), start: ms(0), end: ms(20_000), ..voice.clone() };
        if let Content::Audio { media, src_in, .. } = &mut song.content { (*media, *src_in) = ("calm".into(), ms(500)); }
        let mut keyed = Item { id: "keyed".into(), ..song.clone() };
        if let Content::Audio { gain, .. } = &mut keyed.content {
            let key = |time, value| crate::model::Keyframe { time, value, ease: None };
            gain.fx.volume_keyframes = crate::fx::Keys::new(&[key(ms(0), 100.), key(ms(9_000), 20.)]).ok();
        }
        let mut music = Track { id: "m".into(), name: "Background music".into(), items: vec![song.clone(), keyed], ..p.tracks[at].clone() };
        music.kind = TrackKind::Audio;
        p.tracks.push(music);
        p.markers = [2_000, 8_000].map(|at| crate::model::Marker { id: at.to_string(), at: ms(at), name: String::new() }).into();
        let cuts = [(ms(3_000), ms(5_000)), (ms(6_000), ms(7_000))];

        let mut speech = p.clone();
        cut_speech(&mut speech, &cuts);
        let items = &speech.tracks.last().unwrap().items;
        assert_eq!(items.iter().filter(|item| item.id.starts_with("song")).collect::<Vec<_>>(), [&Item { end: ms(17_000), ..song }]);
        assert_eq!(items.iter().filter(|item| item.id.starts_with("keyed")).count(), 3, "keys belong to moments, so this one is cut");
        assert_eq!(speech.markers.iter().map(|marker| marker.at).collect::<Vec<_>>(), [ms(2_000), ms(5_000)]);

        ripple_delete(&mut p, &cuts);
        assert_eq!(p.tracks.last().unwrap().items.iter().filter(|item| item.id.starts_with("song")).count(), 3, "a plain ripple delete keeps its meaning");
        assert_eq!(p.tracks[at].items, speech.tracks[at].items);
    }

    #[test]
    fn title_plays_on_over_speech_cut_and_untouched_stays_put() {
        let ms = Time::from_millis;
        let anim = crate::model::TextAnimation { preset: "fade".into(), time: 0.0, delay: 0.0, duration: Some(0.3), extras: Default::default() };
        let mut style = crate::model::TextStyle::default();
        style.animation = Some(anim.clone());
        style.animation_out = Some(Box::new(anim));
        let title = |id: &str, start: i64, end: i64| Item {
            id: id.into(), name: id.into(), start: ms(start), end: ms(end), hidden: false, z_index: 0.0, unsupported: Default::default(),
            content: Content::Text { text: id.into(), style: style.clone(), look: Look::default() },
        };
        let mut p = project();
        p.tracks.insert(0, Track {
            id: "titles".into(), name: "Titles".into(), kind: TrackKind::Video,
            items: vec![title("spanning", 2_000, 8_000), title("only_cut", 3_000, 5_000)],
            ..p.tracks[0].clone()
        });

        // cut_speech keeps a spanning title in one piece with both animations and removes a title wholly inside the cut.
        let mut speech = p.clone();
        cut_speech(&mut speech, &[(ms(3_000), ms(5_000))]);
        assert_eq!(spans(&speech.tracks[0].items), vec![("spanning", ms(2_000), ms(6_000))]);
        let Content::Text { style: kept_style, .. } = &speech.tracks[0].items[0].content else { panic!() };
        assert!(kept_style.animation.is_some() && kept_style.animation_out.is_some());

        // cut_around leaves items in `untouched` in place and unchanged.
        let mut around = p.clone();
        let untouched = HashSet::from([String::from("a")]);
        cut_around(&mut around, &[(ms(3_000), ms(5_000))], &untouched);
        assert_eq!(spans(&around.tracks[2].items), vec![("a", ms(0), ms(10_000))]);
        assert_eq!(spans(&around.tracks[1].items), vec![("v", ms(0), ms(3_000)), ("v~2", ms(3_000), ms(8_000))]);

        // Plain ripple_delete still splits titles as before.
        let mut plain = p;
        ripple_delete(&mut plain, &[(ms(3_000), ms(5_000))]);
        assert_eq!(spans(&plain.tracks[0].items), vec![("spanning", ms(2_000), ms(3_000)), ("spanning~2", ms(3_000), ms(6_000))]);
    }

    #[test]
    fn a_cut_keeps_words_without_length_and_leaves_other_captions_alone() {
        let mut p = project();
        let track = p.tracks.iter().position(|track| track.items.iter().any(|item| matches!(item.content, Content::Caption { .. }))).unwrap();
        let mut item = p.tracks[track].items[0].clone();
        let Content::Caption { style, .. } = &item.content else { panic!("expected a caption") };
        let words = vec![word("the", 0, 400), word("desk", 400, 400), word("that", 400, 800)];
        item.content = Content::Caption { text: "the desk that".into(), style: style.clone(), words };
        (item.start, item.end) = (Time::from_millis(2000), Time::from_millis(2800));
        let mut later = item.clone();
        later.id = "later".into();
        (later.start, later.end) = (Time::from_millis(4000), Time::from_millis(4800));
        p.tracks[track].items = vec![item, later.clone()];
        ripple_delete(&mut p, &[(Time::from_millis(2600), Time::from_millis(3000))]);
        let text = |item: &Item| match &item.content { Content::Caption { text, .. } => text.clone(), _ => String::new() };
        assert_eq!(text(&p.tracks[track].items[0]), "the desk that");
        let moved = &p.tracks[track].items[1];
        assert_eq!((moved.start, &moved.content), (Time::from_millis(3600), &later.content));
    }

    #[test]
    fn cut_speech_at_song_edges_and_offset_keeps_src_in_and_removes_fully_cut_song() {
        let mut p = project();
        let ms = Time::from_millis;
        let voice = p.tracks[1].items[0].clone();
        let mut song = Item { id: "song".into(), name: "calm".into(), start: ms(0), end: ms(20_000), ..voice.clone() };
        if let Content::Audio { media, src_in, .. } = &mut song.content { (*media, *src_in) = ("calm".into(), ms(500)); }
        let mut offset = Item { id: "offset".into(), name: "bed".into(), start: ms(5_000), end: ms(20_000), ..song.clone() };
        let mut music = Track { id: "m".into(), name: "Music".into(), items: vec![song.clone()], ..p.tracks[1].clone() };
        music.kind = TrackKind::Audio;
        p.tracks.push(music);

        // Cut at the very start of the song: keeps src_in and fades, loses 2s at the end.
        let mut at_start = p.clone();
        cut_speech(&mut at_start, &[(ms(0), ms(2_000))]);
        assert_eq!(at_start.tracks.last().unwrap().items, [Item { start: ms(0), end: ms(18_000), ..song.clone() }]);

        // Cut at the very end of the song: keeps src_in and fades, ends earlier.
        let mut at_end = p.clone();
        cut_speech(&mut at_end, &[(ms(18_000), ms(20_000))]);
        assert_eq!(at_end.tracks.last().unwrap().items, [Item { start: ms(0), end: ms(18_000), ..song.clone() }]);

        // Song with an offset whose start is overlapped by a speech cut: starts at the join from src_in.
        let mut with_offset = p.clone();
        with_offset.tracks.last_mut().unwrap().items = vec![offset.clone()];
        cut_speech(&mut with_offset, &[(ms(3_000), ms(7_000))]);
        offset.start = ms(3_000);
        offset.end = ms(16_000);
        assert_eq!(with_offset.tracks.last().unwrap().items, [offset]);

        // A cut that spans the whole song removes it instead of leaving a zero-length clip.
        let mut covered = p.clone();
        cut_speech(&mut covered, &[(ms(0), ms(20_000))]);
        assert!(covered.tracks.last().unwrap().items.is_empty());
    }

    #[test]
    fn zero_length_words_at_caption_end_and_cut_edges_are_never_lost_or_duplicated() {
        let mut p = project();
        let ms = Time::from_millis;
        let Content::Caption { style, .. } = p.tracks[2].items[0].content.clone() else { panic!() };
        p.tracks[2].items[0].start = ms(2_000);
        p.tracks[2].items[0].end = ms(2_800);
        p.tracks[2].items[0].content = Content::Caption {
            text: "start cut_in cut_out end bad".into(),
            style,
            words: vec![
                word("start", 0, 0),
                word("a", 0, 300),
                word("cut_in", 300, 300),
                word("cut_out", 500, 500),
                word("b", 500, 800),
                word("end", 800, 800),
                word("bad", 700, 600),
            ],
        };
        // Cut [2300, 2500): cut_in at 300 is inside [300, 500) so removed; cut_out at 500 is in part 2 once; end at 800 is kept!
        ripple_delete(&mut p, &[(ms(2_300), ms(2_500))]);
        let texts: Vec<Vec<String>> = p.tracks[2].items.iter().map(|it| match &it.content {
            Content::Caption { words, .. } => words.iter().map(|w| w.text.clone()).collect(),
            _ => vec![],
        }).collect();
        assert_eq!(texts, vec![vec!["start", "a"], vec!["cut_out", "b", "end"]]);
    }

    fn project() -> Project {
        let style = CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Bottom), transform: None, opacity: 1.0, segments: vec![], highlight: "#FFFFFF".into(), overrides: Default::default() };
        Project {
            id: "p".into(),
            name: "P".into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(),
            tracks: vec![
                Track {
                    unsupported: Default::default(),
                    id: "tv".into(),
                    name: "Video".into(),
                    kind: TrackKind::Video,
                    visible: true,
                    muted: false,
                    items: vec![Item {
                        id: "v".into(),
                        name: "v".into(),
                        start: Time::from_millis(0),
                        end: Time::from_millis(10_000),
                        content: Content::Video {
                            audio_source: None,
                            media: "m".into(),
                            src_in: Time::from_millis(100_000),
                            audio: None,
                            look: Look::default(), speed: Default::default(), },
                        unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }], locked: Default::default(), solo: Default::default(), },
                Track {
                    unsupported: Default::default(),
                    id: "ta".into(),
                    name: "Audio".into(),
                    kind: TrackKind::Audio,
                    visible: true,
                    muted: false,
                    items: vec![Item {
                        id: "a".into(),
                        name: "a".into(),
                        start: Time::from_millis(0),
                        end: Time::from_millis(10_000),
                        content: Content::Audio {
                            media: "m".into(),
                            src_in: Time::from_millis(5_000),
                            gain: Gain {
                                volume: 100,
                                muted: None,
                                fade_in: Some(Time::from_millis(1_000)),
                                fade_out: Some(Time::from_millis(1_000)), fade_in_easing: Default::default(), fade_out_easing: Default::default(), fx: Default::default(), }, speed: Default::default(), },
                        unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }], locked: Default::default(), solo: Default::default(), },
                Track {
                    unsupported: Default::default(),
                    id: "tc".into(),
                    name: "Captions".into(),
                    kind: TrackKind::Caption,
                    visible: true,
                    muted: false,
                    items: vec![Item {
                        id: "c".into(),
                        name: "c".into(),
                        start: Time::from_millis(2_000),
                        end: Time::from_millis(4_000),
                        content: Content::Caption {
                            text: "one two three".into(),
                            style,
                            words: vec![word("one", 0, 500), word("two", 600, 1_000), word("three", 1_500, 2_000)],
                        },
                        unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }], locked: Default::default(), solo: Default::default(), },
            ],
            provenance: None, markers: Default::default(), }
    }

    fn spans(items: &[Item]) -> Vec<(&str, Time, Time)> {
        items.iter().map(|i| (i.id.as_str(), i.start, i.end)).collect()
    }

    #[test]
    fn cut_middle() {
        let mut p = project();
        ripple_delete(&mut p, &[(Time::from_millis(3_000), Time::from_millis(5_000))]);

        let video = &p.tracks[0].items;
        assert_eq!(
            spans(video),
            vec![
                ("v", Time::from_millis(0), Time::from_millis(3_000)),
                ("v~2", Time::from_millis(3_000), Time::from_millis(8_000)),
            ]
        );
        assert_eq!(
            video[0].content,
            Content::Video { audio_source: None, media: "m".into(), src_in: Time::from_millis(100_000), audio: None, look: Look::default(), speed: Default::default(), }
        );
        assert_eq!(
            video[1].content,
            Content::Video { audio_source: None, media: "m".into(), src_in: Time::from_millis(105_000), audio: None, look: Look::default(), speed: Default::default(), }
        );

        let audio = &p.tracks[1].items;
        assert_eq!(
            spans(audio),
            vec![
                ("a", Time::from_millis(0), Time::from_millis(3_000)),
                ("a~2", Time::from_millis(3_000), Time::from_millis(8_000)),
            ]
        );
        assert_eq!(
            audio[0].content,
            Content::Audio {
                media: "m".into(),
                src_in: Time::from_millis(5_000),
                gain: Gain { volume: 100, fade_in: Some(Time::from_millis(1_000)), ..Gain::UNITY }, speed: Default::default(), }
        );
        assert_eq!(
            audio[1].content,
            Content::Audio {
                media: "m".into(),
                src_in: Time::from_millis(10_000),
                gain: Gain { volume: 100, fade_out: Some(Time::from_millis(1_000)), ..Gain::UNITY }, speed: Default::default(), }
        );

        let captions = &p.tracks[2].items;
        assert_eq!(spans(captions), vec![("c", Time::from_millis(2_000), Time::from_millis(3_000))]);
        match &captions[0].content {
            Content::Caption { text, words, .. } => {
                assert_eq!(text, "one two");
                let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
                assert_eq!(texts, vec!["one", "two"]);
            }
            other => panic!("expected caption, got {other:?}"),
        }
    }

    #[test]
    fn ripple_reverse_keeps_original_source_frames() {
        let mut p = project();
        let Content::Video { speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        *speed = crate::model::Speed { rate: 2.0, reverse: true, source_end: None, ..Default::default() };
        ripple_delete(&mut p, &[(Time::from_millis(3_000), Time::from_millis(5_000))]);
        let clips = &p.tracks[0].items;
        let source = |i: &Item| match i.content { Content::Video { src_in, .. } => src_in, _ => panic!() };
        assert_eq!((source(&clips[0]), source(&clips[1])), (Time::from_millis(114_000), Time::from_millis(100_000)));
    }

    #[test]
    fn ripple_keeps_explicit_source_endpoints_and_reverse_frames() {
        let mut p = project();
        p.tracks[2].visible = false;
        let Content::Video { speed, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        *speed = crate::model::Speed { rate: 2.0, reverse: true, source_end: Some(Time::from_millis(120_000)), ..Default::default() };
        ripple_delete(&mut p, &[(Time::from_millis(3_000), Time::from_millis(5_000))]);
        let layers = crate::plan::plan_at(&p, Time::from_millis(4_000));
        assert_eq!(layers[0].source, crate::plan::Source::Video { media: "m", at: Time::from_millis(108_000) - Time(706) });
    }

    #[test]
    fn keeps_a_caption_word_without_length() {
        let mut p = project();
        if let Content::Caption { words, .. } = &mut p.tracks[2].items[0].content {
            words.push(word("quick", 700, 700));
        }

        ripple_delete(&mut p, &[(Time::from_millis(3_000), Time::from_millis(5_000))]);

        match &p.tracks[2].items[0].content {
            Content::Caption { text, words, .. } => {
                assert_eq!(text, "one two quick");
                assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), vec!["one", "two", "quick"]);
            }
            other => panic!("expected caption, got {other:?}"),
        }
    }

    #[test]
    fn generated_ids_do_not_collide_with_existing_items_across_ripples() {
        let mut p = project();
        let mut existing = p.tracks[0].items[0].clone();
        existing.id = "v~2".into();
        existing.start = Time::from_millis(12_000);
        existing.end = Time::from_millis(16_000);
        p.tracks[0].items.push(existing);

        ripple_delete(&mut p, &[(Time::from_millis(3_000), Time::from_millis(5_000))]);
        assert_eq!(p.tracks[0].items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), vec!["v", "v~3", "v~2"]);

        ripple_delete(&mut p, &[(Time::from_millis(4_000), Time::from_millis(5_000))]);
        let ids: Vec<&str> = p.tracks[0].items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["v", "v~3", "v~3~2", "v~2"]);
        assert_eq!(ids.iter().copied().collect::<std::collections::BTreeSet<_>>().len(), ids.len());
    }

    #[test]
    fn first_surviving_caption_part_keeps_its_id() {
        let mut p = project();
        if let Content::Caption { text, words, .. } = &mut p.tracks[2].items[0].content {
            *text = "later".into();
            *words = vec![word("later", 1_500, 2_000)];
        }
        ripple_delete(&mut p, &[(Time::from_millis(2_500), Time::from_millis(3_000))]);
        assert_eq!(spans(&p.tracks[2].items), vec![("c", Time::from_millis(2_500), Time::from_millis(3_500))]);
        match &p.tracks[2].items[0].content {
            Content::Caption { text, words, .. } => {
                assert_eq!(text, "later");
                assert_eq!(words, &vec![word("later", 500, 1_000)]);
            }
            other => panic!("expected caption, got {other:?}"),
        }
    }

    #[test]
    fn clips_words_that_straddle_a_cut() {
        let mut p = project();
        if let Content::Caption { text, words, .. } = &mut p.tracks[2].items[0].content {
            *text = "edge".into();
            *words = vec![word("edge", 900, 1_100)];
        }

        ripple_delete(&mut p, &[(Time::from_millis(3_000), Time::from_millis(3_500))]);

        let caption = &p.tracks[2].items[0];
        assert_eq!((caption.start, caption.end), (Time::from_millis(2_000), Time::from_millis(3_000)));
        match &caption.content {
            Content::Caption { text, words, .. } => {
                assert_eq!(text, "edge");
                assert_eq!(words, &vec![word("edge", 900, 1_000)]);
            }
            other => panic!("expected caption, got {other:?}"),
        }
    }

    #[test]
    fn removes_zero_length_items_and_keeps_empty_caption_text() {
        let mut p = project();
        let mut empty_video = p.tracks[0].items[0].clone();
        empty_video.id = "empty".into();
        empty_video.start = Time::from_millis(11_000);
        empty_video.end = Time::from_millis(11_000);
        p.tracks[0].items.push(empty_video);
        if let Content::Caption { text, words, .. } = &mut p.tracks[2].items[0].content {
            *text = "plain caption".into();
            words.clear();
        }

        ripple_delete(&mut p, &[(Time::from_millis(2_500), Time::from_millis(3_500))]);

        assert!(p.tracks[0].items.iter().all(|item| item.id != "empty"));
        assert_eq!(p.tracks[2].items.len(), 2);
        for caption in &p.tracks[2].items {
            assert!(matches!(&caption.content, Content::Caption { text, words, .. } if text == "plain caption" && words.is_empty()));
        }
    }

    #[test]
    fn cut_everything() {
        let mut p = project();
        ripple_delete(&mut p, &[(Time::from_millis(0), Time::from_millis(10_000))]);
        assert!(p.tracks.iter().all(|t| t.items.is_empty()));
    }

    #[test]
    fn merge_and_map() {
        let cuts = [
            (Time::from_millis(1_000), Time::from_millis(2_000)),
            (Time::from_millis(1_500), Time::from_millis(3_000)),
            (Time::from_millis(5_000), Time::from_millis(6_000)),
        ];
        assert_eq!(map_time(&cuts, Time::from_millis(4_000)), Time::from_millis(2_000));
        assert_eq!(map_time(&cuts, Time::from_millis(1_700)), Time::from_millis(1_000));
        assert_eq!(map_time(&cuts, Time::from_millis(1_000)), Time::from_millis(1_000));
        assert_eq!(map_time(&cuts, Time::from_millis(3_000)), Time::from_millis(1_000));
        assert_eq!(map_time(&cuts, Time::from_millis(7_000)), Time::from_millis(4_000));
    }

    #[test]
    fn untouched_after_shift() {
        let mut p = project();
        ripple_delete(&mut p, &[(Time::from_millis(0), Time::from_millis(1_000))]);
        let video = &p.tracks[0].items;
        assert_eq!(spans(video), vec![("v", Time::from_millis(0), Time::from_millis(9_000))]);
        assert_eq!(
            video[0].content,
            Content::Video { audio_source: None, media: "m".into(), src_in: Time::from_millis(101_000), audio: None, look: Look::default(), speed: Default::default(), }
        );
    }
}

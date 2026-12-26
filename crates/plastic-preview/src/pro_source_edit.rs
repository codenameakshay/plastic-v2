use super::*;
use crate::x2_bindings::Command;
use anyhow::Result;
use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Project, TrackKind};
use plastic_core::ops::{self, Op};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::cmp::Reverse;

type Marks = (Option<Time>, Option<Time>);

#[derive(Default)]
pub(crate) struct SourceMarks {
    media: String,
    marks: Marks,
}

impl SourceMarks {
    pub(crate) fn proof(&self) -> Value {
        json!({"media": self.media, "in": self.marks.0.map(Time::secs), "out": self.marks.1.map(Time::secs)})
    }

    pub(crate) fn range(&self, media: &str) -> Marks {
        if self.media == media { self.marks } else { (None, None) }
    }

    pub(crate) fn reconcile(&mut self, before: &Project, after: &Project) {
        if !self.media.is_empty() && before.media.get(&self.media) != after.media.get(&self.media) {
            *self = Self::default();
        }
    }

    fn set(&mut self, media: &str, at: Time, out: bool) {
        let marks = self.range(media);
        self.media = media.into();
        self.marks = set_mark(marks, at, out);
    }
}

/// An In at or after Out clears Out, and the reverse.
fn set_mark(marks: Marks, at: Time, out: bool) -> Marks {
    if out {
        (marks.0.filter(|start| *start < at), Some(at))
    } else {
        (Some(at), marks.1.filter(|end| *end > at))
    }
}

/// With no In the clip starts at 0, with no Out it runs to its end. None when shorter than `min`.
pub(crate) fn source_range(marks: Marks, duration: Time, min: Time) -> Option<(Time, Time)> {
    let start = marks.0.unwrap_or(Time::ZERO).max(Time::ZERO);
    let end = marks.1.unwrap_or(duration).min(duration);
    (end - start >= min).then_some((start, end))
}

pub(crate) fn target_track(project: &Project, selected: Option<usize>, kind: TrackKind) -> Option<usize> {
    selected
        .filter(|n| project.tracks[*n].kind == kind)
        .or_else(|| project.tracks.iter().position(|track| track.kind == kind))
}

pub(crate) fn track_end(project: &Project, track: &str) -> Time {
    project.tracks.iter().find(|t| t.id == track)
        .and_then(|t| t.items.iter().map(|item| item.end).max()).unwrap_or(Time::ZERO)
}

/// The source range as a timeline item of the same length, still unplaced.
pub(crate) fn clip_item(id: &str, media: &Media, from: Time, to: Time) -> Option<Item> {
    let content = match media.kind {
        MediaKind::Video { has_audio, .. } => Content::Video {
            audio_source: None, media: id.into(), src_in: from,
            audio: has_audio.then_some(Gain::UNITY), look: Default::default(), speed: Default::default(),
        },
        MediaKind::Audio { .. } => Content::Audio {
            media: id.into(), src_in: from, gain: Gain::UNITY, speed: Default::default(),
        },
        _ => return None,
    };
    Some(Item {
        id: String::new(), name: media.name.clone(), start: Time::ZERO, end: to - from,
        content, hidden: false, z_index: 0., unsupported: Default::default(),
    })
}

pub(crate) fn placed(item: &Item, at: Time) -> Item {
    Item { start: at, end: at + (item.end - item.start), ..item.clone() }
}

/// Splits what crosses `at`, moves everything from `at` on to the right (last first, so nothing
/// overlaps on the way), then inserts the clip.
pub(crate) fn insert_ops(project: &Project, track: &str, at: Time, item: &Item) -> Result<Vec<Op>> {
    let len = item.end - item.start;
    let mut scratch = project.clone();
    let ti = scratch.tracks.iter().position(|t| t.id == track).ok_or_else(|| anyhow::anyhow!("no track {track}"))?;
    let crossing: Vec<String> = scratch.tracks[ti].items.iter()
        .filter(|i| i.start < at && at < i.end).map(|i| i.id.clone()).collect();
    let mut ops = Vec::new();
    for id in crossing {
        let split = Op::Split { item: id, at };
        ops::apply(&mut scratch, &split)?;
        ops.push(split);
    }
    let mut later: Vec<(Time, String)> = scratch.tracks[ti].items.iter()
        .filter(|i| i.start >= at).map(|i| (i.start, i.id.clone())).collect();
    later.sort_by_key(|(start, _)| Reverse(*start));
    ops.extend(later.into_iter().map(|(start, id)| Op::Move { item: id, start: start + len, to_track: None }));
    ops.push(Op::Insert { track: track.into(), item: Box::new(placed(item, at)) });
    Ok(ops)
}

/// Deletes what the clip covers, trims what it half covers, splits what it sits inside.
pub(crate) fn overwrite_ops(project: &Project, track: &str, at: Time, item: &Item) -> Result<Vec<Op>> {
    let end = at + (item.end - item.start);
    let min = Time::of_frame(1, project.canvas.fps);
    let mut ops = Vec::new();
    for i in project.tracks.iter().filter(|t| t.id == track).flat_map(|t| &t.items) {
        if i.end <= at || i.start >= end {
            continue;
        }
        let id = i.id.clone();
        match (i.start < at, i.end > end) {
            (false, false) => ops.push(Op::Delete { item: id }),
            (true, false) if at - i.start < min => anyhow::bail!("overwrite would leave a fragment shorter than one frame"),
            (true, false) => ops.push(Op::TrimEnd { item: id, end: at }),
            (false, true) if i.end - end < min => anyhow::bail!("overwrite would leave a fragment shorter than one frame"),
            (false, true) => ops.push(Op::TrimStart { item: id, start: end }),
            (true, true) => {
                if at - i.start < min || end - i.start <= min || i.end - end <= min {
                    anyhow::bail!("overwrite split needs more than one frame on both sides");
                }
                ops.push(Op::Split { item: id.clone(), at: end });
                ops.push(Op::TrimEnd { item: id, end: at });
            }
        }
    }
    ops.push(Op::Insert { track: track.into(), item: Box::new(placed(item, at)) });
    Ok(ops)
}

impl Preview {
    /// True when the source viewer is open and took the mark.
    pub(crate) fn source_mark(&mut self, out: bool) -> bool {
        let Some(clip) = self.source_clip() else { return false };
        self.source_marks.set(&clip.id, clip.at, out);
        true
    }

    pub(crate) fn source_edit(&mut self, command: Command) {
        let Some(clip) = self.source_clip() else {
            self.note = Some("Open a clip in the source viewer to edit from it".into());
            return;
        };
        let Some(media) = self.project.media.get(&clip.id) else { return };
        let min = Time::of_frame(1, self.fps);
        let Some((from, to)) = source_range(self.source_marks.range(&clip.id), clip.duration, min) else {
            self.note = Some("Source range is empty. Set In before Out".into());
            return;
        };
        let Some(item) = clip_item(&clip.id, media, from, to) else { return };
        let kind = item.content.track_kind();
        let selected = self.selected.as_deref().and_then(|id| ops::find(&self.project, id)).map(|(n, _)| n);
        let ops = match target_track(&self.project, selected, kind) {
            Some(n) => {
                let track = &self.project.tracks[n];
                if track.locked {
                    self.note = Some(format!("Track {} is locked", track.name));
                    return;
                }
                let at = if command == Command::Append { track_end(&self.project, &track.id) } else { self.playhead() };
                if command == Command::Overwrite {
                    overwrite_ops(&self.project, &track.id, at, &item)
                } else {
                    insert_ops(&self.project, &track.id, at, &item)
                }
            }
            None => {
                let stem = if kind == TrackKind::Audio { "audio" } else { "video" };
                let id = (1..).map(|n| format!("{stem}-{n}"))
                    .find(|id| !self.project.tracks.iter().any(|t| &t.id == id)).expect("free track id");
                let at = if command == Command::Append { Time::ZERO } else { self.playhead() };
                Ok(vec![
                    Op::AddTrack { id: id.clone(), name: stem.into(), kind, index: usize::MAX },
                    Op::Insert { track: id, item: Box::new(placed(&item, at)) },
                ])
            }
        };
        match ops {
            Ok(ops) => self.edit(Op::Batch { ops }),
            Err(error) => self.note = Some(format!("{error:#}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::u1_inspector_color::fixture;

    fn ms(n: i64) -> Time {
        Time::from_millis(n)
    }

    fn clip(id: &str, from: i64, to: i64) -> Item {
        Item {
            id: id.into(), name: id.into(), start: ms(from), end: ms(to),
            content: Content::Video {
                audio_source: None, media: "m".into(), src_in: ms(from), audio: None,
                look: Default::default(), speed: Default::default(),
            },
            hidden: false, z_index: 0., unsupported: Default::default(),
        }
    }

    fn project(items: &[(&str, i64, i64)]) -> Project {
        let mut p = fixture(json!([{"id": "v", "name": "Video", "kind": "video", "visible": true, "muted": false, "items": []}]), json!({
            "m": {"type": "video", "name": "M", "path": "m.mp4", "duration": "30s", "width": 320, "height": 180, "has_audio": false},
            "src": {"type": "video", "name": "Src", "path": "src.mp4", "duration": "30s", "width": 320, "height": 180, "has_audio": false},
        }));
        p.tracks[0].items = items.iter().map(|(id, a, b)| clip(id, *a, *b)).collect();
        p
    }

    fn layout(p: &Project) -> Vec<(i64, i64, Time)> {
        let mut rows: Vec<_> = p.tracks[0].items.iter().map(|i| {
            let Content::Video { src_in, .. } = i.content else { panic!("not video") };
            (i.start.0 / ms(1).0, i.end.0 / ms(1).0, src_in)
        }).collect();
        rows.sort_by_key(|r| r.0);
        rows
    }

    fn source() -> Item {
        let mut item = clip("", 0, 2000);
        item.content = Content::Video {
            audio_source: None, media: "src".into(), src_in: ms(500), audio: None,
            look: Default::default(), speed: Default::default(),
        };
        item
    }

    #[test]
    fn marks_clear_the_opposite_mark_when_they_cross() {
        let marks = set_mark((Some(ms(1000)), Some(ms(3000))), ms(3500), false);
        assert_eq!(marks, (Some(ms(3500)), None));
        let marks = set_mark((Some(ms(1000)), Some(ms(3000))), ms(500), true);
        assert_eq!(marks, (None, Some(ms(500))));
        let marks = set_mark((Some(ms(1000)), None), ms(2000), true);
        assert_eq!(marks, (Some(ms(1000)), Some(ms(2000))));
    }

    #[test]
    fn source_marks_do_not_leak_between_media() {
        let mut marks = SourceMarks::default();
        marks.set("first", ms(1000), false);
        assert_eq!(marks.range("second"), (None, None));
        marks.set("second", ms(2000), true);
        assert_eq!(marks.range("first"), (None, None));
        assert_eq!(marks.range("second"), (None, Some(ms(2000))));
    }

    #[test]
    fn source_marks_reconcile_only_when_the_marked_asset_changes() {
        let before = project(&[]);
        let mut marks = SourceMarks::default();
        marks.set("src", ms(1000), false);
        marks.set("src", ms(3000), true);

        let mut after = before.clone();
        after.name = "Disjoint project edit".into();
        marks.reconcile(&before, &after);
        assert_eq!(marks.range("src"), (Some(ms(1000)), Some(ms(3000))));

        after.media.get_mut("src").unwrap().path = "replacement.mp4".into();
        marks.reconcile(&before, &after);
        assert_eq!(marks.range("src"), (None, None));
    }

    #[test]
    fn source_range_defaults_to_the_whole_clip_and_rejects_empty() {
        let frame = Time::of_frame(1, 30);
        assert_eq!(source_range((None, None), ms(8000), frame), Some((ms(0), ms(8000))));
        assert_eq!(source_range((Some(ms(1000)), None), ms(8000), frame), Some((ms(1000), ms(8000))));
        assert_eq!(source_range((None, Some(ms(2500))), ms(8000), frame), Some((ms(0), ms(2500))));
        assert_eq!(source_range((Some(ms(7990)), None), ms(8000), frame), None);
    }

    #[test]
    fn target_track_prefers_the_selected_track_of_the_right_kind() {
        let mut p = fixture(json!([
            {"id": "a", "name": "A", "kind": "audio", "visible": true, "muted": false, "items": []},
            {"id": "v1", "name": "V1", "kind": "video", "visible": true, "muted": false, "items": []},
            {"id": "v2", "name": "V2", "kind": "video", "visible": true, "muted": false, "items": []},
        ]), json!({}));
        assert_eq!(target_track(&p, Some(2), TrackKind::Video), Some(2));
        assert_eq!(target_track(&p, Some(0), TrackKind::Video), Some(1));
        assert_eq!(target_track(&p, None, TrackKind::Video), Some(1));
        p.tracks.remove(1);
        p.tracks.remove(1);
        assert_eq!(target_track(&p, None, TrackKind::Video), None);
    }

    #[test]
    fn append_goes_after_the_last_item() {
        let p = project(&[("a", 0, 3000), ("b", 3000, 5000)]);
        assert_eq!(track_end(&p, "v"), ms(5000));
        assert_eq!(track_end(&project(&[]), "v"), ms(0));
    }

    #[test]
    fn insert_splits_the_crossing_clip_and_shifts_later_items_right() {
        let mut p = project(&[("a", 0, 4000), ("b", 4000, 6000)]);
        let ops = insert_ops(&p, "v", ms(1000), &source()).unwrap();
        assert!(matches!(&ops[0], Op::Split { item, at } if item == "a" && *at == ms(1000)));
        assert!(matches!(&ops[1], Op::Move { item, start, .. } if item == "b" && *start == ms(6000)));
        assert!(matches!(&ops[2], Op::Move { item, start, .. } if item == "a~2" && *start == ms(3000)));
        assert!(matches!(&ops[3], Op::Insert { .. }));
        ops::apply(&mut p, &Op::Batch { ops }).unwrap();
        assert_eq!(layout(&p), vec![
            (0, 1000, ms(0)), (1000, 3000, ms(500)), (3000, 6000, ms(1000)), (6000, 8000, ms(4000)),
        ]);
    }

    #[test]
    fn insert_at_a_cut_splits_nothing() {
        let mut p = project(&[("a", 0, 2000), ("b", 2000, 3000)]);
        let ops = insert_ops(&p, "v", ms(2000), &source()).unwrap();
        assert_eq!(ops.len(), 2);
        ops::apply(&mut p, &Op::Batch { ops }).unwrap();
        assert_eq!(layout(&p), vec![(0, 2000, ms(0)), (2000, 4000, ms(500)), (4000, 5000, ms(2000))]);
    }

    #[test]
    fn insert_at_zero_is_valid() {
        let mut p = project(&[("a", 0, 2000)]);
        let operations = insert_ops(&p, "v", Time::ZERO, &source()).unwrap();
        ops::apply(&mut p, &Op::Batch { ops: operations }).unwrap();
        assert_eq!(layout(&p), vec![(0, 2000, ms(500)), (2000, 4000, ms(0))]);
    }

    #[test]
    fn three_point_insert_places_the_marked_source_range_at_the_timeline_point() {
        let mut p = project(&[("a", 0, 2000)]);
        let marks = (Some(ms(1000)), Some(ms(3000)));
        let (from, to) = source_range(marks, ms(30_000), Time::of_frame(1, p.canvas.fps)).unwrap();
        let item = clip_item("src", &p.media["src"], from, to).unwrap();
        let operations = insert_ops(&p, "v", ms(4000), &item).unwrap();
        ops::apply(&mut p, &Op::Batch { ops: operations }).unwrap();

        let inserted = p.tracks[0].items.iter().find(|item| item.content.media() == Some("src")).unwrap();
        assert_eq!((inserted.start, inserted.end), (ms(4000), ms(6000)));
        let Content::Video { src_in, .. } = inserted.content else { panic!("not video") };
        assert_eq!(src_in, ms(1000));
    }

    #[test]
    fn insert_rejects_a_negative_timeline_position() {
        let mut p = project(&[]);
        let original = p.clone();
        let operations = insert_ops(&p, "v", ms(-1), &source()).unwrap();
        assert!(ops::apply(&mut p, &Op::Batch { ops: operations }).is_err());
        assert_eq!(p, original);
    }

    #[test]
    fn insert_rejects_zero_or_negative_duration() {
        let original = project(&[]);
        for (start, end) in [(ms(0), ms(0)), (ms(2000), ms(1000))] {
            let mut p = original.clone();
            let mut item = source();
            item.start = start;
            item.end = end;
            let operations = insert_ops(&p, "v", ms(0), &item).unwrap();
            assert!(ops::apply(&mut p, &Op::Batch { ops: operations }).is_err());
            assert_eq!(p, original);
        }
    }

    #[test]
    fn insert_rejects_a_locked_target_even_when_it_has_no_crossing_clip() {
        let mut p = project(&[]);
        p.tracks[0].locked = true;
        let original = p.clone();
        let operations = insert_ops(&p, "v", ms(0), &source()).unwrap();
        assert!(ops::apply(&mut p, &Op::Batch { ops: operations }).is_err());
        assert_eq!(p, original);
    }

    #[test]
    fn overwrite_trims_both_sides_and_deletes_what_it_covers() {
        let mut p = project(&[("a", 0, 3000), ("b", 3000, 3500), ("c", 3500, 9000)]);
        let ops = overwrite_ops(&p, "v", ms(2000), &source()).unwrap();
        assert!(matches!(&ops[0], Op::TrimEnd { item, end } if item == "a" && *end == ms(2000)));
        assert!(matches!(&ops[1], Op::Delete { item } if item == "b"));
        assert!(matches!(&ops[2], Op::TrimStart { item, start } if item == "c" && *start == ms(4000)));
        ops::apply(&mut p, &Op::Batch { ops }).unwrap();
        assert_eq!(layout(&p), vec![(0, 2000, ms(0)), (2000, 4000, ms(500)), (4000, 9000, ms(4000))]);
    }

    #[test]
    fn overwrite_inside_one_clip_splits_it_around_the_new_clip() {
        let mut p = project(&[("a", 0, 10000)]);
        let ops = overwrite_ops(&p, "v", ms(3000), &source()).unwrap();
        assert!(matches!(&ops[0], Op::Split { item, at } if item == "a" && *at == ms(5000)));
        assert!(matches!(&ops[1], Op::TrimEnd { item, end } if item == "a" && *end == ms(3000)));
        ops::apply(&mut p, &Op::Batch { ops }).unwrap();
        assert_eq!(layout(&p), vec![(0, 3000, ms(0)), (3000, 5000, ms(500)), (5000, 10000, ms(5000))]);
    }

    #[test]
    fn overwrite_refuses_to_drop_a_subframe_fragment() {
        let mut p = project(&[("edge", 1990, 4000)]);
        let incoming = source();
        if let Ok(ops) = overwrite_ops(&p, "v", ms(2000), &incoming) {
            ops::apply(&mut p, &Op::Batch { ops }).unwrap();
            panic!("accepted an overwrite with a subframe fragment: {:?}", layout(&p));
        }
    }

    #[test]
    fn overwrite_refuses_fragments_that_the_core_cannot_represent() {
        for (id, range) in [
            ("short-left", (1990, 6000)),
            ("short-right", (0, 4010)),
            ("short-both", (1990, 4010)),
        ] {
            let p = project(&[(id, range.0, range.1)]);
            assert!(overwrite_ops(&p, "v", ms(2000), &source()).is_err(), "{id}");
        }
    }

    #[test]
    fn overwrite_refuses_a_split_with_an_exactly_one_frame_fragment() {
        let mut p = project(&[("edge", 0, 3000)]);
        let (_, index) = ops::find(&p, "edge").unwrap();
        p.tracks[0].items[index].end = ms(3000) + Time::of_frame(1, p.canvas.fps);
        let original = p.clone();
        assert!(overwrite_ops(&p, "v", ms(1000), &source()).is_err());
        assert_eq!(p, original);
    }

    #[test]
    fn overwrite_preserves_an_exactly_one_frame_left_fragment_when_split_is_valid() {
        let mut p = project(&[("edge", 0, 3000)]);
        let (_, index) = ops::find(&p, "edge").unwrap();
        let min = Time::of_frame(1, p.canvas.fps);
        let at = min;
        let end = at + ms(2000);
        p.tracks[0].items[index].end = end + min + min;

        let operations = overwrite_ops(&p, "v", at, &source()).unwrap();
        ops::apply(&mut p, &Op::Batch { ops: operations }).unwrap();

        let (_, left_index) = ops::find(&p, "edge").unwrap();
        assert_eq!((p.tracks[0].items[left_index].start, p.tracks[0].items[left_index].end), (Time::ZERO, min));
        let (_, right_index) = ops::find(&p, "edge~2").unwrap();
        assert_eq!((p.tracks[0].items[right_index].start, p.tracks[0].items[right_index].end), (end, end + min + min));
    }

    #[test]
    fn overwrite_at_zero_deletes_only_the_covered_prefix() {
        let mut p = project(&[("a", 0, 4000)]);
        let operations = overwrite_ops(&p, "v", Time::ZERO, &source()).unwrap();
        ops::apply(&mut p, &Op::Batch { ops: operations }).unwrap();
        assert_eq!(layout(&p), vec![(0, 2000, ms(500)), (2000, 4000, ms(2000))]);
    }

    #[test]
    fn insert_preserves_reverse_speed_and_attached_matte_on_shifted_clip() {
        let mut p = project(&[("a", 0, 2000), ("b", 2000, 4000)]);
        let (_, index) = ops::find(&p, "b").unwrap();
        let Content::Video { speed, look, .. } = &mut p.tracks[0].items[index].content else { panic!("not video") };
        speed.rate = 2.0;
        speed.reverse = true;
        look.matte = Some(plastic_core::model::MatteRef { media: "media".into(), first: Time::ZERO, invert: false });

        let ops = insert_ops(&p, "v", ms(1000), &source()).unwrap();
        ops::apply(&mut p, &Op::Batch { ops }).unwrap();
        let (_, index) = ops::find(&p, "b").unwrap();
        let Content::Video { speed, look, .. } = &p.tracks[0].items[index].content else { panic!("not video") };
        assert_eq!(speed.rate, 2.0);
        assert!(speed.reverse);
        assert_eq!(look.matte.as_ref().map(|matte| matte.media.as_str()), Some("media"));
    }

    #[test]
    fn overwrite_preserves_reverse_speed_and_matte_on_both_fragments() {
        let mut p = project(&[("a", 0, 10000)]);
        p.media.insert("media".into(), Media {
            name: "Mask".into(), path: "mask.mkv".into(),
            kind: MediaKind::Video { width: 320, height: 180, duration: ms(10000), has_audio: false },
        });
        let (_, index) = ops::find(&p, "a").unwrap();
        let Content::Video { speed, look, .. } = &mut p.tracks[0].items[index].content else { panic!("not video") };
        speed.rate = 2.0;
        speed.reverse = true;
        look.matte = Some(plastic_core::model::MatteRef { media: "media".into(), first: Time::ZERO, invert: false });
        let mut mask_track = p.tracks[0].clone();
        mask_track.id = "mask-track".into();
        mask_track.name = "Mask".into();
        mask_track.items.clear();
        let mut mask = clip("mask-clip", 0, 10000);
        let Content::Video { media, look, .. } = &mut mask.content else { panic!("not video") };
        *media = "media".into();
        look.matte = Some(plastic_core::model::MatteRef { media: "media".into(), first: Time::ZERO, invert: false });
        look.matte_binding = Some(plastic_core::model::MatteBinding {
            clip: "a".into(), from: Time::ZERO, to: ms(10000),
        });
        mask_track.items.push(mask);
        p.tracks.push(mask_track);

        let operations = overwrite_ops(&p, "v", ms(3000), &source()).unwrap();
        ops::apply(&mut p, &Op::Batch { ops: operations }).unwrap();
        for id in ["a", "a~2"] {
            let (_, index) = ops::find(&p, id).unwrap();
            let Content::Video { speed, look, .. } = &p.tracks[0].items[index].content else { panic!("not video") };
            assert_eq!(speed.rate, 2.0);
            assert!(speed.reverse);
            assert_eq!(look.matte.as_ref().map(|matte| matte.media.as_str()), Some("media"));
        }
        let (_, mask_index) = ops::find(&p, "mask-clip~2").unwrap();
        let Content::Video { look, .. } = &p.tracks[1].items[mask_index].content else { panic!("not video") };
        assert_eq!(look.matte_binding.as_ref().map(|binding| binding.clip.as_str()), Some("a~2"));
    }

    #[test]
    fn overwrite_clips_caption_words_and_segments_around_inserted_range() {
        let mut p = project(&[]);
        p.tracks[0].kind = TrackKind::Caption;
        let mut caption: Item = serde_json::from_value(json!({
            "id": "caption", "name": "Caption", "start": 0, "end": ms(10_000).0,
            "type": "caption", "text": "one two three",
            "words": [
                {"text": "one", "start": 0, "end": ms(2_000).0},
                {"text": "two", "start": ms(4_000).0, "end": ms(4_500).0},
                {"text": "three", "start": ms(6_000).0, "end": ms(6_500).0}
            ],
            "style": {
                "preset": "classic", "position": "bottom", "highlight": "#FFFFFF",
                "segments": [{
                    "text": "one two three", "start": 0, "end": ms(10_000).0,
                    "words": [
                        {"text": "one", "start": 0, "end": ms(2_000).0},
                        {"text": "two", "start": ms(4_000).0, "end": ms(4_500).0},
                        {"text": "three", "start": ms(6_000).0, "end": ms(6_500).0}
                    ]
                }]
            },
            "hidden": false, "z_index": 0.0
        })).unwrap();
        caption.start = Time::ZERO;
        p.tracks[0].items = vec![caption];
        let incoming: Item = serde_json::from_value(json!({
            "id": "incoming", "name": "Incoming", "start": 0, "end": ms(2_000).0,
            "type": "caption", "text": "replacement", "words": [],
            "style": {"preset": "classic", "position": "bottom", "highlight": "#FFFFFF"},
            "hidden": false, "z_index": 0.0
        })).unwrap();

        let operations = overwrite_ops(&p, "v", ms(3000), &incoming).unwrap();
        ops::apply(&mut p, &Op::Batch { ops: operations }).unwrap();
        let (_, left) = ops::find(&p, "caption").unwrap();
        let Content::Caption { text, words, style } = &p.tracks[0].items[left].content else { panic!("not caption") };
        assert_eq!(text, "one");
        assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(), ["one"]);
        assert_eq!(style.segments.len(), 1);
        assert_eq!(style.segments[0].text, "one");
        let (_, right) = ops::find(&p, "caption~2").unwrap();
        let Content::Caption { text, words, style } = &p.tracks[0].items[right].content else { panic!("not caption") };
        assert_eq!(text, "three");
        assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(), ["three"]);
        assert_eq!(style.segments[0].text, "three");
    }

    #[test]
    fn locked_target_is_refused_by_core() {
        let mut p = project(&[("a", 0, 4000)]);
        p.tracks[0].locked = true;
        assert!(insert_ops(&p, "v", ms(1000), &source()).is_err());
    }
}

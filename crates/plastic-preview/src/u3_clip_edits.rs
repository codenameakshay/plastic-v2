use plastic_core::audio_join::CUT_KEY;
use plastic_core::model::{Content, Item, MediaKind, Project, TrackKind};
use plastic_core::ops::{self, Op};
use plastic_core::plan::audio_crossfades_with_solo;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

fn editable_items<'a>(project: &'a Project, ids: &'a [String]) -> impl Iterator<Item = (usize, &'a Item)> {
    ids.iter().filter_map(move |id| {
        let (row, index) = ops::find(project, id)?;
        let track = &project.tracks[row];
        (!track.locked).then_some((row, &track.items[index]))
    })
}

fn audio_items<'a>(project: &'a Project, ids: &'a [String]) -> impl Iterator<Item = (&'a Item, bool)> {
    editable_items(project, ids).filter_map(|(_, item)| {
        let (_, _, gain, _) = item.content.sound()?;
        Some((item, gain.muted == Some(true)))
    })
}

pub(crate) fn mute_intent(project: &Project, ids: &[String]) -> Option<bool> {
    let mut audio = audio_items(project, ids);
    let (_, first_muted) = audio.next()?;
    Some(!first_muted || audio.any(|(_, muted)| !muted))
}

pub(crate) fn mute_op(project: &Project, ids: &[String]) -> Option<Op> {
    let mute = mute_intent(project, ids)?;
    let ops = audio_items(project, ids).map(|(item, _)| {
        let field = if matches!(item.content, Content::Video { .. }) { "audio" } else { "gain" };
        Op::Patch {
            item: item.id.clone(),
            set: serde_json::json!({(field): {"muted": mute}}),
        }
    }).collect();
    Some(Op::Batch { ops })
}

fn detachable<'a>(project: &'a Project, ids: &'a [String]) -> impl Iterator<Item = (usize, &'a Item, Content)> {
    editable_items(project, ids).filter_map(move |(row, item)| {
        if !matches!(item.content, Content::Video { .. }) {
            return None;
        }
        let (media, src_in, gain, speed) = item.content.sound()?;
        matches!(
            project.media.get(media).map(|media| &media.kind),
            Some(MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }),
        ).then(|| (row, item, Content::Audio { media: media.into(), src_in, gain, speed }))
    })
}

pub(crate) fn can_detach(project: &Project, ids: &[String]) -> bool {
    detachable(project, ids).next().is_some()
}

pub(crate) fn detach_op(project: &Project, ids: &[String]) -> Option<Op> {
    let items: Vec<_> = detachable(project, ids).collect();
    let selected: BTreeSet<_> = items.iter().map(|(_, item, _)| item.id.as_str()).collect();
    if selected.is_empty() {
        return None;
    }
    if audio_crossfades_with_solo(project).iter().any(|cut| {
        selected.contains(cut.left) != selected.contains(cut.right)
    }) {
        return None;
    }
    let mut ops = Vec::new();
    let mut destinations = BTreeMap::new();
    for (row, item, content) in items {
        let track = match destinations.entry(row) {
            Entry::Occupied(track) => track.into_mut(),
            Entry::Vacant(track) => {
                let source = &project.tracks[row];
                let base = format!("{}-audio", source.id);
                let id = std::iter::once(base.clone())
                    .chain((2..=project.tracks.len() + 1).map(|n| format!("{base}-{n}")))
                    .find(|id| !project.tracks.iter().any(|track| &track.id == id))?;
                ops.push(Op::AddTrack {
                    id: id.clone(), name: format!("{} Audio", source.name),
                    kind: TrackKind::Audio, index: usize::MAX,
                });
                ops.push(Op::SetTrack {
                    track: id.clone(), name: None, visible: Some(source.visible),
                    muted: Some(source.muted), locked: None, solo: Some(source.solo), index: None,
                });
                track.insert(id)
            }
        };
        ops.push(Op::Patch {
            item: item.id.clone(),
            set: serde_json::json!({"audio": null, "audio_source": null}),
        });
        ops.push(Op::Insert {
            track: track.clone(),
            item: Box::new(Item {
                id: format!("{}-audio", item.id), name: item.name.clone(),
                start: item.start, end: item.end, content, hidden: item.hidden,
                z_index: 0., unsupported: item.unsupported.get_key_value(CUT_KEY)
                    .map(|(key, value)| (key.clone(), value.clone())).into_iter().collect(),
            }),
        });
    }
    Some(Op::Batch { ops })
}

#[cfg(test)]
#[path = "u3_media_timeline_audio.rs"]
mod u3_media_timeline_audio;

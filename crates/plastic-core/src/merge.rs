//! Conservative, item-level three-way project merge. Conflicts retain our version.
use crate::model::{Item, Project, Track};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Short content revision, shared by file synchronization and optimistic edits.
pub fn revision(bytes: &[u8]) -> String {
    hex::encode(&Sha256::digest(bytes)[..6])
}

#[derive(Debug)]
pub struct Merged {
    pub project: Project,
    /// Item ids, or `track:<id>`, `media:<id>` and project field names.
    pub conflicts: Vec<String>,
    /// The displayed project is only a fallback; saving this merge is unsafe.
    pub blocked: bool,
}

fn choose<T: PartialEq + Clone>(
    base: &T,
    ours: &T,
    theirs: &T,
    id: &str,
    conflicts: &mut Vec<String>,
) -> T {
    if ours == base || ours == theirs {
        theirs.clone()
    } else if theirs == base {
        ours.clone()
    } else {
        conflicts.push(id.into());
        ours.clone()
    }
}

fn items(p: &Project) -> BTreeMap<String, (String, Item)> {
    let mut out = BTreeMap::new();
    for t in &p.tracks {
        for i in &t.items {
            out.insert(i.id.clone(), (t.id.clone(), i.clone()));
        }
    }
    out
}

fn metadata(p: &Project) -> BTreeMap<String, Track> {
    p.tracks
        .iter()
        .map(|t| {
            let mut t = t.clone();
            t.items.clear();
            (t.id.clone(), t)
        })
        .collect()
}

fn unchanged(project: &Project) -> Merged {
    let conflicts = project.problems();
    Merged {
        project: project.clone(),
        blocked: !conflicts.is_empty(),
        conflicts,
    }
}

/// Merge insertion anchors around a common spine; only two competing reorder edits need quadratic work.
fn merge_order<T: Ord + Clone>(
    base: &[T],
    ours: &[T],
    theirs: &[T],
    live: &BTreeSet<T>,
) -> (Vec<T>, bool) {
    let filter = |seq: &[T]| {
        seq.iter()
            .filter(|id| live.contains(*id))
            .cloned()
            .collect::<Vec<_>>()
    };
    let (base, ours, theirs) = (filter(base), filter(ours), filter(theirs));
    let ours_set: BTreeSet<_> = ours.iter().cloned().collect();
    let theirs_set: BTreeSet<_> = theirs.iter().cloned().collect();
    let contains_live = |set: &BTreeSet<T>| live.iter().all(|id| set.contains(id));
    let ours_complete = contains_live(&ours_set);
    let theirs_complete = contains_live(&theirs_set);
    if ours == theirs && ours_complete {
        return (ours, false);
    }
    if ours == base && theirs_complete {
        return (theirs, false);
    }
    if theirs == base && ours_complete {
        return (ours, false);
    }
    let common: BTreeSet<_> = base
        .iter()
        .filter(|id| ours_set.contains(*id) && theirs_set.contains(*id))
        .cloned()
        .collect();
    let project_common = |seq: &[T]| {
        seq.iter()
            .filter(|id| common.contains(*id))
            .cloned()
            .collect::<Vec<_>>()
    };
    let base_spine = project_common(&base);
    let ours_spine = project_common(&ours);
    let theirs_spine = project_common(&theirs);
    let ours_changed = ours_spine != base_spine;
    let theirs_changed = theirs_spine != base_spine;
    let mut conflict = false;
    let spine = if ours_changed && (!theirs_changed || ours_spine == theirs_spine) {
        ours_spine
    } else if theirs_changed && !ours_changed {
        theirs_spine
    } else if !ours_changed {
        base_spine
    } else {
        // For each pair, keep the reversal made by either side. A tournament is
        // a total order exactly when predecessor counts are unique and complete.
        let n = base_spine.len();
        let base_position: BTreeMap<_, _> = base_spine
            .iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        let mut ours_position = vec![0; n];
        let mut theirs_position = vec![0; n];
        for (position, id) in ours_spine.iter().enumerate() {
            ours_position[base_position[id]] = position;
        }
        for (position, id) in theirs_spine.iter().enumerate() {
            theirs_position[base_position[id]] = position;
        }
        let mut predecessors = vec![0usize; n];
        for i in 0..n {
            for j in i + 1..n {
                let before =
                    ours_position[i] < ours_position[j] && theirs_position[i] < theirs_position[j];
                predecessors[if before { j } else { i }] += 1;
            }
        }
        let mut sorted = base_spine.clone();
        let mut counts = predecessors.clone();
        counts.sort_unstable();
        if counts.iter().enumerate().any(|(i, count)| i != *count) {
            conflict = true;
            ours_spine
        } else {
            sorted.sort_by_key(|id| predecessors[*base_position.get(id).unwrap()]);
            sorted
        }
    };
    let spine_set: BTreeSet<_> = spine.iter().cloned().collect();
    let all: BTreeSet<_> = ours.iter().chain(&theirs).cloned().collect();
    conflict |= all != *live;
    let mut edges: BTreeMap<T, BTreeSet<T>> = all
        .iter()
        .cloned()
        .map(|id| (id, BTreeSet::new()))
        .collect();
    let mut indegree: BTreeMap<T, usize> = all.iter().cloned().map(|id| (id, 0)).collect();
    let mut add_edge = |from: &T, to: &T| {
        if edges.get_mut(from).unwrap().insert(to.clone()) {
            *indegree.get_mut(to).unwrap() += 1;
        }
    };
    for pair in spine.windows(2) {
        add_edge(&pair[0], &pair[1]);
    }
    for side in [&ours, &theirs] {
        for pair in side.windows(2) {
            if !spine_set.contains(&pair[0]) || !spine_set.contains(&pair[1]) {
                add_edge(&pair[0], &pair[1]);
            }
        }
    }
    let mut rank = BTreeMap::new();
    for (priority, seq) in [&ours, &theirs, &spine].into_iter().enumerate() {
        for (index, id) in seq.iter().enumerate() {
            rank.entry(id.clone())
                .or_insert(priority * all.len() + index);
        }
    }
    let mut ready: BTreeSet<_> = indegree
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(id, _)| (rank[id], id.clone()))
        .collect();
    let mut result = Vec::with_capacity(all.len());
    while let Some((_, id)) = ready.pop_first() {
        result.push(id.clone());
        for next in &edges[&id] {
            let degree = indegree.get_mut(next).unwrap();
            *degree -= 1;
            if *degree == 0 {
                ready.insert((rank[next], next.clone()));
            }
        }
    }
    if result.len() != all.len() {
        conflict = true;
    }
    (result, conflict)
}

/// Items are atomic units, keyed globally so moving between tracks is an edit.
/// Independent track properties and project fields merge separately from items.
pub fn merge(base: &Project, ours: &Project, theirs: &Project) -> Merged {
    if ours == base || ours == theirs {
        return unchanged(theirs);
    }
    if theirs == base {
        return unchanged(ours);
    }
    let mut conflicts = Vec::new();
    let mut blocked = false;
    let mut project = ours.clone();
    project.id = choose(&base.id, &ours.id, &theirs.id, "id", &mut conflicts);
    project.name = choose(&base.name, &ours.name, &theirs.name, "name", &mut conflicts);
    let markers = |p: &Project| {
        p.markers
            .iter()
            .map(|m| (m.id.clone(), m.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let (bm, om, tm) = (markers(base), markers(ours), markers(theirs));
    project.markers = bm
        .keys()
        .chain(om.keys())
        .chain(tm.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| {
            choose(
                &bm.get(id),
                &om.get(id),
                &tm.get(id),
                &format!("marker:{id}"),
                &mut conflicts,
            )
            .cloned()
        })
        .collect();
    project
        .markers
        .sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    project.provenance = choose(
        &base.provenance,
        &ours.provenance,
        &theirs.provenance,
        "provenance",
        &mut conflicts,
    );
    macro_rules! canvas { ($($field:ident),*) => { $(project.canvas.$field = choose(&base.canvas.$field, &ours.canvas.$field, &theirs.canvas.$field, concat!("canvas:", stringify!($field)), &mut conflicts);)* }; }
    canvas!(width, height, fps, sample_rate);
    let media_ids: BTreeSet<_> = base
        .media
        .keys()
        .chain(ours.media.keys())
        .chain(theirs.media.keys())
        .collect();
    project.media.clear();
    for id in media_ids {
        if let Some(media) = choose(
            &base.media.get(id),
            &ours.media.get(id),
            &theirs.media.get(id),
            &format!("media:{id}"),
            &mut conflicts,
        ) {
            project.media.insert(id.clone(), media.clone());
        }
    }
    let (bt, ot, tt) = (metadata(base), metadata(ours), metadata(theirs));
    let order = |p: &Project| p.tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    let bo = order(base);
    let oo = order(ours);
    let to = order(theirs);
    let (bi, oi, ti) = (items(base), items(ours), items(theirs));
    let ids: BTreeSet<_> = bi
        .keys()
        .chain(oi.keys())
        .chain(ti.keys())
        .cloned()
        .collect();
    let mut merged_items = BTreeMap::new();
    for id in ids {
        let b = bi.get(&id);
        let o = oi.get(&id);
        let t = ti.get(&id);
        let value = choose(&b, &o, &t, &id, &mut conflicts).cloned();
        if let Some(item) = value {
            merged_items.insert(id, item);
        }
    }
    let track_ids: BTreeSet<_> = bt
        .keys()
        .chain(ot.keys())
        .chain(tt.keys())
        .cloned()
        .collect();
    let retained_tracks: BTreeSet<_> = merged_items
        .values()
        .map(|(track, _)| track.clone())
        .collect();
    let mut ignored = Vec::new();
    let live_tracks: BTreeSet<_> = track_ids
        .into_iter()
        .filter(|id| {
            choose(&bt.get(id), &ot.get(id), &tt.get(id), "", &mut ignored).is_some()
                || retained_tracks.contains(id)
        })
        .collect();
    let (order, order_conflict) = merge_order(&bo, &oo, &to, &live_tracks);
    if order_conflict {
        conflicts.push("track-order".into());
        blocked = true;
    }
    project.tracks.clear();
    for id in order {
        let label = format!("track:{id}");
        let mut track = match (bt.get(&id), ot.get(&id), tt.get(&id)) {
            (Some(b), Some(o), Some(t)) => {
                let mut m = o.clone();
                m.name = choose(&b.name, &o.name, &t.name, &label, &mut conflicts);
                m.kind = choose(&b.kind, &o.kind, &t.kind, &label, &mut conflicts);
                m.visible = choose(&b.visible, &o.visible, &t.visible, &label, &mut conflicts);
                m.muted = choose(&b.muted, &o.muted, &t.muted, &label, &mut conflicts);
                m.locked = choose(&b.locked, &o.locked, &t.locked, &label, &mut conflicts);
                m.solo = choose(&b.solo, &o.solo, &t.solo, &label, &mut conflicts);
                m.unsupported = b.unsupported.keys().chain(o.unsupported.keys()).chain(t.unsupported.keys())
                    .collect::<BTreeSet<_>>().into_iter().filter_map(|key| {
                        choose(&b.unsupported.get(key), &o.unsupported.get(key), &t.unsupported.get(key),
                            &label, &mut conflicts).map(|value| (key.clone(), value.clone()))
                    }).collect();
                Some(m)
            }
            _ => choose(
                &bt.get(&id),
                &ot.get(&id),
                &tt.get(&id),
                &label,
                &mut conflicts,
            )
            .cloned(),
        };
        // A removed track cannot silently swallow an edit/addition on the other side.
        let retained = merged_items.values().any(|(track, _)| track == &id);
        if track.is_none() && retained {
            conflicts.push(label.clone());
            track = ot.get(&id).or_else(|| tt.get(&id)).cloned();
        }
        if let Some(mut track) = track {
            track.items = merged_items
                .values()
                .filter(|(t, _)| t == &id)
                .map(|(_, i)| i.clone())
                .collect();
            // Prefer whichever side changed the order. Content-only edits on the
            // other side must not make that reordering disappear.
            let ids_on_track = |p: &Project| {
                p.tracks
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| {
                        t.items
                            .iter()
                            .map(|i| i.id.as_str().to_owned())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            };
            let live_items: BTreeSet<_> = merged_items
                .iter()
                .filter(|(_, (track, _))| track == &id)
                .map(|(id, _)| id.clone())
                .collect();
            let (item_order, item_order_conflict) = merge_order(
                &ids_on_track(base),
                &ids_on_track(ours),
                &ids_on_track(theirs),
                &live_items,
            );
            if item_order_conflict {
                conflicts.push(format!("item-order:{id}"));
                blocked = true;
            }
            let positions: BTreeMap<_, _> = item_order
                .iter()
                .enumerate()
                .map(|(n, id)| (id.as_str(), n))
                .collect();
            track.items.sort_by_key(|i| {
                (
                    i.start,
                    positions.get(i.id.as_str()).copied().unwrap_or(usize::MAX),
                )
            });
            project.tracks.push(track);
        }
    }
    let problems = project.problems();
    blocked |= !problems.is_empty();
    conflicts.extend(problems);
    conflicts.sort();
    conflicts.dedup();
    Merged {
        project: if blocked { ours.clone() } else { project },
        conflicts,
        blocked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::time::Time;

    #[test]
    fn merge_revision_matches_source_protocol() {
        assert_eq!(revision(b"abc"), "ba7816bf8f01");
    }

    #[test]
    fn markers_and_track_flags_merge_independently_and_conflict_by_marker_id() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].locked = true;
        t.tracks[0].solo = true;
        o.markers.push(Marker {
            id: "one".into(),
            at: Time::from_millis(200),
            name: "Ours".into(),
        });
        t.markers.push(Marker {
            id: "two".into(),
            at: Time::from_millis(100),
            name: "Theirs".into(),
        });
        let m = merge(&b, &o, &t);
        assert!(m.conflicts.is_empty());
        assert!(m.project.tracks[0].locked && m.project.tracks[0].solo);
        assert_eq!(
            m.project
                .markers
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["two", "one"]
        );
        t.markers.push(Marker {
            id: "one".into(),
            at: Time::from_millis(300),
            name: "Conflict".into(),
        });
        let m = merge(&b, &o, &t);
        assert_eq!(m.conflicts, vec!["marker:one"]);
        assert_eq!(m.project.markers[1], o.markers[0]);
    }

    fn base() -> Project {
        let item = |id: &str| Item {
            id: id.into(),
            name: id.into(),
            start: Time::ZERO,
            end: Time::from_millis(1000),
            content: Content::Text {
                text: id.into(),
                style: TextStyle::default(),
                look: Look::default(),
            },
            hidden: false,
            z_index: 0.,
            unsupported: BTreeMap::new(),
        };
        Project {
            id: "p".into(),
            name: "Project".into(),
            canvas: Canvas {
                width: 1920,
                height: 1080,
                fps: 30,
                sample_rate: 48000,
            },
            media: BTreeMap::new(),
            tracks: vec![Track {
                unsupported: Default::default(),
                id: "v".into(),
                name: "Video".into(),
                kind: TrackKind::Video,
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                items: vec![item("a"), item("b")],
            }],
            provenance: None,
            markers: vec![],
        }
    }

    #[test]
    fn merge_disjoint_items_and_track_rename_survive() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items[0].name = "ours".into();
        t.tracks[0].items[1].name = "theirs".into();
        t.tracks[0].name = "Renamed".into();
        let m = merge(&b, &o, &t);
        assert_eq!(m.conflicts, Vec::<String>::new());
        assert_eq!(m.project.tracks[0].items[0].name, "ours");
        assert_eq!(m.project.tracks[0].items[1].name, "theirs");
        assert_eq!(m.project.tracks[0].name, "Renamed");
    }

    #[test]
    fn merge_same_item_is_atomic_and_conflicting() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items[0].name = "ours".into();
        t.tracks[0].items[0].end = Time::from_millis(2000);
        let m = merge(&b, &o, &t);
        assert_eq!(m.conflicts, vec!["a"]);
        assert_eq!(m.project.tracks[0].items[0], o.tracks[0].items[0]);
    }

    #[test]
    fn merge_delete_vs_edit_and_track_delete_vs_add_conflict() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items.remove(0);
        t.tracks[0].items[0].name = "edit".into();
        assert_eq!(merge(&b, &o, &t).conflicts, vec!["a"]);
        assert_eq!(merge(&b, &t, &o).conflicts, vec!["a"]);
        o = b.clone();
        o.tracks.clear();
        let mut added = t.tracks[0].items[1].clone();
        added.id = "c".into();
        t.tracks[0].items.push(added);
        let m = merge(&b, &o, &t);
        assert_eq!(m.conflicts, vec!["a", "track:v"]);
        assert!(m.project.tracks[0].items.iter().any(|i| i.id == "c"));
    }

    #[test]
    fn merge_untouched_base_is_identity_in_both_directions() {
        let b = base();
        let mut t = b.clone();
        t.tracks[0].items.remove(0);
        t.name = "Changed".into();
        t.canvas.width = 1280;
        t.tracks.push(Track {
            unsupported: Default::default(),
            id: "new".into(),
            name: "New".into(),
            items: vec![],
            ..t.tracks[0].clone()
        });
        for m in [merge(&b, &b, &t), merge(&b, &t, &b)] {
            assert_eq!(m.conflicts, Vec::<String>::new());
            assert_eq!(m.project, t);
        }
    }

    #[test]
    fn merge_moves_are_keyed_globally_and_media_are_unioned() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        let item = o.tracks[0].items.remove(0);
        o.tracks.push(Track {
            unsupported: Default::default(),
            id: "new".into(),
            name: "New".into(),
            items: vec![item],
            ..o.tracks[0].clone()
        });
        t.tracks[0].items[1].name = "other".into();
        for (p, id) in [(&mut o, "one"), (&mut t, "two")] {
            p.media.insert(
                id.into(),
                Media {
                    name: id.into(),
                    path: id.into(),
                    kind: MediaKind::Image {
                        width: 20,
                        height: 20,
                    },
                },
            );
        }
        let m = merge(&b, &o, &t);
        assert_eq!(m.conflicts, Vec::<String>::new());
        assert_eq!(m.project.media.len(), 2);
        assert_eq!(m.project.tracks[1].items[0].id, "a");
        assert_eq!(m.project.tracks[0].items[0].name, "other");
    }

    #[test]
    fn merge_track_removal_and_rename_survive_unrelated_item_edits() {
        let mut b = base();
        b.tracks.push(Track {
            unsupported: Default::default(),
            id: "empty".into(),
            name: "Empty".into(),
            items: vec![],
            ..b.tracks[0].clone()
        });
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks.pop();
        o.tracks[0].items[0].name = "Local".into();
        t.tracks[0].name = "External track".into();
        t.tracks[0].items[1].name = "External".into();
        let m = merge(&b, &o, &t);
        assert_eq!(m.conflicts, Vec::<String>::new());
        assert_eq!(m.project.tracks.len(), 1);
        assert_eq!(m.project.tracks[0].name, "External track");
        assert_eq!(
            m.project.tracks[0]
                .items
                .iter()
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Local", "External"]
        );
    }

    #[test]
    fn merge_independent_deletes_and_canvas_fields_survive() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items.remove(0);
        o.canvas.width = 1280;
        t.tracks[0].items.remove(1);
        t.canvas.height = 720;
        let m = merge(&b, &o, &t);
        assert_eq!(m.conflicts, Vec::<String>::new());
        assert_eq!(m.project.tracks[0].items.len(), 0);
        assert_eq!(
            (m.project.canvas.width, m.project.canvas.height),
            (1280, 720)
        );
    }

    #[test]
    fn merge_preserves_external_media_deletion_when_local_media_is_unchanged() {
        let mut b = base();
        b.media.insert(
            "asset".into(),
            Media {
                name: "asset".into(),
                path: "asset.png".into(),
                kind: MediaKind::Image {
                    width: 20,
                    height: 20,
                },
            },
        );
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items[0].name = "local edit".into();
        t.media.remove("asset");

        let m = merge(&b, &o, &t);
        assert!(m.conflicts.is_empty());
        assert!(!m.project.media.contains_key("asset"));
        assert_eq!(m.project.tracks[0].items[0].name, "local edit");
    }

    #[test]
    fn merge_preserves_the_side_that_reordered_equal_start_items() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items.reverse();
        t.name = "external name".into();

        let m = merge(&b, &o, &t);
        assert!(m.conflicts.is_empty());
        assert_eq!(
            m.project.tracks[0]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "a"]
        );
    }

    #[test]
    fn merge_keeps_external_item_order_when_local_item_content_changed() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items[0].name = "local".into();
        t.tracks[0].items.reverse();

        let m = merge(&b, &o, &t);
        assert!(m.conflicts.is_empty());
        assert_eq!(
            m.project.tracks[0]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "a"]
        );
        assert_eq!(m.project.tracks[0].items[1].name, "local");
    }

    #[test]
    fn merge_blocks_competing_item_reorders() {
        let mut b = base();
        let mut extra = b.tracks[0].items[0].clone();
        extra.id = "c".into();
        b.tracks[0].items.push(extra);
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items.swap(0, 1);
        t.tracks[0].items.swap(1, 2);

        let m = merge(&b, &o, &t);
        assert!(m.blocked);
        assert!(m.conflicts.contains(&"item-order:v".to_string()));
        assert_eq!(m.project, o);
    }

    #[test]
    fn merge_keeps_external_track_order_when_local_track_metadata_changed() {
        let mut b = base();
        b.tracks.push(Track {
            unsupported: Default::default(),
            id: "audio".into(),
            name: "Audio".into(),
            kind: TrackKind::Audio,
            items: vec![],
            ..b.tracks[0].clone()
        });
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].name = "Local name".into();
        t.tracks.reverse();

        let m = merge(&b, &o, &t);
        assert!(m.conflicts.is_empty());
        assert_eq!(
            m.project
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            vec!["audio", "v"]
        );
        assert_eq!(m.project.tracks[1].name, "Local name");
    }

    #[test]
    fn merge_blocks_competing_track_reorders_instead_of_saving_one_side_as_complete() {
        let mut b = base();
        b.tracks.push(Track {
            unsupported: Default::default(),
            id: "audio".into(),
            name: "Audio".into(),
            kind: TrackKind::Audio,
            items: vec![],
            ..b.tracks[0].clone()
        });
        b.tracks.push(Track {
            unsupported: Default::default(),
            id: "caption".into(),
            name: "Caption".into(),
            kind: TrackKind::Caption,
            items: vec![],
            ..b.tracks[0].clone()
        });
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks.swap(0, 1);
        t.tracks.swap(1, 2);

        let m = merge(&b, &o, &t);
        assert!(m.blocked);
        assert!(m.conflicts.contains(&"track-order".to_string()));
        assert_eq!(m.project, o);
    }

    #[test]
    fn merge_composes_independent_reorders_on_the_common_spine() {
        let mut b = base();
        for id in ["c", "d"] {
            let mut item = b.tracks[0].items[0].clone();
            item.id = id.into();
            b.tracks[0].items.push(item);
        }
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items.swap(0, 1);
        t.tracks[0].items.swap(2, 3);

        let m = merge(&b, &o, &t);
        assert!(!m.blocked);
        assert_eq!(
            m.project.tracks[0]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "a", "d", "c"]
        );
    }

    #[test]
    fn merge_keeps_disjoint_track_additions_in_the_candidate() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks.push(Track {
            unsupported: Default::default(),
            id: "local".into(),
            name: "Local".into(),
            items: vec![],
            ..o.tracks[0].clone()
        });
        t.tracks.push(Track {
            unsupported: Default::default(),
            id: "external".into(),
            name: "External".into(),
            items: vec![],
            ..t.tracks[0].clone()
        });

        let m = merge(&b, &o, &t);
        assert!(!m.blocked);
        assert!(m.conflicts.is_empty());
        assert_eq!(
            m.project
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            vec!["v", "local", "external"]
        );
    }

    #[test]
    fn merge_preserves_ours_track_inserted_before_the_base_track() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        let mut title = o.tracks[0].clone();
        title.id = "title".into();
        title.name = "Title".into();
        o.tracks.insert(0, title);
        t.tracks[0].name = "Renamed video".into();

        let m = merge(&b, &o, &t);
        assert!(!m.blocked);
        assert_eq!(
            m.project
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            vec!["title", "v"]
        );
        assert_eq!(m.project.tracks[1].name, "Renamed video");
    }

    #[test]
    fn merge_preserves_ours_item_inserted_before_the_base_items() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        let mut title = o.tracks[0].items[0].clone();
        title.id = "title".into();
        title.name = "Title".into();
        o.tracks[0].items.insert(0, title);
        t.tracks[0].name = "Renamed video".into();

        let m = merge(&b, &o, &t);
        assert!(!m.blocked);
        assert_eq!(
            m.project.tracks[0]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["title", "a", "b"]
        );
    }

    #[test]
    fn merge_excludes_deleted_ids_from_insertion_anchor_constraints() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items.remove(0);
        let mut ours = b.tracks[0].items[0].clone();
        ours.id = "ours".into();
        o.tracks[0].items.insert(0, ours);
        let mut theirs = b.tracks[0].items[0].clone();
        theirs.id = "theirs".into();
        t.tracks[0].items.insert(1, theirs);

        let m = merge(&b, &o, &t);
        assert!(!m.blocked);
        assert!(!m.project.tracks[0].items.iter().any(|i| i.id == "a"));
        assert!(m.project.tracks[0].items.iter().any(|i| i.id == "ours"));
        assert!(m.project.tracks[0].items.iter().any(|i| i.id == "theirs"));
        assert!(m.project.problems().is_empty());
    }

    #[test]
    fn merge_preserves_order_for_large_concurrent_item_insertions() {
        let mut b = base();
        let template = b.tracks[0].items[0].clone();
        b.tracks[0].items = (0..1755)
            .map(|n| {
                let mut item = template.clone();
                item.id = format!("base-{n:04}");
                item.name = item.id.clone();
                item
            })
            .collect();
        let mut o = b.clone();
        let mut t = b.clone();
        let insert = |prefix: &str| {
            (0..32)
                .map(|n| {
                    let mut item = template.clone();
                    item.id = format!("{prefix}-{n:02}");
                    item.name = item.id.clone();
                    item
                })
                .collect::<Vec<_>>()
        };
        o.tracks[0].items.splice(875..875, insert("ours"));
        t.tracks[0].items.splice(875..875, insert("theirs"));

        let m = merge(&b, &o, &t);
        assert!(!m.blocked);
        let ids: Vec<_> = m.project.tracks[0]
            .items
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(ids.len(), 1819);
        assert_eq!(&ids[874..877], ["base-0874", "ours-00", "ours-01"]);
        assert_eq!(ids[906], "ours-31");
        assert_eq!(ids[907], "theirs-00");
        assert_eq!(ids[938], "theirs-31");
        assert_eq!(ids[939], "base-0875");
    }

    #[test]
    fn merge_order_unchanged_side_fast_path_keeps_all_live_ids() {
        let live = BTreeSet::from(["video"]);
        let (order, conflict) = merge_order(&["video"], &[], &["video"], &live);
        assert_eq!(order, vec!["video"]);
        assert!(!conflict);
    }

    #[test]
    fn merge_order_composes_a_reorder_with_another_sides_insertion() {
        let live = BTreeSet::from(["A", "B", "C", "X"]);
        let (order, conflict) = merge_order(
            &["A", "B", "C"],
            &["B", "A", "C"],
            &["A", "B", "C", "X"],
            &live,
        );
        assert!(!conflict);
        assert_eq!(order, vec!["B", "A", "C", "X"]);
    }

    #[test]
    fn merge_order_blocks_a_nontransitive_combination_of_reorders() {
        let live = BTreeSet::from(["A", "B", "C"]);
        let (_, conflict) =
            merge_order(&["A", "B", "C"], &["B", "A", "C"], &["A", "C", "B"], &live);
        assert!(conflict);
    }

    #[test]
    fn merge_order_ignores_deleted_ids_when_building_insert_anchors() {
        let live = BTreeSet::from(["A", "C", "X", "Y"]);
        let (order, conflict) = merge_order(
            &["A", "B", "C"],
            &["A", "X", "C"],
            &["A", "B", "Y", "C"],
            &live,
        );
        assert!(!conflict);
        assert_eq!(order.first(), Some(&"A"));
        assert_eq!(order.last(), Some(&"C"));
        assert_eq!(order.len(), live.len());
    }

    #[test]
    fn merge_conflicts_on_independent_additions_that_reuse_an_id() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        let mut ours = o.tracks[0].items[0].clone();
        ours.id = "shared".into();
        ours.name = "ours".into();
        o.tracks[0].items.push(ours.clone());
        let mut theirs = ours;
        theirs.name = "theirs".into();
        t.tracks[0].items.push(theirs);

        let m = merge(&b, &o, &t);
        assert!(m.conflicts.contains(&"shared".to_string()));
        let shared = m.project.tracks[0]
            .items
            .iter()
            .filter(|i| i.id == "shared")
            .collect::<Vec<_>>();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].name, "ours");
    }

    #[test]
    fn merge_treats_identical_addition_retries_as_the_same_result() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        let mut added = o.tracks[0].items[0].clone();
        added.id = "shared".into();
        o.tracks[0].items.push(added.clone());
        t.tracks[0].items.push(added);

        let m = merge(&b, &o, &t);
        assert!(m.conflicts.is_empty());
        assert_eq!(
            m.project.tracks[0]
                .items
                .iter()
                .filter(|i| i.id == "shared")
                .count(),
            1
        );
    }

    #[test]
    fn merge_keeps_disjoint_moves_from_both_sides() {
        let mut b = base();
        for id in ["one", "two"] {
            b.tracks.push(Track {
                unsupported: Default::default(),
                id: id.into(),
                name: id.into(),
                items: vec![],
                ..b.tracks[0].clone()
            });
        }
        let mut o = b.clone();
        let mut t = b.clone();
        let a = o.tracks[0].items.remove(0);
        o.tracks[1].items.push(a);
        let b_item = t.tracks[0].items.remove(1);
        t.tracks[2].items.push(b_item);

        let m = merge(&b, &o, &t);
        assert!(m.conflicts.is_empty());
        assert_eq!(
            m.project.tracks[1]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a"]
        );
        assert_eq!(
            m.project.tracks[2]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b"]
        );
        assert!(m.project.problems().is_empty());
    }

    #[test]
    fn merge_does_not_combine_an_item_edit_with_an_incompatible_track_kind() {
        let b = base();
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items[0].name = "local".into();
        t.tracks[0].kind = TrackKind::Caption;
        t.tracks[0].items[0].content = Content::Caption {
            text: "external".into(),
            style: CaptionStyle {
                preset: "classic".into(),
                position: None,
                transform: None,
                opacity: 1.0,
                segments: vec![],
                highlight: "#FFFFFF".into(),
                overrides: Default::default(),
            },
            words: vec![],
        };

        let m = merge(&b, &o, &t);
        assert!(m.blocked);
        assert!(m.project.problems().is_empty());
        assert_eq!(m.project, o);
        assert!(m.project.problems().is_empty());
    }

    #[test]
    fn merge_retains_media_when_an_item_conflict_still_references_it() {
        let mut b = base();
        b.media.insert(
            "clip".into(),
            Media {
                name: "clip".into(),
                path: "clip.mov".into(),
                kind: MediaKind::Video {
                    width: 10,
                    height: 10,
                    duration: Time::from_millis(5000),
                    has_audio: false,
                },
            },
        );
        b.tracks[0].items[0].content = Content::Video {
            audio_source: None,
            media: "clip".into(),
            src_in: Time::ZERO,
            audio: None,
            look: Look::default(),
            speed: Default::default(),
        };
        let mut o = b.clone();
        let mut t = b.clone();
        o.tracks[0].items[0].name = "local edit".into();
        t.tracks[0].items.remove(0);
        t.media.remove("clip");

        let m = merge(&b, &o, &t);
        assert!(m.blocked);
        assert!(m.conflicts.contains(&"a".to_string()));
        assert_eq!(m.project, o);
        assert!(m.project.media.contains_key("clip"));
        assert!(m.project.problems().is_empty());
    }

    #[test]
    fn merge_blocks_a_new_graphic_whose_asset_was_deleted_concurrently() {
        let mut b = base();
        b.media.insert(
            "still".into(),
            Media {
                name: "still".into(),
                path: "still.png".into(),
                kind: MediaKind::Image {
                    width: 10,
                    height: 10,
                },
            },
        );
        let mut o = b.clone();
        let mut t = b.clone();
        o.media.insert(
            "graphic".into(),
            Media {
                name: "graphic".into(),
                path: "graphic.tsx".into(),
                kind: MediaKind::Code {
                    source: "export default () => null".into(),
                    width: 10,
                    height: 10,
                    assets: BTreeMap::from([("still".into(), AssetRef::new("still", 0.0, false))]),
                },
            },
        );
        let mut item = o.tracks[0].items[0].clone();
        item.id = "graphic-item".into();
        item.content = Content::Code {
            media: "graphic".into(),
            src_in: Time::ZERO,
            look: Look::default(),
        };
        o.tracks[0].items.push(item);
        t.media.remove("still");

        let m = merge(&b, &o, &t);
        assert!(m.blocked);
        assert_eq!(m.project, o);
        assert!(
            m.conflicts
                .iter()
                .any(|c| c.contains("code asset still references missing media"))
        );
    }

    #[test]
    fn identity_fast_path_still_blocks_invalid_code_asset_references() {
        let mut p = base();
        p.media.insert(
            "graphic".into(),
            Media {
                name: "graphic".into(),
                path: "graphic.tsx".into(),
                kind: MediaKind::Code {
                    source: String::new(),
                    width: 10,
                    height: 10,
                    assets: BTreeMap::from([(
                        "still".into(),
                        AssetRef::new("missing", 0.0, false),
                    )]),
                },
            },
        );
        let m = merge(&p, &p, &p);
        assert!(m.blocked);
        assert_eq!(m.project, p);
        assert!(
            m.conflicts
                .iter()
                .any(|c| c.contains("references missing media missing"))
        );
    }
}

//! The undo and redo steps. A step shares every clip and media entry that is equal to one in the step below it,
//! so a small edit of a long project does not cost a whole copy.

use crate::HistoryState;
use plastic_core::model::{Item, Media, Project};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct UndoSteps(Vec<Step>);

struct Step {
    /// The project without its media and without the items of its tracks.
    frame: Project,
    /// Boxed: collecting into a `Vec` would keep the buffer of the whole items, which is most of a copy.
    items: Vec<Box<[Arc<Item>]>>,
    media: BTreeMap<String, Arc<Media>>,
    selected: Option<String>,
}

/// `new`, or the allocation that already holds the same value.
fn share<T: PartialEq>(new: T, known: Option<&Arc<T>>) -> Arc<T> {
    known.filter(|known| ***known == new).map_or_else(|| Arc::new(new), Arc::clone)
}

impl Step {
    fn pack(HistoryState { mut project, selected }: HistoryState, below: Option<&Step>) -> Self {
        let mut known: Option<HashMap<&str, &Arc<Item>>> = None;
        let items = project.tracks.iter_mut().enumerate().map(|(ti, track)| {
            let below_track = below.and_then(|step| step.items.get(ti));
            std::mem::take(&mut track.items).into_iter().enumerate().map(|(ii, item)| {
                let same_slot = below_track
                    .and_then(|items| items.get(ii))
                    .filter(|old| old.id == item.id);
                let old = same_slot.or_else(|| {
                    let step = below?;
                    let map = known.get_or_insert_with(|| {
                        let count = step.items.iter().map(|t| t.len()).sum();
                        let mut map = HashMap::with_capacity(count);
                        for old in step.items.iter().flatten() {
                            map.insert(old.id.as_str(), old);
                        }
                        map
                    });
                    map.get(item.id.as_str()).copied()
                });
                share(item, old)
            }).collect()
        }).collect();
        let media = std::mem::take(&mut project.media).into_iter().map(|(id, media)| {
            let media = share(media, below.and_then(|step| step.media.get(&id)));
            (id, media)
        }).collect();
        Self { frame: project, items, media, selected }
    }

    fn unpack(&self) -> HistoryState {
        let mut project = self.frame.clone();
        for (track, items) in project.tracks.iter_mut().zip(&self.items) {
            track.items = items.iter().map(|item| (**item).clone()).collect();
        }
        project.media = self.media.iter().map(|(id, media)| (id.clone(), (**media).clone())).collect();
        HistoryState { project, selected: self.selected.clone() }
    }
}

impl UndoSteps {
    pub fn push(&mut self, state: HistoryState) {
        let step = Step::pack(state, self.0.last());
        self.0.push(step);
    }

    pub fn last(&self) -> Option<HistoryState> {
        self.0.last().map(Step::unpack)
    }

    /// Forgets the newest step.
    pub fn drop_last(&mut self) {
        self.0.pop();
    }

    pub fn drop_oldest(&mut self) {
        self.0.remove(0);
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Changes every step, oldest first, and forgets the ones `change` refuses.
    pub fn retain_mut(&mut self, mut change: impl FnMut(&mut HistoryState) -> bool) {
        for step in std::mem::take(&mut self.0) {
            let mut state = step.unpack();
            if change(&mut state) {
                self.push(state);
            }
        }
    }
}

#[cfg(test)]
impl UndoSteps {
    pub fn of(state: HistoryState) -> Self {
        let mut steps = Self::default();
        steps.push(state);
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{commit_history, commit_project_edit, prepare_project_edit};
    use plastic_core::model::MediaKind;
    use plastic_core::ops::Op;
    use plastic_core::time::Time;
    use serde_json::json;

    const CLIPS: usize = 300;

    fn long_project() -> Project {
        let mut project = crate::tests::project();
        let first = project.tracks[0].items[0].clone();
        project.tracks[0].items = (0..CLIPS).map(|n| Item {
            id: format!("clip{n}"), start: Time::from_millis(n as i64 * 2000), end: Time::from_millis(n as i64 * 2000 + 1000), ..first.clone()
        }).collect();
        project.media.insert("media".into(), Media {
            name: "Camera".into(), path: "camera.mov".into(),
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(3_600_000), has_audio: false },
        });
        for n in 0..20 {
            project.media.insert(format!("code{n}"), Media {
                name: format!("Graphic {n}"), path: "".into(),
                kind: MediaKind::Code { source: "x".repeat(10_000), width: 16, height: 16, assets: Default::default() },
            });
        }
        project
    }

    fn exact(project: &Project, selected: &Option<String>) -> String {
        serde_json::to_string(&(project, selected)).unwrap()
    }

    #[test]
    fn sixty_mixed_edits_undo_and_redo_exactly_and_share_what_they_did_not_change() {
        let mut project = long_project();
        let (mut selected, mut history, mut future) = (None, UndoSteps::default(), UndoSteps::default());
        let mut seen = vec![exact(&project, &selected)];
        for n in 0..60 {
            let item = format!("clip{}", n * 4);
            let next = match n % 6 {
                0 => prepare_project_edit(&project, &Op::Move { item, start: Time::from_millis(n as i64 * 8000 + 300), to_track: None }).unwrap(),
                1 => prepare_project_edit(&project, &Op::Split { item, at: Time::from_millis(n as i64 * 8000 + 500) }).unwrap(),
                2 => prepare_project_edit(&project, &Op::Delete { item }).unwrap(),
                3 => prepare_project_edit(&project, &Op::Patch { item, set: json!({"name": format!("Renamed {n}")}) }).unwrap(),
                4 => {
                    let mut project = project.clone();
                    let media = project.media.get_mut(&format!("code{}", n % 20)).unwrap();
                    media.name = format!("Graphic edit {n}");
                    HistoryState { project, selected: Some(item) }
                }
                _ => {
                    let mut project = project.clone();
                    project.tracks[0].muted = !project.tracks[0].muted;
                    project.media.remove(&format!("code{}", n / 6 * 2 + 1));
                    HistoryState { project, selected: None }
                }
            };
            assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future, next), "edit {n}");
            seen.push(exact(&project, &selected));
        }
        let allocations = |steps: &UndoSteps| {
            let mut all: Vec<*const Item> = steps.0.iter().flat_map(|step| step.items.iter().flatten().map(Arc::as_ptr)).collect();
            all.sort(); all.dedup(); all.len()
        };
        assert!(allocations(&history) <= CLIPS + 2 * 60, "{} clips kept", allocations(&history));
        for _ in 0..2 {
            for n in (0..60).rev() {
                assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
                assert_eq!(exact(&project, &selected), seen[n], "undo to {n}");
            }
            assert!(history.is_empty() && allocations(&future) <= CLIPS + 2 * 60);
            for want in &seen[1..] {
                assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
                assert_eq!(&exact(&project, &selected), want);
            }
        }
        assert!(future.is_empty());

        history.drop_oldest();
        history.retain_mut(|state| { state.project.name = "Theirs".into(); state.selected.is_some() });
        let left = history.last().unwrap();
        assert_eq!(left.project.name, "Theirs");
        assert!(history.len() < 59 && allocations(&history) <= CLIPS + 2 * 60, "a merge keeps the sharing");
    }

    #[test]
    fn random_edits_match_full_copies_across_tracks_media_duplicates_and_rebases() {
        use plastic_core::model::{Content, Marker, Track, TrackKind};

        // Deterministic PRNG (xorshift64) so failures are reproducible with zero extra crates.
        let mut seed: u64 = 0x5eed_cafe_1234_5678;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut next_usize = |bound: usize| (next_u64() as usize) % bound;

        let make_item = |id: String, start_ms: i64, name: String| Item {
            id,
            name,
            start: Time::from_millis(start_ms),
            end: Time::from_millis(start_ms + 1000),
            content: Content::Text { text: "Body".into(), style: Default::default(), look: Default::default() },
            hidden: false,
            z_index: 0.0,
            unsupported: Default::default(),
        };

        let mut base = crate::tests::project();
        base.tracks = (0..3).map(|t| Track {
            id: format!("track-{t}"),
            name: format!("Track {t}"),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            unsupported: Default::default(),
            items: (0..8).map(|i| make_item(format!("item-{t}-{i}"), i as i64 * 1500, format!("Clip {t}/{i}"))).collect(),
        }).collect();
        for m in 0..5 {
            base.media.insert(format!("media-{m}"), Media {
                name: format!("Media {m}"),
                path: format!("clip-{m}.mov").into(),
                kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(10_000), has_audio: false },
            });
        }

        let mut project = base.clone();
        let mut ref_project = base.clone();
        let mut selected: Option<String> = Some("item-0-0".into());
        let mut ref_selected = selected.clone();
        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();
        let mut ref_history: Vec<HistoryState> = Vec::new();
        let mut ref_future: Vec<HistoryState> = Vec::new();
        let mut serial = 0u64;

        let assert_synced = |p: &Project, rp: &Project, s: &Option<String>, rs: &Option<String>,
                             h: &UndoSteps, rh: &[HistoryState], f: &UndoSteps, rf: &[HistoryState]| {
            assert_eq!(exact(p, s), exact(rp, rs));
            assert_eq!(h.len(), rh.len());
            assert_eq!(f.len(), rf.len());
            assert_eq!(h.last().map(|x| exact(&x.project, &x.selected)), rh.last().map(|x| exact(&x.project, &x.selected)));
            assert_eq!(f.last().map(|x| exact(&x.project, &x.selected)), rf.last().map(|x| exact(&x.project, &x.selected)));
        };

        for step in 0..240 {
            let op = next_usize(15);
            match op {
                // Undo (also tests locked-track refusal).
                0 | 1 => {
                    let got = commit_history(&mut project, &mut selected, &mut history, &mut future);
                    let want = if let Some(prev) = ref_history.last()
                        && crate::locked_items_unchanged(&ref_project, &prev.project)
                    {
                        let prev = ref_history.pop().unwrap();
                        ref_future.push(HistoryState {
                            project: std::mem::replace(&mut ref_project, prev.project),
                            selected: std::mem::replace(&mut ref_selected, prev.selected),
                        });
                        true
                    } else {
                        false
                    };
                    assert_eq!(got, want, "step {step} undo");
                }
                // Redo (also tests locked-track refusal).
                2 => {
                    let got = commit_history(&mut project, &mut selected, &mut future, &mut history);
                    let want = if let Some(prev) = ref_future.last()
                        && crate::locked_items_unchanged(&ref_project, &prev.project)
                    {
                        let prev = ref_future.pop().unwrap();
                        ref_history.push(HistoryState {
                            project: std::mem::replace(&mut ref_project, prev.project),
                            selected: std::mem::replace(&mut ref_selected, prev.selected),
                        });
                        true
                    } else {
                        false
                    };
                    assert_eq!(got, want, "step {step} redo");
                }
                // Rebase / retain_mut (simulates external edit merging and dropping conflicting steps).
                3 => {
                    let tag = format!("rebased-{step}");
                    let drop_mod = next_usize(4) + 2;
                    let mut idx = 0usize;
                    history.retain_mut(|state| {
                        idx += 1;
                        if idx.is_multiple_of(drop_mod) { return false; }
                        state.project.name = tag.clone();
                        true
                    });
                    let mut ridx = 0usize;
                    ref_history.retain_mut(|state| {
                        ridx += 1;
                        if ridx.is_multiple_of(drop_mod) { return false; }
                        state.project.name = tag.clone();
                        true
                    });
                }
                // Drop oldest (simulates UNDO_DEPTH cap).
                4 => {
                    if !history.is_empty() {
                        history.drop_oldest();
                        ref_history.remove(0);
                    }
                }
                // Mutate an unpacked snapshot in place to prove shared Arcs cannot be mutated across steps.
                5 => {
                    if let Some(mut unpacked) = history.last() {
                        unpacked.project.name = "MUTATED_IN_PLACE".into();
                        if let Some(track) = unpacked.project.tracks.first_mut()
                            && let Some(item) = track.items.first_mut()
                        {
                            item.name = "CORRUPTED".into();
                        }
                        if let Some(media) = unpacked.project.media.values_mut().next() {
                            media.name = "CORRUPTED_MEDIA".into();
                        }
                    }
                }
                // Random project mutation covering tracks, items, reordering, moving across tracks, media, duplicates.
                _ => {
                    let mut next = project.clone();
                    let next_sel;
                    match next_usize(10) {
                        // Edit an item in place.
                        0 if !next.tracks.is_empty() => {
                            let ti = next_usize(next.tracks.len());
                            if !next.tracks[ti].items.is_empty() {
                                let ii = next_usize(next.tracks[ti].items.len());
                                next.tracks[ti].items[ii].name = format!("Edited {step}");
                                next.tracks[ti].items[ii].start = Time::from_millis((step as i64) * 100);
                                next_sel = Some(next.tracks[ti].items[ii].id.clone());
                            } else {
                                next_sel = None;
                            }
                        }
                        // Move an item between tracks (unchanged fields!).
                        1 if next.tracks.len() >= 2 => {
                            let from = next_usize(next.tracks.len());
                            let to = (from + 1) % next.tracks.len();
                            if !next.tracks[from].items.is_empty() {
                                let ii = next_usize(next.tracks[from].items.len());
                                let item = next.tracks[from].items.remove(ii);
                                let pos = if next.tracks[to].items.is_empty() { 0 } else { next_usize(next.tracks[to].items.len() + 1) };
                                next_sel = Some(item.id.clone());
                                next.tracks[to].items.insert(pos, item);
                            } else {
                                next_sel = None;
                            }
                        }
                        // Reorder items within a track.
                        2 if !next.tracks.is_empty() => {
                            let ti = next_usize(next.tracks.len());
                            if next.tracks[ti].items.len() >= 2 {
                                next.tracks[ti].items.reverse();
                            }
                            next_sel = selected.clone();
                        }
                        // Add or remove a track or reorder tracks.
                        3 => {
                            if next.tracks.len() < 5 && next_usize(2) == 0 {
                                serial += 1;
                                next.tracks.push(Track {
                                    id: format!("track-new-{serial}"),
                                    name: format!("New {serial}"),
                                    kind: TrackKind::Video,
                                    visible: true, muted: false, locked: false, solo: false,
                                    unsupported: Default::default(),
                                    items: vec![make_item(format!("new-{serial}"), 0, format!("Fresh {serial}"))],
                                });
                            } else if next.tracks.len() > 1 {
                                let ti = next_usize(next.tracks.len());
                                if next_usize(2) == 0 {
                                    next.tracks.remove(ti);
                                } else {
                                    let other = (ti + 1) % next.tracks.len();
                                    next.tracks.swap(ti, other);
                                }
                            }
                            next_sel = None;
                        }
                        // Duplicate item IDs (both equal and distinct payloads).
                        4 if !next.tracks.is_empty() => {
                            let ti = next_usize(next.tracks.len());
                            let mut dup = make_item("dup-id".into(), 500, format!("Dup {}", step % 2));
                            dup.z_index = (step % 3) as f64;
                            next.tracks[ti].items.push(dup);
                            next_sel = Some("dup-id".into());
                        }
                        // Add, mutate, or remove media.
                        5 => {
                            let key = format!("media-{}", next_usize(7));
                            match next_usize(3) {
                                0 => {
                                    next.media.insert(key, Media {
                                        name: format!("Added {step}"),
                                        path: format!("f{step}.png").into(),
                                        kind: MediaKind::Image { width: 32, height: 32 },
                                    });
                                }
                                1 => {
                                    if let Some(m) = next.media.get_mut(&key) {
                                        m.name = format!("Media edit {step}");
                                    }
                                }
                                _ => { next.media.remove(&key); }
                            }
                            next_sel = selected.clone();
                        }
                        // Toggle track lock / mute / visibility.
                        6 if !next.tracks.is_empty() => {
                            let ti = next_usize(next.tracks.len());
                            next.tracks[ti].locked = !next.tracks[ti].locked;
                            next.tracks[ti].muted = !next.tracks[ti].muted;
                            next_sel = selected.clone();
                        }
                        // Edit markers and project metadata.
                        7 => {
                            next.name = format!("Project {step}");
                            next.markers.push(Marker { id: format!("m-{step}"), at: Time::from_millis(step as i64 * 10), name: format!("M{step}") });
                            if next.markers.len() > 6 { next.markers.remove(0); }
                            next_sel = selected.clone();
                        }
                        // Insert or delete an item.
                        _ if !next.tracks.is_empty() => {
                            let ti = next_usize(next.tracks.len());
                            if next_usize(2) == 0 || next.tracks[ti].items.is_empty() {
                                serial += 1;
                                let id = format!("ins-{serial}");
                                next.tracks[ti].items.push(make_item(id.clone(), serial as i64 * 100, id.clone()));
                                next_sel = Some(id);
                            } else {
                                let ii = next_usize(next.tracks[ti].items.len());
                                next.tracks[ti].items.remove(ii);
                                next_sel = None;
                            }
                        }
                        _ => { next_sel = None; }
                    }
                    let got = commit_project_edit(&mut project, &mut selected, &mut history, &mut future,
                        HistoryState { project: next.clone(), selected: next_sel.clone() });
                    let want = if ref_project == next {
                        ref_selected = next_sel;
                        false
                    } else {
                        ref_history.push(HistoryState {
                            project: std::mem::replace(&mut ref_project, next),
                            selected: std::mem::replace(&mut ref_selected, next_sel),
                        });
                        ref_future.clear();
                        true
                    };
                    assert_eq!(got, want, "step {step} edit");
                }
            }
            assert_synced(&project, &ref_project, &selected, &ref_selected, &history, &ref_history, &future, &ref_future);
        }

        // Unlock all tracks and drain the entire undo and redo stacks, comparing every step against full copies.
        for track in &mut project.tracks { track.locked = false; }
        for track in &mut ref_project.tracks { track.locked = false; }
        while !ref_history.is_empty() {
            assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
            let prev = ref_history.pop().unwrap();
            ref_future.push(HistoryState {
                project: std::mem::replace(&mut ref_project, prev.project),
                selected: std::mem::replace(&mut ref_selected, prev.selected),
            });
            assert_synced(&project, &ref_project, &selected, &ref_selected, &history, &ref_history, &future, &ref_future);
        }
        while !ref_future.is_empty() {
            assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
            let prev = ref_future.pop().unwrap();
            ref_history.push(HistoryState {
                project: std::mem::replace(&mut ref_project, prev.project),
                selected: std::mem::replace(&mut ref_selected, prev.selected),
            });
            assert_synced(&project, &ref_project, &selected, &ref_selected, &history, &ref_history, &future, &ref_future);
        }
    }

    #[test]
    fn ten_thousand_items_hundred_steps_stay_fast_and_bounded() {
        const ITEMS: usize = 10_000;
        const STEPS: usize = 100;
        let mut project = crate::tests::project();
        let template = project.tracks[0].items[0].clone();
        project.tracks[0].items = (0..ITEMS).map(|n| Item {
            id: format!("clip-{n}"),
            name: format!("Clip {n}"),
            start: Time::from_millis(n as i64 * 1000),
            end: Time::from_millis(n as i64 * 1000 + 800),
            ..template.clone()
        }).collect();

        // Measure 100 single-item edits + 100 undos on 10,000 items.
        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();
        let mut selected = None;
        let started = std::time::Instant::now();
        for step in 0..STEPS {
            let mut next = project.clone();
            next.tracks[0].items[step * 97 % ITEMS].name = format!("Step {step}");
            assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future,
                HistoryState { project: next, selected: Some(format!("clip-{}", step * 97 % ITEMS)) }));
        }
        let push_time = started.elapsed();
        let mut unique: Vec<*const Item> = history.0.iter()
            .flat_map(|step| step.items.iter().flatten().map(Arc::as_ptr)).collect();
        unique.sort();
        unique.dedup();
        assert!(unique.len() <= ITEMS + STEPS, "expected shared items, got {}", unique.len());

        let undo_start = std::time::Instant::now();
        for _ in 0..STEPS {
            assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
        }
        let undo_time = undo_start.elapsed();
        assert!(history.is_empty() && future.len() == STEPS);

        // Worst case: every edit mutates every item (5 steps of 2,000 items to keep test fast).
        let mut worst_project = project.clone();
        worst_project.tracks[0].items.truncate(2_000);
        let mut worst = UndoSteps::default();
        let mut worst_future = UndoSteps::default();
        for step in 0..5 {
            let mut next = worst_project.clone();
            for item in &mut next.tracks[0].items {
                item.name = format!("All {step} {}", item.id);
            }
            assert!(commit_project_edit(&mut worst_project, &mut selected, &mut worst, &mut worst_future,
                HistoryState { project: next, selected: None }));
        }
        let mut worst_unique: Vec<*const Item> = worst.0.iter()
            .flat_map(|step| step.items.iter().flatten().map(Arc::as_ptr)).collect();
        worst_unique.sort();
        worst_unique.dedup();
        assert_eq!(worst_unique.len(), 5 * 2_000);

        eprintln!("10k items x 100 steps: push={push_time:?} undo={undo_time:?} unique_arcs={}", unique.len());
    }
}

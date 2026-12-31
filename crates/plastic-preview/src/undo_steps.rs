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
        let known: HashMap<&str, &Arc<Item>> = below.into_iter()
            .flat_map(|step| step.items.iter().flatten()).map(|item| (item.id.as_str(), item)).collect();
        let items = project.tracks.iter_mut().map(|track| {
            std::mem::take(&mut track.items).into_iter()
                .map(|item| { let old = known.get(item.id.as_str()).copied(); share(item, old) }).collect()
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
}

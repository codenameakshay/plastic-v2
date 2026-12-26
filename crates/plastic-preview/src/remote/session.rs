//! One project as the phones edit it: the saved file, an undo stack like the window's, and the changes
//! to send out.
use super::*;
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::time::SystemTime;

const UNDO_STEPS: usize = 100;
const REMEMBERED: usize = 256;
/// Playing pictures kept, about three a second. It covers how far the player runs ahead of the phone.
const KEPT_PICTURES: usize = 12;
/// Marks a saved revision with the phone's own ID for the edit, so a resend after a lost reply is recognised.
const WRITER: &str = "remote:";
/// Marks a revision saved by a command that the phone started. It becomes an undo step like a direct edit.
pub(super) const JOB_WRITER: &str = "remote-job:";
/// The IDs of the last requests of phones, one in a line. The history also has them, but it forgets old revisions,
/// and a phone can come back days after its edit was made and ask for it again.
const RECEIPTS: &str = ".plastic/remote-receipts";

pub(super) fn receipts(dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join(RECEIPTS)).unwrap_or_default();
    text.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

/// Losing one only matters after a restart, so a full disk must not fail the request that it is about.
pub(super) fn keep_receipt(dir: &Path, op: &str) {
    use std::io::Write;
    static RECEIPT_IO: Mutex<()> = Mutex::new(());
    let _guard = lock(&RECEIPT_IO);
    let path = dir.join(RECEIPTS);
    if path.metadata().is_ok_and(|meta| meta.len() > 128 * 1024) {
        let all = receipts(dir);
        let text: String = all[all.len().saturating_sub(1000)..].iter().map(|op| format!("{op}\n")).collect();
        let tmp = dir.join(format!("{RECEIPTS}.{}.tmp", u5_projects::unique_suffix()));
        if std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut file| writeln!(file, "{op}"));
}

/// Validates a phone-generated request ID before it is stored in history or receipts.
pub(super) fn valid_op_id(op: &str) -> bool {
    (8..=64).contains(&op.len()) && op.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub(super) struct Session {
    pub id: String,
    pub dir: PathBuf,
    state: Mutex<Open>,
    /// The last pictures a phone was sent, for scopes and colour picking. They must show what the user sees,
    /// and drawing them again would start another renderer.
    pictures: Mutex<VecDeque<Picture>>,
}

pub(super) struct Picture {
    pub frame: u64,
    pub version: u64,
    pub playing: bool,
    /// Shows an unfinished edit. Only the scope of the phone that makes the edit may use it.
    pub draft: bool,
    /// Shows a comparison: its mode and clip.
    pub compare: Option<(String, Option<String>)>,
    pub size: (u32, u32),
    pub bgra: Vec<u8>,
}

struct Open {
    project: Arc<Project>,
    revision: String,
    stamp: Option<(SystemTime, u64)>,
    undo: Vec<HistoryState>,
    redo: Vec<HistoryState>,
    /// The batch of files whose edits the newest undo step covers.
    batch: Option<String>,
    done: VecDeque<(String, Value)>,
    /// Counts every project this session has held. The player compares it instead of whole projects.
    version: u64,
    /// Last published Mac window state so phones learn about open/close/dirty/read-only changes.
    last_window: Value,
    /// Why the saved project cannot be read, for example after a newer version saved it.
    unreadable: Option<String>,
}

/// What an edit produces: the next project and the item it leaves selected.
pub(super) type Next = (Project, Option<String>);

fn stamp(dir: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(dir.join("project.json")).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Session {
    pub fn open(id: &str, dir: &Path) -> Result<Self> {
        app::AppFiles::check_state_directory(dir)?;
        // The window links old cutouts when it opens a project. Do the same, so both render alike.
        let (files, project) = app::AppFiles::open(dir)?;
        let revision = files.revision.clone();
        let stamp = stamp(dir);
        // Edits that a phone sent before this service restarted, oldest first so new edits evict the oldest ones.
        let mut remembered = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let kept = receipts(dir);
        for op in plastic_core::history::list(dir).unwrap_or_default().into_iter().rev()
            .filter_map(|revision| Some(revision.writer?.strip_prefix(WRITER)?.to_owned()))
            .chain(kept)
        {
            if seen.insert(op.clone()) { remembered.push(op); }
        }
        let start = remembered.len().saturating_sub(REMEMBERED);
        let done = remembered.into_iter().skip(start).map(|op| (op, json!({"repeated": true}))).collect();
        let last_window = mac_window_json(dir);
        Ok(Self {
            id: id.into(), dir: dir.into(),
            state: Mutex::new(Open {
                project: Arc::new(project), revision, stamp, undo: vec![], redo: vec![], batch: None, done, version: 1,
                last_window, unreadable: None,
            }),
            pictures: Default::default(),
        })
    }

    pub fn project(&self) -> (Arc<Project>, u64) {
        let open = lock(&self.state);
        (open.project.clone(), open.version)
    }

    pub fn keep_picture(&self, picture: Picture) { keep(&mut lock(&self.pictures), picture); }

    /// The kept picture of this frame of the saved project as RGBA, or one that played at most `reach` frames away.
    pub fn kept_rgba(&self, frame: u64, reach: u64, draft: bool, compare: Option<(&str, Option<&str>)>) -> Option<((u32, u32), Vec<u8>)> {
        let version = self.version();
        let pictures = lock(&self.pictures);
        let picture = nearest(&pictures, version, frame, reach, draft, compare)?;
        Some((picture.size, picture.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()))
    }

    pub fn version(&self) -> u64 {
        lock(&self.state).version
    }

    pub fn snapshot(&self) -> Value {
        let open = lock(&self.state);
        let mut body = self.brief(&open);
        body["project"] = serde_json::to_value(&*open.project).unwrap_or_default();
        body
    }

    /// The snapshot without the project, for a phone that may still have it.
    pub fn summary(&self) -> Value { self.brief(&lock(&self.state)) }

    fn brief(&self, open: &Open) -> Value {
        let mut body = open.status();
        body["frames"] = json!(frame_count(&open.project));
        body["dirty_on_mac"] = json!(window_state(&self.dir).is_some_and(|state| state["dirty"] == true));
        body["mac_window"] = open.window_json(&self.dir);
        body
    }

    /// Takes in edits made elsewhere.
    pub fn poll(&self, remote: &Remote) {
        if !self.dir.is_dir() {
            lock(&remote.sessions).remove(&self.id);
            remote.emit(Some(&self.id), "problem", json!({"project": self.id, "message": "This project was moved or deleted on your Mac."}));
            return;
        }
        let mut open = lock(&self.state);
        if stamp(&self.dir) != open.stamp && let Err(error) = self.refresh(&mut open, remote) {
            remote.emit(Some(&self.id), "problem", json!({"project": self.id, "message": format!("{error:#}")}));
        }
        let now_window = open.window_json(&self.dir);
        if now_window != open.last_window {
            open.last_window = now_window.clone();
            remote.emit(Some(&self.id), "mac.window", json!({"project": self.id, "mac_window": now_window}));
        }
    }

    fn refresh(&self, open: &mut Open, remote: &Remote) -> Result<()> {
        let now = stamp(&self.dir);
        if now == open.stamp { return Ok(()); }
        // Before reading, so a file that cannot be read is reported once and not at every look.
        open.stamp = now;
        let (disk, revision) = app::read_project(&self.dir).inspect_err(|error| open.unreadable = Some(format!("{error:#}")))?;
        open.unreadable = None;
        if revision == open.revision { return Ok(()); }
        let base = open.project.clone();
        let ours = plastic_core::history::list(&self.dir).is_ok_and(|list| {
            list.first().and_then(|newest| newest.writer.as_deref()).is_some_and(|writer| writer.starts_with(JOB_WRITER))
        });
        if ours {
            open.remember(HistoryState { project: (*base).clone(), selected: None });
        } else {
            rebase_states(&mut open.undo, &base, &disk);
            rebase_states(&mut open.redo, &base, &disk);
        }
        self.adopt(open, remote, disk, revision, None);
        Ok(())
    }

    fn adopt(&self, open: &mut Open, remote: &Remote, next: Project, revision: String, op: Option<&str>) {
        let before = std::mem::replace(&mut open.project, Arc::new(next));
        let base = std::mem::replace(&mut open.revision, revision);
        open.version += 1;
        let mut change = difference(&before, &open.project);
        change["base"] = json!(base);
        // Tells the phone which of its waiting edits this change contains.
        change["op"] = json!(op);
        change["frames"] = json!(frame_count(&open.project));
        merge_into(&mut change, open.status());
        change["project"] = json!(self.id);
        remote.emit(Some(&self.id), "project.changed", change);
    }

    /// Makes one undoable, saved edit. `edit` may run again on a newer project if another writer got in first,
    /// so it must only read its argument. A repeated `op` returns the first answer and changes nothing.
    pub fn change(
        &self, remote: &Remote, op: &str, label: &str, edit: impl Fn(&Project) -> Result<Next>,
    ) -> Result<Value> {
        self.change_extra(remote, op, label, |project| {
            let (next, selected) = edit(project)?;
            Ok((next, selected, Value::Null))
        })
    }

    /// Like `change`, but merges `extra` fields into the stored reply before caching `op` so retries receive them too.
    pub fn change_extra(
        &self, remote: &Remote, op: &str, label: &str,
        edit: impl Fn(&Project) -> Result<(Project, Option<String>, Value)>,
    ) -> Result<Value> {
        self.commit(remote, op, label, |open| edit(&open.project), |open, before| {
            // Files chosen together are one undo step, as on the Mac.
            let batch = op.strip_prefix("batch-").and_then(|rest| rest.split_once('-')).map(|(batch, _)| batch.to_owned());
            if batch.is_none() || batch != open.batch { open.remember(before); }
            open.batch = batch;
        })
    }

    /// Like `change`, but refuses if the project moved past `expected_revision` (retries still return the first answer).
    pub fn change_if_revision(&self, remote: &Remote, op: &str, expected: &str, label: &str, edit: impl Fn(&Project) -> Result<Next>) -> Result<Value> {
        self.commit(remote, op, label, |open| { anyhow::ensure!(open.revision == expected, "The project changed since the preview. Run the preview again."); let (next, sel) = edit(&open.project)?; Ok((next, sel, Value::Null)) }, |open, before| { open.remember(before); open.batch = None; })
    }

    /// `seen` is the revision that the phone showed. Another one now means that someone else edited since, and the
    /// newest step may be theirs.
    pub fn step(&self, remote: &Remote, op: &str, back: bool, seen: Option<&str>) -> Result<Value> {
        let label = if back { "undo from iPhone" } else { "redo from iPhone" };
        self.commit(remote, op, label, |open| {
            anyhow::ensure!(seen.is_none_or(|seen| seen == open.revision),
                "The project changed in the meantime, so nothing was {}. Look at it, then try again.", if back { "undone" } else { "redone" });
            let state = if back { open.undo.last() } else { open.redo.last() }
                .context(if back { "Nothing to undo." } else { "Nothing to redo." })?;
            anyhow::ensure!(locked_items_unchanged(&open.project, &state.project),
                "That would change a locked track. Unlock it first.");
            Ok((state.project.clone(), state.selected.clone(), Value::Null))
        }, |open, before| {
            let (from, to) = if back { (&mut open.undo, &mut open.redo) } else { (&mut open.redo, &mut open.undo) };
            from.pop();
            open.batch = None;
            to.push(before);
        })
    }

    /// Undoes the newest edit only while the project is still at `expected_revision`.
    /// A retry with the same `op` returns the stored answer even after the revision moved on.
    pub fn undo_if_revision(&self, remote: &Remote, op: &str, expected_revision: &str) -> Result<Value> {
        self.commit(remote, op, "undo from iPhone", |open| {
            anyhow::ensure!(open.revision == expected_revision,
                "The project changed after that. Use Undo to go back step by step.");
            let state = open.undo.last().context("Nothing to undo.")?;
            anyhow::ensure!(locked_items_unchanged(&open.project, &state.project),
                "That would change a locked track. Unlock it first.");
            Ok((state.project.clone(), state.selected.clone(), Value::Null))
        }, |open, before| {
            open.undo.pop();
            open.batch = None;
            open.redo.push(before);
        })
    }

    /// Replaces the newest edit with one built on the state before it, leaving a single undo step.
    /// Refuses if the project moved past `expected_revision`; retries with the same `op` return the first answer.
    pub fn replace_last_if_revision(
        &self, remote: &Remote, op: &str, expected_revision: &str, label: &str,
        edit: impl Fn(&Project) -> Result<Next>,
    ) -> Result<Value> {
        self.commit(remote, op, label, |open| {
            anyhow::ensure!(open.revision == expected_revision,
                "The project changed after that. Use Undo to go back step by step.");
            let previous = open.undo.last().context("Nothing to undo.")?;
            let (project, selected) = edit(&previous.project)?;
            anyhow::ensure!(locked_items_unchanged(&open.project, &project),
                "That would change a locked track. Unlock it first.");
            Ok((project, selected, Value::Null))
        }, |open, _before| {
            open.redo.clear();
            open.batch = None;
        })
    }

    fn commit(
        &self, remote: &Remote, op: &str, label: &str,
        next: impl Fn(&Open) -> Result<(Project, Option<String>, Value)>,
        record: impl FnOnce(&mut Open, HistoryState),
    ) -> Result<Value> {
        anyhow::ensure!(valid_op_id(op), "The edit needs an ID.");
        for attempt in 0.. {
            let mut open = lock(&self.state);
            if let Some((_, answer)) = open.done.iter().find(|(done, _)| done == op) {
                return Ok(answer.clone());
            }
            if receipts(&self.dir).iter().any(|done| done == op) {
                return Ok(json!({"repeated": true}));
            }
            self.refresh(&mut open, remote)?;
            let (project, selected, extra) = next(&open)?;
            if project == *open.project {
                return Ok(self.answer(&mut open, op, selected, false, extra));
            }
            let problems = project.problems();
            anyhow::ensure!(problems.is_empty(), "{}", problems.join("; "));
            let checks = graphic_edit::changed_sources(&open.project, &project);
            if !checks.is_empty() {
                let expected_revision = open.revision.clone();
                // Validation spawns Node/Chromium; never hold the session state lock across it.
                drop(open);
                graphic_edit::validate(&repo_root(), &self.dir, &checks, &plastic_media::cancel::Cancel::new())?;
                open = lock(&self.state);
                if let Some((_, answer)) = open.done.iter().find(|(done, _)| done == op) {
                    return Ok(answer.clone());
                }
                if open.revision != expected_revision {
                    if attempt < 5 { continue; }
                    anyhow::bail!("The project changed while checking the edit. Try again.");
                }
            }
            match plastic_core::history::save_timeline_if_revision_as(
                &project, &self.dir, label, &open.revision, Some(&format!("{WRITER}{op}")),
            ) {
                Ok(_) => {}
                Err(error) if is_stale_save(&error) && attempt < 5 => {
                    open.stamp = None;
                    continue;
                }
                Err(error) => return Err(error),
            }
            keep_receipt(&self.dir, op);
            let before = HistoryState { project: (*open.project).clone(), selected: None };
            record(&mut open, before);
            let file = plastic_core::model::ProjectFile::new(project.clone());
            let revision = plastic_core::merge::revision(&serde_json::to_vec_pretty(&file)?);
            open.stamp = stamp(&self.dir);
            self.adopt(&mut open, remote, project, revision, Some(op));
            return Ok(self.answer(&mut open, op, selected, true, extra));
        }
        unreachable!("the loop returns or fails")
    }

    fn answer(&self, open: &mut Open, op: &str, selected: Option<String>, changed: bool, extra: Value) -> Value {
        let mut answer = match extra {
            Value::Object(map) => Value::Object(map),
            _ => json!({}),
        };
        merge_into(&mut answer, open.status());
        answer["selected"] = json!(selected);
        answer["changed"] = json!(changed);
        open.done.push_back((op.into(), answer.clone()));
        if open.done.len() > REMEMBERED { open.done.pop_front(); }
        answer
    }
}

/// Pictures from before a jump or an edit go away. A paused one stands alone.
fn keep(pictures: &mut VecDeque<Picture>, picture: Picture) {
    if !picture.playing || pictures.back().is_some_and(|last| !last.playing || last.version != picture.version || last.frame >= picture.frame) {
        pictures.clear();
    }
    pictures.push_back(picture);
    if pictures.len() > KEPT_PICTURES { pictures.pop_front(); }
}

fn nearest<'a>(
    pictures: &'a VecDeque<Picture>, version: u64, frame: u64, reach: u64, draft: bool, compare: Option<(&str, Option<&str>)>,
) -> Option<&'a Picture> {
    pictures.iter().filter(|kept| kept.version == version && kept.compare.as_ref().map(|(mode, item)| (mode.as_str(), item.as_deref())) == compare && (draft || !kept.draft) && kept.frame.abs_diff(frame) <= if kept.playing { reach } else { 0 })
        .min_by_key(|kept| kept.frame.abs_diff(frame))
}

impl Open {
    /// Adds an undo step.
    fn remember(&mut self, before: HistoryState) {
        self.undo.push(before);
        if self.undo.len() > UNDO_STEPS { self.undo.remove(0); }
        self.redo.clear();
        self.batch = None;
    }

    /// The Mac window, and why the phone cannot edit, if that is so.
    fn window_json(&self, dir: &Path) -> Value {
        let mut window = mac_window_json(dir);
        if let Some(why) = &self.unreadable {
            window["read_only"] = json!(true);
            window["read_only_reason"] = json!(format!("Your Mac can't read this project now. {why}"));
        }
        window
    }

    fn status(&self) -> Value {
        json!({"revision": self.revision, "can_undo": !self.undo.is_empty(), "can_redo": !self.redo.is_empty()})
    }
}

/// The open window's published state, if a window has this project open.
pub(super) fn window_state(dir: &Path) -> Option<Value> {
    plastic_core::external_writer::has_live_window_lease(&dir.join(".plastic")).then_some(())?;
    serde_json::from_slice(&std::fs::read(dir.join(".plastic/app.json")).ok()?).ok()
}

/// Summary of the Mac window state safe to send to a phone (no filesystem paths).
pub(super) fn mac_window_json(dir: &Path) -> Value {
    let Some(state) = window_state(dir) else {
        return json!({
            "open": false,
            "dirty": false,
            "read_only": false,
            "conflict_count": 0,
            "conflicts": [],
            "merge_blocked": false,
            "closing": false,
        });
    };
    let conflicts = state["conflicts"].as_array().cloned().unwrap_or_default();
    let conflict_count = state["conflict_count"].as_u64().unwrap_or(conflicts.len() as u64);
    json!({
        "open": true,
        "dirty": state["dirty"] == true,
        "read_only": state["read_only"] == true,
        "read_only_reason": state["read_only_reason"],
        "prompt": state["prompt"],
        "conflict_count": conflict_count,
        "conflicts": conflicts,
        "merge_blocked": state["merge_blocked"] == true,
        "closing": state["closing"] == true,
        "active": state["active"] == true,
        "revision": state["revision"],
        "preview_quality": state["preview_quality"],
        "status": state["status"],
        "command_error": state["command_error"],
    })
}

fn merge_into(target: &mut Value, extra: Value) {
    if let (Some(target), Value::Object(extra)) = (target.as_object_mut(), extra) {
        target.extend(extra);
    }
}

/// What changed, small enough for a phone on a slow network. Tracks are sent without items when only items
/// changed; items are sent whole.
fn difference(before: &Project, after: &Project) -> Value {
    type Items<'a> = BTreeMap<&'a str, (&'a str, &'a plastic_core::model::Item)>;
    fn items(project: &Project) -> Items<'_> {
        project.tracks.iter().flat_map(|track| track.items.iter().map(|item| (item.id.as_str(), (track.id.as_str(), item)))).collect()
    }
    fn tracks(project: &Project) -> Vec<Value> {
        project.tracks.iter().map(|track| {
            let mut track = track.clone();
            track.items.clear();
            serde_json::to_value(track).unwrap_or_default()
        }).collect()
    }
    let (old, new) = (items(before), items(after));
    let upsert: Vec<_> = new.iter().filter(|(id, item)| old.get(*id) != Some(item))
        .map(|(_, (track, item))| json!({"track": track, "item": item})).collect();
    let removed: Vec<_> = old.keys().filter(|id| !new.contains_key(*id)).collect();
    let mut change = json!({"items": upsert, "removed": removed});
    let tracks_after = tracks(after);
    if tracks(before) != tracks_after { change["tracks"] = json!(tracks_after); }
    let media: BTreeMap<_, _> = after.media.iter().filter(|(id, media)| before.media.get(*id) != Some(media)).collect();
    if !media.is_empty() { change["media"] = json!(media); }
    let media_removed: Vec<_> = before.media.keys().filter(|id| !after.media.contains_key(*id)).collect();
    if !media_removed.is_empty() { change["media_removed"] = json!(media_removed); }
    if before.markers != after.markers { change["markers"] = json!(after.markers); }
    if before.canvas != after.canvas { change["canvas"] = json!(after.canvas); }
    if before.name != after.name { change["name"] = json!(after.name); }
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(frame: u64, playing: bool) -> Picture { Picture { frame, version: 1, playing, draft: false, compare: None, size: (1, 1), bgra: vec![] } }

    #[test]
    fn a_scope_gets_the_picture_on_the_phone_and_a_saved_frame_only_the_exact_one() {
        let mut kept = VecDeque::new();
        for frame in (0..=200).step_by(10) { keep(&mut kept, picture(frame, true)); }
        assert_eq!(kept.len(), KEPT_PICTURES);
        let find = |frame, reach| nearest(&kept, 1, frame, reach, false, None).map(|found| found.frame);
        assert_eq!(find(143, 10), Some(140));
        assert_eq!(find(143, 0), None);
        assert_eq!(find(150, 0), Some(150));
        assert_eq!(find(20, 10), None, "too long ago");
        assert!(nearest(&kept, 2, 150, 10, false, None).is_none(), "another version of the project");
        keep(&mut kept, picture(30, true));
        assert_eq!(kept.len(), 1, "a jump back starts again");
        keep(&mut kept, picture(31, false));
        assert_eq!((kept.len(), nearest(&kept, 1, 32, 10, false, None).is_none()), (1, true));
        keep(&mut kept, Picture { draft: true, ..picture(31, false) });
        assert!(nearest(&kept, 1, 31, 0, false, None).is_none() && nearest(&kept, 1, 31, 0, true, None).is_some());
    }

    fn temp_session() -> (Arc<Remote>, Arc<Session>, crate::PreviewCache) {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let dir = scratch.path.join("demo.plastic");
        let mut project = crate::tests::project();
        for track in &mut project.tracks {
            track.items.clear();
        }
        project.save_new(&dir).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let session = Arc::new(Session::open("p", &dir).unwrap());
        (remote, session, scratch)
    }

    #[test]
    fn change_extra_preserves_extra_fields_on_retry() {
        let (remote, session, _scratch) = temp_session();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let run = || {
            session.change_extra(&remote, "op-extra-001", "Rename", |project| {
                calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut next = project.clone();
                next.name = "Renamed".into();
                Ok((next, Some("sel-1".into()), json!({"track": "track-2", "count": 3})))
            }).unwrap()
        };
        let first = run();
        let second = run();
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(first, second);
        assert_eq!(second["track"], json!("track-2"));
        assert_eq!(second["count"], json!(3));
        assert_eq!(second["selected"], json!("sel-1"));
        assert_eq!(second["changed"], json!(true));
    }

    #[test]
    fn undo_and_replace_last_if_revision_are_atomic_and_retry_safe() {
        let (remote, session, _scratch) = temp_session();
        let initial_name = session.project().0.name.clone();
        let first = session.change(&remote, "op-step-0001", "Rename 1", |project| {
            let mut next = project.clone();
            next.name = "Step 1".into();
            Ok((next, None))
        }).unwrap();
        let rev1 = first["revision"].as_str().unwrap().to_owned();

        // A failing undo_if_revision must not poison the op ID for later retries.
        let bad_op = "op-undo-poison-check";
        assert!(session.undo_if_revision(&remote, bad_op, "wrong-revision").is_err());
        let second = session.change(&remote, "op-step-0002", "Rename 2", |project| {
            let mut next = project.clone();
            next.name = "Step 2".into();
            Ok((next, None))
        }).unwrap();
        let rev2 = second["revision"].as_str().unwrap().to_owned();
        assert!(session.undo_if_revision(&remote, bad_op, &rev1).is_err());
        assert_eq!(session.project().0.name, "Step 2");

        // Replacing the last edit accepts a 64-char op ID and leaves one undo step to Step 1.
        let max_op = "a".repeat(64);
        let replaced = session.replace_last_if_revision(&remote, &max_op, &rev2, "Replace 2", |previous| {
            assert_eq!(previous.name, "Step 1");
            let mut next = previous.clone();
            next.name = "Step 2B".into();
            Ok((next, None))
        }).unwrap();
        let retry = session.replace_last_if_revision(&remote, &max_op, &rev2, "Replace 2", |_| {
            panic!("retry must return stored answer")
        }).unwrap();
        assert_eq!(replaced, retry);
        assert_eq!(session.project().0.name, "Step 2B");

        // Undoing twice returns to Step 1 then initial_name.
        let rev2b = replaced["revision"].as_str().unwrap().to_owned();
        let undone = session.undo_if_revision(&remote, "op-undo-valid-1", &rev2b).unwrap();
        assert_eq!(undone, session.undo_if_revision(&remote, "op-undo-valid-1", &rev2b).unwrap());
        assert_eq!(session.project().0.name, "Step 1");
        session.step(&remote, "op-undo-valid-2", true, None).unwrap();
        assert_eq!(session.project().0.name, initial_name);
        assert!(session.step(&remote, "op-undo-valid-3", true, None).is_err());
    }

    fn rename(session: &Session, remote: &Remote, op: &str, name: &str) -> Value {
        session.change(remote, op, "Rename", |project| Ok((Project { name: name.into(), ..project.clone() }, None))).unwrap()
    }

    #[test]
    fn an_undo_that_waited_does_not_take_back_what_another_phone_did() {
        let (remote, session, _scratch) = temp_session();
        let seen = rename(&session, &remote, "op-phone-a-1", "A")["revision"].as_str().unwrap().to_owned();
        rename(&session, &remote, "op-phone-b-1", "B");
        assert!(session.step(&remote, "op-undo-a-01", true, Some(&seen)).is_err());
        assert_eq!(session.project().0.name, "B");
        let now = session.snapshot()["revision"].as_str().unwrap().to_owned();
        session.step(&remote, "op-undo-b-01", true, Some(&now)).unwrap();
        assert_eq!(session.project().0.name, "A");
    }

    #[test]
    fn an_edit_that_is_asked_for_again_after_a_restart_and_a_long_history_is_not_made_twice() {
        let (remote, session, _scratch) = temp_session();
        rename(&session, &remote, "op-long-ago-1", "First");
        for n in 0..40 { rename(&session, &remote, &format!("op-later-{n:04}"), &format!("Later {n}")); }
        let ours = |list: Vec<plastic_core::history::Revision>| list.iter().any(|one| one.writer.as_deref() == Some("remote:op-long-ago-1"));
        assert!(!ours(plastic_core::history::list(&session.dir).unwrap()), "the history still has it, so this proves nothing");
        let again = Session::open("p", &session.dir).unwrap();
        assert_eq!(rename(&again, &remote, "op-long-ago-1", "First")["repeated"], json!(true));
        assert_eq!(again.project().0.name, "Later 39");
    }

    #[test]
    fn restart_keeps_newest_receipts_and_evicts_oldest_first() {
        let (remote, session, _scratch) = temp_session();
        for n in 0..300 {
            keep_receipt(&session.dir, &format!("op-old-{n:04}"));
        }
        let again = Session::open("p", &session.dir).unwrap();
        // A new edit evicts the oldest in-memory receipt, never the newest pre-restart one.
        rename(&again, &remote, "op-after-0001", "After");
        let newest_before_restart = "op-old-0299";
        assert_eq!(rename(&again, &remote, newest_before_restart, "Dup")["repeated"], json!(true));
        // Even an older receipt beyond REMEMBERED is still recognised from disk.
        assert_eq!(rename(&again, &remote, "op-old-0000", "VeryOld")["repeated"], json!(true));
        assert_eq!(again.project().0.name, "After");
    }

    #[test]
    fn poll_problem_event_includes_project_id() {
        let (remote, session, _scratch) = temp_session();
        let mut events = remote.events.subscribe();
        std::fs::remove_dir_all(&session.dir).unwrap();
        session.poll(&remote);
        let event = events.try_recv().expect("problem event");
        let body: Value = serde_json::from_str(&event.body).unwrap();
        assert_eq!(body["event"], json!("problem"));
        assert_eq!(body["project"], json!("p"));
    }
}

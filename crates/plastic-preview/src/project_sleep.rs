use super::{Preview, PreviewCache, spawn_renderer};
use crate::media_details::{FilmKey, Filmstrips};
use anyhow::Result;
use gpui::{RenderImage, Window};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WARM_WINDOWS: usize = 4;
const RECENT_COMMAND: u64 = 2_000;

/// The renderer runs in a separate process for each project. The project lock
/// prevents duplicate editors; a live window advertises its project to peers.
pub(crate) struct WindowSession {
    entry: PathBuf,
    _session_lease: File,
    _build_lease: File,
    _lease: File,
    last_check: Instant,
    last_active: u64,
    last_targeted: u64,
    active: bool,
    pub(crate) slept_inactive: bool,
    audio: crate::audio_out::EditorAudioLease,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl WindowSession {
    pub(crate) fn registry(&self) -> &Path {
        self.entry.parent().expect("editor registration has a parent")
    }

    pub(crate) fn register(project: &Path) -> Result<Self> {
        let (lease, session_lease, build_lease) = plastic_core::external_writer::register_window(project)?;
        let home = std::env::var_os("HOME").map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| anyhow::anyhow!("HOME must be an absolute path"))?;
        let registry = home.join("Library/Application Support/plastic/editor-windows");
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&registry)?;
        let entry = registry.join(std::process::id().to_string());
        let session = Self {
            entry, _session_lease: session_lease, _build_lease: build_lease, _lease: lease, last_check: Instant::now(),
            last_active: 0, last_targeted: now_ms(), active: false, slept_inactive: false,
            audio: crate::audio_out::EditorAudioLease::open(&registry.join("audio.lock"))?,
        };
        crate::app::atomic_json(&session.entry, &json!(project))?;
        Ok(session)
    }

    pub(crate) fn activate(&mut self, active: bool) -> bool {
        self.audio.update(active);
        let raised = active && !self.active;
        if raised {
            self.last_active = now_ms();
        }
        self.active = active;
        raised
    }

    pub(crate) fn targeted(&mut self) {
        self.last_targeted = now_ms();
    }

    pub(crate) fn publish(&self, state: &mut Value, pinned: bool) {
        state["writer_build_id"] = json!(plastic_core::external_writer::BUILD_ID);
        state["last_active"] = json!(self.last_active);
        state["last_targeted"] = json!(self.last_targeted);
        state["keep_awake"] = json!(pinned);
        state["sleep_reason"] = if state["asleep"] == true {
            json!(if self.slept_inactive { "inactive" } else { "explicit" })
        } else { Value::Null };
    }

    // Hold this through publication so two processes cannot evict against
    // different copies of the same warm-window count.
    pub(crate) fn sleep_permit(&mut self) -> Option<File> {
        if self.active || self.last_check.elapsed() < Duration::from_millis(500)
            || now_ms().saturating_sub(self.last_targeted) < RECENT_COMMAND
        {
            return None;
        }
        self.last_check = Instant::now();
        let dir = self.entry.parent()?;
        let permit = OpenOptions::new().create(true).truncate(false).write(true)
            .open(dir.join("evict.lock")).ok()?;
        permit.try_lock().ok()?;
        let entries = fs::read_dir(dir).ok()?;
        let windows = entries.flatten().filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let project: PathBuf = serde_json::from_slice(&fs::read(entry.path()).ok()?).ok()?;
            let dir = project.join(".plastic");
            if !plastic_core::external_writer::has_live_window_lease(&dir) {
                return None;
            }
            let state: Value = serde_json::from_slice(&fs::read(dir.join("app.json")).ok()?).ok()?;
            (state["pid"].as_u64() == Some(u64::from(pid))).then_some((pid, state))
        });
        (sleep_candidates(windows, now_ms()).first() == Some(&std::process::id()))
            .then_some(permit)
    }
}

impl Drop for WindowSession {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.entry);
    }
}

fn sleep_candidates(windows: impl Iterator<Item = (u32, Value)>, now: u64) -> Vec<u32> {
    let mut warm = 0usize;
    let mut eligible = Vec::new();
    for (pid, state) in windows {
        if state["asleep"] != false { continue; }
        warm += 1;
        let last_targeted = state["last_targeted"].as_u64().unwrap_or(0);
        if state["active"] == false && state["keep_awake"] == false
            && now.saturating_sub(last_targeted) >= RECENT_COMMAND
        {
            eligible.push((state["last_active"].as_u64().unwrap_or(0), last_targeted, pid));
        }
    }
    eligible.sort_unstable();
    eligible.into_iter().take(warm.saturating_sub(WARM_WINDOWS))
        .map(|(_, _, pid)| pid).collect()
}

#[cfg(test)]
#[path = "n3_windows_sleep.rs"]
pub(crate) mod n3_windows_sleep;

pub(crate) fn sleep_blocker(
    exporting: bool, playing: bool, transcribing: bool, source_open: bool,
) -> Option<&'static str> {
    match (exporting, playing, transcribing, source_open) {
        (true, _, _, _) => Some("Cannot sleep while exporting"),
        (_, true, _, _) => Some("Cannot sleep while playing"),
        (_, _, true, _) => Some("Cannot sleep while generating captions"),
        (_, _, _, true) => Some("Close the source preview before sleeping"),
        _ => None,
    }
}

fn sleep_target(target: u64, displayed: Option<u64>, inactive: bool) -> u64 {
    if inactive { target } else { displayed.unwrap_or(target) }
}

fn image_bytes(image: &RenderImage) -> usize {
    image.as_bytes(0).map_or(0, <[u8]>::len)
}

/// Lets sleep drop the filmstrip worker and evict every resident GPUI image,
/// including tiles from timeline ranges that are no longer visible.
pub struct FilmPreview {
    root: PathBuf,
    worker: Option<Filmstrips>,
    requested: Option<FilmKey>,
    resident: BTreeSet<FilmKey>,
}

impl FilmPreview {
    pub fn new(root: PathBuf) -> Self {
        let worker = Some(Filmstrips::new(root.clone()));
        Self {
            root,
            worker,
            requested: None,
            resident: BTreeSet::new(),
        }
    }

    pub fn block(&self, blocked: bool) {
        if let Some(worker) = &self.worker {
            worker.block(blocked);
        }
    }

    pub fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(Filmstrips::busy)
    }

    pub fn request(&mut self, key: FilmKey, path: &Path) -> bool {
        if self
            .worker
            .as_mut()
            .is_some_and(|w| w.request(key.clone(), path))
        {
            self.requested = Some(key);
            return true;
        }
        false
    }

    pub fn drain(&mut self, evict: impl FnOnce(Arc<RenderImage>)) -> bool {
        let Some(worker) = &mut self.worker else {
            return false;
        };
        let changed = worker.drain(evict);
        if !worker.busy()
            && let Some(key) = self.requested.take()
        {
            self.resident.retain(|key| worker.image(key).is_some());
            if worker.image(&key).is_some() {
                self.resident.insert(key);
            }
        }
        changed
    }

    pub fn image(&self, key: &FilmKey) -> Option<Arc<RenderImage>> {
        self.worker.as_ref()?.image(key)
    }

    fn bytes(&self) -> usize {
        self.resident
            .iter()
            .filter_map(|key| self.image(key))
            .map(|image| image_bytes(&image))
            .sum()
    }

    fn release(&mut self, window: &mut Window) {
        if let Some(worker) = self.worker.take() {
            worker.block(true);
            for key in std::mem::take(&mut self.resident) {
                if let Some(image) = worker.image(&key) {
                    let _ = window.drop_image(image);
                }
            }
        }
        self.requested = None;
    }

    fn wake(&mut self) {
        self.worker = Some(Filmstrips::new(self.root.clone()));
    }

    pub(crate) fn stop_worker(&mut self) {
        if let Some(worker) = &mut self.worker {
            worker.stop_worker();
        }
    }

    pub(crate) fn stop(&mut self, window: &mut Window) {
        self.release(window);
    }
}

impl Preview {
    pub(crate) fn asleep(&self) -> bool {
        self.renderer.borrow().is_none()
    }

    pub(crate) fn sleep_preview(&mut self, window: &mut Window, inactive: bool) {
        if self.asleep() {
            return;
        }
        self.timeline_scrub = None;
        // Manual sleep preserves the visible picture. Automatic eviction must
        // not discard the user's requested seek if a render is still pending.
        let displayed = (self.error.is_none() && self.image.is_some() && self.shown < self.total)
            .then_some(self.shown);
        self.target = sleep_target(self.target, displayed, inactive);
        self.pause();
        self.filmstrips.block(true);
        self.media_cache.block(true);
        if let Some(source) = &mut self.source_preview {
            source.release_decoder();
        }
        self.close_source_preview(window);
        // RendererLifetime cancels and joins the worker, dropping its Frames
        // (and therefore its video pipes, compositor textures and CPU caches).
        drop(self.renderer.borrow_mut().take());
        if let Ok(mut ahead) = self.ahead.lock() {
            ahead.invalidate();
        }
        while self.results.try_recv().is_ok() {}
        if let Some(image) = self.image.take() {
            let _ = window.drop_image(image);
        }
        self.shown = u64::MAX;
        self.in_flight = false;
        self.painters = None;
        self.frame_cache = None;
        self.filmstrips.release(window);
        // Unregister media so drain evicts thumbnails (including retired
        // entries) and cannot resurrect a result one of its jobs just sent.
        let empty = plastic_core::model::Project {
            id: String::new(),
            name: String::new(),
            canvas: self.project.canvas,
            media: Default::default(),
            tracks: vec![],
            markers: vec![],
            provenance: None,
        };
        self.media_cache.update(&empty, &self.dir);
        self.media_cache.drain(|image| {
            let _ = window.drop_image(image);
        });
        self.chrome.timeline_art.project_changed();
    }

    pub(crate) fn wake_preview(&mut self) -> Result<()> {
        anyhow::ensure!(!self.read_only(), "read-only project cannot restart preview workers");
        if !self.asleep() {
            return Ok(());
        }
        let project = self.draft.as_deref().unwrap_or(&self.project).clone();
        let (requests, projects, results, detection, ahead, worker) =
            spawn_renderer(self.dir.clone(), project, PreviewCache::new(false)?);
        self.windows.slept_inactive = false;
        self.windows.targeted();
        (self.requests, self.projects, self.results, self.ahead) =
            (requests, projects, results, ahead);
        self.detection = detection;
        self.subject_reports = Default::default();
        *self.renderer.borrow_mut() = Some(worker);
        self.renderer_disconnected = false;
        self.error = None;
        self.filmstrips.wake();
        self.media_cache.update(&self.project, &self.dir);
        self.media_cache.block(false);
        self.chrome.timeline_art.media_changed();
        let target = self.target;
        self.seek(target);
        Ok(())
    }

    pub(crate) fn resume_preview(&mut self) -> bool {
        if let Err(error) = self.wake_preview() {
            self.note = Some(format!("wake: {error:#}"));
            return false;
        }
        true
    }

    pub(crate) fn preview_resources(&self) -> Value {
        let lookahead_bytes = self
            .ahead
            .lock()
            .ok()
            .map(|ahead| ahead.cache.values().map(Vec::len).sum::<usize>());
        let thumbnail_bytes = self
            .media_cache
            .assets
            .values()
            .filter_map(|asset| asset.thumbnail.as_deref())
            .map(image_bytes)
            .sum::<usize>();
        json!({
            "lookahead_bytes": lookahead_bytes,
            "picture_bytes": self.image.as_deref().map_or(0, image_bytes),
            "filmstrip_bytes": self.filmstrips.bytes(),
            "thumbnail_bytes": thumbnail_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::sleep_blocker;

    #[test]
    fn sleep_refuses_active_delivery_or_playback() {
        assert_eq!(sleep_blocker(false, false, false, false), None);
        assert_eq!(
            sleep_blocker(true, false, false, false),
            Some("Cannot sleep while exporting")
        );
        assert_eq!(
            sleep_blocker(false, true, false, false),
            Some("Cannot sleep while playing")
        );
        assert_eq!(
            sleep_blocker(true, true, false, false),
            Some("Cannot sleep while exporting")
        );
    }
}

mod app;
mod bf18_verify;
mod bf22_stabilize;
mod exit_log;
mod fx_inspector;
mod fx_sound;
mod video_export_range;
mod audio_out;
#[cfg(target_os = "macos")]
mod background_window;
mod bench;
mod browser;
mod canvas;
mod caption_jobs;
mod caption_layer;
mod chat;
mod chrome;
mod code_mattes;
mod d1b_snapshot;
mod design_capture_hook;
mod editing;
mod editor_actions;
mod editor_zoom;
mod export_progress;
mod f1_seek;
mod f4_layouts;
mod f4_presets;
mod frame_export;
mod graphic_edit;
mod graphics;
mod icons;
mod inspector_control;
mod keyed_edit;
mod layout_slots;
mod live_cache;
mod media_details;
mod menu_windows;
mod native_menus;
mod panels;
mod playback_rate;
mod preview_quality;
mod pro_transport;
mod pro_tools;
mod pro_meters;
mod pro_viewer;
mod pro_workspace;
mod pro_timeline;
mod pro_export;
mod pro_source_edit;
mod project_sleep;
mod project_menus;
#[cfg(unix)]
mod proof_input;
mod relink;
mod remote;
mod shader_ui;
mod source_preview;
mod text_commands;
mod theme;
mod timeline;
mod timeline_art;
mod timeline_ui;
mod u6d_aspect;
mod u6d_color;
mod u6d_crop;
mod u6d_curves;
mod u6d_picker;
mod u6d_shader_code;
mod u4_generation;
mod u4_recipes;
mod u5_dashboard;
mod u5_projects;
mod u1_inspector_preview;
mod u7b_export_dialog;
mod u7c_gif;
mod u7d_watermark;
mod w2_audio_menu;
mod w2_keyframe_lanes;
mod w2_library_cards;
mod w2_library_insights;
mod w2_library_storage;
mod w2_media_ingest;
mod w2_media_save;
mod w2_project_recovery;
mod x2_bindings;
mod x2_binding_settings;
mod w2_reference_link;
mod w2_remove_silences;
mod w2_replace_clip;
mod w2_timeline_wiring;
mod undo_steps;
mod workflow;
#[cfg(test)]
mod bf8_live_cache;
#[cfg(test)]
mod r5_gui_tests;

use anyhow::{Context as _, Result};
use gpui::{
    App, Application, Bounds, Context, ExternalPaths, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, RenderImage, ScrollDelta, ScrollWheelEvent, Window,
    WindowBounds, WindowOptions, div, img, prelude::*, px, rgb, size,
};
use plastic_core::model::Project;
use plastic_core::ops::{self, Op};
use plastic_core::plan::frame_count;
use plastic_core::preview_rate::PreviewRate;
use plastic_render::export::Frames;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use timeline::{Drag, DragMode, View};
use undo_steps::UndoSteps;

struct Rendered {
    missing_graphics: bool,
    frame: u64,
    generation: u64,
    bgra: Vec<u8>,
    took: Duration,
}

#[derive(Debug)]
struct RenderFailure {
    frame: Option<u64>,
    generation: Option<u64>,
    message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderRequest {
    frame: u64,
    generation: u64,
}

fn compose_current<T>(ahead: &Mutex<Lookahead>, version: u64, generation: u64, render: impl FnOnce() -> T) -> Option<T> {
    let current = ahead.lock().is_ok_and(|a| a.version == version && a.generation == generation);
    current.then(render)
}

struct HistoryState {
    project: Project,
    selected: Option<String>,
}

fn commit_history(
    project: &mut Project,
    selected: &mut Option<String>,
    from: &mut UndoSteps,
    to: &mut UndoSteps,
) -> bool {
    if let Some(previous) = from.last()
        && locked_items_unchanged(project, &previous.project)
    {
        from.drop_last();
        to.push(HistoryState {
            project: std::mem::replace(project, previous.project),
            selected: std::mem::replace(selected, previous.selected),
        });
        true
    } else {
        false
    }
}

/// Undo and redo are edits too: they may not change the contents of a track that is
/// currently locked. Track settings (including unlocking) remain undoable.
fn locked_items_unchanged(current: &Project, next: &Project) -> bool {
    let mut shared_media = std::collections::BTreeSet::new();
    let tracks_unchanged = current
        .tracks
        .iter()
        .filter(|track| track.locked)
        .all(|track| {
            let unchanged = next
                .tracks
                .iter()
                .find(|candidate| candidate.id == track.id)
                .is_some_and(|candidate| candidate.items == track.items);
            if unchanged {
                for item in &track.items {
                    for id in item.content.media_sources() {
                        shared_media.insert(id.to_owned());
                        if let Some(plastic_core::model::Media {
                            kind: plastic_core::model::MediaKind::Code { assets, .. },
                            ..
                        }) = current.media.get(id)
                        {
                            shared_media
                                .extend(assets.values().map(|asset| asset.media().to_owned()));
                        }
                    }
                    let matte = match &item.content {
                        plastic_core::model::Content::Video { look, .. }
                        | plastic_core::model::Content::Image { look, .. }
                        | plastic_core::model::Content::Code { look, .. }
                        | plastic_core::model::Content::Text { look, .. } => {
                            look.matte.as_ref().map(|matte| matte.media.as_str())
                        }
                        _ => None,
                    };
                    if let Some(id) = matte {
                        shared_media.insert(id.to_owned());
                    }
                }
            }
            unchanged
        });
    tracks_unchanged
        && shared_media
            .iter()
            .all(|id| current.media.get(id) == next.media.get(id))
}

fn conflict_presentation(count: usize, blocked: bool) -> (String, bool) {
    if blocked {
        (
            format!(
                "{count} changes cannot be merged safely: ⌘R takes theirs and discards local edits"
            ),
            false,
        )
    } else {
        (
            format!(
                "{count} items were changed outside plastic: ⌘R takes theirs, ⇧⌘S keeps yours, for those items only; your other edits stay"
            ),
            true,
        )
    }
}

/// True when a guarded save refused because the project changed on disk since this editor read it.
fn is_stale_save(e: &anyhow::Error) -> bool {
    let text = format!("{e:#}");
    text.contains("changed since revision") || text.contains("re-read it and retry")
}

const EDITOR_SAVE_LABEL: &str = "editor save";

fn save_valid_project_if_revision(
    project: &Project,
    dir: &std::path::Path,
    expected: &str,
) -> Result<bool> {
    let problems = project.problems();
    anyhow::ensure!(
        problems.is_empty(),
        "cannot save invalid merged project: {}",
        problems.join("; ")
    );
    plastic_core::history::save_timeline_if_revision_as(
        project,
        dir,
        EDITOR_SAVE_LABEL,
        expected,
        None,
    )
}

fn save_and_retry_saved_preview(
    project: &Project,
    current_preview_matches: bool,
    dir: &std::path::Path,
    expected: &str,
    submit: impl FnOnce(Arc<Project>),
) -> Result<bool> {
    let written = save_valid_project_if_revision(project, dir, expected)?;
    if written
        && current_preview_matches
        && !plastic_core::matte::unprepared_behind_subject(project).is_empty()
    {
        submit(Arc::new(project.clone()));
    }
    Ok(written)
}

fn acknowledge_saved_project(
    app: &mut app::AppFiles,
    project: &Project,
    written: bool,
) -> Result<()> {
    if written {
        app.saved(project)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum PictureDiskCheck {
    Watch,
    BeforeReply,
}

fn read_picture_revision(app: &mut app::AppFiles, check: PictureDiskCheck) -> Result<Option<Project>> {
    match check {
        PictureDiskCheck::Watch => app.watch_disk(),
        PictureDiskCheck::BeforeReply => app.disk(true),
    }
}

fn merge_for_save(
    base: &Project,
    ours: &Project,
    theirs: &Project,
    keep_ours: bool,
) -> Result<Project> {
    let merged = plastic_core::merge::merge(base, ours, theirs);
    anyhow::ensure!(
        !merged.blocked,
        "save refused: merge is blocked: {}",
        merged.conflicts.join("; ")
    );
    anyhow::ensure!(
        merged.conflicts.is_empty() || keep_ours,
        "save refused: {} conflicts need a choice",
        merged.conflicts.len()
    );
    Ok(merged.project)
}

/// Their version of every conflicting item; every other local and outside edit is kept.
/// merge() keeps its `ours` argument on conflicts, so disk goes in that slot.
/// None when the merge is blocked: only a whole reload is safe then.
fn take_theirs_merge(base: &Project, ours: &Project, theirs: &Project) -> Option<Project> {
    let merged = plastic_core::merge::merge(base, theirs, ours);
    (!merged.blocked).then_some(merged.project)
}

fn project_is_dirty(project: &Project, saved: &Project) -> bool {
    project != saved
}

fn close_confirmed(dirty: bool, has_inline_edit: bool) -> bool {
    !dirty && !has_inline_edit
}

fn displayed_playhead(has_image: bool, shown: u64, fps: u32, preview_failed: bool) -> Option<f64> {
    (has_image && shown != u64::MAX && !preview_failed).then(|| shown as f64 / f64::from(fps))
}

fn rebase_states(states: &mut UndoSteps, base: &Project, disk: &Project) {
    states.retain_mut(|state| {
        let merged = plastic_core::merge::merge(base, &state.project, disk);
        if !merged.conflicts.is_empty() {
            return false;
        }
        state.project = merged.project;
        true
    });
}

fn reset_audio_error(error: &mut Option<String>) {
    *error = None;
}

fn reanchor_wall_clock(playing: &mut Option<(Instant, u64)>, target: u64, now: Instant) {
    if playing.is_some() {
        *playing = Some((now, target));
    }
}

fn request_seek(
    ahead: &SharedAhead,
    requests: &Sender<RenderRequest>,
    request: RenderRequest,
    needs_picture: bool,
) -> bool {
    let cached = ahead.lock().is_ok_and(|mut a| {
        a.focus(request.frame, request.generation);
        a.cache.contains_key(&request.frame)
    });
    needs_picture && !cached && requests.send(request).is_ok()
}

fn delete_op(selected: &Option<String>) -> Option<Op> {
    selected.clone().map(|item| Op::Delete { item })
}

fn retire_edit_audio<T: Send + 'static>(audio: T) {
    std::thread::spawn(move || drop(audio));
}

fn prepare_project_edit(before: &Project, op: &Op) -> Result<HistoryState> {
    let mut project = before.clone();
    let selected = ops::apply(&mut project, op)?;
    f4_layouts::prune_replaced_slot_media(before, &mut project, op)?;
    Ok(HistoryState { project, selected })
}

fn commit_project_edit(
    project: &mut Project,
    selected: &mut Option<String>,
    history: &mut UndoSteps,
    future: &mut UndoSteps,
    next: HistoryState,
) -> bool {
    if *project == next.project {
        *selected = next.selected;
        return false;
    }
    history.push(HistoryState {
        project: std::mem::replace(project, next.project),
        selected: std::mem::replace(selected, next.selected),
    });
    future.clear();
    true
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c <= '\u{1f}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn smoke_json(rendered: u64, shown: Option<u64>, avg_ms: f64, error: Option<&str>) -> String {
    let last_frame = shown.map_or_else(|| "null".to_owned(), |frame| frame.to_string());
    let error = error.map_or_else(|| "null".to_owned(), json_string);
    format!(
        "{{\"smoke\":true,\"frames_rendered\":{rendered},\"last_frame\":{last_frame},\"avg_render_ms\":{avg_ms:.1},\"error\":{error}}}"
    )
}

pub(crate) const CANVAS_FPS_RATES: [u32; 6] = [24, 25, 30, 48, 50, 60];

pub(crate) fn validate_fps(fps: u32) -> Result<()> {
    anyhow::ensure!(
        fps > 0 && plastic_core::time::FLICKS_PER_SEC % fps as i64 == 0,
        "invalid project fps: {fps}; fps must be nonzero and divide the timebase"
    );
    Ok(())
}

fn take_latest(rx: &Receiver<RenderRequest>, first: RenderRequest) -> RenderRequest {
    let mut latest = first;
    while let Ok(newer) = rx.try_recv() {
        latest = newer;
    }
    latest
}

fn clear_frame_error(error: &mut Option<(Option<u64>, String)>) {
    if error.as_ref().is_some_and(|(frame, _)| frame.is_some()) {
        *error = None;
    }
}

fn needs_render(
    total: u64,
    renderer_disconnected: bool,
    in_flight: bool,
    image_missing: bool,
    shown: u64,
    target: u64,
    error: bool,
) -> bool {
    total > 0
        && !renderer_disconnected
        && !in_flight
        && (image_missing || shown != target)
        && !error
}

fn can_play(total: u64, error: bool, renderer_disconnected: bool) -> bool {
    total > 0 && !error && !renderer_disconnected
}

fn seek_playback(
    requested: u64,
    total: u64,
    playing: Option<(Instant, u64)>,
    now: Instant,
) -> (u64, Option<(Instant, u64)>) {
    let target = requested.min(total.saturating_sub(1));
    (target, playing.map(|_| (now, target)))
}

fn rendered_is_current(rendered_generation: u64, current_generation: u64) -> bool {
    rendered_generation == current_generation
}

fn smoke_failed(total: u64, has_image: bool, has_error: bool) -> bool {
    has_error || (total > 0 && !has_image)
}

#[cfg(test)]
fn playback_step(anchor: Instant, frame: u64, now: Instant, fps: u32, total: u64) -> (u64, bool) {
    wall_playback_step(anchor, frame, now, fps, total, PreviewRate::default())
}

fn wall_playback_step(anchor: Instant, frame: u64, now: Instant, fps: u32, total: u64, rate: PreviewRate) -> (u64, bool) {
    if total == 0 {
        return (0, false);
    }
    let elapsed_frames = playback_rate::wall_frames(now.duration_since(anchor), fps, rate);
    let clock_frame = frame.saturating_add(elapsed_frames);
    (clock_frame.min(total.saturating_sub(1)), clock_frame < total)
}

fn audio_playback_step(heard: u64, total: u64) -> (u64, bool) {
    (heard.min(total.saturating_sub(1)), heard < total)
}

enum PlaybackBoundary {
    Continue { frame: u64, keep_playing: bool },
    Wrap(u64),
    Stop(u64),
}

fn playback_boundary_step(
    clock_frame: u64,
    keep_playing: bool,
    total: u64,
    range: Option<(u64, u64)>,
    stop_at: Option<u64>,
    boundary_reached: bool,
) -> PlaybackBoundary {
    if let Some((start, end)) = range {
        let crossed_range_end = clock_frame > end || (clock_frame == end && boundary_reached)
            || (!keep_playing && end == total.saturating_sub(1));
        if crossed_range_end {
            return PlaybackBoundary::Wrap(start);
        }
    } else if let Some(end) = stop_at {
        let crossed_stop = clock_frame > end || (clock_frame == end && boundary_reached)
            || (!keep_playing && end == total.saturating_sub(1));
        if crossed_stop {
            return PlaybackBoundary::Stop(end.min(clock_frame));
        }
    }
    PlaybackBoundary::Continue { frame: clock_frame, keep_playing }
}

fn apply_render_failure(
    error: &mut Option<(Option<u64>, String)>,
    playing: &mut Option<(Instant, u64)>,
    failure: RenderFailure,
    generation: u64,
) {
    if failure.generation.is_none() || failure.generation == Some(generation) {
        *error = Some((failure.frame, failure.message));
        *playing = None;
    }
}

/// Renders requested frames on its own thread; only the newest pending request is honoured.
type RendererPorts = (
    Sender<RenderRequest>,
    Sender<(u64, Arc<Project>)>,
    Receiver<Result<Rendered, RenderFailure>>,
    Receiver<caption_layer::DetectionUpdate>,
    SharedAhead,
    RendererLifetime,
);

/// Shared with the window so a cached frame is shown even while the renderer is busy restarting a decoder.
type SharedAhead = Arc<std::sync::Mutex<Lookahead>>;

pub(crate) fn repo_root() -> PathBuf {
    plastic_media::code::runtime_root()
}

fn to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut bgra = rgba.to_vec();
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    bgra
}

fn seek_trace() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("PLASTIC_SEEK_TRACE").is_some())
}

/// Frames rendered ahead of the last request (~0.8 s at 60 fps, ~100 MB at 960x540), so playback and stepping
/// do not wait on a decoder restart at a cut.
// ponytail: one renderer; a seek (cache miss) that lands while look-ahead restarts a decoder waits for that frame.
const AHEAD: u64 = 48;
const PAUSED_AHEAD: u64 = 12;
const PAUSED_LOOKAHEAD_DELAY: Duration = Duration::from_millis(25);
const BUFFER_LIMIT: Duration = Duration::from_secs(9);
const AUDIO_START_LIMIT: Duration = Duration::from_secs(9);

#[derive(Default)]
struct Lookahead {
    anchor: Option<u64>,
    cursor: u64,
    cadence: playback_rate::Cadence,
    cache: std::collections::BTreeMap<u64, Vec<u8>>,
    picture_project: Option<Arc<Project>>,
    /// How far ahead to render: AHEAD while playing, less while paused so the next seek is not kept waiting.
    window: u64,
    /// Bumped before a revision is queued, so old in-flight work cannot publish.
    version: u64,
    generation: u64,
    code_ready_until: u64,
    waiting_for_graphics: Option<RenderRequest>,
    code_failure: Option<(u64, String)>,
    picture_failure: Option<u64>,
    last_exact: Option<Instant>,
}

#[derive(Default)]
struct PlaybackAhead {
    graphics: u64,
    pictures: u64,
    graphics_failure: Option<(u64, String)>,
    picture_failure: Option<u64>,
}

impl PlaybackAhead {
    fn start_ready(&self, target: u64, total: u64, fps: u32, waited: Duration) -> bool {
        let next = (target + 1).min(total.saturating_sub(1));
        let wanted = (target + u64::from(fps)).min(total);
        let reserve = u64::from(fps.div_ceil(2)).min(AHEAD);
        let composed = (target + reserve)
            .min(self.graphics).min(total).min(self.picture_failure.unwrap_or(total));
        self.pictures >= composed && self.graphics > next
            && (self.graphics >= wanted || self.graphics_failure.is_some()
                || self.picture_failure.is_some() || waited >= BUFFER_LIMIT)
    }

    fn range_start_ready(
        &self, target: u64, total: u64, picture_end: Option<u64>, fps: u32, waited: Duration,
    ) -> Result<bool, &(u64, String)> {
        let total = picture_end.map_or(total, |end| total.min(end));
        let next = (target + 1).min(total.saturating_sub(1));
        if let Some(failure) = self.graphics_failure.as_ref()
            && failure.0 == next && self.graphics == next
        {
            return Err(failure);
        }
        Ok(self.start_ready(target, total, fps, waited))
    }
}

impl Lookahead {
    fn pending(&self, frame: u64, total: u64) -> bool {
        self.anchor
            .is_some_and(|a| frame <= a + self.window && frame < total)
    }

    fn next_idle(&mut self, total: u64, ready_until: u64, now: Instant) -> Option<u64> {
        if self.window != AHEAD
            && !self.last_exact.is_some_and(|at| now - at >= PAUSED_LOOKAHEAD_DELAY)
        {
            return None;
        }
        let limit = ready_until.min(total).min(self.picture_failure.unwrap_or(total));
        loop {
            let frame = self.cadence.at_or_after(self.cursor, total);
            if !self.pending(frame, limit) { return None; }
            self.cursor = frame + 1;
            if !self.cache.contains_key(&frame) { return Some(frame); }
        }
    }

    fn finish_exact(&mut self, frame: u64, now: Instant) {
        // A slow seek already consumed its request-side delay. Give the window
        // time to draw this result and dispatch the next seek before decoding ahead.
        self.last_exact = Some(now);
        if self.picture_failure.is_some_and(|failed| failed <= frame) {
            self.picture_failure = None;
        }
    }

    fn publish_exact(&mut self, request: RenderRequest, version: u64, now: Instant) -> bool {
        if self.version != version || self.generation != request.generation {
            return false;
        }
        self.finish_exact(request.frame, now);
        true
    }

    fn composed_end(&self, shown: u64, total: u64) -> u64 {
        if shown >= total {
            return 0;
        }
        let mut end = self.cadence.next(shown, total);
        while end < total && self.cache.contains_key(&end) {
            end = self.cadence.next(end, total);
        }
        end
    }

    fn set_cadence(&mut self, cadence: playback_rate::Cadence) {
        if self.cadence != cadence {
            self.cadence = cadence;
            self.cursor = self.anchor.map_or(0, |frame| frame + 1);
        }
    }

    /// A request for `frame`: keep the window `frame..=frame + AHEAD` and continue filling it.
    fn anchor(&mut self, frame: u64) {
        self.cache.retain(|&k, _| k >= frame && k <= frame + AHEAD);
        let forward = self
            .anchor
            .is_some_and(|a| frame >= a && frame <= a + AHEAD);
        self.cursor = if forward {
            self.cursor.max(frame + 1)
        } else {
            frame + 1
        };
        self.anchor = Some(frame);
    }

    fn invalidate(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.cache.clear();
        self.picture_project = None;
    }

    fn set_picture_project(&mut self, project: Arc<Project>) {
        if let Some(before) = &self.picture_project {
            live_cache::retain_unchanged(&mut self.cache, before, &project);
        }
        self.picture_project = Some(project);
    }

    fn focus(&mut self, frame: u64, generation: u64) {
        self.anchor(frame);
        self.cursor = frame + 1;
        self.generation = generation;
        self.code_ready_until = 0;
        self.waiting_for_graphics = None;
        self.code_failure = None;
        self.picture_failure = None;
        self.last_exact = Some(Instant::now());
    }

    /// Re-anchors at `frame` and returns its cached pixels, if any.
    fn hit(&mut self, frame: u64) -> Option<Vec<u8>> {
        self.anchor(frame);
        self.cache.get(&frame).cloned()
    }
}

fn submit_picture_revision(
    ahead: &SharedAhead,
    projects: &Sender<(u64, Arc<Project>)>,
    project: Arc<Project>,
    target: u64,
    generation: u64,
) -> Result<()> {
    let mut a = ahead.lock().map_err(|_| anyhow::anyhow!("preview cache lock failed"))?;
    a.set_picture_project(project.clone());
    a.version = a.version.wrapping_add(1);
    a.focus(target, generation);
    projects.send((a.version, project)).context("preview renderer disconnected")
}

struct RendererLifetime {
    cancel: plastic_media::cancel::Cancel,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for RendererLifetime {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct PreviewCache {
    path: PathBuf,
    temporary: bool,
}

impl PreviewCache {
    fn new(cold: bool) -> Result<Self> {
        let path = if cold {
            // A per-process counter too: two caches can read the same nanosecond (parallel tests do).
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
            let path = std::env::temp_dir().join(format!("plastic-cold-{}-{n}-{nonce}", std::process::id()));
            std::fs::create_dir(&path)?;
            path
        } else {
            plastic_media::code::cache_dir().join("preview")
        };
        Ok(Self { path, temporary: cold })
    }
}

impl Drop for PreviewCache {
    fn drop(&mut self) {
        if self.temporary {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

fn spawn_renderer(dir: PathBuf, project: Project, cache: PreviewCache) -> RendererPorts {
    let (req_tx, req_rx) = channel::<RenderRequest>();
    let (proj_tx, proj_rx) = channel::<(u64, Arc<Project>)>();
    let (out_tx, out_rx) = channel();
    let (detection_tx, detection_rx) = channel();
    let project = Arc::new(project);
    let ahead = Arc::new(Mutex::new(Lookahead { picture_project: Some(project.clone()), ..Default::default() }));
    let ahead_thread = ahead.clone();
    let cancel = plastic_media::cancel::Cancel::new();
    let thread_cancel = cancel.clone();
    let thread = std::thread::spawn(move || {
        let revision = std::rc::Rc::new(std::cell::Cell::new(0));
        let listener_revision = revision.clone();
        let _detection = plastic_render::caption::observe_subject_detection(move |item, span, stage| {
            let _ = detection_tx.send((listener_revision.get(), (item.to_owned(), span, stage)));
        });
        // The cache outlives its workers, including when the app quits during a capture.
        let cache = cache;
        let root = repo_root();
        let mut warmer = graphics::Warmer::new(root.clone(), thread_cancel.clone());
        let make_frames = |project: Arc<Project>| -> Result<Frames> {
            let (width, height) = u6d_aspect::raster(&project.canvas);
            let mut frames = Frames::new(project, &dir, width, height)?;
            frames.skip_missing_code = true;
            frames.use_editing_proxies();
            let _ = frames.use_preview_code_renderer(&root, cache.path.clone());
            let quality = preview_quality::percent();
            frames.set_preview_quality(quality, preview_quality::cache(&cache.path, quality));
            Ok(frames)
        };
        let mut frames = match make_frames(project) {
            Ok(f) => f,
            Err(e) => {
                let _ = out_tx.send(Err(RenderFailure {
                    frame: None,
                    generation: None,
                    message: format!("{e:#}"),
                }));
                return;
            }
        };
        let mut total = frame_count(&frames.project);
        let mut version = 0;
        let mut pending: Option<RenderRequest> = None;
        let mut dequeued = Instant::now();
        let mut focused = None;
        let mut incoming = None;
        let mut probe_started = false;
        let mut matte_job: Option<code_mattes::Job> = None;
        let mut attempted_mattes = None;
        let mut prepared_mattes = None;
        let mut drew_revision = false;
        while !thread_cancel.is_cancelled() {
            while let Ok((next_revision, project)) = proj_rx.try_recv() {
                if u6d_aspect::raster(&project.canvas) == u6d_aspect::raster(&frames.project.canvas) {
                    frames.set_project(project);
                    let quality = preview_quality::percent();
                    frames.set_preview_quality(quality, preview_quality::cache(&cache.path, quality));
                } else {
                    frames = match make_frames(project) {
                        Ok(next) => next,
                        Err(e) => {
                            let _ = out_tx.send(Err(RenderFailure { frame: None, generation: None, message: format!("Resize preview: {e:#}") }));
                            return;
                        }
                    };
                    probe_started = false;
                }
                if let Some(job) = &matte_job {
                    job.cancel.cancel();
                }
                prepared_mattes.take();
                drew_revision = ahead_thread.lock().is_ok_and(|a| {
                    a.version == next_revision && a.anchor.is_some_and(|frame| a.cache.contains_key(&frame))
                });
                total = frame_count(&frames.project);
                version = next_revision;
                revision.set(version);
                pending = None;
                focused = None;
            }
            if let Some(request) = incoming.take().or_else(|| req_rx.try_recv().ok()) {
                let request = take_latest(&req_rx, request);
                let Ok(mut a) = ahead_thread.lock() else {
                    return;
                };
                if a.version != version {
                    incoming = Some(request);
                    continue;
                }
                if a.generation == request.generation {
                    pending = Some(request);
                    dequeued = Instant::now();
                    a.anchor(request.frame);
                }
            }
            if let Some(result) = matte_job.as_mut().and_then(code_mattes::Job::poll) {
                let Some(job) = matte_job.take() else { unreachable!() };
                if job.revision == version {
                    match result {
                        Ok(Some(prepared)) => {
                            frames.set_project(prepared.project.clone());
                            prepared_mattes = Some(prepared);
                            if let Ok(mut a) = ahead_thread.lock()
                                && a.version == version
                            {
                                a.set_picture_project(frames.project.clone());
                                if let Some(frame) = a.anchor {
                                    let generation = a.generation;
                                    a.focus(frame, generation);
                                    pending = Some(RenderRequest { frame, generation });
                                    focused = None;
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) => eprintln!("prepare code graphic mattes: {error:#}"),
                    }
                }
            }
            if drew_revision && attempted_mattes != Some(version) && matte_job.is_none() {
                attempted_mattes = Some(version);
                matte_job = code_mattes::Job::start(version, frames.project.clone(), dir.clone(), root.clone());
            }
            let focus = ahead_thread.lock().ok().and_then(|a| {
                a.anchor.filter(|_| a.version == version).map(|frame| (frame, a.generation))
            });
            if let Some((anchor, generation)) = focus {
                if focused != Some(generation) {
                    warmer.focus(anchor);
                    focused = Some(generation);
                    pending.take_if(|r| r.generation != generation);
                }
                let ready_until = warmer.fill(&mut frames, anchor, total, pending.map(|r| r.frame));
                if let Ok(mut a) = ahead_thread.lock()
                    && a.version == version && a.generation == generation
                {
                    a.code_ready_until = ready_until;
                    a.waiting_for_graphics = pending.filter(|r| r.frame >= ready_until && warmer.error_at(r.frame).is_none());
                    a.code_failure = warmer.failure().cloned();
                }
                if let Some(request) = pending {
                    let failure = |message| RenderFailure {
                        frame: Some(request.frame),
                        generation: Some(request.generation),
                        message,
                    };
                    let started = Instant::now();
                    let cached = ahead_thread.lock().ok().and_then(|a| {
                        (a.version == version && a.generation == generation)
                            .then(|| a.cache.get(&request.frame).cloned()).flatten()
                    });
                    let cached_hit = cached.is_some();
                    let result = if let Some(bgra) = cached {
                        Some(Ok(bgra))
                    } else if let Some(err) = warmer.error_at(request.frame) {
                        Some(Err(failure(err.into())))
                    } else if request.frame < ready_until {
                        compose_current(&ahead_thread, version, request.generation, || {
                            match frames.render(request.frame).map(to_bgra) {
                                Ok(_) if frames.skipped_code => {
                                    // A PNG was evicted or corrupt after the readiness check.
                                    warmer.focus(request.frame);
                                    None
                                }
                                Ok(bgra) => Some(Ok(bgra)),
                                Err(err) => Some(Err(failure(format!("{err:#}")))),
                            }
                        }).flatten()
                    } else {
                        None
                    };
                    if let Some(result) = result {
                        if seek_trace() {
                            eprintln!("seek_render frame={} generation={} before_compose={:?} compose={:?}",
                                request.frame, request.generation, started - dequeued, started.elapsed());
                        }
                        pending = None;
                        let complete = result.is_ok();
                        if !ahead_thread.lock().is_ok_and(|mut a| {
                            if !a.publish_exact(request, version, Instant::now()) {
                                return false;
                            }
                            if !cached_hit && let Ok(bgra) = &result {
                                a.cache.insert(request.frame, bgra.clone());
                            }
                            true
                        }) {
                            continue;
                        }
                        if out_tx.send(result.map(|bgra| Rendered {
                            missing_graphics: !cached_hit && frames.skipped_code,
                            frame: request.frame,
                            generation: request.generation,
                            bgra,
                            took: started.elapsed(),
                        })).is_err() {
                            return;
                        }
                        drew_revision |= complete;
                        if complete && !probe_started {
                            frames.probe_preview_videos(thread_cancel.clone());
                            probe_started = true;
                        }
                        continue;
                    }
                } else {
                    let next = ahead_thread.lock().ok().and_then(|mut a| {
                        (a.version == version && a.generation == generation)
                            .then(|| a.next_idle(total, ready_until, Instant::now()))
                            .flatten()
                    });
                    if let Some(k) = next {
                        match frames.render(k).map(to_bgra) {
                            Ok(bgra) if !frames.skipped_code => {
                                if let Ok(mut a) = ahead_thread.lock()
                                    && a.version == version && a.generation == generation
                                    && a.anchor.is_some_and(|f| k >= f && k <= f + AHEAD)
                                {
                                    a.cache.insert(k, bgra);
                                }
                            }
                            Ok(_) => {
                                warmer.focus(k);
                                if let Ok(mut a) = ahead_thread.lock()
                                    && a.version == version && a.generation == generation
                                {
                                    a.cursor = a.cursor.min(k);
                                }
                            }
                            Err(_) => {
                                if let Ok(mut a) = ahead_thread.lock()
                                    && a.version == version && a.generation == generation
                                {
                                    a.picture_failure = Some(k);
                                }
                            }
                        }
                        continue;
                    }
                }
            }
            // Poll for background completion; wake immediately when the user seeks.
            match req_rx.recv_timeout(Duration::from_millis(2)) {
                Ok(r) => incoming = Some(r),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
        }
        drop(prepared_mattes);
    });
    (req_tx, proj_tx, out_rx, detection_rx, ahead, RendererLifetime { cancel, thread: Some(thread) })
}

type GraphicEditAction = Box<dyn FnOnce(&mut Preview)>;

struct AudioStartup {
    start: Option<Sender<()>>,
    start_requested_at: Option<Instant>,
    result: Receiver<std::result::Result<audio_out::AudioOut, String>>,
    canceled: Arc<std::sync::atomic::AtomicBool>,
}

struct Preview {
    design_capture: design_capture_hook::State,
    no_activate: bool,
    chrome: chrome::Chrome,
    chat: Option<chat::Chat>,
    u4_image_jobs: u4_generation::Jobs,
    transcription: Option<caption_jobs::Transcription>,
    name: String,
    fps: u32,
    total: u64,
    requests: Sender<RenderRequest>,
    ahead: SharedAhead,
    results: Receiver<Result<Rendered, RenderFailure>>,
    detection: Receiver<caption_layer::DetectionUpdate>,
    subject_reports: caption_layer::SubjectReports,
    in_flight: bool,
    image: Option<Arc<RenderImage>>,
    shown: u64,
    last_presented: u64,
    first_exact_presented: Option<u64>,
    presentation_scheduled: u64,
    presentation_origin: Instant,
    presentation_last_at: Option<Duration>,
    presentation_max_hold: Duration,
    presentation_count: u64,
    playback_buffer_wait: Duration,
    shown_missing_graphics: bool,
    renderer: std::rc::Rc<std::cell::RefCell<Option<RendererLifetime>>>,
    /// Playback anchor: frame `anchor_frame` was due at `anchor_time`.
    playing: Option<(Instant, u64)>,
    playback_rate: PreviewRate,
    rate_picker_open: bool,
    quality_open: bool,
    /// Keep the clock stopped while the current frame or the start buffer fills.
    buffering: Option<Instant>,
    target: u64,
    generation: u64,
    error: Option<(Option<u64>, String)>,
    renderer_disconnected: bool,
    rendered: u64,
    render_time: Duration,
    smoke: Option<Instant>,
    focus: gpui::FocusHandle,
    project: Project,
    saved: Project,
    app: app::AppFiles,
    recovery_file: w2_project_recovery::DraftFile,
    windows: project_sleep::WindowSession,
    mailbox_close: MailboxClose,
    external: Option<Project>,
    conflicts: Vec<String>,
    merge_blocked: bool,
    read_only_reason: Option<String>,
    read_only_transition_pending: bool,
    dir: PathBuf,
    /// Sound for the current play run; its consumed samples are the playback clock.
    audio: Option<audio_out::AudioOut>,
    audio_start: Option<AudioStartup>,
    /// Why sound is off, if it is. Playback then runs on the wall clock.
    audio_error: Option<String>,
    audio_output_health: audio_out::AudioOutputHealth,
    projects: Sender<(u64, Arc<Project>)>,
    view: View,
    drag: Option<Drag>,
    timeline_scrub: Option<timeline::Scrub>,
    selected: Option<String>,
    layout_track: Option<String>,
    history: UndoSteps,
    selection: std::collections::BTreeSet<String>,
    future: UndoSteps,
    dirty: bool,
    note: Option<String>,
    blocked_edit: Option<(String, String)>,
    notice_details: Option<(&'static str, String)>,
    export: Option<ExportJob>,
    background_export: Option<(u64, ExportJob)>,
    background_result: Option<serde_json::Value>,
    /// The native colour picker's answer, to apply as a patch: (item, patch builder input).
    dialog: Option<Receiver<(String, DialogEdit)>>,
    /// Text entry shown in the window; see `editing::Prompt`.
    prompt: Option<editing::Prompt>,
    /// The unsaved-changes prompt shown by ⌘W, ⌘Q or the close button; see `editing::close_step`.
    close_prompt: editing::ClosePrompt,
    panel: Option<panels::Panel>,
    f4_layout_slot: Option<f4_layouts::SlotTarget>,
    f4_preset_preview: f4_presets::PreviewCard,
    grade_compare: Option<String>,
    grade_compare_focus: gpui::FocusHandle,
    stabilize: bf22_stabilize::State,
    fx: fx_sound::State,
    u6d_color_tool: u6d_color::Tool,
    u6d_curve_channel: u6d_curves::Channel,
    u6d_title_exit: bool,
    u6d_grade_drag: Option<u6d_color::GradeDrag>,
    caption_preset_all: bool,
    project_edit_version: u64,
    numeric_input: Option<inspector_control::NumericInput>,
    slider_drag: Option<inspector_control::SliderDrag>,
    marker_order: Vec<usize>,
    export_dialog: bool,
    legacy_input_controls: bool,
    legacy_export_controls: bool,
    export_missing: Option<Vec<String>>,
    confirm_export_cancel: bool,
    export_outcome: Option<panels::ExportOutcome>,
    export_diagnostics: export_progress::Diagnostics,
    export_preflight: Option<ExportPreflight>,
    export_override_warnings: Vec<String>,
    active_export_verify_warnings: Vec<String>,
    watermark_comparison: u7d_watermark::Comparison,
    shader_catalog: shader_ui::Catalog,
    shader_drag: Option<shader_ui::ShaderDrag>,
    export_settings: panels::ExportSettings,
    media_cache: browser::MediaCache,
    cut_thumbnails: browser::CutThumbnails,
    filmstrips: project_sleep::FilmPreview,
    last_film_scan: Instant,
    browser_selected: Option<String>,
    source_preview: Option<source_preview::SourcePreview>,
    transcript_edit: Option<panels::TranscriptEdit>,
    transcript_search: editing::TextField,
    transcript_search_focus: gpui::FocusHandle,
    word_cursor: usize,
    key_cursor: Option<workflow::KeySelection>,
    source_watch: Option<workflow::SourceWatch>,
    timeline_watch: workflow::TimelineWatch,
    graphic_edit: Option<graphic_edit::Approval<GraphicEditAction>>,
    bench: Option<bench::Bench>,
    bench_pending: Option<RenderRequest>,
    /// Window renders so far, and the count when the last app command was applied: an agent
    /// sees a command's effect on screen once `renders` exceeds `command_renders`.
    renders: u64,
    command_renders: u64,
    /// Where the picture was laid out last frame (window points), for canvas hit tests.
    picture_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<gpui::Pixels>>>>,
    picture_origin: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    painters: Option<Box<canvas::Painters>>,
    /// The selected item's frame, keyed by (item, frame, generation).
    frame_cache: Option<((String, u64, u64), Option<canvas::Placed>)>,
    inline: Option<canvas::Inline>,
    canvas_drag: Option<canvas::CanvasDrag>,
    u6d_crop: Option<u6d_crop::Session>,
    u6d_aspect_open: bool,
    /// An uncommitted edit shown on the picture (inline typing, canvas drags).
    draft: Option<Arc<Project>>,
    clipboard: editing::Clip,
    transport: pro_transport::Transport,
    tools: pro_tools::Tools,
    fade_drag: Option<pro_timeline::FadeDrag>,
    meters: pro_meters::Meters,
    viewer: pro_viewer::Viewer,
    workspace_mode: pro_workspace::Workspace,
    source_marks: pro_source_edit::SourceMarks,
}

fn read_only_command_blocked(command: &app::Command) -> bool {
    !matches!(command,
        app::Command::Close | app::Command::DiscardClose | app::Command::Snapshot | app::Command::Reload
            | app::Command::EditorAction(app::EditorAction::Close))
}

fn read_only_key_is_close_or_discard(key: &str, platform: bool) -> bool {
    (platform && matches!(key, "w" | "q")) || matches!(key, "escape" | "d")
}

enum DialogEdit {
    Text(String),
    Caption(String),
    Color(String),
    StyleColor(&'static [&'static str], String),
    TrackName(String),
    MarkerName(String),
    Word(usize, String),
    WordTime(usize, bool, String),
    KeyValue(usize, usize, String),
    LayoutValue(panels::LayoutField, String),
    AssetName(String),
    ExportPath(String),
    ExportLufs(String),
    ExportVideoBoundary(video_export_range::Edge, String),
    GifRange(String),
    Timecode(String),
    ExportFrame(String, Arc<RenderImage>),
    RelinkMedia(String),
    RelinkFolder(String),
    LibraryRelink(Option<String>, String),
    LibraryInsightQuery(String),
    LibraryReference(String),
    ShaderValue(shader_ui::ShaderField, String),
}

/// One editable number in the inspector: label, current value, step, and how to patch it.
#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub(crate) label: &'static str,
    pub(crate) value: f64,
    pub(crate) step: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) path: &'static [&'static str],
}

/// The numeric properties of an item the inspector can change.
pub(crate) fn fields_of(item: &plastic_core::model::Item) -> Vec<Field> {
    use plastic_core::model::Content;
    use plastic_core::time::Time;
    let mut out = Vec::new();
    let look = match &item.content {
        Content::Video { look, .. }
        | Content::Image { look, .. }
        | Content::Code { look, .. }
        | Content::Text { look, .. } => Some(look),
        _ => None,
    };
    if let Some(l) = look {
        let t = &l.transform;
        out.push(Field {
            label: "X",
            value: t.x as f64,
            step: 10.0,
            min: -4000.0,
            max: 4000.0,
            path: &["look", "transform", "x"],
        });
        out.push(Field {
            label: "Y",
            value: t.y as f64,
            step: 10.0,
            min: -4000.0,
            max: 4000.0,
            path: &["look", "transform", "y"],
        });
        out.push(Field {
            label: "Scale",
            value: t.scale as f64,
            step: 0.05,
            min: 0.05,
            max: 10.0,
            path: &["look", "transform", "scale"],
        });
        out.push(Field {
            label: "Rotate",
            value: t.rotation as f64,
            step: 5.0,
            min: -360.0,
            max: 360.0,
            path: &["look", "transform", "rotation"],
        });
        out.push(Field {
            label: "Opacity",
            value: l.opacity as f64,
            step: 0.05,
            min: 0.0,
            max: 1.0,
            path: &["look", "opacity"],
        });
        if matches!(item.content, Content::Video { .. } | Content::Image { .. }) {
            out.push(Field {
                label: "Blur",
                value: f64::from(l.blur),
                step: 1.0,
                min: 0.0,
                max: 50.0,
                path: &["look", "blur"],
            });
        }
        let radius_max = match item.content {
            Content::Video { .. } | Content::Image { .. } => Some(500.0),
            Content::Text { .. } => Some(50.0),
            _ => None,
        };
        if let Some(max) = radius_max {
            out.push(Field {
                label: "Corner radius",
                value: f64::from(l.radius_px),
                step: 1.0,
                min: 0.0,
                max,
                path: &["look", "radius_px"],
            });
        }
    }
    let sound: Option<(_, [&'static [&'static str]; 3])> = match &item.content {
        Content::Video { audio: Some(gain), .. } => {
            Some((gain, [&["audio", "volume"], &["audio", "fade_in"], &["audio", "fade_out"]]))
        }
        Content::Audio { gain, .. } => {
            Some((gain, [&["gain", "volume"], &["gain", "fade_in"], &["gain", "fade_out"]]))
        }
        _ => None,
    };
    if let Some((gain, [volume, fade_in, fade_out])) = sound {
        out.push(Field {
            label: "Volume",
            value: gain.volume as f64,
            step: 5.0,
            min: 0.0,
            max: 200.0,
            path: volume,
        });
        let duration = item.end.0.saturating_sub(item.start.0).max(0);
        for (label, value, other, path) in [
            ("Fade in", gain.fade_in, gain.fade_out, fade_in),
            ("Fade out", gain.fade_out, gain.fade_in, fade_out),
        ] {
            let remaining = duration.saturating_sub(other.map_or(0, |t| t.0.max(0)));
            let max = if duration == 0 { 0 } else { remaining.max(Time::from_millis(100).0) };
            let max = (((max / Time::from_millis(1).0) as f64) / 1000.0).min(1e9);
            out.push(Field {
                label, value: value.map_or(0., |time| time.secs()), step: 0.1,
                min: 0., max, path,
            });
        }
    }
    if let Content::Text { style, .. } = &item.content {
        out.push(Field {
            label: "Size",
            value: style.font_size as f64,
            step: 4.0,
            min: 4.0,
            max: 600.0,
            path: &["style", "font_size"],
        });
        out.push(Field {
            label: "Line height", value: f64::from(style.line_height), step: 0.1,
            min: 0.5, max: 3., path: &["style", "line_height"],
        });
        out.push(Field {
            label: "Letter spacing", value: f64::from(style.letter_spacing), step: 0.5,
            min: -10., max: 50., path: &["style", "letter_spacing"],
        });
        out.push(Field {
            label: "Background opacity", value: f64::from(style.background_opacity), step: 0.05,
            min: 0., max: 1., path: &["style", "background_opacity"],
        });
        for (label, value, step, min, max, path) in [
            ("Outline width", style.stroke_width, 0.5, 0., 20., &["style", "stroke_width"][..]),
            ("Shadow blur", style.shadow_blur, 1., 0., 50., &["style", "shadow_blur"][..]),
            ("Shadow X", style.shadow_x, 1., -50., 50., &["style", "shadow_x"][..]),
            ("Shadow Y", style.shadow_y, 1., -50., 50., &["style", "shadow_y"][..]),
        ] {
            out.push(Field { label, value: value.into(), step, min, max, path });
        }
    }
    out
}

/// `{"a": {"b": value}}` from a path.
pub(crate) fn nested(path: &[&str], value: serde_json::Value) -> serde_json::Value {
    path.iter()
        .rev()
        .fold(value, |acc, key| serde_json::json!({ *key: acc }))
}

/// A native colour picker; returns #RRGGBB.
fn ask_color() -> Option<String> {
    let out = std::process::Command::new("osascript")
        .args(["-e", "choose color"])
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    let v: Vec<u32> = txt
        .trim()
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    (out.status.success() && v.len() == 3)
        .then(|| format!("#{:02x}{:02x}{:02x}", v[0] / 257, v[1] / 257, v[2] / 257))
}

fn background_colour(content: &plastic_core::model::Content) -> Option<&str> {
    use plastic_core::model::Content;
    match content {
        Content::Text { style, .. } => Some(&style.color),
        Content::Caption { style, .. } => Some(&style.highlight),
        _ => None,
    }
}

/// A running export started from the editor (⌘E); Esc cancels it.
struct ExportJob {
    out: PathBuf,
    interval: Option<video_export_range::Span>,
    cancelable: bool,
    cancel: plastic_media::cancel::Cancel,
    progress: Arc<Mutex<export_progress::Progress>>,
    result: Receiver<ExportReport>,
    worker: Option<std::thread::JoinHandle<()>>,
}

struct ExportReport {
    result: Result<PathBuf, String>,
    diagnostics: export_progress::Diagnostics,
}

/// Refuses an export that would replace media of any project.
fn check_export_destinations(project: &Project, dir: &std::path::Path, outputs: &[PathBuf]) -> Result<()> {
    let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is required to protect project media")?;
    let sources = plastic_render::delivery::DeliverySources::discover(&home, dir, project)?;
    for path in outputs {
        plastic_render::export::ensure_output_does_not_replace_sources(project, dir, path, sources.paths())?;
        anyhow::ensure!(!path.is_dir(), "{} is a directory", path.display());
    }
    Ok(())
}

fn append_verify_warnings(diagnostics: &mut export_progress::Diagnostics, warnings: &[String]) {
    use std::io::Write;
    let mut additions = Vec::new();
    for warning in warnings {
        if !diagnostics.warnings.contains(warning) {
            diagnostics.warnings.push(warning.clone());
            additions.push(warning);
        }
    }
    if additions.is_empty() { return; }
    let Some(log) = diagnostics.log.as_ref() else { return };
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new().append(true).open(log)?;
        for warning in additions {
            writeln!(file, "Warning: quick verify: {warning}")?;
        }
        file.flush()
    })();
    if result.is_err() {
        diagnostics.warnings.push("Quick verify warnings could not be added to the export log.".into());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ExportCheck {
    version: u64,
    rate_choice: usize,
    span: Option<video_export_range::Span>,
}

enum ExportPreflight {
    Running {
        result: Receiver<(Option<u32>, Result<Vec<bf18_verify::Warning>>)>,
        check: ExportCheck,
        replace: bool,
        auto_export: bool,
    },
    Warnings {
        warnings: Vec<bf18_verify::Warning>,
        check: ExportCheck,
        output_fps: Option<u32>,
        replace: bool,
    },
    Passed { check: ExportCheck, output_fps: Option<u32> },
}

impl Drop for ExportJob {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn run_export_mode(
    mut project: Project,
    dir: PathBuf,
    opts: plastic_render::export::ExportOptions,
    replace: bool,
    mode: u7b_export_dialog::ExportMode,
    progress: Arc<Mutex<export_progress::Progress>>,
) -> (Result<PathBuf, String>, export_progress::Diagnostics) {
    let out = opts.out.clone();
    audio_out::apply_solo(&mut project);
    let diary = export_progress::Diary::new();
    let encoder = mode.encoder_label(opts.codec);
    let (r, stats, warnings) = mode.publish(&project, &dir, opts, replace, &progress, &diary);
    let diagnostics = export_progress::Diagnostics::write_with_warnings(&dir, &out, &r, stats, encoder, diary, warnings);
    let result = r.map(|_| out).map_err(|e| {
        if plastic_media::cancel::is_cancelled(&e) {
            "export cancelled".to_string()
        } else {
            format!("export failed: {e:#}")
        }
    });
    (result, diagnostics)
}

impl ExportJob {
    fn start(project: Project, dir: PathBuf, opts: plastic_render::export::ExportOptions, replace: bool, mode: u7b_export_dialog::ExportMode) -> Self {
        let out = opts.out.clone();
        let job_out = out.clone();
        let fps = opts.fps.unwrap_or(project.canvas.fps);
        let interval = opts.frames.as_ref().map(|frames| video_export_range::Span {
            start: plastic_core::time::Time::of_frame(frames.start, fps),
            end: plastic_core::time::Time::of_frame(frames.end, fps),
        });
        let cancelable = mode.can_cancel();
        let cancel = opts.cancel.clone();
        let progress = Arc::new(Mutex::new(export_progress::Progress::new(Instant::now())));
        let (tx, rx) = channel();
        let worker_progress = progress.clone();
        let worker = std::thread::spawn(move || {
            let (result, diagnostics) = run_export_mode(project, dir, opts, replace, mode, worker_progress);
            let _ = tx.send(ExportReport { result, diagnostics });
        });
        Self { out: job_out, interval, cancelable, cancel, progress, result: rx, worker: Some(worker) }
    }

    fn snapshot(&self) -> export_progress::Snapshot {
        self.progress.lock().unwrap_or_else(|e| e.into_inner()).snapshot(Instant::now())
    }

    fn take_report(active: &mut Option<Self>) -> Option<ExportReport> {
        let job = active.as_ref()?;
        let report = job.report()?;
        *active = None;
        Some(report)
    }

    fn report(&self) -> Option<ExportReport> {
        Some(match self.result.try_recv() {
            Ok(report) => report,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => ExportReport {
                result: Err("Export stopped unexpectedly.".into()),
                diagnostics: Default::default(),
            },
        })
    }
}

const UNDO_DEPTH: usize = 100;

#[derive(Default)]
enum MailboxClose {
    #[default]
    Idle,
    AwaitingPublication,
    Published,
}

impl Preview {
    pub(crate) fn read_only(&self) -> bool {
        self.read_only_reason.is_some()
    }

    fn notify_read_only_transition(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.read_only_transition_pending) {
            cx.notify();
        }
    }

    fn stop_read_only_workers(&mut self, window: &mut Window) {
        self.pause();
        self.set_grade_compare(false);
        self.source_watch = None;
        if let Some(source) = &mut self.source_preview {
            source.release_decoder();
        }
        self.filmstrips.stop(window);
        self.media_cache.stop();
        drop(self.renderer.borrow_mut().take());
        if let Ok(mut ahead) = self.ahead.lock() {
            ahead.invalidate();
        }
        self.in_flight = false;
        self.painters = None;
        self.frame_cache = None;
    }

    fn read_only_has_unsaved_work(&self) -> bool {
        self.dirty || self.inline.is_some() || self.draft.is_some() || self.transcript_edit.is_some()
    }

    pub(crate) fn refuse_read_only(&mut self) -> bool {
        let Some(reason) = self.read_only_reason.as_ref() else { return false };
        self.note = Some(format!("Read-only · {reason}"));
        true
    }

    pub(crate) fn mark_incompatible(&mut self, error: &anyhow::Error) -> bool {
        if !error.is::<plastic_core::compat::IncompatibleProject>() {
            return false;
        }
        if self.read_only_reason.is_none() {
            self.read_only_reason = Some(error.to_string());
            self.read_only_transition_pending = true;
            // Read-only can be entered from command/recovery paths as well as
            // the watcher tick. Stop and join both disk-cache workers at the
            // transition itself so neither path can write after refusal.
            self.media_cache.stop();
            self.filmstrips.stop_worker();
            self.chrome.storage.stop_worker();
            self.stop_ingest_workers();
            self.export = None;
            self.background_export = None;
            self.export_preflight = None;
            self.graphic_edit = None;
            self.source_watch = None;
            self.grade_compare = None;
            self.stabilize.job = None;
            self.stabilize.compare = false;
            self.dirty |= self.inline.is_some() || self.draft.is_some() || self.transcript_edit.is_some();
            if let Some(chat) = &mut self.chat {
                chat.stop_and_reap();
            }
            self.app.chat_status = None;
            self.transcription = None;
            self.chrome.audio_job = None;
            self.chrome.silence_job = None;
            self.chrome.reference.cancel();
        }
        self.note = Some("Restart to update · this project is read-only".into());
        true
    }

    pub(crate) fn close_key_with_recovery(&mut self, key: &str, window: &mut Window) {
        if !self.read_only() && key == "d" && self.close_prompt.visible()
            && let Err(error) = self.clear_recovery_draft()
        {
            self.note = Some(format!("Could not discard recovery draft: {error:#}"));
            return;
        }
        self.close_key(key, window);
    }

    fn read_only_close_dialog(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if !self.close_prompt.visible() { return div().into_any_element(); }
        let button = |id: &'static str, label: &'static str, key: &'static str| {
            theme::keyboard_button(chrome::text_button(id, label)).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_key_with_recovery(key, window);
                    cx.notify();
                },
            ))
        };
        div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099))
            .flex().items_center().justify_center()
            .child(div().w(px(400.)).p(px(20.)).rounded(px(theme::LG)).bg(rgb(theme::DIALOG))
                .child(chrome::heading("Discard unsaved edits?"))
                .child("This project is read-only. Save is disabled; choose whether to keep or discard the edits in this window.")
                .child(chrome::flex_row().justify_end().gap(px(theme::SM)).pt(px(theme::XL))
                    .child(button("readonly_keep", "Keep window open", "escape"))
                    .child(button("readonly_discard", "Discard edits", "d").text_color(rgb(theme::WARNING)))))
            .into_any_element()
    }

    /// Commit inline text before checking dirtiness so close cannot silently discard its draft.
    fn prepare_close(&mut self, window: &mut Window) -> bool {
        if self.read_only() {
            if self.read_only_has_unsaved_work() {
                self.close_prompt = editing::ClosePrompt::Asking;
                return false;
            }
            return true;
        }
        self.set_grade_compare(false);
        if self.chrome.storage.moving() {
            self.note = Some("Wait for the library move or cancel it before closing.".into());
            return false;
        }
        if self.background_export.is_some() {
            self.note = Some("Wait for the background export before closing.".into());
            return false;
        }
        if self.chat.as_mut().is_some_and(chat::Chat::wait_to_close) {
            return false;
        }
        if self.close_prompt == editing::ClosePrompt::Saving {
            return false;
        }
        let had_inline = self.inline.is_some();
        if had_inline {
            self.commit_inline();
        }
        let close = close_confirmed(self.dirty, had_inline);
        self.close_prompt = if close { editing::ClosePrompt::Editing } else { editing::ClosePrompt::Asking };
        if !close {
            window.focus(&self.focus);
        }
        close
    }

    fn seek(&mut self, frame: u64) {
        self.seek_with_reveal(frame, true);
    }

    fn seek_with_reveal(&mut self, frame: u64, reveal: bool) {
        let (target, playing) = seek_playback(frame, self.total, self.playing, Instant::now());
        clear_frame_error(&mut self.error);
        self.generation = self.generation.wrapping_add(1);
        self.target = target;
        self.chrome.seek_reveal_pending |= reveal;
        self.playing = playing;
        self.buffering = playing.map(|_| Instant::now());
        if playing.is_some() {
            self.presentation_last_at = None;
            self.presentation_max_hold = Duration::ZERO;
            self.presentation_count = 0;
            self.playback_buffer_wait = Duration::ZERO;
        }
        let needs_picture = !self.asleep() && needs_render(self.total, self.renderer_disconnected, false,
            self.image.is_none(), self.shown, target, self.error.is_some());
        self.in_flight = request_seek(&self.ahead, &self.requests,
            RenderRequest { frame: target, generation: self.generation }, needs_picture);
        self.retire_audio();
        self.cancel_audio_start();
        reset_audio_error(&mut self.audio_error);
        if playing.is_some() {
            self.prepare_audio(target);
        }
    }

    fn toggle(&mut self) {
        if !self.resume_preview() || !can_play(self.total, self.error.is_some(), self.renderer_disconnected) {
            return;
        }
        if self.playing.is_some() {
            self.pause();
        } else {
            let now = Instant::now();
            self.filmstrips.block(true);
            self.media_cache.block(true);
            reset_audio_error(&mut self.audio_error);
            self.presentation_last_at = None;
            self.presentation_max_hold = Duration::ZERO;
            self.presentation_count = 0;
            self.playback_buffer_wait = Duration::ZERO;
            self.playing = Some((now, self.target));
            self.buffering = Some(now);
            self.prepare_audio(self.target);
        }
    }

    fn pause(&mut self) {
        self.filmstrips.block(false);
        self.media_cache.block(self.asleep());
        if self.playing.is_some()
            && let Some(previous) = self.presentation_last_at
        {
            self.presentation_max_hold = self.presentation_max_hold.max(self.presentation_origin.elapsed() - previous);
        }
        self.playing = None;
        self.buffering = None;
        self.cancel_audio_start();
        self.retire_audio();
    }

    fn retire_audio(&mut self) {
        if let Some(audio) = self.audio.take() {
            audio.set_picture_end(0, self.fps);
            self.audio_output_health += audio.output_health();
            retire_edit_audio(audio);
        }
    }

    fn cancel_audio_start(&mut self) {
        if let Some(startup) = &mut self.audio_start {
            startup.canceled.store(true, std::sync::atomic::Ordering::Relaxed);
            startup.start = None;
        }
    }

    fn lane_width(window: &Window) -> f32 {
        (f32::from(window.viewport_size().width) - timeline::LABEL_W - pro_meters::METER_W).max(1.0)
    }

    /// Applies `op` with undo, then refreshes the renderer, the sound and the length.
    fn edit(&mut self, op: Op) {
        self.edit_with_selection(op, false);
    }

    fn edit_with_selection(&mut self, op: Op, keep_selection: bool) {
        if self.refuse_read_only() { return; }
        let grouped = matches!(op, Op::Batch { .. });
        let keep_selection = keep_selection || matches!(
            op,
            Op::SetTrack { .. } | Op::AddTrack { .. } | Op::Marker { .. } | Op::RemoveMarker { .. }
        );
        let mut next = match prepare_project_edit(&self.project, &op) {
            Ok(next) => next,
            Err(e) => {
                let note = format!("{e:#}");
                self.blocked_edit = editing::blocked_lane(&self.project, &op)
                    .map(|track| (track.to_owned(), note.clone()));
                self.notice_details = None;
                self.note = Some(note);
                return;
            }
        };
        let added = if keep_selection { None } else { editing::added_items(&self.project, &next.project, &op) };
        let lint = graphic_edit::changed_sources(&self.project, &next.project);
        self.approve_graphic_edit(lint, move |this| {
            if keep_selection {
                next.selected.clone_from(&this.selected);
            }
            let changed = commit_project_edit(
                &mut this.project, &mut this.selected, &mut this.history, &mut this.future, next,
            );
            if !keep_selection && !grouped {
                this.selection = this.selected.iter().cloned().collect();
            } else if let Some(added) = added {
                this.selection = added;
            }
            this.note = None;
            this.blocked_edit = None;
            this.notice_details = None;
            if changed {
                if this.history.len() > UNDO_DEPTH {
                    this.history.drop_oldest();
                }
                this.after_edit();
            }
        });
    }

    fn undo(&mut self) {
        self.move_history(true);
    }

    fn redo(&mut self) {
        self.move_history(false);
    }

    fn commit_snapshot(&mut self, project: Project) {
        if self.refuse_read_only() { return; }
        let next = HistoryState { project, selected: self.selected.clone() };
        if commit_project_edit(&mut self.project, &mut self.selected, &mut self.history, &mut self.future, next) {
            if self.history.len() > UNDO_DEPTH {
                self.history.drop_oldest();
            }
            self.after_edit();
        }
    }

    fn move_history(&mut self, undo: bool) {
        if self.refuse_read_only() { return; }
        self.set_grade_compare(false);
        let from = if undo { &self.history } else { &self.future };
        let Some(next) = from.last() else {
            self.note = Some(if undo { "Nothing to undo." } else { "Nothing to redo." }.into());
            return;
        };
        if !locked_items_unchanged(&self.project, &next.project) {
            let action = if undo { "undo" } else { "redo" };
            self.note = Some(format!("{action} refused: it would change a locked track"));
            return;
        }
        let lint = graphic_edit::changed_sources(&self.project, &next.project);
        let was_pending = !lint.is_empty();
        self.approve_graphic_edit(lint, move |this| {
            let (from, to) = if undo {
                (&mut this.history, &mut this.future)
            } else {
                (&mut this.future, &mut this.history)
            };
            if commit_history(&mut this.project, &mut this.selected, from, to) {
                this.after_edit();
                if was_pending {
                    this.note = None;
                }
            }
        });
    }

    fn approve_graphic_edit(
        &mut self,
        sources: graphic_edit::Checks,
        apply: impl FnOnce(&mut Self) + 'static,
    ) {
        if sources.is_empty() {
            if !self.refuse_read_only() { apply(self); }
        } else if self.graphic_edit.is_some() {
            self.note = Some("a source edit is still checking; retry when it finishes".into());
        } else {
            let apply: GraphicEditAction = Box::new(move |this| {
                if !this.refuse_read_only() { apply(this); }
            });
            let dir = self.dir.clone();
            match graphic_edit::Approval::start(apply, move |cancel| {
                graphic_edit::validate(&repo_root(), &dir, &sources, cancel)
            }) {
                Ok(pending) => {
                    self.graphic_edit = Some(pending);
                    self.note = Some("Checking source…".into());
                }
                Err(e) => self.note = Some(format!("{e:#}")),
            }
        }
    }

    fn poll_graphic_edit(&mut self) {
        if self.graphic_edit.as_ref().is_some_and(graphic_edit::Approval::is_ready)
            && let Some(pending) = self.graphic_edit.take()
        {
            match pending.finish() {
                Ok(apply) => apply(self),
                Err(e) => self.note = Some(format!("{e:#}")),
            }
        }
    }

    fn after_edit(&mut self) {
        if self.read_only() { return; }
        self.tools.cancel_drag();
        self.fade_drag = None;
        self.project_edit_version = self.project_edit_version.wrapping_add(1);
        self.grade_compare = None;
        self.stabilize.compare &= bf22_stabilize::has_stabilized(&self.project);
        self.chrome.selected_gap = None;
        self.chrome.gap_menu = None;
        self.chrome.timeline_art.project_changed();
        self.numeric_input = None;
        self.slider_drag = None;
        self.draft = None;
        self.marker_order = timeline::marker_order(&self.project);
        if let Some(pending) = &mut self.graphic_edit {
            pending.invalidate();
        }
        if !self.asleep() {
            self.media_cache.update(&self.project, &self.dir);
        }
        if self.export_missing.is_some() {
            self.export_missing = Some(relink::missing_export_media(&self.project, &self.dir));
        }
        if self.browser_selected.as_ref().is_some_and(|id| !self.project.media.contains_key(id)) {
            self.browser_selected = None;
        }
        self.chrome.library_selected.retain(|id| self.project.media.contains_key(id));
        self.name = self.project.name.clone();
        if self.fps != self.project.canvas.fps {
            let at = plastic_core::time::Time::of_frame(self.target, self.fps);
            self.target = at.frame_ceil(self.project.canvas.fps);
        }
        self.fps = self.project.canvas.fps;
        if self
            .selected
            .as_deref()
            .is_some_and(|id| ops::find(&self.project, id).is_none())
        {
            self.selected = None;
        }
        self.selection
            .retain(|id| ops::find(&self.project, id).is_some());
        if let Some(id) = &self.selected {
            self.selection.insert(id.clone());
        }
        self.dirty = project_is_dirty(&self.project, &self.saved);
        self.record_recovery_draft();
        self.total = frame_count(&self.project);
        self.sync_range_end();
        if self.total == 0 {
            self.pause();
        }
        self.target = self.target.min(self.total.saturating_sub(1));
        self.send_project(Arc::new(self.project.clone()));
        self.error = None;
        reset_audio_error(&mut self.audio_error);
        if self.playing.is_some() {
            reanchor_wall_clock(&mut self.playing, self.target, Instant::now());
        }
    }

    /// Hands `project` to the renderer and invalidates affected look-ahead frames.
    fn send_project(&mut self, project: Arc<Project>) {
        self.send_picture_project(project);
        self.cancel_audio_start();
        self.retire_audio();
        if self.playing.is_some() {
            let now = Instant::now();
            self.playing = Some((now, self.target));
            self.buffering = Some(now);
            self.prepare_audio(self.target);
        }
    }

    fn send_picture_project(&mut self, project: Arc<Project>) {
        // The before/after compare is picture-only: history, saves and export keep the real project.
        let project = bf22_stabilize::picture(&self.stabilize, &project, &self.dir).map_or(project, Arc::new);
        self.generation = self.generation.wrapping_add(1);
        self.subject_reports = Default::default();
        let _ = submit_picture_revision(&self.ahead, &self.projects, project, self.target, self.generation);
        self.shown = u64::MAX;
        self.in_flight = false;
        self.buffering = self.playing.map(|_| Instant::now());
    }

    fn set_grade_compare(&mut self, held: bool) {
        if !held {
            if self.grade_compare.take().is_some() {
                self.send_picture_project(Arc::new(self.project.clone()));
            }
            return;
        }
        if self.grade_compare.is_some() || self.selection.len() > 1 || self.draft.is_some()
            || self.panel != Some(panels::Panel::Colour)
        {
            return;
        }
        let Some(id) = self.selected.clone() else { return };
        if let Some(project) = u1_inspector_preview::without_grade(&self.project, &id) {
            self.grade_compare = Some(id);
            self.send_picture_project(Arc::new(project));
        }
    }

    fn mailbox_select_many(&mut self, items: Vec<String>, window: &Window) -> Result<()> {
        let selection: std::collections::BTreeSet<_> = items.iter().cloned().collect();
        anyhow::ensure!(selection.len() == items.len(), "multi-selection has duplicate item ids");
        anyhow::ensure!(selection.iter().all(|id| ops::find(&self.project, id).is_some()),
            "multi-selection has an unknown item");
        let primary = items.into_iter().next();
        if self.selected != primary || self.selection != selection {
            self.set_grade_compare(false);
            self.numeric_input = None;
            self.finish_slider(false);
        }
        self.layout_track = None;
        self.selection = selection;
        self.selected = primary;
        self.reveal_selected_track(window);
        Ok(())
    }

    fn sync_disk(&mut self, check: PictureDiskCheck) -> Result<()> {
        if self.read_only() { return Ok(()); }
        let disk = match read_picture_revision(&mut self.app, check) {
            Ok(disk) => disk,
            Err(error) => {
                self.mark_incompatible(&error);
                return Err(error);
            }
        };
        if let Some(disk) = disk {
            self.merge_observed_disk(disk);
        }
        Ok(())
    }

    fn merge_disk(&mut self, disk: Option<Project>) {
        if self.read_only() { return; }
        let Some(disk) = disk else {
            return;
        };
        // The Chat worker reads its snapshot off-thread. The watcher can
        // already have published a newer edit by the time Chat delivers it.
        match self.app.disk(true) {
            Ok(latest) => self.merge_observed_disk(latest.unwrap_or(disk)),
            Err(error) => {
                if !self.mark_incompatible(&error) {
                    self.note = Some(format!("external project unreadable; save blocked: {error:#}"));
                }
            }
        }
    }

    pub(crate) fn merge_observed_disk(&mut self, disk: Project) {
        if self.read_only() { return; }
        if disk == self.saved && self.external.is_none() {
            return;
        }
        self.external = Some(disk.clone());
        let merged = plastic_core::merge::merge(&self.saved, &self.project, &disk);
        self.merge_blocked = merged.blocked;
        self.conflicts = merged.conflicts;
        if !self.conflicts.is_empty() {
            self.note = Some(conflict_presentation(self.conflicts.len(), self.merge_blocked).0);
            return;
        }
        self.adopt_merge(merged.project, disk);
        self.note = Some("reloaded external edits".into());
    }

    /// Shows `project`, merged from the editor's edits and `disk`, with `disk` as the new base.
    fn adopt_merge(&mut self, project: Project, disk: Project) {
        // Rebase undo snapshots too: undo must not erase an external disjoint edit.
        rebase_states(&mut self.history, &self.saved, &disk);
        rebase_states(&mut self.future, &self.saved, &disk);
        let at = self.playhead();
        self.source_marks.reconcile(&self.project, &project);
        self.project = project;
        self.target = at.frame_ceil(self.project.canvas.fps);
        // `target` is now in the new rate; after_edit must not convert it again.
        self.fps = self.project.canvas.fps;
        self.saved = disk;
        self.external = None;
        self.conflicts.clear();
        self.merge_blocked = false;
        self.drag = None;
        self.after_edit();
    }

    /// ⌘R: their version of each conflicting item, keeping every unrelated edit on both sides.
    /// Without an outside edit, or when the merge is blocked, it reloads the whole project.
    fn take_theirs(&mut self) {
        if self.refuse_read_only() { return; }
        match self.app.disk(true) {
            Ok(Some(disk)) => self.external = Some(disk),
            Ok(None) => {}
            Err(e) => {
                if !self.mark_incompatible(&e) {
                    self.note = Some(format!("take theirs refused: cannot read disk: {e:#}"));
                }
                return;
            }
        }
        let Some(disk) = self.external.clone() else {
            return self.reload();
        };
        let Some(project) = take_theirs_merge(&self.saved, &self.project, &disk) else {
            return self.reload();
        };
        self.adopt_merge(project, disk);
        self.note = Some("took theirs for the conflicting items; your other edits are kept".into());
    }

    fn reload(&mut self) {
        if self.refuse_read_only() { return; }
        match app::read_project(&self.dir) {
            Ok((project, revision)) => {
                // Explicit reload can refresh files replaced in place without a model change.
                if project == self.project && let Ok(mut ahead) = self.ahead.lock() {
                    ahead.invalidate();
                }
                let at = self.playhead();
                self.source_marks.reconcile(&self.project, &project);
                self.project = project.clone();
                self.target = at.frame_ceil(self.project.canvas.fps);
                self.saved = project;
                self.app.revision = revision;
                self.external = None;
                self.conflicts.clear();
                self.merge_blocked = false;
                self.history.clear();
                self.future.clear();
                self.drag = None;
                self.after_edit();
                self.note = Some("reloaded from disk".into());
            }
            Err(e) => {
                if !self.mark_incompatible(&e) { self.note = Some(format!("reload failed: {e:#}")); }
            }
        }
    }

    fn save(&mut self, keep_ours: bool) {
        if self.refuse_read_only() { return; }
        match self.app.disk(true) {
            Ok(Some(disk)) => self.external = Some(disk),
            Ok(None) => {}
            Err(e) => {
                if !self.mark_incompatible(&e) {
                    self.note = Some(format!("save refused: cannot read disk: {e:#}"));
                }
                return;
            }
        }
        let external = self.external.clone();
        let candidate = if let Some(disk) = external.as_ref() {
            match merge_for_save(&self.saved, &self.project, disk, keep_ours) {
                Ok(candidate) => candidate,
                Err(e) => {
                    let merged = plastic_core::merge::merge(&self.saved, &self.project, disk);
                    let blocked = merged.blocked;
                    self.conflicts = merged.conflicts;
                    self.merge_blocked = blocked;
                    self.note = Some(if blocked && !self.conflicts.is_empty() {
                        conflict_presentation(self.conflicts.len(), true).0
                    } else if !self.conflicts.is_empty() {
                        conflict_presentation(self.conflicts.len(), false).0
                    } else {
                        format!("{e:#}")
                    });
                    return;
                }
            }
        } else {
            self.conflicts.clear();
            self.merge_blocked = false;
            self.project.clone()
        };
        let expected = self.app.revision.clone();
        let checks =
            graphic_edit::changed_sources(external.as_ref().unwrap_or(&self.saved), &candidate);
        self.approve_graphic_edit(checks, move |this| {
            this.commit_save(candidate, external, expected)
        });
    }

    fn commit_save(&mut self, candidate: Project, external: Option<Project>, expected: String) {
        if self.refuse_read_only() { return; }
        if let Err(error) = plastic_core::compat::check_project(&candidate) {
            self.mark_incompatible(&error);
            return;
        }
        let base = self.saved.clone();
        let at = self.playhead();
        let changed = self.project != candidate;
        let save_dir = self.dir.clone();
        match save_and_retry_saved_preview(
            &candidate,
            !changed && self.draft.is_none() && self.grade_compare.is_none(),
            &save_dir,
            &expected,
            |project| self.send_picture_project(project),
        ) {
            Ok(written) => {
                if written && let Some(chat) = &mut self.chat { chat.editor_saved(); }
                if let Some(disk) = external.as_ref() {
                    rebase_states(&mut self.history, &base, disk);
                    rebase_states(&mut self.future, &base, disk);
                }
                self.project = candidate;
                self.saved = self.project.clone();
                self.external = None;
                self.conflicts.clear();
                self.merge_blocked = false;
                if changed {
                    self.target = at.frame_ceil(self.project.canvas.fps);
                    self.after_edit();
                }
                self.dirty = false;
                let draft_result = self.clear_recovery_draft();
                self.close_prompt.saved();
                if let Err(e) = acknowledge_saved_project(&mut self.app, &self.project, written) {
                    self.note = Some(format!("saved, revision read failed: {e:#}"));
                    return;
                }
                self.note = Some(match draft_result {
                    Ok(()) => "saved".into(),
                    Err(error) => format!("Project saved, but recovery draft could not be cleared: {error:#}"),
                });
                self.chrome.saved_at = Some(Instant::now());
            }
            Err(e) if is_stale_save(&e) => match self.app.disk(true) {
                Ok(Some(disk)) => {
                    if let Err(error) = plastic_core::compat::check_project(&disk) {
                        self.mark_incompatible(&error);
                        return;
                    }
                    let merged = plastic_core::merge::merge(
                        &self.saved,
                        &self.project,
                        &disk,
                    );
                    self.conflicts = merged.conflicts;
                    self.merge_blocked = merged.blocked;
                    self.external = Some(disk);
                    self.note = Some(if self.conflicts.is_empty() {
                        "a newer edit arrived while saving; merged it, save again".into()
                    } else {
                        conflict_presentation(self.conflicts.len(), self.merge_blocked).0
                    });
                }
                Ok(None) => self.note = Some(format!("save failed: {e:#}")),
                Err(read_error) => {
                    if !self.mark_incompatible(&read_error) {
                        self.note = Some(format!("save was stale and disk could not be reread: {read_error:#}"));
                    }
                }
            },
                Err(e) => {
                    if !self.mark_incompatible(&e) { self.note = Some(format!("save failed: {e:#}")); }
                }
        }
    }

    fn playhead(&self) -> plastic_core::time::Time {
        plastic_core::time::Time::of_frame(self.target, self.fps)
    }

    fn ripple_delete_selected(&mut self) {
        let ranges = self
            .selection_ids()
            .iter()
            .filter_map(|id| ops::find(&self.project, id))
            .map(|(t, i)| {
                let it = &self.project.tracks[t].items[i];
                (it.start, it.end)
            })
            .collect::<Vec<_>>();
        if ranges.is_empty() {
            self.note = Some("Select a clip to ripple delete.".into());
        } else {
            self.edit(Op::RippleDelete { ranges });
        }
    }

    fn add_files_to_project(&mut self, paths: &[PathBuf], place: bool) {
        if self.refuse_read_only() { return; }
        use plastic_core::model::{Content, Gain, Item, Media, MediaKind, TrackKind};
        let catalog_before = (!place).then(|| self.project.clone());
        let mut placed = 0;
        for path in paths {
            let Ok(abs) = std::fs::canonicalize(path) else {
                continue;
            };
            let Ok(info) = plastic_media::probe::probe(&abs) else {
                self.note = Some(format!("cannot read {}", abs.display()));
                continue;
            };
            let image = matches!(
                abs.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .as_deref(),
                Some("png" | "jpg" | "jpeg" | "webp" | "gif")
            );
            let duration = plastic_core::time::Time::from_secs_ms(info.duration);
            let kind = match (&info.video, &info.audio) {
                (Some(v), _) if image => MediaKind::Image {
                    width: v.width,
                    height: v.height,
                },
                (Some(v), a) => MediaKind::Video {
                    width: v.width,
                    height: v.height,
                    duration,
                    has_audio: a.is_some(),
                },
                (None, Some(_)) => MediaKind::Audio { duration },
                _ => continue,
            };
            let stem: String = abs
                .file_stem()
                .map_or("media".into(), |s| s.to_string_lossy().into_owned())
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let id = (1..)
                .map(|n| {
                    if n == 1 {
                        stem.clone()
                    } else {
                        format!("{stem}-{n}")
                    }
                })
                .find(|id| !self.project.media.contains_key(id))
                .unwrap_or(stem);
            let name = abs
                .file_name()
                .map_or(String::new(), |s| s.to_string_lossy().into_owned());
            let before = place.then(|| self.project.clone());
            if ops::add_media(
                &mut self.project,
                &id,
                Media {
                    name: name.clone(),
                    path: abs.strip_prefix(&self.dir).unwrap_or(&abs).to_path_buf(),
                    kind: kind.clone(),
                },
            )
            .is_err()
            {
                continue;
            }
            let Some(before) = before else {
                placed += 1;
                continue;
            };
            let want = if matches!(kind, MediaKind::Audio { .. }) {
                TrackKind::Audio
            } else {
                TrackKind::Video
            };
            let track = match self
                .project
                .tracks
                .iter()
                .find(|t| t.kind == want && !t.locked)
                .map(|t| t.id.clone())
            {
                Some(t) => t,
                None => {
                    let stem = if want == TrackKind::Audio {
                        "audio"
                    } else {
                        "video"
                    };
                    let id = std::iter::once(stem.to_owned())
                        .chain((2..).map(|n| format!("{stem}-{n}")))
                        .find(|id| !self.project.tracks.iter().any(|t| &t.id == id))
                        .expect("free track id");
                    let _ = ops::apply(
                        &mut self.project,
                        &Op::AddTrack {
                            id: id.clone(),
                            name: stem.into(),
                            kind: want,
                            index: usize::MAX,
                        },
                    );
                    id
                }
            };
            let at = self.playhead();
            let len = if image {
                plastic_core::time::Time::from_millis(5000)
            } else {
                duration
            };
            let content = match kind {
                MediaKind::Image { .. } => Content::Image {
                    media: id.clone(),
                    look: Default::default(),
                },
                MediaKind::Video { has_audio, .. } => Content::Video {
                    audio_source: None,
                    media: id.clone(),
                    src_in: plastic_core::time::Time::ZERO,
                    audio: has_audio.then_some(Gain::UNITY),
                    look: Default::default(),
                    speed: Default::default(),
                },
                _ => Content::Audio {
                    media: id.clone(),
                    src_in: plastic_core::time::Time::ZERO,
                    gain: Gain::UNITY,
                    speed: Default::default(),
                },
            };
            let item = Item {
                id: String::new(),
                name,
                start: at,
                end: at + len,
                content,
                hidden: false,
                z_index: 0.0,
                unsupported: Default::default(),
            };
            match ops::apply(
                &mut self.project,
                &Op::Insert {
                    track,
                    item: Box::new(item),
                },
            ) {
                Ok(sel) => {
                    self.history.push(HistoryState {
                        project: before,
                        selected: self.selected.clone(),
                    });
                    self.selected = sel;
                    placed += 1;
                }
                Err(e) => {
                    self.project = before;
                    self.note = Some(format!("{e:#}"));
                }
            }
        }
        if placed > 0 {
            if let Some(project) = catalog_before {
                self.history.push(HistoryState { project, selected: self.selected.clone() });
            }
            self.future.clear();
            self.note = Some(format!("added {placed} file(s) {}", if place { "at the playhead" } else { "to the library" }));
            self.after_edit();
        }
    }

    fn route_file_drop(&mut self, paths: &[PathBuf], position: gpui::Point<gpui::Pixels>, window: &mut Window) {
        let paths = self.local_dropped_files(paths);
        if paths.is_empty() {
            return;
        }
        if self.chrome.panel_open(chrome::SidePanel::Chat, f32::from(window.viewport_size().width))
            && self.chrome.measured.contains("chat_input", &position)
        {
            self.attach_chat_files(&paths, window);
        } else {
            self.ingest_files(&paths);
        }
    }

    fn close_export_dialog(&mut self) {
        self.export_dialog = false;
        self.export_settings.reset_advanced(self.legacy_export_controls);
        self.export_settings.video_range.close();
        self.export_outcome = None;
        self.export_diagnostics = Default::default();
        if self.export_settings.confirmed.is_some() || self.export_missing.is_some() {
            self.note = None;
        }
        self.export_missing = None;
        self.export_settings.confirmed = None;
        self.export_preflight = None;
        self.export_override_warnings.clear();
    }

    fn toggle_export_dialog(&mut self) {
        if self.export.is_some() {
            self.export_dialog = !self.export_dialog;
            self.confirm_export_cancel = false;
        } else if self.export_dialog {
            self.close_export_dialog();
        } else {
            self.export_dialog = true;
        }
    }

    fn request_export(&mut self, replace: bool, auto_export: bool) {
        if self.is_exporting() || self.show_missing_export_media() {
            return;
        }
        if auto_export && !self.validate_export_destinations(&self.export_settings.mode().outputs(&self.export_path())) {
            return;
        }
        if let Some(ExportPreflight::Running { auto_export: pending, .. }) = &mut self.export_preflight {
            *pending |= auto_export;
            return;
        }
        let check = match self.export_check() {
            Ok(check) => check,
            Err(error) => { self.note = Some(error.to_string()); return; }
        };
        let current_result = self.export_preflight.as_ref().is_some_and(|state| match state {
            ExportPreflight::Warnings { check: previous, .. } | ExportPreflight::Passed { check: previous, .. } => *previous == check,
            ExportPreflight::Running { .. } => false,
        });
        if current_result {
            if auto_export && let Some(ExportPreflight::Passed { output_fps, .. }) = self.export_preflight {
                self.export_preflight = None;
                self.start_export(replace, output_fps, check.span);
            }
            return;
        }
        let project = self.project.clone();
        let dir = self.dir.clone();
        let rate = self.export_settings.rate();
        self.export_override_warnings.clear();
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let output_fps = match rate {
                panels::ExportRate::SameAsProject => None,
                panels::ExportRate::Auto => Some(bf18_verify::auto_delivery_fps(&project, &dir)),
                panels::ExportRate::Fixed(fps) => Some(fps),
            };
            let verify_fps = Some(output_fps.unwrap_or(project.canvas.fps));
            let _ = sender.send((output_fps, bf18_verify::quick_verify(&project, &dir, verify_fps, check.span)));
        });
        self.export_preflight = Some(ExportPreflight::Running { result, check, replace, auto_export });
        self.export_dialog = true;
        self.note = Some("Checking the export…".into());
    }

    fn export_check(&self) -> Result<ExportCheck> {
        Ok(ExportCheck { version: self.project_edit_version, rate_choice: self.export_settings.fps, span: self.export_video_span()? })
    }

    fn poll_export_preflight(&mut self) -> bool {
        let Some(ExportPreflight::Running { result, check, replace, auto_export }) = &self.export_preflight else {
            return false;
        };
        let (check, replace, auto_export) = (*check, *replace, *auto_export);
        let (output_fps, result) = match result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => (None, Err(anyhow::anyhow!("verification worker stopped unexpectedly"))),
        };
        if self.export_check().ok() != Some(check) {
            self.export_preflight = None;
            self.request_export(replace, auto_export);
            return true;
        }
        let warnings = match result {
            Ok(warnings) => warnings,
            Err(error) => vec![bf18_verify::Warning {
                message: format!("Quick verify could not finish: {error:#}"), item: None, at: None,
            }],
        };
        if warnings.is_empty() {
            if auto_export {
                self.export_preflight = None;
                self.start_export(replace, output_fps, check.span);
            } else {
                self.export_preflight = Some(ExportPreflight::Passed { check, output_fps });
                self.note = Some("Quick verify passed. Ready to export.".into());
            }
        } else {
            self.note = Some(format!("Quick verify found {} warning(s). Review them before exporting.", warnings.len()));
            self.export_preflight = Some(ExportPreflight::Warnings { warnings, check, output_fps, replace });
        }
        true
    }

    fn export_anyway(&mut self) {
        let Some(ExportPreflight::Warnings { warnings, check, output_fps, replace }) = self.export_preflight.take() else {
            return;
        };
        if self.export_check().ok() != Some(check) {
            self.request_export(replace, true);
            return;
        }
        self.export_override_warnings = warnings.into_iter().map(|warning| warning.message).collect();
        self.start_export(replace, output_fps, check.span);
    }

    fn jump_to_export_warning(&mut self, index: usize) {
        let Some(ExportPreflight::Warnings { warnings, .. }) = &self.export_preflight else { return };
        let Some(warning) = warnings.get(index) else { return };
        let item = warning.item.clone();
        let frame = warning.at.or_else(|| item.as_deref().and_then(|id| {
            let (track, index) = ops::find(&self.project, id)?;
            Some(self.project.tracks[track].items[index].start)
        })).map(|at| at.frame_ceil(self.fps));
        let selection_defines_range = self.export_settings.destination == u7b_export_dialog::Destination::Video
            && self.export_settings.video_range.saved.mode == video_export_range::Mode::Selection;
        if !selection_defines_range && let Some(item) = item.filter(|id| ops::find(&self.project, id).is_some()) {
            self.selected = Some(item.clone());
            self.selection.clear();
            self.selection.insert(item);
        }
        if let Some(frame) = frame {
            self.seek(frame);
        }
    }

    fn cycle_canvas_fps(&mut self) {
        let current = self.project.canvas.fps;
        let next = CANVAS_FPS_RATES[(CANVAS_FPS_RATES.iter().position(|fps| *fps == current).unwrap_or(0) + 1) % CANVAS_FPS_RATES.len()];
        if next == current {
            return;
        }
        let mut project = self.project.clone();
        project.canvas.fps = next;
        if validate_fps(next).is_err() || !project.problems().is_empty() {
            self.note = Some(format!("Canvas frame rate {next} fps is not valid for this project."));
            return;
        }
        self.commit_snapshot(project);
    }

    fn show_missing_export_media(&mut self) -> bool {
        let missing = relink::missing_export_media(&self.project, &self.dir);
        if let Some(id) = missing.first() {
            self.note = Some(format!("Missing media: {}", self.project.media[id].name));
            self.export_missing = Some(missing);
            self.export_preflight = None;
            self.export_dialog = true;
            return true;
        }
        self.export_missing = None;
        false
    }

    fn validate_export_destinations(&mut self, outputs: &[PathBuf]) -> bool {
        if let Err(error) = check_export_destinations(&self.project, &self.dir, outputs) {
            let outcome = panels::ExportOutcome::Failed(format!("Export blocked: {error:#}"));
            self.note = Some(outcome.status());
            self.export_outcome = Some(outcome);
            self.export_dialog = true;
            self.export_preflight = None;
            return false;
        }
        true
    }

    fn start_export(&mut self, replace: bool, output_fps: Option<u32>, span: Option<video_export_range::Span>) {
        if self.refuse_read_only() { return; }
        if self.is_exporting() || self.show_missing_export_media() {
            return;
        }
        let out = self.export_path();
        let frames = span.map(|span| span.frames(self.project.duration(), output_fps.unwrap_or(self.project.canvas.fps)));
        if frames.as_ref().is_some_and(std::ops::Range::is_empty) {
            self.note = Some("Choose an export range with at least one output frame.".into());
            return;
        }
        let mode = self.export_settings.mode();
        let outputs = mode.outputs(&out);
        if !self.validate_export_destinations(&outputs) {
            return;
        }
        if self.export_settings.requires_new_destination() && out.symlink_metadata().is_ok() {
            self.note = Some("Choose a new path when including media.".into());
            return;
        }
        // Replace applies only to the displayed path. The encoder keeps the prior
        // file until a complete export is ready to rename over it.
        let replace = replace && self.export_settings.confirmed.as_ref() == Some(&out);
        let exists = outputs.iter().find(|path| path.symlink_metadata().is_ok());
        if let Some(existing) = exists && !replace {
            self.note = Some(format!(
                "{} already exists.",
                existing.display()
            ));
            self.export_settings.confirmed = Some(out);
            self.export_dialog = true;
            return;
        }
        let preset_save_error = self.export_settings.save_for_project(&self.dir, self.read_only()).err();
        self.active_export_verify_warnings = std::mem::take(&mut self.export_override_warnings);
        self.close_export_dialog();
        self.export_dialog = true;
        self.note = None;
        self.notice_details = None;
        let project = self.project.clone();
        let opts = plastic_render::export::ExportOptions {
            out,
            frames,
            bitrate_mbps: self.export_settings.bitrate(),
            repo_root: repo_root(),
            code_workers: 4,
            cancel: Default::default(),
            codec: self.export_settings.codec(),
            size: self.export_settings.resolution(project.canvas.width, project.canvas.height),
            fps: output_fps,
        };
        self.export = Some(ExportJob::start(project, self.dir.clone(), opts, replace, mode));
        if let Some(error) = preset_save_error {
            self.note = Some(format!("Export started; preset could not be remembered: {error:#}"));
        }
    }

    fn is_exporting(&self) -> bool {
        self.export.is_some() || self.background_export.is_some()
    }

    fn start_background_export(&mut self, out: PathBuf) -> Result<()> {
        use plastic_media::encode::Codec;
        anyhow::ensure!(!self.is_exporting(), "export already running for this project");
        anyhow::ensure!(out.parent().is_some_and(std::path::Path::is_dir), "export directory does not exist");
        anyhow::ensure!(out.symlink_metadata().is_err(), "export output already exists: {}", out.display());
        let codec = match out.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("mp4") => Codec::H264,
            Some("mov") => Codec::ProRes,
            Some("webm") => Codec::Vp9,
            Some("mkv") => Codec::H264Mkv,
            _ => anyhow::bail!("export output needs .mp4, .mov, .webm or .mkv"),
        };
        let opts = plastic_render::export::ExportOptions {
            out, frames: None, bitrate_mbps: 20, repo_root: repo_root(), code_workers: 4,
            cancel: Default::default(), codec, size: None, fps: None,
        };
        let id = self.app.last_command.context("export requires a command id")?;
        let project = self.draft.as_deref().unwrap_or(&self.project).clone();
        self.background_export = Some((id, ExportJob::start(project, self.dir.clone(), opts, false, Default::default())));
        Ok(())
    }

    fn poll_background_export(&mut self) {
        let Some((id, job)) = self.background_export.as_ref() else { return };
        let Some(ExportReport { result, diagnostics }) = job.report() else { return };
        let (state, error) = match result {
            Ok(_) => ("finished", None),
            Err(error) => ("failed", Some(error)),
        };
        self.background_result = Some(serde_json::json!({
            "state": state, "out": job.out, "error": error, "command_id": id,
            "log_path": diagnostics.log, "warnings": diagnostics.warnings,
        }));
        self.background_export = None;
    }

    fn poll_export(&mut self) -> bool {
        let interval = self.export.as_ref().and_then(|job| job.interval);
        let Some(ExportReport { result, mut diagnostics }) = ExportJob::take_report(&mut self.export) else {
            return false;
        };
        let verify_warnings = std::mem::take(&mut self.active_export_verify_warnings);
        if !verify_warnings.is_empty() {
            append_verify_warnings(&mut diagnostics, &verify_warnings);
        }
        let outcome = match result {
            Ok(path) => panels::ExportOutcome::Ready(path, interval),
            Err(error) if error == "export cancelled" => panels::ExportOutcome::Cancelled,
            Err(error) => panels::ExportOutcome::Failed(error),
        };
        self.confirm_export_cancel = false;
        self.note = Some(outcome.status());
        self.export_diagnostics = diagnostics;
        self.export_outcome = Some(outcome);
        true
    }

    /// One-line description of the selected item.
    fn selected_item(&self) -> Option<&plastic_core::model::Item> {
        let (ti, ii) = ops::find(&self.project, self.selected.as_deref()?)?;
        Some(&self.project.tracks[ti].items[ii])
    }

    /// Opens a native dialog for the selected item's text, caption wording or colour.
    fn open_dialog(&mut self, what: &'static str) {
        use plastic_core::model::Content;
        let Some(item) = self.selected_item() else {
            return;
        };
        let id = item.id.clone();
        let current = match &item.content {
            Content::Text { text, .. } | Content::Caption { text, .. } => text.clone(),
            _ => String::new(),
        };
        match what {
            "color" => {
                if self.no_activate {
                    if let Some(color) = background_colour(&item.content).map(str::to_owned) {
                        self.ask("Colour (#RRGGBB)", &color, id, DialogEdit::Color);
                    }
                    return;
                }
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    if let Some(c) = ask_color() {
                        let _ = tx.send((id, DialogEdit::Color(c)));
                    }
                });
                self.dialog = Some(rx);
            }
            _ if matches!(item.content, Content::Caption { .. }) => {
                self.ask("Caption text", &current, id, DialogEdit::Caption)
            }
            _ => self.ask("Text", &current, id, DialogEdit::Text),
        }
    }

    fn apply_dialog(&mut self) {
        let Some(rx) = &self.dialog else { return };
        let Ok((id, edit)) = rx.try_recv() else {
            return;
        };
        self.dialog = None;
        self.apply_edit(id, edit);
    }

    /// Applies text typed in a prompt or dialog. New caption words share the caption's span evenly.
    fn apply_edit(&mut self, id: String, edit: DialogEdit) {
        if let DialogEdit::TrackName(name) = edit {
            self.edit(Op::SetTrack {
                track: id,
                name: Some(name),
                visible: None,
                muted: None,
                locked: None,
                solo: None,
                index: None,
            });
            return;
        }
        if let DialogEdit::MarkerName(name) = edit {
            let name = name.trim();
            match self.project.markers.iter().find(|marker| marker.id == id) {
                Some(_) if name.is_empty() => self.note = Some("Type a name for the marker.".into()),
                Some(marker) => self.edit(Op::Marker { marker: plastic_core::model::Marker { name: name.into(), ..marker.clone() } }),
                None => self.note = Some("This marker was deleted.".into()),
            }
            return;
        }
        match edit {
            DialogEdit::ExportPath(path) => {
                let path = PathBuf::from(path.trim());
                let base = self.dir.parent().map(PathBuf::from).unwrap_or_default();
                self.export_settings.path = (!path.as_os_str().is_empty()).then(|| base.join(path));
                self.export_settings.confirmed = None;
                return;
            }
            DialogEdit::ExportLufs(value) => {
                match value.trim().replace('−', "-").parse::<f64>() {
                    Ok(value) if (-36.0..=0.0).contains(&value) => {
                        self.export_settings.target_lufs = value;
                        self.note = None;
                    }
                    _ => self.note = Some("Enter a loudness target from −36 to 0 LUFS.".into()),
                }
                return;
            }
            DialogEdit::ExportVideoBoundary(edge, value) => {
                self.apply_video_boundary(edge, &value);
                return;
            }
            DialogEdit::GifRange(range) => {
                self.note = self.export_settings.gif.set_range(&range, self.project.duration())
                    .err().map(|error| error.to_string());
                return;
            }
            DialogEdit::Timecode(text) => {
                self.go_to_timecode(&text);
                return;
            }
            DialogEdit::RelinkMedia(path) => {
                self.relink_export_media(&id, &path);
                return;
            }
            DialogEdit::RelinkFolder(path) => {
                self.relink_export_folder(&path);
                return;
            }
            DialogEdit::LibraryRelink(id, path) => {
                self.relink_library_media(id.as_deref(), &path);
                return;
            }
            DialogEdit::LibraryInsightQuery(query) => {
                self.set_insight_query(query);
                return;
            }
            DialogEdit::LibraryReference(url) => {
                self.inspect_reference(&url);
                return;
            }
            DialogEdit::ExportFrame(path, frame) => {
                self.export_displayed_frame(&path, &frame);
                return;
            }
            DialogEdit::Word(index, text) => {
                self.correct_word(&id, index, &text);
                return;
            }
            DialogEdit::WordTime(index, end, text) => {
                self.set_word_time(&id, index, end, &text);
                return;
            }
            DialogEdit::KeyValue(track, key, value) => {
                self.change_key_value(&id, track, key, &value);
                return;
            }
            DialogEdit::LayoutValue(field, value) => {
                match field.patch(&value) {
                    Ok(set) => self.edit(Op::Patch { item: id, set }),
                    Err(e) => self.note = Some(e.to_string()),
                }
                return;
            }
            DialogEdit::ShaderValue(field, value) => {
                if let Some(value) = field.typed(&value) {
                    self.apply_shader_field(&id, &field, value);
                } else {
                    self.note = Some("Enter a number for the shader value.".into());
                }
                return;
            }
            DialogEdit::AssetName(name) => {
                self.bind_asset(&id, &name);
                return;
            }
            _ => {}
        }
        let set = match edit {
            DialogEdit::TrackName(_) | DialogEdit::MarkerName(_)
            | DialogEdit::Word(..)
            | DialogEdit::WordTime(..)
            | DialogEdit::KeyValue(..)
            | DialogEdit::LayoutValue(..)
            | DialogEdit::ShaderValue(..)
            | DialogEdit::AssetName(_)
            | DialogEdit::RelinkMedia(_)
            | DialogEdit::RelinkFolder(_)
            | DialogEdit::LibraryRelink(..)
            | DialogEdit::LibraryInsightQuery(_)
            | DialogEdit::LibraryReference(_)
            | DialogEdit::ExportFrame(..)
            | DialogEdit::ExportVideoBoundary(..)
            | DialogEdit::GifRange(_)
            | DialogEdit::Timecode(_)
            | DialogEdit::ExportLufs(_)
            | DialogEdit::ExportPath(_) => unreachable!(),
            DialogEdit::Text(t) => serde_json::json!({ "text": t }),
            DialogEdit::Color(c) => match self.selected_item().map(|i| &i.content) {
                Some(plastic_core::model::Content::Caption { .. }) => {
                    serde_json::json!({ "style": { "highlight": c } })
                }
                _ => serde_json::json!({ "style": { "color": c } }),
            },
            DialogEdit::StyleColor(path, color) => {
                let Some(set) = u6d_picker::style_color_patch(path, &color) else {
                    self.note = Some("Enter a colour as #RRGGBB or #RRGGBBAA.".into());
                    return;
                };
                self.edit_inspector_property(&id, path, set);
                return;
            }
            DialogEdit::Caption(t) => {
                // Unchanged words keep their timings, as in the inline editor.
                let Some(set) = self.text_patch(&id, &t) else {
                    return;
                };
                set
            }
        };
        self.edit(Op::Patch { item: id, set });
    }

    fn split_at_playhead(&mut self) {
        let at = self.playhead();
        if self.selection_ids().len() > 1 {
            self.split_selection_at(at);
            return;
        }
        let item = self.selected.clone().or_else(|| {
            self.project
                .tracks
                .iter()
                .flat_map(|t| &t.items)
                .find(|i| {
                    i.start < at
                        && at < i.end
                        && !matches!(i.content, plastic_core::model::Content::Caption { .. })
                })
                .map(|i| i.id.clone())
        });
        match item {
            Some(item) => self.edit(Op::Split { item, at }),
            None => self.note = Some("Nothing to split. Put the playhead inside a clip.".into()),
        }
    }

    fn delete_selected(&mut self) {
        if self.selection_ids().len() > 1 {
            self.delete_selection();
            return;
        }
        if let Some(op) = delete_op(&self.selected) {
            self.edit(op);
        }
    }

    fn timeline_down(&mut self, x: f32, y: f32, density: timeline::Density, extend: bool, range: bool) {
        if self.tool_down(x, y, density, extend) { return; }
        self.chrome.snap_edge = None;
        self.chrome.selected_gap = None;
        self.chrome.gap_menu = None;
        let Some(row) = self.timeline_row_at(y, density) else {
            if x > timeline::LABEL_W {
                let t = self.view.time_at(x);
                self.seek(t.frame_ceil(self.fps));
            }
            return;
        };
        if self.chrome.split_mode {
            if let Some((item, at)) = timeline::split_preview(&self.project, self.view, row, x, self.timeline_overview()) {
                self.edit(Op::Split { item, at });
            }
            self.chrome.split_hover = None;
            return;
        }
        let hit = if self.timeline_overview() { timeline::overview_hit } else { timeline::hit };
        match hit(&self.project, &self.view, row, x) {
            Some((index, mode)) => {
                let item = self.project.tracks[row].items[index].clone();
                self.select_item(item.id.clone(), extend, range);
                if !self.project.tracks[row].locked && self.selection.contains(&item.id) {
                    self.drag = Some(Drag {
                        item: item.id,
                        mode,
                        track: row,
                        start: item.start,
                        end: item.end,
                        origin_x: x,
                        dx: 0.0,
                        row,
                    });
                }
            }
            None => {
                self.selected = None;
                self.layout_track = None;
                self.selection.clear();
                if x > timeline::LABEL_W {
                    let t = self.view.time_at(x);
                    self.select_timeline_gap(row, t, None);
                    self.seek(t.frame_ceil(self.fps));
                }
            }
        }
    }

    fn timeline_move(&mut self, x: f32, y: f32, density: timeline::Density) {
        let project = &self.project;
        let playhead = plastic_core::time::Time::of_frame(self.target, self.fps);
        let row = self.drag.as_ref().filter(|drag| drag.mode == DragMode::Move)
            .and_then(|_| self.timeline_row_at(y, density));
        if let Some(d) = self.drag.as_mut() {
            d.dx = x - d.origin_x;
            self.chrome.snap_edge = if self.chrome.snap {
                timeline::snap(d, &self.view, project, playhead, &self.selection)
            } else { None };
            if let Some(row) = row {
                d.row = row;
            }
        }
    }

    fn timeline_up(&mut self) {
        if let Some(d) = &self.drag
            && d.mode == DragMode::Move
            && self.selection.len() > 1
        {
            let delta = plastic_core::time::Time::from_secs_ms(d.dx as f64 / self.view.zoom as f64);
            self.drag = None;
            if let Some(op) = editing::move_selection(&self.project, &self.selection_ids(), delta) {
                self.edit(op);
            }
            return;
        }
        if let Some(d) = self.drag.take()
            && let Some(op) = timeline::drag_op(&d, &self.view, &self.project)
        {
            self.edit(op);
        }
    }

    fn prepare_audio(&mut self, from: u64) {
        if self.audio_start.is_some() {
            return;
        }
        let project = self.project.clone();
        let dir = self.dir.clone();
        let rate = self.playback_rate;
        let (tx, rx) = channel();
        let (start, wait) = channel();
        let canceled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let startup_canceled = canceled.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<_> {
                let audio = audio_out::AudioOut::prepare(&project, &dir, from, from, rate)?;
                wait.recv().context("audio startup canceled")?;
                audio.preroll(&startup_canceled)?;
                audio.play()?;
                Ok(audio)
            })().map_err(|error| format!("{error:#}"));
            let _ = tx.send(result);
        });
        self.audio_start = Some(AudioStartup { start: Some(start), start_requested_at: None, result: rx, canceled });
    }

    fn poll_audio_start(&mut self) {
        let Some(startup) = &self.audio_start else { return };
        let result = match startup.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("audio startup worker stopped".into()),
        };
        let canceled = startup.canceled.load(std::sync::atomic::Ordering::Relaxed);
        self.audio_start = None;
        match result {
            Ok(audio) if canceled => retire_edit_audio(audio),
            Ok(audio) => self.audio = Some(audio),
            Err(error) if !canceled => {
                self.audio_error = Some(error);
                reanchor_wall_clock(&mut self.playing, self.target, Instant::now());
            }
            Err(_) => {}
        }
    }

    fn sync_audio(&mut self, picture_end: u64) {
        self.poll_audio_start();
        let Some((_, from)) = self.playing else {
            self.retire_audio();
            return;
        };
        if let Some(e) = self.audio.as_ref().and_then(|a| a.error()) {
            self.retire_audio();
            self.audio_error = Some(e);
            reanchor_wall_clock(&mut self.playing, self.target, Instant::now());
        }
        if self.audio_error.is_some() {
            return;
        }
        if let Some(a) = &self.audio
            && a.start_frame == from
        {
            a.set_picture_end(picture_end, self.fps);
            return;
        }
        self.retire_audio();
        self.prepare_audio(from);
        if picture_end > from
            && let Some(startup) = &mut self.audio_start
            && let Some(start) = startup.start.take()
        {
            startup.start_requested_at = Some(Instant::now());
            let _ = start.send(());
        }
    }

    fn show(&mut self, r: Rendered, window: &mut Window) {
        let (width, height) = u6d_aspect::raster(&self.project.canvas);
        let Some(buf) = image::RgbaImage::from_raw(width, height, r.bgra) else {
            return;
        };
        self.shown = r.frame;
        self.shown_missing_graphics = r.missing_graphics;
        let next = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
            buf
        )]));
        if let Some(old) = self.image.replace(next) {
            let _ = window.drop_image(old);
        }
        self.bench_pending = self.bench.as_ref().map(|_| RenderRequest { frame: r.frame, generation: r.generation });
    }

    fn update_playback(&mut self, window: &Window, cx: &mut Context<Self>) {
        let ahead = self.ahead.lock().map_or_else(|_| PlaybackAhead::default(), |mut a| {
            a.window = if self.playing.is_some() { AHEAD } else { PAUSED_AHEAD };
            let cadence = if self.playing.is_some() && self.buffering.is_none() {
                playback_rate::Cadence::for_playback(self.playback_rate, self.fps)
            } else {
                playback_rate::Cadence::default()
            };
            a.set_cadence(cadence);
            PlaybackAhead {
                graphics: a.code_ready_until,
                pictures: a.composed_end(self.shown, self.total),
                graphics_failure: a.code_failure.clone(),
                picture_failure: a.picture_failure,
            }
        });
        if self.playing.is_none() {
            self.sync_audio(0);
            return;
        }
        match playback_boundary_step(
            self.target, true, self.total, self.transport.playback_loop_range(),
            self.transport.playback_stop_at(), false,
        ) {
            PlaybackBoundary::Wrap(start) => {
                self.seek_with_reveal(start, false);
                cx.notify();
                return;
            }
            PlaybackBoundary::Stop(end) => {
                self.pause();
                self.seek_with_reveal(end, false);
                cx.notify();
                return;
            }
            PlaybackBoundary::Continue { .. } => {}
        }
        if let Some(waiting) = self.buffering {
            let pictures_ready = if self.shown == self.target {
                match ahead.range_start_ready(
                    self.target, self.total, self.transport.playback_picture_end(), self.fps, waiting.elapsed(),
                ) {
                    Ok(ready) => ready,
                    Err((frame, message)) => {
                        self.error = Some((Some(*frame), message.clone()));
                        self.pause();
                        cx.notify();
                        return;
                    }
                }
            } else {
                false
            };
            let picture_end = if pictures_ready { ahead.pictures } else { self.target };
            let picture_end = self.transport.playback_picture_end().map_or(picture_end, |end| picture_end.min(end));
            self.sync_audio(picture_end);
            if self.audio.is_none() && self.audio_start.as_ref().and_then(|start| start.start_requested_at)
                .is_some_and(|requested| requested.elapsed() >= AUDIO_START_LIMIT)
            {
                self.cancel_audio_start();
                self.audio_error = Some("audio startup timed out".into());
            }
            if !pictures_ready || (self.audio.is_none() && self.audio_error.is_none()) {
                return;
            }
            if seek_trace() {
                eprintln!("play_ready frame={} wait={:?} graphics_ahead={} pictures_ahead={}",
                    self.target, waiting.elapsed(), ahead.graphics.saturating_sub(self.target),
                    ahead.pictures.saturating_sub(self.target));
            }
            self.buffering = None;
            self.playback_buffer_wait = waiting.elapsed();
            self.presentation_last_at = (app::proof_build() && self.no_activate)
                .then(|| self.presentation_origin.elapsed());
            self.presentation_max_hold = Duration::ZERO;
            self.presentation_count = 0;
            self.filmstrips.block(true);
            self.media_cache.block(true);
            self.playing = Some((Instant::now(), self.target));
            cx.notify();
        }
        let picture_end = self.transport.playback_picture_end().map_or(ahead.pictures, |end| ahead.pictures.min(end));
        self.sync_audio(picture_end);
        if let Some((t0, f0)) = self.playing {
            let playback_end = self.transport.playback_end();
            let audio_boundary_reached = playback_end.is_some_and(|end| end < self.total.saturating_sub(1)
                && picture_end == end.saturating_add(1))
                && self.audio.as_ref().is_some_and(audio_out::AudioOut::picture_end_reached);
            let (mut target, mut keep_playing) = match &self.audio {
                Some(a) => audio_playback_step(a.frame(self.fps), self.total),
                None => wall_playback_step(t0, f0, Instant::now(), self.fps, self.total, self.playback_rate),
            };
            if self.audio.is_none() && target >= ahead.pictures {
                target = ahead.pictures;
                keep_playing = true;
                reanchor_wall_clock(&mut self.playing, target, Instant::now());
            }
            match playback_boundary_step(
                target, keep_playing, self.total, self.transport.playback_loop_range(),
                self.transport.playback_stop_at(), audio_boundary_reached,
            ) {
                PlaybackBoundary::Continue { frame, keep_playing: keep } => {
                    target = frame;
                    keep_playing = keep;
                }
                PlaybackBoundary::Wrap(start) => {
                    target = start;
                    keep_playing = true;
                    self.seek_with_reveal(target, false);
                    cx.notify();
                }
                PlaybackBoundary::Stop(end) => {
                    target = end;
                    keep_playing = false;
                    self.pause();
                    self.seek_with_reveal(target, false);
                    cx.notify();
                }
            }
            if self.target != target {
                self.target = target;
                if self.chrome.fit_previous.is_none() {
                    self.view.follow(
                        plastic_core::time::Time::of_frame(target, self.fps),
                        Self::lane_width(window),
                    );
                }
                cx.notify();
            }
            if !keep_playing {
                self.pause();
                cx.notify();
            }
        }
    }

    fn sleep_blocker(&self) -> Option<&'static str> {
        project_sleep::sleep_blocker(self.is_exporting(), self.playing.is_some(),
            self.transcription.is_some(), self.source_preview.is_some())
    }

    fn editor_modal_open(&self) -> bool {
        self.startup_gated() || self.chrome.storage.open || self.chrome.replacement.is_some()
            || self.chrome.media_save.is_some() || self.chrome.media_delete.is_some()
            || self.chrome.delete_track_pending.is_some()
    }

    fn mailbox_close_blocker(&self) -> Option<&'static str> {
        let discard = self.app.discard_close;
        if self.read_only() {
            return (!discard && self.read_only_has_unsaved_work()).then_some(
                "This read-only window has unsaved edits. Discard them or keep editing before closing.",
            );
        }
        if !discard && (self.dirty || self.inline.is_some() || self.draft.is_some()) {
            Some("The window has unsaved edits. Save or discard them in the editor first.")
        } else if self.is_exporting() || self.graphic_edit.is_some() || self.chrome.storage.moving()
            || self.transcription.is_some() || self.chat.as_ref().is_some_and(chat::Chat::reconciling_disk)
        {
            Some("The editor is busy. Wait for it to finish before closing.")
        } else {
            None
        }
    }

    /// Reports a mailbox save once its result is known. A save of changed graphics waits for their check.
    fn settle_mailbox_save(&mut self) {
        if !self.app.saving || (self.graphic_edit.is_some() && !self.read_only()) { return; }
        self.app.saving = false;
        if self.dirty {
            self.app.command_error = Some(self.note.clone().unwrap_or_else(|| "The window could not save.".into()));
        }
    }

    /// Takes the saved version of each conflicting item. Unlike ⌘R it never reloads the whole project,
    /// because nobody at the phone sees which edits that drops.
    fn mailbox_take_theirs(&mut self) -> Result<()> {
        self.sync_disk(PictureDiskCheck::BeforeReply)?;
        if self.conflicts.is_empty() { return Ok(()); }
        anyhow::ensure!(!self.merge_blocked,
            "These changes cannot be merged. Discard all unsaved edits of the window, or settle them on your Mac.");
        self.take_theirs();
        anyhow::ensure!(self.conflicts.is_empty(), "{}", self.note.as_deref().unwrap_or("The conflict is still open."));
        Ok(())
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.startup_gated();
        if !opening {
            self.transport_tick(cx);
            self.meters_tick(cx);
        }
        if !opening && !self.read_only()
            && let Err(error) = self.sync_disk(PictureDiskCheck::Watch)
        {
            self.note = Some(format!("external project unreadable; save blocked: {error:#}"));
            if self.read_only() {
                self.stop_read_only_workers(window);
            }
        }
        self.notify_read_only_transition(cx);
        if matches!(self.mailbox_close, MailboxClose::Published)
            && let Some(_permit) = self.app.close_permit()
        {
            let reason = self.mailbox_close_blocker().map(str::to_owned).or_else(|| {
                (self.app.discard_close && !self.read_only()).then(|| self.clear_recovery_draft().err()).flatten()
                    .map(|error| format!("Could not discard recovery draft: {error:#}"))
            });
            if let Some(reason) = reason {
                self.mailbox_close = MailboxClose::Idle;
                self.app.command_error = Some(reason);
            } else {
                window.remove_window();
                return;
            }
        }
        #[cfg(target_os = "macos")]
        let active_editor = background_window::is_active_editor();
        #[cfg(not(target_os = "macos"))]
        let active_editor = true;
        if self.no_activate && active_editor && window.is_window_active()
            && frame_export::install_after_activation(cx)
        {
            self.no_activate = false;
        }
        if let Some(id) = &self.grade_compare
            && ((!self.no_activate && (!active_editor || !window.is_window_active()
                || !self.grade_compare_focus.is_focused(window))) || self.selected.as_ref() != Some(id)
                || self.selection.len() > 1 || self.panel != Some(panels::Panel::Colour)
                || !self.chrome.panel_open(chrome::SidePanel::Inspector, f32::from(window.viewport_size().width))
                || self.draft.is_some())
        {
            self.set_grade_compare(false);
            cx.notify();
        }
        let became_active = project_sleep::WindowSession::activate(&mut self.windows, active_editor);
        if became_active && self.windows.slept_inactive && self.resume_preview() {
            cx.notify();
        }
        let waiting_for_graphics = self.bench.as_ref().is_some_and(bench::Bench::is_overlap)
            && self.ahead.lock().is_ok_and(|a| {
                a.waiting_for_graphics
                    == Some(RenderRequest {
                        frame: self.target,
                        generation: self.generation,
                    })
            });
        let action = self
            .bench
            .as_mut()
            .and_then(|b| b.tick(waiting_for_graphics));
        self.bench_action(action, cx);
        let old_note = self.note.clone();
        if !self.read_only() && self.media_cache.drain(|image| { let _ = window.drop_image(image); }) {
            self.chrome.timeline_art.media_changed();
            cx.notify();
        }
        if !self.read_only() && self.filmstrips.drain(|image| { let _ = window.drop_image(image); }) {
            self.chrome.timeline_art.media_changed();
            cx.notify();
        }
        let mut cut_thumbs = self.visible_cut_thumbs(window);
        if self.tick_export_range_rate() { cx.notify(); }
        if self.export_dialog && !self.is_exporting() {
            match self.export_settings.destination {
                u7b_export_dialog::Destination::Gif => cut_thumbs.extend(self.gif_thumbnail_keys()),
                u7b_export_dialog::Destination::Video if self.export_settings.video_range.saved.mode == video_export_range::Mode::Custom =>
                    cut_thumbs.extend(self.video_range_thumbnail_keys()),
                _ => {}
            }
        }
        if !self.read_only() && self.cut_thumbnails.refresh(cut_thumbs, window) {
            cx.notify();
        }
        if !self.asleep() {
            self.request_filmstrip(window);
            self.tick_source_preview(window, cx);
        }
        let chat_owns_disk_poll = self.chat.as_ref().is_some_and(chat::Chat::reconciling_disk);
        if !opening && !self.read_only() && !chat_owns_disk_poll && !self.asleep() {
            self.poll_timeline_source();
        }
        let command = self.app.command();
        if matches!(&command, Ok(Some(command)) if *command != app::Command::Sleep) {
            self.windows.targeted();
        }
        match command {
            Ok(Some(ref command)) if self.read_only() && read_only_command_blocked(command) => {
                self.command_renders = self.renders;
                self.app.command_error = Some("Project is read-only. Restart to update before editing.".into());
                cx.notify();
            }
            Ok(Some(app::Command::Reload)) if self.read_only() => {
                self.command_renders = self.renders;
                self.app.command_error = Some(
                    "This project remains read-only. Restart Plastic to open it with a compatible version.".into(),
                );
                cx.notify();
            }
            Ok(Some(app::Command::EditorAction(app::EditorAction::Close))) if self.read_only() => {
                self.command_renders = self.renders;
                if self.prepare_close(window) { window.remove_window(); }
                cx.notify();
            }
            Ok(Some(ref command)) if opening && !Self::startup_command_allowed(
                command, self.chrome.recovery_discard_pending,
            ) => {
                self.app.command_error = Some("Resolve the startup dialog first.".into());
            }
            Ok(Some(ref command)) if self.editor_modal_open() && !matches!(command,
                app::Command::Close | app::Command::DiscardClose | app::Command::ChatStop | app::Command::EditorAction(app::EditorAction::Close
                    | app::EditorAction::ActivateControl { .. }))
                && !(self.chrome.replacement.is_some() && matches!(command,
                    app::Command::ProofTimeline(app::ProofTimeline::ReplacementSeek(_)))) => {
                self.app.command_error = Some("Resolve the open editor dialog first.".into());
            }
            Ok(Some(command @ (app::Command::Close | app::Command::DiscardClose))) => {
                self.command_renders = self.renders;
                self.app.discard_close = command == app::Command::DiscardClose;
                if let Some(reason) = self.mailbox_close_blocker() {
                    self.app.command_error = Some(reason.into());
                } else {
                    // Do not exit until the acknowledgement is on disk and
                    // the client has released its command lock.
                    self.mailbox_close = MailboxClose::AwaitingPublication;
                }
            }
            Ok(Some(app::Command::Export(out))) => {
                let result = self.wake_preview().and_then(|()| self.start_background_export(out));
                self.app.command_error = result.err().map(|error| format!("{error:#}"));
                cx.notify();
            }
            Ok(Some(app::Command::Snapshot)) => {
                self.command_renders = self.renders;
                if self.read_only() || !self.windows.slept_inactive || self.resume_preview() {
                    // Apply may have committed after the last throttled watcher poll.
                    if let Err(error) = self.sync_disk(PictureDiskCheck::BeforeReply)
                        && !self.read_only()
                    {
                        self.app.command_error = Some(format!("read live timeline: {error:#}"));
                    }
                    // A timed-out reader can remove its reply directory.
                    if self.app.command_error.is_none() {
                        let _ = d1b_snapshot::publish(&self.app, &self.project, self.draft.as_deref(), self.target, self.fps);
                    }
                }
            }
            Ok(Some(app::Command::Chat(request))) => {
                self.app.command_error = self.submit_app_chat(request, cx)
                    .err().map(|error| format!("{error:#}"));
            }
            Ok(Some(app::Command::ChatStop)) => {
                self.app.command_error = self.stop_app_chat().err().map(|error| format!("{error:#}"));
                cx.notify();
            }
            Ok(Some(app::Command::ChatAnswer(answer))) => {
                self.app.command_error = self.answer_app_chat(&answer, cx).err().map(|error| format!("{error:#}"));
            }
            Ok(Some(app::Command::Sleep)) => {
                self.command_renders = self.renders;
                if let Some(reason) = self.sleep_blocker() {
                    self.note = Some(reason.into());
                } else {
                    self.sleep_preview(window, false);
                    self.windows.slept_inactive = false;
                }
                cx.notify();
            }
            Ok(Some(app::Command::ProofAddTitle)) if self.resume_preview() => {
                self.command_renders = self.renders;
                self.add_title();
                cx.notify();
            }
            Ok(Some(command)) if self.resume_preview() => {
                self.command_renders = self.renders;
                match command {
                    app::Command::Seek(at) => self.seek(f1_seek::app_seek_frame(at, self.fps)),
                    app::Command::Play(rate) => {
                        if let Some(rate) = rate { self.set_playback_rate(rate); }
                        if self.playing.is_none() { self.toggle(); }
                    }
                    app::Command::Pause => self.pause(),
                    app::Command::Select(id) => {
                        if id
                            .as_deref()
                            .is_none_or(|id| ops::find(&self.project, id).is_some())
                        {
                            if self.selected != id {
                                self.set_grade_compare(false);
                                self.numeric_input = None;
                                self.finish_slider(false);
                            }
                            self.selection = id.iter().cloned().collect();
                            self.selected = id;
                            self.chrome.selected_gap = None;
                            self.chrome.gap_menu = None;
                            self.reveal_selected_track(window);
                        } else {
                            self.note = Some("select: unknown item".into());
                        }
                    }
                    app::Command::Reload if chat_owns_disk_poll => {
                        // Merge the latest saved edit without discarding local changes.
                        self.app.command_error = self.sync_disk(PictureDiskCheck::BeforeReply).err().map(|error| format!("{error:#}"));
                    }
                    app::Command::Reload => {
                        self.reload();
                        if self.dirty { self.app.command_error = self.note.clone(); }
                    }
                    app::Command::Save | app::Command::KeepYours => {
                        self.commit_inline();
                        self.save(command == app::Command::KeepYours);
                        self.app.saving = true;
                    }
                    app::Command::TakeTheirs => {
                        self.app.command_error = self.mailbox_take_theirs().err().map(|error| format!("{error:#}"));
                    }
                    app::Command::EditorAction(action) => {
                        self.note.take_if(|note| note.starts_with("editor action rejected:"));
                        let result = if matches!(&action, app::EditorAction::DiscardChanges)
                            && self.close_prompt.visible()
                        {
                            self.clear_recovery_draft().and_then(|()| self.mailbox_action(action, window, cx))
                        } else {
                            self.mailbox_action(action, window, cx)
                        };
                        match result {
                            Ok(true) => return,
                            Ok(false) => {}
                            Err(error) => {
                                let message = format!("editor action rejected: {error:#}");
                                self.app.command_error = Some(message.clone());
                                self.note = Some(message);
                            }
                        }
                    }
                    app::Command::ProofChat(action) => {
                        self.app.command_error = self.proof_chat(action, window, cx)
                            .err().map(|error| format!("{error:#}"));
                    }
                    app::Command::ProofSelectMany(items) => {
                        self.app.command_error = self.mailbox_select_many(items, window)
                            .err().map(|error| format!("{error:#}"));
                    }
                    app::Command::ProofTimeline(action) => {
                        self.app.command_error = self.proof_timeline(action, window, cx)
                            .err().map(|error| format!("{error:#}"));
                    }
                    _ => {}
                }
                cx.notify();
            }
            Ok(Some(_)) => self.app.command_error = Some(self.note.clone().unwrap_or_else(|| "The window could not wake up.".into())),
            Err(e) => self.note = Some(format!("app command rejected: {e:#}")),
            Ok(None) => {}
        }
        if self.read_only() {
            self.stop_read_only_workers(window);
        }
        self.notify_read_only_transition(cx);
        if !self.read_only() {
            let close_from_chat = self.poll_chat(window, cx);
            self.notify_read_only_transition(cx);
            if close_from_chat { return; }
        }
        if !self.read_only() {
            self.poll_source();
            self.poll_graphic_edit();
            self.poll_silence_analysis();
            if self.poll_stabilize_analysis() { cx.notify(); }
            self.poll_clip_audio_processing();
            self.poll_ingest();
            if self.poll_library_storage() { cx.notify(); }
            if self.poll_library_insights() { cx.notify(); }
            if self.poll_reference_link() { cx.notify(); }
        }
        self.settle_mailbox_save();
        self.notify_read_only_transition(cx);
        if !self.read_only() && self.close_prompt.settle(self.graphic_edit.is_some()) {
            window.remove_window();
            return;
        }
        let previous_note = self.note.clone();
        if !self.read_only() && self.poll_export_preflight() { cx.notify(); }
        let export_finished = self.poll_export();
        self.poll_background_export();
        let pinned = self.inline.is_some() || self.draft.is_some() || self.graphic_edit.is_some()
            || self.chat.as_ref().is_some_and(chat::Chat::reconciling_disk)
            || self.sleep_blocker().is_some();
        let publish = self.app.publish_due();
        let evict = if publish && !pinned && !self.asleep() {
            self.windows.sleep_permit()
        } else {
            None
        };
        if evict.is_some() {
            self.sleep_preview(window, true);
            self.windows.slept_inactive = true;
            cx.notify();
        }
        if publish {
            let audio = if self.read_only() { None } else { self.refresh_playback_picture(window) };
            let viewport = window.viewport_size();
            if !self.read_only() {
                self.reveal_pending_seek(f32::from(viewport.width), f32::from(viewport.height));
            }
            let background = self.background_export.as_ref();
            let exporting = self.export.as_ref().or_else(|| background.map(|(_, job)| job)).map(|job| {
                let p = job.snapshot();
                serde_json::json!({"progress": p.fraction, "percent": p.percent,
                    "out": job.out, "stage": p.stage, "elapsed": p.elapsed.as_secs_f64(),
                    "remaining": p.remaining.map(|d| d.as_secs_f64()), "cancelling": job.cancel.is_cancelled(),
                    "command_id": background.map(|(id, _)| id)})
            });
            let item_frame = self.item_frame_json(f32::from(window.viewport_size().height));
            let geometry = self.editor_geometry(window);
            let status = if self.read_only() { Some("Restart to update · this project is read-only") } else { self.note.as_deref() };
            let state = serde_json::json!({"pid": std::process::id(), "playhead": self.target as f64 / self.fps as f64, "frame": self.target, "shown_frame":self.shown, "selection": self.selected, "selections":self.selection, "browser_selection":self.browser_selected, "source_file":self.source_watch.as_ref().map(|w|&w.path), "playing": self.playing.is_some(), "dirty": self.dirty, "read_only": self.read_only(), "read_only_reason": self.read_only_reason, "revision": self.app.revision, "exporting": exporting, "last_command": self.app.last_command, "status": status, "prompt": if self.close_prompt.visible() { Some("Unsaved changes") } else { self.prompt.as_ref().map(|p| p.label) }, "inline": self.inline.as_ref().map(|e| &e.field.text), "item_frame": item_frame, "geometry": geometry, "renders": self.renders, "command_renders": self.command_renders});
            exit_log::record(self.target, &self.app.revision);
            let mut state = state;
            state["playback_rate"] = serde_json::json!(self.playback_rate);
            state["preview_quality"] = serde_json::json!(preview_quality::percent());
            state["pro"] = serde_json::json!({"transport": self.transport.proof(), "tool": self.tools.proof(), "meters": self.meters.proof(), "viewer": self.viewer.proof(), "workspace": self.workspace_mode.proof(), "source": self.source_marks.proof()});
            self.publish_rate_proof(&mut state, audio);
            state["command_error"] = serde_json::json!(self.app.command_error);
            state["conflicts"] = serde_json::json!(self.conflicts);
            state["conflict_count"] = serde_json::json!(self.conflicts.len());
            state["merge_blocked"] = serde_json::json!(self.merge_blocked);
            state["closing"] = serde_json::json!(!matches!(self.mailbox_close, MailboxClose::Idle));
            state["saving"] = serde_json::json!(self.app.saving);
            state["startup"] = serde_json::json!(if self.chrome.recovery.is_some() { Some("recovery") }
                else { self.chrome.open_missing.is_some().then_some("missing") });
            state["project"] = serde_json::json!(self.dir);
            state["name"] = serde_json::json!(self.project.name);
            state["active"] = serde_json::json!(active_editor);
            if let Some(samples) = self.audio.as_ref().and_then(audio_out::AudioOut::output_witness) {
                state["proof_audio_callbacks"] = serde_json::json!(samples);
            }
            if app::proof_build() && self.no_activate {
                state["stabilize"] = self.stabilize_proof_state();
                state["fx"] = self.fx_proof_state();
                let mut health = self.audio_output_health;
                if let Some(audio) = &self.audio {
                    health += audio.output_health();
                }
                state["audio_device_errors"] = serde_json::json!(health.device_errors);
                state["audio_relay_starvations"] = serde_json::json!(health.relay_starvations);
                state["audio_schedule_gaps"] = serde_json::json!(health.schedule_gaps);
                state["audio_shared_overloads"] = serde_json::json!(health.shared_overloads);
                state["audio_picture_gate_holds"] = serde_json::json!(health.picture_gate_holds);
                state["audio_error"] = serde_json::json!(self.audio_error);
                state["presented_frame"] = serde_json::json!(self.last_presented);
                state["first_exact_presented_frame"] = serde_json::json!(self.first_exact_presented);
                state["presentation_max_hold_ms"] = serde_json::json!(self.presentation_max_hold.as_secs_f64() * 1000.0);
                state["presentation_count"] = serde_json::json!(self.presentation_count);
                state["playback_buffer_wait_ms"] = serde_json::json!(self.playback_buffer_wait.as_secs_f64() * 1000.0);
                state["audio_clock_samples"] = serde_json::json!(self.audio.as_ref().map(audio_out::AudioOut::played_samples));
                state["audio_clock_frame"] = serde_json::json!(self.audio.as_ref().map(|a| a.frame(self.fps)));
                state["pictures_ready_until"] = serde_json::json!(self.ahead.lock().ok()
                    .map(|ahead| ahead.composed_end(self.shown, self.total)));
            }
            state["canvas"] = serde_json::json!(self.project.canvas);
            state["duration"] = serde_json::json!(self.project.duration().secs());
            if self.dirty {
                let media_sources: Vec<PathBuf> = self.project.media.iter()
                    .filter(|(_, media)| !matches!(&media.kind, plastic_core::model::MediaKind::Code { .. }))
                    .filter_map(|(id, _)| self.project.media_path(&self.dir, id))
                    .filter(|path| !path.as_os_str().is_empty() && path.is_absolute())
                    .collect();
                state["media_sources"] = serde_json::json!(media_sources);
            }
            state["zoom"] = serde_json::json!(self.view.zoom);
            state["track_count"] = serde_json::json!(self.project.tracks.len());
            state["item_count"] = serde_json::json!(self.project.item_count());
            state["source_preview"] = serde_json::json!(self.source_preview.as_ref().map(source_preview::SourcePreview::context));
            state["library_selection"] = serde_json::json!(self.chrome.library_selected);
            state["live_look"] = serde_json::json!(true);
            state["asleep"] = serde_json::json!(self.asleep());
            self.windows.publish(&mut state, pinned);
            state["resources"] = self.preview_resources();
            state["displayed_playhead"] = serde_json::json!(self.visible_picture_playhead());
            state["background_export_result"] = serde_json::json!(self.background_result);
            state["export_result"] = serde_json::json!(self.export_outcome.as_ref().map(|outcome| {
                let (state, out, error) = match outcome {
                    panels::ExportOutcome::Ready(path, _) => ("finished", Some(path), None),
                    panels::ExportOutcome::Cancelled => ("cancelled", None, None),
                    panels::ExportOutcome::Failed(error) => ("failed", None, Some(error)),
                };
                serde_json::json!({"state": state, "out": out, "error": error,
                    "warnings": self.export_diagnostics.warnings, "log_path": self.export_diagnostics.log})
            }));
            if let Err(e) = self.app.publish(state) {
                self.note = Some(format!("app context write failed: {e:#}"));
            } else if matches!(self.mailbox_close, MailboxClose::AwaitingPublication) {
                self.mailbox_close = MailboxClose::Published;
            }
            // Publish the current stage before consuming another progress event
            // or the final result, even if transcription has already exited.
            self.poll_transcription();
        }
        drop(evict);
        if old_note != self.note
            || previous_note != self.note
            || export_finished
            || (self.export.is_some() && publish)
            || self.chrome.saved_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(3))
        {
            if self.chrome.saved_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(3)) {
                self.chrome.saved_at = None;
            }
            cx.notify();
        }
        if !self.read_only() && self.dialog.is_some() {
            self.apply_dialog();
            cx.notify();
        }
        if !self.read_only() && self.poll_color_sample() { cx.notify(); }
        if self.asleep() {
            return;
        }
        self.update_playback(window, cx);
        if let Ok(ahead) = self.ahead.lock() {
            for (revision, report) in self.detection.try_iter() {
                if revision == ahead.version && self.subject_reports.record(report) {
                    cx.notify();
                }
            }
        }
        loop {
            match self.results.try_recv() {
                Ok(result) => {
                    match result {
                        Ok(r) => {
                            self.rendered += 1;
                            self.render_time += r.took;
                            if !rendered_is_current(r.generation, self.generation) {
                                continue;
                            }
                            self.in_flight = false;
                            let wanted = if self.buffering.is_some() || self.playing.is_none() {
                                r.frame == self.target
                            } else {
                                self.shown == u64::MAX || r.frame >= self.shown
                            };
                            if wanted {
                                self.show(r, window);
                            }
                        }
                        Err(e) => {
                            if e.generation.is_none() || e.generation == Some(self.generation) {
                                self.in_flight = false;
                            }
                            apply_render_failure(
                                &mut self.error,
                                &mut self.playing,
                                e,
                                self.generation,
                            );
                            if self.playing.is_none() {
                                self.pause();
                            }
                        }
                    }
                    cx.notify();
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.in_flight = false;
                    if !self.renderer_disconnected {
                        self.renderer_disconnected = true;
                        self.pause();
                        if self.error.is_none() {
                            self.error = Some((None, "renderer thread disconnected".to_owned()));
                        }
                        cx.notify();
                    }
                    break;
                }
            }
        }
        let picture = self.playback_picture();
        if needs_render(
            self.total,
            self.renderer_disconnected,
            self.in_flight,
            self.image.is_none(),
            self.shown,
            picture,
            self.error.is_some(),
        ) {
            let started = Instant::now();
            if let Some(bgra) = self.ahead.lock().ok().and_then(|mut a| a.hit(picture)) {
                let r = Rendered {
                    missing_graphics: false,
                    frame: picture,
                    generation: self.generation,
                    bgra,
                    took: started.elapsed(),
                };
                self.show(r, window);
                cx.notify();
            } else {
                self.in_flight = self
                    .requests
                    .send(RenderRequest {
                        frame: picture,
                        generation: self.generation,
                    })
                    .is_ok();
                if !self.in_flight && !self.renderer_disconnected {
                    self.renderer_disconnected = true;
                    self.pause();
                    self.error = Some((None, "renderer thread disconnected".to_owned()));
                    cx.notify();
                }
            }
        }
        if let Some((frame, message)) = &self.error {
            exit_log::preview_error(*frame, message);
        }
        if self.bench.is_some() && (self.error.is_some() || self.renderer_disconnected) {
            if let Some(b) = &mut self.bench {
                b.fail(
                    self.error
                        .as_ref()
                        .map_or_else(|| "renderer disconnected".into(), |(_, e)| e.clone()),
                );
            }
            self.bench_action(Some(bench::Action::Finish), cx);
        }
        if let Some(started) = self.smoke
            && started.elapsed() >= Duration::from_secs(10)
        {
            let avg = self.render_time.as_secs_f64() * 1000.0 / self.rendered.max(1) as f64;
            println!(
                "{}",
                smoke_json(
                    self.rendered,
                    self.image.as_ref().map(|_| self.shown),
                    avg,
                    self.error.as_ref().map(|(_, e)| e.as_str())
                )
            );
            let idle = if self.startup_gated() {
                audio_out::SmokeAudioIdle::BlockedByProjectOpen
            } else if self.buffering.is_some() {
                audio_out::SmokeAudioIdle::WaitingForVideo
            } else {
                audio_out::SmokeAudioIdle::NotPlaying
            };
            println!("{}", audio_out::smoke_report(
                self.audio.as_ref().map(|a| a.frame(self.fps)),
                self.audio_error.as_deref(),
                idle,
                audio_out::output_muted(),
            ));
            if smoke_failed(self.total, self.image.is_some(), self.error.is_some()) {
                // AppKit's terminate exits with status 0 instead of returning from run.
                self.renderer.borrow_mut().take();
                std::process::exit(1);
            }
            cx.quit();
        }
    }
}
impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(self.chrome.editor_zoom.rem_size_px()));
        if !self.read_only() {
            self.refresh_playback_picture(window);
        }
        self.renders += 1;
        if let Some(reason) = self.read_only_reason.clone() {
            let raster = u6d_aspect::raster(&self.project.canvas);
            let picture = self.image.clone();
            return div().id("preview-read-only").track_focus(&self.focus).size_full().flex().flex_col()
                .bg(rgb(theme::PAGE)).text_color(rgb(theme::TEXT))
                .child(div().id("read-only-banner").w_full().px(px(18.)).py(px(14.))
                    .bg(rgb(theme::WARNING)).text_color(rgb(theme::GUTTER))
                    .child("Restart to update · this project is read-only")
                    .child(div().mt(px(4.)).text_size(theme::ui(theme::META)).child(reason)))
                .child(div().id("read-only-picture").flex_1().min_h(px(0.)).p(px(18.))
                    .child(gpui::canvas(
                        move |bounds: Bounds<gpui::Pixels>, _, _| canvas::fitted_stage(bounds, false, raster),
                        move |_, fit: Bounds<gpui::Pixels>, window, _| {
                            if fit.size.width > px(0.) && fit.size.height > px(0.) {
                                if let Some(image) = picture.as_ref() {
                                    let _ = window.paint_image(fit, gpui::Corners::default(), image.clone(), 0, false);
                                } else {
                                    window.paint_quad(gpui::fill(fit, rgb(theme::GUTTER)));
                                }
                            }
                        },
                    ).size_full()))
                .child(self.read_only_close_dialog(cx))
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    let key = ev.keystroke.key.as_str();
                    let platform = ev.keystroke.modifiers.platform;
                    if read_only_key_is_close_or_discard(key, platform) {
                        if this.close_prompt.visible() && matches!(key, "escape" | "d") {
                            this.close_key_with_recovery(key, window);
                            cx.notify();
                        } else if platform && matches!(key, "w" | "q") {
                            if this.prepare_close(window) { window.remove_window(); }
                            cx.notify();
                        }
                    }
                    cx.stop_propagation();
                }))
                .on_action(cx.listener(|this, _: &native_menus::QuitEditor, window, cx| {
                    if this.prepare_close(window) {
                        window.remove_window();
                    }
                    cx.notify();
                }))
                .into_any_element();
        }
        let record_presentation = app::proof_build() && self.no_activate && self.shown != u64::MAX;
        let first_exact = record_presentation && self.first_exact_presented.is_none()
            && self.exact_preview_picture_ready();
        if record_presentation && (self.shown != self.presentation_scheduled || first_exact) {
            let picture = self.shown;
            self.presentation_scheduled = picture;
            let entity = cx.entity().downgrade();
            let generation = self.generation;
            let playing = self.playing.is_some() && self.buffering.is_none();
            window.on_next_frame(move |_, cx| {
                if let Some(entity) = entity.upgrade() {
                    entity.update(cx, |this, _| {
                        this.last_presented = picture;
                        if first_exact && this.generation == generation {
                            this.first_exact_presented.get_or_insert(picture);
                        }
                        if playing && this.generation == generation && this.playing.is_some() && this.buffering.is_none() {
                            let drawn = this.presentation_origin.elapsed();
                            if let Some(previous) = this.presentation_last_at.replace(drawn) {
                                this.presentation_max_hold = this.presentation_max_hold.max(drawn.saturating_sub(previous));
                            }
                            this.presentation_count += 1;
                        }
                    });
                }
            });
        }
        if let Some(picture) = self.bench_pending.take()
            && self.shown != u64::MAX && self.error.is_none()
        {
            let entity = cx.entity().downgrade();
            let (missing, fps) = (self.shown_missing_graphics, self.fps);
            let drawn = Instant::now();
            let audio = self.audio.as_ref().map(|a| a.seconds(fps));
            // This callback is registered by the picture actually drawn. A result
            // superseded between display refreshes must never count as presented.
            window.on_next_frame(move |_, cx| {
                if let Some(entity) = entity.upgrade() {
                    entity.update(cx, |this, cx| {
                        let action = this.bench.as_mut().and_then(|b| b.drawn(picture, missing, drawn, audio, fps));
                        this.bench_action(action, cx);
                    });
                }
            });
        }
        let viewport = window.viewport_size();
        let window_width = f32::from(viewport.width);
        let window_height = f32::from(viewport.height);
        if self.chrome.fit_previous.is_some() {
            self.view = View::fitted(
                self.total as f64 / self.fps as f64,
                Self::lane_width(window) - 8.,
            );
        }
        self.reveal_pending_seek(window_width, window_height);
        self.chrome.timeline_art.layout(self.view, window_width, timeline::Density::for_height(window_height));
        if !self
            .chrome
            .panel_open(chrome::SidePanel::Chat, window_width)
            && self
                .chat
                .as_ref()
                .is_some_and(|chat| chat.composer_focused(window))
        {
            window.focus(&self.focus);
        }
        if (self.numeric_input.is_some() || self.slider_drag.is_some())
            && !self.chrome.panel_open(chrome::SidePanel::Inspector, window_width)
        {
            self.numeric_input = None;
            self.finish_slider(false);
            window.focus(&self.focus);
        }
        self.chrome.measured.clear();
        self.chrome.track_scroll = self.track_scroll(window_height);
        let clock = (self.target, self.fps);
        if self.chrome.clock.0 != clock {
            self.chrome.clock = (clock, timeline_ui::timecode(self.target, self.fps).into());
        }
        let info = if self.conflicts.is_empty() { self.note.clone() } else { None };
        div()
            .id("preview")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::PAGE))
            .text_color(rgb(theme::TEXT))
            .font_family(self.chrome.fonts.ui.clone())
            .text_size(theme::ui(theme::BODY))
            .on_action(cx.listener(|this, _: &frame_export::ExportFrame, window, cx| {
                if this.editor_modal_open() || this.capturing_binding() { return; }
                window.focus(&this.focus);
                this.ask_frame_path();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &native_menus::QuitEditor, window, cx| {
                if this.capturing_binding() { return; }
                if this.prepare_close(window) {
                    window.remove_window();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, action: &project_menus::ProjectMenu, window, cx| {
                this.project_menu(*action, window, cx);
            }))
            .on_action(|action: &text_commands::TextMenu, window, cx| {
                let key = gpui::Keystroke::parse(action.shortcut()).expect("valid Edit menu shortcut");
                window.defer(cx, move |window, cx| { window.dispatch_keystroke(key, cx); });
            })
            .on_action(cx.listener(|this, action: &editor_zoom::ZoomAction, _, cx| {
                if this.capturing_binding() { return; }
                let next = this.chrome.editor_zoom.apply_action(*action);
                if next != this.chrome.editor_zoom {
                    this.chrome.editor_zoom = next;
                    if let Err(error) = next.store() {
                        this.note = Some(format!("Could not save editor zoom: {error:#}"));
                    }
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, action: &playback_rate::SetRate, _, cx| {
                this.playback_rate_menu(*action, cx);
            }))
            .on_action(cx.listener(|this, action: &preview_quality::SetQuality, _, cx| {
                if !this.editor_modal_open() {
                    this.set_preview_quality(action.0);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, action: &w2_timeline_wiring::Shortcut, window, cx| {
                if !this.timeline_shortcuts_ready(window) {
                    cx.propagate();
                    return;
                }
                if app::proof_build() && this.no_activate
                    && std::env::var("PLASTIC_W3_DISCONNECT_TIMELINE").as_deref() == Ok("1") {
                    return;
                }
                this.run_timeline_shortcut(*action, window);
                cx.notify();
            }))
            .capture_key_up(|ev, window, cx| {
                if cx.global::<x2_bindings::Bindings>().command(&ev.keystroke) == Some(x2_bindings::Command::Play) {
                    window.prevent_default();
                }
            })
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.read_only() {
                    let key = ev.keystroke.key.as_str();
                    let platform = ev.keystroke.modifiers.platform;
                    if read_only_key_is_close_or_discard(key, platform) {
                        if this.close_prompt.visible() && matches!(key, "escape" | "d") {
                            this.close_key_with_recovery(key, window);
                            cx.notify();
                        } else if platform && matches!(key, "w" | "q") {
                            if this.prepare_close(window) { window.remove_window(); }
                            cx.notify();
                        }
                    }
                    cx.stop_propagation();
                    return;
                }
                if ev.keystroke.key == "escape" && std::mem::take(&mut this.rate_picker_open) {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.startup_gated() || this.chrome.storage.open {
                    cx.stop_propagation();
                    return;
                }
                if this.transcript_edit.is_some() && !this.editor_modal_open() {
                    if ev.keystroke.key == "tab" {
                        this.commit_transcript_edit();
                        if ev.keystroke.modifiers.shift { window.focus_prev(); } else { window.focus_next(); }
                    } else {
                        this.transcript_edit_key(&ev.keystroke, cx);
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.transcript_search_focused(window) && !this.editor_modal_open() {
                    if ev.keystroke.key == "tab" {
                        if ev.keystroke.modifiers.shift { window.focus_prev(); } else { window.focus_next(); }
                    } else {
                        this.transcript_search_key(&ev.keystroke, cx);
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if ev.keystroke.key == "escape" && this.grade_compare.is_some() {
                    this.set_grade_compare(false);
                    cx.notify();
                    return;
                }
                let m = &ev.keystroke.modifiers;
                if this.u6d_crop.is_some() && ev.keystroke.key == "escape" {
                    this.finish_crop(false);
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.u6d_aspect_open && ev.keystroke.key == "escape" {
                    this.u6d_aspect_open = false;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.chrome.media_delete.is_some() {
                    if ev.keystroke.key == "escape" {
                        this.finish_media_delete(false, window);
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                if this.chrome.media_save.is_some() {
                    if ev.keystroke.key == "escape" {
                        this.chrome.media_save = None;
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                if ev.keystroke.key == "escape" && (this.cancel_silence_analysis() || this.cancel_clip_audio_processing()) {
                    cx.notify();
                    return;
                }
                if this.chrome.replacement.is_some() {
                    if ev.keystroke.key == "escape" {
                        this.finish_clip_replacement(false, window);
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                if this.chrome.delete_track_pending.is_some() {
                    if !m.platform && !m.alt && !m.control {
                        match ev.keystroke.key.as_str() {
                            "escape" => this.finish_track_delete(false),
                            "enter" | "return" => this.finish_track_delete(true),
                            _ => {}
                        }
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if ev.keystroke.key == "escape"
                    && (this.chrome.clip_menu.take().is_some() || this.chrome.marker_menu.take().is_some() || this.chrome.open_choice.take().is_some() || this.chrome.gap_menu.take().is_some()
                        || this.chrome.track_menu.take().is_some() || this.chrome.selected_gap.take().is_some())
                {
                    cx.notify();
                    return;
                }
                if this.close_prompt.visible() {
                    this.close_key_with_recovery(if m.platform { "" } else { &ev.keystroke.key }, window);
                    cx.notify();
                    return;
                }
                if this.chrome.help && this.help_key(&ev.keystroke, window, cx) {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if this.chrome.project_page.is_some() && !m.platform {
                    if ev.keystroke.key == "escape" {
                        this.chrome.project_page = None;
                        cx.notify();
                    }
                    if ev.keystroke.key != "tab" {
                        cx.stop_propagation();
                        return;
                    }
                }
                if m.platform && matches!(ev.keystroke.key.as_str(), "w" | "q") {
                    if this.prepare_close(window) {
                        window.remove_window();
                    }
                    cx.notify();
                    return;
                }
                if m.platform && m.shift && !m.alt && !m.control && ev.keystroke.key == "j" {
                    this.toggle_chat(window, cx);
                    return;
                }
                if m.platform && !m.shift && !m.alt && !m.control {
                    let dock = match ev.keystroke.key.as_str() {
                        "2" => Some(chrome::SidePanel::Inspector),
                        _ => None,
                    };
                    if let Some(dock) = dock {
                        this.toggle_dock(dock, window);
                        cx.notify();
                        return;
                    }
                }
                if this.prompt.is_some() {
                    // GPUI activates focused buttons on Enter release. Give the
                    // prompt ownership of the key before it can close on press.
                    window.focus(&this.focus);
                    this.prompt_key(&ev.keystroke, cx);
                    cx.notify();
                    return;
                }
                if ev.keystroke.key == "escape"
                    && !this.export_dialog && this.export.is_none() && this.export_outcome.is_none()
                    && let Some(player) = this.source_preview.as_mut()
                    && player.expanded
                {
                    player.expanded = false;
                    cx.notify();
                    return;
                }
                if this.inline.is_some() {
                    this.inline_key(&ev.keystroke, cx);
                    cx.notify();
                    return;
                }
                if this.numeric_key(&ev.keystroke, cx) {
                    cx.notify();
                    return;
                }
                if this.u6d_grade_drag.is_some() && ev.keystroke.key == "escape" {
                    this.finish_grade_drag(false);
                    cx.notify();
                    return;
                }
                if this.slider_drag.is_some() {
                    this.finish_slider(false);
                    if ev.keystroke.key == "escape" {
                        cx.notify();
                        return;
                    }
                }
                if this.shader_drag.is_some() {
                    this.finish_shader_drag(false);
                    if ev.keystroke.key == "escape" {
                        cx.notify();
                        return;
                    }
                }
                if this.chat_key(&ev.keystroke, window, cx) {
                    cx.notify();
                    return;
                }

                if this.search_key(&ev.keystroke, f32::from(window.viewport_size().width), cx) {
                    cx.notify();
                    return;
                }
                if !m.platform && !m.alt && !m.control && !m.shift
                    && matches!(ev.keystroke.key.as_str(), "backspace" | "delete")
                    && let Some(id) = this.chrome.library_menu.clone()
                {
                    if !ev.is_held { this.begin_media_delete([id]); }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if !m.platform && this.export_dialog && !matches!(ev.keystroke.key.as_str(), "escape" | "tab") {
                    if this.export_settings.confirmed.is_some() {
                        return;
                    }
                    match ev.keystroke.key.as_str() {
                        "p" => this.ask_export_path(),
                        "enter" | "return" if this.focus.is_focused(window) => {
                            this.request_export(false, true)
                        }
                        key => this.export_settings.apply_shortcut(key),
                    }
                    cx.notify();
                    return;
                }
                if !m.platform && !m.alt && !(m.shift && matches!(ev.keystroke.key.as_str(), "left" | "right"))
                    && this.chrome.panel_open(chrome::SidePanel::Inspector, f32::from(window.viewport_size().width))
                    && this.panel_key(&ev.keystroke.key)
                {
                    cx.notify();
                    return;
                }
                if let Some(command) = cx.global::<x2_bindings::Bindings>().command(&ev.keystroke) {
                    if !matches!(command, x2_bindings::Command::Timeline(_)) {
                        this.run_configured_shortcut(command, window);
                        cx.notify();
                    }
                    return;
                }
                match ev.keystroke.key.as_str() {
                    "k" if m.platform && !m.shift && !m.alt && !m.control => {
                        this.toggle_command_palette(window);
                        cx.stop_propagation();
                    }
                    "f" if !m.platform && !m.alt && !m.control && !m.shift
                        && this.export.is_none() && this.export_outcome.is_none() => {
                        if !ev.is_held {
                            this.toggle_viewer_fullscreen(window);
                        }
                        cx.stop_propagation();
                    }
                    "escape" => {
                        if this.chrome.library_menu.take().is_some() || std::mem::take(&mut this.chrome.library_more) {
                            window.focus(&this.focus);
                            cx.notify();
                            return;
                        }
                        if this.export.as_ref().is_some_and(|job| job.can_cancel() && !job.cancel.is_cancelled()) {
                            this.confirm_export_cancel = !this.confirm_export_cancel;
                            window.focus(&this.focus);
                            cx.notify();
                            return;
                        }
                        if !this.export_dialog && this.export_outcome.is_none() && this.export.is_none() && !this.chrome.help {
                            this.chrome.dismiss_drawer(f32::from(window.viewport_size().width));
                        }
                        this.close_export_dialog();
                        this.chrome.empty_tracks_open = false;
                        this.panel = None;
                        this.chrome.help = false;
                        window.focus(&this.focus);

                    }
                    "?" => this.toggle_command_palette(window),
                    "/" if m.shift => this.toggle_command_palette(window),
                    "tab" if !m.platform && !m.alt && !m.control => {
                        if m.shift { window.focus_prev(); } else { window.focus_next(); }
                    }
                    _ => return,
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if this.u6d_grade_drag.is_some() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.move_grade_drag(ev.position);
                    } else {
                        this.finish_grade_drag(false);
                    }
                    cx.notify();
                    return;
                }
                if this.grade_compare.is_some() && ev.pressed_button == Some(MouseButton::Left)
                    && !this.chrome.measured.contains("colour_compare_hold", &ev.position)
                {
                    this.set_grade_compare(false);
                    cx.notify();
                }
                if this.source_preview.as_ref().is_some_and(|player| player.scrubbing) {
                    this.scrub_source_at(ev.position.x, ev.pressed_button != Some(MouseButton::Left));
                    cx.notify();
                    return;
                }
                this.move_timeline_controls(ev.position, window, cx);
                this.move_split_preview(ev.position, window, cx);
                if this.shader_drag.is_some() {
                    this.move_shader_drag(ev.position);
                    cx.notify();
                }
                if this.canvas_drag.is_some() {
                    this.picture_move(ev.position);
                    cx.notify();
                }
                if this.drag.is_some() {
                    let y = this.timeline_y(ev.position.y, window);
                    this.timeline_move(f32::from(ev.position.x), y, timeline::Density::for_height(f32::from(window.viewport_size().height)));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                    if this.u6d_grade_drag.is_some() {
                        this.move_grade_drag(ev.position);
                        this.finish_grade_drag(true);
                        cx.notify();
                        return;
                    }
                    if this.grade_compare.is_some() {
                        this.set_grade_compare(false);
                        cx.notify();
                    }
                    if this.source_preview.as_ref().is_some_and(|player| player.scrubbing) {
                        this.scrub_source_at(ev.position.x, true);
                        cx.notify();
                    }
                    this.chrome.resize_timeline = None;
                    this.chrome.drag_zoom = None;
                    if this.shader_drag.is_some() {
                        this.move_shader_drag(ev.position);
                        this.finish_shader_drag(true);
                        cx.notify();
                    }
                    if this.slider_drag.is_some() {
                        this.move_slider(f32::from(ev.position.x));
                        this.finish_slider(true);
                        cx.notify();
                    }
                    if this.canvas_drag.is_some() {
                        this.picture_up();
                        cx.notify();
                    }
                    if this.drag.is_some() {
                        this.timeline_up();
                        cx.notify();
                    }
                }),
            )
            .child(self.timeline_scrub_events(cx))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if this.read_only() || this.editor_modal_open() { return; }
                this.route_file_drop(paths.paths(), window.mouse_position(), window);
                cx.notify();
            }))
            .child(self.title_bar(window_width, cx))
            .child(self.prompt_bar(cx))
            .child(
                div()
                    .id("editor-panels")
                    .flex_none()
                    .min_h(px(0.))
                    .max_h(px(self.auxiliary_height(window_width, window_height).max(0.)))
                    .overflow_y_scroll()
                    .child(self.conflict_banner(cx)),
            )
            .child(self.workspace(window_width, window, cx))
            .child(self.timeline_area(window_width, window_height, cx))
            .child(self.status_notice(info, window_width, window_height, cx))
            .children(self.empty_tracks_popover(window_height, cx))
            .children(self.clip_menu(window_width, window_height, cx))
            .children(self.marker_menu(window_width, window_height, cx))
            .children(self.populated_track_menu(window_width, window_height, cx)
                .or_else(|| self.timeline_action_menu(window_width, window_height, cx)))
            .child(self.help_bar(cx))
            .children(self.project_menu_page(cx))
            .when(self.prompt.is_none() && self.source_preview.as_ref().is_some_and(|player| player.expanded), |view| {
                view.child(self.source_transport(true, cx))
            })
            .child(self.export_dialog_panel(window, cx))
            .children(self.clip_replacement_dialog(cx))
            .children(self.media_save_confirmation(cx))
            .children(self.media_delete_confirmation(cx))
            .children(self.library_storage_panel(cx))
            .children(self.track_delete_dialog(cx))
            .child(self.close_dialog(cx))
            .when(self.slider_drag.is_some(), |view| {
                view.child(self.slider_events(cx))
            })
            .when(self.bench.is_some(), |view| {
                view.child(div().absolute().top_0().left_0().size_full().occlude())
            })
            .children(self.startup_recovery_dialog(cx))
            .children(self.design_capture_view(window, cx))
            .into_any_element()
    }
}

fn main() -> Result<()> {
    #[cfg(target_os = "macos")]
    plastic_media::process::prepare_bundle_tool_path()?;
    let mut raw_args = std::env::args_os().skip(1);
    if raw_args.next().as_deref() == Some(std::ffi::OsStr::new(chat::supervisor::MODE)) {
        std::process::exit(chat::supervisor::run(raw_args)?);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == remote::MODE) {
        return remote::run(&args[1..]);
    }
    if design_capture_hook::chat_fixture(&args)? {
        return Ok(());
    }
    chat::run_proof_fixture(&args)?;
    if args.first().is_some_and(|arg| arg == "--proof-build-fingerprint") {
        println!("{}", env!("PLASTIC_EDITOR_BUILD_FINGERPRINT"));
        return Ok(());
    }
    if args.first().is_some_and(|arg| arg == "--r4-proof-capability") {
        anyhow::ensure!(app::proof_build(), "editor is not an R4 proof build");
        println!("r4-proof");
        return Ok(());
    }
    if args.is_empty() || args.as_slice() == ["--agent-settings"] {
        anyhow::ensure!(
            std::env::var_os("PLASTIC_PROOF_CAPTURE_ONLY").is_none(),
            "a background proof must name a project"
        );
        return u5_dashboard::run(!args.is_empty());
    }
    if args.as_slice() == ["--edit-prompt"] {
        anyhow::ensure!(
            std::env::var_os("PLASTIC_PROOF_CAPTURE_ONLY").is_none(),
            "a background proof must name a project"
        );
        chat::dashboard::run();
        return Ok(());
    }
    let dashboard_draft = chat::dashboard::draft_from_args(&args, std::io::stdin())?;
    let arg = PathBuf::from(
        args.first()
            .context("usage: plastic-preview <project.plastic> [--at SECONDS] [--no-activate] [--smoke] [--bench [--overlap-seeks]]")?,
    );
    let at: f64 = args
        .iter()
        .position(|a| a == "--at")
        .and_then(|i| args.get(i + 1))
        .map_or(Ok(0.0), |s| s.parse())?;
    let smoke = args.iter().any(|a| a == "--smoke");
    let no_activate = args.iter().any(|a| a == "--no-activate");
    let proof_compact = args.iter().any(|a| a == "--proof-compact");
    anyhow::ensure!(!proof_compact || (app::proof_build() && no_activate
        && std::env::var("PLASTIC_PROOF_CAPTURE_ONLY").as_deref() == Ok("1")),
        "--proof-compact requires a background proof build");
    #[cfg(unix)]
    let proof_input = proof_input::Input::inherited(no_activate)?;
    #[cfg(unix)]
    let legacy_input_controls = proof_input.is_some();
    #[cfg(not(unix))]
    let legacy_input_controls = false;
    #[cfg(unix)]
    let proof_window = {
        let capture_only = std::env::var_os("PLASTIC_PROOF_CAPTURE_ONLY").is_some();
        anyhow::ensure!(!capture_only || (no_activate && proof_input.is_none()),
            "capture-only proof requires --no-activate and no input socket");
        proof_input.is_some() || capture_only
    };
    #[cfg(unix)]
    proof_input::watch_parent_lease(no_activate, proof_window)?;
    let benchmarking = args.iter().any(|a| a == "--bench");
    let overlapping = args.iter().any(|a| a == "--overlap-seeks");
    let seconds: f64 = args
        .iter()
        .position(|a| a == "--seconds")
        .and_then(|i| args.get(i + 1))
        .map_or(Ok(10.), |s| s.parse())?;
    anyhow::ensure!(
        at.is_finite() && at >= 0. && seconds.is_finite() && seconds > 0. && seconds <= 3600.,
        "--at must be nonnegative; --seconds must be in (0, 3600]"
    );
    let recover_open = !no_activate && !benchmarking && !smoke;
    if let Some(index) = args.iter().position(|arg| arg == "--failed-cli-open") {
        anyhow::ensure!(recover_open, "Project recovery requires a focused open");
        let error = args.get(index + 1).context("Missing project open error")?;
        let requested_at = args[..index].iter().any(|arg| arg == "--at").then_some(at);
        return w2_project_recovery::show_cli_open_failure(arg, requested_at, error.clone());
    }
    let dir = match arg.canonicalize().with_context(|| format!("read {}", arg.join("project.json").display()))
        .and_then(|dir| {
            anyhow::ensure!(dir.is_dir(), "Choose a project folder: {}", dir.display());
            Ok(dir)
        })
    {
        Ok(dir) => dir,
        Err(error) if recover_open => return w2_project_recovery::show_open_failure(args, dashboard_draft, error),
        Err(error) => return Err(error),
    };
    app::AppFiles::check_state_directory(&dir)?;
    let _exit_log = exit_log::install(&dir);
    let windows = project_sleep::WindowSession::register(&dir)?;
    let (mut app_files, project) = match app::AppFiles::open(&dir) {
        Ok(opened) => opened,
        Err(error) if recover_open => {
            drop(windows);
            return w2_project_recovery::show_open_failure(args, dashboard_draft, error);
        }
        Err(error) => return Err(error),
    };
    app_files.enable_proof_edits(
        no_activate && std::env::var("PLASTIC_PROOF_CAPTURE_ONLY").as_deref() == Ok("1"),
    );
    let mut recovery_file = w2_project_recovery::DraftFile::new(&dir);
    let (recovery, recovery_note) = match recovery_file.read() {
        Ok(draft) => (draft, None),
        Err(error) => (None, Some(format!("Could not read the recovery draft: {error:#}"))),
    };
    let missing = match w2_project_recovery::missing_media(&project, &dir) {
        Ok(missing) => missing,
        Err(error) if recover_open => {
            drop(app_files);
            drop(windows);
            return w2_project_recovery::show_open_failure(args, dashboard_draft, error.context("inspect project media"));
        }
        Err(error) => return Err(error.context("inspect project media")),
    };
    let opening = recovery.is_some() || !missing.is_empty();
    // --warm reuses the code-frame cache; by default every bench run starts with no graphics rendered.
    let warm = args.iter().any(|a| a == "--warm");
    anyhow::ensure!(!overlapping || (benchmarking && !warm), "--overlap-seeks requires a cold --bench run");
    let mut media_cache = browser::MediaCache::new(&dir);
    media_cache.block(smoke);
    media_cache.update(&project, &dir);
    let filmstrips = project_sleep::FilmPreview::new(dir.join(".plastic/filmstrips"));
    filmstrips.block(smoke);
    let fps = project.canvas.fps;
    validate_fps(fps)?;
    let legacy_export_controls = legacy_input_controls && std::env::var_os("PLASTIC_PROOF_MODERN_EXPORT").is_none();
    let export_settings = panels::ExportSettings::for_project(&dir, legacy_export_controls);
    let total = frame_count(&project);
    let name = project.name.clone();
    let (audio_project, audio_dir, saved_project) = (project.clone(), dir.clone(), project.clone());
    let start = ((at * fps as f64) as u64).min(total.saturating_sub(1));
    anyhow::ensure!(!benchmarking || total > 0, "--bench needs a nonempty timeline");
    let bench = if benchmarking {
        let bench = bench::Bench::new(total, start, seconds);
        Some(if overlapping { bench.with_overlap(&project, total)? } else { bench })
    } else {
        None
    };
    if !benchmarking {
        preview_quality::load();
    }
    let cache = PreviewCache::new(benchmarking && !warm)?;
    let (requests, projects, results, detection, ahead, renderer) = spawn_renderer(dir, project, cache);
    let renderer = std::rc::Rc::new(std::cell::RefCell::new(Some(renderer)));

    Application::new().run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        if proof_window {
            background_window::make_accessory().expect("configure the proof editor");
        }
        frame_export::install(cx, !no_activate);
        x2_binding_settings::install(cx);
        let fonts = theme::Fonts::load(cx);
        let shutdown = renderer.clone();
        cx.on_app_quit(move |_| {
            exit_log::quit();
            shutdown.borrow_mut().take();
            async {}
        }).detach();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let display_id = match design_capture_hook::display(cx, no_activate) {
            Ok(display) => display,
            Err(error) => { eprintln!("Design capture: {error:#}"); cx.quit(); return; }
        };
        let bounds = Bounds::centered(
            display_id,
            size(
                px(if proof_compact { 840. } else { 1280. }),
                px(if proof_compact { 600. } else { 900. }),
            ),
            cx,
        );
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                display_id,
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(name.clone().into()),
                    appears_transparent: true,
                    traffic_light_position: Some(gpui::point(px(12.), px(12.))),
                }),
                is_resizable: true,
                window_min_size: Some(size(px(840.), px(560.))),
                focus: !no_activate,
                show: !no_activate || !cfg!(target_os = "macos"),
                // An occluded macOS window stops receiving display callbacks.
                // Keep the benchmark visible; normal editor windows are unchanged.
                kind: if benchmarking && !no_activate {
                    gpui::WindowKind::PopUp
                } else {
                    gpui::WindowKind::Normal
                },
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus);
                    cx.spawn_in(window, async move |this, cx| {
                        #[cfg(unix)]
                        let mut proof_input = proof_input;
                        #[cfg(target_os = "macos")]
                        let mut background_draw = Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(2))
                                .await;
                            if this
                                .update_in(cx, |this: &mut Preview, window, cx| {
                                    this.tick(window, cx)
                                })
                                .is_err()
                            {
                                break;
                            }
                            #[cfg(unix)]
                            if let Some(input) = proof_input.as_mut()
                                && let Err(e) = input.poll(cx)
                            {
                                eprintln!("proof input: {e:#}");
                                proof_input = None;
                            }
                            #[cfg(target_os = "macos")]
                            if no_activate && background_draw.elapsed() >= Duration::from_millis(16)
                            {
                                background_window::draw_if_occluded();
                                background_draw = Instant::now();
                            }
                        }
                    })
                    .detach();
                    let mut chrome = chrome::Chrome::new(fonts);
                    chrome.recovery = recovery;
                    chrome.open_missing = (!missing.is_empty()).then_some(missing);
                    Preview {
                        design_capture: Default::default(),
                        chrome,
                        no_activate,
                        chat: None,
                        u4_image_jobs: Default::default(),
                        transcription: None,
                        name,
                        fps,
                        total,
                        requests,
                        results,
                        detection,
                        subject_reports: Default::default(),
                        ahead,
                        in_flight: false,
                        image: None,
                        shown: u64::MAX,
                        last_presented: u64::MAX,
                        first_exact_presented: None,
                        presentation_scheduled: u64::MAX,
                        presentation_origin: Instant::now(),
                        presentation_last_at: None,
                        presentation_max_hold: Duration::ZERO,
                        presentation_count: 0,
                        playback_buffer_wait: Duration::ZERO,
                        shown_missing_graphics: false,
                        renderer,
                        playing: (smoke && total > 0 && !opening).then(|| (Instant::now(), start)),
                        playback_rate: PreviewRate::default(),
                        rate_picker_open: false,
                        quality_open: false,
                        buffering: (smoke && total > 0 && !opening).then(Instant::now),
                        target: start,
                        generation: 0,
                        error: None,
                        renderer_disconnected: false,
                        rendered: 0,
                        render_time: Duration::ZERO,
                        smoke: smoke.then(Instant::now),
                        focus,
                        project: audio_project,
                        dir: audio_dir,
                        audio: None,
                        audio_start: None,
                        audio_error: None,
                        audio_output_health: audio_out::AudioOutputHealth::default(),
                        projects,
                        view: View {
                            zoom: 40.0,
                            scroll: (start as f64 / fps as f64 - 2.0).max(0.0),
                        },
                        drag: None,
                        timeline_scrub: None,
                        selected: None,
                        layout_track: None,
                        selection: Default::default(),
                        history: Default::default(),
                        future: Default::default(),
                        dirty: false,
                        note: recovery_note,
                        blocked_edit: None,
                        notice_details: None,
                        export: None,
                        background_export: None,
                        background_result: None,
                        dialog: None,
                        prompt: None,
                        close_prompt: editing::ClosePrompt::Editing,
                        marker_order: timeline::marker_order(&saved_project),
                        saved: saved_project,
                        app: app_files,
                        recovery_file,
                        windows,
                        mailbox_close: MailboxClose::Idle,
                        external: None,
                        conflicts: Vec::new(),
                        merge_blocked: false,
                        read_only_reason: None,
                        read_only_transition_pending: false,
                        panel: None,
                        f4_layout_slot: None,
                        f4_preset_preview: Default::default(),
                        u6d_color_tool: u6d_color::Tool::default(),
                        u6d_curve_channel: u6d_curves::Channel::default(),
                        u6d_title_exit: false,
                        u6d_grade_drag: None,
                        grade_compare: None,
                        stabilize: Default::default(),
                        fx: Default::default(),
                        grade_compare_focus: cx.focus_handle().tab_stop(true),
                        caption_preset_all: true,
                        project_edit_version: 0,
                        numeric_input: None,
                        slider_drag: None,
                        export_dialog: false,
                        legacy_input_controls,
                        legacy_export_controls,
                        watermark_comparison: Default::default(),
                        export_missing: None,
                        confirm_export_cancel: false,
                        export_outcome: None,
                        export_diagnostics: Default::default(),
                        export_preflight: None,
                        export_override_warnings: Vec::new(),
                        active_export_verify_warnings: Vec::new(),
                        shader_catalog: Default::default(),
                        shader_drag: None,
                        export_settings,
                        media_cache,
                        cut_thumbnails: Default::default(),
                        filmstrips,
                        last_film_scan: Instant::now(),
                        browser_selected: None,
                        source_preview: None,
                        transcript_edit: None,
                        transcript_search: editing::TextField::new("", false),
                        transcript_search_focus: cx.focus_handle().tab_stop(true),
                        word_cursor: 0,
                        key_cursor: None,
                        source_watch: None,
                        timeline_watch: Default::default(),
                        graphic_edit: None,
                        bench,
                        bench_pending: None,
                        renders: 0,
                        command_renders: 0,
                        picture_bounds: Default::default(),
                        picture_origin: Default::default(),
                        painters: None,
                        frame_cache: None,
                        inline: None,
                        canvas_drag: None,
                        u6d_crop: None,
                        u6d_aspect_open: false,
                        draft: None,
                        clipboard: Vec::new(),
                        transport: Default::default(),
                        tools: Default::default(),
                        fade_drag: None,
                        meters: Default::default(),
                        viewer: Default::default(),
                        workspace_mode: Default::default(),
                        source_marks: Default::default(),
                    }
                });
                x2_binding_settings::connect(&view, window, cx);
                if let Some(draft) = dashboard_draft.as_deref().filter(|_| !opening) {
                    view.update(cx, |editor, cx| editor.open_dashboard_draft(draft, window, cx));
                }
                let chat_view = view.downgrade();
                cx.on_app_quit(move |cx| {
                    let job = chat_view
                        .update(cx, |this, _| {
                            this.chat.as_mut().and_then(chat::Chat::take_job)
                        })
                        .ok()
                        .flatten();
                    let reap = job.map(|job| {
                        cx.background_executor().spawn(async move {
                            job.reap();
                        })
                    });
                    async move {
                        if let Some(reap) = reap {
                            reap.await;
                        }
                    }
                })
                .detach();
                // The title-bar close button asks first when there are unsaved edits.
                let weak = view.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    weak.update(cx, |this, cx| {
                        cx.notify();
                        this.prepare_close(window)
                    })
                    .unwrap_or(true)
                });
                view
            },
        )
        .expect("open preview window");
        #[cfg(target_os = "macos")]
        if no_activate {
            background_window::order_behind(proof_window);
        }
        if !no_activate {
            cx.activate(true);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Canvas, Content, Item, Look, Media, MediaKind, Project, Track, TrackKind};
    use plastic_core::time::Time;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn apply_project_edit(
        project: &mut Project,
        selected: &mut Option<String>,
        history: &mut UndoSteps,
        future: &mut UndoSteps,
        op: &Op,
    ) -> Result<bool> {
        let next = prepare_project_edit(project, op)?;
        graphic_edit::validate(&repo_root(), std::path::Path::new("."), &graphic_edit::changed_sources(project, &next.project), &plastic_media::cancel::Cancel::new())?;
        Ok(commit_project_edit(project, selected, history, future, next))
    }

    fn restore_history(
        project: &mut Project,
        selected: &mut Option<String>,
        from: &mut UndoSteps,
        to: &mut UndoSteps,
    ) -> bool {
        from.last().is_some_and(|next| {
            locked_items_unchanged(project, &next.project)
                && graphic_edit::validate(&repo_root(), std::path::Path::new("."), &graphic_edit::changed_sources(project, &next.project), &plastic_media::cancel::Cancel::new()).is_ok()
        }) && commit_history(project, selected, from, to)
    }
    pub(super) fn project() -> Project {
        Project {
            id: "project".into(),
            name: "Project".into(),
            canvas: Canvas {
                width: 1920,
                height: 1080,
                fps: 60,
                sample_rate: 48_000,
            },
            media: BTreeMap::<String, Media>::new(),
            tracks: vec![Track {
                id: "video".into(),
                name: "Video".into(),
                kind: TrackKind::Video,
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                unsupported: Default::default(),
                items: vec![Item {
                    id: "clip".into(),
                    name: "Clip".into(),
                    start: Time::ZERO,
                    end: Time::from_millis(2000),
                    content: Content::Video {
                        audio_source: None,
                        media: "media".into(),
                        src_in: Time::ZERO,
                        audio: None,
                        look: Look::default(),
                        speed: Default::default(),
                    },
                    hidden: false,
                    z_index: 0.0,
                    unsupported: BTreeMap::new(),
                }],
            }],
            provenance: None,
            markers: vec![],
        }
    }

    #[test]
    fn failed_export_leaves_the_other_projects_progress_active() {
        fn active(out: &str, frames: u64) -> (Option<ExportJob>, Sender<ExportReport>) {
            let (tx, result) = channel();
            let now = Instant::now();
            let mut progress = export_progress::Progress::new(now);
            progress.update(now, "video", frames, 100);
            (
                Some(ExportJob {
                    out: out.into(),
                    interval: None,
                    cancelable: true,
                    cancel: plastic_media::cancel::Cancel::new(),
                    progress: Arc::new(Mutex::new(progress)),
                    result,
                    worker: None,
                }),
                tx,
            )
        }

        let (mut first, failure) = active("one.mp4", 25);
        let (mut second, success) = active("two.mp4", 75);
        let percent = second.as_ref().unwrap().snapshot().percent;
        assert!(first.as_ref().unwrap().snapshot().percent < percent);
        failure.send(ExportReport {
            result: Err("destination exists".into()),
            diagnostics: Default::default(),
        }).unwrap();
        assert_eq!(ExportJob::take_report(&mut first).unwrap().result, Err("destination exists".into()));
        assert!(first.is_none());
        assert!(ExportJob::take_report(&mut second).is_none());
        let job = second.as_ref().unwrap();
        assert_eq!(job.out, PathBuf::from("two.mp4"));
        assert_eq!(job.snapshot().percent, percent);
        assert!(!job.cancel.is_cancelled());
        success.send(ExportReport {
            result: Ok("two.mp4".into()),
            diagnostics: Default::default(),
        }).unwrap();
        assert_eq!(ExportJob::take_report(&mut second).unwrap().result, Ok("two.mp4".into()));
        assert!(second.is_none());
    }

    #[test]
    fn background_text_and_caption_colours_use_in_window_entry() {
        let content = Content::Text {
            text: "Title".into(),
            style: plastic_core::model::TextStyle { color: "#AABBCC".into(), ..Default::default() },
            look: Look::default(),
        };
        assert_eq!(background_colour(&content), Some("#AABBCC"));
        let content = Content::Caption {
            text: "Caption".into(),
            style: plastic_core::model::CaptionStyle {
                preset: "classic".into(), position: None, transform: None, opacity: 1.,
                segments: Vec::new(), highlight: "#112233".into(), overrides: Default::default(),
            },
            words: Vec::new(),
        };
        assert_eq!(background_colour(&content), Some("#112233"));
    }

    #[test]
    fn shader_edit_paste_duplicate_and_history_refuse_to_publish_invalid_source() {
        let good = "void main() { fragColor = vec4(0., 1., 0., 1.); }";
        let bad = "void broken() {}";
        let mut p = project();
        p.tracks[0].items[0].content = Content::Shader(Box::new(serde_json::from_value(json!({"source": good})).unwrap()));
        let ids = vec!["clip".to_string()];
        let mut legacy = p.clone();
        let Content::Shader(shader) = &mut legacy.tracks[0].items[0].content else { unreachable!() };
        shader.source = bad.into();
        let (mut selected, mut history, mut future) = (Some("clip".into()), UndoSteps::default(), UndoSteps::default());
        let patch = Op::Patch { item: "clip".into(), set: json!({"source":bad}) };
        let clip = editing::copy_items(&legacy, &ids);
        let paste = editing::paste_op(&p, &clip, Time::from_millis(2_000)).unwrap();
        let base = p.clone();
        for op in [patch, paste] {
            let error = apply_project_edit(&mut p, &mut selected, &mut history, &mut future, &op).unwrap_err().to_string();
            assert!(error.starts_with("shader ") && error.contains("Unknown function 'plastic_effect_main'"), "{error}");
            assert_eq!(p, base);
            assert_eq!(selected.as_deref(), Some("clip"));
            assert!(history.is_empty() && future.is_empty());
        }

        let duplicate = editing::duplicate_op(&legacy, &ids).unwrap();
        let legacy_before = legacy.clone();
        let error = apply_project_edit(&mut legacy, &mut selected, &mut history, &mut future, &duplicate).unwrap_err().to_string();
        assert!(error.starts_with("shader ") && error.contains("Unknown function 'plastic_effect_main'"), "{error}");
        assert_eq!(legacy, legacy_before);
        assert!(history.is_empty() && future.is_empty());

        let fix = Op::Patch { item: "clip".into(), set: json!({"source":good}) };
        assert!(apply_project_edit(&mut legacy, &mut selected, &mut history, &mut future, &fix).unwrap());
        assert_eq!(legacy, base);
        assert!(!restore_history(&mut legacy, &mut selected, &mut history, &mut future));
        assert_eq!(legacy, base);
        assert_eq!(selected.as_deref(), Some("clip"));
        assert_eq!(history.len(), 1);
        assert_eq!(history.last().unwrap().project, legacy_before);
        assert!(future.is_empty());
    }

    const BAD_GRAPHIC: &str = "export default (_input) => <div>{Math.random()}</div>";
    const THROWING_GRAPHIC: &str = "export default function G({time}) { if (time > 0.5) throw new Error('paste draw boom'); return <div>Before</div>; }";
    const GOOD_GRAPHIC: &str = "export default (_input) => <div>Title</div>";

    fn graphic_project(source: &str) -> Project {
        use plastic_core::model::MediaKind;
        let mut p = project();
        p.tracks[0].items[0].content = Content::Code {
            media: "title".into(),
            src_in: Time::ZERO,
            look: Look::default(),
        };
        p.media.insert(
            "title".into(),
            Media {
                name: "Title".into(),
                path: PathBuf::new(),
                kind: MediaKind::Code {
                    source: source.into(),
                    width: 32,
                    height: 32,
                    assets: Default::default(),
                },
            },
        );
        p
    }

    #[test]
    fn merged_disk_asset_and_local_source_are_checked_together_before_save() -> Result<()> {
        use plastic_core::model::{AssetRef, MediaKind};
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let path = std::env::temp_dir().join(format!("plastic-merged-asset-{}-{nonce}.png", std::process::id()));
        image::RgbaImage::from_pixel(32, 32, image::Rgba([255; 4])).save(&path)?;
        let mut base = graphic_project(GOOD_GRAPHIC);
        base.media.insert("photo".into(), Media {
            name: "Photo".into(), path: path.clone(), kind: MediaKind::Image { width: 32, height: 32 },
        });
        let MediaKind::Code { assets, .. } = &mut base.media.get_mut("title").unwrap().kind else { unreachable!() };
        assets.insert("photo".into(), AssetRef::new("photo", 0., false));
        let mut ours = base.clone();
        let MediaKind::Code { source, .. } = &mut ours.media.get_mut("title").unwrap().kind else { unreachable!() };
        *source = "export default function G({assets}) { if (assets.photo.width < 32) throw new Error('stale asset'); return <div>Title</div>; }".into();
        let mut disk = base.clone();
        disk.media.get_mut("photo").unwrap().kind = MediaKind::Image { width: 16, height: 16 };
        let merged = merge_for_save(&base, &ours, &disk, false)?;
        let check = |before, next| {
            graphic_edit::validate(
                &repo_root(),
                std::path::Path::new("."),
                &graphic_edit::changed_sources(before, next),
                &plastic_media::cancel::Cancel::new(),
            )
        };
        let local = check(&base, &ours);
        let result = check(&disk, &merged);
        std::fs::remove_file(path)?;
        local?;
        assert!(format!("{:#}", result.unwrap_err()).contains("stale asset"));
        Ok(())
    }

    #[test]
    fn graphic_gate_rejects_paste_duplicate_and_activation_atomically() {
        for (source, error) in [
            (BAD_GRAPHIC, Some("[nondeterministic-random]")),
            (THROWING_GRAPHIC, Some("paste draw boom")),
            (GOOD_GRAPHIC, None),
        ] {
            let visible = graphic_project(source);
            let ids = ["clip".to_owned()];
            let pasted = editing::paste_op(&visible, &editing::copy_items(&visible, &ids), Time::from_millis(3000)).unwrap();
            let duplicated = editing::duplicate_op(&visible, &ids).unwrap();
            let mut pending = visible.clone();
            pending.tracks[0].items[0].hidden = true;
            pending.tracks[0].items[0].unsupported.insert("pending".into(), true.into());
            let mut hidden_track = visible.clone();
            hidden_track.tracks[0].visible = false;
            for (base, op, count) in [
                (visible.clone(), pasted, 2),
                (visible, duplicated, 2),
                (pending, Op::Patch { item: "clip".into(), set: serde_json::json!({"hidden":false}) }, 1),
                (hidden_track, Op::SetTrack {
                    track: "video".into(), name: None, visible: Some(true),
                    muted: None, locked: None, solo: None, index: None,
                }, 1),
            ] {
                let mut p = base.clone();
                let mut selected = Some("clip".into());
                let mut history = UndoSteps::default();
                let mut future = UndoSteps::of(HistoryState { project: base.clone(), selected: None });
                let result = apply_project_edit(&mut p, &mut selected, &mut history, &mut future, &op);
                if let Some(error) = error {
                    let err = format!("{:#}", result.unwrap_err());
                    assert!(err.contains("title") && err.contains(error), "{err}");
                    assert_eq!(p, base);
                    assert_eq!(selected.as_deref(), Some("clip"));
                    assert!(history.is_empty());
                    assert_eq!(future.len(), 1);
                } else {
                    assert!(result.unwrap());
                    assert_eq!(p.tracks[0].items.len(), count);

                    assert!(p.tracks[0].visible && p.tracks[0].items.iter().all(|i| !i.hidden));
                    assert_eq!(history.len(), 1);
                    assert!(future.is_empty());
                }
            }
        }
    }

    #[test]
    fn graphic_lint_rejects_history_that_restores_invalid_source() {
        let mut p = graphic_project(GOOD_GRAPHIC);
        let before = p.clone();
        let mut selected = Some("clip".into());
        let mut from = UndoSteps::of(HistoryState { project: graphic_project(BAD_GRAPHIC), selected: None });
        let mut to = UndoSteps::default();
        assert!(!restore_history(&mut p, &mut selected, &mut from, &mut to), "history restored invalid source");
        assert_eq!(p, before);
        assert_eq!(selected.as_deref(), Some("clip"));
        assert_eq!(from.len(), 1);
        assert!(to.is_empty());
    }

    #[test]
    fn graphic_gate_allows_pending_copies_but_refuses_invalid_asset_history() {
        use plastic_core::model::{AssetRef, MediaKind};
        let mut p = graphic_project(BAD_GRAPHIC);
        p.media.insert("image".into(), Media {
            name: "Image".into(), path: "image.png".into(),
            kind: MediaKind::Image { width: 32, height: 32 },
        });
        let mut asset_only = p.clone();
        let MediaKind::Code { assets, .. } = &mut asset_only.media.get_mut("title").unwrap().kind else {
            unreachable!()
        };
        assets.insert("plate".into(), AssetRef::new("image", 0., false));
        let mut selected = Some("clip".into());
        let before = p.clone();
        let mut history = UndoSteps::of(HistoryState { project: asset_only, selected: selected.clone() });
        let mut future = UndoSteps::default();
        assert!(!restore_history(&mut p, &mut selected, &mut history, &mut future));
        assert_eq!(p, before);
        assert_eq!(history.len(), 1);
        assert!(future.is_empty());

        p.tracks[0].items[0].hidden = true;
        p.tracks[0].items[0].unsupported.insert("pending".into(), true.into());
        let op = editing::duplicate_op(&p, &["clip".into()]).unwrap();
        assert!(apply_project_edit(&mut p, &mut selected, &mut history, &mut future, &op).unwrap());
        assert_eq!(p.tracks[0].items.len(), 2);
        assert!(p.tracks[0].items.iter().all(|item| item.hidden && item.unsupported["pending"] == true));
    }

    #[test]
    fn lookahead_fills_ahead_of_the_anchor_and_follows_playback() {
        let mut a = Lookahead {
            window: AHEAD,
            ..Default::default()
        };
        assert!(!a.pending(0, 100), "nothing requested yet");
        assert_eq!(a.hit(10), None);
        let mut rendered = vec![];
        while let Some(k) = a.next_idle(14, 14, Instant::now()) {
            a.cache.insert(k, vec![k as u8]);
            rendered.push(k);
        }
        assert_eq!(rendered, [11, 12, 13]);
        // Playback moves forward: cached frames are reused, the window slides, old frames go.
        assert_eq!(a.hit(11), Some(vec![11]));
        assert!(!a.cache.contains_key(&10));
        assert_eq!(a.next_idle(100, 100, Instant::now()), Some(14));
        // A seek elsewhere drops the window; an edit drops every frame of the old project.
        a.hit(50);
        assert!(a.cache.is_empty());
        a.cache.insert(51, vec![]);
        let version = a.version;
        a.invalidate();
        a.focus(50, 1);
        assert!(a.cache.is_empty() && a.version != version);
        assert_eq!(a.next_idle(100, 100, Instant::now()), Some(51));
        assert!(
            !Lookahead {
                window: 3,
                anchor: Some(98),
                cursor: 100,
                ..Default::default()
            }
            .pending(100, 100),
            "stops at the end"
        );
    }

    #[test]
    fn a_slow_paused_seek_gets_a_quiet_window_after_completion() {
        let received = Instant::now();
        let finished = received + Duration::from_millis(150);
        let mut ahead = Lookahead { window: PAUSED_AHEAD, last_exact: Some(received), ..Default::default() };
        ahead.anchor(120);
        ahead.finish_exact(120, finished);
        assert_eq!(ahead.next_idle(1000, 1000, finished + Duration::from_millis(15)), None);
        // The next seek can arrive during a window refresh without waiting on frame 121.
        ahead.anchor(800);
        assert_eq!(ahead.next_idle(1000, 1000, finished + Duration::from_millis(30)), Some(801));
    }

    #[test]
    fn finishing_a_superseded_seek_cannot_publish_or_delay_lookahead() {
        let mut ahead = Lookahead::default();
        ahead.focus(24, 1);
        let old = RenderRequest { frame: 24, generation: 1 };
        ahead.focus(80, 2);
        let latest = RenderRequest { frame: 80, generation: 2 };
        let focus_time = ahead.last_exact;
        let finished = Instant::now() + Duration::from_millis(40);
        assert!(!ahead.publish_exact(old, 0, finished));
        assert_eq!(ahead.last_exact, focus_time);
        assert!(ahead.publish_exact(latest, 0, finished));
        assert_eq!(ahead.last_exact, Some(finished));
    }

    #[test]
    fn seek_superseded_during_graphics_preparation_does_not_start_composing() {
        let ahead = Mutex::new(Lookahead::default());
        ahead.lock().unwrap().focus(24, 1);

        let decoded = std::cell::RefCell::new(Vec::new());
        let compose = |frame| { decoded.borrow_mut().push(frame); frame };
        let (graphics_started, graphics_finished) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| {
                ahead.lock().unwrap().focus(80, 2);
                graphics_started.send(()).unwrap();
            });
            graphics_finished.recv().unwrap();
            assert_eq!(compose_current(&ahead, 0, 1, || compose(24)), None);
            assert_eq!(compose_current(&ahead, 0, 2, || compose(80)), Some(80));
        });
        assert_eq!(decoded.into_inner(), [80]);
    }

    #[test]
    fn lookahead_does_not_step_past_the_ready_frontier_when_skipping_cached_frames() {
        let now = Instant::now();
        let mut ahead = Lookahead { window: AHEAD, ..Default::default() };
        ahead.anchor(10);
        ahead.cache.insert(11, vec![11]);
        assert_eq!(ahead.next_idle(13, 12, now), None);
        assert_eq!(ahead.next_idle(13, 13, now), Some(12));
    }

    #[test]
    fn the_audio_boundary_stops_at_the_first_uncomposed_picture() {
        let mut ahead = Lookahead::default();
        ahead.cache.insert(13, vec![13]);
        ahead.cache.insert(11, vec![11]);
        assert_eq!(ahead.composed_end(10, 14), 12);
        ahead.cache.insert(12, vec![12]);
        assert_eq!(ahead.composed_end(10, 14), 14);
        assert_eq!(ahead.composed_end(u64::MAX, 14), 0);
    }

    #[test]
    fn playback_starts_with_one_second_of_graphics_and_half_a_second_of_contiguous_pictures() {
        let mut ahead = PlaybackAhead { graphics: 69, pictures: 40, ..Default::default() };
        assert!(!ahead.start_ready(10, 600, 60, Duration::ZERO));
        ahead.graphics = 70;
        ahead.pictures = 39;
        assert!(!ahead.start_ready(10, 600, 60, Duration::ZERO));
        assert!(!ahead.start_ready(10, 600, 60, BUFFER_LIMIT));
        ahead.pictures = 40;
        assert!(ahead.start_ready(10, 600, 60, Duration::ZERO));
    }

    #[test]
    fn one_frame_range_starts_even_if_graphics_fail_right_after_out() {
        let ahead = PlaybackAhead {
            graphics: 51, pictures: 51, graphics_failure: Some((51, "graphics failed".into())),
            ..Default::default()
        };
        assert_eq!(ahead.range_start_ready(50, 100, Some(51), 60, Duration::ZERO), Ok(true));
        assert_eq!(ahead.range_start_ready(50, 100, None, 60, Duration::ZERO), Err(ahead.graphics_failure.as_ref().unwrap()));
    }

    #[test]
    fn playback_reaches_a_decode_failure_without_waiting_for_frames_past_it() {
        let ahead = PlaybackAhead { graphics: 40, pictures: 12, ..Default::default() };
        assert!(!ahead.start_ready(10, 40, 60, Duration::ZERO));
        let failure = PlaybackAhead { picture_failure: Some(12), ..ahead };
        assert!(failure.start_ready(10, 40, 60, Duration::ZERO));

        let mut lookahead = Lookahead { window: AHEAD, ..Default::default() };
        lookahead.focus(10, 5);
        lookahead.picture_failure = Some(12);
        assert_eq!(lookahead.next_idle(40, 40, Instant::now()), Some(11));
        assert_eq!(lookahead.next_idle(40, 40, Instant::now()), None);
        lookahead.anchor(12);
        lookahead.finish_exact(12, Instant::now());
        assert_eq!(lookahead.next_idle(40, 40, Instant::now()), Some(13));
    }

    #[test]
    fn seeking_to_a_cached_picture_retries_a_failed_lookahead() {
        let mut ahead = Lookahead { window: AHEAD, ..Default::default() };
        ahead.focus(9, 4);
        ahead.cache.insert(10, vec![10]);
        ahead.code_ready_until = 11;
        ahead.code_failure = Some((11, "failed".into()));
        ahead.picture_failure = Some(11);
        ahead.focus(10, 5);
        assert_eq!(ahead.hit(10), Some(vec![10]));
        assert_eq!(ahead.next_idle(20, 20, Instant::now()), Some(11));
        assert_eq!(ahead.code_ready_until, 0);
        assert!(ahead.code_failure.is_none());
    }

    #[test]
    fn coalesces_queued_requests_to_the_latest_frame() {
        let (tx, rx) = channel();
        tx.send(RenderRequest {
            frame: 8,
            generation: 0,
        })
        .expect("send first queued frame");
        tx.send(RenderRequest {
            frame: 13,
            generation: 1,
        })
        .expect("send second queued frame");
        tx.send(RenderRequest {
            frame: 21,
            generation: 2,
        })
        .expect("send latest queued frame");
        assert_eq!(
            take_latest(
                &rx,
                RenderRequest {
                    frame: 5,
                    generation: 0
                }
            ),
            RenderRequest {
                frame: 21,
                generation: 2
            }
        );
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    #[test]
    fn canvas_fps_changes_are_undoable_project_edits() {
        let mut current = project();
        let mut selected = None;
        let mut undo = UndoSteps::default();
        let mut redo = UndoSteps::default();
        let mut changed = current.clone();
        changed.canvas.fps = 30;
        assert!(commit_project_edit(
            &mut current, &mut selected, &mut undo, &mut redo,
            HistoryState { project: changed, selected: None },
        ));
        assert_eq!(current.canvas.fps, 30);
        assert!(commit_history(&mut current, &mut selected, &mut undo, &mut redo));
        assert_eq!(current.canvas.fps, 60);
        assert!(commit_history(&mut current, &mut selected, &mut redo, &mut undo));
        assert_eq!(current.canvas.fps, 30);
    }

    #[test]
    fn undo_snapshots_keep_external_edits_and_discard_conflicting_old_states() {
        use plastic_core::model::MediaKind;
        let mut base = project();
        base.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        let mut other = base.tracks[0].items[0].clone();
        other.id = "other".into();
        base.tracks[0].items.push(other);
        let mut disk = base.clone();
        disk.tracks[0].items[1].name = "External".into();
        let mut local = base.clone();
        local.tracks[0].items[0].name = "Local".into();
        let mut conflicting = local.clone();
        conflicting.tracks[0].items[1].name = "Old local edit".into();
        let mut states = UndoSteps::of(HistoryState { project: local, selected: Some("clip".into()) });
        states.push(HistoryState { project: conflicting, selected: None });
        rebase_states(&mut states, &base, &disk);
        assert_eq!(states.len(), 1);
        let state = states.last().unwrap();
        assert_eq!(state.project.tracks[0].items[0].name, "Local");
        assert_eq!(state.project.tracks[0].items[1].name, "External");
        assert_eq!(state.selected.as_deref(), Some("clip"));
    }

    #[test]
    fn seek_clears_only_a_frame_specific_failure() {
        let mut frame_error = Some((Some(9), "decode failed".to_owned()));
        clear_frame_error(&mut frame_error);
        assert_eq!(frame_error, None);

        let mut terminal_error = Some((None, "renderer unavailable".to_owned()));
        clear_frame_error(&mut terminal_error);
        assert_eq!(
            terminal_error,
            Some((None, "renderer unavailable".to_owned()))
        );
    }

    #[test]
    fn edit_returns_while_the_old_audio_decoder_is_still_shutting_down() {
        struct BlockingAudio {
            started: Sender<()>,
            release: Receiver<()>,
        }
        impl Drop for BlockingAudio {
            fn drop(&mut self) {
                self.started.send(()).unwrap();
                self.release.recv().unwrap();
            }
        }
        let (done, returned) = channel();
        let (release, hold) = channel();
        let (started, dropping) = channel();
        let edit = std::thread::spawn(move || {
            retire_edit_audio(BlockingAudio { started, release: hold });
            done.send(()).unwrap();
        });
        dropping.recv_timeout(Duration::from_secs(2)).unwrap();
        let nonblocking = returned.recv_timeout(Duration::from_millis(300));
        release.send(()).unwrap();
        edit.join().unwrap();
        assert!(nonblocking.is_ok(), "the editor waited for decoder shutdown");
    }

    #[test]
    fn layout_inspector_keeps_fractional_frame_times_exact() -> Result<()> {
        let at = Time::of_frame(62, 30);
        let input = at.secs().to_string();
        assert_eq!(panels::LayoutField::Start.patch(&input)?, serde_json::json!({"start":at}));
        assert_eq!(panels::LayoutField::End.patch(&input)?, serde_json::json!({"end":at}));
        Ok(())
    }

    #[test]
    fn preset_edit_and_paste_assign_bottom_up_without_counting_active_clips() -> Result<()> {
        use plastic_core::layout::{Binding, Frame, Preset, Slot};
        let mut p = project();
        p.tracks[0].items.clear();
        let mut track = |id: &str, kind| {
            p.tracks.insert(0, Track {
                id: id.into(), name: id.into(), kind, visible: true, muted: false, locked: false,
                solo: false, items: vec![], unsupported: Default::default(),
            });
        };
        track("second", TrackKind::Video);
        track("third", TrackKind::Video);
        track("captions", TrackKind::Caption);
        track("layout", TrackKind::Layout);
        let bottom = p.tracks.last().unwrap().id.clone();
        p.tracks[0].items.push(Item {
            id: "switch".into(), name: "Switch".into(), start: Time::ZERO,
            end: Time::from_millis(1000), hidden: false, z_index: 0., unsupported: BTreeMap::new(),
            content: Content::LayoutSwitch {
                preset: Preset::Grid2x2, slots: vec![Binding { slot_index: 3, track_id: "third".into() }],
            },
        });
        let id = "switch".to_string();
        let change = panels::layout_preset_edit(&p, id.clone(), Preset::SplitHorizontal);
        ops::apply(&mut p, &change)?;
        let clip = editing::copy_items(&p, std::slice::from_ref(&id));
        let at = Time::from_millis(2500);
        let paste = editing::paste_op(&p, &clip, at).unwrap();
        ops::apply(&mut p, &paste)?;
        let pasted = &p.tracks[0].items[1];
        assert_ne!(pasted.id, id);
        assert_eq!((pasted.start, pasted.end), (at, Time::from_millis(3500)));
        for time in [Time::ZERO, at] {
            let frame = Frame::at(&p, time);
            assert_eq!(frame.slot(&bottom), Some(Slot([0., 0., 0.5, 1.])));
            assert_eq!(frame.slot("second"), Some(Slot([0.5, 0., 0.5, 1.])));
            assert_eq!(frame.slot("third"), None);
            assert_eq!(frame.slot("captions"), None);
        }
        let change = panels::layout_preset_edit(&p, id, Preset::Grid2x2);
        ops::apply(&mut p, &change)?;
        let active = Frame::at(&p, Time::ZERO);
        assert_eq!(active.slot("third"), Some(Slot([0., 0.5, 0.5, 0.5])));
        assert_eq!(active.slot("captions"), None);
        let Content::LayoutSwitch { slots, .. } = &p.tracks[0].items[0].content else { panic!("missing grid") };
        assert_eq!(slots.len(), 3);
        Ok(())
    }

    #[test]
    fn inspector_zoom_edits_survive_reopen_and_undo_redo() -> Result<()> {
        use plastic_core::layout::Zoom;
        let dir = std::env::temp_dir().join(format!("plastic-preview-layout-save-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let mut project = project();
        project.tracks.clear();
        project.tracks.insert(0, Track {
            id: "layout".into(), name: "Layout".into(), kind: TrackKind::Layout,
            visible: true, muted: false, locked: false, solo: false,
            unsupported: Default::default(),
            items: vec![Item {
                id: "zoom".into(), name: "Zoom".into(), start: Time::from_millis(200), end: Time::from_millis(1500),
                content: Content::LayoutZoom { zoom: Zoom::default() }, hidden: false, z_index: 0., unsupported: BTreeMap::new(),
            }],
        });
        project.save(&dir)?;
        let (_, rev) = Project::load_revision(&dir)?;
        let mut selected = Some("zoom".into());
        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();
        let op = Op::Patch { item: "zoom".into(), set: panels::LayoutField::Amount.patch("175")? };
        assert!(apply_project_edit(&mut project, &mut selected, &mut history, &mut future, &op)?);
        let value = |p: &Project| match p.tracks[0].items[0].content {
            Content::LayoutZoom { zoom } => (zoom.scale, p.tracks[0].items[0].start),
            _ => panic!("missing track zoom"),
        };
        assert!(restore_history(&mut project, &mut selected, &mut history, &mut future));
        assert_eq!(value(&project), (1.5, Time::from_millis(200)));
        assert!(restore_history(&mut project, &mut selected, &mut future, &mut history));
        let op = Op::Patch { item: "zoom".into(), set: panels::LayoutField::Start.patch("0.375")? };
        assert!(apply_project_edit(&mut project, &mut selected, &mut history, &mut future, &op)?);
        assert!(save_valid_project_if_revision(&project, &dir, &rev)?);
        assert_eq!(value(&Project::load(&dir)?), (1.75, Time::from_millis(375)));
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn editor_history_keeps_replacement_sound_on_the_picture_clock() -> Result<()> {
        use plastic_core::model::{Gain, MediaKind};
        use plastic_core::plan::audio_segments_with_solo;

        let mut p = project();
        let (mut selected, mut history, mut future) = (None, UndoSteps::default(), UndoSteps::default());
        let t = Time::from_millis;
        p.media.insert("media".into(), Media { name: "camera.mov".into(), path: "camera.mov".into(),
            kind: MediaKind::Video { width: 32, height: 32, duration: t(4000), has_audio: false } });
        p.media.insert("voice".into(), Media { name: "voice.wav".into(), path: "voice.wav".into(),
            kind: MediaKind::Audio { duration: t(4000) } });
        p.tracks[0].items[0].content = Content::Video {
            media: "media".into(),
            src_in: t(1000),
            audio: Some(Gain::UNITY),
            audio_source: Some("voice".into()),
            look: Look::default(),
            speed: Default::default(),
        };
        let spans = |p: &Project| {
            audio_segments_with_solo(p)
                .into_iter()
                .map(|a| {
                    assert_eq!(a.media, "voice");
                    (a.dst_start, a.dst_end, a.src_start)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(spans(&p), [(0, 96_000, 48_000)]);
        for (op, expected) in [
            (Op::Move { item: "clip".into(), start: t(1000), to_track: None }, vec![(48_000, 144_000, 48_000)]),
            (Op::Split { item: "clip".into(), at: t(2000) }, vec![(48_000, 96_000, 48_000), (96_000, 144_000, 96_000)]),
            (Op::TrimStart { item: "clip~2".into(), start: t(2500) }, vec![(48_000, 96_000, 48_000), (120_000, 144_000, 120_000)]),
            (Op::RippleDelete { ranges: vec![(t(0), t(1500))] }, vec![(0, 24_000, 72_000), (48_000, 72_000, 120_000)]),
        ] {
            assert!(apply_project_edit(&mut p, &mut selected, &mut history, &mut future, &op)?);
            assert_eq!(spans(&p), expected);
        }
        assert!(restore_history(&mut p, &mut selected, &mut history, &mut future));
        assert_eq!(spans(&p), [(48_000, 96_000, 48_000), (120_000, 144_000, 120_000)]);
        assert!(restore_history(&mut p, &mut selected, &mut future, &mut history));
        assert_eq!(spans(&p), [(0, 24_000, 72_000), (48_000, 72_000, 120_000)]);
        Ok(())
    }

    #[test]
    fn undoing_a_split_restores_the_selected_item_and_redo_restores_the_right_half() {
        let mut project = project();
        let mut selected = Some("clip".to_owned());
        let mut history = UndoSteps::of(HistoryState {
            project: project.clone(),
            selected: selected.clone(),
        });
        let mut future = UndoSteps::default();
        selected = ops::apply(
            &mut project,
            &Op::Split {
                item: "clip".into(),
                at: Time::from_millis(1000),
            },
        )
        .unwrap();
        assert_eq!(selected.as_deref(), Some("clip~2"));

        restore_history(&mut project, &mut selected, &mut history, &mut future);
        assert_eq!(selected.as_deref(), Some("clip"));
        assert_eq!(project.tracks[0].items.len(), 1);

        restore_history(&mut project, &mut selected, &mut future, &mut history);
        assert_eq!(selected.as_deref(), Some("clip~2"));
        assert_eq!(project.tracks[0].items.len(), 2);
    }

    #[test]
    fn undoing_a_delete_restores_the_deleted_selection() {
        let mut project = project();
        let mut selected = Some("clip".to_owned());
        let mut history = UndoSteps::of(HistoryState {
            project: project.clone(),
            selected: selected.clone(),
        });
        let mut future = UndoSteps::default();
        let delete = delete_op(&selected).unwrap();
        assert_eq!(selected.as_deref(), Some("clip"));
        selected = ops::apply(&mut project, &delete).unwrap();
        assert_eq!(selected, None);
        assert!(project.tracks[0].items.is_empty());

        restore_history(&mut project, &mut selected, &mut history, &mut future);
        assert_eq!(selected.as_deref(), Some("clip"));
        assert_eq!(project.tracks[0].items.len(), 1);
    }

    #[test]
    fn undo_and_redo_do_not_change_items_on_a_locked_track() {
        let mut project = project();
        let mut selected = Some("clip".to_owned());
        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();
        let move_op = Op::Move {
            item: "clip".into(),
            start: Time::from_millis(500),
            to_track: None,
        };
        apply_project_edit(
            &mut project,
            &mut selected,
            &mut history,
            &mut future,
            &move_op,
        )
        .unwrap();
        ops::apply(
            &mut project,
            &Op::SetTrack {
                track: "video".into(),
                name: None,
                muted: None,
                solo: None,
                visible: None,
                locked: Some(true),
                index: None,
            },
        )
        .unwrap();
        let moved = project.clone();

        restore_history(&mut project, &mut selected, &mut history, &mut future);
        assert_eq!(project, moved, "undo must respect the current track lock");
        assert_eq!(history.len(), 1, "a rejected undo remains available");

        ops::apply(
            &mut project,
            &Op::SetTrack {
                track: "video".into(),
                name: None,
                muted: None,
                solo: None,
                visible: None,
                locked: Some(false),
                index: None,
            },
        )
        .unwrap();
        restore_history(&mut project, &mut selected, &mut history, &mut future);
        assert_eq!(project.tracks[0].items[0].start, Time::ZERO);
        ops::apply(
            &mut project,
            &Op::SetTrack {
                track: "video".into(),
                name: None,
                muted: None,
                solo: None,
                visible: None,
                locked: Some(true),
                index: None,
            },
        )
        .unwrap();
        let locked_undone = project.clone();
        restore_history(&mut project, &mut selected, &mut future, &mut history);
        assert_eq!(project, locked_undone, "redo must respect the current track lock");
        assert_eq!(future.len(), 1, "a rejected redo remains available");
    }

    #[test]
    fn locked_graphics_block_history_changes_to_their_shared_source_and_assets() {
        use plastic_core::model::{AssetRef, MatteRef, MediaKind};

        let mut project = project();
        project.tracks[0].locked = true;
        let look = plastic_core::model::Look {
            matte: Some(MatteRef {
                media: "matte".into(),
                first: Time::ZERO,
                invert: false,
            }),
            ..Default::default()
        };
        project.tracks[0].items[0].content = plastic_core::model::Content::Code {
            media: "graphic".into(),
            src_in: Time::ZERO,
            look,
        };
        project.media.insert(
            "graphic".into(),
            Media {
                name: "Graphic".into(),
                path: "graphic.tsx".into(),
                kind: MediaKind::Code {
                    source: "export default () => null".into(),
                    width: 1920,
                    height: 1080,
                    assets: [("bg".into(), AssetRef::new("asset", 0.0, false))]
                        .into_iter()
                        .collect(),
                },
            },
        );
        project.media.insert(
            "asset".into(),
            Media {
                name: "Asset".into(),
                path: "asset.png".into(),
                kind: MediaKind::Image {
                    width: 320,
                    height: 180,
                },
            },
        );
        project.media.insert(
            "matte".into(),
            Media {
                name: "Matte".into(),
                path: "matte.mov".into(),
                kind: MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        let mut selected = Some("clip".to_owned());
        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();

        let mut changed_source = project.clone();
        let MediaKind::Code { source, .. } = &mut changed_source.media.get_mut("graphic").unwrap().kind else {
            unreachable!();
        };
        *source = "export default () => <div />".into();
        future.push(HistoryState {
            project: changed_source,
            selected: selected.clone(),
        });
        assert!(!restore_history(
            &mut project,
            &mut selected,
            &mut future,
            &mut history,
        ));
        assert_eq!(future.len(), 1);

        let mut changed_asset = project.clone();
        changed_asset.media.get_mut("asset").unwrap().path = "other.png".into();
        future = UndoSteps::of(HistoryState { project: changed_asset, selected: selected.clone() });
        assert!(!restore_history(
            &mut project,
            &mut selected,
            &mut future,
            &mut history,
        ));
        assert_eq!(future.len(), 1);

        let mut changed_matte = project.clone();
        changed_matte.media.get_mut("matte").unwrap().path = "other-matte.mov".into();
        future = UndoSteps::of(HistoryState { project: changed_matte, selected: selected.clone() });
        assert!(!restore_history(
            &mut project,
            &mut selected,
            &mut future,
            &mut history,
        ));
        assert_eq!(future.len(), 1);
    }

    #[test]
    fn blocked_conflicts_offer_take_theirs_without_claiming_keep_ours_is_safe() {
        let (blocked, can_keep_blocked) = conflict_presentation(2, true);
        assert!(blocked.contains("⌘R takes theirs"));
        assert!(blocked.contains("discards local edits"));
        assert!(!blocked.contains("⇧⌘S"));
        assert!(!can_keep_blocked);

        let (ordinary, can_keep_ordinary) = conflict_presentation(1, false);
        assert!(ordinary.contains("⌘R takes theirs"));
        assert!(ordinary.contains("⇧⌘S keeps yours"));
        assert!(ordinary.contains("your other edits stay"));
        assert!(can_keep_ordinary);
    }

    #[test]
    fn take_theirs_replaces_only_conflicting_items() {
        use plastic_core::model::{Marker, MediaKind};
        let mut base = project();
        base.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        for id in ["mine", "theirs"] {
            let mut item = base.tracks[0].items[0].clone();
            item.id = id.into();
            base.tracks[0].items.push(item);
        }
        let mut ours = base.clone();
        ours.tracks[0].items[0].name = "Our clip".into();
        ours.tracks[0].items[1].name = "Only ours".into();
        ours.markers.push(Marker { id: "m".into(), at: Time::ZERO, name: "Ours".into() });
        let mut theirs = base.clone();
        theirs.tracks[0].items[0].name = "Their clip".into();
        theirs.tracks[0].items[2].name = "Only theirs".into();
        theirs.name = "Their project".into();
        let merged = plastic_core::merge::merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, vec!["clip"]);

        let taken = take_theirs_merge(&base, &ours, &theirs).unwrap();
        let names: Vec<_> = taken.tracks[0].items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Their clip", "Only ours", "Only theirs"]);
        assert_eq!(taken.markers, ours.markers);
        assert_eq!(taken.name, "Their project");
        // Keeping ours is the mirror image: only the conflicting item differs.
        let kept = merge_for_save(&base, &ours, &theirs, true).unwrap();
        let mut expected = kept.clone();
        expected.tracks[0].items[0].name = "Their clip".into();
        assert_eq!(taken, expected);

        // A blocked merge cannot be resolved per item.
        let mut invalid = theirs.clone();
        invalid.tracks[0].items[2].start = Time::from_millis(3000);
        assert!(plastic_core::merge::merge(&base, &invalid, &ours).blocked);
        assert_eq!(take_theirs_merge(&base, &ours, &invalid), None);
    }

    #[test]
    fn stale_guarded_save_preserves_project_and_undo_redo_history() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-preview-stale-transaction-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut base = project();
        base.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: plastic_core::model::MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        base.save(&dir).unwrap();
        let expected = plastic_core::merge::revision(&std::fs::read(dir.join("project.json")).unwrap());
        let mut project = base.clone();
        project.name = "Local".into();
        let local_before = project.clone();
        let candidate = project.clone();
        let saved = base.clone();
        let history = [HistoryState {
            project: base.clone(),
            selected: Some("clip".into()),
        }];
        let history_before = history[0].project.clone();
        let future = [HistoryState {
            project: project.clone(),
            selected: Some("clip".into()),
        }];
        let future_before = future[0].project.clone();
        let mut theirs = base.clone();
        theirs.name = "External".into();
        theirs.save(&dir).unwrap();

        let error = save_valid_project_if_revision(&candidate, &dir, &expected).unwrap_err();
        assert!(is_stale_save(&error));
        assert_eq!(project, local_before);
        assert_eq!(saved, base);
        assert_eq!(history[0].project, history_before);
        assert_eq!(future[0].project, future_before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn editor_timeline_save_invalidates_legacy_timeline_time_transcript() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-preview-transcript-edit-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut base = project();
        base.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: plastic_core::model::MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(4000),
                    has_audio: false,
                },
            },
        );
        base.save(&dir).unwrap();
        let transcript = br#"[{"text":"hello","start":0.1,"end":0.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();
        let (loaded, expected) = plastic_core::model::Project::load_revision(&dir).unwrap();
        let mut moved = loaded.clone();
        moved.tracks[0].items[0].start = Time::from_millis(500);
        moved.tracks[0].items[0].end = Time::from_millis(2500);

        save_valid_project_if_revision(&moved, &dir, &expected).unwrap();

        assert!(
            !dir.join("transcript.json").exists(),
            "the editor must not leave timeline-timestamped words at old times"
        );
        let (saved, _) = plastic_core::model::Project::load_revision(&dir).unwrap();
        assert_eq!(saved.tracks[0].items[0].start, Time::from_millis(500));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_op_editor_save_preserves_noncanonical_read_revision() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-preview-noncanonical-save-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = project();
        project.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: plastic_core::model::MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        let file = plastic_core::model::ProjectFile::new(project.clone());
        let original = serde_json::to_vec(&file).unwrap();
        std::fs::write(dir.join("project.json"), &original).unwrap();
        let (mut app, loaded) = app::AppFiles::open(&dir).unwrap();
        let original_revision = app.revision.clone();

        let written = save_valid_project_if_revision(&loaded, &dir, &original_revision).unwrap();
        assert!(!written, "a semantically unchanged project should not be rewritten");
        acknowledge_saved_project(&mut app, &loaded, written).unwrap();
        assert_eq!(app.revision, original_revision);
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), original);

        project.name = "Canonical write".into();
        assert!(save_valid_project_if_revision(&project, &dir, &original_revision).unwrap());
        acknowledge_saved_project(&mut app, &project, true).unwrap();
        let actual = std::fs::read(dir.join("project.json")).unwrap();
        assert_eq!(app.revision, plastic_core::merge::revision(&actual));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_a_dirty_current_project_persists_and_resubmits_the_saved_preview() -> Result<()> {
        let scratch = PreviewCache::new(true)?;
        let dir = &scratch.path;
        let mut saved = project();
        saved.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        saved.save(dir)?;
        let (loaded, mut expected) = Project::load_revision(dir)?;
        let mut no_matte_draft = loaded.clone();
        no_matte_draft.name = "Saved without a matte".into();
        assert!(save_and_retry_saved_preview(&no_matte_draft, true, dir, &expected, |_| {
            panic!("a project without missing mattes must not reset picture playback")
        })?);
        let (loaded, revision) = Project::load_revision(dir)?;
        expected = revision;
        let draft = plastic_core::tsx::apply(None, &loaded, r#"
            <timeline>
              <track id="titles" kind="caption">
                <caption id="title" start={0} end={0.5} captionText="Opening"
                  captionComposition={{mode:"behind-subject",fallback:"front"}} />
              </track>
              <track id="footage"><clip id="clip" src="media" start={0} end={2} /></track>
            </timeline>
        "#, dir, false)?.project;
        assert_eq!(plastic_core::matte::unprepared_behind_subject(&draft), ["title"]);
        let (projects, submitted) = channel::<Arc<Project>>();

        let written = save_and_retry_saved_preview(&draft, true, dir, &expected, |project| {
            assert_eq!(
                Project::load(dir).unwrap(),
                *project,
                "the saved project must reach the renderer only after it is on disk"
            );
            projects.send(project).unwrap();
        })?;

        assert!(written, "saving the dirty draft must persist it");
        let (on_disk, _) = Project::load_revision(dir)?;
        assert_eq!(on_disk, draft);
        let submitted_project = submitted.try_recv()?;
        assert_eq!(*submitted_project, on_disk);
        let (_, current_revision) = Project::load_revision(dir)?;
        assert!(!save_and_retry_saved_preview(
            &draft,
            true,
            dir,
            &current_revision,
            |_| panic!("a no-op save must not reset picture playback")
        )?);
        assert!(
            save_and_retry_saved_preview(&draft, true, dir, &expected, |_| {
                panic!("a stale save must not reset picture playback")
            })
            .is_err()
        );
        assert!(submitted.try_recv().is_err(), "save submits exactly one preview project");
        Ok(())
    }

    #[test]
    fn a_write_after_the_editor_read_makes_its_save_stale_not_lost() {
        let dir =
            std::env::temp_dir().join(format!("plastic-preview-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut ours = project();
        ours.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: plastic_core::model::MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        ours.save(&dir).unwrap();
        let read = plastic_core::merge::revision(&std::fs::read(dir.join("project.json")).unwrap());
        let mut theirs = ours.clone();
        theirs.name = "written by an agent".into();
        theirs.save(&dir).unwrap();
        let err = plastic_core::history::save_with_history_if_revision(
            &ours,
            &dir,
            "editor save",
            Some(&read),
        )
        .unwrap_err();
        assert!(is_stale_save(&err), "{err:#}");
        assert!(
            String::from_utf8_lossy(&std::fs::read(dir.join("project.json")).unwrap())
                .contains("written by an agent"),
            "the agent's write survived"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeping_ours_refuses_an_invalid_merge_without_replacing_the_disk_project() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-preview-invalid-merge-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut base = project();
        base.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: plastic_core::model::MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        assert!(base.problems().is_empty());
        base.save(&dir).unwrap();
        let original = std::fs::read(dir.join("project.json")).unwrap();
        let expected = plastic_core::merge::revision(&original);
        let mut ours = base.clone();
        ours.canvas.fps = 0;
        let mut theirs = base.clone();
        theirs.name = "External edit".into();
        let merged = plastic_core::merge::merge(&base, &ours, &theirs);
        assert!(
            merged.blocked,
            "the merge containing an invalid project must be marked blocked"
        );

        let error = merge_for_save(&base, &ours, &theirs, true).unwrap_err();
        assert!(error.to_string().contains("merge is blocked"));
        assert!(save_valid_project_if_revision(&merged.project, &dir, &expected).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeping_ours_refuses_a_structurally_blocked_track_order() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-preview-blocked-order-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut base = project();
        base.media.insert(
            "media".into(),
            Media {
                name: "Media".into(),
                path: "clip.mp4".into(),
                kind: plastic_core::model::MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(2000),
                    has_audio: false,
                },
            },
        );
        base.tracks.push(Track {
            id: "second".into(),
            name: "Second".into(),
            kind: TrackKind::Audio,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            items: Vec::new(),
            unsupported: Default::default(),
        });
        base.tracks.push(Track {
            id: "third".into(),
            name: "Third".into(),
            kind: TrackKind::Caption,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            items: Vec::new(),
            unsupported: Default::default(),
        });
        base.save(&dir).unwrap();
        let original = std::fs::read(dir.join("project.json")).unwrap();
        let mut ours = base.clone();
        ours.tracks.swap(0, 1);
        let mut theirs = base.clone();
        theirs.tracks.swap(1, 2);

        let merged = plastic_core::merge::merge(&base, &ours, &theirs);
        assert!(merged.blocked);
        assert!(merge_for_save(&base, &ours, &theirs, true).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pending_inline_draft_requires_close_confirmation_even_before_project_is_dirty() {
        assert!(!close_confirmed(false, true));
        assert!(!close_confirmed(true, false));
        assert!(close_confirmed(false, false));
    }

    #[test]
    fn dirty_state_tracks_saved_content_across_edit_undo_redo_and_noop() {
        let mut project = project();
        let mut saved = project.clone();
        let mut selected = Some("clip".to_owned());
        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();
        let move_op = Op::Move {
            item: "clip".into(),
            start: Time::from_millis(500),
            to_track: None,
        };

        assert!(
            apply_project_edit(
                &mut project,
                &mut selected,
                &mut history,
                &mut future,
                &move_op
            )
            .unwrap()
        );
        assert!(project_is_dirty(&project, &saved));
        restore_history(&mut project, &mut selected, &mut history, &mut future);
        assert!(!project_is_dirty(&project, &saved));

        apply_project_edit(
            &mut project,
            &mut selected,
            &mut history,
            &mut future,
            &move_op,
        )
        .unwrap();
        saved = project.clone();
        restore_history(&mut project, &mut selected, &mut history, &mut future);
        assert!(project_is_dirty(&project, &saved));
        restore_history(&mut project, &mut selected, &mut future, &mut history);
        assert!(!project_is_dirty(&project, &saved));

        let count = history.len();
        let no_op = Op::Move {
            item: "clip".into(),
            start: project.tracks[0].items[0].start,
            to_track: None,
        };
        assert!(
            !apply_project_edit(
                &mut project,
                &mut selected,
                &mut history,
                &mut future,
                &no_op
            )
            .unwrap()
        );
        assert_eq!(history.len(), count);
        assert!(!project_is_dirty(&project, &saved));
    }

    #[test]
    fn audio_failure_can_be_retried_and_wall_clock_restarts_at_the_last_heard_frame() {
        let mut error = Some("device stopped".to_owned());
        reset_audio_error(&mut error);
        assert_eq!(error, None);

        let now = Instant::now();
        let mut playing = Some((now - Duration::from_secs(8), 0));
        reanchor_wall_clock(&mut playing, 120, now);
        assert_eq!(playing, Some((now, 120)));
        assert_eq!(playback_step(now, 120, now, 30, 1000), (120, true));
    }

    #[test]
    fn seek_dispatches_only_when_the_new_picture_is_not_cached() {
        let (tx, rx) = channel();
        let ahead = SharedAhead::default();
        let request = RenderRequest { frame: 60, generation: 3 };
        assert!(request_seek(&ahead, &tx, request, true));
        assert_eq!(rx.try_recv().ok(), Some(request));

        ahead.lock().unwrap().cache.insert(61, vec![61]);
        let cached = RenderRequest { frame: 61, generation: 4 };
        assert!(!request_seek(&ahead, &tx, cached, true));
        assert_eq!(ahead.lock().unwrap().hit(61), Some(vec![61]));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn empty_timeline_never_requests_a_frame() {
        assert!(!needs_render(0, false, false, true, u64::MAX, 0, false));
        assert!(!can_play(0, false, false));
        assert!(needs_render(1, false, false, true, u64::MAX, 0, false));
        assert!(!needs_render(1, false, false, false, 0, 0, false));
        assert!(!needs_render(1, false, false, true, u64::MAX, 0, true));
        assert!(!needs_render(1, true, false, true, u64::MAX, 0, false));
    }

    #[test]
    fn playback_uses_the_anchor_without_accumulating_tick_drift() {
        let anchor = Instant::now();
        let now = anchor + Duration::from_millis(1250);
        let expected = (130, true);
        assert_eq!(playback_step(anchor, 100, now, 24, 500), expected);
        assert_eq!(playback_step(anchor, 100, now, 24, 500), expected);
    }

    #[test]
    fn playback_stops_on_the_last_frame() {
        let anchor = Instant::now();
        assert_eq!(
            playback_step(anchor, 98, anchor + Duration::from_secs(1), 24, 100),
            (99, false)
        );
    }

    #[test]
    fn wall_clock_keeps_the_final_frame_interval_before_eof() {
        let anchor = Instant::now();
        assert_eq!(wall_playback_step(anchor, 99, anchor, 24, 100, PreviewRate::X1), (99, true));
        assert_eq!(wall_playback_step(anchor, 99, anchor + Duration::from_millis(42), 24, 100, PreviewRate::X1), (99, false));
        assert_eq!(wall_playback_step(anchor, 0, anchor, 24, 1, PreviewRate::X1), (0, true));
        assert_eq!(wall_playback_step(anchor, 0, anchor + Duration::from_millis(42), 24, 1, PreviewRate::X1), (0, false));
    }

    #[test]
    fn range_playback_wraps_or_stops_only_after_the_inclusive_end_interval() {
        let at = |frame, keep, total, range, stop, boundary| playback_boundary_step(frame, keep, total, range, stop, boundary);
        assert!(matches!(at(40, true, 100, Some((40, 40)), None, false), PlaybackBoundary::Continue { frame: 40, keep_playing: true }));
        assert!(matches!(at(40, true, 100, Some((40, 40)), None, true), PlaybackBoundary::Wrap(40)));
        assert!(matches!(at(50, true, 100, Some((40, 50)), None, false), PlaybackBoundary::Continue { frame: 50, keep_playing: true }));
        assert!(matches!(at(51, true, 100, Some((40, 50)), None, false), PlaybackBoundary::Wrap(40)));
        assert!(matches!(at(99, false, 100, Some((40, 99)), None, false), PlaybackBoundary::Wrap(40)));
        assert!(matches!(at(51, true, 100, Some((40, 50)), None, false), PlaybackBoundary::Wrap(40)),
            "a clock already beyond Out must wrap before audio startup");
        assert!(matches!(at(40, true, 100, None, None, false), PlaybackBoundary::Continue { frame: 40, keep_playing: true }));
        assert!(matches!(at(99, false, 100, None, None, false), PlaybackBoundary::Continue { frame: 99, keep_playing: false }));
        assert!(matches!(at(50, true, 100, None, Some(50), false), PlaybackBoundary::Continue { frame: 50, keep_playing: true }));
        assert!(matches!(at(50, true, 100, None, Some(50), true), PlaybackBoundary::Stop(50)));
        assert!(matches!(at(51, true, 100, None, Some(50), false), PlaybackBoundary::Stop(50)));
        assert!(matches!(at(99, false, 100, None, Some(99), false), PlaybackBoundary::Stop(99)));
    }

    #[test]
    fn audio_playback_runs_through_the_final_frame_interval() {
        assert_eq!(audio_playback_step(98, 100), (98, true));
        assert_eq!(audio_playback_step(99, 100), (99, true));
        assert_eq!(audio_playback_step(100, 100), (99, false));
    }

    #[test]
    fn seek_during_playback_reanchors_at_the_requested_frame() {
        let old_anchor = Instant::now();
        let now = old_anchor + Duration::from_secs(2);
        let (target, playing) = seek_playback(150, 200, Some((old_anchor, 20)), now);
        assert_eq!(target, 150);
        let Some((new_anchor, new_frame)) = playing else {
            panic!("playing seek should remain active")
        };
        assert_eq!(new_anchor, now);
        assert_eq!(new_frame, 150);
        assert_eq!(
            playback_step(new_anchor, new_frame, now, 30, 200),
            (150, true)
        );
    }

    #[test]
    fn render_error_survives_clock_advance_but_ignores_seek_stale_result() {
        let mut error = None;
        let mut playing = Some((Instant::now(), 10));
        let clock_anchor = Instant::now();
        let (clock_target, _) = playback_step(
            clock_anchor,
            10,
            clock_anchor + Duration::from_secs(1),
            30,
            100,
        );
        assert_ne!(clock_target, 10);
        apply_render_failure(
            &mut error,
            &mut playing,
            RenderFailure {
                frame: Some(10),
                generation: Some(4),
                message: "decode failed".to_owned(),
            },
            4,
        );
        assert_eq!(error, Some((Some(10), "decode failed".to_owned())));
        assert_eq!(playing, None);

        let mut stale_error = None;
        let mut stale_playing = Some((Instant::now(), 40));
        apply_render_failure(
            &mut stale_error,
            &mut stale_playing,
            RenderFailure {
                frame: Some(10),
                generation: Some(4),
                message: "stale failure".to_owned(),
            },
            5,
        );
        assert_eq!(stale_error, None);
        assert!(stale_playing.is_some());
        assert!(!rendered_is_current(4, 5));
        assert!(rendered_is_current(4, 4));
    }

    #[test]
    fn smoke_report_is_valid_json_with_nullable_frame_and_escaped_error() {
        assert_eq!(
            smoke_json(0, None, 0.0, Some("bad \"frame\"\n")),
            r#"{"smoke":true,"frames_rendered":0,"last_frame":null,"avg_render_ms":0.0,"error":"bad \"frame\"\n"}"#
        );
        assert_eq!(
            smoke_json(2, Some(11), 1.25, None),
            r#"{"smoke":true,"frames_rendered":2,"last_frame":11,"avg_render_ms":1.2,"error":null}"#
        );
        assert!(smoke_failed(2, false, false));
        assert!(!smoke_failed(0, false, false));
        assert!(smoke_failed(0, false, true));
    }

    #[test]
    fn accepts_only_supported_nonzero_frame_rates() {
        for fps in [24, 25, 30, 48, 50, 60] {
            assert!(validate_fps(fps).is_ok());
        }
        for fps in [0, 29] {
            assert!(validate_fps(fps).is_err());
        }
    }

    #[test]
    fn read_only_mailbox_blocks_mutation_and_keeps_inspection_commands() {
        for action in [app::EditorAction::AddTitle, app::EditorAction::Save,
            app::EditorAction::Undo, app::EditorAction::Redo,
            app::EditorAction::ActivateControl { control: "recovery_save".into() }]
        {
            assert!(read_only_command_blocked(&app::Command::EditorAction(action)));
        }
        assert!(read_only_key_is_close_or_discard("escape", false));
        assert!(read_only_key_is_close_or_discard("d", false));
        assert!(read_only_key_is_close_or_discard("q", true));
        assert!(!read_only_key_is_close_or_discard("q", false));
        for key in ["enter", "s", "z", "v", "delete", "tab"] {
            assert!(!read_only_key_is_close_or_discard(key, false), "{key} must be inert");
        }
        for command in [app::Command::Snapshot, app::Command::Reload,
            app::Command::Close, app::Command::DiscardClose, app::Command::EditorAction(app::EditorAction::Close)]
        {
            assert!(!read_only_command_blocked(&command));
        }
        assert!(read_only_command_blocked(&app::Command::Seek(0.5)));
        for command in [app::Command::Save, app::Command::KeepYours, app::Command::TakeTheirs] {
            assert!(read_only_command_blocked(&command));
        }
    }

    #[test]
    fn preserved_legacy_track_attributes_remain_editable() -> Result<()> {
        let mut project = project();
        project.tracks[0].unsupported.insert("bundleEffect".into(), json!({"preset":"legacy"}));
        project.tracks[0].items[0].unsupported.insert("legacyBundleAttr".into(), json!("preserve-me"));
        plastic_core::compat::check_project(&project)?;

        let mut selected = Some("clip".into());
        let (mut history, mut future) = (UndoSteps::default(), UndoSteps::default());
        let changed = apply_project_edit(&mut project, &mut selected, &mut history, &mut future,
            &Op::SetTrack { track: "video".into(), name: Some("Renamed".into()), visible: None,
                muted: None, locked: None, solo: None, index: None })?;
        assert!(changed);
        assert_eq!(project.tracks[0].name, "Renamed");
        assert_eq!(project.tracks[0].unsupported["bundleEffect"], json!({"preset":"legacy"}));
        assert_eq!(project.tracks[0].items[0].unsupported["legacyBundleAttr"], json!("preserve-me"));
        Ok(())
    }
}

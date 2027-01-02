//! Parallel segmented fast export pipeline (Track C).
//!
//! Pipeline stages:
//! 1. Immediately spawn audio mixing + LUFS/limiter mastering + single-pass AAC encode on a
//!    background thread (runs concurrently with code render & video encode -> ~0s critical path).
//! 2. Run pure-Node VDOM pre-pass + multi-browser GPU atlas pool (`run_fast_code_export`) for all
//!    code frames in the export range.
//! 3. Partition the output timeline into 1..=6 GOP-aligned segments with atomic resumable
//!    checkpoints under `<code_cache>/export_resume/<export_key>/`.
//! 4. Each segment worker runs on its own thread with its own HW video decoder (`VideoSource`),
//!    its own `SegmentCompositor` sharing ONE Metal `FastGpuShared` device, V1 occlusion culling,
//!    deterministic duplicate-frame skipping (`encode_dup`), and 1-frame deferred GPU readback.
//! 5. Single-pass segment + AAC stream-copy MP4 mux (`mux_segments_to_mp4`), staged next to the
//!    output so the publish rename never crosses volumes.

use crate::caption::CaptionPainter;
use crate::export::{
    AudioExportOptions, ExportAudioReport, ExportFeatureReport, ExportFeatures, ExportOptions,
    ExportStats, RasterFormat, RasterOptions, StabilizeCache, clip_for, decode_png_premultiplied,
    ensure_output_does_not_replace_project_input, require_no_placeholders, stabilized, stabilized_media, video_path,
};
use crate::fast_bridge::{
    self, FastAssetSpec, FastClipSpec, FastCodeExportPlan, FastCodeExportRequest, FastCodeFrame,
    FastFrameJob, FastH264Config, FastSegmentEncoder, FastSegmentInfo, MasteredAudio,
};
use crate::fast_gpu::{
    DecodedAtlas, FastFrameOps, FastGpuShared, FastRgbaOverlay, FastVideoHoleDraw, FastVideoLayer,
    SegmentCompositor,
};
use crate::text::{TextPaintOptions, TextPainter, TextRaster};
use anyhow::{Context, Result, bail, ensure};
use plastic_core::model::{BlendMode, Look, MediaKind, Project};
use plastic_core::motion;
use plastic_core::plan::{Source, audio_segments, frame_count, plan_at, plan_code_frame};
use plastic_core::stabilize::StabilizeModel;
use plastic_core::time::{FLICKS_PER_SEC, Time};
use plastic_media::cancel::Cancel;
use plastic_media::code::cache_dir;
use plastic_media::encode::Codec;
use plastic_media::video::{Nv12, VideoSource};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Standard phase list reported in export progress JSON events.
pub const EXPORT_PHASES: [&str; 5] = ["prepare", "code", "audio", "video", "mux"];

/// Returns whether the fast parallel segmented export pipeline can handle this export.
pub fn is_eligible(
    p: &Project,
    opts: &ExportOptions,
    raster: RasterOptions,
    features: &ExportFeatures,
    has_review_proxies: bool,
) -> bool {
    if std::env::var("PLASTIC_FAST_EXPORT").as_deref() == Ok("0") {
        return false;
    }
    if !fast_bridge::fast_h264_is_available() {
        return false;
    }
    if has_review_proxies
        || !matches!(raster.format, RasterFormat::Video)
        || raster.watermark
        // `mux_segments_to_mp4` always writes MP4, so .mov/.mkv targets stay on the legacy path.
        || opts.codec != Codec::H264
        || features.timecode.is_some()
        || features.watermark_image.is_some()
    {
        return false;
    }
    let (w, h) = opts.size.unwrap_or((p.canvas.width, p.canvas.height));
    if w == 0 || h == 0 || !w.is_multiple_of(2) || !h.is_multiple_of(2) {
        return false;
    }
    if plastic_core::layout::has_controls(p) || crate::source_mattes::has_mattes(p) {
        return false;
    }

    let mut has_code = false;
    let mut has_video = false;
    // (track index, item) of visible code items and of everything the compositor layers around them.
    let mut code_items: Vec<(usize, &plastic_core::model::Item)> = Vec::new();
    let mut other_items: Vec<(usize, &plastic_core::model::Item)> = Vec::new();
    for (ti, track) in p.tracks.iter().enumerate().filter(|(_, t)| t.visible) {
        for item in track.items.iter().filter(|i| !i.hidden) {
            match &item.content {
                plastic_core::model::Content::Shader(_)
                | plastic_core::model::Content::Adjustment { .. }
                | plastic_core::model::Content::LayoutSwitch { .. }
                | plastic_core::model::Content::LayoutZoom { .. } => {
                    return false;
                }
                plastic_core::model::Content::Code { media, look, .. } => {
                    has_code = true;
                    // The compositor draws code at full canvas size with no transform, opacity,
                    // crop, radius, fade or keyframes.
                    if item.behind_subject() || *look != Look::default() {
                        return false;
                    }
                    // Matted assets need the person cut out per frame; the fast path draws the raw media.
                    if !matches!(p.media.get(media).map(|m| &m.kind),
                        Some(MediaKind::Code { width, height, assets, .. })
                            if (*width, *height) == (w, h) && !assets.values().any(|a| a.matte()))
                    {
                        return false;
                    }
                    code_items.push((ti, item));
                }
                plastic_core::model::Content::Video { look, speed, .. } => {
                    has_video = true;
                    let retimed = (speed.rate - 1.0).abs() > 1e-6
                        || speed.reverse
                        || speed.ramp.is_some();
                    if retimed || has_complex_look(look) {
                        return false;
                    }
                    other_items.push((ti, item));
                }
                plastic_core::model::Content::Image { look, .. } => {
                    if has_complex_look(look) || look.color.sliders.is_some() {
                        return false;
                    }
                    other_items.push((ti, item));
                }
                plastic_core::model::Content::Caption { style, .. } => {
                    if item.behind_subject()
                        || crate::caption::is_editorial_preset(&style.preset)
                        || style.overrides.blend.is_some_and(|blend| blend != BlendMode::Normal)
                    {
                        return false;
                    }
                    other_items.push((ti, item));
                }
                plastic_core::model::Content::Text { look, .. } => {
                    if item.behind_subject() || has_complex_look(look) || look.color.sliders.is_some() {
                        return false;
                    }
                    other_items.push((ti, item));
                }
                plastic_core::model::Content::Audio { .. } => {}
            }
        }
    }
    if !code_layering_supported(&p.tracks, opts.fps.unwrap_or(p.canvas.fps), &code_items, &other_items) {
        return false;
    }
    // Tiny non-code/non-video exports (e.g. short audio-only clips) don't benefit from
    // multi-segment GPU/mux setup; keep them on the simple single-process path.
    let range = opts.frames.clone().unwrap_or_else(|| 0..frame_count(p));
    let total_frames = range.end.saturating_sub(range.start);
    if !has_code && !has_video && total_frames < 120 {
        return false;
    }
    if has_code && !fast_bridge::fast_code_export_available(&opts.repo_root) {
        return false;
    }
    true
}

/// The fast compositor paints, per frame: the videos below code, one code frame, the videos above it,
/// then images/texts/captions, and drops videos below an opaque code background and every image shown
/// with one. That matches the timeline only when at most one code item shows at a time, no image shows
/// with code, no text or caption sits below code, and no image, text or caption sits below a video.
fn code_layering_supported(
    tracks: &[plastic_core::model::Track],
    fps: u32,
    code: &[(usize, &plastic_core::model::Item)],
    others: &[(usize, &plastic_core::model::Item)],
) -> bool {
    use plastic_core::model::Content;
    // `plan_at` also shows an item on its end frame when nothing on its track starts there.
    let held_into = |(t, a): (usize, &plastic_core::model::Item), b: &plastic_core::model::Item| {
        a.end == b.start
            && Time::of_frame(a.end.frame_ceil(fps), fps) == a.end
            && plastic_core::plan::shows_at_end(&tracks[t], a)
    };
    let overlaps = |(ta, a): (usize, &plastic_core::model::Item), (tb, b): (usize, &plastic_core::model::Item)| {
        (a.start < b.end && b.start < a.end) || held_into((ta, a), b) || held_into((tb, b), a)
    };
    // Same order as `plastic_core::plan::layer_order`: z_index, then lower track index on top.
    let above = |(ta, a): (usize, &plastic_core::model::Item), (tb, b): (usize, &plastic_core::model::Item)| {
        a.z_index
            .total_cmp(&b.z_index)
            .then_with(|| {
                (std::cmp::Reverse(ta), a.start, a.end, &a.id).cmp(&(std::cmp::Reverse(tb), b.start, b.end, &b.id))
            })
            .is_gt()
    };
    // Videos are painted before everything but code, so nothing else may sit below one.
    let is_video = |item: &plastic_core::model::Item| matches!(item.content, Content::Video { .. });
    for &under in others.iter().filter(|(_, item)| !is_video(item)) {
        if others.iter().any(|&video| is_video(video.1) && overlaps(under, video) && above(video, under)) {
            return false;
        }
    }
    for (i, &(tc, c)) in code.iter().enumerate() {
        if code[i + 1..].iter().any(|&d| overlaps((tc, c), d)) {
            return false;
        }
        for &(to, o) in others.iter().filter(|&&o| overlaps((tc, c), o)) {
            let bad = match &o.content {
                Content::Image { .. } => true,
                Content::Text { .. } | Content::Caption { .. } => above((tc, c), (to, o)),
                _ => false,
            };
            if bad {
                return false;
            }
        }
    }
    true
}

/// Whether the fast compositor would draw `look` differently. It lists what that compositor supports, so
/// a setting added later falls back to the full compositor instead of silently missing from the export.
fn has_complex_look(look: &Look) -> bool {
    use plastic_core::model::{ColorWork, KeyProp};
    let supported = Look {
        transform: look.transform,
        anchor: look.anchor,
        auto_reframe: look.auto_reframe,
        crop: look.crop,
        radius_px: look.radius_px,
        opacity: look.opacity,
        nits: look.nits,
        color: ColorWork { sliders: look.color.sliders.clone(), ..Default::default() },
        // The shader has no perspective and no rolling-shutter correction.
        stabilize: look.stabilize.filter(|s| s.model == StabilizeModel::Similarity && s.rolling_shutter.is_none()),
        keyframes: look.keyframes.clone(),
        ..Look::default()
    };
    supported != *look
        || !look.keyframes.iter().all(|track| matches!(track.property,
            KeyProp::X | KeyProp::Y | KeyProp::Scale | KeyProp::Rotation | KeyProp::Opacity | KeyProp::BorderRadius))
}

/// Compositor slot of a code frame that Chrome rendered as one whole PNG.
const CODE_FALLBACK: &str = "code_fallback";

/// Per-segment on-demand atlas PNG decoder (zero duplicate CPU cache: decoded RGBA is uploaded
/// straight into `FastGpuShared`'s GPU LRU texture cache and then dropped).
struct AtlasStore {
    paths: Vec<PathBuf>,
    decode_us: AtomicU64,
}

impl AtlasStore {
    fn new(paths: Vec<PathBuf>) -> Self {
        Self {
            paths,
            decode_us: AtomicU64::new(0),
        }
    }

    fn decode_us(&self) -> u64 {
        self.decode_us.load(Ordering::Relaxed)
    }

    fn get(&self, atlas_id: u32) -> Result<Arc<DecodedAtlas>> {
        let path = self
            .paths
            .get(atlas_id as usize)
            .with_context(|| format!("unknown atlas_id {atlas_id}"))?;
        let t0 = Instant::now();
        let (width, height, rgba) = decode_png_premultiplied(path)
            .with_context(|| format!("decode atlas {atlas_id} ({})", path.display()))?;
        self.decode_us.fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
        Ok(Arc::new(DecodedAtlas { width, height, rgba }))
    }
}

/// Atomic cross-segment timing & skip-rate profile emitted as `export.fast_profile`.
#[derive(Default)]
struct FastExportProfile {
    decode_us: AtomicU64,
    atlas_decode_us: AtomicU64,
    gpu_us: AtomicU64,
    gpu_upload_us: AtomicU64,
    gpu_pass_us: AtomicU64,
    gpu_submit_us: AtomicU64,
    gpu_poll_us: AtomicU64,
    gpu_copy_us: AtomicU64,
    nv12_uploads: AtomicU64,
    rgba_uploads: AtomicU64,
    encode_us: AtomicU64,
    encoded_frames: AtomicU64,
    dups_skipped: AtomicU64,
}

/// Streaming work queue coordinating Chrome code rendering with memory-bounded video workers.
struct SegmentQueueState {
    pending: VecDeque<(usize, FastCodeExportPlan)>,
    active: usize,
    code_done: bool,
    closed: bool,
}

struct ActiveWorkerGuard<'a> {
    state: &'a Mutex<SegmentQueueState>,
    cv: &'a Condvar,
}

impl Drop for ActiveWorkerGuard<'_> {
    fn drop(&mut self) {
        let mut q = self.state.lock().unwrap_or_else(|e| e.into_inner());
        q.active = q.active.saturating_sub(1);
        self.cv.notify_all();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SegmentCheckpointMeta {
    seg_index: usize,
    start_frame: u64,
    end_frame: u64,
    frames: u64,
    seg_hash: String,
    extradata: Vec<u8>,
}

/// Bump when segment checkpoint contents change meaning, so older checkpoints are never reused.
const FAST_EXPORT_SCHEMA: u32 = 4;

/// Computes a stable content key for resumable segment checkpoints. It covers the project, every
/// referenced media file's and motion analysis's `(path, len, mtime)`, the build version and the
/// checkpoint schema.
fn compute_export_key(
    p: &Project,
    dir: &Path,
    range: &std::ops::Range<u64>,
    opts: &ExportOptions,
    audio: AudioExportOptions,
    exact_code: bool,
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
    hasher.update(&FAST_EXPORT_SCHEMA.to_le_bytes());
    // Approximate mode skips sub-pixel duplicates, so its segments differ from exact ones.
    hasher.update(&[u8::from(exact_code)]);
    if let Ok(json) = serde_json::to_vec(p) {
        hasher.update(&json);
    }
    let motion = stabilized_media(p).into_iter().collect::<std::collections::BTreeSet<_>>().into_iter()
        .filter_map(|id| plastic_media::stabilize::cache_file(dir, &p.media_path(dir, &id)?).ok());
    for path in p.media.keys().filter_map(|id| p.media_path(dir, id)).chain(motion) {
        hasher.update(path.as_os_str().as_encoded_bytes());
        if let Ok(meta) = std::fs::metadata(&path) {
            hasher.update(&meta.len().to_le_bytes());
            let mtime_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            hasher.update(&mtime_ns.to_le_bytes());
        }
    }
    hasher.update(&range.start.to_le_bytes());
    hasher.update(&range.end.to_le_bytes());
    hasher.update(&opts.bitrate_mbps.to_le_bytes());
    if let Ok(c) = serde_json::to_vec(&opts.codec) {
        hasher.update(&c);
    }
    if let Some(lufs) = audio.target_lufs {
        hasher.update(&lufs.to_le_bytes());
    }
    if let Some(tp) = audio.limiter_ceiling_dbtp {
        hasher.update(&tp.to_le_bytes());
    }
    hasher.finalize().to_hex()[..24].to_string()
}

/// Masters the audio, and again with a lower limiter when AAC encoding pushed a peak over `ceiling`.
/// Without this, one loud peak discarded every finished video frame and started the slow export.
fn master_under_ceiling<M>(
    ceiling: Option<f64>,
    mut master: impl FnMut(Option<f64>) -> Result<(M, Option<plastic_media::loudness::Loudness>)>,
) -> Result<(M, Option<plastic_media::loudness::Loudness>)> {
    // Matches `master_pcm_in_memory`'s accepted `-20..=0` dBTP ceiling range.
    const MIN_LIMITER_CEILING_DBTP: f64 = -20.0;
    let mut limiter = ceiling;
    for _ in 0..3 {
        let done = master(limiter)?;
        let (Some(ceiling), Some(measured)) = (ceiling, &done.1) else { return Ok(done) };
        if !measured.true_peak_dbtp.is_finite()
            || crate::export::within_true_peak_ceiling(measured.true_peak_dbtp, ceiling)
        {
            return Ok(done);
        }
        let next = limiter.map(|limit| {
            (limit - (measured.true_peak_dbtp - ceiling) - 0.3).max(MIN_LIMITER_CEILING_DBTP)
        });
        if next == limiter {
            return Ok(done);
        }
        limiter = next;
    }
    master(limiter)
}

/// Removes abandoned checkpoint dirs under `root`: anything older than 24 hours, and all but the
/// 3 newest of the rest. `active` and dirs a running export holds are never touched.
fn prune_resume_dirs(root: &Path, active: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut dirs: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|path| path.as_path() != active && path.is_dir() && !resume_dir_in_use(path))
        .map(|path| {
            let modified = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (modified, path)
        })
        .collect();
    dirs.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    let now = std::time::SystemTime::now();
    for (i, (modified, path)) in dirs.iter().enumerate() {
        let stale = now.duration_since(*modified).is_ok_and(|age| age > Duration::from_secs(24 * 3600));
        if stale || i >= 3 {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

const RESUME_LOCK: &str = "export.lock";

/// Holds `dir` for one export, so a concurrent export with the same key cannot overwrite its
/// segment files and `prune_resume_dirs` in another process leaves it alone.
fn lock_resume_dir(dir: &Path) -> Result<std::fs::File> {
    let file = std::fs::File::create(dir.join(RESUME_LOCK))
        .with_context(|| format!("create {}", dir.join(RESUME_LOCK).display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => bail!("another export with the same settings is using {}", dir.display()),
        Err(std::fs::TryLockError::Error(e)) => Err(e).context("lock export resume dir"),
    }
}

fn resume_dir_in_use(dir: &Path) -> bool {
    std::fs::File::open(dir.join(RESUME_LOCK))
        .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// Partition `range` into `1..=6` GOP-aligned segments (6 for long timelines: one overlap worker
/// while Chrome runs, then 6 workers with 3 x264 threads each).
fn partition_segments(range: &std::ops::Range<u64>, fps: u32) -> Vec<std::ops::Range<u64>> {
    let total = range.end - range.start;
    let gop = u64::from(fps) * 2;
    let target_segs = if total >= 1200 {
        6usize
    } else if total >= gop * 2 {
        (total / gop).clamp(1, 6) as usize
    } else {
        1usize
    };
    let total_gops = total.div_ceil(gop);
    let n_segs = target_segs.min(total_gops.max(1) as usize);
    let mut segs = Vec::with_capacity(n_segs);
    let mut cur = range.start;
    for i in 0..n_segs {
        let gops = (total_gops / n_segs as u64) + u64::from((i as u64) < (total_gops % n_segs as u64));
        let end = (cur + gops * gop).min(range.end);
        if cur < end {
            segs.push(cur..end);
        }
        cur = end;
    }
    if segs.is_empty() && range.start < range.end {
        segs.push(range.clone());
    }
    segs
}

/// Runs the fast parallel segmented export pipeline end-to-end.
pub fn run_fast_export(
    p: &Project,
    dir: &Path,
    opts: &ExportOptions,
    features: ExportFeatures,
    progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<ExportFeatureReport> {
    run_fast_export_with_source_fps(p, p.canvas.fps, p.canvas.height, dir, opts, features, progress)
}

/// Runs the fast pipeline knowing the authored `source_fps` and `project_height` from before any
/// `--fps` / `--size` override was applied to `p.canvas`.
pub fn run_fast_export_with_source_fps(
    p: &Project,
    source_fps: u32,
    project_height: u32,
    dir: &Path,
    opts: &ExportOptions,
    features: ExportFeatures,
    progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<ExportFeatureReport> {
    run_fast_export_in(p, source_fps, project_height, dir, opts, features, &cache_dir(), progress)
        .map(|(report, _resumed)| report)
}

/// Returns the report and how many segments were reused from checkpoints.
#[allow(clippy::too_many_arguments)]
fn run_fast_export_in(
    p: &Project,
    source_fps: u32,
    project_height: u32,
    dir: &Path,
    outer_opts: &ExportOptions,
    features: ExportFeatures,
    code_cache: &Path,
    progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<(ExportFeatureReport, u64)> {
    // Internal failures cancel this private switch, not the caller's, so the caller can still fall
    // back to the legacy export. A forwarder thread below copies a user cancel into it.
    let owned_opts = ExportOptions {
        out: outer_opts.out.clone(),
        frames: outer_opts.frames.clone(),
        bitrate_mbps: outer_opts.bitrate_mbps,
        repo_root: outer_opts.repo_root.clone(),
        code_workers: outer_opts.code_workers,
        cancel: Cancel::new(),
        codec: outer_opts.codec,
        size: outer_opts.size,
        fps: outer_opts.fps,
    };
    let opts = &owned_opts;
    let fast_done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !fast_done.load(Ordering::SeqCst) {
                if outer_opts.cancel.is_cancelled() {
                    opts.cancel.cancel();
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        });
        let res = run_fast_export_inner(p, source_fps, project_height, dir, opts, features, code_cache, progress);
        fast_done.store(true, Ordering::SeqCst);
        // A cancel that lands after the publish leaves a finished file: report it as done.
        if res.is_err() && outer_opts.cancel.is_cancelled() {
            return Err(anyhow::Error::new(plastic_media::cancel::Cancelled));
        }
        res
    })
}

#[allow(clippy::too_many_arguments)]
fn run_fast_export_inner(
    p: &Project,
    source_fps: u32,
    project_height: u32,
    dir: &Path,
    opts: &ExportOptions,
    features: ExportFeatures,
    code_cache: &Path,
    progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<(ExportFeatureReport, u64)> {
    ensure_output_does_not_replace_project_input(p, dir, &opts.out)?;
    require_no_placeholders(p)?;

    let project_fps = source_fps;
    let mut resized = p.clone();
    if let Some((w, h)) = opts.size {
        ensure!(w >= 16 && h >= 16 && w.is_multiple_of(2) && h.is_multiple_of(2),
            "output size {w}x{h} must be even and at least 16x16");
        (resized.canvas.width, resized.canvas.height) = (w, h);
    }
    if let Some(fps) = opts.fps {
        ensure!([24, 25, 30, 50, 60].contains(&fps), "fps {fps} is not one of 24, 25, 30, 50, 60");
        resized.canvas.fps = fps;
    }
    let p = Arc::new(resized);
    let problems = p.problems();
    if !problems.is_empty() {
        bail!("project has problems:\n{}", problems.join("\n"));
    }

    let started = Instant::now();
    let total = frame_count(&p);
    let range = opts.frames.clone().unwrap_or(0..total);
    ensure!(total > 0, "cannot export an empty project");
    ensure!(range.start < range.end && range.end <= total,
        "frame range {}..{} must be nonempty and within 0..{total}", range.start, range.end);

    let (w, h, fps, sr) = (p.canvas.width, p.canvas.height, p.canvas.fps, p.canvas.sample_rate);
    let total_frames = range.end - range.start;
    let a = Time::of_frame(range.start, fps).sample_ceil(sr);
    let b = Time::of_frame(range.end, fps).sample_ceil(sr);
    let audio_samples = b - a;

    // Resumable checkpoint directory under `<code_cache>/export_resume/<export_key>/`.
    let exact_code = std::env::var("PLASTIC_CODE_EXACT").as_deref() != Ok("0");
    let export_key = compute_export_key(&p, dir, &range, opts, features.audio, exact_code);
    let resume_root = code_cache.join("export_resume");
    let resume_dir = resume_root.join(&export_key);
    prune_resume_dirs(&resume_root, &resume_dir);
    std::fs::create_dir_all(&resume_dir)
        .with_context(|| format!("create resume dir {}", resume_dir.display()))?;
    let _resume_lock = lock_resume_dir(&resume_dir)?;
    let m4a_path = resume_dir.join("mastered.m4a");

    // Partition segments and prepare the code request. Audio starts only after Chrome exits so its
    // ~310 MiB of PCM never stacks on Chrome's peak memory; it still overlaps the video phase.
    let seg_ranges = partition_segments(&range, fps);
    let n_segs = seg_ranges.len();
    let segment_bounds: Vec<[u64; 2]> = seg_ranges.iter().map(|r| [r.start, r.end]).collect();

    let code_stride: u64 = if exact_code {
        1
    } else if fps > project_fps && fps.is_multiple_of(project_fps) {
        u64::from(fps / project_fps)
    } else {
        1
    };

    let mut stabilize = StabilizeCache::new();
    let (code_req, code_frames_rendered, clip_video_assets) =
        prepare_fast_code_request(&p, dir, &range, &opts.cancel, segment_bounds, code_stride, project_fps, &mut stabilize)?;
    let stabilize = Mutex::new(stabilize);
    let clip_video_assets = Arc::new(clip_video_assets);

    let cores = std::thread::available_parallelism().map_or(8, usize::from);
    // Memory-bounded concurrency (< 4 GiB total): no video worker while Chrome runs (2x2 pages,
    // ~2.8 GiB); once Chrome exits, up to 4 workers sharing one Metal device with a 480 MiB atlas
    // cache. Measured on the 13-min bench: 6 workers peak at 4.8 GiB and run slower than 4.
    let max_after_code = std::env::var("PLASTIC_FAST_VIDEO_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(4)
        .clamp(1, n_segs.clamp(1, 12));
    let max_during_code = std::env::var("PLASTIC_FAST_OVERLAP_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0)
        .clamp(0, max_after_code);

    // x264 threads per worker: cores split across the post-Chrome worker count.
    let threads_per_seg = std::env::var("PLASTIC_FAST_X264_THREADS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or_else(|| (cores / max_after_code.max(1)).clamp(2, 4) as u32);
    let gpu_pool: Arc<[Mutex<Option<Arc<FastGpuShared>>>; 1]> = Arc::new([Mutex::new(None)]);
    let enc_cfg = FastH264Config {
        width: w,
        height: h,
        fps_num: fps,
        fps_den: 1,
        bitrate_mbps: opts.bitrate_mbps,
        threads: threads_per_seg,
        high_quality: true,
    };

    let completed_frames = Arc::new(AtomicU64::new(0));
    let resumed_segments = Arc::new(AtomicU64::new(0));
    let total_restarts = Arc::new(AtomicU64::new(0));
    let profile = Arc::new(FastExportProfile::default());
    let queue_state = Arc::new(Mutex::new(SegmentQueueState {
        pending: VecDeque::new(),
        active: 0,
        code_done: code_req.jobs.is_empty(),
        closed: false,
    }));
    let queue_cv = Arc::new(Condvar::new());

    // Stream each code segment into the video workers as soon as its atlases are ready.
    progress("code", 0, code_frames_rendered as u64);
    let code_started = Instant::now();
    let video_started = Mutex::new(None::<Instant>);

    type AudioOut = (MasteredAudio, Option<plastic_media::loudness::Loudness>);
    let (seg_results, (mastered_audio, measured_loudness)): (Vec<FastSegmentInfo>, AudioOut) =
        std::thread::scope(|scope| -> Result<(Vec<FastSegmentInfo>, AudioOut)> {
        let mut handles = Vec::with_capacity(max_after_code);
        for _ in 0..max_after_code {
            let p = p.clone();
            let dir = dir.to_path_buf();
            let gpu_pool = gpu_pool.clone();
            let clip_video_assets = clip_video_assets.clone();
            let enc_cfg = enc_cfg.clone();
            let resume_dir = resume_dir.clone();
            let cancel = opts.cancel.clone();
            let completed_frames = completed_frames.clone();
            let resumed_segments = resumed_segments.clone();
            let total_restarts = total_restarts.clone();
            let profile = profile.clone();
            let queue_state = queue_state.clone();
            let queue_cv = queue_cv.clone();
            let seg_ranges = &seg_ranges;
            let stabilize = &stabilize;

            handles.push(scope.spawn(move || -> Result<Vec<(usize, FastSegmentInfo)>> {
                let mut done_segs: Vec<(usize, FastSegmentInfo)> = Vec::new();
                loop {
                    let item = {
                        let mut q = queue_state.lock().unwrap();
                        loop {
                            if cancel.is_cancelled() {
                                return Ok(done_segs);
                            }
                            let limit = if q.code_done { max_after_code } else { max_during_code };
                            if q.active < limit && !q.pending.is_empty() {
                                let next = q.pending.pop_front().unwrap();
                                q.active += 1;
                                break Some(next);
                            }
                            if q.closed && q.pending.is_empty() {
                                break None;
                            }
                            q = queue_cv.wait(q).unwrap();
                        }
                    };
                    let Some((seg_idx, seg_plan)) = item else {
                        break;
                    };
                    let _active_guard = ActiveWorkerGuard {
                        state: &queue_state,
                        cv: &queue_cv,
                    };
                    let seg_gpu = {
                        let code_done_now = queue_state.lock().unwrap().code_done;
                        let mut slot = gpu_pool[0].lock().unwrap();
                        match &*slot {
                            Some(existing) => Ok(existing.clone()),
                            None => FastGpuShared::new().inspect(|created| {
                                created.set_atlas_cache_limit(if code_done_now {
                                    480 * 1024 * 1024
                                } else {
                                    160 * 1024 * 1024
                                });
                                *slot = Some(created.clone());
                            }),
                        }
                    };
                    let res = seg_gpu.and_then(|seg_gpu| {
                        let res = run_segment_worker(
                            seg_idx,
                            seg_ranges[seg_idx].clone(),
                            project_height,
                            code_stride,
                            &p,
                            &dir,
                            seg_gpu.clone(),
                            seg_plan,
                            &clip_video_assets,
                            stabilize,
                            &enc_cfg,
                            &resume_dir,
                            &cancel,
                            &completed_frames,
                            &resumed_segments,
                            &total_restarts,
                            &profile,
                        );
                        // Free this segment's atlas textures as soon as it finishes.
                        seg_gpu.evict_segment(seg_idx);
                        res
                    });
                    match res {
                        Ok(info) => done_segs.push((seg_idx, info)),
                        Err(e) => {
                            // Stops Chrome and the other workers promptly.
                            cancel.cancel();
                            {
                                let mut q = queue_state.lock().unwrap();
                                q.code_done = true;
                                q.closed = true;
                            }
                            queue_cv.notify_all();
                            return Err(e);
                        }
                    }
                }
                Ok(done_segs)
            }));
        }

        // Run streaming code render on the coordinator thread, dispatching each segment to video
        // workers the instant Chrome finishes that segment's atlases.
        let mut dispatched = vec![false; n_segs];
        let mut code_err: Option<anyhow::Error> = None;
        if !code_req.jobs.is_empty() {
            let mut last_emit = Instant::now();
            let stream_res = fast_bridge::run_fast_code_export_streaming(
                &opts.repo_root,
                code_cache,
                &code_req,
                opts.code_workers,
                &opts.cancel,
                &mut |done, total| {
                    let elapsed = code_started.elapsed().as_secs_f64();
                    let eta = if done > 0 && total > done && elapsed > 0.0 {
                        Some((total - done) as f64 / (done as f64 / elapsed))
                    } else {
                        Some(0.0)
                    };
                    if done == 0 || done >= total || last_emit.elapsed() >= Duration::from_millis(250) {
                        eprintln!(
                            "{}",
                            serde_json::json!({
                                "event": "export.code_prerender.progress",
                                "done": done,
                                "total": total,
                                "elapsed_seconds": elapsed,
                                "eta_seconds": eta,
                                "phases": EXPORT_PHASES,
                            })
                        );
                        progress("code", done as u64, total as u64);
                        last_emit = Instant::now();
                    }
                },
                &mut |seg_idx, seg_plan| {
                    if seg_idx < n_segs && !dispatched[seg_idx] {
                        dispatched[seg_idx] = true;
                        video_started.lock().unwrap().get_or_insert_with(Instant::now);
                        let mut q = queue_state.lock().unwrap();
                        q.pending.push_back((seg_idx, seg_plan));
                        queue_cv.notify_all();
                    }
                    Ok(())
                },
            );
            match stream_res {
                Ok(_summary) => {
                    progress("code", code_frames_rendered as u64, code_frames_rendered as u64);
                }
                Err(e) => {
                    opts.cancel.cancel();
                    code_err = Some(e);
                }
            }
        }

        // Chrome has exited (or no code jobs existed): start audio mastering, raise the atlas cache
        // to 480 MiB, enqueue segments without code and ramp to `max_after_code` workers.
        let audio_handle = {
            let p_aud = p.clone();
            let dir_aud = dir.to_path_buf();
            let m4a_out = m4a_path.clone();
            let cancel_aud = opts.cancel.clone();
            let audio_opts = features.audio;
            std::thread::spawn(move || -> Result<(MasteredAudio, Option<plastic_media::loudness::Loudness>)> {
                let segs = audio_segments(&p_aud);
                let lookup = |m: &str| p_aud.media_path(&dir_aud, m);
                master_under_ceiling(audio_opts.limiter_ceiling_dbtp, |limiter| {
                    let mastered = fast_bridge::mix_and_master_to_aac(
                        &segs,
                        &lookup,
                        a..b,
                        sr,
                        audio_opts.target_lufs,
                        limiter,
                        &m4a_out,
                        &cancel_aud,
                    )?;
                    // Measure the encoded AAC with ffmpeg's EBU R128 meter, as the legacy export does;
                    // the mux stream-copies these exact packets. Runs while video still encodes.
                    let measured = if audio_opts.enabled() {
                        Some(plastic_media::loudness::loudness(&m4a_out, None)?)
                    } else {
                        None
                    };
                    Ok((mastered, measured))
                })
            })
        };
        for slot in gpu_pool.iter() {
            if let Some(g) = &*slot.lock().unwrap() {
                g.set_atlas_cache_limit(480 * 1024 * 1024);
            }
        }
        {
            if code_err.is_none() {
                video_started.lock().unwrap().get_or_insert_with(Instant::now);
            }
            let mut q = queue_state.lock().unwrap();
            if code_err.is_none() {
                for (seg_idx, was_sent) in dispatched.iter().enumerate() {
                    if !*was_sent {
                        q.pending.push_back((seg_idx, FastCodeExportPlan::default()));
                    }
                }
            }
            q.code_done = true;
            q.closed = true;
            queue_cv.notify_all();
        }

        let video_t0 = video_started.lock().unwrap().unwrap_or_else(Instant::now);
        if code_err.is_none() {
            progress("video", completed_frames.load(Ordering::Relaxed).min(total_frames), total_frames);
            // Poll atomic frame counter to emit smooth progress + ETA while remaining workers finish.
            let mut last_reported = 0u64;
            let mut last_emit = Instant::now();
            while completed_frames.load(Ordering::Relaxed) < total_frames {
                if handles.iter().all(|h| h.is_finished()) {
                    break;
                }
                if opts.cancel.is_cancelled() {
                    break;
                }
                let done = completed_frames.load(Ordering::Relaxed).min(total_frames);
                if done > last_reported && last_emit.elapsed() >= Duration::from_millis(250) {
                    let elapsed = video_t0.elapsed().as_secs_f64();
                    let eta = if done > 0 && elapsed > 0.0 {
                        Some((total_frames - done) as f64 / (done as f64 / elapsed))
                    } else {
                        None
                    };
                    eprintln!(
                        "{}",
                        serde_json::json!({
                            "event": "export.video.progress",
                            "done": done,
                            "total": total_frames,
                            "elapsed_seconds": elapsed,
                            "eta_seconds": eta,
                            "phases": EXPORT_PHASES,
                        })
                    );
                    progress("video", done, total_frames);
                    last_reported = done;
                    last_emit = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }

        let mut indexed: Vec<(usize, FastSegmentInfo)> = Vec::with_capacity(n_segs);
        let mut first_err: Option<anyhow::Error> = None;
        for h in handles {
            match h
                .join()
                .map_err(|_| anyhow::anyhow!("segment worker panicked"))
                .and_then(|r| r)
            {
                Ok(mut segs) => indexed.append(&mut segs),
                Err(e) => {
                    opts.cancel.cancel();
                    if first_err
                        .as_ref()
                        .is_none_or(|prev| prev.is::<plastic_media::cancel::Cancelled>())
                    {
                        first_err = Some(e);
                    }
                }
            }
        }
        if let Some(e) = code_err
            && first_err
                .as_ref()
                .is_none_or(|prev| prev.is::<plastic_media::cancel::Cancelled>())
        {
            first_err = Some(e);
        }
        if let Some(err) = first_err {
            return Err(err);
        }
        indexed.sort_by_key(|(idx, _)| *idx);
        ensure!(
            indexed.len() == n_segs,
            "completed {} segments, expected {n_segs}",
            indexed.len()
        );
        let mastered_audio = audio_handle
            .join()
            .map_err(|_| anyhow::anyhow!("audio mastering thread panicked"))??;
        Ok((indexed.into_iter().map(|(_, info)| info).collect(), mastered_audio))
    })?;
    progress("video", total_frames, total_frames);
    progress("audio", audio_samples, audio_samples);

    let video_wall_ms = video_started
        .lock()
        .unwrap()
        .map_or(0, |t0| t0.elapsed().as_millis() as u64);
    let total_dups_skipped = profile.dups_skipped.load(Ordering::Relaxed);
    let total_encoded_frames = profile.encoded_frames.load(Ordering::Relaxed);
    eprintln!(
        "{}",
        serde_json::json!({
            "event": "export.fast_profile",
            "decode_ms": (profile.decode_us.load(Ordering::Relaxed) + 500) / 1000,
            "atlas_decode_ms": (profile.atlas_decode_us.load(Ordering::Relaxed) + 500) / 1000,
            "gpu_ms": (profile.gpu_us.load(Ordering::Relaxed) + 500) / 1000,
            "gpu_upload_ms": (profile.gpu_upload_us.load(Ordering::Relaxed) + 500) / 1000,
            "gpu_pass_ms": (profile.gpu_pass_us.load(Ordering::Relaxed) + 500) / 1000,
            "gpu_submit_ms": (profile.gpu_submit_us.load(Ordering::Relaxed) + 500) / 1000,
            "gpu_poll_ms": (profile.gpu_poll_us.load(Ordering::Relaxed) + 500) / 1000,
            "gpu_copy_ms": (profile.gpu_copy_us.load(Ordering::Relaxed) + 500) / 1000,
            "nv12_uploads": profile.nv12_uploads.load(Ordering::Relaxed),
            "rgba_uploads": profile.rgba_uploads.load(Ordering::Relaxed),
            "encode_ms": (profile.encode_us.load(Ordering::Relaxed) + 500) / 1000,
            "encoded_frames": total_encoded_frames,
            "dups_skipped": total_dups_skipped,
            "total_frames": total_frames,
            "video_wall_ms": video_wall_ms,
        })
    );

    // Verify the measured audio, mux next to the output, then publish with a same-volume rename.
    if let (Some(ceiling), Some(measured)) = (features.audio.limiter_ceiling_dbtp, &measured_loudness) {
        ensure!(
            crate::export::within_true_peak_ceiling(measured.true_peak_dbtp, ceiling),
            "encoded audio measured {:.1} dBTP, too close to or above the {:.1} dBTP ceiling to publish",
            measured.true_peak_dbtp,
            ceiling
        );
    }

    let staged_mp4 = crate::export::unique_sibling(&opts.out, "mp4");
    let _staged_guard = crate::export::TemporaryPath { path: staged_mp4.clone(), directory: false };
    fast_bridge::mux_segments_to_mp4(
        &seg_results,
        Some(&mastered_audio.m4a_path),
        &staged_mp4,
        w,
        h,
        fps,
        1,
    )?;

    opts.cancel.check()?;
    ensure_output_does_not_replace_project_input(&p, dir, &opts.out)?;
    std::fs::rename(&staged_mp4, &opts.out).context("publish fast export mp4")?;

    // Drop the finished checkpoints; the atlas cache stays for fast re-exports.
    let _ = std::fs::remove_dir_all(&resume_dir);

    let seconds = started.elapsed().as_secs_f64();
    eprintln!(
        "{}",
        serde_json::json!({
            "event": "export.fast_summary",
            "frames": total_frames,
            "segments": n_segs,
            "dups_skipped": total_dups_skipped,
            "decoder_restarts": total_restarts.load(Ordering::Relaxed),
            "seconds": seconds,
            "fps": total_frames as f64 / seconds.max(1e-6),
        })
    );

    let stats = ExportStats {
        frames: total_frames,
        code_frames_rendered,
        audio_peak: mastered_audio.peak,
        audio_over_unity: mastered_audio.over_unity,
        decoder_restarts: total_restarts.load(Ordering::Relaxed),
        seconds,
        fps: total_frames as f64 / seconds.max(1e-6),
    };
    let audio_report = measured_loudness.map(|loudness| {
        let target_met = features
            .audio
            .target_lufs
            .map(|target| (loudness.integrated_lufs - target).abs() <= 0.5);
        let limiter_met = features
            .audio
            .limiter_ceiling_dbtp
            .map(|ceiling| crate::export::within_true_peak_ceiling(loudness.true_peak_dbtp, ceiling));
        ExportAudioReport {
            loudness,
            gain_db: mastered_audio.gain_db,
            target_lufs: features.audio.target_lufs,
            target_met,
            limiter_ceiling_dbtp: features.audio.limiter_ceiling_dbtp,
            limiter_met,
        }
    });

    Ok((ExportFeatureReport { stats, audio: audio_report }, resumed_segments.load(Ordering::Relaxed)))
}

/// Video-asset binding metadata per code media id: `media_id -> asset_name -> (path, offset_secs, duration_secs, looping)`.
type ClipVideoAssetMap = HashMap<String, HashMap<String, (PathBuf, f64, f64, bool)>>;

#[allow(clippy::too_many_arguments)]
fn prepare_fast_code_request(
    p: &Project,
    dir: &Path,
    range: &std::ops::Range<u64>,
    cancel: &Cancel,
    segments: Vec<[u64; 2]>,
    code_stride: u64,
    project_fps: u32,
    stabilize: &mut StabilizeCache,
) -> Result<(FastCodeExportRequest, usize, ClipVideoAssetMap)> {
    let mut clip_indices: HashMap<String, usize> = HashMap::new();
    let mut clips: Vec<FastClipSpec> = Vec::new();
    let mut jobs: Vec<FastFrameJob> = Vec::new();
    let mut clip_video_assets: ClipVideoAssetMap = HashMap::new();
    let mut clip_primary_video: HashMap<String, (PathBuf, f64, f64, bool)> = HashMap::new();
    let mut video_pts_indices: HashMap<PathBuf, plastic_media::probe::PtsIndex> = HashMap::new();
    let mut total_code_frames = 0usize;

    // Collect segment boundaries so every segment starts/ends on an evaluated code frame.
    let is_seg_edge = |k: u64| -> bool {
        segments.iter().any(|&[s, e]| k == s || k + 1 == e)
    };

    let mut prev_media: Option<String> = None;
    let mut last_pushed_k: Option<u64> = None;
    let mut last_cam_idx: Option<i64> = None;
    let mut prev_frame_spec: Option<(u64, usize, f64)> = None;
    let mut videos_over_code: std::collections::HashSet<&str> = std::collections::HashSet::new();

    for k in range.clone() {
        cancel.check()?;
        let mut active_media: Option<String> = None;
        for layer in plan_code_frame(p, k) {
            if let Source::Code { media, at } = layer.source {
                total_code_frames += 1;
                active_media = Some(media.to_owned());
                let clip_idx = match clip_indices.get(media) {
                    Some(&idx) => idx,
                    None => {
                        let clip = clip_for(p, dir, media)?;
                        let mut assets = BTreeMap::new();
                        let mut vid_map = HashMap::new();
                        for (name, asset) in &clip.assets {
                            assets.insert(name.clone(), FastAssetSpec::from(asset));
                            if let Some(v) = &asset.video {
                                if !video_pts_indices.contains_key(&asset.path)
                                    && let Ok(pts_idx) = plastic_media::probe::pts_index_cached(&asset.path)
                                {
                                    video_pts_indices.insert(asset.path.clone(), pts_idx);
                                }
                                clip_primary_video
                                    .entry(media.to_owned())
                                    .or_insert((asset.path.clone(), v.offset, v.duration, v.looping));
                                vid_map.insert(name.clone(), (asset.path.clone(), v.offset, v.duration, v.looping));
                            }
                        }
                        if !vid_map.is_empty() {
                            clip_video_assets.insert(media.to_owned(), vid_map);
                        }
                        let idx = clips.len();
                        clips.push(FastClipSpec {
                            id: media.to_owned(),
                            source: clip.source.to_owned(),
                            assets,
                        });
                        clip_indices.insert(media.to_owned(), idx);
                        idx
                    }
                };
                let clip_changed = prev_media.as_deref() != Some(media);
                if clip_changed {
                    last_cam_idx = None;
                    // Ensure the final frame of the previous code clip was also evaluated.
                    if let Some((pk, pci, pt)) = prev_frame_spec
                        && last_pushed_k != Some(pk)
                    {
                        jobs.push(FastFrameJob { timeline_frame: pk, clip_idx: pci, time_secs: pt });
                    }
                }
                // Align strided code evaluation with the bound video's `PtsIndex::nearest()` frame
                // transitions so camera and code advance on the same output frame.
                let cam_tick_advanced = if code_stride > 1
                    && let Some((vpath, offset, duration, looping)) = clip_primary_video.get(media)
                {
                    let mut ms = *offset + at.secs();
                    if *looping && *duration > 0.0 {
                        ms = ms.rem_euclid(*duration);
                    }
                    let idx = if let Some(pts_idx) = video_pts_indices.get(vpath) {
                        let target_t = Time((ms * FLICKS_PER_SEC as f64).round() as i64);
                        pts_idx.nearest(target_t) as i64
                    } else {
                        (ms * f64::from(project_fps) + 0.5).floor() as i64
                    };
                    let changed = last_cam_idx != Some(idx);
                    if changed {
                        last_cam_idx = Some(idx);
                    }
                    Some(changed)
                } else {
                    None
                };
                let must_eval = code_stride <= 1
                    || clip_changed
                    || k + 1 == range.end
                    || is_seg_edge(k)
                    || strided_tick_due(cam_tick_advanced, k, range.start, last_pushed_k, code_stride);
                if must_eval {
                    jobs.push(FastFrameJob {
                        timeline_frame: k,
                        clip_idx,
                        time_secs: at.secs(),
                    });
                    last_pushed_k = Some(k);
                }
                prev_frame_spec = Some((k, clip_idx, at.secs()));
            } else if let Source::Video { media, at } = layer.source {
                if active_media.is_some() && videos_over_code.insert(media) {
                    // Always decoded, so report a missing file now and not after Chrome drew every graphic.
                    ensure!(video_path(p, dir, media, false).is_some_and(|path| path.is_file()), "the file of video {media} is missing");
                }
                // Loads the motion data once for all workers, and reports a missing analysis just as early.
                if let Some(settings) = layer.look.and_then(|look| look.stabilize) {
                    stabilized(stabilize, dir, p, media, settings, at)?;
                }
            }
        }
        if active_media.is_none() {
            last_cam_idx = None;
            if let Some((pk, pci, pt)) = prev_frame_spec.take()
                && last_pushed_k != Some(pk)
            {
                jobs.push(FastFrameJob { timeline_frame: pk, clip_idx: pci, time_secs: pt });
                last_pushed_k = Some(pk);
            }
        }
        prev_media = active_media;
    }

    let req = FastCodeExportRequest {
        width: p.canvas.width,
        height: p.canvas.height,
        fps: p.canvas.fps,
        clips,
        jobs,
        segments,
    };
    Ok((req, total_code_frames, clip_video_assets))
}

/// Whether a strided code evaluation is due at `k`. With a bound video it follows camera frame
/// changes, but never leaves a gap of `code_stride` or more frames: a 24/25 fps or VFR camera,
/// or a non-looping video past its end, stops advancing, and the compositor has no code frame
/// to reuse for a gap longer than the stride.
fn strided_tick_due(
    cam_changed: Option<bool>,
    k: u64,
    range_start: u64,
    last_pushed_k: Option<u64>,
    code_stride: u64,
) -> bool {
    match cam_changed {
        Some(changed) => changed || last_pushed_k.is_none_or(|last| k - last >= code_stride),
        None => (k - range_start).is_multiple_of(code_stride),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_segment_worker(
    seg_idx: usize,
    seg_range: std::ops::Range<u64>,
    project_height: u32,
    code_stride: u64,
    p: &Project,
    dir: &Path,
    shared_gpu: Arc<FastGpuShared>,
    code_plan: FastCodeExportPlan,
    clip_video_assets: &ClipVideoAssetMap,
    stabilize: &Mutex<StabilizeCache>,
    enc_cfg: &FastH264Config,
    resume_dir: &Path,
    cancel: &Cancel,
    completed_frames: &AtomicU64,
    resumed_segments: &AtomicU64,
    total_restarts: &AtomicU64,
    profile: &FastExportProfile,
) -> Result<FastSegmentInfo> {
    let seg_len = seg_range.end - seg_range.start;
    let seg_bin = resume_dir.join(format!("seg_{seg_idx:03}.bin"));
    let seg_meta = resume_dir.join(format!("seg_{seg_idx:03}.meta.json"));

    // Compute segment-specific hash (covering this slice's code state hashes + range) for safe resume.
    let seg_hash = {
        let mut h = blake3::Hasher::new();
        h.update(&seg_range.start.to_le_bytes());
        h.update(&seg_range.end.to_le_bytes());
        for k in seg_range.clone() {
            if let Some(cf) = code_plan.frames.get(&k) {
                h.update(&cf.state_hash.to_le_bytes());
            }
        }
        h.finalize().to_hex()[..16].to_string()
    };

    // Check resumable checkpoint: if segment already completed cleanly, skip straight to reuse.
    if seg_bin.is_file()
        && let Ok(bytes) = std::fs::read(&seg_meta)
        && let Ok(meta) = serde_json::from_slice::<SegmentCheckpointMeta>(&bytes)
        && meta.seg_index == seg_idx
        && meta.frames == seg_len
        && meta.seg_hash == seg_hash
    {
        completed_frames.fetch_add(seg_len, Ordering::Relaxed);
        resumed_segments.fetch_add(1, Ordering::Relaxed);
        return Ok(FastSegmentInfo {
            path: seg_bin,
            frames: meta.frames,
            extradata: meta.extradata,
        });
    }

    // Per-segment AtlasStore + global content-addressed atlas cache keys (shared across segments).
    let atlas_keys: Vec<u64> = code_plan
        .atlases
        .iter()
        .map(|path| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            path.hash(&mut h);
            h.finish()
        })
        .collect();
    let atlas_store = AtlasStore::new(code_plan.atlases);
    let code_frames = code_plan.frames;
    let exact_code = std::env::var("PLASTIC_CODE_EXACT").as_deref() != Ok("0");

    let tmp_bin = resume_dir.join(format!("seg_{seg_idx:03}.bin.tmp"));
    let _ = std::fs::remove_file(&tmp_bin);
    let mut encoder = FastSegmentEncoder::open(&tmp_bin, enc_cfg)?;
    let mut comp = SegmentCompositor::new_for_segment(shared_gpu, seg_idx, enc_cfg.width, enc_cfg.height)?;
    comp.set_atlas_keys(atlas_keys);

    // Segment-local decoders & lazy font painters (avoids loading system fontdb 6x when unused).
    let mut videos: HashMap<PathBuf, VideoSource> = HashMap::new();
    let mut images: HashMap<String, (u32, u32, Arc<Vec<u8>>)> = HashMap::new();
    let mut fallback_pngs: HashMap<PathBuf, (u32, u32, Arc<Vec<u8>>)> = HashMap::new();
    let mut captions: Option<CaptionPainter> = None;
    let mut texts: Option<TextPainter> = None;
    let mut text_cache: HashMap<String, Arc<TextRaster>> = HashMap::new();

    let (cw, ch, fps) = (p.canvas.width, p.canvas.height, p.canvas.fps);
    let design = ch as f32 / 1080.0;
    let gop = u64::from(fps) * 2;
    let y_len = (cw * ch) as usize;
    let nv12_len = y_len * 3 / 2;

    // Encode in this thread, fed by the ping-pong batched Metal compositor.
    let mut nv12_buf = vec![0u8; nv12_len];
    let mut prev_fingerprint: Option<u64> = None;
    let mut prev_media_fp: Option<u64> = None;
    let mut prev_rendered_cf: Option<FastCodeFrame> = None;
    let mut local_dups: u64 = 0;
    let mut local_encoded: u64 = 0;
    let mut local_decode_us: u64 = 0;
    let mut local_gpu_us: u64 = 0;
    let mut local_encode_us: u64 = 0;

    for k in seg_range.clone() {
        cancel.check()?;
        let t = Time::of_frame(k, fps);
        let plan = plan_at(p, t);
        let code_layer = plan.iter().position(|l| matches!(l.source, Source::Code { .. }));
        let code_frame_cow: Option<std::borrow::Cow<'_, FastCodeFrame>> = if code_layer.is_none() {
            None
        } else if let Some(cf) = code_frames.get(&k) {
            Some(std::borrow::Cow::Borrowed(cf))
        } else if code_stride > 1 {
            resolve_strided_code_frame(&code_frames, k, code_stride)
        } else {
            None
        };
        let code_frame: Option<&FastCodeFrame> = code_frame_cow.as_deref();
        let v1_occluded = code_frame.is_some_and(|cf| cf.opaque_bg.is_some());

        // 1. Collect the timeline videos (skipped under an opaque code background)
        struct ResolvedVideo {
            above_code: bool,
            slot_key: String,
            version: u64,
            width: u32,
            height: u32,
            nv12: Nv12,
            look: Look,
            sliders: Option<plastic_core::color::Sliders>,
            source_uv: Option<[[f32; 3]; 2]>,
        }
        let mut resolved_v1: Vec<ResolvedVideo> = Vec::new();
        for (n, layer) in plan.iter().enumerate() {
            let above_code = code_layer.is_some_and(|code| n > code);
            if v1_occluded && !above_code {
                continue;
            }
            if let Source::Video { media, at } = layer.source {
                let path = video_path(p, dir, media, false)
                    .with_context(|| format!("unknown video media {media}"))?;
                let t_dec = Instant::now();
                let src = match videos.get_mut(&path) {
                    Some(s) => s,
                    None => {
                        let opened = VideoSource::open_for_export(&path)?;
                        videos.entry(path.clone()).or_insert(opened)
                    }
                };
                let (src_idx, nv12) = src.frame_at_with_index(at)?;
                local_decode_us += t_dec.elapsed().as_micros() as u64;
                let base = layer.look.cloned().unwrap_or_default();
                let source_uv = base.stabilize
                    .map(|settings| stabilized(&mut stabilize.lock().unwrap(), dir, p, media, settings, at))
                    .transpose()?
                    .map(|sample| sample.uv);
                let anim = motion::animate(&base, layer.local);
                let mut look = base.clone();
                look.transform.x = anim.x;
                look.transform.y = anim.y;
                look.transform.scale = anim.scale;
                look.transform.rotation = anim.rotation;
                look.opacity = anim.opacity;
                look.radius_px = anim.radius;
                resolved_v1.push(ResolvedVideo {
                    above_code,
                    slot_key: format!("v1:{media}:{n}"),
                    version: src_idx as u64,
                    width: src.width,
                    height: src.height,
                    nv12,
                    look,
                    sliders: base.color.sliders.clone(),
                    source_uv,
                });
            }
        }

        // 2. Collect hoisted VideoHoles (decoding only the camera frame each hole needs)
        struct ResolvedHole<'a> {
            hole: &'a fast_bridge::VideoHole,
            slot_key: String,
            version: u64,
            src_width: u32,
            src_height: u32,
            nv12: Nv12,
        }
        let mut resolved_holes: Vec<ResolvedHole<'_>> = Vec::new();
        if let Some(cf) = code_frame
            && !cf.video_holes.is_empty()
        {
            let code_layer = plan.iter().find_map(|l| match l.source {
                Source::Code { media, at } => Some((media, at)),
                _ => None,
            });
            if let Some((media_id, at)) = code_layer
                && let Some(vid_map) = clip_video_assets.get(media_id)
            {
                for (hi, hole) in cf.video_holes.iter().enumerate() {
                    if let Some((path, offset, duration, looping)) = vid_map.get(&hole.asset_name) {
                        let mut media_secs = offset + at.secs();
                        if *looping && *duration > 0.0 {
                            media_secs = media_secs.rem_euclid(*duration);
                        }
                        let target_t = Time((media_secs * FLICKS_PER_SEC as f64).round() as i64);
                        let t_dec = Instant::now();
                        let src = match videos.get_mut(path) {
                            Some(s) => s,
                            None => {
                                let opened = VideoSource::open_for_export(path)?;
                                videos.entry(path.clone()).or_insert(opened)
                            }
                        };
                        let (src_idx, nv12) = src.frame_at_with_index(target_t)?;
                        local_decode_us += t_dec.elapsed().as_micros() as u64;
                        resolved_holes.push(ResolvedHole {
                            hole,
                            slot_key: format!("vh:{}:{hi}", hole.asset_name),
                            version: src_idx as u64,
                            src_width: src.width,
                            src_height: src.height,
                            nv12,
                        });
                    }
                }
            }
        }

        // 3. Collect fallback code PNG, images, texts, and captions (captions and texts are shared, not cloned)
        enum OverlayBuf {
            ArcVec(Arc<Vec<u8>>),
            Caption(Arc<crate::caption::CaptionRaster>),
            Text(Arc<TextRaster>),
        }
        impl OverlayBuf {
            fn as_slice(&self) -> &[u8] {
                match self {
                    Self::ArcVec(v) => v.as_slice(),
                    Self::Caption(c) => c.rgba.as_slice(),
                    Self::Text(t) => t.rgba.as_slice(),
                }
            }
        }
        struct ResolvedOverlay {
            slot_key: String,
            version: u64,
            width: u32,
            height: u32,
            buf: OverlayBuf,
            look: Look,
            fit: bool,
        }
        let mut resolved_overlays: Vec<ResolvedOverlay> = Vec::new();

        if let Some(cf) = code_frame
            && let Some(fb_path) = &cf.fallback_png
        {
            let (fw, fh, fpx) = match fallback_pngs.get(fb_path) {
                Some(entry) => entry.clone(),
                None => {
                    let (w, h, px) = decode_png_premultiplied(fb_path)?;
                    let entry = (w, h, Arc::new(px));
                    if fallback_pngs.len() >= 16 {
                        fallback_pngs.clear();
                    }
                    fallback_pngs.insert(fb_path.clone(), entry.clone());
                    entry
                }
            };
            resolved_overlays.push(ResolvedOverlay {
                slot_key: CODE_FALLBACK.into(),
                version: cf.state_hash,
                width: fw,
                height: fh,
                buf: OverlayBuf::ArcVec(fpx),
                look: Look::default(),
                fit: true,
            });
        }

        for layer in &plan {
            match &layer.source {
                Source::Image { media } if !v1_occluded => {
                    let (iw, ih, ipx) = match images.get(*media) {
                        Some(entry) => entry.clone(),
                        None => {
                            let Some(MediaKind::Image { width, height }) =
                                p.media.get(*media).map(|m| &m.kind)
                            else {
                                continue;
                            };
                            let path = p.media_path(dir, media).with_context(|| format!("unknown image {media}"))?;
                            let px = Arc::new(crate::export::decode_rgba(&path, *width, *height)?);
                            let entry = (*width, *height, px);
                            images.insert((*media).to_owned(), entry.clone());
                            entry
                        }
                    };
                    let base = layer.look.cloned().unwrap_or_default();
                    let anim = motion::animate(&base, layer.local);
                    let mut look = base.clone();
                    look.transform.x = anim.x;
                    look.transform.y = anim.y;
                    look.transform.scale = anim.scale;
                    look.transform.rotation = anim.rotation;
                    look.opacity = anim.opacity;
                    look.radius_px = anim.radius;
                    resolved_overlays.push(ResolvedOverlay {
                        slot_key: format!("img:{media}"),
                        version: 0,
                        width: iw,
                        height: ih,
                        buf: OverlayBuf::ArcVec(ipx),
                        look,
                        fit: true,
                    });
                }
                Source::Text { text, style } => {
                    let base = layer.look.cloned().unwrap_or_default();
                    let anim = motion::animate(&base, layer.local);
                    let (resolved_text, tfx) = motion::text_frame(text, style, layer.local, layer.item.end - layer.item.start);
                    let style = &*tfx.map_or(std::borrow::Cow::Borrowed(*style), |f| f.style(style));
                    let chars = tfx.and_then(|f| f.chars);
                    let shown = chars.map_or(u32::MAX, |c| (c * 10_000.0) as u32);
                    let options = TextPaintOptions {
                        chars,
                        box_radius: base.radius_px,
                        blur: tfx.map_or(0.0, |f| f.blur),
                        border_progress: tfx.and_then(|f| f.border_progress),
                        letters: tfx.and_then(|f| f.letters),
                    };
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    (
                        &resolved_text,
                        serde_json::to_string(style)?,
                        shown,
                        options.box_radius.to_bits(),
                        options.blur.to_bits(),
                        options.border_progress.map(f32::to_bits),
                        options.letters.map(|l| (l.wave, l.p.to_bits())),
                    )
                        .hash(&mut hasher);
                    let key_hash = hasher.finish();
                    let cache_key = format!("{}#{key_hash}", layer.item.id);
                    let raster = match text_cache.get(&cache_key) {
                        Some(r) => r.clone(),
                        None => {
                            if text_cache.len() >= 64 {
                                text_cache.clear();
                            }
                            let r = Arc::new(
                                texts
                                    .get_or_insert_with(TextPainter::new)
                                    .paint(&resolved_text, style, cw, ch, options),
                            );
                            text_cache.insert(cache_key.clone(), r.clone());
                            r
                        }
                    };
                    let mut look = base.clone();
                    look.transform.x = anim.x + tfx.map_or(0.0, |f| f.dx / design);
                    look.transform.y = anim.y + tfx.map_or(0.0, |f| f.dy / design);
                    look.transform.scale = anim.scale * tfx.map_or(1.0, |f| f.scale);
                    look.transform.rotation = anim.rotation + tfx.map_or(0.0, |f| f.rotation);
                    look.opacity = anim.opacity * tfx.map_or(1.0, |f| f.opacity);
                    look.radius_px = 0.0;
                    resolved_overlays.push(ResolvedOverlay {
                        slot_key: format!("txt:{}", layer.item.id),
                        version: key_hash,
                        width: raster.width,
                        height: raster.height,
                        buf: OverlayBuf::Text(raster),
                        look,
                        fit: false,
                    });
                }
                Source::Caption { text, style, words, since_start } => {
                    let input = crate::caption::CaptionInput {
                        text,
                        words,
                        style,
                        since_start: *since_start,
                        project_height,
                    };
                    if let Some(frame) = captions
                        .get_or_insert_with(CaptionPainter::new)
                        .paint_depth(&input, cw, ch, layer.caption_foreground)
                    {
                        let mut look = Look::default();
                        look.transform.x = frame.x / design;
                        look.transform.y = frame.y / design;
                        look.transform.scale = frame.scale;
                        look.crop = style.overrides.crop.unwrap_or_default();
                        if let Some(tr) = style.transform {
                            look.transform.rotation = tr.rotation;
                        }
                        look.opacity = frame.opacity;
                        let version = frame.version;
                        let (rw, rh) = (frame.raster.width, frame.raster.height);
                        resolved_overlays.push(ResolvedOverlay {
                            slot_key: format!("cap:{}", layer.item.id),
                            version,
                            width: rw,
                            height: rh,
                            buf: OverlayBuf::Caption(frame.raster),
                            look,
                            fit: false,
                        });
                    }
                }
                _ => {}
            }
        }

        // 4. Compute deterministic composite fingerprint for duplicate-frame skipping.
        let media_fp = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            v1_occluded.hash(&mut h);
            for v in &resolved_v1 {
                v.above_code.hash(&mut h);
                v.slot_key.hash(&mut h);
                v.version.hash(&mut h);
                hash_look(&v.look, &mut h);
                if let Some(sl) = &v.sliders {
                    hash_sliders(sl, &mut h);
                }
                v.source_uv.map(|uv| uv.map(|row| row.map(f32::to_bits))).hash(&mut h);
            }
            for vh in &resolved_holes {
                vh.slot_key.hash(&mut h);
                vh.version.hash(&mut h);
            }
            for ov in &resolved_overlays {
                ov.slot_key.hash(&mut h);
                ov.version.hash(&mut h);
                hash_look(&ov.look, &mut h);
            }
            h.finish()
        };
        let fp = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            media_fp.hash(&mut h);
            if let Some(cf) = code_frame {
                cf.state_hash.hash(&mut h);
            }
            for vh in &resolved_holes {
                hash_video_hole_fp(&vh.slot_key, vh.version, vh.hole, exact_code, &mut h);
            }
            h.finish()
        };

        // Never skip across GOP boundary (forces clean IDR every 2s) or on segment's first frame.
        let is_gop_boundary = (k - seg_range.start).is_multiple_of(gop);
        let subpixel_dup = !exact_code
            && prev_media_fp == Some(media_fp)
            && match (prev_rendered_cf.as_ref(), code_frame) {
                (Some(prev_cf), Some(cur_cf)) => code_frames_within_subpixel(prev_cf, cur_cf),
                (None, None) => true,
                _ => false,
            };
        if !is_gop_boundary && (prev_fingerprint == Some(fp) || subpixel_dup) {
            comp.add_dups_to_latest(1);
            local_dups += 1;
            completed_frames.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        prev_fingerprint = Some(fp);
        prev_media_fp = Some(media_fp);
        prev_rendered_cf = code_frame.cloned();

        // 5. Submit frame into ping-pong batched Metal GPU & encode completed batch in-thread.
        let ops = FastFrameOps {
            clear_rgba: code_frame.and_then(|cf| cf.opaque_bg).unwrap_or([0.0, 0.0, 0.0, 1.0]),
            v1_videos: resolved_v1
                .iter()
                .map(|v| FastVideoLayer {
                    above_code: v.above_code,
                    slot_key: &v.slot_key,
                    version: v.version,
                    width: v.width,
                    height: v.height,
                    nv12: &v.nv12,
                    look: &v.look,
                    sliders: v.sliders.as_ref(),
                    source_uv: v.source_uv,
                })
                .collect(),
            video_holes: resolved_holes
                .iter()
                .map(|vh| FastVideoHoleDraw {
                    hole: vh.hole,
                    slot_key: &vh.slot_key,
                    version: vh.version,
                    src_width: vh.src_width,
                    src_height: vh.src_height,
                    nv12: &vh.nv12,
                })
                .collect(),
            atlas_layers: code_frame.map_or(&[], |cf| cf.layers.as_slice()),
            overlays: resolved_overlays
                .iter()
                .map(|ov| FastRgbaOverlay {
                    is_code: ov.slot_key == CODE_FALLBACK,
                    slot_key: &ov.slot_key,
                    version: ov.version,
                    width: ov.width,
                    height: ov.height,
                    rgba: ov.buf.as_slice(),
                    look: &ov.look,
                    fit: ov.fit,
                })
                .collect(),
        };

        let atlas_before = atlas_store.decode_us();
        let enc_before = local_encode_us;
        let t_gpu = Instant::now();
        comp.push_frame_batched(k, &ops, &|id| atlas_store.get(id), &mut nv12_buf, &mut |out_pts, out_dups, nv12| {
            let t_enc = Instant::now();
            encoder.encode_nv12(out_pts, &nv12[..y_len], &nv12[y_len..])?;
            local_encoded += 1;
            for d in 1..=out_dups {
                encoder.encode_dup(out_pts + d)?;
            }
            local_encode_us += t_enc.elapsed().as_micros() as u64;
            Ok(())
        })?;
        let gpu_dt = t_gpu.elapsed().as_micros() as u64;
        let atlas_dt = atlas_store.decode_us().saturating_sub(atlas_before);
        let enc_dt = local_encode_us.saturating_sub(enc_before);
        local_gpu_us += gpu_dt.saturating_sub(atlas_dt + enc_dt);
        completed_frames.fetch_add(1, Ordering::Relaxed);
    }

    let enc_before_flush = local_encode_us;
    let t_flush = Instant::now();
    comp.flush_batched(&mut nv12_buf, &mut |out_pts, out_dups, nv12| {
        let t_enc = Instant::now();
        encoder.encode_nv12(out_pts, &nv12[..y_len], &nv12[y_len..])?;
        local_encoded += 1;
        for d in 1..=out_dups {
            encoder.encode_dup(out_pts + d)?;
        }
        local_encode_us += t_enc.elapsed().as_micros() as u64;
        Ok(())
    })?;
    let flush_enc_dt = local_encode_us.saturating_sub(enc_before_flush);
    local_gpu_us += t_flush.elapsed().as_micros().saturating_sub(flush_enc_dt as u128) as u64;
    let t_fin = Instant::now();
    let finished = encoder.finish()?;
    local_encode_us += t_fin.elapsed().as_micros() as u64;

    let restarts: u64 = videos.values().map(|v| v.restarts).sum();
    total_restarts.fetch_add(restarts, Ordering::Relaxed);

    profile.decode_us.fetch_add(local_decode_us, Ordering::Relaxed);
    profile
        .atlas_decode_us
        .fetch_add(atlas_store.decode_us(), Ordering::Relaxed);
    profile.gpu_us.fetch_add(local_gpu_us, Ordering::Relaxed);
    profile.gpu_upload_us.fetch_add(comp.prof_upload_us, Ordering::Relaxed);
    profile.gpu_pass_us.fetch_add(comp.prof_pass_us, Ordering::Relaxed);
    profile.gpu_submit_us.fetch_add(comp.prof_submit_us, Ordering::Relaxed);
    profile.gpu_poll_us.fetch_add(comp.prof_poll_us, Ordering::Relaxed);
    profile.gpu_copy_us.fetch_add(comp.prof_copy_us, Ordering::Relaxed);
    profile.nv12_uploads.fetch_add(comp.prof_nv12_uploads, Ordering::Relaxed);
    profile.rgba_uploads.fetch_add(comp.prof_rgba_uploads, Ordering::Relaxed);
    profile.encode_us.fetch_add(local_encode_us, Ordering::Relaxed);
    profile.encoded_frames.fetch_add(local_encoded, Ordering::Relaxed);
    profile.dups_skipped.fetch_add(local_dups, Ordering::Relaxed);

    ensure!(finished.frames == seg_len, "segment {seg_idx} encoded {} frames, expected {seg_len}", finished.frames);

    // Atomic checkpoint publication (so killed exports resume cleanly from completed segments).
    std::fs::rename(&finished.path, &seg_bin).with_context(|| format!("commit segment {seg_idx}"))?;
    let meta = SegmentCheckpointMeta {
        seg_index: seg_idx,
        start_frame: seg_range.start,
        end_frame: seg_range.end,
        frames: finished.frames,
        seg_hash,
        extradata: finished.extradata.clone(),
    };
    let tmp_meta = resume_dir.join(format!("seg_{seg_idx:03}.meta.json.tmp"));
    std::fs::write(&tmp_meta, serde_json::to_vec(&meta)?)?;
    std::fs::rename(&tmp_meta, &seg_meta)?;

    Ok(FastSegmentInfo {
        path: seg_bin,
        frames: finished.frames,
        extradata: finished.extradata,
    })
}

/// Resolves an intermediate code frame `k` when evaluating code at authored project fps (`code_stride > 1`):
/// - Reuses the preceding evaluated frame directly (no GPU or encode work; a 7-byte P_SKIP) whenever
///   adjacent evaluated frames have no large GPU transform / VideoHole jump.
/// - Smoothly interpolates VideoHole rects/radius/shadow/ring and matching AtlasLayerDraw transforms/opacity/blur
///   when visible GPU motion occurs (e.g. presenter shrink-in or card fly-in), keeping 60 fps motion smooth.
fn resolve_strided_code_frame<'a>(
    code_frames: &'a BTreeMap<u64, FastCodeFrame>,
    k: u64,
    code_stride: u64,
) -> Option<std::borrow::Cow<'a, FastCodeFrame>> {
    let (&prev_k, prev_cf) = code_frames.range(..k).next_back()?;
    if k - prev_k > code_stride {
        return None;
    }
    let Some((&next_k, next_cf)) = code_frames.range((k + 1)..).next() else {
        return Some(std::borrow::Cow::Borrowed(prev_cf));
    };
    if next_k - prev_k > code_stride || prev_cf.fallback_png.is_some() || next_cf.fallback_png.is_some() {
        return Some(std::borrow::Cow::Borrowed(prev_cf));
    }
    let alpha = (k - prev_k) as f32 / (next_k - prev_k) as f32;
    let lerp = |a: f32, b: f32| a + (b - a) * alpha;

    // Check if any VideoHole or matching AtlasLayerDraw has noticeable motion (>= 3px or >= 0.06 alpha).
    let mut has_fast_motion = false;
    if prev_cf.video_holes.len() == next_cf.video_holes.len() {
        for (ha, hb) in prev_cf.video_holes.iter().zip(&next_cf.video_holes) {
            if ha.asset_name == hb.asset_name && ha.z_order == hb.z_order {
                if (0..4).any(|i| (ha.box_rect[i] - hb.box_rect[i]).abs() >= 2.5 || (ha.img_rect[i] - hb.img_rect[i]).abs() >= 2.5)
                    || (ha.border_radius - hb.border_radius).abs() >= 2.0
                    || (ha.opacity - hb.opacity).abs() >= 0.05
                {
                    has_fast_motion = true;
                    break;
                }
            }
        }
    }
    if !has_fast_motion && prev_cf.layers.len() == next_cf.layers.len() {
        for (la, lb) in prev_cf.layers.iter().zip(&next_cf.layers) {
            if la.atlas_id == lb.atlas_id && la.src_rect == lb.src_rect && la.z_order == lb.z_order {
                if (la.transform[4] - lb.transform[4]).abs() >= 3.0
                    || (la.transform[5] - lb.transform[5]).abs() >= 3.0
                    || (la.transform[0] - lb.transform[0]).abs() >= 0.01
                    || (la.transform[3] - lb.transform[3]).abs() >= 0.01
                    || (la.opacity - lb.opacity).abs() >= 0.05
                    || (la.blur_px - lb.blur_px).abs() >= 0.5
                {
                    has_fast_motion = true;
                    break;
                }
            }
        }
    }
    if !has_fast_motion {
        return Some(std::borrow::Cow::Borrowed(prev_cf));
    }

    let mut out = prev_cf.clone();
    if out.video_holes.len() == next_cf.video_holes.len() {
        for (h, hb) in out.video_holes.iter_mut().zip(&next_cf.video_holes) {
            if h.asset_name == hb.asset_name && h.z_order == hb.z_order {
                for i in 0..4 {
                    h.box_rect[i] = lerp(h.box_rect[i], hb.box_rect[i]);
                    h.img_rect[i] = lerp(h.img_rect[i], hb.img_rect[i]);
                }
                h.border_radius = lerp(h.border_radius, hb.border_radius);
                h.opacity = lerp(h.opacity, hb.opacity);
                if let (Some(ra), Some(rb)) = (h.ring, hb.ring) {
                    h.ring = Some([lerp(ra[0], rb[0]), lerp(ra[1], rb[1]), lerp(ra[2], rb[2]), lerp(ra[3], rb[3]), lerp(ra[4], rb[4])]);
                }
                if let (Some(sa), Some(sb)) = (h.shadow, hb.shadow) {
                    h.shadow = Some([
                        lerp(sa[0], sb[0]), lerp(sa[1], sb[1]), lerp(sa[2], sb[2]), lerp(sa[3], sb[3]),
                        lerp(sa[4], sb[4]), lerp(sa[5], sb[5]), lerp(sa[6], sb[6]), lerp(sa[7], sb[7]),
                    ]);
                }
            }
        }
    }
    if out.layers.len() == next_cf.layers.len() {
        for (l, lb) in out.layers.iter_mut().zip(&next_cf.layers) {
            if l.atlas_id == lb.atlas_id && l.src_rect == lb.src_rect && l.z_order == lb.z_order {
                for i in 0..6 {
                    l.transform[i] = lerp(l.transform[i], lb.transform[i]);
                }
                l.opacity = lerp(l.opacity, lb.opacity);
                l.blur_px = lerp(l.blur_px, lb.blur_px);
                if let (Some(ca), Some(cb)) = (l.clip_rect, lb.clip_rect) {
                    l.clip_rect = Some([lerp(ca[0], cb[0]), lerp(ca[1], cb[1]), lerp(ca[2], cb[2]), lerp(ca[3], cb[3]), lerp(ca[4], cb[4])]);
                }
                if let (Some(ca), Some(cb)) = (l.clip_inset, lb.clip_inset) {
                    l.clip_inset = Some([lerp(ca[0], cb[0]), lerp(ca[1], cb[1]), lerp(ca[2], cb[2]), lerp(ca[3], cb[3])]);
                }
            }
        }
    }
    // Mix state_hash with `k` so interpolated frame is never mistakenly P_SKIPped as identical to prev_cf.
    out.state_hash = out.state_hash.wrapping_mul(0x9e3779b97f4a7c15) ^ k;
    Some(std::borrow::Cow::Owned(out))
}

/// Returns true when two code frames have identical discrete layer/atlas structure and differ
/// ONLY by imperceptible sub-pixel drift/breathing (< 0.5px translate, < 0.0005 scale, < 0.02 alpha).
/// Comparing against the last *rendered* frame bounds cumulative error strictly below 0.5px while
/// keeping every active animation (>= 0.5px/frame, rolls, cues, slides, shrinks) at full 60fps.
fn code_frames_within_subpixel(a: &FastCodeFrame, b: &FastCodeFrame) -> bool {
    if a.state_hash == b.state_hash {
        return true;
    }
    if a.opaque_bg != b.opaque_bg
        || a.fallback_png != b.fallback_png
        || a.layers.len() != b.layers.len()
        || a.video_holes.len() != b.video_holes.len()
    {
        return false;
    }
    for (ha, hb) in a.video_holes.iter().zip(&b.video_holes) {
        if ha.asset_name != hb.asset_name
            || ha.flip_x != hb.flip_x
            || ha.z_order != hb.z_order
            || (ha.border_radius - hb.border_radius).abs() > 0.5
            || (ha.opacity - hb.opacity).abs() > 0.02
            || ha.lut_17.is_some() != hb.lut_17.is_some()
            || ha.ring.is_some() != hb.ring.is_some()
            || ha.shadow.is_some() != hb.shadow.is_some()
        {
            return false;
        }
        if let (Some(ra), Some(rb)) = (ha.ring, hb.ring) {
            if (ra[3] - rb[3]).abs() > 0.02 || (ra[4] - rb[4]).abs() > 0.5 {
                return false;
            }
        }
        if let (Some(sa), Some(sb)) = (ha.shadow, hb.shadow) {
            if (sa[0] - sb[0]).abs() > 0.5
                || (sa[1] - sb[1]).abs() > 0.5
                || (sa[2] - sb[2]).abs() > 0.5
                || (sa[3] - sb[3]).abs() > 0.5
                || (sa[7] - sb[7]).abs() > 0.02
            {
                return false;
            }
        }
        for i in 0..4 {
            if (ha.box_rect[i] - hb.box_rect[i]).abs() > 0.5
                || (ha.img_rect[i] - hb.img_rect[i]).abs() > 0.5
            {
                return false;
            }
        }
    }
    for (la, lb) in a.layers.iter().zip(&b.layers) {
        if la.atlas_id != lb.atlas_id
            || la.z_order != lb.z_order
            || la.src_rect != lb.src_rect
            || la.clip_inset != lb.clip_inset
            || la.clip_rect.is_some() != lb.clip_rect.is_some()
            || la.mask_radial != lb.mask_radial
            || (la.blur_px - lb.blur_px).abs() > 0.25
            || (la.opacity - lb.opacity).abs() > 0.02
        {
            return false;
        }
        if let (Some(ca), Some(cb)) = (la.clip_rect, lb.clip_rect) {
            for i in 0..5 {
                if (ca[i] - cb[i]).abs() > 0.5 {
                    return false;
                }
            }
        }
        for i in 0..4 {
            if (la.dst_rect[i] - lb.dst_rect[i]).abs() > 0.5 {
                return false;
            }
        }
        if (la.transform[0] - lb.transform[0]).abs() > 0.0005
            || (la.transform[1] - lb.transform[1]).abs() > 0.0005
            || (la.transform[2] - lb.transform[2]).abs() > 0.0005
            || (la.transform[3] - lb.transform[3]).abs() > 0.0005
            || (la.transform[4] - lb.transform[4]).abs() > 0.5
            || (la.transform[5] - lb.transform[5]).abs() > 0.5
        {
            return false;
        }
    }
    true
}

fn hash_video_hole_fp(
    slot_key: &str,
    version: u64,
    hole: &fast_bridge::VideoHole,
    exact: bool,
    h: &mut impl Hasher,
) {
    slot_key.hash(h);
    version.hash(h);
    if exact {
        for x in hole.box_rect {
            x.to_bits().hash(h);
        }
        for x in hole.img_rect {
            x.to_bits().hash(h);
        }
        hole.border_radius.to_bits().hash(h);
        hole.opacity.to_bits().hash(h);
    } else {
        // Quantize geometry to 0.25px and opacity to 0.004 (1/250), matching `code-tuner`'s
        // `state_hash` quantization so consecutive 30fps-camera + slow-drift frames P_SKIP cleanly.
        for x in hole.box_rect {
            ((x * 4.0).round() as i32).hash(h);
        }
        for x in hole.img_rect {
            ((x * 4.0).round() as i32).hash(h);
        }
        ((hole.border_radius * 4.0).round() as i32).hash(h);
        ((hole.opacity * 250.0).round() as i32).hash(h);
    }
    hole.flip_x.hash(h);
    hole.z_order.hash(h);
    if let Some(r) = hole.ring {
        for x in r {
            ((x * 250.0).round() as i32).hash(h);
        }
    }
    if let Some(s) = hole.shadow {
        for (i, x) in s.iter().enumerate() {
            let q = if i < 4 { (x * 4.0).round() as i32 } else { (x * 250.0).round() as i32 };
            q.hash(h);
        }
    }
}

fn hash_look(look: &Look, h: &mut impl Hasher) {
    look.transform.x.to_bits().hash(h);
    look.transform.y.to_bits().hash(h);
    look.transform.scale.to_bits().hash(h);
    look.transform.rotation.to_bits().hash(h);
    look.transform.flip_x.hash(h);
    look.anchor.map(|a| (a.x.to_bits(), a.y.to_bits())).hash(h);
    look.crop.left.to_bits().hash(h);
    look.crop.top.to_bits().hash(h);
    look.crop.right.to_bits().hash(h);
    look.crop.bottom.to_bits().hash(h);
    look.radius_px.to_bits().hash(h);
    look.opacity.to_bits().hash(h);
}

fn hash_sliders(s: &plastic_core::color::Sliders, h: &mut impl Hasher) {
    for v in [
        s.exposure, s.gamma, s.brightness, s.contrast, s.highlights,
        s.shadows, s.temperature, s.tint, s.saturation, s.vibrance,
    ] {
        v.to_bits().hash(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partition_segments_aligns_to_gops_and_covers_exact_range() {
        let segs = partition_segments(&(0..47_271), 60);
        assert_eq!(segs.len(), 6);
        assert_eq!(segs.first().unwrap().start, 0);
        assert_eq!(segs.last().unwrap().end, 47_271);
        for pair in segs.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
            assert_eq!(pair[0].end % 120, 0, "segment join must align on 2s GOP boundary");
        }
        let short = partition_segments(&(0..90), 60);
        assert_eq!(short, vec![0..90]);
        let medium = partition_segments(&(120..720), 60);
        assert_eq!(medium.len(), 5);
        assert_eq!(medium.first().unwrap().start, 120);
        assert_eq!(medium.last().unwrap().end, 720);
    }

    use plastic_core::model::{Canvas, Content, Gain, Item, Media, Speed, Track, TrackKind};

    fn item(id: &str, start_ms: i64, end_ms: i64, content: Content) -> Item {
        Item {
            id: id.into(),
            name: id.into(),
            start: Time::from_millis(start_ms),
            end: Time::from_millis(end_ms),
            content,
            hidden: false,
            z_index: 0.0,
            unsupported: BTreeMap::new(),
        }
    }

    fn track(id: &str, items: Vec<Item>) -> Track {
        Track {
            id: id.into(),
            name: id.into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            unsupported: BTreeMap::new(),
            items,
        }
    }

    fn video(media: &str) -> Content {
        Content::Video {
            media: media.into(),
            src_in: Time::ZERO,
            audio: Some(Gain::UNITY),
            audio_source: None,
            look: Look::default(),
            speed: Speed::default(),
        }
    }

    fn code(media: &str) -> Content {
        Content::Code { media: media.into(), src_in: Time::ZERO, look: Look::default() }
    }

    fn opts(out: PathBuf) -> ExportOptions {
        ExportOptions {
            out,
            frames: None,
            bitrate_mbps: 4,
            repo_root: Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
            code_workers: 2,
            cancel: Cancel::default(),
            codec: Codec::H264,
            size: None,
            fps: None,
        }
    }

    /// Track 0 is the top of the stack (`layer_order`: lower track index paints later).
    fn project(tracks: Vec<Track>, cam_path: PathBuf) -> Project {
        let media = |kind| Media { name: String::new(), path: PathBuf::new(), kind };
        Project {
            id: "fast".into(),
            name: "fast".into(),
            canvas: Canvas { width: 320, height: 180, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::from([
                (
                    "cam".into(),
                    Media {
                        name: "cam".into(),
                        path: cam_path,
                        kind: MediaKind::Video { width: 320, height: 180, duration: Time::from_millis(2000), has_audio: false },
                    },
                ),
                ("img".into(), media(MediaKind::Image { width: 320, height: 180 })),
                (
                    "gfx".into(),
                    media(MediaKind::Code {
                        source: "export default () => <div />;".into(),
                        width: 320,
                        height: 180,
                        assets: BTreeMap::new(),
                    }),
                ),
            ]),
            tracks,
            markers: Vec::new(),
            provenance: None,
        }
    }

    #[test]
    fn eligibility_rejects_layouts_the_fast_compositor_cannot_order() {
        if !fast_bridge::fast_h264_is_available() {
            return;
        }
        let elig = |p: &Project, o: &ExportOptions| {
            is_eligible(p, o, RasterOptions::default(), &ExportFeatures::default(), false)
        };
        let o = opts(PathBuf::from("/tmp/out.mp4"));
        let cam = PathBuf::from("/tmp/cam.mp4");
        let base = |tracks| project(tracks, cam.clone());

        // Code above camera: supported.
        let ok = base(vec![track("t0", vec![item("c", 0, 2000, code("gfx"))]), track("t1", vec![item("v", 0, 2000, video("cam"))])]);
        assert!(elig(&ok, &o));
        // Every order of the kinds, top to bottom. Videos may sit on either side of code, but text and
        // captions are always painted last, and images never together with code.
        let txt = |s, e| item("x", s, e, Content::Text { text: "hi".into(), style: Default::default(), look: Look::default() });
        let stack = |kinds: &str| base(kinds.chars().enumerate().map(|(i, kind)| {
            let content = match kind {
                'v' => video("cam"),
                'c' => code("gfx"),
                'i' => Content::Image { media: "img".into(), look: Look::default() },
                't' => txt(0, 1).content,
                _ => Content::Caption { text: "hi".into(), words: Vec::new(), style: plastic_core::model::CaptionStyle {
                    preset: "classic".into(), position: None, transform: None, opacity: 1.0, segments: Vec::new(),
                    highlight: "#FFFFFF".into(), overrides: Default::default(),
                } },
            };
            track(&format!("t{i}"), vec![item(&format!("{kind}{i}"), 0, 2000, content)])
        }).collect());
        for order in ["vc", "vvc", "vcv", "tvc", "svc", "stvvcv", "sc", "tiv", "si"] {
            assert!(elig(&stack(order), &o), "{order}");
        }
        for refused in [
            ["ct", "cs", "vct", "vcs", "tvcs"], // a title or caption under code
            ["vt", "vs", "vtc", "vsc", "vi"],   // a title, caption or image under a video
            ["ic", "ci", "ivc", "vic", "vci"],  // an image together with code
            ["cc", "vcc", "cvc", "ccv", "tcc"], // two code items at once
        ].as_flattened() {
            assert!(!elig(&stack(refused), &o), "{refused}");
        }
        // Code held on its end frame over text below it.
        let p = base(vec![track("t0", vec![item("c", 0, 1000, code("gfx"))]), track("t1", vec![txt(1000, 2000)])]);
        assert!(!elig(&p, &o));
        // No hold when the code's own track continues at the cut.
        let p = base(vec![
            track("t0", vec![item("c", 0, 1000, code("gfx")), item("x2", 1000, 2000, txt(0, 1).content)]),
            track("t1", vec![txt(1000, 2000)]),
        ]);
        assert!(elig(&p, &o));
        // z_index outranks track order: the title drops under the code, or under the video.
        for (order, lifted) in [("tc", 1), ("tvc", 1)] {
            let mut p = stack(order);
            assert!(elig(&p, &o), "{order}");
            p.tracks[lifted].items[0].z_index = 1.0;
            assert!(!elig(&p, &o), "{order}");
        }
        // Images overlapping code are dropped or misordered in either position.
        for (top, bottom) in [("img", "c"), ("c", "img")] {
            let mk = |id: &str| if id == "img" {
                item("i", 0, 2000, Content::Image { media: "img".into(), look: Look::default() })
            } else {
                item("c", 0, 2000, code("gfx"))
            };
            let p = base(vec![track("t0", vec![mk(top)]), track("t1", vec![mk(bottom)])]);
            assert!(!elig(&p, &o), "image {top}/{bottom}");
        }
        // Stacked code items.
        let p = base(vec![track("t0", vec![item("c1", 0, 2000, code("gfx"))]), track("t1", vec![item("c2", 500, 1500, code("gfx"))])]);
        assert!(!elig(&p, &o));
        // Code look must be identity.
        let mut p = ok.clone();
        if let Content::Code { look, .. } = &mut p.tracks[0].items[0].content {
            look.opacity = 0.5;
        }
        assert!(!elig(&p, &o));
        // Code authored at another size than the output.
        let mut sized = opts(PathBuf::from("/tmp/out.mp4"));
        sized.size = Some((640, 360));
        assert!(!elig(&ok, &sized));
        // Only MP4 output.
        let mut mov = opts(PathBuf::from("/tmp/out.mov"));
        mov.codec = Codec::H264Mov;
        assert!(!elig(&ok, &mov));
        // A matted asset shows only the person; the fast path would draw the whole frame.
        for (matte, eligible) in [(false, true), (true, false)] {
            let mut p = ok.clone();
            if let Some(MediaKind::Code { assets, .. }) = p.media.get_mut("gfx").map(|m| &mut m.kind) {
                assets.insert("cam".into(), plastic_core::model::AssetRef::new("cam", 0.0, false).with_matte(matte));
            }
            assert_eq!(elig(&p, &o), eligible, "matte {matte}");
        }
    }

    #[test]
    fn strided_code_evaluation_never_leaves_a_gap_of_a_full_stride() {
        // A camera that stops advancing (end of a non-looping clip, 24 fps cadence, VFR) must not
        // starve code evaluation: frames past `code_stride` from the last push have no code frame.
        let stride = 2;
        let mut last = Some(10);
        let mut pushed = Vec::new();
        for k in 11..20 {
            if strided_tick_due(Some(false), k, 0, last, stride) {
                pushed.push(k);
                last = Some(k);
            }
        }
        assert_eq!(pushed, vec![12, 14, 16, 18]);
        assert!(strided_tick_due(Some(true), 11, 0, Some(10), stride));
        assert!(strided_tick_due(Some(false), 0, 0, None, stride));
        assert!(!strided_tick_due(None, 11, 0, Some(10), stride));
        assert!(strided_tick_due(None, 12, 0, Some(10), stride));
    }

    #[test]
    fn a_loud_aac_peak_masters_the_audio_again_instead_of_failing() {
        let encode = |overshoot: f64, ceiling| {
            let mut limits = Vec::new();
            let (limit, measured) = master_under_ceiling(ceiling, |limiter| {
                if let Some(v) = limiter {
                    anyhow::ensure!((-20.0..=0.0).contains(&v), "limiter ceiling must be between -20 and 0 dBTP");
                }
                limits.push(limiter);
                Ok((limiter, limiter.map(|limit| plastic_media::loudness::Loudness {
                    integrated_lufs: -14.0, range_lu: 5.0, true_peak_dbtp: limit + overshoot, mean_volume_db: -20.0, max_volume_db: -1.0,
                })))
            }).unwrap();
            assert_eq!(limits.last(), Some(&limit));
            (limits, measured.map(|m| m.true_peak_dbtp))
        };
        let (limits, peak) = encode(0.9, Some(-1.0));
        assert_eq!(limits.len(), 2);
        assert!(peak.unwrap() <= -1.05, "{peak:?}");
        assert_eq!(encode(-0.5, Some(-1.0)).0.len(), 1, "audio under the ceiling is mastered once");
        let (none_limits, none_peak) = encode(0.9, None);
        assert_eq!((none_limits.len(), none_peak), (1, None));

        // Near the -20 dBTP floor, retries stay within master_pcm_in_memory's -20..=0 range and
        // stop instead of repeating at -20; the caller's ceiling check still rejects the result.
        let (floor_limits, floor_peak) = encode(1.0, Some(-19.5));
        assert_eq!(floor_limits, vec![Some(-19.5), Some(-20.0)]);
        assert!(!crate::export::within_true_peak_ceiling(floor_peak.unwrap(), -19.5));
        let (at_floor_limits, at_floor_peak) = encode(0.5, Some(-20.0));
        assert_eq!(at_floor_limits, vec![Some(-20.0)]);
        assert!(!crate::export::within_true_peak_ceiling(at_floor_peak.unwrap(), -20.0));

        // If all 4 tries still overshoot, the last try returns a result the caller still rejects.
        let mut tries = 0;
        let (_, stuck) = master_under_ceiling(Some(-1.0), |limiter| {
            tries += 1;
            Ok((limiter, Some(plastic_media::loudness::Loudness {
                integrated_lufs: -14.0, range_lu: 5.0, true_peak_dbtp: 0.0, mean_volume_db: -20.0, max_volume_db: 0.0,
            })))
        }).unwrap();
        assert_eq!(tries, 4);
        assert!(!crate::export::within_true_peak_ceiling(stuck.unwrap().true_peak_dbtp, -1.0));
    }

    #[test]
    fn master_under_ceiling_keeps_target_lufs_after_lower_limiter() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("plastic-fast-lufs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let _cleanup = crate::export::TemporaryPath { path: dir.clone(), directory: true };
        let wav = dir.join("peaky.wav");
        // Continuous tone plus sharp transient bursts that push AAC inter-sample peaks.
        let mut samples = Vec::with_capacity(96_000 * 2);
        for i in 0..96_000usize {
            let t = i as f64 / 48_000.0;
            let burst = if (t % 0.25) < 0.008 { 0.8 * (2.0 * std::f64::consts::PI * 3000.0 * t).sin() } else { 0.0 };
            let v = (0.18 * (2.0 * std::f64::consts::PI * 220.0 * t).sin() + burst) as f32;
            samples.push(v);
            samples.push(v);
        }
        plastic_media::sfx::write_wav(&wav, &samples)?;
        let m4a = dir.join("mastered.m4a");
        let segs = vec![plastic_core::plan::AudioSeg {
            media: "a".into(), src_start: 0, dst_start: 0, dst_end: 96_000,
            gain: 1.0, fade_in: 0, fade_out: 0, fade_offset: 0, fade_len: 96_000,
            fade_in_easing: Default::default(), fade_out_easing: Default::default(),
            rate: 1.0, speed: Default::default(), fx: Default::default(), clip_start: Time::ZERO,
        }];
        let lookup = |_: &str| Some(wav.clone());
        let cancel = Cancel::new();
        // Force a lowered limiter pass on the first try so we verify LUFS convergence after retry.
        let mut pass = 0usize;
        let (_mastered, measured) = master_under_ceiling(Some(-1.0), |limiter| {
            pass += 1;
            let mastered = fast_bridge::mix_and_master_to_aac(
                &segs, &lookup, 0..96_000, 48_000, Some(-14.0), limiter, &m4a, &cancel,
            )?;
            let mut m = plastic_media::loudness::loudness(&m4a, None)?;
            if pass == 1 {
                m.true_peak_dbtp = -0.2;
            }
            Ok((mastered, Some(m)))
        })?;
        assert_eq!(pass, 2, "must run a lowered-limiter retry pass");
        let m = measured.expect("measured loudness");
        assert!(crate::export::within_true_peak_ceiling(m.true_peak_dbtp, -1.0), "peak {}", m.true_peak_dbtp);
        assert!((m.integrated_lufs - -14.0).abs() <= 0.5, "lufs {}", m.integrated_lufs);
        Ok(())
    }

    #[test]
    fn prune_resume_dirs_keeps_active_and_three_newest() -> Result<()> {
        let root = std::env::temp_dir().join(format!("plastic-fast-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let now = std::time::SystemTime::now();
        for (name, age_h) in [("active", 100), ("a", 1), ("b", 2), ("c", 3), ("d", 4), ("old", 30)] {
            let d = root.join(name);
            std::fs::create_dir_all(&d)?;
            std::fs::File::open(&d)?.set_modified(now - Duration::from_secs(age_h * 3600))?;
        }
        // A running export in another process holds its dir, however old.
        let held = root.join("held");
        std::fs::create_dir_all(&held)?;
        let lock = lock_resume_dir(&held)?;
        assert!(lock_resume_dir(&held).is_err(), "a second export with the same key must not share the dir");
        std::fs::File::open(&held)?.set_modified(now - Duration::from_secs(48 * 3600))?;
        prune_resume_dirs(&root, &root.join("active"));
        drop(lock);
        // A process that another test is just starting can keep the released lock for a few milliseconds.
        assert!((0..200).any(|_| {
            lock_resume_dir(&held).map_err(|_| std::thread::sleep(Duration::from_millis(10))).is_ok()
        }));
        let mut left: Vec<String> = std::fs::read_dir(&root)?
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, vec!["a", "active", "b", "c", "held"]);
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn fast_export_end_to_end_with_dup_skip_and_resume_checkpoint() -> Result<()> {
        use std::process::Command;

        if !fast_bridge::fast_h264_is_available() {
            return Ok(());
        }
        let dir = std::env::temp_dir().join(format!("plastic-fast-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let cache = dir.join("cache");

        // 2s of 30 fps video on a 60 fps canvas: every other output frame is a duplicate.
        let src_mp4 = dir.join("cam.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y",
                "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=2",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "ultrafast",
            ])
            .arg(&src_mp4)
            .status()?;
        assert!(status.success(), "ffmpeg failed to synthesize test video");

        let mut p = project(vec![track("v1", vec![item("clip1", 0, 2000, video("cam"))])], src_mp4.clone());
        p.media.retain(|id, _| id == "cam");
        let run = |o: &ExportOptions| {
            run_fast_export_in(&p, 60, 180, &dir, o, ExportFeatures::default(), &cache, &mut |_, _, _| {})
        };
        let resume_dirs = || -> Vec<PathBuf> {
            std::fs::read_dir(cache.join("export_resume"))
                .map(|rd| rd.flatten().map(|e| e.path()).collect())
                .unwrap_or_default()
        };

        // 1. Segments encode, then staging the MP4 fails (its parent is a file): checkpoints stay.
        std::fs::write(dir.join("blocker"), b"")?;
        let bad = opts(dir.join("blocker").join("out.mp4"));
        assert!(is_eligible(&p, &bad, RasterOptions::default(), &ExportFeatures::default(), false));
        assert!(run(&bad).is_err());
        let dirs = resume_dirs();
        assert_eq!(dirs.len(), 1);
        assert!(dirs[0].join("seg_000.bin").is_file());

        // 2. The retry reuses the checkpoint and publishes a complete file.
        let out_mp4 = dir.join("out.mp4");
        let (report, resumed) = run(&opts(out_mp4.clone()))?;
        assert_eq!(resumed, 1);
        assert_eq!(report.stats.frames, 120);
        assert!(resume_dirs().is_empty(), "finished checkpoints are removed");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".plastic-"))
            .collect();
        assert!(leftovers.is_empty(), "staged MP4 left behind");
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-count_frames", "-show_entries", "stream=nb_read_frames,width,height", "-of", "json"])
            .arg(&out_mp4)
            .output()?;
        assert!(probe.status.success());
        let json: serde_json::Value = serde_json::from_slice(&probe.stdout)?;
        assert_eq!(json["streams"][0]["width"], 320);
        assert_eq!(json["streams"][0]["height"], 180);
        assert_eq!(json["streams"][0]["nb_read_frames"], "120");

        // 3. The key is deterministic and changes with the timeline, the range and the source file.
        let o = opts(out_mp4.clone());
        let audio = AudioExportOptions::default();
        let key1 = compute_export_key(&p, &dir, &(0..120), &o, audio, true);
        assert_eq!(key1, compute_export_key(&p, &dir, &(0..120), &o, audio, true));
        assert_ne!(key1, compute_export_key(&p, &dir, &(0..90), &o, audio, true));
        assert_ne!(key1, compute_export_key(&p, &dir, &(0..120), &o, audio, false), "approximate segments must not resume in exact mode");
        let mut q = p.clone();
        q.tracks[0].items[0].end = Time::from_millis(1500);
        assert_ne!(key1, compute_export_key(&q, &dir, &(0..120), &o, audio, true));
        std::fs::File::options()
            .write(true)
            .open(&src_mp4)?
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))?;
        assert_ne!(key1, compute_export_key(&p, &dir, &(0..120), &o, audio, true), "edited source media must not resume");

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn videos_over_and_under_code_match_the_full_compositor() -> Result<()> {
        use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack};
        use std::process::Command;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !fast_bridge::fast_h264_is_available() || !fast_bridge::fast_code_export_available(&root) {
            return Ok(());
        }
        let dir = std::env::temp_dir().join(format!("plastic-fast-layers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let _cleanup = crate::export::TemporaryPath { path: dir.clone(), directory: true };
        let cam = dir.join("cam.mp4");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=60:duration=2",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "ultrafast"])
            .arg(&cam)
            .status()?;
        assert!(status.success(), "ffmpeg failed to synthesize test video");

        // Every clip shows the camera frame of its timeline moment.
        let clip = |id: &str, start: i64, end: i64, look: Look| item(id, start, end, Content::Video {
            media: "cam".into(), src_in: Time::from_millis(start), audio: None, audio_source: None, look, speed: Speed::default(),
        });
        // A fast round picture that ends on a frame, so it is held for one more frame.
        let mut circle = Look { radius_px: 999.0, opacity: 0.8, ..Look::default() };
        circle.transform.scale = 0.6;
        (circle.crop.left, circle.crop.right) = (25.0, 25.0);
        circle.keyframes = vec![KeyframeTrack { property: KeyProp::X, ease_in_out: true, repeat: None, keyframes: vec![
            Keyframe { time: Time::ZERO, value: -600.0, ease: None },
            Keyframe { time: Time::from_millis(400), value: 600.0, ease: None },
        ] }];
        let mut inset = Look::default();
        inset.transform.scale = 0.5;
        inset.transform.y = 200.0;
        let mut p = project(vec![
            track("circle", vec![clip("a", 500, 1500, circle)]),
            track("inset", vec![clip("b", 0, 1000, inset)]),
            track("code", vec![item("opaque", 0, 750, code("gfx")), item("png", 800, 1700, code("gfx2"))]),
            track("full", vec![clip("c", 0, 2000, Look::default())]),
        ], cam);
        p.media.remove("img");
        let graphic = |source: &str| Media { name: String::new(), path: PathBuf::new(), kind: MediaKind::Code {
            source: source.into(), width: 320, height: 180, assets: BTreeMap::new(),
        } };
        // The first hides everything under it; the second is see-through, and reaches the compositor as whole PNGs.
        p.media.insert("gfx".into(), graphic("export default ({time}) => <div style={{position: 'absolute', inset: 0, background: '#204060'}}><div style={{position: 'absolute', left: time * 200, top: 40, width: 60, height: 100, background: '#e08020'}} /></div>"));
        p.media.insert("gfx2".into(), graphic("export default ({time}) => <svg width={320} height={180}><foreignObject x={time * 100} y={20} width={150} height={140}><div style={{width: 150, height: 140, background: '#a02060'}} /></foreignObject></svg>"));

        let decode = |out: &Path| -> Result<Vec<Vec<u8>>> {
            let raw = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(out)
                .args(["-an", "-pix_fmt", "yuv420p", "-f", "rawvideo", "-"]).output()?;
            ensure!(raw.status.success(), "{}", String::from_utf8_lossy(&raw.stderr));
            Ok(raw.stdout.chunks(320 * 180 * 3 / 2).map(<[u8]>::to_vec).collect())
        };
        let options = |name: &str| ExportOptions { bitrate_mbps: 40, repo_root: root.clone(), ..opts(dir.join(name)) };
        let (slow, fast) = (options("slow.mp4"), options("fast.mp4"));
        assert!(is_eligible(&p, &fast, RasterOptions::default(), &ExportFeatures::default(), false));
        crate::export::export_without_fast_path(&p, &dir, &slow, dir.join("slow-cache"))?;
        run_fast_export_in(&p, 60, 180, &dir, &fast, ExportFeatures::default(), &dir.join("fast-cache"), &mut |_, _, _| {})?;
        let (slow, fast) = (decode(&slow.out)?, decode(&fast.out)?);
        assert_eq!((slow.len(), fast.len()), (120, 120));
        for (k, (a, b)) in slow.iter().zip(&fast).enumerate() {
            let error = a.iter().zip(b).map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2)).sum::<f64>() / a.len() as f64;
            assert!(error < 4.0, "frame {k}: mean squared difference {error:.2}");
        }
        // A missing camera file is reported before any graphic is drawn.
        p.media.get_mut("cam").unwrap().path = dir.join("gone.mp4");
        let request = prepare_fast_code_request(&p, &dir, &(0..120), &Cancel::new(), vec![[0, 120]], 1, 60, &mut StabilizeCache::new());
        assert!(request.is_err_and(|e| e.to_string().contains("missing")));
        Ok(())
    }

    #[test]
    fn video_hole_fingerprint_quantizes_subquarter_px_and_respects_exact_mode() {
        let base = fast_bridge::VideoHole {
            asset_name: "cam".into(),
            box_rect: [100.0, 200.0, 300.0, 300.0],
            img_rect: [80.0, 200.0, 533.33, 300.0],
            border_radius: 150.0,
            flip_x: false,
            lut_17: None,
            opacity: 1.0,
            z_order: 2,
            ring: None,
            shadow: None,
        };
        let mut drifted = base.clone();
        drifted.box_rect[0] += 0.04;
        drifted.img_rect[1] -= 0.05;
        drifted.opacity -= 0.001;

        let mut moved = base.clone();
        moved.box_rect[0] += 0.5;

        let fp = |hole: &fast_bridge::VideoHole, exact: bool| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            hash_video_hole_fp("vh:cam:0", 42, hole, exact, &mut h);
            h.finish()
        };

        // Quantized mode: sub-0.25px drift + 0.001 opacity change collapse to identical fingerprint.
        assert_eq!(fp(&base, false), fp(&drifted, false));
        // Visible 0.5px motion still produces a distinct fingerprint.
        assert_ne!(fp(&base, false), fp(&moved, false));
        // Exact mode (the default): preserves exact float bits.
        assert_ne!(fp(&base, true), fp(&drifted, true));
    }

    #[test]
    fn only_looks_the_fast_compositor_draws_are_eligible() {
        use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack};
        let mut plain = Look { opacity: 0.5, radius_px: 8.0, ..Look::default() };
        plain.transform.scale = 1.4;
        plain.crop.left = 10.0;
        plain.color.sliders = Some(Default::default());
        let keyed = |property| Look { keyframes: vec![KeyframeTrack { property, ease_in_out: false, repeat: None,
            keyframes: vec![Keyframe { time: Time::ZERO, value: 1.0, ease: Some(plastic_core::model::Easing::BackOut) }] }], ..Look::default() };
        assert!(!has_complex_look(&plain) && !has_complex_look(&keyed(KeyProp::Scale)));
        for property in [KeyProp::CropLeft, KeyProp::ScaleX, KeyProp::TiltY, KeyProp::MaskW, KeyProp::GaussianBlur] {
            assert!(has_complex_look(&keyed(property)), "{property:?}");
        }
        let mut shaken = Look::default();
        shaken.fx.shake = Some(plastic_core::fx::Shake { amount: 9.0, frequency: 8.0, rotation: 0.0, decay: 0.0, seed: 0.0, offset: 0.0 });
        assert!(has_complex_look(&shaken) && has_complex_look(&Look { blur: 1.0, ..Look::default() }));
    }

    #[test]
    fn only_plain_similarity_stabilization_is_eligible() {
        use plastic_core::stabilize::{Stabilize, StabilizeMode, StabilizeZoom};
        let steady = |settings| Look { stabilize: Some(settings), radius_px: 8.0, ..Look::default() };
        let smooth = Stabilize { mode: StabilizeMode::Smooth, strength: 0.4, zoom: StabilizeZoom::Manual, max_zoom: 1.5, ..Default::default() };
        assert!(!has_complex_look(&steady(Stabilize::default())) && !has_complex_look(&steady(smooth)));
        assert!(has_complex_look(&steady(Stabilize { model: StabilizeModel::Perspective, ..Default::default() })));
        for readout in [0.0, 0.5] {
            assert!(has_complex_look(&steady(Stabilize { rolling_shutter: Some(readout), ..Default::default() })));
        }

        if !fast_bridge::fast_h264_is_available() {
            return;
        }
        let eligible = |speed: Speed| {
            let Content::Video { media, src_in, audio, audio_source, .. } = video("cam") else { unreachable!() };
            let content = Content::Video { media, src_in, audio, audio_source, look: steady(Stabilize::default()), speed };
            let p = project(vec![track("v", vec![item("v", 0, 1000, content)])], PathBuf::from("cam.mp4"));
            is_eligible(&p, &opts(PathBuf::from("out.mp4")), RasterOptions::default(), &ExportFeatures::default(), false)
        };
        assert!(eligible(Speed::default()));
        assert!(!eligible(Speed { rate: 2.0, ..Speed::default() }));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn stabilized_clips_match_the_full_compositor() -> Result<()> {
        use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack};
        use plastic_core::stabilize::{Stabilize, StabilizeZoom};
        use std::process::Command;

        if !fast_bridge::fast_h264_is_available() {
            return Ok(());
        }
        let dir = std::env::temp_dir().join(format!("plastic-fast-steady-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let _cleanup = crate::export::TemporaryPath { path: dir.clone(), directory: true };
        // A still picture filmed by an unsteady hand, at half the frame rate of the canvas.
        let cam = dir.join("cam.mp4");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                "testsrc2=size=360x220:rate=30:duration=1,trim=end_frame=1,loop=loop=29:size=1,setpts=N/30/TB,crop=320:180:x='20+9*sin(n*0.9)':y='20+8*sin(n*1.3)'",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "ultrafast", "-crf", "12"])
            .arg(&cam)
            .status()?;
        assert!(status.success(), "ffmpeg failed to synthesize test video");

        // Frames 14 and 15 show the same source frame, and the cut between them changes only the settings.
        let cut = Time::of_frame(15, 60);
        let mut boxed = Look { stabilize: Some(Stabilize::default()), radius_px: 20.0, ..Look::default() };
        boxed.transform.scale = 0.9;
        boxed.crop.left = 10.0;
        let zoomed = Look { stabilize: Some(Stabilize { zoom: StabilizeZoom::Manual, max_zoom: 1.6, ..Default::default() }), ..boxed.clone() };
        let mut turning = Look { stabilize: Some(Stabilize::default()), ..Look::default() };
        turning.transform.flip_x = true;
        turning.keyframes = vec![KeyframeTrack { property: KeyProp::Rotation, ease_in_out: true, repeat: None, keyframes: vec![
            Keyframe { time: Time::ZERO, value: -12.0, ease: None },
            Keyframe { time: Time::from_millis(400), value: 12.0, ease: None },
        ] }];
        let clip = |id: &str, start: Time, end: Time, src_in: Time, look: &Look| Item {
            start, end, ..item(id, 0, 0, Content::Video {
                media: "cam".into(), src_in, audio: None, audio_source: None, look: look.clone(), speed: Speed::default(),
            })
        };
        let half = Time::from_millis(500);
        let mut p = project(vec![track("v", vec![
            clip("a", Time::ZERO, cut, Time::ZERO, &boxed),
            clip("b", cut, half, Time::of_frame(14, 60), &zoomed),
            clip("c", half, Time::from_millis(900), half, &turning),
        ])], cam.clone());
        p.media.retain(|id, _| id == "cam");

        let options = |name: &str| ExportOptions { bitrate_mbps: 40, ..opts(dir.join(name)) };
        let export = |p: &Project, out: &ExportOptions| {
            run_fast_export_in(p, 60, 180, &dir, out, ExportFeatures::default(), &dir.join("fast-cache"), &mut |_, _, _| {})
        };
        let (slow, fast, shaky) = (options("slow.mp4"), options("fast.mp4"), options("shaky.mp4"));
        let missing = export(&p, &fast).unwrap_err();
        assert!(format!("{missing:#}").contains("No current stabilization analysis"), "{missing:#}");

        let audio = AudioExportOptions::default();
        let key = || compute_export_key(&p, &dir, &(0..54), &fast, audio, true);
        let before = key();
        plastic_media::stabilize::analyze(&dir, &cam, false, &Cancel::new(), |_, _| {})?;
        let analyzed = key();
        assert_ne!(before, analyzed);
        std::fs::File::options().write(true).open(plastic_media::stabilize::cache_file(&dir, &cam)?)?
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))?;
        assert_ne!(analyzed, key(), "segments from an older analysis must not resume");

        assert!(is_eligible(&p, &fast, RasterOptions::default(), &ExportFeatures::default(), false));
        crate::export::export_without_fast_path(&p, &dir, &slow, dir.join("slow-cache"))?;
        export(&p, &fast)?;
        for item in p.tracks.iter_mut().flat_map(|t| &mut t.items) {
            if let Content::Video { look, .. } = &mut item.content {
                look.stabilize = None;
            }
        }
        export(&p, &shaky)?;

        let decode = |out: &Path| -> Result<Vec<Vec<u8>>> {
            let raw = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(out)
                .args(["-an", "-pix_fmt", "yuv420p", "-f", "rawvideo", "-"]).output()?;
            ensure!(raw.status.success(), "{}", String::from_utf8_lossy(&raw.stderr));
            Ok(raw.stdout.chunks(320 * 180 * 3 / 2).map(<[u8]>::to_vec).collect())
        };
        let (slow, fast, shaky) = (decode(&slow.out)?, decode(&fast.out)?, decode(&shaky.out)?);
        assert_eq!((slow.len(), fast.len(), shaky.len()), (54, 54, 54));
        let error = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2)).sum::<f64>() / a.len() as f64;
        for (k, a) in slow.iter().enumerate() {
            let (same, off) = (error(a, &fast[k]), error(a, &shaky[k]));
            assert!(same < 8.0 && off > 4.0 * same, "frame {k}: mean squared difference {same:.2}, without stabilization {off:.2}");
        }
        Ok(())
    }

    #[test]
    fn a_still_or_title_under_a_video_leaves_the_fast_path() {
        let still = Content::Image { media: "img".into(), look: Look::default() };
        let (back, front) = (item("back", 0, 2000, still.clone()), item("cam", 0, 2000, video("cam")));
        let order = |tracks: [&Item; 2]| {
            let tracks_owned = vec![track("a", vec![tracks[0].clone()]), track("b", vec![tracks[1].clone()])];
            code_layering_supported(&tracks_owned, 60, &[], &[(0, tracks[0]), (1, tracks[1])])
        };
        assert!(order([&back, &front]));
        assert!(!order([&front, &back]));
    }

    #[test]
    fn anchor_change_across_same_source_frame_is_not_dup_skipped() -> Result<()> {
        use plastic_core::model::TransformAnchor;
        use std::process::Command;

        if !fast_bridge::fast_h264_is_available() {
            return Ok(());
        }
        let fp = |anchor: Option<TransformAnchor>| {
            let mut look = Look { anchor, ..Look::default() };
            look.transform.scale = 0.5;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            hash_look(&look, &mut h);
            h.finish()
        };
        let a = Some(TransformAnchor { x: 0.5, y: 0.5 });
        let b = Some(TransformAnchor { x: -0.5, y: -0.5 });
        assert_ne!(fp(a), fp(b));
        assert_ne!(fp(None), fp(a));

        let dir = std::env::temp_dir().join(format!("plastic-fast-anchor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let _cleanup = crate::export::TemporaryPath { path: dir.clone(), directory: true };
        let cam = dir.join("cam.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y",
                "-f", "lavfi", "-i", "testsrc=size=320x180:rate=30:duration=1",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "ultrafast",
            ])
            .arg(&cam)
            .status()?;
        assert!(status.success(), "ffmpeg failed to synthesize test video");

        // 30 fps source on a 60 fps canvas: frame 14 and frame 15 sample the same source frame,
        // while the cut at frame 15 changes only `look.anchor`.
        let cut = Time::of_frame(15, 60);
        let clip = |id: &str, start: Time, end: Time, src_in: Time, anchor: TransformAnchor| {
            let mut look = Look { anchor: Some(anchor), ..Look::default() };
            look.transform.scale = 0.5;
            Item {
                id: id.into(),
                name: id.into(),
                start,
                end,
                content: Content::Video {
                    media: "cam".into(),
                    src_in,
                    audio: None,
                    audio_source: None,
                    look,
                    speed: Speed::default(),
                },
                hidden: false,
                z_index: 0.0,
                unsupported: BTreeMap::new(),
            }
        };
        let mut p = project(vec![track("v1", vec![
            clip("a1", Time::ZERO, cut, Time::ZERO, TransformAnchor { x: 0.5, y: 0.5 }),
            clip("a2", cut, Time::from_millis(500), Time::of_frame(14, 60), TransformAnchor { x: -0.5, y: -0.5 }),
        ])], cam);
        p.media.retain(|id, _| id == "cam");

        let options = |name: &str| ExportOptions { bitrate_mbps: 40, ..opts(dir.join(name)) };
        let (slow, fast) = (options("slow.mp4"), options("fast.mp4"));
        assert!(is_eligible(&p, &fast, RasterOptions::default(), &ExportFeatures::default(), false));
        crate::export::export_without_fast_path(&p, &dir, &slow, dir.join("slow-cache"))?;
        run_fast_export_in(&p, 60, 180, &dir, &fast, ExportFeatures::default(), &dir.join("fast-cache"), &mut |_, _, _| {})?;

        let decode = |out: &Path| -> Result<Vec<Vec<u8>>> {
            let raw = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(out)
                .args(["-an", "-pix_fmt", "yuv420p", "-f", "rawvideo", "-"]).output()?;
            ensure!(raw.status.success(), "{}", String::from_utf8_lossy(&raw.stderr));
            Ok(raw.stdout.chunks(320 * 180 * 3 / 2).map(<[u8]>::to_vec).collect())
        };
        let (slow_frames, fast_frames) = (decode(&slow.out)?, decode(&fast.out)?);
        assert_eq!((slow_frames.len(), fast_frames.len()), (30, 30));
        for (k, (a, b)) in slow_frames.iter().zip(&fast_frames).enumerate() {
            let mse = a.iter().zip(b).map(|(x, y)| (f64::from(*x) - f64::from(*y)).powi(2)).sum::<f64>() / a.len() as f64;
            assert!(mse < 8.0, "frame {k}: mean squared difference {mse:.2}");
        }
        Ok(())
    }
}

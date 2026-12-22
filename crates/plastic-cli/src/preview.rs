//! `plastic preview`: a 720p30 review MP4 that reuses unchanged segments.
//!
//! Cache rule: segment videos live in `<project>/.plastic/preview-cache/<key>.mp4`. After each preview
//! the keys it used are appended to `history.json` (last 20 kept), and a cached file is deleted when
//! no one of those 20 previews used it, or when it is older than 7 days and this preview did not use it
//! (reused files get their mtime refreshed).

use crate::media_tools::ffmpeg;
use anyhow::{Context, Result};
use plastic_core::layout;
use plastic_core::model::{Content, MediaKind, Project, TrackKind};
use plastic_core::plan::{AudioSeg, Source, audio_segments_with_solo, plan_frame};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_media::encode::Codec;
use plastic_render::export::{ExportOptions, ensure_output_does_not_replace_project_input, render_review_segment};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// Bump when anything that changes segment pixels without changing the plan (encoder settings, scaling) changes.
const FORMAT: &str = "preview-v8";
const FPS: u32 = 30;
const SEGMENT_FRAMES: u64 = 2 * FPS as u64;
const LINES: u32 = 720;
const BITRATE_MBPS: u32 = 4;
const KEEP_PREVIEWS: usize = 20;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

#[derive(Debug, Serialize)]
pub struct PreviewReport {
    pub out: PathBuf,
    pub segments: usize,
    pub rendered: usize,
    pub reused: usize,
    pub seconds: f64,
}

/// Previews `from..to` seconds (default: the whole project) into `out`.
pub fn preview(project_dir: &Path, from: Option<f64>, to: Option<f64>, out: &Path, cancel: &Cancel) -> Result<PreviewReport> {
    let started = Instant::now();
    // ffmpeg's concat list resolves relative paths against the list file's folder, so work with absolute ones.
    let project_dir = &std::fs::canonicalize(project_dir).with_context(|| format!("open {}", project_dir.display()))?;
    let mut p = Project::load(project_dir)?;
    ensure_output_does_not_replace_project_input(&p, project_dir, out)?;
    for item in p.tracks.iter_mut().flat_map(|t| &mut t.items) {
        if item.unsupported.get("pending").and_then(serde_json::Value::as_bool) == Some(true) {
            item.hidden = true;
        }
    }
    let range = preview_range(&p, from, to)?;
    plastic_render::pass::require_valid_shaders(&p, FPS, std::slice::from_ref(&range))?;
    let original_canvas = (p.canvas.width, p.canvas.height);
    let (w, h) = preview_size(&p);
    let mut q = p.clone();
    (q.canvas.width, q.canvas.height, q.canvas.fps) = (w, h, FPS);

    let cache = project_dir.join(".plastic").join("preview-cache");
    std::fs::create_dir_all(&cache).with_context(|| format!("create {}", cache.display()))?;
    // Hold the project cache lock until muxing and pruning finish. Otherwise a concurrent preview
    // can prune a segment after another preview has selected it but before concat reads it.
    let _cache_lock = CacheLock::acquire(&cache, cancel)?;
    remove_interrupted_segments(&cache, None)?;
    let work = crate::TempDir::new()?;
    let (segments, rendered, used) = build(&p, &q, original_canvas, project_dir, (range, (w, h)), &cache, &work.0, out, cancel)?;
    prune(&cache, &used)?;
    Ok(PreviewReport { out: out.to_path_buf(), segments, rendered, reused: segments - rendered, seconds: started.elapsed().as_secs_f64() })
}

fn preview_range(p: &Project, from: Option<f64>, to: Option<f64>) -> Result<Range<u64>> {
    let total = plastic_core::plan::frames_before(p.duration(), FPS);
    let range = plastic_render::delivery::video_frames(
        p.duration(),
        from.map(crate::checked_seconds).transpose()?,
        to.map(crate::checked_seconds).transpose()?,
        FPS,
    );
    anyhow::ensure!(
        range.start < range.end,
        "preview range {}..{} (frames at {FPS} fps) is empty; the project has {total} frames",
        range.start,
        range.end,
    );
    Ok(range)
}

pub(crate) fn preflight(p: &Project, dir: &Path, out: &Path, from: Option<f64>, to: Option<f64>) -> Result<()> {
    ensure_output_does_not_replace_project_input(p, dir, out)?;
    let range = preview_range(p, from, to)?;
    plastic_render::pass::require_valid_shaders(p, FPS, std::slice::from_ref(&range))
}

struct CacheLock { _file: std::fs::File }

impl CacheLock {
    fn acquire(cache: &Path, cancel: &Cancel) -> Result<Self> {
        let path = cache.join("preview.lock");
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path)
            .with_context(|| format!("open preview cache lock {}", path.display()))?;
        loop {
            cancel.check()?;
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(std::fs::TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(50)),
                Err(std::fs::TryLockError::Error(e)) => return Err(e).with_context(|| format!("lock preview cache {}", cache.display())),
            }
        }
    }
}

fn picture_cuts(p: &Project) -> BTreeSet<u64> {
    p.tracks.iter().filter(|t| t.visible && matches!(t.kind, TrackKind::Video | TrackKind::Layout))
        .flat_map(|t| &t.items)
        .filter(|i| !i.hidden && i.bound_matte().is_none()
            && matches!(i.content, Content::Video { .. } | Content::Image { .. } | Content::Code { .. }))
        .flat_map(|i| [i.start.frame_ceil(FPS), i.end.frame_ceil(FPS)])
        .collect()
}

fn playback_proxies(p: &Project, dir: &Path, work: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut pictures = BTreeSet::new();
    let mut masks = BTreeSet::new();
    for item in p.tracks.iter().filter(|t| t.visible).flat_map(|t| &t.items).filter(|i| !i.hidden) {
        let look = match &item.content {
            Content::Video { media, look, .. } => {
                pictures.insert(media);
                look
            }
            Content::Image { look, .. } => look,
            _ => continue,
        };
        if let Some(matte) = &look.matte {
            masks.insert(&matte.media);
        }
    }
    let mut proxies = BTreeMap::new();
    let stabilized = plastic_render::export::stabilized_media(p);
    for (i, id) in pictures.difference(&masks).enumerate() {
        if stabilized.contains(*id) { continue; }
        let Some(path) = plastic_media::proxy::preview_path(p, dir, id) else { continue };
        // Keep the selected generation readable if proxy removal or rebuild races this preview.
        let selected = work.join(format!("proxy-{i}.mov"));
        match std::fs::hard_link(&path, &selected) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                if let Err(err) = crate::media_tools::copy_or_clone(&path, &selected) {
                    if !path.is_file() { continue; }
                    return Err(err);
                }
            }
        }
        proxies.insert((*id).clone(), selected);
    }
    Ok(proxies)
}

/// Start a new two-second grid at each picture cut. A downstream cut carries its grid
/// when it moves, and clipping to the request does not move the grid.
fn segments(range: Range<u64>, cuts: &BTreeSet<u64>) -> Vec<Range<u64>> {
    let mut out = Vec::new();
    let mut start = range.start;
    let mut anchor = cuts.range(..=start).next_back().copied().unwrap_or(0);
    for cut in cuts.range((std::ops::Bound::Excluded(start), std::ops::Bound::Excluded(range.end)))
        .copied().chain([range.end])
    {
        let mut end = anchor + ((start - anchor) / SEGMENT_FRAMES + 1) * SEGMENT_FRAMES;
        while start < cut {
            end = end.min(cut);
            out.push(start..end);
            start = end;
            end += SEGMENT_FRAMES;
        }
        anchor = cut;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build(p: &Project, q: &Project, original_canvas: (u32, u32), dir: &Path, (range, (w, h)): (Range<u64>, (u32, u32)), cache: &Path, work: &Path, out: &Path, cancel: &Cancel) -> Result<(usize, usize, BTreeSet<String>)> {
    let segs = segments(range.clone(), &picture_cuts(q));
    let mut used = BTreeSet::new();
    let mut rendered = 0;
    let mut list = String::new();
    let mut fingerprints: BTreeMap<PathBuf, String> = BTreeMap::new();
    let proxies = playback_proxies(q, dir, work)?;
    let needs_code_renderer_key = segs.iter().any(|seg| seg.clone().any(|k| {
        plan_frame(q, k).iter().any(|layer| matches!(&layer.source, plastic_core::plan::Source::Code { .. }))
    }));
    let code_renderer_key = if needs_code_renderer_key {
        Some(plastic_media::code::renderer_key(&crate::repo_root()).context("fingerprint code renderer")?)
    } else {
        None
    };
    for seg in &segs {
        cancel.check()?;
        let key = segment_key_with_proxies(q, original_canvas, dir, seg, &mut fingerprints, code_renderer_key.as_deref(), &proxies)?;
        let path = key.as_ref().map_or_else(|| work.join(format!("uncached-{}.mp4", seg.start)),
            |key| cache.join(format!("{key}.mp4")));
        if key.is_some() && path.is_file() {
            // Refresh the mtime so the 7-day rule keeps files that are still in use.
            if let Ok(f) = std::fs::File::options().append(true).open(&path) {
                let _ = f.set_modified(SystemTime::now());
            }
        } else {
            render_segment(p, dir, seg.clone(), (w, h), &path, work, cancel, &proxies).with_context(|| format!("render preview frames {}..{}", seg.start, seg.end))?;
            rendered += 1;
        }
        list.push_str(&format!("file '{}'\n", path.to_string_lossy().replace('\'', "'\\''")));
        // The MP4 container rounds its duration to milliseconds. Use the frame clock
        // to avoid accumulating that rounding at cuts that land between milliseconds.
        let micros = |k| (k - range.start) * 1_000_000 / u64::from(FPS);
        let duration = micros(seg.end) - micros(seg.start);
        list.push_str(&format!("duration {}.{:06}\n", duration / 1_000_000, duration % 1_000_000));
        used.extend(key);
    }

    let sr = q.canvas.sample_rate;
    let (sa, sb) = (Time::of_frame(range.start, FPS).sample_ceil(sr), Time::of_frame(range.end, FPS).sample_ceil(sr));
    let wav = work.join("mix.wav");
    let audio = audio_segments_with_solo(q);
    let media_path = |m: &str| p.media_path(dir, m);
    // Effects and ramps carry state from before the range, so they mix on the timeline clock like export.
    if audio.iter().any(|s| s.dst_end.saturating_add(plastic_media::audio::tail_samples(&s.fx, sr)) > sa
        && s.dst_start < sb && (!s.fx.is_none() || s.speed.ramp.is_some()))
    {
        plastic_media::audio::mix_range_to_wav(&audio, &media_path, sa..sb, sr, &wav, &mut |_| {}, cancel).context("mix preview audio")?;
    } else {
        let audio = shift_segments(audio, sa, sb);
        plastic_media::audio::mix_to_wav(&audio, &media_path, sb - sa, sr, &wav, &mut |_| {}, cancel).context("mix preview audio")?;
    }

    let list_path = work.join("segments.txt");
    std::fs::write(&list_path, list).with_context(|| format!("write {}", list_path.display()))?;
    let parent = out.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    let stage = crate::TempDir::new_in(parent)?;
    let partial = stage.0.join("preview.mp4");
    ffmpeg([
        "-v".as_ref(), "error".as_ref(), "-f".as_ref(), "concat".as_ref(), "-safe".as_ref(), "0".as_ref(), "-i".as_ref(), list_path.as_os_str(),
        "-i".as_ref(), wav.as_os_str(), "-map".as_ref(), "0:v:0".as_ref(), "-map".as_ref(), "1:a:0".as_ref(),
        "-c:v".as_ref(), "copy".as_ref(), "-c:a".as_ref(), "aac".as_ref(), "-b:a".as_ref(), "160k".as_ref(),
        "-movflags".as_ref(), "+faststart".as_ref(), "-f".as_ref(), "mp4".as_ref(), "-y".as_ref(), partial.as_os_str(),
    ])
    .context("concatenate preview segments")?;
    ensure_output_does_not_replace_project_input(p, dir, out)?;
    ensure_output_does_not_replace_project_input(&Project::load(dir)?, dir, out)?;
    std::fs::rename(&partial, out).with_context(|| format!("write {}", out.display()))?;
    Ok((segs.len(), rendered, used))
}

/// Renders `frames` (at 30 fps) with the normal exporter, then keeps only the video stream:
/// an audio track would lengthen the container and shift the concatenation.
#[allow(clippy::too_many_arguments)]
fn render_segment(p: &Project, dir: &Path, frames: Range<u64>, size: (u32, u32), dest: &Path, work: &Path, cancel: &Cancel, proxies: &BTreeMap<String, PathBuf>) -> Result<()> {
    let full = work.join("segment.mp4");
    let opts = ExportOptions {
        out: full.clone(),
        frames: Some(frames),
        bitrate_mbps: BITRATE_MBPS,
        repo_root: crate::repo_root(),
        code_workers: 2,
        cancel: cancel.clone(),
        codec: Codec::H264,
        size: Some(size),
        fps: Some(FPS),
    };
    render_review_segment(p, dir, &opts, proxies)?;
    let video = work.join("segment-video.mp4");
    ffmpeg(["-v".as_ref(), "error".as_ref(), "-i".as_ref(), full.as_os_str(), "-map".as_ref(), "0:v:0".as_ref(), "-c".as_ref(), "copy".as_ref(), "-f".as_ref(), "mp4".as_ref(), "-y".as_ref(), video.as_os_str()])
        .context("strip segment audio")?;
    cancel.check()?;
    publish_segment(&video, dest)?;
    let _ = std::fs::remove_file(&full);
    Ok(())
}

fn publish_segment(video: &Path, dest: &Path) -> Result<()> {
    match std::fs::rename(video, dest) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
        result => return result.with_context(|| format!("write {}", dest.display())),
    }
    // The normal path stays entirely in worker-owned scratch until the atomic rename.
    // A cache on another volume needs a staging file beside the final segment.
    let mut name = dest.as_os_str().to_os_string();
    name.push(format!(".partial-{}", std::process::id()));
    let partial = PathBuf::from(name);
    let result = crate::media_tools::copy_or_clone(video, &partial)
        .and_then(|_| std::fs::rename(&partial, dest).with_context(|| format!("write {}", dest.display())));
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

fn remove_interrupted_segments(cache: &Path, worker: Option<u32>) -> Result<()> {
    for entry in std::fs::read_dir(cache)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some((key, pid)) = name.to_str().and_then(|name| name.split_once(".mp4.partial-")) else { continue };
        if key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
            && pid.parse::<u32>().is_ok_and(|pid| worker.is_none_or(|worker| worker == pid))
            && entry.file_type()?.is_file()
        {
            match std::fs::remove_file(entry.path()) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| format!("remove {}", entry.path().display())),
            }
        }
    }
    Ok(())
}

pub(super) fn cleanup_worker_segments(project: &Path, worker: u32) -> Result<()> {
    let cache = project.join(".plastic/preview-cache");
    if cache.is_dir() {
        remove_interrupted_segments(&cache, Some(worker))?;
    }
    Ok(())
}

fn preview_size(p: &Project) -> (u32, u32) {
    let (cw, ch) = (p.canvas.width.max(1) as f64, p.canvas.height.max(1) as f64);
    let w = ((LINES as f64 * cw / ch / 2.0).round() as u32 * 2).max(16);
    (w, LINES)
}

/// Hash the planned layers of each frame, their resolved layout, the files they read,
/// the output size and the format version.
#[cfg(test)]
fn segment_key(
    q: &Project,
    original_canvas: (u32, u32),
    dir: &Path,
    frames: &Range<u64>,
    fingerprints: &mut BTreeMap<PathBuf, String>,
    code_renderer_key: Option<&str>,
) -> Result<String> {
    segment_key_with_proxies(q, original_canvas, dir, frames, fingerprints, code_renderer_key, &BTreeMap::new())?
        .context("segment is not cacheable")
}

fn segment_key_with_proxies(
    q: &Project,
    original_canvas: (u32, u32),
    dir: &Path,
    frames: &Range<u64>,
    fingerprints: &mut BTreeMap<PathBuf, String>,
    code_renderer_key: Option<&str>,
    proxies: &BTreeMap<String, PathBuf>,
) -> Result<Option<String>> {
    let mut hash = Sha256::new();
    hash.update(format!("{FORMAT}|{}|{}x{}@{FPS}|original={}x{}|{BITRATE_MBPS}|{}\n",
        plastic_media::encode::h264_encoder(), q.canvas.width, q.canvas.height,
        original_canvas.0, original_canvas.1, frames.end - frames.start));
    let mut media = BTreeSet::new();
    let mut stabilized = BTreeSet::new();
    let mut has_code = false;
    let has_layout = layout::has_controls(q);
    for k in frames.clone() {
        let at = Time::of_frame(k, FPS);
        let layers = plan_frame(q, k);
        let layout = has_layout.then(|| layout::Frame::at(q, at));
        hash_frame_marker(&mut hash, k - frames.start);
        for l in &layers {
            if l.look.is_some_and(|look| look.source_mattes.is_some()
                || look.fx.pin.is_some() || look.fx.face_blur.is_some() || look.fx.mask.as_ref().is_some_and(|m| m.track.is_some())) {
                // The renderer can re-plan from saved masks, and reads tracks and face boxes, outside
                // registered media. Their contents are not represented by the ordinary frame plan.
                return Ok(None);
            }
            // Exclude non-pixel item fields such as video audio gain from the video cache identity.
            let layer_key = format!("{:?}|{:?}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{:?}|{}", l.track_matte, l.matte_only.then_some(&l.item.id), l.fade, l.item.end - at,
                l.source, l.look, l.local, l.transition_start - at, l.transition_in_enabled, l.adjustments, l.caption_foreground);
            hash_layer_record(&mut hash, layer_key.as_bytes());
            if matches!(l.source, Source::Effects(_)) {
                // The renderer drives full-frame effects from the timeline clock.
                hash_layer_record(&mut hash, &k.to_le_bytes());
            }
            if let Some(frame) = &layout {
                // Use the renderer's effective inputs, not every control on the timeline.
                // Ease duration is already reflected in the resolved zoom for this frame.
                let (slot, zoom, dim) = match l.source {
                    Source::Video { .. } | Source::Image { .. } | Source::Code { .. } | Source::Text { .. } => {
                        (frame.slot(l.track_id), frame.zoom.map(|zoom| layout::Zoom { ease_duration: 0., ..zoom }), frame.dim)
                    }
                    Source::Caption { .. } => (None, None, frame.dim),
                    Source::Shader(_) | Source::Effects(_) => (None, None, None),
                };
                if slot.is_some() || zoom.is_some() || dim.is_some() {
                    hash_layer_record(&mut hash, format!("layout:{slot:?}|{zoom:?}|{dim:?}").as_bytes());
                }
            }
            has_code |= matches!(&l.source, Source::Code { .. });
            media.extend(l.item.content.media().map(str::to_string));
            if let Source::Video { media, .. } = l.source
                && l.look.is_some_and(|look| look.stabilize.is_some()) {
                stabilized.insert(media);
            }
            if let Some(matte) = l.matte {
                hash_layer_record(&mut hash, format!("{matte:?}").as_bytes());
                media.insert(matte.media.clone());
            }
        }
    }
    if has_code {
        hash.update(code_renderer_key.context("code segment is missing renderer fingerprint")?.as_bytes());
    }
    let mut pending: Vec<String> = media.iter().cloned().collect();
    // Sorted, so the key is the same on every run (a HashSet's order is random per process).
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(m) = q.media.get(&id) else { continue };
        if let MediaKind::Code { assets, .. } = &m.kind {
            pending.extend(assets.values().map(|a| a.media().to_string()));
        }
    }
    for id in &seen {
        let Some(m) = q.media.get(id) else { continue };
        let source = q.media_path(dir, id);
        if stabilized.contains(id.as_str()) {
            let source = source.as_deref().context("stabilized source file is missing")?;
            for cache in plastic_media::stabilize::cache_files(dir, source)? {
                hash.update(format!("stabilization:{id} {}\n", fingerprint_input(cache, fingerprints)?));
            }
        }
        let fingerprint = match source {
            Some(path) if path.is_file() => fingerprint_input(path, fingerprints)?,
            _ => "missing".to_string(),
        };
        hash.update(format!("{id} {m:?} {fingerprint}\n"));
        if let Some(path) = proxies.get(id) {
            hash.update(format!("proxy:{id} {}\n", fingerprint_input(path.clone(), fingerprints)?));
        }
    }
    Ok(Some(hex::encode(&hash.finalize()[..16])))
}

fn fingerprint_input(path: PathBuf, fingerprints: &mut BTreeMap<PathBuf, String>) -> Result<String> {
    let canonical = std::fs::canonicalize(&path).unwrap_or(path);
    if let Some(value) = fingerprints.get(&canonical) {
        return Ok(value.clone());
    }
    let value = file_fingerprint(&canonical)?;
    fingerprints.insert(canonical, value.clone());
    Ok(value)
}

fn hash_frame_marker(hash: &mut Sha256, frame: u64) {
    hash.update(b"frame:");
    hash.update(frame.to_le_bytes());
}

fn hash_layer_record(hash: &mut Sha256, record: &[u8]) {
    hash.update(b"layer:");
    hash.update((record.len() as u64).to_le_bytes());
    hash.update(record);
}

/// Hash the bytes, not only size/mtime: those metadata can remain unchanged when media is replaced.
fn file_fingerprint(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).with_context(|| format!("open preview input {}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buf = [0; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).with_context(|| format!("hash preview input {}", path.display()))?;
        if n == 0 { break; }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

/// Copy of the exporter's range shifting: segments inside samples `[a, b)`, with `a` moved to 0.
fn shift_segments(segs: Vec<AudioSeg>, a: u64, b: u64) -> Vec<AudioSeg> {
    segs.into_iter()
        .filter(|s| s.dst_end > a && s.dst_start < b)
        .map(|mut s| {
            if s.dst_start < a {
                let cut = a - s.dst_start;
                s.src_start += (cut as f64 * s.rate as f64).round() as u64;
                s.fade_offset += cut;
                s.dst_start = a;
            }
            s.dst_end = s.dst_end.min(b);
            s.dst_start -= a;
            s.dst_end -= a;
            s
        })
        .collect()
}

fn prune(cache: &Path, used: &BTreeSet<String>) -> Result<()> {
    let history_path = cache.join("history.json");
    let mut history: Vec<BTreeSet<String>> = std::fs::read(&history_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    history.push(used.clone());
    let skip = history.len().saturating_sub(KEEP_PREVIEWS);
    history.drain(..skip);
    let recent: BTreeSet<&String> = history.iter().flatten().collect();
    for entry in std::fs::read_dir(cache).with_context(|| format!("read {}", cache.display()))?.flatten() {
        let path = entry.path();
        let Some(key) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".mp4")) else { continue };
        if key.contains(".partial-") {
            continue;
        }
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > MAX_AGE);
        if !recent.contains(&key.to_string()) || (old && !used.contains(key)) {
            let _ = std::fs::remove_file(&path);
        }
    }
    let json = serde_json::to_vec(&history).context("encode preview history")?;
    std::fs::write(&history_path, json).with_context(|| format!("write {}", history_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Canvas, Content, Gain, Item, Look, Media, TextStyle, Track, TrackKind};
    use std::collections::BTreeMap;

    fn test_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-preview-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 6 s project: a 640x360 testsrc2 clip with a tone, and a title from 2.5 s to 3.5 s.
    fn project(dir: &Path) -> Project {
        std::fs::create_dir_all(dir.join("media")).unwrap();
        ffmpeg(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=6", "-f", "lavfi", "-i", "sine=f=440:d=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-y", dir.join("media/clip.mp4").to_str().unwrap()]).unwrap();
        let mut media = BTreeMap::new();
        media.insert("clip".to_string(), Media { name: "clip.mp4".into(), path: "media/clip.mp4".into(), kind: MediaKind::Video { width: 640, height: 360, duration: Time::from_millis(6000), has_audio: true } });
        let item = |id: &str, start: i64, end: i64, content| Item { id: id.into(), name: id.into(), start: Time::from_millis(start), end: Time::from_millis(end), content, hidden: false, z_index: 0.0, unsupported: BTreeMap::new() };
        let track = |id: &str, items| Track { unsupported: Default::default(), id: id.into(), name: id.into(), kind: TrackKind::Video, visible: true, muted: false, items, locked: Default::default(), solo: Default::default(), };
        let p = Project {
            id: "p".into(),
            name: "p".into(),
            canvas: Canvas { width: 640, height: 360, fps: 30, sample_rate: 48_000 },
            media,
            tracks: vec![
                track("titles", vec![item("title", 2500, 3500, Content::Text { text: "Hello".into(), style: TextStyle::default(), look: Look::default() })]),
                track("video", vec![item("v", 0, 6000, Content::Video { audio_source: None, media: "clip".into(), src_in: Time::ZERO, audio: Some(Gain::UNITY), look: Look::default(), speed: Default::default() })]),
            ],
            provenance: None, markers: Default::default(), };
        p.save(dir).unwrap();
        p
    }

    fn probe_video(path: &Path) -> (f64, u64, String) {
        let out = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries", "stream=nb_read_frames,duration,width,height", "-of", "json"])
            .arg(path)
            .output()
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let s = &v["streams"][0];
        (s["duration"].as_str().unwrap().parse().unwrap(), s["nb_read_frames"].as_str().unwrap().parse().unwrap(), format!("{}x{}", s["width"], s["height"]))
    }

    fn audio_duration(path: &Path) -> f64 {
        let out = std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=duration", "-of", "csv=p=0"]).arg(path).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().parse().unwrap()
    }

    fn audio_peak(path: &Path) -> f32 {
        let out = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args(["-map", "0:a:0", "-f", "f32le", "-acodec", "pcm_f32le", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "ffmpeg audio decode failed: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn segment_key_is_stable_when_a_segment_reads_several_media() {
        let dir = test_dir("key-stable");
        let mut p = project(&dir);
        // A second clip of the same file overlapping the first: the segment now reads two media entries.
        let second = Media { name: "clip2.mp4".into(), path: "media/clip.mp4".into(), kind: MediaKind::Video { width: 640, height: 360, duration: Time::from_millis(6000), has_audio: true } };
        for n in 0..8 {
            let id = format!("clip{n}");
            p.media.insert(id.clone(), second.clone());
            p.tracks[1].items.push(Item { id: format!("v{n}"), name: id.clone(), start: Time::from_millis(100 * n), end: Time::from_millis(1000), content: Content::Video { audio_source: None, media: id, src_in: Time::ZERO, audio: None, look: Look::default(), speed: Default::default() }, hidden: false, z_index: 0.0, unsupported: BTreeMap::new() });
        }
        let keys: BTreeSet<String> = (0..10).map(|_| segment_key(&p, (640, 360), &dir, &(0..30), &mut BTreeMap::new(), None).unwrap()).collect();
        assert_eq!(keys.len(), 1, "the same segment got {} different keys", keys.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn segment_key_includes_original_canvas_scaling() {
        let dir = test_dir("canvas-key");
        let p = project(&dir);
        let before = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        let after = segment_key(&p, (1280, 720), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        assert_ne!(before, after, "original dimensions affect pixel scaling even when the preview size matches");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn segment_key_changes_when_media_bytes_change() {
        let dir = test_dir("media-bytes-key");
        let p = project(&dir);
        let before = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        let media = dir.join("media/clip.mp4");
        let modified = std::fs::metadata(&media).unwrap().modified().unwrap();
        let mut bytes = std::fs::read(&media).unwrap();
        bytes[0] ^= 1;
        std::fs::write(&media, bytes).unwrap();
        std::fs::File::options().write(true).open(&media).unwrap().set_modified(modified).unwrap();
        let after = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        assert_ne!(before, after, "same metadata must not hide changed source bytes");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn segment_key_ignores_video_audio_settings() {
        let dir = test_dir("audio-not-video-key");
        let mut p = project(&dir);
        let before = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        if let Content::Video { audio, .. } = &mut p.tracks[1].items[0].content {
            *audio = None;
        }
        let after = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        assert_eq!(before, after, "audio-only changes must not invalidate cached video segments");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn segment_key_changes_when_item_duration_changes_shader_pixels() {
        let dir = test_dir("shader-duration-key");
        let mut p = project(&dir);
        let item = &mut p.tracks[0].items[0];
        item.start = Time::ZERO;
        item.end = Time::from_millis(2000);
        item.content = Content::Shader(Box::new(plastic_core::model::ShaderItem {
            source: "void main() { color = texture(u_input, v_uv); }".into(),
            params: BTreeMap::new(), amount: 1.0, fade_in: 0.0, fade_out: 1.0,
            region: plastic_core::model::ShaderRegion::All,
            param_keys: Default::default(), layer: None,
        }));
        p.tracks.truncate(1);
        let before = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        p.tracks[0].items[0].end = Time::from_millis(4000);
        let after = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        assert_ne!(before, after, "shader duration affects u_duration and fade-out inside the segment");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn segment_key_changes_when_an_item_later_on_takes_a_layer_as_its_matte() {
        let dir = test_dir("matte-key");
        let mut p = project(&dir);
        let mut user = p.tracks[0].items[0].clone();
        let shape = user.id.clone();
        (user.id, user.start, user.end) = ("user".into(), Time::from_millis(8000), Time::from_millis(9000));
        let (Content::Video { look, .. } | Content::Image { look, .. } | Content::Text { look, .. } | Content::Code { look, .. }) = &mut user.content else { unreachable!() };
        look.fx.track_matte = Some(plastic_core::fx::TrackMatte { item: shape.clone(), mode: Default::default(), invert: false });
        let at = p.tracks[0].items[0].start.frame_ceil(FPS);
        let key = |p: &Project| segment_key(p, (640, 360), &dir, &(at..at + 10), &mut BTreeMap::new(), None).unwrap();
        let before = key(&p);
        p.tracks[0].items.push(user);
        assert_ne!(key(&p), before, "the shape is no longer drawn, even far from the item that uses it");
        p.tracks[0].items.swap_remove(0);
        let at = Time::from_millis(8000).frame_ceil(FPS);
        let user_key = |p: &Project| segment_key(p, (640, 360), &dir, &(at..at + 10), &mut BTreeMap::new(), None).unwrap();
        let whole = user_key(&p);
        let mut far = p.tracks[0].items.last().unwrap().clone();
        (far.id, far.start, far.end) = (shape, Time::from_millis(20_000), Time::from_millis(21_000));
        let (Content::Video { look, .. } | Content::Image { look, .. } | Content::Text { look, .. } | Content::Code { look, .. }) = &mut far.content else { unreachable!() };
        look.fx.track_matte = None;
        p.tracks[0].items.push(far);
        assert_ne!(user_key(&p), whole, "a matte that is off screen now empties the layer");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn segment_key_follows_the_resolved_slots_cuts_and_easing() {
        use plastic_core::layout::{Binding, Preset, Zoom};
        let dir = test_dir("layout-key");
        let mut p = project(&dir);
        let lane = &mut p.tracks[0];
        lane.kind = TrackKind::Layout;
        lane.items[0].content = Content::LayoutSwitch {
            preset: Preset::SplitHorizontal,
            slots: vec![Binding { slot_index: 0, track_id: "video".into() }],
        };
        lane.items.push(Item {
            id: "zoom".into(),
            content: Content::LayoutZoom { zoom: Zoom { center_x: 0.12345678901234567, center_y: -0.375, ..Zoom::default() } },
            ..lane.items[0].clone()
        });
        let keys = |p: &Project| {
            segments(0..180, &BTreeSet::new()).iter().map(|range| {
                segment_key(p, (640, 360), &dir, range, &mut BTreeMap::new(), None).unwrap()
            }).collect::<Vec<_>>()
        };
        let before = keys(&p);
        p.save(&dir).unwrap();
        let mut p = Project::load(&dir).unwrap();
        assert_eq!(keys(&p), before, "saving and loading cannot invalidate unchanged segments");
        p.save(&dir).unwrap();
        assert_eq!(keys(&Project::load(&dir).unwrap()), before);
        let check = |p: &Project| {
            let after = keys(p);
            assert_ne!(before[1], after[1]);
            assert_eq!((&before[0], &before[2]), (&after[0], &after[2]));
        };

        let Content::LayoutSwitch { preset, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        *preset = Preset::SplitVertical;
        check(&p);
        let Content::LayoutSwitch { preset, slots } = &mut p.tracks[0].items[0].content else { unreachable!() };
        *preset = Preset::SplitHorizontal;
        slots[0].slot_index = 1;
        check(&p);
        let Content::LayoutSwitch { slots, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        slots[0].slot_index = 0;
        p.tracks[0].items[0].start = Time::from_millis(2750);
        check(&p);
        p.tracks[0].items[0].start = Time::from_millis(2500);
        let Content::LayoutZoom { zoom } = &mut p.tracks[0].items[1].content else { unreachable!() };
        zoom.ease_duration = 0.;
        check(&p);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn segment_key_delimits_empty_frames() {
        let dir = test_dir("frame-delimiter-key");
        let mut p = project(&dir);
        p.tracks.truncate(1);
        let item = &mut p.tracks[0].items[0];
        item.start = Time::ZERO;
        item.end = Time::from_millis(1000);
        item.content = Content::Text { text: "same".into(), style: TextStyle::default(), look: Look::default() };
        let frame_zero = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        p.tracks[0].items[0].start = Time::of_frame(1, FPS);
        p.tracks[0].items[0].end = Time::of_frame(1, FPS) + Time::from_millis(1000);
        let frame_one = segment_key(&p, (640, 360), &dir, &(0..60), &mut BTreeMap::new(), None).unwrap();
        assert_ne!(frame_zero, frame_one, "the same layer in a different frame must not share a key");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn frame_markers_distinguish_layer_records_relocated_across_empty_frames() {
        let mut together = Sha256::new();
        hash_frame_marker(&mut together, 0);
        hash_layer_record(&mut together, b"a");
        hash_layer_record(&mut together, b"b");
        hash_frame_marker(&mut together, 1);

        let mut separated = Sha256::new();
        hash_frame_marker(&mut separated, 0);
        hash_layer_record(&mut separated, b"a");
        hash_frame_marker(&mut separated, 1);
        hash_layer_record(&mut separated, b"b");

        assert_ne!(together.finalize(), separated.finalize(), "frame boundaries must remain represented when a frame has no layers");
    }

    #[test]
    fn segments_follow_the_absolute_two_second_grid() {
        assert_eq!(segments(0..180, &BTreeSet::new()), [0..60, 60..120, 120..180]);
        assert_eq!(segments(45..130, &BTreeSet::new()), [45..60, 60..120, 120..130]);
    }

    #[test]
    fn cache_lock_serializes_preview_cache_users() {
        let dir = test_dir("cache-lock");
        let first = CacheLock::acquire(&dir, &Cancel::new()).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let other = dir.clone();
        let waiter = std::thread::spawn(move || {
            let lock = CacheLock::acquire(&other, &Cancel::new()).unwrap();
            tx.send(()).unwrap();
            drop(lock);
        });
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "second preview entered the shared cache while the first was active");
        drop(first);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        waiter.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_reuses_unchanged_segments_and_matches_the_range() {
        let dir = test_dir("reuse");
        let mut p = project(&dir);
        let out = dir.join("preview.mp4");
        let cancel = Cancel::new();

        let first = preview(&dir, None, None, &out, &cancel).unwrap();
        assert_eq!((first.segments, first.rendered, first.reused), (3, 3, 0));
        let (duration, frames, size) = probe_video(&out);
        assert_eq!((frames, size.as_str()), (180, "1280x720"));
        assert!((duration - 6.0).abs() < 0.05, "{duration}");
        assert!((audio_duration(&out) - 6.0).abs() < 0.1);

        let second = preview(&dir, None, None, &out, &cancel).unwrap();
        assert_eq!((second.segments, second.rendered, second.reused), (3, 0, 3));

        if let Content::Text { text, .. } = &mut p.tracks[0].items[0].content {
            *text = "Changed".into();
        }
        p.save(&dir).unwrap();
        let third = preview(&dir, None, None, &out, &cancel).unwrap();
        assert_eq!((third.rendered, third.reused), (1, 2), "the title only overlaps the 2-4 s segment");

        let part = dir.join("part.mp4");
        let ranged = preview(&dir, Some(1.0), Some(3.0), &part, &cancel).unwrap();
        assert_eq!((ranged.segments, ranged.rendered), (2, 2), "partial segments have their own keys");
        let (duration, frames, _) = probe_video(&part);
        assert_eq!(frames, 60);
        assert!((duration - 2.0).abs() < 0.05, "{duration}");
        assert!((audio_duration(&part) - 2.0).abs() < 0.1);
        assert_eq!(std::fs::read_dir(out.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".partial-")).count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_rerenders_only_the_segment_with_edited_layout_zoom() {
        use plastic_core::layout::Zoom;
        let dir = test_dir("reuse-layout-zoom");
        let mut p = project(&dir);
        p.tracks[0].kind = TrackKind::Layout;
        p.tracks[0].items[0].content = Content::LayoutZoom {
            zoom: Zoom { scale: 1.2, ..Zoom::default() },
        };
        p.save(&dir).unwrap();
        let out = dir.join("preview.mp4");
        let cancel = Cancel::new();

        let first = preview(&dir, None, None, &out, &cancel).unwrap();
        assert_eq!((first.rendered, first.reused), (3, 0));
        let before = std::fs::read(&out).unwrap();
        let mut p = Project::load(&dir).unwrap();
        p.save(&dir).unwrap();
        let unchanged = preview(&dir, None, None, &out, &cancel).unwrap();
        assert_eq!((unchanged.rendered, unchanged.reused), (0, 3));

        let Content::LayoutZoom { zoom } = &mut p.tracks[0].items[0].content else { unreachable!() };
        zoom.scale = 1.8;
        p.save(&dir).unwrap();

        let second = preview(&dir, None, None, &out, &cancel).unwrap();
        let after = std::fs::read(&out).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!((second.rendered, second.reused), (1, 2));
        assert_ne!(before, after, "the preview must reflect the changed zoom");
    }

    #[test]
    fn audio_override_remixes_audio_and_reuses_every_video_segment() {
        let dir = test_dir("audio-remix");
        let mut p = project(&dir);
        let out = dir.join("preview.mp4");
        let cancel = Cancel::new();
        let first = preview(&dir, None, None, &out, &cancel).unwrap();
        assert_eq!((first.rendered, first.reused), (3, 0));
        let before = audio_peak(&out);
        let silence = dir.join("media/silence.wav");
        ffmpeg(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "anullsrc=d=6", silence.to_str().unwrap()]).unwrap();
        p.media.insert("silence".into(), Media { name: "silence.wav".into(), path: "media/silence.wav".into(), kind: MediaKind::Audio { duration: Time::from_millis(6000) } });
        if let Content::Video { audio_source, .. } = &mut p.tracks[1].items[0].content {
            *audio_source = Some("silence".into());
        }
        p.save(&dir).unwrap();
        let second = preview(&dir, None, None, &out, &cancel).unwrap();
        let after = audio_peak(&out);
        assert_eq!((second.rendered, second.reused), (0, 3), "audio-only edits should leave cached video intact");
        assert!(before > 0.01 && after < before * 0.1, "the final mix did not reflect the audio edit: {before} -> {after}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn prune_keeps_the_last_twenty_previews() {
        let dir = test_dir("prune");
        let keep = dir.join("keep.mp4");
        let drop = dir.join("drop.mp4");
        std::fs::write(&keep, b"x").unwrap();
        std::fs::write(&drop, b"x").unwrap();
        let used = |k: &str| BTreeSet::from([k.to_string()]);
        prune(&dir, &BTreeSet::from(["keep".to_string(), "drop".to_string()])).unwrap();
        for _ in 0..KEEP_PREVIEWS {
            prune(&dir, &used("keep")).unwrap();
        }
        assert!(keep.exists() && !drop.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_range_matches_video_frames_for_millisecond_rounded_end() {
        let dir = test_dir("range-ms-end");
        let mut p = project(&dir);
        p.tracks[1].items[0].end = Time::from_millis(20_000);
        assert_eq!(preview_range(&p, None, Some(14.567)).unwrap(), 0..437);
        assert_eq!(preview_range(&p, None, Some(14.568)).unwrap(), 0..438);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_range_starting_inside_reverb_tail_keeps_tail_audio() {
        let dir = test_dir("range-reverb-tail");
        let mut p = project(&dir);
        let tone = dir.join("media/hit.wav");
        ffmpeg(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "aevalsrc=0.5*sin(2*PI*440*t):s=48000:d=0.6", tone.to_str().unwrap()]).unwrap();
        p.media.insert("hit".into(), Media { name: "hit.wav".into(), path: "media/hit.wav".into(), kind: MediaKind::Audio { duration: Time::from_millis(600) } });
        if let Content::Video { audio, .. } = &mut p.tracks[1].items[0].content {
            *audio = None;
        }
        let mut gain = plastic_core::model::Gain::UNITY;
        gain.fx.reverb = Some(plastic_core::fx::Reverb { mix: 0.5, decay: 1.5, pre_delay: 0.0 });
        p.tracks.push(plastic_core::model::Track {
            id: "a".into(), name: "A".into(), kind: TrackKind::Audio, visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
            items: vec![plastic_core::model::Item {
                id: "hit".into(), name: "hit".into(), start: Time::ZERO, end: Time::from_millis(600),
                content: Content::Audio { media: "hit".into(), src_in: Time::ZERO, gain, speed: Default::default() },
                hidden: false, z_index: 0.0, unsupported: Default::default(),
            }],
        });
        p.save(&dir).unwrap();
        let out = dir.join("tail.mp4");
        preview(&dir, Some(0.9), Some(1.6), &out, &Cancel::new()).unwrap();
        let peak = audio_peak(&out);
        let _ = std::fs::remove_dir_all(dir);
        assert!(peak > 0.01, "preview range starting inside reverb tail was silent (peak={peak})");
    }
}

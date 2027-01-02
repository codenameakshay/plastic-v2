use crate::caption::CaptionPainter;
use crate::gpu::{Compositor, DrawLayer, LayerFx, Pixels};
use crate::text::{TextPaintOptions, TextPainter, TextRaster};
use anyhow::{Context, Result, bail, ensure};
#[path = "scopes.rs"]
pub mod scopes;
#[path = "auto_color.rs"]
pub mod auto_color;
use plastic_core::model::{ColorWork, Look, MediaKind, Project};
use plastic_core::motion;
use plastic_core::plan::{AudioSeg, Source, audio_segments, frame_count, plan_at, plan_code_frame};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_media::code::{AssetImage, CodeClip, VideoAsset, CodeRenderer, cache_dir, clip_key, renderer_key_with_fonts, user_fonts_fingerprint};
use plastic_media::encode::{Codec, Encoder, EncoderConfig};
use plastic_media::video::{Nv12, VideoSource};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, TryLockError};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[path = "r2_interchange.rs"]
mod interchange;
pub use interchange::{TimelineFormat, export_timeline, export_timeline_checked};
#[path = "r2_raster.rs"]
mod raster;
pub use raster::{ExtraVideo, GIF_PALETTES, GIF_RATES, GifDither, GifOptions, RasterFormat, RasterOptions};
use raster::RasterEncoder;
#[path = "r2_watermark.rs"]
mod watermark;
pub use watermark::{ImageMark, Place, Timecode, Watermark, burn_timecode};
#[path = "p5_code_workers.rs"]
mod code_workers;
#[path = "p5_code_overlap.rs"]
mod code_overlap;

type CodePixels = (u32, u32, Arc<Vec<u8>>);

/// Everything a frame needs besides the project: decoders, caches and the GPU.
type DecodeAhead = std::thread::JoinHandle<Result<(u32, u32, Vec<u8>)>>;

pub struct Frames {
    pub project: Arc<Project>,
    dir: PathBuf,
    gpu: Compositor,
    has_layout: bool,
    videos: HashMap<String, VideoSource>,
    stabilize: StabilizeCache,
    tracking: crate::fx::pin::Tracking,
    stabilized_media: HashSet<String>,
    retime: crate::fx::retime::Retime,
    has_source_mattes: bool,
    matte_cache: crate::source_mattes::Cache,
    matte_root: PathBuf,
    matte_cancel: Cancel,
    preview_video_probe: Option<PreviewVideoProbe>,
    exporting: bool,
    editing_proxies: bool,
    review_proxies: BTreeMap<String, PathBuf>,
    images: HashMap<String, Arc<Vec<u8>>>,
    code_keys: HashMap<String, String>,
    code_static_proofs: HashMap<String, bool>,
    code_stills: HashMap<String, CodePixels>,
    /// Graphics frames being decoded ahead of the frame that draws them (export).
    code_ahead: HashMap<PathBuf, DecodeAhead>,
    code_repair: CodeFrameWorker,
    code_cache: PathBuf,
    renderer_key: Option<String>,
    renderer_root: Option<PathBuf>,
    user_fonts: String,
    #[cfg(test)]
    user_fonts_dir: Option<PathBuf>,
    preview_code: bool,
    /// Size of a preview graphic capture relative to the graphic. The editor's quality setting lowers it.
    preview_scale: f64,
    preview_repairs: HashSet<PathBuf>,
    captions: CaptionPainter,
    /// Made for the first title: it scans every font on the computer.
    texts: Option<TextPainter>,
    text_cache: HashMap<String, Arc<TextRaster>>,
    luts: HashMap<u64, Arc<Vec<f32>>>,
    project_height: u32,
    /// Draw nothing for code frames that are not cached yet instead of failing (preview).
    pub skip_missing_code: bool,
    /// False renders with every grade, colour slider, LUT and adjustment grade off (`look --compare`).
    pub grades: bool,
    /// Set by `render` when it skipped an uncached code frame.
    pub skipped_code: bool,
}

impl Frames {
    pub fn new(project: Arc<Project>, dir: &Path, width: u32, height: u32) -> Result<Frames> {
        Self::with_hdr(project, dir, width, height, false)
    }

    pub fn with_hdr(project: Arc<Project>, dir: &Path, width: u32, height: u32, hdr: bool) -> Result<Frames> {
        let gpu = if hdr { Compositor::new_hdr(width, height)? } else { Compositor::new(width, height)? };
        Ok(Frames {
            project_height: project.canvas.height,
            has_layout: plastic_core::layout::has_controls(&project),
            has_source_mattes: crate::source_mattes::has_mattes(&project),
            stabilized_media: stabilized_media(&project),
            project,
            dir: dir.to_path_buf(),
            gpu,
            videos: HashMap::new(),
            stabilize: HashMap::new(),
            retime: Default::default(),
            tracking: Default::default(),
            matte_cache: Default::default(),
            matte_root: plastic_media::code::runtime_root(),
            matte_cancel: Cancel::new(),
            preview_video_probe: None,
            exporting: false,
            editing_proxies: false,
            review_proxies: BTreeMap::new(),
            images: HashMap::new(),
            code_keys: HashMap::new(),
            code_static_proofs: HashMap::new(),
            code_stills: HashMap::new(),
            code_ahead: HashMap::new(),
            code_repair: CodeFrameWorker::default(),
            code_cache: cache_dir(),
            renderer_key: None,
            renderer_root: None,
            user_fonts: String::new(),
            #[cfg(test)]
            user_fonts_dir: None,
            preview_code: false,
            preview_scale: FULL_PREVIEW_SCALE,
            preview_repairs: HashSet::new(),
            captions: CaptionPainter::new(),
            texts: None,
            text_cache: HashMap::new(),
            luts: HashMap::new(),
            skip_missing_code: false,
            grades: true,
            skipped_code: false,
        })
    }

    pub fn restarts(&self) -> u64 {
        self.videos.values().map(|v| v.restarts).sum::<u64>()
    }

    fn path(&self, media: &str) -> Result<PathBuf> {
        self.project.media_path(&self.dir, media).with_context(|| format!("unknown media {media}"))
    }


    fn fetch_videos<'a>(&mut self, requests: Vec<VideoRequest<'a>>) -> Result<VideoFrames<'a>> {
        if let Some(probe) = &self.preview_video_probe {
            for (revision, id, source) in probe.ready.try_iter() {
                if revision == probe.revision {
                    self.videos.entry(id).or_insert(source);
                }
            }
        }
        let mut jobs = self.video_jobs(requests);
        let fetch = |job: &mut VideoJob<'a>| job.fetch(&self.project, &self.dir, self.exporting, self.gpu.is_hdr());
        let results = std::thread::scope(|scope| {
            let Some((last, others)) = jobs.split_last_mut() else { return Vec::new() };
            let workers: Vec<_> = others.iter_mut().map(|job| scope.spawn(|| fetch(job))).collect();
            let last = fetch(last);
            workers.into_iter().map(|worker| worker.join().unwrap()).chain([last]).collect::<Vec<_>>()
        });
        let mut frames = HashMap::new();
        // Restore every source before returning a decode error; the caller may retry.
        self.restore_videos(jobs);
        for result in results {
            frames.extend(result?);
        }
        Ok(frames)
    }

    /// A source owns its pipes: read its requests in layer order, concurrently with other sources.
    fn video_jobs<'a>(&mut self, requests: Vec<VideoRequest<'a>>) -> Vec<VideoJob<'a>> {
        let mut jobs: Vec<VideoJob<'_>> = Vec::new();
        for (media, at) in requests {
            if let Some(job) = jobs.iter_mut().find(|job| job.media == media) {
                if !job.times.contains(&at) {
                    job.times.push(at);
                }
            } else {
                let (key, source) = match self.videos.remove_entry(media) {
                    Some((key, source)) => (key, Some(source)),
                    None => (media.to_owned(), None),
                };
                let use_original = self.stabilized_media.contains(media);
                let proxies = self.editing_proxies && !self.exporting && !use_original;
                let proxy = self.review_proxies.get(media).filter(|_| !use_original).cloned();
                jobs.push(VideoJob { media, key, times: vec![at], source, proxies, proxy });
            }
        }
        jobs
    }

    fn restore_videos(&mut self, jobs: Vec<VideoJob<'_>>) {
        for job in jobs {
            if let Some(source) = job.source {
                self.videos.insert(job.key, source);
            }
        }
    }

    fn image(&mut self, media: &str) -> Result<(u32, u32, Arc<Vec<u8>>)> {
        let Some(MediaKind::Image { width, height }) = self.project.media.get(media).map(|m| &m.kind) else {
            bail!("{media} is not an image");
        };
        let (w, h) = (*width, *height);
        if let Some(px) = self.images.get(media) {
            return Ok((w, h, px.clone()));
        }
        let px = Arc::new(decode_rgba(&self.path(media)?, w, h)?);
        self.images.insert(media.to_string(), px.clone());
        Ok((w, h, px))
    }

    fn current_user_fonts(&self) -> String {
        #[cfg(test)]
        if let Some(dir) = &self.user_fonts_dir {
            return plastic_media::code::user_fonts_fingerprint_in(dir);
        }
        user_fonts_fingerprint()
    }

    fn refresh_user_fonts(&mut self) -> Result<()> {
        let Some(root) = self.renderer_root.clone() else { return Ok(()) };
        let current = self.current_user_fonts();
        if current == self.user_fonts {
            return Ok(());
        }
        self.renderer_key = Some(renderer_key_with_fonts(&root, self.preview_code, &current)?);
        self.user_fonts = current;
        self.code_keys.clear();
        self.code_static_proofs.clear();
        self.code_stills.clear();
        self.code_repair = CodeFrameWorker::default();
        self.preview_repairs.clear();
        Ok(())
    }

    /// Points code-clip lookups at the renderer in `repo_root`, so cached frames can be found
    /// without pre-rendering (preview).
    pub fn use_code_renderer(&mut self, repo_root: &Path) -> Result<()> {
        self.matte_root = repo_root.into();
        self.renderer_root = Some(repo_root.into());
        self.preview_code = false;
        self.user_fonts = self.current_user_fonts();
        self.renderer_key = Some(renderer_key_with_fonts(repo_root, false, &self.user_fonts)?);
        self.code_keys.clear();
        self.code_stills.clear();
        Ok(())
    }

    /// Draws preview graphics at `percent` of the normal preview size, into their own `cache`.
    pub fn set_preview_quality(&mut self, percent: u32, cache: PathBuf) {
        self.preview_scale = FULL_PREVIEW_SCALE * f64::from(percent) / 100.0;
        self.code_cache = cache;
        self.code_static_proofs.clear();
        self.code_stills.clear();
        self.preview_repairs.clear();
    }

    pub fn use_preview_code_renderer(&mut self, repo_root: &Path, cache: PathBuf) -> Result<()> {
        self.matte_root = repo_root.into();
        self.renderer_root = Some(repo_root.into());
        self.preview_code = true;
        self.user_fonts = self.current_user_fonts();
        self.renderer_key = Some(renderer_key_with_fonts(repo_root, true, &self.user_fonts)?);
        self.code_keys.clear();
        self.code_stills.clear();
        self.code_cache = cache;
        Ok(())
    }

    /// Use current video proxies for this editor's timeline decoders.
    /// Call before the first render or background source probe.
    pub fn use_editing_proxies(&mut self) {
        self.editing_proxies = true;
    }

    /// Probe a bounded set of project sources before the first jump to a new
    /// source. This opens no video decoders and never blocks the first picture.
    pub fn probe_preview_videos(&mut self, cancel: Cancel) {
        if self.preview_video_probe.is_none() {
            self.matte_cancel = cancel.clone();
            let jobs = self.preview_video_jobs();
            let mut probe = PreviewVideoProbe::new(cancel);
            probe.update(jobs, false);
            self.preview_video_probe = Some(probe);
        }
    }

    fn preview_video_jobs(&self) -> Vec<PreviewVideoJob> {
        let mut seen = HashSet::new();
        self.project.tracks.iter().filter(|track| track.visible)
            .flat_map(|track| &track.items)
            .filter(|item| !item.hidden)
            .filter_map(|item| match &item.content {
                plastic_core::model::Content::Video { media, .. } => Some(media),
                _ => None,
            })
            .filter(|id| seen.insert(*id))
            .filter_map(|id| {
                let proxies = self.editing_proxies && !self.stabilized_media.contains(id);
                Some((id.clone(), video_path(&self.project, &self.dir, id, proxies)?))
            })
            .take(4)
            .collect()
    }

    pub fn code_key(&mut self, media: &str) -> Result<String> {
        self.refresh_user_fonts()?;
        if let Some(k) = self.code_keys.get(media) {
            return Ok(k.clone());
        }
        let content = clip_key(&self.code_clip(media)?)?;
        let renderer = self.renderer_key.as_deref().context("code frames need a pre-render context")?;
        let key = format!("{content}-{renderer}");
        self.code_keys.insert(media.to_string(), key.clone());
        Ok(key)
    }

    pub fn code_clip(&self, media: &str) -> Result<CodeClip<'_>> {
        clip_for(&self.project, &self.dir, media)
    }

    fn code_path(&mut self, media: &str, at: Time) -> Result<PathBuf> {
        let key = self.code_key(media)?;
        Ok(self.code_location(&key, at).0)
    }

    fn code_location(&self, key: &str, at: Time) -> (PathBuf, bool) {
        let dir = self.code_cache.join(key);
        let still = dir.join(STILL_CODE_FRAME);
        // Export already has the proof. Preview learns from the file that its
        // background worker publishes, without running Node on the editor thread.
        if self.code_static_proofs.get(key).copied()
            .unwrap_or_else(|| self.code_stills.contains_key(key) || still.is_file())
        {
            (still, true)
        } else {
            (dir.join(format!("{}.png", at.0)), false)
        }
    }

    /// Uncached graphics in this timeline frame, in layer order. Both the warmer and
    /// compositor use the same frame plan and content keys.
    pub fn missing_code_jobs(&mut self, frame: u64) -> Result<Vec<CodeFrameJob>> {
        let project = self.project.clone();
        let mut jobs = Vec::new();
        for layer in plan_code_frame(&project, frame) {
            if let Source::Code { media, at } = layer.source {
                let path = self.code_path(media, at)?;
                let needs_repair = self.preview_repairs.contains(&path) &&
                    !valid_code_png(&path, &self.code_clip(media)?, Some(self.preview_scale));
                if (!path.is_file() || needs_repair) && !jobs.iter().any(|job: &CodeFrameJob| job.path == path) {
                    jobs.push(CodeFrameJob {
                        project: project.clone(), dir: self.dir.clone(), media: media.into(), at, path,
                        scale: self.preview_scale,
                    });
                }
            }
        }
        Ok(jobs)
    }

    /// Swaps in an edited project and drops state derived from the previous project.
    pub fn set_project(&mut self, project: Arc<Project>) {
        let media_changed = self.project.media != project.media;
        // Prepared paths can otherwise outlive an explicit refresh of a source's analysis cache.
        self.stabilize.clear();
        self.retime = Default::default();
        let stabilized = stabilized_media(&project);
        if self.editing_proxies {
            for id in self.stabilized_media.symmetric_difference(&stabilized) {
                self.videos.remove(id);
            }
        }
        self.stabilized_media = stabilized;
        self.has_source_mattes = crate::source_mattes::has_mattes(&project);
        if media_changed {
            self.images.retain(|id, _| self.project.media.get(id) == project.media.get(id));
            self.videos.retain(|id, _| self.project.media.get(id) == project.media.get(id));
            self.gpu.invalidate_sources();
        }
        self.project_height = project.canvas.height;
        self.has_layout = plastic_core::layout::has_controls(&project);
        self.project = project;
        if self.preview_video_probe.is_some() {
            let jobs = self.preview_video_jobs();
            if let Some(probe) = &mut self.preview_video_probe {
                probe.update(jobs, media_changed);
            }
        }
        self.code_keys.clear();
        self.code_static_proofs.clear();
        self.code_stills.clear();
        self.code_repair = CodeFrameWorker::default();
        self.preview_repairs.clear();
        let _ = self.refresh_user_fonts();
        self.text_cache.clear();
        // An image file can be overwritten under the same id; images are cheap to reload.
        self.images.clear();
        self.gpu.invalidate_sources();
    }
}

type PreviewVideoJob = (String, PathBuf);
type PreviewVideoBatch = (u64, Vec<PreviewVideoJob>);

struct PreviewVideoProbe {
    requests: Option<Sender<PreviewVideoBatch>>,
    ready: Receiver<(u64, String, VideoSource)>,
    thread: Option<JoinHandle<()>>,
    revision: u64,
    jobs: Vec<PreviewVideoJob>,
}

impl PreviewVideoProbe {
    fn new(cancel: Cancel) -> Self {
        let (requests, pending) = channel::<PreviewVideoBatch>();
        let (done, ready) = channel();
        let thread = std::thread::spawn(move || {
            while let Ok((mut revision, jobs)) = pending.recv() {
                let mut jobs = jobs.into_iter();
                loop {
                    loop {
                        match pending.try_recv() {
                            Ok((new_revision, latest)) => {
                                revision = new_revision;
                                jobs = latest.into_iter();
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => return,
                        }
                    }
                    let Some((id, path)) = jobs.next() else { break };
                    if cancel.is_cancelled() {
                        return;
                    }
                    if let Ok(source) = VideoSource::open(&path)
                        && done.send((revision, id, source)).is_err()
                    {
                        return;
                    }
                }
            }
        });
        Self { requests: Some(requests), ready, thread: Some(thread), revision: 0, jobs: Vec::new() }
    }

    fn update(&mut self, jobs: Vec<PreviewVideoJob>, media_changed: bool) {
        if media_changed || self.jobs != jobs {
            self.revision = self.revision.wrapping_add(1);
            self.jobs = jobs;
            if let Some(requests) = &self.requests {
                let _ = requests.send((self.revision, self.jobs.clone()));
            }
        }
    }
}

impl Drop for PreviewVideoProbe {
    fn drop(&mut self) {
        drop(self.requests.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct VideoFrame {
    width: u32,
    height: u32,
    pts_time: i64,
    data: Nv12,
    /// BT.2020 HLG YCbCr, in P010 when `p010` (HDR export).
    hlg: bool,
    p010: bool,
}

type VideoRequest<'a> = (&'a str, Time);
type VideoFrames<'a> = HashMap<VideoRequest<'a>, VideoFrame>;

struct VideoJob<'a> {
    media: &'a str,
    key: String,
    times: Vec<Time>,
    source: Option<VideoSource>,
    proxies: bool,
    proxy: Option<PathBuf>,
}

/// Every source frame that these layers read, in layer order.
fn video_requests<'a: 'l, 'l>(layers: impl Iterator<Item = &'l plastic_core::plan::Layer<'a>>) -> Result<Vec<VideoRequest<'a>>> {
    let mut requests = Vec::new();
    for layer in layers {
        if let Source::Video { media, at } = layer.source {
            requests.push((media, at));
            if let Some(m) = layer.matte.filter(|_| layer.source_mask.is_none()) {
                requests.push((m.media.as_str(), matte_time(at, m.first)?));
            }
        }
        if matches!(layer.source, Source::Image { .. }) && layer.source_mask.is_none() && let Some(m) = layer.matte {
            requests.push((m.media.as_str(), Time::ZERO));
        }
    }
    Ok(requests)
}

impl<'a> VideoJob<'a> {
    fn fetch(&mut self, project: &Project, dir: &Path, exporting: bool, hdr: bool) -> Result<Vec<(VideoRequest<'a>, VideoFrame)>> {
        let proxies = self.proxies;
        let src = match &mut self.source {
            Some(src) => src,
            None => {
                let path = self.proxy.clone().or_else(|| video_path(project, dir, self.media, proxies))
                    .with_context(|| format!("unknown media {}", self.media))?;
                self.source.insert(open_video_source(
                    &path,
                    exporting,
                    proxies.then(|| self.times.first().copied()).flatten(),
                )?)
            }
        };
        if hdr {
            src.use_p010();
        }
        if self.times.len() > 2 {
            src.keep_recent();
        }
        self.times.iter().map(|&at| {
            let (index, data) = src.frame_at_with_index(at)?;
            Ok(((self.media, at), VideoFrame {
                width: src.width,
                height: src.height,
                pts_time: src.index.time(index).0,
                data,
                hlg: src.hlg,
                p010: src.p010,
            }))
        }).collect()
    }
}

pub fn stabilized_media(project: &Project) -> HashSet<String> {
    project.tracks.iter().flat_map(|t| &t.items).filter_map(|item| match &item.content {
        plastic_core::model::Content::Video { media, look, .. } if look.stabilize.is_some() => Some(media.clone()),
        _ => None,
    }).collect()
}

pub(crate) fn video_path(project: &Project, dir: &Path, id: &str, proxies: bool) -> Option<PathBuf> {
    if proxies && let Some(path) = plastic_media::proxy::preview_path(project, dir, id) {
        return Some(path);
    }
    plastic_media::proxy::conform_path(project, dir, id).or_else(|| project.media_path(dir, id))
}

fn export_video_path(
    project: &Project,
    dir: &Path,
    id: &str,
    stabilized: &HashSet<String>,
    review_proxies: Option<&BTreeMap<String, PathBuf>>,
) -> Option<PathBuf> {
    review_proxies
        .and_then(|r| r.get(id))
        .filter(|_| !stabilized.contains(id))
        .cloned()
        .or_else(|| video_path(project, dir, id, false))
}

fn is_hlg_media(path: &Path) -> bool {
    plastic_media::probe::probe(path)
        .ok()
        .and_then(|info| info.video)
        .is_some_and(|v| v.is_hlg())
}

/// Whether a visible video clip on the timeline uses HLG media (the iPhone's HDR video).
pub(crate) fn uses_hlg_video(
    project: &Project,
    dir: &Path,
    review_proxies: Option<&BTreeMap<String, PathBuf>>,
) -> bool {
    let stabilized = stabilized_media(project);
    let media: HashSet<&str> = project.tracks.iter().filter(|t| t.visible).flat_map(|t| &t.items)
        .filter(|item| !item.hidden && item.bound_matte().is_none())
        .filter_map(|item| match &item.content {
            plastic_core::model::Content::Video { media, .. } => Some(media.as_str()),
            _ => None,
        })
        .collect();
    media.into_iter()
        .filter_map(|id| export_video_path(project, dir, id, &stabilized, review_proxies))
        .any(|path| is_hlg_media(&path))
}

/// Whether a visible code graphic draws an HLG video asset. The legacy export tone-maps these
/// (`video_asset_frames`); the fast path would draw the raw BT.2020 samples as BT.709.
pub(crate) fn uses_hlg_code_assets(project: &Project, dir: &Path) -> bool {
    let media: HashSet<&str> = project.tracks.iter().filter(|t| t.visible).flat_map(|t| &t.items)
        .filter(|item| !item.hidden)
        .filter_map(|item| match &item.content {
            plastic_core::model::Content::Code { media, .. } => Some(media.as_str()),
            _ => None,
        })
        .collect();
    media.into_iter()
        .filter_map(|id| match project.media.get(id).map(|m| &m.kind) {
            Some(MediaKind::Code { assets, .. }) => Some(assets),
            _ => None,
        })
        .flat_map(|assets| assets.values())
        .filter(|a| matches!(project.media.get(a.media()).map(|m| &m.kind), Some(MediaKind::Video { .. })))
        .filter_map(|a| project.media_path(dir, a.media()))
        .any(|path| is_hlg_media(&path))
}

fn require_no_masked_hlg_clips(
    project: &Project,
    dir: &Path,
    range: &std::ops::Range<u64>,
    phase: Time,
    stabilized: &HashSet<String>,
    review_proxies: Option<&BTreeMap<String, PathBuf>>,
    cancel: &Cancel,
) -> Result<()> {
    use plastic_core::model::{Content, Track, TrackKind};
    let visual = |t: &Track| {
        t.visible && matches!(t.kind, TrackKind::Video | TrackKind::Caption | TrackKind::Layout)
    };
    let bound_targets: HashSet<&str> = project.tracks.iter().filter(|t| visual(t))
        .flat_map(|t| &t.items)
        .filter(|i| !i.hidden)
        .filter_map(|i| i.bound_matte().map(|(b, _)| b.clip.as_str()))
        .collect();
    let has_behind_subject = project.tracks.iter().filter(|t| visual(t))
        .flat_map(|t| &t.items)
        .any(|i| !i.hidden && i.behind_subject());

    let fps = project.canvas.fps;
    let per_frame = plastic_core::time::FLICKS_PER_SEC / i64::from(fps);
    let mut hlg_media: HashMap<&str, bool> = HashMap::new();
    let mut source_ranges: HashMap<&str, [Option<(Time, Time)>; 2]> = HashMap::new();
    let mut windows: Vec<(u64, u64)> = Vec::new();

    for track in project.tracks.iter().filter(|t| visual(t)) {
        for item in track.items.iter().filter(|i| !i.hidden && i.bound_matte().is_none()) {
            let Content::Video { media, look, .. } = &item.content else { continue };
            let has_matte = look.matte.is_some();
            let has_source_mattes = look.source_mattes.is_some();
            let has_bound = has_behind_subject && bound_targets.contains(item.id.as_str());
            if !has_matte && !has_source_mattes && !has_bound {
                continue;
            }
            let hlg = *hlg_media.entry(media.as_str()).or_insert_with(|| {
                export_video_path(project, dir, media, stabilized, review_proxies)
                    .is_some_and(|path| is_hlg_media(&path))
            });
            if !hlg {
                continue;
            }
            let bg = look.source_mattes.as_ref()
                .and_then(|m| m.background_removal.as_ref())
                .map(plastic_core::matte::authored_range)
                .transpose()?
                .flatten();
            let occ = if has_behind_subject {
                look.source_mattes.as_ref()
                    .and_then(|m| m.subject_occlusion.as_ref())
                    .map(plastic_core::matte::authored_range)
                    .transpose()?
                    .flatten()
            } else {
                None
            };
            if !has_matte && !has_bound && bg.is_none() && occ.is_none() {
                continue;
            }
            if bg.is_some() || occ.is_some() {
                source_ranges.insert(item.id.as_str(), [bg, occ]);
            }
            let prev = track.items.iter()
                .filter(|o| o.id != item.id && o.bound_matte().is_none() && (o.start, o.end) < (item.start, item.end))
                .max_by_key(|o| (o.start, o.end));
            let start_time = item.start - motion::preroll(prev, item).unwrap_or(Time::ZERO);
            if item.end < phase {
                continue;
            }
            let k_start = Time(start_time.0.saturating_sub(phase.0)).frame_ceil(fps).max(range.start);
            let k_end = (((item.end.0 - phase.0) / per_frame) as u64).saturating_add(1).min(range.end);
            if k_start < k_end {
                windows.push((k_start, k_end));
            }
        }
    }
    if windows.is_empty() {
        return Ok(());
    }
    windows.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (a, b) in windows {
        if let Some((_, last_b)) = merged.last_mut().filter(|(_, last_b)| a <= *last_b) {
            *last_b = (*last_b).max(b);
        } else {
            merged.push((a, b));
        }
    }
    for (a, b) in merged {
        for k in a..b {
            cancel.check()?;
            let t = Time::of_frame(k, fps) + phase;
            let mut plan = plan_at(project, t);
            if !source_ranges.is_empty() {
                let mut active: HashMap<&str, [Option<usize>; 2]> = HashMap::new();
                for layer in &plan {
                    if let Source::Video { at, .. } = layer.source
                        && let Some(&[bg, occ]) = source_ranges.get(layer.item.id.as_str())
                    {
                        let mask = [
                            bg.and_then(|(lo, hi)| (at >= lo && at <= hi).then_some(0)),
                            occ.and_then(|(lo, hi)| (at >= lo && at <= hi).then_some(1)),
                        ];
                        if mask[0].is_some() || mask[1].is_some() {
                            active.insert(layer.item.id.as_str(), mask);
                        }
                    }
                }
                if !active.is_empty() {
                    plan = plastic_core::plan::plan_with_source_masks(project, t, |id| {
                        active.get(id).copied().unwrap_or_default()
                    });
                }
            }
            for layer in &plan {
                if let Source::Video { media, .. } = layer.source
                    && (layer.source_mask.is_some() || layer.matte.is_some())
                    && hlg_media.get(media).copied().unwrap_or(false)
                {
                    bail!(
                        "clip {}: masks and cutouts on HDR video are not supported in an HDR export yet; export as H.264 for SDR",
                        layer.item.id
                    );
                }
            }
        }
    }
    Ok(())
}

fn matte_luma<'a>(data: &'a [u8], w: u32, h: u32, p010: bool) -> std::borrow::Cow<'a, [u8]> {
    if !p010 {
        return std::borrow::Cow::Borrowed(data);
    }
    let pixels = w as usize * h as usize;
    std::borrow::Cow::Owned(
        data.as_chunks::<2>()
            .0
            .iter()
            .take(pixels)
            .map(|&b| (u16::from_le_bytes(b) >> 8) as u8)
            .collect(),
    )
}

fn open_video_source(path: &Path, exporting: bool, preview_at: Option<Time>) -> Result<VideoSource> {
    if exporting {
        VideoSource::open_for_export(path)
    } else if let Some(at) = preview_at {
        VideoSource::open_preview_at(path, at)
    } else {
        VideoSource::open(path)
    }
}

fn matte_time(at: Time, first: Time) -> Result<Time> {
    Ok(Time(at.0.checked_sub(first.0).context("matte source time overflow")?))
}

pub(crate) fn clip_for<'a>(project: &'a Project, dir: &Path, media: &str) -> Result<CodeClip<'a>> {
    let Some(MediaKind::Code { source, width, height, assets }) = project.media.get(media).map(|m| &m.kind) else {
        bail!("{media} is not a code clip");
    };
    let mut images = BTreeMap::new();
    for (name, asset) in assets {
        let id = asset.media();
        let (width, height, video) = match project.media.get(id).map(|m| &m.kind) {
            Some(MediaKind::Image { width, height }) => (*width, *height, None),
            Some(MediaKind::Video { width, height, duration, .. }) => (*width, *height, Some(VideoAsset { duration: duration.secs(), offset: asset.offset(), looping: asset.looping() })),
            _ => bail!("code asset {name} -> {id} is not an image or video"),
        };
        let path = project.media_path(dir, id).with_context(|| format!("unknown media {id}"))?;
        images.insert(name.clone(), AssetImage { path, width, height, video, matte: asset.matte() });
    }
    Ok(CodeClip { source, width: *width, height: *height, fps: project.canvas.fps, assets: images })
}

impl Frames {
    /// The per-layer baked grade or preset-only LUT, or None when neutral.
    fn layer_lut(&mut self, look: &Look, adjustments: &[&ColorWork]) -> Option<(u64, Arc<Vec<f32>>, f32)> {
        use plastic_core::color::{GradeChain, Lut, LutSource, LutStage, Sliders, Step, bake_steps, preset_lut};
        let active = |wheels: Option<&plastic_core::model::Grade>, curves: Option<&plastic_core::color::Curves>, lut: Option<&Lut>| {
            wheels.is_some_and(|g| g.saturation != 1.0 || [&g.offset, &g.lift, &g.gamma, &g.gain].iter().any(|c| !c.is_neutral()))
                || curves.is_some_and(|c| c != &plastic_core::color::Curves::default())
                || lut.is_some_and(|l| l.intensity > 0.0)
        };
        let own = active(look.grade.as_ref(), look.color.curves.as_ref(), look.color.lut.as_ref());
        let needs_bake = own || adjustments.iter().any(|a| a.sliders.as_ref().is_some_and(|s| s != &Sliders::default()) || active(a.wheels.as_ref(), a.curves.as_ref(), a.lut.as_ref()));
        let selected = if needs_bake { adjustments.iter().find_map(|a| a.preset.as_ref()) } else { adjustments.first().and_then(|a| a.preset.as_ref()) };
        if !needs_bake && selected.is_none() {
            return None;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&serde_json::to_string(&(&look.grade, &look.color.curves, &look.color.lut, adjustments)).unwrap_or_default(), &mut hasher);
        let key = std::hash::Hasher::finish(&hasher);
        let intensity = if needs_bake { 1.0 } else { selected?.1.clamp(0.0, 1.0) };
        if let Some(l) = self.luts.get(&key) {
            return Some((key, l.clone(), intensity));
        }
        // Only the nearest adjustment carrying a preset contributes it (the reference editor).
        let preset = selected.map(|(name, intensity)| Lut {
            source: LutSource::Preset { name: name.clone() },
            intensity: *intensity,
            stage: LutStage::Look,
        });
        let mut steps = Vec::new();
        if own {
            steps.push(Step::Chain(GradeChain { wheels: look.grade.as_ref(), curves: look.color.curves.as_ref(), lut: look.color.lut.as_ref() }));
        }
        let mut preset_applied = false;
        for a in adjustments {
            if let Some(s) = a.sliders.as_ref().filter(|s| *s != &Sliders::default()) {
                steps.push(Step::Sliders(s));
            }
            if active(a.wheels.as_ref(), a.curves.as_ref(), a.lut.as_ref()) {
                steps.push(Step::Chain(GradeChain { wheels: a.wheels.as_ref(), curves: a.curves.as_ref(), lut: a.lut.as_ref() }));
            }
            if a.preset.is_some() && !preset_applied {
                if let Some(p) = &preset {
                    steps.push(Step::Chain(GradeChain { wheels: None, curves: None, lut: Some(p) }));
                }
                preset_applied = true;
            }
        }
        let baked = Arc::new(if needs_bake {
            bake_steps(&steps, plastic_core::color::LUT_SIZE)
        } else {
            preset_lut(&selected?.0)?.into_iter().flat_map(|[r, g, b]| [r, g, b, 1.0]).collect()
        });
        if self.luts.len() > 64 {
            self.luts.clear();
        }
        self.luts.insert(key, baked.clone());
        Some((key, baked, intensity))
    }

    /// Starts decoding the graphics frames that `t` will draw, so `render_at(t)` finds them ready.
    fn decode_code_ahead(&mut self, t: Time) {
        let project = self.project.clone();
        for layer in plan_at(&project, t) {
            let Source::Code { media, at } = layer.source else { continue };
            let Ok(key) = self.code_key(media) else { continue };
            if self.code_stills.contains_key(&key) {
                continue;
            }
            let (path, _) = self.code_location(&key, at);
            if self.code_ahead.len() >= 64 {
                continue;
            }
            self.code_ahead.entry(path.clone()).or_insert_with(|| std::thread::spawn(move || decode_png_premultiplied(&path)));
        }
    }

    /// Return straight alpha from `render` instead of a canvas flattened onto black.
    pub fn straight_alpha(&mut self, on: bool) {
        self.gpu.straight_alpha = on;
    }

    /// Renders output frame `k` and returns the RGBA canvas.
    pub fn render(&mut self, k: u64) -> Result<&[u8]> {
        self.render_at(Time::of_frame(k, self.project.canvas.fps))
    }

    fn render_at(&mut self, t: Time) -> Result<&[u8]> {
        let project = self.project.clone();
        let (cw, ch) = (self.gpu.width, self.gpu.height);
        let design = ch as f32 / 1080.0;
        let layout = self.has_layout.then(|| plastic_core::layout::Frame::at(&project, t));
        let preview_code = self.preview_code;
        let mut plan = plan_at(&project, t);
        let masks = if !self.has_source_mattes {
            crate::source_mattes::FrameMasks::default()
        } else {
            let masks = self.matte_cache.prepare(&project, &plan, &self.dir, &self.matte_root, &self.matte_cancel)?;
            if !masks.pixels.is_empty() {
                plan = plastic_core::plan::plan_with_source_masks(&project, t, |id| masks.for_item(id));
            }
            for id in &masks.changed_sources {
                self.videos.remove(*id);
                self.images.remove(*id);
            }
            if !masks.changed_sources.is_empty() {
                self.gpu.invalidate_sources();
                if self.preview_video_probe.is_some() {
                    let jobs = self.preview_video_jobs();
                    if let Some(probe) = &mut self.preview_video_probe {
                        probe.update(jobs, true);
                    }
                }
            }
            masks
        };
        let layers: Vec<_> = plan.into_iter().enumerate().map(|(n, layer)| {
            let mut base = layer.look.cloned().unwrap_or_default();
            if !layer.transition_in_enabled {
                base.transition_in = None;
            }
            if layer.echo && base.fx.echo.is_some_and(|echo| echo.mode == plastic_core::fx::EchoMode::Lighten) {
                base.blend = plastic_core::model::BlendMode::Lighten;
            }
            let fx = motion::transition(&base, layer.transition_start, layer.item.end, layer.item.start + layer.local, cw, ch);
            (n, layer, base, fx)
        }).collect();
        self.skipped_code = false;
        let mut pending: Vec<Pending> = Vec::with_capacity(layers.len());
        let mut live_images = HashSet::new();
        let mut live_code_stills = HashSet::new();
        let mut live_videos = HashSet::new();
        let mut live_texts = HashSet::new();
        let video_requests = video_requests(layers.iter().map(|(_, layer, ..)| layer))?;
        live_videos.extend(video_requests.iter().map(|&(media, _)| media));
        let mut stills = HashMap::new();
        if self.preview_code {
            for (_, layer, ..) in &layers {
                if let Source::Image { media } = layer.source
                    && !self.images.contains_key(media)
                    && !stills.contains_key(media)
                {
                    stills.insert(media, self.path(media)?);
                }
            }
        }
        let video_frames = std::thread::scope(|scope| -> Result<_> {
            let decode = (!stills.is_empty()).then(|| scope.spawn(move || {
                stills.into_iter().map(|(id, path)| (id, decode_png_premultiplied(&path))).collect::<Vec<_>>()
            }));
            let video = self.fetch_videos(video_requests)?;
            if let Some(decode) = decode {
                for (id, pixels) in decode.join().map_err(|_| anyhow::anyhow!("still image worker panicked"))? {
                    if let Ok((w, h, pixels)) = pixels
                        && matches!(project.media.get(id).map(|m| &m.kind), Some(MediaKind::Image { width, height }) if (*width, *height) == (w, h))
                    {
                        self.images.insert(id.into(), Arc::new(pixels));
                    }
                }
            }
            Ok(video)
        })?;
        let mut subjects = Vec::new();
        // Keep v2 speech above its subject cutout,
        // without promoting it above unrelated titles or adjustment tracks.
        let last_subject = layers.iter().rev().find_map(|(n, l, ..)| {
            (matches!(l.source, Source::Video { .. })
                && (l.source_mask.is_some() || l.matte.is_some_and(|m| !m.invert))).then_some(*n)
        });
        let mut front_captions: Vec<(usize, Pending)> = Vec::new();
        let mut backdrop_words: Vec<Pending> = Vec::new();
        for (n, layer, base, fx) in &layers {
            while let Some(i) = front_captions.iter().position(|(after, _)| after < n) {
                pending.push(front_captions.remove(i).1);
            }
            let item = layer.item;
            // Keyframes replace static values; a transition then moves, scales, fades or crops on top.
            let anim = motion::animate(base, layer.local);
            let mut look = base.clone();
            look.transform.x = anim.x + fx.dx / design;
            look.transform.y = anim.y + fx.dy / design;
            look.transform.scale = anim.scale * fx.scale;
            look.transform.rotation = anim.rotation + fx.rotation;
            look.opacity = anim.opacity * fx.opacity;
            if let Some(dim) = layout.as_ref().and_then(|frame| frame.dim) { look.opacity *= dim; }
            look.radius_px = anim.radius;
            look.opacity *= layer.fade;
            look.crop = anim.crop;
            if let Some(c) = fx.crop {
                // A wipe uncovers what the item's own crop left.
                let (w, h) = (100.0 - look.crop.left - look.crop.right, 100.0 - look.crop.top - look.crop.bottom);
                look.crop.left += w * c.left / 100.0;
                look.crop.right += w * c.right / 100.0;
                look.crop.top += h * c.top / 100.0;
                look.crop.bottom += h * c.bottom / 100.0;
            }
            look.fx.stretch = (anim.stretch != [1.0, 1.0]).then(|| plastic_core::fx::Stretch { x: anim.stretch[0].into(), y: anim.stretch[1].into() });
            let mut sliders = if self.grades { base.color.sliders.clone() } else { None };
            if [fx.exposure, fx.temperature, fx.tint, fx.contrast, fx.saturation, fx.gamma].iter().any(Option::is_some) {
                let mut s = sliders.unwrap_or_default();
                if let Some(v) = fx.exposure { s.exposure = v; }
                if let Some(v) = fx.temperature { s.temperature = v; }
                if let Some(v) = fx.tint { s.tint = v; }
                if let Some(v) = fx.contrast { s.contrast = v; }
                if let Some(v) = fx.saturation { s.saturation = v; }
                if let Some(v) = fx.gamma { s.gamma = v; }
                sliders = Some(s);
            }
            let graded = self.grades && !matches!(layer.source, Source::Caption { .. });
            let lut = if graded { self.layer_lut(base, &layer.adjustments) } else { None };
            let deflicker = match (&layer.source, base.fx.deflicker) {
                (Source::Video { media, at }, Some(d)) => Some(plastic_media::deflicker::gain(&self.dir, &self.path(media)?, d.amount, *at)?),
                _ => None,
            };
            let video_at = match layer.source { Source::Video { at, .. } => Some(at), _ => None };
            let tracked = self.tracking.layer(&self.dir, &crate::fx::Layer { project: &project, item, look: base, local: layer.local, canvas: (cw, ch) },
                video_at, &mut |media, settings, at| stabilized(&mut self.stabilize, &self.dir, &project, media, settings, at))?;
            let media_fx = |px: Owned, key: String, version: u64, mut look: Look, stabilize: Option<plastic_media::stabilize::Sample>| {
                let clip_rect = layout.as_ref().and_then(|frame| {
                    let rect = frame.slot(layer.track_id).map(|slot| {
                        let (w, h) = px.size();
                        let source = match layer.source {
                            Source::Code { media, .. } if preview_code => match &project.media[media].kind {
                                MediaKind::Code { width, height, .. } => (*width, *height),
                                _ => (w, h),
                            },
                            _ => (w, h),
                        };
                        plastic_core::layout::cover(&mut look.transform, slot, (cw, ch), source, f64::from(design));
                        plastic_core::layout::clip_rect(slot, frame.zoom, (cw, ch))
                    });
                    if let Some(zoom) = frame.zoom {
                        plastic_core::layout::zoom(&mut look.transform, zoom, (cw, ch), f64::from(design));
                    }
                    rect
                });
                Pending {
                    key,
                    version,
                    px,
                    look,
                    fit: true,
                    logical_size: None,
                    nudge_y: 0.0,
                    alpha: 1.0,
                    sliders: sliders.clone(),
                    lut: lut.clone(),
                    blend: base.blend,
                    blur: anim.blur,
                    post: None,
                    transition: (fx.shader != 0).then_some((fx.shader, fx.shader_progress, fx.shader_invert)),
                    matte_item: layer.matte_only.then(|| item.id.clone()),
                    track_matte: layer.track_matte.clone(),
                    clip_rect,
                    source_uv: stabilize.map(|s| s.uv),
                    fx: crate::fx::input::deflicker(
                        crate::fx::pin::finish(
                            crate::fx::prepare(&crate::fx::Layer { project: &project, item, look: tracked.look.as_ref().unwrap_or(base), local: layer.local, canvas: (cw, ch) }),
                            &tracked, stabilize.as_ref()),
                        deflicker),
                }
            };
            match &layer.source {
                Source::Video { media, at } => {
                    let source_uv = base.stabilize.map(|settings| stabilized(&mut self.stabilize, &self.dir, &project, media, settings, *at)).transpose()?;
                    let clip = crate::fx::retime::Clip { project: &project, dir: &self.dir, item, local: layer.local, at: *at, exporting: self.exporting };
                    let retimed = self.retime.fetch(&clip, self.videos.get_mut(*media))?;
                    let VideoFrame { width: w, height: h, pts_time: i, data, hlg, p010 } = &video_frames[&(*media, *at)];
                    let (w, h, i, data, hlg, p010) = match &retimed {
                        Some(f) => (f.width, f.height, &f.version, &f.data, f.hlg, f.p010),
                        None => (*w, *h, i, data, *hlg, *p010),
                    };
                    // ponytail: masks and cutouts produce 8-bit SDR RGBA on the CPU, so HDR exports disallow them on HLG clips.
                    ensure!(!(self.gpu.is_hdr() && hlg) || (layer.source_mask.is_none() && layer.matte.is_none()),
                        "clip {}: masks and cutouts on HDR video are not supported in an HDR export yet; export as H.264 for SDR", item.id);
                    if let Some(mask) = layer.source_mask.map(|index| &masks.pixels[index]) {
                        let px = crate::source_mattes::mask_nv12(data, w, h, mask, hlg);
                        subjects.push(pending.len());
                        let mut version = std::collections::hash_map::DefaultHasher::new();
                        (i, mask.version).hash(&mut version);
                        pending.push(media_fx(Owned::Rgba(w, h, Arc::new(px)), format!("authored:{media}:{n}"), version.finish(), look, source_uv));
                        continue;
                    }
                    match layer.matte {
                        // A cutout: alpha comes from the person matte at the same source time.
                        Some(m) => {
                            let VideoFrame { width: mw, height: mh, pts_time: mi, data: mdata, p010: mp010, .. } =
                                &video_frames[&(m.media.as_str(), matte_time(*at, m.first)?)];
                            let (mw, mh) = (*mw, *mh);
                            let mluma = matte_luma(mdata, mw, mh, *mp010);
                            let px = if hlg {
                                plastic_media::matte::hlg_nv12_with_matte(data, w, h, &mluma, mw, mh, m.invert)
                            } else {
                                plastic_media::matte::nv12_with_matte(data, w, h, &mluma, mw, mh, m.invert)
                            };
                            if !m.invert {
                                subjects.push(pending.len());
                            }
                            // The cutout depends on the matte frame as well as the source frame.
                            let mut version = std::collections::hash_map::DefaultHasher::new();
                            (&m.media, m.invert, i, mi).hash(&mut version);
                            pending.push(media_fx(Owned::Rgba(w, h, Arc::new(px)), format!("vm:{media}:{n}"), version.finish(), look, source_uv));
                        }
                        None if hlg => pending.push(media_fx(Owned::Hlg(w, h, data.clone(), p010), format!("v:{media}:{n}"), *i as u64, look, source_uv)),
                        None => pending.push(media_fx(Owned::Nv12(w, h, data.clone()), format!("v:{media}:{n}"), *i as u64, look, source_uv)),
                    }
                }
                Source::Image { media } => {
                    live_images.insert(*media);
                    let (w, h, px) = self.image(media)?;
                    if let Some(mask) = layer.source_mask.map(|index| &masks.pixels[index]) {
                        let masked = crate::source_mattes::mask_rgba(&px, w, h, &mask.data, mask.width, mask.height);
                        pending.push(media_fx(Owned::Rgba(w, h, Arc::new(masked)), format!("authored:{media}:{n}"), mask.version, look, None));
                    } else if let Some(m) = layer.matte {
                        let VideoFrame { width: mw, height: mh, data, p010: mp010, .. } = &video_frames[&(m.media.as_str(), Time::ZERO)];
                        let mluma = matte_luma(data, *mw, *mh, *mp010);
                        let masked = crate::source_mattes::mask_rgba(&px, w, h, &mluma, *mw, *mh);
                        pending.push(media_fx(Owned::Rgba(w, h, Arc::new(masked)), format!("im:{media}:{}", m.media), 0, look, None));
                    } else {
                        pending.push(media_fx(Owned::Rgba(w, h, px), format!("i:{media}"), 0, look, None));
                    }
                }
                Source::Code { media, at } => {
                    if self.skip_missing_code && self.renderer_key.is_none() {
                        self.skipped_code = true;
                        continue;
                    }
                    let key = self.code_key(media)?;
                    let (path, still) = self.code_location(&key, *at);
                    if self.skip_missing_code && !path.exists() {
                        self.skipped_code = true;
                        continue;
                    }
                    let ahead = self.code_ahead.remove(&path);
                    let decoded = if let Some(px) = self.code_stills.get(&key) {
                        if let Some(ahead) = ahead {
                            let _ = ahead.join();
                        }
                        Ok(px.clone())
                    } else {
                        let prefetched = ahead.and_then(|decode| decode.join().ok()?.ok());
                        let pixels = match prefetched {
                            Some(px) => Ok(px),
                            None => {
                                // macOS or a cleanup tool can empty ~/Library/Caches during a long export.
                                if self.exporting && !path.exists()
                                    && let Some(root) = self.renderer_root.clone()
                                {
                                    let clip = clip_for(&project, &self.dir, media)?;
                                    self.code_repair.render(&clip, *at, &path, &root, &self.matte_cancel,
                                        CodeCapture::Export { hardware: true, media, events: None })?;
                                }
                                decode_ahead_or_read(&path, None)
                            }
                        };
                        pixels.and_then(|(w, h, px)| {
                            if self.preview_code && let Some(MediaKind::Code { width, height, .. }) =
                                project.media.get(*media).map(|entry| &entry.kind)
                                && !code_png_size((*width, *height), (w, h), Some(self.preview_scale))
                            {
                                bail!("incorrect preview PNG dimensions");
                            }
                            Ok((w, h, Arc::new(px)))
                        })
                    };
                    let pixels = match decoded {
                        Ok(decoded) => decoded,
                        Err(_) if self.preview_code => {
                            self.preview_repairs.insert(path);
                            self.skipped_code = true;
                            continue;
                        }
                        Err(err) => return Err(err).with_context(|| format!("code frame {} (run the code pre-render)", path.display())),
                    };
                    self.preview_repairs.remove(&path);
                    if still {
                        live_code_stills.insert(key.clone());
                        self.code_stills.entry(key.clone()).or_insert_with(|| pixels.clone());
                    }
                    let (w, h, px) = pixels;
                    let version = if still { 0 } else { at.0 as u64 };
                    let mut p = media_fx(Owned::Rgba(w, h, px), format!("c:{}:{key}", item.id), version, look, None);
                    if self.preview_code
                        && let Some(MediaKind::Code { width, height, .. }) = project.media.get(*media).map(|m| &m.kind)
                    {
                        p.logical_size = Some((*width, *height));
                    }
                    // the reference editor only applies layer blur and rounding to video and images.
                    p.blur = 0.0;
                    p.look.radius_px = 0.0;
                    pending.push(p);
                }
                Source::Text { text, style } => {
                    let (resolved_text, tfx) = motion::text_frame(text, style, layer.local, item.end - item.start);
                    let style = &*tfx.map_or(std::borrow::Cow::Borrowed(*style), |f| f.style(style));
                    let chars = tfx.and_then(|f| f.chars);
                    let shown = chars.map_or(u32::MAX, |c| (c * 10_000.0) as u32);
                    let options = TextPaintOptions { chars, box_radius: base.radius_px, blur: tfx.map_or(0.0, |f| f.blur), border_progress: tfx.and_then(|f| f.border_progress), letters: tfx.and_then(|f| f.letters) };
                    let mut hash = std::collections::hash_map::DefaultHasher::new();
                    (&resolved_text, serde_json::to_string(style)?, shown, options.box_radius.to_bits(), options.blur.to_bits(), options.border_progress.map(f32::to_bits), options.letters.map(|l| (l.wave, l.p.to_bits()))).hash(&mut hash);
                    let cache_key = format!("{}#{}", item.id, hash.finish());
                    live_texts.insert(cache_key.clone());
                    let raster = match self.text_cache.get(&cache_key) {
                        Some(r) => r.clone(),
                        None => {
                            let r = Arc::new(self.texts.get_or_insert_with(TextPainter::new).paint(&resolved_text, style, cw, ch, options));
                            self.text_cache.insert(cache_key.clone(), r.clone());
                            r
                        }
                    };
                    if let Some(f) = tfx {
                        look.transform.x += f.dx / design;
                        look.transform.y += f.dy / design;
                        look.transform.scale *= f.scale;
                        look.transform.rotation += f.rotation;
                        look.opacity *= f.opacity;
                    }
                    // Text draws at its own size (no contain fit) and takes no blur or rounded corners.
                    look.radius_px = 0.0;
                    let mut p = media_fx(Owned::Text(raster), format!("x:{cache_key}"), shown as u64, look, None);
                    p.fit = false;
                    p.blur = 0.0;
                    pending.push(p);
                }
                Source::Shader(sh) => {
                    let dur = (item.end - item.start).secs().max(1e-6) as f32;
                    let time = layer.local.secs() as f32;
                    let ramp = |f: f32, x: f32| if f > 0.0 { (x / f).clamp(0.0, 1.0) } else { 1.0 };
                    let weight = sh.amount.clamp(0.0, 1.0) * ramp(sh.fade_in, time).min(ramp(sh.fade_out, dur - time));
                    let region = match sh.region {
                        plastic_core::model::ShaderRegion::All => 0,
                        plastic_core::model::ShaderRegion::Subject => 1,
                        plastic_core::model::ShaderRegion::Background => 2,
                    };
                    let mut post = Pending::post(format!("s:{}", item.id), PendingPost::Shader { source: sh.source.clone(), params: sh.params_at(layer.local), time, duration: dur, weight, region });
                    post.track_matte = layer.track_matte.clone();
                    pending.push(post);
                }
                Source::Effects(list) => {
                    let effects = crate::pass::Effects::from_placement(
                        list, t.secs() as f32, layer.local.secs() as f32, (item.end - item.start).secs() as f32,
                    );
                    pending.push(Pending::post(format!("e:{}", item.id), PendingPost::Effects(effects)));
                }
                Source::Caption { text, style, words, since_start } => {
                    let input = crate::caption::CaptionInput { text, words, style, since_start: *since_start, project_height: self.project_height };
                    let caption_layer = |frame: crate::caption::CaptionFrame, protected: bool| {
                        let mut look = Look::default();
                        look.transform.x = frame.x / design;
                        look.transform.y = frame.y / design;
                        look.transform.scale = frame.scale;
                        look.crop = style.overrides.crop.unwrap_or_default();
                        if let Some(transform) = style.transform {
                            look.transform.rotation = transform.rotation;
                        }
                        look.opacity = frame.opacity;
                        if let Some(dim) = layout.as_ref().and_then(|frame| frame.dim) { look.opacity *= dim; }
                        let raster = frame.raster;
                        Pending {
                            key: if protected { format!("tf:{}", item.id) } else { format!("t:{}", item.id) },
                            version: Arc::as_ptr(&raster) as u64,
                            px: Owned::Caption(raster),
                            look,
                            fit: false,
                            logical_size: None,
                            nudge_y: 0.0,
                            alpha: 1.0,
                            sliders: None,
                            lut: None,
                            blend: style.overrides.blend.unwrap_or_default(),
                            blur: 0.0,
                            post: None,
                            transition: None,
                            clip_rect: None,
                            source_uv: None,
                            fx: None,
                            matte_item: None,
                            track_matte: None,
                        }
                    };
                    if !crate::caption::is_editorial_preset(&style.preset) {
                        let Some(frame) = self.captions.paint_depth(&input, cw, ch, layer.caption_foreground) else { continue };
                        pending.push(caption_layer(frame, layer.caption_foreground));
                        continue;
                    }
                    if layer.caption_foreground { continue; }
                    let Some(frame) = self.captions.paint(&input, cw, ch) else { continue };
                    let front = caption_layer(frame, true);
                    let behind = item.behind_subject();
                    if behind && last_subject.is_some()
                        && let Some(word) = self.captions.paint_editorial_backdrop(&input, cw, ch) {
                        backdrop_words.push(caption_layer(word, false));
                    }
                    if let Some(after) = last_subject.filter(|&after| behind && after > *n) {
                        front_captions.push((after, front));
                    } else {
                        pending.push(front);
                    }
                }
            }
        }
        if let Some(&at) = subjects.last().filter(|_| !backdrop_words.is_empty()) {
            let count = backdrop_words.len();
            pending.splice(at..at, backdrop_words);
            *subjects.last_mut().expect("the subject index was just read") += count;
        }
        pending.extend(front_captions.into_iter().map(|(_, front)| front));
        self.images.retain(|id, _| live_images.contains(id.as_str()));
        self.code_stills.retain(|key, _| live_code_stills.contains(key));
        self.text_cache.retain(|id, _| live_texts.contains(id));
        for (id, source) in &mut self.videos {
            if !live_videos.contains(id.as_str()) {
                source.park();
            }
        }
        let draws: Vec<DrawLayer> = pending
            .iter()
            .map(|p| DrawLayer {
                key: &p.key,
                version: p.version,
                pixels: match &p.px {
                    Owned::Nv12(w, h, d) => Pixels::Nv12 { width: *w, height: *h, data: d },
                    Owned::Hlg(w, h, d, p010) => Pixels::Hlg { width: *w, height: *h, data: d, p010: *p010 },
                    Owned::Rgba(w, h, d) => Pixels::Rgba { width: *w, height: *h, data: d },
                    Owned::Caption(c) => Pixels::Rgba { width: c.width, height: c.height, data: &c.rgba },
                    Owned::Text(t) => Pixels::Rgba { width: t.width, height: t.height, data: &t.rgba },
                },
                look: &p.look,
                fit: p.fit,
                nudge_y: p.nudge_y,
                alpha: p.alpha,
                fx: LayerFx {
                    logical_size: p.logical_size,
                    sliders: p.sliders.as_ref(),
                    lut: p.lut.as_ref().map(|(k, d, _)| (*k, d.as_slice())),
                    lut_intensity: p.lut.as_ref().map(|(_, _, intensity)| *intensity),
                    blend: p.blend,
                    blur: p.blur,
                    transition: p.transition,
                    clip_rect: p.clip_rect,
                    source_uv: p.source_uv,
                    pro: p.fx.as_ref(),
                    matte_only: p.matte_item.is_some(),
                    track_matte: p.track_matte.as_ref().map(|m| crate::gpu::MatteUse {
                        layer: pending.iter().position(|q| q.matte_item.as_deref().is_some_and(|id| m.uses(id))),
                        luma: m.mode == plastic_core::fx::MatteMode::Luma,
                        invert: m.invert,
                    }),
                    post: p.post.as_ref().map(|post| match post {
                        PendingPost::Shader { source, params, time, duration, weight, region } => crate::pass::Post::Shader(crate::pass::ShaderPass {
                            source,
                            params,
                            time: *time,
                            duration: *duration,
                            weight: *weight,
                            region: *region,
                            matte: None,
                        }),
                        PendingPost::Effects(e) => crate::pass::Post::Effects(*e),
                    }),
                },
            })
            .collect();
        self.gpu.render_with_subjects(&draws, &subjects)
    }
}

/// Prepared motion data per source file and settings.
pub(crate) type StabilizeCache = HashMap<(PathBuf, String), plastic_media::stabilize::Prepared>;

pub(crate) fn stabilized(
    cache: &mut StabilizeCache, dir: &Path, project: &Project,
    media: &str, settings: plastic_core::stabilize::Stabilize, at: Time,
) -> Result<plastic_media::stabilize::Sample> {
    let source = project.media_path(dir, media).with_context(|| format!("unknown media {media}"))?;
    let key = (source.clone(), serde_json::to_string(&settings)?);
    if !cache.contains_key(&key) {
        let analysis = plastic_media::stabilize::load_model(dir, &source, settings.model)
            .with_context(|| format!("loading stabilization analysis for {}", source.display()))?;
        let prepared = analysis.prepare(settings)
            .with_context(|| format!("preparing stabilization for {}", source.display()))?;
        cache.insert(key.clone(), prepared);
    }
    Ok(cache.get(&key).expect("prepared stabilization inserted").sample_at(at))
}

/// One layer ready for the GPU.
struct Pending {
    key: String,
    version: u64,
    px: Owned,
    look: Look,
    fit: bool,
    logical_size: Option<(u32, u32)>,
    nudge_y: f32,
    alpha: f32,
    sliders: Option<plastic_core::color::Sliders>,
    lut: Option<(u64, Arc<Vec<f32>>, f32)>,
    blend: plastic_core::model::BlendMode,
    blur: f32,
    post: Option<PendingPost>,
    transition: Option<(u32, f32, bool)>,
    clip_rect: Option<[f64; 4]>,
    source_uv: Option<[[f32; 3]; 2]>,
    fx: Option<crate::fx::Prepared>,
    /// The item another layer names in `trackMatte`; set on layers that only shape others.
    matte_item: Option<String>,
    track_matte: Option<plastic_core::fx::TrackMatte>,
}

enum PendingPost {
    Shader { source: String, params: BTreeMap<String, Vec<f32>>, time: f32, duration: f32, weight: f32, region: u32 },
    Effects(crate::pass::Effects),
}

impl Pending {
    /// A full-frame pass; its pixels are a placeholder the compositor ignores.
    fn post(key: String, post: PendingPost) -> Pending {
        Pending {
            key,
            version: 0,
            px: Owned::Rgba(1, 1, Arc::new(vec![0; 4])),
            look: Look::default(),
            fit: true,
            logical_size: None,
            nudge_y: 0.0,
            alpha: 1.0,
            sliders: None,
            lut: None,
            blend: Default::default(),
            blur: 0.0,
            post: Some(post),
            transition: None,
            clip_rect: None,
            source_uv: None,
            fx: None,
            matte_item: None,
            track_matte: None,
        }
    }
}



enum Owned {
    Nv12(u32, u32, Arc<Vec<u8>>),
    /// BT.2020 HLG YCbCr; P010 when the flag is set.
    Hlg(u32, u32, Arc<Vec<u8>>, bool),
    Rgba(u32, u32, Arc<Vec<u8>>),
    Caption(Arc<crate::caption::CaptionRaster>),
    Text(Arc<TextRaster>),
}

impl Owned {
    fn size(&self) -> (u32, u32) {
        match self {
            Owned::Nv12(w, h, _) | Owned::Rgba(w, h, _) | Owned::Hlg(w, h, _, _) => (*w, *h),
            Owned::Caption(c) => (c.width, c.height),
            Owned::Text(t) => (t.width, t.height),
        }
    }
}

pub(crate) fn premultiply(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let a = p[3];
        if a == 255 {
            continue;
        }
        if a == 0 {
            *p = [0, 0, 0, 0];
            continue;
        }
        let a = a as u32;
        p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
        p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
        p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
    }
}

pub(crate) fn decode_rgba(path: &Path, w: u32, h: u32) -> Result<Vec<u8>> {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .output()
        .context("spawn ffmpeg image decode")?;
    if !out.status.success() || out.stdout.len() != (w * h * 4) as usize {
        bail!("decode {}: {}", path.display(), String::from_utf8_lossy(&out.stderr));
    }
    let mut px = out.stdout;
    premultiply(&mut px);
    Ok(px)
}

pub(crate) fn decode_png_premultiplied(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().context("png size")?];
    let info = reader.next_frame(&mut buf)?;
    buf.truncate(info.buffer_size());
    let mut px = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        other => bail!("{}: unsupported PNG color {other:?}", path.display()),
    };
    premultiply(&mut px);
    Ok((info.width, info.height, px))
}

fn decode_ahead_or_read(path: &Path, ahead: Option<DecodeAhead>) -> Result<(u32, u32, Vec<u8>)> {
    ahead
        .and_then(|decode| decode.join().ok()?.ok())
        .map_or_else(|| decode_png_premultiplied(path), Ok)
}

impl Drop for Frames {
    fn drop(&mut self) {
        for (_, decode) in self.code_ahead.drain() {
            let _ = decode.join();
        }
    }
}

pub const DEFAULT_CODE_WORKERS: usize = 4;

/// Chrome workers for the editor preview and the draw check: PLASTIC_CODE_WORKERS
/// when set, else fewer than the default when memory is short. Never more than the default.
pub fn interactive_code_workers() -> usize {
    code_workers::select(DEFAULT_CODE_WORKERS, true).min(DEFAULT_CODE_WORKERS)
}
/// A 1080p graphics PNG takes about 12 ms to decode; this many frames decode in parallel ahead of export.
const CODE_DECODE_AHEAD: u64 = 8;

/// A normal preview capture is half the size of the graphic, which fills the 960 px viewer.
const FULL_PREVIEW_SCALE: f64 = 0.5;

fn code_png_size((width, height): (u32, u32), (w, h): (u32, u32), preview: Option<f64>) -> bool {
    match preview {
        Some(scale) if width >= 2 && height >= 2 => {
            // Chrome rounds a scaled capture to the nearest pixel, and a half up.
            let side = |full: u32| (f64::from(full) * scale).round() as u32;
            (w, h) == (side(width), side(height))
        }
        _ => w == width && h == height,
    }
}

fn valid_code_png(path: &Path, clip: &CodeClip<'_>, preview: Option<f64>) -> bool {
    crate::fast_bridge::png_dimensions(path)
        .is_ok_and(|(w, h)| code_png_size((clip.width, clip.height), (w, h), preview))
        && png_has_iend(path)
}

/// A PNG cut short mid-write keeps a valid IHDR; only the trailing IEND chunk proves it is whole.
fn png_has_iend(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    const IEND: [u8; 12] = [0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82];
    let mut tail = [0u8; 12];
    std::fs::File::open(path)
        .and_then(|mut f| {
            f.seek(SeekFrom::End(-12))?;
            f.read_exact(&mut tail)
        })
        .is_ok_and(|()| tail == IEND)
}

const STILL_CODE_FRAME: &str = "static.png";

// The source is passed over stdin, not on the command line. A missing,
// interrupted, or inconclusive classifier never opts in to reuse.
fn code_static_proofs(root: &Path, sources: &[&str], cancel: &Cancel) -> Result<Vec<bool>> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let result = (|| -> Result<Vec<bool>> {
        cancel.check()?;
        let mut child = Command::new("node")
            .arg(root.join("tools/code-render/lint.mjs")).arg("--time-invariant")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().expect("classifier stdin is piped");
        let output = child.stdout.take().expect("classifier stdout is piped");
        std::thread::scope(|scope| {
            let write = scope.spawn(move || serde_json::to_writer(input, sources));
            let read = scope.spawn(move || serde_json::from_reader::<_, Vec<bool>>(output));
            let deadline = Instant::now() + Duration::from_secs(10);
            let status = loop {
                if cancel.is_cancelled() || Instant::now() >= deadline {
                    break None;
                }
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                    Err(_) => break None,
                }
            };
            if status.is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
            write.join().map_err(|_| anyhow::anyhow!("code classifier input thread panicked"))??;
            let proofs = read.join().map_err(|_| anyhow::anyhow!("code classifier output thread panicked"))??;
            anyhow::ensure!(status.is_some_and(|s| s.success()) && proofs.len() == sources.len(), "invalid code classifier reply");
            Ok(proofs)
        })
    })();
    cancel.check()?;
    Ok(result.unwrap_or_else(|_| vec![false; sources.len()]))
}

pub struct CodeFrameJob {
    /// The requested frame's cache path, used to deduplicate pending jobs.
    /// A proven still can be published under the same clip's shared path.
    pub path: PathBuf,
    project: Arc<Project>,
    dir: PathBuf,
    media: String,
    at: Time,
    scale: f64,
}

/// One warm Chrome process and its video-asset decoders. Export and preview share
/// the same atomic publication and frame validation.
#[derive(Default)]
pub struct CodeFrameWorker {
    renderer: Option<CodeRenderer>,
    open: Option<String>,
    sources: AssetSources,
    preview_static_proofs: HashMap<PathBuf, bool>,
}

impl CodeFrameWorker {
    pub fn render_preview(&mut self, job: &CodeFrameJob, root: &Path, cancel: &Cancel) -> Result<()> {
        let clip = clip_for(&job.project, &job.dir, &job.media)?;
        let result = (|| {
            let parent = job.path.parent().context("code frame parent")?;
            let still = parent.join(STILL_CODE_FRAME);
            let path = if still.is_file() {
                &still
            } else if !clip.assets.is_empty() || job.path.is_file() {
                &job.path
            } else {
                let proven = if let Some(&proven) = self.preview_static_proofs.get(parent) {
                    proven
                } else {
                    let proven = code_static_proofs(root, &[clip.source], cancel)?[0];
                    if self.preview_static_proofs.len() >= 128 {
                        self.preview_static_proofs.clear();
                    }
                    self.preview_static_proofs.insert(parent.to_owned(), proven);
                    proven
                };
                if proven { &still } else { &job.path }
            };
            self.render(&clip, job.at, path, root, cancel, CodeCapture::Preview { scale: job.scale })
        })();
        if result.is_err() {
            *self = Self::default();
        }
        result.map(|_| ())
    }

    fn render(
        &mut self, clip: &CodeClip<'_>, at: Time, path: &Path, root: &Path, cancel: &Cancel,
        capture: CodeCapture<'_>,
    ) -> Result<bool> {
        cancel.check()?;
        // Preview can queue two times for the same clip before the first
        // worker proves it static. Serialize the shared capture without
        // trapping a canceled request behind another request's Chromium work.
        static STILL_LOCKS: [Mutex<()>; 64] = [const { Mutex::new(()) }; 64];
        let _still_guard = if path.file_name().is_some_and(|n| n == STILL_CODE_FRAME) {
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            path.hash(&mut hash);
            let lock = &STILL_LOCKS[hash.finish() as usize % STILL_LOCKS.len()];
            Some(loop {
                cancel.check()?;
                match lock.try_lock() {
                    Ok(guard) => break guard,
                    Err(TryLockError::Poisoned(err)) => break err.into_inner(),
                    Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
                }
            })
        } else {
            None
        };
        cancel.check()?;
        let parent = path.parent().context("code frame parent")?;
        let key = parent.file_name().and_then(|n| n.to_str()).context("code clip key")?;
        let (identity, preview) = match capture {
            CodeCapture::Preview { .. } => (key, true),
            CodeCapture::Export { media, .. } => (media, false),
        };
        let scale = if let CodeCapture::Preview { scale } = capture { Some(scale) } else { None };
        if valid_code_png(path, clip, scale) {
            return Ok(false);
        }
        let switching = self.open.as_deref() != Some(identity);
        if switching && preview {
            // Keep cut-out mattes: they are slow to make and keyed by source file.
            self.sources.videos.clear();
            self.sources.stills.clear();
            self.sources.matted_stills.clear();
            self.sources.mattes.park_all();
        }
        let opened_clip = open_clip(clip, &mut self.sources, path, root, cancel)?;
        if switching {
            let start = Instant::now();
            let opened = (|| {
                if self.renderer.is_none() {
                    self.renderer = Some(if preview { CodeRenderer::spawn_preview(root, cancel)? } else { CodeRenderer::spawn(root, cancel)? });
                }
                let renderer = self.renderer.as_mut().context("code renderer not initialized")?;
                if preview {
                    renderer.open_preview(&opened_clip, key)
                } else {
                    renderer.open(&opened_clip)
                }
            })();
            if let CodeCapture::Export { events: Some(events), .. } = capture {
                events(CodeSandboxEvent::Boot(CodeSandboxBoot {
                    media: identity,
                    elapsed_ms: start.elapsed().as_millis() as u64,
                    outcome: if opened.is_ok() { "succeeded" } else { "failed" },
                }));
            }
            opened?;
            self.open = Some(identity.to_owned());
        }
        let renderer = self.renderer.as_mut().context("code renderer not initialized")?;
        std::fs::create_dir_all(parent)?;
        let tmp = unique_sibling(path, if preview { "tmp.png" } else { "fast.png" });
        std::fs::File::create_new(&tmp)?;
        let _cleanup = TemporaryPath { path: tmp.clone(), directory: false };
        // Drawing a full-size camera frame is most of the cost of a graphic that shows one. Reduced
        // quality hands over a smaller picture; normal quality and exports keep the source size.
        self.sources.fit = scale.filter(|&scale| scale < FULL_PREVIEW_SCALE)
            .map(|scale| (f64::from(clip.width) * scale, f64::from(clip.height) * scale));
        renderer.capture_scale = scale;
        let (video_frames, _video_cleanup) =
            video_asset_frames(&opened_clip, at, &mut self.sources, path, matches!(capture, CodeCapture::Export { hardware: true, .. }), root, cancel)?;
        let retries = renderer.frame_with_retries(at.secs(), &tmp, &video_frames)?;
        if retries > 0 && let CodeCapture::Export { media, events: Some(events), .. } = capture {
            events(CodeSandboxEvent::ScreenshotRetry { media, source_seconds: at.secs(), retries });
        }
        if !valid_code_png(&tmp, clip, scale) {
            bail!("invalid code frame {}", tmp.display());
        }
        cancel.check()?;
        std::fs::rename(&tmp, path)?;
        Ok(true)
    }
}

#[derive(Clone, Copy)]
enum CodeCapture<'a> {
    Preview { scale: f64 },
    Export { hardware: bool, media: &'a str, events: Option<&'a SandboxListener<'a>> },
}

#[derive(Debug, serde::Serialize)]
pub struct CodeSandboxBoot<'a> {
    pub media: &'a str,
    pub elapsed_ms: u64,
    pub outcome: &'static str,
}

pub enum CodeSandboxEvent<'a> {
    Boot(CodeSandboxBoot<'a>),
    ScreenshotRetry { media: &'a str, source_seconds: f64, retries: u64 },
}

type SandboxListener<'a> = dyn Fn(CodeSandboxEvent<'_>) + Sync + 'a;

#[derive(Default)]
struct CodePrerenderEvents<'a> {
    sandbox: Option<&'a SandboxListener<'a>>,
    progress: Option<&'a mut dyn FnMut(u64, u64)>,
}

struct CodeJob<'a> {
    frame: u64,
    media: &'a str,
    at: Time,
    path: PathBuf,
}

struct CodePlan<'a> {
    clips: HashMap<&'a str, (CodeClip<'a>, String)>,
    jobs: Vec<CodeJob<'a>>,
}

fn code_lane(path: &Path, workers: usize) -> usize {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hash);
    hash.finish() as usize % workers
}

/// Builds the optical-flow and morph-cut frames that output frames `range` show, before rendering them.
pub fn prerender_retime(frames: &Frames, range: std::ops::Range<u64>, cancel: &Cancel) -> Result<usize> {
    crate::fx::retime::prerender(&frames.project, &frames.dir, range, cancel)
}

/// Fills the code cache using `workers` Chromium pages and returns the number of captures.
pub fn prerender_code(frames: &mut Frames, range: std::ops::Range<u64>, repo_root: &Path, workers: usize, cancel: &Cancel) -> Result<usize> {
    let p = frames.project.clone();
    let plan = plan_code_jobs(frames, &p, range, repo_root, cancel, Time::ZERO)?;
    prerender_code_with_events(&plan, repo_root, workers, cancel, CodePrerenderEvents::default(), frames.exporting)
}

/// `prerender_code` for frame `k` while its videos are read, so that `render(k)` finds them decoded.
pub fn prerender_code_and_videos(frames: &mut Frames, k: u64, repo_root: &Path, cancel: &Cancel) -> Result<usize> {
    cancel.check()?;
    let p = frames.project.clone();
    // Authored masks change what a frame reads and are only known in `render`.
    let requests = if frames.has_source_mattes || !plan_code_frame(&p, k).iter().any(|l| matches!(l.source, Source::Code { .. })) {
        Vec::new()
    } else {
        video_requests(plan_at(&p, Time::of_frame(k, p.canvas.fps)).iter()).unwrap_or_default()
    };
    let mut jobs = frames.video_jobs(requests);
    let (dir, exporting, hdr) = (frames.dir.clone(), frames.exporting, frames.gpu.is_hdr());
    let rendered = std::thread::scope(|scope| {
        for job in &mut jobs {
            // `render` reads again after an error, and reports it.
            scope.spawn(|| job.fetch(&p, &dir, exporting, hdr).map(drop));
        }
        prerender_code(frames, k..k + 1, repo_root, 1, cancel)
    });
    frames.restore_videos(jobs);
    rendered
}

fn plan_code_jobs<'a>(
    frames: &mut Frames, p: &'a Project, range: std::ops::Range<u64>, repo_root: &Path, cancel: &Cancel,
    phase: Time,
) -> Result<CodePlan<'a>> {
    let plan_code = |k| {
        if phase == Time::ZERO {
            plan_code_frame(p, k)
        } else {
            // A code title can be hidden until its subject matte is ready. Supply
            // potential mask slots during warmup; the compositor uses actual masks.
            plastic_core::plan::plan_with_source_masks(p, Time::of_frame(k, p.canvas.fps) + phase, |_| [None, Some(0)])
        }
    };
    let mut media_ids = HashSet::new();
    for k in range.clone() {
        cancel.check()?;
        for layer in plan_code(k) {
            if let Source::Code { media, .. } = layer.source {
                media_ids.insert(media);
            }
        }
    }
    if media_ids.is_empty() {
        return Ok(CodePlan { clips: HashMap::new(), jobs: Vec::new() });
    }
    frames.renderer_root = Some(repo_root.into());
    frames.user_fonts = frames.current_user_fonts();
    frames.renderer_key = Some(renderer_key_with_fonts(repo_root, false, &frames.user_fonts)?);
    frames.code_keys.clear();
    let clips: HashMap<_, _> = media_ids.into_iter().map(|media| {
        let key = frames.code_key(media)?;
        Ok((media, (clip_for(p, &frames.dir, media)?, key)))
    }).collect::<Result<_>>()?;
    let mut candidates = Vec::new();
    for (clip, key) in clips.values() {
        if !clip.assets.is_empty() {
            frames.code_static_proofs.insert(key.clone(), false);
        } else if !frames.code_static_proofs.contains_key(key) {
            candidates.push((clip.source, key));
        }
    }
    let sources: Vec<_> = candidates.iter().map(|(source, _)| *source).collect();
    let proofs = code_static_proofs(repo_root, &sources, cancel)?;
    frames.code_static_proofs.extend(candidates.into_iter().zip(proofs)
        .map(|((_, key), proven)| (key.clone(), proven)));
    let static_proofs = &frames.code_static_proofs;
    let cache = &frames.code_cache;
    let mut seen = HashSet::new();
    let mut jobs = Vec::new();
    for k in range {
        cancel.check()?;
        for layer in plan_code(k) {
            if let Source::Code { media, at } = layer.source {
                let (_, key) = &clips[media];
                let frame = (static_proofs.get(key) != Some(&true)).then_some(at);
                if seen.insert((key, frame)) {
                    let file = frame.map_or_else(|| STILL_CODE_FRAME.to_owned(), |at| format!("{}.png", at.0));
                    jobs.push(CodeJob { frame: k, media, at, path: cache.join(key).join(file) });
                }
            }
        }
    }
    group_code_jobs(&mut jobs);
    Ok(CodePlan { clips, jobs })
}

/// A worker holds one graphic open at a time, so graphics that overlap in time would reopen Chromium
/// twice per frame. Renders each graphic's frames together, half a second at a time. Shorter or
/// continuing runs are ordered to avoid extra switches across spans, and each job's `frame` becomes
/// the earliest frame still behind it so the overlap pipeline stays in order without stalling the tail.
fn group_code_jobs(jobs: &mut [CodeJob<'_>]) {
    const SPAN: u64 = 30;
    let mut prev_last: Option<&str> = None;
    for span in jobs.chunk_by_mut(|a, b| a.frame / SPAN == b.frame / SPAN) {
        let mut order: Vec<(&str, u64)> = Vec::new();
        for job in span.iter() {
            if let Some((_, last)) = order.iter_mut().find(|(media, _)| *media == job.media) {
                *last = (*last).max(job.frame);
            } else {
                order.push((job.media, job.frame));
            }
        }
        let initial = |job: &CodeJob<'_>| order.iter().position(|(media, _)| *media == job.media);
        if span.is_sorted_by_key(initial) {
            prev_last = span.last().map(|job| job.media);
            continue;
        }
        order.sort_by_key(|&(media, last)| (last, Some(media) != prev_last));
        let place = |job: &CodeJob<'_>| order.iter().position(|(media, _)| *media == job.media);
        span.sort_by_key(place);
        let mut need = u64::MAX;
        for job in span.iter_mut().rev() {
            need = need.min(job.frame);
            job.frame = need;
        }
        prev_last = span.last().map(|job| job.media);
    }
}

fn export_worker_count(workers: usize, jobs: usize) -> usize {
    // Export callers currently pass 4 for their default. An exact fixed
    // count, including 4, can be requested via PLASTIC_CODE_WORKERS.
    let workers = code_workers::select(workers, workers == DEFAULT_CODE_WORKERS).min(jobs);
    eprintln!("{}", serde_json::json!({
        "event": "export.code_prerender.workers", "workers": workers,
    }));
    workers
}

fn prerender_code_with_events(
    plan: &CodePlan<'_>, repo_root: &Path, workers: usize, cancel: &Cancel,
    events: CodePrerenderEvents<'_>, exporting: bool,
) -> Result<usize> {
    let CodePlan { clips, jobs } = plan;
    if jobs.is_empty() {
        return Ok(0);
    }
    let CodePrerenderEvents { sandbox, mut progress } = events;
    let total = jobs.len() as u64;
    let workers = if progress.is_some() {
        export_worker_count(workers, jobs.len())
    } else {
        workers.clamp(1, jobs.len())
    };
    if let Some(report) = progress.as_mut() {
        report(0, total);
    }
    std::thread::scope(|s| {
        let mut senders = Vec::new();
        let mut handles = Vec::new();
        let (done, completions) = channel();
        for _ in 0..workers {
            let (tx, rx) = std::sync::mpsc::sync_channel::<&CodeJob<'_>>(8);
            senders.push(tx);
            let done = progress.is_some().then(|| done.clone());
            handles.push(s.spawn(move || -> Result<usize> {
                let mut worker = CodeFrameWorker::default();
                let mut count = 0;
                for &CodeJob { media, at, ref path, .. } in rx {
                    let clip = &clips[media].0;
                    count += usize::from(worker.render(clip, at, path, repo_root, cancel,
                        CodeCapture::Export { hardware: exporting, media, events: sandbox })?);
                    if let Some(done) = &done {
                        let _ = done.send(());
                    }
                }
                Ok(count)
            }));
        }
        let produced = s.spawn(move || -> Result<()> {
            for job in jobs {
                cancel.check()?;
                let worker = code_lane(&job.path, workers);
                senders[worker].send(job).map_err(|_| anyhow::anyhow!("code worker stopped"))?;
            }
            Ok(())
        });
        drop(done);
        if let Some(report) = progress.as_mut() {
            // A frame is ready after the worker validates a cache hit or publishes a capture.
            let mut completed = 0;
            let mut last = Instant::now();
            for () in completions {
                completed += 1;
                if completed < total && (completed == 1 || last.elapsed() >= Duration::from_millis(500)) {
                    report(completed, total);
                    last = Instant::now();
                }
            }
        }
        let mut count = 0;
        let mut failure = None;
        for h in handles {
            match h.join().map_err(|_| anyhow::anyhow!("code worker panicked")).and_then(|r| r) {
                Ok(n) => count += n,
                Err(err) => { failure.get_or_insert(err); }
            }
        }
        let produced = produced.join().map_err(|_| anyhow::anyhow!("code dispatch panicked"));
        if let Some(err) = failure { return Err(err); }
        produced??;
        if let Some(report) = progress {
            report(total, total);
        }
        Ok(count)
    })
}

/// The frame of every video asset of `clip` at graphic time `at`, as PNG files next to `near`:
/// media time is `in + at`, wrapped at the duration when looping, else held on the last frame.
/// Decoders and person mattes that a code graphic's video and matted assets draw from.
#[derive(Default)]
pub(crate) struct AssetSources {
    videos: HashMap<PathBuf, VideoSource>,
    /// Premultiplied RGBA of matted image assets.
    stills: HashMap<PathBuf, Vec<u8>>,
    /// Straight-alpha cutout PNGs of matted image assets, keyed by source path and dimensions.
    matted_stills: HashMap<(PathBuf, u32, u32), TemporaryPath>,
    mattes: crate::source_mattes::Cache,
    /// Shrink video frames until they only just cover this size.
    fit: Option<(f64, f64)>,
}

/// The size of a `w`x`h` video frame that covers `fit`: even, never larger than the source. Of the sizes
/// just above the smallest one it takes the closest to the source's shape, because the browser derives the
/// height of an image with no set height from that shape.
fn fitted_size((w, h): (u32, u32), fit: Option<(f64, f64)>) -> (u32, u32) {
    let Some((fw, fh)) = fit else { return (w, h) };
    let scale = (fw / f64::from(w)).max(fh / f64::from(h));
    if scale >= 1.0 { return (w, h); }
    let even = |side: f64| ((side / 2.0).round() as u32 * 2).max(2);
    let smallest = ((f64::from(w) * scale / 2.0).ceil() as u32 * 2).max(2);
    let shape = f64::from(h) / f64::from(w);
    (smallest..=w).step_by(2).take(33)
        .map(|nw| (nw, even(f64::from(nw) * shape).min(h)))
        .min_by(|a, b| {
            let error = |&(nw, nh): &(u32, u32)| (f64::from(nh) / f64::from(nw) - shape).abs();
            error(a).total_cmp(&error(b))
        })
        .unwrap_or((w, h))
}

/// Area-averages an 8-bit NV12 frame down to `nw`x`nh`.
fn shrink_nv12(nv12: &[u8], (w, h): (u32, u32), (nw, nh): (u32, u32)) -> Vec<u8> {
    let (w, h, nw, nh) = (w as usize, h as usize, nw as usize, nh as usize);
    let mut out = Vec::with_capacity(nw * nh * 3 / 2);
    let mut plane = |src: &[u8], w: usize, h: usize, nw: usize, nh: usize, channels: usize| {
        for y in 0..nh {
            let rows = y * h / nh..((y + 1) * h).div_ceil(nh);
            for x in 0..nw {
                let columns = x * w / nw..((x + 1) * w).div_ceil(nw);
                let count = (rows.len() * columns.len()) as u32;
                for channel in 0..channels {
                    let sum: u32 = rows.clone().flat_map(|row| columns.clone().map(move |column| (row * w + column) * channels + channel))
                        .map(|at| u32::from(src[at])).sum();
                    out.push(((sum + count / 2) / count) as u8);
                }
            }
        }
    };
    let (luma, chroma) = nv12.split_at(w * h);
    plane(luma, w, h, nw, nh, 1);
    plane(chroma, w / 2, h / 2, nw / 2, nh / 2, 2);
    out
}

impl AssetSources {
    pub(crate) fn matted_still_png(
        &mut self, name: &str, asset: &AssetImage, near: &Path, root: &Path, cancel: &Cancel,
    ) -> Result<PathBuf> {
        let (w, h) = (asset.width, asset.height);
        let key = (asset.path.clone(), w, h);
        if let Some(cached) = self.matted_stills.get(&key) && cached.path.is_file() {
            return Ok(cached.path.clone());
        }
        if !self.stills.contains_key(&asset.path) {
            self.stills.insert(asset.path.clone(), decode_rgba(&asset.path, w, h)?);
        }
        let mask = self.mattes.asset_pixels(&asset.path, Some((w.max(2) & !1, h.max(2) & !1)), Time::ZERO, Time::ZERO, root, cancel)
            .with_context(|| format!("matte asset {name}"))?;
        let mut rgba = crate::source_mattes::mask_rgba(&self.stills[&asset.path], w, h, &mask.data, mask.width, mask.height);
        unpremultiply(&mut rgba);
        let png_path = unique_sibling(near, "still-matte.png");
        if let Some(parent) = png_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let file = std::fs::File::create_new(&png_path).with_context(|| format!("create {}", png_path.display()))?;
        let guard = TemporaryPath { path: png_path.clone(), directory: false };
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        // Read by the browser for this run, then deleted.
        enc.set_compression(png::Compression::Fast);
        enc.write_header()?.write_image_data(&rgba).with_context(|| format!("write {}", png_path.display()))?;
        self.matted_stills.insert(key, guard);
        Ok(png_path)
    }
}

/// Resolves any matted still assets into cached cutout PNGs once before opening `clip` in Chrome.
pub(crate) fn open_clip<'a>(
    clip: &CodeClip<'a>, sources: &mut AssetSources, near: &Path, root: &Path, cancel: &Cancel,
) -> Result<CodeClip<'a>> {
    let start_tick = sources.mattes.tick();
    let mut assets = BTreeMap::new();
    for (name, asset) in &clip.assets {
        let mut resolved = asset.clone();
        if resolved.video.is_none() && resolved.matte {
            resolved.path = sources.matted_still_png(name, asset, near, root, cancel)?;
            resolved.matte = false;
        }
        assets.insert(name.clone(), resolved);
    }
    if sources.mattes.tick() > start_tick {
        sources.mattes.park_all();
    }
    Ok(CodeClip { source: clip.source, width: clip.width, height: clip.height, fps: clip.fps, assets })
}

/// A PNG per video or matted asset name holding the frame to show at `at`. A matted asset is
/// the person on transparency, with straight alpha.
pub(crate) fn video_asset_frames(
    clip: &CodeClip, at: Time, sources: &mut AssetSources, near: &Path, exporting: bool, root: &Path, cancel: &Cancel,
) -> Result<(BTreeMap<String, PathBuf>, Vec<TemporaryPath>)> {
    let start_tick = sources.mattes.tick();
    let mut frames = BTreeMap::new();
    let mut guards = Vec::new();
    for (name, asset) in &clip.assets {
        match &asset.video {
            None if !asset.matte => continue,
            None => {
                let cached = sources.matted_still_png(name, asset, near, root, cancel)?;
                let png_path = unique_sibling(near, "video.png");
                std::fs::copy(&cached, &png_path)
                    .with_context(|| format!("copy {} to {}", cached.display(), png_path.display()))?;
                guards.push(TemporaryPath { path: png_path.clone(), directory: false });
                frames.insert(name.clone(), png_path);
            }
            Some(v) => {
                let mut media_secs = v.offset + at.secs();
                if v.looping && v.duration > 0.0 {
                    media_secs = media_secs.rem_euclid(v.duration);
                }
                let t = Time((media_secs * plastic_core::time::FLICKS_PER_SEC as f64).round() as i64);
                if !sources.videos.contains_key(&asset.path) {
                    sources.videos.insert(asset.path.clone(), open_video_source(&asset.path, exporting, None)?);
                }
                let src = sources.videos.get_mut(&asset.path).context("video source")?;
                let (frame_idx, nv12) = src.frame_at_with_index(t)?;
                let source_size = (src.width, src.height);
                let (width, height) = fitted_size(source_size, sources.fit);
                let small;
                let nv12: &[u8] = if (width, height) == source_size { &nv12 } else {
                    small = shrink_nv12(&nv12, source_size, (width, height));
                    &small
                };
                // Without a matte, a 1x1 opaque one converts NV12 to SDR RGBA (tone-mapping HLG sources).
                let mut rgba = if asset.matte {
                    let frame_at = src.index.time(frame_idx);
                    let end = Time(src.index.time(src.index.len() - 1).0.saturating_add(1));
                    let mask = sources.mattes.asset_pixels(&asset.path, None, end, frame_at, root, cancel)
                        .with_context(|| format!("matte asset {name}"))?;
                    crate::source_mattes::mask_nv12(nv12, width, height, &mask, src.hlg)
                } else if src.hlg {
                    plastic_media::matte::hlg_nv12_with_matte(nv12, width, height, &[235], 1, 1, false)
                } else {
                    plastic_media::matte::nv12_with_matte(nv12, width, height, &[235], 1, 1, false)
                };
                if asset.matte {
                    unpremultiply(&mut rgba);
                }
                let png_path = unique_sibling(near, "video.png");
                let file = std::fs::File::create_new(&png_path).with_context(|| format!("create {}", png_path.display()))?;
                guards.push(TemporaryPath { path: png_path.clone(), directory: false });
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                // Read once by the browser, then deleted.
                enc.set_compression(png::Compression::Fast);
                enc.write_header()?.write_image_data(&rgba).with_context(|| format!("write {}", png_path.display()))?;
                frames.insert(name.clone(), png_path);
            }
        }
    }
    if sources.mattes.tick() > start_tick {
        sources.mattes.park_idle(start_tick + 1);
    }
    Ok((frames, guards))
}

/// PNG stores straight alpha.
fn unpremultiply(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        if (1..255).contains(&a) {
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

pub(crate) struct TemporaryPath {
    pub(crate) path: PathBuf,
    pub(crate) directory: bool,
}

pub(crate) fn unique_sibling(path: &Path, suffix: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".plastic-{}-{serial}.{suffix}", std::process::id()));
    name.into()
}

impl Drop for TemporaryPath {
    fn drop(&mut self) {
        if self.directory {
            let _ = std::fs::remove_dir_all(&self.path);
        } else {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Segments that fall inside output samples `[a, b)`, shifted so `a` becomes 0.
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

pub struct ExportOptions {
    pub out: PathBuf,
    pub frames: Option<std::ops::Range<u64>>,
    pub bitrate_mbps: u32,
    pub repo_root: PathBuf,
    pub code_workers: usize,
    /// Set it from another thread to stop the export; it then returns a `Cancelled` error.
    pub cancel: plastic_media::cancel::Cancel,
    pub codec: plastic_media::encode::Codec,
    /// Output size; the layout scales with height like the reference editor's resolution presets.
    pub size: Option<(u32, u32)>,
    /// Output frame rate (24, 25, 30, 50 or 60). `None` keeps the project canvas rate.
    /// `frames` is counted at the effective output rate.
    pub fps: Option<u32>,
}

/// Optional mastering for an export. The default deliberately leaves the
/// rendered mix untouched, so legacy exports keep the same encoded bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AudioExportOptions {
    /// Desired integrated loudness in LUFS. `None` keeps the timeline gain.
    pub target_lufs: Option<f64>,
    /// Maximum true-peak ceiling in dBTP. When present, a limiter is applied
    /// after any loudness gain.
    pub limiter_ceiling_dbtp: Option<f64>,
}

impl AudioExportOptions {
    pub(crate) fn enabled(self) -> bool {
        self.target_lufs.is_some() || self.limiter_ceiling_dbtp.is_some()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExportFeatures {
    pub audio: AudioExportOptions,
    /// Burn the timeline timecode into the picture, counting from this value.
    pub timecode: Option<Timecode>,
    pub watermark_image: Option<ImageMark>,
}

#[derive(Debug, serde::Serialize)]
pub struct ExportFeatureReport {
    pub stats: ExportStats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<ExportAudioReport>,
}

#[derive(Debug, serde::Serialize)]
pub struct ExportAudioReport {
    pub loudness: plastic_media::loudness::Loudness,
    pub gain_db: f64,
    pub target_lufs: Option<f64>,
    pub target_met: Option<bool>,
    pub limiter_ceiling_dbtp: Option<f64>,
    pub limiter_met: Option<bool>,
}

#[derive(Debug, serde::Serialize)]
pub struct ExportStats {
    pub frames: u64,
    pub code_frames_rendered: usize,
    pub audio_peak: f32,
    pub audio_over_unity: u64,
    pub decoder_restarts: u64,
    pub seconds: f64,
    pub fps: f64,
}

pub fn require_no_placeholders(p: &Project) -> Result<()> {
    let pending: Vec<_> = p.tracks.iter().flat_map(|t| &t.items)
        .filter(|i| i.unsupported.get("pending").and_then(serde_json::Value::as_bool) == Some(true))
        .map(|i| i.id.as_str())
        .collect();
    if !pending.is_empty() {
        bail!("{} pending placeholder(s) block export: {}; fill or delete them first", pending.len(), pending.join(", "));
    }
    Ok(())
}

pub fn export(p: &Project, dir: &Path, opts: &ExportOptions, progress: &mut dyn FnMut(&str, u64, u64)) -> Result<ExportStats> {
    export_with_features(p, dir, opts, ExportFeatures::default(), progress).map(|result| result.stats)
}

pub fn export_with_features(
    p: &Project, dir: &Path, opts: &ExportOptions, features: ExportFeatures,
    progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<ExportFeatureReport> {
    export_raster_with_features(p, dir, opts, RasterOptions::default(), features, progress)
}

pub fn export_raster(
    p: &Project, dir: &Path, opts: &ExportOptions, raster: RasterOptions, progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<ExportStats> {
    export_raster_with_features(p, dir, opts, raster, ExportFeatures::default(), progress).map(|result| result.stats)
}

pub fn export_raster_with_features(
    p: &Project, dir: &Path, opts: &ExportOptions, raster: RasterOptions, features: ExportFeatures,
    progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<ExportFeatureReport> {
    let mut code_started = None;
    // Output frames still to encode after the graphics, so a job can weigh the two phases.
    // Approximate under a GIF phase offset; it only sizes the progress bar.
    let frames = opts.frames.as_ref().map_or_else(|| {
        let fps = opts.fps.unwrap_or(p.canvas.fps);
        if fps == 0 || i64::from(fps) > plastic_core::time::FLICKS_PER_SEC {
            0
        } else {
            plastic_core::plan::frames_before(p.duration(), fps)
        }
    }, |r| r.end.saturating_sub(r.start));
    let mut progress = |stage: &str, done: u64, total: u64| {
        if stage == "code" {
            let started = code_started.get_or_insert_with(Instant::now);
            if total > 0 {
                let elapsed = started.elapsed().as_secs_f64();
                let eta = (done > 0 && elapsed > 0.0).then(|| (total.saturating_sub(done)) as f64 / (done as f64 / elapsed));
                eprintln!("{}", serde_json::json!({
                    "event": "export.code_prerender.progress", "done": done, "total": total,
                    "elapsed_seconds": elapsed, "frames": frames,
                    "eta_seconds": eta,
                    "phases": crate::fast_export::EXPORT_PHASES,
                }));
            }
        }
        progress(stage, done, total);
    };
    render_file(p, dir, opts, &mut progress, &|event| {
        if let CodeSandboxEvent::Boot(boot) = event {
            eprintln!("{}", serde_json::json!({
                "event": "export.code_sandbox.boot", "media": boot.media,
                "elapsed_ms": boot.elapsed_ms, "outcome": boot.outcome,
            }));
        }
    }, None, RenderMode { features, ..RenderMode::new(raster) })
}

pub fn export_with_sandbox_events(
    p: &Project, dir: &Path, opts: &ExportOptions, progress: &mut dyn FnMut(&str, u64, u64),
    events: &SandboxListener<'_>,
) -> Result<ExportStats> {
    export_raster_with_sandbox_events(p, dir, opts, RasterOptions::default(), ExportFeatures::default(), progress, events)
        .map(|report| report.stats)
}

pub fn export_raster_with_sandbox_events(
    p: &Project, dir: &Path, opts: &ExportOptions, raster: RasterOptions, features: ExportFeatures,
    progress: &mut dyn FnMut(&str, u64, u64), events: &SandboxListener<'_>,
) -> Result<ExportFeatureReport> {
    render_file(p, dir, opts, progress, events, None, RenderMode { features, ..RenderMode::new(raster) })
}

/// Render a review segment with the export compositor and preselected playback proxies.
/// Code assets, source mattes and the audio mix still resolve against the original project.
pub fn render_review_segment(
    p: &Project, dir: &Path, opts: &ExportOptions, proxies: &BTreeMap<String, PathBuf>,
) -> Result<ExportStats> {
    render_file(p, dir, opts, &mut |_, _, _| {}, &|_| {}, Some(proxies),
        RenderMode { overlap: false, ..RenderMode::new(RasterOptions::default()) })
        .map(|result| result.stats)
}

/// Always the full compositor, for tests that compare the fast one with it.
#[cfg(test)]
pub(crate) fn export_without_fast_path(p: &Project, dir: &Path, opts: &ExportOptions, code_cache: PathBuf) -> Result<ExportStats> {
    render_file(p, dir, opts, &mut |_, _, _| {}, &|_| {}, None,
        RenderMode { code_cache: Some(code_cache), ..RenderMode::new(RasterOptions::default()) })
        .map(|result| result.stats)
}

struct RenderMode {
    raster: RasterOptions,
    features: ExportFeatures,
    overlap: bool,
    #[cfg(test)]
    code_cache: Option<PathBuf>,
    #[cfg(test)]
    before_publish: Option<Box<dyn FnOnce() -> Result<()>>>,
    #[cfg(test)]
    after_frame_write: Option<Box<dyn FnMut() -> Result<()>>>,
}

impl RenderMode {
    fn new(raster: RasterOptions) -> Self {
        Self {
            raster,
            features: ExportFeatures::default(),
            overlap: std::env::var("PLASTIC_CODE_ENCODE_OVERLAP").as_deref() != Ok("0"),
            #[cfg(test)]
            code_cache: None,
            #[cfg(test)]
            before_publish: None,
            #[cfg(test)]
            after_frame_write: None,
        }
    }
}

fn render_file(
    p: &Project, dir: &Path, opts: &ExportOptions, progress: &mut dyn FnMut(&str, u64, u64),
    events: &SandboxListener<'_>, review_proxies: Option<&BTreeMap<String, PathBuf>>, mode: RenderMode,
) -> Result<ExportFeatureReport> {
    let RenderMode {
        raster, features, overlap,
        #[cfg(test)] code_cache,
        #[cfg(test)] before_publish,
        #[cfg(test)] mut after_frame_write,
    } = mode;
    ensure_output_does_not_replace_project_input(p, dir, &opts.out)?;
    if review_proxies.is_none() {
        require_no_placeholders(p)?;
    }
    let project_height = p.canvas.height;
    let source_fps = p.canvas.fps;
    let resized;
    let p = if opts.size.is_some() || opts.fps.is_some() {
        let mut q = p.clone();
        if let Some((w, h)) = opts.size {
            if w < 16 || h < 16 || w % 2 == 1 || h % 2 == 1 {
                bail!("output size {w}x{h} must be even and at least 16x16");
            }
            (q.canvas.width, q.canvas.height) = (w, h);
        }
        if let Some(fps) = opts.fps {
            if !matches!(raster.format, RasterFormat::Gif(_)) && ![24, 25, 30, 50, 60].contains(&fps) {
                bail!("fps {fps} is not one of 24, 25, 30, 50, 60");
            }
            q.canvas.fps = fps;
        }
        resized = q;
        &resized
    } else {
        p
    };
    let phase = if let RasterFormat::Gif(gif) = raster.format {
        anyhow::ensure!(GIF_RATES.contains(&p.canvas.fps), "GIF frame rate must be 5, 10, 15, 20, or 30");
        anyhow::ensure!(GIF_PALETTES.contains(&gif.colors), "GIF palette must have 64, 128, or 256 colors");
        anyhow::ensure!(gif.phase >= Time::ZERO && gif.phase < Time::of_frame(1, p.canvas.fps), "invalid GIF frame offset");
        gif.phase
    } else { Time::ZERO };
    let problems = p.problems();
    if !problems.is_empty() {
        bail!("project has problems:\n{}", problems.join("\n"));
    }
    let unprepared = plastic_core::matte::unprepared_behind_subject(p);
    let unsupported = p.tracks.iter().filter(|t| t.visible).flat_map(|t| &t.items).filter(|i| {
        !i.hidden && i.unsupported.keys().any(|k| {
            !i.inert_source_attribute(k)
                && (k != "captionComposition" || !i.behind_subject()
                    || (unprepared.contains(&i.id.as_str()) && i.caption_fallback().is_none()))
        })
    }).count();
    if unsupported > 0 {
        bail!("{unsupported} items use attributes plastic cannot render yet");
    }
    let started = Instant::now();
    let total = if phase == Time::ZERO { frame_count(p) } else { plastic_core::plan::frames_before(p.duration() - phase, p.canvas.fps) };
    let range = opts.frames.clone().unwrap_or(0..total);
    if total == 0 {
        bail!("cannot export an empty project");
    }
    if range.start >= range.end || range.end > total {
        bail!("frame range {}..{} must be nonempty and within 0..{total}", range.start, range.end);
    }
    if phase == Time::ZERO {
        crate::pass::require_valid_shaders(p, p.canvas.fps, std::slice::from_ref(&range))?;
    } else {
        let mut checked = HashSet::new();
        for k in range.clone() {
            opts.cancel.check()?;
            for layer in plan_at(p, Time::of_frame(k, p.canvas.fps) + phase) {
                if let Source::Shader(shader) = layer.source && checked.insert(layer.item.id.as_str()) {
                    crate::pass::validate_shader(&layer.item.id, shader)?;
                }
            }
        }
    }
    let (w, h, fps, sr) = (p.canvas.width, p.canvas.height, p.canvas.fps, p.canvas.sample_rate);
    #[cfg(not(test))]
    let can_fast = true;
    #[cfg(test)]
    let can_fast = code_cache.is_none() && before_publish.is_none() && after_frame_write.is_none();
    // The fast compositor has no HLG tone mapping, so iPhone HDR clips and code assets stay on the legacy path.
    if can_fast
        && crate::fast_export::is_eligible(p, opts, raster, &features, review_proxies.is_some())
        && !uses_hlg_video(p, dir, review_proxies)
        && !uses_hlg_code_assets(p, dir)
    {
        match crate::fast_export::run_fast_export_with_source_fps(p, source_fps, project_height, dir, opts, features.clone(), progress) {
            Ok(report) => return Ok(report),
            Err(e) if opts.cancel.is_cancelled() => return Err(e),
            // Metal, Node or an unsupported clip failed at runtime: the legacy path still works.
            Err(e) => eprintln!("{}", serde_json::json!({
                "event": "export.fast_fallback",
                "level": "warning",
                "reason": format!("{e:#}"),
            })),
        }
    }
    let prefer_nv12 = uses_nv12_output(raster, opts.codec, true) && features.timecode.is_none() && features.watermark_image.is_none();
    if prefer_nv12 {
        ensure!(w.is_multiple_of(2) && h.is_multiple_of(2), "NV12 output needs even canvas dimensions");
    }
    // HEVC of a project with HLG (iPhone HDR) video stays HDR: 10-bit BT.2020 HLG, like the source.
    let mut hlg = prefer_nv12 && opts.codec == Codec::Hevc && uses_hlg_video(p, dir, review_proxies);
    let mut frames = Frames::with_hdr(Arc::new(p.clone()), dir, w, h, hlg)?;
    if hlg && !frames.gpu.supports_nv12_output() {
        hlg = false;
        frames.gpu = Compositor::new(w, h)?;
    }
    if hlg {
        require_no_masked_hlg_clips(p, dir, &range, phase, &frames.stabilized_media, review_proxies, &opts.cancel)?;
    }
    let tmp = unique_sibling(&opts.out, "tmp");
    std::fs::create_dir(&tmp)?;
    let _cleanup = TemporaryPath { path: tmp.clone(), directory: true };
    let media_out = tmp.join("rendered-video");
    #[cfg(test)]
    if let Some(cache) = code_cache {
        frames.code_cache = cache;
    }
    frames.project_height = project_height;
    frames.exporting = true;
    if let Some(proxies) = review_proxies {
        frames.review_proxies.clone_from(proxies);
    }
    frames.matte_root.clone_from(&opts.repo_root);
    frames.matte_cancel = opts.cancel.clone();
    frames.straight_alpha(matches!(raster.format, RasterFormat::Video) && opts.codec == Codec::ProRes4444);

    prerender_retime(&frames, range.clone(), &opts.cancel)?;
    progress("code", 0, 0);
    let code_started = Instant::now();
    let plan = plan_code_jobs(&mut frames, p, range.clone(), &opts.repo_root, &opts.cancel, phase)?;
    let wav = tmp.join("mix.wav");
    let a = Time::of_frame(range.start, fps).sample_ceil(sr);
    let b = Time::of_frame(range.end, fps).sample_ceil(sr);
    let audio_samples = b - a;
    let mix_audio = |report: &mut dyn FnMut(u64)| {
        let segs = audio_segments(p);
        let media_path = |m: &str| p.media_path(dir, m);
        if review_proxies.is_none()
            && segs.iter().any(|s| {
                s.dst_end.saturating_add(plastic_media::audio::tail_samples(&s.fx, sr)) > a
                    && s.dst_start < b
                    && (!s.fx.is_none() || s.speed.ramp.is_some())
            })
        {
            plastic_media::audio::mix_range_to_wav(&segs, &media_path, a..b, sr, &wav, report, &opts.cancel)
        } else {
            let segs = shift_segments(segs, a, b);
            plastic_media::audio::mix_to_wav(&segs, &media_path, audio_samples, sr, &wav, report, &opts.cancel)
        }
    };
    let n = range.end - range.start;
    let nv12 = prefer_nv12 && frames.gpu.supports_nv12_output();
    if nv12 {
        frames.gpu.output_nv12(true)?;
    }
    let mut overlay = watermark::Overlay::new(raster.watermark, features.watermark_image.as_ref(), features.timecode, fps, (w, h))?;
    // `None` writes the frame a deferred output still holds after the last `Some(k)`.
    let mut draw = |k: Option<u64>, write: &mut dyn FnMut(&[u8]) -> Result<()>| {
        opts.cancel.check()?;
        let at = Time::of_frame(k.unwrap_or(range.end - 1), fps) + phase;
        let pixels = match k {
            Some(k) => {
                if k + CODE_DECODE_AHEAD < range.end {
                    frames.decode_code_ahead(Time::of_frame(k + CODE_DECODE_AHEAD, fps) + phase);
                }
                frames.render_at(at)?
            }
            None => frames.gpu.flush()?,
        };
        // Deferred NV12 output hands back the frame before this one; the first call has none yet.
        if pixels.is_empty() {
            return Ok(());
        }
        write(match &mut overlay {
            Some(overlay) => overlay.apply(pixels, at),
            None => pixels,
        })?;
        #[cfg(test)]
        if let Some(after_frame_write) = after_frame_write.as_mut() { after_frame_write()?; }
        Ok(())
    };
    let encoder_config = || EncoderConfig {
        width: w, height: h, fps, audio: Some(wav.clone()), bitrate_mbps: opts.bitrate_mbps,
        out: media_out.clone(), codec: opts.codec, nv12, hlg,
    };
    let mastering_codec = MasteringCodec::for_video(raster.format, opts.codec);
    let (code_frames_rendered, audio_peak, audio_over_unity, audio_gain_db) = if overlap && !plan.jobs.is_empty()
        && matches!(raster.format, RasterFormat::Video) && !matches!(opts.codec, plastic_media::encode::Codec::Vp9)
    {
        let total = plan.jobs.len();
        let workers = export_worker_count(opts.code_workers, total);
        progress("code", 0, total as u64);
        code_overlap::run(&plan.jobs, workers, &opts.cancel,
            |worker, job, cancel| worker.render(&plan.clips[job.media].0, job.at, &job.path, &opts.repo_root, cancel,
                CodeCapture::Export { hardware: true, media: job.media, events: Some(events) }),
            |work| {
                work.prime(range.start)?;
                let mix = mix_audio(&mut |_| {})?;
                let audio_gain_db = process_export_audio(&wav, features.audio, mastering_codec, &opts.cancel)?;
                let mut enc = Encoder::spawn_with_cancel(&encoder_config(), opts.cancel.clone())?;
                let mut last = Instant::now();
                let mut reported = 0;
                let mut code_done = false;
                for k in range.clone() {
                    work.wait_for(k)?;
                    let completed = work.completed();
                    if !code_done && completed == total {
                        // Keep the existing progress stages monotonic. The audio
                        // mix and initial video frames already ran during "code".
                        progress("code", total as u64, total as u64);
                        progress("audio", audio_samples, audio_samples);
                        progress("video", enc.frames_written(), n);
                        eprintln!("{}", serde_json::json!({
                            "event": "export.code_prerender.overlap",
                            "code_ms": code_started.elapsed().as_millis() as u64,
                            "frames_written_before_code_done": enc.frames_written(),
                        }));
                        code_done = true;
                    } else if !code_done && completed > reported && (reported == 0 || last.elapsed() >= Duration::from_millis(500)) {
                        progress("code", completed as u64, total as u64);
                        reported = completed;
                        last = Instant::now();
                    }
                    draw(Some(k), &mut |rgba| enc.write_frame(rgba))?;
                    if code_done && (k - range.start).is_multiple_of(60) {
                        progress("video", k - range.start, n);
                    }
                }
                draw(None, &mut |rgba| enc.write_frame(rgba))?;
                enc.finish()?;
                Ok((work.written(), mix.peak, mix.over_unity, audio_gain_db))
            },
        )?
    } else {
        let code_frames_rendered = prerender_code_with_events(
            &plan, &opts.repo_root, opts.code_workers, &opts.cancel,
            CodePrerenderEvents { sandbox: Some(events), progress: Some(&mut |done, total| progress("code", done, total)) },
            true,
        )?;
        let (audio_peak, audio_over_unity, audio_gain_db) = if matches!(raster.format, RasterFormat::Gif(_)) {
            (0.0, 0, None)
        } else {
            let mix = mix_audio(&mut |n| progress("audio", n, audio_samples))?;
            let gain_db = process_export_audio(&wav, features.audio, mastering_codec, &opts.cancel)?;
            (mix.peak, mix.over_unity, gain_db)
        };
        let mut render = |write: &mut dyn FnMut(&[u8]) -> Result<()>| -> Result<()> {
            for k in range.clone() {
                draw(Some(k), write)?;
                if (k - range.start).is_multiple_of(60) {
                    progress("video", k - range.start, n);
                }
            }
            draw(None, write)
        };
        match raster.format {
            RasterFormat::Video => {
                let mut enc = if review_proxies.is_some() {
                    Encoder::spawn_review_segment(&encoder_config(), opts.cancel.clone())?
                } else {
                    Encoder::spawn_with_cancel(&encoder_config(), opts.cancel.clone())?
                };
                render(&mut |rgba| enc.write_frame(rgba))?;
                enc.finish()?;
            }
            format => {
                let mut enc = RasterEncoder::spawn(format, (w, h), fps, n, opts.bitrate_mbps, &wav, &tmp)?;
                render(&mut |rgba| enc.write_frame(rgba))?;
                enc.finish(&media_out, &opts.cancel)?;
            }
        }
        (code_frames_rendered, audio_peak, audio_over_unity, audio_gain_db)
    };
    opts.cancel.check()?;
    let audio_loudness = if audio_gain_db.is_some() {
        let measured = plastic_media::loudness::loudness(&media_out, None)?;
        if let Some(ceiling) = features.audio.limiter_ceiling_dbtp {
            ensure!(within_true_peak_ceiling(measured.true_peak_dbtp, ceiling),
                "encoded audio measured {:.1} dBTP, too close to or above the {:.1} dBTP ceiling to publish",
                measured.true_peak_dbtp, ceiling);
        }
        Some(measured)
    } else { None };
    ensure_output_does_not_replace_project_input(p, dir, &opts.out)?;
    #[cfg(test)]
    if let Some(before_publish) = before_publish {
        before_publish()?;
    }
    publish_export(&media_out, &opts.out, &opts.cancel)?;
    let seconds = started.elapsed().as_secs_f64();
    let stats = ExportStats {
        frames: n,
        code_frames_rendered,
        audio_peak,
        audio_over_unity,
        decoder_restarts: frames.restarts(),
        seconds,
        fps: n as f64 / seconds,
    };
    let audio = audio_loudness.zip(audio_gain_db).map(|(loudness, gain_db)| {
        let target_lufs = features.audio.target_lufs;
        let target_met = target_lufs.map(|target| (loudness.integrated_lufs - target).abs() <= 0.5);
        let limiter_met = features.audio.limiter_ceiling_dbtp.map(|ceiling| within_true_peak_ceiling(loudness.true_peak_dbtp, ceiling));
        ExportAudioReport { loudness, gain_db, target_lufs, target_met, limiter_ceiling_dbtp: features.audio.limiter_ceiling_dbtp, limiter_met }
    });
    Ok(ExportFeatureReport { stats, audio })
}

fn publish_export(staged: &Path, out: &Path, cancel: &Cancel) -> Result<()> {
    cancel.check()?;
    std::fs::rename(staged, out).context("publish export")
}

fn uses_nv12_output(raster: RasterOptions, codec: Codec, gpu_supports_nv12: bool) -> bool {
    matches!(raster.format, RasterFormat::Video)
        && !raster.watermark
        && !matches!(codec, Codec::ProRes | Codec::ProRes4444 | Codec::Vp9)
        && gpu_supports_nv12
}

#[derive(Clone, Copy)]
enum MasteringCodec { Aac, Opus, Pcm }

impl MasteringCodec {
    fn for_video(format: RasterFormat, default: Codec) -> Self {
        match (format, default) {
            (RasterFormat::ExtraVideo(ExtraVideo::Av1Webm | ExtraVideo::Av1Mkv | ExtraVideo::Vp9Mkv), _)
                | (RasterFormat::Video, Codec::Vp9) => Self::Opus,
            (RasterFormat::Video, Codec::ProRes | Codec::ProRes4444) => Self::Pcm,
            _ => Self::Aac,
        }
    }

    fn probe(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Aac => ("m4a", &["-c:a", "aac", "-b:a", "192k"]),
            Self::Opus => ("webm", &["-c:a", "libopus", "-b:a", "160k"]),
            Self::Pcm => ("wav", &["-c:a", "pcm_s16le"]),
        }
    }
}

fn run_mastering_pass(cmd: &mut Command, cancel: &Cancel) -> Result<()> {
    cancel.check()?;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().context("start export audio mastering")?;
    let mut stderr = child.stderr.take().context("read export audio mastering diagnostics")?;
    let diagnostics = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = diagnostics.join();
            return Err(plastic_media::cancel::Cancelled.into());
        }
        if let Some(status) = child.try_wait().context("wait for export audio mastering")? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    let stderr = diagnostics.join().unwrap_or_default();
    ensure!(status.success(), "ffmpeg export audio mastering failed: {stderr}");
    Ok(())
}

pub(crate) fn within_true_peak_ceiling(reported: f64, ceiling: f64) -> bool {
    // FFmpeg's EBU R128 summary rounds to one decimal place.
    reported + 0.05 <= ceiling
}

fn process_export_audio(wav: &Path, options: AudioExportOptions, codec: MasteringCodec, cancel: &Cancel) -> Result<Option<f64>> {
    if !options.enabled() {
        return Ok(None);
    }
    cancel.check()?;
    if let Some(target) = options.target_lufs {
        ensure!(target.is_finite() && (-36.0..=0.0).contains(&target), "target loudness must be between -36 and 0 LUFS");
    }
    if let Some(ceiling) = options.limiter_ceiling_dbtp {
        ensure!(ceiling.is_finite() && (-20.0..=0.0).contains(&ceiling), "limiter ceiling must be between -20 and 0 dBTP");
    }
    let before = plastic_media::loudness::loudness(wav, None)?;
    if !before.true_peak_dbtp.is_finite() {
        return Ok(Some(0.0));
    }
    let mut gain = options.target_lufs.map_or(0.0, |target| target - before.integrated_lufs);
    let mut headroom = 0.5;
    let (extension, codec_args) = codec.probe();
    let encoded = wav.with_extension(format!("probe.{extension}"));
    let candidate = wav.with_extension("candidate.wav");
    let ready = wav.with_extension("mastered.wav");
    let mut best: Option<(f64, f64)> = None;
    for _ in 0..4 {
        let mut filter = format!("volume={gain:.3}dB");
        if let Some(ceiling) = options.limiter_ceiling_dbtp {
            let limit = 10f64.powf((ceiling - headroom) / 20.0).max(0.0625);
            filter.push_str(&format!(",aresample=192000,alimiter=limit={limit:.8}:attack=2:release=40:level=false:latency=true,aresample=48000"));
        }
        let command = |input: &Path| {
            let mut cmd = Command::new("ffmpeg");
            cmd.args(["-nostdin", "-hide_banner", "-v", "error", "-y", "-i"]).arg(input)
                .args(["-map", "0:a:0"]);
            cmd
        };
        run_mastering_pass(command(wav).args(["-af", &filter, "-ac", "2", "-ar", "48000", "-c:a", "pcm_f32le"]).arg(&candidate), cancel)?;
        run_mastering_pass(command(&candidate).args(codec_args).arg(&encoded), cancel)?;
        let measured = plastic_media::loudness::loudness(&encoded, None)?;
        if let Some(ceiling) = options.limiter_ceiling_dbtp
            && !within_true_peak_ceiling(measured.true_peak_dbtp, ceiling)
        {
            headroom += measured.true_peak_dbtp - ceiling + 0.3;
            continue;
        }
        let residual = options.target_lufs.map_or(0.0, |target| target - measured.integrated_lufs);
        if best.is_none_or(|(error, _)| residual.abs() < error) {
            best = Some((residual.abs(), gain));
            std::fs::rename(&candidate, &ready)?;
        } else {
            break;
        }
        if residual.abs() <= 0.2 { break; }
        gain += residual.clamp(-6.0, 6.0);
    }
    let (_, gain) = best.context("audio could not be encoded within the requested true-peak ceiling")?;
    cancel.check()?;
    std::fs::rename(ready, wav).context("replace export mix with mastered audio")?;
    Ok(Some(gain))
}

pub fn ensure_output_does_not_replace_project_input(p: &Project, dir: &Path, out: &Path) -> Result<()> {
    ensure_output_does_not_replace_sources(p, dir, out, &[])
}

/// Refuse outputs that alias project inputs or any additional source currently
/// owned by an open project/library import. Callers should pass canonical or
/// original source paths; this check also resolves relative paths and detects
/// symlink and (on Unix) hard-link aliases.
pub fn ensure_output_does_not_replace_sources(
    p: &Project, dir: &Path, out: &Path, additional_sources: &[PathBuf],
) -> Result<()> {
    let target = output_identity(out)?;
    let mut protected = vec![dir.join("project.json"), dir.join("timeline.tsx"), dir.join("transcript.json")];
    protected.extend(p.media.iter().filter(|(_, media)| !media.path.as_os_str().is_empty())
        .filter_map(|(id, _)| p.media_path(dir, id)));
    protected.extend(additional_sources.iter().cloned());
    for source in protected {
        if output_aliases(&target, &source)? {
            anyhow::bail!("export output {} aliases project input {}", out.display(), source.display());
        }
    }
    Ok(())
}

struct OutputIdentity {
    path: PathBuf,
    #[cfg(unix)]
    file: Option<(u64, u64)>,
}

fn output_identity(path: &Path) -> Result<OutputIdentity> {
    let absolute = if path.is_absolute() { path.to_owned() } else { std::env::current_dir()?.join(path) };
    let path = match std::fs::canonicalize(&absolute) {
        Ok(path) => path,
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {
            let mut prefix = absolute.clone();
            let mut suffix = Vec::new();
            let canonical = loop {
                match std::fs::canonicalize(&prefix) {
                    Ok(path) => break path,
                    Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {
                        let name = prefix.file_name().context("export path has no existing ancestor")?.to_owned();
                        suffix.push(name);
                        ensure!(prefix.pop(), "export path has no existing ancestor");
                    }
                    Err(error) => return Err(error.into()),
                }
            };
            suffix.into_iter().rev().fold(canonical, |path, name| path.join(name))
        }
        Err(error) => return Err(error.into()),
    };
    #[cfg(unix)]
    let file = match std::fs::metadata(&path) {
        Ok(metadata) => {
            use std::os::unix::fs::MetadataExt as _;
            Some((metadata.dev(), metadata.ino()))
        }
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => None,
        Err(error) => return Err(error.into()),
    };
    Ok(OutputIdentity { path, #[cfg(unix)] file })
}

fn output_aliases(target: &OutputIdentity, source: &Path) -> Result<bool> {
    let source = output_identity(source)?;
    if target.path == source.path { return Ok(true); }
    #[cfg(unix)]
    if target.file.is_some() && target.file == source.file { return Ok(true); }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_export_is_limited_to_supported_unwatermarked_video_formats() {
        let video = RasterOptions { format: RasterFormat::Video, watermark: false };
        assert!(uses_nv12_output(video, Codec::H264, true));
        assert!(uses_nv12_output(video, Codec::H264Mov, true));
        assert!(uses_nv12_output(video, Codec::H264Mkv, true));
        assert!(uses_nv12_output(video, Codec::Hevc, true));
        assert!(!uses_nv12_output(video, Codec::ProRes, true));
        assert!(!uses_nv12_output(video, Codec::Vp9, true));
        assert!(!uses_nv12_output(RasterOptions { watermark: true, ..video }, Codec::H264, true));
        let gif = GifOptions { colors: 32, dither: GifDither::None, phase: Time::ZERO };
        assert!(!uses_nv12_output(RasterOptions { format: RasterFormat::Gif(gif), ..video }, Codec::H264, true));
        assert!(!uses_nv12_output(RasterOptions { format: RasterFormat::ExtraVideo(ExtraVideo::HevcMov), ..video }, Codec::H264, true));
        assert!(!uses_nv12_output(video, Codec::H264, false));
    }

    #[test]
    fn odd_native_h264_size_is_refused_before_encoding() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-odd-native-h264"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        write_solid_png(&dir.join("a.png"), [24, 128, 232, 255]);
        let mut project = image_project();
        project.canvas.width = 17;
        let opts = ExportOptions {
            out: dir.join("odd.mp4"), frames: Some(0..1), bitrate_mbps: 4, repo_root: PathBuf::new(),
            code_workers: 1, cancel: Cancel::new(), codec: Codec::H264, size: None, fps: None,
        };
        let err = export(&project, &dir, &opts, &mut |_, _, _| {}).unwrap_err();
        assert!(err.to_string().contains("NV12 output needs even canvas dimensions"), "{err:#}");
        assert!(!opts.out.exists());
        Ok(())
    }

    fn seg(dst: (u64, u64), src: u64) -> AudioSeg {
        AudioSeg { media: "m".into(), src_start: src, dst_start: dst.0, dst_end: dst.1, gain: 1.0, fade_in: 0, fade_out: 0, fade_offset: 0, fade_len: dst.1-dst.0, fade_in_easing: Default::default(), fade_out_easing: Default::default(), rate: 1.0, speed: Default::default(), fx: Default::default(), clip_start: plastic_core::time::Time::ZERO }
    }

    #[test]
    fn shifting_trims_segments_to_the_range() {
        let out = shift_segments(vec![seg((0, 100), 0), seg((100, 300), 1000), seg((300, 400), 0)], 150, 250);
        let mut expected = seg((0, 100), 1050);
        expected.fade_offset = 50;
        expected.fade_len = 200;
        assert_eq!(out, vec![expected]);
    }

    #[test]
    fn export_refuses_media_manifest_and_source_destinations_before_rendering() -> Result<()> {
        use plastic_core::model::Media;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-input-alias"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let media = dir.join("off-timeline.mov");
        let original = b"keep linked originals";
        std::fs::write(&media, original)?;
        let mut project = image_project();
        project.media.insert("off-timeline".into(), Media {
            name: "Off timeline".into(), path: media.clone(),
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false },
        });
        project.media.insert("missing-off-timeline".into(), Media {
            name: "Missing off timeline".into(), path: "missing-folder/missing.mov".into(),
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false },
        });
        let opts = ExportOptions {
            out: media.clone(), frames: Some(0..1), bitrate_mbps: 4, repo_root: PathBuf::new(),
            code_workers: 1, cancel: Cancel::new(), codec: Default::default(), size: None, fps: None,
        };
        let err = export(&project, &dir, &opts, &mut |_, _, _| {}).expect_err("must not overwrite any project media");
        assert!(err.to_string().contains("aliases project input"), "{err:#}");
        assert_eq!(std::fs::read(&media)?, original);

        for (name, bytes) in [
            ("project.json", b"project manifest".as_slice()),
            ("timeline.tsx", b"saved source".as_slice()),
            ("transcript.json", b"saved transcript".as_slice()),
        ] {
            let critical = dir.join(name);
            std::fs::write(&critical, bytes)?;
            let err = ensure_output_does_not_replace_project_input(&project, &dir, &critical)
                .expect_err("must not overwrite project state");
            assert!(err.to_string().contains(name), "{err:#}");
            assert_eq!(std::fs::read(&critical)?, bytes);
        }

        let separate = dir.join("delivery.mov");
        ensure_output_does_not_replace_project_input(&project, &dir, &separate)?;
        ensure_output_does_not_replace_project_input(&project, &dir, &dir.join("not-created-yet/delivery.mov"))?;

        let imported = dir.join("library-import.wav");
        std::fs::write(&imported, b"library source")?;
        let err = ensure_output_does_not_replace_sources(&project, &dir, &imported, std::slice::from_ref(&imported))
            .expect_err("additional open/library inputs must also be protected");
        assert!(err.to_string().contains("library-import.wav"), "{err:#}");
        assert_eq!(std::fs::read(&imported)?, b"library source");
        #[cfg(unix)]
        {
            let hard_link = dir.join("same-inode.mov");
            std::fs::hard_link(&media, &hard_link)?;
            assert!(ensure_output_does_not_replace_project_input(&project, &dir, &hard_link).is_err());
        }
        #[cfg(unix)]
        {
            let symlink = dir.join("source-link.mov");
            std::os::unix::fs::symlink(&media, &symlink)?;
            assert!(ensure_output_does_not_replace_project_input(&project, &dir, &symlink).is_err());
        }
        Ok(())
    }

    #[test]
    fn trimmed_export_preserves_original_fade_coordinates() {
        let mut original = seg((0, 100), 0);
        original.fade_in = 80;
        original.fade_out = 80;
        let shifted = shift_segments(vec![original], 20, 60);
        assert_eq!(shifted[0].fade_in, 80);
        assert_eq!(shifted[0].fade_out, 80);
    }

    #[test]
    fn trimmed_export_advances_source_at_playback_rate() {
        let mut original = seg((0, 100), 1000);
        original.rate = 2.0;
        let shifted = shift_segments(vec![original], 20, 60);
        assert_eq!(shifted[0].src_start, 1040);
        assert_eq!(shifted[0].fade_offset, 20);
    }

    #[test]
    fn range_export_starting_inside_reverb_tail_keeps_tail_audio() {
        let dir = std::env::temp_dir().join(format!("plastic-export-tail-range-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("bg.png");
        let mut enc = png::Encoder::new(std::fs::File::create(&img).unwrap(), 16, 16);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&[100u8; 16 * 16 * 3]).unwrap();
        let wav = dir.join("tone.wav");
        assert!(std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=0.5*sin(2*PI*440*t):s=48000:d=0.5", "-c:a", "pcm_f32le"])
            .arg(&wav).status().unwrap().success());
        let p: Project = serde_json::from_value(serde_json::json!({
            "id": "tail", "name": "tail",
            "canvas": {"width": 16, "height": 16, "fps": 30, "sample_rate": 48000},
            "media": {
                "bg": {"name": "bg.png", "path": "bg.png", "type": "image", "width": 16, "height": 16},
                "tone": {"name": "tone.wav", "path": "tone.wav", "type": "audio", "duration": "0.5s"}
            },
            "tracks": [
                {"id": "v", "name": "V", "kind": "video", "visible": true, "muted": false, "items": [
                    {"id": "i", "name": "i", "type": "image", "media": "bg", "start": 0, "end": "2s",
                     "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}, "opacity": 1}}
                ]},
                {"id": "a", "name": "A", "kind": "audio", "visible": true, "muted": false, "items": [
                    {"id": "s", "name": "s", "type": "audio", "media": "tone", "start": 0, "end": "0.5s", "src_in": 0,
                     "gain": {"volume": 100, "fx": {"reverb": {"mix": 0.5, "decay": 1.5}}}}
                ]}
            ]
        })).unwrap();
        let out = dir.join("range.mp4");
        let opts = ExportOptions {
            out: out.clone(),
            frames: Some(24..48), // 0.8s..1.6s, completely inside the reverb tail after 0.5s out-point
            bitrate_mbps: 2,
            repo_root: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."),
            code_workers: 1,
            cancel: Default::default(),
            codec: plastic_media::encode::Codec::H264,
            size: None,
            fps: None,
        };
        export(&p, &dir, &opts, &mut |_, _, _| {}).unwrap();
        let decoded = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"]).arg(&out)
            .args(["-vn", "-f", "f32le", "-ac", "2", "-ar", "48000", "pipe:1"])
            .output().unwrap();
        assert!(decoded.status.success());
        let samples: Vec<f32> = decoded.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let rms = (samples.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / samples.len().max(1) as f64).sqrt();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(rms > 0.005, "range export starting inside reverb tail produced silence (rms={rms})");
    }

    #[test]
    fn adjustment_preset_precedes_farther_adjustment_sliders() {
        use plastic_core::color::Sliders;
        let mut frames = Frames::new(Arc::new(image_project()), Path::new("."), 16, 16).unwrap();
        let nearest = ColorWork { preset: Some(("black-and-white".into(), 1.0)), ..Default::default() };
        let farther = ColorWork { sliders: Some(Sliders { temperature: 100.0, ..Default::default() }), ..Default::default() };
        let (_, lut, _) = frames.layer_lut(&Look::default(), &[&nearest, &farther]).unwrap();
        let image = [128, 128, 128, 255].repeat(16 * 16);
        let look = Look::default();
        let layer = DrawLayer { key: "adjusted", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { lut: Some((1, &lut)), ..Default::default() } };
        let got = &frames.gpu.render(&[layer]).unwrap()[..4];
        assert!(got[0].abs_diff(154) <= 1 && got[1].abs_diff(128) <= 1 && got[2].abs_diff(103) <= 1, "{got:?}");
    }

    #[test]
    fn connected_dissolve_renders_midpoint_during_preroll() {
        use plastic_core::model::{Content, Transition};
        let mut p = image_project();
        let transition = Transition { preset: "dissolve".into(), duration: Some(Time::from_millis(600)), easing: None, direction: None };
        if let Content::Image { look, .. } = &mut p.tracks[0].items[0].content { look.transition_out = Some(transition.clone()); }
        if let Content::Image { look, .. } = &mut p.tracks[0].items[1].content { look.transition_in = Some(transition); }
        let mut frames = Frames::new(Arc::new(p), Path::new("."), 16, 16).unwrap();
        frames.images.insert("a".into(), Arc::new([255, 0, 0, 255].repeat(16 * 16)));
        frames.images.insert("b".into(), Arc::new([0, 0, 255, 255].repeat(16 * 16)));
        let got = &frames.render(42).unwrap()[..4];
        assert!(got[0].abs_diff(128) <= 1 && got[1] == 0 && got[2].abs_diff(128) <= 1, "{got:?}");
    }

    #[test]
    fn mask_glitch_breaks_the_incoming_layer_in() {
        use plastic_core::model::{Content, Transition};
        let mut p = image_project();
        p.tracks[0].items.truncate(1);
        if let Content::Image { look, .. } = &mut p.tracks[0].items[0].content {
            look.transition_in = Some(Transition { preset: "mask-glitch".into(), duration: Some(Time::from_millis(500)), easing: None, direction: None });
        }
        let fps = u64::from(p.canvas.fps);
        let mut frames = Frames::new(Arc::new(p), Path::new("."), 16, 16).unwrap();
        frames.images.insert("a".into(), Arc::new([255; 16 * 16 * 4].to_vec()));
        let mut lit = |k| frames.render(k).unwrap().iter().step_by(4).filter(|v| **v > 127).count();
        assert_eq!(lit(0), 0);
        let half = lit(fps * 2 / 5); // 80 % of the way through half a second
        assert!((100..256).contains(&half), "{half} of 256 pixels");
        assert_eq!(lit(fps), 256);
    }

    #[test]
    fn transition_zero_grading_overrides_item_sliders() {
        use plastic_core::model::{Content, Transition};
        use plastic_core::color::Sliders;
        let mut p = image_project();
        p.tracks[0].items.truncate(1);
        if let Content::Image { look, .. } = &mut p.tracks[0].items[0].content {
            look.color.sliders = Some(Sliders { exposure: 2.0, temperature: 100.0, ..Default::default() });
            look.transition_in = Some(Transition { preset: "light-leak".into(), duration: Some(Time::from_millis(600)), easing: None, direction: None });
        }
        let mut frames = Frames::new(Arc::new(p), Path::new("."), 16, 16).unwrap();
        frames.images.insert("a".into(), Arc::new([64, 64, 64, 255].repeat(16 * 16)));
        let got = &frames.render(0).unwrap()[..4];
        assert_eq!(got, &[19, 19, 19, 255]);
    }

    #[test]
    fn preset_only_adjustment_uses_32_grid_and_shader_intensity() {
        let mut frames = Frames::new(Arc::new(image_project()), Path::new("."), 16, 16).unwrap();
        let adjustment = ColorWork { preset: Some(("high-contrast".into(), 0.5)), ..Default::default() };
        let (key, lut, intensity) = frames.layer_lut(&Look::default(), &[&adjustment]).unwrap();
        assert_eq!(lut.len(), 32_usize.pow(3) * 4);
        assert_eq!(intensity, 0.5);
        let image = [64, 128, 192, 255].repeat(16 * 16);
        let look = Look::default();
        let layer = DrawLayer { key: "preset", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { lut: Some((key, &lut)), lut_intensity: Some(intensity), ..Default::default() } };
        let got = &frames.gpu.render(&[layer]).unwrap()[..4];
        assert!(got[0].abs_diff(37) <= 1 && got[1].abs_diff(128) <= 1 && got[2].abs_diff(214) <= 1, "{got:?}");
    }

    #[test]
    fn hidden_unsupported_items_export_black_but_unhiding_rejects() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-hidden-unsupported"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = image_project();
        for item in &mut p.tracks[0].items { item.hidden = true; }
        p.tracks[0].items[0].unsupported.insert("shader".into(), serde_json::json!({"source":"void main() {}"}));
        let opts = ExportOptions { out: dir.join("out.mp4"), frames: Some(0..1), bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1, cancel: Default::default(), codec: Default::default(), size: None, fps: None };
        let stats = export(&p, &dir, &opts, &mut |_, _, _| {}).unwrap();
        assert_eq!(stats.frames, 1);
        let decoded = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(&opts.out).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]).output().unwrap();
        assert!(decoded.status.success());
        assert!(decoded.stdout.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
        p.tracks[0].items[0].hidden = false;
        let err = export(&p, &dir, &opts, &mut |_, _, _| {}).unwrap_err();
        assert!(err.to_string().contains("attributes plastic cannot render"), "{err:#}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn editor_export_without_an_override_keeps_canvas_fps() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-editor-export-fps"), "test");
        std::fs::create_dir(&dir).unwrap();
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let dir = Scratch(dir);
        let mut p = image_project();
        (p.canvas.width, p.canvas.height, p.canvas.fps) = (1920, 1080, 60);
        p.tracks[0].items.truncate(1);
        p.tracks[0].items[0].hidden = true;
        p.tracks[0].items[0].end = Time::from_millis(200);
        let opts = ExportOptions { out: dir.0.join("out.mp4"), frames: None, bitrate_mbps: 4,
            repo_root: PathBuf::new(), code_workers: 1, cancel: Default::default(), codec: Default::default(), size: None, fps: None };
        assert_eq!(export(&p, &dir.0, &opts, &mut |_, _, _| {}).unwrap().frames, 12);
        let probe = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_streams", "-of", "json"])
            .arg(&opts.out).output().unwrap();
        assert!(probe.status.success(), "{}", String::from_utf8_lossy(&probe.stderr));
        let video: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let video = &video["streams"][0];
        assert_eq!(video["width"], 1920);
        assert_eq!(video["height"], 1080);
        assert_eq!(video["r_frame_rate"], "60/1");
        assert_eq!(video["nb_frames"], "12");
    }

    #[test]
    fn export_rejects_empty_project_before_rendering() {
        use plastic_core::model::Canvas;
        let p = Project { id: "p".into(), name: "p".into(), canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: 48000 }, media: BTreeMap::new(), tracks: vec![], provenance: None, markers: Default::default(), };
        let opts = ExportOptions { out: std::env::temp_dir().join(format!("plastic-empty-{}.mp4", std::process::id())), frames: None, bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1, cancel: Default::default(), codec: Default::default(), size: None, fps: None };
        let err = export(&p, Path::new("."), &opts, &mut |_, _, _| {}).unwrap_err();
        assert!(err.to_string().contains("empty"), "{err:#}");
    }

    fn image_project() -> Project {
        use plastic_core::model::{Canvas, Content, Item, Media, Track, TrackKind};
        let media = ["a", "b"].into_iter().map(|id| (id.into(), Media { name: id.into(), path: format!("{id}.png").into(), kind: MediaKind::Image { width: 16, height: 16 } })).collect();
        let items = ["a", "b"].into_iter().enumerate().map(|(n, id)| Item {
            id: id.into(), name: id.into(), start: Time::from_millis(n as i64 * 1000), end: Time::from_millis((n as i64 + 1) * 1000),
            content: Content::Image { media: id.into(), look: Look::default() }, unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }).collect();
        Project { id: "p".into(), name: "p".into(), canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: 48000 }, media, tracks: vec![Track { unsupported: Default::default(), id: "t".into(), name: "t".into(), kind: TrackKind::Video, visible: true, muted: false, items, locked: Default::default(), solo: Default::default(), }], provenance: None, markers: Default::default(), }
    }

    #[test]
    fn frames_release_inactive_source_images() {
        let dir = std::env::temp_dir().join(format!("plastic-image-retention-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for id in ["a", "b"] {
            let file = std::fs::File::create(dir.join(format!("{id}.png"))).unwrap();
            let mut encoder = png::Encoder::new(file, 16, 16);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&[255; 16 * 16 * 4]).unwrap();
        }
        let p = image_project();
        let mut frames = Frames::new(Arc::new(p.clone()), &dir, 16, 16).unwrap();
        frames.render(0).unwrap();
        frames.render(60).unwrap();
        assert_eq!(frames.images.keys().collect::<Vec<_>>(), vec!["b"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn write_solid_png(path: &Path, color: [u8; 4]) {
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(file, 16, 16);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels = color.repeat(16 * 16);
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    }

    #[test]
    fn set_project_reloads_same_id_image_pixels() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-image-project-swap"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        write_solid_png(&dir.join("a.png"), [255, 0, 0, 255]);
        let first = image_project();
        let mut frames = Frames::new(Arc::new(first.clone()), &dir, 16, 16).unwrap();
        let red = frames.render(0).unwrap().to_vec();

        write_solid_png(&dir.join("a.png"), [0, 0, 255, 255]);
        frames.set_project(Arc::new(first));
        let blue = frames.render(0).unwrap().to_vec();

        assert_eq!(&red[..4], &[255, 0, 0, 255]);
        assert_eq!(&blue[..4], &[0, 0, 255, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn set_project_reloads_caption_pixels() {
        use plastic_core::model::{CaptionPosition, CaptionStyle, Content, TrackKind};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-caption-project-swap"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let mut first = image_project();
        first.media.clear();
        first.tracks[0].kind = TrackKind::Caption;
        first.tracks[0].items.truncate(1);
        first.tracks[0].items[0].content = Content::Caption {
            text: "Edit".into(),
            style: CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Center), transform: None, opacity: 1.0, segments: Vec::new(), highlight: "#FF0000".into(), overrides: Default::default() },
            words: vec![plastic_core::model::Word { text: "Edit".into(), start: Time::ZERO, end: Time::from_millis(1000) }],
        };
        let mut frames = Frames::new(Arc::new(first.clone()), &dir, 640, 360).unwrap();
        let old = frames.render(6).unwrap().to_vec();

        first.tracks[0].items[0].content = Content::Caption {
            text: "Edit".into(),
            style: CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Center), transform: None, opacity: 1.0, segments: Vec::new(), highlight: "#0000FF".into(), overrides: Default::default() },
            words: vec![plastic_core::model::Word { text: "Edit".into(), start: Time::ZERO, end: Time::from_millis(1000) }],
        };
        frames.set_project(Arc::new(first));
        let new = frames.render(6).unwrap().to_vec();

        assert!(old.as_chunks::<4>().0.iter().any(|p| p[0] > p[2]));
        assert!(new.as_chunks::<4>().0.iter().any(|p| p[2] > p[0]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn video_project(path: &Path) -> Project {
        use plastic_core::model::{Content, Media, TrackKind};
        let mut project = image_project();
        project.media.clear();
        project.media.insert("video".into(), Media {
            name: "video".into(),
            path: path.to_path_buf(),
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false },
        });
        project.tracks[0].kind = TrackKind::Video;
        project.tracks[0].items.truncate(1);
        project.tracks[0].items[0].content = Content::Video { audio_source: None, media: "video".into(), src_in: Time::ZERO, audio: None, look: Look::default(), speed: Default::default() };
        project
    }

    fn write_solid_video(path: &Path, color: &str) {
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", &format!("color=c={color}:s=16x16:r=60:d=1"), "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn preview_reports_missing_stabilization_analysis_with_source_context() {
        use plastic_core::model::Content;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-stabilize-cache"), "test");
        std::fs::create_dir(&dir).unwrap();
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let source = dir.join("camera.mp4");
        write_solid_video(&source, "red");
        let mut project = video_project(&source);
        if let Content::Video { look, .. } = &mut project.tracks[0].items[0].content {
            look.stabilize = Some(plastic_core::stabilize::Stabilize::default());
        }
        let mut frames = Frames::new(Arc::new(project), &dir, 16, 16).unwrap();
        let error = format!("{:#}", frames.render(0).unwrap_err());
        assert!(error.contains("No current stabilization analysis"), "{error}");
        assert!(error.contains("Run plastic media stabilize"), "{error}");
    }

    #[test]
    fn preview_video_probe_refreshes_a_relinked_media_id() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-probe"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let red = dir.join("red.mp4");
        let blue = dir.join("blue.mp4");
        write_solid_video(&red, "red");
        write_solid_video(&blue, "blue");
        let mut frames = Frames::new(Arc::new(video_project(&red)), &dir, 16, 16)?;
        frames.probe_preview_videos(Cancel::new());
        frames.set_project(Arc::new(video_project(&blue)));
        let probe = frames.preview_video_probe.as_ref().context("probe survives a relink")?;
        loop {
            let (revision, id, mut source) = probe.ready.recv_timeout(std::time::Duration::from_secs(5))?;
            if revision != probe.revision { continue; }
            let nv12 = source.frame(0)?;
            let rgba = plastic_media::matte::nv12_with_matte(&nv12, 16, 16, &[235], 1, 1, false);
            assert_eq!(id, "video");
            assert!(rgba[0] < 16 && rgba[2] >= 240, "{:?}", &rgba[..4]);
            break;
        }
        Ok(())
    }

    #[test]
    fn overlapping_video_sources_composite_in_layer_order_after_seeks() {
        use plastic_core::model::Content;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-ordered-videos"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let red = dir.join("red.mp4");
        let blue = dir.join("blue.mp4");
        write_solid_video(&red, "red");
        write_solid_video(&blue, "blue");
        let mut project = video_project(&red);
        project.media.insert("blue".into(), video_project(&blue).media.remove("video").unwrap());
        let mut top = project.tracks[0].clone();
        top.id = "top".into();
        top.items[0].id = "overlay".into();
        if let Content::Video { media, look, .. } = &mut top.items[0].content {
            *media = "blue".into();
            look.opacity = 0.5;
        }
        project.tracks.insert(0, top);
        let mut frames = Frames::new(Arc::new(project), &dir, 16, 16).unwrap();
        let center = (8 * 16 + 8) * 4;
        let first = frames.render(52).unwrap().to_vec();
        let pixel = &first[center..center + 4];
        assert!(pixel[0] > 115 && pixel[0] < 150 && pixel[2] > 115 && pixel[2] < 150, "{pixel:?}");
        assert_eq!(frames.render(6).unwrap(), first, "both seeks must draw blue over red");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn set_project_reopens_same_id_video_source() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-video-project-swap"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let red_path = dir.join("red.mp4");
        let blue_path = dir.join("blue.mp4");
        write_solid_video(&red_path, "red");
        write_solid_video(&blue_path, "blue");
        let first = video_project(&red_path);
        let mut frames = Frames::new(Arc::new(first), &dir, 16, 16).unwrap();
        let red = frames.render(0).unwrap().to_vec();

        frames.set_project(Arc::new(video_project(&blue_path)));
        let blue = frames.render(0).unwrap().to_vec();

        let red_center = &red[(8 * 16 + 8) * 4..(8 * 16 + 8) * 4 + 4];
        let blue_center = &blue[(8 * 16 + 8) * 4..(8 * 16 + 8) * 4 + 4];
        assert!(red_center[0] > red_center[2] + 100, "red pixel {red_center:?}");
        assert!(u32::from(blue_center[2]) > u32::from(blue_center[0]) + 100, "blue pixel {blue_center:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn prepared_cutout_follows_live_clip_edits_and_undo() {
        use plastic_core::model::{Content, MatteBinding, MatteRef};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-bound-cutout"), "test");
        std::fs::create_dir(&dir).unwrap();
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        std::fs::create_dir(dir.join("mattes")).unwrap();
        let source = dir.join("red.mp4");
        let matte_id = "matte-camera-1";
        let matte_path = PathBuf::from(format!("mattes/{matte_id}.mkv"));
        write_solid_video(&source, "red");
        write_solid_video(&dir.join(&matte_path), "white");
        let mut project = video_project(&source);
        project.tracks[0].items[0].id = "camera".into();
        let mut cutout = project.tracks[0].clone();
        cutout.id = "cutout".into();
        cutout.name = "Cutout".into();
        cutout.items[0].id = "camera--cutout".into();
        let cutout_end = cutout.items[0].end;
        if let Content::Video { look, .. } = &mut cutout.items[0].content {
            look.matte = Some(MatteRef { media: matte_id.into(), first: Time::ZERO, invert: false });
            look.matte_binding = Some(MatteBinding { clip: "camera".into(), from: Time::ZERO, to: cutout_end });
        }
        let mut matte = project.media["video"].clone();
        matte.path = matte_path;
        project.media.insert(matte_id.into(), matte);
        let mut titles = project.tracks[0].clone();
        titles.id = "title".into();
        titles.items[0].id = "title".into();
        titles.items[0].content = Content::Text { text: String::new(), style: Default::default(), look: Look::default() };
        titles.items[0].unsupported.insert("captionComposition".into(), serde_json::json!({"mode":"behind-subject"}));
        project.tracks.splice(..0, [cutout, titles]);
        project.save(&dir).unwrap();
        let original = Project::load(&dir).unwrap();
        let mut frames = Frames::new(Arc::new(original.clone()), &dir, 16, 16).unwrap();
        let render = |frames: &mut Frames| frames.render(15).unwrap().to_vec();
        let sample = |pixels: &[u8], x: usize| pixels[(8 * 16 + x) * 4];
        let baseline = render(&mut frames);
        assert!(sample(&baseline, 3) > 200 && sample(&baseline, 12) > 200);

        let edit = |p: &mut Project, set| plastic_core::ops::apply(p, &plastic_core::ops::Op::Patch { item: "camera".into(), set }).unwrap();
        let mut shifted = original.clone();
        edit(&mut shifted, serde_json::json!({"look":{"transform":{"x":540}}}));
        frames.set_project(Arc::new(shifted.clone()));
        let translated = render(&mut frames);
        assert_eq!(sample(&translated, 3), 0, "old cutout paints where the camera no longer is");
        assert!(sample(&translated, 12) > 200);

        edit(&mut shifted, serde_json::json!({"look":{"crop":{"left":25}}}));
        plastic_core::history::save_with_history(&shifted, &dir, "crop source").unwrap();
        frames.set_project(Arc::new(Project::load(&dir).unwrap()));
        let cropped = render(&mut frames);
        assert_eq!(sample(&cropped, 10), 0, "crop must clip the cutout too");
        assert!(sample(&cropped, 13) > 200);
        frames.set_project(Arc::new(plastic_core::history::undo(&dir, None).unwrap()));
        assert_eq!(render(&mut frames), baseline, "undo restores the original composite on the same Frames instance");
        frames.set_project(Arc::new(plastic_core::history::undo(&dir, None).unwrap()));
        assert_eq!(render(&mut frames), cropped, "restoring the pre-undo revision restores the bound crop");

        let opts = ExportOptions { out: dir.join("out.mp4"), frames: Some(15..16), bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1, cancel: Default::default(), codec: Default::default(), size: None, fps: None };
        assert_eq!(export(&original, &dir, &opts, &mut |_, _, _| {}).unwrap().frames, 1);
        let mut unprepared = original;
        unprepared.tracks[0].visible = false;
        assert!(export(&unprepared, &dir, &opts, &mut |_, _, _| {}).unwrap_err().to_string().contains("cannot render yet"));
    }

    #[test]
    fn videos_are_read_while_the_graphics_of_their_frame_prerender() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-read-ahead"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let video = dir.join("video.mp4");
        assert!(Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=16x16:r=60:d=1", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video).status()?.success());
        let plain = video_project(&video);
        let mut project = plain.clone();
        let mut graphic = code_project();
        let MediaKind::Code { source, .. } = &mut graphic.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({height}) => <div style={{width:8,height,background:'#ff0000'}} />".into();
        project.media.extend(graphic.media);
        let mut overlay = graphic.tracks.remove(0);
        overlay.id = "graphic".into();
        overlay.items[0].id = "graphic".into();
        project.tracks.insert(0, overlay);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cancel = Cancel::new();
        let open = |project: &Project| -> Result<Frames> {
            let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16)?;
            frames.code_cache = dir.join("cache");
            Ok(frames)
        };

        let (mut one_by_one, mut together) = (open(&project)?, open(&project)?);
        for k in [30, 31, 5] {
            prerender_code(&mut one_by_one, k..k + 1, &root, 1, &cancel)?;
            prerender_code_and_videos(&mut together, k, &root, &cancel)?;
            let read = together.restarts();
            assert!(read > 0, "frame {k}: the video was not read ahead");
            assert_eq!(together.render(k)?, one_by_one.render(k)?, "frame {k}");
            assert_eq!(together.restarts(), read, "frame {k}: the video was read twice");
        }

        let mut no_graphic = open(&plain)?;
        prerender_code_and_videos(&mut no_graphic, 30, &root, &cancel)?;
        assert!(no_graphic.videos.is_empty(), "nothing to wait for, so nothing to read ahead");

        let cancelled = Cancel::new();
        cancelled.cancel();
        let mut aborted = open(&project)?;
        assert!(prerender_code_and_videos(&mut aborted, 30, &root, &cancelled).is_err());
        assert!(aborted.videos.is_empty(), "a cancelled read-ahead must not open or decode videos");

        std::fs::remove_file(&video)?;
        let (mut one_by_one, mut together) = (open(&project)?, open(&project)?);
        prerender_code(&mut one_by_one, 30..31, &root, 1, &cancel)?;
        prerender_code_and_videos(&mut together, 30, &root, &cancel)?;
        let error = |frames: &mut Frames| format!("{:#}", frames.render(30).unwrap_err());
        assert_eq!(error(&mut together), error(&mut one_by_one), "a missing video reads the same");
        Ok(())
    }

    #[test]
    fn cutout_refreshes_when_only_the_matte_frame_changes() {
        use plastic_core::model::{Content, MatteRef};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-matte-frame-cache"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let source = dir.join("red.mp4");
        let matte = dir.join("matte.mkv");
        assert!(Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=red:s=16x16:r=1:d=1", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&source).status().unwrap().success());
        assert!(Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=white:s=16x16:r=2:d=0.5", "-f", "lavfi", "-i", "color=c=black:s=16x16:r=2:d=0.5", "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0", "-c:v", "ffv1", "-pix_fmt", "yuv420p"])
            .arg(&matte).status().unwrap().success());
        let mut project = video_project(&source);
        let mut matte_media = project.media["video"].clone();
        matte_media.path = matte;
        project.media.insert("matte".into(), matte_media);
        if let Content::Video { look, .. } = &mut project.tracks[0].items[0].content {
            look.matte = Some(MatteRef { media: "matte".into(), first: Time::ZERO, invert: false });
        }
        let mut graphic = code_project();
        let MediaKind::Code { source, .. } = &mut graphic.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({width,height}) => <div style={{width,height,background:'#0000ff'}} />".into();
        project.media.extend(graphic.media);
        let mut background = graphic.tracks.remove(0);
        background.id = "static background".into();
        background.items[0].id = "static background".into();
        project.tracks.push(background);
        let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16).unwrap();
        frames.code_cache = dir.join("cache");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cancel = Cancel::new();
        assert_eq!(prerender_code(&mut frames, 0..31, &root, 1, &cancel).unwrap(), 1);
        let first = frames.render(0).unwrap().to_vec();
        let second = frames.render(15).unwrap().to_vec();
        assert!(frames.texts.is_none(), "no title, so no fonts to load");
        if let Content::Video { look, .. } = &mut project.tracks[0].items[0].content {
            look.matte.as_mut().unwrap().first = Time::from_millis(250);
        }
        frames.set_project(Arc::new(project.clone()));
        assert_eq!(prerender_code(&mut frames, 15..31, &root, 1, &cancel).unwrap(), 0);
        let offset_first = frames.render(15).unwrap().to_vec();
        let offset_second = frames.render(30).unwrap().to_vec();
        if let Content::Video { look, .. } = &mut project.tracks[0].items[0].content {
            look.matte.as_mut().unwrap().invert = true;
        }
        frames.set_project(Arc::new(project));
        assert_eq!(prerender_code(&mut frames, 15..31, &root, 1, &cancel).unwrap(), 0);
        let inverted_first = frames.render(15).unwrap().to_vec();
        let inverted_second = frames.render(30).unwrap().to_vec();
        assert!(first[0] > 200, "the initial matte keeps the red source: {:?}", &first[..4]);
        assert_eq!(&second[..4], &[0, 0, 255, 255], "the later black matte reveals the same graphic while the camera frame is held");
        assert!(offset_first[0] > 200, "matte zero aligns to its first source time");
        assert_eq!(&offset_second[..4], &[0, 0, 255, 255]);
        assert_eq!(&inverted_first[..4], &[0, 0, 255, 255]);
        assert!(inverted_second[0] > 200, "inversion reveals the camera at the later matte frame");
    }

    #[test]
    fn invalid_matte_time_returns_error_and_render_can_retry() {
        use plastic_core::model::{Content, MatteRef};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-matte-time-overflow"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("red.mp4");
        write_solid_video(&source, "red");
        let mut project = video_project(&source);
        if let Content::Video { look, .. } = &mut project.tracks[0].items[0].content {
            look.matte = Some(MatteRef { media: "video".into(), first: Time(i64::MIN), invert: false });
        }
        let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| frames.render(0).map(|_| ())));
        assert!(result.unwrap().unwrap_err().to_string().contains("matte source time overflow"));
        if let Content::Video { look, .. } = &mut project.tracks[0].items[0].content {
            look.matte = None;
        }
        frames.set_project(Arc::new(project));
        assert!(frames.render(0).unwrap()[0] > 200);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn relinking_media_refreshes_decoded_images_and_gpu_slots() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-relinked-image"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, color) in [("a.png", [255, 0, 0, 255]), ("replacement.png", [0, 0, 255, 255])] {
            let mut encoder = png::Encoder::new(std::fs::File::create(dir.join(name)).unwrap(), 16, 16);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&color.repeat(16 * 16)).unwrap();
        }
        let mut project = image_project();
        let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16).unwrap();
        assert_eq!(&frames.render(0).unwrap()[..4], &[255, 0, 0, 255]);
        project.media.get_mut("a").unwrap().path = "replacement.png".into();
        frames.set_project(Arc::new(project));
        assert_eq!(&frames.render(0).unwrap()[..4], &[0, 0, 255, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_ahead_decode_retries_after_atomic_png_publish_and_keeps_missing_errors() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-ahead-publish"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let path = dir.join("frame.png");
        let missing = path.clone();
        let (done, finished) = std::sync::mpsc::channel();
        let ahead = std::thread::spawn(move || {
            let result = decode_png_premultiplied(&missing);
            done.send(()).expect("test receiver remains open");
            result
        });
        finished.recv()?;

        let staged = dir.join("frame.staged.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&staged)?, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&[17, 99, 231, 255])?;
        std::fs::rename(&staged, &path)?;

        let (width, height, pixels) = decode_ahead_or_read(&path, Some(ahead))?;
        assert_eq!((width, height), (1, 1));
        assert_eq!(pixels, [17, 99, 231, 255]);
        let err = decode_ahead_or_read(&dir.join("still-missing.png"), None).unwrap_err();
        assert_eq!(err.downcast_ref::<std::io::Error>().map(std::io::Error::kind), Some(std::io::ErrorKind::NotFound));
        Ok(())
    }

    #[test]
    fn code_decode_ahead_stays_bounded_without_dropping_pending_handles() -> Result<()> {
        let mut frames = Frames::new(Arc::new(code_project()), Path::new("."), 16, 16)?;
        frames.renderer_key = Some("test-renderer".into());
        for index in 0..64 {
            let path = PathBuf::from(format!("pending-{index}.png"));
            frames.code_ahead.insert(path, std::thread::spawn(|| Ok((1, 1, Vec::new()))));
        }

        frames.decode_code_ahead(Time::ZERO);

        assert_eq!(frames.code_ahead.len(), 64);
        Ok(())
    }

    #[test]
    fn frames_drop_waits_for_a_gated_png_worker_independent_of_capacity() -> Result<()> {
        let frames = Frames::new(Arc::new(code_project()), Path::new("."), 16, 16)?;
        let (worker_started, started) = std::sync::mpsc::channel();
        let (release_worker, release) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_started.send(()).expect("test receiver remains open");
            release.recv().expect("test releases gated worker");
            Ok((1, 1, Vec::new()))
        });
        let mut frames = frames;
        frames.code_ahead.insert(PathBuf::from("one-gated-frame.png"), worker);
        started.recv()?;

        let (drop_started, dropping) = std::sync::mpsc::channel();
        let (drop_done, dropped) = std::sync::mpsc::channel();
        let dropper = std::thread::spawn(move || {
            drop_started.send(()).expect("test receiver remains open");
            drop(frames);
            drop_done.send(()).expect("test receiver remains open");
        });
        dropping.recv()?;
        assert!(matches!(dropped.recv_timeout(Duration::from_millis(50)), Err(std::sync::mpsc::RecvTimeoutError::Timeout)),
            "Frames::drop must wait for its pending PNG worker");
        release_worker.send(())?;
        dropped.recv_timeout(Duration::from_secs(2))?;
        dropper.join().map_err(|_| anyhow::anyhow!("frame drop worker panicked"))?;
        Ok(())
    }

    #[test]
    fn editing_text_color_refreshes_gpu_pixels_without_media_changes() {
        use plastic_core::model::{Content, TextStyle};
        let mut project = image_project();
        project.canvas.width = 128;
        project.canvas.height = 128;
        project.tracks[0].items.truncate(1);
        project.tracks[0].items[0].content = Content::Text {
            text: "MMMM".into(), style: TextStyle { color: "#ff0000".into(), font_size: 256.0, ..Default::default() }, look: Look::default(),
        };
        let mut frames = Frames::new(Arc::new(project.clone()), Path::new("."), 128, 128).unwrap();
        let red = frames.render(0).unwrap().to_vec();
        assert!(red.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 0));
        if let Content::Text { style, .. } = &mut project.tracks[0].items[0].content { style.color = "#0000ff".into(); }
        frames.set_project(Arc::new(project));
        let expected: Vec<u8> = red.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        assert!(frames.render(0).unwrap() == expected, "the same glyph pixels must change from red to blue");
    }

    #[test]
    fn export_rejects_out_of_project_range_before_reading_sources() {
        let p = image_project();
        let opts = ExportOptions { out: std::env::temp_dir().join(format!("plastic-invalid-range-{}.mp4", std::process::id())), frames: Some(120..121), bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1, cancel: Default::default(), codec: Default::default(), size: None, fps: None };
        let err = export(&p, Path::new("."), &opts, &mut |_, _, _| {}).unwrap_err();
        assert!(err.to_string().contains("frame range"), "{err:#}");
    }

    fn code_project() -> Project {
        use plastic_core::model::{Content, Media};
        let mut p = image_project();
        p.media.clear();
        p.media.insert("code".into(), Media { name: "code".into(), path: PathBuf::new(), kind: MediaKind::Code { source: "test graphic".into(), width: 16, height: 16, assets: BTreeMap::new() } });
        p.tracks[0].items.truncate(1);
        p.tracks[0].items[0].content = Content::Code { media: "code".into(), src_in: Time::ZERO, look: Look::default() };
        p
    }

    fn fake_pattern_sidecar(root: &Path, width: u32, height: u32, frame_count: u64) -> Result<()> {
        anyhow::ensure!(width >= 8 && width.is_multiple_of(8), "pattern width must fit eight bars");
        for folder in ["tools/code-render", "assets/fonts", "tools/code-render/runtime", "tools/code-render/motion"] {
            std::fs::create_dir_all(root.join(folder))?;
        }
        std::fs::write(root.join("tools/format-ids.mjs"), "export {};\n")?;
        std::fs::write(root.join("tools/code-render/package-lock.json"), "{}")?;
        std::fs::write(root.join("assets/fonts/InterVariable.woff2"), "test font")?;
        for file in [
            "capture.mjs", "image-mips.mjs", "user-fonts.mjs", "lint.mjs", "runtime/core.js", "runtime/r3f.jsx", "runtime/lottie.jsx", "runtime/p5.jsx",
            "motion/index.jsx", "motion/blur.mjs", "motion/write-on.mjs", "motion/scene.jsx", "motion/shapes.mjs", "motion/animations.mjs",
            "motion/easing.mjs", "motion/timeline.mjs",
        ] {
            std::fs::write(root.join("tools/code-render").join(file), "test")?;
        }
        let browser = root.join("tools/code-render/fake-browser");
        std::fs::write(&browser, "fake Chromium binary")?;
        std::fs::write(root.join("tools/code-render/browser.mjs"),
            format!("console.log({});", serde_json::json!(browser)))?;
        let pngs = (0..frame_count).map(|frame| {
            let pixels: Vec<_> = (0..height).flat_map(|_| (0..width).flat_map(|x| {
                let bit = x / (width / 8);
                let value = if frame & (1 << bit) != 0 { 255 } else { 0 };
                [value, value, value, 255]
            })).collect();
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, width, height);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.write_header()?.write_image_data(&pixels)?;
            }
            Ok::<_, anyhow::Error>(bytes)
        }).collect::<Result<Vec<_>>>()?;
        let pngs = serde_json::to_string(&pngs)?;
        let script = format!(r#"import fs from 'node:fs';
import readline from 'node:readline';
console.log(JSON.stringify({{ok:true, ready:true}}));
const frames = {pngs};
for await (const line of readline.createInterface({{input:process.stdin}})) {{
 const req=JSON.parse(line);
 if(req.op==='frame') {{
   const frame=Math.min(frames.length-1,Math.round(req.time*60));
   fs.writeFileSync(req.out,Buffer.from(frames[frame]));
   console.log(JSON.stringify({{ok:true}}));
 }} else {{ console.log(JSON.stringify({{ok:true}})); }}
}}
"#);
        std::fs::write(root.join("tools/code-render/render.mjs"), script)?;
        Ok(())
    }

    #[test]
    fn h264_plain_and_overlapped_exports_preserve_order_count_and_final_frame() -> Result<()> {
        const WIDTH: u32 = 64;
        const HEIGHT: u32 = 16;
        const RGB_FRAME: usize = WIDTH as usize * HEIGHT as usize * 3;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-h264-frame-order"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        fake_pattern_sidecar(&dir, WIDTH, HEIGHT, 32)?;
        let mut project = code_project();
        project.canvas.width = WIDTH;
        project.canvas.height = HEIGHT;
        project.canvas.fps = 60;
        project.tracks[0].items[0].end = Time::of_frame(32, 60);
        if let MediaKind::Code { width, height, .. } = &mut project.media.get_mut("code").unwrap().kind {
            (*width, *height) = (WIDTH, HEIGHT);
        }
        let root = dir.clone();
        for (name, overlap, range) in [
            ("plain", false, 5..17),
            ("overlap", true, 5..17),
            ("single-plain", false, 20..21),
            ("single-overlap", true, 20..21),
        ] {
            let out = dir.join(format!("{name}.mp4"));
            let opts = ExportOptions {
                out: out.clone(), frames: Some(range.clone()), bitrate_mbps: 20, repo_root: root.clone(),
                code_workers: 2, cancel: Cancel::new(), codec: Codec::H264, size: None, fps: None,
            };
            let report = render_file(&project, &dir, &opts, &mut |_, _, _| {}, &|_| {}, None, RenderMode {
                overlap, code_cache: Some(dir.join(format!("cache-{name}"))), ..RenderMode::new(RasterOptions::default())
            })?;
            assert_eq!(report.stats.frames, range.end - range.start);
            let decoded = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-i"]).arg(&out)
                .args(["-an", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]).output()?;
            assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
            let (pixels, remainder) = decoded.stdout.as_chunks::<RGB_FRAME>();
            assert!(remainder.is_empty());
            assert_eq!(pixels.len() as u64, range.end - range.start);
            for (frame, pixels) in range.zip(pixels) {
                let actual = (0..8).fold(0, |value, bit| {
                    let sample = pixels[(8 * WIDTH as usize + bit * 8 + 4) * 3];
                    value | (u64::from(sample > 128) << bit)
                });
                assert_eq!(actual, frame, "{name}: changing bars must reach the encoder in order");
            }
        }
        Ok(())
    }

    #[test]
    fn p5_overlapped_prores_matches_sequential_and_keeps_frame_order() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-p5-overlap"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let mut project = code_project();
        project.canvas.width = 64;
        project.canvas.height = 16;
        project.canvas.fps = 60;
        project.tracks[0].items[0].end = Time::of_frame(80, 60);
        let MediaKind::Code { source, width, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *width = 64;
        *source = r##"export default ({time}) => Array.from({length: 7}, (_, bit) =>
          <div key={bit} style={{position: 'absolute', top: 0, left: bit * 8, width: 8, height: 16,
            backgroundColor: Math.round(time * 60) & (1 << bit) ? '#fff' : '#000'}} />)"##.into();
        let range = 5..75;
        let sequential = dir.join("sequential.mov");
        let overlapped = dir.join("overlapped.mov");
        for (overlap, out) in [(false, &sequential), (true, &overlapped)] {
            let mut first_video = None;
            let opts = ExportOptions {
                out: out.clone(), frames: Some(range.clone()), bitrate_mbps: 4, repo_root: root.clone(),
                code_workers: 2, cancel: Cancel::new(), codec: plastic_media::encode::Codec::ProRes,
                size: None, fps: None,
            };
            let stats = render_file(&project, &dir, &opts, &mut |stage, done, _| {
                if stage == "video" { first_video.get_or_insert(done); }
            }, &|_| {}, None, RenderMode {
                overlap, code_cache: Some(dir.join(format!("cache-{overlap}"))), ..RenderMode::new(RasterOptions::default())
            })?;
            assert_eq!(stats.stats.frames, 70);
            assert_eq!(stats.stats.code_frames_rendered, 70);
            assert_eq!(first_video.expect("video progress") > 0, overlap,
                "the overlap path must write frames before code prerender completes");
        }
        assert_eq!(std::fs::read(&sequential)?, std::fs::read(&overlapped)?);
        let decoded = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-threads", "1", "-i"])
            .arg(&overlapped).args(["-an", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]).output()?;
        assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
        let (pixels, remainder) = decoded.stdout.as_chunks::<{ 64 * 16 * 3 }>();
        assert!(remainder.is_empty());
        assert_eq!(pixels.len(), 70);
        for (frame, pixels) in range.zip(pixels) {
            let actual = (0..7).fold(0, |value, bit| {
                let pixel = pixels[(8 * 64 + bit * 8 + 4) * 3];
                value | (u64::from(pixel > 128) << bit)
            });
            assert_eq!(actual, frame, "time-coded bars must reach the encoder in order");
        }
        Ok(())
    }

    #[test]
    fn export_redraws_a_code_frame_that_left_the_cache() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-lost-frame"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let mut project = code_project();
        let MediaKind::Code { source, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({ time }) => <div style={{ width: 16, height: 16, background: time > 0 ? '#ff0000' : '#0000ff' }} />".into();
        let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16)?;
        frames.code_cache = dir.join("cache");
        prerender_code(&mut frames, 0..2, &root, 1, &Cancel::new())?;
        let missing = frames.code_path("code", Time::of_frame(1, 60))?;
        std::fs::remove_file(&missing)?;
        assert!(frames.render(1).is_err(), "only an export redraws");

        frames.exporting = true;
        // A canceled export must abort immediately without recreating the vanished frame.
        let cancelled = Cancel::new();
        cancelled.cancel();
        frames.matte_cancel = cancelled;
        let err = frames.render(1).unwrap_err();
        assert!(plastic_media::cancel::is_cancelled(&err), "{err:#}");
        assert!(!missing.exists(), "canceled export must not redraw");

        // With a live cancel token, the vanished animated frame is redrawn.
        frames.matte_cancel = Cancel::new();
        assert_eq!(&frames.render(1)?[..4], &[255, 0, 0, 255]);
        assert!(missing.is_file());

        // Still frames (`static.png`) that vanish when not held in memory also redraw cleanly, including in HDR mode.
        let mut still_project = code_project();
        let MediaKind::Code { source, .. } = &mut still_project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({ width }) => <div style={{ width, height: 16, background: '#00ff00' }} />".into();
        let mut still_frames = Frames::with_hdr(Arc::new(still_project), &dir, 16, 16, true)?;
        still_frames.gpu.output_nv12(false)?;
        still_frames.code_cache = dir.join("cache-still");
        prerender_code(&mut still_frames, 0..2, &root, 1, &Cancel::new())?;
        let still_path = still_frames.code_path("code", Time::of_frame(0, 60))?;
        assert_eq!(still_path.file_name().and_then(|n| n.to_str()), Some(STILL_CODE_FRAME));
        std::fs::remove_file(&still_path)?;
        still_frames.exporting = true;
        still_frames.render(0)?;
        assert!(still_path.is_file());

        // Graphics with a bound video asset also redraw cleanly when their cached frame vanishes.
        let clip_mp4 = dir.join("red.mp4");
        let made = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=red:s=16x16:r=30:d=0.2", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&clip_mp4).status()?;
        ensure!(made.success(), "ffmpeg failed to make test clip");
        let mut vid_project = code_project();
        vid_project.media.insert("vid".into(), plastic_core::model::Media {
            name: "red.mp4".into(), path: clip_mp4,
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(200), has_audio: false },
        });
        let MediaKind::Code { source, assets, .. } = &mut vid_project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({ assets }) => <img src={assets.v.url} style={{ width: 16, height: 16 }} />".into();
        assets.insert("v".into(), plastic_core::model::AssetRef::new("vid", 0.0, false));
        let mut vid_frames = Frames::new(Arc::new(vid_project), &dir, 16, 16)?;
        vid_frames.code_cache = dir.join("cache-video");
        prerender_code(&mut vid_frames, 0..2, &root, 1, &Cancel::new())?;
        let vid_path = vid_frames.code_path("code", Time::of_frame(1, 60))?;
        std::fs::remove_file(&vid_path)?;
        vid_frames.exporting = true;
        let px = vid_frames.render(1)?;
        assert!(px[0] > 200 && px[1] < 40 && px[2] < 40 && px[3] == 255, "expected red video frame, got {:?}", &px[..4]);
        assert!(vid_path.is_file());
        Ok(())
    }

    #[test]
    fn overlapping_graphics_render_in_runs_and_stay_in_order_of_use() -> Result<()> {
        let job = |frame, media| CodeJob {
            frame, media, at: Time::of_frame(frame, 60),
            path: PathBuf::from(format!("{media}-{frame}.png")),
        };
        let mut jobs: Vec<_> = (10..70).flat_map(|k| [job(k, "hud"), job(k, "scene")]).chain((70..75).map(|k| job(k, "scene"))).collect();
        group_code_jobs(&mut jobs);
        let switches = jobs.windows(2).filter(|pair| pair[0].media != pair[1].media).count();
        assert_eq!(switches, 3, "serpentine spans avoid reopening across span boundaries");
        assert!(jobs.is_sorted_by_key(|job| job.frame));
        assert!(jobs.iter().all(|job| job.frame <= job.at.0 as u64 / Time::of_frame(1, 60).0 as u64), "never later than first use");
        assert_eq!(jobs.len(), 125);
        // The second media in span 0 streams frame-by-frame instead of stalling frame 10 on all 40 jobs.
        let span0_scene: Vec<u64> = jobs[20..40].iter().map(|j| j.frame).collect();
        assert_eq!(span0_scene, (10..30).collect::<Vec<_>>());

        // Feed grouped jobs through the overlap pipeline to ensure no stall and ordered completion.
        let ready = code_overlap::run(&jobs, 2, &Cancel::new(), |_worker, _job, _cancel| Ok(true), |work| {
            work.prime(10)?;
            for k in 10..75 {
                work.wait_for(k)?;
            }
            Ok(work.completed())
        })?;
        assert_eq!(ready, jobs.len());

        // An animated graphic paired with a 1-frame still overlay keeps the animated frames streaming.
        let mut with_still = vec![job(0, "scene"), job(0, "logo")];
        with_still.extend((1..30).map(|k| job(k, "scene")));
        group_code_jobs(&mut with_still);
        assert_eq!(with_still[0].media, "logo");
        assert_eq!(with_still.iter().skip(1).map(|j| j.frame).collect::<Vec<_>>(), (0..30).collect::<Vec<_>>());

        let mut single: Vec<_> = (0..40).map(|k| job(k, if k < 20 { "a" } else { "b" })).collect();
        group_code_jobs(&mut single);
        assert!(single.iter().zip(0..).all(|(job, k)| job.frame == k), "graphics that follow each other keep their frames");
        Ok(())
    }

    #[test]
    fn p5_code_prerender_is_byte_exact_at_one_four_and_ten_workers() -> Result<()> {
        const FRAMES: u64 = 20;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-p5-workers"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let mut project = code_project();
        let MediaKind::Code { source, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = r##"export default ({time}) => <div style={{ width: 16, height: 16 }}>
          <div style={{width: 1, height: 1, position: 'absolute',
            top: (Math.round(time * 60) < 3 ? Math.round(time * 60) : 3),
            background: '#ff0000'}} />
        </div>"##.into();
        let mut reference = Vec::new();
        for workers in [1, 4, 10] {
            let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16)?;
            frames.code_cache = dir.join(format!("cache-{workers}"));
            assert_eq!(prerender_code(&mut frames, 0..FRAMES, &root, workers, &Cancel::new())?, FRAMES as usize);
            for frame in 0..FRAMES {
                let bytes = std::fs::read(frames.code_path("code", Time::of_frame(frame, 60))?)?;
                let composite = frames.render(frame)?.to_vec();
                let row = frame.min(3) as usize;
                assert_eq!(&composite[row * 16 * 4..row * 16 * 4 + 4], &[255, 0, 0, 255]);
                if workers == 1 {
                    reference.push((bytes, composite));
                } else {
                    assert_eq!((bytes, composite), reference[frame as usize], "{workers} workers, frame {frame}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn p1_static_graphics_export_and_look_reuse_one_capture_until_source_edits() -> Result<()> {
        use plastic_core::model::{Content, KeyProp, Keyframe, KeyframeTrack};

        const N: u64 = 8;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-static-export"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let mut project = code_project();
        let MediaKind::Code { source, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({width,height}) => <div style={{width,height,background:'#ff0000'}} />".into();
        let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16)?;
        frames.code_cache = dir.join("cache");
        let cancel = Cancel::new();
        // Start away from zero. The cache must represent the requested frame,
        // not depend on a frame-zero PNG having already been generated.
        assert_eq!(prerender_code(&mut frames, 1..N, &root, 4, &cancel)?, 1);
        let red = [255, 0, 0, 255].repeat(16 * 16);
        for k in 1..N {
            assert_eq!(frames.render(k)?, red);
        }
        let shared = frames.code_path("code", Time::of_frame(1, 60))?;
        let direct = dir.join("direct.png");
        let mut renderer = CodeRenderer::spawn(&root, &cancel)?;
        renderer.open(&frames.code_clip("code")?)?;
        renderer.frame(Time::of_frame(N - 1, 60).secs(), &direct)?;
        assert_eq!(decode_png_premultiplied(&direct)?, decode_png_premultiplied(&shared)?);
        drop(renderer);

        // Look warms one timeline frame at a time, including in a fresh Frames.
        let mut look_frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16)?;
        look_frames.code_cache.clone_from(&frames.code_cache);
        assert_eq!(prerender_code(&mut look_frames, 0..1, &root, 1, &cancel)?, 0);
        assert_eq!(look_frames.render(0)?, red);
        assert_eq!(prerender_code(&mut look_frames, N..N + 1, &root, 1, &cancel)?, 0);
        assert_eq!(look_frames.render(N)?, red);

        let Content::Code { look, .. } = &mut project.tracks[0].items[0].content else { unreachable!() };
        look.keyframes.push(KeyframeTrack { property: KeyProp::Opacity, ease_in_out: false, keyframes: vec![
            Keyframe { time: Time::ZERO, value: 1.0, ease: None },
            Keyframe { time: Time::of_frame(N - 1, 60), value: 0.0, ease: None },
        ], repeat: None });
        frames.set_project(Arc::new(project.clone()));
        assert_eq!(prerender_code(&mut frames, 0..N, &root, 4, &cancel)?, 0);
        assert_eq!(frames.render(0)?, red);
        assert_eq!(frames.render(N - 1)?[0], 0, "timeline opacity still changes independently");

        project.tracks[0].items[0].content = code_project().tracks[0].items[0].content.clone();
        let MediaKind::Code { source, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({width,height,time}) => <div style={{width,height,background:time === 0 ? '#ff0000' : '#0000ff'}} />".into();
        frames.set_project(Arc::new(project));
        assert_eq!(prerender_code(&mut frames, 0..N, &root, 2, &cancel)?, N as usize);
        assert_eq!(frames.render(0)?, red);
        let blue = [0, 0, 255, 255].repeat(16 * 16);
        for k in 1..N {
            assert_eq!(frames.render(k)?, blue);
        }
        Ok(())
    }

    #[test]
    fn p1_static_graphics_keep_custom_jsx_on_the_timed_path() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-static-pragma"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let mut project = code_project();
        let MediaKind::Code { source, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "/** @jsxRuntime classic */\n/** @jsx Date */\nexport default ({}) => <div />".into();
        let mut frames = Frames::new(Arc::new(project), &dir, 16, 16)?;
        frames.code_cache = dir.join("cache");
        assert_eq!(prerender_code(&mut frames, 0..2, &root, 1, &Cancel::new())?, 2);
        Ok(())
    }

    #[test]
    fn p1_static_graphics_cancel_does_not_wait_for_another_capture() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-static-cancel"), "test");
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        fake_sidecar(&dir, [255, 0, 0, 255], false);
        let project = code_project();
        let clip = clip_for(&project, &dir, "code")?;
        let path = dir.join("cache").join(STILL_CODE_FRAME);
        let cancel = Cancel::new();
        let (opened, wait_open) = channel();
        let (release, wait_release) = channel();
        let wait_release = Mutex::new(wait_release);
        let event = |event: CodeSandboxEvent<'_>| {
            if matches!(event, CodeSandboxEvent::Boot(_)) {
                opened.send(()).unwrap();
                wait_release.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
            }
        };
        std::thread::scope(|scope| -> Result<()> {
            let first = scope.spawn(|| {
                CodeFrameWorker::default().render(&clip, Time::ZERO, &path, &dir, &Cancel::new(),
                    CodeCapture::Export { hardware: false, media: "code", events: Some(&event) })
            });
            wait_open.recv_timeout(Duration::from_secs(5))?;
            let (started, wait_start) = channel();
            let (done, wait_done) = channel();
            let (clip, path, dir, cancel) = (&clip, path.as_path(), dir.as_path(), &cancel);
            scope.spawn(move || {
                started.send(()).unwrap();
                let result = CodeFrameWorker::default().render(clip, Time(1), path, dir, cancel,
                    CodeCapture::Export { hardware: false, media: "code", events: None });
                drop(done.send(result));
            });
            wait_start.recv_timeout(Duration::from_secs(5))?;
            let initially_blocked = matches!(wait_done.recv_timeout(Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout));
            cancel.cancel();
            let outcome = wait_done.recv_timeout(Duration::from_secs(2));
            release.send(())?;
            assert!(first.join().expect("worker panicked")?);
            assert!(initially_blocked);
            let err = outcome.context("canceled request did not return while the first capture was held")?.unwrap_err();
            assert!(plastic_media::cancel::is_cancelled(&err));
            Ok(())
        })
    }

    #[test]
    fn p1_static_graphics_preview_reuses_pixels_across_pending_jobs() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-static-preview"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let mut project = code_project();
        let MediaKind::Code { source, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({width,height}) => <div style={{width,height,background:'#ff0000'}} />".into();
        let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16)?;
        frames.use_preview_code_renderer(&root, dir.join("cache"))?;
        let first = frames.missing_code_jobs(1)?.pop().context("first preview job")?;
        let second = frames.missing_code_jobs(9)?.pop().context("pending preview job")?;
        let cancel = Cancel::new();
        let capture = |job| CodeFrameWorker::default().render_preview(job, &root, &cancel);
        std::thread::scope(|scope| -> Result<()> {
            let worker = scope.spawn(|| capture(&first));
            capture(&second)?;
            worker.join().expect("worker panicked")
        })?;
        let red = [255, 0, 0, 255].repeat(16 * 16);
        for k in [0, 1, 9, 10] {
            assert!(frames.missing_code_jobs(k)?.is_empty());
            assert_eq!(frames.render(k)?, red);
        }
        assert_eq!(std::fs::read_dir(first.path.parent().unwrap())?.count(), 1);

        let mut resized = project.clone();
        let MediaKind::Code { width, height, .. } = &mut resized.media.get_mut("code").unwrap().kind else { unreachable!() };
        (*width, *height) = (32, 18);
        frames.set_project(Arc::new(resized));
        let resized = frames.missing_code_jobs(0)?.pop().context("resized preview job")?;
        assert_ne!(resized.path.parent(), first.path.parent());
        let mut worker = CodeFrameWorker::default();
        worker.render_preview(&resized, &root, &cancel)?;
        let path = frames.code_path("code", Time::ZERO)?;
        let (w, h, px) = decode_png_premultiplied(&path)?;
        assert_eq!((w, h), (16, 9));
        assert_eq!(px, [255, 0, 0, 255].repeat(16 * 9));

        let MediaKind::Code { source, .. } = &mut project.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({width,height,time}) => <div style={{width,height,background:time === 0 ? '#ff0000' : '#0000ff'}} />".into();
        frames.set_project(Arc::new(project));
        for (k, pixel) in [(0, [255, 0, 0, 255]), (1, [0, 0, 255, 255])] {
            let job = frames.missing_code_jobs(k)?.pop().context("edited preview job")?;
            worker.render_preview(&job, &root, &cancel)?;
            assert_eq!(frames.render(k)?, pixel.repeat(16 * 16));
        }
        Ok(())
    }

    fn bind_to_right_slot(project: &mut Project) {
        use plastic_core::layout::{Binding, Preset};
        use plastic_core::model::{Content, Item, Track, TrackKind};
        project.tracks.insert(0, Track {
            unsupported: Default::default(),
            id: "layout".into(), name: "Layout".into(), kind: TrackKind::Layout, visible: true,
            muted: false, solo: false, locked: false, items: vec![Item {
                id: "switch".into(), name: "Switch".into(), start: Time::ZERO, end: Time::from_millis(1000),
                content: Content::LayoutSwitch { preset: Preset::SplitHorizontal, slots: vec![Binding { slot_index: 1, track_id: "t".into() }] },
                hidden: false, z_index: 0., unsupported: BTreeMap::new(),
            }],
        });
    }

    #[test]
    fn bound_code_covers_and_clips_to_the_slot_in_the_export_and_preview_renderer() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-layout-code"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut p = code_project();
        p.media.get_mut("code").unwrap().kind = MediaKind::Code {
            source: r#"export default ({width,height}) => <div style={{ width, height, background:"red" }} />"#.into(),
            width: 3, height: 4, assets: BTreeMap::new(),
        };
        bind_to_right_slot(&mut p);
        let project = Arc::new(p);
        let cancel = Cancel::new();
        let mut preview = Frames::new(project.clone(), &dir, 32, 32)?;
        preview.use_preview_code_renderer(&repo, dir.join("preview"))?;
        let job = preview.missing_code_jobs(0)?.pop().context("preview job")?;
        CodeFrameWorker::default().render_preview(&job, &repo, &cancel)?;
        let mut export = Frames::new(project, &dir, 32, 32)?;
        export.code_cache = dir.join("export");
        prerender_code(&mut export, 0..1, &repo, 1, &cancel)?;
        for frame in [preview.render(0)?, export.render(0)?] {
            let row = &frame[16 * 32 * 4..17 * 32 * 4];
            let red: Vec<_> = row.as_chunks::<4>().0.iter().enumerate()
                .filter_map(|(x, p)| (p[0] > 127).then_some(x)).collect();
            assert_eq!(red, (16..32).collect::<Vec<_>>());
        }
        Ok(())
    }

    #[test]
    fn text_moves_into_its_bound_slot_without_leaking_across_the_divider() {
        use plastic_core::model::{Content, TextStyle};
        let mut project = image_project();
        project.tracks[0].items.truncate(1);
        project.tracks[0].items[0].content = Content::Text {
            text: "MMMM".into(), style: TextStyle { color: "#ff0000".into(), font_size: 500., ..Default::default() }, look: Look::default(),
        };
        let mut frames = Frames::new(Arc::new(project.clone()), Path::new("."), 128, 128).unwrap();
        assert!(frames.render(0).unwrap().as_chunks::<4>().0.iter().enumerate().any(|(i, pixel)| i % 128 < 64 && pixel[0] > 0));
        bind_to_right_slot(&mut project);
        frames.set_project(Arc::new(project));
        let pixels = frames.render(0).unwrap();
        let pixels = pixels.as_chunks::<4>().0;
        assert!(pixels.iter().enumerate().any(|(i, pixel)| i % 128 >= 64 && pixel[0] > 0));
        assert!(pixels.iter().enumerate().all(|(i, pixel)| i % 128 >= 64 || pixel[0] == 0));
    }

    #[test]
    fn caption_on_a_layout_lane_is_valid_and_ignores_slots_and_zoom() {
        use plastic_core::layout::{Binding, Zoom};
        use plastic_core::model::{CaptionPosition, CaptionStyle, Content};
        let mut p = image_project();
        let mut caption = p.tracks[0].items.remove(0);
        p.tracks = vec![];
        bind_to_right_slot(&mut p);
        caption.content = Content::Caption {
            text: "A caption".into(), style: CaptionStyle {
                preset: "classic".into(), position: Some(CaptionPosition::Center), transform: None,
                opacity: 1., segments: vec![], highlight: "#ffffff".into(), overrides: Default::default(),
            }, words: vec![],
        };
        p.tracks[0].items.push(caption);
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-layout-caption"), "test");
        std::fs::create_dir(&dir).unwrap();
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let mut frames = Frames::new(Arc::new(p.clone()), &dir, 192, 108).unwrap();
        let original = frames.render(30).unwrap().to_vec();
        assert!(original.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 0));
        let lane = &mut p.tracks[0];
        let Content::LayoutSwitch { slots, .. } = &mut lane.items[0].content else { panic!("missing layout") };
        *slots = vec![Binding { slot_index: 1, track_id: lane.id.clone() }];
        let mut zoom = lane.items[0].clone();
        zoom.id = "zoom".into();
        zoom.content = Content::LayoutZoom { zoom: Zoom {
            scale: 2., center_x: -1., ease_duration: 0., ..Zoom::default()
        } };
        lane.items.push(zoom);
        assert_eq!(p.problems(), Vec::<String>::new());
        frames.set_project(Arc::new(p));
        assert_eq!(frames.render(30).unwrap(), original);
    }

    fn fake_sidecar(root: &Path, color: [u8; 4], fail_frame: bool) {
        std::fs::create_dir_all(root.join("tools/code-render")).unwrap();
        std::fs::create_dir_all(root.join("assets/fonts")).unwrap();
        std::fs::write(root.join("tools/code-render/package-lock.json"), "{}").unwrap();
        std::fs::create_dir_all(root.join("tools/code-render/runtime")).unwrap();
        std::fs::create_dir_all(root.join("tools/code-render/motion")).unwrap();
        std::fs::write(root.join("tools/format-ids.mjs"), "export {};\n").unwrap();
        for file in [
            "capture.mjs", "image-mips.mjs", "user-fonts.mjs", "lint.mjs", "runtime/core.js", "runtime/r3f.jsx", "runtime/lottie.jsx", "runtime/p5.jsx",
            "motion/index.jsx", "motion/blur.mjs", "motion/write-on.mjs", "motion/scene.jsx", "motion/shapes.mjs", "motion/animations.mjs",
            "motion/easing.mjs", "motion/timeline.mjs",
        ] {
            std::fs::write(root.join("tools/code-render").join(file), "test").unwrap();
        }
        std::fs::write(root.join("assets/fonts/InterVariable.woff2"), "test font").unwrap();
        let browser = root.join("tools/code-render/fake-browser");
        std::fs::write(&browser, "fake Chromium binary").unwrap();
        std::fs::write(root.join("tools/code-render/browser.mjs"),
            format!("console.log({});", serde_json::json!(browser))).unwrap();
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 16, 16);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&color.repeat(16*16)).unwrap();
        }
        let script = format!(r#"import fs from 'node:fs';
import readline from 'node:readline';
console.log(JSON.stringify({{ok:true, ready:true}}));
for await (const line of readline.createInterface({{input:process.stdin}})) {{
 const req=JSON.parse(line);
 if(req.op==='frame') {{
   fs.writeFileSync(req.out, Buffer.from({png:?}));
   console.log(JSON.stringify({{ok:{}, error:'test frame failure'}}));
 }} else {{ console.log(JSON.stringify({{ok:true}})); }}
}}
"#, !fail_frame);
        std::fs::write(root.join("tools/code-render/render.mjs"), script).unwrap();
    }

    #[test]
    fn code_prerender_invalidates_changed_renderer_and_refreshes_gpu() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-invalidation"), "test");
        fake_sidecar(&dir, [255, 0, 0, 255], false);
        let mut p = code_project();
        let MediaKind::Code { source, .. } = &mut p.media.get_mut("code").unwrap().kind else { unreachable!() };
        *source = "export default ({}) => <div />".into();
        let enable_static = || {
            std::fs::write(dir.join("tools/code-render/lint.mjs"),
                "import { readFileSync } from 'node:fs'; console.log(JSON.stringify(JSON.parse(readFileSync(0, 'utf8')).map(() => true)));").unwrap();
        };
        enable_static();
        let mut frames = Frames::new(Arc::new(p.clone()), &dir, 16, 16).unwrap();
        frames.code_cache = dir.join("cache");
        assert_eq!(prerender_code(&mut frames, 0..2, &dir, 2, &Cancel::new()).unwrap(), 1);
        let first_key = frames.code_key("code").unwrap();
        assert_eq!(&frames.render(0).unwrap()[..4], &[255, 0, 0, 255]);
        fake_sidecar(&dir, [0, 0, 255, 255], false);
        enable_static();
        assert_eq!(prerender_code(&mut frames, 0..2, &dir, 2, &Cancel::new()).unwrap(), 1);
        assert_ne!(frames.code_key("code").unwrap(), first_key);
        assert_eq!(&frames.render(0).unwrap()[..4], &[0, 0, 255, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_capture_preserves_layout_alpha_and_webgl() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-graphics"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut renderer = CodeRenderer::spawn_preview(&repo, &Cancel::new())?;
        let out = dir.join("frame.png");
        let capture = |renderer: &mut CodeRenderer, time: f64| -> Result<_> {
            renderer.frame(time, &out)?;
            decode_png_premultiplied(&out)
        };
        renderer.open_preview(&CodeClip {
            fps: 30,
            source: r#"export default function G({ width, time }) {
                return <div style={{width: width / 2, height: 16,
                    backgroundColor: time < 1 ? "rgba(255,0,0,.5)" : "blue"}} />;
            }"#,
            width: 64,
            height: 32,
            assets: BTreeMap::new(),
        }, "html")?;
        let (w, h, first) = capture(&mut renderer, 0.0)?;
        assert_eq!((w, h), (32, 16));
        assert_eq!(&first[..4], &[128, 0, 0, 128]);
        assert_eq!(&first[16 * 4..17 * 4], &[0, 0, 0, 0]);
        assert_eq!(&capture(&mut renderer, 1.0)?.2[..4], &[0, 0, 255, 255]);

        renderer.open_preview(&CodeClip {
            fps: 30,
            source: r##"import { Canvas } from "@react-three/fiber";
                export default function G(_input) {
                    return <Canvas><mesh><boxGeometry /><meshBasicMaterial color="#00ff00" toneMapped={false} /></mesh></Canvas>;
                }"##,
            width: 64,
            height: 32,
            assets: BTreeMap::new(),
        }, "webgl")?;
        let (w, h, pixels) = capture(&mut renderer, 0.0)?;
        let center = ((h / 2 * w + w / 2) * 4) as usize;
        assert_eq!(&pixels[center..center + 4], &[0, 255, 0, 255]);
        assert_eq!(&pixels[..4], &[0, 0, 0, 0]);
        Ok(())
    }

    #[test]
    fn preview_code_edit_waits_for_the_new_pixels() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-code-edit"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut project = code_project();
        let source = |color: &str| format!(
            r#"export default (_input) => <div style={{{{width:16,height:16,background:"{color}"}}}} />"#
        );
        let recolor = |project: &mut Project, color: &str| {
            if let MediaKind::Code { source: code, .. } = &mut project.media.get_mut("code").unwrap().kind {
                *code = source(color);
            }
        };
        recolor(&mut project, "red");
        let mut frames = Frames::new(Arc::new(project.clone()), &dir, 16, 16)?;
        frames.use_preview_code_renderer(&repo, dir.clone())?;
        frames.skip_missing_code = true;
        let mut captures = CodeFrameWorker::default();
        let cancel = Cancel::new();
        let red_job = frames.missing_code_jobs(0)?.pop().context("red preview job")?;
        captures.render_preview(&red_job, &repo, &cancel)?;
        assert_eq!(&frames.render(0)?[..4], &[255, 0, 0, 255]);
        assert!(!frames.skipped_code);

        recolor(&mut project, "blue");
        frames.set_project(Arc::new(project));
        let blue_job = frames.missing_code_jobs(0)?.pop().context("blue preview job")?;
        assert_ne!(red_job.path, blue_job.path);
        let _ = frames.render(0)?;
        assert!(frames.skipped_code, "the old graphic is not valid after the edit");
        captures.render_preview(&blue_job, &repo, &cancel)?;
        assert_eq!(&frames.render(0)?[..4], &[0, 0, 255, 255]);
        assert!(!frames.skipped_code && frames.missing_code_jobs(0)?.is_empty());
        Ok(())
    }

    #[test]
    fn odd_code_composition_keeps_the_same_bounds_in_preview_and_export() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-odd-bounds"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut project = code_project();
        project.media.get_mut("code").unwrap().kind = MediaKind::Code {
            source: r#"export default ({width,height}) => <div style={{ width, height, background:"lime" }} />"#.into(),
            width: 3, height: 4, assets: BTreeMap::new(),
        };
        let project = Arc::new(project);
        let mut preview = Frames::new(project.clone(), &dir, 32, 32)?;
        preview.use_preview_code_renderer(&repo, dir.join("preview"))?;
        let cancel = Cancel::new();
        let job = preview.missing_code_jobs(0)?.pop().context("preview job")?;
        CodeFrameWorker::default().render_preview(&job, &repo, &cancel)?;
        let mut export = Frames::new(project, &dir, 32, 32)?;
        export.code_cache = dir.join("export");
        prerender_code(&mut export, 0..1, &repo, 1, &cancel)?;
        for frame in [preview.render(0)?, export.render(0)?] {
            let row = &frame[16 * 32 * 4..17 * 32 * 4];
            let green: Vec<_> = row.as_chunks::<4>().0.iter().enumerate().filter_map(|(x, p)| (p[1] > 127).then_some(x)).collect();
            assert_eq!(green, (4..28).collect::<Vec<_>>());
        }
        Ok(())
    }

    #[test]
    fn shader_amount_and_fades_mix_against_the_timeline_beneath() -> Result<()> {
        use plastic_core::model::{Content, ShaderItem};
        let mut project = image_project();
        project.media.clear();
        let track = &mut project.tracks[0];
        let base = &mut track.items[0];
        base.end = Time::from_millis(4000);
        base.content = Content::Shader(Box::new(ShaderItem {
            source: "void main() { fragColor = vec4(0., 0., 1., 1.); }".into(),
            params: BTreeMap::new(), amount: 1.0, fade_in: 0.0, fade_out: 0.0, region: Default::default(),
            param_keys: Default::default(), layer: None,
        }));
        let effect = &mut track.items[1];
        effect.start = Time::from_millis(1000);
        effect.end = Time::from_millis(3000);
        effect.z_index = 1.0;
        effect.content = Content::Shader(Box::new(ShaderItem {
            source: "void main() { fragColor = vec4(1., 0., 0., 1.); }".into(),
            params: BTreeMap::new(), amount: 0.5, fade_in: 1.0, fade_out: 0.5, region: Default::default(),
            param_keys: Default::default(), layer: None,
        }));
        let mut frames = Frames::new(Arc::new(project), Path::new("."), 16, 16)?;
        for (frame, expected_red) in [(0, 0), (60, 0), (90, 64), (120, 128), (165, 64), (180, 0)] {
            let rgba = &frames.render(frame)?[..4];
            assert!(rgba[0].abs_diff(expected_red) <= 1, "frame {frame}: {rgba:?}");
            assert!(rgba[2].abs_diff(255 - expected_red) <= 1, "frame {frame}: {rgba:?}");
            assert_eq!(rgba[3], 255);
        }
        Ok(())
    }

    #[test]
    fn caption_preset_obeys_the_placement_rotation() -> Result<()> {
        use plastic_core::model::{CaptionPosition, CaptionStyle, Content, TrackKind, Transform};
        let mut project = code_project();
        project.media.clear();
        project.tracks[0].kind = TrackKind::Caption;
        project.tracks[0].items[0].content = Content::Caption {
            text: "A wide caption for the test".into(),
            words: Vec::new(),
            style: CaptionStyle {
                preset: "classic".into(),
                position: Some(CaptionPosition::Center),
                transform: Some(Transform::default()),
                opacity: 1.0,
                highlight: String::new(),
                segments: Vec::new(),
                overrides: Default::default(),
            },
        };
        let bounds = |frame: &[u8]| {
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (512, 512, 0, 0);
            for (i, _) in frame.as_chunks::<4>().0.iter().enumerate().filter(|(_, pixel)| pixel[0] > 160) {
                let (x, y) = (i % 512, i / 512);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            (max_x - min_x + 1, max_y - min_y + 1)
        };
        let mut frames = Frames::new(Arc::new(project.clone()), Path::new("."), 512, 512)?;
        let (width, height) = bounds(frames.render(8)?);
        assert!(width > 6 * height);
        let Content::Caption { style, .. } = &mut project.tracks[0].items[0].content else { unreachable!() };
        style.transform.as_mut().unwrap().rotation = 90.0;
        frames.set_project(Arc::new(project));
        let (rotated_width, rotated_height) = bounds(frames.render(8)?);
        assert!(rotated_width.abs_diff(height) <= 1);
        assert!(rotated_height.abs_diff(width) <= 1);
        Ok(())
    }

    #[test]
    fn preview_repairs_wrong_sized_and_corrupt_pngs() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-repair"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut project = code_project();
        project.media.get_mut("code").unwrap().kind = MediaKind::Code {
            source: r#"export default (_input) => <div style={{width:17,height:19,background:"lime"}} />"#.into(),
            width: 17, height: 19, assets: BTreeMap::new(),
        };
        let mut frames = Frames::new(Arc::new(project), &dir, 16, 16)?;
        frames.use_preview_code_renderer(&repo, dir.clone())?;
        frames.skip_missing_code = true;
        let job = frames.missing_code_jobs(0)?.pop().context("preview job")?;
        std::fs::create_dir_all(job.path.parent().unwrap())?;
        write_solid_png(&job.path, [255, 0, 0, 255]);
        let _ = frames.render(0)?;
        assert!(frames.skipped_code, "a valid PNG of the wrong size is not a complete picture");
        let repair = frames.missing_code_jobs(0)?.pop().context("repair job")?;
        std::fs::write(&repair.path, b"truncated PNG")?;
        CodeFrameWorker::default().render_preview(&repair, &repo, &Cancel::new())?;
        let (w, h, rgba) = decode_png_premultiplied(&job.path)?;
        assert_eq!((w, h), (9, 10));
        assert_eq!(&rgba[..4], &[0, 255, 0, 255]);
        assert!(!frames.render(0)?.is_empty());
        assert!(!frames.skipped_code);
        Ok(())
    }

    #[test]
    fn changed_preview_video_asset_reopens_the_same_path() -> Result<()> {
        use plastic_core::model::AssetRef;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-video-edit"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let original = dir.join("video.mp4");
        let replacement = dir.join("replacement.mp4");
        write_solid_video(&original, "red");
        write_solid_video(&replacement, "blue");
        let video = video_project(&original);
        let mut project = code_project();
        project.media.extend(video.media);
        project.media.get_mut("code").unwrap().kind = MediaKind::Code {
            source: r#"export default ({assets}) => <img src={assets.clip.url} />"#.into(),
            width: 16, height: 16,
            assets: BTreeMap::from([("clip".into(), AssetRef::new("video", 0.0, false))]),
        };
        let project = Arc::new(project);
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut frames = Frames::new(project.clone(), &dir, 16, 16)?;
        frames.use_preview_code_renderer(&repo, dir.clone())?;
        let mut worker = CodeFrameWorker::default();
        let cancel = Cancel::new();
        let red = frames.missing_code_jobs(0)?.pop().context("red job")?;
        worker.render_preview(&red, &repo, &cancel)?;
        assert!(decode_png_premultiplied(&red.path)?.2[0] >= 240);
        std::fs::rename(replacement, original)?;
        frames.set_project(project);
        let blue = frames.missing_code_jobs(0)?.pop().context("blue job")?;
        assert_ne!(red.path, blue.path);
        worker.render_preview(&blue, &repo, &cancel)?;
        let rgba = decode_png_premultiplied(&blue.path)?.2;
        assert!(rgba[0] < 16 && rgba[2] >= 240, "{:?}", &rgba[..4]);
        Ok(())
    }

    #[test]
    fn preview_worker_recovers_after_the_sidecar_exits() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-crash"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        fake_sidecar(&dir, [0, 255, 0, 255], false);
        let script = dir.join("tools/code-render/preview.mjs");
        let export_script = std::fs::read_to_string(dir.join("tools/code-render/render.mjs"))?;
        std::fs::write(&script, export_script.replace("if(req.op==='frame') {",
            "if(req.op==='frame') { if (req.time === 0) process.exit(1);"))?;
        let mut project = code_project();
        if let MediaKind::Code { width, height, .. } = &mut project.media.get_mut("code").unwrap().kind {
            (*width, *height) = (32, 32);
        }
        let mut frames = Frames::new(Arc::new(project), &dir, 16, 16)?;
        frames.use_preview_code_renderer(&dir, dir.join("cache"))?;
        let failed = frames.missing_code_jobs(0)?.pop().context("first job")?;
        let next = frames.missing_code_jobs(1)?.pop().context("next job")?;
        let cancel = Cancel::new();
        let mut worker = CodeFrameWorker::default();
        assert!(worker.render_preview(&failed, &dir, &cancel).is_err());
        assert!(!failed.path.exists());
        worker.render_preview(&next, &dir, &cancel)?;
        assert_eq!(&decode_png_premultiplied(&next.path)?.2[..4], &[0, 255, 0, 255]);
        assert_eq!(std::fs::read_dir(next.path.parent().unwrap())?.count(), 1);
        Ok(())
    }

    #[test]
    fn nv12_frames_shrink_to_cover_the_capture() {
        assert_eq!(fitted_size((1920, 1080), None), (1920, 1080));
        assert_eq!(fitted_size((1920, 1080), Some((480.0, 270.0))), (480, 270));
        assert_eq!(fitted_size((1080, 1920), Some((480.0, 270.0))), (486, 864), "a portrait source covers the width");
        assert_eq!(fitted_size((1920, 1080), Some((720.0, 405.0))), (736, 414), "720x406 would make a full-width image 2.7 px too tall");
        assert_eq!(fitted_size((2, 2), Some((0.5, 0.5))), (2, 2), "never empty");
        assert_eq!(fitted_size((320, 180), Some((480.0, 270.0))), (320, 180), "never enlarge");
        // 4x4: the left half is dark blue-ish, the right half is bright red-ish.
        let nv12 = [[10, 30, 200, 220]; 4].concat().into_iter().chain([[90, 91, 150, 151]; 2].concat()).collect::<Vec<u8>>();
        assert_eq!(shrink_nv12(&nv12, (4, 4), (2, 2)), [20, 210, 20, 210, 120, 121]);
    }

    #[test]
    fn every_preview_quality_accepts_the_size_chrome_captures() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-sizes"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut worker = CodeFrameWorker::default();
        for (width, height) in [(1081, 607), (1080, 1350), (1366, 768), (5, 9), (3, 2), (1, 7)] {
            let mut project = code_project();
            project.media.get_mut("code").unwrap().kind = MediaKind::Code {
                source: r#"export default (_input) => <div style={{width:"100%",height:"100%",background:"lime"}} />"#.into(),
                width, height, assets: BTreeMap::new(),
            };
            let mut frames = Frames::new(Arc::new(project), &dir, 16, 16)?;
            frames.use_preview_code_renderer(&repo, dir.join("100"))?;
            for percent in [100, 75, 50] {
                frames.set_preview_quality(percent, dir.join(percent.to_string()));
                let job = frames.missing_code_jobs(0)?.pop().context("preview job")?;
                worker.render_preview(&job, &repo, &Cancel::new())
                    .with_context(|| format!("{width}x{height} at {percent}%"))?;
                frames.skip_missing_code = true;
                let _ = frames.render(0)?;
                assert!(!frames.skipped_code, "{width}x{height} at {percent}%");
            }
        }
        Ok(())
    }

    #[test]
    fn only_a_reduced_picture_without_its_own_srcset_changes_its_image_size() -> Result<()> {
        use plastic_core::model::AssetRef;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-srcset"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let clip = dir.join("video.mp4");
        write_solid_video(&clip, "red");
        write_solid_png(&dir.join("still.png"), [0, 0, 255, 255]);
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        // The file is 16x16. A project can record another size after the file is replaced.
        let draw = |recorded: u32, percent: u32, image: &str| -> Result<(u32, Vec<u8>)> {
            let mut project = code_project();
            project.media.extend(video_project(&clip).media);
            if let Some(MediaKind::Video { width, height, .. }) = project.media.get_mut("video").map(|m| &mut m.kind) {
                (*width, *height) = (recorded, recorded);
            }
            project.media.insert("still".into(), plastic_core::model::Media {
                name: "still".into(), path: dir.join("still.png"), kind: MediaKind::Image { width: 16, height: 16 },
            });
            project.media.get_mut("code").unwrap().kind = MediaKind::Code {
                source: format!(r#"export default ({{assets}}) => <img style={{{{display: "block"}}}} src={{assets.clip.url}} {image} />"#),
                width: 32, height: 32,
                assets: ["clip", "still"].into_iter().zip(["video", "still"])
                    .map(|(name, media)| (name.into(), AssetRef::new(media, 0.0, false))).collect(),
            };
            let mut frames = Frames::new(Arc::new(project), &dir, 16, 16)?;
            let cache = unique_sibling(&dir.join("cache"), "test");
            frames.use_preview_code_renderer(&repo, cache.clone())?;
            frames.set_preview_quality(percent, cache);
            let job = frames.missing_code_jobs(0)?.pop().context("preview job")?;
            CodeFrameWorker::default().render_preview(&job, &repo, &Cancel::new())?;
            let (w, _, px) = decode_png_premultiplied(&job.path)?;
            Ok((w, px))
        };
        let (w, px) = draw(32, 100, "")?;
        assert_eq!(px[((12 * w + 12) * 4 + 3) as usize], 0, "full quality keeps the natural size of the file");
        let own = r#"srcSet={assets.still.url + " 1x"} width={32} height={32}"#;
        for percent in [100, 50] {
            let (_, px) = draw(16, percent, own)?;
            assert_eq!(&px[..4], &[0, 0, 255, 255], "the graphic's own srcset wins at {percent}%");
        }
        Ok(())
    }

    #[test]
    fn reduced_preview_quality_shrinks_the_picture_but_not_the_layout() -> Result<()> {
        use plastic_core::model::AssetRef;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-quality"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let clip = dir.join("video.mp4");
        write_solid_video(&clip, "red");
        let video = video_project(&clip);
        let mut project = code_project();
        project.media.extend(video.media);
        let Some(MediaKind::Video { width, height, .. }) = project.media.get("video").map(|m| m.kind.clone()) else { panic!("video fixture") };
        // An <img> with no size takes the natural size of its source: here a quarter of the graphic.
        project.media.get_mut("code").unwrap().kind = MediaKind::Code {
            source: r#"export default ({assets}) => <img style={{display: "block"}} src={assets.clip.url} />"#.into(),
            width: width * 2, height: height * 2,
            assets: BTreeMap::from([("clip".into(), AssetRef::new("video", 0.0, false))]),
        };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut frames = Frames::new(Arc::new(project), &dir, 16, 16)?;
        frames.use_preview_code_renderer(&repo, dir.join("full"))?;
        let mut worker = CodeFrameWorker::default();
        let full = frames.missing_code_jobs(0)?.pop().context("full job")?;
        worker.render_preview(&full, &repo, &Cancel::new())?;
        frames.set_preview_quality(50, dir.join("half"));
        let half = frames.missing_code_jobs(0)?.pop().context("a new quality needs its own frame")?;
        assert_ne!(full.path, half.path);
        worker.render_preview(&half, &repo, &Cancel::new())?;
        assert!(frames.missing_code_jobs(0)?.is_empty(), "the smaller picture is complete");
        for (job, scale) in [(&full, 1), (&half, 2)] {
            let (w, h, px) = decode_png_premultiplied(&job.path)?;
            assert_eq!((w, h), (width / scale, height / scale));
            let alpha = |x: u32, y: u32| px[((y * w + x) * 4 + 3) as usize];
            assert_eq!((alpha(w / 2 - 2, h / 2 - 2), alpha(w / 2 + 2, h / 2 + 2)), (255, 0), "image layout size at 1/{scale}");
        }
        Ok(())
    }

    #[test]
    fn concurrent_preview_workers_publish_one_complete_cache_file() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-shared"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        fake_sidecar(&dir, [0, 255, 0, 255], false);
        std::fs::copy(dir.join("tools/code-render/render.mjs"), dir.join("tools/code-render/preview.mjs"))?;
        let mut project = code_project();
        if let MediaKind::Code { width, height, .. } = &mut project.media.get_mut("code").unwrap().kind {
            (*width, *height) = (32, 32);
        }
        let mut frames = Frames::new(Arc::new(project), &dir, 16, 16)?;
        frames.use_preview_code_renderer(&dir, dir.join("cache"))?;
        let first = frames.missing_code_jobs(0)?.pop().context("first job")?;
        let second = frames.missing_code_jobs(0)?.pop().context("duplicate job")?;
        let barrier = std::sync::Barrier::new(2);
        let capture = |job| {
            barrier.wait();
            CodeFrameWorker::default().render_preview(job, &dir, &Cancel::new())
        };
        std::thread::scope(|scope| -> Result<()> {
            let worker = scope.spawn(|| capture(&first));
            capture(&second)?;
            worker.join().expect("worker panicked")
        })?;
        assert_eq!(first.path, second.path);
        assert_eq!(&decode_png_premultiplied(&first.path)?.2[..4], &[0, 255, 0, 255]);
        assert_eq!(std::fs::read_dir(first.path.parent().unwrap())?.count(), 1);
        Ok(())
    }

    #[test]
    fn preview_code_key_refreshes_when_a_user_font_is_installed() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-preview-fonts"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        fake_sidecar(&dir, [0, 255, 0, 255], false);
        std::fs::copy(dir.join("tools/code-render/render.mjs"), dir.join("tools/code-render/preview.mjs"))?;
        let fonts = dir.join("Fonts");
        std::fs::create_dir_all(&fonts)?;
        let mut frames = Frames::new(Arc::new(code_project()), &dir, 16, 16)?;
        frames.user_fonts_dir = Some(fonts.clone());
        frames.use_preview_code_renderer(&dir, dir.join("cache"))?;
        let before = frames.code_key("code")?;
        std::fs::write(fonts.join("plastic-MarckScript-400.ttf"), b"font-bytes")?;
        let after = frames.code_key("code")?;
        assert_ne!(before, after, "installing a user font must invalidate an open editor's preview key");
        Ok(())
    }

    #[test]
    fn code_graphic_shows_video_asset_frame_at_in_plus_time() {
        use plastic_core::model::{AssetRef, Media};
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if plastic_media::code::renderer_key(&repo).is_err() {
            eprintln!("skipping: code renderer prerequisites (Chromium) are missing");
            return;
        }
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-video-asset"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("rb.mp4");
        // One second red, then one second blue.
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=red:s=16x16:r=30:d=1", "-f", "lavfi", "-i", "color=c=blue:s=16x16:r=30:d=1"])
            .args(["-filter_complex", "[0][1]concat=n=2:v=1:a=0", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(status.success());
        let source = "export default function G({ width, height, assets }) { return <img src={assets.v.url} style={{ width, height }} />; }";
        let center = |frames: &mut Frames, secs: f64| {
            let k = (secs * 60.0).round() as u64;
            prerender_code(frames, k..k + 1, &repo, 1, &Cancel::new()).unwrap();
            let px = frames.render(k).unwrap();
            let i = (8 * 16 + 8) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        let is_red = |p: [u8; 3]| p[0] > 200 && p[2] < 60;
        let is_blue = |p: [u8; 3]| p[2] > 200 && p[0] < 60;
        for (looping, checks) in [(false, [(0.0, true), (0.6, false), (2.0, false)]), (true, [(0.0, true), (0.6, false), (1.6, true)])] {
            let mut p = code_project();
            p.media.insert("vid".into(), Media { name: "vid".into(), path: video.clone(), kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(2000), has_audio: false } });
            p.media.insert("code".into(), Media {
                name: "code".into(),
                path: PathBuf::new(),
                kind: MediaKind::Code { source: source.into(), width: 16, height: 16, assets: BTreeMap::from([("v".into(), AssetRef::new("vid", 0.5, looping))]) },
            });
            p.tracks[0].items[0].end = Time::from_millis(4000);
            let mut frames = Frames::new(Arc::new(p), &dir, 16, 16).unwrap();
            frames.code_cache = dir.join(format!("cache-{looping}"));
            frames.exporting = true;
            // Media time is 0.5 + t: red until t = 0.5, blue after; looping wraps 2.1 s back to 0.1 s (red), else the last frame holds.
            for (t, red) in checks {
                let px = center(&mut frames, t);
                assert!(if red { is_red(px) } else { is_blue(px) }, "loop={looping} t={t}: {px:?}");
            }
            if !looping {
                let at = Time::from_millis(600);
                let cached = frames.code_path("code", at).unwrap();
                let clip = frames.code_clip("code").unwrap();
                let direct = dir.join("direct.png");
                let (assets, _assets) = video_asset_frames(&clip, at, &mut AssetSources::default(), &direct, true, &repo, &Cancel::new()).unwrap();
                let mut renderer = CodeRenderer::spawn(&repo, &Cancel::new()).unwrap();
                renderer.open(&clip).unwrap();
                renderer.frame_with(at.secs(), &direct, &assets).unwrap();
                assert_eq!(decode_png_premultiplied(&cached).unwrap(), decode_png_premultiplied(&direct).unwrap());
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn code_graphic_frame_input_is_exact_even_when_the_item_starts_late() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if plastic_media::code::renderer_key(&repo).is_err() {
            eprintln!("skipping: code renderer prerequisites (Chromium) are missing");
            return;
        }
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-frame-input"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        // Red before graphic frame 10, blue from it on; `fps` is read too, so a wrong rate would flip the colour.
        let source = "export default function G({ frame, fps, width, height }) { return <div style={{ width, height, background: fps === 24 && frame < 10 ? 'red' : 'blue' }} />; }";
        for start in [0, 360] {
            let mut p = code_project();
            p.canvas.fps = 24;
            let MediaKind::Code { source: code, .. } = &mut p.media.get_mut("code").unwrap().kind else { unreachable!() };
            *code = source.into();
            p.tracks[0].items[0].start = Time::of_frame(start, 24);
            p.tracks[0].items[0].end = Time::of_frame(start + 20, 24);
            let mut frames = Frames::new(Arc::new(p), &dir, 16, 16).unwrap();
            frames.code_cache = dir.join(format!("cache-{start}"));
            frames.exporting = true;
            for (graphic_frame, red) in [(9, true), (10, false), (11, false)] {
                let k = start + graphic_frame;
                prerender_code(&mut frames, k..k + 1, &repo, 1, &Cancel::new()).unwrap();
                let px = frames.render(k).unwrap();
                let i = (8 * 16 + 8) * 4;
                let (r, b) = (px[i], px[i + 2]);
                assert!(if red { r > 200 && b < 60 } else { b > 200 && r < 60 }, "start={start} frame={graphic_frame}: {:?}", &px[i..i + 3]);
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_code_frame_cleans_temporary_output() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-failure"), "test");
        fake_sidecar(&dir, [255, 0, 0, 255], true);
        let p = code_project();
        let mut frames = Frames::new(Arc::new(p.clone()), &dir, 16, 16).unwrap();
        frames.code_cache = dir.join("cache");
        let err = prerender_code(&mut frames, 0..2, &dir, 1, &Cancel::new()).unwrap_err();
        assert!(err.to_string().contains("test frame failure"), "{err:#}");
        let key = frames.code_key("code").unwrap();
        assert_eq!(std::fs::read_dir(frames.code_cache.join(key)).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn code_prerender_rebuilds_corrupt_cached_frame() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-corrupt"), "test");
        fake_sidecar(&dir, [255, 0, 0, 255], false);
        let p = code_project();
        let mut frames = Frames::new(Arc::new(p.clone()), &dir, 16, 16).unwrap();
        frames.code_cache = dir.join("cache");
        assert_eq!(prerender_code(&mut frames, 0..1, &dir, 1, &Cancel::new()).unwrap(), 1);
        let key = frames.code_key("code").unwrap();
        std::fs::write(frames.code_cache.join(key).join("0.png"), "truncated").unwrap();
        assert_eq!(prerender_code(&mut frames, 0..1, &dir, 1, &Cancel::new()).unwrap(), 1);
        assert_eq!(&frames.render(0).unwrap()[..4], &[255, 0, 0, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn review_watermark_scales_only_the_part_of_a_large_box_inside_the_frame() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-watermark-box"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let logo = dir.join("logo.png");
        write_solid_png(&logo, [255, 0, 0, 255]);
        let mark = ImageMark { path: logo, place: Place::Rect([1, 1, u32::MAX, 600_000_000]), opacity: 0.5 };
        let mut overlay = watermark::Overlay::new(false, Some(&mark), None, 30, (3, 2))?.unwrap();
        let result = overlay.apply(&[0; 24], Time::ZERO);
        assert_eq!(result, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 128, 255, 0, 0, 128]);
        Ok(())
    }

    #[test]
    fn review_pro_audio_range_matches_pcm_from_full_export() -> Result<()> {
        use plastic_core::fx::{Band, BandKind, Capped, Keys};
        use plastic_core::model::{Content, Gain, Keyframe, Media, Speed, TrackKind};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-pro-audio-range"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let src = dir.join("source.wav");
        let generated = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "aevalsrc=0.2*t|0.2*t:s=48000:d=2", "-c:a", "pcm_f32le"])
            .arg(&src).output()?;
        assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
        let mut p = image_project();
        p.media.clear();
        p.media.insert("audio".into(), Media { name: "audio".into(), path: src, kind: MediaKind::Audio { duration: Time::from_millis(2000) } });
        p.tracks[0].kind = TrackKind::Audio;
        p.tracks[0].items.truncate(1);
        let item = &mut p.tracks[0].items[0];
        item.end = Time::from_millis(1000);
        let keys = |first, last| [Keyframe { time: Time::ZERO, value: first, ease: None }, Keyframe { time: Time::from_millis(1000), value: last, ease: None }];
        let pcm = |p: &Project, name: &str, frames| -> Result<Vec<u8>> {
            let opts = ExportOptions { out: dir.join(name), frames, bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1,
                cancel: Default::default(), codec: Codec::ProRes4444, size: None, fps: None };
            export(p, &dir, &opts, &mut |_, _, _| {})?;
            let out = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(&opts.out)
                .args(["-map", "0:a:0", "-f", "s16le", "pipe:1"]).output()?;
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            Ok(out.stdout)
        };
        let fps = p.canvas.fps;
        let start = u64::from(fps / 2 - 1);
        let a = Time::of_frame(start, fps).sample_ceil(48_000) as usize * 4;
        let b = Time::of_frame(start + 1, fps).sample_ceil(48_000) as usize * 4;
        for effect in ["keys", "ramp", "eq"] {
            let mut gain = Gain::UNITY;
            let mut speed = Speed::default();
            match effect {
                "keys" => gain.fx.volume_keyframes = Some(Keys::new(&keys(100., 0.))?),
                "ramp" => {
                    speed.ramp = Some(Keys::new(&keys(0.5, 1.5))?);
                    speed.source_end = Some(Time::from_millis(1000));
                }
                _ => gain.fx.eq = Capped::new(&[Band { kind: BandKind::HighPass, freq: 10., gain_db: 0., q: 5. }])?,
            }
            p.tracks[0].items[0].content = Content::Audio { media: "audio".into(), src_in: Time::ZERO, gain, speed };
            let full = pcm(&p, "full.mov", None)?;
            let partial = pcm(&p, "range.mov", Some(start..start + 1))?;
            assert_eq!(partial.len(), b - a);
            let first_difference = partial.iter().zip(&full[a..b]).position(|(a, b)| a != b);
            assert_eq!(first_difference, None, "range PCM diverges from full export ({effect})");
        }
        Ok(())
    }

    #[test]
    fn public_export_mixes_original_fades_inside_trimmed_range() {
        use plastic_core::model::{Content, Gain, Media, TrackKind};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-fades"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("source.wav");
        let output = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "aevalsrc=0.5|0.5:s=48000:d=1", "-c:a", "pcm_f32le"]).arg(&src).output().unwrap();
        assert!(output.status.success());
        let mut p = image_project();
        p.media.clear();
        p.media.insert("audio".into(), Media { name: "audio".into(), path: src, kind: MediaKind::Audio { duration: Time::from_millis(1000) } });
        p.tracks[0].kind = TrackKind::Audio;
        p.tracks[0].items.truncate(1);
        p.tracks[0].items[0].content = Content::Audio { media: "audio".into(), src_in: Time::ZERO, gain: Gain { fade_in: Some(Time::from_millis(800)), fade_out: Some(Time::from_millis(800)), fade_in_easing: plastic_core::model::Easing::Linear, fade_out_easing: plastic_core::model::Easing::Linear, ..Gain::UNITY }, speed: Default::default(), };
        let opts = ExportOptions { out: dir.join("out.mp4"), frames: Some(12..36), bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1, cancel: Default::default(), codec: Default::default(), size: None, fps: None };
        let mut samples = Vec::new();
        let stats = export(&p, &dir, &opts, &mut |phase, done, _| {
            if phase == "video" && done == 0 {
                let wav = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().path()).find(|path| path.is_dir()).unwrap().join("mix.wav");
                let pcm = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(wav).args(["-f", "f32le", "pipe:1"]).output().unwrap();
                assert!(pcm.status.success());
                samples = pcm.stdout.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
            }
        });
        assert!(stats.is_ok(), "{stats:?}");
        assert_eq!(samples.len(), 19200 * 2);
        // Overlapping fades multiply (the reference editor): gain = in(n) * out(n) on the source's 0.5.
        let gain = |n: f32| 0.5 * (n / 38400.0).min(1.0) * ((48000.0 - n) / 38400.0).min(1.0);
        assert!((samples[0] - gain(9600.0)).abs() < 1e-6, "{}", samples[0]);
        assert!((samples[9600 * 2] - gain(19200.0)).abs() < 1e-6, "{}", samples[9600 * 2]);
        assert!((samples[19199 * 2] - gain(28799.0)).abs() < 1e-6, "{}", samples[19199 * 2]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn export_failure_removes_own_scratch_directory() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-cleanup"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = image_project();
        let opts = ExportOptions { out: dir.join("out.mp4"), frames: Some(0..1), bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1, cancel: Default::default(), codec: Default::default(), size: None, fps: None };
        assert!(export(&p, &dir, &opts, &mut |_, _, _| {}).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancelled_export_leaves_no_output() {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-cancel"), "test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = image_project();
        let cancel = Cancel::new();
        cancel.cancel();
        let out = dir.join("out.mp4");
        let opts = ExportOptions { out: out.clone(), frames: None, bitrate_mbps: 4, repo_root: PathBuf::new(), code_workers: 1, cancel, codec: Default::default(), size: None, fps: None };
        let err = export(&p, &dir, &opts, &mut |_, _, _| {}).unwrap_err();
        assert!(plastic_media::cancel::is_cancelled(&err), "{err:#}");
        assert!(!out.exists());
        let partials = std::fs::read_dir(&dir).unwrap().filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().contains(".partial")).count();
        assert_eq!(partials, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancel_and_post_encode_error_keep_existing_export_untouched() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-cancel-publish"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        write_solid_png(&dir.join("a.png"), [24, 128, 232, 255]);
        let project = image_project();
        for cancellation in [true, false] {
            let out = dir.join(if cancellation { "cancel.mp4" } else { "error.mp4" });
            std::fs::write(&out, b"previous export")?;
            let cancel = Cancel::new();
            let before_publish: Option<Box<dyn FnOnce() -> Result<()>>> = if cancellation {
                let cancel = cancel.clone();
                Some(Box::new(move || { cancel.cancel(); Ok(()) }))
            } else {
                Some(Box::new(|| bail!("injected error after encoding")))
            };
            let opts = ExportOptions {
                out: out.clone(), frames: Some(0..1), bitrate_mbps: 4, repo_root: PathBuf::new(),
                code_workers: 1, cancel: cancel.clone(), codec: Codec::H264, size: None, fps: None,
            };
            let result = render_file(&project, &dir, &opts, &mut |_, _, _| {}, &|_| {}, None,
                RenderMode { overlap: false, before_publish, ..RenderMode::new(RasterOptions::default()) });
            let err = result.unwrap_err();
            if cancellation {
                assert!(plastic_media::cancel::is_cancelled(&err), "{err:#}");
            } else {
                assert!(err.to_string().contains("injected error after encoding"), "{err:#}");
            }
            assert_eq!(std::fs::read(&out)?, b"previous export");
        }
        Ok(())
    }

    #[test]
    fn mid_loop_cancel_and_error_keep_existing_export_plain_and_overlap() -> Result<()> {
        const WIDTH: u32 = 64;
        const HEIGHT: u32 = 16;
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-midloop-failure"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        fake_pattern_sidecar(&dir, WIDTH, HEIGHT, 3)?;
        let mut project = code_project();
        project.canvas.width = WIDTH;
        project.canvas.height = HEIGHT;
        project.tracks[0].items[0].end = Time::of_frame(3, 60);
        if let MediaKind::Code { width, height, .. } = &mut project.media.get_mut("code").unwrap().kind {
            (*width, *height) = (WIDTH, HEIGHT);
        }

        for overlap in [false, true] {
            for cancellation in [true, false] {
                let name = format!("{}-{}", if overlap { "overlap" } else { "plain" }, if cancellation { "cancel" } else { "error" });
                let out = dir.join(format!("{name}.mp4"));
                std::fs::write(&out, b"previous export")?;
                let cancel = Cancel::new();
                let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let hook_count = count.clone();
                let hook_cancel = cancel.clone();
                let after_frame_write: Box<dyn FnMut() -> Result<()>> = Box::new(move || {
                    let written = hook_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if cancellation {
                        if written == 3 {
                            hook_cancel.cancel();
                        }
                        Ok(())
                    } else if written == 1 {
                        bail!("injected error after first encoder frame")
                    } else {
                        Ok(())
                    }
                });
                let opts = ExportOptions {
                    out: out.clone(), frames: Some(0..3), bitrate_mbps: 20, repo_root: dir.clone(),
                    code_workers: 1, cancel: cancel.clone(), codec: Codec::H264, size: None, fps: None,
                };
                let result = render_file(&project, &dir, &opts, &mut |_, _, _| {}, &|_| {}, None, RenderMode {
                    overlap,
                    code_cache: Some(dir.join(format!("cache-{name}"))),
                    after_frame_write: Some(after_frame_write),
                    ..RenderMode::new(RasterOptions::default())
                });
                let err = result.unwrap_err();
                let writes = count.load(std::sync::atomic::Ordering::Relaxed);
                if cancellation {
                    assert!(plastic_media::cancel::is_cancelled(&err), "{err:#}");
                    assert!(err.to_string().contains("encoder cancelled"), "{err:#}");
                    assert_eq!(writes, 3, "cancellation is requested after the last real encoder write");
                } else {
                    assert!(err.to_string().contains("injected error after first encoder frame"), "{err:#}");
                    assert_eq!(writes, 1, "render error follows a real encoder write");
                }
                assert_eq!(std::fs::read(&out)?, b"previous export");
            }
        }
        Ok(())
    }

    #[test]
    fn export_audio_mastering_targets_loudness_then_limits_and_measures() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-mastering"), "test");
        std::fs::create_dir_all(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let wav = dir.join("mix.wav");
        let generated = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
                r"aevalsrc=0.17*sin(2*PI*1000*t)+if(lt(mod(t\,0.73)\,0.003)\,0.66*sin(2*PI*7000*t)\,0):s=48000:d=4"])
            .args(["-af", "pan=stereo|c0=c0|c1=c0"])
            .args(["-ac", "2", "-ar", "48000", "-c:a", "pcm_f32le"])
            .arg(&wav).output()?;
        assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
        let before = plastic_media::loudness::loudness(&wav, None)?;
        let target = -14.0;
        let ceiling = -1.5;
        assert!(target - before.integrated_lufs > ceiling - before.true_peak_dbtp, "the fixture must need a limiter: {before:?}");
        let report_gain = process_export_audio(&wav, AudioExportOptions {
            target_lufs: Some(target), limiter_ceiling_dbtp: Some(ceiling),
        }, MasteringCodec::Aac, &Cancel::new())?.expect("processing was enabled");
        let encoded = dir.join("result.m4a");
        let generated = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"])
            .arg(&wav).args(["-c:a", "aac", "-b:a", "192k"]).arg(&encoded).output()?;
        assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
        let report = plastic_media::loudness::loudness(&encoded, None)?;
        assert!(report_gain > ceiling - before.true_peak_dbtp, "target gain was unexpectedly constrained: {report_gain}");
        assert!(report.true_peak_dbtp <= ceiling, "limiter missed ceiling: {report:?}");
        assert!((report.integrated_lufs - target).abs() <= 0.5, "unexpected measured loudness: {report:?}");
        Ok(())
    }

    fn write_hlg_video(path: &Path, width: u32, height: u32, fps: u32, frame_count: usize, y_code: u16) -> Result<()> {
        let cfg = EncoderConfig {
            width, height, fps, audio: None, bitrate_mbps: 4,
            codec: Codec::Hevc, out: path.to_path_buf(), nv12: true, hlg: true,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        let y_count = width as usize * height as usize;
        let frame: Vec<u8> = std::iter::repeat_n(y_code, y_count)
            .chain(std::iter::repeat_n(512u16, y_count / 2))
            .flat_map(|c| (c << 6).to_le_bytes())
            .collect();
        for _ in 0..frame_count {
            enc.write_frame(&frame)?;
        }
        enc.finish()?;
        Ok(())
    }

    #[test]
    fn uses_hlg_video_skips_inactive_bound_matte_and_uses_review_proxy() -> Result<()> {
        use plastic_core::model::{Content, MatteBinding, MatteRef};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-uses-hlg"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let hlg = dir.join("hlg.mp4");
        let sdr = dir.join("sdr.mp4");
        write_hlg_video(&hlg, 16, 16, 30, 5, 721)?;
        write_solid_video(&sdr, "gray");

        let mut project = video_project(&hlg);
        project.tracks[0].items[0].id = "clip".into();
        project.tracks[0].items[0].hidden = true;
        let mut cutout = project.tracks[0].clone();
        cutout.id = "cutout".into();
        cutout.items[0].id = "clip--cutout".into();
        cutout.items[0].hidden = false;
        if let Content::Video { look, .. } = &mut cutout.items[0].content {
            look.matte = Some(MatteRef { media: "video".into(), first: Time::ZERO, invert: false });
            look.matte_binding = Some(MatteBinding { clip: "clip".into(), from: Time::ZERO, to: Time::from_millis(1000) });
        }
        project.tracks.insert(0, cutout);
        assert!(!uses_hlg_video(&project, &dir, None));

        project.tracks[1].items[0].hidden = false;
        assert!(uses_hlg_video(&project, &dir, None));
        let sdr_proxy = BTreeMap::from([("video".into(), sdr.clone())]);
        assert!(!uses_hlg_video(&project, &dir, Some(&sdr_proxy)));

        project.media.get_mut("video").unwrap().path = sdr;
        assert!(!uses_hlg_video(&project, &dir, None));
        let hlg_proxy = BTreeMap::from([("video".into(), hlg)]);
        assert!(uses_hlg_video(&project, &dir, Some(&hlg_proxy)));
        Ok(())
    }

    #[test]
    fn uses_hlg_code_assets_finds_hlg_video_drawn_by_a_visible_graphic() -> Result<()> {
        use plastic_core::model::{AssetRef, Content, Media};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-hlg-code-asset"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let hlg = dir.join("hlg.mp4");
        let sdr = dir.join("sdr.mp4");
        write_hlg_video(&hlg, 16, 16, 30, 5, 721)?;
        write_solid_video(&sdr, "gray");

        let mut project = video_project(&sdr);
        project.media.insert("gfx".into(), Media {
            name: "gfx".into(),
            path: PathBuf::new(),
            kind: MediaKind::Code {
                source: String::new(),
                width: 16,
                height: 16,
                assets: BTreeMap::from([("cam".into(), AssetRef::new("hdr", 0.0, false))]),
            },
        });
        project.media.insert("hdr".into(), Media {
            name: "hdr".into(),
            path: hlg,
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(166), has_audio: false },
        });
        let mut graphic = project.tracks[0].items[0].clone();
        graphic.id = "graphic".into();
        graphic.content = Content::Code { media: "gfx".into(), src_in: Time::ZERO, look: Look::default() };
        project.tracks[0].items.push(graphic);
        assert!(!uses_hlg_video(&project, &dir, None), "the timeline clip is SDR");
        assert!(uses_hlg_code_assets(&project, &dir));

        project.tracks[0].items[1].hidden = true;
        assert!(!uses_hlg_code_assets(&project, &dir));
        project.tracks[0].items[1].hidden = false;
        project.media.get_mut("hdr").unwrap().path = sdr;
        assert!(!uses_hlg_code_assets(&project, &dir));
        Ok(())
    }

    #[test]
    fn video_asset_frames_tone_maps_hlg_video() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-video-asset-hlg"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let hlg = dir.join("hlg.mp4");
        write_hlg_video(&hlg, 16, 16, 30, 5, 721)?;
        let clip = CodeClip {
            fps: 30,
            source: "",
            width: 16,
            height: 16,
            assets: BTreeMap::from([(
                "v".into(),
                AssetImage {
                    path: hlg,
                    width: 16,
                    height: 16,
                    video: Some(VideoAsset { duration: 5.0 / 30.0, offset: 0.0, looping: false }),
                    matte: false,
                },
            )]),
        };
        let near = dir.join("frame.png");
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (frames, _guards) = video_asset_frames(&clip, Time::ZERO, &mut AssetSources::default(), &near, true, &repo, &Cancel::new())?;
        let (w, h, rgba) = decode_png_premultiplied(&frames["v"])?;
        assert_eq!((w, h), (16, 16));
        let px = &rgba[(8 * 16 + 8) * 4..(8 * 16 + 8) * 4 + 4];
        assert!(
            px[0].abs_diff(164) <= 4 && px[1].abs_diff(164) <= 4 && px[2].abs_diff(164) <= 4 && px[3] == 255,
            "expected tone-mapped HLG video asset near 164, got {px:?}"
        );
        Ok(())
    }

    #[test]
    fn matted_assets_show_the_person_on_transparency() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-matted-asset"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let person = repo.join("crates/plastic-render/tests/fixtures/source-matte-person.png");
        let video = dir.join("person.mp4");
        let made = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-loop", "1", "-framerate", "12", "-i"]).arg(&person)
            .args(["-t", "1", "-threads", "1", "-pix_fmt", "yuv420p"]).arg(&video)
            .output()?;
        ensure!(made.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&made.stderr));
        let asset = |path: &Path, video: Option<VideoAsset>, matte| AssetImage { path: path.into(), width: 320, height: 180, video, matte };
        let source = r#"export default function Graphic({ assets }) {
  return <img src={assets.still.url} style={{ position: "absolute", left: 0, top: 0, width: 320, height: 180 }} />;
}"#;
        let clip = CodeClip {
            source,
            width: 320,
            height: 180,
            fps: 30,
            assets: BTreeMap::from([
                ("plain".into(), asset(&video, Some(VideoAsset { duration: 1.0, offset: 0.0, looping: false }), false)),
                ("walker".into(), asset(&video, Some(VideoAsset { duration: 1.0, offset: 0.0, looping: false }), true)),
                ("still".into(), asset(&person, None, true)),
            ]),
        };
        let (frames, _guards) = video_asset_frames(&clip, Time::from_millis(500), &mut AssetSources::default(), &dir.join("frame.png"), true, &repo, &Cancel::new())?;
        let alpha = |name: &str, (x, y): (usize, usize)| -> Result<u8> {
            let (w, _, rgba) = decode_png_premultiplied(&frames[name])?;
            Ok(rgba[(y * w as usize + x) * 4 + 3])
        };
        let (face, background) = ((150, 95), (55, 90));
        assert_eq!(alpha("plain", background)?, 255);
        for name in ["walker", "still"] {
            assert!(alpha(name, face)? > 230, "{name}: the person must stay opaque");
            assert!(alpha(name, background)? < 10, "{name}: the background must be transparent");
        }
        // The graphic receives the cut-out, not the full still it was bound to.
        let drawn = dir.join("drawn.png");
        let mut renderer = CodeRenderer::spawn(&repo, &Cancel::new())?;
        renderer.open(&clip)?;
        renderer.frame_with(0.5, &drawn, &frames)?;
        let (w, _, rgba) = decode_png_premultiplied(&drawn)?;
        let drawn_alpha = |(x, y): (usize, usize)| rgba[(y * w as usize + x) * 4 + 3];
        assert!(drawn_alpha(face) > 230 && drawn_alpha(background) < 10, "{:?}", (drawn_alpha(face), drawn_alpha(background)));
        Ok(())
    }

    #[test]
    fn open_clip_pre_mattes_stills_and_keeps_video_mattes() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-open-clip-matte"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let person = repo.join("crates/plastic-render/tests/fixtures/source-matte-person.png");
        let dummy_video = dir.join("walker.mp4");
        let source = r#"export default function Graphic({ assets }) {
  if ("matte" in assets.still) throw new Error("matte flag leaked onto still asset");
  return <img src={assets.still.url} style={{ position: "absolute", left: 0, top: 0, width: 320, height: 180 }} />;
}"#;
        let clip = CodeClip {
            source,
            width: 320,
            height: 180,
            fps: 30,
            assets: BTreeMap::from([
                ("still".into(), AssetImage { path: person.clone(), width: 320, height: 180, video: None, matte: true }),
                ("plain".into(), AssetImage { path: person.clone(), width: 320, height: 180, video: None, matte: false }),
                ("walker".into(), AssetImage {
                    path: dummy_video.clone(), width: 320, height: 180,
                    video: Some(VideoAsset { duration: 1.0, offset: 0.0, looping: false }), matte: true,
                }),
            ]),
        };
        let near = dir.join("frame.png");
        let mut sources = AssetSources::default();
        let opened = open_clip(&clip, &mut sources, &near, &repo, &Cancel::new())?;
        assert!(!opened.assets["still"].matte);
        assert_ne!(opened.assets["still"].path, person);
        assert!(!opened.assets["plain"].matte);
        assert_eq!(opened.assets["plain"].path, person);
        assert!(opened.assets["walker"].matte);
        assert_eq!(opened.assets["walker"].path, dummy_video);

        let opened_again = open_clip(&clip, &mut sources, &near, &repo, &Cancel::new())?;
        assert_eq!(opened_again.assets["still"].path, opened.assets["still"].path);

        let mut still_only = opened;
        still_only.assets.remove("walker");
        let (frames, _guards) = video_asset_frames(&still_only, Time::ZERO, &mut sources, &near, true, &repo, &Cancel::new())?;
        assert!(frames.is_empty(), "pre-matted stills must not produce per-frame overrides");

        let drawn = dir.join("drawn.png");
        let mut renderer = CodeRenderer::spawn(&repo, &Cancel::new())?;
        renderer.open(&still_only)?;
        renderer.frame_with(0.0, &drawn, &frames)?;
        let (w, _, rgba) = decode_png_premultiplied(&drawn)?;
        let drawn_alpha = |(x, y): (usize, usize)| rgba[(y * w as usize + x) * 4 + 3];
        let (face, background) = ((150, 95), (55, 90));
        assert!(drawn_alpha(face) > 230 && drawn_alpha(background) < 10, "{:?}", (drawn_alpha(face), drawn_alpha(background)));
        Ok(())
    }

    #[test]
    fn export_rejects_invalid_fps_and_inverted_frame_range_without_panicking() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-export-invalid-args"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let opts = |frames| ExportOptions {
            out: dir.join("out.mp4"), frames, bitrate_mbps: 4, repo_root: PathBuf::new(),
            code_workers: 1, cancel: Cancel::new(), codec: Codec::H264, size: None, fps: None,
        };

        for bad_fps in [0, u32::MAX] {
            let mut project = image_project();
            project.canvas.fps = bad_fps;
            let err = export_raster_with_features(
                &project, &dir, &opts(None), RasterOptions::default(), ExportFeatures::default(), &mut |_, _, _| {},
            ).unwrap_err();
            assert!(err.to_string().contains("fps"), "fps {bad_fps}: {err:#}");
        }

        let project = image_project();
        let inverted = std::ops::Range { start: 10, end: 5 };
        let err = export_raster_with_features(
            &project, &dir, &opts(Some(inverted)), RasterOptions::default(), ExportFeatures::default(), &mut |_, _, _| {},
        ).unwrap_err();
        assert!(err.to_string().contains("frame range 10..5"), "{err:#}");
        Ok(())
    }

    #[test]
    fn hdr_export_preflights_masked_hlg_clip_before_encoding() -> Result<()> {
        use plastic_core::model::{Content, Item, MatteRef, Media};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-hdr-preflight"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let sdr = dir.join("sdr.mp4");
        let hlg = dir.join("hlg.mp4");
        let matte = dir.join("matte.mp4");
        write_solid_video(&sdr, "red");
        write_hlg_video(&hlg, 16, 16, 60, 10, 721)?;
        write_solid_video(&matte, "white");

        let mut project = video_project(&sdr);
        project.media.insert("hlg".into(), Media {
            name: "hlg".into(),
            path: hlg,
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::of_frame(10, 60), has_audio: false },
        });
        project.media.insert("matte".into(), Media {
            name: "matte".into(),
            path: matte,
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false },
        });
        project.tracks[0].items[0].id = "sdr-clip".into();
        project.tracks[0].items[0].end = Time::of_frame(10, 60);
        let hlg_look = Look { matte: Some(MatteRef { media: "matte".into(), first: Time::ZERO, invert: false }), ..Default::default() };
        project.tracks[0].items.push(Item {
            id: "masked-hlg".into(),
            name: "masked-hlg".into(),
            start: Time::of_frame(10, 60),
            end: Time::of_frame(20, 60),
            content: Content::Video { audio_source: None, media: "hlg".into(), src_in: Time::ZERO, audio: None, look: hlg_look, speed: Default::default() },
            unsupported: BTreeMap::new(),
            hidden: false,
            z_index: 0.0,
        });
        let opts = ExportOptions {
            out: dir.join("out.mp4"), frames: None, bitrate_mbps: 4, repo_root: PathBuf::new(),
            code_workers: 1, cancel: Cancel::new(), codec: Codec::Hevc, size: None, fps: None,
        };
        let mut stages = Vec::new();
        let err = export(&project, &dir, &opts, &mut |stage, _, _| stages.push(stage.to_owned())).unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("masked-hlg"), "{msg}");
        assert!(msg.contains("masks and cutouts on HDR video"), "{msg}");
        assert!(!stages.iter().any(|s| s == "video" || s == "audio" || s == "code"), "unexpected stages before preflight failure: {stages:?}");
        assert!(!opts.out.exists());
        Ok(())
    }

    #[test]
    fn sdr_frames_tone_map_matted_hlg_clip_to_match_unmatted_hlg() -> Result<()> {
        use plastic_core::model::{Content, MatteRef, Media};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-sdr-matted-hlg"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let hlg = dir.join("hlg.mp4");
        let matte = dir.join("matte.mp4");
        write_hlg_video(&hlg, 16, 16, 30, 5, 721)?;
        write_solid_video(&matte, "white");

        let mut unmatted = video_project(&hlg);
        unmatted.canvas.fps = 30;
        unmatted.tracks[0].items[0].end = Time::of_frame(5, 30);
        let mut plain_frames = Frames::new(Arc::new(unmatted.clone()), &dir, 16, 16)?;
        let plain = plain_frames.render(0)?.to_vec();

        let mut matted = unmatted;
        matted.media.insert("matte".into(), Media {
            name: "matte".into(),
            path: matte,
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false },
        });
        if let Content::Video { look, .. } = &mut matted.tracks[0].items[0].content {
            look.matte = Some(MatteRef { media: "matte".into(), first: Time::ZERO, invert: false });
        }
        let mut matted_frames = Frames::new(Arc::new(matted), &dir, 16, 16)?;
        let cutout = matted_frames.render(0)?.to_vec();

        let center = (8 * 16 + 8) * 4;
        assert!(plain[center].abs_diff(164) <= 4, "plain: {:?}", &plain[center..center + 4]);
        assert!(
            plain[center..center + 4].iter().zip(&cutout[center..center + 4]).all(|(a, b)| a.abs_diff(*b) <= 2),
            "plain {:?} vs cutout {:?}", &plain[center..center + 4], &cutout[center..center + 4]
        );
        Ok(())
    }

    #[test]
    fn hdr_frames_handle_hlg_video_bound_as_matte_on_sdr_clip() -> Result<()> {
        use plastic_core::model::{Content, MatteRef, Media};
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-hdr-hlg-matte-on-sdr"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let sdr = dir.join("sdr.mp4");
        let hlg_matte = dir.join("hlg_matte.mp4");
        write_solid_video(&sdr, "white");
        write_hlg_video(&hlg_matte, 16, 16, 30, 5, 940)?;

        let mut project = video_project(&sdr);
        project.canvas.fps = 30;
        project.tracks[0].items[0].end = Time::of_frame(5, 30);
        project.media.insert("matte".into(), Media {
            name: "matte".into(),
            path: hlg_matte,
            kind: MediaKind::Video { width: 16, height: 16, duration: Time::of_frame(5, 30), has_audio: false },
        });
        if let Content::Video { look, .. } = &mut project.tracks[0].items[0].content {
            look.matte = Some(MatteRef { media: "matte".into(), first: Time::ZERO, invert: false });
        }
        let mut frames = Frames::with_hdr(Arc::new(project), &dir, 16, 16, true)?;
        frames.gpu.output_nv12(false)?;
        let p010 = frames.render(0)?;
        assert_eq!(p010.len(), 16 * 16 * 3);
        let y_codes: Vec<u16> = p010[..16 * 16 * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| u16::from_le_bytes(b) >> 6)
            .collect();
        assert!(
            y_codes.iter().all(|&y| y.abs_diff(721) <= 5),
            "expected uniform HDR reference white (721) across all pixels, got {:?}", &y_codes[..16]
        );
        Ok(())
    }

    #[test]
    fn hdr_export_of_hlg_clip_writes_main10_hlg_mp4() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-hdr-export-e2e"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let src = dir.join("in_hlg.mp4");
        write_hlg_video(&src, 64, 64, 30, 5, 860)?;

        let mut project = video_project(&src);
        project.canvas.width = 64;
        project.canvas.height = 64;
        project.canvas.fps = 30;
        project.media.get_mut("video").unwrap().kind = MediaKind::Video {
            width: 64, height: 64, duration: Time::of_frame(5, 30), has_audio: false,
        };
        project.tracks[0].items[0].end = Time::of_frame(5, 30);

        let out = dir.join("out.mp4");
        let opts = ExportOptions {
            out: out.clone(), frames: None, bitrate_mbps: 4, repo_root: PathBuf::new(),
            code_workers: 1, cancel: Cancel::new(), codec: Codec::Hevc, size: None, fps: None,
        };
        let stats = export(&project, &dir, &opts, &mut |_, _, _| {})?;
        assert_eq!(stats.frames, 5);

        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries",
                "stream=codec_name,profile,codec_tag_string,pix_fmt,color_range,color_space,color_transfer,color_primaries",
                "-of", "csv=p=0"])
            .arg(&out)
            .output()?;
        assert!(probe.status.success(), "{}", String::from_utf8_lossy(&probe.stderr));
        assert_eq!(
            String::from_utf8_lossy(&probe.stdout).trim(),
            "hevc,Main 10,hvc1,yuv420p10le,tv,bt2020nc,arib-std-b67,bt2020"
        );
        let decoded = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"]).arg(&out)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-"])
            .output()?;
        assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
        let idx = 2 * (32 * 64 + 32);
        let luma = u16::from_le_bytes([decoded.stdout[idx], decoded.stdout[idx + 1]]);
        assert!(luma.abs_diff(860) <= 3, "decoded luma {luma}");
        Ok(())
    }
}

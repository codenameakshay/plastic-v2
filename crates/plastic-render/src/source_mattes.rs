use crate::export::{TemporaryPath, decode_rgba, unique_sibling};
use anyhow::{Context, Result, ensure};
use plastic_core::matte::authored_range;
use plastic_core::model::{Content, MediaKind, Project};
use plastic_core::plan::{Layer, Source, matte_source_span};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_media::matte::{MatteMode, make_matte_with_mode};
use plastic_media::probe::{PtsIndex, probe, pts_index_cached};
use plastic_media::video::{Nv12, VideoSource};
use std::collections::{HashMap, hash_map::Entry};
use std::hash::{Hash, Hasher};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const WINDOW: i64 = 10 * plastic_core::time::FLICKS_PER_SEC;
const CACHE_WINDOWS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubjectDetection {
    Detecting,
    Detected { subject_frames: Option<usize>, frames: usize },
    SavedMask,
}

type DetectionListener = Box<dyn Fn(&str, (Time, Time), SubjectDetection)>;
thread_local! {
    static DETECTION_LISTENER: std::cell::RefCell<Option<DetectionListener>> = const { std::cell::RefCell::new(None) };
}

/// Observe source-window detection on the current renderer thread.
pub fn observe_subject_detection(listener: impl Fn(&str, (Time, Time), SubjectDetection) + 'static) -> impl Drop {
    struct Restore(Option<DetectionListener>);
    impl Drop for Restore {
        fn drop(&mut self) { DETECTION_LISTENER.replace(self.0.take()); }
    }
    Restore(DETECTION_LISTENER.replace(Some(Box::new(listener))))
}

fn report_detection(item: &str, span: (Time, Time), state: SubjectDetection) {
    DETECTION_LISTENER.with_borrow(|listener| {
        if let Some(listener) = listener {
            listener(item, span, state);
        }
    });
}

pub(crate) fn has_mattes(project: &Project) -> bool {
    project.tracks.iter().filter(|track| track.visible).flat_map(|track| &track.items)
        .any(|item| !item.hidden && matches!(&item.content,
            Content::Video { look, .. } | Content::Image { look, .. } if look.source_mattes.is_some()))
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct SourceVersion {
    path: PathBuf,
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl SourceVersion {
    fn read(path: PathBuf) -> Result<Self> {
        let path = path.canonicalize().with_context(|| format!("resolve matte source {}", path.display()))?;
        let m = path.metadata().with_context(|| format!("read matte source metadata {}", path.display()))?;
        ensure!(m.is_file(), "matte source is not a file: {}", path.display());
        Ok(Self {
            path, device: m.dev(), inode: m.ino(), size: m.len(),
            modified: (m.mtime(), m.mtime_nsec()), changed: (m.ctime(), m.ctime_nsec()),
        })
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MaskKey {
    source: SourceVersion,
    in_point: Time,
    span: (Time, Time),
    still_size: Option<(u32, u32)>,
    settings: String,
    occlusion: bool,
}

struct Mask {
    video: VideoSource,
    _storage: TemporaryPath,
    first: usize,
    serial: u64,
    last_used: u64,
    subject_frames: Option<usize>,
}

impl Mask {
    fn pixels(&mut self, ordinal: usize, tick: u64) -> Result<MaskPixels> {
        // Frame numbers stay exact even when Matroska rounds the corresponding PTS to milliseconds.
        let ordinal = ordinal.checked_sub(self.first).context("Vision matte starts after the source frame")?;
        ensure!(ordinal < self.video.index.len(), "Vision matte ends before the source frame");
        self.last_used = tick;
        let data = self.video.frame(ordinal)?;
        let mut version = std::collections::hash_map::DefaultHasher::new();
        (self.serial, ordinal).hash(&mut version);
        Ok(MaskPixels { width: self.video.width, height: self.video.height, data, version: version.finish() })
    }
}

enum ReadyFrames {
    Still(u32, u32, Nv12),
    Video { source: VideoSource, duration: Time },
}

struct ReadyMask {
    frames: ReadyFrames,
    serial: u64,
    last_used: u64,
}

pub(crate) struct MaskPixels {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) data: Nv12,
    pub(crate) version: u64,
}

#[derive(Default)]
pub(crate) struct FrameMasks<'a> {
    by_item: HashMap<&'a str, [Option<usize>; 2]>,
    pub(crate) pixels: Vec<MaskPixels>,
    pub(crate) changed_sources: Vec<&'a str>,
}

impl FrameMasks<'_> {
    pub(crate) fn for_item(&self, id: &str) -> [Option<usize>; 2] {
        self.by_item.get(id).copied().unwrap_or_default()
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    masks: HashMap<MaskKey, Mask>,
    ready: HashMap<(SourceVersion, bool), ReadyMask>,
    cache_ids: HashMap<String, String>,
    versions: HashMap<String, SourceVersion>,
    indexes: HashMap<SourceVersion, PtsIndex>,
    temp: Option<TemporaryPath>,
    serial: u64,
    tick: u64,
}

impl Cache {
    pub(crate) fn prepare<'a>(
        &mut self, project: &'a Project, layers: &[Layer<'a>], project_dir: &Path,
        repo_root: &Path, cancel: &Cancel,
    ) -> Result<FrameMasks<'a>> {
        self.tick += 1;
        let mut frame = FrameMasks::default();
        let mut versions = HashMap::new();
        for layer in layers {
            let Some(settings) = layer.look.and_then(|look| look.source_mattes.as_ref()) else { continue };
            let (media_id, at, in_point) = match (&layer.source, &layer.item.content) {
                (Source::Video { media, at }, Content::Video { src_in, .. }) => (*media, *at, *src_in),
                (Source::Image { media }, _) => (*media, Time::ZERO, Time::ZERO),
                _ => continue,
            };
            if frame.by_item.contains_key(layer.item.id.as_str()) { continue; }
            let mut indices = [None; 2];
            for (i, attr) in [&settings.background_removal, &settings.subject_occlusion].into_iter().enumerate() {
                let Some(attr) = attr else { continue };
                let occlusion = i == 1;
                if occlusion && !matches!(layer.source, Source::Video { .. }) { continue; }
                let Some((from, to)) = authored_range(attr)? else { continue };
                let still = matches!(layer.source, Source::Image { .. });
                let ready = self.ready_path(project, project_dir, media_id, attr, still)?;
                // the reference editor allows half of a 60 fps frame of rounding at a saved matte boundary.
                let slop = if ready.is_some() && !still { Time::of_frame(1, 120) } else { Time::ZERO };
                if (!still || ready.is_none())
                    && (at.0 < from.0.saturating_sub(slop.0) || at.0 > to.0.saturating_add(slop.0)) { continue; }
                let result = (|| {
                    let source = match versions.entry(media_id) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => {
                            let path = project.media_path(project_dir, media_id).context("unknown matte source")?;
                            entry.insert(SourceVersion::read(path)?)
                        }
                    };
                    if let Some(path) = ready {
                        cancel.check()?;
                        let local = Time(at.0.clamp(from.0, to.0) - from.0);
                        match self.ready_pixels(path, still, local, Time(to.0 - from.0)) {
                            Ok(Some(pixels)) => {
                                if occlusion {
                                    report_detection(&layer.item.id, (from, to), SubjectDetection::SavedMask);
                                }
                                return Ok(Some(pixels));
                            }
                            // A saved subject mask can fail to decode. Generate
                            // the current window instead of retrying that file.
                            Err(error) if !occlusion => return Err(error),
                            Ok(None) | Err(_) => {}
                        }
                    }
                    if at < from || at > to { return Ok(None); }
                    let track = project.tracks.iter().find(|track| track.id == layer.track_id).context("missing matte track")?;
                    let Some((a, b)) = matte_source_span(track, layer.item, Time::ZERO, Time(i64::MAX)) else { return Ok(None) };
                    // Bound cold seeks and use the same source windows for preview and export.
                    let start = at.0.div_euclid(WINDOW) * WINDOW;
                    let (a, b) = (a.max(Time(start)), b.min(Time(start.saturating_add(WINDOW))));
                    let still_size = match project.media[media_id].kind {
                        MediaKind::Image { width, height } => Some((width.max(2) & !1, height.max(2) & !1)),
                        _ => None,
                    };
                    self.pixels(MaskKey {
                        source: source.clone(), in_point, span: (a.max(from), b.min(to)),
                        still_size, settings: attr.to_string(), occlusion,
                    }, at, repo_root, cancel, &layer.item.id).map(Some)
                })().with_context(|| format!("prepare {} for {}", if occlusion { "subject occlusion" } else { "background removal" }, layer.item.id))?;
                if let Some(result) = result {
                    indices[i] = Some(frame.pixels.len());
                    frame.pixels.push(result);
                }
            }
            frame.by_item.insert(layer.item.id.as_str(), indices);
        }
        for (media, version) in versions {
            if self.versions.get(media) != Some(&version) {
                frame.changed_sources.push(media);
                if let Some(old) = self.versions.insert(media.into(), version) {
                    self.indexes.remove(&old);
                }
            }
        }
        for mask in self.masks.values_mut() {
            if mask.last_used != self.tick { mask.video.park(); }
        }
        self.evict_masks();
        for mask in self.ready.values_mut() {
            if mask.last_used != self.tick && let ReadyFrames::Video { source, .. } = &mut mask.frames { source.park(); }
        }
        while self.ready.len() > CACHE_WINDOWS {
            let oldest = self.ready.iter().filter(|(_, mask)| mask.last_used != self.tick)
                .min_by_key(|(_, mask)| mask.last_used).map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break };
            self.ready.remove(&oldest);
        }
        Ok(frame)
    }

    pub(crate) fn tick(&self) -> u64 {
        self.tick
    }

    pub(crate) fn park_idle(&mut self, keep_from: u64) {
        for mask in self.masks.values_mut() {
            if mask.last_used < keep_from {
                mask.video.park();
            }
        }
    }

    pub(crate) fn park_all(&mut self) {
        for mask in self.masks.values_mut() {
            mask.video.park();
        }
    }

    fn evict_masks(&mut self) {
        while self.masks.len() > CACHE_WINDOWS {
            let oldest = self.masks.iter().filter(|(_, mask)| mask.last_used != self.tick)
                .min_by_key(|(_, mask)| mask.last_used).map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break };
            self.masks.remove(&oldest);
        }
    }

    /// The person matte of a code graphic's asset file at source time `at`: a still when
    /// `still_size` is set, else the window around `at`, cached like clip mattes.
    pub(crate) fn asset_pixels(
        &mut self, path: &Path, still_size: Option<(u32, u32)>, end: Time, at: Time,
        repo_root: &Path, cancel: &Cancel,
    ) -> Result<MaskPixels> {
        self.tick += 1;
        let source = SourceVersion::read(path.to_owned())?;
        let (span, at) = if still_size.is_some() {
            ((Time::ZERO, Time::ZERO), Time::ZERO)
        } else {
            asset_window(at, end)
        };
        let key = MaskKey { source, in_point: Time::ZERO, span, still_size, settings: String::new(), occlusion: false };
        let pixels = self.pixels(key, at, repo_root, cancel, "");
        self.evict_masks();
        pixels
    }

    fn ready_path(&mut self, project: &Project, dir: &Path, media: &str, attr: &serde_json::Value, still: bool) -> Result<Option<PathBuf>> {
        if attr["status"] != "ready" { return Ok(None); }
        let key = if still { "matteImageUrl" } else { "matteVideoPath" };
        for raw in [attr[key].as_str(), attr["matteLocalUrl"].as_str()].into_iter().flatten() {
            let path = if let Some(local) = raw.strip_prefix(plastic_core::format_ids::MEDIA_SCHEME).and_then(|r| r.strip_prefix("cache/")) {
                let Some((id, key)) = local.split_once("/mattes/") else { continue };
                if decode_url_path(id).as_deref() != Some(media) || !valid_cache_key(key) { continue; }
                let digest = match self.cache_ids.entry(media.into()) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => entry.insert(bundle_cache_id(media)?),
                };
                Path::new("cache/mattes").join(digest.as_str()).join(key)
            } else if let Some(local) = raw.strip_prefix("file://") {
                let Some(local) = decode_url_path(local.strip_prefix("localhost").unwrap_or(local)) else { continue };
                let path = PathBuf::from(local);
                if !path.is_absolute() { continue; }
                path
            } else {
                if raw.is_empty() || raw.contains("://") { continue; }
                PathBuf::from(raw)
            };
            if path.components().any(|c| c == Component::ParentDir) { continue; }
            for root in std::iter::once(dir).chain(project.provenance.as_ref().map(|p| p.source.as_path())) {
                let Ok(root) = root.canonicalize() else { continue };
                if let Ok(path) = root.join(&path).canonicalize()
                    && path.starts_with(&root) && path.is_file()
                {
                    return Ok(Some(path));
                }
            }
        }
        Ok(None)
    }

    fn ready_pixels(&mut self, path: PathBuf, still: bool, at: Time, authored_duration: Time) -> Result<Option<MaskPixels>> {
        let version = SourceVersion::read(path)?;
        let mut entry = match self.ready.entry((version, still)) {
            Entry::Occupied(entry) => entry,
            Entry::Vacant(entry) => {
                let path = &entry.key().0.path;
                let frames = if still {
                    let video = probe(path)?.video.context("ready matte has no image")?;
                    let (w, h) = (video.width, video.height);
                    let rgba = decode_rgba(path, w, h)?;
                    let luma = rgba.as_chunks::<4>().0.iter()
                        .map(|p| (16 + (u16::from(p[0]) * 219 + 127) / 255) as u8).collect();
                    ReadyFrames::Still(w, h, std::sync::Arc::new(luma))
                } else {
                    let duration = Time::try_from_secs(probe(path)?.duration).context("invalid ready matte duration")?;
                    ReadyFrames::Video { source: VideoSource::open(path)?, duration }
                };
                self.serial += 1;
                entry.insert_entry(ReadyMask { frames, serial: self.serial, last_used: self.tick })
            }
        };
        let result = (|| {
            let mask = entry.get_mut();
            mask.last_used = self.tick;
            let (width, height, data, ordinal) = match &mut mask.frames {
                ReadyFrames::Still(w, h, data) => (*w, *h, data.clone(), 0),
                ReadyFrames::Video { source, duration } => {
                    // At the authored end, a complete mask can still supply its last frame.
                    // Beyond a short mask, nearest() would silently hold the wrong subject.
                    if at >= *duration && !(at == authored_duration && at == *duration) {
                        return Ok(None);
                    }
                    let ordinal = source.index.nearest(at);
                    (source.width, source.height, source.frame(ordinal)?, ordinal)
                }
            };
            let mut version = std::collections::hash_map::DefaultHasher::new();
            (mask.serial, ordinal).hash(&mut version);
            Ok(Some(MaskPixels { width, height, data, version: version.finish() }))
        })();
        if result.is_err() {
            entry.remove();
        }
        result
    }

    fn pixels(&mut self, key: MaskKey, at: Time, root: &Path, cancel: &Cancel, item: &str) -> Result<MaskPixels> {
        let index = if key.still_size.is_some() {
            None
        } else {
            Some(&*match self.indexes.entry(key.source.clone()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(pts_index_cached(&key.source.path)?),
            })
        };
        let ordinal = index.map_or(0, |index| index.nearest(at));
        let mut entry = match self.masks.entry(key) {
            Entry::Occupied(entry) => entry,
            Entry::Vacant(entry) => {
                if self.temp.is_none() {
                    let path = unique_sibling(&std::env::temp_dir().canonicalize()?.join("plastic-vision"), "mattes");
                    std::fs::create_dir(&path)?;
                    self.temp = Some(TemporaryPath { path, directory: true });
                }
                self.serial += 1;
                let dir = &self.temp.as_ref().context("missing matte cache directory")?.path;
                let key = entry.key();
                let staged;
                let input = if let Some((w, h)) = key.still_size {
                    staged = TemporaryPath { path: dir.join(format!("still-{}.mov", self.serial)), directory: false };
                    encode_still(&key.source.path, &staged.path, w, h)?;
                    &staged.path
                } else {
                    &key.source.path
                };
                let (from, to) = key.span;
                // A still or a one-frame intersection still needs a nonempty request.
                let through = Time(to.0.max(from.0.saturating_add(1)));
                let storage = TemporaryPath { path: dir.join(format!("mask-{}.mkv", self.serial)), directory: false };
                if key.occlusion {
                    report_detection(item, key.span, SubjectDetection::Detecting);
                }
                let report = make_matte_with_mode(root, input, from.secs(), through.secs(), &storage.path,
                    cancel, MatteMode { fast: false, occlusion: key.occlusion })?;
                ensure!(SourceVersion::read(key.source.path.clone())? == key.source, "source changed while Vision generated its matte");
                let first_time = Time::try_from_secs(report.first).context("invalid Vision matte timestamp")?;
                let first = index.map_or(0, |index| index.nearest(first_time));
                let video = VideoSource::open(&storage.path)?;
                ensure!(video.index.len() == report.frames, "Vision matte frame count changed during encoding");
                entry.insert_entry(Mask { video, _storage: storage, first, serial: self.serial,
                    last_used: self.tick, subject_frames: report.subject_frames })
            }
        };
        let result = entry.get_mut().pixels(ordinal, self.tick);
        // Only the failed source window is stale. Retry can request a fresh
        // mask without discarding other decoded masks.
        if entry.key().occlusion {
            if result.is_err() {
                entry.remove();
            } else {
                let mask = entry.get();
                report_detection(item, entry.key().span, SubjectDetection::Detected {
                    subject_frames: mask.subject_frames, frames: mask.video.index.len(),
                });
            }
        }
        result
    }
}

fn asset_window(at: Time, end: Time) -> ((Time, Time), Time) {
    let start = at.0.max(0).div_euclid(WINDOW) * WINDOW;
    let to = start.saturating_add(WINDOW).min(end.0.max(start.saturating_add(1)));
    ((Time(start), Time(to)), at)
}

fn valid_cache_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn decode_url_path(path: &str) -> Option<String> {
    let mut bytes = path.bytes();
    let mut decoded = Vec::with_capacity(path.len());
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            let hex = |b: u8| char::from(b).to_digit(16).map(|n| n as u8);
            hex(bytes.next()?)? * 16 + hex(bytes.next()?)?
        } else { byte });
    }
    String::from_utf8(decoded).ok()
}

fn bundle_cache_id(media: &str) -> Result<String> {
    use std::io::Write;
    use std::process::Stdio;
    // the reference editor hashes the media ID, not the file, when naming this directory.
    let mut child = Command::new("/usr/bin/shasum").args(["-a", "1"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().context("start the reference editor cache lookup")?;
    let written = child.stdin.take().context("open cache ID input")?.write_all(media.as_bytes());
    let result = child.wait_with_output()?;
    written?;
    ensure!(result.status.success(), "The reference editor cache ID lookup failed");
    let digest = std::str::from_utf8(&result.stdout)?.split_whitespace().next().context("missing the reference editor cache ID")?;
    ensure!(digest.len() == 40 && digest.bytes().all(|b| b.is_ascii_hexdigit()), "invalid the reference editor cache ID");
    Ok(digest.into())
}

fn encode_still(path: &Path, out: &Path, w: u32, h: u32) -> Result<()> {
    let command = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1"])
        .arg(out).output().context("stage still image for Vision")?;
    ensure!(command.status.success(), "stage still image for Vision: {}", String::from_utf8_lossy(&command.stderr));
    Ok(())
}

fn matte_level(v: u8) -> u16 {
    u16::from(v.saturating_sub(16).min(219))
}

fn scaled_levels(luma: &[u8], (mw, mh): (u32, u32), (w, h): (u32, u32)) -> impl Iterator<Item = f64> + '_ {
    let sample = move |x: usize, y: usize| f64::from(matte_level(luma[y * mw as usize + x]));
    let coord = |i: usize, from: u32, to: u32| {
        let at = ((i as f64 + 0.5) * f64::from(to) / f64::from(from) - 0.5).clamp(0.0, f64::from(to - 1));
        (at as usize, (at as usize + 1).min(to as usize - 1), at.fract())
    };
    (0..w as usize * h as usize).map(move |i| {
        let (x0, x1, dx) = coord(i % w as usize, w, mw);
        let (y0, y1, dy) = coord(i / w as usize, h, mh);
        let top = sample(x0, y0) * (1.0 - dx) + sample(x1, y0) * dx;
        let bottom = sample(x0, y1) * (1.0 - dx) + sample(x1, y1) * dx;
        top * (1.0 - dy) + bottom * dy
    })
}

pub(crate) fn mask_nv12(nv12: &[u8], w: u32, h: u32, mask: &MaskPixels, hlg: bool) -> Vec<u8> {
    let combine = |matte: &[u8], mw, mh| {
        if hlg {
            plastic_media::matte::hlg_nv12_with_matte(nv12, w, h, matte, mw, mh, false)
        } else {
            plastic_media::matte::nv12_with_matte(nv12, w, h, matte, mw, mh, false)
        }
    };
    let (mw, mh) = (mask.width, mask.height);
    if (w, h) == (mw, mh) {
        return combine(&mask.data, mw, mh);
    }
    let luma: Vec<_> = scaled_levels(&mask.data, (mw, mh), (w, h))
        .map(|level| level.round() as u8 + 16).collect();
    combine(&luma, w, h)
}

pub(crate) fn mask_rgba(rgba: &[u8], w: u32, h: u32, luma: &[u8], mw: u32, mh: u32) -> Vec<u8> {
    if (w, h) == (mw, mh) {
        return rgba.as_chunks::<4>().0.iter().zip(luma).flat_map(|(pixel, &alpha)| {
            pixel.map(|c| ((u16::from(c) * matte_level(alpha) + 109) / 219) as u8)
        }).collect();
    }
    rgba.as_chunks::<4>().0.iter().zip(scaled_levels(luma, (mw, mh), (w, h))).flat_map(|(pixel, level)| {
        let alpha = level / 219.0;
        pixel.map(|c| (f64::from(c) * alpha).round() as u8)
    }).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn scaling_a_still_matte_preserves_the_feathered_edge() {
        let white = [255; 3 * 4];
        let cutout = super::mask_rgba(&white, 3, 1, &[16, 235], 2, 1);
        assert_eq!(cutout, [0, 0, 0, 0, 128, 128, 128, 128, 255, 255, 255, 255]);
    }

    #[test]
    fn mask_nv12_tone_maps_hlg_reference_white() {
        let nv12 = [180, 180, 180, 180, 128, 128];
        let mask = super::MaskPixels {
            width: 2,
            height: 2,
            data: std::sync::Arc::new(vec![235, 16, 235, 16]),
            version: 0,
        };
        let hlg = super::mask_nv12(&nv12, 2, 2, &mask, true);
        let sdr = super::mask_nv12(&nv12, 2, 2, &mask, false);
        assert!(hlg[0].abs_diff(164) <= 3 && hlg[0] == hlg[1] && hlg[1] == hlg[2] && hlg[3] == 255, "{:?}", &hlg[..4]);
        assert_eq!(&hlg[4..8], &[0, 0, 0, 0]);
        assert!(sdr[0].abs_diff(191) <= 2 && sdr[3] == 255, "{:?}", &sdr[..4]);

        let scaled_mask = super::MaskPixels {
            width: 1,
            height: 1,
            data: std::sync::Arc::new(vec![235]),
            version: 1,
        };
        let scaled = super::mask_nv12(&nv12, 2, 2, &scaled_mask, true);
        assert!(scaled[0].abs_diff(164) <= 3 && scaled[3] == 255, "{:?}", &scaled[..4]);
    }

    #[test]
    fn asset_window_preserves_shifted_pts_and_window_boundaries() {
        let secs = |s: i64| super::Time(s * plastic_core::time::FLICKS_PER_SEC);
        let ms = super::Time::from_millis;

        let end_10 = super::Time(secs(10).0 + 1);
        assert_eq!(super::asset_window(ms(5_000), end_10), ((secs(0), secs(10)), ms(5_000)));
        assert_eq!(super::asset_window(ms(7_500), end_10), ((secs(0), secs(10)), ms(7_500)));
        assert_eq!(super::asset_window(secs(10), end_10), ((secs(10), end_10), secs(10)));

        let end_17 = super::Time(secs(17).0 + 1);
        assert_eq!(super::asset_window(secs(12), end_17), ((secs(10), end_17), secs(12)));
        assert_eq!(super::asset_window(ms(15_500), end_17), ((secs(10), end_17), ms(15_500)));

        let end_2 = super::Time(secs(2).0 + 1);
        assert_eq!(super::asset_window(ms(-250), end_2), ((secs(0), end_2), ms(-250)));
    }

    #[test]
    fn park_idle_and_park_all_stop_inactive_mask_decoders() -> super::Result<()> {
        let dir = super::unique_sibling(&std::env::temp_dir().join("plastic-matte-park"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = super::TemporaryPath { path: dir.clone(), directory: true };
        let make_video = |name: &str| -> super::Result<super::PathBuf> {
            let path = dir.join(name);
            let status = super::Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=white:s=16x16:r=10:d=0.2", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
                .arg(&path)
                .status()?;
            anyhow::ensure!(status.success(), "ffmpeg failed for {name}");
            Ok(path)
        };
        let a = make_video("a.mp4")?;
        let b = make_video("b.mp4")?;
        let key_for = |path: &super::Path, end_ms: i64| -> super::Result<super::MaskKey> {
            Ok(super::MaskKey {
                source: super::SourceVersion::read(path.to_owned())?,
                in_point: super::Time::ZERO,
                span: (super::Time::ZERO, super::Time::from_millis(end_ms)),
                still_size: None,
                settings: String::new(),
                occlusion: false,
            })
        };
        let key_a = key_for(&a, 100)?;
        let key_b = key_for(&b, 200)?;
        let mut cache = super::Cache { tick: 2, ..Default::default() };
        assert_eq!(cache.tick(), 2);
        let mut video_a = super::VideoSource::open(&a)?;
        let mut video_b = super::VideoSource::open(&b)?;
        video_a.frame(0)?;
        video_b.frame(0)?;
        assert_eq!((video_a.restarts, video_b.restarts), (1, 1));
        cache.masks.insert(key_a.clone(), super::Mask {
            video: video_a, _storage: super::TemporaryPath { path: a, directory: false },
            first: 0, serial: 1, last_used: 1, subject_frames: None,
        });
        cache.masks.insert(key_b.clone(), super::Mask {
            video: video_b, _storage: super::TemporaryPath { path: b, directory: false },
            first: 0, serial: 2, last_used: 2, subject_frames: None,
        });

        cache.park_idle(2);
        cache.masks.get_mut(&key_a).unwrap().video.frame(0)?;
        cache.masks.get_mut(&key_b).unwrap().video.frame(0)?;
        assert_eq!(cache.masks[&key_a].video.restarts, 2, "mask older than keep_from must be parked");
        assert_eq!(cache.masks[&key_b].video.restarts, 1, "active mask at keep_from must stay warm");

        cache.park_all();
        cache.masks.get_mut(&key_a).unwrap().video.frame(0)?;
        cache.masks.get_mut(&key_b).unwrap().video.frame(0)?;
        assert_eq!(cache.masks[&key_a].video.restarts, 3);
        assert_eq!(cache.masks[&key_b].video.restarts, 2);
        Ok(())
    }
}

//! Preview-only video proxies. Project media paths still identify the original files.

use crate::probe::{PtsIndex, pts_index, pts_index_with_color_space};
use anyhow::{Context, Result, bail, ensure};
use plastic_core::model::{MediaKind, Project};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ProxyStatus {
    NotVideo,
    MissingSource,
    None,
    Stale,
    Ready { path: PathBuf, resolution: u32 },
}

pub(crate) fn cache_root(dir: &Path) -> Result<PathBuf> {
    let bundle = dir.canonicalize()?;
    let mut name = bundle
        .file_name()
        .context("proxy project must name a bundle")?
        .to_os_string();
    name.push("-proxies");
    Ok(bundle.with_file_name(name))
}

fn media_dir(root: &Path, id: &str) -> PathBuf {
    root.join(shard(id).as_str())
}

fn shard(id: &str) -> String {
    blake3::hash(id.as_bytes()).to_hex().to_string()
}

pub(crate) fn fingerprint(source: &Path) -> Result<String> {
    let path = source.canonicalize()?;
    let metadata = path.metadata()?;
    ensure!(metadata.is_file(), "proxy source is not a file");
    let mut key = blake3::Hasher::new();
    key.update(path.as_os_str().as_encoded_bytes());
    // No device number: macOS can renumber an APFS volume across a reboot, which orphaned every proxy.
    key.update(&metadata.ino().to_le_bytes());
    key.update(&metadata.ctime().to_le_bytes());
    key.update(&metadata.ctime_nsec().to_le_bytes());
    key.update(&metadata.len().to_le_bytes());
    let modified = metadata.modified()?;
    let (sign, elapsed) = match modified.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => (1, elapsed),
        Err(e) => (0, e.duration()),
    };
    key.update(&[sign]);
    key.update(&elapsed.as_nanos().to_le_bytes());
    Ok(key.finalize().to_hex().to_string())
}

fn check_dir(path: &Path, create: bool) -> Result<bool> {
    if create {
        match fs::create_dir(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("create {}", path.display())),
        }
    }
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => bail!("{} is not a regular directory", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn candidate(dir: &Path, key: &str, resolution: u32, fps: Option<u32>) -> PathBuf {
    let rate = fps.map_or_else(String::new, |fps| format!("-fps{fps}"));
    dir.join(format!("v3-{key}-{resolution}{rate}.mov"))
}

fn proxy_name(name: &str) -> Option<(&str, u32)> {
    let (version, name) = name.split_once('-')?;
    if !matches!(version, "v1" | "v2" | "v3") { return None; }
    let (key, spec) = name.strip_suffix(".mov")?.split_once('-')?;
    if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let resolution = match spec.split_once("-fps") {
        Some((res, fps)) if fps.parse::<u32>().is_ok_and(|fps| (1..=240).contains(&fps)) => res,
        Some(_) => return None,
        None => spec,
    };
    match resolution { "720" => Some((key, 720)), "1080" => Some((key, 1080)), _ => None }
}

fn present(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
}

fn proxy_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let valid = name.to_str().and_then(proxy_name).is_some();
        if valid && entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    Ok(files)
}

fn remove_abandoned_partials(cache: &Path) -> Result<usize> {
    let mut removed = 0;
    for entry in fs::read_dir(cache)? {
        let entry = entry?;
        let name = entry.file_name();
        let is_partial = name
            .to_str()
            .and_then(|name| name.strip_prefix('.')?.strip_suffix(".partial.mov"))
            .and_then(|name| name.split_once('-'))
            .is_some_and(|(pid, nonce)| pid.parse::<u32>().is_ok() && nonce.parse::<u64>().is_ok());
        if is_partial && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn proxy_status(project: &Project, dir: &Path, id: &str) -> Result<ProxyStatus> {
    let media = project
        .media
        .get(id)
        .with_context(|| format!("unknown media id {id}"))?;
    if !matches!(media.kind, MediaKind::Video { .. }) {
        return Ok(ProxyStatus::NotVideo);
    }
    let source = project.media_path(dir, id).context("missing media path")?;
    let key = match fingerprint(&source) {
        Ok(key) => key,
        Err(_) if !source.is_file() => return Ok(ProxyStatus::MissingSource),
        Err(e) => return Err(e),
    };
    let root = cache_root(dir)?;
    let cache = media_dir(&root, id);
    if !check_dir(&root, false)? || !check_dir(&cache, false)? {
        return Ok(ProxyStatus::None);
    }
    let files = proxy_files(&cache)?;
    for path in &files {
        if let Some((source, resolution)) = path.file_name().and_then(|name| name.to_str()).and_then(proxy_name)
            && source == key && present(path) {
            return Ok(ProxyStatus::Ready { path: path.clone(), resolution });
        }
    }
    Ok(if files.is_empty() {
        ProxyStatus::None
    } else {
        ProxyStatus::Stale
    })
}

/// The preview decoder may use this video. The export and audio paths must use the original.
pub fn preview_path(project: &Project, dir: &Path, media: &str) -> Option<PathBuf> {
    match proxy_status(project, dir, media).ok()? {
        ProxyStatus::Ready { path, .. } => Some(path),
        _ => None,
    }
}

fn lock_cache(dir: &Path, id: &str) -> Result<(PathBuf, File)> {
    let root = cache_root(dir)?;
    check_dir(&root, true)?;
    let cache = media_dir(&root, id);
    check_dir(&cache, true)?;
    let lock = lock_shard(&cache)?;
    Ok((cache, lock))
}

fn lock_shard(cache: &Path) -> Result<File> {
    let path = cache.join(".lock");
    // Never truncate or write bytes to the lock file.
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    lock.lock()?;
    Ok(lock)
}

struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn build(
    project: &Project,
    dir: &Path,
    id: &str,
    resolution: u32,
    force: bool,
) -> Result<ProxyStatus> {
    build_with_fps(project, dir, id, resolution, None, force)
}

pub fn build_with_fps(
    project: &Project,
    dir: &Path,
    id: &str,
    resolution: u32,
    fps: Option<u32>,
    force: bool,
) -> Result<ProxyStatus> {
    build_or_reuse(project, dir, id, resolution, fps, force, |_| Ok(false))
}

pub fn needs_proxy(source: &Path, resolution: u32, fps: Option<u32>) -> Result<bool> {
    let video = crate::probe::probe(source)?.video.context("source has no video")?;
    if !matches!(video.codec.as_str(), "h264" | "hevc")
        || video.width.max(video.height) > resolution * 16 / 9
        || video.width.min(video.height) > resolution
    {
        return Ok(true);
    }
    if let Some(fps) = fps {
        let clock = pts_index(source)?;
        if cap_spacing(&clock, fps).is_some() {
            return Ok(true);
        }
    }
    // Sample packet timestamps only, like the reference editor's first-30-second probe.
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "V:0", "-read_intervals", "%+30",
            "-show_entries", "stream=pix_fmt,bit_rate:format=bit_rate:packet=pts_time,flags", "-of", "json", "-i"])
        .arg(source).stdin(Stdio::null()).output().context("check video playback compatibility")?;
    ensure!(output.status.success(), "check video playback compatibility: {}", String::from_utf8_lossy(&output.stderr));
    let details: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let stream = &details["streams"][0];
    let bit_rate = details["format"]["bit_rate"].as_str().or_else(|| stream["bit_rate"].as_str());
    if stream["pix_fmt"].as_str().is_some_and(|p| !matches!(p, "yuv420p" | "yuvj420p" | "nv12"))
        || bit_rate.and_then(|r| r.parse::<u64>().ok()).is_some_and(|r| r > 60_000_000)
    {
        return Ok(true);
    }
    let mut prior = None;
    let mut last = 0.0_f64;
    let mut max_gap = 0.0_f64;
    for packet in details["packets"].as_array().into_iter().flatten() {
        let Some(at) = packet["pts_time"].as_str().and_then(|x| x.parse::<f64>().ok()) else { continue };
        last = last.max(at);
        if packet["flags"].as_str().is_some_and(|flags| flags.contains('K'))
            && let Some(previous) = prior.replace(at)
        {
            max_gap = max_gap.max(at - previous);
        }
    }
    if let Some(prior) = prior {
        max_gap = max_gap.max(last - prior);
    }
    Ok(gop_too_long((max_gap * 1000.0).round() / 1000.0, video.avg_fps, video.width, video.height))
}

/// Seeking decodes up to one GOP, so the cost scales with pixels: 60 frames at 1080p is the limit.
fn gop_too_long(gap_secs: f64, fps: f64, width: u32, height: u32) -> bool {
    gap_secs * fps * f64::from(width) * f64::from(height) > 60.0 * 1920.0 * 1080.0
}

fn cap_spacing(clock: &PtsIndex, fps: u32) -> Option<i64> {
    let (num, den) = clock.time_base;
    // Allow timestamps quantized to the source time base (e.g. 41/42 ms at 24 fps).
    let spacing = (i64::from(den) / (i64::from(num) * i64::from(fps))).max(1);
    clock.pts.windows(2).any(|p| p[1].saturating_sub(p[0]) < spacing).then_some(spacing)
}

/// Find a reusable proxy at this exact profile. The caller must establish
/// that the imported sources have the same content before cloning it.
pub fn reusable_proxy(project: &Project, dir: &Path, id: &str, resolution: u32, fps: Option<u32>) -> Option<PathBuf> {
    let source = project.media_path(dir, id)?;
    let key = fingerprint(&source).ok()?;
    let root = cache_root(dir).ok()?;
    let cache = media_dir(&root, id);
    if !check_dir(&root, false).ok()? || !check_dir(&cache, false).ok()? {
        return None;
    }
    let path = candidate(&cache, &key, resolution, fps);
    present(&path).then_some(path)
}

pub fn build_or_reuse(
    project: &Project, dir: &Path, id: &str, resolution: u32, fps: Option<u32>, force: bool,
    reuse: impl FnOnce(&Path) -> Result<bool>,
) -> Result<ProxyStatus> {
    ensure!(
        matches!(resolution, 720 | 1080),
        "proxy resolution must be 720 or 1080"
    );
    ensure!(fps.is_none_or(|fps| (1..=240).contains(&fps)), "proxy fps must be from 1 through 240");
    let media = project
        .media
        .get(id)
        .with_context(|| format!("unknown media id {id}"))?;
    ensure!(
        matches!(media.kind, MediaKind::Video { .. }),
        "only video media can have a proxy"
    );
    let source = project
        .media_path(dir, id)
        .context("missing media path")?
        .canonicalize()?;
    let (cache, _lock) = lock_cache(dir, id)?;
    remove_abandoned_partials(&cache)?;
    let key = fingerprint(&source)?;
    let target = candidate(&cache, &key, resolution, fps);
    if !force && present(&target) {
        return Ok(ProxyStatus::Ready {
            path: target,
            resolution,
        });
    }
    if !force && reuse(&target)? {
        ensure!(fingerprint(&source)? == key, "source changed while reusing its proxy");
        remove_superseded(&cache, &target)?;
        return Ok(ProxyStatus::Ready { path: target, resolution });
    }
    let (original, color_space) = pts_index_with_color_space(&source).context("index original video")?;
    let timescale = original.time_base.1.to_string();
    let long = resolution * 16 / 9;
    let mut dim = format!("scale=w='if(gte(iw,ih),max(2,trunc(min(iw,{long})/2)*2),-2)':h='if(gte(iw,ih),-2,max(2,trunc(min(ih,{long})/2)*2))':reset_sar=1");
    let capped = fps.and_then(|fps| cap_spacing(&original, fps)).map(|spacing| {
        dim = format!("select='isnan(prev_selected_pts)+gte(pts-prev_selected_pts,{spacing})',{dim}");
        let mut kept = Vec::new();
        for &pts in &original.pts {
            if kept.last().is_none_or(|&last| pts.saturating_sub(last) >= spacing) {
                kept.push(pts);
            }
        }
        kept
    });
    if interlaced(&source)? {
        dim = format!("{DEINTERLACE},{dim}");
    }
    // Hold the final kept frame through any dropped tail without generating a duplicate frame.
    let dropped_tail = capped.as_ref().and_then(|kept| {
        let last_source = *original.pts.last()?;
        let tail = last_source - kept.last()?;
        (tail > 0).then_some((kept.len() - 1, last_source, tail))
    });
    let partial = partial(&cache)?;
    let command = |hardware| {
        // FFmpeg reads untagged YUV as Rec.601, but VideoToolbox otherwise writes a Rec.709 tag.
        let filter = if hardware && color_space.is_none() {
            format!("{dim}:out_color_matrix=smpte170m")
        } else {
            dim.clone()
        };
        let mut command = Command::new("ffmpeg");
        command
            .args(["-nostdin", "-v", "error", "-copyts", "-i"])
            .arg(&source)
            .args([
                "-map", "0:v:0", "-an", "-sn", "-dn", "-vf", &filter,
                "-fps_mode", "passthrough", "-enc_time_base", "demux",
                "-video_track_timescale", &timescale, "-avoid_negative_ts", "disabled", "-map_metadata", "-1",
            ]);
        if let Some((last, last_source, tail)) = dropped_tail {
            // VideoToolbox can emit a zero packet duration. Supply the source's
            // final sample duration instead of relying on the encoder to carry it.
            let base = if hardware {
                source_packet_duration(&source, last_source)?.to_string()
            } else {
                "DURATION".into()
            };
            let adjustment = format!("setts=duration='if(eq(N,{last}),{base}+{tail},DURATION)'");
            command.args(["-bsf:v", &adjustment]);
        }
        command.stdin(Stdio::null());
        Ok(command)
    };
    crate::encode::prores_proxy_file(&partial.0, command, |path| {
        let proxy = pts_index(path).context("index proxy video")?;
        verify_clock(original.time_base, capped.as_deref().unwrap_or(&original.pts), &proxy)
    }).context("build proxy")?;
    ensure!(
        fingerprint(&source)? == key,
        "source changed while its proxy was built; retry"
    );
    File::open(&partial.0)?.sync_all()?;
    fs::rename(&partial.0, &target)?;
    remove_superseded(&cache, &target)?;
    Ok(ProxyStatus::Ready {
        path: target,
        resolution,
    })
}

fn partial(cache: &Path) -> Result<Partial> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let path = cache.join(format!(
            ".{}-{}.partial.mov",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(Partial(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
}

/// One frame out per frame in, so the conform keeps the source clock.
const DEINTERLACE: &str = "bwdif=send_frame";

/// True when ffprobe reports interlaced fields on the first video stream.
pub fn interlaced(source: &Path) -> Result<bool> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=field_order", "-of", "default=nw=1:nk=1"])
        .arg(source).stdin(Stdio::null()).output().context("probe field order")?;
    ensure!(out.status.success(), "probe field order: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(matches!(String::from_utf8_lossy(&out.stdout).trim(), "tt" | "bb" | "tb" | "bt"))
}

fn conform_file(cache: &Path, key: &str) -> PathBuf {
    cache.join(format!("conform-v1-{key}.mov"))
}

/// The deinterlaced conform of a video when one matches the source as it is now.
/// Export and preview decode it in place of the original; audio still reads the original.
pub fn conform_path(project: &Project, dir: &Path, id: &str) -> Option<PathBuf> {
    let source = project.media_path(dir, id)?;
    let key = fingerprint(&source).ok()?;
    let path = conform_file(&media_dir(&cache_root(dir).ok()?, id), &key);
    present(&path).then_some(path)
}

/// Builds the `bwdif` conform of an interlaced video at full size. None for a progressive source.
pub fn build_conform(project: &Project, dir: &Path, id: &str, force: bool) -> Result<Option<PathBuf>> {
    let media = project.media.get(id).with_context(|| format!("unknown media id {id}"))?;
    ensure!(matches!(media.kind, MediaKind::Video { .. }), "only video media can have a conform");
    let source = project.media_path(dir, id).context("missing media path")?.canonicalize()?;
    if !interlaced(&source)? {
        return Ok(None);
    }
    let (cache, _lock) = lock_cache(dir, id)?;
    remove_abandoned_partials(&cache)?;
    let key = fingerprint(&source)?;
    let target = conform_file(&cache, &key);
    if !force && present(&target) {
        return Ok(Some(target));
    }
    let (original, color_space) = pts_index_with_color_space(&source).context("index original video")?;
    let timescale = original.time_base.1.to_string();
    let partial = partial(&cache)?;
    // ponytail: ProRes Proxy profile, shared with proxies; give the conform its own higher profile if its quality shows in exports.
    crate::encode::prores_proxy_file(&partial.0, |hardware| {
        let filter = if hardware && color_space.is_none() {
            format!("{DEINTERLACE},scale=out_color_matrix=smpte170m")
        } else {
            DEINTERLACE.to_string()
        };
        let mut command = Command::new("ffmpeg");
        command.args(["-nostdin", "-v", "error", "-copyts", "-i"]).arg(&source).args([
            "-map", "0:v:0", "-an", "-sn", "-dn", "-vf", &filter,
            "-fps_mode", "passthrough", "-enc_time_base", "demux",
            "-video_track_timescale", &timescale, "-avoid_negative_ts", "disabled", "-map_metadata", "-1",
        ]).stdin(Stdio::null());
        Ok(command)
    }, |path| verify_clock(original.time_base, &original.pts, &pts_index(path).context("index conform video")?))
        .context("build deinterlaced conform")?;
    ensure!(fingerprint(&source)? == key, "source changed while its conform was built; retry");
    File::open(&partial.0)?.sync_all()?;
    fs::rename(&partial.0, &target)?;
    for entry in fs::read_dir(&cache)? {
        let path = entry?.path();
        let old = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("conform-v1-"));
        if old && path != target {
            fs::remove_file(path)?;
        }
    }
    Ok(Some(target))
}

fn source_packet_duration(source: &Path, pts: i64) -> Result<i64> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts,duration,flags", "-of", "json", "-i"])
        .arg(source).stdin(Stdio::null()).output().context("probe final source packet")?;
    ensure!(out.status.success(), "probe final source packet: {}", String::from_utf8_lossy(&out.stderr).trim());
    let details: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    details["packets"].as_array().into_iter().flatten()
        .find(|p| p["pts"].as_i64() == Some(pts) && !p["flags"].as_str().is_some_and(|f| f.contains('D')))
        .and_then(|p| p["duration"].as_i64())
        .filter(|&d| d > 0)
        .context("final source packet has no known duration")
}

fn remove_superseded(cache: &Path, target: &Path) -> Result<()> {
    for old in proxy_files(cache)? {
        if old != target {
            fs::remove_file(old)?;
        }
    }
    Ok(())
}

fn verify_clock(time_base: (u32, u32), original: &[i64], proxy: &PtsIndex) -> Result<()> {
    ensure!(
        original.len() == proxy.len(),
        "proxy changed the video frame count"
    );
    ensure!(
        proxy.keyframes.len() == proxy.len(),
        "proxy is not all-intra"
    );
    let (a_num, a_den) = time_base;
    let (b_num, b_den) = proxy.time_base;
    for (idx, (&a, &b)) in original.iter().zip(&proxy.pts).enumerate() {
        ensure!(
            i128::from(a) * i128::from(a_num) * i128::from(b_den)
                == i128::from(b) * i128::from(b_num) * i128::from(a_den),
            "proxy changed the original timestamp at frame {idx}"
        );
    }
    Ok(())
}

pub fn remove(project: &Project, dir: &Path, id: &str) -> Result<usize> {
    ensure!(project.media.contains_key(id), "unknown media id {id}");
    let root = cache_root(dir)?;
    if !check_dir(&root, false)? || !check_dir(&media_dir(&root, id), false)? {
        return Ok(0);
    }
    let (cache, _lock) = lock_cache(dir, id)?;
    let partials = remove_abandoned_partials(&cache)?;
    let files = proxy_files(&cache)?;
    for path in &files {
        fs::remove_file(path)?;
    }
    Ok(files.len() + partials)
}

/// Removes only recognized proxy files whose source is no longer current.
pub fn prune(project: &Project, dir: &Path) -> Result<usize> {
    let root = cache_root(dir)?;
    if !check_dir(&root, false)? {
        return Ok(0);
    }
    let ids: std::collections::HashMap<_, _> =
        project.media.keys().map(|id| (shard(id), id)).collect();
    let mut removed = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.len() != 64
            || !name.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !entry.file_type()?.is_dir()
        {
            continue;
        }
        let cache = entry.path();
        let _lock = lock_shard(&cache)?;
        removed += remove_abandoned_partials(&cache)?;
        let current = if let Some(id) = ids.get(name) {
            match proxy_status(project, dir, id)? {
                ProxyStatus::Ready { path, .. } => Some(path),
                _ => None,
            }
        } else {
            None
        };
        for path in proxy_files(&cache)? {
            if current.as_ref() != Some(&path) {
                fs::remove_file(path)?;
                removed += 1;
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_clock_allows_different_timebases_but_not_different_frames() {
        let a = PtsIndex {
            time_base: (1, 600),
            pts: vec![30, 40, 75],
            keyframes: vec![0],
        };
        let mut b = PtsIndex {
            time_base: (1, 1800),
            pts: vec![90, 120, 225],
            keyframes: vec![0, 1, 2],
        };
        verify_clock(a.time_base, &a.pts, &b).unwrap();
        b.pts[0] = 89;
        assert!(
            verify_clock(a.time_base, &a.pts, &b)
                .unwrap_err()
                .to_string()
                .contains("frame 0")
        );
        b.pts[0] = 90;
        b.keyframes.pop();
        assert!(
            verify_clock(a.time_base, &a.pts, &b)
                .unwrap_err()
                .to_string()
                .contains("all-intra")
        );
    }

    #[test]
    fn gop_limit_scales_with_frame_size() {
        assert!(!gop_too_long(2.0, 30.0, 1920, 1080), "60 frames at 1080p is still allowed");
        assert!(gop_too_long(2.1, 30.0, 1920, 1080));
        assert!(!gop_too_long(5.0, 30.0, 640, 360), "a 640x360 GOP 5 s apart seeks cheaply");
        assert!(gop_too_long(5.0, 30.0, 3840, 2160));
    }
}

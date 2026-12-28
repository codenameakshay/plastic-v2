use anyhow::{Context, Result, bail};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

#[derive(Clone)]
pub struct Probe {
    pub kind: ProbeKind,
    pub duration: f64,
    /// The first video stream, which can be cover art in an audio file.
    pub video: Option<VideoInfo>,
    pub audio: Option<AudioInfo>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeKind {
    Video,
    Image,
    Audio,
    Unknown,
}

#[derive(Clone)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub codec: String,
    pub time_base: (u32, u32),
    pub avg_fps: f64,
    /// ffprobe `color_transfer`, e.g. `arib-std-b67` for HLG (iPhone HDR video).
    pub transfer: Option<String>,
    pub primaries: Option<String>,
    pub color_space: Option<String>,
}

impl VideoInfo {
    pub fn is_hlg(&self) -> bool {
        self.transfer.as_deref() == Some("arib-std-b67")
            && matches!(self.primaries.as_deref(), None | Some("bt2020" | "unknown"))
            && matches!(self.color_space.as_deref(), None | Some("bt2020nc" | "unknown"))
    }
}

#[derive(Clone)]
pub struct AudioInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub codec: String,
    pub start_time: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PtsIndex {
    pub time_base: (u32, u32),
    pub pts: Vec<i64>,
    pub keyframes: Vec<usize>,
}

#[cfg(test)]
pub(crate) fn fixture_media_dir() -> PathBuf {
    std::env::var_os("PLASTIC_FIXTURE_MEDIA").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.local/fixtures/subagents setup"))
    })
}

#[derive(Hash, PartialEq, Eq)]
struct ProbeCacheKey {
    path: PathBuf,
    len: u64,
    mtime_nanos: u128,
    ino: u64,
}

fn probe_cache_key(path: &Path) -> Option<ProbeCacheKey> {
    let canonical = std::fs::canonicalize(path).ok()?;
    let meta = std::fs::metadata(&canonical).ok()?;
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    #[cfg(unix)]
    let ino = {
        use std::os::unix::fs::MetadataExt as _;
        meta.ino()
    };
    #[cfg(not(unix))]
    let ino = 0;
    Some(ProbeCacheKey {
        path: canonical,
        len: meta.len(),
        mtime_nanos,
        ino,
    })
}

/// Containers that hold their own data. Playlists and scripts (hls, concat, dash…) are left out:
/// they name other files, and ffmpeg would open those too.
const SELF_CONTAINED: &str = "mov,matroska,wav,w64,mp3,flac,ogg,aac,aiff,caf,avi,asf,flv,mpegts,mpeg,image2,\
png_pipe,jpeg_pipe,webp_pipe,gif,gif_pipe,tiff_pipe,bmp_pipe";

/// Probes a file that someone else chose. Use it before anything else opens the file.
pub fn probe_untrusted(path: &Path) -> Result<Probe> {
    let json = run_ffprobe(
        &[
            "-format_whitelist",
            SELF_CONTAINED,
            "-protocol_whitelist",
            "file",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ],
        path,
    )?;
    let probe = parse_probe_json(&json)?;
    match probe.kind {
        ProbeKind::Image | ProbeKind::Video => {
            anyhow::ensure!(
                probe.video.as_ref().is_some_and(|v| v.width > 0 && v.height > 0),
                "unreadable or invalid visual media file"
            );
        }
        ProbeKind::Audio => {
            anyhow::ensure!(
                probe.audio.as_ref().is_some_and(|a| a.sample_rate > 0 && a.channels > 0),
                "unreadable or invalid audio file"
            );
        }
        ProbeKind::Unknown => {}
    }
    Ok(probe)
}

pub fn probe(path: &Path) -> Result<Probe> {
    static CACHE: OnceLock<Mutex<HashMap<ProbeCacheKey, Probe>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = probe_cache_key(path);
    if let Some(ref k) = key
        && let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(k).cloned()
    {
        return Ok(hit);
    }
    let result = probe_uncached(path)?;
    if let Some(k) = key {
        let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= 1024 {
            map.clear();
        }
        map.insert(k, result.clone());
    }
    Ok(result)
}

fn probe_uncached(path: &Path) -> Result<Probe> {
    let json = run_ffprobe(&["-show_streams", "-show_format", "-of", "json"], path)?;
    parse_probe_json(&json)
}

fn parse_probe_json(json: &Value) -> Result<Probe> {

    let streams = json["streams"]
        .as_array()
        .context("ffprobe output has no streams")?;
    let video_stream = streams.iter().find(|s| s["codec_type"] == "video");
    let audio_stream = streams.iter().find(|s| s["codec_type"] == "audio");
    let has_motion_video = streams
        .iter()
        .any(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let image_format = json["format"]["format_name"]
        .as_str()
        .unwrap_or_default()
        .split(',')
        .any(|format| {
            matches!(format, "image2" | "apng" | "gif" | "heif") || format.ends_with("_pipe")
        });
    let kind = match (video_stream.is_some(), audio_stream.is_some()) {
        (true, _) if image_format => ProbeKind::Image,
        (true, _) if has_motion_video => ProbeKind::Video,
        (_, true) => ProbeKind::Audio,
        (true, false) => ProbeKind::Image,
        (false, false) => ProbeKind::Unknown,
    };

    // Still images have no container duration; report 0.
    let duration = match json["format"]["duration"].as_str() {
        Some(d) => d.parse::<f64>().context("parsing format duration")?,
        None => 0.0,
    };

    let video = match video_stream {
        Some(s) => {
            let mut width = s["width"].as_u64().context("video width")? as u32;
            let mut height = s["height"].as_u64().context("video height")? as u32;
            // ffmpeg autorotates decoded frames, so report display (not coded) dimensions.
            let rotation = s["side_data_list"]
                .as_array()
                .and_then(|data| data.iter().find_map(|d| d["rotation"].as_f64()))
                .or_else(|| s["tags"]["rotate"].as_str().and_then(|r| r.parse().ok()))
                .unwrap_or(0.0);
            if (rotation.rem_euclid(180.0) - 90.0).abs() < 1.0 {
                std::mem::swap(&mut width, &mut height);
            }
            Some(VideoInfo {
                width,
                height,
                codec: s["codec_name"]
                    .as_str()
                    .context("video codec_name")?
                    .to_string(),
                time_base: parse_ratio(s["time_base"].as_str().context("video time_base")?)?,
                avg_fps: {
                    let (num, den) = parse_ratio(
                        s["avg_frame_rate"]
                            .as_str()
                            .context("video avg_frame_rate")?,
                    )?;
                    if den == 0 {
                        0.0
                    } else {
                        num as f64 / den as f64
                    }
                },
                transfer: s["color_transfer"].as_str().map(str::to_string),
                primaries: s["color_primaries"].as_str().map(str::to_string),
                color_space: s["color_space"].as_str().map(str::to_string),
            })
        }
        None => None,
    };

    let audio = match audio_stream {
        Some(s) => Some(AudioInfo {
            sample_rate: s["sample_rate"]
                .as_str()
                .context("audio sample_rate")?
                .parse::<u32>()
                .context("parsing audio sample_rate")?,
            channels: s["channels"].as_u64().context("audio channels")? as u16,
            codec: s["codec_name"]
                .as_str()
                .context("audio codec_name")?
                .to_string(),
            start_time: match s["start_time"].as_str() {
                Some(t) => t.parse::<f64>().context("parsing audio start_time")?,
                None => 0.0,
            },
        }),
        None => None,
    };

    Ok(Probe {
        kind,
        duration,
        video,
        audio,
    })
}

pub fn pts_index(path: &Path) -> Result<PtsIndex> {
    pts_index_with_color_space(path).map(|(index, _)| index)
}

pub(crate) fn pts_index_with_color_space(path: &Path) -> Result<(PtsIndex, Option<String>)> {
    let output = run_ffprobe_text(
        &[
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=time_base,color_space:packet=pts,flags",
            "-of",
            "compact=p=1:nk=0",
        ],
        path,
    )?;
    parse_pts_index_compact(&output, path)
}

pub(crate) fn pts_index_window(path: &Path, at: Time, avg_fps: f64) -> Result<PtsIndex> {
    const WINDOW_SECONDS: f64 = 45.0;
    const MIN_PACKETS: usize = 240;
    const MAX_PACKETS: usize = 20_000;
    anyhow::ensure!(avg_fps.is_finite() && avg_fps > 0.0, "cannot bound a video index without a frame rate");
    let limit = (avg_fps * WINDOW_SECONDS).ceil().clamp(MIN_PACKETS as f64, MAX_PACKETS as f64) as usize;
    let start = (at.secs() - 2.0).max(0.0);
    let interval = format!("{start:.6}%+#{limit}");
    let output = run_ffprobe_text(
        &[
            "-read_intervals",
            &interval,
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=time_base,color_space:packet=pts,flags",
            "-of",
            "compact=p=1:nk=0",
        ],
        path,
    )?;
    let mut compact = parse_compact_packets(&output, path)?;
    let first_key = compact.packets.iter().find_map(|&(pts, key)| key.then_some(pts))
        .context("bounded video index has no keyframe")?;
    compact.packets.retain(|&(pts, _)| pts >= first_key);
    let playback_end = Time(at.0.saturating_add(Time::from_millis(10_000).0));
    let complete_gops = compact.packets.iter().filter_map(|&(pts, key)| key.then_some(pts))
        .filter(|&pts| Time::of_pts(pts, compact.time_base.0, compact.time_base.1) >= playback_end)
        .take(2)
        .count();
    anyhow::ensure!(complete_gops == 2,
        "bounded video index has no complete GOP after the requested playback range");
    let mut index = index_from_packets(compact.time_base, compact.packets, path)?;
    // The probe stops in decode order, not presentation order. Expose only complete GOPs.
    let last_complete = index.keyframes[index.keyframes.len() - 2];
    let last_pts = index.pts[last_complete];
    index.pts.truncate(index.pts.partition_point(|&pts| pts <= last_pts));
    index.keyframes.pop();
    let nearest = index.nearest(at);
    anyhow::ensure!(nearest > 0 && nearest + 1 < index.len(), "bounded video index does not bracket requested time");
    Ok(index)
}

pub(crate) fn pts_index_preview(path: &Path, at: Time, avg_fps: f64) -> Result<(PtsIndex, bool)> {
    let home = std::env::var("HOME").context("HOME is not set")?;
    pts_index_preview_in(path, at, avg_fps, &PathBuf::from(home).join("Library/Caches/plastic/index"))
}

fn pts_index_preview_in(path: &Path, at: Time, avg_fps: f64, dir: &Path) -> Result<(PtsIndex, bool)> {
    let cache = index_cache_path(path, dir)?;
    if let Ok(bytes) = std::fs::read(cache)
        && let Ok(index) = serde_json::from_slice::<PtsIndex>(&bytes)
        && index.is_valid()
    {
        return Ok((index, false));
    }
    match pts_index_window(path, at, avg_fps) {
        Ok(index) => Ok((index, true)),
        Err(_) => Ok((pts_index_cached_in(path, dir)?, false)),
    }
}

struct CompactPackets {
    time_base: (u32, u32),
    color_space: Option<String>,
    packets: Vec<(i64, bool)>,
}

fn parse_pts_index_compact(output: &str, path: &Path) -> Result<(PtsIndex, Option<String>)> {
    let compact = parse_compact_packets(output, path)?;
    let index = index_from_packets(compact.time_base, compact.packets, path)?;
    Ok((index, compact.color_space))
}

fn parse_compact_packets(output: &str, path: &Path) -> Result<CompactPackets> {
    let mut time_base = None;
    let mut color_space = None;
    let mut packets = Vec::new();
    for line in output.lines() {
        let Some((record, fields)) = line.split_once('|') else { continue };
        match record {
            "stream" if time_base.is_none() => {
                for (key, value) in fields.split('|').filter_map(|field| field.split_once('=')) {
                    match key {
                        "time_base" => time_base = Some(parse_ratio(value)?),
                        "color_space" => color_space = Some(value.to_owned()),
                        _ => {}
                    }
                }
            }
            "packet" => {
                let mut pts = None;
                let mut flags = "";
                for (key, value) in fields.split('|').filter_map(|field| field.split_once('=')) {
                    match key {
                        "pts" => pts = value.parse::<i64>().ok(),
                        "flags" => flags = value,
                        _ => {}
                    }
                }
                // An edit list (e.g. a stream-copied trim) marks pre-roll packets D: decoders never output them.
                if let Some(pts) = pts.filter(|_| !flags.contains('D')) {
                    packets.push((pts, flags.contains('K')));
                }
            }
            // ffprobe can emit stream_group records before the selected stream.
            _ => {}
        }
    }
    let time_base = time_base.context("ffprobe compact output has no video stream time_base")?;
    if time_base.0 == 0 || time_base.1 == 0 {
        bail!("invalid video time_base {}/{}", time_base.0, time_base.1);
    }
    let color_space = color_space.filter(|space| space != "unknown");
    if packets.is_empty() {
        bail!("no video packets in {}", path.display());
    }
    Ok(CompactPackets { time_base, color_space, packets })
}

fn index_from_packets(time_base: (u32, u32), mut packets: Vec<(i64, bool)>, path: &Path) -> Result<PtsIndex> {
    if packets.is_empty() {
        bail!("no video packets in {}", path.display());
    }
    packets.sort_by_key(|&(pts, _)| pts);
    let pts: Vec<i64> = packets.iter().map(|&(pts, _)| pts).collect();
    let mut keyframes: Vec<usize> = packets
        .iter()
        .enumerate()
        .filter(|&(_, &(_, key))| key)
        .map(|(i, _)| i)
        .collect();
    // When the keyframe itself was discarded, seeking to the first kept frame still decodes from it.
    if keyframes.first() != Some(&0) {
        keyframes.insert(0, 0);
    }
    Ok(PtsIndex { time_base, pts, keyframes })
}

pub fn pts_index_cached(path: &Path) -> Result<PtsIndex> {
    let home = std::env::var("HOME").context("HOME is not set")?;
    pts_index_cached_in(
        path,
        &PathBuf::from(home).join("Library/Caches/plastic/index"),
    )
}

fn index_cache_path(path: &Path, dir: &Path) -> Result<PathBuf> {
    let abs = path
        .canonicalize()
        .with_context(|| format!("resolving {}", path.display()))?;
    let meta = std::fs::metadata(&abs).with_context(|| format!("stat {}", abs.display()))?;
    let mtime = meta
        .modified()
        .context("reading mtime")?
        .duration_since(UNIX_EPOCH)
        .context("mtime before epoch")?
        .as_nanos();
    let key = blake3::hash(format!("v2|{}|{}|{}", abs.display(), meta.len(), mtime).as_bytes())
        .to_hex()
        .to_string();

    Ok(dir.join(format!("{key}.json")))
}

fn pts_index_cached_in(path: &Path, dir: &Path) -> Result<PtsIndex> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let cache = index_cache_path(path, dir)?;

    if let Ok(bytes) = std::fs::read(&cache)
        && let Ok(index) = serde_json::from_slice::<PtsIndex>(&bytes)
        && index.is_valid()
    {
        return Ok(index);
    }

    let index = pts_index(path)?;
    let tmp = cache.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let bytes = serde_json::to_vec(&index).context("serializing pts index")?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .with_context(|| format!("creating {}", tmp.display()))?;
    let publish = file
        .write_all(&bytes)
        .with_context(|| format!("writing {}", tmp.display()))
        .and_then(|()| {
            std::fs::rename(&tmp, &cache)
                .with_context(|| format!("renaming to {}", cache.display()))
        });
    if publish.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    publish?;
    Ok(index)
}

impl PtsIndex {
    pub(crate) fn is_valid(&self) -> bool {
        self.time_base.0 != 0
            && self.time_base.1 != 0
            && !self.is_empty()
            && self.pts.windows(2).all(|p| p[0] <= p[1])
            && self.keyframes.iter().all(|&k| k < self.len())
            && self.keyframes.windows(2).all(|k| k[0] < k[1])
    }

    pub fn len(&self) -> usize {
        self.pts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    pub fn time(&self, i: usize) -> Time {
        Time::of_pts(self.pts[i], self.time_base.0, self.time_base.1)
    }

    /// Absolute timestamp for ffmpeg's input seek, rounded up to its microsecond resolution
    /// so backward demuxer seeking can land on this keyframe.
    pub fn seek_position(&self, i: usize) -> String {
        let (num, den) = self.time_base;
        let scaled = i128::from(self.pts[i]) * i128::from(num) * 1_000_000;
        let micros = -(-scaled).div_euclid(i128::from(den));
        let magnitude = micros.unsigned_abs();
        let sign = if micros < 0 { "-" } else { "" };
        format!("{sign}{}.{:06}", magnitude / 1_000_000, magnitude % 1_000_000)
    }

    pub fn nearest(&self, t: Time) -> usize {
        if self.is_empty() {
            return 0;
        }
        let (num, den) = self.time_base;
        let last = self.len() - 1;
        let target = t.0 as i128 * den as i128;
        let scaled_pts = |pts: i64| pts as i128 * num as i128 * FLICKS_PER_SEC as i128;
        let p = self.pts.partition_point(|&pts| scaled_pts(pts) <= target);
        if p == 0 {
            return self.pts.partition_point(|&pts| pts == self.pts[0]) - 1;
        }
        if p > last {
            return last;
        }
        let below = target - scaled_pts(self.pts[p - 1]);
        let above = scaled_pts(self.pts[p]) - target;
        if above <= below {
            self.pts.partition_point(|&pts| pts <= self.pts[p]) - 1
        } else {
            p - 1
        }
    }

    pub fn keyframe_at_or_before(&self, i: usize) -> usize {
        let p = self.keyframes.partition_point(|&k| k <= i);
        match p {
            0 => self.keyframes.first().copied().unwrap_or(0),
            _ => self.keyframes[p - 1],
        }
    }
}

fn run_ffprobe(args: &[&str], path: &Path) -> Result<Value> {
    let output = ffprobe_output(args, path)?;
    serde_json::from_slice(&output.stdout).context("parsing ffprobe JSON")
}

fn run_ffprobe_text(args: &[&str], path: &Path) -> Result<String> {
    let output = ffprobe_output(args, path)?;
    String::from_utf8(output.stdout).context("parsing ffprobe text")
}

fn ffprobe_output(args: &[&str], path: &Path) -> Result<std::process::Output> {
    let output = Command::new("ffprobe")
        .args(["-v", "error"])
        .args(args)
        .arg("-i")
        .arg(path)
        .output()
        .context("running ffprobe")?;
    if !output.status.success() {
        bail!(
            "ffprobe failed on {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output)
}

fn parse_ratio(s: &str) -> Result<(u32, u32)> {
    let (num, den) = s
        .split_once('/')
        .with_context(|| format!("expected num/den, got {s:?}"))?;
    Ok((
        num.parse().with_context(|| format!("numerator in {s:?}"))?,
        den.parse()
            .with_context(|| format!("denominator in {s:?}"))?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "plastic-probe-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_video(name: &str) -> PathBuf {
        let dir = test_dir(name);
        let out = dir.join("out.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=2",
                "-c:v",
                "libx264",
                "-g",
                "15",
                "-bf",
                "2",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&out)
            .status()
            .unwrap();
        assert!(status.success());
        out
    }

    #[test]
    fn probe_reports_video_and_no_audio() {
        let path = make_video("probe");
        let p = probe(&path).unwrap();
        let v = p.video.unwrap();
        assert_eq!((v.width, v.height), (320, 180));
        assert_eq!(v.codec, "h264");
        assert!((v.avg_fps - 30.0).abs() < 1e-9);
        assert!(p.audio.is_none());
    }

    #[test]
    fn pts_index_frames_and_keyframes() {
        let path = make_video("index");
        let idx = pts_index(&path).unwrap();
        assert_eq!(idx.len(), 60);
        assert_eq!(idx.keyframes, vec![0, 15, 30, 45]);
        assert_eq!(idx.nearest(Time::of_frame(30, 30)), 30);
        assert_eq!(idx.nearest(Time(-5)), 0);
        assert_eq!(idx.nearest(Time::from_secs_ms(1_000_000.0)), 59);
        assert_eq!(idx.keyframe_at_or_before(29), 15);
    }

    fn json_index_reference(path: &Path) -> Result<(PtsIndex, Option<String>)> {
        let json = run_ffprobe(
            &[
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=time_base,color_space:packet=pts,dts,flags",
                "-of",
                "json",
            ],
            path,
        )?;
        let stream = &json["streams"][0];
        let time_base = parse_ratio(stream["time_base"].as_str().context("video time_base")?)?;
        let packets = json["packets"].as_array().map(Vec::as_slice).unwrap_or(&[])
            .iter()
            .filter_map(|packet| {
                let pts = packet["pts"].as_i64()?;
                let flags = packet["flags"].as_str().unwrap_or("");
                (!flags.contains('D')).then_some((pts, flags.contains('K')))
            })
            .collect();
        let index = index_from_packets(time_base, packets, path)?;
        let color_space = stream["color_space"].as_str().filter(|&space| space != "unknown").map(str::to_owned);
        Ok((index, color_space))
    }

    #[test]
    fn compact_index_matches_json_for_vfr_b_frames_and_discard_packets() -> Result<()> {
        let dir = test_dir("compact-index");
        let vfr = dir.join("vfr.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                "testsrc2=size=320x180:rate=30:duration=2",
                "-vf", "select='not(mod(n,3))'", "-fps_mode", "vfr",
                "-c:v", "libx264", "-g", "15", "-bf", "2", "-pix_fmt", "yuv420p",
                "-video_track_timescale", "90000",
            ])
            .arg(&vfr)
            .status()?;
        anyhow::ensure!(status.success(), "could not generate VFR B-frame fixture");

        let trimmed = dir.join("trimmed.mov");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-ss", "0.7", "-i"])
            .arg(&vfr)
            .args(["-map", "0:v:0", "-c", "copy"])
            .arg(&trimmed)
            .status()?;
        anyhow::ensure!(status.success(), "could not generate discard-packet fixture");

        let vfr_json = run_ffprobe(
            &["-select_streams", "v:0", "-show_entries", "stream=time_base,color_space:packet=pts,dts,flags", "-of", "json"],
            &vfr,
        )?;
        let vfr_index = json_index_reference(&vfr)?;
        assert!(vfr_index.0.pts.windows(2).any(|pair| pair[1] - pair[0] > 3_000), "fixture is not VFR");
        assert!(vfr_json["packets"].as_array().unwrap().iter().any(|packet| {
            packet["pts"].as_i64().is_some() && packet["dts"].as_i64().is_some()
                && packet["pts"].as_i64() != packet["dts"].as_i64()
        }), "fixture has no reordered B-frame packets");

        let trimmed_json = run_ffprobe(
            &["-select_streams", "v:0", "-show_entries", "stream=time_base,color_space:packet=pts,flags", "-of", "json"],
            &trimmed,
        )?;
        assert!(trimmed_json["packets"].as_array().unwrap().iter().any(|packet| {
            packet["flags"].as_str().unwrap_or("").contains('D')
        }), "fixture has no discard packets");

        for path in [&vfr, &trimmed] {
            let expected = json_index_reference(path)?;
            let compact = run_ffprobe_text(
                &[
                    "-select_streams", "v:0", "-show_entries",
                    "stream=time_base,color_space:packet=pts,flags", "-of", "compact=p=1:nk=0",
                ],
                path,
            )?;
            assert_eq!(parse_pts_index_compact(&compact, path)?, expected, "{}", path.display());
        }
        Ok(())
    }

    #[test]
    fn compact_index_ignores_other_records_and_matches_pts_flag_rules() -> Result<()> {
        let path = Path::new("fixture.mov");
        let output = "stream_group|index=0\nstream|time_base=1/30|color_space=unknown\npacket|pts=N/A|flags=K_\npacket|pts=2|flags=__\npacket|pts=1|flags=D_\npacket|pts=0|flags=K_\n";
        let (index, color_space) = parse_pts_index_compact(output, path)?;
        assert_eq!(index.pts, [0, 2]);
        assert_eq!(index.keyframes, [0]);
        assert_eq!(index.time_base, (1, 30));
        assert_eq!(color_space, None);
        Ok(())
    }

    #[test]
    fn preview_index_falls_back_for_start_end_and_single_frame_inputs() -> Result<()> {
        let path = make_video("preview-fallback");
        let parent = path.parent().context("video fixture directory")?;
        let expected = pts_index(&path)?;
        for (name, at) in [
            ("start", Time::ZERO),
            ("end", Time::from_millis(1_999)),
        ] {
            let (index, windowed) = pts_index_preview_in(&path, at, 30.0, &parent.join(format!("cache-{name}")))?;
            assert!(!windowed, "{name} should use the complete index");
            assert_eq!(index, expected, "{name} fallback changed the frame map");
        }

        let still = parent.join("still.png");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "color=red:size=64x48", "-frames:v", "1", "-update", "1"])
            .arg(&still)
            .status()?;
        anyhow::ensure!(status.success(), "could not generate still-image fixture");
        let full_still = pts_index(&still)?;
        let (index, windowed) = pts_index_preview_in(&still, Time::ZERO, 30.0, &parent.join("cache-still"))?;
        assert!(!windowed, "single-frame media should use the complete index");
        assert_eq!(index, full_still);
        std::fs::remove_dir_all(parent)?;
        Ok(())
    }

    #[test]
    fn stream_copied_trim_indexes_only_decoded_frames() {
        let src = make_video("trim-src");
        let out = src.with_file_name("trim.mov");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-ss", "0.7", "-i"])
            .arg(&src)
            .args(["-c", "copy"])
            .arg(&out)
            .status()
            .unwrap();
        assert!(status.success());
        let decoded = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&out)
            .args(["-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"])
            .output()
            .unwrap()
            .stdout
            .len()
            / (320 * 180);
        let idx = pts_index(&out).unwrap();
        assert_eq!(idx.len(), decoded);
        assert_eq!(idx.keyframes[0], 0);
        assert!(idx.time(0).secs() >= 0.0);
    }

    #[test]
    fn nearest_tie_goes_to_later_frame() {
        let path = make_video("tie");
        let idx = pts_index(&path).unwrap();
        let halfway = Time((idx.time(10).0 + idx.time(11).0) / 2);
        assert_eq!(idx.nearest(halfway), 11);
    }

    #[test]
    fn nearest_compares_unrounded_timestamps() {
        let idx = PtsIndex {
            time_base: (1, 1_411_200_000),
            pts: vec![1, 2],
            keyframes: vec![0],
        };
        assert_eq!(idx.nearest(Time(1)), 1);
    }

    #[test]
    fn nearest_ties_between_duplicate_pts_choose_last_index() {
        let idx = PtsIndex {
            time_base: (1, 30),
            pts: vec![0, 0, 2, 2],
            keyframes: vec![0],
        };
        assert_eq!(idx.nearest(Time(-1)), 1);
        assert_eq!(idx.nearest(Time::ZERO), 1);
        assert_eq!(idx.nearest(Time::of_frame(1, 30)), 3);
        assert_eq!(idx.nearest(Time::of_frame(2, 30)), 3);
    }

    #[test]
    fn empty_index_nearest_does_not_panic() {
        let idx = PtsIndex {
            time_base: (1, 30),
            pts: vec![],
            keyframes: vec![],
        };
        assert_eq!(idx.nearest(Time::ZERO), 0);
    }

    #[test]
    fn cached_index_rejects_corrupt_and_invalid_data() {
        let path = make_video("invalid-cache");
        let dir = path.parent().unwrap().join("cache");
        let expected = pts_index_cached_in(&path, &dir).unwrap();
        let cache = index_cache_path(&path, &dir).unwrap();
        for bytes in [
            b"not json".to_vec(),
            serde_json::to_vec(&PtsIndex {
                time_base: (1, 0),
                pts: vec![],
                keyframes: vec![999],
            })
            .unwrap(),
        ] {
            std::fs::write(&cache, bytes).unwrap();
            assert_eq!(pts_index_cached_in(&path, &dir).unwrap(), expected);
        }
    }

    #[test]
    fn cached_index_distinguishes_subsecond_rewrites() {
        let path = make_video("rewrite-cache");
        let rewritten = path.with_file_name("rewritten.mp4");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&path)
            .args(["-c", "copy", "-video_track_timescale", "30000"])
            .arg(&rewritten)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            std::fs::metadata(&rewritten).unwrap().len()
        );
        let modified = UNIX_EPOCH + std::time::Duration::new(1_700_000_000, 100_000_000);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let dir = path.parent().unwrap().join("cache");
        let first = pts_index_cached_in(&path, &dir).unwrap();
        std::fs::copy(&rewritten, &path).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(
                std::fs::FileTimes::new()
                    .set_modified(modified + std::time::Duration::from_millis(100)),
            )
            .unwrap();
        let second = pts_index_cached_in(&path, &dir).unwrap();
        assert_ne!(first.time_base, second.time_base);
        assert_eq!(second.time_base, (1, 30_000));
    }

    #[test]
    fn concurrent_index_cache_population_succeeds() {
        let path = make_video("concurrent-cache");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    pts_index_cached_in(&path, &path.parent().unwrap().join("cache"))
                })
            })
            .collect();
        for handle in handles {
            assert_eq!(handle.join().unwrap().unwrap().len(), 60);
        }
    }

    #[test]
    fn pts_index_cached_round_trips() {
        let path = make_video("cache");
        let dir = path.parent().unwrap().join("cache");
        let first = pts_index_cached_in(&path, &dir).unwrap();
        let second = pts_index_cached_in(&path, &dir).unwrap();
        assert_eq!(first, second);
        let cache = index_cache_path(&path, &dir).unwrap();
        assert!(cache.exists());
    }

    #[test]
    fn probe_rotated_dimensions_match_decoded_frames() {
        let src = make_video("rotation-review");
        let out = src.with_file_name("rotated.mov");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-display_rotation", "90", "-i"])
            .arg(&src)
            .args(["-c", "copy"])
            .arg(&out)
            .status()
            .unwrap();
        assert!(status.success());
        let video = probe(&out).unwrap().video.unwrap();
        std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
        assert_eq!((video.width, video.height), (180, 320));
    }

    #[test]
    fn is_hlg_rejects_non_bt2020_primaries_and_matrix() {
        let info = |transfer: Option<&str>, primaries: Option<&str>, color_space: Option<&str>| VideoInfo {
            width: 1920,
            height: 1080,
            codec: "hevc".into(),
            time_base: (1, 30),
            avg_fps: 30.0,
            transfer: transfer.map(str::to_string),
            primaries: primaries.map(str::to_string),
            color_space: color_space.map(str::to_string),
        };
        assert!(info(Some("arib-std-b67"), Some("bt2020"), Some("bt2020nc")).is_hlg());
        assert!(info(Some("arib-std-b67"), None, None).is_hlg());
        assert!(info(Some("arib-std-b67"), Some("unknown"), Some("unknown")).is_hlg());
        assert!(info(Some("arib-std-b67"), Some("bt2020"), None).is_hlg());
        assert!(info(Some("arib-std-b67"), None, Some("bt2020nc")).is_hlg());
        assert!(!info(Some("arib-std-b67"), Some("bt709"), Some("bt2020nc")).is_hlg());
        assert!(!info(Some("arib-std-b67"), Some("bt2020"), Some("bt709")).is_hlg());
        assert!(!info(Some("arib-std-b67"), Some("bt709"), Some("bt709")).is_hlg());
        assert!(!info(Some("bt709"), Some("bt2020"), Some("bt2020nc")).is_hlg());
    }

    #[test]
    #[ignore]
    fn pts_index_camera_file() {
        let dir = fixture_media_dir();
        let name = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .find(|n| n.ends_with("_C001.mov"))
            .unwrap();
        let idx = pts_index(&dir.join(name)).unwrap();
        assert_eq!(idx.len(), 131286);
        assert_eq!(idx.time_base, (1, 600));
    }

    #[test]
    fn a_playlist_cannot_pose_as_media() {
        let dir = std::env::temp_dir().join(format!("plastic-playlist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (other, list, spoofed_png, real_png, wav) = (
            dir.join("private.ts"),
            dir.join("video.m3u8"),
            dir.join("spoofed.png"),
            dir.join("real.png"),
            dir.join("tone.wav"),
        );
        let make = |args: &[&str], out: &Path| assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i"]).args(args).arg(out).status().unwrap().success());
        make(&["testsrc=s=64x64:d=1", "-c:v", "libx264"], &other);
        make(&["color=c=red:s=16x16:d=0.1", "-frames:v", "1"], &real_png);
        make(&["sine=d=0.2"], &wav);
        let playlist = format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\n{}\n#EXT-X-ENDLIST\n", other.display());
        std::fs::write(&list, &playlist).unwrap();
        std::fs::write(&spoofed_png, &playlist).unwrap();
        assert!(probe_untrusted(&list).is_err());
        assert!(probe_untrusted(&spoofed_png).is_err(), "playlist disguised with .png extension must fail");
        assert_eq!(probe_untrusted(&real_png).unwrap().kind, ProbeKind::Image);
        assert!(probe_untrusted(&wav).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

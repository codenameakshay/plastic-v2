use crate::encode::read_stderr_tail;
use crate::probe::{PtsIndex, probe, pts_index_cached, pts_index_preview};
use anyhow::{Context, Result, bail, ensure};
use plastic_core::time::Time;
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Decoding forward this many frames is cheaper than restarting a pipe.
// ponytail: fixed threshold; tune from GOP length if restarts dominate a profile.
const MAX_SKIP: usize = 120;
/// Hardware VideoToolbox decodes ~4,000+ fps on Apple Silicon, so skipping up to 360 frames (~70ms)
/// is dramatically faster than killing, respawning, and seeking a new ffmpeg process (~220ms).
const MAX_SKIP_EXPORT_HW: usize = 360;
const MAX_DECODERS: usize = 2;
const MAX_PREVIEW_AVC_THREADS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Decode {
    Standard,
    PreviewAvc,
    PreviewHevc,
    ExportHw,
}

/// One decoded NV12 frame: a full-size Y plane followed by an interleaved half-size UV plane.
pub type Nv12 = Arc<Vec<u8>>;

/// 60 frames at 1080p.
const RECENT_BYTES: usize = 192 << 20;

fn remember(recent: &mut VecDeque<(usize, Nv12)>, i: usize, frame: Nv12) {
    if recent.iter().any(|(j, _)| *j == i) { return; }
    let keep = (RECENT_BYTES / frame.len().max(1)).max(1);
    while recent.len() >= keep {
        recent.pop_front();
    }
    recent.push_back((i, frame));
}

struct Decoder {
    child: Child,
    /// Frames read off the pipe ahead of the caller, so a fetch does not wait for the copy.
    frames: ReadAhead,
    stderr: Option<JoinHandle<String>>,
    /// Index (in `PtsIndex`) of the next frame the pipe will deliver.
    next: usize,
    last: Option<(usize, Nv12)>,
    used: u64,
}

struct ReadAhead {
    frames: Option<std::sync::mpsc::Receiver<std::io::Result<Vec<u8>>>>,
    recycle: std::sync::mpsc::SyncSender<Vec<u8>>,
    len: usize,
    thread: Option<JoinHandle<()>>,
}

const READ_AHEAD_CAPACITY: usize = 6;

impl ReadAhead {
    fn new(mut out: impl Read + Send + 'static, len: usize) -> ReadAhead {
        let (ahead, frames) = std::sync::mpsc::sync_channel(READ_AHEAD_CAPACITY);
        let (recycle, recycle_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(READ_AHEAD_CAPACITY + 2);
        let thread = std::thread::spawn(move || loop {
            let mut frame = match recycle_rx.try_recv() {
                Ok(v) if v.len() == len => v,
                Ok(mut v) => {
                    v.resize(len, 0);
                    v
                }
                Err(_) => vec![0u8; len],
            };
            let read = out.read_exact(&mut frame).map(|()| frame);
            let ended = read.is_err();
            if ahead.send(read).is_err() || ended {
                break;
            }
        });
        ReadAhead { frames: Some(frames), recycle, len, thread: Some(thread) }
    }

    fn recv(&self) -> std::result::Result<Vec<u8>, std::io::Error> {
        self.frames.as_ref()
            .and_then(|frames| frames.recv().ok())
            .unwrap_or_else(|| Err(std::io::ErrorKind::UnexpectedEof.into()))
    }

    fn recycle(&self, buf: Vec<u8>) {
        if buf.len() == self.len {
            let _ = self.recycle.try_send(buf);
        }
    }

    fn stop(&mut self) {
        // Closing the bounded queue releases a reader blocked while sending a decoded frame.
        self.frames.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ReadAhead {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Decoder {
    fn stop(&mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.frames.stop();
        self.stderr
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default()
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Exact frame access into one video file through up to two ffmpeg pipes.
pub struct VideoSource {
    path: PathBuf,
    pub index: PtsIndex,
    pub width: u32,
    pub height: u32,
    decode: Decode,
    decoders: Vec<Decoder>,
    tick: u64,
    pub restarts: u64,
    index_is_windowed: bool,
    /// HLG (BT.2020, arib-std-b67) source: its NV12/P010 frames carry BT.2020 HLG YCbCr, not BT.709.
    pub hlg: bool,
    /// Frames are P010 (16-bit little-endian samples, 10 bits used) instead of 8-bit NV12.
    pub p010: bool,
    /// The frames of the last `frame_pair`, so a slowed clip that moves between them does not restart a decoder.
    pair: Vec<(usize, Nv12)>,
    /// Last decoded frame by exact source index, for O(1) Arc reuse on 30fps->60fps duplicate lookups.
    last_frame: Option<(usize, Nv12)>,
    /// Decoded frames kept for a caller that reads several moments per output frame, oldest first.
    recent: Option<VecDeque<(usize, Nv12)>>,
}

/// The two source frames around a time, and how far the time lies from the first to the second.
pub struct Pair {
    pub index: usize,
    /// Frames are P010 (u16 samples), so `blend` mixes 16-bit values.
    pub p010: bool,
    pub first: Nv12,
    pub second: Nv12,
    /// 0 is the first frame, 1 the second.
    pub weight: f32,
}

impl Pair {
    /// The frames mixed by `weight`, in NV12.
    pub fn blend(&self) -> Nv12 {
        let w = (self.weight.clamp(0.0, 1.0) * 256.0).round() as u32;
        if w == 0 || Arc::ptr_eq(&self.first, &self.second) {
            return self.first.clone();
        }
        if w == 256 {
            return self.second.clone();
        }
        let mix = |a: u32, b: u32| (a * (256 - w) + b * w + 128) >> 8;
        let mixed = if self.p010 {
            let mut mixed = Vec::with_capacity(self.first.len());
            for (a, b) in self.first.as_chunks::<2>().0.iter().zip(self.second.as_chunks::<2>().0) {
                let a10 = u32::from(u16::from_le_bytes(*a) >> 6);
                let b10 = u32::from(u16::from_le_bytes(*b) >> 6);
                let c = (mix(a10, b10).min(1023) << 6) as u16;
                mixed.extend_from_slice(&c.to_le_bytes());
            }
            mixed
        } else {
            self.first.iter().zip(self.second.iter()).map(|(&a, &b)| mix(u32::from(a), u32::from(b)) as u8).collect()
        };
        Arc::new(mixed)
    }
}

/// The last frame at or before `t`, the next frame, and how far `t` lies between them.
/// Before the first or after the last frame both are that frame, with weight 0.
pub fn bracket(index: &PtsIndex, t: Time) -> (usize, usize, f32) {
    let (num, den) = index.time_base;
    let target = i128::from(t.0) * i128::from(den);
    let after = index.pts.partition_point(|&pts| {
        i128::from(pts) * i128::from(num) * i128::from(plastic_core::time::FLICKS_PER_SEC) <= target
    });
    let last = index.len().saturating_sub(1);
    let (i, j) = match after {
        0 => (0, 0),
        p if p > last => (last, last),
        p => (p - 1, p),
    };
    let span = (index.time(j) - index.time(i)).0;
    let weight = if span > 0 { ((t - index.time(i)).0 as f64 / span as f64) as f32 } else { 0.0 };
    (i, j, weight)
}

impl VideoSource {
    pub fn open(path: &Path) -> Result<VideoSource> {
        Self::open_with_mode(path, false)
    }

    /// Opens the bounded preview index around the first requested source time.
    /// Complete indexes already in the user cache remain preferred.
    pub fn open_preview_at(path: &Path, at: Time) -> Result<VideoSource> {
        Self::open_with_mode_at(path, false, Some(at))
    }

    /// Hardware decode saves CPU during sustained export, but has higher seek startup latency.
    pub fn open_for_export(path: &Path) -> Result<VideoSource> {
        Self::open_with_mode(path, true)
    }

    fn open_with_mode(path: &Path, exporting: bool) -> Result<VideoSource> {
        Self::open_with_mode_at(path, exporting, None)
    }

    fn open_with_mode_at(path: &Path, exporting: bool, preview_at: Option<Time>) -> Result<VideoSource> {
        static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let trace = *TRACE.get_or_init(|| std::env::var_os("PLASTIC_SEEK_TRACE").is_some());
        let started = trace.then(std::time::Instant::now);
        let info = probe(path)?;
        let probed = started.map(|_| std::time::Instant::now());
        let v = info
            .video
            .with_context(|| format!("{} has no video", path.display()))?;
        ensure!(
            v.width > 0 && v.height > 0 && v.width.is_multiple_of(2) && v.height.is_multiple_of(2),
            "{}: NV12 dimensions must be positive and even, got {}x{}",
            path.display(),
            v.width,
            v.height
        );
        let (index, index_is_windowed) = if let Some(at) = preview_at.filter(|_| !exporting) {
            pts_index_preview(path, at, v.avg_fps)?
        } else {
            (pts_index_cached(path)?, false)
        };
        if let (Some(started), Some(probed)) = (started, probed) {
            eprintln!("video_open source={:?} probe={:?} index={:?}",
                path.file_name(), probed - started, probed.elapsed());
        }
        ensure!(
            index.is_valid(),
            "{} has an invalid frame index",
            path.display()
        );
        let decode = match (exporting, v.codec.as_str()) {
            (true, "hevc") => Decode::ExportHw,
            #[cfg(target_os = "macos")]
            (true, "h264") => Decode::ExportHw,
            (false, "hevc") => Decode::PreviewHevc,
            (false, "h264") if path.extension().and_then(|ext| ext.to_str())
                .is_some_and(|ext| ["mov", "mp4", "m4v"].iter().any(|e| ext.eq_ignore_ascii_case(e))) => Decode::PreviewAvc,
            _ => Decode::Standard,
        };
        Ok(VideoSource {
            path: path.to_path_buf(),
            index,
            width: v.width,
            height: v.height,
            decode,
            decoders: Vec::new(),
            tick: 0,
            restarts: 0,
            index_is_windowed,
            hlg: v.is_hlg(),
            p010: false,
            pair: Vec::new(),
            last_frame: None,
            recent: None,
        })
    }

    /// Stops the decoder processes but keeps the frame index, for a source that is off screen for now.
    pub fn park(&mut self) {
        self.decoders.clear();
        self.recent = None;
        self.pair.clear();
        self.last_frame = None;
    }

    pub fn frame_len(&self) -> usize {
        self.width as usize * self.height as usize * 3 / 2 * if self.p010 { 2 } else { 1 }
    }

    /// Decode an HLG source as 10-bit P010 from now on (HDR export). No effect on SDR sources.
    pub fn use_p010(&mut self) {
        if self.hlg && !self.p010 {
            self.park();
            self.p010 = true;
        }
    }

    /// The source frame whose timestamp is nearest `t`.
    pub fn frame_at(&mut self, t: Time) -> Result<Nv12> {
        self.frame_at_with_index(t).map(|(_, frame)| frame)
    }

    pub fn frame_at_with_index(&mut self, t: Time) -> Result<(usize, Nv12)> {
        self.cover(t)?;
        let i = self.index.nearest(t);
        Ok((i, self.frame(i)?))
    }

    fn cover(&mut self, t: Time) -> Result<()> {
        if self.index_is_windowed && (t < self.index.time(0) || t > self.index.time(self.index.len() - 1))
        {
            self.index = pts_index_cached(&self.path)?;
            self.index_is_windowed = false;
            // Decoder positions are local to the old index, so don't reuse their cursors.
            self.decoders.clear();
            self.pair.clear();
            self.last_frame = None;
            self.recent = self.recent.take().map(|_| VecDeque::new());
        }
        Ok(())
    }

    /// The last frame at or before `t` and the next one. Before the first or after the last
    /// frame both are that frame, with weight 0.
    pub fn frame_pair(&mut self, t: Time) -> Result<Pair> {
        self.cover(t)?;
        let (i, j, weight) = bracket(&self.index, t);
        let first = self.frame(i)?;
        let second = if weight > 0.0 { self.frame(j)? } else { first.clone() };
        self.pair = vec![(i, first.clone())];
        if weight > 0.0 {
            self.pair.push((j, second.clone()));
        }
        Ok(Pair { index: i, p010: self.p010, first, second, weight })
    }

    /// Keep up to `RECENT_BYTES` of decoded frames from now on. An echo asks for moments that were
    /// just shown; without this, every output frame seeks back for them.
    pub fn keep_recent(&mut self) {
        self.recent.get_or_insert_default();
    }

    pub fn frame(&mut self, i: usize) -> Result<Nv12> {
        ensure!(
            i < self.index.len(),
            "frame {i} is outside the {}-frame source",
            self.index.len()
        );
        if let Some((j, ref frame)) = self.last_frame
            && j == i
        {
            return Ok(frame.clone());
        }
        if let Some((_, frame)) = self.pair.iter().find(|(j, _)| *j == i) {
            return Ok(frame.clone());
        }
        if let Some((_, frame)) = self.recent.iter().flatten().find(|(j, _)| *j == i) {
            return Ok(frame.clone());
        }
        self.tick += 1;
        if let Some(d) = self
            .decoders
            .iter_mut()
            .find(|d| d.last.as_ref().is_some_and(|(j, _)| *j == i))
        {
            d.used = self.tick;
            let frame = d.last.as_ref().map(|(_, f)| f.clone()).unwrap_or_default();
            self.last_frame = Some((i, frame.clone()));
            return Ok(frame);
        }
        let max_skip = if self.decode == Decode::ExportHw { MAX_SKIP_EXPORT_HW } else { MAX_SKIP };
        let near = self
            .decoders
            .iter()
            .enumerate()
            .filter(|(_, d)| d.next <= i && i - d.next <= max_skip)
            .min_by_key(|(_, d)| i - d.next)
            .map(|(n, _)| n);
        static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let started = (near.is_none()
            && *TRACE.get_or_init(|| std::env::var_os("PLASTIC_SEEK_TRACE").is_some()))
            .then(std::time::Instant::now);
        let n = match near {
            Some(n) => n,
            None => self.restart(i)?,
        };
        let spawned = started.map(|_| std::time::Instant::now());
        let frame = match self.read_frame(n, i) {
            Err(_) if near.is_none() && matches!(self.decode, Decode::PreviewAvc | Decode::ExportHw) => {
                self.decode = Decode::Standard;
                let n = self.restart(i)?;
                self.read_frame(n, i)?
            }
            result => result?,
        };
        self.last_frame = Some((i, frame.clone()));
        if let Some((started, spawned)) = started.zip(spawned) {
            eprintln!("seek_decode source={:?} index={i} spawn={:?} first_frame={:?}",
                self.path.file_name(), spawned - started, spawned.elapsed());
        }
        Ok(frame)
    }

    fn read_frame(&mut self, n: usize, i: usize) -> Result<Nv12> {
        // Release `self.last_frame` first so `Arc::try_unwrap` on `d.last` can recycle the 3.11 MB Vec!
        self.last_frame = None;
        let d = &mut self.decoders[n];
        d.used = self.tick;
        if let Some((_, old)) = d.last.take()
            && let Ok(v) = Arc::try_unwrap(old)
        {
            d.frames.recycle(v);
        }
        let mut buf: Option<Vec<u8>> = None;
        while d.next <= i {
            if let Some(skipped) = buf.take() {
                match &mut self.recent {
                    Some(recent) => remember(recent, d.next - 1, Arc::new(skipped)),
                    None => d.frames.recycle(skipped),
                }
            }
            let read = d.frames.recv();
            if let Err(e) = read.map(|frame| buf = Some(frame)) {
                let next = d.next;
                let stderr = d.stop();
                self.decoders.remove(n);
                bail!(
                    "{}: decoder ended before frame {next}: {e}; ffmpeg stderr: {stderr}",
                    self.path.display()
                );
            }
            d.next += 1;
        }
        let frame = Arc::new(buf.unwrap_or_default());
        if let Some(recent) = &mut self.recent {
            remember(recent, i, frame.clone());
        }
        d.last = Some((i, frame.clone()));
        Ok(frame)
    }

    fn decoder_command(&self, i: usize) -> (Command, usize) {
        let pts = self.index.pts[i];
        // A timestamp can name several frames. Start at the first and count forward.
        let next = self.index.pts.partition_point(|&p| p < pts);
        let kf = self.index.keyframe_at_or_before(next);
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-nostdin", "-v", "error", "-copyts"]);
        match self.decode {
            Decode::Standard => {}
            Decode::PreviewAvc => {
                let threads = std::thread::available_parallelism()
                    .map_or(1, |cores| cores.get().min(MAX_PREVIEW_AVC_THREADS));
                cmd.args(["-nofind_stream_info", "-filter_threads", "1", "-threads:v"])
                    .arg(threads.to_string());
            }
            Decode::PreviewHevc => {
                // Frame threads queue future pictures before delivering the first requested one.
                cmd.args(["-thread_type", "slice", "-threads:v", "8", "-filter_threads", "1"]);
            }
            Decode::ExportHw => {
                cmd.args(["-hwaccel", "videotoolbox", "-threads", "1"]);
            }
        }
        if kf > 0 || self.index_is_windowed {
            cmd.args([
                "-noaccurate_seek",
                "-seek_timestamp",
                "1",
                "-ss",
                &self.index.seek_position(kf),
            ]);
        }
        // Keep the input timestamps and trim in stream ticks, not rounded -ss seconds.
        // ffmpeg decodes the GOP pre-roll but drops it before conversion and the raw pipe.
        cmd.arg("-i")
            .arg(&self.path)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &format!("trim=start_pts={pts}"),
                "-fps_mode",
                "passthrough",
                "-threads:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                if self.p010 { "p010le" } else { "nv12" },
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        (cmd, next)
    }

    fn restart(&mut self, i: usize) -> Result<usize> {
        self.restarts += 1;
        let (mut cmd, next) = self.decoder_command(i);
        let mut child = cmd.spawn().context("spawn ffmpeg decoder")?;
        let out = child.stdout.take().context("decoder stdout")?;
        let len = self.frame_len();
        let frames = ReadAhead::new(out, len);
        let stderr = child.stderr.take().context("decoder stderr")?;
        let stderr = Some(std::thread::spawn(move || read_stderr_tail(stderr)));
        let d = Decoder {
            child,
            frames,
            stderr,
            next,
            last: None,
            used: self.tick,
        };
        let max_decoders = if self.decode == Decode::ExportHw { 1 } else { MAX_DECODERS };
        if self.decoders.len() < max_decoders {
            self.decoders.push(d);
            return Ok(self.decoders.len() - 1);
        }
        let lru = (0..self.decoders.len())
            .min_by_key(|&n| self.decoders[n].used)
            .unwrap_or(0);
        self.decoders[lru] = d;
        Ok(lru)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{pts_index, pts_index_window};
    use std::process::Command;

    #[test]
    fn p010_pairs_blend_16_bit_samples_and_stay_10_bit() {
        let frame = |codes: &[u16]| Arc::new(codes.iter().flat_map(|c| (c << 6).to_le_bytes()).collect::<Vec<u8>>());
        let pair = Pair { index: 0, p010: true, first: frame(&[64, 940, 512, 0]), second: frame(&[940, 64, 512, 1023]), weight: 0.5 };
        let mixed: Vec<u16> = pair.blend().as_chunks::<2>().0.iter().map(|&b| u16::from_le_bytes(b)).collect();
        assert_eq!(mixed, [502 << 6, 502 << 6, 512 << 6, 512 << 6]);
    }

    #[test]
    fn p010_pairs_blend_single_rounds_and_short_circuits_weight_one() {
        let frame = |codes: &[u16]| Arc::new(codes.iter().flat_map(|c| (c << 6).to_le_bytes()).collect::<Vec<u8>>());
        let pair = Pair { index: 0, p010: true, first: frame(&[0]), second: frame(&[1]), weight: 127.0 / 256.0 };
        let mixed: Vec<u16> = pair.blend().as_chunks::<2>().0.iter().map(|&b| u16::from_le_bytes(b)).collect();
        assert_eq!(mixed, [0 << 6]);
        let pair = Pair { index: 0, p010: true, first: frame(&[0]), second: frame(&[1]), weight: 1.0 };
        let mixed = pair.blend();
        assert!(Arc::ptr_eq(&mixed, &pair.second));
    }

    struct SignalingReader {
        observed: std::sync::mpsc::SyncSender<()>,
        entered_drop: std::sync::mpsc::Sender<()>,
        release_drop: std::sync::mpsc::Receiver<()>,
    }

    impl Read for SignalingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            buf.fill(7);
            let _ = self.observed.send(());
            Ok(buf.len())
        }
    }

    impl Drop for SignalingReader {
        fn drop(&mut self) {
            let _ = self.entered_drop.send(());
            let _ = self.release_drop.recv();
        }
    }

    #[test]
    fn read_ahead_is_bounded_and_stop_releases_blocked_reader() {
        let (observed, reads) = std::sync::mpsc::sync_channel(READ_AHEAD_CAPACITY + 2);
        let (entered_drop, entering_drop) = std::sync::mpsc::channel();
        let (release_drop, release) = std::sync::mpsc::channel();
        let mut reader = ReadAhead::new(SignalingReader { observed, entered_drop, release_drop: release }, 1);
        for _ in 0..(READ_AHEAD_CAPACITY + 1) {
            reads.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
        }
        assert!(reads
            .recv_timeout(std::time::Duration::from_millis(20))
            .is_err(), "reader consumed more than the queued frames plus one in-flight frame");

        let (stopped, stop_completed) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            reader.stop();
            let _ = stopped.send(());
        });

        entering_drop
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("reader did not observe the closed frame queue");
        assert!(stop_completed
            .recv_timeout(std::time::Duration::from_millis(20))
            .is_err(), "stopping returned before its reader exited");
        release_drop.send(()).unwrap();
        stop_completed
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("stopping the decoder left its reader blocked");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "plastic-video-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn reference(path: &Path, t: f64, w: u32, h: u32) -> Vec<u8> {
        let out = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-ss", &format!("{t:.6}"), "-i"])
            .arg(path)
            .args([
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "nv12",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert_eq!(out.stdout.len(), (w * h * 3 / 2) as usize);
        out.stdout
    }

    fn process_is_running(pid: u32) -> bool {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn make_clip(dir: &Path) -> PathBuf {
        let path = dir.join("count.mp4");
        let ok = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=6",
            ])
            .args([
                "-c:v", "libx264", "-g", "30", "-bf", "2", "-pix_fmt", "yuv420p",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        path
    }

    #[test]
    fn preview_window_expands_before_out_of_window_seeks_without_pixel_drift() {
        let dir = scratch("preview-window");
        let path = dir.join("long.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                "testsrc2=size=320x180:rate=30:duration=80", "-c:v", "libx264", "-g", "250",
                "-bf", "3", "-x264-params", "b-adapt=0:scenecut=0", "-pix_fmt", "yuv420p",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());

        let target = Time::from_millis(35_000);
        let full_index = pts_index(&path).unwrap();
        let mut preview = VideoSource::open_preview_at(&path, target).unwrap();
        assert!(preview.index_is_windowed);
        let first_window_frame = preview.index.time(0);
        let last_window_frame = preview.index.time(preview.index.len() - 1);
        assert_eq!(last_window_frame, Time::of_frame(1750, 30), "the truncated packet tail must not be addressable");
        assert!(preview.frame(preview.index.len()).is_err());
        let (input, _) = decoder_args(&preview, 0);
        let seek = input.iter().position(|arg| arg == "-ss").expect("window-local index zero must seek");
        assert_eq!(input[seek + 1], preview.index.seek_position(0));
        for at in [first_window_frame, target, last_window_frame] {
            let (index, frame) = preview.frame_at_with_index(at).unwrap();
            assert_eq!(preview.index.time(index), full_index.time(full_index.nearest(at)),
                "windowed PTS at {}s", at.secs());
            let expected = reference(&path, preview.index.time(index).secs() - 0.0005, preview.width, preview.height);
            assert_eq!(frame.as_slice(), expected.as_slice(), "windowed frame at {}s", at.secs());
        }

        // The packet cap ends well beyond the requested 10s, but the tail is not trusted:
        // decode-order packets can have PTS beyond later packets in the same GOP.
        let outside = Time::from_millis(60_000);
        let (index, frame) = preview.frame_at_with_index(outside).unwrap();
        assert!(!preview.index_is_windowed, "the partial index must expand before an outside seek");
        let expected = reference(&path, preview.index.time(index).secs() - 0.0005, preview.width, preview.height);
        assert_eq!(frame.as_slice(), expected.as_slice(), "expanded frame at {}s", outside.secs());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn partial_index_rejects_start_and_end_windows_that_cannot_bracket_the_target() {
        let dir = scratch("preview-window-bounds");
        let path = make_clip(&dir);
        assert!(pts_index_window(&path, Time::ZERO, 30.0).is_err());
        assert!(pts_index_window(&path, Time::from_millis(5_999), 30.0).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn check_exact(path: &Path, frames: &[usize]) {
        let mut src = VideoSource::open(path).unwrap();
        for &i in frames {
            let got = src.frame(i).unwrap();
            let want = reference(
                path,
                src.index.time(i).secs() - 0.0005,
                src.width,
                src.height,
            );
            assert!(got.as_slice() == want.as_slice(), "frame {i} differs");
        }
    }

    #[test]
    fn frames_match_accurate_seek() {
        let dir = scratch("exact");
        let path = make_clip(&dir);
        check_exact(
            &path,
            &[0, 1, 2, 31, 30, 179, 45, 46, 150, 3, 100, 101, 102],
        );
        let mut src = VideoSource::open(&path).unwrap();
        for i in 0..90 {
            src.frame(i).unwrap();
        }
        assert_eq!(src.restarts, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn decoder_args(src: &VideoSource, i: usize) -> (Vec<String>, Vec<String>) {
        let (cmd, _) = src.decoder_command(i);
        let mut args = cmd.get_args().map(|arg| arg.to_string_lossy().into_owned());
        let input = args.by_ref().take_while(|arg| arg != "-i").collect();
        let output = args.skip(1).collect();
        (input, output)
    }

    fn video_threads(args: &[String]) -> Vec<&str> {
        args.windows(2)
            .filter(|pair| pair[0] == "-threads:v")
            .map(|pair| pair[1].as_str())
            .collect()
    }

    #[test]
    fn interactive_mp4_seeks_without_reprobing_the_stream() {
        let dir = scratch("decode-profile");
        let path = make_clip(&dir);
        let mut preview = VideoSource::open(&path).unwrap();
        let mut export = VideoSource::open_for_export(&path).unwrap();
        let index = 118;
        let (preview_input, preview_output) = decoder_args(&preview, index);
        let (export_input, export_output) = decoder_args(&export, index);
        let cpus = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1);
        let expected_threads = cpus.min(12).to_string();
        let expected = reference(
            &path,
            preview.index.time(index).secs() - 0.0005,
            preview.width,
            preview.height,
        );
        assert!(
            preview.frame(index).unwrap().as_slice() == expected,
            "preview pixels differ"
        );
        assert!(
            export.frame(index).unwrap().as_slice() == expected,
            "export pixels differ"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            preview.restarts, 1,
            "the first decoder must deliver the correct frame"
        );
        assert!(
            preview_input.iter().any(|arg| arg == "-nofind_stream_info"),
            "{preview_input:?}"
        );
        assert!(
            !export_input.iter().any(|arg| arg == "-nofind_stream_info"),
            "{export_input:?}"
        );
        assert_eq!(
            video_threads(&preview_input),
            [expected_threads.as_str()],
            "preview decoder"
        );
        assert!(video_threads(&export_input).is_empty(), "{export_input:?}");
        assert_eq!(video_threads(&preview_output), ["1"], "preview output");
        assert_eq!(video_threads(&export_output), ["1"], "export output");
    }

    #[test]
    fn preview_decodes_vfr_with_tail_moov_and_dispatches_non_video_inputs() {
        let dir = scratch("preview-inputs");
        let make = |name: &str, args: &[&str]| {
            let path = dir.join(name);
            let out = Command::new("ffmpeg").args(["-nostdin", "-v", "error"]).args(args).arg(&path).output().unwrap();
            assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
            path
        };
        let video = make("vfr.mp4", &["-f", "lavfi", "-i", "testsrc2=size=64x48:rate=30:duration=3", "-vf", "select=not(mod(n\\,3))+not(mod(n\\,7))", "-fps_mode", "vfr", "-c:v", "libx264", "-g", "12", "-bf", "2"]);
        let mp4 = std::fs::read(&video).unwrap();
        let offset = |atom| mp4.windows(4).position(|p| p == atom).unwrap();
        assert!(offset(b"mdat") < offset(b"moov"));
        let mut src = VideoSource::open(&video).unwrap();
        assert_ne!(src.index.time(1) - src.index.time(0), src.index.time(3) - src.index.time(2));
        for i in [0, 12, 34, 1, 21] {
            src.park();
            let got = src.frame(i).unwrap();
            assert!(got.as_slice() == reference(&video, src.index.time(i).secs() - 0.0005, src.width, src.height));
        }

        let audio = make("audio-only.mp4", &["-f", "lavfi", "-i", "sine=duration=0.2", "-c:a", "aac"]);
        assert!(VideoSource::open(&audio).err().unwrap().to_string().contains("has no video"));
        let image = make("still.png", &["-f", "lavfi", "-i", "color=red:size=64x48", "-frames:v", "1", "-update", "1"]);
        let mut still = VideoSource::open(&image).unwrap();
        let (input, _) = decoder_args(&still, 0);
        assert!(input.iter().all(|a| a != "-nofind_stream_info"));
        assert!(video_threads(&input).is_empty(), "{input:?}");
        assert!(still.frame(0).unwrap().as_slice() == reference(&image, 0.0, 64, 48));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hevc_slice_threads_preserve_reordered_frames_at_seeks() {
        let dir = scratch("hevc");
        let path = dir.join("bframes.mov");
        let encoded = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=256x144:rate=30:duration=6",
                "-c:v", "libx265", "-x265-params", "pools=2:log-level=error:keyint=30:bframes=3", "-tag:v", "hvc1"])
            .arg(&path).output().unwrap();
        assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
        let preview = VideoSource::open(&path).unwrap();
        let export = VideoSource::open_for_export(&path).unwrap();
        check_exact(&path, &[29, 30, 31, 178, 179, 90, 91, 32]);
        std::fs::remove_dir_all(&dir).unwrap();
        let (preview_input, _) = decoder_args(&preview, 0);
        let (export_input, _) = decoder_args(&export, 0);
        assert!(preview_input.windows(2).any(|args| args == ["-thread_type", "slice"]));
        assert!(export_input.windows(2).any(|args| args == ["-hwaccel", "videotoolbox"]));
        assert_eq!(video_threads(&preview_input), ["8"]);
        assert!(video_threads(&export_input).is_empty(), "{export_input:?}");
    }

    #[test]
    fn restart_matches_sequential_pixels_after_edit_list() {
        let dir = scratch("edit-list");
        let path = make_clip(&dir);
        let trimmed = dir.join("trimmed.mov");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-ss", "0.7", "-i"])
            .arg(&path)
            .args(["-c", "copy", "-use_editlist", "1"])
            .arg(&trimmed)
            .status()
            .unwrap();
        assert!(status.success());

        // Decode without seeking, independently of the index and restart code.
        let linear = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&trimmed)
            .args([
                "-map",
                "0:v:0",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "nv12",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(linear.status.success());
        let mut src = VideoSource::open(&trimmed).unwrap();
        let frame_len = src.frame_len();
        assert_eq!(linear.stdout.len(), src.index.len() * frame_len);
        let expected = |i: usize| &linear.stdout[i * frame_len..(i + 1) * frame_len];
        for i in [0, 1, 8, 9, 10, 26, 38, 39, 40, 94, 111, 157, 158] {
            src.park();
            // Ask using a time that isn't itself a frame PTS.
            let t = src.index.time(i) + Time::from_millis(4);
            assert_eq!(src.index.nearest(t), i);
            assert!(
                expected(i) != expected(if i == 0 { 1 } else { i - 1 }),
                "test clip has indistinguishable neighboring frames at {i}"
            );
            let got = src.frame_at(t).unwrap();
            assert!(
                got.as_slice() == expected(i),
                "restart returned the wrong frame for {i}"
            );
            if i + 1 < src.index.len() {
                let following = src.frame(i + 1).unwrap();
                assert!(
                    following.as_slice() == expected(i + 1),
                    "forward decode after {i} is misaligned"
                );
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nonzero_start_time_preserves_frame_indices() {
        let dir = scratch("offset");
        let path = make_clip(&dir);
        let shifted = dir.join("shifted.mp4");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&path)
            .args(["-c", "copy", "-output_ts_offset", "2"])
            .arg(&shifted)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut src = VideoSource::open(&shifted).unwrap();
        assert_eq!(src.index.time(0), Time::from_millis(2000));
        for i in [0, 1, 31, 179, 45] {
            let got = src.frame(i).unwrap();
            let want = reference(&path, i as f64 / 30.0 - 0.0005, src.width, src.height);
            assert!(
                got.as_slice() == want.as_slice(),
                "frame {i} differs with nonzero start time"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn out_of_range_frame_is_an_error() {
        let dir = scratch("range");
        let path = make_clip(&dir);
        let mut src = VideoSource::open(&path).unwrap();
        src.frame(179).unwrap();
        assert!(src.frame(180).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn decoder_failure_includes_stderr() {
        let dir = scratch("failure");
        let path = make_clip(&dir);
        let mut src = VideoSource::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let error = src.frame(0).unwrap_err().to_string();
        assert!(error.contains("No such file or directory"), "{error}");
        assert!(src.decoders.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn moments_an_echo_asks_for_again_do_not_seek() {
        let dir = scratch("recent");
        let path = make_clip(&dir);
        let mut src = VideoSource::open(&path).unwrap();
        src.keep_recent();
        for i in 40..100 {
            for back in [0, 12, 8, 4] {
                let got = src.frame(i - back).unwrap();
                if i % 20 == 0 {
                    let want = reference(&path, src.index.time(i - back).secs() - 0.0005, src.width, src.height);
                    assert!(got.as_slice() == want.as_slice(), "frame {} differs", i - back);
                }
            }
        }
        assert!(src.restarts <= 2, "{} seeks", src.restarts);
        src.park();
        assert!(src.recent.is_none(), "a parked source keeps no pictures in memory");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn decoder_eof_is_an_error_and_retry_restarts() {
        let dir = scratch("retry");
        let path = make_clip(&dir);
        let mut src = VideoSource::open(&path).unwrap();
        src.frame(0).unwrap();
        src.decoders[0].child.kill().unwrap();
        src.decoders[0].child.wait().unwrap();
        assert!(src.frame(100).is_err());
        assert!(src.decoders.is_empty());
        let got = src.frame(100).unwrap();
        let want = reference(&path, 100.0 / 30.0 - 0.0005, src.width, src.height);
        assert!(got.as_slice() == want.as_slice());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pool_uses_cached_frames_and_replaces_the_lru_decoder() {
        let dir = scratch("pool");
        let path = make_clip(&dir);
        let mut src = VideoSource::open(&path).unwrap();
        let first = src.frame(0).unwrap();
        assert!(Arc::ptr_eq(&first, &src.frame(0).unwrap()));
        assert_eq!(src.restarts, 1);
        src.frame(179).unwrap();
        let replaced_pid = src.decoders[1].child.id();
        let one = src.frame(1).unwrap();
        assert_eq!(src.restarts, 2);
        src.frame(178).unwrap();
        assert_eq!(src.restarts, 3);
        assert!(!process_is_running(replaced_pid), "replaced decoder process is still running");
        assert_eq!(src.decoders.len(), 2);
        assert!(Arc::ptr_eq(&one, &src.frame(1).unwrap()));
        src.frame(179).unwrap();
        assert_eq!(src.restarts, 3);
        src.frame(0).unwrap();
        assert_eq!(src.restarts, 4);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dropping_source_terminates_decoder_process() {
        let dir = scratch("drop-source");
        let path = make_clip(&dir);
        let mut src = VideoSource::open(&path).unwrap();
        src.frame(0).unwrap();
        let pid = src.decoders[0].child.id();

        drop(src);

        assert!(!process_is_running(pid), "decoder process outlived its video source");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn odd_source_dimensions_are_rejected_before_decoding() {
        let dir = scratch("odd");
        let path = dir.join("odd.mp4");
        let output = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=321x181:rate=30:duration=1",
                "-c:v",
                "libx264",
                "-g",
                "15",
                "-bf",
                "2",
                "-pix_fmt",
                "yuv444p",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result = VideoSource::open(&path);
        assert!(result.is_err(), "odd NV12 source was accepted");
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("NV12 dimensions must be positive and even")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Random frames of the fixture's real sources against ffmpeg's accurate seek.
    #[test]
    #[ignore]
    fn fixture_sources_are_exact() {
        let dir = crate::probe::fixture_media_dir();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let entries = std::fs::read_dir(&dir)
            .unwrap_or_else(|err| panic!("read fixture media at {}: {err}", dir.display()));
        for entry in entries {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "mov") {
                continue;
            }
            let len = VideoSource::open(&path).unwrap().index.len();
            let mut picks: Vec<usize> = (0..12)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed % len as u64) as usize
                })
                .collect();
            picks.push(picks[0] + 1);
            picks.push(picks[0] + 40);
            check_exact(&path, &picks);
        }
    }

    #[test]
    fn fixture_decoder_reads_the_configured_media_directory() {
        let dir = scratch("fixture-path");
        let fixture = make_clip(&dir);
        let run = |path: &Path| {
            Command::new(std::env::current_exe().unwrap())
                .env("PLASTIC_FIXTURE_MEDIA", path)
                .args(["--exact", "video::tests::fixture_sources_are_exact", "--ignored"])
                .output().unwrap()
        };
        let missing = dir.join("missing fixtures");
        let failed = run(&missing);
        let expected = format!("read fixture media at {}", missing.display());
        std::fs::rename(fixture, dir.join("camera_C001.mov")).unwrap();
        let decoded = run(&dir);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(!failed.status.success() && String::from_utf8_lossy(&failed.stdout).contains(&expected));
        assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stdout));
    }
}

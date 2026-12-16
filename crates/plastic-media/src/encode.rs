use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::cancel::{Cancel, Cancelled};
use anyhow::{Context, bail, ensure};

#[path = "file_encode.rs"]
mod file_encode;
pub use file_encode::h264_file;
pub(crate) use file_encode::prores_proxy_file;
pub use crate::fast_h264::{
    FastH264Config, FastSegmentEncoder, FastSegmentInfo, is_available as fast_h264_available,
    mux_segments_to_mp4,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    #[default]
    H264,
    H264Mov,
    H264Mkv,
    Hevc,
    ProRes,
    /// VP9 + Opus in WebM (software encoder, slower).
    Vp9,
    /// ProRes 4444 with straight alpha, from RGBA frames whose alpha is kept.
    ProRes4444,
}

impl Codec {
    pub fn extension(self) -> &'static str {
        match self {
            Codec::H264 | Codec::Hevc => "mp4",
            Codec::ProRes | Codec::ProRes4444 | Codec::H264Mov => "mov",
            Codec::H264Mkv => "mkv",
            Codec::Vp9 => "webm",
        }
    }
}

/// The H.264 encoder export uses. `PLASTIC_H264_ENCODER=hardware|software` overrides the choice.
// ponytail: a core-count threshold. One VideoToolbox H.264 engine tops out near 270 fps at 1080p
// (measured on an M5 Pro, any number of sessions); x264 veryfast passes it from about 12 cores up
// and scores the same or better PSNR at the same bitrate. Measure per chip if this misjudges a Mac.
pub fn h264_encoder() -> &'static str {
    static CHOICE: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    CHOICE.get_or_init(|| {
        let has_x264 = || Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-encoders"]).stdin(Stdio::null()).output()
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(" libx264 "));
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        h264_encoder_for(std::env::var("PLASTIC_H264_ENCODER").ok().as_deref(), cores, has_x264)
    })
}

fn h264_encoder_for(choice: Option<&str>, cores: usize, has_x264: impl FnOnce() -> bool) -> &'static str {
    let software = match choice {
        Some("hardware") => false,
        Some("software") => true,
        _ => cfg!(not(target_os = "macos")) || cores >= 12,
    };
    if software && has_x264() { "libx264" } else { "h264_videotoolbox" }
}

#[cfg(test)]
#[test]
fn h264_encoder_follows_cores_override_and_availability() {
    assert_eq!(h264_encoder_for(None, 18, || true), "libx264");
    assert_eq!(h264_encoder_for(None, 18, || false), "h264_videotoolbox");
    assert_eq!(h264_encoder_for(Some("hardware"), 18, || true), "h264_videotoolbox");
    assert_eq!(h264_encoder_for(Some("software"), 4, || true), "libx264");
    #[cfg(target_os = "macos")]
    assert_eq!(h264_encoder_for(None, 8, || true), "h264_videotoolbox");
}

#[derive(Debug, Clone)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub audio: Option<PathBuf>,
    pub bitrate_mbps: u32,
    pub out: PathBuf,
    pub codec: Codec,
    /// Frames arrive as BT.709 limited-range NV12 instead of RGBA, so ffmpeg converts nothing.
    pub nv12: bool,
    /// HDR: frames arrive as BT.2020 HLG limited-range P010 (needs `nv12` and `Codec::Hevc`), and the
    /// file is 10-bit HEVC Main10 tagged BT.2020 / arib-std-b67, like an iPhone HDR clip.
    pub hlg: bool,
}

/// Writes frames to ffmpeg on its own thread, so rendering the next frame never waits for the pipe.
struct FrameWriter {
    frames: Option<std::sync::mpsc::SyncSender<Vec<u8>>>,
    spare: std::sync::mpsc::Receiver<Vec<u8>>,
    thread: Option<JoinHandle<std::io::Result<()>>>,
}

impl FrameWriter {
    fn new(mut stdin: ChildStdin) -> FrameWriter {
        let (frames, queued) = std::sync::mpsc::sync_channel::<Vec<u8>>(2);
        let (recycle, spare) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            for frame in queued {
                stdin.write_all(&frame)?;
                let _ = recycle.send(frame);
            }
            Ok(())
        });
        FrameWriter { frames: Some(frames), spare, thread: Some(thread) }
    }

    fn write_all(&mut self, frame: &[u8], cancel: Option<&Cancel>) -> std::io::Result<()> {
        let mut copy = self.spare.try_recv().unwrap_or_default();
        copy.clear();
        copy.extend_from_slice(frame);
        if cancel.is_none() {
            let sent = self.frames.as_ref().map(|frames| frames.send(copy));
            return match sent {
                Some(Ok(())) => Ok(()),
                _ => self.join().and(Err(std::io::ErrorKind::BrokenPipe.into())),
            };
        }

        loop {
            if cancel.is_some_and(Cancel::is_cancelled) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let sent = self.frames.as_ref().map(|frames| frames.try_send(copy));
            match sent {
                Some(Ok(())) => return Ok(()),
                None | Some(Err(std::sync::mpsc::TrySendError::Disconnected(_))) => {
                    return self.join().and(Err(std::io::ErrorKind::BrokenPipe.into()));
                }
                Some(Err(std::sync::mpsc::TrySendError::Full(frame))) => {
                    copy = frame;
                    match self.spare.recv_timeout(Duration::from_millis(10)) {
                        Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                            return self.join().and(Err(std::io::ErrorKind::BrokenPipe.into()));
                        }
                    }
                }
            }
        }
    }

    fn close(&mut self, cancel: Option<&Cancel>, child: &mut Child) -> std::io::Result<()> {
        self.frames.take();
        if let Some(cancel) = cancel {
            while self
                .thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
            {
                if cancel.is_cancelled() {
                    let _ = child.kill();
                    break;
                }
                let _ = self.spare.recv_timeout(Duration::from_millis(10));
            }
        }
        self.join()
    }

    fn join(&mut self) -> std::io::Result<()> {
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            Some(Err(_)) => Err(std::io::Error::other("frame writer panicked")),
            None => Ok(()),
        }
    }
}

pub struct Encoder {
    child: Child,
    stdin: Option<FrameWriter>,
    stderr: Option<JoinHandle<String>>,
    partial: PathBuf,
    out: PathBuf,
    frame_len: usize,
    frames: u64,
    done: bool,
    cancel: Option<Cancel>,
}

impl Encoder {
    pub fn spawn(cfg: &EncoderConfig) -> anyhow::Result<Encoder> {
        Self::spawn_inner(cfg, None, None, false)
    }

    pub fn spawn_with_cancel(cfg: &EncoderConfig, cancel: Cancel) -> anyhow::Result<Encoder> {
        Self::spawn_inner(cfg, Some(cancel), None, false)
    }

    pub fn spawn_review_segment(
        cfg: &EncoderConfig,
        cancel: Cancel,
    ) -> anyhow::Result<Encoder> {
        Self::spawn_inner(cfg, Some(cancel), None, true)
    }

    #[cfg(test)]
    fn spawn_with_command(
        cfg: &EncoderConfig,
        cancel: Cancel,
        command: Command,
    ) -> anyhow::Result<Encoder> {
        Self::spawn_inner(cfg, Some(cancel), Some(command), false)
    }

    fn spawn_inner(
        cfg: &EncoderConfig,
        cancel: Option<Cancel>,
        command: Option<Command>,
        review_segment: bool,
    ) -> anyhow::Result<Encoder> {
        if cfg.nv12 {
            ensure!(
                cfg.width > 0
                    && cfg.height > 0
                    && cfg.width.is_multiple_of(2)
                    && cfg.height.is_multiple_of(2),
                "NV12 dimensions must be positive and even, got {}x{}",
                cfg.width,
                cfg.height
            );
        }
        ensure!(!cfg.hlg || (cfg.nv12 && cfg.codec == Codec::Hevc), "HLG output needs YUV frames and the HEVC codec");
        static NEXT_PARTIAL: AtomicU64 = AtomicU64::new(0);
        let bitrate = cfg.bitrate_mbps;
        let maxrate = (bitrate * 3).div_ceil(2);
        let bufsize = bitrate * 2;
        let partial = {
            let mut name = cfg.out.clone().into_os_string();
            name.push(format!(
                ".{}.{}.{}.partial",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .context("partial timestamp")?
                    .as_nanos(),
                NEXT_PARTIAL.fetch_add(1, Ordering::Relaxed),
            ));
            PathBuf::from(name)
        };
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .with_context(|| format!("reserve {}", partial.display()))?;

        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", if cfg.hlg { "p010le" } else if cfg.nv12 { "nv12" } else { "rgba" }, "-s",
        ])
        .arg(format!("{}x{}", cfg.width, cfg.height))
        .args(["-r"])
        .arg(cfg.fps.to_string());
        if cfg.hlg {
            cmd.args(["-colorspace", "bt2020nc", "-color_range", "tv", "-color_primaries", "bt2020", "-color_trc", "arib-std-b67"]);
        } else if cfg.nv12 {
            // Untagged YUV makes ffmpeg insert a colour conversion that shifts every frame.
            cmd.args(["-colorspace", "bt709", "-color_range", "tv", "-color_primaries", "bt709", "-color_trc", "bt709"]);
        }
        cmd.args(["-i", "pipe:0"]);
        if let Some(audio) = &cfg.audio {
            cmd.arg("-i").arg(audio);
        }
        cmd.args(["-map", "0:v:0"]);
        if cfg.audio.is_some() {
            cmd.args(["-map", "1:a:0"]);
        }
        let pix_fmt = match cfg.codec {
            Codec::ProRes => "p210le",
            Codec::ProRes4444 => "yuva444p10le",
            Codec::H264 | Codec::H264Mov | Codec::H264Mkv | Codec::Hevc => "nv12",
            Codec::Vp9 => "yuv420p",
        };
        if !cfg.hlg && !(cfg.nv12 && pix_fmt == "nv12") {
            cmd.arg("-vf").arg(format!(
                "scale=out_color_matrix=bt709:out_range=tv,format={pix_fmt}"
            ));
        }
        match cfg.codec {
            Codec::H264 | Codec::H264Mov | Codec::H264Mkv => {
                match h264_encoder() {
                    "libx264" => {
                        cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high"]);
                        if review_segment {
                            cmd.args(["-x264-params", "sliced-threads=1"]);
                        }
                    }
                    hardware => {
                        cmd.args(["-c:v", hardware, "-profile:v", "high"]);
                    }
                };
            }
            Codec::Hevc if cfg.hlg => {
                cmd.args(["-c:v", "hevc_videotoolbox", "-profile:v", "main10", "-tag:v", "hvc1"]);
            }
            Codec::Hevc => {
                cmd.args(["-c:v", "hevc_videotoolbox", "-tag:v", "hvc1"]);
            }
            Codec::ProRes => {
                cmd.args(["-c:v", "prores_videotoolbox", "-profile:v", "3"]);
            }
            Codec::ProRes4444 => {
                cmd.args(["-c:v", "prores_ks", "-profile:v", "4", "-pix_fmt", "yuva444p10le"]);
            }
            Codec::Vp9 => {
                cmd.args(["-c:v", "libvpx-vp9", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1"]);
            }
        }
        if !matches!(cfg.codec, Codec::ProRes | Codec::ProRes4444) {
            cmd.args(["-b:v"])
                .arg(format!("{bitrate}M"))
                .args(["-maxrate"])
                .arg(format!("{maxrate}M"))
                .args(["-bufsize"])
                .arg(format!("{bufsize}M"));
        }
        let (primaries, trc, matrix) = if cfg.hlg { ("bt2020", "arib-std-b67", "bt2020nc") } else { ("bt709", "bt709", "bt709") };
        cmd.args(["-g"]).arg((2 * cfg.fps).to_string()).args([
            "-color_primaries", primaries, "-color_trc", trc, "-colorspace", matrix, "-color_range", "tv",
        ]);
        if cfg.audio.is_some() {
            match cfg.codec {
                Codec::ProRes | Codec::ProRes4444 => {
                    cmd.args(["-c:a", "pcm_s16le"]);
                }
                Codec::H264 | Codec::H264Mov | Codec::H264Mkv | Codec::Hevc => {
                    cmd.args(["-c:a", "aac", "-b:a", "192k"]);
                }
                Codec::Vp9 => {
                    cmd.args(["-c:a", "libopus", "-b:a", "160k"]);
                }
            }
        }
        match cfg.codec {
            Codec::ProRes | Codec::ProRes4444 | Codec::H264Mov => {
                cmd.args(["-f", "mov"]);
            }
            Codec::H264Mkv => {
                cmd.args(["-f", "matroska"]);
            }
            Codec::H264 | Codec::Hevc => {
                cmd.args(["-movflags", "+faststart", "-f", "mp4"]);
            }
            Codec::Vp9 => {
                cmd.args(["-f", "webm"]);
            }
        }
        cmd.arg(&partial);
        let mut cmd = command.unwrap_or(cmd);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_file(&partial);
                return Err(error).context("spawn ffmpeg");
            }
        };
        let stdin = child.stdin.take().context("ffmpeg stdin was not piped")?;
        let mut stderr_pipe = child.stderr.take().context("ffmpeg stderr was not piped")?;
        let stderr = std::thread::spawn(move || read_stderr_tail(&mut stderr_pipe));

        Ok(Encoder {
            child,
            stdin: Some(FrameWriter::new(stdin)),
            stderr: Some(stderr),
            partial,
            out: cfg.out.clone(),
            frame_len: cfg.width as usize * cfg.height as usize * if cfg.hlg { 6 } else if cfg.nv12 { 3 } else { 8 } / 2,
            frames: 0,
            done: false,
            cancel,
        })
    }

    pub fn write_frame(&mut self, rgba: &[u8]) -> anyhow::Result<()> {
        let expected = self.frame_len;
        ensure!(
            rgba.len() == expected,
            "frame is {} bytes, expected {}",
            rgba.len(),
            expected
        );
        let result = self
            .stdin
            .as_mut()
            .context("encoder stdin is closed")?
            .write_all(rgba, self.cancel.as_ref());
        if let Err(err) = result {
            let cancelled = self.cancel.as_ref().is_some_and(Cancel::is_cancelled);
            if cancelled {
                let stderr = self.terminate();
                return Err(anyhow::Error::new(Cancelled).context(format!(
                    "encoder cancelled after {} frames: {err}; ffmpeg stderr: {}",
                    self.frames,
                    tail_chars(&stderr, 4000)
                )));
            }
            self.stdin.take();
            let (stderr, wait_error, cancelled) = self.wait_after_writer_failure();
            if cancelled {
                return Err(anyhow::Error::new(Cancelled).context(format!(
                    "encoder cancelled after {} frames while waiting for ffmpeg: {}; ffmpeg stderr: {}",
                    self.frames,
                    wait_error.unwrap_or_else(|| err.to_string()),
                    tail_chars(&stderr, 4000)
                )));
            }
            bail!(
                "ffmpeg stopped accepting frames after {} frames: {err}; {}; ffmpeg stderr: {stderr}",
                self.frames,
                wait_error.unwrap_or_else(|| "ffmpeg exited".to_string())
            );
        }
        self.frames += 1;
        Ok(())
    }

    pub fn frames_written(&self) -> u64 {
        self.frames
    }

    pub fn finish(mut self) -> anyhow::Result<PathBuf> {
        let flushed = match self.stdin.take() {
            Some(mut stdin) => stdin
                .close(self.cancel.as_ref(), &mut self.child)
                .context("flush frames to ffmpeg"),
            None => Ok(()),
        };
        let status = self.wait_child();
        let reaped = status.is_ok();
        let stderr = self.join_stderr();
        if self.cancel.as_ref().is_some_and(Cancel::is_cancelled) {
            let _ = fs::remove_file(&self.partial);
            self.done = reaped;
            let flush_error = flushed
                .err()
                .map_or_else(String::new, |error| format!("; {error:#}"));
            return Err(anyhow::Error::new(Cancelled).context(format!(
                "encoder cancelled{flush_error}; ffmpeg stderr: {}",
                tail_chars(&stderr, 4000)
            )));
        }
        let failure = match (flushed, status) {
            (Ok(()), Ok(status)) if status.success() => {
                if let Some(cancel) = self.cancel.as_ref()
                    && let Err(error) = cancel.check()
                {
                    let _ = fs::remove_file(&self.partial);
                    self.done = reaped;
                    return Err(anyhow::Error::new(error).context(format!(
                        "encoder cancelled before publication; ffmpeg stderr: {}",
                        tail_chars(&stderr, 4000)
                    )));
                }
                fs::rename(&self.partial, &self.out).with_context(|| {
                    format!(
                        "rename {} to {}",
                        self.partial.display(),
                        self.out.display()
                    )
                })?;
                self.done = true;
                return Ok(self.out.clone());
            }
            (Ok(()), Ok(status)) => describe_status(status),
            (Err(err), _) | (_, Err(err)) => format!("{err:#}"),
        };
        let _ = fs::remove_file(&self.partial);
        self.done = reaped;
        bail!("ffmpeg failed ({failure}): {}", tail_chars(&stderr, 4000));
    }

    fn wait_child(&mut self) -> anyhow::Result<ExitStatus> {
        let Some(cancel) = self.cancel.as_ref() else {
            return self.child.wait().context("wait for ffmpeg");
        };
        loop {
            if cancel.is_cancelled() {
                let _ = self.child.kill();
                return self.child.wait().context("wait for cancelled ffmpeg");
            }
            if let Some(status) = self.child.try_wait().context("wait for ffmpeg")? {
                return Ok(status);
            }
            thread::park_timeout(Duration::from_millis(10));
        }
    }

    fn terminate(&mut self) -> String {
        let _ = self.child.kill();
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.close(None, &mut self.child);
        }
        let _ = self.child.wait();
        let stderr = self.join_stderr();
        let _ = fs::remove_file(&self.partial);
        self.done = true;
        stderr
    }

    fn wait_after_writer_failure(&mut self) -> (String, Option<String>, bool) {
        let status = self.wait_child();
        let cancelled = self.cancel.as_ref().is_some_and(Cancel::is_cancelled);
        let wait_error = match status {
            Ok(_) => None,
            Err(error) => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                Some(format!("wait for ffmpeg: {error}"))
            }
        };
        let stderr = self.join_stderr();
        let _ = fs::remove_file(&self.partial);
        self.done = wait_error.is_none();
        (stderr, wait_error, cancelled)
    }

    fn join_stderr(&mut self) -> String {
        self.stderr
            .take()
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default()
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let _ = self.child.kill();
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.close(None, &mut self.child);
        }
        let _ = self.child.wait();
        self.join_stderr();
        let _ = fs::remove_file(&self.partial);
    }
}

fn describe_status(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "terminated by signal".to_string(),
    }
}

fn tail_chars(s: &str, n: usize) -> &str {
    match s.char_indices().rev().nth(n - 1) {
        Some((i, _)) => &s[i..],
        None => s,
    }
}

pub(crate) fn read_stderr_tail(mut reader: impl Read) -> String {
    const LIMIT: usize = 16_000;
    let mut bytes = Vec::with_capacity(LIMIT + 4096);
    let mut chunk = [0; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&chunk[..n]);
                if bytes.len() > LIMIT {
                    bytes.drain(..bytes.len() - LIMIT);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 180;

    fn scratch(name: &str) -> anyhow::Result<PathBuf> {
        let dir = std::env::temp_dir().join(format!(
            "plastic-encode-{}-{name}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(&dir).context("create scratch dir")?;
        Ok(dir)
    }

    fn config(out: PathBuf) -> EncoderConfig {
        EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::ProRes,
            out,
            nv12: false,
            hlg: false,
        }
    }

    fn process_is_running(pid: u32) -> bool {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn stalled_child() -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", "printf 'stalled-child-marker\\n' >&2; exec sleep 30"]);
        command
    }

    fn receive_or_kill<T>(
        result: &std::sync::mpsc::Receiver<T>,
        worker: std::thread::JoinHandle<()>,
        pid: u32,
    ) -> T {
        match result.recv_timeout(Duration::from_secs(1)) {
            Ok(result) => {
                worker.join().unwrap();
                result
            }
            Err(error) => {
                let _ = Command::new("kill")
                    .args(["-KILL", &pid.to_string()])
                    .status();
                let _ = worker.join();
                panic!("encoder did not return promptly after cancellation: {error}");
            }
        }
    }

    #[test]
    fn hlg_output_is_main10_tagged_like_an_iphone_hdr_clip() -> anyhow::Result<()> {
        let dir = scratch("hlg")?;
        let out = dir.join("hlg.mp4");
        let cfg = EncoderConfig {
            width: 64, height: 64, fps: 30, audio: None, bitrate_mbps: 4, codec: Codec::Hevc, out: out.clone(), nv12: true, hlg: true,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        // P010: luma code 721 (HLG reference white), neutral chroma 512, each code in the high 10 bits.
        let frame: Vec<u8> = std::iter::repeat_n(721u16, 64 * 64).chain(std::iter::repeat_n(512u16, 64 * 32))
            .flat_map(|c| (c << 6).to_le_bytes()).collect();
        for _ in 0..10 {
            enc.write_frame(&frame)?;
        }
        enc.finish()?;
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries",
                "stream=codec_name,profile,codec_tag_string,pix_fmt,color_range,color_space,color_transfer,color_primaries", "-of", "csv=p=0"])
            .arg(&out).output()?;
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "hevc,Main 10,hvc1,yuv420p10le,tv,bt2020nc,arib-std-b67,bt2020");
        let y = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&out)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-"]).output()?.stdout;
        let luma = u16::from_le_bytes([y[2 * (32 * 64 + 32)], y[2 * (32 * 64 + 32) + 1]]);
        assert!(luma.abs_diff(721) <= 2, "decoded luma {luma}");
        Ok(())
    }

    #[test]
    fn hlg_output_rejects_rgba_frames_and_other_codecs() {
        for (nv12, codec) in [(false, Codec::Hevc), (true, Codec::H264)] {
            let cfg = EncoderConfig {
                width: 64, height: 64, fps: 30, audio: None, bitrate_mbps: 4, codec, out: std::env::temp_dir().join("never.mp4"), nv12, hlg: true,
            };
            assert!(Encoder::spawn(&cfg).is_err());
        }
    }

    #[test]
    fn encodes_frames_and_audio() -> anyhow::Result<()> {
        let dir = scratch("encodes")?;
        let tone = dir.join("tone.wav");
        let made = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=2",
                "-ac",
                "2",
                "-c:a",
                "pcm_f32le",
            ])
            .arg(&tone)
            .output()
            .context("run ffmpeg to make tone")?;
        anyhow::ensure!(made.status.success(), "tone generation failed");

        let out = dir.join("out.mp4");
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: Some(tone),
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: out.clone(),
            nv12: false,
            hlg: false,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        let partial = enc.partial.clone();
        for k in 0..120u32 {
            let px = [(k * 2) as u8, 128, (255 - k * 2) as u8, 255];
            enc.write_frame(&px.repeat((WIDTH * HEIGHT) as usize))?;
        }
        assert_eq!(enc.frames_written(), 120);
        let finished = enc.finish()?;

        assert_eq!(finished, out);
        assert!(out.exists());
        assert!(!partial.exists());

        let video = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=nb_read_frames,width,height,start_time",
                "-of",
                "json",
            ])
            .arg(&out)
            .output()
            .context("run ffprobe on video")?;
        let json: serde_json::Value =
            serde_json::from_slice(&video.stdout).context("parse ffprobe json")?;
        let stream = &json["streams"][0];
        assert_eq!(stream["nb_read_frames"], "120");
        assert_eq!(stream["width"], 320);
        assert_eq!(stream["height"], 180);
        let start: f64 = stream["start_time"]
            .as_str()
            .context("start_time missing")?
            .parse()
            .context("parse start_time")?;
        assert_eq!(start, 0.0);

        let audio = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=codec_name",
                "-of",
                "default=nw=1:nk=1",
            ])
            .arg(&out)
            .output()
            .context("run ffprobe on audio")?;
        assert_eq!(String::from_utf8(audio.stdout)?.trim(), "aac");
        Ok(())
    }

    #[test]
    fn wrong_frame_size_errors() -> anyhow::Result<()> {
        let dir = scratch("wrong-size")?;
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: dir.join("out.mp4"),
            nv12: false,
            hlg: false,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        assert!(enc.write_frame(&[0; 10]).is_err());
        Ok(())
    }

    #[test]
    fn nv12_rejects_odd_dimensions_before_spawning_ffmpeg() -> anyhow::Result<()> {
        let dir = scratch("odd-nv12")?;
        let cfg = EncoderConfig {
            width: WIDTH - 1,
            height: HEIGHT,
            fps: 60,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: dir.join("out.mp4"),
            nv12: true,
            hlg: false,
        };

        let error = match Encoder::spawn(&cfg) {
            Err(error) => error,
            Ok(encoder) => {
                drop(encoder);
                panic!("odd NV12 dimensions were accepted")
            }
        };

        assert!(error.to_string().contains("even"), "{error:#}");
        assert_eq!(fs::read_dir(&dir)?.count(), 0);
        Ok(())
    }

    #[test]
    fn drop_cleans_partial() -> anyhow::Result<()> {
        let dir = scratch("drop")?;
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: dir.join("out.mp4"),
            nv12: false,
            hlg: false,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        let partial = enc.partial.clone();
        enc.write_frame(&vec![0u8; (WIDTH * HEIGHT * 4) as usize])?;
        drop(enc);
        assert!(!partial.exists());
        Ok(())
    }

    #[test]
    fn failed_publication_removes_partial() -> anyhow::Result<()> {
        let dir = scratch("rename-failure")?;
        let out = dir.join("out.mp4");
        fs::create_dir(&out)?;
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: out.clone(),
            nv12: false,
            hlg: false,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        let partial = enc.partial.clone();
        enc.write_frame(&vec![0; (WIDTH * HEIGHT * 4) as usize])?;
        let err = enc.finish().unwrap_err();
        assert!(err.to_string().starts_with("rename "), "{err:#}");
        assert!(out.is_dir());
        assert!(!partial.exists());
        Ok(())
    }

    #[test]
    fn stderr_capture_is_bounded_and_preserves_the_tail() {
        let data = format!("{}final diagnostic", "x".repeat(1 << 20));
        let captured = read_stderr_tail(data.as_bytes());
        assert!(
            captured.len() <= 16_000,
            "captured {} stderr bytes",
            captured.len()
        );
        assert!(captured.ends_with("final diagnostic"));
    }

    #[test]
    fn cancelled_blocked_write_kills_child_and_preserves_stderr() -> anyhow::Result<()> {
        let dir = scratch("cancel-write")?;
        let mut cfg = config(dir.join("out.mov"));
        cfg.width = 1024;
        cfg.height = 1024;
        let cancel = Cancel::new();
        let mut encoder = Encoder::spawn_with_command(&cfg, cancel.clone(), stalled_child())?;
        let pid = encoder.child.id();
        let partial = encoder.partial.clone();
        let (ready, blocked) = std::sync::mpsc::sync_channel(0);
        let (finished, result) = std::sync::mpsc::channel();
        let frame = vec![0; encoder.frame_len];
        let worker = std::thread::spawn(move || {
            for _ in 0..3 {
                if let Err(error) = encoder.write_frame(&frame) {
                    let _ = finished.send(("write", false, format!("{error:#}"), partial.exists()));
                    return;
                }
            }
            if ready.send(()).is_err() {
                return;
            }
            let error = encoder.write_frame(&frame).unwrap_err();
            let report = (
                "write",
                crate::cancel::is_cancelled(&error),
                format!("{error:#}"),
                partial.exists(),
            );
            let _ = finished.send(report);
        });

        if blocked.recv_timeout(Duration::from_millis(100)).is_ok() {
            std::thread::sleep(Duration::from_millis(50));
        }
        cancel.cancel();
        let (phase, was_cancelled, message, partial_exists) =
            receive_or_kill(&result, worker, pid);

        assert_eq!(phase, "write");
        assert!(was_cancelled, "{message}");
        assert!(message.contains("stalled-child-marker"), "{message}");
        assert!(!partial_exists, "cancelled encode left its partial file");
        assert!(
            !process_is_running(pid),
            "cancelled encoder child is still running"
        );
        assert!(!cfg.out.exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn cancelled_finish_kills_child_and_joins_blocked_writer() -> anyhow::Result<()> {
        let dir = scratch("cancel-finish")?;
        let mut cfg = config(dir.join("out.mov"));
        cfg.width = 1024;
        cfg.height = 1024;
        let cancel = Cancel::new();
        let mut encoder = Encoder::spawn_with_command(&cfg, cancel.clone(), stalled_child())?;
        let pid = encoder.child.id();
        let partial = encoder.partial.clone();
        let frame = vec![0; encoder.frame_len];
        let (ready, blocked) = std::sync::mpsc::sync_channel(0);
        let (finished, result) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            if let Err(error) = encoder.write_frame(&frame) {
                let _ = finished.send(("write", false, format!("{error:#}"), partial.exists()));
                return;
            }
            if ready.send(()).is_err() {
                return;
            }
            let error = encoder.finish().unwrap_err();
            let report = (
                "finish",
                crate::cancel::is_cancelled(&error),
                format!("{error:#}"),
                partial.exists(),
            );
            let _ = finished.send(report);
        });

        if blocked.recv_timeout(Duration::from_millis(100)).is_ok() {
            std::thread::sleep(Duration::from_millis(50));
        }
        cancel.cancel();
        let (phase, was_cancelled, message, partial_exists) =
            receive_or_kill(&result, worker, pid);

        assert_eq!(phase, "finish");
        assert!(was_cancelled, "{message}");
        assert!(message.contains("stalled-child-marker"), "{message}");
        assert!(!partial_exists, "cancelled encode left its partial file");
        assert!(
            !process_is_running(pid),
            "cancelled encoder child is still running"
        );
        assert!(!cfg.out.exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn writer_failure_waits_for_child_and_preserves_stderr() -> anyhow::Result<()> {
        let dir = scratch("writer-failure")?;
        let cfg = config(dir.join("out.mov"));
        let mut command = Command::new("sh");
        command.args(["-c", "printf 'writer-failure-marker\\n' >&2; exit 23"]);
        let mut encoder = Encoder::spawn_with_command(&cfg, Cancel::new(), command)?;
        let pid = encoder.child.id();
        let partial = encoder.partial.clone();
        let frame = vec![0; encoder.frame_len];
        let error = (0..100)
            .find_map(|_| encoder.write_frame(&frame).err())
            .expect("failed child continued accepting frames");

        assert!(
            format!("{error:#}").contains("writer-failure-marker"),
            "{error:#}"
        );
        assert!(!partial.exists());
        assert!(!process_is_running(pid));
        assert!(!cfg.out.exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn failed_encode_preserves_destination_and_allows_retry() -> anyhow::Result<()> {
        let dir = scratch("retry")?;
        let out = dir.join("out.mp4");
        fs::write(&out, b"previous successful export")?;
        let mut cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: Some(dir.join("missing-audio.wav")),
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: out.clone(),
            nv12: false,
            hlg: false,
        };
        let frame = vec![0; (WIDTH * HEIGHT * 4) as usize];
        let mut enc = Encoder::spawn(&cfg)?;
        let partial = enc.partial.clone();
        enc.write_frame(&frame)?;
        let error = enc.finish().unwrap_err();
        assert!(error.to_string().contains("missing-audio.wav"), "{error:#}");
        assert_eq!(fs::read(&out)?, b"previous successful export");
        assert!(!partial.exists());
        cfg.audio = None;
        let mut enc = Encoder::spawn(&cfg)?;
        let partial = enc.partial.clone();
        enc.write_frame(&frame)?;
        assert_eq!(enc.finish()?, out);
        assert!(fs::metadata(&out)?.len() > 100);
        assert!(!partial.exists());
        Ok(())
    }

    #[test]
    fn existing_partial_is_not_overwritten() -> anyhow::Result<()> {
        let dir = scratch("existing-partial")?;
        let sentinel = dir.join("out.mp4.partial");
        fs::write(&sentinel, b"unrelated interrupted export")?;
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: dir.join("out.mp4"),
            nv12: false,
            hlg: false,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        enc.write_frame(&vec![0; (WIDTH * HEIGHT * 4) as usize])?;
        enc.finish()?;
        assert_eq!(fs::read(&sentinel)?, b"unrelated interrupted export");
        Ok(())
    }

    #[test]
    fn concurrent_encoders_have_independent_partial_files() -> anyhow::Result<()> {
        let dir = scratch("concurrent")?;
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::H264,
            out: dir.join("out.mp4"),
            nv12: false,
            hlg: false,
        };
        let first = Encoder::spawn(&cfg)?;
        let second = Encoder::spawn(&cfg)?;
        assert_ne!(first.partial, second.partial);
        Ok(())
    }

    fn make_tone(dir: &std::path::Path) -> anyhow::Result<PathBuf> {
        let tone = dir.join("tone.wav");
        let made = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=2",
                "-ac",
                "2",
                "-c:a",
                "pcm_f32le",
            ])
            .arg(&tone)
            .output()
            .context("run ffmpeg to make tone")?;
        anyhow::ensure!(made.status.success(), "tone generation failed");
        Ok(tone)
    }

    fn probe_stream(path: &std::path::Path, select: &str, entries: &str) -> anyhow::Result<String> {
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", select])
            .args(["-show_entries", entries, "-of", "default=nw=1:nk=1"])
            .arg(path)
            .output()
            .context("run ffprobe")?;
        Ok(String::from_utf8(out.stdout)?.trim().to_string())
    }

    #[test]
    fn hevc_encodes() -> anyhow::Result<()> {
        let dir = scratch("hevc")?;
        let tone = make_tone(&dir)?;
        let out = dir.join("out.mp4");
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: Some(tone),
            bitrate_mbps: 4,
            codec: Codec::Hevc,
            out: out.clone(),
            nv12: false,
            hlg: false,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        for k in 0..60u32 {
            let px = [(k * 4) as u8, 128, (255 - k * 4) as u8, 255];
            enc.write_frame(&px.repeat((WIDTH * HEIGHT) as usize))?;
        }
        assert_eq!(enc.finish()?, out);

        assert_eq!(probe_stream(&out, "v:0", "stream=codec_name")?, "hevc");
        assert_eq!(probe_stream(&out, "v:0", "stream=nb_read_frames")?, "60");
        assert_eq!(probe_stream(&out, "a:0", "stream=codec_name")?, "aac");
        Ok(())
    }

    #[test]
    fn prores_encodes() -> anyhow::Result<()> {
        let dir = scratch("prores")?;
        let tone = make_tone(&dir)?;
        let out = dir.join("out.mov");
        let cfg = EncoderConfig {
            width: WIDTH,
            height: HEIGHT,
            fps: 60,
            audio: Some(tone),
            bitrate_mbps: 4,
            codec: Codec::ProRes,
            out: out.clone(),
            nv12: false,
            hlg: false,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        for k in 0..30u32 {
            let px = [(k * 8) as u8, 128, (255 - k * 8) as u8, 255];
            enc.write_frame(&px.repeat((WIDTH * HEIGHT) as usize))?;
        }
        assert_eq!(enc.finish()?, out);

        assert_eq!(probe_stream(&out, "v:0", "stream=codec_name")?, "prores");
        assert_eq!(probe_stream(&out, "a:0", "stream=codec_name")?, "pcm_s16le");
        Ok(())
    }
}

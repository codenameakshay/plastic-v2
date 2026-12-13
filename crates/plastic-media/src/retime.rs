//! Optical-flow intermediates: frames between source frames from VideoToolbox, cached as all-intra video
//! beside the proxies and decoded by `VideoSource` like any other file.
use crate::cancel::Cancel;
use crate::encode::read_stderr_tail;
use crate::video::VideoSource;
use crate::visual_insights::{Scratch, private_dir};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const HELPER: &str = include_str!("../../../tools/vision/retime.swift");

/// One output frame: source frame `a` when `phase` is 0, else the flow frame `phase` of the way from `a` to `b`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Pick {
    pub a: usize,
    pub b: usize,
    pub phase: f32,
}

/// The frames of one intermediate, played at `fps` from local time 0. Indices are into the
/// source's frame index (`probe::pts_index_cached`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Request {
    pub source: PathBuf,
    pub fps: u32,
    pub frames: Vec<Pick>,
}

fn helper_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| blake3::hash(HELPER.as_bytes()).to_hex().to_string())
}

impl Request {
    /// Where this request's intermediate lives for the project in `dir`. The name carries the source
    /// fingerprint, the request and the helper version, so a changed source never matches.
    pub fn target(&self, dir: &Path) -> Result<PathBuf> {
        let mut key = blake3::Hasher::new();
        key.update(crate::proxy::fingerprint(&self.source)?.as_bytes());
        key.update(helper_version().as_bytes());
        key.update(&serde_json::to_vec(self)?);
        Ok(crate::proxy::cache_root(dir)?.join("retime").join(format!("flow-v2-{}.mov", key.finalize().to_hex())))
    }

    /// The intermediate when it is built for the source as it is now.
    pub fn cached(&self, dir: &Path) -> Option<PathBuf> {
        let path = self.target(dir).ok()?;
        path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0).then_some(path)
    }

    /// Builds the intermediate unless it is cached. Cancellable; the file appears atomically.
    pub fn build(&self, dir: &Path, cancel: &Cancel) -> Result<PathBuf> {
        cancel.check()?;
        ensure!(!self.frames.is_empty() && self.fps > 0, "a flow intermediate needs frames");
        let target = self.target(dir)?;
        let cache = target.parent().context("flow cache parent")?;
        fs::create_dir_all(cache.parent().context("proxy cache")?).context("create proxy cache")?;
        private_dir(cache, false)?;
        let lock = OpenOptions::new().write(true).create(true).truncate(false).open(cache.join(".lock"))?;
        loop {
            cancel.check()?;
            match lock.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
                Err(fs::TryLockError::Error(error)) => return Err(error).context("lock flow cache"),
            }
        }
        if let Some(path) = self.cached(dir) {
            return Ok(path);
        }
        let stage = Scratch::new(cache)?;
        let mut source = VideoSource::open_for_export(&self.source)?;
        let (width, height, hlg) = (source.width, source.height, source.hlg);
        let raw = stage.0.join("frames.nv12");
        // ponytail: raw NV12 staging costs 3 MB per 1080p frame on disk; stream into the encoder if long clips need it.
        let mut out = BufWriter::new(File::create(&raw).context("create flow staging file")?);
        let mut flow = None;
        let mut picks = self.frames.iter().peekable();
        while let Some(&first) = picks.next() {
            cancel.check()?;
            if first.phase <= 0.0 || first.a == first.b {
                out.write_all(&source.frame(first.a)?)?;
                continue;
            }
            if first.phase == 1.0 {
                out.write_all(&source.frame(first.b)?)?;
                continue;
            }
            let mut phases = vec![first.phase];
            while let Some(next) = picks.next_if(|p| p.a == first.a && p.b == first.b && p.phase > 0.0 && p.phase < 1.0) {
                phases.push(next.phase);
            }
            let (a, b) = (source.frame(first.a)?, source.frame(first.b)?);
            let flow = match &mut flow {
                Some(flow) => flow,
                None => flow.insert(Flow::start(width, height, cancel)?),
            };
            for frame in flow.between(&a, &b, &phases)? {
                out.write_all(&frame)?;
            }
        }
        if let Some(flow) = flow {
            flow.finish(cancel)?;
        }
        out.into_inner().map_err(|e| e.into_error()).context("write flow staging file")?.sync_all()?;
        drop(source);
        let staged = stage.0.join("flow.mov");
        let (size, rate, frames) = (format!("{width}x{height}"), self.fps.to_string(), self.frames.len());
        crate::encode::prores_proxy_file(&staged, |_| {
            let mut command = Command::new("ffmpeg");
            command.args(["-nostdin", "-v", "error", "-f", "rawvideo", "-pix_fmt", "nv12", "-s", &size, "-framerate", &rate]);
            if hlg {
                command.args(["-colorspace", "bt2020nc", "-color_range", "tv", "-color_primaries", "bt2020", "-color_trc", "arib-std-b67"]);
            }
            command.arg("-i")
                .arg(&raw)
                .args(["-an", "-map_metadata", "-1", "-video_track_timescale", &rate]);
            if hlg {
                command.args(["-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc", "-color_range", "tv"]);
            }
            command.stdin(Stdio::null());
            Ok(command)
        }, |path| {
            let index = crate::probe::pts_index(path)?;
            ensure!(index.len() == frames && index.keyframes.len() == frames, "flow intermediate has {} of {frames} frames", index.len());
            Ok(())
        }).context("encode flow intermediate")?;
        cancel.check()?;
        ensure!(self.target(dir)? == target, "source changed while its flow frames were built; retry");
        File::open(&staged)?.sync_all()?;
        fs::rename(&staged, &target).context("publish flow intermediate")?;
        Ok(target)
    }
}

/// The compiled helper, built once per helper version like the stabilization tracker.
fn helper(cancel: &Cancel) -> Result<PathBuf> {
    ensure!(cfg!(target_os = "macos"), "Optical-flow frames need macOS.");
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).context("Set HOME to an absolute path.")?;
    let dir = home.join("Library/Caches/plastic/retime");
    private_dir(&dir, true)?;
    let bin = dir.join(format!("flow-{}", helper_version()));
    if bin.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0 && m.permissions().mode() & 0o122 == 0o100) {
        return Ok(bin);
    }
    let stage = Scratch::new(&dir)?;
    let source = stage.0.join("main.swift");
    let compiled = stage.0.join("flow");
    fs::write(&source, HELPER)?;
    let mut swiftc = Worker(Command::new("swiftc")
        .args(["-O", "-module-cache-path"]).arg(stage.0.join("modules"))
        .arg(source).arg("-o").arg(&compiled)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().context("run swiftc (install Xcode command line tools)")?);
    let status = swiftc.finish(cancel)?;
    ensure!(status.success(), "Build the optical-flow helper: swiftc failed ({status}). Check the Xcode command line tools.");
    fs::set_permissions(&compiled, fs::Permissions::from_mode(0o700))?;
    fs::rename(compiled, &bin).context("install optical-flow helper")?;
    Ok(bin)
}

struct Worker(Child);

impl Worker {
    fn finish(&mut self, cancel: &Cancel) -> Result<std::process::ExitStatus> {
        loop {
            cancel.check()?;
            if let Some(status) = self.0.try_wait()? { return Ok(status); }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// The running helper. Requests and replies alternate, so neither pipe can fill while the other waits.
struct Flow {
    worker: Worker,
    stderr: Option<std::thread::JoinHandle<String>>,
    frame_len: usize,
}

impl Flow {
    fn start(width: u32, height: u32, cancel: &Cancel) -> Result<Flow> {
        let mut worker = Worker(Command::new(helper(cancel)?)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().context("start optical-flow helper")?);
        let stderr = worker.0.stderr.take().context("helper stderr")?;
        let stderr = Some(std::thread::spawn(move || read_stderr_tail(stderr)));
        let mut flow = Flow { worker, stderr, frame_len: width as usize * height as usize * 3 / 2 };
        flow.send(format!("{width} {height}\n").as_bytes())?;
        Ok(flow)
    }

    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        let stdin = self.worker.0.stdin.as_mut().context("helper stdin")?;
        if stdin.write_all(bytes).is_err() {
            bail!("optical-flow helper stopped: {}", self.diagnostic());
        }
        Ok(())
    }

    fn diagnostic(&mut self) -> String {
        let _ = self.worker.0.kill();
        let _ = self.worker.0.wait();
        self.stderr.take().and_then(|t| t.join().ok()).unwrap_or_default().trim().to_string()
    }

    fn between(&mut self, a: &[u8], b: &[u8], phases: &[f32]) -> Result<Vec<Vec<u8>>> {
        let line: Vec<String> = std::iter::once(phases.len().to_string()).chain(phases.iter().map(f32::to_string)).collect();
        self.send(format!("{}\n", line.join(" ")).as_bytes())?;
        self.send(a)?;
        self.send(b)?;
        self.worker.0.stdin.as_mut().context("helper stdin")?.flush()?;
        let stdout = self.worker.0.stdout.as_mut().context("helper stdout")?;
        let mut frames = Vec::with_capacity(phases.len());
        for _ in phases {
            let mut frame = vec![0; self.frame_len];
            if stdout.read_exact(&mut frame).is_err() {
                bail!("optical-flow helper stopped: {}", self.diagnostic());
            }
            frames.push(frame);
        }
        Ok(frames)
    }

    fn finish(mut self, cancel: &Cancel) -> Result<()> {
        drop(self.worker.0.stdin.take());
        let status = self.worker.finish(cancel)?;
        let tail = self.stderr.take().and_then(|t| t.join().ok()).unwrap_or_default();
        ensure!(status.success(), "optical-flow helper failed: {}", tail.trim());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::time::Time;

    #[test]
    fn review_flow_can_cancel_while_another_build_holds_the_cache_lock() {
        let stage = Scratch::new(&std::env::temp_dir()).unwrap();
        let project = stage.0.join("project.plastic");
        fs::create_dir(&project).unwrap();
        let source = stage.0.join("unused-until-lock");
        File::create(&source).unwrap();
        let request = Request { source, fps: 30, frames: vec![Pick { a: 0, b: 0, phase: 0.0 }] };
        let target = request.target(&project).unwrap();
        let cache = target.parent().unwrap();
        fs::create_dir_all(cache).unwrap();
        let lock = File::create(cache.join(".lock")).unwrap();
        lock.lock().unwrap();
        let cancel = Cancel::new();
        let (send, recv) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| send.send(request.build(&project, &cancel)).unwrap());
            let pending = recv.recv_timeout(Duration::from_millis(100));
            cancel.cancel();
            let result = recv.recv_timeout(Duration::from_millis(500));
            lock.unlock().unwrap();
            assert!(matches!(pending, Err(std::sync::mpsc::RecvTimeoutError::Timeout)));
            let error = result.expect("a cancelled request waited for the other build").unwrap_err();
            assert!(crate::cancel::is_cancelled(&error), "{error:#}");
        });
        assert!(!target.exists());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn review_flow_endpoint_copies_the_later_vfr_frame() {
        let stage = Scratch::new(&std::env::temp_dir()).unwrap();
        let project = stage.0.join("project.plastic");
        fs::create_dir(&project).unwrap();
        let source = stage.0.join("vfr.mp4");
        let encoded = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "nullsrc=s=320x180:r=2:d=1.5",
                "-vf", "geq=lum='16+200*gte(N,1)':cb=128:cr=128,select='not(eq(n,1))'", "-fps_mode", "vfr",
                "-c:v", "libx264", "-qp", "0", "-bf", "0", "-pix_fmt", "yuv420p"])
            .arg(&source).output().unwrap();
        assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
        let video = VideoSource::open(&source).unwrap();
        let (a, b, phase) = crate::video::bracket(&video.index, Time::from_millis(1000) - Time(1));
        assert_eq!((a, b, phase), (0, 1, 1.0));
        let request = Request { source, fps: 30, frames: vec![Pick { a, b, phase }] };
        let path = request.build(&project, &Cancel::new()).unwrap();
        let sample = VideoSource::open(&path).unwrap().frame(0).unwrap()[0];
        assert!((210..=222).contains(&sample), "expected the bright later frame, got luma {sample}");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn flow_intermediate_preserves_hlg_tags() -> Result<()> {
        let stage = Scratch::new(&std::env::temp_dir())?;
        let project = stage.0.join("project.plastic");
        fs::create_dir(&project)?;
        let source = stage.0.join("hlg.mp4");
        let cfg = crate::encode::EncoderConfig {
            width: 16,
            height: 16,
            fps: 10,
            audio: None,
            bitrate_mbps: 4,
            codec: crate::encode::Codec::Hevc,
            out: source.clone(),
            nv12: true,
            hlg: true,
        };
        let mut enc = crate::encode::Encoder::spawn(&cfg)?;
        let frame: Vec<u8> = std::iter::repeat_n(721u16, 16 * 16)
            .chain(std::iter::repeat_n(512u16, 16 * 8))
            .flat_map(|c| (c << 6).to_le_bytes())
            .collect();
        enc.write_frame(&frame)?;
        enc.write_frame(&frame)?;
        enc.finish()?;
        let mov = Request {
            source,
            fps: 10,
            frames: vec![Pick { a: 0, b: 0, phase: 0.0 }, Pick { a: 1, b: 1, phase: 0.0 }],
        }.build(&project, &Cancel::new())?;
        assert!(crate::probe::probe(&mov)?.video.unwrap().is_hlg());
        assert!(VideoSource::open(&mov)?.hlg);
        Ok(())
    }
}

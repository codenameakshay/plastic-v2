use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::cancel::{Cancel, Cancelled};
use anyhow::{Context, Result, bail};
use plastic_core::time::Time;
use serde_json::{Value, json};

mod browser_scratch;
pub use browser_scratch::BrowserScratch;

const STDERR_TAIL_BYTES: usize = 64 * 1024;
const DRAW_DEADLINE: Duration = Duration::from_secs(12);
const DRAW_WATCHDOG_GRACE: Duration = Duration::from_secs(5);
// Upper bound of the sidecar's 10s, 30s, and (at most) 120s attempts.
const MAX_DRAW_BUDGET_MS: u64 = 160_000;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_IMAGE_BYTES_PER_GRAPHIC: u64 = 32 * 1024 * 1024;

/// Legacy path used by parity fixtures. Rendering resolves via browser.mjs.
pub fn chrome_path() -> PathBuf {
    let override_path = std::env::var_os("PLASTIC_CHROME");
    let home = std::env::var_os("HOME");
    resolve_chrome(override_path.as_deref(), home.as_deref())
}

pub fn resolve_chrome(override_path: Option<&OsStr>, home: Option<&OsStr>) -> PathBuf {
    resolve_chrome_with_fallback(
        override_path,
        home,
        Path::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
    )
}

fn resolve_chrome_with_fallback(override_path: Option<&OsStr>, home: Option<&OsStr>, installed: &Path) -> PathBuf {
    if let Some(path) = override_path.filter(|path| !path.is_empty()) {
        return path.into();
    }
    let managed = Path::new(home.unwrap_or_default()).join(
        "Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell",
    );
    if !executable(&managed) && executable(installed) {
        return installed.into();
    }
    managed
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

fn validate_image_assets(clip: &CodeClip<'_>) -> Result<()> {
    let mut image_bytes = 0;
    for (name, asset) in clip.assets.iter().filter(|(_, asset)| asset.video.is_none()) {
        let size = fs::metadata(&asset.path)
            .with_context(|| format!("read image asset {name} ({})", asset.path.display()))?.len();
        if size > MAX_IMAGE_BYTES {
            bail!("image asset {name} exceeds 8 MiB; use a smaller image");
        }
        image_bytes += size;
        if image_bytes > MAX_IMAGE_BYTES_PER_GRAPHIC {
            bail!("image assets exceed 32 MiB for this graphic; use smaller images");
        }
    }
    Ok(())
}

struct DrawDeadline {
    limit: Mutex<Duration>,
    until: Mutex<Option<Instant>>,
    expired: AtomicBool,
}

impl DrawDeadline {
    fn arm(&self) -> DrawRequest<'_> {
        let limit = *self.limit.lock().unwrap();
        *self.until.lock().unwrap() = Some(Instant::now() + limit);
        DrawRequest(self)
    }

    fn expire_if_due(&self) -> bool {
        let until = self.until.lock().unwrap();
        let due = until.is_some_and(|end| Instant::now() >= end);
        if due {
            self.expired.store(true, Ordering::SeqCst);
        }
        due
    }
}

struct DrawRequest<'a>(&'a DrawDeadline);

impl Drop for DrawRequest<'_> {
    fn drop(&mut self) {
        *self.0.until.lock().unwrap() = None;
    }
}

/// A project media file a graphic draws: an image, or a video whose frame is supplied per `frame` call.
#[derive(Clone)]
pub struct AssetImage {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub video: Option<VideoAsset>,
    /// Supplied per `frame` as the person cut out on transparency.
    pub matte: bool,
}

#[derive(Clone, Copy)]
pub struct VideoAsset {
    pub duration: f64,
    pub offset: f64,
    pub looping: bool,
}

#[derive(Clone)]
pub struct CodeClip<'a> {
    pub source: &'a str,
    pub width: u32,
    pub height: u32,
    /// The project's frame rate, handed to the graphic as `fps` and used for its `frame` input.
    pub fps: u32,
    pub assets: BTreeMap<String, AssetImage>,
}

pub struct CodeRenderer {
    sidecar: Arc<Mutex<Sidecar>>,
    stdin: Option<BufWriter<ChildStdin>>,
    stdout: BufReader<ChildStdout>,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
    watcher: Option<std::thread::JoinHandle<()>>,
    cancel: Cancel,
    done: Arc<AtomicBool>,
    deadline: Option<Arc<DrawDeadline>>,
    /// The open clip's frame rate; `frame_request` derives the integer `frame` from it.
    fps: u32,
}

struct Sidecar {
    child: Child,
    browser_scratch: Option<BrowserScratch>,
}

impl Sidecar {
    fn stop(&mut self) {
        stop_sidecar(&mut self.child);
        drop(self.browser_scratch.take());
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        self.stop();
    }
}

impl CodeRenderer {
    pub fn spawn(repo_root: &Path, cancel: &Cancel) -> Result<CodeRenderer> {
        Self::spawn_with_mode(repo_root, cancel, false, None)
    }

    pub fn spawn_preview(repo_root: &Path, cancel: &Cancel) -> Result<CodeRenderer> {
        Self::spawn_with_mode(repo_root, cancel, true, None)
    }

    pub fn spawn_for_check(repo_root: &Path, cancel: &Cancel, scratch: &Path) -> Result<CodeRenderer> {
        Self::spawn_with_mode(repo_root, cancel, false, Some((scratch, DRAW_DEADLINE)))
    }

    fn spawn_with_mode(repo_root: &Path, cancel: &Cancel, preview: bool, check: Option<(&Path, Duration)>) -> Result<CodeRenderer> {
        cancel.check()?;
        let entry = if preview { "preview.mjs" } else { "render.mjs" };
        let script = repo_root.join("tools/code-render").join(entry);
        let mut command = Command::new("node");
        if let Some((scratch, _)) = check {
            command.env("TMPDIR", scratch);
        }
        let browser_scratch = BrowserScratch::for_command(&mut command)?;
        command.arg(&script);
        if check.is_some() {
            command.arg("--draw-check");
        }
        let child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("spawn node {}", script.display()))?;
        Self::attach_owned(child, cancel, check.map(|(_, limit)| limit), Some(browser_scratch))
    }

    #[cfg(test)]
    fn attach(child: Child, cancel: &Cancel, limit: Option<Duration>) -> Result<Self> {
        Self::attach_owned(child, cancel, limit, None)
    }

    fn attach_owned(
        child: Child,
        cancel: &Cancel,
        limit: Option<Duration>,
        browser_scratch: Option<BrowserScratch>,
    ) -> Result<Self> {
        let mut sidecar = Sidecar { child, browser_scratch };
        let stdin = sidecar.child.stdin.take().context("code renderer stdin")?;
        let stdout = sidecar.child.stdout.take().context("code renderer stdout")?;
        let mut stderr_pipe = sidecar.child.stderr.take().context("code renderer stderr")?;

        let stderr = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&stderr);
        let stderr_thread = std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = stderr_pipe.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let mut buf = sink.lock().unwrap_or_else(|e| e.into_inner());
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > STDERR_TAIL_BYTES {
                    let cut = buf.len() - STDERR_TAIL_BYTES;
                    buf.drain(..cut);
                }
            }
        });

        let sidecar = Arc::new(Mutex::new(sidecar));
        let done = Arc::new(AtomicBool::new(false));
        let watcher_sidecar = Arc::clone(&sidecar);
        let watcher_done = Arc::clone(&done);
        let watcher_cancel = cancel.clone();
        let deadline = limit.map(|limit| Arc::new(DrawDeadline {
            limit: Mutex::new(limit),
            until: Mutex::new(None),
            expired: AtomicBool::new(false),
        }));
        let startup = deadline.as_deref().map(DrawDeadline::arm);
        let watcher_deadline = deadline.clone();
        let watcher = std::thread::spawn(move || {
            while !watcher_done.load(Ordering::SeqCst) {
                if watcher_cancel.is_cancelled()
                    || watcher_deadline.as_deref().is_some_and(DrawDeadline::expire_if_due)
                {
                    watcher_sidecar.lock().unwrap_or_else(|e| e.into_inner()).stop();
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        });

        let mut renderer = CodeRenderer {
            sidecar,
            stdin: Some(BufWriter::new(stdin)),
            stdout: BufReader::new(stdout),
            stderr,
            stderr_thread: Some(stderr_thread),
            watcher: Some(watcher),
            cancel: cancel.clone(),
            done,
            deadline: deadline.clone(),
            fps: 30,
        };
        let mut line = String::new();
        let read = renderer
            .stdout
            .read_line(&mut line)
            .context("read code renderer ready line")
            .map_err(|e| renderer.with_stderr(e))?;
        if read == 0 {
            return Err(renderer.with_stderr(anyhow::anyhow!("code renderer exited before ready")));
        }
        drop(startup);
        renderer.check_deadline()?;
        let ready: Value = serde_json::from_str(line.trim_end())
            .context("parse code renderer ready line")
            .map_err(|e| renderer.with_stderr(e))?;
        if ready["ok"] != true || ready["ready"] != true {
            return Err(renderer.with_stderr(anyhow::anyhow!(
                "code renderer failed to start: {}",
                error_text(&ready)
            )));
        }
        if let (Some(deadline), Some(ms)) = (&deadline, ready["checkBudgetMs"].as_u64()) {
            // Let Node finish all timed attempts before the unresponsive-sidecar watchdog fires.
            anyhow::ensure!((1..=MAX_DRAW_BUDGET_MS).contains(&ms), "invalid code draw check budget: {ms}ms");
            *deadline.limit.lock().unwrap() = Duration::from_millis(ms) + DRAW_WATCHDOG_GRACE;
        }
        cancel.check()?;
        Ok(renderer)
    }

    pub fn open(&mut self, clip: &CodeClip) -> Result<()> {
        self.open_request(clip, None, false).map(|_| ())
    }

    pub fn open_preview(&mut self, clip: &CodeClip, cache_key: &str) -> Result<()> {
        self.open_request(clip, Some(cache_key), false).map(|_| ())
    }

    pub fn open_for_check(&mut self, clip: &CodeClip) -> Result<u64> {
        self.open_request(clip, None, true)
    }

    fn open_request(&mut self, clip: &CodeClip, preview_key: Option<&str>, check: bool) -> Result<u64> {
        self.cancel.check()?;
        validate_image_assets(clip)?;
        let mut assets = serde_json::Map::new();
        for (name, asset) in &clip.assets {
            let path = asset
                .path
                .to_str()
                .with_context(|| format!("asset {name} path is not UTF-8"))?;
            let value = match &asset.video {
                // A matted image arrives with each frame, like a video frame.
                None if asset.matte => json!({ "matte": true, "width": asset.width, "height": asset.height }),
                None => json!({ "path": path, "width": asset.width, "height": asset.height }),
                Some(v) => json!({ "kind": "video", "duration": v.duration, "width": asset.width, "height": asset.height }),
            };
            assets.insert(name.clone(), value);
        }
        let mut request = json!({
            "op": "open",
            "source": clip.source,
            "width": clip.width,
            "height": clip.height,
            "assets": assets,
        });
        if let Some(key) = preview_key {
            request["previewKey"] = json!(key);
        }
        if check {
            request["check"] = json!(true);
        }
        let reply = self.request(request)?;
        self.fps = clip.fps;
        Ok(reply["retries"].as_u64().unwrap_or(0))
    }

    pub fn frame(&mut self, time_secs: f64, out: &Path) -> Result<()> {
        self.frame_with(time_secs, out, &BTreeMap::new())
    }

    /// Like `frame`, with a PNG per video asset name holding the frame to show at `time_secs`.
    pub fn frame_with(&mut self, time_secs: f64, out: &Path, video_frames: &BTreeMap<String, PathBuf>) -> Result<()> {
        self.frame_with_retries(time_secs, out, video_frames).map(|_| ())
    }

    /// Returns the number of screenshot retries before this frame succeeded.
    pub fn frame_with_retries(&mut self, time_secs: f64, out: &Path, video_frames: &BTreeMap<String, PathBuf>) -> Result<u64> {
        self.frame_request(time_secs, out, video_frames, false)
    }

    pub fn frame_for_check(&mut self, time_secs: f64, out: &Path, video_frames: &BTreeMap<String, PathBuf>) -> Result<()> {
        self.frame_request(time_secs, out, video_frames, true).map(|_| ())
    }

    fn frame_request(&mut self, time_secs: f64, out: &Path, video_frames: &BTreeMap<String, PathBuf>, check: bool) -> Result<u64> {
        self.cancel.check()?;
        if !time_secs.is_finite() {
            bail!("frame time must be finite, got {time_secs}");
        }
        let out_str = out
            .to_str()
            .with_context(|| format!("output path {} is not UTF-8", out.display()))?;
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        }
        let mut assets = serde_json::Map::new();
        for (name, path) in video_frames {
            let path = path.to_str().with_context(|| format!("asset {name} frame path is not UTF-8"))?;
            assets.insert(name.clone(), json!(path));
        }
        // The integer frame comes from the same time, rounded here so a graphic never compares floats against it.
        let raw_frame = (time_secs * f64::from(self.fps)).round();
        anyhow::ensure!(raw_frame.is_finite(), "code frame index is not finite");
        let frame = if raw_frame == 0.0 { 0.0 } else { raw_frame };
        let frame_json = if frame.abs() <= (1i64 << 53) as f64 {
            json!(frame as i64)
        } else {
            json!(frame)
        };
        let mut request = json!({ "op": "frame", "time": time_secs, "frame": frame_json, "fps": self.fps, "out": out_str, "assets": assets });
        if check {
            request["check"] = json!(true);
        }
        let reply = self.request(request)?;
        let retries = reply["retries"].as_u64().unwrap_or(0);
        if !check && retries > 0 {
            eprintln!("code graphic frame at {time_secs:.3}s: screenshot retries: {retries}");
        }
        Ok(retries)
    }

    fn request(&mut self, req: Value) -> Result<Value> {
        self.check_deadline()?;
        let deadline = self.deadline.clone();
        let request = deadline.as_deref().map(DrawDeadline::arm);
        let mut line = serde_json::to_string(&req).context("serialise code renderer request")?;
        line.push('\n');
        let stdin = self.stdin.as_mut().context("code renderer is closed")?;
        if let Err(e) = stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
        {
            return Err(self.with_stderr(anyhow::Error::new(e).context("write to code renderer")));
        }

        let mut reply = String::new();
        let read = self
            .stdout
            .read_line(&mut reply)
            .context("read code renderer reply")
            .map_err(|e| self.with_stderr(e))?;
        if read == 0 {
            return Err(self.with_stderr(anyhow::anyhow!("code renderer exited")));
        }
        drop(request);
        self.check_deadline()?;
        let value: Value = serde_json::from_str(reply.trim_end())
            .context("parse code renderer reply")
            .map_err(|e| self.with_stderr(e))?;
        self.cancel.check()?;
        if req["check"] == true
            && let Some(retries) = value["retries"].as_u64().filter(|&count| count > 0)
        {
            let step = req["op"].as_str().unwrap_or("request");
            eprintln!("code draw check {step}: retries: {retries}");
        }
        if value["ok"] == true {
            Ok(value)
        } else {
            bail!("{}", error_text(&value))
        }
    }

    fn with_stderr(&mut self, err: anyhow::Error) -> anyhow::Error {
        // Once cancelled, the I/O failure is the watcher's kill, not a sidecar error.
        if self.cancel.is_cancelled() {
            return anyhow::Error::new(Cancelled);
        }
        if let Err(timeout) = self.check_deadline() {
            return timeout;
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self.try_wait() {
                Ok(Some(_)) => {
                    self.finish_stderr_before(deadline);
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        let stderr = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        let text = String::from_utf8_lossy(&stderr);
        let text = text.trim();
        if text.is_empty() {
            err
        } else {
            err.context(format!("code renderer stderr:\n{text}"))
        }
    }

    fn check_deadline(&self) -> Result<()> {
        if let Some(deadline) = &self.deadline
            && deadline.expired.load(Ordering::SeqCst)
        {
            bail!("code draw check timed out ({}s; sidecar stopped responding)", deadline.limit.lock().unwrap().as_secs_f64());
        }
        Ok(())
    }

    fn finish_stderr_before(&mut self, deadline: Instant) {
        while let Some(thread) = &self.stderr_thread {
            if thread.is_finished() {
                if let Some(thread) = self.stderr_thread.take() {
                    let _ = thread.join();
                }
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl CodeRenderer {
    fn try_wait(&self) -> std::io::Result<Option<std::process::ExitStatus>> {
        self.sidecar.lock().unwrap_or_else(|e| e.into_inner()).child.try_wait()
    }
}

fn stop_sidecar(child: &mut Child) {
    #[cfg(unix)]
    for _ in 0..2 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        // Playwright handles SIGINT and stops its detached browser process group.
        let _ = Command::new("/bin/kill").args(["-INT", &child.id().to_string()]).status();
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for CodeRenderer {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        drop(self.stdin.take());
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
        let deadline = if self.cancel.is_cancelled() || self.check_deadline().is_err() {
            Instant::now()
        } else {
            Instant::now() + Duration::from_secs(5)
        };
        loop {
            match self.try_wait() {
                Ok(Some(_)) => {
                    self.finish_stderr_before(deadline);
                    return;
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => break,
            }
        }
        self.sidecar.lock().unwrap_or_else(|e| e.into_inner()).stop();
        self.finish_stderr_before(deadline);
    }
}

fn error_text(value: &Value) -> String {
    value["error"]
        .as_str()
        .unwrap_or("code renderer returned an error without a message")
        .to_string()
}

pub fn clip_key(clip: &CodeClip) -> Result<String> {
    validate_image_assets(clip)?;
    let mut hasher = blake3::Hasher::new();
    hash_bytes(&mut hasher, clip.source.as_bytes());
    hasher.update(&clip.width.to_le_bytes());
    hasher.update(&clip.height.to_le_bytes());
    hasher.update(&clip.fps.to_le_bytes());
    for (name, asset) in &clip.assets {
        hash_bytes(&mut hasher, name.as_bytes());
        hash_bytes(&mut hasher, asset.path.as_os_str().as_encoded_bytes());
        hasher.update(&asset.width.to_le_bytes());
        hasher.update(&asset.height.to_le_bytes());
        hasher.update(&[u8::from(asset.matte)]);
        match &asset.video {
            None => hash_file(&mut hasher, &asset.path)?,
            // Video graphics are cached by content: size/mtime alone can miss same-metadata replacements.
            Some(v) => {
                hash_file(&mut hasher, &asset.path)?;
                hasher.update(&v.duration.to_le_bytes());
                hasher.update(&v.offset.to_le_bytes());
                hasher.update(&[u8::from(v.looping)]);
            }
        }
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn hash_file(hasher: &mut blake3::Hasher, path: &Path) -> Result<()> {
    let mut file = fs::File::open(path)
        .with_context(|| format!("open {} for cache identity", path.display()))?;
    let mut file_hasher = blake3::Hasher::new();
    let mut bytes = [0; 64 * 1024];
    loop {
        let count = file
            .read(&mut bytes)
            .with_context(|| format!("hash {}", path.display()))?;
        if count == 0 {
            break;
        }
        file_hasher.update(&bytes[..count]);
    }
    hasher.update(file_hasher.finalize().as_bytes());
    Ok(())
}

pub fn lint_source(repo_root: &Path, source: &str) -> std::result::Result<(), String> {
    lint_source_with_cancel(repo_root, source, &Cancel::new())
}

pub fn lint_source_with_cancel(repo_root: &Path, source: &str, cancel: &Cancel) -> std::result::Result<(), String> {
    let report = match lint_findings(repo_root, source, cancel) {
        Ok(findings) if findings.is_empty() => return Ok(()),
        Ok(findings) => findings.join("\n"),
        Err(e) => format!("{e:#}"),
    };
    Err(report.chars().take(1200).collect())
}

/// An empty list is a clean verdict; an error means the lint did not return a verdict.
pub fn lint_source_findings(repo_root: &Path, source: &str) -> Result<Vec<String>> {
    lint_findings(repo_root, source, &Cancel::new())
}

fn lint_findings(repo_root: &Path, source: &str, cancel: &Cancel) -> Result<Vec<String>> {
    cancel.check()?;
    let input = LintInput::new(source)?;
    let script = repo_root.join("tools/code-render/lint.mjs");
    let mut child = Command::new("node")
        .arg(&script)
        .arg(&input.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("run node for the graphic lint (install Node)")?;
    let stdout = child.stdout.take().context("graphic lint stdout")?;
    let stderr = child.stderr.take().context("graphic lint stderr")?;
    let (status, stdout, stderr) = std::thread::scope(|scope| {
        fn drain(mut pipe: impl Read) -> std::io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes)?;
            Ok(bytes)
        }
        let stdout = scope.spawn(move || drain(stdout));
        let stderr = scope.spawn(move || drain(stderr));
        let deadline = Instant::now() + DRAW_DEADLINE;
        let status = loop {
            if let Err(e) = cancel.check() {
                break Err(e.into());
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Err(e) => break Err(e.into()),
                Ok(None) if Instant::now() >= deadline => break Err(anyhow::anyhow!("graphic lint timed out")),
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        if status.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok::<_, anyhow::Error>((
            status?,
            stdout.join().map_err(|_| anyhow::anyhow!("read graphic lint stdout"))??,
            stderr.join().map_err(|_| anyhow::anyhow!("read graphic lint stderr"))??,
        ))
    })?;
    let stdout = String::from_utf8_lossy(&stdout);
    if status.success() && stdout.trim() == "ok" {
        return Ok(Vec::new());
    }
    if status.code() == Some(1) {
        let findings: Vec<_> = stdout.lines().filter(|line| line.starts_with('[')).map(str::to_owned).collect();
        if !findings.is_empty() {
            return Ok(findings);
        }
    }
    bail!("the lint did not run successfully ({}, {}): {}", script.display(), status, String::from_utf8_lossy(&stderr).trim())
}

struct LintInput(PathBuf);

impl LintInput {
    fn new(source: &str) -> Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        loop {
            let path = std::env::temp_dir().join(format!(
                "plastic-lint-{}-{}.tsx", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let mut file = match options.open(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                opened => opened.with_context(|| format!("create {}", path.display()))?,
            };
            let input = Self(path);
            file.write_all(source.as_bytes()).with_context(|| format!("write {}", input.0.display()))?;
            return Ok(input);
        }
    }
}

impl Drop for LintInput {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn renderer_key(repo_root: &Path) -> Result<String> {
    renderer_key_for(repo_root, "tools/code-render/render.mjs", &user_fonts_fingerprint())
}

pub fn preview_renderer_key(repo_root: &Path) -> Result<String> {
    renderer_key_for(repo_root, "tools/code-render/preview.mjs", &user_fonts_fingerprint())
}

pub fn renderer_key_with_fonts(repo_root: &Path, preview: bool, fonts_fingerprint: &str) -> Result<String> {
    let entry = if preview { "tools/code-render/preview.mjs" } else { "tools/code-render/render.mjs" };
    renderer_key_for(repo_root, entry, fonts_fingerprint)
}

fn renderer_key_for(repo_root: &Path, entry: &str, fonts_fingerprint: &str) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    let resolver = "tools/code-render/browser.mjs";
    for relative in [
        entry,
        resolver,
        "tools/format-ids.mjs",
        "tools/code-render/capture.mjs",
        "tools/code-render/image-mips.mjs",
        "tools/code-render/user-fonts.mjs",
        "tools/code-render/package-lock.json",
        "tools/code-render/lint.mjs",
        "tools/code-render/runtime/core.js",
        "tools/code-render/runtime/r3f.jsx",
        "tools/code-render/runtime/lottie.jsx",
        "tools/code-render/runtime/p5.jsx",
        "tools/code-render/motion/index.jsx",
        "tools/code-render/motion/blur.mjs",
        "tools/code-render/motion/write-on.mjs",
        "tools/code-render/motion/scene.jsx",
        "tools/code-render/motion/shapes.mjs",
        "tools/code-render/motion/animations.mjs",
        "tools/code-render/motion/easing.mjs",
        "tools/code-render/motion/timeline.mjs",
        "assets/fonts/InterVariable.woff2",
    ] {
        hash_bytes(&mut hasher, relative.as_bytes());
        hash_file(&mut hasher, &repo_root.join(relative))?;
    }
    let matte_script = "tools/matte/matte.swift";
    let matte_path = repo_root.join(matte_script);
    if matte_path.is_file() {
        hash_bytes(&mut hasher, matte_script.as_bytes());
        hash_file(&mut hasher, &matte_path)?;
    }
    let output = Command::new("node")
        .arg(repo_root.join(resolver))
        .arg("--resolve")
        .stdin(Stdio::null())
        .output()
        .context("resolve Chromium for the code renderer (install Node)")?;
    if !output.status.success() {
        bail!("resolve Chromium for the code renderer: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    let browser = std::str::from_utf8(&output.stdout)?.trim_end_matches(['\r', '\n']);
    hash_file(&mut hasher, Path::new(browser))?;
    hash_bytes(&mut hasher, fonts_fingerprint.as_bytes());
    Ok(hasher.finalize().to_hex().to_string())
}

/// Fonts from `plastic fonts install` change how graphics that name them draw (user-fonts.mjs).
pub fn user_fonts_fingerprint() -> String {
    let Some(home) = std::env::var_os("HOME") else { return String::new() };
    user_fonts_fingerprint_in(&Path::new(&home).join("Library/Fonts"))
}

pub fn user_fonts_fingerprint_in(dir: &Path) -> String {
    let Ok(entries) = fs::read_dir(dir) else { return String::new() };
    let mut files: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !(name.starts_with("plastic-") && name.ends_with(".ttf")) {
                return None;
            }
            // Follow symlinks so the fingerprint reflects the target font file, not the link itself.
            let meta = fs::metadata(entry.path()).ok()?;
            let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            Some(format!("{name}:{}:{}", meta.len(), modified.map_or(0, |d| d.as_nanos())))
        })
        .collect();
    files.sort();
    files.join("\n")
}

fn hash_bytes(hasher: &mut blake3::Hasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

pub fn cache_dir() -> PathBuf {
    cache_dir_for(std::env::var_os("PLASTIC_CODE_CACHE"))
}

fn cache_dir_for(override_path: Option<std::ffi::OsString>) -> PathBuf {
    override_path
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Caches/plastic/code"))
}

/// The folder that holds `tools/code-render`: `PLASTIC_HOME`, else the nearest folder above the
/// running binary (a checkout, or `Plastic.app/Contents/Resources`), else the build checkout.
pub fn runtime_root() -> PathBuf {
    if let Some(root) = std::env::var_os("PLASTIC_HOME") {
        return root.into();
    }
    runtime_root_above(std::env::current_exe().and_then(|exe| exe.canonicalize()).ok().as_deref())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn runtime_root_above(exe: Option<&Path>) -> Option<PathBuf> {
    exe?.ancestors()
        .flat_map(|dir| [dir.to_owned(), dir.join("Resources")])
        .find(|dir| dir.join("tools/code-render/render.mjs").is_file())
}

pub fn frame_path(key: &str, time: Time) -> PathBuf {
    cache_dir().join(key).join(format!("{}.png", time.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn unique_dir(name: &str) -> Result<PathBuf> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "plastic-code-{name}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
        Ok(dir)
    }

    #[test]
    fn runtime_root_finds_a_checkout_or_the_app_resources() -> Result<()> {
        let dir = unique_dir("runtime-root")?;
        let app = dir.join("Plastic.app/Contents");
        fs::create_dir_all(app.join("MacOS"))?;
        fs::create_dir_all(app.join("Resources/tools/code-render"))?;
        fs::write(app.join("Resources/tools/code-render/render.mjs"), "")?;
        fs::create_dir_all(dir.join("tools/code-render"))?;
        fs::write(dir.join("tools/code-render/render.mjs"), "")?;
        for executable in ["plastic", "plastic-preview"] {
            assert_eq!(runtime_root_above(Some(&app.join("MacOS").join(executable))), Some(app.join("Resources")));
        }
        for executable in ["target/release/plastic-preview", "target/debug/plastic-preview", "target/debug/deps/plastic_preview-test"] {
            assert_eq!(runtime_root_above(Some(&dir.join(executable))), Some(dir.clone()));
        }
        assert_eq!(runtime_root_above(Some(Path::new("/nowhere/bin/plastic"))), None);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn chromium_resolves_override_managed_and_installed_in_order() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                fs::remove_dir_all(&self.0).expect("delete Chromium fixture");
            }
        }
        let home = Cleanup(unique_dir("chrome-path")?);
        let installed = home.0.join("Google Chrome");
        let resolve = |override_path| resolve_chrome_with_fallback(override_path, Some(home.0.as_os_str()), &installed);
        let managed = home.0.join("Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell");
        assert_eq!(resolve(None), managed);
        fs::write(&installed, b"#!/bin/sh\nexit 0\n")?;
        fs::set_permissions(&installed, fs::Permissions::from_mode(0o700))?;
        assert_eq!(resolve(None), installed);
        fs::create_dir_all(managed.parent().unwrap())?;
        fs::write(&managed, b"#!/bin/sh\nexit 0\n")?;
        assert_eq!(resolve(None), installed);
        fs::set_permissions(&managed, fs::Permissions::from_mode(0o700))?;
        assert_eq!(resolve(None), managed);
        assert_eq!(resolve(Some(OsStr::new("/explicit/chrome"))), Path::new("/explicit/chrome"));
        Ok(())
    }

    #[test]
    fn code_open_rejects_images_over_the_per_image_and_total_limits() -> Result<()> {
        let dir = unique_dir("asset-limit")?;
        let script_dir = dir.join("tools/code-render");
        fs::create_dir_all(&script_dir)?;
        fs::write(script_dir.join("render.mjs"), r#"
import {createInterface} from "node:readline";
console.log('{"ok":true,"ready":true}');
for await (const line of createInterface({input:process.stdin})) console.log('{"ok":true}');
"#)?;
        let file = dir.join("image.png");
        let img = fs::File::create(&file)?;
        let mut renderer = CodeRenderer::spawn(&dir, &Cancel::new())?;
        let clip = |count| CodeClip {
            fps: 30,
            source: "export default () => null",
            width: 32, height: 24,
            assets: (0..count).map(|i| (format!("image{i}"), AssetImage {
                path: file.clone(), width: 32, height: 24, video: None, matte: false,
            })).collect(),
        };
        img.set_len(8 * 1024 * 1024)?;
        renderer.open(&clip(4))?;
        let total = renderer.open(&clip(5)).unwrap_err().to_string();
        assert_eq!(total, "image assets exceed 32 MiB for this graphic; use smaller images");
        assert_eq!(clip_key(&clip(5)).unwrap_err().to_string(), total);
        img.set_len(8 * 1024 * 1024 + 1)?;
        let single = renderer.open(&clip(1)).unwrap_err().to_string();
        assert_eq!(single, "image asset image0 exceeds 8 MiB; use a smaller image");
        assert_eq!(clip_key(&clip(1)).unwrap_err().to_string(), single);
        drop(renderer);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn draw_watchdog_allows_the_sidecar_retry_budget() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("draw-watchdog")?);
        let scripts = dir.0.join("tools/code-render");
        fs::create_dir_all(&scripts)?;
        fs::write(scripts.join("render.mjs"), r#"
console.log('{"ok":true,"ready":true,"checkBudgetMs":10000}');
process.stdin.once('data', () => setTimeout(() => console.log('{"ok":true,"retries":1}'), 5500));
"#)?;
        let cancel = Cancel::new();
        let mut renderer = CodeRenderer::spawn_with_mode(&dir.0, &cancel, false, Some((&dir.0, Duration::from_secs(5))))?;
        let clip = CodeClip { fps: 30, source: "export default () => null", width: 32, height: 24, assets: BTreeMap::new() };
        assert_eq!(renderer.open_for_check(&clip)?, 1);
        Ok(())
    }

    #[test]
    fn draw_watchdog_rejects_an_unbounded_sidecar_budget() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("draw-budget")?);
        let scripts = dir.0.join("tools/code-render");
        fs::create_dir_all(&scripts)?;
        fs::write(scripts.join("render.mjs"),
            "console.log('{\"ok\":true,\"ready\":true,\"checkBudgetMs\":86400000}');")?;
        let result = CodeRenderer::spawn_for_check(&dir.0, &Cancel::new(), &dir.0);
        assert_eq!(result.err().expect("invalid budget must fail startup").to_string(),
            "invalid code draw check budget: 86400000ms");
        Ok(())
    }

    #[test]
    fn draw_deadline_reaps_a_sidecar_that_never_replies() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("draw-deadline")?);
        let script = dir.0.join("render.mjs");
        let deadline = Duration::from_secs(1);
        for ready in [false, true] {
            // Let the child exit normally after 15s so a broken watchdog fails
            // without hanging the test. Both cases start Node; the ready case
            // also completes startup before hanging on a frame request.
            fs::write(&script, format!(r#"
if ({ready}) console.log('{{"ok":true,"ready":true}}');
setTimeout(() => process.exit(0), 15000);
"#))?;
            let child = Command::new("node").arg(&script).env("TMPDIR", &dir.0)
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
            // Use the PID from spawn, before the watchdog can kill the child.
            let pid = child.id();
            let cancel = Cancel::new();
            let (err, elapsed) = if ready {
                let mut renderer = CodeRenderer::attach(child, &cancel, Some(DRAW_DEADLINE))?;
                *renderer.deadline.as_ref().unwrap().limit.lock().unwrap() = deadline;
                let started = Instant::now();
                let err = renderer.frame_for_check(0., &dir.0.join("frame.png"), &BTreeMap::new())
                    .expect_err("a sidecar that does not reply must time out");
                assert_eq!(err.to_string(), "code draw check timed out (1s; sidecar stopped responding)");
                let elapsed = started.elapsed();
                assert!((deadline..Duration::from_secs(10)).contains(&elapsed), "deadline elapsed: {elapsed:?}");
                // Wait for the watchdog itself, before Drop can reap anything.
                renderer.watcher.take().unwrap().join().expect("watchdog panicked");
                assert!(!processes_running(&[pid])?, "sidecar {pid} was not reaped");
                (err, started.elapsed())
            } else {
                let started = Instant::now();
                let Err(err) = CodeRenderer::attach(child, &cancel, Some(deadline)) else {
                    panic!("a sidecar that does not report ready must time out");
                };
                (err, started.elapsed())
            };
            assert_eq!(err.to_string(), "code draw check timed out (1s; sidecar stopped responding)");
            assert!((deadline..Duration::from_secs(10)).contains(&elapsed), "deadline elapsed: {elapsed:?}");
            assert!(!processes_running(&[pid])?, "sidecar {pid} was not reaped");
        }
        Ok(())
    }

    #[test]
    fn cancelled_lint_removes_its_input_and_reaps_node() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("cancel-lint")?);
        let scripts = dir.0.join("tools/code-render");
        fs::create_dir_all(&scripts)?;
        let marker = dir.0.join("started.json");
        fs::write(scripts.join("lint.mjs"), format!(r#"
import {{renameSync, writeFileSync}} from "node:fs";
const marker = {};
writeFileSync(marker + ".tmp", JSON.stringify([process.pid, process.argv[2]]));
renameSync(marker + ".tmp", marker);
setInterval(() => {{}}, 1000);
"#, json!(marker)))?;
        let cancel = Cancel::new();
        let (verdict, started) = std::thread::scope(|scope| {
            let job = scope.spawn(|| lint_findings(&dir.0, "export default () => null", &cancel));
            let until = Instant::now() + DRAW_DEADLINE;
            let started = loop {
                if let Ok(bytes) = fs::read(&marker)
                    && let Ok(info) = serde_json::from_slice::<(u32, PathBuf)>(&bytes)
                {
                    break Some(info);
                }
                if job.is_finished() || Instant::now() >= until {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            cancel.cancel();
            (job.join().unwrap(), started)
        });
        let (pid, input) = started.context("lint did not start")?;
        assert!(crate::cancel::is_cancelled(&verdict.unwrap_err()));
        assert!(!input.exists());
        assert!(!processes_running(&[pid])?);
        Ok(())
    }

    fn rgba_pixels(png: &Path, width: usize, height: usize) -> Result<Vec<u8>> {
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(png)
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
            .output()
            .context("run ffmpeg")?;
        if !output.status.success() {
            bail!("ffmpeg failed: {}", String::from_utf8_lossy(&output.stderr));
        }
        assert_eq!(output.stdout.len(), width * height * 4);
        Ok(output.stdout)
    }

    fn pixel(pixels: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * width + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    #[test]
    fn clip_key_changes_when_asset_bytes_change_without_resizing() -> Result<()> {
        let dir = unique_dir("asset-content")?;
        let path = dir.join("asset.png");
        fs::write(&path, b"first")?;
        let clip = CodeClip {
            fps: 30,
            source: "export default () => null",
            width: 320,
            height: 180,
            assets: BTreeMap::from([(
                "image".into(),
                AssetImage {
                    path: path.clone(),
                    width: 1,
                    height: 1,
                    video: None,
                    matte: false,
                },
            )]),
        };
        let before = clip_key(&clip)?;
        fs::write(path, b"other")?;
        assert_ne!(before, clip_key(&clip)?);
        Ok(())
    }

    #[test]
    fn clip_key_changes_with_video_offset_and_loop() -> Result<()> {
        let dir = unique_dir("video-asset")?;
        let path = dir.join("v.mp4");
        fs::write(&path, b"video")?;
        let key = |offset: f64, looping: bool| -> Result<String> {
            clip_key(&CodeClip {
                fps: 30,
                source: "export default () => null",
                width: 320,
                height: 180,
                assets: BTreeMap::from([("v".into(), AssetImage { path: path.clone(), width: 2, height: 2, video: Some(VideoAsset { duration: 2.0, offset, looping }), matte: false })]),
            })
        };
        let base = key(0.0, false)?;
        assert_eq!(base, key(0.0, false)?);
        assert_ne!(base, key(1.0, false)?);
        assert_ne!(base, key(0.0, true)?);
        Ok(())
    }

    #[test]
    fn clip_key_changes_when_video_bytes_change_with_same_size_and_mtime() -> Result<()> {
        let dir = unique_dir("video-content")?;
        let path = dir.join("v.mp4");
        let fixed = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        fs::write(&path, b"first")?;
        fs::File::options().write(true).open(&path)?.set_times(fs::FileTimes::new().set_modified(fixed))?;
        let original_mtime = fs::metadata(&path)?.modified()?;
        let clip = CodeClip {
            fps: 30,
            source: "export default () => null",
            width: 320,
            height: 180,
            assets: BTreeMap::from([("v".into(), AssetImage { path: path.clone(), width: 2, height: 2, video: Some(VideoAsset { duration: 2.0, offset: 0.0, looping: false }), matte: false })]),
        };
        let before = clip_key(&clip)?;
        fs::write(&path, b"other")?;
        fs::File::options().write(true).open(&path)?.set_times(fs::FileTimes::new().set_modified(original_mtime))?;
        assert_eq!(fs::metadata(&path)?.len(), 5);
        assert_eq!(fs::metadata(&path)?.modified()?, original_mtime);
        assert_ne!(before, clip_key(&clip)?);
        Ok(())
    }

    #[test]
    fn code_cache_override_selects_the_requested_directory() {
        let selected = PathBuf::from("/tmp/plastic-isolated-code-cache");
        assert_eq!(cache_dir_for(Some(selected.clone().into())), selected);
        assert!(cache_dir_for(Some("".into())).ends_with("Library/Caches/plastic/code"));
    }

    #[test]
    fn clip_key_changes_when_asset_dimensions_change() -> Result<()> {
        let dir = unique_dir("asset-dimensions")?;
        let path = dir.join("asset.png");
        fs::write(&path, b"same image")?;
        let mut clip = CodeClip {
            fps: 30,
            source: "export default () => null",
            width: 320,
            height: 180,
            assets: BTreeMap::from([(
                "image".into(),
                AssetImage {
                    path,
                    width: 1,
                    height: 1,
                    video: None,
                    matte: false,
                },
            )]),
        };
        let before = clip_key(&clip)?;
        clip.assets.get_mut("image").unwrap().width = 2;
        assert_ne!(before, clip_key(&clip)?);
        Ok(())
    }

    #[test]
    fn missing_asset_cannot_reuse_a_rendered_clip_key() -> Result<()> {
        let dir = unique_dir("missing-asset")?;
        let clip = CodeClip {
            fps: 30,
            source: "export default () => null",
            width: 320,
            height: 180,
            assets: BTreeMap::from([(
                "image".into(),
                AssetImage {
                    path: dir.join("missing.png"),
                    width: 1,
                    height: 1,
                    video: None,
                    matte: false,
                },
            )]),
        };
        let error = clip_key(&clip).expect_err("required assets must be readable");
        assert!(format!("{error:#}").contains("missing.png"));
        Ok(())
    }

    #[test]
    fn renderer_identity_changes_with_script_dependencies_and_font() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                fs::remove_dir_all(&self.0).expect("delete renderer identity fixture");
            }
        }
        let dir = unique_dir("renderer-identity")?;
        let _cleanup = Cleanup(dir.clone());
        let files = [
            "tools/code-render/render.mjs",
            "tools/code-render/preview.mjs",
            "tools/format-ids.mjs",
            "tools/code-render/capture.mjs",
            "tools/code-render/image-mips.mjs",
            "tools/code-render/user-fonts.mjs",
            "tools/code-render/package-lock.json",
            "tools/code-render/lint.mjs",
            "tools/code-render/runtime/core.js",
            "tools/code-render/runtime/r3f.jsx",
            "tools/code-render/runtime/lottie.jsx",
            "tools/code-render/runtime/p5.jsx",
            "tools/code-render/motion/index.jsx",
            "tools/code-render/motion/blur.mjs",
            "tools/code-render/motion/write-on.mjs",
            "tools/code-render/motion/scene.jsx",
            "tools/code-render/motion/shapes.mjs",
            "tools/code-render/motion/animations.mjs",
            "tools/code-render/motion/easing.mjs",
            "tools/code-render/motion/timeline.mjs",
            "assets/fonts/InterVariable.woff2",
        ];
        for relative in files {
            let file = dir.join(relative);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(file, b"initial")?;
        }
        let browser = dir.join("fake browser");
        fs::write(&browser, b"browser version one")?;
        fs::write(dir.join("tools/code-render/browser.mjs"), format!("console.log({});", json!(browser)))?;
        let mut before = renderer_key(&dir)?;
        let mut preview_before = preview_renderer_key(&dir)?;
        for relative in files {
            fs::write(dir.join(relative), b"changed")?;
            let after = renderer_key(&dir)?;
            let preview_after = preview_renderer_key(&dir)?;
            assert_eq!(before == after, relative.ends_with("/preview.mjs"), "{relative}");
            assert_eq!(preview_before == preview_after, relative.ends_with("/render.mjs"), "{relative}");
            before = after;
            preview_before = preview_after;
        }
        fs::write(browser, b"browser version two")?;
        assert_ne!(before, renderer_key(&dir)?);
        Ok(())
    }

    #[test]
    fn clip_key_changes_when_asset_matte_toggles() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("asset-matte")?);
        let image = dir.0.join("person.png");
        let video = dir.0.join("person.mp4");
        fs::write(&image, b"image bytes")?;
        fs::write(&video, b"video bytes")?;

        let key = |path: &Path, video: Option<VideoAsset>, matte: bool| -> Result<String> {
            clip_key(&CodeClip {
                source: "export default () => null",
                width: 320,
                height: 180,
                fps: 30,
                assets: BTreeMap::from([(
                    "subject".into(),
                    AssetImage { path: path.to_path_buf(), width: 320, height: 180, video, matte },
                )]),
            })
        };

        assert_ne!(key(&image, None, false)?, key(&image, None, true)?);
        let video_asset = Some(VideoAsset { duration: 2.0, offset: 0.0, looping: false });
        assert_ne!(key(&video, video_asset, false)?, key(&video, video_asset, true)?);
        Ok(())
    }

    #[test]
    fn renderer_key_changes_when_matte_script_changes() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("renderer-matte")?);
        let files = [
            "tools/code-render/render.mjs",
            "tools/code-render/preview.mjs",
            "tools/format-ids.mjs",
            "tools/code-render/capture.mjs",
            "tools/code-render/image-mips.mjs",
            "tools/code-render/user-fonts.mjs",
            "tools/code-render/package-lock.json",
            "tools/code-render/lint.mjs",
            "tools/code-render/runtime/core.js",
            "tools/code-render/runtime/r3f.jsx",
            "tools/code-render/runtime/lottie.jsx",
            "tools/code-render/runtime/p5.jsx",
            "tools/code-render/motion/index.jsx",
            "tools/code-render/motion/blur.mjs",
            "tools/code-render/motion/write-on.mjs",
            "tools/code-render/motion/scene.jsx",
            "tools/code-render/motion/shapes.mjs",
            "tools/code-render/motion/animations.mjs",
            "tools/code-render/motion/easing.mjs",
            "tools/code-render/motion/timeline.mjs",
            "assets/fonts/InterVariable.woff2",
        ];
        for relative in files {
            let file = dir.0.join(relative);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(file, b"initial")?;
        }
        let browser = dir.0.join("fake-browser");
        fs::write(&browser, b"browser")?;
        fs::write(dir.0.join("tools/code-render/browser.mjs"), format!("console.log({});", json!(browser)))?;

        let without_export = renderer_key_with_fonts(&dir.0, false, "")?;
        let without_preview = renderer_key_with_fonts(&dir.0, true, "")?;

        let matte = dir.0.join("tools/matte/matte.swift");
        fs::create_dir_all(matte.parent().unwrap())?;
        fs::write(&matte, b"matte v1")?;
        let v1_export = renderer_key_with_fonts(&dir.0, false, "")?;
        let v1_preview = renderer_key_with_fonts(&dir.0, true, "")?;
        assert_ne!(without_export, v1_export);
        assert_ne!(without_preview, v1_preview);

        fs::write(&matte, b"matte v2")?;
        let v2_export = renderer_key_with_fonts(&dir.0, false, "")?;
        let v2_preview = renderer_key_with_fonts(&dir.0, true, "")?;
        assert_ne!(v1_export, v2_export);
        assert_ne!(v1_preview, v2_preview);
        Ok(())
    }

    #[test]
    fn user_fonts_fingerprint_tracks_added_symlinked_and_removed_fonts() -> Result<()> {
        let dir = unique_dir("user-fonts-fp")?;
        let missing = dir.join("missing");
        assert_eq!(user_fonts_fingerprint_in(&missing), "");

        let fonts = dir.join("Fonts");
        fs::create_dir_all(&fonts)?;
        fs::write(fonts.join("Other.ttf"), b"ignored")?;
        assert_eq!(user_fonts_fingerprint_in(&fonts), "");

        let target = dir.join("source-font.ttf");
        fs::write(&target, b"short")?;
        let link = fonts.join("plastic-Linked-400.ttf");
        std::os::unix::fs::symlink(&target, &link)?;
        let first = user_fonts_fingerprint_in(&fonts);
        assert!(first.contains("plastic-Linked-400.ttf:5:"), "{first}");

        fs::write(&target, b"longer-font-data")?;
        let updated = user_fonts_fingerprint_in(&fonts);
        assert_ne!(first, updated, "symlink target change must change the fingerprint");
        assert!(updated.contains("plastic-Linked-400.ttf:16:"), "{updated}");

        fs::remove_file(&link)?;
        assert_eq!(user_fonts_fingerprint_in(&fonts), "");
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn renders_transparent_frames() -> Result<()> {
        let dir = unique_dir("transparent")?;
        let source = r#"export default function Graphic({ time, width, height }) {
  return <div style={{ position: "absolute", left: 100, top: 50, width: 80, height: 80, background: "rgb(255,0,0)", opacity: Math.min(1, time) }} />;
}"#;
        let clip = CodeClip {
            fps: 30,
            source,
            width: 320,
            height: 180,
            assets: BTreeMap::new(),
        };
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;
        renderer.open(&clip)?;

        let t1 = dir.join("t1.png");
        let t0 = dir.join("t0.png");
        renderer.frame(1.0, &t1)?;
        renderer.frame(0.0, &t0)?;

        let p1 = rgba_pixels(&t1, 320, 180)?;
        assert_eq!(pixel(&p1, 320, 140, 90), [255, 0, 0, 255]);
        assert_eq!(pixel(&p1, 320, 5, 5)[3], 0);

        let p0 = rgba_pixels(&t0, 320, 180)?;
        assert_eq!(pixel(&p0, 320, 140, 90)[3], 0);
        Ok(())
    }

    #[test]
    fn preview_capture_preserves_layout_alpha_and_the_current_time() -> Result<()> {
        let dir = unique_dir("preview-capture")?;
        let mut renderer = CodeRenderer::spawn_preview(&repo_root(), &Cancel::new())?;
        let mut clip = CodeClip {
            fps: 30,
            source: r#"export default function Graphic({ time, width }) {
                return <div style={{ position: "absolute", left: width / 2, top: 20, width: 80,
                    height: 80, background: time < 1 ? "red" : "blue" }} />;
            }"#,
            width: 320,
            height: 180,
            assets: BTreeMap::new(),
        };
        let mut check = |key: &str, at: f64, color: [u8; 4]| -> Result<()> {
            renderer.open_preview(&clip, key)?;
            let path = dir.join("frame.png");
            renderer.frame(at, &path)?;
            let pixels = rgba_pixels(&path, 160, 90)?;
            assert_eq!(pixel(&pixels, 160, 100, 25), color);
            assert_eq!(pixel(&pixels, 160, 20, 25)[3], 0);
            Ok(())
        };
        check("original", 0., [255, 0, 0, 255])?;
        check("second-page", 0., [255, 0, 0, 255])?;
        check("original", 2., [0, 0, 255, 255])?;
        clip.source = r#"export default (_input) => <div style={{position:"absolute",left:160,top:20,width:80,height:80,background:"lime"}} />"#;
        renderer.open_preview(&clip, "edited")?;
        let path = dir.join("frame.png");
        renderer.frame(2., &path)?;
        assert_eq!(pixel(&rgba_pixels(&path, 160, 90)?, 160, 100, 25), [0, 255, 0, 255]);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn lint_source_passes_only_an_explicit_ok() {
        let good = "export default function Graphic({ time }) { return <div>{time}</div>; }";
        assert_eq!(lint_source(&repo_root(), good), Ok(()));
        let bad = lint_source(&repo_root(), "export default function Graphic() { return <div>{Math.random()}</div>; }").unwrap_err();
        assert!(bad.contains("random"), "{bad}");
        let quiet = std::env::temp_dir().join(format!("plastic-quiet-lint-{}", std::process::id()));
        fs::create_dir_all(quiet.join("tools/code-render")).unwrap();
        fs::write(quiet.join("tools/code-render/lint.mjs"), "process.exit(0)").unwrap();
        let silent = lint_source(&quiet, good);
        fs::remove_dir_all(&quiet).unwrap();
        assert!(silent.is_err_and(|e| e.contains("did not run")), "a lint that printed nothing passed");
    }

    #[cfg(unix)]
    #[test]
    fn lint_source_keeps_concurrent_inputs_private_and_removes_them() -> Result<()> {
        let dir = unique_dir("private-lint")?;
        let tools = dir.join("tools/code-render");
        fs::create_dir_all(&tools)?;
        fs::write(tools.join("lint.mjs"), r#"
import { readFileSync, statSync, writeFileSync } from 'node:fs';
const input = process.argv[2];
const source = readFileSync(input, 'utf8');
writeFileSync(new URL(source + '.path', import.meta.url), input);
if (statSync(input).mode & 0o077) console.log('[private-input] source is not private');
else if (source === 'valid') { console.log('ok'); process.exit(0); }
else console.log('[invalid-input] rejected fixture');
process.exit(1);
"#)?;
        let (valid, invalid) = std::thread::scope(|scope| {
            let valid = scope.spawn(|| lint_source(&dir, "valid"));
            let invalid = lint_source(&dir, "invalid");
            (valid.join().unwrap(), invalid)
        });
        let valid_path = fs::read_to_string(tools.join("valid.path"))?;
        let invalid_path = fs::read_to_string(tools.join("invalid.path"))?;
        fs::remove_dir_all(&dir)?;
        assert_ne!(valid_path, invalid_path);
        assert!(!Path::new(&valid_path).exists() && !Path::new(&invalid_path).exists());
        assert_eq!(valid, Ok(()));
        assert_eq!(invalid, Err("[invalid-input] rejected fixture".into()));
        Ok(())
    }

    #[test]
    fn graphic_errors_are_reported() -> Result<()> {
        let dir = unique_dir("errors")?;
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;

        let bad = CodeClip {
            fps: 30,
            source: "export default function Graphic(_input) { throw new Error(\"boom\"); }",
            width: 320,
            height: 180,
            assets: BTreeMap::new(),
        };
        renderer.open(&bad)?;
        let err = renderer
            .frame(0.0, &dir.join("bad.png"))
            .expect_err("a throwing graphic must fail the frame");
        assert!(
            format!("{err:#}").contains("boom"),
            "unexpected error: {err:#}"
        );

        let good_source = r#"export default function Graphic(_input) {
  return <div style={{ position: "absolute", left: 0, top: 0, width: 10, height: 10, background: "rgb(0,255,0)" }} />;
}"#;
        let good = CodeClip {
            fps: 30,
            source: good_source,
            width: 320,
            height: 180,
            assets: BTreeMap::new(),
        };
        renderer.open(&good)?;
        let out = dir.join("good.png");
        renderer.frame(0.0, &out)?;
        let pixels = rgba_pixels(&out, 320, 180)?;
        assert_eq!(pixel(&pixels, 320, 5, 5), [0, 255, 0, 255]);
        Ok(())
    }

    #[test]
    fn module_initialization_errors_preserve_the_previous_clip() -> Result<()> {
        let dir = unique_dir("module-error")?;
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;
        let source = "export default function Graphic({ fps, frame }) { const color = fps === 24 && frame === 10 ? 'rgb(0,255,0)' : 'rgb(255,0,0)'; return <div style={{width:10,height:10,background:color}} />; }";
        renderer.open(&CodeClip {
            fps: 24,
            source,
            width: 32,
            height: 32,
            assets: BTreeMap::new(),
        })?;
        let source = "throw new Error('module initialization failed'); export default function Graphic(_input) { return null; }";
        let error = renderer
            .open(&CodeClip {
                fps: 60,
                source,
                width: 32,
                height: 32,
                assets: BTreeMap::new(),
            })
            .expect_err("broken modules must fail to open");
        assert!(format!("{error:#}").contains("module scope holds only imports"), "{error:#}");
        let out = dir.join("previous.png");
        renderer.frame(10.0 / 24.0, &out)?;
        let pixels = rgba_pixels(&out, 32, 32)?;
        assert_eq!(pixel(&pixels, 32, 5, 5), [0, 255, 0, 255]);
        Ok(())
    }

    #[test]
    fn frame_request_serializes_negative_zero_as_zero_and_rejects_overflow() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("frame-number")?);
        let scripts = dir.0.join("tools/code-render");
        fs::create_dir_all(&scripts)?;
        let log = dir.0.join("requests.jsonl");
        fs::write(
            scripts.join("render.mjs"),
            format!(
                r#"
import {{ appendFileSync }} from "node:fs";
import {{ createInterface }} from "node:readline";
console.log('{{"ok":true,"ready":true}}');
for await (const line of createInterface({{ input: process.stdin }})) {{
  appendFileSync({}, line + "\n");
  console.log('{{"ok":true}}');
}}
"#,
                json!(log)
            ),
        )?;
        let mut renderer = CodeRenderer::spawn(&dir.0, &Cancel::new())?;
        renderer.open(&CodeClip {
            fps: 30,
            source: "export default () => null",
            width: 32,
            height: 24,
            assets: BTreeMap::new(),
        })?;
        renderer.frame(-0.0, &dir.0.join("neg-zero.png"))?;
        let overflow = renderer
            .frame(1e308, &dir.0.join("overflow.png"))
            .expect_err("overflowing frame index must error");
        assert!(format!("{overflow:#}").contains("not finite"), "{overflow:#}");
        drop(renderer);

        let lines: Vec<String> = fs::read_to_string(&log)?.lines().map(str::to_owned).collect();
        assert_eq!(lines.len(), 2, "only open and -0.0 frame should be sent: {lines:?}");
        assert!(
            lines[1].contains("\"frame\":0,") || lines[1].contains("\"frame\":0}"),
            "frame must serialize as integer 0: {}",
            lines[1]
        );
        assert!(
            !lines[1].contains("\"frame\":-0"),
            "frame must not serialize as -0.0: {}",
            lines[1]
        );
        let frame_req: Value = serde_json::from_str(&lines[1])?;
        assert_eq!(frame_req["frame"].as_i64(), Some(0));
        Ok(())
    }

    #[test]
    fn graphic_cannot_read_nondeterministic_time_or_randomness() -> Result<()> {
        let dir = unique_dir("determinism")?;
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;
        for expression in [
            "Math.random()",
            "new Date()",
            "(() => { const { random } = Math; return random(); })()",
        ] {
            let source =
                format!("export default function Graphic() {{ {expression}; return <div />; }}");
            match renderer.open(&CodeClip { fps: 30, source: &source, width: 32, height: 32, assets: BTreeMap::new() }) {
                Err(error) => assert!(format!("{error:#}").contains("] "), "{expression}: {error:#}"),
                Ok(()) => {
                    let error = renderer.frame(0.0, &dir.join("frame.png")).expect_err(expression);
                    assert!(format!("{error:#}").contains("not available"), "{expression}: {error:#}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn graphic_global_and_math_prototype_cannot_restore_randomness() -> Result<()> {
        let dir = unique_dir("global-determinism")?;
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;
        for (expression, diagnostic) in [
            ("globalThis.Math.random()", "not available"),
            ("new globalThis.Date()", "not available"),
            ("Object.getPrototypeOf(Math).random()", "null"),
        ] {
            let source = format!("export default function Graphic() {{ {expression}; return <div />; }}");
            // The static lint catches what it can at open; the runtime sandbox catches the rest at render.
            let out = dir.join("frame.png");
            match renderer.open(&CodeClip { fps: 30, source: &source, width: 32, height: 32, assets: BTreeMap::new() }) {
                Err(error) => assert!(format!("{error:#}").contains("] "), "{expression}: {error:#}"),
                Ok(()) => {
                    let error = renderer.frame(0.0, &out).expect_err(expression);
                    assert!(format!("{error:#}").contains(diagnostic), "{expression}: {error:#}");
                }
            }
            assert!(!out.exists());
        }
        Ok(())
    }

    #[test]
    fn graphic_browser_and_timer_globals_are_rejected() -> Result<()> {
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;
        for global in ["window", "document", "performance", "fetch", "setTimeout", "setInterval", "requestAnimationFrame"] {
            let source = format!("export default function Graphic() {{ const x = typeof {global}; return <div title={{x}} />; }}");
            let error = renderer.open(&CodeClip { fps: 30, source: &source, width: 32, height: 32, assets: BTreeMap::new() }).expect_err(global);
            assert!(format!("{error:#}").contains(global), "{global}: {error:#}");
        }
        Ok(())
    }

    #[test]
    fn malformed_startup_reply_includes_child_stderr() -> Result<()> {
        let dir = unique_dir("malformed-startup")?;
        let tools = dir.join("tools/code-render");
        fs::create_dir_all(&tools)?;
        fs::write(
            tools.join("render.mjs"),
            r#"process.stderr.write('startup diagnostic', () => {
  process.stdout.write('not json\n', () => process.exit(1));
});"#,
        )?;
        let error = match CodeRenderer::spawn(&dir, &Cancel::new()) {
            Ok(_) => panic!("invalid JSON must fail startup"),
            Err(error) => error,
        };
        assert!(
            format!("{error:#}").contains("startup diagnostic"),
            "{error:#}"
        );
        Ok(())
    }

    #[test]
    fn startup_exit_drains_large_stderr_and_reports_its_tail() -> Result<()> {
        let dir = unique_dir("startup-exit")?;
        let tools = dir.join("tools/code-render");
        fs::create_dir_all(&tools)?;
        fs::write(
            tools.join("render.mjs"),
            r#"process.stderr.write('x'.repeat(256 * 1024) + 'final diagnostic', () => process.exit(1));"#,
        )?;
        let error = match CodeRenderer::spawn(&dir, &Cancel::new()) {
            Ok(_) => panic!("exit before ready must fail startup"),
            Err(error) => error,
        };
        let error = format!("{error:#}");
        assert!(error.contains("final diagnostic"), "{error}");
        assert!(error.len() < STDERR_TAIL_BYTES + 256);
        Ok(())
    }

    #[test]
    fn child_exit_during_frame_reports_stderr() -> Result<()> {
        let dir = unique_dir("frame-exit")?;
        let tools = dir.join("tools/code-render");
        fs::create_dir_all(&tools)?;
        fs::write(
            tools.join("render.mjs"),
            r#"console.log('{"ok":true,"ready":true}');
process.stdin.once('data', () => process.stderr.write('frame diagnostic', () => process.exit(1)));"#,
        )?;
        let mut renderer = CodeRenderer::spawn(&dir, &Cancel::new())?;
        let error = renderer
            .frame(0.0, &dir.join("frame.png"))
            .expect_err("child exit must fail the request");
        assert!(
            format!("{error:#}").contains("frame diagnostic"),
            "{error:#}"
        );
        Ok(())
    }

    #[test]
    fn malformed_json_request_does_not_stop_sidecar() -> Result<()> {
        let chrome = chrome_path();
        let mut command = Command::new("node");
        let _browser_scratch = BrowserScratch::for_command(&mut command)?;
        let mut child = command
            .arg(repo_root().join("tools/code-render/render.mjs"))
            .env("PLASTIC_CHROME", chrome)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let input = child.stdin.as_mut().unwrap();
        input.write_all(b"not json\n{\"op\":\"close\"}\n")?;
        drop(child.stdin.take());
        let output = child.wait_with_output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let replies = String::from_utf8(output.stdout)?
            .lines()
            .map(serde_json::from_str::<Value>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0], json!({"ok":true,"ready":true}));
        assert_eq!(replies[1]["ok"], false);
        assert!(!replies[1]["error"].as_str().unwrap().is_empty());
        assert_eq!(replies[2], json!({"ok":true}));
        Ok(())
    }

    #[test]
    fn graphic_rejects_component_elements_but_allows_fragment_grouping() -> Result<()> {
        let dir = unique_dir("native-elements")?;
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;
        let source = "export default function Graphic(_input) { function Child() { return <div />; } return <Child />; }";
        let error = renderer
            .open(&CodeClip { fps: 30, source, width: 32, height: 32, assets: BTreeMap::new() })
            .expect_err("only native elements are supported");
        assert!(format!("{error:#}").contains("unknown component <Child>"), "{error:#}");
        let source = "export default function Graphic(_input) { return <><div style={{width:10,height:10,background:'rgb(0,255,0)'}} /></>; }";
        renderer.open(&CodeClip {
            fps: 30,
            source,
            width: 32,
            height: 32,
            assets: BTreeMap::new(),
        })?;
        let out = dir.join("fragment.png");
        renderer.frame(0.0, &out)?;
        let pixels = rgba_pixels(&out, 32, 32)?;
        assert_eq!(pixel(&pixels, 32, 5, 5), [0, 255, 0, 255]);
        Ok(())
    }

    #[test]
    fn cancelled_preview_lets_the_sidecar_clean_up_its_children() -> Result<()> {
        let dir = unique_dir("preview-cleanup")?;
        let scripts = dir.join("tools/code-render");
        fs::create_dir_all(&scripts)?;
        let marker = dir.join("closed");
        fs::write(scripts.join("preview.mjs"), format!(r#"
import {{ writeFileSync }} from "node:fs";
process.on("SIGINT", () => {{
  writeFileSync({}, "clean exit");
  process.exit(0);
}});
process.stdin.resume();
console.log(JSON.stringify({{ ok: true, ready: true }}));
"#, json!(marker)))?;
        let cancel = Cancel::new();
        let renderer = CodeRenderer::spawn_preview(&dir, &cancel)?;
        cancel.cancel();
        let mut renderer = renderer;
        let error = renderer.request(json!({"op":"frame"})).unwrap_err();
        drop(renderer);
        let closed = fs::read_to_string(marker);
        fs::remove_dir_all(dir)?;
        assert!(crate::cancel::is_cancelled(&error), "{error:#}");
        assert_eq!(closed?, "clean exit");
        Ok(())
    }

    #[test]
    fn cancel_unblocks_a_hung_frame() -> Result<()> {
        use crate::cancel::is_cancelled;
        let dir = unique_dir("cancel-hung")?;
        let source = r#"export default function Graphic({ time }) {
  if (time > 0.5) { while (true) {} }
  return <div style={{ position: "absolute", left: 0, top: 0, width: 10, height: 10, background: "rgb(0,255,0)" }} />;
}"#;
        let cancel = Cancel::new();
        let mut renderer = CodeRenderer::spawn(&repo_root(), &cancel)?;
        renderer.open(&CodeClip {
            fps: 30,
            source,
            width: 32,
            height: 32,
            assets: BTreeMap::new(),
        })?;
        renderer.frame(0.0, &dir.join("t0.png"))?;
        let pid = renderer.sidecar.lock().unwrap().child.id();
        let ps = Command::new("ps").args(["-ax", "-o", "pid=,ppid=,command="]).output()?;
        assert!(ps.status.success());
        let processes = String::from_utf8(ps.stdout)?;
        let chrome = processes.lines().find_map(|line| {
            let mut fields = line.split_whitespace();
            let child = fields.next()?.parse::<u32>().ok()?;
            let parent = fields.next()?.parse::<u32>().ok()?;
            (parent == pid && fields.any(|arg| arg == "--remote-debugging-pipe"))
                .then_some(child)
        }).context("renderer-owned Chrome process")?;

        let canceller = cancel.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            canceller.cancel();
        });
        let started = Instant::now();
        let err = renderer
            .frame(1.0, &dir.join("t1.png"))
            .expect_err("a cancelled hung frame must fail");
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
        assert!(is_cancelled(&err), "{err:#}");
        trigger.join().map_err(|_| anyhow::anyhow!("canceller panicked"))?;
        drop(renderer);
        assert!(!processes_running(&[pid, chrome])?);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn processes_running(pids: &[u32]) -> Result<bool> {
        let joined = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let ps = Command::new("ps").args(["-o", "pid=", "-p", &joined]).output()?;
        Ok(ps.stdout.iter().any(u8::is_ascii_digit))
    }

    #[test]
    fn cancelled_before_start_errors() -> Result<()> {
        use crate::cancel::is_cancelled;
        let cancel = Cancel::new();
        cancel.cancel();
        let Err(err) = CodeRenderer::spawn(&repo_root(), &cancel) else {
            panic!("a cancelled spawn must not start the sidecar");
        };
        assert!(is_cancelled(&err), "{err:#}");
        Ok(())
    }

    #[test]
    #[ignore]
    fn fixture_stat_card() -> Result<()> {
        let project_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/fixtures")
            .join(format!("My Agents Have Agents{}", plastic_core::format_ids::BUNDLE_EXT))
            .join("project.json");
        let text = fs::read_to_string(&project_path)
            .with_context(|| format!("read {}", project_path.display()))?;
        let project: Value = serde_json::from_str(&text).context("parse project.json")?;
        let source = project["project"]["media"]
            .as_array()
            .context("project.json has no project.media array")?
            .iter()
            .find(|m| m["data"]["fileName"] == "Stat: 874 subagents")
            .context("no media named Stat: 874 subagents")?["data"]["code"]["source"]
            .as_str()
            .context("code source is not a string")?
            .to_string();

        let clip = CodeClip {
            fps: 30,
            source: &source,
            width: 1920,
            height: 1080,
            assets: BTreeMap::new(),
        };
        let mut renderer = CodeRenderer::spawn(&repo_root(), &Cancel::new())?;
        renderer.open(&clip)?;
        let out = unique_dir("fixture-stat")?.join("plastic-stat-1.png");
        renderer.frame(1.0, &out)?;
        assert!(fs::metadata(&out)?.len() > 10 * 1024);
        Ok(())
    }
}

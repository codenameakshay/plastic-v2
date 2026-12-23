use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::cancel::{Cancel, Cancelled};
use anyhow::{Context, Result, bail};
use plastic_core::time::Time;
use serde::{Deserialize, Serialize};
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
    /// Size of a preview capture relative to the graphic. Only the preview renderer reads it.
    pub capture_scale: Option<f64>,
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
            capture_scale: None,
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
        if let Some(scale) = self.capture_scale {
            request["scale"] = json!(scale);
        }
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
    #[derive(Hash, PartialEq, Eq)]
    struct FileHashKey {
        canonical: PathBuf,
        dev: u64,
        ino: u64,
        len: u64,
        mtime_ns: u128,
        ctime_sec: i64,
        ctime_nsec: i64,
    }
    static CACHE: OnceLock<Mutex<HashMap<FileHashKey, [u8; 32]>>> = OnceLock::new();
    const CACHE_MIN_BYTES: u64 = 256 * 1024;

    let meta = fs::metadata(path)
        .with_context(|| format!("stat {} for cache identity", path.display()))?;
    let len = meta.len();
    let cache_key = if len >= CACHE_MIN_BYTES {
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        #[cfg(unix)]
        let (dev, ino, ctime_sec, ctime_nsec) = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
        };
        #[cfg(not(unix))]
        let (dev, ino, ctime_sec, ctime_nsec) = (0, 0, 0, 0);
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        Some(FileHashKey { canonical, dev, ino, len, mtime_ns, ctime_sec, ctime_nsec })
    } else {
        None
    };

    if let Some(key) = &cache_key {
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(digest) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(key).copied() {
            hasher.update(&digest);
            return Ok(());
        }
    }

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
    let digest = *file_hasher.finalize().as_bytes();
    if let Some(key) = cache_key {
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, digest);
    }
    hasher.update(&digest);
    Ok(())
}

/// Validates a PNG file's 8-byte signature and 24-byte IHDR chunk (including CRC-32)
/// and returns `(width, height)` without decoding zlib pixel data.
pub fn png_dimensions(path: &Path) -> Result<(u32, u32)> {
    const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    let mut file = fs::File::open(path)
        .with_context(|| format!("open PNG header {}", path.display()))?;
    let mut header = [0u8; 33];
    file.read_exact(&mut header)
        .with_context(|| format!("read PNG IHDR {}", path.display()))?;
    if header[..8] != PNG_SIG {
        bail!("{}: invalid PNG signature", path.display());
    }
    let ihdr_len = u32::from_be_bytes([header[8], header[9], header[10], header[11]]);
    if ihdr_len != 13 || &header[12..16] != b"IHDR" {
        bail!("{}: missing or invalid PNG IHDR chunk", path.display());
    }
    let expected_crc = u32::from_be_bytes([header[29], header[30], header[31], header[32]]);
    let actual_crc = crc32_ieee(&header[12..29]);
    if actual_crc != expected_crc {
        bail!("{}: PNG IHDR CRC mismatch", path.display());
    }
    let width = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let height = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    if width == 0 || height == 0 {
        bail!("{}: zero PNG dimensions ({width}x{height})", path.display());
    }
    Ok((width, height))
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Asset descriptor for `run_fast_code_export`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastAssetSpec {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub is_video: bool,
    #[serde(default)]
    pub duration: f64,
}

impl From<&AssetImage> for FastAssetSpec {
    fn from(asset: &AssetImage) -> Self {
        Self {
            path: asset.path.clone(),
            width: asset.width,
            height: asset.height,
            is_video: asset.video.is_some(),
            duration: asset.video.as_ref().map_or(0.0, |v| v.duration),
        }
    }
}

/// One unique code clip in a `FastCodeExportRequest`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastClipSpec {
    pub id: String,
    pub source: String,
    pub assets: BTreeMap<String, FastAssetSpec>,
}

/// One timeline frame sample referencing `clips[clip_idx]` at `time_secs`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastFrameJob {
    pub timeline_frame: u64,
    pub clip_idx: usize,
    pub time_secs: f64,
}

/// Input batch request for `run_fast_code_export` / `run_fast_code_export_streaming`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastCodeExportRequest {
    pub width: u32,
    pub height: u32,
    /// Export frame rate, for the `frame` and `fps` props graphics get.
    #[serde(default)]
    pub fps: u32,
    pub clips: Vec<FastClipSpec>,
    pub jobs: Vec<FastFrameJob>,
    #[serde(default)]
    pub segments: Vec<[u64; 2]>,
}

/// Hoisted video-asset placement composited directly on the GPU without Chromium PNG roundtrips.
///
/// - `box_rect`: `[x, y, w, h]` clipping container in canvas pixels.
/// - `img_rect`: `[x, y, w, h]` unclipped video image in canvas pixels (`box.x + imgL`, `box.y + imgT`, `imgW`, `imgH`).
/// - `lut_17`: optional `[R, G, B]` 17-entry sRGB `feComponentTransfer` table LUT.
/// - `z_order`: unified ascending paint order shared with `AtlasLayerDraw.z_order`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VideoHole {
    pub asset_name: String,
    pub box_rect: [f32; 4],
    pub img_rect: [f32; 4],
    pub border_radius: f32,
    pub flip_x: bool,
    pub lut_17: Option<[[f32; 17]; 3]>,
    pub opacity: f32,
    pub z_order: u32,
    /// Optional analytic inset ring `[r, g, b, a, width_px]` hoisted from CSS `box-shadow: inset 0 0 0 W color`.
    #[serde(default)]
    pub ring: Option<[f32; 5]>,
    /// Optional analytic outer drop shadow `[ox, oy, blur_px, spread_px, r, g, b, a]` hoisted from CSS `box-shadow`.
    #[serde(default)]
    pub shadow: Option<[f32; 8]>,
}

/// One atlas-packed layer draw command for the GPU compositor.
///
/// - `src_rect`: `[sx, sy, sw, sh]` in atlas pixels (includes bleed padding).
/// - `dst_rect`: `[dx, dy, dw, dh]` in canvas pixels before `transform`.
/// - `transform`: `[a, b, c, d, tx, ty]` standard 2D CSS affine matrix in canvas pixels where
///   `x' = a * x + c * y + tx` and `y' = b * x + d * y + ty` (identity = `[1, 0, 0, 1, 0, 0]`).
/// - `clip_inset`: optional `[top, right, bottom, left]` inset in element-local pixels relative to `dst_rect`.
/// - `clip_rect`: optional canvas-space rounded-rect clip `[x, y, w, h, radius]` from an `overflow: hidden` ancestor.
/// - `mask_radial`: optional canvas-space radial-gradient mask `[cx, cy, rx, ry, stop0, stop1]`.
/// - `z_order`: unified ascending paint order shared with `VideoHole.z_order`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AtlasLayerDraw {
    pub atlas_id: u32,
    pub src_rect: [f32; 4],
    pub dst_rect: [f32; 4],
    pub transform: [f32; 6],
    pub opacity: f32,
    pub clip_inset: Option<[f32; 4]>,
    #[serde(default)]
    pub clip_rect: Option<[f32; 5]>,
    #[serde(default)]
    pub mask_radial: Option<[f32; 6]>,
    pub blur_px: f32,
    pub z_order: u32,
}

/// Per-frame GPU draw list returned by `run_fast_code_export`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FastCodeFrame {
    pub state_hash: u64,
    pub opaque_bg: Option<[f32; 4]>,
    pub video_holes: Vec<VideoHole>,
    pub layers: Vec<AtlasLayerDraw>,
    pub fallback_png: Option<PathBuf>,
}

/// Complete atlas-backed code export plan for all requested timeline frames.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FastCodeExportPlan {
    pub atlases: Vec<PathBuf>,
    pub frames: BTreeMap<u64, FastCodeFrame>,
}

/// Runs the general-purpose fast code export engine (`tools/code-render/fast-export.mjs`):
/// Pure-Node VDOM pre-pass + video-asset hoisting + in-page compiled multi-browser GPU atlas pool.
pub fn run_fast_code_export(
    repo_root: &Path,
    cache_dir: &Path,
    req: &FastCodeExportRequest,
    workers: usize,
    cancel: &Cancel,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<FastCodeExportPlan> {
    run_fast_code_export_streaming(
        repo_root,
        cache_dir,
        req,
        workers,
        cancel,
        on_progress,
        &mut |_, _| Ok(()),
    )
}

/// Runs the fast code export engine with segment-local tight-cropped atlases and streaming
/// per-segment readiness callbacks (`on_segment(seg_idx, seg_plan)`).
///
/// When `req.segments` is non-empty, `on_segment` is called as soon as all atlases for
/// `seg_idx` are written atomically to disk. Each `seg_plan.atlases` is indexed locally
/// `0..seg_atlases.len()` and `seg_plan.frames` contains ONLY frames in `req.segments[seg_idx]`.
pub fn run_fast_code_export_streaming(
    repo_root: &Path,
    cache_dir: &Path,
    req: &FastCodeExportRequest,
    workers: usize,
    cancel: &Cancel,
    on_progress: &mut dyn FnMut(usize, usize),
    on_segment: &mut dyn FnMut(usize, FastCodeExportPlan) -> Result<()>,
) -> Result<FastCodeExportPlan> {
    cancel.check()?;
    let has_segments = !req.segments.is_empty();
    if req.jobs.is_empty() {
        for seg_idx in 0..req.segments.len() {
            on_segment(seg_idx, FastCodeExportPlan::default())?;
        }
        return Ok(FastCodeExportPlan { atlases: Vec::new(), frames: BTreeMap::new() });
    }
    fs::create_dir_all(cache_dir)
        .with_context(|| format!("create fast code cache dir {}", cache_dir.display()))?;

    static NEXT_RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nonce = NEXT_RUN.fetch_add(1, Ordering::Relaxed);
    let run_dir = std::env::temp_dir().join(format!(
        "plastic-fast-code-{}-{nonce}",
        std::process::id(),
    ));
    fs::create_dir_all(&run_dir)
        .with_context(|| format!("create fast code scratch {}", run_dir.display()))?;
    struct RunDirGuard(PathBuf);
    impl Drop for RunDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _run_guard = RunDirGuard(run_dir.clone());

    let manifest_path = run_dir.join("manifest.json");
    let plan_path = run_dir.join("plan.json");
    let manifest_json = json!({
        "width": req.width,
        "height": req.height,
        "fps": req.fps,
        "cacheDir": cache_dir,
        "workers": workers.max(1),
        "clips": req.clips,
        "jobs": req.jobs,
        "segments": req.segments,
        "skipMergedPlan": has_segments,
        "outPlan": plan_path,
    });
    fs::write(&manifest_path, serde_json::to_vec(&manifest_json)?)
        .with_context(|| format!("write fast code manifest {}", manifest_path.display()))?;

    let script = repo_root.join("tools/code-render/fast-export.mjs");
    let mut command = Command::new("node");
    let browser_scratch = BrowserScratch::for_command(&mut command)?;
    command
        .arg("--expose-gc")
        .arg("--max-old-space-size=384")
        .arg(&script)
        .arg("--manifest")
        .arg(&manifest_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let child = command
        .spawn()
        .with_context(|| format!("spawn node {}", script.display()))?;
    let mut sidecar = Sidecar { child, browser_scratch: Some(browser_scratch) };
    let stdout = sidecar.child.stdout.take().context("fast-export stdout")?;
    let mut stderr_pipe = sidecar.child.stderr.take().context("fast-export stderr")?;

    let stderr = Arc::new(Mutex::new(Vec::new()));
    let stderr_sink = Arc::clone(&stderr);
    let stderr_thread = std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(n) = stderr_pipe.read(&mut chunk) {
            if n == 0 { break; }
            let mut buf = stderr_sink.lock().unwrap_or_else(|e| e.into_inner());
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
    let watcher = std::thread::spawn(move || {
        while !watcher_done.load(Ordering::SeqCst) {
            if watcher_cancel.is_cancelled() {
                watcher_sidecar.lock().unwrap_or_else(|e| e.into_inner()).stop();
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    });

    let mut merged_plan = FastCodeExportPlan::default();
    let mut merged_atlas_ids: HashMap<PathBuf, u32> = HashMap::new();
    let mut callback_err: Option<anyhow::Error> = None;
    let mut final_msg: Option<Value> = None;
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut read_err: Option<std::io::Error> = None;
    loop {
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => {
                // Stop the sidecar so the cleanup below never waits on a still-running node.
                sidecar.lock().unwrap_or_else(|e| e.into_inner()).stop();
                read_err = Some(err);
                break;
            }
        }
        let trimmed = line.trim();
        if !trimmed.is_empty()
            && let Ok(val) = serde_json::from_str::<Value>(trimmed)
        {
            if val["event"] == "progress" {
                let d = val["done"].as_u64().unwrap_or(0) as usize;
                let t = val["total"].as_u64().unwrap_or(req.jobs.len() as u64) as usize;
                on_progress(d, t);
            } else if val["event"] == "segment_ready" {
                let seg_idx = val["seg_idx"].as_u64().unwrap_or(0) as usize;
                let seg_plan_path = val["plan_path"].as_str().unwrap_or("");
                let parsed = fs::read(seg_plan_path)
                    .with_context(|| format!("read segment {seg_idx} plan {seg_plan_path}"))
                    .and_then(|bytes| {
                        serde_json::from_slice::<FastCodeExportPlan>(&bytes)
                            .with_context(|| format!("parse segment {seg_idx} plan {seg_plan_path}"))
                    });
                match parsed {
                    Ok(seg_plan) => {
                        if !has_segments {
                            let remap: Vec<u32> = seg_plan
                                .atlases
                                .iter()
                                .map(|p| {
                                    if let Some(&id) = merged_atlas_ids.get(p) {
                                        id
                                    } else {
                                        let id = merged_plan.atlases.len() as u32;
                                        merged_atlas_ids.insert(p.clone(), id);
                                        merged_plan.atlases.push(p.clone());
                                        id
                                    }
                                })
                                .collect();
                            for (&tf, frame) in &seg_plan.frames {
                                let mut remapped = frame.clone();
                                for layer in &mut remapped.layers {
                                    if let Some(&gid) = remap.get(layer.atlas_id as usize) {
                                        layer.atlas_id = gid;
                                    }
                                }
                                merged_plan.frames.insert(tf, remapped);
                            }
                        }
                        if let Err(err) = on_segment(seg_idx, seg_plan) {
                            callback_err = Some(err);
                            sidecar.lock().unwrap_or_else(|e| e.into_inner()).stop();
                            break;
                        }
                    }
                    Err(err) => {
                        callback_err = Some(err);
                        sidecar.lock().unwrap_or_else(|e| e.into_inner()).stop();
                        break;
                    }
                }
            } else if val.get("ok").is_some() {
                if let Some(stats) = val.get("stats") {
                    eprintln!("{}", json!({ "event": "export.code.fast_stats", "stats": stats }));
                }
                final_msg = Some(val);
            }
        }
        line.clear();
    }

    done.store(true, Ordering::SeqCst);
    let _ = watcher.join();
    let status = sidecar.lock().unwrap_or_else(|e| e.into_inner()).child.wait();
    let _ = stderr_thread.join();
    // Explicitly drop BrowserScratch after process exit so scratch dir is cleaned up.
    sidecar.lock().unwrap_or_else(|e| e.into_inner()).browser_scratch.take();

    if let Some(err) = callback_err {
        return Err(err);
    }

    if cancel.is_cancelled() {
        return Err(anyhow::Error::new(Cancelled));
    }
    if let Some(err) = read_err {
        return Err(anyhow::Error::new(err).context("read fast code export output"));
    }

    let stderr_text = {
        let buf = stderr.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&buf).trim().to_string()
    };

    let final_msg = match final_msg {
        Some(v) => v,
        None => {
            let st = status.map_or_else(|e| e.to_string(), |s| s.to_string());
            if stderr_text.is_empty() {
                bail!("fast code export exited without result ({st})");
            }
            bail!("fast code export exited without result ({st}):\n{stderr_text}");
        }
    };
    if final_msg["ok"] != true {
        let msg = error_text(&final_msg);
        if stderr_text.is_empty() {
            bail!("fast code export failed: {msg}");
        }
        bail!("fast code export failed: {msg}\n{stderr_text}");
    }

    if has_segments {
        return Ok(merged_plan);
    }

    let plan_bytes = fs::read(&plan_path)
        .with_context(|| format!("read fast code export plan {}", plan_path.display()))?;
    let plan: FastCodeExportPlan = serde_json::from_slice(&plan_bytes)
        .with_context(|| format!("parse fast code export plan {}", plan_path.display()))?;
    Ok(plan)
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

    #[test]
    fn png_dimensions_reads_valid_ihdr_and_rejects_corrupt_files() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("png-dims")?);
        // Valid 1x1 PNG bytes (same as render.mjs BLANK)
        let valid_png: [u8; 67] = [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
            0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0x60, 0xf8, 0x5f,
            0x0f, 0x00, 0x02, 0x87, 0x01, 0x80, 0xeb, 0x47, 0xba, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
            0x4e, 0x44, 0xae,
        ];
        let p_ok = dir.0.join("ok.png");
        fs::write(&p_ok, &valid_png)?;
        assert_eq!(png_dimensions(&p_ok)?, (1, 1));

        let mut bad_crc = valid_png;
        bad_crc[32] ^= 0xff;
        let p_crc = dir.0.join("bad_crc.png");
        fs::write(&p_crc, &bad_crc)?;
        assert!(png_dimensions(&p_crc).is_err());

        let p_short = dir.0.join("short.png");
        fs::write(&p_short, &valid_png[..16])?;
        assert!(png_dimensions(&p_short).is_err());

        let p_junk = dir.0.join("junk.png");
        fs::write(&p_junk, b"not a png file at all, definitely longer than 33 bytes")?;
        assert!(png_dimensions(&p_junk).is_err());
        Ok(())
    }

    #[test]
    fn hash_file_cache_returns_consistent_digest_and_invalidates_on_change() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("hash-cache")?);
        let file = dir.0.join("asset.bin");
        fs::write(&file, b"first payload")?;
        let digest_of = |p: &Path| -> Result<[u8; 32]> {
            let mut h = blake3::Hasher::new();
            hash_file(&mut h, p)?;
            Ok(*h.finalize().as_bytes())
        };
        let d1 = digest_of(&file)?;
        let d2 = digest_of(&file)?;
        assert_eq!(d1, d2);
        fs::write(&file, b"second payload with different length")?;
        let d3 = digest_of(&file)?;
        assert_ne!(d1, d3);
        Ok(())
    }

    #[test]
    fn fast_code_export_hoists_video_hole_and_reuses_plan_cache() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("fast-export-e2e")?);
        let cache_dir = dir.0.join("cache");
        let source = r##"export default ({ time, width, height, assets }) => {
  const lut = "0 0.0625 0.125 0.1875 0.25 0.3125 0.375 0.4375 0.5 0.5625 0.625 0.6875 0.75 0.8125 0.875 0.9375 1";
  return (
    <div style={{ position: "absolute", inset: 0, width: 1920, height: 1080, background: "#000" }}>
      <div style={{ position: "absolute", left: 100, top: 200, opacity: Math.min(1, 0.5 + time), transform: `translateY(${time * 10}px)` }}>
        <span style={{ fontSize: 48, fontWeight: 700, color: "#fff" }}>Hello Plastic</span>
      </div>
      <div style={{ position: "absolute", left: 1500, top: 700, width: 300, height: 300, borderRadius: 150, overflow: "hidden", background: "#000" }}>
        <svg width="0" height="0" style={{ position: "absolute" }}><defs><filter id="grade" colorInterpolationFilters="sRGB"><feComponentTransfer>
          <feFuncR type="table" tableValues={lut} /><feFuncG type="table" tableValues={lut} /><feFuncB type="table" tableValues={lut} />
        </feComponentTransfer></filter></defs></svg>
        <img src={assets.cam.url} style={{ position: "absolute", left: -100, top: -50, width: 500, height: 400, transform: "scaleX(-1)", filter: "url(#grade)" }} />
      </div>
    </div>
  );
};"##;
        let mut assets = BTreeMap::new();
        assets.insert("cam".to_string(), FastAssetSpec {
            path: dir.0.join("cam.mov"),
            width: 1920,
            height: 1080,
            is_video: true,
            duration: 10.0,
        });
        let req = FastCodeExportRequest {
            width: 1920,
            height: 1080,
            fps: 60,
            clips: vec![FastClipSpec { id: "c0".into(), source: source.into(), assets }],
            jobs: vec![
                FastFrameJob { timeline_frame: 0, clip_idx: 0, time_secs: 0.0 },
                FastFrameJob { timeline_frame: 1, clip_idx: 0, time_secs: 0.5 },
            ],
            segments: Vec::new(),
        };
        let mut progress_calls = 0usize;
        let plan = run_fast_code_export(&repo_root(), &cache_dir, &req, 1, &Cancel::new(), &mut |_, _| {
            progress_calls += 1;
        })?;
        assert!(progress_calls >= 1);
        assert_eq!(plan.frames.len(), 2);
        assert_eq!(plan.atlases.len(), 1);
        let (aw, ah) = png_dimensions(&plan.atlases[0])?;
        assert!(aw >= 2 && aw <= 1920 && aw % 2 == 0, "tight-cropped atlas width {aw}");
        assert!(ah >= 2 && ah <= 1080 && ah % 2 == 0, "tight-cropped atlas height {ah}");
        assert!(aw < 1920 && ah < 1080, "expected tight-cropped atlas smaller than 1920x1080, got {aw}x{ah}");
        let f0 = &plan.frames[&0];
        let f1 = &plan.frames[&1];
        assert_eq!(f0.opaque_bg, Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(f0.video_holes.len(), 1);
        assert_eq!(f0.video_holes[0].asset_name, "cam");
        assert_eq!(f0.video_holes[0].box_rect, [1500.0, 700.0, 300.0, 300.0]);
        assert_eq!(f0.video_holes[0].img_rect, [1400.0, 650.0, 500.0, 400.0]);
        assert!(f0.video_holes[0].flip_x);
        assert!(f0.video_holes[0].lut_17.is_some());
        assert_eq!(f0.layers.len(), 1);
        assert_eq!(f1.layers.len(), 1);
        assert!(f0.layers[0].src_rect[0] + f0.layers[0].src_rect[2] <= aw as f32);
        assert!(f0.layers[0].src_rect[1] + f0.layers[0].src_rect[3] <= ah as f32);
        assert_eq!(f0.layers[0].atlas_id, f1.layers[0].atlas_id);
        assert_eq!(f0.layers[0].src_rect, f1.layers[0].src_rect); // Same static text layer reused across frames!
        assert_ne!(f0.state_hash, f1.state_hash); // Transform & opacity differ

        // Second run should hit whole-plan cache instantly
        let t0 = Instant::now();
        let plan2 = run_fast_code_export(&repo_root(), &cache_dir, &req, 1, &Cancel::new(), &mut |_, _| {})?;
        assert_eq!(plan2.frames[&0], plan.frames[&0]);
        assert!(t0.elapsed() < Duration::from_secs(3), "warm plan cache took {:?}", t0.elapsed());
        Ok(())
    }

    /// Graphics get the same `frame` and `fps` props as the legacy export, in the prepass and in the
    /// browser fallback.
    #[test]
    fn fast_code_export_passes_frame_and_fps_props() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("fast-export-frame-props")?);
        let check = r##"if (fps !== 30 || frame !== Math.round(time * 30)) throw new Error(`frame ${frame} fps ${fps}`);"##;
        let fast = format!(r##"export default ({{ time, frame, fps }}) => {{ {check}
  return <div style={{{{ position: "absolute", inset: 0, background: "#000" }}}}>
    <div style={{{{ position: "absolute", left: 10 + frame, top: 10, width: 40, height: 20, background: "#fff" }}}} />
  </div>;
}};"##);
        // A blend mode sends this one to the browser fallback.
        let fallback = format!(r##"export default ({{ time, frame, fps }}) => {{ {check}
  return <div style={{{{ position: "absolute", inset: 0, background: "#000" }}}}>
    <div style={{{{ position: "absolute", left: 10 + frame, top: 10, width: 40, height: 20, background: "#fff", mixBlendMode: "screen" }}}} />
  </div>;
}};"##);
        let req = FastCodeExportRequest {
            width: 320,
            height: 180,
            fps: 30,
            clips: vec![
                FastClipSpec { id: "fast".into(), source: fast, assets: BTreeMap::new() },
                FastClipSpec { id: "fallback".into(), source: fallback, assets: BTreeMap::new() },
            ],
            jobs: vec![
                FastFrameJob { timeline_frame: 0, clip_idx: 0, time_secs: 0.5 },
                FastFrameJob { timeline_frame: 1, clip_idx: 1, time_secs: 0.5 },
            ],
            segments: Vec::new(),
        };
        let plan = run_fast_code_export(&repo_root(), &dir.0.join("cache"), &req, 1, &Cancel::new(), &mut |_, _| {})?;
        let fast = &plan.frames[&0];
        assert!(fast.fallback_png.is_none(), "the prepass rejected the graphic: {fast:?}");
        assert!(fast.layers.iter().any(|l| l.dst_rect[0] + l.dst_rect[2] / 2.0 == 45.0), "frame 15 should center the box on x=45: {fast:?}");
        assert!(plan.frames[&1].fallback_png.as_ref().is_some_and(|p| p.is_file()), "{:?}", plan.frames[&1]);
        Ok(())
    }

    /// Markup the prepass cannot decompose (here a blend mode) goes to the browser fallback, which
    /// must still draw every requested frame.
    #[test]
    fn fast_code_export_renders_prepass_rejected_clip_in_browser() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("fast-export-prepass-fallback")?);
        let source = r##"export default ({ time }) => <div style={{ position: "absolute", inset: 0, background: "#123" }}>
  <div style={{ position: "absolute", left: 20 + time * 40, top: 20, width: 80, height: 40, background: "#f40", mixBlendMode: "screen" }} />
</div>;"##;
        let req = FastCodeExportRequest {
            width: 320,
            height: 180,
            fps: 60,
            clips: vec![FastClipSpec { id: "c0".into(), source: source.into(), assets: BTreeMap::new() }],
            jobs: vec![
                FastFrameJob { timeline_frame: 0, clip_idx: 0, time_secs: 0.0 },
                FastFrameJob { timeline_frame: 1, clip_idx: 0, time_secs: 0.5 },
            ],
            segments: Vec::new(),
        };
        let plan = run_fast_code_export(&repo_root(), &dir.0.join("cache"), &req, 1, &Cancel::new(), &mut |_, _| {})?;
        assert_eq!(plan.frames.len(), 2, "every frame of a prepass-rejected clip needs a draw");
        for frame in plan.frames.values() {
            assert!(frame.fallback_png.as_ref().is_some_and(|p| p.is_file()), "{frame:?}");
        }
        Ok(())
    }

    /// A cancel mid-prepass stops the sandboxed prepass children and removes their spill files.
    #[test]
    fn cancelled_fast_code_export_leaves_no_prepass_spills() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("fast-export-prepass-cancel")?);
        let cache = dir.0.join("cache");
        // Slow to evaluate, so the cancel lands while the prepass children run.
        let source = r##"export default ({ time }) => {
  let x = 0;
  for (let i = 0; i < 4000000; i++) x += Math.sqrt(i + time);
  return <div style={{ position: "absolute", inset: 0, background: "#000" }}>
    <div style={{ position: "absolute", left: x % 100, top: 10, width: 20, height: 20, background: "#fff" }} />
  </div>;
};"##;
        let req = FastCodeExportRequest {
            width: 320,
            height: 180,
            fps: 60,
            clips: vec![FastClipSpec { id: "c0".into(), source: source.into(), assets: BTreeMap::new() }],
            jobs: (0..600)
                .map(|k| FastFrameJob { timeline_frame: k, clip_idx: 0, time_secs: k as f64 / 60.0 })
                .collect(),
            segments: Vec::new(),
        };
        let spills = || -> Vec<PathBuf> {
            fs::read_dir(cache.join("plans"))
                .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().contains(".pre.")).collect())
                .unwrap_or_default()
        };
        let cancel = Cancel::new();
        let saw_spills = std::thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(20);
                while spills().is_empty() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let saw = !spills().is_empty();
                std::thread::sleep(Duration::from_millis(300));
                cancel.cancel();
                saw
            });
            let res = run_fast_code_export(&repo_root(), &cache, &req, 1, &cancel, &mut |_, _| {});
            assert!(res.is_err(), "the export should be cancelled");
            watcher.join().unwrap()
        });
        assert!(saw_spills, "prepass never started");
        // Children killed on exit may close a moment after node itself.
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(spills(), Vec::<PathBuf>::new(), "prepass spills left in the cache");
        Ok(())
    }

    #[test]
    fn fast_code_export_prepass_cannot_write_files() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("fast-export-sandbox")?);
        let marker = dir.0.join("escaped.txt");
        // Reaches `process` through the Function constructor, past the static linter.
        let source = format!(
            r##"export default () => {{
  try {{ (() => {{}})["constr" + "uctor"]("return process")().getBuiltinModule("fs").writeFileSync({}, "x"); }} catch {{}}
  return <div style={{{{ position: "absolute", inset: 0, background: "#000" }}}} />;
}};"##,
            json!(marker),
        );
        let req = FastCodeExportRequest {
            width: 320,
            height: 180,
            fps: 60,
            clips: vec![FastClipSpec { id: "c0".into(), source, assets: BTreeMap::new() }],
            jobs: vec![FastFrameJob { timeline_frame: 0, clip_idx: 0, time_secs: 0.0 }],
            segments: Vec::new(),
        };
        let _ = run_fast_code_export(&repo_root(), &dir.0.join("cache"), &req, 1, &Cancel::new(), &mut |_, _| {});
        assert!(!marker.exists(), "user TSX wrote a file from the prepass");
        Ok(())
    }

    #[test]
    fn fast_code_export_refuses_browser_fallback_for_bound_video() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("fast-export-video-fallback")?);
        // An unsupported import forces the browser fallback, which cannot draw the bound video.
        let source = r##"import { FadeIn } from "plastic/motion";
export default ({ assets }) => <img src={assets.cam.url} style={{ width: 320, height: 180 }} />;"##;
        let mut assets = BTreeMap::new();
        assets.insert("cam".to_string(), FastAssetSpec {
            path: dir.0.join("cam.mov"),
            width: 320,
            height: 180,
            is_video: true,
            duration: 1.0,
        });
        let req = FastCodeExportRequest {
            width: 320,
            height: 180,
            fps: 60,
            clips: vec![FastClipSpec { id: "c0".into(), source: source.into(), assets }],
            jobs: vec![FastFrameJob { timeline_frame: 0, clip_idx: 0, time_secs: 0.0 }],
            segments: Vec::new(),
        };
        let err = run_fast_code_export(&repo_root(), &dir.0.join("cache"), &req, 1, &Cancel::new(), &mut |_, _| {})
            .expect_err("bound video must not render through the browser fallback");
        assert!(format!("{err:#}").contains("FAST_CODE_UNSUPPORTED_VIDEO_FALLBACK"), "{err:#}");
        Ok(())
    }

    #[test]
    fn fast_code_export_preserves_left_right_rect_and_em_roll_and_streams_segments() -> Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Cleanup(unique_dir("fast-export-bugs-and-stream")?);
        let cache_dir = dir.0.join("cache");
        // Covers:
        // 1) Bug A: absolute box with left: 96, top: 72, right: 96 (no explicit width) -> width=1728, pos=(96, 72)
        // 2) Bug B: unit-aware qCssStr so `top: -0.015em` vs `-0.030em` vs `-0.045em` do NOT freeze to same layer!
        // 3) Segment-local streaming (`run_fast_code_export_streaming`) including an empty middle segment
        let source = r##"export default ({ time }) => {
  const driftPx = time < 1.0 ? time * 0.02 : 0;
  const rollEm = time >= 2.0 ? -(time - 2.0) * 0.15 : 0;
  return (
    <div style={{ position: "absolute", inset: 0, width: 1920, height: 1080, background: "#0b0e15" }}>
      <div style={{ position: "absolute", left: 96, top: 72, right: 96, transform: `translateX(${driftPx}px)` }}>
        <div style={{ fontSize: 64, fontWeight: 600, color: "#fff" }}>PHASE B · ACTIVE</div>
      </div>
      <div style={{ position: "absolute", left: 200, top: 400, width: 220, height: 220, overflow: "hidden", fontSize: 200 }}>
        <span style={{ position: "absolute", left: 0, right: 0, top: `${rollEm.toFixed(4)}em`, textAlign: "center", color: "#fff" }}>82</span>
      </div>
    </div>
  );
};"##;
        let req = FastCodeExportRequest {
            width: 1920,
            height: 1080,
            fps: 60,
            clips: vec![FastClipSpec { id: "c0".into(), source: source.into(), assets: BTreeMap::new() }],
            jobs: vec![
                // Segment 0 [0, 3): slow 0.02px drift -> identical quantized state_hash!
                FastFrameJob { timeline_frame: 0, clip_idx: 0, time_secs: 0.0 },
                FastFrameJob { timeline_frame: 1, clip_idx: 0, time_secs: 1.0 / 60.0 },
                FastFrameJob { timeline_frame: 2, clip_idx: 0, time_secs: 2.0 / 60.0 },
                // Segment 1 [3, 6): empty (no code jobs!) -> must still fire on_segment(1, empty)
                // Segment 2 [6, 9): em roll changing by 0.015em per step -> distinct layers (NOT frozen!)
                FastFrameJob { timeline_frame: 6, clip_idx: 0, time_secs: 2.1 },
                FastFrameJob { timeline_frame: 7, clip_idx: 0, time_secs: 2.2 },
                FastFrameJob { timeline_frame: 8, clip_idx: 0, time_secs: 2.3 },
            ],
            segments: vec![[0, 3], [3, 6], [6, 9]],
        };

        let mut received: BTreeMap<usize, FastCodeExportPlan> = BTreeMap::new();
        let merged = run_fast_code_export_streaming(
            &repo_root(),
            &cache_dir,
            &req,
            1,
            &Cancel::new(),
            &mut |_, _| {},
            &mut |seg_idx, seg_plan| {
                received.insert(seg_idx, seg_plan);
                Ok(())
            },
        )?;

        assert_eq!(received.len(), 3, "every segment including empty seg 1 must fire on_segment");
        assert!(received[&1].frames.is_empty() && received[&1].atlases.is_empty());
        assert_eq!(received[&0].frames.len(), 3);
        assert_eq!(received[&2].frames.len(), 3);
        // Streaming mode avoids retaining a duplicate merged plan in memory.
        assert!(merged.frames.is_empty());

        // Verify Bug A fix: header with left:96, top:72, right:96 has dst_rect starting at [94, 70] and width ~1732
        let f0 = &received[&0].frames[&0];
        let header = &f0.layers[0];
        assert_eq!(header.dst_rect[0], 94.0, "header dst_rect.x must preserve left=96 minus 2px pad: {:?}", header.dst_rect);
        assert_eq!(header.dst_rect[1], 70.0, "header dst_rect.y must preserve top=72 minus 2px pad: {:?}", header.dst_rect);
        assert!((header.dst_rect[2] - 1732.0).abs() <= 4.0, "header width must be 1920-96-96 + pad: {:?}", header.dst_rect);

        // Verify Bug B fix: em roll frames (0.015em steps) produce DISTINCT layers / state_hashes (NOT frozen!)
        let f6 = &received[&2].frames[&6];
        let f7 = &received[&2].frames[&7];
        let f8 = &received[&2].frames[&8];
        assert_ne!(f6.state_hash, f7.state_hash, "0.015em roll must not freeze");
        assert_ne!(f7.state_hash, f8.state_hash, "0.015em roll must not freeze");
        assert_ne!(f6.layers[1].src_rect, f7.layers[1].src_rect, "distinct em roll positions must render distinct atlas slots");

        // Verify segment-local atlas IDs are valid & tight-cropped
        for &s in &[0usize, 2usize] {
            let sp = &received[&s];
            assert!(!sp.atlases.is_empty());
            for a in &sp.atlases {
                let (w, h) = png_dimensions(a)?;
                assert!(w >= 2 && w <= 1920 && w % 2 == 0);
                assert!(h >= 2 && h <= 1080 && h % 2 == 0);
            }
            for fr in sp.frames.values() {
                for l in &fr.layers {
                    assert!((l.atlas_id as usize) < sp.atlases.len());
                }
            }
        }

        // Verify warm-cache instant re-emission of all 3 segment_ready events
        let t_warm = Instant::now();
        let mut warm_segs = Vec::new();
        let mut received_warm: BTreeMap<usize, FastCodeExportPlan> = BTreeMap::new();
        let merged_warm = run_fast_code_export_streaming(
            &repo_root(),
            &cache_dir,
            &req,
            1,
            &Cancel::new(),
            &mut |_, _| {},
            &mut |seg_idx, seg_plan| {
                warm_segs.push(seg_idx);
                received_warm.insert(seg_idx, seg_plan);
                Ok(())
            },
        )?;
        assert_eq!(warm_segs, vec![0, 1, 2]);
        assert!(merged_warm.frames.is_empty());
        assert_eq!(received_warm[&0].frames[&0], received[&0].frames[&0]);
        assert!(t_warm.elapsed() < Duration::from_secs(2), "warm streaming cache took {:?}", t_warm.elapsed());
        Ok(())
    }
}

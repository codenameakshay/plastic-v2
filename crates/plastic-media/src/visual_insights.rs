//! Local Vision labels and OCR for one representative frame per shot.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const HELPER: &str = include_str!("../../../tools/vision/labels.swift");
// Bump when shot detection or frame selection changes. Swift changes are hashed separately.
const ALGORITHM: &str = "visual-insights-v2";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualSegment {
    pub from: f64,
    pub to: f64,
    pub labels: Vec<String>,
    pub text: Vec<String>,
}

/// A cheap check for rejecting stale search entries without rehashing media on the UI thread.
/// It leaves out the device number: macOS can renumber an APFS volume across a reboot or remount,
/// which made every saved analysis stale. Stamps saved with a `device` field still load.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceStamp {
    inode: u64,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl SourceStamp {
    pub fn read(source: &Path) -> Result<Self> {
        let m = source.metadata().with_context(|| format!("inspect {}", source.display()))?;
        ensure!(m.is_file(), "source media is not a file");
        Ok(Self {
            inode: m.ino(), len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()), changed: (m.ctime(), m.ctime_nsec()),
        })
    }
}

#[derive(Serialize, Deserialize)]
struct CacheEntry {
    version: Version,
    stamp: SourceStamp,
    fingerprint: String,
    segments: Vec<VisualSegment>,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
struct Version {
    algorithm: String,
    helper: String,
}

impl Version {
    fn current() -> Self {
        Self { algorithm: ALGORITHM.into(), helper: blake3::hash(HELPER.as_bytes()).to_hex().to_string() }
    }
}

/// Read only previously analyzed video. A changed source or version is a miss.
/// No decoding, compilation, or content scan happens here.
pub fn cached_visual_insights(project: &Path, source: &Path) -> Option<Vec<VisualSegment>> {
    let path = cache_path(project, source).ok()?;
    let entry = read_cache(&path, &Version::current())?;
    (SourceStamp::read(source).ok() == Some(entry.stamp)).then_some(entry.segments)
}

/// Analyze video locally, or reuse the result for the same source contents and algorithm.
pub fn visual_insights(project: &Path, source: &Path) -> Result<Vec<VisualSegment>> {
    analyze_cached(project, source, Version::current(), || {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute())
            .context("Set HOME to an absolute path to use the local Vision helper.")?;
        analyze(source, &home)
    })
}

// Use one slot per source, beside the project's cached speech transcripts.
fn cache_path(project: &Path, source: &Path) -> Result<PathBuf> {
    let source = source.canonicalize().context("resolve insights source")?;
    let id = blake3::hash(source.as_os_str().as_encoded_bytes()).to_hex();
    Ok(project.join(".plastic/transcripts/visual").join(format!("{id}.json")))
}

fn read_cache(path: &Path, version: &Version) -> Option<CacheEntry> {
    if !path.symlink_metadata().ok()?.is_file() { return None; }
    let entry: CacheEntry = serde_json::from_reader(File::open(path).ok()?).ok()?;
    (&entry.version == version && !entry.segments.is_empty()
        && entry.segments.iter().all(|s| s.from >= 0. && s.to.is_finite() && s.to > s.from))
        .then_some(entry)
}

fn analyze_cached(
    project: &Path, source: &Path, version: Version,
    run: impl FnOnce() -> Result<Vec<VisualSegment>>,
) -> Result<Vec<VisualSegment>> {
    let path = cache_path(project, source)?;
    let stamp = SourceStamp::read(source)?;
    let cached = read_cache(&path, &version);
    let mut hash = blake3::Hasher::new();
    hash.update_reader(File::open(source)?).context("hash source media")?;
    let fingerprint = hash.finalize().to_hex().to_string();
    let unchanged = cached.filter(|entry| entry.fingerprint == fingerprint);
    let segments = match unchanged {
        Some(entry) if entry.stamp == stamp => {
            ensure!(SourceStamp::read(source)? == stamp, "Source changed during analysis.");
            return Ok(entry.segments);
        }
        Some(entry) => entry.segments,
        _ => run()?,
    };
    ensure!(SourceStamp::read(source)? == stamp, "Source changed during analysis.");
    let path_dir = path.parent().unwrap();
    // Do not follow a project-side symlink into another directory while writing the cache.
    let mut dir = project.to_path_buf();
    for part in [".plastic", "transcripts", "visual"] {
        dir.push(part);
        private_dir(&dir, false)?;
    }
    let staging = Scratch::new(path_dir)?;
    let tmp = staging.0.join("entry.json");
    let entry = CacheEntry { version, stamp, fingerprint, segments };
    serde_json::to_writer(File::create(&tmp)?, &entry)?;
    fs::rename(tmp, path).context("publish visual insights")?;
    Ok(entry.segments)
}

fn analyze(source: &Path, home: &Path) -> Result<Vec<VisualSegment>> {
    let shots = crate::scenes::scene_segments(source)?;
    let scratch = Scratch::new(&std::env::temp_dir())?;
    let mut names = Vec::with_capacity(shots.len());
    for (i, shot) in shots.iter().enumerate() {
        let name = format!("{i}.jpg");
        let frame = scratch.0.join(&name);
        // Use the first frame: a midpoint seek can cross into the next shot
        // for short or irregularly timed shots. Round below the cut's PTS.
        let at = (shot.start - 0.000_001).max(0.);
        extract_frame(source, at, &frame)?;
        names.push(name);
    }
    let manifest = scratch.0.join("frames.json");
    serde_json::to_writer(File::create(&manifest)?, &names)?;
    let bin = helper(home)?;
    let labels = label_frames(&bin, &manifest, home)?;
    ensure!(labels.len() == shots.len(), "Vision returned the wrong number of frames");
    Ok(shots.into_iter().zip(labels).map(|(shot, labels)| VisualSegment {
        from: shot.start, to: shot.end, labels: labels.labels, text: labels.text,
    }).collect())
}

#[derive(Deserialize)]
struct FrameLabels {
    labels: Vec<String>,
    text: Vec<String>,
}

fn label_frames(bin: &Path, manifest: &Path, home: &Path) -> Result<Vec<FrameLabels>> {
    let output = Command::new(bin).arg(manifest).env("HOME", home).stdin(Stdio::null())
        .output().context("run local Vision helper")?;
    ensure!(output.status.success(), "Vision analysis failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    serde_json::from_slice(&output.stdout).context("read Vision labels")
}

fn extract_frame(source: &Path, at: f64, frame: &Path) -> Result<()> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-protocol_whitelist", "file", "-ss", &format!("{at:.6}"), "-i"])
        .arg(source)
        .args(["-map", "0:V:0", "-an", "-frames:v", "1", "-vf",
            "scale=960:960:force_original_aspect_ratio=decrease", "-q:v", "2", "-f", "image2", "-update", "1"])
        .arg(frame).output().context("extract frame for Vision")?;
    ensure!(output.status.success(), "extract Vision frame: {}", String::from_utf8_lossy(&output.stderr).trim());
    ensure!(frame.is_file(), "No frame for shot at {at:.3}s");
    Ok(())
}

fn helper(home: &Path) -> Result<PathBuf> {
    let dir = home.join("Library/Caches/plastic/vision");
    private_dir(&dir, true)?;
    let bin = dir.join(format!("labels-{}", Version::current().helper));
    if bin.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0 && m.permissions().mode() & 0o122 == 0o100) {
        return Ok(bin);
    }
    let staging = Scratch::new(&dir)?;
    let tmp = compile(HELPER, &staging.0, home)?;
    fs::rename(tmp, &bin).context("install local Vision helper")?;
    Ok(bin)
}

fn compile(code: &str, dir: &Path, home: &Path) -> Result<PathBuf> {
    let src = dir.join("main.swift");
    fs::write(&src, code)?;
    let bin = dir.join("helper");
    let output = Command::new("swiftc").args(["-O", "-module-cache-path"]).arg(dir.join("modules"))
        .arg(src).arg("-o").arg(&bin).env("HOME", home).stdin(Stdio::null())
        .output().context("run swiftc (install Xcode command line tools)")?;
    // Compiler diagnostics can include local environment values.
    ensure!(output.status.success(), "Build the Vision helper: swiftc failed ({}). Check the Xcode command line tools.", output.status);
    ensure!(bin.metadata()?.len() > 0, "swiftc did not write the Vision helper");
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700))?;
    Ok(bin)
}

pub(crate) fn private_dir(path: &Path, recursive: bool) -> Result<()> {
    match fs::DirBuilder::new().mode(0o700).recursive(recursive).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error).with_context(|| format!("create {}", path.display())),
    }
    let info = path.symlink_metadata()?;
    ensure!(info.is_dir() && info.permissions().mode() & 0o022 == 0,
        "{} must be a directory writable only by its owner", path.display());
    Ok(())
}

pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    pub(crate) fn new(parent: &Path) -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let path = parent.join(format!("plastic-stage-{}-{now}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
#[path = "visual_insights_tests.rs"]
mod tests;

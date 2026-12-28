use crate::cancel::Cancel;
use crate::probe::{PtsIndex, probe, pts_index_cached};
use crate::visual_insights::{Scratch, SourceStamp, private_dir};
use anyhow::{Context, Result, bail, ensure};
use plastic_core::stabilize::{Stabilize, StabilizeMode, StabilizeModel};
use plastic_core::time::Time;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::ops::Range;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::Duration;

mod path;
pub use path::{Jitter, Prepared, Report, Sample};

#[cfg(test)]
mod tests;

const HELPER: &str = include_str!("../../../tools/matte/stabilize.swift");
const PERSPECTIVE_HELPER: &str = include_str!("../../../tools/matte/stabilize_perspective.swift");
/// Compiled in front of every embedded helper.
const LEFTOVER: &str = include_str!("../../../tools/matte/leftover.swift");
/// These name the saved paths, so projects keep their analysis when a helper changes without measuring
/// differently. Replace one when its helper gives other numbers for the same video.
const PATHS: &str = "eae41bac6ff973a7b958dd23cd6645a4c375ec7f5a149f682918301d1620dfb9";
const PERSPECTIVE_PATHS: &str = "e52c592c5a583671d949323d584e41926682078993b8ffc2826468b379f1976b";
const POLL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize)]
struct Pose {
    x: f64,
    y: f64,
    angle: f64,
    log_scale: f64,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
struct Observation {
    #[serde(flatten)]
    pose: Pose,
    tracked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    band_delta: Option<[f64; 2]>,
    /// Frame-0 to this frame in centred source pixels, h33 = 1; perspective analyses only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    homography: Option<[f64; 8]>,
    /// This frame's own fit fell back to a similarity.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fallback: bool,
}

#[derive(Deserialize)]
struct Line<T> {
    at: f64,
    #[serde(flatten)]
    value: T,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Analysis {
    width: u32,
    height: u32,
    index: PtsIndex,
    frames: Vec<Observation>,
}

impl Analysis {
    fn valid(&self) -> bool {
        self.width > 0 && self.height > 0 && self.index.is_valid() && self.index.len() == self.frames.len()
            && self.frames.iter().any(|f| f.tracked)
            && self.frames.iter().all(|f| {
                let Pose { x, y, angle, log_scale } = f.pose;
                [x, y, angle, log_scale].iter().all(|v| v.is_finite())
                    && x.abs() <= 16. * f64::from(self.width)
                    && y.abs() <= 16. * f64::from(self.height)
                    && angle.abs() <= std::f64::consts::TAU && log_scale.abs() <= 4.
                    && f.band_delta.is_none_or(|xy| xy.iter().all(|v| v.is_finite()))
                    && f.homography.is_none_or(|h| h.iter().all(|v| v.is_finite()))
            })
    }

    pub fn prepare(&self, settings: Stabilize) -> Result<Prepared> {
        self.prepare_in_range(settings, 0.0..f64::INFINITY)
    }

    pub fn prepare_in_range(&self, settings: Stabilize, seconds: Range<f64>) -> Result<Prepared> {
        settings.validate().map_err(anyhow::Error::msg)?;
        ensure!(seconds.start.is_finite() && seconds.start >= 0.0 && seconds.end > seconds.start,
            "stabilization report range must be nonnegative and increasing");
        path::prepare(self, settings, seconds)
    }
}

#[derive(Deserialize, Serialize)]
struct Locator {
    stamp: SourceStamp,
    key: String,
}

struct Cache {
    root: PathBuf,
    locator: PathBuf,
}

impl Cache {
    fn new(project: &Path, source: &Path) -> Result<Self> {
        let root = project.join(".plastic/stabilize");
        let abs = source.canonicalize().context("resolve stabilization source")?;
        let id = blake3::hash(abs.as_os_str().as_encoded_bytes());
        let locator = root.join(format!("source-{id}.json"));
        Ok(Self { root, locator })
    }

    #[cfg(test)]
    fn data(&self, key: &str) -> PathBuf {
        self.data_for(StabilizeModel::Similarity, key)
    }

    fn data_for(&self, model: StabilizeModel, key: &str) -> PathBuf {
        match model {
            StabilizeModel::Similarity => self.root.join(format!("path-v1-{PATHS}-{key}.json")),
            StabilizeModel::Perspective => self.root.join(format!("perspective-v1-{PERSPECTIVE_PATHS}-{key}.json")),
        }
    }

    #[cfg(test)]
    fn locate(&self, source: &Path) -> Result<PathBuf> {
        self.locate_for(source, StabilizeModel::Similarity)
    }

    fn locate_for(&self, source: &Path, model: StabilizeModel) -> Result<PathBuf> {
        let locator: Locator = read_json(&self.locator)?;
        ensure!(SourceStamp::read(source)? == locator.stamp, "stabilization source changed");
        ensure!(blake3::Hash::from_hex(&locator.key).is_ok(), "invalid stabilization cache key");
        Ok(self.data_for(model, &locator.key))
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    ensure!(path.symlink_metadata()?.is_file(), "not a regular cache file");
    serde_json::from_reader(BufReader::new(File::open(path)?)).context("read stabilization cache")
}

fn read_analysis(path: &Path) -> Result<Analysis> {
    let analysis: Analysis = read_json(path)?;
    ensure!(analysis.valid(), "invalid stabilization analysis");
    Ok(analysis)
}

fn publish_json(path: &Path, data: &impl Serialize) -> Result<()> {
    let stage = Scratch::new(path.parent().context("cache parent")?)?;
    let tmp = stage.0.join("entry.json");
    let mut out = BufWriter::new(File::create(&tmp)?);
    serde_json::to_writer(&mut out, data)?;
    out.flush()?;
    fs::rename(tmp, path).context("publish stabilization cache")
}

pub fn load(project: &Path, source: &Path) -> Result<Analysis> {
    load_model(project, source, StabilizeModel::Similarity)
}

/// The cached analysis for one motion model; perspective analyses come from their own tracker.
pub fn load_model(project: &Path, source: &Path, model: StabilizeModel) -> Result<Analysis> {
    let file = cache_file_for(project, source, model)?;
    read_analysis(&file).context("Read stabilization analysis. Run plastic media stabilize --refresh if the cache is invalid.")
}

pub fn cache_file(project: &Path, source: &Path) -> Result<PathBuf> {
    cache_file_for(project, source, StabilizeModel::Similarity)
}

/// The current analysis files of `source`, one per analysed motion model.
pub fn cache_files(project: &Path, source: &Path) -> Result<Vec<PathBuf>> {
    let files: Vec<_> = [StabilizeModel::Similarity, StabilizeModel::Perspective].into_iter()
        .filter_map(|model| cache_file_for(project, source, model).ok()).collect();
    if files.is_empty() { cache_file(project, source)?; }
    Ok(files)
}

fn cache_file_for(project: &Path, source: &Path, model: StabilizeModel) -> Result<PathBuf> {
    let result = || -> Result<PathBuf> {
        let file = Cache::new(project, source)?.locate_for(source, model)?;
        ensure!(file.symlink_metadata()?.is_file(), "not a regular analysis file");
        Ok(file)
    };
    let flag = if model == StabilizeModel::Perspective { " --model perspective" } else { "" };
    result().with_context(|| format!("No current stabilization analysis for {}. Run plastic media stabilize{flag} first.", source.display()))
}

/// Whether a source has an analysis the renderer can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The cached path matches the source as it is now.
    Current,
    /// A path was cached, but the source or the tracker changed since.
    Stale,
    /// The source was never analysed in this project.
    Missing,
}

/// Reads only the small cache locator and file metadata, so it is cheap enough for the UI.
pub fn status(project: &Path, source: &Path) -> Status { status_for(project, source, StabilizeModel::Similarity) }

/// As `status`, for one motion model. Each has its own analysis.
pub fn status_for(project: &Path, source: &Path, model: StabilizeModel) -> Status {
    if cache_file_for(project, source, model).is_ok() {
        Status::Current
    } else if Cache::new(project, source).is_ok_and(|cache| cache.locator.symlink_metadata().is_ok()) {
        Status::Stale
    } else {
        Status::Missing
    }
}

fn content_key(source: &Path, cancel: &Cancel) -> Result<String> {
    let mut file = File::open(source)?;
    let mut hash = blake3::Hasher::new();
    let mut data = vec![0; 1024 * 1024];
    loop {
        cancel.check()?;
        let n = file.read(&mut data)?;
        if n == 0 { break; }
        hash.update(&data[..n]);
    }
    Ok(hash.finalize().to_hex().to_string())
}

pub fn analyze(
    project: &Path, source: &Path, refresh: bool, cancel: &Cancel, progress: impl FnMut(usize, usize),
) -> Result<Analysis> {
    analyze_model(project, source, StabilizeModel::Similarity, refresh, cancel, progress)
}

pub fn analyze_model(
    project: &Path, source: &Path, model: StabilizeModel, refresh: bool, cancel: &Cancel, progress: impl FnMut(usize, usize),
) -> Result<Analysis> {
    cancel.check()?;
    let cache = Cache::new(project, source)?;
    let stamp = SourceStamp::read(source)?;
    if !refresh && let Ok(path) = cache.locate_for(source, model) && let Ok(analysis) = read_analysis(&path) {
        return Ok(analysis);
    }
    let key = content_key(source, cancel).context("hash stabilization source")?;
    let data = cache.data_for(model, &key);
    let (analysis, write_data) = match (!refresh).then(|| read_analysis(&data)).and_then(Result::ok) {
        Some(analysis) => (analysis, false),
        None => (track(source, model, cancel, progress)?, true),
    };
    cancel.check()?;
    ensure!(SourceStamp::read(source)? == stamp, "source changed during stabilization analysis");
    private_dir(&project.join(".plastic"), false)?;
    private_dir(&cache.root, false)?;
    if write_data { publish_json(&data, &analysis)?; }
    publish_json(&cache.locator, &Locator { stamp, key })?;
    Ok(analysis)
}

struct Worker(Child);

impl Worker {
    fn finish(&mut self, cancel: &Cancel) -> Result<ExitStatus> {
        loop {
            cancel.check()?;
            if let Some(status) = self.0.try_wait()? { return Ok(status); }
            std::thread::sleep(POLL);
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

#[cfg(test)]
fn helper(cancel: &Cancel) -> Result<PathBuf> {
    helper_for(StabilizeModel::Similarity, cancel)
}

fn helper_for(model: StabilizeModel, cancel: &Cancel) -> Result<PathBuf> {
    let (name, text) = match model {
        StabilizeModel::Similarity => ("tracker", HELPER),
        StabilizeModel::Perspective => ("perspective", PERSPECTIVE_HELPER),
    };
    compile_helper("stabilize", name, text, cancel)
}

/// Compiles an embedded Swift helper once into `~/Library/Caches/plastic/<group>/<name>-<hash of its source>`.
pub(crate) fn compile_helper(group: &str, name: &str, text: &str, cancel: &Cancel) -> Result<PathBuf> {
    ensure!(cfg!(target_os = "macos"), "Tracking requires macOS.");
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).context("Set HOME to an absolute path.")?;
    let dir = home.join("Library/Caches/plastic").join(group);
    private_dir(&dir, true)?;
    let text = format!("{LEFTOVER}{text}");
    let bin = dir.join(format!("{name}-{}", blake3::hash(text.as_bytes()).to_hex()));
    if bin.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0 && m.permissions().mode() & 0o122 == 0o100) {
        return Ok(bin);
    }
    let stage = Scratch::new(&dir)?;
    let source = stage.0.join("main.swift");
    let compiled = stage.0.join("tracker");
    fs::write(&source, text)?;
    let mut worker = Worker(Command::new("swiftc")
        .args(["-O", "-module-cache-path"]).arg(stage.0.join("modules"))
        .arg(source).arg("-o").arg(&compiled)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().context("run swiftc (install Xcode command line tools)")?);
    let status = worker.finish(cancel)?;
    ensure!(status.success(), "Build the {group} helper: swiftc failed ({status}). Check the Xcode command line tools.");
    fs::set_permissions(&compiled, fs::Permissions::from_mode(0o700))?;
    fs::rename(compiled, &bin).with_context(|| format!("install {group} helper"))?;
    Ok(bin)
}

fn track(source: &Path, model: StabilizeModel, cancel: &Cancel, progress: impl FnMut(usize, usize)) -> Result<Analysis> {
    let info = probe(source)?.video.context("source has no video")?;
    let index = pts_index_cached(source)?;
    cancel.check()?;
    let bin = helper_for(model, cancel)?;
    let frames = samples(Command::new(bin).arg(source), &index, cancel, progress)?;
    let analysis = Analysis { width: info.width, height: info.height, index, frames };
    ensure!(analysis.valid(), "No usable background tracking path. Use footage with visible background detail.");
    Ok(analysis)
}

fn samples(
    command: &mut Command, index: &PtsIndex, cancel: &Cancel, progress: impl FnMut(usize, usize),
) -> Result<Vec<Observation>> {
    lines(command, index, cancel, progress)
}

/// Runs a helper that prints one NDJSON line per source frame, each with `at` in seconds from the
/// first frame, and checks every line against the renderer's frame index.
pub(crate) fn lines<T: DeserializeOwned>(
    command: &mut Command, index: &PtsIndex, cancel: &Cancel, mut progress: impl FnMut(usize, usize),
) -> Result<Vec<T>> {
    let mut worker = Worker(command
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().context("start background tracker")?);
    let stdout = worker.0.stdout.take().context("tracker stdout")?;
    let stderr = worker.0.stderr.take().context("tracker stderr")?;
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(8);
        scope.spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line).is_err() { break; }
            }
        });
        let diagnostic = scope.spawn(move || crate::encode::read_stderr_tail(stderr));
        let result = (|| {
            let mut frames = Vec::with_capacity(index.len());
            progress(0, index.len());
            loop {
                cancel.check()?;
                match rx.recv_timeout(POLL) {
                    Ok(line) => {
                        let sample: Line<T> = serde_json::from_str(&line?).context("read tracked frame")?;
                        let i = frames.len();
                        ensure!(i < index.len(), "tracker decoded more frames than the renderer");
                        let expected_at = (index.time(i) - index.time(0)).secs();
                        ensure!((sample.at - expected_at).abs() <= 0.002,
                            "tracker timestamp at frame {i} ({:.6}s) differs from the renderer ({expected_at:.6}s)", sample.at);
                        frames.push(sample.value);
                        progress(frames.len(), index.len());
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            Ok((worker.finish(cancel)?, frames))
        })();
        drop(rx);
        drop(worker);
        let tail = diagnostic.join().unwrap_or_default();
        let (status, frames) = result?;
        if !status.success() { bail!("Background tracker failed: {}", tail.trim()); }
        ensure!(frames.len() == index.len(), "tracker decoded {} of {} source frames", frames.len(), index.len());
        Ok(frames)
    })
}

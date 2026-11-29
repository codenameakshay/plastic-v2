//! Deflicker: the mean luma of every source frame, analysed once per source and cached by the
//! source's content, then smoothed over neighbouring frames into one picture gain per frame.
use crate::probe::{PtsIndex, pts_index_cached};
use crate::visual_insights::SourceStamp;
use anyhow::{Context, Result, ensure};
use plastic_core::time::Time;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// Names the analysis: frame size and maths. A change invalidates every cache entry.
const VERSION: &str = "deflicker-v1 64x36 nv12 mean";
const W: usize = 64;
const H: usize = 36;
/// Gaussian smoothing over neighbouring frames, in frames.
const SIGMA: f64 = 4.0;
const REACH: usize = 12;

#[derive(Serialize, Deserialize)]
struct Entry {
    version: String,
    stamp: SourceStamp,
    fingerprint: String,
    /// Mean of (Y - 16) / 219 per frame, in presentation order.
    means: Vec<f32>,
}

struct Analysis {
    stamp: SourceStamp,
    index: PtsIndex,
    means: Vec<f32>,
}

/// The gain for the source frame nearest `at`, with `amount` 0..1 of the full correction.
pub fn gain(project: &Path, source: &Path, amount: f64, at: Time) -> Result<f32> {
    let analysis = analysis(project, source)?;
    let frame = analysis.index.nearest(at).min(analysis.means.len() - 1);
    Ok(smoothed_gain(&analysis.means, frame, amount))
}

fn smoothed_gain(means: &[f32], frame: usize, amount: f64) -> f32 {
    let raw = f64::from(means[frame]);
    if raw < 1e-3 {
        return 1.0;
    }
    let (mut sum, mut weights) = (0.0, 0.0);
    let first = frame.saturating_sub(REACH);
    for (i, mean) in means.iter().enumerate().take(frame + REACH + 1).skip(first) {
        let d = i as f64 - frame as f64;
        let w = (-d * d / (2.0 * SIGMA * SIGMA)).exp();
        sum += w * f64::from(*mean);
        weights += w;
    }
    (1.0 + amount * (sum / weights / raw - 1.0)) as f32
}

// ponytail: one process-wide memo of every analysed source; evict when long sessions open hundreds.
fn analysis(project: &Path, source: &Path) -> Result<Arc<Analysis>> {
    static MEMO: Mutex<Option<HashMap<PathBuf, Arc<Analysis>>>> = Mutex::new(None);
    let stamp = SourceStamp::read(source)?;
    let key = source.canonicalize().with_context(|| format!("resolve {}", source.display()))?;
    if let Some(hit) = MEMO.lock().ok().and_then(|m| m.as_ref()?.get(&key).filter(|a| a.stamp == stamp).cloned()) {
        return Ok(hit);
    }
    let means = means(project, source, &key, stamp)?;
    let index = pts_index_cached(source)?;
    ensure!(!means.is_empty() && !index.is_empty(), "{} has no video frames to deflicker", source.display());
    let analysis = Arc::new(Analysis { stamp, index, means });
    if let Ok(mut memo) = MEMO.lock() {
        memo.get_or_insert_with(HashMap::new).insert(key, analysis.clone());
    }
    Ok(analysis)
}

fn means(project: &Path, source: &Path, canonical: &Path, stamp: SourceStamp) -> Result<Vec<f32>> {
    let dir = project.join(".plastic/deflicker");
    let file = dir.join(format!("{}.json", blake3::hash(canonical.as_os_str().as_encoded_bytes()).to_hex()));
    let cached: Option<Entry> = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|entry: &Entry| entry.version == VERSION && !entry.means.is_empty());
    if cached.as_ref().is_some_and(|entry| entry.stamp == stamp) {
        return Ok(cached.map(|entry| entry.means).unwrap_or_default());
    }
    let mut hash = blake3::Hasher::new();
    hash.update_reader(std::fs::File::open(source).with_context(|| format!("open {}", source.display()))?)
        .context("hash source media")?;
    let fingerprint = hash.finalize().to_hex().to_string();
    let means = match cached {
        Some(entry) if entry.fingerprint == fingerprint => entry.means,
        _ => analyse(source)?,
    };
    ensure!(SourceStamp::read(source)? == stamp, "{} changed during deflicker analysis", source.display());
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec(&Entry { version: VERSION.into(), stamp, fingerprint, means: means.clone() })?)
        .with_context(|| format!("write {}", tmp.display()))?;
    std::fs::rename(&tmp, &file).with_context(|| format!("publish {}", file.display()))?;
    Ok(means)
}

/// Decodes every frame at 64x36 NV12, the same range the renderer reads, and averages the Y plane.
fn analyse(source: &Path) -> Result<Vec<f32>> {
    let mut child = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(source)
        .args(["-map", "0:v:0", "-an", "-sn", "-dn", "-fps_mode", "passthrough", "-vf"])
        .arg(format!("scale={W}:{H}"))
        .args(["-pix_fmt", "nv12", "-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("spawn ffmpeg deflicker analysis")?;
    let mut stderr = child.stderr.take().context("ffmpeg stderr")?;
    let drain = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let mut stdout = child.stdout.take().context("ffmpeg stdout")?;
    let mut frame = vec![0u8; W * H * 3 / 2];
    let mut means = Vec::new();
    loop {
        match stdout.read_exact(&mut frame) {
            Ok(()) => {
                let sum: u64 = frame[..W * H].iter().map(|&y| u64::from(y)).sum();
                means.push(((sum as f64 / (W * H) as f64 - 16.0) / 219.0) as f32);
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e).context("read ffmpeg deflicker frames"),
        }
    }
    let status = child.wait().context("wait for ffmpeg")?;
    let errors = drain.join().unwrap_or_default();
    ensure!(status.success(), "ffmpeg deflicker analysis of {} failed: {errors}", source.display());
    Ok(means)
}

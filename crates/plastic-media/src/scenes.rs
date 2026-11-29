//! Source ranges from FFmpeg's scene score, independent of the audio stream.

use anyhow::{Context, Result, ensure};
use std::ops::Range;
use std::path::Path;
use std::process::Command;

/// Detect hard cuts in the first motion-video stream. Ranges are in source seconds.
pub fn scene_segments(source: &Path) -> Result<Vec<Range<f64>>> {
    // Keep every frame on the null output so progress gives the video end even
    // when there are no cuts, the last shot is long, or audio outlasts video.
    let filter = "[0:V:0]settb=AVTB,split[video][score];\
        [score]select='gt(scene,0.3)',showinfo=checksum=0,nullsink";
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-nostats", "-loglevel", "info",
            "-protocol_whitelist", "file", "-i"])
        .arg(source)
        .args(["-filter_complex", filter, "-map", "[video]", "-an",
            "-fps_mode", "passthrough", "-enc_time_base", "filter",
            "-progress", "pipe:1", "-f", "null", "-"])
        .output().context("run ffmpeg scene detector")?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(output.status.success(), "detect scenes: {}", stderr.lines().last().unwrap_or_default());
    let progress = String::from_utf8_lossy(&output.stdout);
    let end = progress.lines().rev()
        .find_map(|line| line.strip_prefix("out_time_us=")?.parse::<i64>().ok())
        .filter(|&us| us > 0).context("video has no decoded duration")?;
    let cuts = stderr.lines().filter(|line| line.starts_with("[Parsed_showinfo_"))
        .filter_map(|line| line.split_once(" pts:")?.1.split_whitespace().next()?.parse::<i64>().ok());
    let mut start = 0;
    let mut segments = Vec::new();
    for cut in cuts.chain([end]) {
        if cut > start && cut <= end {
            segments.push(start as f64 / 1_000_000. .. cut as f64 / 1_000_000.);
            start = cut;
        }
    }
    Ok(segments)
}

#[cfg(test)]
#[path = "scenes_tests.rs"]
mod tests;

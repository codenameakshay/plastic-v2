use crate::probe::probe;
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

pub const DEFAULT_SILENCE_DB: f32 = -38.0;

/// Silent stretches (start, end) in seconds of the first audio stream.
pub fn detect_silence(path: &Path, noise_db: f32, min_secs: f32) -> Result<Vec<(f64, f64)>> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-af"])
        .arg(format!("silencedetect=noise={noise_db}dB:d={min_secs}"))
        .args(["-f", "null", "-"])
        .output()
        .with_context(|| format!("spawn ffmpeg silencedetect for {}", path.display()))?;
    if !output.status.success() {
        bail!(
            "ffmpeg silencedetect failed for {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut silences = Vec::new();
    let mut open: Option<f64> = None;
    for line in stderr.lines() {
        if let Some(start) = number_after(line, "silence_start:") {
            open = Some(start);
        } else if let Some(end) = number_after(line, "silence_end:")
            && let Some(start) = open.take()
        {
            silences.push((start, end));
        }
    }
    if let Some(start) = open {
        let duration = probe(path)?.duration;
        silences.push((start, duration));
    }
    Ok(silences)
}

/// Shrinks each silence by `pad` on both sides and drops any that become empty: the ranges to cut.
pub fn cuts_from_silence(silences: &[(f64, f64)], pad: f64) -> Vec<(f64, f64)> {
    silences
        .iter()
        .map(|&(start, end)| (start + pad, end - pad))
        .filter(|&(start, end)| start < end)
        .collect()
}

fn number_after(line: &str, key: &str) -> Option<f64> {
    let rest = line.split(key).nth(1)?;
    rest.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_dir() -> std::path::PathBuf {
        static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "plastic-silence-{}-{nanos}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_the_gap_between_two_tones() {
        let dir = test_dir();
        let wav = dir.join("t.wav");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
            .arg("sine=frequency=440:sample_rate=48000:duration=1")
            .args(["-f", "lavfi", "-i"])
            .arg("anullsrc=r=48000:cl=mono:d=2")
            .args(["-f", "lavfi", "-i"])
            .arg("sine=frequency=440:sample_rate=48000:duration=1")
            .args(["-filter_complex", "[0][1][2]concat=n=3:v=0:a=1"])
            .arg(&wav)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        let silences = detect_silence(&wav, -40.0, 0.5).unwrap();
        assert_eq!(silences.len(), 1);
        let (start, end) = silences[0];
        assert!((0.98..1.02).contains(&start), "start {start}");
        assert!((2.98..3.02).contains(&end), "end {end}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn closes_trailing_silence_at_media_duration() {
        let dir = test_dir();
        let wav = dir.join("trailing.wav");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
            .arg("anullsrc=r=48000:cl=mono:d=2")
            .arg(&wav)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        let silences = detect_silence(&wav, -40.0, 0.5).unwrap();
        assert_eq!(silences.len(), 1);
        assert_eq!(silences[0], (0.0, 2.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_media_without_an_audio_stream() {
        let dir = test_dir();
        let video = dir.join("video.mp4");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
            .arg("color=c=black:s=16x16:d=1")
            .args(["-an", "-c:v", "libx264"])
            .arg(&video)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        assert!(detect_silence(&video, -40.0, 0.5).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cuts_shrink_by_pad_and_drop_empty_ranges() {
        assert_eq!(
            cuts_from_silence(&[(1.0, 3.0), (5.0, 5.1)], 0.1),
            vec![(1.1, 2.9)]
        );
    }
}

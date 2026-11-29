use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, ErrorKind, Read};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loudness {
    pub integrated_lufs: f64,
    pub true_peak_dbtp: f64,
    pub range_lu: f64,
    pub mean_volume_db: f64,
    pub max_volume_db: f64,
}

/// EBU R128 of the first audio stream of `path`, optionally only `[from, to)` seconds.
pub fn loudness(path: &Path, range: Option<(f64, f64)>) -> Result<Loudness> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-hide_banner"]);
    add_range(&mut cmd, range);
    let mut child = cmd
        .arg("-i")
        .arg(path)
        .args([
            "-map",
            "0:a:0",
            "-af",
            "ebur128=peak=true,volumedetect",
            "-f",
            "null",
            "-",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawn ffmpeg ebur128 for {}", path.display()))?;
    let stderr = crate::encode::read_stderr_tail(child.stderr.take().context("ebur128 stderr not piped")?);
    if !child.wait().context("wait for ffmpeg ebur128")?.success() {
        bail!(
            "ffmpeg ebur128 failed for {}: {}",
            path.display(),
            stderr_tail(&stderr)
        );
    }

    let summary = stderr
        .split("Summary:")
        .nth(1)
        .ok_or_else(|| missing(path, "Summary block", &stderr))?;
    let integrated_lufs = summary_value(summary, "Integrated loudness:", "I:")
        .ok_or_else(|| missing(path, "integrated loudness", &stderr))?;
    let range_lu = summary_value(summary, "Loudness range:", "LRA:")
        .ok_or_else(|| missing(path, "loudness range", &stderr))?;
    let true_peak_dbtp = summary_value(summary, "True peak:", "Peak:")
        .ok_or_else(|| missing(path, "true peak", &stderr))?;
    let volume = |key| {
        stderr.lines().rev().filter_map(|line| line.split_once(key))
            .find_map(|(_, value)| value.split_whitespace().next()?.parse().ok())
            .ok_or_else(|| missing(path, key, &stderr))
    };
    Ok(Loudness {
        integrated_lufs,
        true_peak_dbtp,
        range_lu,
        mean_volume_db: volume("mean_volume:")?,
        max_volume_db: volume("max_volume:")?,
    })
}

/// RMS level in dBFS (floor -96) of `points` equal windows across `[from, to)` (or the whole file).
pub fn levels(path: &Path, range: Option<(f64, f64)>, points: usize) -> Result<Vec<f64>> {
    Ok(level_windows(path, range, points)?.dbfs)
}

#[derive(Serialize)]
pub struct LevelWindows {
    pub dbfs: Vec<f64>,
    pub peak: Vec<f64>,
    pub rms: Vec<f64>,
}

/// Normalized peak and RMS amplitude, plus RMS in dBFS, for the same windows.
pub fn level_windows(path: &Path, range: Option<(f64, f64)>, points: usize) -> Result<LevelWindows> {
    if points == 0 {
        bail!("levels needs at least one point");
    }
    let points = points.min(5000);
    let mut samples = 0usize;
    decode_samples(path, range, &mut |_| samples += 1)?;
    if samples == 0 {
        bail!("no audio samples decoded from {}", path.display());
    }
    // the reference editor rounds the nominal width on its 8 kHz analysis clock.
    // Flooring it shifts transients to earlier windows and piles up the tail.
    let window = (samples / points + usize::from(samples % points >= points.div_ceil(2))).max(1);
    let mut sums = vec![0.0; points];
    let mut peak = vec![0.0f64; points];
    let mut counts = vec![0usize; points];
    let mut seen = 0usize;
    decode_samples(path, range, &mut |sample| {
        let index = (seen / window).min(points - 1);
        let sample = f64::from(sample).clamp(-1.0, 1.0);
        sums[index] += sample * sample;
        peak[index] = peak[index].max(sample.abs());
        counts[index] += 1;
        seen += 1;
    })?;
    if seen != samples {
        bail!("audio sample count changed while measuring {}", path.display());
    }
    let mean_squares: Vec<_> = sums
        .into_iter()
        .zip(counts)
        .map(|(sum, count)| sum / count.max(1) as f64)
        .collect();
    Ok(LevelWindows {
        dbfs: mean_squares.iter().map(|mean| (10.0 * mean.log10()).max(-96.0)).collect(),
        peak,
        rms: mean_squares.iter().map(|mean| mean.sqrt()).collect(),
    })
}

/// (min, max) sample value, each in -1..=1, of `columns` equal slices across `[from, to)` (or the whole file).
/// A slice with no samples (fewer samples than columns) reads (0, 0).
pub fn waveform_peaks(path: &Path, range: Option<(f64, f64)>, columns: usize) -> Result<Vec<(f32, f32)>> {
    if columns == 0 {
        bail!("a waveform needs at least one column");
    }
    let mut samples = 0u64;
    decode_samples(path, range, &mut |_| samples += 1)?;
    if samples == 0 {
        bail!("no audio samples decoded from {}", path.display());
    }
    let mut peaks = vec![(0f32, 0f32); columns];
    let mut seen = 0u64;
    decode_samples(path, range, &mut |sample| {
        if seen < samples {
            let (lo, hi) = &mut peaks[(u128::from(seen) * columns as u128 / u128::from(samples)) as usize];
            *lo = lo.min(sample.clamp(-1.0, 1.0));
            *hi = hi.max(sample.clamp(-1.0, 1.0));
        }
        seen += 1;
    })?;
    Ok(peaks)
}

fn decode_samples(path: &Path, range: Option<(f64, f64)>, sample: &mut dyn FnMut(f32)) -> Result<()> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error"]);
    add_range(&mut cmd, range);
    let mut child = cmd.arg("-i").arg(path)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "8000", "-f", "f32le", "pipe:1"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
        .with_context(|| format!("spawn ffmpeg decode for {}", path.display()))?;
    let stderr = child.stderr.take().context("decoder stderr not piped")?;
    let diagnostics = std::thread::spawn(move || crate::encode::read_stderr_tail(stderr));
    let mut reader = BufReader::with_capacity(16 * 1024, child.stdout.take().context("decoder stdout not piped")?);
    let read_result = loop {
        let mut bytes = [0; 4];
        match reader.read_exact(&mut bytes) {
            Ok(()) => sample(f32::from_le_bytes(bytes)),
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    if read_result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().context("wait for audio decoder");
    let stderr = diagnostics.join().unwrap_or_default();
    read_result.with_context(|| format!("read audio samples from {}", path.display()))?;
    if !status?.success() {
        bail!("ffmpeg decode failed for {}: {}", path.display(), stderr_tail(&stderr));
    }
    Ok(())
}

fn add_range(cmd: &mut Command, range: Option<(f64, f64)>) {
    if let Some((from, to)) = range {
        cmd.args(["-ss", &from.to_string(), "-t", &(to - from).to_string()]);
    }
}

fn summary_value(summary: &str, section: &str, key: &str) -> Option<f64> {
    let after = summary.split(section).nth(1)?;
    let line = after
        .lines()
        .map(str::trim_start)
        .find(|l| l.starts_with(key))?;
    line[key.len()..].split_whitespace().next()?.parse().ok()
}

fn missing(path: &Path, what: &str, stderr: &str) -> anyhow::Error {
    anyhow!(
        "ffmpeg ebur128 output for {} has no {what}: {}",
        path.display(),
        stderr_tail(stderr)
    )
}

fn stderr_tail(stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().collect();
    lines[lines.len().saturating_sub(12)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).expect("delete loudness test scratch");
        }
    }

    fn scratch() -> Scratch {
        let dir = std::env::temp_dir().join(format!(
            "plastic-loudness-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        Scratch(dir)
    }

    fn ffmpeg(args: &[&str]) {
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "ffmpeg {args:?}");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn loudness_memory_is_bounded_for_large_diagnostic_stream() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch();
        let ffmpeg = dir.0.join("ffmpeg");
        std::fs::write(&ffmpeg, br#"#!/bin/bash
set -euo pipefail
trap 'printf "mock ffmpeg failed at line %s\n" "$LINENO" >&2' ERR
/usr/bin/head -c 134217728 /dev/zero | /usr/bin/tr '\000' x >&2
printf '\nSummary:\nIntegrated loudness:\n I: -23.4 LUFS\nLoudness range:\n LRA: 5.6 LU\nTrue peak:\n Peak: -1.2 dBFS\n' >&2
printf '[Parsed_volumedetect_1] mean_volume: -25.1 dB\n[Parsed_volumedetect_1] max_volume: -1.4 dB\n' >&2
"#).unwrap();
        std::fs::set_permissions(&ffmpeg, std::fs::Permissions::from_mode(0o755)).unwrap();
        let output = Command::new("/usr/bin/time")
            .args(["-l"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "loudness::tests::loudness_memory_child", "--ignored", "--nocapture"])
            .env("PATH", &dir.0)
            .output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        let rss: u64 = stderr.lines().find(|line| line.contains("maximum resident set size"))
            .unwrap().split_whitespace().next().unwrap().parse().unwrap();
        assert!(rss < 96 * 1024 * 1024, "loudness exceeded 96 MiB RSS for 128 MiB diagnostics: {rss}");
    }

    #[test]
    #[ignore = "invoked in a separate process by loudness_memory_is_bounded_for_large_diagnostic_stream"]
    #[cfg(target_os = "macos")]
    fn loudness_memory_child() {
        assert_eq!(loudness(Path::new("ignored.wav"), None).unwrap(), Loudness {
            integrated_lufs: -23.4, true_peak_dbtp: -1.2, range_lu: 5.6,
            mean_volume_db: -25.1, max_volume_db: -1.4,
        });
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn levels_memory_is_bounded_for_long_audio() {
        let dir = scratch();
        let t = dir.0.join("long.wav");
        ffmpeg(&["-f", "lavfi", "-i", "anullsrc=r=8000:cl=mono:d=3600", "-c:a", "pcm_u8", t.to_str().unwrap()]);
        let output = Command::new("/usr/bin/time")
            .args(["-l"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "loudness::tests::levels_memory_child", "--ignored", "--nocapture"])
            .env("PLASTIC_LEVELS_MEMORY_INPUT", &t)
            .output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        let rss: u64 = stderr.lines().find(|line| line.contains("maximum resident set size"))
            .unwrap().split_whitespace().next().unwrap().parse().unwrap();
        assert!(rss < 96 * 1024 * 1024, "levels exceeded 96 MiB RSS for 28.8M decoded samples: {rss}");
    }

    #[test]
    #[ignore = "invoked in a separate process by levels_memory_is_bounded_for_long_audio"]
    #[cfg(target_os = "macos")]
    fn levels_memory_child() {
        let path = std::env::var_os("PLASTIC_LEVELS_MEMORY_INPUT").unwrap();
        assert_eq!(levels(Path::new(&path), None, 3).unwrap(), vec![-96.0; 3]);
    }

    #[test]
    fn loudness_of_tone_matches_its_level() {
        let dir = scratch();
        let t = dir.0.join("t.wav");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=3",
            "-af",
            "volume=-20dB",
            t.to_str().unwrap(),
        ]);
        let l = loudness(&t, None).unwrap();
        println!("{l:?}");
        assert!((-43.0..=-39.0).contains(&l.integrated_lufs), "{l:?}");
        assert!((-39.5..=-36.5).contains(&l.true_peak_dbtp), "{l:?}");
        assert!((-42.0..=-40.0).contains(&l.mean_volume_db), "{l:?}");
        assert!((-39.5..=-36.5).contains(&l.max_volume_db), "{l:?}");
    }

    #[test]
    fn levels_of_tone_are_per_window_rms() {
        let dir = scratch();
        let t = dir.0.join("t.wav");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=3",
            "-af",
            "volume=-20dB",
            t.to_str().unwrap(),
        ]);
        let v = levels(&t, None, 3).unwrap();
        println!("{v:?}");
        assert_eq!(v.len(), 3);
        for x in v {
            assert!((-42.0..=-40.0).contains(&x), "{x}");
        }
    }

    #[test]
    fn level_windows_round_sample_boundaries_and_clip_overdrive() {
        let dir = scratch();
        let file = dir.0.join("impulses.wav");
        // Fourteen samples at 8 kHz. Five windows round to three samples
        // apiece. The impulses mark both sides of the first boundary.
        ffmpeg(&[
            "-f", "lavfi", "-i",
            r"aevalsrc=if(eq(n\,2)\,-2\,if(eq(n\,3)\,0.5\,0)):s=8000:d=0.00175",
            "-c:a", "pcm_f32le", file.to_str().unwrap(),
        ]);
        let windows = level_windows(&file, None, 5).unwrap();
        assert_eq!(windows.peak, [1.0, 0.5, 0.0, 0.0, 0.0]);
        assert!((windows.rms[0] - 0.57735026919).abs() < 1e-9);
        assert!((windows.rms[1] - 0.28867513459).abs() < 1e-9);
        assert!((windows.dbfs[0] + 4.7712125472).abs() < 1e-9);
        assert_eq!(&windows.dbfs[2..], &[-96.0; 3]);

        let short = level_windows(&file, None, 200).unwrap();
        assert_eq!(short.peak.len(), 200);
        assert_eq!(&short.peak[..5], &[0.0, 0.0, 1.0, 0.5, 0.0]);
        assert!(short.rms[14..].iter().all(|&rms| rms == 0.0));
        assert_eq!(level_windows(&file, None, 5001).unwrap().peak.len(), 5000);
    }

    #[test]
    fn levels_silent_tail_floors_at_minus_96() {
        let dir = scratch();
        let t = dir.0.join("tone_then_silence.wav");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=1",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=mono:d=1",
            "-filter_complex",
            "[0:a][1:a]concat=n=2:v=0:a=1",
            t.to_str().unwrap(),
        ]);
        let v = levels(&t, None, 2).unwrap();
        println!("{v:?}");
        assert!(v[0] > -30.0);
        assert!(v[1] <= -70.0, "{v:?}");
    }

    #[test]
    fn video_only_file_errors() {
        let dir = scratch();
        let v = dir.0.join("v.mp4");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=1:size=64x64:rate=10",
            "-c:v",
            "mpeg4",
            v.to_str().unwrap(),
        ]);
        assert!(loudness(&v, None).is_err());
        assert!(levels(&v, None, 1).is_err());
    }

    #[test]
    fn waveform_peaks_are_flat_over_silence_and_span_the_tone() {
        let dir = scratch();
        let t = dir.0.join("tone_then_silence_peaks.wav");
        ffmpeg(&[
            "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=1",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1",
            "-filter_complex", "[0:a][1:a]concat=n=2:v=0:a=1",
            t.to_str().unwrap(),
        ]);
        let peaks = waveform_peaks(&t, None, 4).unwrap();
        assert_eq!(peaks.len(), 4);
        for &(lo, hi) in &peaks[..2] {
            assert!(lo < -0.1 && hi > 0.1, "{peaks:?}");
        }
        // The resampler rings briefly at the tone's edge, so only the far end is exactly flat.
        assert!(peaks[2].0 > -0.02 && peaks[2].1 < 0.02, "{peaks:?}");
        assert_eq!(peaks[3], (0.0, 0.0));
        assert!(waveform_peaks(&t, None, 0).is_err());
    }
}

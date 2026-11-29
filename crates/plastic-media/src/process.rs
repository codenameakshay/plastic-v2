use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const HOMEBREW_PATHS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

#[cfg(target_os = "macos")]
pub fn prepare_bundle_tool_path() -> Result<()> {
    use std::ffi::OsStr;
    use std::os::unix::process::CommandExt;

    let Ok(exe) = std::env::current_exe().and_then(|exe| exe.canonicalize()) else { return Ok(()) };
    if !exe.parent().is_some_and(|dir| dir.ends_with("Contents/MacOS"))
        || !exe.ancestors().nth(3).is_some_and(|dir| dir.extension() == Some(OsStr::new("app")))
    {
        return Ok(());
    }
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
    let mut dirs: Vec<_> = std::env::split_paths(&path).collect();
    let original_len = dirs.len();
    for dir in HOMEBREW_PATHS.map(PathBuf::from) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if dirs.len() == original_len {
        return Ok(());
    }
    let mut args = std::env::args_os();
    let program = args.next().context("missing executable name")?;
    let error = Command::new(exe).arg0(program).args(args)
        .env("PATH", std::env::join_paths(dirs)?)
        .exec();
    Err(error).context("restart Plastic with Homebrew on PATH")
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Cleanup {
    Voice,
    Hum,
}

// Pad 1200 samples (25 ms at 48 kHz) first so afftdn's lookahead flush does not eat the recording's tail, then trim that
// fixed delay back out so the cleaned audio stays sample-aligned with the picture. alimiter's own lookahead is
// compensated by latency=1.
const VOICE_CHAIN: &str = "aresample=48000,apad=pad_len=1200,highpass=f=80,afftdn=nr=20:nf=-40,acompressor=threshold=-18dB:ratio=3:attack=10:release=200,alimiter=limit=0.95:latency=1,atrim=start_sample=1200,asetpts=PTS-STARTPTS";

const HUM_CHAIN: &str = "bandreject=f=50:width_type=h:w=4,bandreject=f=100:width_type=h:w=4,bandreject=f=150:width_type=h:w=4,bandreject=f=60:width_type=h:w=4,bandreject=f=120:width_type=h:w=4,bandreject=f=180:width_type=h:w=4,highpass=f=80";

/// Writes a cleaned copy of `input`'s first audio stream to `out` (48 kHz stereo pcm_s16le WAV).
/// Voice: highpass 80 Hz, afftdn (noise reduction 20 dB below an estimated -40 dB floor), a gentle de-esser-free compressor (acompressor threshold=-18dB ratio=3 attack=10 release=200), and alimiter limit=0.95.
/// Hum: bandreject at 50, 100, 150 Hz and 60, 120, 180 Hz (width 4 Hz each) then the same highpass.
pub fn clean(input: &Path, out: &Path, kind: Cleanup) -> Result<()> {
    let chain = match kind {
        Cleanup::Voice => VOICE_CHAIN,
        Cleanup::Hum => HUM_CHAIN,
    };
    let mut tmp_name = out.as_os_str().to_owned();
    tmp_name.push(".tmp.wav");
    let tmp = PathBuf::from(tmp_name);

    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-v", "error", "-y", "-i"])
        .arg(input)
        .args([
            "-map", "0:a:0", "-af", chain, "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le", "-f",
            "wav",
        ])
        .arg(&tmp)
        .output()
        .with_context(|| format!("spawn ffmpeg clean for {}", input.display()))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp);
        bail!(
            "ffmpeg clean failed for {}: {}",
            input.display(),
            stderr_tail(&String::from_utf8_lossy(&output.stderr))
        );
    }
    std::fs::rename(&tmp, out)
        .with_context(|| format!("rename {} to {}", tmp.display(), out.display()))
}

/// Compress speech without denoising. Limit at 4x oversampling, then verify the
/// true peak after the final resample and PCM conversion.
pub fn compress_voice(input: &Path, out: &Path, scratch: &Path, ceiling: f64) -> Result<crate::loudness::Loudness> {
    anyhow::ensure!((-20.0..=0.0).contains(&ceiling), "voice ceiling must be between -20 and 0 dBTP");
    let audio = crate::probe::probe(input)?.audio.context("source has no audio")?;
    let channels = audio.channels.clamp(1, 2).to_string();
    let limit = 10f64.powf((ceiling - 0.25) / 20.0);
    let chain = format!(
        "aresample=48000:first_pts=0,aformat=channel_layouts={},highpass=f=70,acompressor=threshold=-26dB:ratio=3.5:attack=4:release=90:makeup=8dB,aresample=192000,alimiter=limit={limit:.8}:attack=2:release=40:level=false:latency=true,aresample=48000",
        if audio.channels == 1 { "mono" } else { "stereo" }
    );
    let candidate = scratch.join("limited.wav");
    render_voice(input, &candidate, &chain, &channels)?;
    let stats = crate::loudness::loudness(&candidate, None)?;
    // FFmpeg reports EBU true peak rounded to one decimal place.
    let safe_report = ceiling - 0.05;
    if stats.true_peak_dbtp > safe_report {
        let db = ceiling - stats.true_peak_dbtp - 0.2;
        render_voice(&candidate, out, &format!("volume={db:.3}dB"), &channels)?;
        let stats = crate::loudness::loudness(out, None)?;
        anyhow::ensure!(stats.true_peak_dbtp <= safe_report, "compressed voice exceeds the true-peak ceiling");
        Ok(stats)
    } else {
        std::fs::rename(&candidate, out).context("publish limited audio")?;
        Ok(stats)
    }
}

fn render_voice(src: &Path, out: &Path, filter: &str, channels: &str) -> Result<()> {
    let result = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(src)
        .args(["-map", "0:a:0", "-af", filter, "-ac", channels, "-c:a", "pcm_s24le"])
        .arg(out)
        .output()
        .context("run ffmpeg voice compressor")?;
    anyhow::ensure!(result.status.success(), "compress {}: {}", src.display(), stderr_tail(&String::from_utf8_lossy(&result.stderr)));
    Ok(())
}

/// Gain in dB that brings `measured_lufs` to `target_lufs` without pushing `true_peak_dbtp` above `ceiling_dbtp`.
pub fn normalize_gain_db(
    measured_lufs: f64,
    true_peak_dbtp: f64,
    target_lufs: f64,
    ceiling_dbtp: f64,
) -> f64 {
    (target_lufs - measured_lufs).min(ceiling_dbtp - true_peak_dbtp)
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

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "plastic-process-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ffmpeg(args: &[&str]) {
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "ffmpeg {args:?}");
    }

    /// Copies `path` to a stereo 48 kHz WAV, so it compares like-for-like with `clean` output
    /// (ffmpeg's mono-to-stereo upmix is 3 dB quieter than mono).
    fn as_stereo(path: &Path) -> PathBuf {
        let out = path.with_extension("stereo.wav");
        ffmpeg(&[
            "-i",
            path.to_str().unwrap(),
            "-ac",
            "2",
            "-ar",
            "48000",
            "-c:a",
            "pcm_s16le",
            out.to_str().unwrap(),
        ]);
        out
    }

    /// RMS level in dBFS of `path` after `pre` (a filter prefix ending in a comma, or empty).
    fn rms_db(path: &Path, pre: &str) -> f64 {
        let af = format!("{pre}astats=metadata=0");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-hide_banner", "-i"])
            .arg(path)
            .args(["-af", &af, "-f", "null", "-"])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        stderr
            .lines()
            .filter_map(|l| l.split("RMS level dB:").nth(1))
            .next_back()
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    #[test]
    fn compression_checks_the_intersample_peak_beyond_display_precision() {
        let dir = scratch();
        let input = dir.join("tone.wav");
        let output = dir.join("compressed.wav");
        ffmpeg(&[
            "-f", "lavfi", "-i", "aevalsrc=0.99*sin(2*PI*12000*t+0.81):s=48000:d=1",
            "-c:a", "pcm_s24le", input.to_str().unwrap(),
        ]);
        compress_voice(&input, &output, &dir, -6.0).unwrap();
        let peak = |oversample| {
            let result = Command::new("ffmpeg")
                .args(["-nostdin", "-hide_banner", "-i"]).arg(&output)
                .args(["-af", oversample, "-f", "null", "-"]).output().unwrap();
            assert!(result.status.success());
            String::from_utf8_lossy(&result.stderr).lines()
                .filter_map(|line| line.split("Peak level dB: ").nth(1))
                .next_back().unwrap().parse::<f64>().unwrap()
        };
        let sample_peak = peak("astats=reset=0");
        let true_peak = peak("aresample=192000,astats=reset=0");
        assert!(true_peak > sample_peak, "{true_peak} vs {sample_peak}");
        assert!(true_peak <= -6.0, "{true_peak} dBTP");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clean_voice_reduces_noise() {
        let dir = scratch();
        let mix = dir.join("mix.wav");
        let noise = dir.join("noise.wav");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=300:sample_rate=48000:duration=3",
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=color=white:amplitude=0.01:sample_rate=48000:duration=3",
            "-filter_complex",
            "[0:a]volume=-12dB[s];[s][1:a]amix=inputs=2:normalize=0[out]",
            "-map",
            "[out]",
            mix.to_str().unwrap(),
        ]);
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=color=white:amplitude=0.01:sample_rate=48000:duration=3",
            noise.to_str().unwrap(),
        ]);

        let cleaned_mix = dir.join("mix_clean.wav");
        clean(&mix, &cleaned_mix, Cleanup::Voice).unwrap();
        let spec = hound::WavReader::open(&cleaned_mix).unwrap().spec();
        assert_eq!((spec.sample_rate, spec.channels), (48000, 2));

        let cleaned_noise = dir.join("noise_clean.wav");
        clean(&noise, &cleaned_noise, Cleanup::Voice).unwrap();
        let before = rms_db(&as_stereo(&noise), "");
        let after = rms_db(&cleaned_noise, "");
        assert!(after <= before - 6.0, "before {before} after {after}");
    }

    #[test]
    fn clean_hum_removes_50hz() {
        let dir = scratch();
        let src = dir.join("hum.wav");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=50:sample_rate=48000:duration=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=3",
            "-filter_complex",
            "[0:a][1:a]amix=inputs=2:normalize=0[out]",
            "-map",
            "[out]",
            src.to_str().unwrap(),
        ]);
        let cleaned = dir.join("hum_clean.wav");
        clean(&src, &cleaned, Cleanup::Hum).unwrap();

        let src = as_stereo(&src);
        let before_50 = rms_db(&src, "bandpass=f=50:width_type=h:w=6,");
        let after_50 = rms_db(&cleaned, "bandpass=f=50:width_type=h:w=6,");
        assert!(after_50 <= before_50 - 20.0, "50 Hz before {before_50} after {after_50}");

        let before_1k = rms_db(&src, "bandpass=f=1000:width_type=h:w=6,");
        let after_1k = rms_db(&cleaned, "bandpass=f=1000:width_type=h:w=6,");
        assert!(
            (after_1k - before_1k).abs() <= 3.0,
            "1 kHz before {before_1k} after {after_1k}"
        );
    }

    /// Sample index of the loudest sample in the first channel of a WAV.
    fn peak_index(path: &Path) -> usize {
        let mut r = hound::WavReader::open(path).unwrap();
        let ch = r.spec().channels as usize;
        let samples: Vec<i32> = r.samples::<i32>().map(Result::unwrap).collect();
        samples.chunks(ch).enumerate().max_by_key(|(_, f)| f[0].abs()).unwrap().0
    }

    #[test]
    fn clean_keeps_audio_sample_aligned_and_the_same_length() {
        for rate in [48_000, 44_100] {
            let dir = scratch();
            let src = dir.join("impulse.wav");
            let at = rate / 2;
            ffmpeg(&["-f", "lavfi", "-i", &format!("aevalsrc='if(eq(n\\,{at})\\,0.9\\,0)':s={rate}:d=1"), "-ac", "1", src.to_str().unwrap()]);
            for kind in [Cleanup::Voice, Cleanup::Hum] {
                let out = dir.join(format!("clean-{kind:?}.wav"));
                clean(&src, &out, kind).unwrap();
                let got = peak_index(&out);
                // Output is 48 kHz: the impulse at 0.5 s lands on sample 24000, give or take resampler ringing.
                assert!(got.abs_diff(24_000) <= 2, "{kind:?} at {rate} Hz: impulse moved to {got}");
                assert_eq!(hound::WavReader::open(&out).unwrap().duration(), 48_000, "{kind:?} at {rate} Hz changed length");
            }
        }
    }

    #[test]
    fn voice_cleanup_preserves_end_of_recording() {
        let dir = scratch();
        for rate in [44_100, 48_000] {
            let src = dir.join(format!("tail-{rate}.wav"));
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::create(&src, spec).unwrap();
            for i in 0..rate {
                let s = if i >= rate * 98 / 100 {
                    (0.7 * (std::f64::consts::TAU * 1000.0 * f64::from(i) / f64::from(rate)).sin()
                        * f64::from(i16::MAX)) as i16
                } else {
                    0
                };
                writer.write_sample(s).unwrap();
                writer.write_sample(s).unwrap();
            }
            writer.finalize().unwrap();
            let out = dir.join(format!("clean-{rate}.wav"));
            clean(&src, &out, Cleanup::Voice).unwrap();
            let mut reader = hound::WavReader::open(out).unwrap();
            assert_eq!(reader.duration(), 48_000);
            let samples: Vec<i16> = reader.samples().map(Result::unwrap).collect();
            assert!(
                samples[94_000..].iter().any(|s| s.abs() > 2000),
                "voice tail lost at {rate} Hz"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn normalize_math() {
        assert_eq!(normalize_gain_db(-20.0, -6.0, -14.0, -1.0), 5.0);
        assert_eq!(normalize_gain_db(-20.0, -3.0, -14.0, -1.0), 2.0);
        assert_eq!(normalize_gain_db(-10.0, -2.0, -14.0, -1.0), -4.0);
    }

    #[test]
    fn input_without_audio_errors() {
        let v = scratch().join("v.mp4");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=1:size=64x64:rate=10",
            "-c:v",
            "mpeg4",
            v.to_str().unwrap(),
        ]);
        let out = scratch().join("out.wav");
        assert!(clean(&v, &out, Cleanup::Voice).is_err());
        assert!(!out.exists());
    }
}

use anyhow::{Context, Result, anyhow, bail, ensure};
use rayon::prelude::*;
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

/// Sample rate of the mono audio that the measurements read.
pub(crate) const ANALYSIS_RATE: u32 = 8000;

pub(crate) fn decode_samples(path: &Path, range: Option<(f64, f64)>, sample: &mut dyn FnMut(f32)) -> Result<()> {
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

/// Result of in-memory loudness measurement / mastering.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MasterResult {
    pub integrated_lufs: f64,
    pub true_peak_dbtp: f64,
    pub range_lu: f64,
    pub gain_db: f64,
}

#[derive(Clone, Copy)]
struct KWeightBiquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl KWeightBiquad {
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// ITU-R BS.1770-4 Stage 1 (high-shelf pre-filter) and Stage 2 (RLB high-pass).
    /// Exact reference constants at 48 kHz; bilinear-transformed for other sample rates.
    fn stages(sample_rate: u32) -> (Self, Self) {
        if sample_rate == 48_000 {
            let s1 = Self {
                b0: 1.53512485958697,
                b1: -2.69169618940638,
                b2: 1.19839281085285,
                a1: -1.69065929318241,
                a2: 0.73248077421585,
                z1: 0.0,
                z2: 0.0,
            };
            let s2 = Self {
                b0: 1.0,
                b1: -2.0,
                b2: 1.0,
                a1: -1.99004745483398,
                a2: 0.99007225036621,
                z1: 0.0,
                z2: 0.0,
            };
            return (s1, s2);
        }
        let fs = f64::from(sample_rate.max(8_000));
        // Stage 1: +3.999843853973347 dB high shelf at fc = 1681.974450955533 Hz, Q = 0.7071752369554196
        let db = 3.999843853973347_f64;
        let f0 = 1681.974450955533_f64;
        let q = 0.7071752369554196_f64;
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let vh = 10.0_f64.powf(db / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let s1 = Self {
            b0: (vh + vb * k / q + k * k) / a0,
            b1: 2.0 * (k * k - vh) / a0,
            b2: (vh - vb * k / q + k * k) / a0,
            a1: 2.0 * (k * k - 1.0) / a0,
            a2: (1.0 - k / q + k * k) / a0,
            z1: 0.0,
            z2: 0.0,
        };
        // Stage 2: 2nd-order Butterworth high-pass at fc = 38.13547087602444 Hz, Q = 0.5003270373238773
        let f0 = 38.13547087602444_f64;
        let q = 0.5003270373238773_f64;
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let a0 = 1.0 + k / q + k * k;
        let s2 = Self {
            b0: 1.0 / a0,
            b1: -2.0 / a0,
            b2: 1.0 / a0,
            a1: 2.0 * (k * k - 1.0) / a0,
            a2: (1.0 - k / q + k * k) / a0,
            z1: 0.0,
            z2: 0.0,
        };
        (s1, s2)
    }
}

#[inline]
fn catmull_rom_4x_peak(y0: f64, y1: f64, y2: f64, y3: f64) -> f64 {
    let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
    let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let d = -0.5 * y0 + 0.5 * y2;
    let p25 = (((a * 0.25 + b) * 0.25 + d) * 0.25 + y1).abs();
    let p50 = (((a * 0.50 + b) * 0.50 + d) * 0.50 + y1).abs();
    let p75 = (((a * 0.75 + b) * 0.75 + d) * 0.75 + y1).abs();
    p25.max(p50).max(p75)
}

/// Measures ITU-R BS.1770-4 gated integrated loudness (LUFS), loudness range (LRA),
/// and 4x Catmull-Rom oversampled true peak (dBTP) directly on interleaved stereo PCM.
pub fn measure_lufs_and_peak(interleaved_stereo: &[f32], sample_rate: u32) -> (f64, f64, f64) {
    let n_frames = interleaved_stereo.len() / 2;
    if n_frames == 0 {
        return (f64::NEG_INFINITY, f64::NEG_INFINITY, 0.0);
    }

    let (s1_init, s2_init) = KWeightBiquad::stages(sample_rate);
    let mut s1 = [s1_init, s1_init];
    let mut s2 = [s2_init, s2_init];

    let step = ((sample_rate as usize) / 10).max(1); // 100 ms step; 400 ms block = 4 steps
    let n_steps = n_frames / step;
    let mut step_e = vec![0.0_f64; n_steps];
    for (st, slot) in step_e.iter_mut().enumerate() {
        let base = st * step * 2;
        let slice = &interleaved_stereo[base..base + step * 2];
        let mut sum = 0.0_f64;
        for pair in slice.chunks_exact(2) {
            let l = s2[0].run(s1[0].run(f64::from(pair[0])));
            let r = s2[1].run(s1[1].run(f64::from(pair[1])));
            sum += l * l + r * r;
        }
        *slot = sum / (4 * step) as f64;
    }

    // 4x oversampled true peak across parallel chunks
    let max_tp = interleaved_stereo
        .par_chunks(2 * 65_536)
        .enumerate()
        .map(|(chunk_idx, chunk)| {
            let frames = chunk.len() / 2;
            let mut local_max = 0.0_f64;
            let start_frame = chunk_idx * 65_536;
            for i in 0..frames {
                let g = start_frame + i;
                let pk0 = f64::from(chunk[2 * i]).abs().max(f64::from(chunk[2 * i + 1]).abs());
                if pk0 > local_max {
                    local_max = pk0;
                }
                if g >= 1 && g + 2 < n_frames {
                    for c in 0..2 {
                        let y0 = f64::from(interleaved_stereo[2 * (g - 1) + c]);
                        let y1 = f64::from(interleaved_stereo[2 * g + c]);
                        let y2 = f64::from(interleaved_stereo[2 * (g + 1) + c]);
                        let y3 = f64::from(interleaved_stereo[2 * (g + 2) + c]);
                        let p = catmull_rom_4x_peak(y0, y1, y2, y3);
                        if p > local_max {
                            local_max = p;
                        }
                    }
                }
            }
            local_max
        })
        .reduce(|| 0.0_f64, f64::max);

    let true_peak_dbtp = if max_tp > 0.0 {
        20.0 * max_tp.log10()
    } else {
        f64::NEG_INFINITY
    };

    if n_steps < 4 {
        // Short clip (<400ms): ungated mean-square fallback
        let mut s1 = [s1_init, s1_init];
        let mut s2 = [s2_init, s2_init];
        let mut sum = 0.0_f64;
        for pair in interleaved_stereo.chunks_exact(2) {
            let l = s2[0].run(s1[0].run(f64::from(pair[0])));
            let r = s2[1].run(s1[1].run(f64::from(pair[1])));
            sum += l * l + r * r;
        }
        let z = sum / n_frames as f64;
        let lufs = if z > 0.0 { -0.691 + 10.0 * z.log10() } else { f64::NEG_INFINITY };
        return (lufs, true_peak_dbtp, 0.0);
    }

    let n_blocks = n_steps - 3;
    let abs_thresh = 10.0_f64.powf((-70.0 + 0.691) / 10.0);
    let mut blk_z = Vec::with_capacity(n_blocks);
    let mut sum_abs = 0.0_f64;
    let mut cnt_abs = 0usize;
    for b in 0..n_blocks {
        let z = step_e[b] + step_e[b + 1] + step_e[b + 2] + step_e[b + 3];
        blk_z.push(z);
        if z > abs_thresh {
            sum_abs += z;
            cnt_abs += 1;
        }
    }
    if cnt_abs == 0 {
        return (f64::NEG_INFINITY, true_peak_dbtp, 0.0);
    }
    let rel_thresh = (sum_abs / cnt_abs as f64) * 0.1; // -10 LU
    let mut sum_rel = 0.0_f64;
    let mut cnt_rel = 0usize;
    for &z in &blk_z {
        if z > abs_thresh && z > rel_thresh {
            sum_rel += z;
            cnt_rel += 1;
        }
    }
    let integrated_lufs = if cnt_rel > 0 {
        -0.691 + 10.0 * (sum_rel / cnt_rel as f64).log10()
    } else {
        f64::NEG_INFINITY
    };

    // Short-term (3 s = 30 steps) LRA (10th to 95th percentile above -20 LU relative gate)
    let range_lu = if n_steps >= 30 {
        let n_st = n_steps - 29;
        let mut st_z = Vec::with_capacity(n_st);
        let mut win: f64 = step_e[..30].iter().sum();
        for s in 0..n_st {
            // step_e is scaled by 1/(4*step); 3s mean-square = sum(30 steps) * 4 / 30
            let z = win * (4.0 / 30.0);
            if z > abs_thresh {
                st_z.push(z);
            }
            if s + 30 < n_steps {
                win += step_e[s + 30] - step_e[s];
            }
        }
        if st_z.len() >= 2 {
            let mean_st: f64 = st_z.iter().sum::<f64>() / st_z.len() as f64;
            let lra_thresh = mean_st * 0.01; // -20 LU
            let mut gated: Vec<f64> = st_z
                .into_iter()
                .filter(|&z| z > lra_thresh)
                .map(|z| -0.691 + 10.0 * z.log10())
                .collect();
            if gated.len() >= 2 {
                gated.sort_by(f64::total_cmp);
                let lo = gated[(gated.len() - 1) * 10 / 100];
                let hi = gated[(gated.len() - 1) * 95 / 100];
                (hi - lo).max(0.0)
            } else {
                0.0
            }
        } else {
            0.0
        }
    } else {
        0.0
    };

    (integrated_lufs, true_peak_dbtp, range_lu)
}

/// Applies `gain_db` and an optional 4x Catmull-Rom oversampled lookahead/release true-peak
/// limiter (2 ms attack lookahead, 40 ms release) in place on interleaved stereo PCM.
pub fn apply_gain_and_true_peak_limiter(
    interleaved_stereo: &mut [f32],
    sample_rate: u32,
    gain_db: f64,
    ceiling_dbtp: Option<f64>,
) {
    let n_frames = interleaved_stereo.len() / 2;
    if n_frames == 0 {
        return;
    }
    let gain_lin = 10.0_f64.powf(gain_db / 20.0) as f32;
    if (gain_lin - 1.0).abs() > 1e-7 {
        interleaved_stereo.par_chunks_mut(131_072).for_each(|chunk| {
            for s in chunk {
                *s *= gain_lin;
            }
        });
    }
    let Some(ceiling_dbtp) = ceiling_dbtp else {
        return;
    };
    let ceiling_lin = 10.0_f64.powf(ceiling_dbtp / 20.0).max(0.0625);

    // Bit-exact chunked 4x oversampled lookahead/release limiter (~256 KiB instead of 152 MiB!).
    let lookahead = ((f64::from(sample_rate) * 0.002).round() as usize).max(1);
    let att_step = 1.0 / lookahead as f64;
    let rel_coeff = (-1.0 / (0.040 * f64::from(sample_rate.max(1)))).exp();
    const LIMIT_CHUNK: usize = 65_536;
    let mut env = vec![1.0_f32; LIMIT_CHUNK + lookahead];
    let mut g_rel = 1.0_f32;

    let mut chunk_start = 0usize;
    while chunk_start < n_frames {
        let chunk_end = (chunk_start + LIMIT_CHUNK).min(n_frames);
        let ext_end = (chunk_end + lookahead).min(n_frames);
        let ext_len = ext_end - chunk_start;
        let active_len = chunk_end - chunk_start;

        {
            let pcm_ref: &[f32] = interleaved_stereo;
            env[..ext_len]
                .par_chunks_mut(8_192)
                .enumerate()
                .for_each(|(ci, env_chunk)| {
                    let base = chunk_start + ci * 8_192;
                    for (i, slot) in env_chunk.iter_mut().enumerate() {
                        let g = base + i;
                        let mut pk = f64::from(pcm_ref[2 * g])
                            .abs()
                            .max(f64::from(pcm_ref[2 * g + 1]).abs());
                        if g >= 1 && g + 2 < n_frames {
                            for c in 0..2 {
                                let y0 = f64::from(pcm_ref[2 * (g - 1) + c]);
                                let y1 = f64::from(pcm_ref[2 * g + c]);
                                let y2 = f64::from(pcm_ref[2 * (g + 1) + c]);
                                let y3 = f64::from(pcm_ref[2 * (g + 2) + c]);
                                let p = catmull_rom_4x_peak(y0, y1, y2, y3);
                                if p > pk {
                                    pk = p;
                                }
                            }
                        }
                        *slot = if pk > ceiling_lin {
                            (ceiling_lin / pk) as f32
                        } else {
                            1.0_f32
                        };
                    }
                });
        }

        // Backward 2ms lookahead ramp from `ext_end` down to `chunk_start`.
        let mut g_att = 1.0_f32;
        for slot in env[..ext_len].iter_mut().rev() {
            let e = *slot;
            if e < g_att {
                g_att = e;
            } else {
                g_att = (f64::from(g_att) + att_step).min(1.0) as f32;
                if e < g_att {
                    g_att = e;
                }
            }
            *slot = g_att;
        }

        // Forward 40ms release envelope applied strictly to `[chunk_start..chunk_end]`, carrying `g_rel`.
        for i in 0..active_len {
            let e = env[i];
            if e < g_rel {
                g_rel = e;
            } else {
                g_rel = (1.0 - (1.0 - f64::from(g_rel)) * rel_coeff) as f32;
                if e < g_rel {
                    g_rel = e;
                }
            }
            let idx = chunk_start + i;
            interleaved_stereo[2 * idx] *= g_rel;
            interleaved_stereo[2 * idx + 1] *= g_rel;
        }
        chunk_start = chunk_end;
    }
}

/// Masters interleaved stereo PCM in memory to hit `target_lufs` (within ~0.1 LU) and stay
/// safely below `limiter_ceiling_dbtp` (applying 0.5 dB AAC inter-sample headroom).
pub fn master_pcm_in_memory(
    interleaved_stereo: &mut [f32],
    sample_rate: u32,
    target_lufs: Option<f64>,
    limiter_ceiling_dbtp: Option<f64>,
) -> Result<MasterResult> {
    if let Some(target) = target_lufs {
        ensure!(
            target.is_finite() && (-36.0..=0.0).contains(&target),
            "target loudness must be between -36 and 0 LUFS"
        );
    }
    if let Some(ceiling) = limiter_ceiling_dbtp {
        ensure!(
            ceiling.is_finite() && (-20.0..=0.0).contains(&ceiling),
            "limiter ceiling must be between -20 and 0 dBTP"
        );
    }

    let (init_lufs, init_tp, init_lra) = measure_lufs_and_peak(interleaved_stereo, sample_rate);
    if !init_tp.is_finite() || (target_lufs.is_none() && limiter_ceiling_dbtp.is_none()) {
        return Ok(MasterResult {
            integrated_lufs: init_lufs,
            true_peak_dbtp: init_tp,
            range_lu: init_lra,
            gain_db: 0.0,
        });
    }

    // Reserve 0.5 dB headroom under the target ceiling so lossy AAC inter-sample peaks stay <= ceiling.
    let internal_ceiling = limiter_ceiling_dbtp.map(|c| c - 0.5);
    let mut total_gain_db = target_lufs
        .filter(|_| init_lufs.is_finite())
        .map_or(0.0, |target| target - init_lufs);

    apply_gain_and_true_peak_limiter(
        interleaved_stereo,
        sample_rate,
        total_gain_db,
        internal_ceiling,
    );
    let (mut lufs, mut tp, mut lra) = measure_lufs_and_peak(interleaved_stereo, sample_rate);

    // Optional convergence trim pass when heavy limiting pulled LUFS slightly below target
    if let Some(target) = target_lufs
        && lufs.is_finite()
        && (target - lufs).abs() > 0.15
    {
        let trim = (target - lufs).clamp(-6.0, 6.0);
        apply_gain_and_true_peak_limiter(interleaved_stereo, sample_rate, trim, internal_ceiling);
        total_gain_db += trim;
        let m = measure_lufs_and_peak(interleaved_stereo, sample_rate);
        lufs = m.0;
        tp = m.1;
        lra = m.2;
    }

    Ok(MasterResult {
        integrated_lufs: lufs,
        true_peak_dbtp: tp,
        range_lu: lra,
        gain_db: total_gain_db,
    })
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

    #[test]
    fn in_memory_lufs_and_limiter_match_ffmpeg_ebur128() {
        let dir = scratch();
        let t = dir.0.join("tone_mem.wav");
        ffmpeg(&[
            "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000:duration=3",
            "-af", "volume=-20dB", "-ac", "2", "-c:a", "pcm_f32le",
            t.to_str().unwrap(),
        ]);
        let ff = loudness(&t, None).unwrap();
        let mut pcm: Vec<f32> = hound::WavReader::open(&t)
            .unwrap()
            .samples::<f32>()
            .map(|s| s.unwrap())
            .collect();
        let (lufs, tp, _) = measure_lufs_and_peak(&pcm, 48_000);
        assert!((lufs - ff.integrated_lufs).abs() <= 0.15, "mem={lufs} ff={}", ff.integrated_lufs);
        assert!((tp - ff.true_peak_dbtp).abs() <= 0.25, "mem_tp={tp} ff_tp={}", ff.true_peak_dbtp);

        let mastered = master_pcm_in_memory(&mut pcm, 48_000, Some(-14.0), Some(-1.5)).unwrap();
        assert!((mastered.integrated_lufs - (-14.0)).abs() <= 0.15, "{mastered:?}");
        assert!(mastered.true_peak_dbtp <= -1.9, "{mastered:?}");
    }
}

//! Match the clocks of two recordings without touching either source.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

const RATE: usize = 4_000;
const HOP: usize = RATE / 100;
pub(crate) const MAX_DRIFT_PPM: f64 = 5_000.0;
const MAX_SAMPLES: usize = 2 * 60 * 60 * RATE;

#[derive(Debug, Serialize)]
pub struct Sync {
    /// Source B seconds at source A time zero.
    pub offset_seconds: f64,
    /// How much faster B's source clock runs than A's, in parts per million.
    pub drift_ppm: f64,
    pub confidence: f64,
    pub anchors: [Anchor; 2],
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Anchor {
    pub a_seconds: f64,
    pub b_seconds: f64,
    pub correlation: f64,
}

pub fn measure(a: &Path, b: &Path) -> Result<Sync> {
    let a = decode(a)?;
    let b = decode(b)?;
    let common = a.len().min(b.len());
    ensure!(
        common >= RATE * 5,
        "audio sync needs at least five seconds per source"
    );
    let window = ((common / 5).min(RATE * 8) / (2 * HOP)) * (2 * HOP);
    let envelope_a = envelope(&a);
    let envelope_b = envelope(&b);
    let edge = (b.len() / 10).min(25 * RATE).max(window / 2);
    let mut matches = Vec::new();
    for center in [
        edge,
        b.len() - edge,
        b.len() / 4,
        b.len() * 3 / 4,
        b.len() / 2,
    ] {
        if let Some(anchor) = locate(&a, &b, &envelope_a, &envelope_b, center, window) {
            matches.push(anchor);
        }
        if let Some(result) = fit(&matches, common as f64 / RATE as f64) {
            return Ok(result);
        }
    }
    anyhow::bail!("no two unambiguous audio matches far enough apart to measure drift");
}

fn decode(file: &Path) -> Result<Vec<f32>> {
    let samples = decode_channel(file, false, MAX_SAMPLES)?;
    if samples.iter().all(|s| s.abs() < 1e-4)
        && crate::probe::probe(file)?.audio.is_some_and(|a| a.channels > 1)
    {
        // An inverted duplicate channel can cancel the entire mono downmix.
        return decode_channel(file, true, MAX_SAMPLES);
    }
    Ok(samples)
}

fn decode_channel(file: &Path, first_channel: bool, max_samples: usize) -> Result<Vec<f32>> {
    let pan = if first_channel { "pan=mono|c0=c0," } else { "" };
    let mut audio = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-v", "error", "-i"])
        .arg(file)
        .args([
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-af",
            &format!("{pan}aresample={RATE}:first_pts=0,highpass=f=55"),
            "-f",
            "f32le",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("decode audio for {}", file.display()))?;
    let stderr = audio.stderr.take().context("sync decoder stderr")?;
    let diagnostics = std::thread::spawn(move || crate::encode::read_stderr_tail(stderr));
    let byte_limit = max_samples * 4;
    let mut bytes = Vec::new();
    let read = audio.stdout.take().context("sync decoder stdout")?
        .take((byte_limit + 1) as u64).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > byte_limit {
        let _ = audio.kill();
    }
    let status = audio.wait();
    let diagnostics = diagnostics.join().unwrap_or_default();
    read.with_context(|| format!("read audio from {}", file.display()))?;
    ensure!(
        bytes.len() <= byte_limit,
        "{} exceeds the audio sync limit of {} seconds; use shorter recordings",
        file.display(),
        max_samples / RATE
    );
    ensure!(
        status?.success(),
        "decode audio for {}: {}",
        file.display(),
        diagnostics.trim()
    );
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect())
}

fn fit(matches: &[Anchor], duration: f64) -> Option<Sync> {
    let mut best: Option<(usize, f64, Sync)> = None;
    for &end in matches {
        for &start in matches {
            let span = end.a_seconds - start.a_seconds;
            if span < (duration * 0.35).max(2.0) {
                continue;
            }
            let drift = (end.b_seconds - start.b_seconds) / span - 1.0;
            if (drift * 1e6).abs() > MAX_DRIFT_PPM {
                continue;
            }
            let offset = start.b_seconds - start.a_seconds * (1.0 + drift);
            let confidence = start.correlation.min(end.correlation);
            let support = matches.iter().filter(|anchor| {
                (anchor.b_seconds - (offset + anchor.a_seconds * (1.0 + drift))).abs() < 0.008
            }).count();
            if confidence < 0.35 && support < 3 {
                continue;
            }
            if best.as_ref().is_none_or(|&(n, s, _)| (support, span) > (n, s)) {
                best = Some((support, span, Sync {
                    offset_seconds: offset,
                    drift_ppm: drift * 1e6,
                    confidence,
                    anchors: [start, end],
                }));
            }
        }
    }
    best.map(|(_, _, sync)| sync)
}

fn envelope(samples: &[f32]) -> Vec<f64> {
    samples
        .as_chunks::<HOP>()
        .0
        .iter()
        .map(|b| f64::from(b.iter().map(|s| s.abs()).sum::<f32>()) / HOP as f64)
        .collect()
}

fn locate(
    a: &[f32],
    b: &[f32],
    ea: &[f64],
    eb: &[f64],
    center: usize,
    window: usize,
) -> Option<Anchor> {
    let start = (center - window / 2) / HOP;
    let len = window / HOP;
    let mut scores = envelope_scores(ea, &eb[start..start + len]);
    // Use a narrower, phase-sensitive window so drift inside it does not smear the peak.
    let fine_len = window.min(RATE * 4);
    let inset = (window - fine_len) / 2;
    let fine_b = &b[start * HOP + inset..start * HOP + inset + fine_len];
    let mut peaks = Vec::new();
    for _ in 0..5 {
        let (i, &coarse) = scores
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(y.1))?;
        if coarse < 0.10 {
            break;
        }
        let predicted = i * HOP + inset;
        let radius = 6 * HOP;
        let lo = predicted.saturating_sub(radius);
        let hi = (predicted + radius).min(a.len() - fine_len);
        let fine = (lo..=hi)
            .map(|j| correlation(&a[j..j + fine_len], fine_b))
            .collect::<Vec<_>>();
        if let Some((k, &score)) = fine.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)) {
            // A parabola through the closest three points estimates the fractional-sample peak.
            let fraction = if k > 0 && k + 1 < fine.len() {
                let (l, r) = (fine[k - 1], fine[k + 1]);
                let curvature = l + r - 2.0 * score;
                if curvature < 0.0 {
                    (0.5 * (l - r) / curvature).clamp(-0.5, 0.5)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            peaks.push(((lo + k) as f64 + fraction, score));
        }
        let last = (i + 50).min(scores.len() - 1);
        scores[i.saturating_sub(50)..=last].fill(0.0);
    }
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (at, score) = *peaks.first()?;
    if score < 0.13 || peaks.get(1).is_some_and(|p| p.1 >= score * 0.9) {
        return None;
    }
    Some(Anchor {
        a_seconds: (at + (fine_len / 2) as f64) / RATE as f64,
        b_seconds: (start * HOP + window / 2) as f64 / RATE as f64,
        correlation: score,
    })
}

fn correlation(a: &[f32], b: &[f32]) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (&a, &b) in a.iter().zip(b) {
        let (a, b) = (f64::from(a), f64::from(b));
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    if aa * bb > 1e-16 {
        (ab.abs() / (aa * bb).sqrt()).min(1.0)
    } else {
        0.0
    }
}

// Normalize the correlation at each lag, so a loud unrelated section cannot win on level alone.
fn envelope_scores(a: &[f64], b: &[f64]) -> Vec<f64> {
    let n = b.len();
    let mean = b.iter().sum::<f64>() / n as f64;
    let dev = b.iter().map(|s| (s - mean).powi(2)).sum::<f64>();
    if dev < 1e-10 {
        return vec![0.0; a.len() + 1 - n];
    }
    let bins = (a.len() + n - 1).next_power_of_two();
    let mut x = vec![(0.0, 0.0); bins];
    let mut y = x.clone();
    for (dst, &src) in x.iter_mut().zip(a) {
        dst.0 = src;
    }
    for (dst, &src) in y.iter_mut().zip(b.iter().rev()) {
        dst.0 = src - mean;
    }
    fft(&mut x, false);
    fft(&mut y, false);
    for ((r, i), (s, t)) in x.iter_mut().zip(y) {
        (*r, *i) = (*r * s - *i * t, *r * t + *i * s);
    }
    fft(&mut x, true);
    let mut sum = a[..n - 1].iter().sum::<f64>();
    let mut squares = a[..n - 1].iter().map(|s| s * s).sum::<f64>();
    a.windows(n)
        .enumerate()
        .map(|(j, w)| {
            let last = w[n - 1];
            sum += last;
            squares += last * last;
            let var = squares - sum * sum / n as f64;
            let score = if var > 1e-10 {
                x[j + n - 1].0 / (bins as f64 * (var * dev).sqrt())
            } else {
                0.0
            };
            sum -= w[0];
            squares -= w[0] * w[0];
            score
        })
        .collect()
}

fn fft(data: &mut [(f64, f64)], inverse: bool) {
    let n = data.len();
    for i in 1..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            data.swap(i, j);
        }
    }
    let mut width = 2;
    while width <= n {
        let theta = std::f64::consts::TAU / width as f64 * if inverse { 1.0 } else { -1.0 };
        let (sin, cos) = theta.sin_cos();
        for block in data.chunks_exact_mut(width) {
            let (lo, hi) = block.split_at_mut(width / 2);
            let (mut r, mut i) = (1.0, 0.0);
            for ((a, b), (c, d)) in lo.iter_mut().zip(hi) {
                let (x, y) = (*c * r - *d * i, *c * i + *d * r);
                (*c, *d) = (*a - x, *b - y);
                (*a, *b) = (*a + x, *b + y);
                (r, i) = (r * cos - i * sin, r * sin + i * cos);
            }
        }
        width *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_peaks_need_a_third_anchor_on_the_same_clock() {
        let anchor = |a_seconds, b_seconds| Anchor { a_seconds, b_seconds, correlation: 0.22 };
        let mut matches = vec![anchor(10.0, 9.0), anchor(100.0, 99.25)];
        assert!(fit(&matches, 110.0).is_none());
        matches.extend([anchor(45.0, 44.0), anchor(80.0, 79.0)]);
        let result = fit(&matches, 110.0).unwrap();
        assert_eq!(result.offset_seconds, -1.0);
        assert_eq!(result.drift_ppm, 0.0);
    }

    #[test]
    fn decoder_refuses_to_analyze_a_truncated_recording() {
        let wav = std::env::temp_dir().join(format!("plastic-sync-cap-{}.wav", std::process::id()));
        let mut out = hound::WavWriter::create(&wav, hound::WavSpec {
            channels: 1, sample_rate: RATE as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int,
        }).unwrap();
        for _ in 0..RATE + 1 {
            out.write_sample(0_i16).unwrap();
        }
        out.finalize().unwrap();
        assert_eq!(decode_channel(&wav, false, RATE + 1).unwrap().len(), RATE + 1);
        let result = decode_channel(&wav, false, RATE);
        std::fs::remove_file(wav).unwrap();
        assert!(result.unwrap_err().to_string().contains("exceeds the audio sync limit of 1 seconds"));
    }
}

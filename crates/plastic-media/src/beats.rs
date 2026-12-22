//! Tempo and beat times of music, for cutting on the beat.
//!
//! The onset curve is the rise in level of a low band (kick) and a high band (snare, hats). Its
//! autocorrelation gives the tempo; dynamic programming (Ellis, 2007) then places evenly spaced beats on onsets.
use anyhow::{Result, ensure};
use serde::Serialize;
use std::path::Path;

/// Onset frames per second.
const RATE: f64 = 100.0;
const SLOWEST: f64 = 60.0;
const FASTEST: f64 = 200.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Beat {
    /// Source seconds.
    pub time: f64,
    /// Onset strength against the strongest beat, 0 to 1.
    pub strength: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Beats {
    pub bpm: f64,
    /// 0 to 1: how much of the sound repeats at this tempo. Speech and ambience stay low.
    pub confidence: f64,
    pub beats: Vec<Beat>,
}

pub fn detect(path: &Path, range: Option<(f64, f64)>) -> Result<Beats> {
    let hop = (f64::from(crate::loudness::ANALYSIS_RATE) / RATE).round() as usize;
    let mut levels: Vec<[f64; 2]> = Vec::new();
    let (mut low, mut sums, mut n) = (0.0f64, [0.0f64; 2], 0usize);
    // One-pole low-pass at 150 Hz.
    let k = 1.0 - (-std::f64::consts::TAU * 150.0 / f64::from(crate::loudness::ANALYSIS_RATE)).exp();
    crate::loudness::decode_samples(path, range, &mut |sample| {
        let sample = f64::from(sample).clamp(-1.0, 1.0);
        low += (sample - low) * k;
        sums[0] += low * low;
        sums[1] += (sample - low).powi(2);
        n += 1;
        if n == hop {
            levels.push(sums.map(|sum| (sum / hop as f64).sqrt()));
            (sums, n) = ([0.0; 2], 0);
        }
    })?;
    let mut found = track(&onsets(&levels))?;
    for beat in &mut found.beats {
        beat.time += range.map_or(0.0, |(from, _)| from);
    }
    Ok(found)
}

/// Rise in loudness per frame, less its local average.
fn onsets(levels: &[[f64; 2]]) -> Vec<f64> {
    let loud = |v: f64| (1.0 + 1000.0 * v).ln();
    let rise: Vec<f64> = (0..levels.len()).map(|i| {
        // A rise can straddle two frames, so compare with the quieter of the two before.
        let before = |band: usize| (1..=2).filter_map(|d| i.checked_sub(d)).map(|j| levels[j][band]).fold(f64::INFINITY, f64::min);
        (0..2).map(|band| if i == 0 { 0.0 } else { (loud(levels[i][band]) - loud(before(band))).max(0.0) }).sum()
    }).collect();
    let reach = (RATE * 0.4) as usize;
    (0..rise.len()).map(|i| {
        let near = &rise[i.saturating_sub(reach)..(i + reach + 1).min(rise.len())];
        (rise[i] - near.iter().sum::<f64>() / near.len() as f64).max(0.0)
    }).collect()
}

fn track(onsets: &[f64]) -> Result<Beats> {
    ensure!(onsets.len() as f64 >= RATE * 2.0, "beat detection needs at least 2 seconds of sound");
    let energy: f64 = onsets.iter().map(|v| v * v).sum();
    ensure!(energy > 1e-6, "no beats found: the sound has no clear hits");
    let match_at = |lag: usize| onsets.iter().zip(&onsets[lag.min(onsets.len())..]).map(|(a, b)| a * b).sum::<f64>() / energy;
    let (shortest, longest) = ((RATE * 60.0 / FASTEST) as usize, (RATE * 60.0 / SLOWEST) as usize);
    // Neighbouring lags count too: a tempo that is not a whole number of frames smears over them.
    let smooth: Vec<f64> = (0..=longest * 2 + 1).map(|lag| if lag == 0 { 0.0 } else { match_at(lag) + 0.5 * (match_at(lag - 1) + match_at(lag + 1)) }).collect();
    let score = |lag: usize| {
        // Prefer tempos near 135, which settles half-time against double-time towards the faster:
        // `--every 2` can halve the beats, and nothing can add missing ones.
        let octaves = (RATE * 60.0 / lag as f64 / 135.0).log2();
        (smooth[lag] + 0.5 * smooth[lag * 2]) * (-0.5 * (octaves / 0.9).powi(2)).exp()
    };
    let lag = (shortest..=longest).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap();
    let period = lag as f64;

    // Best chain of beats ending at each frame: onset strength less a penalty for uneven spacing.
    let mean = (energy / onsets.len() as f64).sqrt();
    let (mut best, mut from) = (vec![0.0f64; onsets.len()], vec![usize::MAX; onsets.len()]);
    for i in 0..onsets.len() {
        let mut chain = 0.0f64;
        for gap in (lag / 2).max(1)..=lag * 2 {
            let Some(j) = i.checked_sub(gap) else { break };
            let value = best[j] - 100.0 * (gap as f64 / period).ln().powi(2);
            if value > chain { (chain, from[i]) = (value, j); }
        }
        best[i] = onsets[i] / mean + chain;
    }
    let tail = onsets.len().saturating_sub(lag * 2);
    let mut at = (tail..onsets.len()).max_by(|&a, &b| best[a].total_cmp(&best[b])).unwrap();
    let mut frames = vec![at];
    while from[at] != usize::MAX {
        at = from[at];
        frames.push(at);
    }
    frames.reverse();
    // The chain keeps counting through silence before and after the music.
    let hit = |&f: &usize| onsets[f.saturating_sub(3)..(f + 4).min(onsets.len())].iter().fold(0.0f64, |a, b| a.max(*b));
    let strongest = frames.iter().map(hit).fold(0.0, f64::max);
    let audible = |f: &usize| hit(f) > strongest * 0.05;
    let first = frames.iter().position(audible).unwrap_or(0);
    let last = frames.iter().rposition(audible).unwrap_or(0);
    let frames = &frames[first..=last];
    // The average gap is finer than one frame.
    let bpm = if frames.len() > 1 { 60.0 * RATE * (frames.len() - 1) as f64 / (frames[frames.len() - 1] - frames[0]) as f64 } else { 60.0 * RATE / period };
    Ok(Beats {
        bpm: (bpm * 10.0).round() / 10.0,
        confidence: (smooth[lag].clamp(0.0, 1.0) * 100.0).round() / 100.0,
        beats: frames.iter().map(|f| Beat { time: *f as f64 / RATE, strength: (hit(f) / strongest * 100.0).round() / 100.0 }).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 48 kHz WAV: a decaying 60 Hz kick on each beat from `lead` seconds, softer noise hats between.
    fn song(name: &str, bpm: f64, lead: f64) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("plastic-beats-{}-{name}.wav", std::process::id()));
        let spec = hound::WavSpec { channels: 1, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut wav = hound::WavWriter::create(&path, spec).unwrap();
        let mut noise = 1u32;
        for i in 0..48_000 * 12 {
            let t = i as f64 / 48_000.0 - lead;
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let beat = 60.0 / bpm;
            let value = if t < 0.0 { 0.0 } else {
                let (since, off) = (t % beat, (t + beat / 2.0) % beat);
                0.8 * (std::f64::consts::TAU * 60.0 * since).sin() * (-since * 20.0).exp()
                    + 0.15 * (f64::from(noise) / f64::from(u32::MAX) - 0.5) * (-off * 60.0).exp()
            };
            wav.write_sample((value * 32_000.0) as i16).unwrap();
        }
        wav.finalize().unwrap();
        path
    }

    #[test]
    fn beats_land_on_the_kicks_at_several_tempos() {
        for (bpm, lead) in [(120.0, 0.0), (93.0, 0.7), (140.0, 1.3), (174.0, 0.2)] {
            let path = song(&format!("{bpm}"), bpm, lead);
            let found = detect(&path, None).unwrap();
            assert!((found.bpm - bpm).abs() < 1.5, "{bpm}: {}", found.bpm);
            assert!(found.confidence > 0.4, "{bpm}: {}", found.confidence);
            for beat in &found.beats[1..] {
                let phase = (beat.time - lead).rem_euclid(60.0 / bpm);
                let off = phase.min(60.0 / bpm - phase);
                assert!(off < 0.03, "{bpm}: beat at {} is {off} s off", beat.time);
            }
            let late = detect(&path, Some((4.0, 9.0))).unwrap();
            assert!(late.beats.iter().all(|b| (4.0..9.0).contains(&b.time)));
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn silence_and_very_short_sound_say_why_they_have_no_beats() {
        assert!(track(&[0.0; 500]).unwrap_err().to_string().contains("no clear hits"));
        assert!(track(&[1.0; 50]).unwrap_err().to_string().contains("at least 2 seconds"));
    }
}

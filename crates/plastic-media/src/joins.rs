//! Source-audio measurements. Gain, fades, and other tracks do not mask a cut.

use anyhow::{Context, Result, ensure};
use hound::{SampleFormat, WavReader};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::Command;

/// On each side of the cut, at least one channel must exceed −32 dBFS RMS over 40 ms.
pub const SPEECH_WINDOW: f64 = 0.040;
pub const SPEECH_DB: f64 = -32.0;
/// Maximum search distance in timeline seconds, and minimum quiet period in source seconds.
pub const SNAP_RADIUS: f64 = 0.250;
pub const MIN_GAP: f64 = 0.030;
pub const MAX_JOIN_EXTENSION: f64 = 1.5;
/// Maximum source extension when a transcript locates the rest of the word.
pub const MAX_WORD_EXTENSION: f64 = 2.5;
pub const WORD_PAD: f64 = 0.020;

pub struct BoundaryReader {
    path: PathBuf,
    rate: u32,
    channels: usize,
    wav: Option<WavReader<BufReader<File>>>,
}

impl BoundaryReader {
    pub fn open(path: &Path) -> Result<Self> {
        // Seek directly in PCM WAV. Repeated seeks must not decode the entire recording.
        let wav = WavReader::open(path).ok().filter(|wav| {
            let spec = wav.spec();
            match spec.sample_format {
                SampleFormat::Int => matches!(spec.bits_per_sample, 8 | 16 | 24 | 32),
                SampleFormat::Float => spec.bits_per_sample == 32,
            }
        });
        let (rate, channels) = if let Some(wav) = &wav {
            (wav.spec().sample_rate, wav.spec().channels)
        } else {
            let audio = crate::probe::probe(path)?
                .audio
                .context("source has no audio stream")?;
            (audio.sample_rate, audio.channels)
        };
        ensure!(rate > 0 && channels > 0, "invalid audio stream");
        Ok(Self {
            path: path.to_owned(),
            rate,
            channels: usize::from(channels),
            wav,
        })
    }

    pub fn between(&mut self, from: f64, to: f64) -> Result<Window> {
        let span = self.frame(SPEECH_WINDOW);
        let first = self.frame(from).saturating_sub(span);
        let last = self.frame(to).saturating_add(span);
        let len = ((last - first) as usize) * self.channels;
        let mut window = Window {
            first,
            rate: f64::from(self.rate),
            energy: vec![vec![0.0]; self.channels],
            peaks: Vec::new(),
        };
        let mut peak = 0.0_f32;
        let mut chan = 0;
        let mut push = |v: f32| {
            let energy = &mut window.energy[chan];
            energy.push(energy.last().unwrap() + f64::from(v).powi(2));
            peak = peak.max(v.abs());
            chan += 1;
            if chan == self.channels {
                window.peaks.push(peak);
                peak = 0.0;
                chan = 0;
            }
        };
        if let Some(wav) = &mut self.wav {
            let first = first.min(u64::from(wav.duration())) as u32;
            wav.seek(first)
                .with_context(|| format!("seek {}", self.path.display()))?;
            match wav.spec().sample_format {
                SampleFormat::Float => {
                    for sample in wav.samples::<f32>().take(len) {
                        push(sample?);
                    }
                }
                SampleFormat::Int => {
                    let scale = (1u64 << (wav.spec().bits_per_sample - 1)) as f32;
                    for sample in wav.samples::<i32>().take(len) {
                        push(sample? as f32 / scale);
                    }
                }
            }
        } else {
            let output = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-ss"])
                .arg(format!("{:.9}", first as f64 / window.rate))
                .arg("-i")
                .arg(&self.path)
                .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-t"])
                .arg(format!("{:.9}", (last - first) as f64 / window.rate))
                .args(["-c:a", "pcm_f32le", "-f", "f32le", "pipe:1"])
                .output()
                .with_context(|| format!("decode {}", self.path.display()))?;
            ensure!(
                output.status.success(),
                "decode {}: {}",
                self.path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
            for bytes in output.stdout.as_chunks::<4>().0 {
                push(f32::from_le_bytes(*bytes));
            }
        }
        Ok(window)
    }

    fn frame(&self, sec: f64) -> u64 {
        (sec * f64::from(self.rate)).round() as u64
    }
}

pub struct Window {
    first: u64,
    rate: f64,
    energy: Vec<Vec<f64>>,
    peaks: Vec<f32>,
}

impl Window {
    /// Find the first gap on the outside of the cut, using the edge next to the
    /// retained word. In a short gap the edge can still trip the speech check;
    /// then advance just far enough into the gap to pass it.
    pub fn extension(&self, cut: f64, limit: f64, word_edge: f64, silence_db: f32) -> Option<f64> {
        let forward = limit > cut;
        let threshold = 10f32.powf(silence_db / 20.0);
        let min = (MIN_GAP * self.rate).ceil() as usize;
        let seconds = |i: usize| (self.first + i as u64) as f64 / self.rate;
        let gaps = self.peaks.split(|&peak| peak >= threshold);
        let mut start = 0;
        let mut best = None;
        for run in gaps {
            let end = start + run.len();
            let gap = start..=end;
            start = end + 1;
            if run.len() < min {
                continue;
            }
            let edge = |i| {
                let at = seconds(i);
                let inside = if forward {
                    cut < at && at <= limit
                } else {
                    limit <= at && at < cut
                };
                let whole_word = if forward {
                    at >= word_edge
                } else {
                    at <= word_edge
                };
                inside && whole_word && !self.mid_speech(at)
            };
            if forward && seconds(*gap.start()) >= cut && seconds(end) >= word_edge {
                if let Some(i) = gap.into_iter().find(|&i| edge(i)) {
                    return Some(seconds(i));
                }
            } else if !forward
                && seconds(end) <= cut
                && seconds(*gap.start()) <= word_edge
                && let Some(i) = gap.rev().find(|&i| edge(i))
            {
                best = Some(seconds(i));
            }
        }
        best
    }

    /// Find a boundary at or beyond the padded word edge that passes the speech
    /// check on the discarded side, even if there is no 30 ms peak-quiet gap.
    pub fn word_boundary(&self, padded: f64, limit: f64, forward: bool) -> Option<f64> {
        let lo = (padded.min(limit) * self.rate).ceil() as u64;
        let hi = (padded.max(limit) * self.rate).floor() as u64;
        let mut pos = lo.max(self.first)..=hi.min(self.first + self.peaks.len() as u64);
        let quiet = |pos| {
            let i = (pos - self.first) as usize;
            let (before, after) = self.speech_sides(i);
            if forward {
                after == Some(false)
            } else {
                before == Some(false)
            }
        };
        let frame = if forward {
            pos.find(|&i| quiet(i))
        } else {
            pos.rfind(|&i| quiet(i))
        }?;
        Some(frame as f64 / self.rate)
    }

    pub fn mid_speech(&self, at: f64) -> bool {
        let frame = (at * self.rate).round() as u64;
        frame
            .checked_sub(self.first)
            .is_some_and(|i| self.speech_at(i as usize))
    }

    fn speech_at(&self, i: usize) -> bool {
        let (before, after) = self.speech_sides(i);
        before == Some(true) && after == Some(true)
    }

    fn speech_sides(&self, i: usize) -> (Option<bool>, Option<bool>) {
        let span = (SPEECH_WINDOW * self.rate).round() as usize;
        if span == 0 || i > self.peaks.len() {
            return (None, None);
        }
        let threshold = span as f64 * 10f64.powf(SPEECH_DB / 10.0);
        let loud = |from, to| {
            self.energy
                .iter()
                .any(|channel| channel[to] - channel[from] > threshold)
        };
        (
            i.checked_sub(span).map(|from| loud(from, i)),
            (i + span <= self.peaks.len()).then(|| loud(i, i + span)),
        )
    }

    /// Intervals of usable cut positions within the search range. Each position has at least
    /// 15 ms of quiet on both sides, and does not trip the 40 ms speech check.
    /// A quiet sample stays below the silence threshold on every channel.
    pub fn clean_positions(&self, from: f64, to: f64, silence_db: f32) -> Vec<(f64, f64)> {
        let threshold = 10f32.powf(silence_db / 20.0);
        let margin = (MIN_GAP * self.rate / 2.0).ceil() as usize;
        let index = |sec: f64| sec * self.rate - self.first as f64;
        let lo = index(from).ceil().max(0.0) as usize;
        let hi = index(to).floor().max(0.0) as usize;
        let mut spans = Vec::new();
        let mut quiet = 0;
        let mut clean_start = None;
        let seconds = |i: usize| (self.first + i as u64) as f64 / self.rate;
        for i in 0..=self.peaks.len() {
            if quiet >= 2 * margin {
                let pos = i - margin;
                if pos >= lo && pos <= hi && !self.speech_at(pos) {
                    clean_start.get_or_insert(pos);
                } else if let Some(start) = clean_start.take() {
                    spans.push((seconds(start), seconds(pos - 1)));
                }
            }
            if self.peaks.get(i).is_some_and(|&peak| peak < threshold) {
                quiet += 1;
            } else {
                if let Some(start) = clean_start.take() {
                    spans.push((seconds(start), seconds(i - margin)));
                }
                quiet = 0;
            }
        }
        spans
    }
}

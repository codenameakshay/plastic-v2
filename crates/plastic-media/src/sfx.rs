use std::f64::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, ensure};

pub const RATE: u32 = 48_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sfx {
    Whoosh,
    Riser,
    Hit,
    Click,
    Pop,
    Ding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    Calm,
    Upbeat,
    Tense,
}

impl FromStr for Sfx {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "whoosh" => Ok(Self::Whoosh),
            "riser" => Ok(Self::Riser),
            "hit" => Ok(Self::Hit),
            "click" => Ok(Self::Click),
            "pop" => Ok(Self::Pop),
            "ding" => Ok(Self::Ding),
            _ => Err(format!(
                "unknown sound '{s}', expected one of: whoosh, riser, hit, click, pop, ding"
            )),
        }
    }
}

impl FromStr for Mood {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "calm" => Ok(Self::Calm),
            "upbeat" => Ok(Self::Upbeat),
            "tense" => Ok(Self::Tense),
            _ => Err(format!(
                "unknown mood '{s}', expected one of: calm, upbeat, tense"
            )),
        }
    }
}

impl Sfx {
    /// Natural length in seconds.
    pub fn default_secs(self) -> f64 {
        match self {
            Self::Whoosh => 0.6,
            Self::Riser => 2.0,
            Self::Hit => 0.8,
            Self::Click => 0.05,
            Self::Pop => 0.15,
            Self::Ding => 1.2,
        }
    }
}

const I_V_VI_IV: [[f64; 3]; 4] = [
    [48.0, 52.0, 55.0],
    [55.0, 59.0, 62.0],
    [57.0, 60.0, 64.0],
    [53.0, 57.0, 60.0],
];

const I_VI_III_VII: [[f64; 3]; 4] = [
    [57.0, 60.0, 64.0],
    [53.0, 57.0, 60.0],
    [48.0, 52.0, 55.0],
    [55.0, 59.0, 62.0],
];

/// Interleaved stereo f32 samples in -1..1.
pub fn sfx_samples(kind: Sfx, secs: f64) -> Vec<f32> {
    if !valid(secs) {
        return Vec::new();
    }
    let n = frames(secs);
    match kind {
        Sfx::Whoosh => whoosh(n),
        Sfx::Riser => to_stereo(&riser(n)),
        Sfx::Hit => to_stereo(&hit(n)),
        Sfx::Click => to_stereo(&click(n)),
        Sfx::Pop => to_stereo(&pop(n)),
        Sfx::Ding => to_stereo(&ding(n)),
    }
}

/// Interleaved stereo f32 samples of a music bed.
pub fn music_samples(mood: Mood, secs: f64, bpm: Option<f64>) -> Vec<f32> {
    if !valid(secs) {
        return Vec::new();
    }
    let rate = RATE as f64;
    let n = frames(secs);
    let (default_bpm, chords, pad_gain): (f64, &[[f64; 3]], f64) = match mood {
        Mood::Calm => (72.0, &I_V_VI_IV[..], 1.0),
        Mood::Upbeat => (112.0, &I_V_VI_IV[..], 0.6),
        Mood::Tense => (90.0, &I_VI_III_VII[..], 1.0),
    };
    let bpm = bpm
        .filter(|b| b.is_finite() && (40.0..=220.0).contains(b))
        .unwrap_or(default_bpm);
    let beat = 60.0 / bpm;
    let chord_len = 16.0 * beat;
    let count = (secs / beat).ceil() as usize + 1;

    let mut mono = vec![0.0; n];
    pad(&mut mono, chords, chord_len, pad_gain);
    match mood {
        Mood::Calm => {}
        Mood::Upbeat => {
            let tau = 0.03;
            for k in 0..count {
                add_at(&mut mono, k as f64 * beat, 0.5, |lt| {
                    let phase = TAU * (50.0 * lt + 70.0 * tau * (1.0 - (-lt / tau).exp()));
                    0.35 * phase.sin() * (-lt / 0.12).exp()
                });
            }
            let a = 1.0 - (-TAU * 5000.0 / rate).exp();
            let mut rng = Rng::new();
            for k in 0..count {
                let mut y = 0.0;
                add_at(&mut mono, (k as f64 + 0.5) * beat, 0.1, |lt| {
                    let x = rng.next();
                    y += a * (x - y);
                    0.12 * (x - y) * (-lt / 0.03).exp()
                });
            }
        }
        Mood::Tense => {
            for k in 0..2 * count {
                add_at(&mut mono, k as f64 * beat / 2.0, 0.75, |lt| {
                    0.15 * (TAU * 55.0 * lt).sin() * (-lt / 0.15).exp()
                });
            }
        }
    }

    let fade_in = 1.0f64.min(secs / 4.0);
    let fade_out = 2.0f64.min(secs / 4.0);
    let total = n as f64 / rate;
    for (i, v) in mono.iter_mut().enumerate() {
        let t = i as f64 / rate;
        let gain = (t / fade_in).min(1.0) * ((total - t) / fade_out).clamp(0.0, 1.0);
        *v *= gain;
    }
    if peak(&mono) > 0.5 {
        scale_to_peak(&mut mono, 0.5);
    }
    to_stereo(&mono)
}

/// Writes interleaved stereo f32 samples as a 16-bit PCM WAV (clamped to -1..1). Writes to `<out>.partial` then renames.
pub fn write_wav(out: &Path, samples: &[f32]) -> anyhow::Result<()> {
    ensure!(
        !samples.is_empty() && samples.len().is_multiple_of(2),
        "audio must contain complete stereo frames"
    );
    ensure!(samples.iter().all(|s| s.is_finite()), "audio samples must be finite");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut partial = out.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let mut writer = hound::WavWriter::create(&partial, spec)
        .with_context(|| format!("create {}", partial.display()))?;
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        writer.write_sample(v).context("write wav sample")?;
    }
    writer.finalize().context("finalize wav")?;
    std::fs::rename(&partial, out)
        .with_context(|| format!("rename {} to {}", partial.display(), out.display()))?;
    Ok(())
}

struct Rng(u32);

impl Rng {
    fn new() -> Self {
        Self(0x2545_F491)
    }

    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x as f64 / u32::MAX as f64 * 2.0 - 1.0
    }
}

fn valid(secs: f64) -> bool {
    // Both the f64 mono buffer and the f32 stereo buffer need eight bytes per frame.
    secs.is_finite() && secs > 0.0 && (secs * f64::from(RATE)).round() < (isize::MAX as f64 / 8.0)
}

fn frames(secs: f64) -> usize {
    (secs * RATE as f64).round() as usize
}

fn midi_hz(m: f64) -> f64 {
    440.0 * 2f64.powf((m - 69.0) / 12.0)
}

fn peak(v: &[f64]) -> f64 {
    v.iter().fold(0.0, |m, s| m.max(s.abs()))
}

fn scale_to_peak(v: &mut [f64], target: f64) {
    let max = peak(v);
    if max > 0.0 {
        let g = target / max;
        v.iter_mut().for_each(|s| *s *= g);
    }
}

fn to_stereo(mono: &[f64]) -> Vec<f32> {
    mono.iter()
        .flat_map(|&s| {
            let v = s as f32;
            [v, v]
        })
        .collect()
}

fn add_at(mono: &mut [f64], onset: f64, dur: f64, mut f: impl FnMut(f64) -> f64) {
    let start = (onset * RATE as f64).round() as usize;
    let win = (dur * RATE as f64).round() as usize;
    for j in 0..win {
        let Some(slot) = mono.get_mut(start + j) else {
            break;
        };
        *slot += f(j as f64 / RATE as f64);
    }
}

fn whoosh(n: usize) -> Vec<f32> {
    let rate = RATE as f64;
    let mut rng = Rng::new();
    let mut y = 0.0;
    let mut mono: Vec<f64> = (0..n)
        .map(|i| {
            let u = i as f64 / n as f64;
            let s = (PI * u).sin();
            let fc = 300.0 + 3700.0 * s;
            let a = 1.0 - (-TAU * fc / rate).exp();
            y += a * (rng.next() - y);
            y * s * s
        })
        .collect();
    scale_to_peak(&mut mono, 0.7);
    mono.iter()
        .enumerate()
        .flat_map(|(i, &m)| {
            let theta = i as f64 / n as f64 * PI / 2.0;
            [(m * theta.cos()) as f32, (m * theta.sin()) as f32]
        })
        .collect()
}

fn riser(n: usize) -> Vec<f64> {
    let rate = RATE as f64;
    let mut rng = Rng::new();
    let mut phase = 0.0;
    (0..n)
        .map(|i| {
            let u = i as f64 / n as f64;
            phase += TAU * 200.0 * 8f64.powf(u) / rate;
            let tone = phase.sin() + 0.3 * rng.next();
            let fade = ((n - i) as f64 / (0.05 * rate)).min(1.0);
            0.7 * u * fade * tone
        })
        .collect()
}

fn hit(n: usize) -> Vec<f64> {
    let rate = RATE as f64;
    let mut rng = Rng::new();
    let mut phase = 0.0;
    let mut out: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            phase += TAU * (55.0 + 55.0 * (-t / 0.04).exp()) / rate;
            let noise = rng.next();
            let burst = if t < 0.02 { 0.3 * noise } else { 0.0 };
            (phase.sin() + burst) * (-t / 0.18).exp()
        })
        .collect();
    scale_to_peak(&mut out, 0.9);
    out
}

fn click(n: usize) -> Vec<f64> {
    let burst = (0.002 * RATE as f64).round() as usize;
    let mut rng = Rng::new();
    let mut out: Vec<f64> = (0..n)
        .map(|i| {
            let noise = rng.next();
            if i < burst {
                noise
            } else {
                0.0
            }
        })
        .collect();
    scale_to_peak(&mut out, 0.6);
    out
}

fn pop(n: usize) -> Vec<f64> {
    let rate = RATE as f64;
    let mut phase = 0.0;
    let mut out: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            let u = i as f64 / n as f64;
            phase += TAU * (600.0 - 400.0 * u) / rate;
            phase.sin() * (-t / 0.03).exp()
        })
        .collect();
    scale_to_peak(&mut out, 0.7);
    out
}

fn ding(n: usize) -> Vec<f64> {
    let rate = RATE as f64;
    let mut out: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            let env = (t / 0.005).min(1.0) * (-t / 0.35).exp();
            let tone = (TAU * 880.0 * t).sin()
                + 0.4 * (TAU * 1760.0 * t).sin()
                + 0.2 * (TAU * 2640.0 * t).sin();
            env * tone
        })
        .collect();
    scale_to_peak(&mut out, 0.6);
    out
}

fn pad(mono: &mut [f64], chords: &[[f64; 3]], chord_len: f64, gain: f64) {
    let rate = RATE as f64;
    let detune = 2f64.powf(2.0 / 1200.0);
    for (i, v) in mono.iter_mut().enumerate() {
        let t = i as f64 / rate;
        let k = (t / chord_len).floor();
        let lt = t - k * chord_len;
        let chord = chords[k as usize % chords.len()];
        let env = ((lt / 0.2).min(1.0) * ((chord_len - lt) / 0.2).min(1.0)).max(0.0);
        let s: f64 = chord
            .iter()
            .map(|&m| {
                let f = midi_hz(m);
                (TAU * f / detune * t).sin() + (TAU * f * detune * t).sin()
            })
            .sum();
        *v += gain * env * 0.08 * s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_SFX: [Sfx; 6] = [Sfx::Whoosh, Sfx::Riser, Sfx::Hit, Sfx::Click, Sfx::Pop, Sfx::Ding];
    const ALL_MOODS: [Mood; 3] = [Mood::Calm, Mood::Upbeat, Mood::Tense];

    fn rms(s: &[f32]) -> f64 {
        (s.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / s.len() as f64).sqrt()
    }

    fn peak32(s: &[f32]) -> f32 {
        s.iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plastic-sfx-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lengths_match_spec() {
        assert_eq!(sfx_samples(Sfx::Whoosh, 0.6).len(), 57_600);
        assert_eq!(music_samples(Mood::Calm, 10.0, None).len(), 960_000);
    }

    #[test]
    fn unrepresentable_durations_return_empty_without_allocating() {
        for secs in [f64::MAX, 1e100, f64::INFINITY] {
            assert!(sfx_samples(Sfx::Pop, secs).is_empty());
            assert!(music_samples(Mood::Calm, secs, None).is_empty());
        }
    }

    #[test]
    fn wav_rejects_empty_incomplete_and_nonfinite_audio() {
        let dir = tmp_dir("invalid");
        let out = dir.join("audio.wav");
        std::fs::write(&out, b"existing audio").unwrap();
        for samples in [&[][..], &[0.0][..], &[0.0, f32::NAN][..], &[0.0, f32::INFINITY][..]] {
            assert!(write_wav(&out, samples).is_err());
            assert_eq!(std::fs::read(&out).unwrap(), b"existing audio");
            assert!(!dir.join("audio.wav.partial").exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sfx_levels_and_ends() {
        for kind in ALL_SFX {
            let s = sfx_samples(kind, kind.default_secs());
            assert!(peak32(&s) <= 0.95, "{kind:?} peak");
            assert!(rms(&s) > 0.005, "{kind:?} rms");
            let tail_frames = if kind == Sfx::Riser { 48 } else { 480 };
            let tail = &s[s.len() - tail_frames * 2..];
            assert!(peak32(tail) < 0.05, "{kind:?} tail");
        }
    }

    #[test]
    fn moods_levels_and_fades() {
        for mood in ALL_MOODS {
            let s = music_samples(mood, 8.0, None);
            assert!(peak32(&s) <= 0.5, "{mood:?} peak");
            assert!(rms(&s) > 0.01, "{mood:?} rms");
            assert!(s[0].abs() < 0.01, "{mood:?} first");
            assert!(s[s.len() - 1].abs() < 0.01, "{mood:?} last");
        }
    }

    #[test]
    fn sfx_is_deterministic() {
        assert_eq!(sfx_samples(Sfx::Hit, 0.8), sfx_samples(Sfx::Hit, 0.8));
    }

    #[test]
    fn invalid_durations_are_empty() {
        assert!(sfx_samples(Sfx::Pop, 0.0).is_empty());
        assert!(sfx_samples(Sfx::Pop, f64::NAN).is_empty());
        assert!(music_samples(Mood::Calm, 0.0, None).is_empty());
    }

    #[test]
    fn names_parse() {
        assert_eq!("whoosh".parse::<Sfx>(), Ok(Sfx::Whoosh));
        assert!("nope".parse::<Sfx>().is_err());
        assert_eq!("tense".parse::<Mood>(), Ok(Mood::Tense));
        assert!("nope".parse::<Mood>().is_err());
    }

    #[test]
    fn wav_header_and_no_partial() {
        let dir = tmp_dir("wav");
        let out = dir.join("t.wav");
        let samples: Vec<f32> = (0..9600).map(|i| (i % 100) as f32 / 100.0 - 0.5).collect();
        write_wav(&out, &samples).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(bytes.len(), 44 + 4800 * 4);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2);
        assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 48_000);
        assert!(!dir.join("t.wav.partial").exists());
    }

    #[test]
    fn upbeat_beats_hit_harder_than_preceding_window() {
        let s = music_samples(Mood::Upbeat, 4.0, Some(120.0));
        let left: Vec<f32> = s.iter().step_by(2).copied().collect();
        let win = (0.02 * RATE as f64) as usize;
        for beat in [0.5, 1.0, 1.5] {
            let at = (beat * RATE as f64) as usize;
            let after = rms(&left[at..at + win]);
            let before = rms(&left[at - win..at]);
            assert!(after > before, "beat {beat}: after {after} before {before}");
        }
    }
}

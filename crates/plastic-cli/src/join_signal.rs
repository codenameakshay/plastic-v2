use anyhow::{Context, Result, ensure};
use plastic_core::audio_join::CROSSFADE_MS;
use plastic_core::model::Project;
use plastic_core::plan::AudioSeg;
use plastic_media::audio::Mixer;
use plastic_media::silence::DEFAULT_SILENCE_DB;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: usize = 48_000;
const STEP: f64 = 0.010;
const BLOCK: usize = RATE / 100;
const SEARCH: usize = 50;
const SETTLED: usize = 6;
const CLOSURE: usize = 4;
const RISE_DB: f64 = 15.0;
const EDGE_RISE_DB: f64 = 18.0;
const FRAGMENT_RISE_DB: f64 = 30.0;
const MID_CUT_DBFS: f64 = -42.0;
const SPEECH_HEADROOM_DB: f64 = 10.0;
const MID_QUIET_DBFS: f64 = -54.0;

fn edge_threshold(floor: f64) -> f64 {
    // On a noisy recording, keep the original contrast for audible quiet speech.
    (floor * power(EDGE_RISE_DB)).min(power(-35.0)).max(floor * power(RISE_DB))
}

pub(super) struct SourceSignal {
    path: PathBuf,
    channels: usize,
    native_wav: bool,
    floor: Option<f64>,
    speech_gate: f64,
}

#[derive(Default)]
pub(super) struct EdgeSignal {
    pub mid_speech: bool,
    pub continuation: Option<f64>,
    pub continuation_dip: Option<f64>,
    pub mid_cut: Option<MidCutBounds>,
    pub bounded_valley: bool,
}

struct Continuation {
    blocks: usize,
    dip: Option<usize>,
}

/// Bounded quiet boundaries around an acoustically confirmed IN_MID cut.
/// `before` and `after` are the starts of 60 ms quiet runs within 0.5 s.
#[derive(Clone, Copy)]
pub(super) struct MidCutBounds {
    pub before: Option<f64>,
    pub after: Option<f64>,
}

pub(super) struct HeadSilence {
    pub seconds: f64,
    pub peak_block_dbfs: f64,
    pub limit_dbfs: f64,
}

fn power(db: f64) -> f64 {
    10_f64.powf(db / 10.0)
}

impl SourceSignal {
    pub fn open(path: PathBuf) -> Result<Self> {
        let wav = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
            .then(|| hound::WavReader::open(&path).ok()).flatten()
            .filter(|wav| {
                let spec = wav.spec();
                spec.sample_rate as usize == RATE && matches!(spec.bits_per_sample, 16 | 24 | 32)
            });
        let (channels, duration) = if let Some(wav) = &wav {
            (wav.spec().channels, f64::from(wav.duration()) / RATE as f64)
        } else {
            let probe = plastic_media::probe::probe(&path)?;
            (probe.audio.context("source has no audio stream")?.channels, probe.duration)
        };
        let channels = usize::from(channels);
        ensure!(channels > 0, "source has no audio channels");
        let mut source = Self { path, channels, native_wav: wav.is_some(), floor: None, speech_gate: power(MID_CUT_DBFS) };
        // A few bounded samples establish a source-wide floor without walking
        // the video stream from start to finish for every verification.
        let last = (duration - 0.8).max(0.0);
        let positions = if last <= 0.0 { vec![0.0] } else { vec![0.0, last / 2.0, last] };
        let mut levels = Vec::new();
        for at in positions {
            levels.extend(source.levels(at, 80)?);
        }
        levels.sort_unstable_by(f64::total_cmp);
        let measured = levels.get(levels.len() / 5).copied();
        source.floor = measured.filter(|&p| (power(-90.0)..=power(-40.0)).contains(&p));
        let nominal_gate = source.floor.zip(levels.get(levels.len() * 9 / 10))
            .filter(|&(floor, &level)| level >= floor * power(EDGE_RISE_DB))
            .map_or(source.speech_gate, |(_, &level)| source.speech_gate.min(level * power(-SPEECH_HEADROOM_DB)));
        let room_gate = measured.filter(|&p| p <= power(-32.0)).unwrap_or(0.0) * power(RISE_DB);
        source.speech_gate = nominal_gate.max(room_gate);
        Ok(source)
    }

    fn levels(&self, from: f64, blocks: usize) -> Result<Vec<f64>> {
        Ok(self.read_levels(from, blocks * BLOCK, false)?.0)
    }

    fn read_levels(&self, from: f64, frames: usize, partial: bool) -> Result<(Vec<f64>, usize)> {
        let usable = |available: usize| {
            let count = available.min(frames);
            if partial { count } else { count / BLOCK * BLOCK }
        };
        if self.native_wav {
            let mut wav = hound::WavReader::open(&self.path)?;
            let first = (from * RATE as f64).round() as u32;
            if first >= wav.duration() {
                return Ok((Vec::new(), 0));
            }
            wav.seek(first)?;
            let count = usable((wav.duration() - first) as usize);
            let spec = wav.spec();
            let levels = if spec.sample_format == hound::SampleFormat::Float {
                block_powers(wav.samples::<f32>().map(|x| x.map(f64::from)), self.channels, count)?
            } else {
                let full_scale = f64::from(1_u32 << (spec.bits_per_sample - 1));
                block_powers(wav.samples::<i32>().map(|x| x.map(|x| f64::from(x) / full_scale)), self.channels, count)?
            };
            return Ok((levels, count));
        }
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-ss"]).arg(format!("{from:.9}"))
            .arg("-i").arg(&self.path)
            .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-t"])
            .arg(format!("{:.9}", frames as f64 / RATE as f64))
            .arg("-ar").arg(RATE.to_string()).args(["-f", "f32le", "pipe:1"])
            .output().with_context(|| format!("read speech energy in {}", self.path.display()))?;
        ensure!(output.status.success(), "read speech energy in {}: {}", self.path.display(),
            String::from_utf8_lossy(&output.stderr).trim());
        let mut sums = vec![0.0; self.channels];
        // Keep the strongest channel. Downmixing can cancel opposite-phase audio.
        let frame_bytes = self.channels * 4;
        let count = usable(output.stdout.len() / frame_bytes);
        let levels = output.stdout[..count * frame_bytes].chunks(BLOCK * frame_bytes).map(|block| {
            sums.fill(0.0);
            for (i, bytes) in block.as_chunks::<4>().0.iter().enumerate() {
                sums[i % self.channels] += f64::from(f32::from_le_bytes(*bytes)).powi(2);
            }
            sums.iter().copied().fold(0.0, f64::max) / (block.len() / frame_bytes) as f64
        }).collect();
        Ok((levels, count))
    }

    pub fn edge(&self, at: f64, forward: bool) -> Result<EdgeSignal> {
        let count = SEARCH + SETTLED;
        let before = ((at / STEP + 1e-7).floor() as usize).min(count);
        let levels = self.levels((at - before as f64 * STEP).max(0.0), before + count)?;
        let (left, right) = levels.split_at(before.min(levels.len()));
        let left: Vec<_> = left.iter().rev().copied().collect();
        let threshold = self.floor.map_or(power(-32.0), |floor| edge_threshold(floor).max(self.speech_gate));
        let speech = |side: &[f64]| side.get(..4).is_some_and(|v| v.iter().sum::<f64>() > 4.0 * threshold);
        let mid_speech = speech(&left) && speech(right);
        let mid_cut_threshold = self.speech_gate;
        let rms30 = |side: &[f64]| side.get(..3)
            .is_some_and(|v| v.iter().sum::<f64>() > 3.0 * mid_cut_threshold);
        let mid_cut = (rms30(&left) && rms30(right)).then(|| MidCutBounds {
            before: quiet_boundary(&left, at, false),
            after: quiet_boundary(right, at, true),
        });
        let bounded_valley = !forward && mid_cut.is_some() && bounded_valley(&left, right, self.speech_gate);
        let (kept, discarded) = if forward { (left.as_slice(), right) } else { (right, left.as_slice()) };
        let offset = self.continuation(kept, discarded);
        Ok(EdgeSignal {
            mid_speech,
            continuation: offset.as_ref().map(|value| at + if forward { value.blocks as f64 * STEP } else { -(value.blocks as f64 * STEP) }),
            continuation_dip: offset.and_then(|value| value.dip)
                .map(|block| at + if forward { block as f64 * STEP } else { -(block as f64 * STEP) }),
            mid_cut,
            bounded_valley,
        })
    }

    pub fn speech_peak(&self, from: f64, to: f64) -> Result<Option<f64>> {
        let Some(floor) = self.floor else { return Ok(None) };
        let blocks = ((to - from) / STEP).floor() as usize;
        if blocks == 0 {
            return Ok(None);
        }
        Ok(self.levels(from, blocks)?.into_iter().enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|&(_, level)| level >= floor * power(FRAGMENT_RISE_DB))
            .map(|(block, _)| from + (block as f64 + 0.5) * STEP))
    }

    pub fn window_dbfs(&self, from: f64, to: f64) -> Result<Option<(f64, f64)>> {
        if !from.is_finite() || !to.is_finite() || from < 0.0 || to <= from {
            return Ok(None);
        }
        let frames = ((to * RATE as f64).round() - (from * RATE as f64).round()) as usize;
        if frames == 0 {
            return Ok(None);
        }
        let (levels, count) = self.read_levels(from, frames, true)?;
        if levels.is_empty() || count + 1 < frames {
            return Ok(None);
        }
        let db = |level: f64| 10.0 * level.max(power(-120.0)).log10();
        let energy: f64 = levels.iter().enumerate().map(|(i, p)| p * (count - i * BLOCK).min(BLOCK) as f64).sum();
        Ok(Some((
            db(energy / count as f64),
            db(levels.into_iter().fold(0.0, f64::max)),
        )))
    }

    pub fn has_fragment_energy(&self, peak_dbfs: f64) -> bool {
        self.floor.is_some_and(|floor| power(peak_dbfs) >= floor * power(FRAGMENT_RISE_DB))
    }

    pub fn speech_rises_at(&self, at: f64) -> Result<bool> {
        let Some(floor) = self.floor.filter(|_| at >= 4.0 * STEP) else { return Ok(false) };
        let levels = self.levels(at - 4.0 * STEP, 8)?;
        let Some((before, after)) = levels.split_at_checked(4).filter(|(_, after)| after.len() == 4) else { return Ok(false) };
        let before = before.iter().sum::<f64>() / 4.0;
        let after = after.iter().sum::<f64>() / 4.0;
        Ok(before >= floor * power(FRAGMENT_RISE_DB) && after >= before * power(3.0))
    }

    fn continuation(&self, kept: &[f64], discarded: &[f64]) -> Option<Continuation> {
        let floor = self.floor.unwrap_or(power(-75.0));
        let active = self.floor.map_or(floor * power(RISE_DB), edge_threshold);
        let quiet = floor * power(12.0);
        // A stop consonant can have a 40 ms closure between the voiced part
        // and the release. Do not require consecutive loud windows at the cut.
        let last_kept = kept.iter().take(CLOSURE + 1).position(|&level| level > active)?;
        let onset = discarded.iter().take(CLOSURE + 1).position(|&level| level > active)?;
        if last_kept + onset > CLOSURE {
            return None;
        }
        let settled = |w: &[f64]| w.iter().all(|&level| level <= quiet);
        let tail = discarded.get(onset..)?;
        let decay = tail.windows(SETTLED).position(settled)?;
        let sound = &tail[..decay];
        if onset + decay > SEARCH || sound.iter().filter(|&&level| level > active).count() < 2 {
            return None;
        }
        let body_support = self.floor.is_none() || {
            let context = kept.windows(SETTLED).position(settled).unwrap_or(kept.len()).min(35);
            kept[..context].windows(3)
                .any(|blocks| blocks.iter().sum::<f64>() / 3.0 >= self.speech_gate)
        };
        if !body_support {
            return None;
        }
        let dip = continuation_dip(kept, &discarded[..onset + decay], onset, active, self.speech_gate);
        if self.floor.is_none() {
            // Digital zero is not a measured room floor. Require a quieter
            // continuation of a louder retained sound before using the fallback.
            let context = kept.windows(SETTLED).position(settled).unwrap_or(kept.len()).min(35);
            let body = kept[..context].iter().copied().fold(0.0, f64::max);
            let tail = sound.iter().copied().fold(0.0, f64::max);
            if body < tail * power(8.0) {
                return None;
            }
        }
        Some(Continuation { blocks: onset + decay, dip })
    }

    /// How much of a retained clip's head can be replaced before audible sound.
    pub fn silent_head(&self, at: f64, max: f64) -> Result<Option<HeadSilence>> {
        // A phoneme can be audible well below the speech-detection threshold.
        // Only replace blocks indistinguishable from the measured noise floor.
        let limit = self.floor.map_or(power(-70.0), |floor| (floor * power(3.0)).min(power(-55.0)));
        let blocks = (max / STEP).ceil() as usize;
        let levels = self.levels(at, blocks)?;
        let quiet = levels.iter().take_while(|&&p| p <= limit).count();
        Ok((quiet > 0).then(|| HeadSilence {
            seconds: (quiet as f64 * STEP).min(max),
            peak_block_dbfs: 10.0 * levels[..quiet].iter().copied().fold(power(-120.0), f64::max).log10(),
            limit_dbfs: 10.0 * limit.log10(),
        }))
    }

    pub fn silence_db(&self) -> f32 {
        self.floor.map_or(DEFAULT_SILENCE_DB, |floor| (10.0 * floor.log10() + RISE_DB) as f32)
    }

    pub fn has_measured_floor(&self) -> bool {
        self.floor.is_some()
    }
}

fn quiet_boundary(blocks: &[f64], at: f64, forward: bool) -> Option<f64> {
    let quiet = power(MID_QUIET_DBFS);
    let offset = blocks.windows(SETTLED).position(|window| window.iter().all(|&level| level <= quiet))?;
    Some(at + if forward { offset as f64 * STEP } else { -(offset as f64 * STEP) })
}

fn bounded_valley(before: &[f64], after: &[f64], speech_gate: f64) -> bool {
    let (Some(&near_before), Some(&near_after)) = (before.first(), after.first()) else {
        return false;
    };
    let valley = (near_before + near_after) / 2.0;
    let threshold = speech_gate.max(valley * power(8.0));
    let has_speech = |blocks: &[f64]| blocks.windows(3).skip(2).take(10)
        .any(|blocks| blocks.iter().sum::<f64>() > 3.0 * threshold);
    valley < power(-36.0) && has_speech(before) && has_speech(after)
}

fn continuation_dip(kept: &[f64], discarded: &[f64], onset: usize, active: f64, speech_gate: f64) -> Option<usize> {
    let peak = |blocks: &[f64]| blocks.iter().take(10).copied().fold(0.0, f64::max);
    let resume = |trough, left, from| {
        (trough < speech_gate && left >= trough * power(8.0)).then_some(())?;
        discarded[from..].iter().take(10).position(|&level| level >= active.max(trough * power(8.0)))
            .map(|offset| from + offset)
    };
    let at_cut = resume(kept.first()?.max(*discarded.first()?), peak(kept), 0);
    discarded.windows(2).enumerate().skip(onset + 2).rev().find_map(|(index, valley)| {
        resume(valley[0].max(valley[1]), peak(&discarded[index.saturating_sub(10)..index]), index + 2)
        })
        .or(at_cut)
}

fn block_powers(samples: impl Iterator<Item = hound::Result<f64>>, channels: usize, frames: usize) -> Result<Vec<f64>> {
    let mut levels = Vec::with_capacity(frames.div_ceil(BLOCK));
    let mut sums = vec![0.0; channels];
    let mut samples = samples;
    for offset in (0..frames).step_by(BLOCK) {
        sums.fill(0.0);
        let count = (frames - offset).min(BLOCK);
        for _ in 0..count {
            for channel in &mut sums {
                let sample = samples.next().context("truncated speech window")??;
                *channel += sample * sample;
            }
        }
        levels.push(sums.iter().copied().fold(0.0, f64::max) / count as f64);
    }
    Ok(levels)
}

/// Measure the suspect gap in source time without scanning the rest of the recording.
pub(super) fn retake_silences(path: &Path, from: f64, to: f64) -> Result<Vec<(f64, f64)>> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-nostats", "-loglevel", "info", "-ss"])
        .arg(format!("{from:.9}"))
        .arg("-t").arg(format!("{:.9}", to - from))
        .arg("-i").arg(path)
        .args(["-map", "0:a:0", "-af"])
        .arg(format!("silencedetect=noise={DEFAULT_SILENCE_DB}dB:d=1"))
        .args(["-f", "null", "-"])
        .output().with_context(|| format!("measure retake silence in {}", path.display()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(output.status.success(), "measure retake silence in {}: {}", path.display(), stderr.trim());
    let mut spans = Vec::new();
    let mut start = None;
    for line in stderr.lines() {
        let time = |key| line.split_once(key)?.1.split_whitespace().next()?.parse::<f64>().ok();
        if let Some(at) = time("silence_start:") {
            start = Some(from + at);
        } else if let Some(at) = time("silence_end:")
            && let Some(start) = start.take()
        {
            spans.push((start, (from + at).min(to)));
        }
    }
    Ok(spans)
}

pub(super) fn mix(
    project: &Project,
    dir: &Path,
    mut segments: Vec<AudioSeg>,
    samples: Range<u64>,
) -> Result<Vec<[f32; 2]>> {
    let sr = project.canvas.sample_rate;
    segments.retain(|seg| seg.dst_start < samples.end
        && seg.dst_end.saturating_add(plastic_media::audio::tail_samples(&seg.fx, sr)) > samples.start);
    segments.sort_by_key(|seg| seg.dst_start);
    let paths = |media: &str| project.media_path(dir, media);
    let mut mixer = Mixer::new(
        segments,
        Box::new(paths),
        project.canvas.sample_rate,
        samples.start,
    );
    let mut stereo = vec![0.0; (samples.end - samples.start) as usize * 2];
    mixer.fill(&mut stereo)?;
    Ok(stereo.as_chunks::<2>().0.to_vec())
}

/// Put two versions of the same edit window in one WAV for a batched Whisper read.
pub(super) fn mix_comparison(
    project: &Project,
    dir: &Path,
    versions: [&[AudioSeg]; 2],
    samples: Range<u64>,
) -> Result<(crate::TempDir, PathBuf)> {
    for item in project.tracks.iter().flat_map(|track| &track.items) {
        item.content.sound().map(|(_, _, _, speed)| speed.constant(&item.id)).transpose()?;
    }
    let len = samples.end - samples.start;
    let mut segments = Vec::new();
    for (index, version) in versions.into_iter().enumerate() {
        let offset = index as u64 * len;
        segments.extend(version.iter().filter(|seg| seg.dst_end > samples.start && seg.dst_start < samples.end)
            .map(|seg| {
                let mut seg = seg.clone();
                let start = seg.dst_start.max(samples.start);
                let cut = start - seg.dst_start;
                seg.src_start += (cut as f64 * f64::from(seg.rate)).round() as u64;
                seg.fade_offset += cut;
                seg.dst_start = offset + (start - samples.start);
                seg.dst_end = offset + (seg.dst_end.min(samples.end) - samples.start);
                seg
            }));
    }
    crate::mix_segments(project, dir, &segments, len * 2)
}

pub(super) fn energy_dip(
    project: &Project,
    dir: &Path,
    mut segments: Vec<AudioSeg>,
    at: f64,
    lo: f64,
    hi: f64,
    into_cut: IntoCut,
) -> Result<Option<(f64, f64)>> {
    let sr = f64::from(project.canvas.sample_rate);
    let lo = (lo * sr).ceil() as u64;
    let hi = (hi * sr).floor() as u64;
    if lo > hi || segments.is_empty() {
        return Ok(None);
    }
    let half_window = (0.003 * sr).round() as u64;
    let first = lo.saturating_sub(half_window + 1);
    let last = hi + half_window + 1;
    let mut pcm = vec![[0.0_f32; 2]; (last - first) as usize];
    let mut frame_power = vec![0.0; pcm.len()];
    segments.sort_by_key(|seg| seg.dst_start);
    for segment in segments {
        for ((mixed, power), [l, r]) in pcm.iter_mut().zip(&mut frame_power)
            .zip(mix(project, dir, vec![segment], first..last)?)
        {
            mixed[0] += l;
            mixed[1] += r;
            // Opposite-phase tracks can cancel in the mix, but their handles
            // fade separately and must still be quiet on their own.
            *power += f64::from(l).powi(2) + f64::from(r).powi(2);
        }
    }
    let mut power = vec![0.0];
    for frame in frame_power {
        power.push(power.last().unwrap() + frame);
    }
    let around = |sample: u64| {
        let from = (sample - first).saturating_sub(half_window) as usize;
        let to = (sample - first + half_window + 1) as usize;
        (power[to] - power[from]) / (to - from) as f64
    };
    let distance = |sample: u64| (sample as f64 - at * sr).abs();
    let mut dip = lo;
    for sample in lo + 1..=hi {
        let (a, b) = (around(sample), around(dip));
        if a < b - 1e-12 || ((a - b).abs() <= 1e-12 && distance(sample) < distance(dip)) {
            dip = sample;
        }
    }
    let crossing = |frame: u64| {
        let n = (frame - first) as usize;
        let current = pcm[n];
        let previous = n.checked_sub(1).map_or(current, |n| pcm[n]);
        previous.into_iter().zip(current).all(|(a, b)| b == 0.0
            || a.is_sign_positive() != b.is_sign_positive())
    };
    let Some(crossing) = (lo..=hi)
        .filter(|&frame| crossing(frame))
        .min_by_key(|frame| frame.abs_diff(dip))
    else {
        return Ok(None);
    };
    // Track the contiguous low-energy basin, not the whole search radius.
    // Stop when the 6 ms power rises 3 dB above the dip (or above the quiet floor).
    let quiet = 10_f64.powf(f64::from(DEFAULT_SILENCE_DB) / 10.0);
    let limit = (around(dip) * 2.0).max(quiet);
    // A zero crossing on a loud plateau locates a cut, but it does not
    // establish a low-energy handle.
    if around(dip) > quiet && !(lo..=hi).any(|frame| around(frame) > limit) {
        return Ok(Some((crossing as f64 / sr, 0.0)));
    }
    let nominal = (CROSSFADE_MS as f64 * sr / 2_000.0).ceil() as u64;
    let window = match into_cut {
        IntoCut::Forward => (crossing..=hi.min(crossing + nominal))
            .take_while(|&frame| around(frame) <= limit).last(),
        IntoCut::Backward => (lo.max(crossing.saturating_sub(nominal))..=crossing)
            .rev().take_while(|&frame| around(frame) <= limit).last(),
    };
    let handle = window.map_or(0, |edge| edge.abs_diff(crossing));
    Ok(Some((crossing as f64 / sr, handle as f64 / sr)))
}

pub(crate) enum IntoCut {
    Forward,
    Backward,
}

/// A splice must not add a sharp transient or overload that wasn't present
/// in the retained audio. Steady speech on both sides is expected.
pub(super) fn splice_artifact(pcm: &[[f32; 2]], fade: Range<usize>) -> bool {
    let step = |samples: &[[f32; 2]]| {
        samples
            .windows(2)
            .map(|s| (s[0][0] - s[1][0]).abs().max((s[0][1] - s[1][1]).abs()))
            .fold(0.0, f32::max)
    };
    let (before, after) = (&pcm[..fade.start], &pcm[fade.end..]);
    let overlap = &pcm[fade.start.saturating_sub(1)..(fade.end + 1).min(pcm.len())];
    let adjacent_step = step(before).max(step(after));
    step(overlap) > (3.0 * adjacent_step).max(0.04) || splice_overload(pcm, fade)
}

pub(super) fn splice_overload(pcm: &[[f32; 2]], fade: Range<usize>) -> bool {
    let peak = |samples: &[[f32; 2]]| {
        samples.iter().flatten().map(|v| v.abs()).fold(0.0, f32::max)
    };
    let overlap = peak(&pcm[fade.clone()]);
    let flank = peak(&pcm[..fade.start]).max(peak(&pcm[fade.end..]));
    overlap > 1.0 && (flank <= 1.0 || overlap > 1.05 * flank)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_window_starting_inside_reverb_tail_keeps_tail_audio() {
        let dir = std::env::temp_dir().join(format!("plastic-join-tail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("tone.wav");
        assert!(std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=0.5*sin(2*PI*440*t):s=48000:d=0.5", "-c:a", "pcm_f32le"])
            .arg(&wav).status().unwrap().success());
        let p: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p",
            "canvas": {"width": 640, "height": 360, "fps": 30, "sample_rate": 48000},
            "media": {"tone": {"name": "tone.wav", "path": "tone.wav", "type": "audio", "duration": "0.5s"}},
            "tracks": [{"id": "a", "name": "A", "kind": "audio", "visible": true, "muted": false, "items": [
                {"id": "s", "name": "s", "type": "audio", "media": "tone", "start": 0, "end": "0.5s", "src_in": 0,
                 "gain": {"volume": 100, "fx": {"reverb": {"mix": 0.5, "decay": 1.5}}}}
            ]}]
        })).unwrap();
        let segs = plastic_core::plan::audio_segments(&p);
        let pcm = mix(&p, &dir, segs, 36_000..48_000).unwrap(); // 0.75s..1.0s inside tail after 0.5s out-point
        let peak = pcm.iter().flatten().map(|v| v.abs()).fold(0.0_f32, f32::max);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(peak > 0.01, "join_signal::mix dropped reverb tail (peak={peak})");
    }
}

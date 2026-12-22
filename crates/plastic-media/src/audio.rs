use anyhow::{Context, Result, anyhow, bail};
use hound::{SampleFormat, WavSpec, WavWriter};
use crate::cancel::Cancel;
use plastic_core::fx::{AudioFx, BandKind, Delay, Duck, Keys, Reverb};
use plastic_core::model::Keyframe;
use plastic_core::plan::AudioSeg;
use plastic_core::time::{FLICKS_PER_SEC, Time};
use std::fs::File;
use std::io::{BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread::JoinHandle;

const CHUNK_FRAMES: u64 = 4800;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixStats {
    pub samples: u64,
    pub peak: f32,
    pub over_unity: u64,
}

/// Result of fast in-memory mixing, optional loudness/true-peak mastering, and single-pass AAC encoding.
#[derive(Debug, Clone, PartialEq)]
pub struct MasteredAudio {
    pub m4a_path: PathBuf,
    pub lufs: f64,
    pub true_peak_dbtp: f64,
    pub range_lu: f64,
    pub gain_db: f64,
    pub duration_secs: f64,
    pub peak: f32,
    pub over_unity: u64,
}

/// Mixes `samples` (`start..end` at `sample_rate` Hz) in memory using the native Rust WAV reader
/// when possible (falling back to ffmpeg otherwise), optionally applies ITU-R BS.1770-4 loudness
/// normalization + 4x oversampled true-peak limiting in memory, and encodes once to AAC (`aac_at`
/// on macOS, falling back to `aac`) into `out_m4a`, ready for `-c:a copy` muxing.
pub fn mix_and_master_to_aac(
    segments: &[AudioSeg],
    media_path: &dyn Fn(&str) -> Option<PathBuf>,
    samples: Range<u64>,
    sample_rate: u32,
    target_lufs: Option<f64>,
    limiter_ceiling_dbtp: Option<f64>,
    out_m4a: &Path,
    cancel: &Cancel,
) -> Result<MasteredAudio> {
    let total_frames = samples.end.saturating_sub(samples.start) as usize;
    let mut pcm = vec![0.0_f32; total_frames * 2];

    let mut peak = 0.0_f32;
    let mut over_unity = 0_u64;
    let lookup = |m: &str| media_path(m);
    let mut mixer = Mixer::new(segments.to_vec(), Box::new(lookup), sample_rate, 0);
    let mut discard = vec![0_f32; (CHUNK_FRAMES * 2) as usize];
    while mixer.position() < samples.start {
        cancel.check()?;
        let frames = (samples.start - mixer.position()).min(CHUNK_FRAMES) as usize;
        mixer.fill(&mut discard[..frames * 2])?;
    }
    let mut written = 0usize;
    while written < total_frames {
        cancel.check()?;
        let frames = (total_frames - written).min(CHUNK_FRAMES as usize);
        let slice = &mut pcm[written * 2..(written + frames) * 2];
        mixer.fill(slice)?;
        for &x in slice.iter() {
            let a = x.abs();
            if a > peak {
                peak = a;
            }
            if a > 1.0 {
                over_unity += 1;
            }
        }
        written += frames;
    }
    drop(mixer);
    drop(discard);

    cancel.check()?;
    let master = crate::loudness::master_pcm_in_memory(
        &mut pcm,
        sample_rate,
        target_lufs,
        limiter_ceiling_dbtp,
    )?;

    cancel.check()?;
    if let Some(parent) = out_m4a.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let tmp = {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut s = out_m4a.as_os_str().to_owned();
        s.push(format!(".{}-{serial}.tmp.m4a", std::process::id()));
        PathBuf::from(s)
    };
    let _cleanup = TemporaryWav(tmp.clone());

    let codecs: &[&str] = if cfg!(target_os = "macos") {
        &["aac_at", "aac"]
    } else {
        &["aac"]
    };
    let mut last_err = None;
    let mut encoded = false;
    for &codec in codecs {
        match encode_pcm_to_aac(&pcm, sample_rate, codec, &tmp, cancel) {
            Ok(()) => {
                encoded = true;
                break;
            }
            Err(err) => {
                if crate::cancel::is_cancelled(&err) {
                    return Err(err);
                }
                last_err = Some(err);
            }
        }
    }
    if !encoded {
        return Err(last_err.unwrap_or_else(|| anyhow!("AAC encoding failed")));
    }

    cancel.check()?;
    std::fs::rename(&tmp, out_m4a)
        .with_context(|| format!("rename {} to {}", tmp.display(), out_m4a.display()))?;

    Ok(MasteredAudio {
        m4a_path: out_m4a.to_path_buf(),
        lufs: master.integrated_lufs,
        true_peak_dbtp: master.true_peak_dbtp,
        range_lu: master.range_lu,
        gain_db: master.gain_db,
        duration_secs: total_frames as f64 / f64::from(sample_rate.max(1)),
        peak,
        over_unity,
    })
}

fn encode_pcm_to_aac(
    pcm: &[f32],
    sample_rate: u32,
    codec: &str,
    out_m4a: &Path,
    cancel: &Cancel,
) -> Result<()> {
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "f32le",
            "-ar",
        ])
        .arg(sample_rate.to_string())
        .args(["-ac", "2", "-i", "pipe:0", "-c:a", codec, "-b:a", "192k", "-f", "ipod"])
        .arg(out_m4a)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawn ffmpeg {codec}"))?;
    let mut stdin = child.stdin.take().context("ffmpeg aac stdin")?;
    let mut err_pipe = child.stderr.take().context("ffmpeg aac stderr")?;
    let stderr = std::thread::spawn(move || stderr_text(&mut err_pipe));

    // Write PCM in 256 KiB chunks so cancellation stays responsive
    let mut write_err = None;
    let mut bytes_buf = vec![0u8; 65_536 * 4];
    for chunk in pcm.chunks(65_536) {
        if cancel.is_cancelled() {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr.join();
            return Err(crate::cancel::Cancelled.into());
        }
        let n_bytes = chunk.len() * 4;
        for (dst, &sample) in bytes_buf[..n_bytes].chunks_exact_mut(4).zip(chunk) {
            dst.copy_from_slice(&sample.to_le_bytes());
        }
        if let Err(e) = stdin.write_all(&bytes_buf[..n_bytes]) {
            write_err = Some(e);
            break;
        }
    }
    drop(stdin);
    let status = child.wait().context("wait for ffmpeg aac")?;
    let err_msg = stderr.join().unwrap_or_default();
    if !status.success() {
        bail!("ffmpeg {codec} failed: {}", err_msg.trim());
    }
    if let Some(e) = write_err {
        return Err(e).with_context(|| format!("write PCM to ffmpeg {codec}: {}", err_msg.trim()));
    }
    Ok(())
}

pub fn mix_to_wav(
    segments: &[AudioSeg],
    media_path: &dyn Fn(&str) -> Option<PathBuf>,
    total_samples: u64,
    sample_rate: u32,
    out: &Path,
    progress: &mut dyn FnMut(u64),
    cancel: &Cancel,
) -> Result<MixStats> {
    mix_range_to_wav(segments, media_path, 0..total_samples, sample_rate, out, progress, cancel)
}

/// Writes only `samples`, without resetting the source or effect clocks at its start.
pub fn mix_range_to_wav(
    segments: &[AudioSeg],
    media_path: &dyn Fn(&str) -> Option<PathBuf>,
    samples: Range<u64>,
    sample_rate: u32,
    out: &Path,
    progress: &mut dyn FnMut(u64),
    cancel: &Cancel,
) -> Result<MixStats> {
    let tmp = {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut s = out.as_os_str().to_owned();
        s.push(format!(".{}-{serial}.tmp", std::process::id()));
        PathBuf::from(s)
    };
    let spec = WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let file = File::create_new(&tmp).with_context(|| format!("create {}", tmp.display()))?;
    let _cleanup = TemporaryWav(tmp.clone());
    let mut writer = WavWriter::new(BufWriter::new(file), spec).context("write wav header")?;

    let mut stats = MixStats {
        samples: 0,
        peak: 0.0,
        over_unity: 0,
    };
    let lookup = |m: &str| media_path(m);
    let mut mixer = Mixer::new(segments.to_vec(), Box::new(lookup), sample_rate, 0);
    let mut chunk = vec![0f32; (CHUNK_FRAMES * 2) as usize];
    while mixer.position() < samples.start {
        cancel.check()?;
        let frames = (samples.start - mixer.position()).min(CHUNK_FRAMES) as usize;
        mixer.fill(&mut chunk[..frames * 2])?;
    }
    while mixer.position() < samples.end {
        cancel.check()?;
        let frames = (samples.end - mixer.position()).min(CHUNK_FRAMES) as usize;
        let c = &mut chunk[..frames * 2];
        mixer.fill(c)?;
        for &x in c.iter() {
            let a = x.abs();
            if a > stats.peak {
                stats.peak = a;
            }
            if a > 1.0 {
                stats.over_unity += 1;
            }
            writer.write_sample(x).context("write audio sample")?;
        }
        stats.samples += frames as u64;
        progress(stats.samples);
    }

    writer.finalize().context("finalize wav")?;
    std::fs::rename(&tmp, out)
        .with_context(|| format!("rename {} to {}", tmp.display(), out.display()))?;
    Ok(stats)
}

type MediaLookup<'a> = Box<dyn Fn(&str) -> Option<PathBuf> + 'a>;

/// Time constant of the speech level that drives ducking.
const DETECTOR_SECS: f64 = 0.01;
/// Mixing that starts mid-timeline first renders this much earlier audio through stateful
/// filters and discards it, so a seek matches a continuous render.
const FILTER_WARMUP_SECS: f64 = 0.5;

/// Streams the timeline's audio from any sample position, one buffer at a time.
/// Memory stays bounded: one small read buffer per segment playing now.
pub struct Mixer<'a> {
    /// Each segment with the fractional source frame its reader starts at (speed ramps only).
    segments: Vec<(AudioSeg, f64)>,
    media_path: MediaLookup<'a>,
    sample_rate: u32,
    pos: u64,
    warm: u64,
    next: usize,
    readers: Vec<Reader>,
    ducking: bool,
    speech: f64,
    levels: Vec<f32>,
}

impl<'a> Mixer<'a> {
    /// `segments` must be sorted by `dst_start`. Output starts at sample `start`.
    pub fn new(segments: Vec<AudioSeg>, media_path: MediaLookup<'a>, sample_rate: u32, start: u64) -> Mixer<'a> {
        let warm = warmup(&segments, start, sample_rate).min(start);
        let from = start - warm;
        let ducking = segments.iter().any(|s| s.fx.duck.is_some());
        let segments = segments
            .into_iter()
            .filter(|s| s.dst_end > from && s.dst_end > s.dst_start)
            .map(|mut s| {
                let mut phase = 0.0;
                if s.dst_start < from {
                    let cut = from - s.dst_start;
                    if s.speed.ramp.is_some() {
                        let exact = s.src_start as f64 + ramp_frames(&s, s.dst_start, from, sample_rate);
                        s.src_start = exact.floor() as u64;
                        phase = exact.fract();
                    } else {
                        s.src_start += (cut as f64 * s.rate as f64).round() as u64;
                    }
                    s.fade_offset += cut;
                    s.dst_start = from;
                }
                (s, phase)
            })
            .collect();
        Mixer { segments, media_path, sample_rate, pos: from, warm, next: 0, readers: Vec::new(), ducking, speech: 0.0, levels: Vec::new() }
    }

    /// Output sample the next `fill` starts at.
    pub fn position(&self) -> u64 {
        self.pos + self.warm
    }

    /// Fills `out` (interleaved stereo f32) with the next `out.len() / 2` frames and advances.
    pub fn fill(&mut self, out: &mut [f32]) -> Result<()> {
        if self.warm > 0 {
            let mut discard = vec![0f32; (CHUNK_FRAMES * 2) as usize];
            while self.warm > 0 {
                let frames = self.warm.min(CHUNK_FRAMES);
                self.warm -= frames;
                self.mix(&mut discard[..frames as usize * 2])?;
            }
        }
        self.mix(out)
    }

    fn mix(&mut self, out: &mut [f32]) -> Result<()> {
        let start = self.pos;
        let end = start + (out.len() / 2) as u64;
        while self.next < self.segments.len() && self.segments[self.next].0.dst_start < end {
            let (seg, phase) = self.segments[self.next].clone();
            self.next += 1;
            let path = (self.media_path)(&seg.media).ok_or_else(|| anyhow!("unknown media id {}", seg.media))?;
            self.readers.push(Reader::open(seg, phase, path, self.sample_rate)?);
        }
        out.fill(0.0);
        for r in self.readers.iter_mut().filter(|r| r.seg.fx.duck.is_none()) {
            r.mix_into(out, start, end, &[])?;
        }
        if self.ducking {
            let k = 1.0 - (-1.0 / (DETECTOR_SECS * f64::from(self.sample_rate))).exp();
            self.levels.clear();
            for frame in out.as_chunks::<2>().0 {
                let [left, right] = frame.map(f64::from);
                let power = (left * left + right * right) * 0.5;
                self.speech += (power - self.speech) * k;
                self.levels.push(self.speech as f32);
            }
            for r in self.readers.iter_mut().filter(|r| r.seg.fx.duck.is_some()) {
                r.mix_into(out, start, end, &self.levels)?;
            }
        }
        self.readers.retain(|r| r.tail_end > end);
        self.pos = end;
        Ok(())
    }
}

/// Hard cap on reverb/delay tails so high feedback stays bounded in time and seek warm-up.
const MAX_TAIL_SECS: f64 = 10.0;
/// Short anti-click out-ramp on a hard-cut clip with a reverb or delay tail.
const EDGE_FADE_SECS: f64 = 0.005;
/// Short fade at the end of a ringing tail so stopping the reader never clicks.
const TAIL_END_FADE_SECS: f64 = 0.02;

fn delay_tail_secs(d: Delay) -> f64 {
    if d.mix <= 0.0 || !d.time.is_finite() || d.time <= 0.0 {
        return 0.0;
    }
    let repeats = if d.feedback <= 0.0 {
        1.0
    } else {
        // Repeats until -60 dB (1e-3).
        (-6.907755278982137 / d.feedback.min(0.95).ln()).ceil().max(1.0)
    };
    (repeats * d.time + TAIL_END_FADE_SECS).min(MAX_TAIL_SECS)
}

fn reverb_tail_secs(r: Reverb) -> f64 {
    if r.mix <= 0.0 || !r.decay.is_finite() || r.decay <= 0.0 {
        return 0.0;
    }
    // 1.25 * RT60 reaches -75 dB, plus pre-delay.
    (r.pre_delay.max(0.0) + r.decay * 1.25).min(MAX_TAIL_SECS)
}

fn tail_secs(fx: &AudioFx) -> f64 {
    let delay = fx.delay.map_or(0.0, delay_tail_secs);
    let reverb = fx.reverb.map_or(0.0, reverb_tail_secs);
    (delay + reverb).min(MAX_TAIL_SECS)
}

pub fn tail_samples(fx: &AudioFx, sample_rate: u32) -> u64 {
    (tail_secs(fx) * f64::from(sample_rate)).ceil() as u64
}

/// Samples to pre-render before a mid-timeline start: long enough for EQ, de-esser, low-pass sweep,
/// reverb/delay tail state, and every duck gain affecting `start` to forget where it started.
fn warmup(segments: &[AudioSeg], start: u64, sample_rate: u32) -> u64 {
    if start == 0 {
        return 0;
    }
    let duck_warm = segments.iter()
        .filter(|s| s.dst_start < start && s.dst_end.saturating_add(tail_samples(&s.fx, sample_rate)) > start)
        .filter_map(|s| s.fx.duck)
        .map(|d| DUCK_WARMUP * d.attack.max(d.release) + 5.0 * DETECTOR_SECS)
        .fold(0.0, f64::max);
    let duck_from = start.saturating_sub((duck_warm * f64::from(sample_rate)).ceil() as u64);
    let secs = segments.iter().map(|s| {
        let tail_end = s.dst_end.saturating_add(tail_samples(&s.fx, sample_rate));
        let direct = s.dst_start < start && tail_end > start;
        let feeds_duck = duck_warm > 0.0 && s.fx.duck.is_none() && s.dst_start < start && tail_end > duck_from;
        if !direct && !feeds_duck {
            return 0.0;
        }
        let has_sweep = s.fx.low_pass_keyframes.is_some_and(|k| !k.is_empty());
        let filters = if s.fx.eq.is_empty() && s.fx.de_esser.is_none() && !has_sweep { 0.0 } else { FILTER_WARMUP_SECS };
        let tail = tail_secs(&s.fx);
        let reverb_warm = s.fx.reverb.filter(|r| r.mix > 0.0).map_or(0.0, |r| r.pre_delay.max(0.0) + r.decay * 1.5);
        let tail_warm = if tail > 0.0 { (tail * 1.25).max(reverb_warm) } else { 0.0 };
        let own = if direct { filters.max(tail_warm) } else { 0.0 };
        let feed = if feeds_duck { duck_warm + tail_warm } else { 0.0 };
        own.max(feed)
    }).fold(duck_warm, f64::max);
    // Validation caps attack at 2 s, release at 5 s, reverb decay at 8 s and tails at 10 s,
    // so the 16 s cap never shortens a duck or tail warm-up.
    (secs.min(16.0) * f64::from(sample_rate)).ceil() as u64
}

fn local(seg: &AudioSeg, frame: u64, sample_rate: u32) -> Time {
    Time::of_sample(frame, sample_rate) - seg.clip_start
}

/// Source frames a speed ramp plays between output frames `from` and `to`.
fn ramp_frames(seg: &AudioSeg, from: u64, to: u64, sample_rate: u32) -> f64 {
    let flicks = seg.speed.offset_flicks(local(seg, to, sample_rate)) - seg.speed.offset_flicks(local(seg, from, sample_rate));
    flicks * f64::from(sample_rate) / FLICKS_PER_SEC as f64
}

#[derive(Clone, Copy)]
enum WavSampleFmt {
    S16,
    S24,
    S32,
    F32,
}

struct WavStream {
    reader: BufReader<File>,
    fmt: WavSampleFmt,
    channels: u16,
    remaining_frames: u64,
    raw: Vec<u8>,
}

impl WavStream {
    /// Opens an uncompressed PCM WAV (`s16le`/`s24le`/`s32le`/`f32le`, mono or stereo) directly
    /// when its sample rate matches `target_sample_rate`. Returns `Ok(None)` for any other format
    /// so the caller cleanly falls back to `ffmpeg`.
    fn try_open(path: &Path, src_start: u64, max_frames: u64, target_sample_rate: u32) -> Result<Option<Self>> {
        let mut file = match File::open(path) {
            Ok(f) => f,
            Err(_) => return Ok(None),
        };
        let mut riff = [0u8; 12];
        if file.read_exact(&mut riff).is_err() || &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
            return Ok(None);
        }
        let mut fmt: Option<(WavSampleFmt, u16, u32)> = None;
        let mut data_chunk: Option<(u64, u64)> = None;
        loop {
            let mut hdr = [0u8; 8];
            if file.read_exact(&mut hdr).is_err() {
                break;
            }
            let id = &hdr[0..4];
            let sz = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as u64;
            if id == b"fmt " {
                if !(16..=64).contains(&sz) {
                    return Ok(None);
                }
                let mut fb = vec![0u8; sz as usize];
                if file.read_exact(&mut fb).is_err() {
                    return Ok(None);
                }
                let mut tag = u16::from_le_bytes([fb[0], fb[1]]);
                let channels = u16::from_le_bytes([fb[2], fb[3]]);
                let sr = u32::from_le_bytes([fb[4], fb[5], fb[6], fb[7]]);
                let bits = u16::from_le_bytes([fb[14], fb[15]]);
                if tag == 0xFFFE && fb.len() >= 40 {
                    // WAVE_FORMAT_EXTENSIBLE: first 2 bytes of SubFormat GUID give base format tag
                    tag = u16::from_le_bytes([fb[24], fb[25]]);
                }
                let sfmt = match (tag, bits) {
                    (1, 16) => WavSampleFmt::S16,
                    (1, 24) => WavSampleFmt::S24,
                    (1, 32) => WavSampleFmt::S32,
                    (3, 32) => WavSampleFmt::F32,
                    _ => return Ok(None),
                };
                if channels != 1 && channels != 2 || sr != target_sample_rate {
                    return Ok(None);
                }
                fmt = Some((sfmt, channels, sr));
                if sz % 2 == 1 {
                    let _ = file.seek(SeekFrom::Current(1));
                }
            } else if id == b"data" {
                let pos = file.stream_position()?;
                data_chunk = Some((pos, sz));
                break;
            } else {
                let skip = sz + (sz % 2);
                if file.seek(SeekFrom::Current(skip as i64)).is_err() {
                    break;
                }
            }
        }
        let (Some((sfmt, channels, _)), Some((data_off, data_sz))) = (fmt, data_chunk) else {
            return Ok(None);
        };
        let bps: u64 = match sfmt {
            WavSampleFmt::S16 => 2,
            WavSampleFmt::S24 => 3,
            WavSampleFmt::S32 | WavSampleFmt::F32 => 4,
        };
        let frame_bytes = bps * u64::from(channels);
        let total_src_frames = data_sz / frame_bytes;
        let available = total_src_frames.saturating_sub(src_start);
        let remaining_frames = available.min(max_frames);
        if remaining_frames > 0 {
            file.seek(SeekFrom::Start(data_off + src_start * frame_bytes))?;
        }
        Ok(Some(Self {
            reader: BufReader::with_capacity(64 * 1024, file),
            fmt: sfmt,
            channels,
            remaining_frames,
            raw: Vec::new(),
        }))
    }

    /// Reads up to `out_bytes.len() / 8` stereo f32 frames into `out_bytes`, returning bytes written.
    fn read_stereo_f32_bytes(&mut self, out_bytes: &mut [u8]) -> std::io::Result<usize> {
        let want_frames = (out_bytes.len() / 8) as u64;
        let take_frames = want_frames.min(self.remaining_frames) as usize;
        if take_frames == 0 {
            return Ok(0);
        }
        let bps = match self.fmt {
            WavSampleFmt::S16 => 2,
            WavSampleFmt::S24 => 3,
            WavSampleFmt::S32 | WavSampleFmt::F32 => 4,
        };
        let frame_bytes = bps * usize::from(self.channels);
        let need_raw = take_frames * frame_bytes;
        self.raw.resize(need_raw, 0);
        let mut got_raw = 0usize;
        while got_raw < need_raw {
            match self.reader.read(&mut self.raw[got_raw..]) {
                Ok(0) => break,
                Ok(n) => got_raw += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        let got_frames = got_raw / frame_bytes;
        self.remaining_frames -= got_frames as u64;
        let mono = self.channels == 1;
        let mut out_off = 0usize;
        for f in 0..got_frames {
            let p = &self.raw[f * frame_bytes..];
            let (l, r) = match self.fmt {
                WavSampleFmt::S16 => {
                    let s0 = i16::from_le_bytes([p[0], p[1]]) as f32 * (1.0 / 32768.0);
                    let s1 = if mono { s0 } else { i16::from_le_bytes([p[2], p[3]]) as f32 * (1.0 / 32768.0) };
                    (s0, s1)
                }
                WavSampleFmt::S24 => {
                    let d0 = ((i32::from_le_bytes([0, p[0], p[1], p[2]])) >> 8) as f32 * (1.0 / 8_388_608.0);
                    let d1 = if mono {
                        d0
                    } else {
                        ((i32::from_le_bytes([0, p[3], p[4], p[5]])) >> 8) as f32 * (1.0 / 8_388_608.0)
                    };
                    (d0, d1)
                }
                WavSampleFmt::S32 => {
                    let s0 = (i32::from_le_bytes([p[0], p[1], p[2], p[3]]) as f64 * (1.0 / 2_147_483_648.0)) as f32;
                    let s1 = if mono {
                        s0
                    } else {
                        (i32::from_le_bytes([p[4], p[5], p[6], p[7]]) as f64 * (1.0 / 2_147_483_648.0)) as f32
                    };
                    (s0, s1)
                }
                WavSampleFmt::F32 => {
                    let s0 = f32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                    let s1 = if mono { s0 } else { f32::from_le_bytes([p[4], p[5], p[6], p[7]]) };
                    (s0, s1)
                }
            };
            out_bytes[out_off..out_off + 4].copy_from_slice(&l.to_le_bytes());
            out_bytes[out_off + 4..out_off + 8].copy_from_slice(&r.to_le_bytes());
            out_off += 8;
        }
        Ok(out_off)
    }
}

enum AudioBackend {
    Wav(WavStream),
    Ffmpeg {
        child: Child,
        stdout: ChildStdout,
        stderr: Option<JoinHandle<String>>,
        reaped: bool,
    },
    Closed,
}

struct Reader {
    seg: AudioSeg,
    /// Sample position where the segment stops outputting, including any reverb/delay tail past `seg.dst_end`.
    tail_end: u64,
    backend: AudioBackend,
    buf: Vec<u8>,
    /// Fractional read position: the drift resampler's running phase, or a ramp's start fraction.
    phase: f64,
    retained: usize,
    eof: bool,
    sample_rate: u32,
    /// Ramp: reader frame held at the front of `buf`.
    base: u64,
    /// Ramp: reader position of each output frame of the current chunk, plus the next one.
    positions: Vec<f64>,
    dsp: Option<Dsp>,
    duck_gain: f32,
}

struct TemporaryWav(PathBuf);

impl Drop for TemporaryWav {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Reader {
    fn open(seg: AudioSeg, phase: f64, path: PathBuf, sample_rate: u32) -> Result<Self> {
        let len = seg.dst_end - seg.dst_start;
        let tail_end = seg.dst_end + tail_samples(&seg.fx, sample_rate);
        let dsp = Dsp::new(&seg.fx, sample_rate).with_context(|| format!("audio effects for media {}", seg.media))?;
        let ramp = seg.speed.ramp.is_some();
        let step = if ramp { 1.0 } else { drift_step(seg.rate) };
        let needs_atempo = !ramp && step == 1.0 && seg.rate != 1.0;
        let source_frames = if ramp {
            phase + ramp_frames(&seg, seg.dst_start, seg.dst_end, sample_rate) + 2.0
        } else {
            len as f64 * step
        };

        // Fast native path: uncompressed PCM WAV at matching sample rate with no ffmpeg atempo!
        if !needs_atempo
            && let Some(wav) = WavStream::try_open(
                &path,
                seg.src_start,
                source_frames.ceil() as u64 + 4,
                sample_rate,
            )?
        {
            return Ok(Self {
                seg,
                tail_end,
                backend: AudioBackend::Wav(wav),
                buf: Vec::new(),
                phase,
                retained: 0,
                eof: false,
                sample_rate,
                base: 0,
                positions: Vec::new(),
                dsp,
                duck_gain: 1.0,
            });
        }

        let mono = crate::probe::probe(&path)?.audio.context("source has no audio")?.channels == 1;
        let mut command = Command::new("ffmpeg");
        command.args(["-nostdin", "-v", "error", "-ss"])
            .arg(format!("{:.9}", seg.src_start as f64 / sample_rate as f64))
            .arg("-i")
            .arg(&path)
            .args(["-map", "0:a:0", "-vn", "-sn", "-dn"]);
        let mut filters = Vec::new();
        if mono {
            filters.push("pan=stereo|c0=c0|c1=c0".to_string());
        }
        // Time-stretch keeping pitch, as the reference editor does; atempo takes 0.5..100 per stage.
        // A speed ramp is varispeed instead: the mixer resamples, so pitch follows speed.
        if needs_atempo {
            let mut r = seg.rate as f64;
            while r < 0.5 {
                filters.push("atempo=0.5".into());
                r /= 0.5;
            }
            while r > 100.0 {
                filters.push("atempo=100".into());
                r /= 100.0;
            }
            filters.push(format!("atempo={r:.6}"));
        }
        if !filters.is_empty() {
            command.args(["-af", &filters.join(",")]);
        }
        let mut child = command.args(["-ac", "2", "-ar"])
            .arg(sample_rate.to_string())
            .arg("-t")
            .arg(format!("{:.9}", source_frames / sample_rate as f64 + 0.1))
            .args(["-f", "f32le", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("spawn ffmpeg for media {}", seg.media))?;
        let stdout = child.stdout.take().context("ffmpeg stdout not piped")?;
        let mut err = child.stderr.take().context("ffmpeg stderr not piped")?;
        let stderr = std::thread::spawn(move || stderr_text(&mut err));
        Ok(Self {
            seg,
            tail_end,
            backend: AudioBackend::Ffmpeg {
                child,
                stdout,
                stderr: Some(stderr),
                reaped: false,
            },
            buf: Vec::new(),
            phase,
            retained: 0,
            eof: false,
            sample_rate,
            base: 0,
            positions: Vec::new(),
            dsp,
            duck_gain: 1.0,
        })
    }

    /// Adds this segment's part of `[chunk_start, chunk_end)` into `chunk`. A ducked segment
    /// passes `speech`, the speech level of each chunk frame; others pass an empty slice.
    fn mix_into(&mut self, chunk: &mut [f32], chunk_start: u64, chunk_end: u64, speech: &[f32]) -> Result<()> {
        let lo = chunk_start.max(self.seg.dst_start);
        let hi = chunk_end.min(self.tail_end);
        if lo >= hi {
            return Ok(());
        }
        let frames = (hi - lo) as usize;
        let dry_hi = hi.min(self.seg.dst_end);
        let dry_frames = dry_hi.saturating_sub(lo) as usize;
        let sr = self.sample_rate;
        let ramp = self.seg.speed.ramp.is_some();
        let step = if ramp { 1.0 } else { drift_step(self.seg.rate) };
        let (consumed, needed, next) = if dry_frames == 0 {
            (0, 0, self.phase)
        } else if ramp {
            let origin = self.phase - self.base as f64;
            let first = self.seg.speed.offset_flicks(local(&self.seg, self.seg.dst_start, sr));
            self.positions.clear();
            for f in lo..=dry_hi {
                let flicks = self.seg.speed.offset_flicks(local(&self.seg, f, sr)) - first;
                self.positions.push(origin + flicks * f64::from(sr) / FLICKS_PER_SEC as f64);
            }
            let consumed = self.positions[dry_frames].floor().max(0.0) as usize;
            (consumed, consumed.max(self.positions[dry_frames - 1].floor() as usize + 2), 0.0)
        } else {
            let next = self.phase + dry_frames as f64 * step;
            let consumed = next.floor() as usize;
            let needed = if step == 1.0 {
                dry_frames
            } else {
                consumed.max((self.phase + (dry_frames - 1) as f64 * step).floor() as usize + 2)
            };
            (consumed, needed, next)
        };
        if dry_frames > 0 {
            self.read_frames(needed)?;
        }

        let Reader { seg, tail_end, buf, positions, dsp, duck_gain, phase, .. } = self;
        let pair = |index: usize| {
            let floats = buf.as_chunks::<4>().0;
            [f32::from_le_bytes(floats[index * 2]), f32::from_le_bytes(floats[index * 2 + 1])]
        };
        let lerp = |position: f64| {
            let index = position.floor() as usize;
            let f = (position - index as f64) as f32;
            let [l, r] = pair(index);
            let [next_l, next_r] = pair(index + 1);
            [l + (next_l - l) * f, r + (next_r - r) * f]
        };
        let pan = seg.fx.pan as f32;
        let (left, right) = if pan < 0.0 { (1.0, 1.0 + pan) } else { (1.0 - pan, 1.0) };
        let ducker = seg.fx.duck.filter(|_| !speech.is_empty()).map(|d| Ducker::new(d, sr));
        let has_tail = dsp.as_ref().is_some_and(Dsp::has_tail);
        let min_fade_out = if has_tail {
            ((EDGE_FADE_SECS * f64::from(sr)).round() as u64).min(seg.fade_len / 2)
        } else {
            0
        };
        let tail_len = tail_end.saturating_sub(seg.dst_end);
        let tail_fade = ((TAIL_END_FADE_SECS * f64::from(sr)).round() as u64).min(tail_len);
        for k in 0..frames {
            let f = lo + k as u64;
            let mut g = 1.0_f32;
            let mut sample = if k < dry_frames {
                let n = f - seg.dst_start + seg.fade_offset;
                let at = local(seg, f, sr);
                let volume = seg.fx.volume_keyframes.as_ref().map_or(1.0, |keys| volume_at(keys.as_slice(), at));
                let dry_g = seg.gain * fade_with_min_out(n, seg, min_fade_out) * volume;
                let mut dry = if ramp {
                    // Zero rate (a freeze) and reverse play silence.
                    if positions[k + 1] > positions[k] { lerp(positions[k]) } else { [0.0; 2] }
                } else if step == 1.0 {
                    pair(k)
                } else {
                    lerp(*phase + k as f64 * step)
                };
                if let Some(dsp) = dsp.as_mut() {
                    dry = dsp.run_tone(dry, at);
                    anyhow::ensure!(dry.iter().all(|x| x.is_finite()), "audio effects produced a non-finite sample for media {}", seg.media);
                }
                if has_tail {
                    [dry[0] * dry_g, dry[1] * dry_g]
                } else {
                    g = dry_g;
                    dry
                }
            } else {
                [0.0; 2]
            };
            if has_tail && let Some(dsp) = dsp.as_mut() {
                sample = dsp.run_tail(sample);
                anyhow::ensure!(sample.iter().all(|x| x.is_finite()), "audio effects produced a non-finite sample for media {}", seg.media);
                if tail_fade > 0 && f + tail_fade >= *tail_end {
                    let u = tail_end.saturating_sub(f) as f32 / tail_fade as f32;
                    let fade_tail = plastic_core::motion::ease(plastic_core::model::Easing::EaseInOut, u);
                    sample = [sample[0] * fade_tail, sample[1] * fade_tail];
                }
            }
            if let Some(ducker) = &ducker {
                *duck_gain = ducker.next(*duck_gain, speech[(f - chunk_start) as usize]);
                g *= *duck_gain;
            }
            let o = ((f - chunk_start) * 2) as usize;
            chunk[o] += sample[0] * g * left;
            chunk[o + 1] += sample[1] * g * right;
        }
        if dry_frames > 0 {
            if dry_hi >= self.seg.dst_end && self.tail_end > self.seg.dst_end {
                self.close_backend();
            } else {
                if ramp || step != 1.0 {
                    self.buf.copy_within(consumed * 8..needed * 8, 0);
                    self.retained = needed - consumed;
                }
                if ramp {
                    self.base += consumed as u64;
                } else if step != 1.0 {
                    self.phase = next - consumed as f64;
                }
            }
        }
        Ok(())
    }

    fn close_backend(&mut self) {
        if let AudioBackend::Ffmpeg { child, stderr, reaped, .. } = &mut self.backend {
            if !*reaped {
                let _ = child.kill();
                let _ = child.wait();
                *reaped = true;
            }
            if let Some(h) = stderr.take() {
                let _ = h.join();
            }
        }
        self.backend = AudioBackend::Closed;
        self.buf = Vec::new();
        self.positions = Vec::new();
        self.retained = 0;
        self.eof = true;
    }

    fn read_frames(&mut self, frames: usize) -> Result<()> {
        self.buf.resize(frames * 8, 0);
        let mut n = self.retained * 8;
        if !self.eof {
            while n < self.buf.len() {
                let read = match &mut self.backend {
                    AudioBackend::Wav(wav) => wav.read_stereo_f32_bytes(&mut self.buf[n..]),
                    AudioBackend::Ffmpeg { stdout, .. } => stdout.read(&mut self.buf[n..]),
                    AudioBackend::Closed => Ok(0),
                };
                match read {
                    Ok(0) => break,
                    Ok(k) => n += k,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => {
                        return Err(e).with_context(|| {
                            format!("read audio for media {}", self.seg.media)
                        });
                    }
                }
            }
            if n < self.buf.len() {
                self.eof = true;
                self.reap()?;
            }
        }
        self.buf[n..].fill(0);
        Ok(())
    }

    fn reap(&mut self) -> Result<()> {
        let AudioBackend::Ffmpeg { child, stderr, reaped, .. } = &mut self.backend else {
            return Ok(());
        };
        let status = child.wait().context("wait for ffmpeg")?;
        *reaped = true;
        if !status.success() {
            let msg = stderr
                .take()
                .and_then(|h| h.join().ok())
                .unwrap_or_default();
            bail!("ffmpeg failed reading media {}: {}", self.seg.media, msg.trim());
        }
        Ok(())
    }
}

/// `attack` and `release` seconds are this many time constants: the gain is 98% there in that time.
const DUCK_SETTLE: f64 = 4.0;
/// Seek warm-up, in units of the slower of attack and release: 12 time constants, so two mixes
/// that start from different gains end within 1e-5 of each other.
const DUCK_WARMUP: f64 = 3.0;

/// Gain that a ducked clip moves toward: `floor` while the speech level is over `threshold`,
/// else unity. Each frame closes a fixed share of the distance, so the gain forgets its past.
/// A fixed step per frame does not: two mixes stay apart until one reaches a limit.
struct Ducker {
    floor: f32,
    threshold: f32,
    attack: f32,
    release: f32,
}

impl Ducker {
    fn new(duck: Duck, sample_rate: u32) -> Ducker {
        let floor = 10f64.powf(duck.amount_db / 20.0);
        let step = |secs: f64| (1.0 - (-DUCK_SETTLE / (secs * f64::from(sample_rate))).exp()) as f32;
        Ducker { floor: floor as f32, threshold: 10f64.powf(duck.threshold_db / 10.0) as f32, attack: step(duck.attack), release: step(duck.release) }
    }

    fn next(&self, gain: f32, speech: f32) -> f32 {
        let (target, step) = if speech > self.threshold { (self.floor, self.attack) } else { (1.0, self.release) };
        gain + (target - gain) * step
    }
}

/// One stereo biquad (transposed direct form II).
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Biquad {
    /// Audio EQ Cookbook coefficients `[b0, b1, b2, a0, a1, a2]` for one band.
    fn band(kind: BandKind, freq: f64, gain_db: f64, q: f64, sample_rate: u32) -> Result<Biquad> {
        let (cos, alpha) = Biquad::angle(freq, q, sample_rate);
        let a = 10f64.powf(gain_db / 40.0);
        let root = 2.0 * a.sqrt() * alpha;
        Biquad::new(match kind {
            BandKind::HighPass => [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha],
            BandKind::LowPass => [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha],
            BandKind::Peak => [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
            BandKind::LowShelf => [
                a * ((a + 1.0) - (a - 1.0) * cos + root), 2.0 * a * ((a - 1.0) - (a + 1.0) * cos), a * ((a + 1.0) - (a - 1.0) * cos - root),
                (a + 1.0) + (a - 1.0) * cos + root, -2.0 * ((a - 1.0) + (a + 1.0) * cos), (a + 1.0) + (a - 1.0) * cos - root,
            ],
            BandKind::HighShelf => [
                a * ((a + 1.0) + (a - 1.0) * cos + root), -2.0 * a * ((a - 1.0) + (a + 1.0) * cos), a * ((a + 1.0) + (a - 1.0) * cos - root),
                (a + 1.0) - (a - 1.0) * cos + root, 2.0 * ((a - 1.0) - (a + 1.0) * cos), (a + 1.0) - (a - 1.0) * cos - root,
            ],
        })
    }

    /// Band-pass with 0 dB gain and zero phase at `freq`.
    fn band_pass(freq: f64, q: f64, sample_rate: u32) -> Result<Biquad> {
        let (cos, alpha) = Biquad::angle(freq, q, sample_rate);
        Biquad::new([alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    /// `(cos w0, alpha)` for a centre frequency kept below Nyquist.
    fn angle(freq: f64, q: f64, sample_rate: u32) -> (f64, f64) {
        let rate = f64::from(sample_rate);
        let (sin, cos) = (std::f64::consts::TAU * freq.min(0.49 * rate) / rate).sin_cos();
        (cos, sin / (2.0 * q))
    }

    fn new([b0, b1, b2, a0, a1, a2]: [f64; 6]) -> Result<Biquad> {
        let b = [b0 / a0, b1 / a0, b2 / a0];
        let [a1, a2] = [a1 / a0, a2 / a0];
        anyhow::ensure!(b.iter().all(|x| x.is_finite()) && a2.abs() < 1.0 && a1.abs() < 1.0 + a2,
            "filter settings do not produce a finite, stable biquad");
        Ok(Biquad { b, a: [a1, a2], z: [[0.0; 2]; 2] })
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut y = [0.0; 2];
        for (c, z) in self.z.iter_mut().enumerate() {
            y[c] = self.b[0] * x[c] + z[0];
            z[0] = self.b[1] * x[c] - self.a[0] * y[c] + z[1];
            z[1] = self.b[2] * x[c] - self.a[1] * y[c];
        }
        y
    }
}

/// Split-band de-esser: a dynamic cut of up to `amount` x 12 dB around `freq`, applied while
/// that band carries most of the signal's energy, as sibilants do and vowels do not.
struct DeEsser {
    band: Biquad,
    amount: f64,
    k: f64,
    full: f64,
    sibilant: f64,
}

impl DeEsser {
    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        let b = self.band.run(x);
        let (mid, band) = ((x[0] + x[1]) * 0.5, (b[0] + b[1]) * 0.5);
        self.full += (mid * mid - self.full) * self.k;
        self.sibilant += (band * band - self.sibilant) * self.k;
        // Below -50 dBFS nothing is cut, so hiss in pauses keeps its tone.
        let ratio = if self.full > 1e-5 { (self.sibilant / self.full).sqrt() } else { 0.0 };
        let weight = ((ratio - 0.3) / 0.3).clamp(0.0, 1.0);
        if weight == 0.0 {
            return x;
        }
        let g = (-0.6 * std::f64::consts::LN_10 * self.amount * weight).exp() - 1.0;
        [x[0] + g * b[0], x[1] + g * b[1]]
    }
}

/// Two-pole Butterworth low-pass state-variable filter whose cutoff follows log-interpolated keys.
/// Trapezoidal integration keeps the filter unconditionally stable during fast sweeps.
struct LowPassSweep {
    keys: Keys<32>,
    sample_rate: f64,
    ic1eq: [f64; 2],
    ic2eq: [f64; 2],
}

impl LowPassSweep {
    fn new(keys: Keys<32>, sample_rate: u32) -> Self {
        Self { keys, sample_rate: f64::from(sample_rate.max(1)), ic1eq: [0.0; 2], ic2eq: [0.0; 2] }
    }

    fn run(&mut self, x: [f64; 2], at: Time) -> [f64; 2] {
        let fc = self.keys.eval_log(at).unwrap_or(20_000.0).clamp(20.0, 0.45 * self.sample_rate);
        let g = (std::f64::consts::PI * fc / self.sample_rate).tan();
        let k = std::f64::consts::SQRT_2;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let mut y = [0.0; 2];
        for c in 0..2 {
            let v3 = x[c] - self.ic2eq[c];
            let v1 = a1 * self.ic1eq[c] + a2 * v3;
            let v2 = self.ic2eq[c] + a2 * self.ic1eq[c] + a3 * v3;
            self.ic1eq[c] = 2.0 * v1 - self.ic1eq[c];
            self.ic2eq[c] = 2.0 * v2 - self.ic2eq[c];
            y[c] = v2;
        }
        y
    }
}

/// Stereo feedback delay line.
struct DelayLine {
    buf: Vec<[f64; 2]>,
    idx: usize,
    feedback: f64,
    mix: f64,
}

impl DelayLine {
    fn new(delay: Delay, sample_rate: u32) -> Result<Self> {
        anyhow::ensure!(
            delay.time.is_finite() && delay.time > 0.0 && delay.time <= 2.0
                && delay.feedback.is_finite() && (0.0..=0.95).contains(&delay.feedback)
                && delay.mix.is_finite() && (0.0..=1.0).contains(&delay.mix),
            "invalid delay settings"
        );
        let len = ((delay.time * f64::from(sample_rate.max(1))).round() as usize).max(1);
        Ok(Self { buf: vec![[0.0; 2]; len], idx: 0, feedback: delay.feedback, mix: delay.mix })
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        let delayed = self.buf[self.idx];
        self.buf[self.idx] = [x[0] + delayed[0] * self.feedback, x[1] + delayed[1] * self.feedback];
        self.idx += 1;
        if self.idx == self.buf.len() {
            self.idx = 0;
        }
        let dry = 1.0 - self.mix;
        [x[0] * dry + delayed[0] * self.mix, x[1] * dry + delayed[1] * self.mix]
    }
}

/// Low-pass-damped comb filter for Freeverb.
struct Comb {
    buf: Vec<f64>,
    idx: usize,
    feedback: f64,
    damp1: f64,
    damp2: f64,
    store: f64,
}

impl Comb {
    fn new(len: usize, decay: f64, sample_rate: f64) -> Self {
        let len = len.max(1);
        let feedback = 10f64.powf(-3.0 * len as f64 / (decay * sample_rate)).clamp(0.0, 0.999);
        let damp1 = 0.25;
        Self { buf: vec![0.0; len], idx: 0, feedback, damp1, damp2: 1.0 - damp1, store: 0.0 }
    }

    fn run(&mut self, input: f64) -> f64 {
        let output = self.buf[self.idx];
        self.store = output * self.damp2 + self.store * self.damp1;
        self.buf[self.idx] = input + self.store * self.feedback;
        self.idx += 1;
        if self.idx == self.buf.len() {
            self.idx = 0;
        }
        output
    }
}

/// Unit-gain Schroeder allpass filter for Freeverb diffusion.
struct Allpass {
    buf: Vec<f64>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0 }
    }

    fn run(&mut self, input: f64) -> f64 {
        let bufout = self.buf[self.idx];
        let v = input + 0.5 * bufout;
        self.buf[self.idx] = v;
        self.idx += 1;
        if self.idx == self.buf.len() {
            self.idx = 0;
        }
        bufout - 0.5 * v
    }
}

const COMB_TUNINGS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNINGS: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;

/// Stereo Schroeder/Freeverb network: optional pre-delay, 8 damped combs and 4 allpasses per channel.
struct ReverbDsp {
    pre_delay: Vec<[f64; 2]>,
    pre_idx: usize,
    combs: [[Comb; 8]; 2],
    allpasses: [[Allpass; 4]; 2],
    wet_gain: f64,
    mix: f64,
}

impl ReverbDsp {
    fn new(reverb: Reverb, sample_rate: u32) -> Result<Self> {
        anyhow::ensure!(
            reverb.mix.is_finite() && (0.0..=1.0).contains(&reverb.mix)
                && reverb.decay.is_finite() && (0.1..=8.0).contains(&reverb.decay)
                && reverb.pre_delay.is_finite() && (0.0..=0.5).contains(&reverb.pre_delay),
            "invalid reverb settings"
        );
        let sr = f64::from(sample_rate.max(1));
        let scale = |n: usize| ((n as f64 * sr) / 44_100.0).round().max(1.0) as usize;
        let make_combs = |spread: usize| -> [Comb; 8] {
            std::array::from_fn(|i| Comb::new(scale(COMB_TUNINGS[i] + spread), reverb.decay, sr))
        };
        let make_allpasses = |spread: usize| -> [Allpass; 4] {
            std::array::from_fn(|i| Allpass::new(scale(ALLPASS_TUNINGS[i] + spread)))
        };
        let combs = [make_combs(0), make_combs(STEREO_SPREAD)];
        let allpasses = [make_allpasses(0), make_allpasses(STEREO_SPREAD)];
        let mean_g = combs[0].iter().map(|c| c.feedback).sum::<f64>() / 8.0;
        let wet_gain = (1.0 - mean_g * mean_g).max(1e-4).sqrt() / 8.0_f64.sqrt();
        let pre_len = (reverb.pre_delay * sr).round() as usize;
        Ok(Self {
            pre_delay: vec![[0.0; 2]; pre_len],
            pre_idx: 0,
            combs,
            allpasses,
            wet_gain,
            mix: reverb.mix,
        })
    }

    fn run(&mut self, x: [f64; 2]) -> [f64; 2] {
        let send = if self.pre_delay.is_empty() {
            x
        } else {
            let out = self.pre_delay[self.pre_idx];
            self.pre_delay[self.pre_idx] = x;
            self.pre_idx += 1;
            if self.pre_idx == self.pre_delay.len() {
                self.pre_idx = 0;
            }
            out
        };
        let inputs = [send[0] * 0.8 + send[1] * 0.2, send[1] * 0.8 + send[0] * 0.2];
        let mut wet = [0.0; 2];
        for c in 0..2 {
            let mut sum = 0.0;
            for comb in &mut self.combs[c] {
                sum += comb.run(inputs[c]);
            }
            let mut diffused = sum * self.wet_gain;
            for ap in &mut self.allpasses[c] {
                diffused = ap.run(diffused);
            }
            wet[c] = diffused;
        }
        let dry = 1.0 - self.mix;
        [x[0] * dry + wet[0] * self.mix, x[1] * dry + wet[1] * self.mix]
    }
}

/// A clip's tone effects (EQ, de-esser, low-pass sweep) and post-gain tail effects (delay, reverb).
struct Dsp {
    bands: Vec<Biquad>,
    de_esser: Option<DeEsser>,
    low_pass: Option<LowPassSweep>,
    delay: Option<DelayLine>,
    reverb: Option<ReverbDsp>,
}

impl Dsp {
    fn new(fx: &AudioFx, sample_rate: u32) -> Result<Option<Dsp>> {
        let low_pass = fx.low_pass_keyframes.filter(|k| !k.is_empty()).map(|k| LowPassSweep::new(k, sample_rate));
        let delay = fx.delay.filter(|d| d.mix > 0.0).map(|d| DelayLine::new(d, sample_rate)).transpose()?;
        let reverb = fx.reverb.filter(|r| r.mix > 0.0).map(|r| ReverbDsp::new(r, sample_rate)).transpose()?;
        if fx.eq.is_empty() && fx.de_esser.is_none() && low_pass.is_none() && delay.is_none() && reverb.is_none() {
            return Ok(None);
        }
        let bands = fx.eq.as_slice().iter().map(|b| Biquad::band(b.kind, b.freq, b.gain_db, b.q, sample_rate)).collect::<Result<_>>()?;
        let de_esser = fx.de_esser.map(|d| -> Result<_> { Ok(DeEsser {
            band: Biquad::band_pass(d.freq, 1.0, sample_rate)?,
            amount: d.amount,
            k: 1.0 - (-1.0 / (0.005 * f64::from(sample_rate))).exp(),
            full: 0.0,
            sibilant: 0.0,
        }) }).transpose()?;
        Ok(Some(Dsp { bands, de_esser, low_pass, delay, reverb }))
    }

    fn has_tail(&self) -> bool {
        self.delay.is_some() || self.reverb.is_some()
    }

    fn run_tone(&mut self, [l, r]: [f32; 2], at: Time) -> [f32; 2] {
        let mut x = [f64::from(l), f64::from(r)];
        for band in &mut self.bands {
            x = band.run(x);
        }
        if let Some(de_esser) = &mut self.de_esser {
            x = de_esser.run(x);
        }
        if let Some(low_pass) = &mut self.low_pass {
            x = low_pass.run(x, at);
        }
        [x[0] as f32, x[1] as f32]
    }

    fn run_tail(&mut self, [l, r]: [f32; 2]) -> [f32; 2] {
        let mut x = [f64::from(l), f64::from(r)];
        if let Some(delay) = &mut self.delay {
            x = delay.run(x);
        }
        if let Some(reverb) = &mut self.reverb {
            x = reverb.run(x);
        }
        [x[0] as f32, x[1] as f32]
    }
}

fn volume_at(keys: &[Keyframe], at: Time) -> f32 {
    let Some(first) = keys.first() else { return 1.0 };
    if at <= first.time { return first.value / 100.0; }
    for pair in keys.windows(2) {
        if at <= pair[1].time {
            if pair[1].time == pair[0].time { return pair[1].value / 100.0; }
            let t = (at - pair[0].time).0 as f32 / (pair[1].time - pair[0].time).0 as f32;
            return (pair[0].value + (pair[1].value - pair[0].value) * t) / 100.0;
        }
    }
    keys.last().map_or(1.0, |key| key.value / 100.0)
}

/// Near-unity clock corrections need exact sample timing. At this rate the
/// change in pitch is inaudible, so interpolate instead of using `atempo`.
fn drift_step(rate: f32) -> f64 {
    if (rate - 1.0).abs() <= (crate::sync::MAX_DRIFT_PPM * 1e-6) as f32 + f32::EPSILON {
        f64::from(rate)
    } else {
        1.0
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let AudioBackend::Ffmpeg { child, stderr, reaped, .. } = &mut self.backend {
            if !*reaped {
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Some(h) = stderr.take() {
                let _ = h.join();
            }
        }
    }
}

/// Fade gain at frame `n` of the segment's envelope; overlapping fades multiply, as in the reference editor.
/// When `min_fade_out > 0`, enforces a short cosine out-ramp on hard cuts so reverb/delay tails do not click.
fn fade_with_min_out(n: u64, seg: &AudioSeg, min_fade_out: u64) -> f32 {
    let len = seg.fade_len;
    let mut g = 1.0;
    if seg.fade_in > 0 && n < seg.fade_in {
        g *= plastic_core::motion::ease(seg.fade_in_easing, n as f32 / seg.fade_in as f32);
    }
    let (fade_out, easing) = if seg.fade_out >= min_fade_out {
        (seg.fade_out, seg.fade_out_easing)
    } else {
        (min_fade_out, plastic_core::model::Easing::EaseInOut)
    };
    if fade_out > 0 && n + fade_out >= len {
        g *= plastic_core::motion::ease(easing, len.saturating_sub(n) as f32 / fade_out as f32);
    }
    g
}

fn stderr_text(input: &mut impl Read) -> String {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        match input.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&chunk[..n]);
                if bytes.len() > 64 * 1024 {
                    bytes.drain(..bytes.len() - 64 * 1024);
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    #[test]
    fn clock_drift_moves_a_late_pulse_for_both_rate_directions() {
        let dir = work_dir("clock-drift");
        let src = dir.join("pulse.wav");
        let sr = 8_000;
        let n = 160_000;
        let mut wav = WavWriter::create(&src, WavSpec {
            channels: 1, sample_rate: sr, bits_per_sample: 16, sample_format: SampleFormat::Int,
        }).unwrap();
        for i in 0..n + 2_000 {
            wav.write_sample(if i == n { 30_000_i16 } else { 0 }).unwrap();
        }
        wav.finalize().unwrap();
        for (rate, expected) in [(1.0001, 159_984), (0.9999, 160_016), (1.004, 159_363), (0.996, 160_643)] {
            let end = n + 1_000;
            let seg = AudioSeg {
                media: "pulse".into(), rate, src_start: 0, dst_start: 0, dst_end: end, gain: 1.0,
                fade_in: 0, fade_out: 0, fade_len: end, fade_offset: 0,
                fade_in_easing: Default::default(), fade_out_easing: Default::default(),
                speed: Default::default(), fx: Default::default(), clip_start: plastic_core::time::Time::ZERO
            };
            let mut mix = Mixer::new(vec![seg], Box::new(|_| Some(src.clone())), sr, 0);
            let mut max = (0, 0.0_f32);
            let mut chunk = [0.0; 522];
            while mix.position() < end {
                let start = mix.position();
                mix.fill(&mut chunk).unwrap();
                for (i, sample) in chunk.iter().step_by(2).enumerate() {
                    if *sample > max.1 { max = (start + i as u64, *sample); }
                }
            }
            assert_eq!(max.0, expected);
            assert!(max.1 > 0.45, "{max:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn work_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plastic-audio-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn source(dir: &Path) -> PathBuf {
        let src = dir.join("src.wav");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                "sine=frequency=440:sample_rate=48000:duration=3", "-ac", "2", "-c:a", "pcm_f32le",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(status.success());
        src
    }

    fn read_f32(path: &Path) -> Vec<f32> {
        hound::WavReader::open(path)
            .unwrap()
            .samples::<f32>()
            .map(|s| s.unwrap())
            .collect()
    }

    fn seg(src_start: u64, dst_start: u64, dst_end: u64, gain: f32, fade_in: u64, fade_out: u64) -> AudioSeg {
        AudioSeg {
            media: "s".into(),
            src_start,
            dst_start,
            dst_end,
            gain,
            fade_in,
            fade_out,
            fade_offset: 0,
            fade_len: dst_end - dst_start, fade_in_easing: Default::default(), fade_out_easing: Default::default(), rate: 1.0,
            speed: Default::default(), fx: Default::default(), clip_start: plastic_core::time::Time::ZERO }
    }

    fn mix(segs: &[AudioSeg], src: &Path, total: u64, out: &Path) -> Result<(Vec<f32>, MixStats)> {
        let lookup = |id: &str| (id == "s").then(|| src.to_path_buf());
        let stats = mix_to_wav(segs, &lookup, total, SR, out, &mut |_: u64| {}, &Cancel::new())?;
        Ok((read_f32(out), stats))
    }

    #[test]
    fn slow_rate_fills_the_entire_timeline_span() {
        let d = work_dir("slow-span");
        let src = source(&d);
        let mut segment = seg(0, 0, SR as u64 * 2, 1.0, 0, 0);
        segment.rate = 0.5;
        let (out, _) = mix(&[segment], &src, SR as u64 * 2, &d.join("mix.wav")).unwrap();
        let tail = &out[SR as usize * 3..SR as usize * 4];
        let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
        assert!(rms > 0.05, "slow audio tail was silenced: {rms}");
    }

    #[test]
    fn pan_and_volume_keys_change_public_mix_samples() {
        let d = work_dir("pan-volume-keys");
        let src = source(&d);
        let mut segment = seg(0, 0, SR as u64, 1.0, 0, 0);
        segment.fx.pan = -0.5;
        segment.fx.volume_keyframes = Some(plastic_core::fx::Keys::new(&[
            plastic_core::model::Keyframe { time: plastic_core::time::Time::ZERO, value: 100.0, ease: None },
            plastic_core::model::Keyframe { time: plastic_core::time::Time::from_secs_ms(1.0), value: 0.0, ease: None },
        ]).unwrap());
        let (out, _) = mix(&[segment], &src, SR as u64, &d.join("mixed.wav")).unwrap();
        let frame = 24_000usize;
        let source_samples = read_f32(&src);
        let expected = source_samples[frame * 2] * 0.5;
        assert!((out[frame * 2] - expected).abs() < 1e-6, "left sample: {} != {expected}", out[frame * 2]);
        assert!((out[frame * 2 + 1] - source_samples[frame * 2 + 1] * 0.25).abs() < 1e-6);
        std::fs::remove_dir_all(d).unwrap();
    }

    fn wav(dir: &Path, name: &str, expr: &str, secs: f64) -> PathBuf {
        let path = dir.join(name);
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("aevalsrc={expr}:s=48000:d={secs}"))
            .args(["-ac", "2", "-c:a", "pcm_f32le"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        path
    }

    fn rms(samples: &[f32], channel: usize, from: f64, to: f64) -> f64 {
        let (a, b) = ((from * SR as f64) as usize, (to * SR as f64) as usize);
        ((a..b).map(|i| f64::from(samples[i * 2 + channel]).powi(2)).sum::<f64>() / (b - a) as f64).sqrt()
    }

    #[test]
    fn review_ducking_hears_either_channel_without_phase_cancellation() -> Result<()> {
        let dir = work_dir("duck-stereo");
        let voice = wav(&dir, "voice.wav", "0.25|-0.25", 0.1);
        let music = wav(&dir, "music.wav", "0.125|0.125", 0.1);
        let a = seg(0, 0, 4_800, 1.0, 0, 0);
        let mut b = a.clone();
        b.media = "music".into();
        b.fx.duck = Some(Duck { amount_db: -6.020599913279624, threshold_db: -20., attack: 0., release: 0. });
        let mut mixer = Mixer::new(vec![a, b], Box::new(|id| Some(if id == "music" { music.clone() } else { voice.clone() })), SR, 0);
        let mut samples = [0.0; 9_600];
        mixer.fill(&mut samples)?;
        assert_eq!(&samples[9_598..], &[0.3125, -0.1875]);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn review_extreme_eq_cannot_publish_nonfinite_pcm() -> Result<()> {
        use plastic_core::fx::{Band, Capped};
        let dir = work_dir("unstable-eq");
        let src = wav(&dir, "src.wav", "0.25|0.25", 0.1);
        let out = dir.join("mix.wav");
        std::fs::write(&out, b"previous output")?;
        for (freq, gain_db, q) in [(1_000., 1e308, 0.7), (1e-100, 4., 10.), (1_000., 2_000., 0.7)] {
            let mut s = seg(0, 0, 4_800, 1.0, 0, 0);
            s.fx.eq = Capped::new(&[Band { kind: BandKind::Peak, freq, gain_db, q }])?;
            assert!(mix_to_wav(&[s], &|_| Some(src.clone()), 4_800, 8_000, &out, &mut |_| {}, &Cancel::new()).is_err());
            assert_eq!(std::fs::read(&out)?, b"previous output");
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn gain_db(wet: &[f32], dry: &[f32], channel: usize, from: f64, to: f64) -> f64 {
        20.0 * (rms(wet, channel, from, to) / rms(dry, channel, from, to)).log10()
    }

    #[test]
    fn eq_peak_boosts_and_high_pass_cuts_a_one_kilohertz_tone() {
        use plastic_core::fx::{Band, Capped};
        let d = work_dir("eq");
        let src = wav(&d, "tone.wav", "0.25*sin(2*PI*1000*t)", 1.0);
        let dry = read_f32(&src);
        let with_band = |kind, freq, gain_db| {
            let mut segment = seg(0, 0, SR as u64, 1.0, 0, 0);
            segment.fx.eq = Capped::new(&[Band { kind, freq, gain_db, q: std::f64::consts::FRAC_1_SQRT_2 }]).unwrap();
            segment
        };
        let (peak, _) = mix(&[with_band(BandKind::Peak, 1000.0, 6.0)], &src, SR as u64, &d.join("peak.wav")).unwrap();
        let boost = gain_db(&peak, &dry, 0, 0.25, 0.75);
        assert!((boost - 6.0).abs() < 0.3, "peak boost {boost} dB");
        let (cut, _) = mix(&[with_band(BandKind::HighPass, 2000.0, 0.0)], &src, SR as u64, &d.join("high-pass.wav")).unwrap();
        let drop = gain_db(&cut, &dry, 1, 0.25, 0.75);
        assert!(drop < -10.0, "high-pass left {drop} dB");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn de_esser_cuts_a_sibilant_burst_and_keeps_a_low_tone() {
        let d = work_dir("de-ess");
        let src = wav(&d, "speech.wav", "if(lt(t\\,0.5)\\,0.3*sin(2*PI*500*t)\\,0.3*sin(2*PI*7000*t))", 1.0);
        let dry = read_f32(&src);
        let mut segment = seg(0, 0, SR as u64, 1.0, 0, 0);
        segment.fx.de_esser = Some(plastic_core::fx::DeEss { amount: 0.5, freq: 6500.0 });
        let (out, _) = mix(&[segment], &src, SR as u64, &d.join("mix.wav")).unwrap();
        let tone = gain_db(&out, &dry, 0, 0.1, 0.45);
        let burst = gain_db(&out, &dry, 0, 0.6, 0.95);
        assert!(tone.abs() < 0.2, "500 Hz tone moved {tone} dB");
        assert!(burst <= -3.0, "7 kHz burst dropped only {burst} dB");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn duck_gains_that_start_apart_agree_after_the_seek_warm_up() {
        // Slowest legal duck under speech that starts and stops every second: the gain never settles.
        let duck = Duck { amount_db: -12.0, threshold_db: -35.0, attack: 2.0, release: 2.0 };
        let ducker = Ducker::new(duck, SR);
        let (mut continuous, mut resumed) = (ducker.floor, 1.0);
        let mut bed = seg(0, 0, 2, 1.0, 0, 0);
        bed.fx.duck = Some(duck);
        for frame in 0..warmup(&[bed], 1, SR) {
            let speech = if frame / u64::from(SR) % 2 == 0 { 1.0 } else { 0.0 };
            continuous = ducker.next(continuous, speech);
            resumed = ducker.next(resumed, speech);
        }
        assert!((continuous - resumed).abs() < 1e-5, "{continuous} != {resumed}");
    }

    #[test]
    fn music_ducks_under_speech_and_a_seek_matches_the_continuous_mix() {
        let d = work_dir("duck");
        let voice = wav(&d, "voice.wav", "if(gte(t\\,1)*lt(t\\,2)\\,0.3*sin(2*PI*300*t)\\,0)", 3.0);
        let music = wav(&d, "music.wav", "0.25*sin(2*PI*440*t)", 3.0);
        let dry = read_f32(&music);
        let total = SR as u64 * 3;
        let mut speech = seg(0, 0, total, 1.0, 0, 0);
        speech.media = "voice".into();
        speech.fx.pan = -1.0;
        let mut bed = seg(0, 0, total, 1.0, 0, 0);
        bed.media = "music".into();
        bed.fx.pan = 1.0;
        bed.fx.duck = Some(Duck { amount_db: -12.0, threshold_db: -35.0, attack: 0.15, release: 0.4 });
        let segments = vec![speech, bed];
        let lookup = |id: &str| match id { "voice" => Some(voice.clone()), "music" => Some(music.clone()), _ => None };
        let out_path = d.join("mix.wav");
        mix_to_wav(&segments, &lookup, total, SR, &out_path, &mut |_| {}, &Cancel::new()).unwrap();
        let out = read_f32(&out_path);
        let ducked = gain_db(&out, &dry, 1, 1.3, 1.7);
        assert!((ducked + 12.0).abs() < 0.5, "music under speech at {ducked} dB");
        let before = (SR as f64 * 0.7) as usize;
        for i in 0..before {
            assert_eq!(out[i * 2 + 1].to_bits(), dry[i * 2 + 1].to_bits(), "music before speech, frame {i}");
        }
        let seek = SR as u64 * 22 / 10;
        let mut mixer = Mixer::new(segments, Box::new(lookup), SR, seek);
        let mut resumed = vec![0f32; 2 * 14_400];
        mixer.fill(&mut resumed).unwrap();
        assert_eq!(mixer.position(), seek + 14_400);
        for (i, sample) in resumed.iter().enumerate() {
            let continuous = out[seek as usize * 2 + i];
            assert!((sample - continuous).abs() < 1e-5, "seek sample {i}: {sample} != {continuous}");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn eq_after_a_seek_matches_the_continuous_mix() {
        use plastic_core::fx::{Band, Capped};
        let d = work_dir("eq-seek");
        let src = source(&d);
        let mut segment = seg(0, 0, SR as u64 * 2, 1.0, 0, 0);
        segment.fx.eq = Capped::new(&[Band { kind: BandKind::LowShelf, freq: 200.0, gain_db: 4.0, q: 0.7 }, Band { kind: BandKind::HighPass, freq: 300.0, gain_db: 0.0, q: 2.0 }]).unwrap();
        let (out, _) = mix(std::slice::from_ref(&segment), &src, SR as u64 * 2, &d.join("mix.wav")).unwrap();
        let lookup = |_: &str| Some(src.clone());
        let mut mixer = Mixer::new(vec![segment], Box::new(lookup), SR, 60_000);
        let mut resumed = vec![0f32; 2 * 4_800];
        mixer.fill(&mut resumed).unwrap();
        for (i, sample) in resumed.iter().enumerate() {
            assert!((sample - out[120_000 + i]).abs() < 1e-6, "seek sample {i}: {sample} != {}", out[120_000 + i]);
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    fn timeline(speed: plastic_core::model::Speed, media: &Path) -> plastic_core::model::Project {
        timeline_with(speed, plastic_core::model::Gain::UNITY, media)
    }

    fn timeline_with(speed: plastic_core::model::Speed, gain: plastic_core::model::Gain, media: &Path) -> plastic_core::model::Project {
        use plastic_core::model::*;
        let item = Item {
            id: "a".into(), name: "a".into(), start: Time::ZERO, end: Time::from_millis(2000),
            content: Content::Audio { media: "m".into(), src_in: Time::ZERO, gain, speed },
            unsupported: Default::default(), hidden: Default::default(), z_index: Default::default(),
        };
        Project {
            id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: SR },
            media: [("m".to_string(), Media { name: "m.wav".into(), path: media.to_path_buf(), kind: MediaKind::Audio { duration: Time::from_millis(3000) } })].into(),
            tracks: vec![Track {
                id: "t".into(), name: "t".into(), kind: TrackKind::Audio, visible: true, muted: false, items: vec![item],
                unsupported: Default::default(), locked: Default::default(), solo: Default::default(),
            }],
            provenance: None, markers: Default::default(),
        }
    }

    fn mix_timeline(project: &plastic_core::model::Project, media: &Path, out: &Path) -> Vec<f32> {
        let segments = plastic_core::plan::audio_segments(project);
        let lookup = |_: &str| Some(media.to_path_buf());
        mix_to_wav(&segments, &lookup, SR as u64 * 2, SR, out, &mut |_| {}, &Cancel::new()).unwrap();
        read_f32(out)
    }

    #[test]
    fn volume_keys_replace_the_clip_volume() {
        use plastic_core::model::{Gain, Keyframe};
        let d = work_dir("volume-replace");
        let tone = source(&d);
        let dry = read_f32(&tone);
        let mut gain = Gain { volume: 0, ..Gain::UNITY };
        gain.fx.volume_keyframes = Some(plastic_core::fx::Keys::new(&[
            Keyframe { time: Time::ZERO, value: 100.0, ease: None },
            Keyframe { time: Time::from_millis(1000), value: 0.0, ease: None },
        ]).unwrap());
        let out = mix_timeline(&timeline_with(Default::default(), gain, &tone), &tone, &d.join("mix.wav"));
        let frame = 24_000 + 27;
        let ratio = out[frame * 2] / dry[frame * 2];
        assert!((ratio - 0.5).abs() < 0.005, "volume at 0.5 s is x{ratio}");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn speed_ramp_plays_varispeed_and_freeze_and_reverse_are_silent() {
        use plastic_core::model::{Keyframe, Speed};
        let d = work_dir("ramp");
        let click = wav(&d, "click.wav", "if(eq(n\\,72000)\\,0.9\\,0)", 3.0);
        let keys = plastic_core::fx::Keys::new(&[
            Keyframe { time: Time::ZERO, value: 1.0, ease: None },
            Keyframe { time: Time::from_millis(1000), value: 2.0, ease: None },
        ]).unwrap();
        let mut ramp = Speed { ramp: Some(keys), ..Speed::default() };
        ramp.settle(Time::ZERO, Time::from_millis(2000));
        let out = mix_timeline(&timeline(ramp, &click), &click, &d.join("ramp.wav"));
        let loudest = (0..out.len() / 2).max_by(|&a, &b| out[a * 2].abs().total_cmp(&out[b * 2].abs())).unwrap();
        assert!(loudest.abs_diff(48_000) <= 2, "click landed at output frame {loudest}");
        assert!(out[loudest * 2] > 0.3, "click level {}", out[loudest * 2]);

        let tone = source(&d);
        let hold = Time::from_millis(500);
        let frozen = plastic_core::fx::freeze(&Speed::default(), hold, hold, Time::from_millis(2000)).unwrap();
        let out = mix_timeline(&timeline(frozen, &tone), &tone, &d.join("freeze.wav"));
        assert!(rms(&out, 0, 0.1, 0.45) > 0.05, "tone before the freeze");
        assert!(out[24_001 * 2..47_999 * 2].iter().all(|&x| x == 0.0), "freeze must be silent");
        assert!(rms(&out, 0, 1.05, 1.5) > 0.05, "tone after the freeze");

        let reversed = timeline(Speed { reverse: true, ..Speed::default() }, &tone);
        assert!(plastic_core::plan::audio_segments(&reversed).is_empty());
        let out = mix_timeline(&reversed, &tone, &d.join("reverse.wav"));
        assert!(out.iter().all(|&x| x == 0.0), "reverse must be silent");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn mixer_seek_scales_the_source_offset() {
        let d = work_dir("rate-seek");
        let src = d.join("source.wav");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
                "aevalsrc=if(lt(t\\,1.5)\\,0\\,0.25):s=48000:d=4", "-c:a", "pcm_f32le"])
            .arg(&src).status().unwrap();
        assert!(status.success());
        let mut segment = seg(0, 0, SR as u64 * 2, 1.0, 0, 0);
        segment.rate = 2.0;
        let mut mixer = Mixer::new(vec![segment], Box::new(|_| Some(src.clone())), SR, SR as u64);
        let mut out = vec![0.0; 4_800];
        mixer.fill(&mut out).unwrap();
        assert!(out.iter().all(|x| *x > 0.2), "seek should start at source second 2");
    }

    #[test]
    fn rate_above_one_hundred_is_supported() {
        let d = work_dir("fast-rate");
        let src = source(&d);
        let mut segment = seg(0, 0, 100, 1.0, 0, 0);
        segment.rate = 128.0;
        let (out, stats) = mix(&[segment], &src, 100, &d.join("mix.wav")).unwrap();
        assert_eq!(out.len(), 200);
        assert_eq!(stats.samples, 100);
        assert!(stats.peak > 0.05, "high-rate audio was silenced: {stats:?}");
    }

    #[test]
    fn rate_two_plays_twice_as_much_source() {
        let d = work_dir("rate");
        let src = d.join("beep.wav");
        let ok = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=0.8", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=0.4"])
            .args(["-filter_complex", "[1]aformat=channel_layouts=stereo[b];[0][b]concat=n=2:v=0:a=1", "-c:a", "pcm_f32le"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());
        let mut seg = seg(0, 0, 48_000, 1.0, 0, 0);
        seg.rate = 2.0;
        let (out, _) = mix(&[seg], &src, 48_000, &d.join("rate.wav")).unwrap();
        let rms = |a: usize, b: usize| (out[a * 2..b * 2].iter().map(|x| x * x).sum::<f32>() / ((b - a) * 2) as f32).sqrt();
        // The beep starts 0.8 s into the source, so at 2x it is heard from 0.4 s.
        assert!(rms(4_800, 14_400) < 0.01, "silence before the beep");
        assert!(rms(21_600, 28_800) > 0.05, "beep at 0.45-0.6 s");
    }

    #[test]
    fn cuts_are_sample_exact() {
        let d = work_dir("cuts");
        let src = source(&d);
        let src_s = read_f32(&src);
        let segs = vec![seg(0, 0, 48000, 1.0, 0, 0), seg(96000, 48000, 96000, 1.0, 0, 0)];
        let (out, _) = mix(&segs, &src, 120000, &d.join("cuts.wav")).unwrap();

        assert_eq!(out.len() / 2, 120000);
        for i in 0..96000 {
            assert_eq!(out[i].to_bits(), src_s[i].to_bits(), "sample {i}");
        }
        for i in 0..96000 {
            assert_eq!(out[96000 + i].to_bits(), src_s[192000 + i].to_bits(), "sample {}", 96000 + i);
        }
        assert!(out[192000..240000].iter().all(|&x| x == 0.0));
    }

    #[test]
    fn mixer_starts_mid_timeline() {
        let d = work_dir("seek");
        let src = source(&d);
        let src_s = read_f32(&src);
        let segs = vec![seg(0, 0, 48000, 1.0, 0, 0), seg(96000, 48000, 96000, 1.0, 0, 0)];
        let lookup = |_: &str| Some(src.clone());
        let mut mixer = Mixer::new(segs, Box::new(lookup), SR, 40000);
        let mut out = vec![0f32; 2 * 16000];
        mixer.fill(&mut out).unwrap();
        assert_eq!(mixer.position(), 56000);
        for i in 0..8000 {
            assert_eq!(out[2 * i].to_bits(), src_s[2 * (40000 + i)].to_bits(), "frame {i}");
        }
        for i in 0..8000 {
            assert_eq!(out[2 * (8000 + i)].to_bits(), src_s[2 * (96000 + i)].to_bits(), "frame {}", 8000 + i);
        }
    }

    #[test]
    fn cancelled_mix_stops_and_leaves_no_file() {
        let d = work_dir("cancel");
        let src = source(&d);
        let cancel = Cancel::new();
        cancel.cancel();
        let out = d.join("cancelled.wav");
        let err = mix_to_wav(&[seg(0, 0, 48000, 1.0, 0, 0)], &|_| Some(src.clone()), 48000, SR, &out, &mut |_| {}, &cancel).unwrap_err();
        assert!(crate::cancel::is_cancelled(&err));
        assert!(!out.exists());
        assert_eq!(std::fs::read_dir(&d).unwrap().filter(|e| e.as_ref().unwrap().path().to_string_lossy().contains("cancelled")).count(), 0);
    }

    #[test]
    fn gain_and_overlap_sum() {
        let d = work_dir("gain");
        let src = source(&d);
        let src_s = read_f32(&src);
        let segs = vec![seg(0, 0, 4800, 0.5, 0, 0), seg(0, 0, 4800, 0.25, 0, 0)];
        let (out, stats) = mix(&segs, &src, 4800, &d.join("gain.wav")).unwrap();

        for i in 0..9600 {
            assert!((out[i] - src_s[i] * 0.75).abs() < 1e-6, "sample {i}");
        }
        assert_eq!(stats.over_unity, 0);
    }

    #[test]
    fn fade_in_ramps() {
        let d = work_dir("fade");
        let src = source(&d);
        let src_s = read_f32(&src);
        let segs = vec![seg(0, 0, 4800, 1.0, 4800, 0)];
        let (out, _) = mix(&segs, &src, 4800, &d.join("fade.wav")).unwrap();

        assert_eq!(out[0], 0.0);
        assert_eq!(out[1], 0.0);
        assert!((out[4800] - src_s[4800] * 0.5).abs() < 1e-6);
        assert!((out[4801] - src_s[4801] * 0.5).abs() < 1e-6);
    }

    #[test]
    fn missing_media_errors() {
        let d = work_dir("missing");
        let out = d.join("missing.wav");
        let segs = vec![seg(0, 0, 4800, 1.0, 0, 0)];
        let none = |_: &str| -> Option<PathBuf> { None };
        let res = mix_to_wav(&segs, &none, 4800, SR, &out, &mut |_: u64| {}, &Cancel::new());
        assert!(res.is_err());
    }

    #[test]
    fn segments_past_end_are_cut() {
        let d = work_dir("past-end");
        let src = source(&d);
        let segs = vec![seg(0, 0, 4800, 1.0, 0, 0)];
        let (out, _) = mix(&segs, &src, 1000, &d.join("past.wav")).unwrap();
        assert_eq!(out.len() / 2, 1000);
    }

    #[test]
    fn mono_is_duplicated_without_attenuation_and_source_eof_is_zero_padded() {
        let d = work_dir("mono-padding");
        let src = d.join("mono.wav");
        let mut writer = WavWriter::create(&src, WavSpec {
            channels: 1, sample_rate: SR, bits_per_sample: 32, sample_format: SampleFormat::Float,
        }).unwrap();
        for _ in 0..100 { writer.write_sample(0.25f32).unwrap(); }
        writer.finalize().unwrap();
        let (out, _) = mix(&[seg(0, 0, 6000, 1.0, 0, 0)], &src, 6000, &d.join("mix.wav")).unwrap();
        assert_eq!(&out[..200], &[0.25; 200]);
        assert!(out[200..].iter().all(|&sample| sample == 0.0));
    }

    #[test]
    fn failed_mix_preserves_output_and_removes_temporary_file() {
        let d = work_dir("cleanup");
        let out = d.join("mix.wav");
        std::fs::write(&out, b"previous output").unwrap();
        let result = mix_to_wav(&[seg(0, 0, 100, 1.0, 0, 0)], &|_| None, 100, SR, &out, &mut |_| {}, &Cancel::new());
        assert!(result.is_err());
        assert_eq!(std::fs::read(&out).unwrap(), b"previous output");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    }

    #[test]
    fn decoder_stderr_retains_only_a_bounded_tail() {
        let mut bytes = vec![b'x'; 2 * 1024 * 1024];
        bytes.extend_from_slice(b"last diagnostic");
        let text = stderr_text(&mut bytes.as_slice());
        assert!(text.len() <= 64 * 1024);
        assert!(text.ends_with("last diagnostic"));
    }

    #[test]
    fn simultaneous_mixes_use_independent_temporary_outputs() {
        let d = work_dir("concurrent");
        let src = source(&d);
        let out = d.join("mix.wav");
        let gate = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..2).map(|_| {
                scope.spawn(|| mix_to_wav(&[seg(0, 0, 100, 1.0, 0, 0)], &|_| Some(src.clone()), 100, SR, &out, &mut |_| { gate.wait(); }, &Cancel::new()))
            }).collect();
            for handle in handles { handle.join().unwrap().unwrap(); }
        });
        assert_eq!(read_f32(&out).len(), 200);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
    }

    #[test]
    fn native_wav_reader_matches_ffmpeg_across_pcm_formats() -> Result<()> {
        let d = work_dir("native-wav");
        for (name, args) in [
            ("s16-stereo.wav", &["-ac", "2", "-c:a", "pcm_s16le"][..]),
            ("s24-stereo.wav", &["-ac", "2", "-c:a", "pcm_s24le"][..]),
            ("f32-mono.wav", &["-ac", "1", "-c:a", "pcm_f32le"][..]),
        ] {
            let src = d.join(name);
            let status = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1"])
                .args(args)
                .arg(&src)
                .status()?;
            assert!(status.success(), "{name}");

            let mut wav = WavStream::try_open(&src, 4800, 9600, SR)?.expect("native WAV opened");
            let mut got_bytes = vec![0u8; 9600 * 8];
            let n = wav.read_stereo_f32_bytes(&mut got_bytes)?;
            assert_eq!(n, 9600 * 8);

            let mut ref_cmd = Command::new("ffmpeg");
            ref_cmd.args(["-nostdin", "-v", "error", "-ss", "0.1", "-i"]).arg(&src);
            if name.contains("mono") {
                ref_cmd.args(["-af", "pan=stereo|c0=c0|c1=c0"]);
            }
            let ref_out = ref_cmd
                .args(["-ac", "2", "-ar", "48000", "-t", "0.2", "-f", "f32le", "pipe:1"])
                .output()?;
            assert!(ref_out.status.success());
            let mut max_diff = 0.0_f32;
            for (a, b) in got_bytes.chunks_exact(4).zip(ref_out.stdout.chunks_exact(4)) {
                let fa = f32::from_le_bytes(a.try_into().unwrap());
                let fb = f32::from_le_bytes(b.try_into().unwrap());
                max_diff = max_diff.max((fa - fb).abs());
            }
            assert!(max_diff < 1e-4, "{name}: max_diff={max_diff}");
        }
        std::fs::remove_dir_all(&d)?;
        Ok(())
    }

    #[test]
    fn mix_and_master_to_aac_hits_target_lufs_and_true_peak_ceiling() -> Result<()> {
        let d = work_dir("master-aac");
        let src = d.join("tone24.wav");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=1000:sample_rate=48000:duration=4",
                "-af", "volume=-20dB", "-ac", "2", "-c:a", "pcm_s24le",
            ])
            .arg(&src)
            .status()?;
        assert!(status.success());

        let segments = vec![seg(0, 0, u64::from(SR) * 4, 1.0, 0, 0)];
        let m4a = d.join("master.m4a");
        let mastered = mix_and_master_to_aac(
            &segments,
            &|id| (id == "s").then(|| src.clone()),
            0..u64::from(SR) * 4,
            SR,
            Some(-14.0),
            Some(-1.5),
            &m4a,
            &Cancel::new(),
        )?;
        assert!(m4a.is_file());
        let verified = crate::loudness::loudness(&m4a, None)?;
        assert!(
            (verified.integrated_lufs - (-14.0)).abs() <= 0.3,
            "verified LUFS {} (reported {})",
            verified.integrated_lufs,
            mastered.lufs
        );
        assert!(
            verified.true_peak_dbtp <= -1.5,
            "verified true peak {} exceeded -1.5 dBTP",
            verified.true_peak_dbtp
        );
        std::fs::remove_dir_all(&d)?;
        Ok(())
    }

    #[test]
    fn reverb_tail_rings_past_out_point_without_clicking_at_the_cut() -> Result<()> {
        let d = work_dir("reverb-tail");
        let src = wav(&d, "tone.wav", "0.4*sin(2*PI*440*t)", 1.0);
        let mut s = seg(0, 0, u64::from(SR), 1.0, 0, 0);
        s.fx.reverb = Some(Reverb { mix: 0.45, decay: 1.4, pre_delay: 0.02 });
        let (out, _) = mix(&[s], &src, u64::from(SR) * 3, &d.join("reverb.wav"))?;
        let early_tail = rms(&out, 0, 1.1, 1.5);
        let late_tail = rms(&out, 0, 1.9, 2.3);
        let silence = rms(&out, 0, 2.85, 3.0);
        assert!(early_tail > 0.015, "reverb tail too quiet after out-point: {early_tail}");
        assert!(early_tail > late_tail * 2.0, "reverb tail did not decay: early={early_tail} late={late_tail}");
        assert!(silence < 1e-4, "reverb tail did not finish cleanly: {silence}");
        // Hard cut at 1.0 s (frame 48_000) must not produce a large step discontinuity.
        let cut = SR as usize;
        let max_step = (cut - 16..cut + 16)
            .map(|i| (out[i * 2] - out[(i - 1) * 2]).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_step < 0.05, "click detected at cut: max sample step {max_step}");
        std::fs::remove_dir_all(&d)?;
        Ok(())
    }

    #[test]
    fn delay_echoes_ring_past_out_point() -> Result<()> {
        let d = work_dir("delay-tail");
        let src = wav(&d, "hit.wav", "if(lt(t\\,0.05)\\,0.5*sin(2*PI*600*t)\\,0)", 0.2);
        let mut s = seg(0, 0, u64::from(SR) / 5, 1.0, 0, 0);
        s.fx.delay = Some(Delay { time: 0.25, feedback: 0.5, mix: 0.5 });
        let (out, _) = mix(&[s], &src, u64::from(SR) * 3 / 2, &d.join("delay.wav"))?;
        let echo1 = rms(&out, 0, 0.25, 0.30);
        let echo2 = rms(&out, 0, 0.50, 0.55);
        let echo3 = rms(&out, 0, 0.75, 0.80);
        assert!(echo1 > 0.05, "first echo missing after out-point: {echo1}");
        assert!((echo2 / echo1 - 0.5).abs() < 0.08, "second echo ratio: {}", echo2 / echo1);
        assert!((echo3 / echo2 - 0.5).abs() < 0.08, "third echo ratio: {}", echo3 / echo2);
        std::fs::remove_dir_all(&d)?;
        Ok(())
    }

    #[test]
    fn low_pass_sweep_opens_high_frequency_energy_on_log_curve() -> Result<()> {
        let d = work_dir("low-pass-sweep");
        let low = wav(&d, "low.wav", "0.3*sin(2*PI*200*t)", 2.0);
        let high = wav(&d, "high.wav", "0.3*sin(2*PI*5000*t)", 2.0);
        let sweep = Keys::new(&[
            Keyframe { time: Time::ZERO, value: 300.0, ease: None },
            Keyframe { time: Time::from_millis(2000), value: 18_000.0, ease: None },
        ])?;
        let mut seg_high = seg(0, 0, u64::from(SR) * 2, 1.0, 0, 0);
        seg_high.fx.low_pass_keyframes = Some(sweep);
        let mut seg_low = seg_high.clone();
        seg_low.media = "low".into();
        let (out_high, _) = mix(&[seg_high], &high, u64::from(SR) * 2, &d.join("high-sweep.wav"))?;
        let dry_high = read_f32(&high);
        let early_high_db = gain_db(&out_high, &dry_high, 0, 0.1, 0.3);
        let mid_high_db = gain_db(&out_high, &dry_high, 0, 0.9, 1.1);
        let late_high_db = gain_db(&out_high, &dry_high, 0, 1.7, 1.9);
        assert!(early_high_db < -25.0, "5 kHz should start muffled: {early_high_db} dB");
        assert!(mid_high_db > early_high_db + 12.0, "5 kHz should rise mid-sweep: early={early_high_db} mid={mid_high_db}");
        assert!(late_high_db > -2.0, "5 kHz should open at end of sweep: {late_high_db} dB");

        let lookup_low = |_: &str| Some(low.clone());
        let low_out_path = d.join("low-sweep.wav");
        mix_to_wav(&[seg_low], &lookup_low, u64::from(SR) * 2, SR, &low_out_path, &mut |_| {}, &Cancel::new())?;
        let out_low = read_f32(&low_out_path);
        let dry_low = read_f32(&low);
        let early_low_db = gain_db(&out_low, &dry_low, 0, 0.1, 0.3);
        assert!(early_low_db > -2.0, "200 Hz bass should pass while muffled: {early_low_db} dB");
        std::fs::remove_dir_all(&d)?;
        Ok(())
    }

    #[test]
    fn audio_tails_and_sweep_are_deterministic_across_split_ranges_and_block_sizes() -> Result<()> {
        let d = work_dir("tails-determinism");
        let src = wav(&d, "complex.wav", "0.25*sin(2*PI*300*t)+0.25*sin(2*PI*4500*t)", 1.5);
        let total = u64::from(SR) * 3;
        let split = u64::from(SR) + 17_777; // arbitrary non-chunk-aligned boundary inside the clip/tail
        let mut s = seg(0, 0, u64::from(SR) * 3 / 2, 1.0, 0, 0);
        s.fx.reverb = Some(Reverb { mix: 0.35, decay: 1.2, pre_delay: 0.015 });
        s.fx.delay = Some(Delay { time: 0.2, feedback: 0.35, mix: 0.25 });
        s.fx.low_pass_keyframes = Some(Keys::new(&[
            Keyframe { time: Time::ZERO, value: 400.0, ease: None },
            Keyframe { time: Time::from_millis(1500), value: 16_000.0, ease: None },
        ])?);
        let lookup = |_: &str| Some(src.clone());

        // 1. One-piece vs two-piece mix_range_to_wav must be bit-for-bit identical.
        let whole_path = d.join("whole.wav");
        let part_a_path = d.join("part-a.wav");
        let part_b_path = d.join("part-b.wav");
        mix_range_to_wav(std::slice::from_ref(&s), &lookup, 0..total, SR, &whole_path, &mut |_| {}, &Cancel::new())?;
        mix_range_to_wav(std::slice::from_ref(&s), &lookup, 0..split, SR, &part_a_path, &mut |_| {}, &Cancel::new())?;
        mix_range_to_wav(std::slice::from_ref(&s), &lookup, split..total, SR, &part_b_path, &mut |_| {}, &Cancel::new())?;
        let whole = read_f32(&whole_path);
        let mut stitched = read_f32(&part_a_path);
        stitched.extend(read_f32(&part_b_path));
        assert_eq!(whole.len(), stitched.len());
        for (i, (a, b)) in whole.iter().zip(&stitched).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "split range mismatch at sample {i}: {a} != {b}");
        }

        // 2. Irregular Mixer::fill block sizes must be bit-for-bit identical to one-piece render.
        let mut mixer = Mixer::new(vec![s.clone()], Box::new(lookup), SR, 0);
        let mut irregular = vec![0.0_f32; whole.len()];
        let mut pos = 0usize;
        let sizes = [137usize, 511, 2048, 73, 4096];
        let mut si = 0usize;
        while pos < total as usize {
            let take = sizes[si % sizes.len()].min(total as usize - pos);
            mixer.fill(&mut irregular[pos * 2..(pos + take) * 2])?;
            pos += take;
            si += 1;
        }
        for (i, (a, b)) in whole.iter().zip(&irregular).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "block-size mismatch at sample {i}: {a} != {b}");
        }

        // 3. Mid-timeline seek (inside the tail after out-point) must match continuous render.
        let seek = u64::from(SR) * 18 / 10; // 1.8 s, inside tail after 1.5 s out-point
        let mut seek_mixer = Mixer::new(vec![s], Box::new(lookup), SR, seek);
        let mut resumed = vec![0.0_f32; 2 * 9_600];
        seek_mixer.fill(&mut resumed)?;
        assert!(rms(&resumed, 0, 0.0, 0.2) > 0.005, "seek landed in silence instead of tail");
        for (i, sample) in resumed.iter().enumerate() {
            let continuous = whole[seek as usize * 2 + i];
            assert!((sample - continuous).abs() < 1e-4, "seek mismatch at {i}: {sample} != {continuous}");
        }

        std::fs::remove_dir_all(&d)?;
        Ok(())
    }

    #[test]
    fn tail_reader_releases_buffers_after_dry_end_and_far_seek_skips_unrelated_tail_warmup() -> Result<()> {
        let d = work_dir("tail-resources");
        let src = wav(&d, "hit.wav", "0.4*sin(2*PI*440*t)", 0.5);
        let mut hit = seg(0, 0, u64::from(SR) / 2, 1.0, 0, 0);
        hit.fx.reverb = Some(Reverb { mix: 0.4, decay: 6.0, pre_delay: 0.0 });
        let late = seg(0, u64::from(SR) * 20, u64::from(SR) * 25, 1.0, 0, 0);

        // Once the dry part [0, 0.5s) finishes, the reader stays alive for the tail
        // but must not keep source read buffers or open decoders around.
        let mut mixer = Mixer::new(vec![hit.clone()], Box::new({ let src = src.clone(); move |_| Some(src.clone()) }), SR, 0);
        let mut chunk = vec![0.0_f32; SR as usize * 2]; // 1.0 s -> past 0.5 s dry end, still in tail
        mixer.fill(&mut chunk)?;
        assert_eq!(mixer.readers.len(), 1, "tail reader should still be ringing");
        assert!(mixer.readers[0].buf.capacity() == 0, "reader kept source buffer during tail: {}", mixer.readers[0].buf.capacity());

        // Seeking far past the reverb clip's tail (at 22s, tail ended by 10.5s) must not
        // warm up 10+ seconds of unrelated audio.
        let far_mixer = Mixer::new(vec![hit, late], Box::new(move |_| Some(src.clone())), SR, u64::from(SR) * 22);
        assert_eq!(far_mixer.warm, 0, "unrelated earlier reverb forced {} warmup samples", far_mixer.warm);

        std::fs::remove_dir_all(&d)?;
        Ok(())
    }
}

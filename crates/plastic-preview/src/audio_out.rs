use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use plastic_core::model::Project;
use plastic_core::plan::{audio_segments_with_solo, frame_count};
use plastic_core::preview_rate::PreviewRate;
use plastic_core::time::Time;
use std::ops::AddAssign;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

#[path = "native_pitch.rs"]
mod native_pitch;
#[path = "native_audio.rs"]
mod native_audio;

const CHUNK_FRAMES: usize = 1_024;
const SCHEDULE_GAP_TOLERANCE_NS: u128 = 1_000_000;
static ACTIVE_EDITOR: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioOutputHealth {
    pub device_errors: u64,
    pub relay_starvations: u64,
    pub schedule_gaps: u64,
    pub shared_overloads: u64,
    pub picture_gate_holds: u64,
}

impl AddAssign for AudioOutputHealth {
    fn add_assign(&mut self, other: Self) {
        self.device_errors += other.device_errors;
        self.relay_starvations += other.relay_starvations;
        self.schedule_gaps += other.schedule_gaps;
        self.shared_overloads += other.shared_overloads;
        self.picture_gate_holds += other.picture_gate_holds;
    }
}

#[derive(Default)]
struct AtomicAudioOutputHealth {
    device_errors: AtomicU64,
    relay_starvations: AtomicU64,
    schedule_gaps: AtomicU64,
    shared_overloads: AtomicU64,
    picture_gate_holds: AtomicU64,
}

impl AtomicAudioOutputHealth {
    fn snapshot(&self) -> AudioOutputHealth {
        AudioOutputHealth {
            device_errors: self.device_errors.load(Ordering::Relaxed),
            relay_starvations: self.relay_starvations.load(Ordering::Relaxed),
            schedule_gaps: self.schedule_gaps.load(Ordering::Relaxed),
            shared_overloads: self.shared_overloads.load(Ordering::Relaxed),
            picture_gate_holds: self.picture_gate_holds.load(Ordering::Relaxed),
        }
    }
}

#[derive(Default)]
struct StreamSchedule {
    previous_playback_ns: Option<(u128, u64)>,
}

impl StreamSchedule {
    fn observe(&mut self, playback_ns: u128, callback_frames: u64, pcm_frames: u64, rate: u32) -> bool {
        if pcm_frames == 0 {
            self.previous_playback_ns = None;
            return false;
        }
        let gap = self.previous_playback_ns.is_some_and(|(previous_ns, previous_block)| {
            let expected = previous_ns + u128::from(previous_block) * 1_000_000_000 / u128::from(rate);
            playback_ns > expected + SCHEDULE_GAP_TOLERANCE_NS
        });
        self.previous_playback_ns = Some((playback_ns, callback_frames));
        gap
    }
}

fn picture_gate_holds_block(
    playback_started: bool,
    picture_end: u64,
    final_picture_samples: u64,
    requested: u64,
    callback_frames: u64,
) -> bool {
    playback_started && picture_end > 0 && picture_end < final_picture_samples
        && requested < callback_frames
}

pub struct EditorAudioLease {
    lock: std::fs::File,
    held: bool,
}

impl EditorAudioLease {
    pub fn open(path: &Path) -> Result<Self> {
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true)
            .open(path)?;
        Ok(Self { lock, held: false })
    }

    fn acquire(&mut self) -> bool {
        self.held = self.held || self.lock.try_lock().is_ok();
        self.held
    }

    fn release(&mut self) {
        if self.held && self.lock.unlock().is_ok() {
            self.held = false;
        }
    }

    pub fn update(&mut self, active: bool) {
        // Different app processes observe activation at different times. The
        // previous editor must mute before the next can claim the output.
        if active {
            ACTIVE_EDITOR.store(self.acquire(), Ordering::Release);
        } else if self.held {
            ACTIVE_EDITOR.store(false, Ordering::Release);
            self.release();
        }
    }
}

impl Drop for EditorAudioLease {
    fn drop(&mut self) {
        self.update(false);
    }
}

// Keep advancing the playback clock in the background, including for source
// preview. Gate the samples in the device callback, not only when play starts.
fn gate_output(out: &mut [f32], active: bool) {
    if !active {
        out.fill(0.0);
    }
}

fn gate_device_output(out: &mut [f32]) {
    gate_output(out, ACTIVE_EDITOR.load(Ordering::Acquire));
}

pub(crate) enum SmokeAudioIdle {
    BlockedByProjectOpen,
    WaitingForVideo,
    NotPlaying,
}

pub(crate) fn output_muted() -> bool {
    !ACTIVE_EDITOR.load(Ordering::Acquire) || std::env::var_os("PLASTIC_PROOF_CAPTURE_ONLY").is_some()
}

pub(crate) fn smoke_report(
    frame: Option<u64>, error: Option<&str>, idle: SmokeAudioIdle, muted: bool,
) -> serde_json::Value {
    let status = match (frame, error, muted, idle) {
        (_, Some(_), _, _) => "failed",
        (Some(_), None, true, _) => "running_muted",
        (Some(_), None, false, _) => "running",
        (None, None, _, SmokeAudioIdle::BlockedByProjectOpen) => "blocked_by_project_open",
        (None, None, _, SmokeAudioIdle::WaitingForVideo) => "waiting_for_video",
        (None, None, _, SmokeAudioIdle::NotPlaying) => "not_playing",
    };
    serde_json::json!({
        "audio": frame.is_some(),
        "audio_frame": frame.unwrap_or(0),
        "audio_error": error,
        "audio_status": status,
    })
}

/// Plays the project's mix from one frame on the default output device.
/// CPAL's predicted playback timestamps provide the audio clock.
pub struct AudioOut {
    pub start_frame: u64,
    rate: u32,
    preview_quarters: u64,
    pitch_latency_frames: Arc<AtomicU64>,
    played: Arc<PlaybackClock>,
    picture_samples: Arc<AtomicU64>,
    final_picture_samples: u64,
    playback_started: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    output_health: Arc<AtomicAudioOutputHealth>,
    ring: Arc<AudioRing>,
    output_witness: Option<Arc<[AtomicU64; 2]>>,
    feeder: Option<Feeder>,
    _stream: cpal::Stream,
}

impl AudioOut {
    pub fn start(project: &Project, dir: &std::path::Path, start_frame: u64, picture_end: u64) -> Result<AudioOut> {
        let audio = Self::prepare(project, dir, start_frame, picture_end, PreviewRate::default())?;
        audio.play()?;
        Ok(audio)
    }

    pub fn prepare(
        project: &Project,
        dir: &Path,
        start_frame: u64,
        picture_end: u64,
        preview_rate: PreviewRate,
    ) -> Result<AudioOut> {
        let device = cpal::default_host()
            .default_output_device()
            .context("no audio output device")?;
        let supported = device
            .default_output_config()
            .context("audio output config")?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            bail!(
                "audio device format {:?} is not f32",
                supported.sample_format()
            );
        }
        let config = supported.config();
        let rate = config.sample_rate;
        let preview_quarters = preview_rate.quarters();
        let channels = config.channels as usize;
        if plastic_core::time::FLICKS_PER_SEC % rate as i64 != 0 {
            bail!("audio device rate {rate} Hz is not supported");
        }

        // Plan segments at the device rate so ffmpeg resamples once and no realtime resampler is needed.
        let mut at_rate = project.clone();
        at_rate.canvas.sample_rate = rate;
        let segments = audio_segments_with_solo(&at_rate);
        let start_sample = Time::of_frame(start_frame, project.canvas.fps).sample_ceil(rate);
        let final_picture_samples = Time::of_frame(frame_count(project), project.canvas.fps)
            .sample_ceil(rate).saturating_sub(start_sample);
        let picture_samples = Arc::new(AtomicU64::new(
            Time::of_frame(picture_end, project.canvas.fps).sample_ceil(rate).saturating_sub(start_sample),
        ));
        let playback_started = Arc::new(AtomicBool::new(false));

        let capacity = (rate as usize).max(CHUNK_FRAMES * 2);
        let ring = Arc::new(AudioRing::new(capacity));
        let played = Arc::new(PlaybackClock::default());
        let stop = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(Mutex::new(None));
        let output_health = Arc::new(AtomicAudioOutputHealth::default());
        let capture_only = std::env::var_os("PLASTIC_PROOF_CAPTURE_ONLY").is_some();
        let output_witness = (capture_only && crate::app::proof_build())
            .then(|| Arc::new([AtomicU64::new(0), AtomicU64::new(0)]));

        let pitch_latency_frames = Arc::new(AtomicU64::new(0));
        let feeder = native_audio::spawn_feeder(
            native_audio::Source { project: at_rate, dir: dir.to_path_buf(), segments,
                sample_rate: rate, start_sample, rate: preview_rate },
            ring.clone(),
            stop.clone(),
            failed.clone(),
            pitch_latency_frames.clone(),
        );
        let feeder = Feeder {
            stop,
            thread: Some(feeder),
        };

        let (stream, feeder) = initialize_with_feeder(feeder, || {
            let pitch_latency_frames = pitch_latency_frames.clone();
            let (ring, played, failed, callback_health, error_health, picture_samples, callback_playback_started) =
                (ring.clone(), played.clone(), failed.clone(), output_health.clone(), output_health.clone(),
                 picture_samples.clone(), playback_started.clone());
            let output_witness = output_witness.clone();
            let mut schedule = StreamSchedule::default();
            device
                .build_output_stream::<f32, _, _>(
                    config,
                    move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                        let sample_start = played.submitted.load(Ordering::Relaxed);
                        let picture_end = picture_samples.load(Ordering::Relaxed);
                        let output_limit = device_picture_cap(
                            picture_end,
                            final_picture_samples,
                            preview_quarters,
                            pitch_latency_frames.load(Ordering::Acquire),
                        );
                        let ready = output_limit.saturating_sub(sample_start);
                        let callback_frames = (out.len() / channels) as u64;
                        let requested = callback_frames.min(ready);
                        let frames = ring.write_output(out, channels, requested);
                        if frames < requested {
                            callback_health.relay_starvations.fetch_add(1, Ordering::Relaxed);
                        }
                        if picture_gate_holds_block(
                            callback_playback_started.load(Ordering::Relaxed),
                            picture_end,
                            final_picture_samples,
                            requested,
                            callback_frames,
                        ) {
                            callback_health.picture_gate_holds.fetch_add(1, Ordering::Relaxed);
                        }
                        if schedule.observe(info.timestamp().playback.as_nanos(), callback_frames, frames, rate) {
                            callback_health.schedule_gaps.fetch_add(1, Ordering::Relaxed);
                        }
                        if let Some(witness) = &output_witness
                            && out.iter().any(|&sample| sample != 0.0)
                        {
                            witness[0].fetch_add(1, Ordering::Relaxed);
                        }
                        gate_device_output(out);
                        if let Some(witness) = &output_witness
                            && out.iter().any(|&sample| sample != 0.0)
                        {
                            witness[1].fetch_add(1, Ordering::Relaxed);
                        }
                        // The capture-only harness must stay silent even when
                        // testing a broken window-muting change.
                        if capture_only {
                            out.fill(0.0);
                        }
                        played.publish(sample_start, frames, info.timestamp().playback);
                    },
                    move |e| {
                        if cfg!(target_os = "macos") && e.kind() == cpal::ErrorKind::Xrun {
                            // CPAL's CoreAudio backend maps the device-wide
                            // kAudioDeviceProcessorOverload listener to Xrun. It
                            // is telemetry, not a fatal stream failure.
                            error_health.shared_overloads.fetch_add(1, Ordering::Relaxed);
                        } else {
                            error_health.device_errors.fetch_add(1, Ordering::Relaxed);
                            record_failure(&failed, format!("audio output: {e}"));
                        }
                    },
                    None,
                )
                .context("open audio output stream")
        })?;
        Ok(AudioOut {
            start_frame,
            rate,
            preview_quarters,
            pitch_latency_frames,
            played,
            picture_samples,
            final_picture_samples,
            playback_started,
            failed,
            output_health,
            ring,
            output_witness,
            feeder: Some(feeder),
            _stream: stream,
        })
    }

    pub fn play(&self) -> Result<()> {
        self._stream.play().context("start audio output")
    }

    pub fn preroll(&self, canceled: &AtomicBool) -> Result<()> {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let required = u64::from(self.rate / 4);
        loop {
            anyhow::ensure!(!canceled.load(Ordering::Relaxed), "audio startup canceled");
            if let Some(error) = self.error() {
                bail!("{error}");
            }
            if self.ring.written.load(Ordering::Acquire) >= required {
                return Ok(());
            }
            anyhow::ensure!(std::time::Instant::now() < deadline, "audio preroll timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Never send sound for a frame that the compositor has not finished.
    pub fn set_picture_end(&self, exclusive: u64, fps: u32) {
        let first = Time::of_frame(self.start_frame, fps).sample_ceil(self.rate);
        let end = Time::of_frame(exclusive, fps).sample_ceil(self.rate);
        let samples = end.saturating_sub(first).min(self.final_picture_samples);
        if samples > 0 {
            self.playback_started.store(true, Ordering::Relaxed);
        }
        self.picture_samples.store(samples, Ordering::Relaxed);
    }

    /// The video frame at the device's predicted playback position.
    pub fn frame(&self, fps: u32) -> u64 {
        let output_position = self.played.sample_position(self._stream.now(), self.rate);
        let source_position = output_to_source_samples(output_position, self.preview_quarters, self.pitch_latency_frames.load(Ordering::Acquire));
        frame_at_played_sample(self.start_frame, source_position, self.rate, fps)
    }

    pub fn seconds(&self, fps: u32) -> f64 {
        let first = Time::of_frame(self.start_frame, fps).sample_ceil(self.rate);
        let output_position = self.played.sample_position(self._stream.now(), self.rate);
        let source_position = output_to_source_samples(output_position, self.preview_quarters, self.pitch_latency_frames.load(Ordering::Acquire));
        (first + source_position) as f64 / self.rate as f64
    }

    pub fn played_samples(&self) -> u64 {
        self.played.sample_position(self._stream.now(), self.rate)
    }

    pub(crate) fn picture_end_reached(&self) -> bool {
        let picture_end = self.picture_samples.load(Ordering::Relaxed);
        picture_end > 0 && self.played_samples() >= device_picture_cap(
            picture_end,
            self.final_picture_samples,
            self.preview_quarters,
            self.pitch_latency_frames.load(Ordering::Acquire),
        )
    }

    /// The mixer's error, if feeding audio failed.
    pub fn error(&self) -> Option<String> {
        self.failed.lock().ok().and_then(|f| f.clone())
    }

    pub fn output_witness(&self) -> Option<[u64; 2]> {
        self.output_witness.as_ref().map(|witness|
            [witness[0].load(Ordering::Relaxed), witness[1].load(Ordering::Relaxed)])
    }

    pub fn output_health(&self) -> AudioOutputHealth {
        self.output_health.snapshot()
    }

    /// Largest absolute left and right sample sent to the device since the last call.
    pub(crate) fn take_peaks(&self) -> [f32; 2] {
        self.ring.take_peaks()
    }
}

#[cfg(test)]
mod n3_windows_audio;

#[cfg(test)]
#[path = "d1b_audio.rs"]
mod d1b_audio;

fn frame_at_played_sample(start: u64, played: u64, rate: u32, fps: u32) -> u64 {
    let first = Time::of_frame(start, fps).sample_ceil(rate);
    ((u128::from(first + played) * u128::from(fps)) / u128::from(rate)) as u64
}

/// Solo affects sound only, including a video track's embedded audio.
pub fn apply_solo(project: &mut Project) {
    if project.tracks.iter().any(|t| t.solo) {
        for track in &mut project.tracks {
            track.muted |= !track.solo;
        }
    }
}

fn write_stereo_frame(output: &mut [f32], left: f32, right: f32) {
    match output {
        [mono] => *mono = (left + right) * 0.5,
        [front_left, front_right, rest @ ..] => {
            *front_left = left;
            *front_right = right;
            rest.fill(0.0);
        }
        [] => {}
    }
}

struct AudioRing {
    slots: Box<[AtomicU64]>,
    read: AtomicU64,
    written: AtomicU64,
    /// Absolute sample bits per channel. Non-negative f32 bit patterns order like their values.
    peaks: [AtomicU32; 2],
}

impl AudioRing {
    fn new(capacity: usize) -> Self {
        Self {
            slots: (0..capacity).map(|_| AtomicU64::new(0)).collect(),
            read: AtomicU64::new(0),
            written: AtomicU64::new(0),
            peaks: [AtomicU32::new(0), AtomicU32::new(0)],
        }
    }

    fn take_peaks(&self) -> [f32; 2] {
        [0, 1].map(|channel| f32::from_bits(self.peaks[channel].swap(0, Ordering::Relaxed)))
    }

    fn queued(&self) -> usize {
        (self.written.load(Ordering::Relaxed) - self.read.load(Ordering::Acquire)) as usize
    }

    fn push(&self, stereo: &[f32]) {
        let mut written = self.written.load(Ordering::Relaxed);
        for &[left, right] in stereo.as_chunks::<2>().0 {
            let packed = u64::from(left.to_bits()) | (u64::from(right.to_bits()) << 32);
            self.slots[(written % self.slots.len() as u64) as usize].store(packed, Ordering::Relaxed);
            written += 1;
        }
        self.written.store(written, Ordering::Release);
    }

    fn write_output(&self, out: &mut [f32], channels: usize, requested: u64) -> u64 {
        let mut read = self.read.load(Ordering::Relaxed);
        let frames = (self.written.load(Ordering::Acquire) - read).min(requested);
        let (audio, silence) = out.split_at_mut(frames as usize * channels);
        let mut peak = [0u32; 2];
        for frame in audio.chunks_exact_mut(channels) {
            let packed = self.slots[(read % self.slots.len() as u64) as usize].load(Ordering::Relaxed);
            let (left, right) = (f32::from_bits(packed as u32), f32::from_bits((packed >> 32) as u32));
            peak[0] = peak[0].max(left.abs().to_bits());
            peak[1] = peak[1].max(right.abs().to_bits());
            write_stereo_frame(frame, left, right);
            read += 1;
        }
        self.peaks[0].fetch_max(peak[0], Ordering::Relaxed);
        self.peaks[1].fetch_max(peak[1], Ordering::Relaxed);
        self.read.store(read, Ordering::Release);
        silence.fill(0.0);
        frames
    }
}

fn output_to_source_samples(output: u64, rate_quarters: u64, latency: u64) -> u64 {
    let frames = output.saturating_sub(latency) as u128;
    (frames * rate_quarters as u128 / 4).min(u64::MAX as u128) as u64
}

fn source_to_output_samples(source: u64, rate_quarters: u64, latency: u64) -> u64 {
    let frames = (source as u128 * 4).div_ceil(rate_quarters as u128);
    (frames + latency as u128).min(u64::MAX as u128) as u64
}

fn device_picture_cap(source: u64, end: u64, rate_quarters: u64, latency: u64) -> u64 {
    if source == 0 {
        return 0;
    }
    let boundary = source_to_output_samples(source, rate_quarters, latency);
    // A stalled device cursor must remain before the first uncomposed frame.
    boundary.saturating_sub(u64::from(rate_quarters > 4 && source < end))
}

const PLAYBACK_CLOCK_SLOTS: usize = 128;

struct PlaybackSlot {
    version: AtomicU64,
    sample_start: AtomicU64,
    frames: AtomicU64,
    playback_ns: AtomicU64,
}

impl Default for PlaybackSlot {
    fn default() -> Self {
        Self {
            version: AtomicU64::new(0),
            sample_start: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            playback_ns: AtomicU64::new(0),
        }
    }
}

struct PlaybackClock {
    slots: [PlaybackSlot; PLAYBACK_CLOCK_SLOTS],
    published: AtomicU64,
    submitted: AtomicU64,
    last_position: AtomicU64,
}

impl Default for PlaybackClock {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| PlaybackSlot::default()),
            published: AtomicU64::new(0),
            submitted: AtomicU64::new(0),
            last_position: AtomicU64::new(0),
        }
    }
}

impl PlaybackClock {
    fn publish(&self, sample_start: u64, frames: u64, playback: cpal::StreamInstant) {
        let index = self.published.load(Ordering::Relaxed);
        let slot = &self.slots[index as usize % PLAYBACK_CLOCK_SLOTS];
        let ready_version = index.wrapping_mul(2).wrapping_add(2);
        slot.version
            .store(ready_version.wrapping_sub(1), Ordering::SeqCst);
        slot.sample_start.store(sample_start, Ordering::SeqCst);
        slot.frames.store(frames, Ordering::SeqCst);
        slot.playback_ns
            .store(playback.as_nanos() as u64, Ordering::SeqCst);
        slot.version.store(ready_version, Ordering::SeqCst);
        self.submitted
            .store(sample_start + frames, Ordering::Relaxed);
        self.published.store(index + 1, Ordering::Release);
    }

    fn sample_position(&self, now: cpal::StreamInstant, rate: u32) -> u64 {
        let end = self.published.load(Ordering::Acquire);
        let begin = end.saturating_sub(PLAYBACK_CLOCK_SLOTS as u64);
        let now_ns = now.as_nanos();
        let mut position = None;
        for index in begin..end {
            let slot = &self.slots[index as usize % PLAYBACK_CLOCK_SLOTS];
            let expected = index.wrapping_mul(2).wrapping_add(2);
            let before = slot.version.load(Ordering::SeqCst);
            if before != expected {
                continue;
            }
            let sample_start = slot.sample_start.load(Ordering::SeqCst);
            let frames = slot.frames.load(Ordering::SeqCst);
            let playback_ns = slot.playback_ns.load(Ordering::SeqCst) as u128;
            if slot.version.load(Ordering::SeqCst) != before {
                continue;
            }
            if now_ns >= playback_ns {
                let elapsed_ns = now_ns - playback_ns;
                let elapsed_frames = elapsed_ns * rate as u128 / 1_000_000_000;
                position = Some(sample_start + elapsed_frames.min(frames as u128) as u64);
            }
        }
        let candidate = position.unwrap_or_else(|| self.last_position.load(Ordering::Relaxed));
        self.last_position.fetch_max(candidate, Ordering::AcqRel);
        self.last_position.load(Ordering::Acquire)
    }
}

impl Drop for AudioOut {
    fn drop(&mut self) {
        let _ = self._stream.pause();
        drop(self.feeder.take());
    }
}

struct Feeder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn record_failure(failed: &Mutex<Option<String>>, message: String) {
    if let Ok(mut failure) = failed.lock() {
        *failure = Some(message);
    }
}

fn initialize_with_feeder<T>(
    feeder: Feeder,
    initialize: impl FnOnce() -> Result<T>,
) -> Result<(T, Feeder)> {
    let value = initialize()?;
    Ok((value, feeder))
}

#[cfg(test)]
mod tests {
    use super::{
        AudioOutputHealth, AudioRing, Feeder, PLAYBACK_CLOCK_SLOTS, PlaybackClock, StreamSchedule,
        initialize_with_feeder, picture_gate_holds_block, record_failure,
        device_picture_cap, frame_at_played_sample, output_to_source_samples, source_to_output_samples,
        write_stereo_frame,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    #[test]
    fn f3_smoke_reports_muting_buffering_and_audio_failure_separately() {
        use super::{SmokeAudioIdle, smoke_report};
        use serde_json::json;

        let muted = smoke_report(Some(36_240), None, SmokeAudioIdle::NotPlaying, true);
        assert_eq!(muted, json!({"audio":true,"audio_frame":36240,"audio_error":null,
            "audio_status":"running_muted"}));
        assert_eq!(smoke_report(Some(36_240), None, SmokeAudioIdle::NotPlaying, false)["audio_status"], "running");
        let buffering = smoke_report(None, None, SmokeAudioIdle::WaitingForVideo, true);
        assert_eq!(buffering, json!({"audio":false,"audio_frame":0,"audio_error":null,
            "audio_status":"waiting_for_video"}));
        let failed = smoke_report(None, Some("output device disconnected"), SmokeAudioIdle::WaitingForVideo, true);
        assert_eq!(failed, json!({"audio":false,"audio_frame":0,"audio_error":"output device disconnected",
            "audio_status":"failed"}));
        assert_eq!(smoke_report(None, None, SmokeAudioIdle::BlockedByProjectOpen, true)["audio_status"], "blocked_by_project_open");
        assert_eq!(smoke_report(None, None, SmokeAudioIdle::NotPlaying, true)["audio_status"], "not_playing");
    }

    #[test]
    fn missing_picture_holds_audio_and_resumes_from_the_same_sample() {
        let ring = AudioRing::new(3);
        ring.push(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
        let mut out = [0.0; 4];
        assert_eq!(ring.write_output(&mut out, 2, 1), 1);
        assert_eq!(out, [0.1, 0.2, 0.0, 0.0]);
        assert_eq!(ring.write_output(&mut out, 2, 0), 0);
        assert_eq!(out, [0.0; 4]);
        assert_eq!(ring.write_output(&mut out, 2, 2), 2);
        assert_eq!(out, [0.3, 0.4, 0.5, 0.6]);
    }

    #[test]
    fn stream_schedule_accepts_contiguous_blocks_and_counts_a_skipped_block() {
        let mut schedule = StreamSchedule::default();
        let first = 1_000_000_000u128;
        let block_ns = 512u128 * 1_000_000_000 / 48_000;
        assert!(!schedule.observe(first, 512, 512, 48_000));
        assert!(!schedule.observe(first + block_ns, 512, 512, 48_000));
        // A callback after the next expected block means one complete callback
        // interval was skipped while PCM was flowing.
        assert!(schedule.observe(first + block_ns * 3, 512, 512, 48_000));
        // A silent/gated callback breaks continuity instead of reporting a later
        // timestamp jump as a device scheduling gap.
        assert!(!schedule.observe(first + block_ns * 4, 512, 0, 48_000));
        assert!(!schedule.observe(first + block_ns * 20, 512, 512, 48_000));
    }

    #[test]
    fn audio_output_health_accumulates_named_failure_counts() {
        let mut total = AudioOutputHealth::default();
        total += AudioOutputHealth {
            device_errors: 1,
            relay_starvations: 2,
            schedule_gaps: 3,
            shared_overloads: 4,
            picture_gate_holds: 5,
        };
        total += AudioOutputHealth { shared_overloads: 1, ..Default::default() };
        assert_eq!(total, AudioOutputHealth {
            device_errors: 1,
            relay_starvations: 2,
            schedule_gaps: 3,
            shared_overloads: 5,
            picture_gate_holds: 5,
        });
    }

    #[test]
    fn picture_gate_partial_blocks_are_counted_but_start_end_and_retirement_are_not() {
        assert!(picture_gate_holds_block(true, 900, 9_600, 100, 512));
        assert!(!picture_gate_holds_block(false, 900, 9_600, 100, 512));
        assert!(!picture_gate_holds_block(true, 0, 9_600, 0, 512));
        assert!(!picture_gate_holds_block(true, 9_600, 9_600, 100, 512));
        assert!(!picture_gate_holds_block(true, 900, 9_600, 512, 512));
    }

    #[test]
    fn audio_ring_wraps_without_dropping_unconsumed_samples() {
        let ring = AudioRing::new(3);
        let mut out = [0.; 6];
        ring.push(&[1., 2., 3., 4.]);
        assert_eq!(ring.write_output(&mut out, 2, 1), 1);
        assert_eq!(ring.queued(), 1);
        ring.push(&[5., 6., 7., 8.]);
        assert_eq!(ring.queued(), 3);
        assert_eq!(ring.write_output(&mut out, 2, 3), 3);
        assert_eq!(out, [3., 4., 5., 6., 7., 8.]);
        assert_eq!(ring.queued(), 0);
    }

    #[test]
    fn output_peaks_hold_the_largest_absolute_sample_per_channel_until_taken() {
        let ring = AudioRing::new(8);
        let mut out = [0.; 6];
        ring.push(&[0.25, -0.5, -0.75, 0.125, 0.5, 0.5]);
        assert_eq!(ring.write_output(&mut out, 2, 2), 2);
        assert_eq!(ring.take_peaks(), [0.75, 0.5]);
        assert_eq!(ring.take_peaks(), [0., 0.]);
        assert_eq!(ring.write_output(&mut out, 2, 1), 1);
        assert_eq!(ring.write_output(&mut out, 2, 4), 0);
        assert_eq!(ring.take_peaks(), [0.5, 0.5]);
    }

    #[test]
    fn audio_reaches_the_picture_boundary_after_a_fractional_sample_seek() {
        // At 60 fps and 32 kHz, frames 2 and 3 start at samples 1067 and 1600.
        assert_eq!(frame_at_played_sample(2, 0, 32_000, 60), 2);
        assert_eq!(frame_at_played_sample(2, 532, 32_000, 60), 2);
        assert_eq!(frame_at_played_sample(2, 533, 32_000, 60), 3);
    }

    #[test]
    fn playback_rates_map_device_frames_to_source_time_without_drift() {
        assert_eq!(output_to_source_samples(48_000, 5, 0), 60_000);
        assert_eq!(output_to_source_samples(48_000, 6, 0), 72_000);
        assert_eq!(output_to_source_samples(48_000, 8, 0), 96_000);
        assert_eq!(output_to_source_samples(9_600, 6, 480), 13_680);
    }

    #[test]
    fn picture_cap_is_rounded_up_and_includes_native_startup_latency() {
        assert_eq!(source_to_output_samples(48_000, 4, 0), 48_000);
        assert_eq!(source_to_output_samples(48_000, 8, 480), 24_480);
        assert_eq!(source_to_output_samples(100, 5, 240), 320);
    }

    #[test]
    fn closed_picture_gate_does_not_consume_pitch_preroll() {
        let ring = AudioRing::new(3);
        ring.push(&[0.1, 0.2]);
        let mut out = [1.0; 2];
        let cap = device_picture_cap(0, 48_000, 8, 3_072);
        assert_eq!(cap, 0);
        assert_eq!(ring.write_output(&mut out, 2, cap), 0);
        assert_eq!(out, [0.0; 2]);
        assert_eq!(ring.queued(), 1);
    }

    #[test]
    fn stalled_fast_audio_stays_before_the_first_uncomposed_picture() {
        let (rate, fps, latency) = (48_000, 60, 3_072);
        let frame_at_cap = |source, end, quarters| {
            let output = device_picture_cap(source, end, quarters, latency);
            frame_at_played_sample(0, output_to_source_samples(output, quarters, latency), rate, fps)
        };
        assert_eq!(frame_at_cap(48_000, 96_000, 8), 59);
        assert_eq!(frame_at_cap(48_000, 48_000, 8), 60);
        assert_eq!(frame_at_cap(48_000, 96_000, 4), 60);
    }

    #[test]
    fn mono_output_downmixes_both_stereo_channels() {
        let mut output = [0.0];
        write_stereo_frame(&mut output, 0.2, 0.8);
        assert_eq!(output, [0.5]);
    }

    #[test]
    fn multichannel_output_uses_front_stereo_channels() {
        let mut output = [0.0; 6];
        write_stereo_frame(&mut output, 0.2, 0.8);
        assert_eq!(output, [0.2, 0.8, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn playback_clock_waits_for_the_device_playback_timestamp() {
        let clock = PlaybackClock::default();
        clock.publish(0, 480, cpal::StreamInstant::new(2, 0));
        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(1, 999_000_000), 48_000),
            0
        );
        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(2, 5_000_000), 48_000),
            240
        );
        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(3, 0), 48_000),
            480
        );
    }

    #[test]
    fn playback_clock_keeps_earlier_buffers_when_callbacks_arrive_ahead() {
        let clock = PlaybackClock::default();
        clock.publish(0, 480, cpal::StreamInstant::new(2, 0));
        clock.publish(480, 480, cpal::StreamInstant::new(2, 10_000_000));

        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(1, 999_000_000), 48_000),
            0
        );
        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(2, 5_000_000), 48_000),
            240
        );
        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(2, 15_000_000), 48_000),
            720
        );
    }

    #[test]
    fn playback_clock_holds_content_position_across_underruns() {
        let clock = PlaybackClock::default();
        clock.publish(0, 240, cpal::StreamInstant::new(2, 0));
        clock.publish(240, 0, cpal::StreamInstant::new(2, 10_000_000));
        clock.publish(240, 240, cpal::StreamInstant::new(2, 20_000_000));

        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(2, 15_000_000), 48_000),
            240
        );
        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(2, 25_000_000), 48_000),
            480
        );
        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(2, 15_000_000), 48_000),
            480
        );
    }

    #[test]
    fn playback_clock_does_not_jump_to_future_slots_after_wraparound() {
        let clock = PlaybackClock::default();
        for callback in 0..=PLAYBACK_CLOCK_SLOTS {
            clock.publish(
                callback as u64 * 480,
                480,
                cpal::StreamInstant::new(10 + callback as u64, 0),
            );
        }

        assert_eq!(
            clock.sample_position(cpal::StreamInstant::new(9, 0), 48_000),
            0
        );
    }

    #[test]
    fn playback_clock_keeps_exact_44100_hz_frame_math() {
        let clock = PlaybackClock::default();
        clock.publish(0, 44_100, cpal::StreamInstant::new(2, 0));
        let elapsed = clock.sample_position(cpal::StreamInstant::new(2, 100_000_000), 44_100);
        assert_eq!(elapsed, 4_410);
        assert_eq!(elapsed * 24 / 44_100, 2);
    }

    #[test]
    fn failed_stream_build_stops_and_joins_feeder() {
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_stopped = stopped.clone();
        let exited = Arc::new(AtomicBool::new(false));
        let worker_exited = exited.clone();
        let feeder = Feeder {
            stop: stopped.clone(),
            thread: Some(std::thread::spawn(move || {
                while !worker_stopped.load(Ordering::Relaxed) {
                    std::thread::yield_now();
                }
                worker_exited.store(true, Ordering::Relaxed);
            })),
        };
        let result = initialize_with_feeder::<()>(feeder, || anyhow::bail!("stream build failed"));
        assert!(result.is_err());
        assert!(stopped.load(Ordering::Relaxed));
        assert!(exited.load(Ordering::Relaxed));
    }

    #[test]
    fn failed_stream_start_stops_and_joins_feeder() {
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_stopped = stopped.clone();
        let exited = Arc::new(AtomicBool::new(false));
        let worker_exited = exited.clone();
        let feeder = Feeder {
            stop: stopped.clone(),
            thread: Some(std::thread::spawn(move || {
                while !worker_stopped.load(Ordering::Relaxed) {
                    std::thread::yield_now();
                }
                worker_exited.store(true, Ordering::Relaxed);
            })),
        };
        let result = initialize_with_feeder::<()>(feeder, || anyhow::bail!("stream start failed"));
        assert!(result.is_err());
        assert!(stopped.load(Ordering::Relaxed));
        assert!(exited.load(Ordering::Relaxed));
    }

    #[test]
    fn device_error_is_reported_through_audio_out() {
        let failed = Mutex::new(None);
        record_failure(&failed, "audio output stopped".into());
        assert_eq!(
            failed.lock().unwrap().as_deref(),
            Some("audio output stopped")
        );
    }
}

use super::TimePitch;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const SAMPLE_RATE: u32 = 48_000;

fn render(rate: f64, output_frames: usize, source: impl Fn(u64) -> f32 + 'static) -> (Vec<f32>, u64, u64) {
    let position = Arc::new(AtomicU64::new(0));
    let source_position = position.clone();
    let mut processor = TimePitch::new(SAMPLE_RATE, rate, Box::new(move |out| {
        let start = source_position.fetch_add((out.len() / 2) as u64, Ordering::Relaxed);
        for (frame, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let sample = source(start + frame as u64);
            pair[0] = sample;
            pair[1] = sample;
        }
    })).expect("create Apple's native NewTimePitch AudioUnit");

    let latency_frames = processor.latency_frames();
    let mut rendered = vec![0.0; output_frames * 2];
    for chunk in rendered.chunks_mut(2_048 * 2) {
        processor.render(chunk).expect("render native time-pitch output");
    }
    let consumed = position.load(Ordering::Relaxed);
    (rendered, consumed, latency_frames)
}

fn zero_crossing_frequency(samples: &[f32], sample_rate: u32) -> f64 {
    let mono: Vec<f32> = samples.iter().step_by(2).copied().collect();
    let body = &mono[mono.len() / 4..mono.len() * 3 / 4];
    let crossings = body.windows(2).filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0).count();
    crossings as f64 * sample_rate as f64 / body.len() as f64
}

#[test]
fn tone_keeps_its_pitch_and_source_consumption_tracks_rate() {
    let source_frequency = 440.0;
    let (rendered, consumed, reported_latency) = render(2.0, SAMPLE_RATE as usize * 2, move |frame| {
        (std::f64::consts::TAU * source_frequency * frame as f64 / SAMPLE_RATE as f64).sin() as f32
    });
    let measured = zero_crossing_frequency(&rendered, SAMPLE_RATE);
    let cents = 1_200.0 * (measured / source_frequency).log2().abs();
    eprintln!("NewTimePitch 2x tone={measured:.3} Hz pitch_delta={cents:.2} cents");
    assert!(cents <= 4.0, "tone shifted {cents:.2} cents ({measured:.3} Hz)");
    let onset = rendered.iter().step_by(2).position(|sample| sample.abs() > 0.1).unwrap() as u64;
    let latency_delta = onset.abs_diff(reported_latency);
    eprintln!("NewTimePitch startup latency reported={reported_latency} frames measured={onset} delta={latency_delta}");
    assert!(latency_delta <= u64::from(SAMPLE_RATE) / 20, "native startup latency estimate differed by {latency_delta} frames");
    let consumed_ratio = consumed as f64 / (rendered.len() / 2) as f64;
    assert!((1.96..=2.04).contains(&consumed_ratio), "2x consumed {consumed_ratio:.5} source frames per output frame");
}

struct SpeechFixture(PathBuf);

impl Drop for SpeechFixture {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

fn speech_fixture() -> Vec<f32> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("plastic-native-speech-{}-{nonce}.aiff", std::process::id()));
    let fixture = SpeechFixture(path.clone());
    let speech = "A quick change of pace can make a long edit feel much easier. The careful speaker keeps a steady voice, then rises and falls naturally while describing clear details. We listen for every word, for the bright morning light, for quiet music, and for a little pause before the next sentence. This gives the playback processor several seconds of real voiced speech.";
    let status = Command::new("say").args(["-o"]).arg(&path).arg(speech).status().expect("run local macOS speech synthesizer");
    assert!(status.success(), "macOS `say` could not create the speech fixture");
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"]).arg(&path)
        .args(["-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
        .output().expect("decode local speech fixture with ffmpeg");
    assert!(output.status.success(), "ffmpeg failed to decode generated speech");
    drop(fixture);
    output.stdout.as_chunks::<4>().0.iter().copied().map(f32::from_le_bytes).collect()
}

fn median_voice_pitch(samples: &[f32], sample_rate: u32) -> f64 {
    let mono: Vec<f32> = samples.iter().step_by(2).copied().collect();
    let window_len = sample_rate as usize / 4;
    let hop = sample_rate as usize / 8;
    let mut pitches = Vec::new();
    for start in (0..mono.len().saturating_sub(window_len)).step_by(hop) {
        let window = &mono[start..start + window_len];
        let rms = (window.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / window.len() as f64).sqrt();
        if rms < 0.01 { continue; }
        let min_lag = sample_rate as usize / 350;
        let max_lag = sample_rate as usize / 75;
        let corr = |lag: usize| -> f64 {
            let a = &window[..window.len() - lag];
            let b = &window[lag..];
            let dot = a.iter().zip(b).map(|(x, y)| f64::from(*x) * f64::from(*y)).sum::<f64>();
            let aa = a.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
            let bb = b.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
            dot / (aa * bb).sqrt().max(f64::EPSILON)
        };
        let peak = (min_lag..=max_lag).max_by(|a, b| corr(*a).total_cmp(&corr(*b))).unwrap();
        let height = corr(peak);
        if height < 0.35 { continue; }
        let before = corr(peak - 1);
        let after = corr(peak + 1);
        let offset = 0.5 * (before - after) / (before - 2.0 * height + after);
        pitches.push(sample_rate as f64 / (peak as f64 + offset));
    }
    pitches.sort_by(f64::total_cmp);
    assert!(pitches.len() >= 4, "speech fixture did not contain enough voiced windows");
    pitches[pitches.len() / 2]
}

#[test]
fn offline_speech_keeps_pitch_and_source_duration_at_each_faster_rate() {
    let speech = speech_fixture();
    let input_frames = speech.len() / 2;
    assert!(input_frames > SAMPLE_RATE as usize * 3, "speech fixture unexpectedly short");
    for rate in [1.25, 1.5, 2.0] {
        let source = speech.clone();
        let (rendered, consumed, _) = render(rate, SAMPLE_RATE as usize * 3, move |frame| {
            source.get(frame as usize * 2).copied().unwrap_or(0.0)
        });
        let content_source_frames = (rendered.len() / 2) as f64 * rate;
        let comparable_frames = content_source_frames.min(input_frames as f64) as usize;
        let reference = &speech[..comparable_frames * 2];
        let reference_pitch = median_voice_pitch(reference, SAMPLE_RATE);
        let rendered_pitch = median_voice_pitch(&rendered, SAMPLE_RATE);
        let cents = 1_200.0 * (rendered_pitch / reference_pitch).log2().abs();
        let consumed_rate = consumed as f64 / (rendered.len() / 2) as f64;
        eprintln!("NewTimePitch rate={rate:.2}x pitch_delta={cents:.2} cents source/output={consumed_rate:.4}");
        assert!(cents <= 12.0, "{rate:.2}x speech pitch changed {cents:.2} cents");
        assert!((rate - 0.04..=rate + 0.04).contains(&consumed_rate), "{rate:.2}x consumed {consumed_rate:.4} source frames per output frame");
    }
}

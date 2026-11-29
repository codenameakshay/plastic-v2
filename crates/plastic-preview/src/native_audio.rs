use crate::audio_out::native_pitch::TimePitch;
use super::{AudioRing, CHUNK_FRAMES};
use anyhow::{Context, Result};
use plastic_core::model::Project;
use plastic_core::plan::AudioSeg;
use plastic_core::preview_rate::PreviewRate;
use plastic_media::audio::Mixer;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub(super) struct Source {
    pub project: Project,
    pub dir: PathBuf,
    pub segments: Vec<AudioSeg>,
    pub sample_rate: u32,
    pub start_sample: u64,
    pub rate: PreviewRate,
}

pub(super) fn spawn_feeder(
    source: Source,
    ring: Arc<AudioRing>,
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    pitch_latency_frames: Arc<AtomicU64>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut render = match source.renderer(&pitch_latency_frames) {
            Ok(renderer) => renderer,
            Err(error) => {
                super::record_failure(&failed, format!("{error:#}"));
                return;
            }
        };
        let mut chunk = vec![0f32; CHUNK_FRAMES * 2];
        while !stop.load(Ordering::Relaxed) {
            if ring.queued() + CHUNK_FRAMES > ring.slots.len() {
                thread::sleep(Duration::from_millis(3));
                continue;
            }
            if let Err(error) = render(&mut chunk) {
                super::record_failure(&failed, format!("{error:#}"));
                return;
            }
            ring.push(&chunk);
        }
    })
}

type RenderAudio = Box<dyn FnMut(&mut [f32]) -> Result<()>>;

impl Source {
    fn renderer(self, pitch_latency_frames: &AtomicU64) -> Result<RenderAudio> {
        let lookup = move |media: &str| self.project.media_path(&self.dir, media);
        let mut mixer = Mixer::new(self.segments, Box::new(lookup), self.sample_rate, self.start_sample);
        if self.rate == PreviewRate::X1 {
            return Ok(Box::new(move |samples| mixer.fill(samples)));
        }
        let failure = Rc::new(RefCell::new(None));
        let pull_failure = Rc::clone(&failure);
        let mut processor = TimePitch::new(self.sample_rate, self.rate.multiplier(), Box::new(move |samples| {
            if let Err(error) = mixer.fill(samples) {
                samples.fill(0.0);
                *pull_failure.borrow_mut() = Some(error);
            }
        })).context("initialize native pitch processor")?;
        pitch_latency_frames.store(processor.latency_frames(), Ordering::Release);
        Ok(Box::new(move |samples| {
            let rendered = processor.render(samples);
            match failure.borrow_mut().take() {
                Some(error) => Err(error),
                None => rendered.context("native pitch render"),
            }
        }))
    }
}

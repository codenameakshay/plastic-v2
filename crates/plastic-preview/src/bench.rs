//! Measure the actual picture submitted to the window, not completed renders.
use super::*;
use plastic_core::plan::{Source, plan_frame};
use std::collections::BTreeSet;

const SEEK_COUNT: usize = 10;
const BURST_GAP: Duration = Duration::from_millis(12);
const SETTLE: Duration = Duration::from_millis(300);

pub struct Bench {
    duration: Duration,
    start: u64,
    last_frame: u64,
    seeks: Vec<u64>,
    phase: Phase,
    opened: Instant,
    distinct: BTreeSet<u64>,
    seek_ms: Vec<f64>,
    skew: Vec<f64>,
    skipped: u64,
    last: u64,
    start_latency: Option<f64>,
    missing: u64,
    overlap: Option<Overlap>,
    pub error: Option<String>,
}

enum Phase {
    Ready,
    Starting(Instant),
    Playing(Instant),
    Seek { index: usize, since: Instant },
    Overlap,
    Done,
}

pub enum Action {
    Seek(u64),
    Play,
    Finish,
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

fn percentile(values: &[f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    Some(
        sorted[((p * sorted.len() as f64).ceil() as usize)
            .saturating_sub(1)
            .min(sorted.len() - 1)],
    )
}

fn seeded_seeks(total: u64) -> Vec<u64> {
    let mut seed = 0x504c_4153_5449_4309u64;
    (0..SEEK_COUNT)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % total.max(1)
        })
        .collect()
}

fn code_targets(project: &Project, start: u64, total: u64) -> Vec<u64> {
    let fps = project.canvas.fps;
    let mut ranges: Vec<_> = project.tracks.iter().filter(|track| track.visible)
        .flat_map(|track| &track.items)
        .filter(|item| !item.hidden && matches!(item.content, plastic_core::model::Content::Code { .. }))
        .map(|item| item.start.frame_ceil(fps)..item.end.frame_ceil(fps).min(total))
        .filter(|range| !range.is_empty())
        .collect();
    ranges.sort_by_key(|r| start.abs_diff(start.clamp(r.start, r.end - 1)));
    let mut targets = Vec::new();
    let mut graphics = BTreeSet::new();
    for frame in ranges.into_iter().flat_map(|r| (r.start.max(start.min(r.end - 1))..r.end).chain(r.start..r.end)) {
        if !targets.contains(&frame) && plan_frame(project, frame).into_iter().any(|layer| {
            matches!(layer.source, Source::Code { media, at } if graphics.insert((media, at)))
        }) {
            targets.push(frame);
            if targets.len() == SEEK_COUNT {
                break;
            }
        }
    }
    targets
}

#[derive(Clone, Copy)]
struct Issued {
    picture: RenderRequest,
    at: Instant,
}

struct Overlap {
    targets: Vec<u64>,
    issued: Vec<Issued>,
    superseded_graphics: usize,
    stale: usize,
    shown: Option<RenderRequest>,
    final_draw: Option<Instant>,
}

impl Overlap {
    fn new(targets: Vec<u64>) -> Self {
        Self { targets, issued: vec![], superseded_graphics: 0, stale: 0, shown: None, final_draw: None }
    }

    fn next(&mut self, now: Instant, waiting_for_graphics: bool) -> Option<u64> {
        let next = *self.targets.get(self.issued.len())?;
        if let Some(last) = self.issued.last()
            && self.shown != Some(last.picture)
        {
            if now - last.at < BURST_GAP || (!waiting_for_graphics && self.superseded_graphics == 0) {
                return None;
            }
            self.superseded_graphics += usize::from(waiting_for_graphics);
        }
        Some(next)
    }

    fn drawn(&mut self, picture: RenderRequest, drawn: Instant) -> Result<Option<f64>, String> {
        let current = self.issued.iter().rev().find(|request| request.at <= drawn);
        if current.is_none_or(|request| request.picture != picture) {
            self.stale += 1;
            return Err(format!("stale picture {picture:?} after overlapping seeks"));
        }
        self.shown = Some(picture);
        if self.issued.len() == self.targets.len() && self.final_draw.is_none()
            && self.issued.last().is_some_and(|last| last.picture == picture)
        {
            self.final_draw = Some(drawn);
            return Ok(self.issued.last().map(|last| ms(drawn - last.at)));
        }
        Ok(None)
    }
}

impl Bench {
    pub fn new(total: u64, start: u64, seconds: f64) -> Self {
        Self {
            duration: Duration::from_secs_f64(seconds),
            start,
            last_frame: total.saturating_sub(1),
            seeks: seeded_seeks(total),
            phase: Phase::Ready,
            opened: Instant::now(),
            distinct: BTreeSet::new(),
            seek_ms: vec![],
            skew: vec![],
            skipped: 0,
            last: start,
            start_latency: None,
            missing: 0,
            overlap: None,
            error: None,
        }
    }

    pub fn with_overlap(mut self, project: &Project, total: u64) -> Result<Self> {
        let targets = code_targets(project, self.start, total);
        anyhow::ensure!(targets.len() == SEEK_COUNT, "--overlap-seeks needs {SEEK_COUNT} distinct code frames");
        self.overlap = Some(Overlap::new(targets));
        self.phase = Phase::Overlap;
        Ok(self)
    }

    pub fn is_overlap(&self) -> bool {
        self.overlap.is_some()
    }

    pub fn issued(&mut self, picture: RenderRequest, at: Instant) {
        if let Some(overlap) = &mut self.overlap {
            overlap.issued.push(Issued { picture, at });
        }
    }

    pub fn tick(&mut self, waiting_for_graphics: bool) -> Option<Action> {
        if matches!(self.phase, Phase::Done) {
            return None;
        }
        let now = Instant::now();
        if now - self.opened > self.duration + Duration::from_secs(60) {
            self.fail("benchmark timed out waiting for a complete on-screen frame".into());
            return Some(Action::Finish);
        }
        if let Some(overlap) = &mut self.overlap {
            if overlap.final_draw.is_some_and(|drawn| now - drawn >= SETTLE) {
                if overlap.superseded_graphics == 0 {
                    self.fail("no uncached graphic was superseded".into());
                } else {
                    self.phase = Phase::Done;
                }
                return Some(Action::Finish);
            }
            return overlap.next(now, waiting_for_graphics).map(Action::Seek);
        }
        if matches!(self.phase, Phase::Playing(since) if now - since >= self.duration) {
            self.phase = Phase::Seek {
                index: 0,
                since: now,
            };
            return Some(Action::Seek(self.seeks[0]));
        }
        None
    }

    pub fn drawn(&mut self, picture: RenderRequest, missing: bool, drawn: Instant, audio: Option<f64>, fps: u32) -> Option<Action> {
        if let Some(overlap) = &mut self.overlap {
            if missing {
                self.missing += 1;
                self.fail(format!("incomplete picture {picture:?} after overlapping seeks"));
                return Some(Action::Finish);
            }
            match overlap.drawn(picture, drawn) {
                Ok(Some(latency)) => self.seek_ms.push(latency),
                Ok(None) => {}
                Err(error) => {
                    self.fail(error);
                    return Some(Action::Finish);
                }
            }
            return None;
        }
        self.presented(picture.frame, missing, drawn, audio, fps)
    }

    pub fn presented(
        &mut self,
        frame: u64,
        missing: bool,
        drawn: Instant,
        audio: Option<f64>,
        fps: u32,
    ) -> Option<Action> {
        if missing {
            self.missing += 1;
            return None;
        }
        match self.phase {
            Phase::Ready if frame == self.start && frame == self.last_frame => {
                self.phase = Phase::Playing(drawn);
            }
            Phase::Ready if frame == self.start => {
                self.phase = Phase::Starting(Instant::now());
                return Some(Action::Play);
            }
            Phase::Starting(pressed) if frame > self.start => {
                self.start_latency = Some(ms(drawn.saturating_duration_since(pressed)));
                self.phase = Phase::Playing(drawn);
            }
            Phase::Playing(since) if drawn.saturating_duration_since(since) < self.duration => {}
            Phase::Seek { index, since } if frame == self.seeks[index] && drawn >= since => {
                if seek_trace() {
                    eprintln!("seek_draw frame={frame} total={:?}", drawn - since);
                }
                self.seek_ms.push(ms(drawn - since));
                let index = index + 1;
                return if index == self.seeks.len() {
                    self.phase = Phase::Done;
                    Some(Action::Finish)
                } else {
                    self.phase = Phase::Seek {
                        index,
                        since: Instant::now(),
                    };
                    Some(Action::Seek(self.seeks[index]))
                };
            }
            _ => return None,
        }
        if self.distinct.insert(frame) {
            self.skipped += frame.saturating_sub(self.last + 1);
            self.last = self.last.max(frame);
            if let Some(audio) = audio {
                self.skew
                    .push((audio - frame as f64 / f64::from(fps)).abs() * 1000.);
            }
        }
        None
    }

    pub fn fail(&mut self, error: String) {
        self.error = Some(error);
        self.phase = Phase::Done;
    }

    pub fn report(&self) -> serde_json::Value {
        let mut report = serde_json::json!({
            "frames": self.distinct.len(),
            "frames_shown_missing_graphics": self.missing,
            "skipped_periods": self.skipped,
            "seeks_completed": self.seek_ms.len(),
            "seek_ms": {
                "p50": percentile(&self.seek_ms, 0.50),
                "p95": percentile(&self.seek_ms, 0.95),
                "max": percentile(&self.seek_ms, 1.),
            },
            "av_skew_ms": {
                "mean": (!self.skew.is_empty()).then(|| self.skew.iter().sum::<f64>() / self.skew.len() as f64),
                "max": percentile(&self.skew, 1.),
            },
            "playback_start_latency_ms": self.start_latency,
        });
        if let Some(error) = &self.error {
            report["error"] = serde_json::json!(error);
        }
        if let Some(overlap) = &self.overlap {
            report["overlap"] = serde_json::json!({
                "requests": overlap.issued.len(),
                "superseded_waiting_for_graphics": overlap.superseded_graphics,
                "stale_pictures": overlap.stale,
                "last_requested": overlap.issued.last().map(|r| r.picture.frame),
                "last_shown": overlap.shown.map(|r| r.frame),
            });
        }
        report
    }
}

impl Preview {
    pub fn bench_action(&mut self, action: Option<Action>, cx: &mut Context<Self>) {
        match action {
            Some(Action::Seek(frame)) => {
                let issued = Instant::now();
                self.seek(frame);
                self.pause();
                if let Some(bench) = &mut self.bench {
                    bench.issued(RenderRequest { frame, generation: self.generation }, issued);
                }
                self.shown = u64::MAX;
                cx.notify();
            }
            Some(Action::Play) => {
                self.toggle();
                cx.notify();
            }
            Some(Action::Finish) => {
                self.pause();
                if let Some(bench) = &self.bench {
                    println!("{}", bench.report());
                    if bench.error.is_some() {
                        self.renderer.borrow_mut().take();
                        std::process::exit(1);
                    }
                }
                cx.quit();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_at_the_last_frame_does_not_wait_for_impossible_playback() {
        let mut bench = Bench::new(1, 0, 0.001);
        let drawn = Instant::now() - Duration::from_millis(2);
        assert!(bench.presented(0, false, drawn, None, 60).is_none());
        assert!(matches!(bench.tick(false), Some(Action::Seek(0))));
        assert_eq!(bench.report()["frames"], 1);
        assert_eq!(bench.report()["playback_start_latency_ms"], serde_json::Value::Null);
    }

    #[test]
    fn percentiles_use_nearest_rank_and_keep_empty_measurements_null() {
        assert_eq!(percentile(&[], 0.95), None);
        assert_eq!(percentile(&[4., 1., 3., 2.], 0.5), Some(2.));
        assert_eq!(percentile(&[4., 1., 3., 2.], 0.95), Some(4.));
    }

    #[test]
    fn overlap_rejects_a_stale_draw_after_the_next_request() {
        let start = Instant::now();
        let mut overlap = Overlap::new(vec![42, 90]);
        let first = RenderRequest { frame: 42, generation: 1 };
        let latest = RenderRequest { frame: 90, generation: 2 };
        assert_eq!(overlap.next(start, false), Some(42));
        overlap.issued.push(Issued { picture: first, at: start });
        assert_eq!(overlap.next(start + BURST_GAP, false), None);
        assert_eq!(overlap.next(start + BURST_GAP, true), Some(90));
        overlap.issued.push(Issued { picture: latest, at: start + BURST_GAP });
        assert_eq!(overlap.drawn(first, start + Duration::from_millis(1)).unwrap(), None);
        assert!(overlap.drawn(first, start + BURST_GAP).unwrap_err().contains("stale picture"));
        assert_eq!(overlap.drawn(latest, start + BURST_GAP + Duration::from_millis(17)).unwrap(), Some(17.));
        assert_eq!(overlap.shown, Some(latest));
        assert_eq!(overlap.superseded_graphics, 1);
        assert_eq!(overlap.stale, 1);
    }

    #[test]
    fn playback_counts_distinct_complete_draws_and_timestamps_first_advance() {
        let mut bench = Bench::new(1000, 10, 10.);
        assert!(matches!(
            bench.presented(10, false, Instant::now(), None, 60),
            Some(Action::Play)
        ));
        let Phase::Starting(pressed) = bench.phase else {
            panic!("play did not start")
        };
        bench.presented(11, true, pressed + Duration::from_millis(20), None, 60);
        bench.presented(
            11,
            false,
            pressed + Duration::from_millis(40),
            Some(11. / 60.),
            60,
        );
        bench.presented(
            11,
            false,
            pressed + Duration::from_millis(41),
            Some(11. / 60.),
            60,
        );
        bench.presented(
            13,
            false,
            pressed + Duration::from_millis(70),
            Some(13. / 60.),
            60,
        );
        let report = bench.report();
        assert_eq!(report["frames"], 2);
        assert_eq!(report["frames_shown_missing_graphics"], 1);
        assert_eq!(report["skipped_periods"], 1);
        assert_eq!(report["playback_start_latency_ms"], 40.);
    }
}

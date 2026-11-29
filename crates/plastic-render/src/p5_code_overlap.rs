use super::{CodeFrameWorker, CodeJob, code_lane};
use anyhow::{Context, Result};
use plastic_media::cancel::Cancel;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

const LOOKAHEAD_FRAMES: u64 = 60;
const JOBS_PER_WORKER: usize = 4;
type Completion = (usize, Result<bool>);

pub(super) struct Pipeline<'a, 'p> {
    jobs: &'a [CodeJob<'p>],
    next: usize,
    ready: usize,
    pending: VecDeque<bool>,
    done: usize,
    written: usize,
    lanes: Vec<Sender<usize>>,
    completed: Receiver<Completion>,
    cancel: &'a Cancel,
    stop: Cancel,
}

impl Pipeline<'_, '_> {
    // Only job indices cross threads. The cache owns the PNGs and the
    // compositor writes one RGBA frame at a time, in timeline order.
    pub(super) fn prime(&mut self, frame: u64) -> Result<()> {
        self.cancel.check()?;
        let limit = self.lanes.len() * JOBS_PER_WORKER;
        let ahead = frame.saturating_add(LOOKAHEAD_FRAMES);
        while self.pending.len() < limit && let Some(job) = self.jobs.get(self.next) && job.frame <= ahead {
            let lane = code_lane(&job.path, self.lanes.len());
            if self.lanes[lane].send(self.next).is_err() {
                self.drain_completions()?;
                anyhow::bail!("code worker stopped");
            }
            self.next += 1;
            self.pending.push_back(false);
        }
        Ok(())
    }

    fn record(&mut self, (index, written): Completion) -> Result<()> {
        self.written += usize::from(written?);
        self.done += 1;
        self.pending[index - self.ready] = true;
        while self.pending.front() == Some(&true) {
            self.pending.pop_front();
            self.ready += 1;
        }
        Ok(())
    }

    fn drain_completions(&mut self) -> Result<()> {
        loop {
            match self.completed.try_recv() {
                Ok(completion) => self.record(completion)?,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(error) => return Err(error).context("code workers disconnected"),
            }
        }
    }

    pub(super) fn wait_for(&mut self, frame: u64) -> Result<()> {
        if self.ready == self.jobs.len() {
            return Ok(());
        }
        self.drain_completions()?;
        self.prime(frame)?;
        // Each unique job is ordered by its first use. Once this prefix is
        // ready, every code input to the current frame is published.
        while self.jobs.get(self.ready).is_some_and(|job| job.frame <= frame) {
            match self.completed.recv_timeout(Duration::from_millis(50)) {
                Ok(completion) => self.record(completion)?,
                Err(RecvTimeoutError::Timeout) => self.cancel.check()?,
                Err(error) => return Err(error).context("code workers disconnected"),
            }
            self.prime(frame)?;
        }
        if self.ready == self.jobs.len() {
            // Don't keep Chromium alive during a tail with no more code frames.
            self.lanes.clear();
        }
        Ok(())
    }

    pub(super) fn completed(&self) -> usize { self.done }
    pub(super) fn written(&self) -> usize { self.written }
}

impl Drop for Pipeline<'_, '_> {
    fn drop(&mut self) {
        // Also stop in-flight Chromium requests if mixing or encoding fails.
        self.stop.cancel();
        self.lanes.clear();
    }
}

pub(super) fn run<T>(
    jobs: &[CodeJob<'_>], workers: usize, cancel: &Cancel,
    capture: impl Fn(&mut CodeFrameWorker, &CodeJob<'_>, &Cancel) -> Result<bool> + Sync,
    drive: impl FnOnce(&mut Pipeline<'_, '_>) -> Result<T>,
) -> Result<T> {
    let capture = &capture;
    std::thread::scope(|scope| {
        let (done, completed) = channel();
        let mut pipeline = Pipeline {
            jobs, next: 0, ready: 0, pending: VecDeque::new(), done: 0, written: 0,
            lanes: Vec::with_capacity(workers), completed, cancel, stop: Cancel::new(),
        };
        for _ in 0..workers {
            let (submit, work) = channel::<usize>();
            pipeline.lanes.push(submit);
            let done = done.clone();
            let stop = pipeline.stop.clone();
            scope.spawn(move || {
                let mut worker = CodeFrameWorker::default();
                for index in work {
                    if stop.is_cancelled() { break; }
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        capture(&mut worker, &jobs[index], &stop)
                    })).unwrap_or_else(|_| Err(anyhow::anyhow!("code worker panicked")));
                    let failed = result.is_err();
                    if done.send((index, result)).is_err() || failed { break; }
                }
            });
        }
        drop(done);
        drive(&mut pipeline)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::time::Time;

    #[test]
    fn p5_overlap_backpressure_and_worker_error() -> Result<()> {
        let jobs: Vec<_> = (0..8).chain([61]).map(|frame| CodeJob {
            frame, media: "code", at: Time::ZERO, path: frame.to_string().into(),
        }).collect();
        let (lane, work) = channel();
        let (done, completed) = channel();
        let cancel = Cancel::new();
        let mut pipeline = Pipeline {
            jobs: &jobs, next: 0, ready: 0, pending: VecDeque::new(), done: 0, written: 0,
            lanes: vec![lane], completed, cancel: &cancel, stop: Cancel::new(),
        };

        pipeline.prime(0)?;
        assert_eq!(work.try_iter().collect::<Vec<_>>(), [0, 1, 2, 3]);
        for index in [3, 2, 1] {
            done.send((index, Ok(true)))?;
        }
        pipeline.drain_completions()?;
        pipeline.prime(0)?;
        assert_eq!(pipeline.ready, 0);
        assert!(matches!(work.try_recv(), Err(TryRecvError::Empty)));

        done.send((0, Ok(true)))?;
        pipeline.wait_for(0)?;
        assert_eq!(pipeline.ready, 4);
        assert_eq!(work.try_iter().collect::<Vec<_>>(), [4, 5, 6, 7]);

        // The worker may report failure and close its lane just after the
        // consumer drains older completions, before the next submission.
        for index in [6, 5, 4] {
            done.send((index, Ok(true)))?;
        }
        pipeline.wait_for(0)?;
        assert_eq!(pipeline.ready, 7);
        assert!(matches!(work.try_recv(), Err(TryRecvError::Empty)));
        done.send((7, Err(anyhow::anyhow!("capture failed"))))?;
        drop(work);
        assert_eq!(pipeline.prime(1).unwrap_err().to_string(), "capture failed");
        Ok(())
    }
}

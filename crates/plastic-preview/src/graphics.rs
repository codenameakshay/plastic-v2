use plastic_media::cancel::Cancel;
use plastic_render::export::{CodeFrameJob, CodeFrameWorker, DEFAULT_CODE_WORKERS, Frames};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};

const SCAN_BUDGET: usize = 24;
const AHEAD_SECONDS: u64 = 10;

/// One job per worker, so a seek waits for at most a single old job before taking priority.
/// The worker owns its Chrome page and reuses it until the editor closes.
pub struct Warmer {
    workers: Vec<Worker>,
    cursor: u64,
    queue: VecDeque<CodeFrameJob>,
    ready: Receiver<(usize, anyhow::Result<()>)>,
    failure: Option<(u64, String)>,
    epoch: u64,
    cancel: Cancel,
}

struct Worker {
    send: Option<Sender<CodeFrameJob>>,
    thread: Option<JoinHandle<()>>,
    busy: Option<(u64, u64, PathBuf)>,
}

impl Warmer {
    pub fn new(root: PathBuf, cancel: Cancel) -> Self {
        let (done, ready) = channel();
        let workers = (0..DEFAULT_CODE_WORKERS)
            .map(|index| {
                let (send, jobs) = channel();
                let (done, root, cancel) = (done.clone(), root.clone(), cancel.clone());
                let thread = thread::spawn(move || {
                    let mut worker = CodeFrameWorker::default();
                    for job in jobs {
                        let result = worker.render_preview(&job, &root, &cancel);
                        if done.send((index, result)).is_err() {
                            break;
                        }
                    }
                });
                Worker {
                    send: Some(send),
                    thread: Some(thread),
                    busy: None,
                }
            })
            .collect();
        Self {
            workers,
            cursor: 0,
            queue: VecDeque::new(),
            ready,
            failure: None,
            epoch: 0,
            cancel,
        }
    }

    pub fn focus(&mut self, frame: u64) {
        self.cursor = frame;
        self.queue.clear();
        self.failure = None;
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Advance the exclusive ready frontier, never counting a frame before every
    /// worker has published its graphic. Failures ahead do not interrupt earlier frames.
    pub fn fill(&mut self, frames: &mut Frames, from: u64, total: u64, exact: Option<u64>) -> u64 {
        while let Ok((index, result)) = self.ready.try_recv() {
            if let Some((epoch, frame, _)) = self.workers[index].busy.take()
                && epoch == self.epoch
                && let Err(error) = result
            {
                self.fail(frame, format!("rendering graphic: {error:#}"));
            }
        }
        for worker in &mut self.workers {
            if worker.send.is_some() && worker.thread.as_ref().is_some_and(|t| t.is_finished()) {
                worker.send = None;
                if let Some((epoch, frame, _)) = worker.busy.take()
                    && epoch == self.epoch
                    && self.failure.as_ref().is_none_or(|(failed, _)| frame < *failed)
                {
                    self.failure = Some((frame, "code worker disconnected".into()));
                }
            }
        }
        let end = exact.map_or(from + AHEAD_SECONDS * u64::from(frames.project.canvas.fps), |frame| frame + 1)
            .min(total);
        let mut scanned = 0;
        while self.failure.is_none() && self.cursor < end {
            if self.queue.is_empty() {
                if scanned == SCAN_BUDGET {
                    break;
                }
                scanned += 1;
                match frames.missing_code_jobs(self.cursor) {
                    Ok(jobs) => self.queue.extend(jobs),
                    Err(error) => {
                        self.fail(self.cursor, format!("preparing graphic: {error:#}"));
                        break;
                    }
                }
            }
            let Some(job) = self.queue.front() else {
                self.cursor += 1;
                continue;
            };
            // The same source time can be requested by adjacent frames and overlapping items.
            if self.workers.iter().any(|w| {
                w.busy
                    .as_ref()
                    .is_some_and(|(_, _, path)| *path == job.path)
            }) {
                break;
            }
            let Some(worker) = self.workers.iter_mut().find(|w| w.busy.is_none() && w.send.is_some()) else {
                if self.workers.iter().all(|w| w.send.is_none()) {
                    self.fail(self.cursor, "no code workers remain".into());
                }
                break;
            };
            let job = self.queue.pop_front().expect("queued code frame");
            let path = job.path.clone();
            if let Err(error) = worker
                .send
                .as_ref()
                .expect("live code worker")
                .send(job)
            {
                worker.send = None;
                self.queue.push_front(error.0);
                continue;
            }
            worker.busy = Some((self.epoch, self.cursor, path));
            if self.queue.is_empty() {
                self.cursor += 1;
            }
        }
        let mut ready = self
            .failure
            .as_ref()
            .map_or(self.cursor, |(k, _)| self.cursor.min(*k));
        for w in &self.workers {
            if let Some((epoch, k, _)) = w.busy.as_ref()
                && *epoch == self.epoch
            {
                ready = ready.min(*k);
            }
        }
        ready
    }

    fn fail(&mut self, frame: u64, error: String) {
        if self.failure.as_ref().is_none_or(|(old, _)| frame < *old) {
            self.failure = Some((frame, error));
        }
    }

    pub fn error_at(&self, frame: u64) -> Option<&str> {
        self.failure
            .as_ref()
            .filter(|(failed, _)| *failed == frame)
            .map(|(_, error)| error.as_str())
    }

    pub fn failure(&self) -> Option<&(u64, String)> {
        self.failure.as_ref()
    }
}

impl Drop for Warmer {
    fn drop(&mut self) {
        self.cancel.cancel();
        for w in &mut self.workers {
            drop(w.send.take());
        }
        for w in &mut self.workers {
            if let Some(thread) = w.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Content, Media, MediaKind};
    use plastic_core::time::Time;
    use std::sync::Arc;

    type Harness = (Frames, Warmer, Vec<Receiver<CodeFrameJob>>, Sender<(usize, anyhow::Result<()>)>);

    fn prepare(cache: &crate::PreviewCache, count: usize) -> Harness {
        let mut project = crate::tests::project();
        project.media.insert("code".into(), Media {
            name: "code".into(), path: PathBuf::new(),
            kind: MediaKind::Code {
                source: "export default () => null".into(), width: 16, height: 16,
                assets: Default::default(),
            },
        });
        project.tracks[0].items[0].content = Content::Code {
            media: "code".into(), src_in: Time::ZERO, look: Default::default(),
        };
        let mut frames = Frames::new(Arc::new(project), &cache.path, 16, 16).unwrap();
        frames.use_preview_code_renderer(&crate::repo_root(), cache.path.clone()).unwrap();
        let (done, ready) = channel();
        let (workers, jobs) = (0..count).map(|_| {
            let (send, jobs) = channel();
            (Worker { send: Some(send), thread: None, busy: None }, jobs)
        }).unzip();
        let warmer = Warmer {
            workers, cursor: 0, queue: VecDeque::new(), ready, failure: None, epoch: 0, cancel: Cancel::new(),
        };
        (frames, warmer, jobs, done)
    }

    #[test]
    fn seeking_past_a_failure_ignores_old_results_and_warms_the_new_frame() {
        let cache = crate::PreviewCache::new(true).unwrap();
        let (mut frames, mut warmer, jobs, done) = prepare(&cache, 2);
        assert_eq!(warmer.fill(&mut frames, 0, 3, None), 0);
        let earlier = jobs[0].try_recv().unwrap();
        let later = jobs[1].try_recv().unwrap();
        assert_ne!(earlier.path, later.path);
        done.send((1, Err(anyhow::anyhow!("late graphic failed")))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 0, 3, None), 0);
        assert_eq!(warmer.error_at(1), Some("rendering graphic: late graphic failed"));
        warmer.focus(20);
        done.send((0, Err(anyhow::anyhow!("old graphic failed")))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 20, 21, Some(20)), 20);
        let focused = jobs[0].try_recv().unwrap();
        assert_eq!(focused.path, frames.missing_code_jobs(20).unwrap()[0].path);
        std::fs::create_dir_all(focused.path.parent().unwrap()).unwrap();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 255, 0, 255])).save(&focused.path).unwrap();
        done.send((0, Ok(()))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 20, 21, Some(20)), 21);
        assert_eq!(&frames.render(20).unwrap()[..4], &[0, 255, 0, 255]);
    }

    #[test]
    fn a_disconnected_worker_does_not_strand_an_unsent_job() {
        let cache = crate::PreviewCache::new(true).unwrap();
        let (mut frames, mut warmer, mut jobs, _) = prepare(&cache, 2);
        drop(jobs.remove(0));
        assert_eq!(warmer.fill(&mut frames, 0, 1, None), 0);
        assert_eq!(jobs[0].try_recv().unwrap().path, frames.missing_code_jobs(0).unwrap()[0].path);
        assert!(warmer.failure().is_none());
    }

    #[test]
    fn pending_exact_picture_does_not_fill_workers_with_lookahead() {
        let cache = crate::PreviewCache::new(true).unwrap();
        let (mut frames, mut warmer, jobs, done) = prepare(&cache, 3);
        warmer.focus(20);
        let exact = frames.missing_code_jobs(20).unwrap().pop().unwrap();
        let next = frames.missing_code_jobs(21).unwrap().pop().unwrap();
        assert_eq!(warmer.fill(&mut frames, 20, 30, Some(20)), 20);
        assert_eq!(jobs[0].try_recv().unwrap().path, exact.path);
        assert!(jobs[1].try_recv().is_err(), "lookahead displaced a future seek");
        done.send((0, Ok(()))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 20, 30, Some(20)), 21);
        assert!(jobs[0].try_recv().is_err());
        assert_eq!(warmer.fill(&mut frames, 20, 30, None), 21);
        assert_eq!(jobs[0].try_recv().unwrap().path, next.path);
    }
}

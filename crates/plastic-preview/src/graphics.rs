use plastic_media::cancel::Cancel;
use plastic_render::export::{CodeFrameJob, CodeFrameWorker, Frames, interactive_code_workers};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const SCAN_BUDGET: usize = 24;
const AHEAD_SECONDS: u64 = 10;
/// An idle worker closes its Chrome (about 1.3 GB) and starts a new one on the next job.
const IDLE_RELEASE: Duration = Duration::from_secs(60);

type Completion = (usize, anyhow::Result<()>);

/// One job per worker, so a seek waits for at most a single old job before taking priority.
/// Each worker owns its Chrome page while active and releases it after sitting idle.
pub struct Warmer {
    workers: Vec<Worker>,
    spawn: Option<(PathBuf, Sender<Completion>)>,
    cursor: u64,
    queue: VecDeque<CodeFrameJob>,
    ready: Receiver<Completion>,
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
        Self {
            workers: Vec::new(),
            spawn: Some((root, done)),
            cursor: 0,
            queue: VecDeque::new(),
            ready,
            failure: None,
            epoch: 0,
            cancel,
        }
    }

    fn ensure_workers(&mut self) {
        let Some((root, done)) = self.spawn.take() else {
            return;
        };
        self.workers = (0..interactive_code_workers())
            .map(|index| {
                let (send, jobs) = channel();
                let (done, root, cancel) = (done.clone(), root.clone(), self.cancel.clone());
                let thread = thread::spawn(move || {
                    serve(&jobs, IDLE_RELEASE, |worker: &mut CodeFrameWorker, job| {
                        let result = worker.render_preview(&job, &root, &cancel);
                        done.send((index, result)).is_ok()
                    });
                });
                Worker {
                    send: Some(send),
                    thread: Some(thread),
                    busy: None,
                }
            })
            .collect();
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
            if self.queue.is_empty() {
                self.cursor += 1;
                continue;
            }
            self.ensure_workers();
            let job = self.queue.front().expect("queued code frame");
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

/// Runs jobs until the sender closes or `run` returns false. A worker that waits
/// `idle` for a job is dropped, so its Chrome does not hold memory while nothing changes.
fn serve<W: Default, J>(jobs: &Receiver<J>, idle: Duration, mut run: impl FnMut(&mut W, J) -> bool) {
    let mut worker: Option<W> = None;
    loop {
        let next = match worker {
            Some(_) => jobs.recv_timeout(idle),
            None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(job) => {
                let active = worker.get_or_insert_with(W::default);
                if !run(active, job) {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => worker = None,
            Err(RecvTimeoutError::Disconnected) => return,
        }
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

    #[test]
    fn an_idle_worker_is_dropped_and_a_new_job_gets_a_fresh_one() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static DROPS: AtomicUsize = AtomicUsize::new(0);
        #[derive(Default)]
        struct Probe(bool);
        impl Drop for Probe {
            fn drop(&mut self) { if self.0 { DROPS.fetch_add(1, Ordering::SeqCst); } }
        }
        let (send, jobs) = channel();
        let (seen, results) = channel();
        let thread = thread::spawn(move || serve(&jobs, Duration::from_millis(20), |w: &mut Probe, (): ()| {
            let fresh = !w.0;
            w.0 = true;
            seen.send(fresh).is_ok()
        }));
        send.send(()).unwrap();
        assert!(results.recv().unwrap(), "first job starts a worker");
        send.send(()).unwrap();
        assert!(!results.recv().unwrap(), "a busy worker is reused");
        thread::sleep(Duration::from_millis(200));
        assert_eq!(DROPS.load(Ordering::SeqCst), 1, "the idle worker was dropped");
        send.send(()).unwrap();
        assert!(results.recv().unwrap(), "the next job starts a new worker");
        drop(send);
        thread.join().unwrap();
    }

    #[test]
    fn idle_serve_does_not_wake_or_drop_repeatedly_and_exits_promptly() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Instant;
        static CREATES: AtomicUsize = AtomicUsize::new(0);
        static DROPS: AtomicUsize = AtomicUsize::new(0);
        struct Counted;
        impl Default for Counted {
            fn default() -> Self {
                CREATES.fetch_add(1, Ordering::SeqCst);
                Self
            }
        }
        impl Drop for Counted {
            fn drop(&mut self) {
                DROPS.fetch_add(1, Ordering::SeqCst);
            }
        }

        let (send, jobs) = channel::<()>();
        let (done_tx, done_rx) = channel();
        let thread = thread::spawn(move || {
            serve(&jobs, Duration::from_millis(20), |_: &mut Counted, ()| {
                done_tx.send(()).is_ok()
            });
        });
        thread::sleep(Duration::from_millis(80));
        assert_eq!(CREATES.load(Ordering::SeqCst), 0, "idle thread created workers before any job");
        assert_eq!(DROPS.load(Ordering::SeqCst), 0, "idle thread dropped workers before any job");

        send.send(()).unwrap();
        done_rx.recv().unwrap();
        thread::sleep(Duration::from_millis(120));
        assert_eq!(CREATES.load(Ordering::SeqCst), 1);
        assert_eq!(DROPS.load(Ordering::SeqCst), 1, "idle worker should be dropped once, not every timeout");
        drop(send);
        thread.join().unwrap();

        let (send, jobs) = channel::<()>();
        let (seen_tx, seen_rx) = channel();
        let thread = thread::spawn(move || {
            serve(&jobs, Duration::from_secs(60), |_: &mut Probe, ()| {
                seen_tx.send(()).is_ok()
            });
        });
        #[derive(Default)]
        struct Probe;
        send.send(()).unwrap();
        seen_rx.recv().unwrap();
        let started = Instant::now();
        drop(send);
        thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(2), "disconnect waited for idle timeout");
    }

    #[test]
    fn warmer_does_not_spawn_workers_without_code_jobs() {
        let cache = crate::PreviewCache::new(true).unwrap();
        let project = crate::tests::project();
        let mut frames = Frames::new(Arc::new(project), &cache.path, 16, 16).unwrap();
        frames.use_preview_code_renderer(&crate::repo_root(), cache.path.clone()).unwrap();
        let mut warmer = Warmer::new(crate::repo_root(), Cancel::new());
        assert_eq!(warmer.fill(&mut frames, 0, 5, None), 5);
        assert!(warmer.workers.is_empty(), "video-only frames should not spawn code workers");
    }

    #[test]
    fn single_worker_warmer_handles_shared_paths_multi_graphics_and_seeks() {
        let cache = crate::PreviewCache::new(true).unwrap();
        let mut project = crate::tests::project();
        let code_media = |name: &str, src: &str| Media {
            name: name.into(),
            path: PathBuf::new(),
            kind: MediaKind::Code {
                source: src.into(),
                width: 16,
                height: 16,
                assets: Default::default(),
            },
        };
        project.media.insert("a".into(), code_media("a", "export default () => 1"));
        project.media.insert("b".into(), code_media("b", "export default () => 2"));
        project.tracks[0].items[0].content = Content::Code {
            media: "a".into(),
            src_in: Time::ZERO,
            look: Default::default(),
        };
        let mut second_item = project.tracks[0].items[0].clone();
        second_item.id = "second".into();
        second_item.content = Content::Code {
            media: "b".into(),
            src_in: Time::ZERO,
            look: Default::default(),
        };
        project.tracks.push(plastic_core::model::Track {
            id: "overlay".into(),
            name: "Overlay".into(),
            kind: plastic_core::model::TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            items: vec![second_item],
            unsupported: Default::default(),
        });
        let mut frames = Frames::new(Arc::new(project), &cache.path, 16, 16).unwrap();
        frames.use_preview_code_renderer(&crate::repo_root(), cache.path.clone()).unwrap();
        let (done, ready) = channel();
        let (send, jobs) = channel();
        let mut warmer = Warmer {
            workers: vec![Worker { send: Some(send), thread: None, busy: None }],
            spawn: None,
            cursor: 0,
            queue: VecDeque::new(),
            ready,
            failure: None,
            epoch: 0,
            cancel: Cancel::new(),
        };
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 0);
        let first = jobs.try_recv().unwrap();
        assert!(jobs.try_recv().is_err());
        warmer.focus(0);
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 0);
        assert!(jobs.try_recv().is_err());
        done.send((0, Ok(()))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 0);
        let retried_a = jobs.try_recv().unwrap();
        assert_eq!(retried_a.path, first.path);
        done.send((0, Ok(()))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 0);
        let second = jobs.try_recv().unwrap();
        assert_ne!(first.path, second.path);
        warmer.focus(0);
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 0);
        assert!(jobs.try_recv().is_err());
        done.send((0, Ok(()))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 0);
        assert_eq!(jobs.try_recv().unwrap().path, first.path);
        done.send((0, Ok(()))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 0);
        assert_eq!(jobs.try_recv().unwrap().path, second.path);
        done.send((0, Ok(()))).unwrap();
        assert_eq!(warmer.fill(&mut frames, 0, 2, Some(0)), 1);
    }

    type Harness = (Frames, Warmer, Vec<Receiver<CodeFrameJob>>, Sender<Completion>);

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
            workers, spawn: None, cursor: 0, queue: VecDeque::new(), ready, failure: None, epoch: 0, cancel: Cancel::new(),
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

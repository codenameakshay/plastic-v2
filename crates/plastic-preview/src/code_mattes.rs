use super::PreviewCache;
use anyhow::{Context as _, Result};
use plastic_core::history;
use plastic_core::matte::{uncovered_cutouts, unprepared_behind_subject};
use plastic_core::model::{Content, Look, MatteBinding, MatteRef, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use plastic_core::transcript::Heard;
use plastic_media::cancel::Cancel;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

#[cfg(test)]
#[path = "f3_preview_mattes.rs"]
mod f3_preview_mattes;

pub(crate) struct Prepared {
    pub project: Arc<Project>,
    _scratch: PreviewCache,
}

struct SavedSource {
    revision: String,
    source: String,
}

impl SavedSource {
    fn capture(dir: &Path, base: &Project) -> Result<Option<Self>> {
        let snapshot = history::load_with_history(dir)?;
        if snapshot.project != *base || !transcript_safe(dir, base)?
            || snapshot.history.first().and_then(|entry| entry.revision.writer.as_deref())
                .is_some_and(|w| w.starts_with("chat:"))
        {
            return Ok(None);
        }
        let source = history::read_timeline_source(dir)?;
        Ok((source == history::print_source(dir, &snapshot.project, &snapshot.revision)?)
            .then_some(Self { revision: snapshot.revision, source }))
    }

    fn publish(&self, dir: &Path, prepared: &Project, media_ids: &[String]) -> Result<Project> {
        anyhow::ensure!(transcript_safe(dir, prepared)?, "the project transcript requires a preserving save");
        let folder = dir.join("mattes");
        match fs::create_dir(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error).context("create project mattes directory"),
        }
        anyhow::ensure!(folder.symlink_metadata()?.is_dir(), "mattes is not a project directory");
        let mut files = PublishedFiles::default();
        let mut project = prepared.clone();
        for id in media_ids {
            let media = project.media.get_mut(id).context("prepared matte is missing")?;
            let name = format!("{id}.mkv");
            let dest = folder.join(&name);
            let mut output = File::create_new(&dest).context("reserve prepared matte")?;
            files.0.push(dest);
            std::io::copy(&mut File::open(&media.path)?, &mut output)?;
            output.sync_all()?;
            media.name = name.clone();
            media.path = Path::new("mattes").join(name);
        }
        let written = history::save_timeline_if_source(
            &project, dir, "prepare behind-subject mattes", &self.revision, self.source.as_bytes(),
        )?;
        anyhow::ensure!(written, "no matte binding was saved");
        files.0.clear();
        Ok(project)
    }
}

fn transcript_safe(dir: &Path, project: &Project) -> Result<bool> {
    let Some(bytes) = history::read_sidecar(dir, "transcript.json")? else { return Ok(true) };
    let Ok(words) = serde_json::from_slice::<Vec<Heard>>(&bytes) else { return Ok(false) };
    Ok(!words.is_empty() && words.iter().all(|word| {
        word.src.is_some() && word.media.as_ref().is_some_and(|id| project.media.contains_key(id))
    }))
}

#[derive(Default)]
struct PublishedFiles(Vec<PathBuf>);

impl Drop for PublishedFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) struct Job {
    pub revision: u64,
    pub cancel: Cancel,
    worker: Option<JoinHandle<Result<Option<Prepared>>>>,
}

impl Job {
    pub fn start(revision: u64, project: Arc<Project>, dir: PathBuf, root: PathBuf) -> Option<Self> {
        let titles = unprepared_behind_subject(&project).into_iter().map(str::to_owned).collect::<Vec<_>>();
        if titles.is_empty() {
            return None;
        }
        let cancel = Cancel::new();
        let stop = cancel.clone();
        let worker = std::thread::spawn(move || prepare(&project, &dir, &root, titles, &stop));
        Some(Self { revision, cancel, worker: Some(worker) })
    }

    pub fn poll(&mut self) -> Option<Result<Option<Prepared>>> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        Some(self.worker.take()?.join().unwrap_or_else(|_| Err(anyhow::anyhow!("matte worker stopped"))))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn prepare(base: &Project, dir: &Path, root: &Path, titles: Vec<String>, cancel: &Cancel) -> Result<Option<Prepared>> {
    let scratch = PreviewCache::new(true)?;
    let saved = SavedSource::capture(dir, base).unwrap_or_else(|error| {
        eprintln!("cannot persist preview mattes: {error:#}");
        None
    });
    let nonce = scratch.path.file_name().and_then(|name| name.to_str()).context("invalid matte staging directory")?;
    let mut project = base.clone();
    let mut media_ids = Vec::new();
    let mut next = 0u64;
    for title in titles {
        cancel.check()?;
        let (index, item) = plastic_core::ops::find(&project, &title).context("missing behind-subject item")?;
        let item = &project.tracks[index].items[item];
        let z = item.z_index;
        let jobs: Vec<_> = uncovered_cutouts(&project, index, item).into_iter()
            .map(|(clip, from, to)| (clip.to_owned(), from, to)).collect();
        for (clip, from, to) in jobs {
            cancel.check()?;
            let (t, i) = plastic_core::ops::find(&project, &clip).context("missing matte source")?;
            let mut overlay = project.tracks[t].items[i].clone();
            let Content::Video { media, .. } = &overlay.content else { continue };
            let Some(MediaKind::Video { width, height, .. }) = project.media.get(media).map(|m| &m.kind) else { continue };
            let (width, height) = (*width, *height);
            let input = project.media_path(dir, media).context("missing matte media")?;
            let id = loop {
                next += 1;
                let id = format!("matte-{nonce}-{next}");
                if !project.media.contains_key(&id) && plastic_core::ops::find(&project, &id).is_none()
                    && !project.tracks.iter().any(|track| track.id == id) {
                    break id;
                }
            };
            let path = scratch.path.join(format!("{id}.mkv"));
            let report = match plastic_media::matte::make_matte_with_mode(root, &input, from.secs(), to.secs(),
                &path, cancel, plastic_media::matte::MatteMode { fast: false, occlusion: true }) {
                Ok(report) => report,
                Err(error) if !cancel.is_cancelled() => {
                    eprintln!("item {title}, matte for {clip}: {error:#}; drawing in front");
                    continue;
                }
                Err(error) => return Err(error),
            };
            if report.subject_frames == Some(0) {
                continue;
            }
            let first = Time::try_from_secs(report.first).context("invalid matte start")?;
            project.media.insert(id.clone(), Media {
                name: id.clone(), path, kind: MediaKind::Video { width, height, duration: to - first, has_audio: false },
            });
            media_ids.push(id.clone());
            overlay.id.clone_from(&id);
            overlay.z_index = z;
            overlay.unsupported.clear();
            if let Content::Video { audio, audio_source, look, .. } = &mut overlay.content {
                *audio = None;
                *audio_source = None;
                *look = Look {
                    matte_binding: Some(MatteBinding { clip, from, to }),
                    matte: Some(MatteRef { media: id.clone(), first, invert: false }),
                    ..Look::default()
                };
            }
            let (index, _) = plastic_core::ops::find(&project, &title).context("missing behind-subject item")?;
            project.tracks.insert(index, Track {
                id, name: "Subject matte".into(), kind: TrackKind::Video, visible: true, muted: true,
                locked: false, solo: false, unsupported: Default::default(), items: vec![overlay],
            });
        }
    }
    if media_ids.is_empty() {
        return Ok(None);
    }
    cancel.check()?;
    if let Some(saved) = saved {
        match saved.publish(dir, &project, &media_ids) {
            Ok(persisted) => project = persisted,
            Err(error) => eprintln!("persist behind-subject mattes: {error:#}"),
        }
    }
    Ok(Some(Prepared { project: Arc::new(project), _scratch: scratch }))
}

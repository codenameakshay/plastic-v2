use super::*;
use plastic_core::model::{Content, Item, Media, MediaKind, TrackKind};
use plastic_core::time::Time;
use plastic_media::{cancel::Cancel, probe, process, separate};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AudioAction { Clean, RemoveMusic, SplitVocals }

impl AudioAction {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Clean => "Clean voice",
            Self::RemoveMusic => "Remove background music",
            Self::SplitVocals => "Split vocals from music",
        }
    }

    fn control(self) -> &'static str {
        match self {
            Self::Clean => "timeline_clean_voice",
            Self::RemoveMusic => "timeline_remove_music",
            Self::SplitVocals => "timeline_split_vocals",
        }
    }
}

pub(crate) struct AudioFiles {
    folder: PathBuf,
    pub(crate) keep: bool,
}

impl AudioFiles {
    fn create(dir: &Path) -> Result<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let root = dir.canonicalize()?;
        let media = root.join("media");
        match std::fs::create_dir(&media) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        anyhow::ensure!(media.symlink_metadata()?.is_dir() && media.canonicalize()? == media,
            "project media directory must not be a symlink");
        loop {
            let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
            let folder = media.join(format!("editor-audio-{}-{serial}", std::process::id()));
            match std::fs::create_dir(&folder) {
                Ok(()) => return Ok(Self { folder, keep: false }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl Drop for AudioFiles {
    fn drop(&mut self) {
        if !self.keep { let _ = std::fs::remove_dir_all(&self.folder); }
    }
}

pub(crate) struct AudioOutput {
    pub(crate) files: AudioFiles,
    pub(crate) stems: Vec<(String, Media)>,
}

pub(crate) fn process_audio(dir: &Path, input: &Path, action: AudioAction, cancel: &Cancel) -> Result<AudioOutput> {
    let info = probe::probe(input)?;
    anyhow::ensure!(info.audio.is_some(), "Selected source has no audio.");
    anyhow::ensure!(action == AudioAction::Clean || info.duration <= 600.,
        "Local stem separation supports recordings up to ten minutes.");
    let files = AudioFiles::create(dir)?;
    let paths = if action == AudioAction::Clean {
        let cleaned = files.folder.join("cleaned-voice.wav");
        process::clean(input, &cleaned, process::Cleanup::Voice)?;
        vec![("cleaned-voice", cleaned)]
    } else {
        let split = separate::separate(input, &files.folder, separate::Mode::Dialogue, cancel)?;
        let voice = split.dialogue.context("local separation produced no vocal stem")?;
        if action == AudioAction::RemoveMusic {
            let bed = split.music.context("local separation produced no accompaniment stem")?.canonicalize()?;
            anyhow::ensure!(bed.starts_with(&files.folder) && bed.is_file(), "invalid accompaniment output");
            std::fs::remove_file(bed)?;
            vec![("no_music", voice)]
        } else {
            vec![("vocals", voice), ("no_vocals", split.music.context("local separation produced no accompaniment stem")?)]
        }
    };
    cancel.check()?;
    let prefix = files.folder.file_name().and_then(|name| name.to_str()).context("audio output folder")?;
    let stems = paths.into_iter().map(|(label, path)| {
        let canonical = path.canonicalize()?;
        anyhow::ensure!(canonical.starts_with(&files.folder) && canonical.is_file(), "invalid local stem output");
        let output = probe::probe(&canonical)?;
        let duration = Time::try_from_secs(output.duration).context("invalid stem duration")?;
        anyhow::ensure!(output.audio.is_some() && duration > Time::ZERO, "local stem has no samples");
        let id = format!("{prefix}-{label}");
        let name = format!("{label}.wav");
        let path = PathBuf::from("media").join(prefix).join(canonical.file_name().context("local stem filename")?);
        Ok((id, Media { name, path, kind: MediaKind::Audio { duration } }))
    }).collect::<Result<Vec<_>>>()?;
    if stems.len() > 1 {
        anyhow::ensure!(stems[0].1.kind == stems[1].1.kind, "local stems have different lengths");
    }
    Ok(AudioOutput { files, stems })
}

pub(crate) fn apply_audio(project: &Project, id: &str, action: AudioAction, stems: Vec<(String, Media)>) -> Result<Project> {
    let (row, index) = ops::find(project, id).context("clip was removed")?;
    let track = &project.tracks[row];
    anyhow::ensure!(!track.locked, "Unlock the clip’s track first.");
    let original = &track.items[index];
    let (_, src_in, gain, speed) = original.content.sound().context("clip has no sound to process")?;
    let (_, needed) = plastic_core::motion::source_span(speed, src_in,
        original.start, original.end, (original.start, original.end));
    let mut next = project.clone();
    let count = if action == AudioAction::SplitVocals { 2 } else { 1 };
    anyhow::ensure!(stems.len() == count, "Wrong number of processed stems");
    let mut ids = Vec::with_capacity(count);
    for (id, media) in stems {
        anyhow::ensure!(matches!(media.kind, MediaKind::Audio { duration }
            if duration + Time::from_millis(40) >= needed), "Processed audio does not cover the source range.");
        ops::add_media(&mut next, &id, media)?;
        ids.push(id);
    }
    let clip = &mut next.tracks[row].items[index];
    if action == AudioAction::SplitVocals {
        anyhow::ensure!(track.items.iter().all(|item| !item.unsupported.contains_key(plastic_core::audio_join::CUT_KEY)),
            "Separate vocals before applying jump-cut crossfades.");
        match &mut clip.content {
            Content::Video { audio, .. } => *audio = None,
            Content::Audio { gain, .. } => gain.muted = Some(true),
            _ => unreachable!(),
        }
        for (id, label) in ids.into_iter().zip(["Vocals", "No vocals"]) {
            let lane = format!("{id}-track");
            ops::apply(&mut next, &Op::AddTrack { id: lane.clone(), name: label.into(),
                kind: TrackKind::Audio, index: usize::MAX })?;
            let added = next.tracks.last_mut().unwrap();
            added.visible = track.visible;
            added.muted = track.muted;
            added.solo = track.solo;
            let stem = Item {
                id: format!("{id}-clip"), name: format!("{} · {label}", original.name),
                content: Content::Audio { media: id, src_in, gain, speed },
                unsupported: Default::default(), z_index: 0., ..original.clone()
            };
            ops::apply(&mut next, &Op::Insert { track: lane, item: Box::new(stem) })?;
        }
    } else {
        let id = ids.pop().unwrap();
        match &mut clip.content {
            Content::Video { audio_source, .. } => *audio_source = Some(id),
            Content::Audio { media, .. } => *media = id,
            _ => unreachable!(),
        }
    }
    let problems = next.problems();
    anyhow::ensure!(problems.is_empty(), "Processed audio would invalidate the edit: {}", problems.join("; "));
    Ok(next)
}

pub(crate) struct AudioJob {
    cancel: Cancel,
    result: Receiver<Result<AudioOutput>>,
    worker: Option<std::thread::JoinHandle<()>>,
    before: Project,
    id: String,
    action: AudioAction,
}

impl Drop for AudioJob {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Preview {
    fn start_clip_audio_processing(&mut self, id: &str, action: AudioAction) {
        if self.chrome.audio_job.is_some() {
            self.note = Some("Audio processing is already running.".into());
            return;
        }
        let Some((row, index)) = ops::find(&self.project, id) else { return };
        let track = &self.project.tracks[row];
        let item = &track.items[index];
        if track.locked { return; }
        let Some((media, ..)) = item.content.sound() else { return };
        let Some(mut path) = self.project.media_path(&self.dir, media) else { return };
        let dir = self.dir.clone();
        if self.no_activate {
            let Ok(root) = dir.canonicalize() else { return };
            let Ok(source) = path.canonicalize() else { return };
            if !source.starts_with(root) || !source.is_file() { return; }
            path = source;
        }
        let cancel = Cancel::new();
        let worker_cancel = cancel.clone();
        let (send, result) = channel();
        let worker = std::thread::spawn(move || {
            let _ = send.send(process_audio(&dir, &path, action, &worker_cancel));
        });
        self.chrome.audio_job = Some(AudioJob { cancel, result, worker: Some(worker), before: self.project.clone(), id: id.into(), action });
        self.note = Some(format!("{}… (Esc to cancel)", action.label()));
    }

    pub(crate) fn cancel_clip_audio_processing(&mut self) -> bool {
        if self.chrome.audio_job.take().is_none() { return false; }
        self.note = Some("Audio processing cancelled.".into());
        true
    }

    pub(crate) fn poll_clip_audio_processing(&mut self) {
        let Some(job) = &self.chrome.audio_job else { return };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Audio worker stopped.")),
        };
        let job = self.chrome.audio_job.take().unwrap();
        let applied = result.and_then(|mut output| {
            anyhow::ensure!(self.project == job.before, "The project changed; process the clip again.");
            let next = apply_audio(&self.project, &job.id, job.action, output.stems)?;
            output.files.keep = true;
            self.commit_snapshot(next);
            Ok(())
        });
        self.note = Some(match applied {
            Ok(()) => format!("{} complete · Undo to restore", job.action.label()),
            Err(error) => format!("Audio processing failed: {error:#}"),
        });
    }

    pub(crate) fn processed_audio_controls(&self, id: &str, cx: &Context<Self>) -> Vec<gpui::Stateful<gpui::Div>> {
        let Some((row, index)) = ops::find(&self.project, id) else { return Vec::new() };
        let track = &self.project.tracks[row];
        if track.locked || track.items[index].content.sound().is_none() { return Vec::new(); }
        [AudioAction::Clean, AudioAction::RemoveMusic, AudioAction::SplitVocals].into_iter().map(|action| {
            let id = id.to_owned();
            self.chrome.measured.editor_action(crate::chrome::menu_row(action.control(),
                crate::icons::Icon::Audio, action.label(), "", false),
                action.control(), cx, move |this, _, cx| {
                    this.chrome.clip_menu = None;
                    this.start_clip_audio_processing(&id, action);
                    cx.notify();
                })
        }).collect()
    }
}

#[cfg(test)]
#[path = "w2_timeline_wiring_audio.rs"]
mod tests;

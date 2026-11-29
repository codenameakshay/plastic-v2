use anyhow::{Context as _, Result};
use plastic_core::model::Project;
use plastic_media::cancel::Cancel;
use plastic_render::export::{CodeSandboxEvent, ExportOptions, ExportStats, RasterFormat, RasterOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Keep the encoded file beside its destination so publication is atomic, even for a new file.
pub(crate) fn run(
    out: &Path,
    replace: bool,
    cancel: &Cancel,
    encode: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    run_checked(out, replace, cancel, || Ok(()), encode)
}

#[cfg(test)]
pub(crate) fn run_project(
    project: &Project,
    dir: &Path,
    out: &Path,
    replace: bool,
    cancel: &Cancel,
    encode: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    run_project_with_sources(project, dir, out, replace, cancel, || Ok(Vec::new()), encode)
}

/// Like `run_project`, with additional open/library source paths protected
/// against both initial and final publication checks.
pub(crate) fn run_project_with_sources(
    project: &Project,
    dir: &Path,
    out: &Path,
    replace: bool,
    cancel: &Cancel,
    refresh_sources: impl Fn() -> Result<Vec<PathBuf>>,
    encode: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let check = || {
        let protected_sources = refresh_sources()?;
        plastic_render::export::ensure_output_does_not_replace_sources(project, dir, out, &protected_sources)?;
        if dir.join("project.json").try_exists()? {
            plastic_render::export::ensure_output_does_not_replace_sources(&Project::load(dir)?, dir, out, &protected_sources)?;
        }
        Ok(())
    };
    run_checked(out, replace, cancel, check, encode)
}

pub(crate) fn run_project_with_sidecar(
    project: &Project,
    dir: &Path,
    (out, sidecar): (&Path, &Path),
    replace: bool,
    cancel: &Cancel,
    refresh_sources: impl Fn() -> Result<Vec<PathBuf>>,
    encode: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<()> {
    let check = || {
        let protected_sources = refresh_sources()?;
        plastic_render::export::ensure_output_does_not_replace_sources(project, dir, out, &protected_sources)?;
        plastic_render::export::ensure_output_does_not_replace_sources(project, dir, sidecar, &protected_sources)?;
        if dir.join("project.json").try_exists()? {
            let latest = Project::load(dir)?;
            plastic_render::export::ensure_output_does_not_replace_sources(&latest, dir, out, &protected_sources)?;
            plastic_render::export::ensure_output_does_not_replace_sources(&latest, dir, sidecar, &protected_sources)?;
        }
        Ok(())
    };
    run_checked_pair(out, sidecar, replace, cancel, check, encode)
}

fn run_checked_pair(
    out: &Path,
    sidecar: &Path,
    replace: bool,
    cancel: &Cancel,
    check: impl Fn() -> Result<()>,
    encode: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    anyhow::ensure!(out.parent() == sidecar.parent(), "video and caption sidecar must share a directory");
    anyhow::ensure!(out != sidecar, "video and caption sidecar paths must differ");
    cancel.check()?;
    check()?;
    let parent = out.parent().context("export path has no parent")?;
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let stage = parent.join(format!(".plastic-export-pair-{}-{serial}", std::process::id()));
    std::fs::create_dir(&stage).with_context(|| format!("create {}", stage.display()))?;
    let mut stage = StagingDir(stage, true);
    let staged_video = stage.0.join("video");
    let staged_sidecar = stage.0.join("captions.srt");
    encode(&staged_video, &staged_sidecar)?;
    cancel.check()?;
    check()?;
    anyhow::ensure!(staged_video.is_file(), "video encoder did not create a staged file");
    anyhow::ensure!(staged_sidecar.is_file(), "caption export did not create a staged sidecar");
    if replace {
        let result = publish_pair_replacing(&stage.0, &staged_video, out, &staged_sidecar, sidecar);
        if result.is_err() && stage.0.join("previous-captions.srt").symlink_metadata().is_ok() {
            stage.preserve();
        }
        result
    } else {
        // Publish the sidecar first. If it cannot be linked into place, the
        // movie is never made visible; if the movie link fails, undo our SRT.
        std::fs::hard_link(&staged_sidecar, sidecar)
            .with_context(|| format!("publish caption sidecar to {}", sidecar.display()))?;
        if let Err(error) = std::fs::hard_link(&staged_video, out) {
            let _ = std::fs::remove_file(sidecar);
            return Err(error).with_context(|| format!("publish export to {}", out.display()));
        }
        Ok(())
    }
}

fn publish_pair_replacing(
    stage: &Path,
    staged_video: &Path,
    out: &Path,
    staged_sidecar: &Path,
    sidecar: &Path,
) -> Result<()> {
    let backup_sidecar = stage.join("previous-captions.srt");
    let had_sidecar = match std::fs::hard_link(sidecar, &backup_sidecar) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error).with_context(|| format!("back up existing caption sidecar {}", sidecar.display())),
    };
    if let Err(error) = std::fs::rename(staged_sidecar, sidecar) {
        if had_sidecar { let _ = std::fs::remove_file(&backup_sidecar); }
        return Err(error).with_context(|| format!("publish caption sidecar to {}", sidecar.display()));
    }
    if let Err(error) = std::fs::rename(staged_video, out) {
        if had_sidecar { let _ = std::fs::rename(&backup_sidecar, sidecar); }
        else { let _ = std::fs::remove_file(sidecar); }
        return Err(error).with_context(|| format!("publish export to {}", out.display()));
    }
    Ok(())
}

fn run_checked(
    out: &Path,
    replace: bool,
    cancel: &Cancel,
    check: impl Fn() -> Result<()>,
    encode: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    cancel.check()?;
    check()?;
    let parent = out.parent().context("export path has no parent")?;
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let stage = parent.join(format!(".plastic-export-{}-{serial}", std::process::id()));
    std::fs::create_dir(&stage).with_context(|| format!("create {}", stage.display()))?;
    let stage = StagingDir(stage, true);
    let staged = stage.0.join("video");
    encode(&staged)?;
    cancel.check()?;
    check()?;
    if replace {
        std::fs::rename(&staged, out)
    } else {
        std::fs::hard_link(&staged, out)
    }
    .with_context(|| format!("publish export to {}", out.display()))
}

struct StagingDir(PathBuf, bool);

impl StagingDir {
    fn preserve(&mut self) { self.1 = false; }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        if self.1 { let _ = std::fs::remove_dir_all(&self.0); }
    }
}

#[derive(Default)]
pub(crate) struct Diagnostics {
    pub warnings: Vec<String>,
    pub log: Option<PathBuf>,
}

pub(crate) struct Diary {
    start: Instant,
    entries: Mutex<Vec<String>>,
}

fn update_progress<'a>(progress: &'a Mutex<Progress>, diary: &'a Diary) -> impl FnMut(&str, u64, u64) + 'a {
    let mut previous_stage = None;
    move |stage, done, total| {
        diary.stage(stage, &mut previous_stage);
        if let Ok(mut progress) = progress.lock() {
            progress.update(Instant::now(), stage, done, total);
        }
    }
}

pub(crate) fn encode(
    project: &plastic_core::model::Project,
    dir: &Path,
    opts: &ExportOptions,
    progress: &Mutex<Progress>,
    diary: &Diary,
) -> Result<ExportStats> {
    plastic_render::export::export_with_sandbox_events(project, dir, opts, &mut update_progress(progress, diary), &|event| record_sandbox_event(diary, event))
}

fn record_sandbox_event(diary: &Diary, event: CodeSandboxEvent<'_>) {
    match event {
        CodeSandboxEvent::Boot(boot) => diary.sandbox_boot(boot),
        CodeSandboxEvent::ScreenshotRetry { media, source_seconds, retries } => {
            diary.push(format!("Sandbox: {}", serde_json::json!({
                "event": "export.code_sandbox.screenshot_retry", "media": media,
                "source_seconds": source_seconds, "retries": retries,
            })));
        }
    }
}

pub(crate) fn encode_raster(
    project: &plastic_core::model::Project,
    dir: &Path,
    opts: &ExportOptions,
    raster: RasterOptions,
    progress: &Mutex<Progress>,
    diary: &Diary,
) -> Result<ExportStats> {
    if !raster.watermark && matches!(raster.format, RasterFormat::Video) {
        return encode(project, dir, opts, progress, diary);
    }
    plastic_render::export::export_raster(project, dir, opts, raster, &mut update_progress(progress, diary))
}

pub(crate) fn encode_raster_with_features(
    project: &plastic_core::model::Project,
    dir: &Path,
    opts: &ExportOptions,
    raster: RasterOptions,
    audio: plastic_render::export::AudioExportOptions,
    progress: &Mutex<Progress>,
    diary: &Diary,
) -> Result<plastic_render::export::ExportFeatureReport> {
    plastic_render::export::export_raster_with_sandbox_events(
        project, dir, opts, raster, plastic_render::export::ExportFeatures { audio, ..Default::default() },
        &mut update_progress(progress, diary), &|event| record_sandbox_event(diary, event),
    )
}

#[cfg(test)]
#[path = "r7_export_diary.rs"]
mod r7_export_diary;

impl Diary {
    pub fn new() -> Self {
        Self { start: Instant::now(), entries: Mutex::default() }
    }

    pub fn stage(&self, stage: &str, previous: &mut Option<&'static str>) {
        let stage = Stage::read(stage);
        if *previous != Some(stage.name()) {
            *previous = Some(stage.name());
            self.push(format!("Stage: {}", stage.label()));
        }
    }

    pub fn sandbox_boot(&self, boot: plastic_render::export::CodeSandboxBoot<'_>) {
        self.push(format!("Sandbox: {}", serde_json::json!({
            "event": "export.code_sandbox.boot", "media": boot.media,
            "elapsed_ms": boot.elapsed_ms, "outcome": boot.outcome,
        })));
    }

    fn push(&self, event: String) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.push(format!("{event} [at {} ms]", self.start.elapsed().as_millis()));
    }
}

impl Diagnostics {
    #[cfg(test)]
    pub fn write(dir: &Path, out: &Path, result: &Result<()>, stats: Option<ExportStats>,
        codec: plastic_media::encode::Codec, diary: Diary,
    ) -> Self {
        Self::write_with_warnings(dir, out, result, stats, format!("{codec:?}"), diary, Vec::new())
    }

    pub fn write_with_warnings(dir: &Path, out: &Path, result: &Result<()>, stats: Option<ExportStats>,
        encoder: String, diary: Diary, warnings: Vec<String>,
    ) -> Self {
        let mut diagnostics = Self { warnings, log: None };
        if let Some(stats) = &stats
            && stats.audio_over_unity > 0
        {
            diagnostics.warnings.push(format!(
                "Audio exceeded full scale at {} samples (peak {:.2}).",
                stats.audio_over_unity, stats.audio_peak
            ));
        }
        let write_log = || -> Result<PathBuf> {
            let serial = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
            let root = dir.join(".plastic");
            std::fs::create_dir_all(&root)?;
            let path = root.join(format!("export-{}-{serial}.log", std::process::id()));
            let mut file = std::fs::File::create_new(&path)?;
            writeln!(file, "Output: {}\nEncoder: {encoder}", out.display())?;
            for entry in diary.entries.into_inner().unwrap_or_else(|e| e.into_inner()) {
                writeln!(file, "{entry}")?;
            }
            if let Some(stats) = stats {
                writeln!(file, "Frames: {}\nEncoder time: {:.2}s", stats.frames, stats.seconds)?;
            }
            for warning in &diagnostics.warnings {
                writeln!(file, "Warning: {warning}")?;
            }
            match result {
                Ok(()) => writeln!(file, "Export complete")?,
                Err(error) if plastic_media::cancel::is_cancelled(error) => writeln!(file, "Export cancelled")?,
                Err(error) => writeln!(file, "Export failed: {error:#}")?,
            }
            Ok(path)
        };
        match write_log() {
            Ok(path) => diagnostics.log = Some(path),
            Err(error) => diagnostics.warnings.push(format!("Cannot write the export log: {error}")),
        }
        diagnostics
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Starting,
    Graphics,
    Audio,
    Video,
}

impl Stage {
    fn read(name: &str) -> Self {
        match name {
            "code" => Self::Graphics,
            "audio" => Self::Audio,
            "video" => Self::Video,
            _ => Self::Starting,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Graphics => "code",
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Starting => "Preparing export",
            Self::Graphics => "Preparing graphics",
            Self::Audio => "Mixing audio",
            Self::Video => "Encoding video",
        }
    }
}

pub struct Progress {
    started: Instant,
    stage_started: Instant,
    stage: Stage,
    completed: u64,
    total: u64,
}

pub struct Snapshot {
    pub stage: &'static str,
    pub label: &'static str,
    pub fraction: f64,
    pub percent: u8,
    pub elapsed: Duration,
    pub remaining: Option<Duration>,
}

impl Progress {
    pub fn new(now: Instant) -> Self {
        Self {
            started: now,
            stage_started: now,
            stage: Stage::Starting,
            completed: 0,
            total: 0,
        }
    }

    pub fn update(&mut self, now: Instant, name: &str, completed: u64, total: u64) {
        let stage = Stage::read(name);
        if stage != self.stage {
            self.stage = stage;
            self.stage_started = now;
            self.completed = 0;
        }
        self.total = total;
        self.completed = self.completed.max(completed).min(total);
    }

    pub fn snapshot(&self, now: Instant) -> Snapshot {
        let elapsed = now.saturating_duration_since(self.started);
        let stage_elapsed = now.saturating_duration_since(self.stage_started);
        let fraction = if self.total == 0 {
            0.
        } else {
            self.completed as f64 / self.total as f64
        };
        let (base, share) = match self.stage {
            Stage::Starting | Stage::Graphics => (0., 0.),
            Stage::Audio => (5., 10.),
            Stage::Video => (15., 85.),
        };
        let remaining = (self.stage == Stage::Video
            && fraction > 0.
            && stage_elapsed >= Duration::from_millis(300))
        .then(|| stage_elapsed.as_secs_f64() * (1. - fraction) / fraction)
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
        Snapshot {
            stage: self.stage.name(),
            label: self.stage.label(),
            fraction,
            percent: (base + share * fraction).floor().min(99.) as u8,
            elapsed,
            remaining,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> StagingDir {
        let dir = std::env::temp_dir().join(format!("plastic-export-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        StagingDir(dir, true)
    }

    #[test]
    fn a_file_created_during_encoding_is_not_replaced_without_confirmation() -> Result<()> {
        let dir = scratch("late-file");
        let out = dir.0.join("movie.mp4");
        let cancel = Cancel::new();
        let attempt = run(&out, false, &cancel, |staged| {
            fs::write(&out, b"other writer")?;
            fs::write(staged, b"new video")?;
            Ok(())
        });
        assert_eq!(fs::read(&out)?, b"other writer");
        assert!(attempt.is_err());
        assert_eq!(fs::read_dir(&dir.0)?.count(), 1);

        run(&out, true, &cancel, |staged| Ok(fs::write(staged, b"approved video")?))?;
        assert_eq!(fs::read(&out)?, b"approved video");
        assert_eq!(fs::read_dir(&dir.0)?.count(), 1);
        Ok(())
    }

    #[test]
    fn an_existing_srt_blocks_the_movie_until_both_outputs_can_publish() -> Result<()> {
        let dir = scratch("pair-srt-collision");
        let project = crate::tests::project();
        let out = dir.0.join("movie.mp4");
        let srt = out.with_extension("srt");
        fs::write(&srt, b"existing captions")?;
        let result = run_project_with_sidecar(
            &project, &dir.0, (&out, &srt), false, &Cancel::new(), || Ok(Vec::new()),
            |video, captions| { fs::write(video, b"new video")?; fs::write(captions, b"new captions")?; Ok(()) },
        );
        assert!(result.is_err());
        assert!(!out.exists(), "video must not publish if its SRT cannot publish");
        assert_eq!(fs::read(&srt)?, b"existing captions");
        assert_eq!(fs::read_dir(&dir.0)?.count(), 1);
        Ok(())
    }

    #[test]
    fn a_directory_at_either_replacement_path_preserves_the_directory_and_other_output() -> Result<()> {
        let dir = scratch("pair-replacement-directory");
        let project = crate::tests::project();
        for directory in ["mp4", "srt"] {
            let out = dir.0.join(format!("{directory}.mp4"));
            let srt = out.with_extension("srt");
            let (collision, other) = if directory == "mp4" { (&out, &srt) } else { (&srt, &out) };
            fs::write(other, b"existing delivery")?;
            let result = run_project_with_sidecar(
                &project, &dir.0, (&out, &srt), true, &Cancel::new(), || Ok(Vec::new()),
                |video, captions| {
                    fs::create_dir(collision)?;
                    fs::write(collision.join("source"), b"uncopied source")?;
                    fs::write(video, b"new video")?;
                    fs::write(captions, b"new captions")?;
                    Ok(())
                },
            );
            assert!(result.is_err());
            assert_eq!(fs::read(collision.join("source"))?, b"uncopied source");
            assert_eq!(fs::read(other)?, b"existing delivery");
        }
        assert_eq!(fs::read_dir(&dir.0)?.count(), 4);
        Ok(())
    }

    #[test]
    fn cancellation_after_encoder_finishes_does_not_publish_a_replacement() -> Result<()> {
        let dir = scratch("cancel-finalize");
        let out = dir.0.join("movie.mp4");
        fs::write(&out, b"original video")?;
        let cancel = Cancel::new();
        let err = run(&out, true, &cancel, |staged| {
            fs::write(staged, b"finished replacement")?;
            cancel.cancel();
            Ok(())
        }).unwrap_err();
        assert!(plastic_media::cancel::is_cancelled(&err), "{err:#}");
        assert_eq!(fs::read(&out)?, b"original video");
        assert_eq!(fs::read_dir(&dir.0)?.count(), 1);
        Ok(())
    }

    #[test]
    fn cancelling_each_render_stage_keeps_the_existing_destination() -> Result<()> {
        use plastic_core::model::{Content, TextStyle};
        use plastic_core::time::Time;
        use plastic_render::export::{ExportOptions, export};

        let mut project = crate::tests::project();
        (project.canvas.width, project.canvas.height) = (64, 64);
        let item = &mut project.tracks[0].items[0];
        item.end = Time::from_millis(300);
        item.content = Content::Text {
            text: "Title".into(), style: TextStyle::default(), look: Default::default(),
        };
        let dir = scratch("cancel-stages");
        let out = dir.0.join("movie.mp4");
        fs::write(&out, b"original video")?;
        for stage in ["starting", "code", "audio", "video"] {
            let cancel = Cancel::new();
            let mut reached = false;
            if stage == "starting" {
                cancel.cancel();
            }
            let result = run(&out, true, &cancel, |path| {
                let opts = ExportOptions {
                    out: path.to_owned(), frames: None, bitrate_mbps: 4,
                    repo_root: crate::repo_root(), code_workers: 1, cancel: cancel.clone(),
                    codec: Default::default(), size: None, fps: None,
                };
                export(&project, &dir.0, &opts, &mut |name, _, _| {
                    if name == stage {
                        reached = true;
                        cancel.cancel();
                    }
                })?;
                Ok(())
            });
            assert_eq!(reached, stage != "starting", "{stage}: {result:?}");
            assert!(plastic_media::cancel::is_cancelled(&result.unwrap_err()), "{stage}");
            assert_eq!(fs::read(&out)?, b"original video", "{stage}");
            assert_eq!(fs::read_dir(&dir.0)?.count(), 1, "{stage}");
        }
        Ok(())
    }

    #[test]
    fn stage_changes_keep_percent_monotonic_and_eta_uses_the_video_rate() {
        let now = Instant::now();
        let mut job = Progress::new(now);
        let after = |secs| now + Duration::from_secs(secs);
        job.update(after(1), "code", 0, 0);
        assert_eq!(job.snapshot(after(2)).label, "Preparing graphics");
        assert_eq!(job.snapshot(after(2)).remaining, None);
        job.update(after(4), "audio", 80, 100);
        assert_eq!(job.snapshot(after(5)).percent, 13);
        job.update(after(6), "video", 0, 120);
        assert_eq!(job.snapshot(after(6)).percent, 15);
        job.update(after(8), "video", 30, 120);
        let snapshot = job.snapshot(after(8));
        assert_eq!((snapshot.label, snapshot.percent), ("Encoding video", 36));
        assert_eq!(
            (snapshot.elapsed, snapshot.remaining),
            (Duration::from_secs(8), Some(Duration::from_secs(6)))
        );
        job.update(after(10), "video", 120, 120);
        assert_eq!(job.snapshot(after(10)).percent, 99);
    }
}

use super::*;
use plastic_core::model::TrackKind;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use plastic_media::cancel::Cancel;
use std::collections::BTreeSet;

pub(crate) const WHISPER_SETUP: &str = "Install ffmpeg and whisper-cpp with Homebrew. Download ggml-large-v3-turbo-q5_0.bin to ~/Library/Application Support/plastic/models/. See Setup in README.md, then retry.";
const WHISPER_MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";
pub(crate) const WHISPER_MODEL_SIZE: u64 = 574_041_195;
const WHISPER_MODEL_SHA256: &str = "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2";
const WHISPER_MODEL_FILE: &str = "ggml-large-v3-turbo-q5_0.bin";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TranscriptionFailure {
    WhisperModelMissing,
    WhisperDownload,
    SourceMediaMissing,
    Other,
}

impl TranscriptionFailure {
    pub(crate) fn can_install_model(self) -> bool {
        matches!(self, Self::WhisperModelMissing | Self::WhisperDownload)
    }
}

/// Gives the Transcript panel a stable way to explain setup failures without
/// parsing arbitrary CLI diagnostics or hiding the original error details.
pub(crate) fn transcription_failure_kind(note: &str) -> Option<TranscriptionFailure> {
    let detail = note.strip_prefix("Transcription failed:")?.to_lowercase();
    Some(if detail.contains("whisper model download") {
        TranscriptionFailure::WhisperDownload
    } else if detail.contains("whisper model not installed")
        || detail.contains("install plastic's local whisper model")
    {
        TranscriptionFailure::WhisperModelMissing
    } else if detail.contains("source media is missing") || detail.contains("media is unavailable")
        || (detail.contains("media ") && detail.contains("file is missing"))
    {
        TranscriptionFailure::SourceMediaMissing
    } else {
        TranscriptionFailure::Other
    })
}

#[path = "d1b_caption_source.rs"]
pub(crate) mod d1b_caption_source;

pub struct Transcription {
    pub base: Project,
    child: Option<Child>,
    scratch: Option<PreviewCache>,
    progress: Option<BufReader<File>>,
    setup: Option<ModelSetup>,
    stage: String,
    preserve_existing_captions: bool,
}

struct ModelSetup {
    cancel: Cancel,
    worker: Option<std::thread::JoinHandle<()>>,
    result: Receiver<Result<()>>,
    bytes: Arc<AtomicU64>,
    total_bytes: u64,
}

pub(crate) struct ProofModelTransfer {
    source: std::path::PathBuf,
    ready: std::path::PathBuf,
    release: std::path::PathBuf,
    size: u64,
    sha256: String,
}

impl ModelSetup {
    fn start(proof_transfer: Option<ProofModelTransfer>) -> Self {
        let (send, result) = channel();
        let cancel = Cancel::default();
        let active = cancel.clone();
        let bytes = Arc::new(AtomicU64::new(0));
        let progress = bytes.clone();
        let total_bytes = proof_transfer.as_ref().map_or(WHISPER_MODEL_SIZE, |proof| proof.size);
        let worker = std::thread::spawn(move || {
            let _ = send.send(download_whisper_model(&active, &progress, proof_transfer));
        });
        Self { cancel, worker: Some(worker), result, bytes, total_bytes }
    }

    fn stage(&self) -> String {
        let total = self.total_bytes.max(1);
        let bytes = self.bytes.load(Ordering::Relaxed).min(total);
        format!("Downloading local speech model… {}%", bytes.saturating_mul(100) / total)
    }
}

impl Drop for ModelSetup {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn download_whisper_model(cancel: &Cancel, bytes: &AtomicU64,
    proof_transfer: Option<ProofModelTransfer>) -> Result<()> {
    let destination = plastic_media::whisper::model_path();
    let directory = destination.parent().context("Whisper model directory")?;
    std::fs::create_dir_all(directory)?;
    let (expected_size, expected_sha256) = proof_transfer.as_ref()
        .map_or((WHISPER_MODEL_SIZE, WHISPER_MODEL_SHA256), |proof| (proof.size, proof.sha256.as_str()));
    if destination.symlink_metadata().is_ok() {
        return verify_model_file(&destination, cancel, expected_size, expected_sha256)
            .context("existing Whisper model is not the expected verified model");
    }
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let partial = directory.join(format!(".{WHISPER_MODEL_FILE}.{}.{}.{}.partial",
        std::process::id(), nonce, SERIAL.fetch_add(1, Ordering::Relaxed)));
    let result = (|| {
        cancel.check()?;
        if let Some(proof) = &proof_transfer {
            copy_proof_model(proof, &partial, cancel, bytes)?;
        } else {
            fetch_model(&partial, cancel, bytes)?;
        }
        install_model_file(&partial, &destination, cancel, expected_size, expected_sha256)
    })();
    let _ = std::fs::remove_file(&partial);
    result
}

fn fetch_model(partial: &Path, cancel: &Cancel, bytes: &AtomicU64) -> Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args([chat::supervisor::MODE, "/usr/bin/curl", "-q", "--fail", "--location", "--silent",
            "--connect-timeout", "20", "--max-time", "900", "--max-filesize"])
        .arg(WHISPER_MODEL_SIZE.to_string())
        .args(["--proto", "=https", "--proto-redir", "=https", "--output"])
        .arg(partial)
        .args(["--", WHISPER_MODEL_URL])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().context("start Whisper model download")?;
    let mut lease = child.stdin.take();
    let result = (|| {
        chat::supervisor::write_prompt(lease.as_mut().context("missing model download lease")?, "")?;
        loop {
            cancel.check()?;
            if let Some(status) = child.try_wait().context("read Whisper model download status")? {
                anyhow::ensure!(status.success(), "Whisper model download failed. Check your connection and retry.");
                break;
            }
            if let Ok(meta) = std::fs::metadata(partial) {
                bytes.store(meta.len(), Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        bytes.store(std::fs::metadata(partial)?.len(), Ordering::Relaxed);
        Ok(())
    })();
    drop(lease);
    let _ = child.wait();
    result
}

fn copy_proof_model(proof: &ProofModelTransfer, partial: &Path, cancel: &Cancel,
    bytes: &AtomicU64) -> Result<()> {
    let source_meta = std::fs::symlink_metadata(&proof.source)?;
    anyhow::ensure!(source_meta.file_type().is_file(), "proof Whisper fixture must be a regular file");
    anyhow::ensure!(source_meta.len() == proof.size, "proof Whisper fixture size changed");
    let mut source = File::open(&proof.source)?;
    let mut staged = std::fs::OpenOptions::new().write(true).create_new(true).open(partial)?;
    std::fs::write(&proof.ready, b"ready")?;
    while !proof.release.exists() {
        cancel.check()?;
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut buffer = vec![0; 32 * 1024];
    loop {
        cancel.check()?;
        let read = source.read(&mut buffer)?;
        if read == 0 { break; }
        std::io::Write::write_all(&mut staged, &buffer[..read])?;
        bytes.fetch_add(read as u64, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    staged.sync_all()?;
    Ok(())
}

fn proof_model_transfer(no_activate: bool) -> Result<Option<ProofModelTransfer>> {
    if std::env::var("PLASTIC_PROOF_WHISPER_FAKE").as_deref() != Ok("1") {
        anyhow::ensure!(!(crate::app::proof_build() && no_activate),
            "Whisper model setup is disabled in proof mode without PLASTIC_PROOF_WHISPER_FAKE=1");
        return Ok(None);
    }
    anyhow::ensure!(crate::app::proof_build() && no_activate,
        "proof Whisper fixture is restricted to an invisible proof build");
    let source = std::path::PathBuf::from(std::env::var_os("PLASTIC_PROOF_WHISPER_SOURCE")
        .context("missing proof Whisper fixture path")?);
    let ready = std::path::PathBuf::from(std::env::var_os("PLASTIC_PROOF_WHISPER_READY")
        .context("missing proof Whisper ready marker")?);
    let release = std::path::PathBuf::from(std::env::var_os("PLASTIC_PROOF_WHISPER_RELEASE")
        .context("missing proof Whisper release marker")?);
    let expected_size: u64 = std::env::var("PLASTIC_PROOF_WHISPER_SIZE")
        .context("missing proof Whisper fixture size")?.parse().context("invalid proof Whisper fixture size")?;
    let expected_sha256 = std::env::var("PLASTIC_PROOF_WHISPER_SHA256")
        .context("missing proof Whisper fixture checksum")?.to_ascii_lowercase();
    let meta = std::fs::symlink_metadata(&source)?;
    anyhow::ensure!(meta.file_type().is_file(), "proof Whisper fixture must be a regular file");
    anyhow::ensure!(meta.len() == expected_size, "proof Whisper fixture size mismatch");
    let size = expected_size;
    anyhow::ensure!(size > 0, "proof Whisper fixture is empty");
    anyhow::ensure!(expected_sha256.len() == 64
        && expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid proof Whisper fixture checksum");
    let actual = sha256_file(&source, &Cancel::default())?;
    anyhow::ensure!(actual == expected_sha256, "proof Whisper fixture checksum mismatch");
    let sha256 = expected_sha256;
    Ok(Some(ProofModelTransfer { source, ready, release, size, sha256 }))
}

fn install_model_file(partial: &Path, destination: &Path, cancel: &Cancel,
    expected_size: u64, expected_sha256: &str) -> Result<()> {
    verify_model_file(partial, cancel, expected_size, expected_sha256)?;
    cancel.check()?;
    match std::fs::hard_link(partial, destination) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            verify_model_file(destination, cancel, expected_size, expected_sha256)
                .context("existing Whisper model conflicts with the verified download")?;
        }
        Err(error) => return Err(error).context("install verified Whisper model"),
    }
    Ok(())
}

fn verify_model_file(path: &Path, cancel: &Cancel, expected_size: u64, expected_sha256: &str) -> Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    anyhow::ensure!(meta.file_type().is_file(), "Whisper model destination is not a regular file");
    anyhow::ensure!(meta.len() == expected_size,
        "Whisper model download was incomplete or conflicting ({} of {} bytes)", meta.len(), expected_size);
    let actual_sha256 = sha256_file(path, cancel)?;
    anyhow::ensure!(actual_sha256 == expected_sha256,
        "Whisper model checksum mismatch. Nothing was installed.");
    Ok(())
}

fn sha256_file(path: &Path, cancel: &Cancel) -> Result<String> {
    cancel.check()?;
    let mut child = Command::new("/usr/bin/shasum")
        .args(["-a", "256", "--"]).arg(path)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().context("start Whisper model checksum verification")?;
    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Whisper model verification cancelled");
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                anyhow::ensure!(status.success(), "Whisper model checksum verification failed");
                break;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(40)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error).context("read Whisper model checksum status");
            }
        }
    }
    let mut output = String::new();
    child.stdout.take().context("Whisper checksum output")?.read_to_string(&mut output)?;
    let digest = output.split_whitespace().next().context("empty Whisper checksum output")?;
    anyhow::ensure!(digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid Whisper model checksum output");
    Ok(digest.to_ascii_lowercase())
}

pub(crate) fn stage_event(line: &str) -> Option<&'static str> {
    let event: serde_json::Value = serde_json::from_str(line).ok()?;
    if event["event"] != "transcription.stage" {
        return None;
    }
    match event["stage"].as_str()? {
        "prepare" => Some("Preparing audio…"),
        "transcribe" => Some("Transcribing speech…"),
        "create" => Some("Creating captions…"),
        _ => None,
    }
}

impl Transcription {
    pub fn start(project: &Project, dir: &Path) -> Result<Self> {
        let scratch = PreviewCache::new(true)?;
        let staged = scratch.path.join("transcription.plastic");
        let args = d1b_caption_source::stage(project, dir, &staged)?;
        let cli = chat::plastic_cli().context("Install the plastic CLI to transcribe speech")?;
        let path = scratch.path.join("transcription.log");
        let log = File::create_new(&path)?;
        let progress = BufReader::new(File::open(&path)?);
        let mut job = Self {
            base: project.clone(),
            child: Some(
                Command::new(std::env::current_exe()?)
                    .arg(chat::supervisor::MODE)
                    .arg(cli)
                    .args(args)
                    .env("PATH", chat::tool_path()?)
                    .env("TMPDIR", &scratch.path)
                    .env("PLASTIC_TRANSCRIBE_PROGRESS", "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(log)
                    .spawn()
                    .context("start local transcription")?,
            ),
            scratch: Some(scratch),
            progress: Some(progress),
            setup: None,
            stage: "Preparing audio…".into(),
            preserve_existing_captions: false,
        };
        chat::supervisor::write_prompt(
            job.child
                .as_mut()
                .and_then(|child| child.stdin.as_mut())
                .context("missing transcription lease")?,
            "",
        )?;
        Ok(job)
    }

    pub fn stage(&self) -> String {
        self.stage.clone()
    }

    pub fn is_model_setup(&self) -> bool { self.setup.is_some() }

    fn start_model_setup(base: &Project, proof_transfer: Option<ProofModelTransfer>) -> Self {
        let setup = ModelSetup::start(proof_transfer);
        Self { base: base.clone(), child: None, scratch: None, progress: None,
            stage: "Downloading local speech model… 0%".into(), setup: Some(setup),
            preserve_existing_captions: false }
    }

    pub fn poll(&mut self) -> Option<Result<Project>> {
        if let Some(setup) = &self.setup {
            self.stage = setup.stage();
            return match setup.result.try_recv() {
                Ok(result) => Some(result.map(|()| self.base.clone())),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!("Whisper model setup stopped"))),
            };
        }
        let child = self.child.as_mut()?;
        let root = &self.scratch.as_ref()?.path;
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => return Some(Err(error).context("read transcription status")),
        };
        let progress = self.progress.as_mut()?;
        match next_stage(progress, &self.stage, status.is_some()) {
            Ok(Some(stage)) => {
                self.stage = stage.into();
                return None;
            }
            Ok(None) => {}
            Err(error) => return Some(Err(error).context("read transcription progress")),
        }
        let status = status?;
        Some((|| {
            if !status.success() {
                let log = std::fs::read(root.join("transcription.log"))?;
                let log = String::from_utf8_lossy(&log);
                let detail = log
                    .lines()
                    .rev()
                    .find(|line| !line.trim().is_empty() && stage_event(line).is_none())
                    .unwrap_or("local transcription failed");
                anyhow::bail!("{detail}");
            }
            let staged = Project::load(&root.join("transcription.plastic"))?;
            take_captions(&self.base, staged, self.preserve_existing_captions)
        })())
    }
}

fn next_stage(log: &mut BufReader<File>, current: &str, finished: bool) -> std::io::Result<Option<&'static str>> {
    let mut line = Vec::new();
    loop {
        let n = log.read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(None);
        }
        if !line.ends_with(b"\n") && !finished {
            log.seek_relative(-(n as i64))?;
            return Ok(None);
        }
        if let Some(stage) = stage_event(&String::from_utf8_lossy(&line))
            && stage != current
        {
            return Ok(Some(stage));
        }
        line.clear();
    }
}

impl Drop for Transcription {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            child.stdin.take();
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let scratch = self.scratch.take();
                std::thread::spawn(move || {
                    let _scratch = scratch;
                    let _ = child.wait();
                });
            }
        }
    }
}

pub(crate) fn take_captions(base: &Project, mut staged: Project, preserve_existing: bool) -> Result<Project> {
    let index = staged
        .tracks
        .iter()
        .position(|track| track.kind == TrackKind::Caption)
        .context("Transcription produced no caption track")?;
    let mut captions = staged.tracks.remove(index);
    anyhow::ensure!(
        !captions.items.is_empty(),
        "No speech found; captions are unchanged"
    );
    let mut next = base.clone();
    if preserve_existing && next.tracks.iter().any(|track| track.kind == TrackKind::Caption) {
        let mut used = BTreeSet::new();
        for track in &next.tracks {
            used.insert(track.id.clone());
            used.extend(track.items.iter().map(|item| item.id.clone()));
        }
        let caption_id = unused_id(&mut used, &captions.id);
        captions.id = caption_id;
        for item in &mut captions.items {
            item.id = unused_id(&mut used, &item.id);
        }
        let caption_track_count = next.tracks.iter().filter(|track| track.kind == TrackKind::Caption).count();
        captions.name = format!("Captions (transcription {})", caption_track_count + 1);
        let index = next.tracks.iter().rposition(|track| track.kind == TrackKind::Caption).unwrap() + 1;
        next.tracks.insert(index, captions);
    } else if let Some(track) = next
        .tracks
        .iter_mut()
        .find(|track| track.kind == TrackKind::Caption)
    {
        anyhow::ensure!(!track.locked, "The caption track is locked");
        track.items = captions.items;
    } else {
        anyhow::ensure!(
            !next.tracks.iter().any(|track| track.id == captions.id),
            "The caption track ID is already in use"
        );
        next.tracks.insert(0, captions);
    }
    Ok(next)
}

fn unused_id(used: &mut BTreeSet<String>, original: &str) -> String {
    let mut candidate = format!("{original}-transcribed");
    let mut suffix = 2;
    while used.contains(&candidate) {
        candidate = format!("{original}-transcribed-{suffix}");
        suffix += 1;
    }
    used.insert(candidate.clone());
    candidate
}

impl Preview {
    pub fn start_whisper_setup(&mut self) {
        if self.transcription.is_some() { return; }
        let proof_transfer = match proof_model_transfer(self.no_activate) {
            Ok(transfer) => transfer,
            Err(error) => {
                self.note = Some(format!("Transcription failed: Whisper model download failed: {error:#}"));
                return;
            }
        };
        self.note = Some("Downloading local speech model… 0%".into());
        self.transcription = Some(Transcription::start_model_setup(&self.project, proof_transfer));
    }

    pub fn start_transcription(&mut self) {
        if self.transcription.is_some() {
            return;
        }
        if self
            .project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Caption)
            .is_some_and(|track| track.locked)
        {
            self.note = Some("The caption track is locked".into());
            return;
        }
        match Transcription::start(&self.project, &self.dir) {
            Ok(job) => {
                self.note = Some(job.stage());
                self.transcription = Some(job);
            }
            Err(error) => self.note = Some(format!("Transcription failed: {error:#}")),
        }
    }

    pub fn poll_transcription(&mut self) {
        if self.read_only() { return; }
        if self.draft.is_some() || self.graphic_edit.is_some() {
            return;
        }
        let Some(job) = self.transcription.as_mut() else {
            return;
        };
        let previous = job.stage();
        let Some(result) = job.poll() else {
            if job.stage() != previous {
                self.note = Some(job.stage());
            }
            return;
        };
        let Some(job) = self.transcription.take() else {
            return;
        };
        if job.is_model_setup() {
            match result {
                Ok(_) => match Transcription::start(&self.project, &self.dir) {
                    Ok(mut retry) => {
                        retry.preserve_existing_captions = true;
                        self.note = Some("Whisper model installed. Transcribing speech…".into());
                        self.transcription = Some(retry);
                    }
                    Err(error) => self.note = Some(format!("Transcription failed: {error:#}")),
                },
                Err(error) => self.note = Some(format!("Transcription failed: Whisper model download failed: {error:#}")),
            }
            return;
        }
        match result {
            Ok(project) if self.project == job.base => {
                let next = HistoryState { project, selected: self.selected.clone() };
                if commit_project_edit(&mut self.project, &mut self.selected, &mut self.history, &mut self.future, next) {
                    if self.history.len() > UNDO_DEPTH {
                        self.history.drop_oldest();
                    }
                    self.after_edit();
                }
                self.note = Some("Captions created".into());
            }
            Ok(_) => self.note = Some("The timeline changed during transcription. Transcribe again to use the latest edit.".into()),
            Err(error) => self.note = Some(format!("Transcription failed: {error:#}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!("plastic-{label}-{}-{}",
                std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn transcription_progress_keeps_short_stages_and_split_lines() -> Result<()> {
        let scratch = PreviewCache::new(true)?;
        let path = scratch.path.join("progress");
        let mut writer = File::create_new(&path)?;
        let mut reader = BufReader::new(File::open(&path)?);
        writeln!(writer, "{}", serde_json::json!({"event": "transcription.stage", "stage": "prepare"}))?;
        writer.write_all(br#"{"event":"transcription.stage","stage":"trans"#)?;
        assert_eq!(next_stage(&mut reader, "Preparing audio…", false)?, None);
        writeln!(writer, "cribe\"}}")?;
        writeln!(writer, "{}", serde_json::json!({"event": "transcription.stage", "stage": "create"}))?;
        let stage = next_stage(&mut reader, "Preparing audio…", true)?;
        assert_eq!(stage, Some("Transcribing speech…"));
        assert_eq!(next_stage(&mut reader, stage.unwrap(), true)?, Some("Creating captions…"));
        assert_eq!(next_stage(&mut reader, "Creating captions…", true)?, None);
        Ok(())
    }

    #[test]
    fn transcription_failures_distinguish_setup_from_missing_media() {
        assert_eq!(transcription_failure_kind(
            "Transcription failed: Whisper model not installed. Install Plastic's local Whisper model."),
            Some(TranscriptionFailure::WhisperModelMissing));
        assert_eq!(transcription_failure_kind(
            "Transcription failed: media clip file is missing: media/clip.mp4"),
            Some(TranscriptionFailure::SourceMediaMissing));
        assert_eq!(transcription_failure_kind("Transcription failed: whisper-cli returned exit 1"),
            Some(TranscriptionFailure::Other));
        assert_eq!(transcription_failure_kind("Transcription failed: Whisper model download canceled"),
            Some(TranscriptionFailure::WhisperDownload));
        assert_eq!(transcription_failure_kind("saved"), None);
    }

    #[test]
    fn fixture_model_is_installed_only_after_its_size_and_checksum_match() -> Result<()> {
        let scratch = Scratch::new("whisper-fixture");
        let fixture = scratch.0.join("fixture-model.bin");
        let installed = scratch.0.join("models").join(WHISPER_MODEL_FILE);
        std::fs::create_dir_all(installed.parent().unwrap())?;
        let bytes = b"local model fixture; no network";
        std::fs::write(&fixture, bytes)?;
        let checksum = sha256_file(&fixture, &Cancel::default())?;

        install_model_file(&fixture, &installed, &Cancel::default(), bytes.len() as u64, &checksum)?;
        assert_eq!(std::fs::read(&installed)?, bytes);

        let wrong = scratch.0.join("wrong-model.bin");
        std::fs::write(&wrong, b"truncated")?;
        let error = install_model_file(&wrong, &installed, &Cancel::default(), bytes.len() as u64, &checksum)
            .unwrap_err();
        assert!(error.to_string().contains("incomplete"));
        assert_eq!(std::fs::read(&installed)?, bytes, "a bad retry must not replace the verified model");

        let collision = scratch.0.join("models").join("collision.bin");
        std::fs::write(&collision, b"different existing file")?;
        let error = install_model_file(&fixture, &collision, &Cancel::default(), bytes.len() as u64, &checksum)
            .unwrap_err();
        assert!(format!("{error:#}").contains("conflicts"));
        assert_eq!(std::fs::read(&collision)?, b"different existing file");
        Ok(())
    }

    #[test]
    fn cancelled_or_bad_checksum_fixture_is_never_published() -> Result<()> {
        let scratch = Scratch::new("whisper-reject");
        let fixture = scratch.0.join("fixture-model.bin");
        let installed = scratch.0.join("models").join(WHISPER_MODEL_FILE);
        std::fs::create_dir_all(installed.parent().unwrap())?;
        let bytes = b"fixture-only bytes";
        std::fs::write(&fixture, bytes)?;
        let cancelled = Cancel::default();
        cancelled.cancel();
        let err = install_model_file(&fixture, &installed, &cancelled, bytes.len() as u64,
            &sha256_file(&fixture, &Cancel::default())?).unwrap_err();
        assert!(plastic_media::cancel::is_cancelled(&err));
        assert!(!installed.exists());

        let err = install_model_file(&fixture, &installed, &Cancel::default(), bytes.len() as u64,
            "0".repeat(64).as_str()).unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"));
        assert!(!installed.exists());
        Ok(())
    }

    fn project_with_caption(text: &str) -> Project {
        serde_json::from_value(serde_json::json!({
            "id": "project", "name": "fixture", "canvas": {
                "width": 640, "height": 360, "fps": 30, "sample_rate": 48000,
            }, "media": {}, "tracks": [{
                "id": "captions", "name": "Captions", "kind": "caption", "visible": true,
                "muted": false, "items": [{
                    "id": "speech", "name": "Speech", "start": 0, "end": 1000,
                    "type": "caption", "text": text, "words": [],
                    "style": {"preset": "classic", "position": null,
                        "highlight": "#FFFFFF", "opacity": 1.0},
                }],
            }],
        })).unwrap()
    }

    #[test]
    fn setup_recovery_adds_transcription_without_replacing_existing_captions() -> Result<()> {
        let base = project_with_caption("Keep my edits");
        let staged = project_with_caption("New transcription");
        let next = take_captions(&base, staged, true)?;
        assert_eq!(next.tracks.len(), 2);
        assert_eq!(next.tracks[0].items[0].id, "speech");
        assert!(matches!(&next.tracks[0].items[0].content,
            plastic_core::model::Content::Caption { text, .. } if text == "Keep my edits"));
        assert_eq!(next.tracks[1].name, "Captions (transcription 2)");
        assert_ne!(next.tracks[1].id, next.tracks[0].id);
        assert_ne!(next.tracks[1].items[0].id, next.tracks[0].items[0].id);
        assert!(matches!(&next.tracks[1].items[0].content,
            plastic_core::model::Content::Caption { text, .. } if text == "New transcription"));
        Ok(())
    }
}

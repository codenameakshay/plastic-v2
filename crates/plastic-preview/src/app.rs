//! Agent protocol (one editor per project).
//!
//! The editor atomically replaces `<project>/.plastic/app.json` on state changes,
//! at most four times per second. Fields: pid, playhead (seconds), frame,
//! selection (item id or null), playing, dirty, revision (first 12 hex digits
//! of SHA-256 of project.json, matching `plastic source`), exporting (null or
//! {progress: 0..1, out: path}), last_command (integer id or null), status.
//!
//! Write `.plastic/command.json` through a temp file + rename:
//! {"id": 42, "cmd": "seek", "at": 3.5}. Commands: seek (finite, nonnegative
//! seconds), play, pause, select (item id, or null to clear), reload (takes
//! disk, discards unsaved edits), save, keep_yours (saves this window's version of
//! conflicting items), take_theirs (takes the saved version of them), sleep, wake,
//! snapshot, close, discard_close, and export. A save is over when `saving` is
//! false; command_error then says why it failed.
//! Chat takes a prompt and optional agent, model, and effort. Include the
//! live chat_session from app.json. The latest report appears in chat_result.
//! While chat_status.status is awaiting_answer, chat_answer takes answers
//! (one text per question in chat_status.pending_question).
//! Wait for app.json.last_command == id before
//! sending another command. IDs must increase within an editor session.
//! The editor claims and deletes the command file, then acknowledges its id.
//! A rejected command sets status without changing the requested state.
//! Check pid liveness: app.json is a snapshot, not a process-liveness promise.

use anyhow::{Context, Result, bail};
use plastic_core::{model::{Project, ProjectFile}, time::Time};
use serde_json::Value;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

#[cfg(test)]
#[path = "w1_ui_wiring_mailbox.rs"]
mod w1_ui_wiring_mailbox;

pub fn atomic_json(path: &Path, value: &Value) -> Result<()> {
    atomic_bytes(path, &serde_json::to_vec(value)?)
}

pub(crate) fn atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().context("JSON parent")?;
    std::fs::create_dir_all(parent)?;
    anyhow::ensure!(parent.symlink_metadata()?.is_dir(), "JSON parent must be a real directory");
    let temp = parent.join(format!(
        ".app-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    publish_staged(path, &temp, bytes)
}

fn publish_staged(path: &Path, temp: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

pub fn read_project(dir: &Path) -> Result<(Project, String)> {
    let (project, revision) = Project::load_revision(dir)?;
    super::validate_fps(project.canvas.fps)?;
    plastic_core::compat::check_project(&project)?;
    Ok((project, revision))
}

#[derive(Debug, PartialEq)]
pub enum Command {
    Seek(f64),
    Play(Option<plastic_core::preview_rate::PreviewRate>),
    Pause,
    Select(Option<String>),
    Reload,
    Save,
    KeepYours,
    TakeTheirs,
    Sleep,
    Wake,
    Close,
    DiscardClose,
    Export(PathBuf),
    Snapshot,
    Chat(ChatRequest),
    ChatStop,
    ChatAnswer(ChatAnswer),
    ProofAddTitle,
    ProofChat(ChatAction),
    ProofSelectMany(Vec<String>),
    ProofTimeline(ProofTimeline),
    EditorAction(EditorAction),
}

#[derive(Debug, PartialEq)]
pub enum ChatAction {
    Draft { text: String },
    Attach { path: PathBuf },
    Scroll { fraction: f32 },
}

#[derive(Debug, PartialEq)]
pub(crate) enum ProofTimeline {
    Shortcut(&'static str),
    SelectGap { track: String, at: Time, menu: bool },
    ClipMenu(String),
    ReplacementSeek(Time),
    IngestMedia(PathBuf),
}

fn parse_timeline_proof(value: &Value) -> Result<ProofTimeline> {
    Ok(match value["action"].as_str() {
        Some("shortcut") => ProofTimeline::Shortcut(match value["key"].as_str() {
            Some("m") => "m",
            Some("t") => "t",
            Some("delete") => "delete",
            Some("u") => "u",
            Some("shift-s") => "shift-s",
            _ => bail!("timeline proof key is not supported"),
        }),
        Some("select_gap") => {
            let track = value["track"].as_str().filter(|id| !id.is_empty())
                .context("select gap needs a track ID")?;
            let at = value["at"].as_f64().and_then(Time::try_from_secs)
                .filter(|at| *at >= Time::ZERO).context("select gap needs a nonnegative time")?;
            let menu = value["menu"].as_bool().context("select gap needs a menu choice")?;
            ProofTimeline::SelectGap { track: track.to_owned(), at, menu }
        }
        Some("clip_menu") => ProofTimeline::ClipMenu(value["item"].as_str()
            .filter(|id| !id.is_empty()).context("clip menu needs an item ID")?.into()),
        Some("replacement_seek") => ProofTimeline::ReplacementSeek(value["at"].as_f64()
            .and_then(Time::try_from_secs).context("replacement seek needs a valid time")?),
        Some("ingest_media") => ProofTimeline::IngestMedia(value["file"].as_str()
            .filter(|name| !name.is_empty()).context("ingest needs a project-relative source")?.into()),
        _ => bail!("unknown timeline proof action"),
    })
}

fn parse_chat_action(v: &Value) -> Result<ChatAction> {
    Ok(match v["action"].as_str().context("chat action needs a name")? {
        "draft" => ChatAction::Draft { text: v["text"].as_str().context("draft needs text")?.into() },
        "attach" => ChatAction::Attach { path: v["path"].as_str().context("attach needs a path")?.into() },
        "scroll" => ChatAction::Scroll { fraction: v["fraction"].as_f64()
            .filter(|fraction| (0.0..=1.0).contains(fraction))
            .context("scroll needs a fraction between 0 and 1")? as f32 },
        action => bail!("unknown chat action: {action}"),
    })
}

#[derive(Debug, PartialEq)]
pub(crate) struct ChatRequest {
    pub prompt: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub receipt: Option<String>,
}

fn parse_chat(value: &Value) -> Result<ChatRequest> {
    let field = |key: &str| {
        value.get(key).map(|value| {
            value.as_str().filter(|text| !text.trim().is_empty()).map(str::to_owned)
                .with_context(|| format!("chat {key} must be nonempty text"))
        }).transpose()
    };
    let prompt = field("prompt")?.context("chat needs a prompt")?;
    anyhow::ensure!(prompt.trim().len() <= 32 * 1024, "The message exceeds 32 KB. Shorten it and retry.");
    let agent = field("agent")?;
    anyhow::ensure!(agent.as_deref().is_none_or(|agent| matches!(agent, "claude" | "codex")),
        "chat agent must be claude or codex");
    let receipt = field("receipt")?;
    anyhow::ensure!(receipt.as_deref().is_none_or(|name| {
        name.starts_with("plastic-cli-") && name.len() <= 100
            && name.bytes().all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase() || byte == b'-')
    }), "invalid chat receipt");
    Ok(ChatRequest { prompt, agent, model: field("model")?, effort: field("effort")?, receipt })
}

#[derive(Debug, PartialEq)]
pub struct ChatAnswer {
    pub answers: Vec<String>,
    pub question_id: Option<String>,
    pub turn_id: Option<String>,
}

fn parse_chat_answer(value: &Value) -> Result<ChatAnswer> {
    let answers = value["answers"]
        .as_array()
        .filter(|answers| !answers.is_empty())
        .context("chat answer needs answers")?
        .iter()
        .map(|answer| {
            answer
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
                .context("each chat answer must be nonempty text")
        })
        .collect::<Result<_>>()?;
    let optional = |key: &str| {
        value
            .get(key)
            .filter(|field| !field.is_null())
            .map(|field| {
                field
                    .as_str()
                    .filter(|text| !text.trim().is_empty())
                    .map(str::to_owned)
                    .with_context(|| format!("chat answer {key} must be nonempty text"))
            })
            .transpose()
    };
    Ok(ChatAnswer {
        answers,
        question_id: optional("question_id")?,
        turn_id: optional("turn_id")?,
    })
}

fn chat_session_key() -> Result<String> {
    use std::io::Read;
    let mut key = [0_u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut key)?;
    Ok(key.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[derive(Debug, PartialEq)]
pub enum EditorAction {
    AddTitle,
    Save,
    Undo,
    Redo,
    Close,
    KeepEditing,
    DiscardChanges,
    Zoom { factor: f32 },
    Export { path: Option<String> },
    RetryExport,
    DismissExport,
    RelinkMedia { id: String, path: String },
    RelinkFolder { path: String },
    ExportFrame,
    ExportFrameMenu,
    ExportFrameShortcut,
    ProjectMenu { title: String, paths: Vec<PathBuf>, query: Option<String>, key: Option<String> },
    ActivateControl { control: String },
    ScrollInspector { fraction: f32 },
    SubmitPrompt { text: String },
    Transcribe,
    CaptionColor { id: String, color: String },
    CaptionWordEnd { id: String, index: usize, seconds: f64 },
}

fn parse_editor_action(v: &Value) -> Result<EditorAction> {
    use EditorAction::*;
    let text = |key| v[key].as_str().map(str::to_owned).with_context(|| format!("{key} needs text"));
    let number = |key| v[key].as_f64().with_context(|| format!("{key} needs a number"));
    Ok(match v["action"].as_str().context("editor action needs a name")? {
        "add_title" => AddTitle,
        "save" => Save,
        "undo" => Undo,
        "redo" => Redo,
        "close" => Close,
        "keep_editing" => KeepEditing,
        "discard_changes" => DiscardChanges,
        "zoom" => Zoom { factor: number("factor")? as f32 },
        "export" => Export { path: v.get("path").map(|_| text("path")).transpose()? },
        "retry_export" => RetryExport,
        "dismiss_export" => DismissExport,
        "relink_media" => RelinkMedia { id: text("media")?, path: text("path")? },
        "relink_folder" => RelinkFolder { path: text("path")? },
        "export_frame" => ExportFrame,
        "export_frame_menu" => ExportFrameMenu,
        "export_frame_shortcut" => ExportFrameShortcut,
        "project_menu" => ProjectMenu {
            title: text("title")?,
            paths: v.get("paths").map(|paths| {
                serde_json::from_value::<Vec<PathBuf>>(paths.clone()).context("expected menu fixture paths")
            }).transpose()?.unwrap_or_default(),
            query: v.get("query").map(|_| text("query")).transpose()?,
            key: v.get("key").map(|_| text("key")).transpose()?,
        },
        "activate_control" => ActivateControl { control: text("control")? },
        "scroll_inspector" => {
            let fraction = number("fraction")?;
            anyhow::ensure!((0.0..=1.0).contains(&fraction), "scroll needs a fraction between 0 and 1");
            ScrollInspector { fraction: fraction as f32 }
        }
        "submit_prompt" => SubmitPrompt { text: text("text")? },
        "transcribe" => Transcribe,
        "caption_color" => CaptionColor { id: text("item")?, color: text("color")? },
        "caption_word_end" => CaptionWordEnd {
            id: text("item")?,
            index: v["index"].as_u64().and_then(|n| usize::try_from(n).ok()).context("index needs an unsigned integer")?,
            seconds: number("seconds")?,
        },
        action => bail!("unknown editor action: {action}"),
    })
}

pub fn proof_build() -> bool {
    option_env!("PLASTIC_BUILD_R4_PROOF") == Some("1")
}

fn parse_command(v: &Value, proof_edits: bool) -> Result<Command> {
    Ok(match v["cmd"].as_str().context("command needs cmd")? {
        "seek" => {
            let at = v["at"]
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .context("seek needs finite at >= 0")?;
            Command::Seek(at)
        }
        "play" => Command::Play(v.get("rate").cloned().map(serde_json::from_value).transpose()?),
        "pause" => Command::Pause,
        "select" => Command::Select(if v["item"].is_null() {
            None
        } else {
            Some(
                v["item"]
                    .as_str()
                    .context("select needs item id or null")?
                    .into(),
            )
        }),
        "reload" => Command::Reload,
        "save" => Command::Save,
        "keep_yours" => Command::KeepYours,
        "take_theirs" => Command::TakeTheirs,
        "sleep" => Command::Sleep,
        "wake" => Command::Wake,
        "close" => Command::Close,
        "discard_close" => Command::DiscardClose,
        "export" => {
            let out = PathBuf::from(v["out"].as_str().context("export needs an output path")?);
            anyhow::ensure!(out.is_absolute() && out.file_name().is_some(), "export needs an absolute output file");
            Command::Export(out)
        }
        "snapshot" => Command::Snapshot,
        "chat" => Command::Chat(parse_chat(v)?),
        "chat_stop" => Command::ChatStop,
        "chat_answer" => Command::ChatAnswer(parse_chat_answer(v)?),
        "proof_add_title" if proof_edits => Command::ProofAddTitle,
        "proof_chat" if proof_edits => {
            v["pid"].as_u64().context("chat action needs the proof editor pid")?;
            Command::ProofChat(parse_chat_action(v)?)
        }
        "proof_select_many" if proof_edits => {
            v["pid"].as_u64().context("multi-selection needs the proof editor pid")?;
            let ids = v["items"].as_array().context("multi-selection needs an array of item ids")?
                .iter().map(|id| id.as_str().filter(|id| !id.is_empty()).map(str::to_owned)
                    .context("multi-selection needs nonempty item ids"))
                .collect::<Result<Vec<_>>>()?;
            Command::ProofSelectMany(ids)
        }
        "proof_timeline" if proof_edits => {
            v["pid"].as_u64().context("timeline action needs the proof editor pid")?;
            Command::ProofTimeline(parse_timeline_proof(v)?)
        }
        "editor_action" if proof_edits => {
            v["pid"].as_u64().context("editor action needs the proof editor pid")?;
            Command::EditorAction(parse_editor_action(v)?)
        }
        other => bail!("unknown app command: {other}"),
    })
}

type ProjectStamp = Option<(SystemTime, u64)>;

/// The model of each agent for new conversations. The window writes `app.json` whole, so a choice that the phone
/// service made there would be lost. Both use this file instead.
const CHAT_MODELS: &str = ".plastic/chat-models.json";

pub(crate) fn chat_models(dir: &Path) -> Value {
    let read = |name: &str| std::fs::read(dir.join(name)).ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    read(CHAT_MODELS).filter(Value::is_object)
        .or_else(|| read(".plastic/app.json").map(|state| state["chat_models"].clone()).filter(Value::is_object))
        .unwrap_or_else(|| serde_json::json!({}))
}

pub(crate) fn set_chat_model(dir: &Path, provider: &str, choice: Value) -> Result<Value> {
    let mut all = chat_models(dir);
    all[provider] = choice;
    atomic_json(&dir.join(CHAT_MODELS), &all)?;
    Ok(all)
}

pub(crate) fn chat_models_stamp(dir: &Path) -> ProjectStamp {
    let meta = std::fs::metadata(dir.join(CHAT_MODELS)).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

struct DiskRead {
    base_revision: String,
    stamp: ProjectStamp,
    result: Receiver<Result<(Project, String)>>,
}

pub struct AppFiles {
    dir: PathBuf,
    stamp: ProjectStamp,
    polled: Instant,
    disk_read: Option<DiskRead>,
    published: Instant,
    previous: Option<Value>,
    pub chat_models: Value,
    chat_models_stamp: ProjectStamp,
    chat_session: String,
    pub(crate) chat_result: Option<Value>,
    pub(crate) chat_status: Option<Value>,
    command_polled: Instant,
    pub revision: String,
    pub last_command: Option<u64>,
    pub command_error: Option<String>,
    /// A save from the mailbox still waits for the check of its graphics.
    pub saving: bool,
    /// The mailbox asked to close without saving.
    pub discard_close: bool,
    proof_edits: bool,
}

impl AppFiles {
    pub(crate) fn check_state_directory(dir: &Path) -> Result<()> {
        let state = dir.join(".plastic");
        match state.symlink_metadata() {
            Ok(meta) => anyhow::ensure!(meta.is_dir(), "Project state must be a real directory"),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        }
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<(Self, Project)> {
        let stamp = Self::stamp(dir);
        let (project, revision) = read_project(dir)?;
        Self::open_snapshot(dir, stamp, project, revision)
    }

    fn open_snapshot(
        dir: &Path,
        mut stamp: ProjectStamp,
        mut project: Project,
        mut revision: String,
    ) -> Result<(Self, Project)> {
        if plastic_core::matte::bind_legacy_mattes(&mut project) > 0 {
            if let Err(error) = plastic_core::history::save_with_history_if_revision_as(
                &project,
                dir,
                "bind legacy behind-subject mattes",
                Some(&revision),
                None,
            ) {
                eprintln!("could not bind legacy cutouts: {error:#}");
            }
            stamp = Self::stamp(dir);
            (project, revision) = read_project(dir)?;
        }
        Ok((
            Self {
                dir: dir.into(),
                stamp,
                polled: Instant::now() - Duration::from_secs(1),
                disk_read: None,
                published: Instant::now() - Duration::from_secs(1),
                previous: None,
                chat_models_stamp: chat_models_stamp(dir),
                chat_models: chat_models(dir),
                chat_session: chat_session_key()?,
                chat_result: None,
                chat_status: None,
                command_polled: Instant::now() - Duration::from_secs(1),
                revision,
                last_command: None,
                command_error: None,
                saving: false,
                discard_close: false,
                proof_edits: false,
            },
            project,
        ))
    }

    fn stamp(dir: &Path) -> ProjectStamp {
        let m = std::fs::metadata(dir.join("project.json")).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    pub fn watch_disk(&mut self) -> Result<Option<Project>> {
        if let Some(read) = self.disk_read.take() {
            return match read.result.try_recv() {
                Ok(result) => {
                    if read.base_revision != self.revision || read.stamp != Self::stamp(&self.dir) {
                        return Ok(None);
                    }
                    let (project, revision) = result?;
                    self.stamp = read.stamp;
                    Ok(self.observe_disk(project, revision))
                }
                Err(TryRecvError::Empty) => {
                    self.disk_read = Some(read);
                    Ok(None)
                }
                Err(TryRecvError::Disconnected) => bail!("Project read worker stopped"),
            };
        }
        if self.polled.elapsed() < Duration::from_millis(500) {
            return Ok(None);
        }
        self.polled = Instant::now();
        let stamp = Self::stamp(&self.dir);
        if stamp != self.stamp {
            let (send, result) = mpsc::sync_channel(1);
            let dir = self.dir.clone();
            // A project writer can hold the snapshot lock while the editor handles input.
            std::thread::Builder::new().name("plastic-watch-project".into()).spawn(move || {
                let _ = send.send(read_project(&dir));
            })?;
            self.disk_read = Some(DiskRead { base_revision: self.revision.clone(), stamp, result });
        }
        Ok(None)
    }

    pub fn disk(&mut self, force: bool) -> Result<Option<Project>> {
        if !force && self.polled.elapsed() < Duration::from_millis(500) {
            return Ok(None);
        }
        self.polled = Instant::now();
        let stamp = Self::stamp(&self.dir);
        if !force && stamp == self.stamp {
            return Ok(None);
        }
        let (project, revision) = read_project(&self.dir)?;
        self.stamp = stamp;
        Ok(self.observe_disk(project, revision))
    }

    pub fn observe_disk(&mut self, project: Project, revision: String) -> Option<Project> {
        if revision == self.revision {
            return None;
        }
        self.revision = revision;
        Some(project)
    }

    /// Record the bytes WE saved, not a concurrent writer's newer revision.
    /// The next poll must still read disk before it considers that revision seen.
    pub fn saved(&mut self, project: &Project) -> Result<()> {
        let file = ProjectFile::new(project.clone());
        self.revision = plastic_core::merge::revision(&serde_json::to_vec_pretty(&file)?);
        self.stamp = None;
        self.polled = Instant::now() - Duration::from_secs(1);
        Ok(())
    }

    pub fn command(&mut self) -> Result<Option<Command>> {
        if self.command_polled.elapsed() < Duration::from_millis(100) {
            return Ok(None);
        }
        self.command_polled = Instant::now();
        Self::check_state_directory(&self.dir)?;
        let pending = self.dir.join(".plastic/command.json");
        let claimed = self
            .dir
            .join(format!(".plastic/.command-{}.json", std::process::id()));
        match std::fs::rename(&pending, &claimed) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let bytes = (|| {
            anyhow::ensure!(claimed.symlink_metadata()?.is_file(), "Mailbox command must be a regular file");
            Ok::<_, anyhow::Error>(std::fs::read(&claimed)?)
        })();
        let _ = std::fs::remove_file(&claimed);
        let v: Value = serde_json::from_slice(&bytes?)?;
        let id = v["id"].as_u64().context("command needs integer id")?;
        if v["pid"]
            .as_u64()
            .is_some_and(|pid| pid != u64::from(std::process::id()))
        {
            return Ok(None);
        }
        if self.last_command.is_some_and(|previous| id <= previous) {
            return Ok(None);
        }
        // A project can arrive with a mailbox file already in it. Reject
        // Chat commands placed there before this window published its session.
        if matches!(v["cmd"].as_str(), Some("chat" | "chat_stop" | "chat_answer")) {
            anyhow::ensure!(v["chat_session"].as_str() == Some(&self.chat_session),
                "Chat needs the current editor session.");
        }
        self.last_command = Some(id);
        self.command_error = None;
        parse_command(&v, self.proof_edits).inspect_err(|error| {
            self.command_error = Some(format!("{error:#}"));
        }).map(Some)
    }

    pub fn enable_proof_edits(&mut self, capture_only: bool) {
        self.proof_edits = capture_only && proof_build();
    }

    /// A private request directory belongs to the waiting client. If it has
    /// already timed out, do not recreate it or leave a snapshot behind.
    pub fn reply_snapshot(&self, project: &Project, playhead: f64) -> Result<()> {
        use std::io::Write;

        let id = self
            .last_command
            .context("snapshot requires a command id")?;
        let dir = self.dir.join(format!(".plastic/live-look-{id}"));
        let metadata = dir.symlink_metadata()?;
        anyhow::ensure!(
            metadata.is_dir() && metadata.permissions().mode() & 0o777 == 0o700,
            "snapshot reply directory must be private"
        );
        let path = dir.join("snapshot.json");
        let metadata = path.symlink_metadata()?;
        anyhow::ensure!(
            metadata.is_file() && metadata.permissions().mode() & 0o777 == 0o600,
            "snapshot reply file must be private"
        );
        // The client creates the file. A late reply can never race cleanup by
        // creating a new directory entry, even if it opens the file in time.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)?;
        let mut reply = std::io::BufWriter::new(file);
        serde_json::to_writer(&mut reply, &(playhead, project))?;
        reply.flush()?;
        Ok(())
    }

    pub fn publish_due(&self) -> bool {
        self.published.elapsed() >= Duration::from_millis(250)
    }

    pub fn close_permit(&self) -> Option<std::fs::File> {
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true)
            .open(self.dir.join(".plastic/command.lock")).ok()?;
        lock.try_lock().ok()?;
        Some(lock)
    }

    pub fn save_chat_model(&mut self, provider: &str, choice: Value) -> Result<()> {
        let models = set_chat_model(&self.dir, provider, choice)?;
        let mut snapshot = self
            .previous
            .clone()
            .unwrap_or_else(|| serde_json::json!({}));
        snapshot["chat_models"] = models.clone();
        atomic_json(&self.dir.join(".plastic/app.json"), &snapshot)?;
        self.chat_models = models;
        Ok(())
    }

    pub fn publish(&mut self, mut value: Value) -> Result<()> {
        if !self.publish_due() {
            return Ok(());
        }
        // Throttle building/inspecting the context even if it has not changed.
        self.published = Instant::now();
        // The phone can choose a model too.
        let stamp = chat_models_stamp(&self.dir);
        if stamp != self.chat_models_stamp {
            self.chat_models_stamp = stamp;
            self.chat_models = chat_models(&self.dir);
        }
        if self
            .chat_models
            .as_object()
            .is_some_and(|models| !models.is_empty())
        {
            value["chat_models"] = self.chat_models.clone();
        }
        if let Some(report) = &self.chat_result {
            value["chat_result"] = report.clone();
        }
        if let Some(status) = &self.chat_status {
            value["chat_status"] = status.clone();
        }
        value["chat_session"] = serde_json::json!(self.chat_session);
        if self.previous.as_ref() == Some(&value) {
            return Ok(());
        }
        atomic_json(&self.dir.join(".plastic/app.json"), &value)?;
        self.previous = Some(value);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mailbox_refuses_redirected_state_without_claiming_a_command() {
        let dir = scratch();
        let other = scratch();
        let (mut files, _) = AppFiles::open(&dir).unwrap();
        let pending = other.join("command.json");
        let command = br#"{"cmd":"seek","id":7,"at":1}"#;
        std::fs::write(&pending, command).unwrap();
        std::fs::rename(dir.join(".plastic"), dir.join(".plastic-before")).unwrap();
        std::os::unix::fs::symlink(&other, dir.join(".plastic")).unwrap();
        assert!(files.command().is_err());
        assert_eq!(std::fs::read(pending).unwrap(), command);
        assert!(files.last_command.is_none());
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    #[test]
    fn occupied_staging_name_preserves_both_files() {
        let dir = scratch();
        let target = dir.join("project.json");
        let before = std::fs::read(&target).unwrap();
        let occupied = dir.join("occupied.tmp");
        std::fs::write(&occupied, b"another writer").unwrap();
        assert!(publish_staged(&target, &occupied, b"replacement").is_err());
        assert_eq!(std::fs::read(target).unwrap(), before);
        assert_eq!(std::fs::read(occupied).unwrap(), b"another writer");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_preferences_can_be_saved_after_a_corrupt_app_snapshot() {
        let dir = scratch();
        let path = dir.join(".plastic/app.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ corrupt JSON").unwrap();
        let (mut files, _) = AppFiles::open(&dir).unwrap();
        assert_eq!(files.chat_models, json!({}));
        files.publish(json!({"frame": 7})).unwrap();
        files
            .save_chat_model("codex", json!({"model": "example-model"}))
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap(),
            json!({"frame": 7, "chat_session": files.chat_session, "chat_models": {"codex": {"model": "example-model"}}}),
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn incompatible_disk_revision_is_not_accepted_by_the_watcher() {
        let dir = scratch();
        let (mut files, _) = AppFiles::open(&dir).unwrap();
        let revision = files.revision.clone();
        let path = dir.join("project.json");
        let mut value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        value["required_features"] = json!(["future-clip-v2"]);
        let bytes = serde_json::to_vec_pretty(&value).unwrap();
        std::fs::write(&path, &bytes).unwrap();

        let error = files.disk(true).unwrap_err();
        assert!(error.is::<plastic_core::compat::IncompatibleProject>(), "{error:#}");
        assert_eq!(files.revision, revision);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_models_survive_publication_and_project_reopen() {
        let dir = scratch();
        let other = scratch();
        let (mut files, _) = AppFiles::open(&dir).unwrap();
        let claude = json!({"model": "opus", "effort": "high"});
        let codex = json!({"model": "gpt-5.4", "effort": "medium"});
        files.publish(json!({"frame": 2})).unwrap();
        files.save_chat_model("claude", claude.clone()).unwrap();
        files.save_chat_model("codex", codex.clone()).unwrap();
        let saved: Value =
            serde_json::from_slice(&std::fs::read(dir.join(".plastic/app.json")).unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({"frame":2, "chat_session": files.chat_session, "chat_models":{"claude":claude, "codex":codex}})
        );
        let (mut reopened, _) = AppFiles::open(&dir).unwrap();
        assert_eq!(reopened.chat_models, saved["chat_models"]);
        reopened.publish(json!({"frame": 3})).unwrap();
        let saved: Value =
            serde_json::from_slice(&std::fs::read(dir.join(".plastic/app.json")).unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({"frame":3, "chat_session": reopened.chat_session, "chat_models":{"claude":claude, "codex":codex}})
        );
        assert_eq!(AppFiles::open(&other).unwrap().0.chat_models, json!({}));
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    #[test]
    fn commands_parse_payloads_and_reject_bad_seek() {
        assert_eq!(
            parse_command(&json!({"cmd":"seek","at":2.5}), false).unwrap(),
            Command::Seek(2.5)
        );
        assert_eq!(
            parse_command(&json!({"cmd":"select","item":"title"}), false).unwrap(),
            Command::Select(Some("title".into()))
        );
        assert!(parse_command(&json!({"cmd":"seek","at":-1}), false).is_err());
        assert!(parse_command(&json!({"cmd":"seek"}), false).is_err());
    }

    #[test]
    fn chat_answer_parses_optional_ids_and_rejects_invalid_fields() {
        assert_eq!(
            parse_command(&json!({"cmd": "chat_answer", "answers": ["Desktop"]}), false).unwrap(),
            Command::ChatAnswer(ChatAnswer {
                answers: vec!["Desktop".into()],
                question_id: None,
                turn_id: None,
            })
        );
        assert_eq!(
            parse_command(
                &json!({
                    "cmd": "chat_answer",
                    "answers": ["Desktop", "Notes"],
                    "question_id": "claude:ask-1",
                    "turn_id": "42",
                }),
                false,
            )
            .unwrap(),
            Command::ChatAnswer(ChatAnswer {
                answers: vec!["Desktop".into(), "Notes".into()],
                question_id: Some("claude:ask-1".into()),
                turn_id: Some("42".into()),
            })
        );
        assert_eq!(
            parse_command(
                &json!({
                    "cmd": "chat_answer",
                    "answers": ["Desktop"],
                    "question_id": null,
                    "turn_id": null,
                }),
                false,
            )
            .unwrap(),
            Command::ChatAnswer(ChatAnswer {
                answers: vec!["Desktop".into()],
                question_id: None,
                turn_id: None,
            })
        );
        for invalid in [
            json!({"cmd": "chat_answer"}),
            json!({"cmd": "chat_answer", "answers": []}),
            json!({"cmd": "chat_answer", "answers": ["   "]}),
            json!({"cmd": "chat_answer", "answers": ["Desktop"], "question_id": ""}),
            json!({"cmd": "chat_answer", "answers": ["Desktop"], "question_id": "  "}),
            json!({"cmd": "chat_answer", "answers": ["Desktop"], "question_id": 7}),
            json!({"cmd": "chat_answer", "answers": ["Desktop"], "turn_id": ""}),
            json!({"cmd": "chat_answer", "answers": ["Desktop"], "turn_id": "  "}),
            json!({"cmd": "chat_answer", "answers": ["Desktop"], "turn_id": 42}),
        ] {
            assert!(parse_command(&invalid, false).is_err(), "{invalid}");
        }
    }

    #[test]
    fn editor_play_accepts_only_supported_numeric_rates() {
        use plastic_core::preview_rate::PreviewRate;
        assert_eq!(parse_command(&json!({"cmd":"play"}), false).unwrap(), Command::Play(None));
        for rate in PreviewRate::ALL {
            assert_eq!(parse_command(&json!({"cmd":"play","rate":rate.multiplier()}), false).unwrap(),
                Command::Play(Some(rate)));
        }
        for rate in [json!(1.1), json!("2"), json!(null)] {
            assert!(parse_command(&json!({"cmd":"play","rate":rate}), false).is_err());
        }
    }

    #[test]
    fn inspector_scroll_accepts_only_proof_commands_with_bounded_offsets() {
        let scroll = |fraction| json!({"cmd":"editor_action","pid":1,"action":"scroll_inspector","fraction":fraction});
        assert_eq!(parse_command(&scroll(0.5), true).unwrap(),
            Command::EditorAction(EditorAction::ScrollInspector { fraction: 0.5 }));
        assert!(parse_command(&scroll(0.5), false).is_err());
        assert!(parse_command(&scroll(-0.1), true).is_err());
        assert!(parse_command(&scroll(1.1), true).is_err());
    }

    #[test]
    fn chat_rejects_a_prompt_left_by_a_previous_window_session() {
        let dir = scratch();
        let (prior, _) = AppFiles::open(&dir).unwrap();
        let (mut files, _) = AppFiles::open(&dir).unwrap();
        let path = dir.join(".plastic/command.json");
        let mut command = json!({"id": u64::MAX, "cmd": "chat", "prompt": "edit the title",
            "chat_session": prior.chat_session});
        atomic_json(&path, &command).unwrap();
        assert!(files.command().unwrap_err().to_string().contains("current editor session"));
        assert_eq!(files.last_command, None);
        command["id"] = json!(1);
        command["chat_session"] = json!(files.chat_session);
        atomic_json(&path, &command).unwrap();
        files.command_polled = Instant::now() - Duration::from_secs(1);
        assert!(matches!(files.command().unwrap(), Some(Command::Chat(request)) if request.prompt == "edit the title"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn close_permit_waits_for_the_mailbox_reader() {
        let dir = scratch();
        let (app, _) = AppFiles::open(&dir).unwrap();
        let path = dir.join(".plastic");
        std::fs::create_dir_all(&path).unwrap();
        let reader = std::fs::OpenOptions::new().write(true).create_new(true)
            .open(path.join("command.lock")).unwrap();
        reader.try_lock().unwrap();
        let refused_while_unread = app.close_permit().is_none();
        drop(reader);
        let allowed_after_read = app.close_permit().is_some();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(refused_while_unread);
        assert!(allowed_after_read);
    }

    fn scratch() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = loop {
            let candidate = std::env::temp_dir().join(format!(
                "plastic-app-test-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ));
            match std::fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create app test directory: {error}"),
            }
        };
        let p: Project = serde_json::from_value(json!({"id":"p","name":"A","canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},"media":{},"tracks":[]})).unwrap();
        p.save(&dir).unwrap();
        dir
    }

    fn legacy_cutout_project(dir: &Path) -> Project {
        use plastic_core::model::{
            Content, Item, Look, MatteRef, Media, MediaKind, Track, TrackKind,
        };
        use plastic_core::time::Time;
        let mut p = Project::load(dir).unwrap();
        let end = Time::from_millis(1_000);
        let camera = Item {
            id: "camera".into(),
            name: "Camera".into(),
            start: Time::ZERO,
            end,
            content: Content::Video {
                audio_source: None,
                media: "video".into(),
                src_in: Time::ZERO,
                audio: None,
                look: Look::default(),
                speed: Default::default(),
            },
            hidden: false,
            z_index: 0.0,
            unsupported: Default::default(),
        };
        let mut title = camera.clone();
        title.id = "title".into();
        title.content = Content::Text {
            text: "Title".into(),
            style: Default::default(),
            look: Look::default(),
        };
        title.unsupported.insert(
            "captionComposition".into(),
            json!({"mode": "behind-subject"}),
        );
        let mut cutout = camera.clone();
        cutout.id = "cutout".into();
        cutout.name = "Camera (cutout)".into();
        let Content::Video { look, .. } = &mut cutout.content else {
            unreachable!()
        };
        look.matte = Some(MatteRef {
            media: "matte-camera-1".into(),
            first: Time::ZERO,
            invert: false,
        });
        let track = |id: &str, name: &str, item| Track {
            id: id.into(),
            name: name.into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            items: vec![item],
            locked: false,
            solo: false,
            unsupported: Default::default(),
        };
        p.tracks = vec![
            track("cutout", "Cutout", cutout),
            track("title", "Title", title),
            track("video", "Video", camera),
        ];
        for (id, path) in [
            ("video", "camera.mp4"),
            ("matte-camera-1", "mattes/matte-camera-1.mkv"),
        ] {
            p.media.insert(
                id.into(),
                Media {
                    name: path.rsplit('/').next().unwrap().into(),
                    path: path.into(),
                    kind: MediaKind::Video {
                        width: 320,
                        height: 180,
                        duration: end,
                        has_audio: false,
                    },
                },
            );
        }
        p.save(dir).unwrap();
        p
    }

    #[test]
    fn opening_binds_generated_cutouts_from_older_builds() {
        let dir = scratch();
        let legacy = legacy_cutout_project(&dir);
        let transcript = br#"[{"text":"hi","start":0.1,"end":0.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();

        let (mut files, opened) = AppFiles::open(&dir).unwrap();

        assert!(
            opened.tracks[0].items[0].bound_matte().is_some(),
            "the editor opened an unbound legacy cutout"
        );
        assert_eq!(
            Project::load(&dir).unwrap(),
            opened,
            "the migration is saved"
        );
        assert_eq!(
            files.revision,
            plastic_core::merge::revision(&std::fs::read(dir.join("project.json")).unwrap())
        );
        assert_eq!(
            plastic_core::history::list(&dir).unwrap().len(),
            1,
            "one undoable step"
        );
        assert_eq!(
            std::fs::read(dir.join("transcript.json")).unwrap(),
            transcript
        );
        assert!(files.disk(true).unwrap().is_none());
        assert_eq!(plastic_core::history::undo(&dir, None).unwrap(), legacy);
        assert_eq!(files.disk(true).unwrap(), Some(legacy));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opening_uses_the_legacy_project_if_migration_cannot_record_history() {
        let dir = scratch();
        let legacy = legacy_cutout_project(&dir);
        std::fs::write(dir.join(".revs"), "unwritable history").unwrap();
        let (mut files, opened) = AppFiles::open(&dir).unwrap();
        assert_eq!(opened, legacy);
        assert!(files.disk(true).unwrap().is_none());
        assert_eq!(Project::load(&dir).unwrap(), legacy);
        assert_eq!(
            std::fs::read_to_string(dir.join(".revs")).unwrap(),
            "unwritable history"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stale_migration_opens_the_external_revision_without_overwriting_it() {
        let dir = scratch();
        let legacy = legacy_cutout_project(&dir);
        let stamp = AppFiles::stamp(&dir);
        let (_, revision) = read_project(&dir).unwrap();
        let mut external = legacy.clone();
        external.name = "Another writer".into();
        external.save(&dir).unwrap();

        let (mut files, opened) = AppFiles::open_snapshot(&dir, stamp, legacy, revision).unwrap();
        assert_eq!(opened, external);
        assert_eq!(Project::load(&dir).unwrap(), external);
        assert!(plastic_core::history::list(&dir).unwrap().is_empty());
        assert!(files.disk(true).unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opening_without_cutouts_does_not_write_a_revision() {
        let dir = scratch();
        let path = dir.join("project.json");
        let bytes = std::fs::read(&path).unwrap();
        let (files, opened) = AppFiles::open(&dir).unwrap();
        assert_eq!(opened, Project::from_bytes(&bytes).unwrap());
        assert_eq!(files.revision, plastic_core::merge::revision(&bytes));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(!dir.join(".revs").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disk_poll_reads_content_revision_and_retries_invalid_files() {
        let dir = scratch();
        let (mut files, _) = AppFiles::open(&dir).unwrap();
        let old = files.revision.clone();
        let mut p = Project::load(&dir).unwrap();
        p.name = "External".into();
        plastic_core::history::save_with_history(&p, &dir, "external").unwrap();
        assert_eq!(files.disk(true).unwrap().unwrap().name, "External");
        assert_ne!(files.revision, old);
        assert_eq!(
            files.revision,
            plastic_core::merge::revision(&std::fs::read(dir.join("project.json")).unwrap())
        );
        assert_eq!(files.disk(true).unwrap(), None);
        std::fs::write(dir.join("project.json"), "invalid").unwrap();
        assert!(files.disk(true).is_err());
        p.name = "Recovered".into();
        p.save(&dir).unwrap();
        assert_eq!(files.disk(true).unwrap().unwrap().name, "Recovered");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disk_watch_returns_while_a_writer_holds_the_project_lock() -> Result<()> {
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let fixture = Fixture(scratch());
        let dir = &fixture.0;
        let (mut files, mut project) = AppFiles::open(dir)?;
        project.name = "After the external save".into();
        project.save(dir)?;

        let writer = std::fs::OpenOptions::new().read(true).write(true).open(dir.join(".project.lock"))?;
        writer.lock()?;
        let (send, recv) = mpsc::sync_channel(1);
        let observer = std::thread::spawn(move || {
            let first = files.watch_disk();
            let second = files.watch_disk();
            let _ = send.send((files, first, second));
        });
        let observed = recv.recv_timeout(Duration::from_secs(5));
        drop(writer);
        observer.join().expect("watcher panicked");
        let (mut files, first, second) = observed.context("watcher waited on the project writer")?;
        assert!(first?.is_none() && second?.is_none());

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(reloaded) = files.watch_disk()? {
                assert_eq!(reloaded, project);
                break;
            }
            anyhow::ensure!(Instant::now() < deadline, "watcher did not publish the saved project");
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    #[test]
    fn inbox_is_consumed_once_and_context_is_atomic_and_change_throttled() {
        let dir = scratch();
        let (mut files, _) = AppFiles::open(&dir).unwrap();
        let path = dir.join(".plastic/command.json");
        atomic_json(&path, &json!({"id":7,"cmd":"seek","at":1.25})).unwrap();
        assert_eq!(files.command().unwrap(), Some(Command::Seek(1.25)));
        assert_eq!(files.last_command, Some(7));
        assert!(!path.exists());
        files
            .publish(json!({"frame":37,"selection":"clip"}))
            .unwrap();
        files
            .publish(json!({"frame":38,"selection":"other"}))
            .unwrap();
        let state: Value =
            serde_json::from_slice(&std::fs::read(dir.join(".plastic/app.json")).unwrap()).unwrap();
        assert_eq!(state, json!({"frame":37,"selection":"clip","chat_session":files.chat_session}));
        files.published = Instant::now() - Duration::from_secs(1);
        files
            .publish(json!({"frame":38,"selection":"other"}))
            .unwrap();
        let state: Value =
            serde_json::from_slice(&std::fs::read(dir.join(".plastic/app.json")).unwrap()).unwrap();
        assert_eq!(state, json!({"frame":38,"selection":"other","chat_session":files.chat_session}));
        files.command_polled = Instant::now() - Duration::from_secs(1);
        atomic_json(&path, &json!({"id":7,"cmd":"play"})).unwrap();
        assert_eq!(files.command().unwrap(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_bookkeeping_does_not_swallow_a_concurrent_external_revision() {
        let dir = scratch();
        let (mut files, mut ours) = AppFiles::open(&dir).unwrap();
        assert_eq!(ours.name, "A");
        ours.name = "Editor".into();
        ours.save(&dir).unwrap();
        let mut external = ours.clone();
        external.name = "External".into();
        external.save(&dir).unwrap();
        files.saved(&ours).unwrap();
        assert_eq!(files.disk(false).unwrap().unwrap().name, "External");
        // Opening also keeps the loaded base and revision from one file read.
        let (mut opened, loaded) = AppFiles::open(&dir).unwrap();
        assert_eq!(loaded.name, "External");
        external.name = "Changed during startup".into();
        external.save(&dir).unwrap();
        assert_eq!(
            opened.disk(false).unwrap().unwrap().name,
            "Changed during startup"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

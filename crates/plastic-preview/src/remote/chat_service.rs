//! The Mac app's chat, run by this service so the phone shares the same conversations,
//! models, skills, questions, queue, history and undo blocks as the Mac window.
use super::*;
use crate::chat::{
    self, Active, ComposerDraft, Conversation, ConversationExit, EditUndo, Model, PROVIDERS, Provider, Row,
    activity, attachments, dashboard,
    f2_provider_settings::{self as agents, Blocked},
    f2_questions::{Answer, Question},
    history, models, process, skills,
};
use crate::relink;
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Path as AxumPath, Query},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use std::collections::{BTreeSet, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::TryRecvError;
use std::time::SystemTime;

const MAX_MESSAGE_BYTES: usize = 32 * 1024;
const MAX_ATTACHMENT_BYTES: u64 = 500 * 1024 * 1024;
const MAX_FILE_TOKENS: usize = 4096;
const EMIT_INTERVAL: Duration = Duration::from_millis(100);
const IDLE_INTERVAL: Duration = Duration::from_millis(500);
const PROVIDER_REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const REMEMBERED: usize = 64;

#[derive(Default)]
pub(super) struct ChatHub {
    projects: Mutex<HashMap<String, ProjectChat>>,
    files: Mutex<FileTokens>,
}

/// Maps opaque random tokens to local files so the phone never sends or needs a filesystem path.
#[derive(Default)]
struct FileTokens {
    by_token: HashMap<String, (String, PathBuf)>,
    by_path: HashMap<(String, PathBuf), (Option<SystemTime>, String)>,
    order: VecDeque<String>,
}

impl FileTokens {
    fn issue(&mut self, project: &str, path: &Path) -> String {
        let key = (project.to_owned(), path.to_path_buf());
        // The phone keeps what it fetched by token, so a file that an agent writes again needs a new one.
        let changed = std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
        if let Some((at, existing)) = self.by_path.get(&key) && *at == changed && self.by_token.contains_key(existing) {
            return existing.clone();
        }
        while self.by_token.len() >= MAX_FILE_TOKENS {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some(old_key) = self.by_token.remove(&oldest)
                && self.by_path.get(&old_key).is_some_and(|(_, tok)| tok == &oldest)
            {
                self.by_path.remove(&old_key);
            }
        }
        let token = random_hex();
        self.by_path.insert(key, (changed, token.clone()));
        self.by_token.insert(token.clone(), (project.to_owned(), path.to_path_buf()));
        self.order.push_back(token.clone());
        token
    }

    fn resolve(&self, project: &str, token: &str) -> Option<PathBuf> {
        if !is_hex_32(token) {
            return None;
        }
        let (owner, path) = self.by_token.get(token)?;
        (owner == project && path.is_file()).then(|| path.clone())
    }

    fn remove_project(&mut self, project: &str) {
        self.by_token.retain(|_, (owner, _)| owner != project);
        self.by_path.retain(|(owner, _), _| owner != project);
        self.order.retain(|tok| self.by_token.contains_key(tok));
    }

    fn clear(&mut self) {
        self.by_token.clear();
        self.by_path.clear();
        self.order.clear();
    }
}

struct ProjectChat {
    conversation: Conversation,
    background: Option<Conversation>,
    skills: BTreeSet<skills::Skill>,
    providers: Vec<(Provider, PathBuf)>,
    provider_check: Option<Instant>,
    provider_error: Option<String>,
    catalogs: [models::Catalog; 2],
    discovery: [Option<std::sync::mpsc::Receiver<models::Catalog>>; 2],
    /// The user closed the conversation or started a new one, so the newest saved one must not come back.
    stay_blank: bool,
    initialized: bool,
    /// When this looked at the files that others write.
    checked: Option<Instant>,
    revision: (Option<(SystemTime, u64)>, String),
    /// The turn that runs in the Plastic window.
    window: Value,
    /// Answers to sent messages, so a message sent again after a lost connection does not start a second turn.
    answered: VecDeque<(String, Value)>,
    undo_polled: Option<Instant>,
    undo_probe: Option<std::sync::mpsc::Receiver<process::UndoBlocks>>,
    seq: u64,
    last_emit: Option<Instant>,
    dirty: bool,
    sent: SentSnapshot,
}

#[derive(Default, Clone, PartialEq)]
struct SentSnapshot {
    conversation: Option<String>,
    rows: Vec<Value>,
    status: Value,
    queued: Value,
    repair: Value,
    background: Value,
    window: Value,
    missing: Value,
    /// Agents, models and skills. Models arrive after the first answer, so they need events too.
    setup: Value,
}

impl Default for ProjectChat {
    fn default() -> Self {
        Self {
            conversation: Conversation::new(None),
            background: None,
            skills: BTreeSet::new(),
            providers: vec![],
            provider_check: None,
            provider_error: None,
            catalogs: PROVIDERS.map(models::Catalog::fallback),
            discovery: [None, None],
            stay_blank: false,
            initialized: false,
            checked: None,
            revision: Default::default(),
            window: Value::Null,
            answered: VecDeque::new(),
            undo_polled: None,
            undo_probe: None,
            seq: 1,
            last_emit: None,
            dirty: false,
            sent: SentSnapshot::default(),
        }
    }
}

impl ProjectChat {
    fn ensure_init(&mut self, dir: &Path) {
        if !self.initialized {
            self.initialized = true;
            self.conversation.continue_latest(dir);
        }
        self.refresh_providers_if_due();
    }

    fn refresh_providers_if_due(&mut self) -> bool {
        if self.provider_check.is_some_and(|at| at.elapsed() < PROVIDER_REFRESH_INTERVAL) {
            return self.poll_discovery();
        }
        self.refresh_providers()
    }

    fn refresh_providers(&mut self) -> bool {
        self.provider_check = Some(Instant::now());
        let enabled = agents::Settings::current().and_then(|setup| setup.enabled());
        let error = enabled.as_ref().err().map(|error| format!("{error:#}"));
        let mut changed = self.provider_error != error;
        self.provider_error = error;
        let providers: Vec<_> = PROVIDERS
            .into_iter()
            .filter(|provider| enabled.as_ref().is_ok_and(|state| state[*provider as usize]))
            .filter_map(|provider| Some((provider, provider.executable()?)))
            .collect();
        for (provider, path) in &providers {
            if !self.providers.contains(&(*provider, path.clone())) {
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let (provider, path) = (*provider, path.clone());
                let index = provider as usize;
                self.catalogs[index] = models::Catalog::fallback(provider);
                self.discovery[index] = Some(rx);
                let _ = std::thread::Builder::new()
                    .name("remote-chat-models".into())
                    .spawn(move || {
                        let _ = tx.send(models::Catalog::discover(provider, &path));
                    });
            }
        }
        changed |= self.providers != providers;
        self.providers = providers;
        changed |= self.reconcile();
        changed |= self.poll_discovery();
        changed
    }

    /// Picks an agent that is still there.
    fn reconcile(&mut self) -> bool {
        if self.conversation.active.is_some() { return false; }
        let selected = agents::reconcile(&self.providers, self.conversation.model.selected);
        std::mem::replace(&mut self.conversation.model.selected, selected) != selected
    }

    fn poll_discovery(&mut self) -> bool {
        let mut changed = false;
        for index in 0..2 {
            let Some(rx) = &self.discovery[index] else { continue };
            match rx.try_recv() {
                Ok(catalog) => {
                    self.catalogs[index] = catalog;
                    self.discovery[index] = None;
                    changed = true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.discovery[index] = None;
                    changed = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        changed
    }

    fn catalog(&self, provider: Provider) -> Option<&models::Catalog> {
        let index = provider as usize;
        self.discovery[index].is_none().then_some(&self.catalogs[index])
    }

    fn reset(&mut self) {
        self.conversation = Conversation::new(self.conversation.model.selected);
        self.skills.clear();
        self.undo_probe = None;
        self.undo_polled = None;
    }

    /// Takes in what the window saved: new messages, a new name or a deleted conversation.
    fn sync_from_disk(&mut self, dir: &Path) -> bool {
        if self.conversation.active.is_some() || self.background.is_some() { return false; }
        let changed = match self.conversation.model.conversation {
            None => !self.stay_blank && self.conversation.continue_latest(dir),
            Some(id) if history::History::new(dir).deleted(id) => {
                let waiting = !self.conversation.queued.is_empty() || self.conversation.repair.is_some();
                if !waiting {
                    self.reset();
                    self.stay_blank = true;
                }
                !waiting
            }
            Some(_) => self.conversation.sync_saved(dir),
        };
        if changed { self.reconcile(); }
        changed
    }

    /// The saved project's revision. It reads the file again only when it changed.
    fn project_revision(&mut self, dir: &Path) -> &str {
        let stamp = std::fs::metadata(dir.join("project.json")).ok().and_then(|meta| Some((meta.modified().ok()?, meta.len())));
        if stamp.is_none() || stamp != self.revision.0 {
            self.revision = (stamp, project_revision(dir));
        }
        &self.revision.1
    }

    /// The conversation that a turn can run in: the one in the background, if there is one.
    fn running(&mut self) -> &mut Conversation {
        self.background.as_mut().unwrap_or(&mut self.conversation)
    }

    /// A turn needs every tick. The rest waits for half a second, and for a phone.
    fn due(&self, watched: bool) -> bool {
        self.background.is_some() || self.conversation.active.is_some() || !self.conversation.queued.is_empty()
            || (watched && (self.dirty || self.idle_check_due()))
    }

    fn idle_check_due(&self) -> bool {
        self.checked.is_none_or(|at| at.elapsed() >= IDLE_INTERVAL)
    }

    fn poll_undo(&mut self, dir: &Path) -> bool {
        if let Some(probe) = &self.undo_probe {
            return match probe.try_recv() {
                Err(TryRecvError::Empty) => false,
                result => {
                    self.undo_probe = None;
                    result.is_ok_and(|blocks| self.conversation.model.apply_undo_blocks(blocks))
                }
            };
        }
        if self.undo_polled.is_some_and(|at| at.elapsed() < IDLE_INTERVAL) {
            return false;
        }
        self.undo_polled = Some(Instant::now());
        let candidates = self.conversation.model.undo_candidates();
        if !candidates.is_empty() {
            self.undo_probe = process::probe_undo(dir.to_owned(), candidates).ok();
        }
        false
    }

    fn busy(&self) -> bool {
        self.conversation.active.is_some()
    }

    fn has_background(&self) -> bool {
        self.background.is_some()
    }
}

fn random_hex() -> String {
    let mut bytes = [0u8; 16];
    let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    hex::encode(bytes)
}

fn is_hex_32(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Checks if an open Plastic window on this Mac has a live chat turn running for this project.
fn window_chat_status(dir: &Path) -> Option<Value> {
    let state = session::window_state(dir)?;
    state.get("chat_status").filter(|value| !value.is_null()).cloned()
}

fn ensure_window_idle(dir: &Path) -> Result<()> {
    anyhow::ensure!(
        window_chat_status(dir).is_none(),
        "A chat turn is running in the Plastic window on your Mac. Stop it or wait for it to finish first."
    );
    Ok(())
}

/// The window's turn, in the same shape as this service's own.
fn serialize_window(dir: &Path) -> Value {
    let Some(status) = window_chat_status(dir) else { return Value::Null };
    json!({
        "state": status["status"],
        "agent": status["agent"],
        "agent_label": Provider::from_key(status["agent"].as_str()).map(Provider::label),
        "running_tools": labelled(status["running_tools"].as_array().cloned().unwrap_or_default()),
        "pending_question": status["pending_question"],
        "conversation": status["conversation"],
    })
}

fn labelled(tools: Vec<Value>) -> Vec<Value> {
    tools.into_iter().map(|mut tool| {
        tool["label"] = json!(activity::label(&tool));
        tool
    }).collect()
}

/// Stops or answers the window's turn, the way `plastic app chat` does.
fn window_chat(dir: &Path, options: Vec<String>) -> Result<()> {
    let cli = chat::plastic_cli().context("The plastic command is not next to the app.")?;
    let output = std::process::Command::new(cli).args(["--json", "app", "chat"]).args(options).arg(dir)
        .stdin(std::process::Stdio::null()).output().context("Ask the Plastic window")?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let line = error.lines().find(|line| !line.trim().is_empty()).unwrap_or("The Plastic window did not answer.");
        anyhow::bail!("{}", line.trim().trim_start_matches("Error: "));
    }
    Ok(())
}

/// The window takes one text for each question. Several chosen options become one text, as the agent gets them.
fn answer_texts(question: &Value, answers: &Value) -> Result<Vec<String>> {
    let prompts = question["questions"].as_array().context("Chat is not waiting for an answer.")?;
    let answers = answers.as_array().context("answers must be a list")?;
    anyhow::ensure!(answers.len() == prompts.len(), "Answer every question before sending.");
    prompts.iter().zip(answers).map(|(prompt, answer)| {
        let text = match answer["options"].as_array() {
            Some(options) => options.iter().map(|option| {
                option.as_u64().and_then(|index| prompt["options"][index as usize]["label"].as_str())
                    .context("Choose a listed option.")
            }).collect::<Result<Vec<_>>>()?.join(", "),
            None => answer["text"].as_str().unwrap_or_default().trim().to_owned(),
        };
        anyhow::ensure!(!text.is_empty(), "Answer every question before sending.");
        Ok(text)
    }).collect()
}

fn file_kind(path: &Path) -> &'static str {
    let photo = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("heic") || ext.eq_ignore_ascii_case("heif"));
    if photo || attachments::image(path) {
        "image"
    } else if attachments::playable(path) {
        "media"
    } else {
        "file"
    }
}

/// What this chat may show on a phone: the project's own folder and media, files the phone sent, and pictures
/// and media beside the project, where the Mac puts exports. An agent's reply can name any path on this Mac,
/// so naming a file must not be enough to download it.
struct Reach {
    roots: Vec<PathBuf>,
    beside: Option<PathBuf>,
}

impl Reach {
    fn new(state: &Path, project_id: &str, project: &Project, dir: &Path) -> Self {
        let uploads = Some(upload_dir(state, project_id));
        let media = project.media.keys().filter_map(|id| project.media_path(dir, id));
        let roots = std::iter::once(dir.to_owned()).chain(uploads).chain(media).filter_map(|path| path.canonicalize().ok()).collect();
        Self { roots, beside: dir.canonicalize().ok().and_then(|dir| dir.parent().map(Path::to_owned)) }
    }

    /// The real path, with links resolved, if it is inside.
    fn check(&self, path: &Path) -> Option<PathBuf> {
        let path = path.canonicalize().ok()?;
        let beside = self.beside.is_some() && path.parent() == self.beside.as_deref() && file_kind(&path) != "file"
            && !attachments::name(&path).starts_with('.');
        (beside || self.roots.iter().any(|root| path.starts_with(root))).then_some(path)
    }
}

/// An upload keeps its ID in its file name.
fn shown_name(path: &Path) -> String {
    let name = attachments::name(path);
    match name.split_once('-') {
        Some((id, rest)) if is_hex_32(id) && !rest.is_empty() => rest.to_owned(),
        _ => name,
    }
}

fn describe_file(project_id: &str, path: &Path, label: Option<&str>, reach: &Reach, files: &mut FileTokens) -> Value {
    let local = attachments::local_file(path);
    // The user picked attachments by hand, perhaps from outside the project. Those show if they are pictures or media.
    let picked = label.is_none() && file_kind(path) != "file";
    let real = reach.check(path).or_else(|| picked.then(|| path.canonicalize().ok()).flatten()).filter(|_| local);
    let available = real.is_some();
    let token = real.map(|path| files.issue(project_id, &path));
    json!({
        "token": token,
        "name": label.map(str::to_owned).unwrap_or_else(|| shown_name(path)),
        "kind": file_kind(path),
        "available": available,
    })
}

fn serialize_rows(
    project_id: &str,
    rows: &[Row],
    revision: &str,
    missing_media: &[String],
    reach: &Reach,
    files: &mut FileTokens,
) -> Vec<Value> {
    let mut last_user: Option<&str> = None;
    let mut out = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let value = match row {
            Row::User(text) => {
                last_user = Some(text.as_str());
                json!({
                    "index": index,
                    "kind": "user",
                    "text": text,
                    "expandable": chat::message_can_expand(text),
                })
            }
            Row::Attachments(paths) => {
                let items: Vec<_> = paths.iter().map(|path| describe_file(project_id, path, None, reach, files)).collect();
                json!({ "index": index, "kind": "attachments", "files": items })
            }
            Row::Assistant { provider, text, .. } => {
                let links: Vec<_> = attachments::linked_files(text)
                    .map(|(label, path)| describe_file(project_id, path, Some(label), reach, files))
                    .collect();
                json!({
                    "index": index,
                    "kind": "assistant",
                    "provider": provider.key(),
                    "provider_label": provider.label(),
                    "text": text,
                    "expandable": chat::message_can_expand(text),
                    "links": links,
                })
            }
            Row::Tool(tool) => json!({
                "index": index,
                "kind": "tool",
                "id": tool.id,
                "label": tool.label,
                "summary": chat::tool_summary(&tool.label, 1, tool.result.is_some()),
                "input": tool.input,
                "result": tool.result,
                "done": tool.result.is_some(),
            }),
            Row::Error(text) => {
                let media_error = !missing_media.is_empty() || text.to_ascii_lowercase().contains("file is missing");
                let restore = (!media_error).then_some(last_user).flatten();
                json!({
                    "index": index,
                    "kind": "error",
                    "text": text,
                    "media_error": media_error,
                    "restore_prompt": restore,
                })
            }
            Row::Note(text) => json!({ "index": index, "kind": "note", "text": text }),
            Row::Edits { count, undo } => {
                let (state, block_message) = match undo {
                    EditUndo::Available(change) if change.matches_revision(revision) => ("available", None),
                    EditUndo::Available(_) => ("blocked", Some(process::UndoBlock::OutsideChat.message())),
                    EditUndo::Blocked(block) => ("blocked", Some(block.message())),
                    EditUndo::Undone => ("undone", None),
                    EditUndo::Archived => ("archived", None),
                };
                json!({
                    "index": index,
                    "kind": "edits",
                    "count": count,
                    "undo_state": state,
                    "block_message": block_message,
                })
            }
        };
        out.push(value);
    }
    out
}

fn serialize_status(conversation: &Conversation) -> Value {
    match &conversation.active {
        Some(Active::Undo(..)) => json!({
            "state": "undoing",
            "agent": Value::Null,
            "running_tools": [],
        }),
        Some(Active::Turn(job, provider)) => {
            let question = conversation.questions.first().filter(|_| !conversation.stopping);
            let state = if conversation.stopping {
                "stopping"
            } else if question.is_some() {
                "awaiting_answer"
            } else if job.prompt_accepted() {
                "running"
            } else {
                "starting"
            };
            let mut value = json!({
                "state": state,
                "agent": provider.key(),
                "agent_label": provider.label(),
                "running_tools": labelled(conversation.activity.report()),
            });
            if let Some(pending) = question {
                value["pending_question"] = pending.request.report();
            }
            value
        }
        None => Value::Null,
    }
}

fn serialize_queued(conversation: &Conversation) -> Value {
    json!(conversation.queued.iter().map(|(id, request)| json!({
        "id": id,
        "text": request.user,
        "label": if request.user.is_empty() { "Attachments only" } else { &request.user },
        "attachments": request.attachments.len(),
        "can_steer": matches!(conversation.active, Some(Active::Turn(..))) && !conversation.stopping,
    })).collect::<Vec<_>>())
}

fn serialize_repair(conversation: &Conversation) -> Value {
    let Some((request, blocked)) = &conversation.repair else { return Value::Null };
    let detail = if *blocked == Blocked::SignIn {
        format!("Run `{}` in Terminal on your Mac, then retry.", agents::login_command(request.provider))
    } else {
        blocked.to_string()
    };
    json!({
        "provider": request.provider.key(),
        "provider_label": request.provider.label(),
        "reason": match blocked {
            Blocked::Disabled => "disabled",
            Blocked::Missing => "missing",
            Blocked::SignIn => "sign_in",
        },
        "title": format!("{} needs attention", request.provider.label()),
        "message": detail,
        "login_command": (*blocked == Blocked::SignIn).then(|| agents::login_command(request.provider)),
    })
}

fn serialize_background(background: Option<&Conversation>) -> Value {
    let Some(bg) = background else { return Value::Null };
    let reason = if !bg.questions.is_empty() {
        "needs_reply"
    } else if bg.repair.is_some() {
        "needs_setup"
    } else {
        "running"
    };
    let label = match reason {
        "needs_reply" => "Previous chat needs your reply",
        "needs_setup" => "Previous chat needs agent setup",
        _ => "Previous conversation is in the background",
    };
    json!({
        "conversation": bg.model.conversation.map(history::Id::hex),
        "reason": reason,
        "label": label,
        "status": serialize_status(bg),
    })
}

fn capture_snapshot(
    chat: &ProjectChat,
    state: &Path,
    project_id: &str,
    project: &Project,
    dir: &Path,
    revision: &str,
    files: &mut FileTokens,
) -> SentSnapshot {
    let missing = relink::missing_library_media(project, dir);
    let rows = serialize_rows(project_id, &chat.conversation.model.rows, revision, &missing, &Reach::new(state, project_id, project, dir), files);
    SentSnapshot {
        conversation: chat.conversation.model.conversation.map(history::Id::hex),
        rows,
        status: serialize_status(&chat.conversation),
        queued: serialize_queued(&chat.conversation),
        repair: serialize_repair(&chat.conversation),
        background: serialize_background(chat.background.as_ref()),
        window: chat.window.clone(),
        missing: json!(missing.iter().filter_map(|id| {
            Some(json!({ "id": id, "name": project.media.get(id)?.name }))
        }).collect::<Vec<_>>()),
        setup: serialize_setup(chat, dir),
    }
}

fn serialize_setup(chat: &ProjectChat, dir: &Path) -> Value {
    let chat_models = app::chat_models(dir);
    let catalogs: serde_json::Map<_, _> = PROVIDERS.into_iter().map(|provider| {
        let index = provider as usize;
        let catalog = &chat.catalogs[index];
        let models: Vec<_> = catalog.ids().map(|id| json!({
            "id": id,
            "efforts": catalog.efforts(Some(id)),
        })).collect();
        // What the next turn runs with. A saved model that the agent no longer lists is not it.
        let choice = chat.conversation.model.turn_choice(provider, &chat_models, chat.catalog(provider))
            .unwrap_or_else(|| chat.conversation.model.choice(provider, &chat_models));
        (provider.key().into(), json!({
            "loading": chat.discovery[index].is_some(),
            "models": models,
            "default_efforts": catalog.efforts(None),
            "selected_model": choice.model,
            "selected_effort": choice.effort,
            "locked": chat.conversation.active.is_some() || chat.conversation.model.sessions[index].is_some(),
        }))
    }).collect();
    json!({
        "selected_provider": chat.conversation.model.selected.map(Provider::key),
        "providers": chat.providers.iter().map(|(provider, _)| json!({
            "id": provider.key(),
            "label": provider.label(),
        })).collect::<Vec<_>>(),
        "provider_error": chat.provider_error,
        "catalogs": catalogs,
        "skills": chat.skills.iter().map(|s| s.topic()).collect::<Vec<_>>(),
    })
}

/// Computes a minimal `chat.changed` event between two snapshots.
/// Returns `None` if nothing changed.
fn diff_snapshot(project_id: &str, seq: u64, before: &SentSnapshot, after: &SentSnapshot) -> Option<Value> {
    if before == after {
        return None;
    }
    let from_row = if before.conversation != after.conversation {
        0
    } else {
        let common = before.rows.len().min(after.rows.len());
        let first_diff = (0..common).find(|&i| before.rows[i] != after.rows[i]).unwrap_or(common);
        first_diff
    };
    let delta: Vec<_> = after.rows[from_row..].to_vec();
    let mut event = json!({
        "project": project_id,
        "seq": seq,
        "conversation": after.conversation,
        "from_row": from_row,
        "row_count": after.rows.len(),
        "rows": delta,
        "status": after.status,
        "queued": after.queued,
        "repair": after.repair,
        "background": after.background,
        "window": after.window,
        "missing_media": after.missing,
    });
    if before.setup != after.setup {
        event["setup"] = after.setup.clone();
    }
    Some(event)
}

fn should_emit(last_emit: Option<Instant>, now: Instant) -> bool {
    last_emit.is_none_or(|at| now.saturating_duration_since(at) >= EMIT_INTERVAL)
}

fn emit_if_ready(
    remote: &Remote,
    project_id: &str,
    chat: &mut ProjectChat,
    project: &Project,
    dir: &Path,
    revision: &str,
    files: &mut FileTokens,
) {
    if !chat.dirty {
        return;
    }
    let now = Instant::now();
    if !should_emit(chat.last_emit, now) {
        return;
    }
    let next = capture_snapshot(chat, &remote.state, project_id, project, dir, revision, files);
    if let Some(event) = diff_snapshot(project_id, chat.seq + 1, &chat.sent, &next) {
        chat.seq += 1;
        chat.last_emit = Some(now);
        chat.sent = next;
        remote.emit(Some(project_id), "chat.changed", event);
    }
    chat.dirty = false;
}

fn mark_dirty_and_try_emit(
    remote: &Remote,
    project_id: &str,
    chat: &mut ProjectChat,
    project: &Project,
    dir: &Path,
    revision: &str,
    files: &mut FileTokens,
) {
    chat.dirty = true;
    emit_if_ready(remote, project_id, chat, project, dir, revision, files);
}

fn full_state(
    chat: &mut ProjectChat,
    state: &Path,
    project_id: &str,
    project: &Project,
    dir: &Path,
    revision: &str,
    files: &mut FileTokens,
) -> Value {
    chat.window = serialize_window(dir);
    let snap = capture_snapshot(chat, state, project_id, project, dir, revision, files);
    // `sent` stays: this answers one phone, and the others still need the event.
    chat.dirty = true;
    json!({
        "project": project_id,
        "seq": chat.seq,
        "conversation": snap.conversation,
        "rows": snap.rows,
        "status": snap.status,
        "queued": snap.queued,
        "repair": snap.repair,
        "background": snap.background,
        "window": snap.window,
        "setup": snap.setup,
        "all_skills": skills::Skill::ALL.iter().map(|s| json!({ "id": s.topic(), "label": s.label() })).collect::<Vec<_>>(),
        "examples": chat::EXAMPLE_PROMPTS.iter().map(|(label, prompt)| json!({ "label": label, "prompt": prompt })).collect::<Vec<_>>(),
        "presets": dashboard::PRESETS.iter().map(|p| json!({ "id": p.id, "label": p.label, "prompt": p.prompt })).collect::<Vec<_>>(),
        "missing_media": snap.missing,
        "attachment_limit": attachments::LIMIT,
        "max_message_bytes": MAX_MESSAGE_BYTES,
        "image_aspects": crate::u4_generation::ASPECTS,
        "image_durations": crate::u4_generation::DURATIONS,
        "image_duration": crate::u4_generation::DURATIONS[1],
        "brew_available": agents::brew().is_some(),
    })
}

fn project_revision(dir: &Path) -> String {
    std::fs::read(dir.join("project.json"))
        .map(|bytes| plastic_core::merge::revision(&bytes))
        .unwrap_or_default()
}

/// Ends the turns and clears the queues that phones started.
pub(super) fn stop_all(remote: &Remote) {
    for chat in lock(&remote.chat.projects).values_mut() {
        for conversation in chat.background.iter_mut().chain([&mut chat.conversation]) {
            let waiting: Vec<_> = conversation.queued.iter().map(|(id, _)| *id).collect();
            for id in waiting { conversation.queued.withdraw(id); }
            if matches!(conversation.active, Some(Active::Turn(..))) { conversation.stop_turn(); }
        }
        chat.dirty = true;
    }
}

/// A turn runs or waits in any project.
pub(super) fn any_busy(remote: &Remote) -> bool { lock(&remote.chat.projects).values().any(|chat| chat.due(false)) }

/// Polls active chat turns, advances queues, checks undo blocks, and emits rate-limited `chat.changed` events.
pub(super) async fn poll_loop(remote: Arc<Remote>) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let ids: Vec<String> = lock(&remote.chat.projects).keys().cloned().collect();
        if ids.is_empty() {
            continue;
        }
        let remote = remote.clone();
        let _ = tokio::task::spawn_blocking(move || poll_all(&remote, &ids)).await;
    }
}

fn poll_all(remote: &Arc<Remote>, ids: &[String]) {
    let watched = remote.phones.load(std::sync::atomic::Ordering::Relaxed) > 0;
    for id in ids {
        if !lock(&remote.chat.projects).get(id).is_some_and(|chat| chat.due(watched)) { continue; }
        let Ok(session) = remote.session(id) else { continue };
        let (project, _) = session.project();
        let dir = session.dir.clone();
        let mut projects = lock(&remote.chat.projects);
        let Some(chat) = projects.get_mut(id) else { continue };
        let detached = chat.background.is_some();
        let running = chat.running();
        let (mut changed, disk) = running.drain(&dir);
        if running.active.is_none() && running.repair.is_none() && !running.queued.is_empty() {
            // It waits while a turn runs in the window.
            changed |= running.launch_next(process::Job::launch);
        }
        if detached && running.active.is_none() && running.repair.is_none() && running.queued.is_empty() && !running.history_dirty {
            chat.background = None;
            changed = true;
        }
        if !detached { changed |= chat.poll_undo(&dir); }
        changed |= chat.poll_discovery();
        if chat.idle_check_due() {
            chat.checked = Some(Instant::now());
            let window = serialize_window(&dir);
            changed |= std::mem::replace(&mut chat.window, window) != chat.window;
            changed |= chat.sync_from_disk(&dir);
            let before = chat.revision.1.clone();
            changed |= chat.project_revision(&dir) != before;
        }
        chat.dirty |= changed;
        if chat.dirty {
            let revision = chat.project_revision(&dir).to_owned();
            let mut files = lock(&remote.chat.files);
            emit_if_ready(remote, id, chat, &project, &dir, &revision, &mut files);
        }
        drop(projects);
        if disk.is_some() { session.poll(remote); }
    }
}

fn upload_dir(state: &Path, project_id: &str) -> PathBuf {
    state.join("chat-uploads").join(project_id)
}

/// The real name of a file from the phone, short enough to stand behind its ID.
fn attachment_name(raw: &str) -> String {
    let name: String = upload::clean_filename(raw).chars().filter(|c| !c.is_control()).collect();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if ext.len() <= 12 => (stem, format!(".{ext}")),
        _ => (name.as_str(), String::new()),
    };
    format!("{}{ext}", &stem[..stem.floor_char_boundary(180)])
}

fn uploaded(dir: &Path, id: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|entry| entry.path()).find(|path| {
        attachments::name(path).strip_prefix(id).is_some_and(|rest| rest.starts_with(['-', '.'])) && path.is_file()
    })
}

/// True if one project has a running or queued remote chat turn.
pub(super) fn project_busy(remote: &Remote, project_id: &str) -> bool {
    lock(&remote.chat.projects).get(project_id).is_some_and(|chat| {
        chat.busy() || chat.has_background() || !chat.conversation.queued.is_empty()
    })
}

/// Drops cached chat state and file tokens for one project (e.g. after deleting it).
pub(super) fn drop_project(remote: &Remote, project_id: &str) {
    lock(&remote.chat.projects).remove(project_id);
    lock(&remote.chat.files).remove_project(project_id);
}

/// Drops cached chat state and file tokens for all projects (e.g. after moving the library).
pub(super) fn clear_projects(remote: &Remote) {
    lock(&remote.chat.projects).clear();
    lock(&remote.chat.files).clear();
}

/// Adds one piece of a file. The answer says how much of it is here, so the phone goes on from there after a lost
/// connection, and gives the path when the file is complete.
fn store_piece(dir: &Path, id: &str, name: &str, size: u64, offset: u64, piece: &[u8]) -> Result<(u64, Option<PathBuf>)> {
    anyhow::ensure!(size > 0 && size <= MAX_ATTACHMENT_BYTES, "Attach a non-empty file up to 500 MB.");
    anyhow::ensure!(offset <= size, "The file changed while it was on its way. Attach it again.");
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = lock(&ONE_AT_A_TIME);
    if let Some(done) = uploaded(dir, id) { return Ok((size, Some(done))); }
    let staged = dir.join(format!(".{id}.part"));
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&staged).context("Save the attachment")?;
    let mut here = file.metadata()?.len();
    if here == offset {
        let next = offset.checked_add(piece.len() as u64)
            .filter(|next| *next <= size)
            .context("The file changed while it was on its way. Attach it again.")?;
        file.write_all(piece).context("Save the attachment")?;
        here = next;
    }
    if here < size { return Ok((here, None)); }
    anyhow::ensure!(here == size, "The file changed while it was on its way. Attach it again.");
    let path = dir.join(format!("{id}-{}", attachment_name(name)));
    std::fs::rename(&staged, &path).context("Save the attachment")?;
    Ok((size, Some(path)))
}

fn validate_reference_image(path: &Path) -> Result<()> {
    let info = plastic_media::probe::probe_untrusted(path)
        .context("The reference file is not a supported image.")?;
    anyhow::ensure!(
        matches!(info.kind, plastic_media::probe::ProbeKind::Image),
        "Choose an image file as the reference."
    );
    Ok(())
}

fn find_upload(state: &Path, project_id: &str, id: &str) -> Result<PathBuf> {
    anyhow::ensure!(is_hex_32(id), "Invalid attachment ID.");
    uploaded(&upload_dir(state, project_id), id).context("Attachment was not found on your Mac. Attach it again.")
}

fn resolve_attachments(
    state: &Path,
    project_id: &str,
    project: &Project,
    dir: &Path,
    value: &Value,
) -> Result<Vec<PathBuf>> {
    let Some(items) = value.as_array() else {
        return Ok(vec![]);
    };
    anyhow::ensure!(
        items.len() <= attachments::LIMIT,
        "You can attach at most {} files to a message.",
        attachments::LIMIT
    );
    let mut paths = Vec::with_capacity(items.len());
    for item in items {
        let path = if let Some(media_id) = item["media"].as_str().filter(|s| !s.is_empty()) {
            anyhow::ensure!(
                project.media.contains_key(media_id),
                "Attached media is not in this project."
            );
            let path = project
                .media_path(dir, media_id)
                .context("Attached media has no file on disk.")?;
            anyhow::ensure!(path.is_file(), "Attached media file is missing on your Mac.");
            path.canonicalize().context("Read attached media")?
        } else if let Some(upload_id) = item["upload"].as_str().filter(|s| !s.is_empty()) {
            find_upload(state, project_id, upload_id)?
                .canonicalize()
                .context("Read uploaded attachment")?
        } else {
            anyhow::bail!("Each attachment must name a media ID or upload ID.");
        };
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    Ok(paths)
}

fn parse_skills(value: &Value) -> Result<BTreeSet<skills::Skill>> {
    let list = value.as_array().context("skills must be a list")?;
    let mut set = BTreeSet::new();
    for entry in list {
        let topic = entry.as_str().context("Each skill must be a name.")?;
        let skill = skills::Skill::ALL
            .into_iter()
            .find(|s| s.topic() == topic)
            .with_context(|| format!("Unknown skill \"{topic}\"."))?;
        set.insert(skill);
    }
    Ok(set)
}

fn parse_answers(question: &Question, value: &Value) -> Result<Vec<Answer>> {
    let items = value.as_array().context("answers must be a list")?;
    if items.iter().all(|v| v.is_string()) {
        let texts: Vec<String> = items.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        return question.text_answers(&texts);
    }
    anyhow::ensure!(
        items.len() == question.prompts.len(),
        "Answer every question before sending."
    );
    items
        .iter()
        .map(|item| {
            let mut options = BTreeSet::new();
            if let Some(arr) = item["options"].as_array() {
                for opt in arr {
                    let index = opt.as_u64().context("Option index must be a number.")? as usize;
                    options.insert(index);
                }
            }
            let text = item["text"].as_str().map(str::to_owned);
            Ok(Answer { options, text })
        })
        .collect()
}

fn validate_model_choice(
    catalog: &models::Catalog,
    current: &models::Choice,
    model_param: Option<Option<&str>>,
    effort_param: Option<Option<&str>>,
) -> Result<models::Choice> {
    let mut next = current.clone();
    if let Some(model) = model_param {
        let model = match model {
            None | Some("") => None,
            Some(id) => {
                let checked = models::Choice::read(&json!({"model": id})).model
                    .context("Invalid chat model name.")?;
                anyhow::ensure!(
                    catalog.ids().any(|known| known == checked),
                    "That model is not available for this agent."
                );
                Some(checked)
            }
        };
        if next.model != model {
            next.model = model;
            next.effort = None;
        }
    }
    if let Some(effort) = effort_param {
        let effort = match effort {
            None | Some("") => None,
            Some(level) => {
                let checked = models::Choice::read(&json!({"effort": level})).effort
                    .context("Invalid reasoning effort.")?;
                anyhow::ensure!(
                    catalog.efforts(next.model.as_deref()).contains(&checked),
                    "That effort level is not available for the selected model."
                );
                Some(checked)
            }
        };
        next.effort = effort;
    }
    Ok(next)
}

fn parse_conversation_id(params: &Value) -> Result<history::Id> {
    let raw = control::text(params, "conversation")?;
    history::Id::parse(raw).context("Invalid conversation ID.")
}

/// Asking each agent whether it is signed in takes seconds, so only a check does it.
fn agents_status(check: bool) -> Value {
    let enabled = agents::Settings::current().and_then(|s| s.enabled());
    let list: Vec<_> = PROVIDERS.into_iter().map(|provider| {
        let exe = provider.executable();
        json!({
            "id": provider.key(),
            "label": provider.label(),
            "enabled": enabled.as_ref().is_ok_and(|flags| flags[provider as usize]),
            "installed": exe.is_some(),
            "signed_in": exe.as_deref().filter(|_| check).and_then(|path| agents::signed_in(provider, path)),
            "login_command": agents::login_command(provider),
        })
    }).collect();
    json!({
        "agents": list,
        "brew_available": agents::brew().is_some(),
        "error": enabled.err().map(|e| format!("{e:#}")),
    })
}

fn history_list_json(dir: &Path, query: &str, active_id: Option<history::Id>, bg_id: Option<history::Id>) -> Result<Value> {
    let store = history::History::new(dir);
    let query = query.trim().to_lowercase();
    let list: Vec<_> = store
        .list()?
        .into_iter()
        .filter(|summary| query.is_empty() || summary.title.to_lowercase().contains(&query))
        .map(|summary| json!({
            "id": summary.id.hex(),
            "title": summary.title,
            "updated_ns": (summary.updated / 1_000_000) as u64,
            "active": Some(summary.id) == active_id,
            "background": Some(summary.id) == bg_id,
        }))
        .collect();
    Ok(json!({ "conversations": list }))
}

fn handle_project_call(remote: &Arc<Remote>, method: &str, params: &Value) -> Result<Value> {
    let project_id = control::text(params, "project")?.to_owned();
    let session = remote.session(&project_id)?;
    let (project, _) = session.project();
    let dir = session.dir.clone();
    let revision = project_revision(&dir);

    match method {
        "chat.state" => {
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.ensure_init(&dir);
            chat.sync_from_disk(&dir);
            let mut files = lock(&remote.chat.files);
            Ok(full_state(chat, &remote.state, &project_id, &project, &dir, &revision, &mut files))
        }
        "chat.send" => {
            let op = params["op"].as_str().filter(|op| session::valid_op_id(op));
            {
                let mut projects = lock(&remote.chat.projects);
                let chat = projects.entry(project_id.clone()).or_default();
                chat.ensure_init(&dir);
                if let Some((_, answer)) = chat.answered.iter().find(|(sent, _)| Some(sent.as_str()) == op) {
                    return Ok(answer.clone());
                }
                // Sent before this service restarted. The conversation shows what became of it.
                if op.is_some_and(|op| session::receipts(&dir).iter().any(|sent| sent == op)) {
                    return Ok(json!({"queued": false, "seq": chat.seq, "repeated": true}));
                }
            }
            ensure_window_idle(&dir)?;
            let text = params["text"].as_str().unwrap_or("").trim().to_owned();
            let attachment_paths = resolve_attachments(&remote.state, &project_id, &project, &dir, &params["attachments"])?;
            anyhow::ensure!(
                !text.is_empty() || !attachment_paths.is_empty(),
                "Write a message or attach a file first."
            );
            anyhow::ensure!(
                text.len() <= MAX_MESSAGE_BYTES,
                "The message exceeds 32 KB. Shorten it and retry."
            );
            let playhead = if let Some(seconds) = params["playhead_seconds"].as_f64() {
                anyhow::ensure!(seconds.is_finite() && seconds >= 0.0, "Invalid playhead position.");
                seconds
            } else if let Some(frame) = params["playhead"].as_u64() {
                frame as f64 / f64::from(project.canvas.fps.max(1))
            } else {
                0.0
            };
            let selection: Vec<String> = params["selection"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .filter(|id| project.tracks.iter().any(|t| t.items.iter().any(|item| item.id == *id)))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();

            let preferences = app::chat_models(&dir);
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.ensure_init(&dir);
            if let Some((_, answer)) = chat.answered.iter().find(|(sent, _)| Some(sent.as_str()) == op) {
                return Ok(answer.clone());
            }
            if op.is_some_and(|op| session::receipts(&dir).iter().any(|sent| sent == op)) {
                return Ok(json!({"queued": false, "seq": chat.seq, "repeated": true}));
            }
            anyhow::ensure!(!chat.has_background(), "Reopen or wait for the previous conversation before sending.");
            anyhow::ensure!(chat.conversation.repair.is_none(), "Resolve the agent setup issue first.");
            anyhow::ensure!(
                !matches!(chat.conversation.active, Some(Active::Undo(..))),
                "Wait for the revision restore to finish."
            );
            chat.sync_from_disk(&dir);
            let selected = chat.conversation.model.selected.context("No enabled local agent. Check Agent settings on your Mac.")?;
            let (provider, agent) = chat
                .providers
                .iter()
                .find(|(p, _)| *p == selected)
                .cloned()
                .context("The selected agent is not available. Check Agent settings on your Mac.")?;
            let choice = chat
                .conversation
                .model
                .turn_choice(provider, &preferences, chat.catalog(provider))
                .context("Checking available models… try again in a moment.")?;
            let request = process::Request {
                provider,
                agent,
                dir: dir.clone(),
                playhead,
                selection,
                session: None,
                choice,
                skills: chat.skills.iter().copied().collect(),
                user: text,
                attachments: attachment_paths,
            };
            let queued = if chat.conversation.active.is_none() && chat.conversation.queued.is_empty() {
                chat.conversation.claim_turn(&dir)?;
                let started = chat.conversation.launch(request, process::Job::launch);
                if !started {
                    // The transcript says why, so the phone must hear that it changed.
                    let why = chat.conversation.model.rows.iter().rev().find_map(|row| if let Row::Error(why) = row { Some(why.clone()) } else { None });
                    let mut files = lock(&remote.chat.files);
                    mark_dirty_and_try_emit(remote, &project_id, chat, &project, &dir, &revision, &mut files);
                    anyhow::bail!("Could not start chat. {}", why.unwrap_or_default());
                }
                chat.stay_blank = false;
                false
            } else {
                anyhow::ensure!(
                    chat.conversation.queued.add(request),
                    "Queue is full. Remove a queued message and retry."
                );
                true
            };
            let mut files = lock(&remote.chat.files);
            mark_dirty_and_try_emit(remote, &project_id, chat, &project, &dir, &revision, &mut files);
            let answer = json!({ "queued": queued, "seq": chat.seq });
            if let Some(op) = op {
                session::keep_receipt(&dir, op);
                chat.answered.push_back((op.to_owned(), answer.clone()));
                if chat.answered.len() > REMEMBERED { chat.answered.pop_front(); }
            }
            Ok(answer)
        }
        "chat.queue.steer" => {
            let id = params["id"].as_u64().context("Queue message id is missing.")?;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            anyhow::ensure!(
                matches!(chat.conversation.active, Some(Active::Turn(..))) && !chat.conversation.stopping,
                "No running turn to steer."
            );
            anyhow::ensure!(chat.conversation.queued.steer(id), "That queued message is no longer waiting.");
            chat.conversation.stop_turn();
            let mut files = lock(&remote.chat.files);
            mark_dirty_and_try_emit(remote, &project_id, chat, &project, &dir, &revision, &mut files);
            Ok(json!({ "seq": chat.seq }))
        }
        "chat.queue.remove" => {
            let id = params["id"].as_u64().context("Queue message id is missing.")?;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.conversation.queued.withdraw(id);
            let mut files = lock(&remote.chat.files);
            mark_dirty_and_try_emit(remote, &project_id, chat, &project, &dir, &revision, &mut files);
            Ok(json!({ "seq": chat.seq }))
        }
        "chat.stop" => {
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            if !matches!(chat.running().active, Some(Active::Turn(..))) {
                drop(projects);
                anyhow::ensure!(window_chat_status(&dir).is_some(), "No Chat turn is running.");
                window_chat(&dir, vec!["--stop".into()])?;
                return Ok(json!({}));
            }
            chat.running().stop_turn();
            let mut files = lock(&remote.chat.files);
            mark_dirty_and_try_emit(remote, &project_id, chat, &project, &dir, &revision, &mut files);
            Ok(json!({ "seq": chat.seq }))
        }
        "chat.answer" => {
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            if !matches!(chat.running().active, Some(Active::Turn(..))) {
                drop(projects);
                let question = window_chat_status(&dir).unwrap_or_default()["pending_question"].take();
                anyhow::ensure!(params["question_id"] == question["id"] && question.is_object(),
                    "That question is no longer waiting for an answer.");
                let texts = answer_texts(&question, &params["answers"])?;
                window_chat(&dir, texts.into_iter().map(|text| format!("--answer={text}")).collect())?;
                return Ok(json!({}));
            }
            let running = chat.running();
            let request = running
                .questions
                .first()
                .filter(|_| !running.stopping)
                .context("Chat is not waiting for an answer.")?
                .request
                .clone();
            if let Some(expected_id) = params["question_id"].as_str().filter(|s| !s.is_empty()) {
                anyhow::ensure!(
                    request.id.token() == expected_id,
                    "That question is no longer waiting for an answer."
                );
            }
            let answers = parse_answers(&request, &params["answers"])?;
            running.answer(&request, &answers)?;
            let mut files = lock(&remote.chat.files);
            mark_dirty_and_try_emit(remote, &project_id, chat, &project, &dir, &revision, &mut files);
            Ok(json!({ "seq": chat.seq }))
        }
        "chat.undo" => {
            ensure_window_idle(&dir)?;
            let row = params["row"].as_u64().context("row is missing")? as usize;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            anyhow::ensure!(
                !chat.busy() && !chat.has_background(),
                "Wait for the current turn to finish before undoing."
            );
            let Some(Row::Edits { undo: EditUndo::Available(change), .. }) = chat.conversation.model.rows.get(row) else {
                anyhow::bail!("This turn cannot be undone.");
            };
            anyhow::ensure!(
                change.matches_revision(&revision),
                "{}",
                process::UndoBlock::OutsideChat.message()
            );
            let change = change.clone();
            chat.conversation.start_undo(&dir, row, change)?;
            let mut files = lock(&remote.chat.files);
            mark_dirty_and_try_emit(remote, &project_id, chat, &project, &dir, &revision, &mut files);
            Ok(json!({ "seq": chat.seq }))
        }
        "chat.new" | "chat.close" => {
            let exit = if method == "chat.new" { ConversationExit::New } else { ConversationExit::Close };
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.ensure_init(&dir);
            let left = chat
                .conversation
                .close(&dir, &ComposerDraft::default(), exit)
                .map_err(|()| anyhow::anyhow!("Could not save the conversation before closing it."))?;
            // A turn goes on there, or ends and saves its last lines.
            if left.is_some() { chat.background = left; }
            chat.reset();
            chat.stay_blank = true;
            chat.refresh_providers();
            let mut files = lock(&remote.chat.files);
            Ok(full_state(chat, &remote.state, &project_id, &project, &dir, &revision, &mut files))
        }
        "chat.background.reopen" => {
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            let Some(bg) = chat.background.take() else {
                anyhow::bail!("There is no conversation in the background.");
            };
            let _ = chat.conversation.checkpoint(&dir);
            chat.reset();
            chat.conversation = bg;
            chat.stay_blank = false;
            let mut files = lock(&remote.chat.files);
            Ok(full_state(chat, &remote.state, &project_id, &project, &dir, &revision, &mut files))
        }
        "chat.provider" => {
            let key = control::text(params, "provider")?;
            let provider = Provider::from_key(Some(key)).context("Unknown chat provider.")?;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.ensure_init(&dir);
            anyhow::ensure!(!chat.busy(), "Wait for the current turn to finish before switching agents.");
            anyhow::ensure!(
                chat.providers.iter().any(|(p, _)| *p == provider),
                "{} is not installed or enabled on your Mac.",
                provider.label()
            );
            chat.conversation.model.selected = Some(provider);
            chat.dirty = true;
            Ok(json!({ "selected_provider": provider.key() }))
        }
        "chat.model" => {
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.ensure_init(&dir);
            let provider = match params["provider"].as_str() {
                Some(key) => Provider::from_key(Some(key)).context("Unknown chat provider.")?,
                None => chat.conversation.model.selected.context("No enabled local agent.")?,
            };
            let index = provider as usize;
            anyhow::ensure!(!chat.busy(), "Wait for the current turn to finish before changing models.");
            anyhow::ensure!(
                chat.conversation.model.sessions[index].is_none(),
                "Model and effort are locked once a conversation has started. Start a new chat to change them."
            );
            let catalog = chat
                .catalog(provider)
                .context("Checking available models… try again in a moment.")?;
            let current = chat.conversation.model.choice(provider, &app::chat_models(&dir));
            let model_param = params.get("model").map(|v| v.as_str());
            let effort_param = params.get("effort").map(|v| v.as_str());
            let next = validate_model_choice(catalog, &current, model_param, effort_param)?;
            app::set_chat_model(&dir, provider.key(), next.json()).context("Save the chat model")?;
            chat.dirty = true;
            Ok(json!({ "provider": provider.key(), "choice": next.json() }))
        }
        "chat.skills" => {
            let next = parse_skills(&params["skills"])?;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.ensure_init(&dir);
            anyhow::ensure!(!chat.busy(), "Wait for the current turn to finish before changing skills.");
            chat.skills = next;
            chat.dirty = true;
            Ok(json!({ "skills": chat.skills.iter().map(|s| s.topic()).collect::<Vec<_>>() }))
        }
        "chat.retry" => {
            ensure_window_idle(&dir)?;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.refresh_providers();
            if let Some((expected, _)) = chat.conversation.repair.clone() {
                let agent = chat
                    .providers
                    .iter()
                    .find(|(p, _)| *p == expected.provider)
                    .map(|(_, path)| path.clone());
                let agent = agent.context("This agent is still unavailable. Check Agent settings on your Mac.")?;
                anyhow::ensure!(
                    chat.conversation.retry(&expected, Some(agent), process::Job::launch),
                    "Could not retry the blocked message."
                );
            }
            let mut files = lock(&remote.chat.files);
            Ok(full_state(chat, &remote.state, &project_id, &project, &dir, &revision, &mut files))
        }
        "chat.discard" => {
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.conversation.repair = None;
            let mut files = lock(&remote.chat.files);
            Ok(full_state(chat, &remote.state, &project_id, &project, &dir, &revision, &mut files))
        }
        "chat.history.list" => {
            let query = params["query"].as_str().unwrap_or("");
            let projects = lock(&remote.chat.projects);
            let (active_id, bg_id) = projects.get(&project_id).map_or((None, None), |chat| {
                (
                    chat.conversation.model.conversation,
                    chat.background.as_ref().and_then(|bg| bg.model.conversation),
                )
            });
            history_list_json(&dir, query, active_id, bg_id)
        }
        "chat.history.open" => {
            let id = parse_conversation_id(params)?;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            chat.ensure_init(&dir);
            anyhow::ensure!(
                !chat.busy() && chat.conversation.queued.is_empty(),
                "Wait for the current turn to finish before switching conversations."
            );
            if chat.background.as_ref().is_some_and(|bg| bg.model.conversation == Some(id)) {
                let bg = chat.background.take().expect("checked");
                let _ = chat.conversation.checkpoint(&dir);
                chat.reset();
                chat.conversation = bg;
            } else if chat.conversation.model.conversation != Some(id) {
                anyhow::ensure!(
                    chat.conversation.checkpoint(&dir),
                    "Could not save the current conversation."
                );
                let mut model: Model = history::History::new(&dir).open(id)?;
                model.selected = agents::reconcile(&chat.providers, model.selected.or(chat.conversation.model.selected));
                chat.reset();
                chat.conversation.model = model;
            }
            chat.stay_blank = false;
            let mut files = lock(&remote.chat.files);
            Ok(full_state(chat, &remote.state, &project_id, &project, &dir, &revision, &mut files))
        }
        "chat.history.rename" => {
            let id = parse_conversation_id(params)?;
            let title = control::text(params, "title")?;
            history::History::new(&dir).rename(id, title)?;
            Ok(json!({ "id": id.hex(), "title": title.trim() }))
        }
        "chat.history.delete" => {
            let id = parse_conversation_id(params)?;
            let mut projects = lock(&remote.chat.projects);
            let chat = projects.entry(project_id.clone()).or_default();
            anyhow::ensure!(
                !(chat.busy() && chat.conversation.model.conversation == Some(id)),
                "Stop the running conversation before deleting it."
            );
            anyhow::ensure!(
                !chat.background.as_ref().is_some_and(|bg| bg.model.conversation == Some(id)),
                "Reopen the running conversation before deleting it."
            );
            anyhow::ensure!(
                window_chat_status(&dir).is_none_or(|status| status["conversation"] != id.hex()),
                "This conversation is running in the Plastic window on your Mac. Stop it before deleting it."
            );
            history::History::new(&dir).delete(id)?;
            if chat.conversation.model.conversation == Some(id) {
                chat.reset();
                chat.stay_blank = true;
            }
            let mut files = lock(&remote.chat.files);
            Ok(full_state(chat, &remote.state, &project_id, &project, &dir, &revision, &mut files))
        }
        "chat.generate_image" => {
            let prompt = control::text(params, "prompt")?.trim().to_owned();
            anyhow::ensure!(prompt.len() <= MAX_MESSAGE_BYTES, "Shorten the prompt to 32 KB.");
            let start = params["start"].as_f64().unwrap_or(0.0);
            anyhow::ensure!(start.is_finite() && start >= 0.0, "Invalid timeline position.");
            let duration = params["duration"].as_u64().unwrap_or(u64::from(crate::u4_generation::DURATIONS[1])) as u8;
            anyhow::ensure!(
                crate::u4_generation::DURATIONS.contains(&duration),
                "Choose a duration of 3, 5 or 10 seconds."
            );
            let aspect = params["aspect"].as_str().filter(|s| !s.is_empty()).unwrap_or("Project").to_owned();
            anyhow::ensure!(
                crate::u4_generation::ASPECTS.contains(&aspect.as_str()),
                "Invalid aspect ratio."
            );
            let reference = if let Some(ref_val) = params.get("reference").filter(|v| !v.is_null()) {
                let list = resolve_attachments(&remote.state, &project_id, &project, &dir, &json!([ref_val]))?;
                let path = list.into_iter().next();
                if let Some(ref ref_path) = path {
                    validate_reference_image(ref_path)?;
                }
                path
            } else {
                None
            };
            let busy = media::image_turn(&project_id, &dir)?;
            jobs::start(remote, "image", "Generate image", Some(&session), move |handle| {
                let _busy = busy;
                let mut args = vec![
                    "generate".into(),
                    "image".into(),
                    dir.into_os_string(),
                    "--start".into(),
                    start.to_string().into(),
                    "--duration".into(),
                    duration.to_string().into(),
                ];
                if aspect != "Project" {
                    args.push("--aspect".into());
                    args.push(aspect.into());
                }
                if let Some(ref_path) = reference {
                    args.push("--image".into());
                    args.push(ref_path.into_os_string());
                }
                args.push("--".into());
                args.push(prompt.into());
                handle.plastic(&args)
            })
        }
        _ => unreachable!("handled in call()"),
    }
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    match method {
        "chat.presets" => Some(Ok(json!({
            "examples": chat::EXAMPLE_PROMPTS.iter().map(|(label, prompt)| json!({ "label": label, "prompt": prompt })).collect::<Vec<_>>(),
            "presets": dashboard::PRESETS.iter().map(|p| json!({ "id": p.id, "label": p.label, "prompt": p.prompt })).collect::<Vec<_>>(),
        }))),
        "chat.agents.list" => Some(Ok(agents_status(false))),
        "chat.agents.recheck" => Some(Ok(agents_status(true))),
        "chat.agents.set" => Some((|| {
            let key = control::text(params, "provider")?;
            let provider = Provider::from_key(Some(key)).context("Unknown chat provider.")?;
            let enabled = params["enabled"].as_bool().context("enabled must be true or false.")?;
            agents::Settings::current()?.set(provider, enabled)?;
            for chat in lock(&remote.chat.projects).values_mut() {
                chat.dirty |= chat.refresh_providers();
            }
            Ok(agents_status(false))
        })()),
        "chat.agents.install" => Some((|| {
            let key = control::text(params, "provider")?;
            let provider = Provider::from_key(Some(key)).context("Unknown chat provider.")?;
            anyhow::ensure!(provider.executable().is_none(), "{} is already installed.", provider.label());
            let title = format!("Install {}", provider.label());
            let shared = remote.clone();
            jobs::start(remote, "agent_install", &title, None, move |handle| {
                handle.progress(None, &format!("Installing {} with Homebrew…", provider.label()));
                agents::install(provider)?;
                for chat in lock(&shared.chat.projects).values_mut() {
                    chat.dirty |= chat.refresh_providers();
                }
                Ok(json!({ "provider": provider.key(), "installed": provider.executable().is_some() }))
            })
        })()),
        "chat.state"
        | "chat.send"
        | "chat.queue.steer"
        | "chat.queue.remove"
        | "chat.stop"
        | "chat.answer"
        | "chat.undo"
        | "chat.new"
        | "chat.close"
        | "chat.background.reopen"
        | "chat.provider"
        | "chat.model"
        | "chat.skills"
        | "chat.retry"
        | "chat.discard"
        | "chat.history.list"
        | "chat.history.open"
        | "chat.history.rename"
        | "chat.history.delete"
        | "chat.generate_image" => Some(handle_project_call(remote, method, params)),
        _ => None,
    }
}

#[derive(serde::Deserialize)]
struct UploadQuery {
    project: String,
    #[serde(default)]
    name: String,
    size: u64,
    offset: u64,
}

async fn upload_attachment(
    State(remote): State<Arc<Remote>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<UploadQuery>,
    body: Bytes,
) -> Response {
    let result = tokio::task::spawn_blocking(move || -> Result<Value> {
        anyhow::ensure!(is_hex_32(&id), "Invalid attachment ID.");
        anyhow::ensure!(query.size > 0 && query.size <= MAX_ATTACHMENT_BYTES, "Attach a non-empty file up to 500 MB.");
        anyhow::ensure!(query.offset <= query.size, "The file changed while it was on its way. Attach it again.");
        // Validates that the project ID belongs to this Mac.
        let _ = remote.session(&query.project)?;
        let dir = upload_dir(&remote.state, &query.project);
        std::fs::create_dir_all(&dir).context("Create chat upload folder")?;
        upload::ensure_space(&dir, query.size.saturating_sub(query.offset))?;
        let (received, path) = store_piece(&dir, &id, &query.name, query.size, query.offset, &body)?;
        let Some(path) = path else { return Ok(json!({ "received": received })) };
        let token = lock(&remote.chat.files).issue(&query.project, &path);
        Ok(json!({
            "id": id,
            "received": received,
            "name": shown_name(&path),
            "kind": file_kind(&path),
            "token": token,
        }))
    }).await;
    match result {
        Ok(Ok(value)) => (StatusCode::OK, Json(value)).into_response(),
        Ok(Err(error)) => (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("{error:#}") }))).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("heic" | "heif") => "image/heic",
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a" | "aac") => "audio/mp4",
        Some("aif" | "aiff") => "audio/aiff",
        Some("caf") => "audio/x-caf",
        Some("flac") => "audio/flac",
        Some("pdf") => "application/pdf",
        Some("json") => "application/json",
        Some("csv") => "text/csv; charset=utf-8",
        Some("txt" | "md" | "srt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Parses a single HTTP Range header (`bytes=start-end`).
async fn get_file(
    State(remote): State<Arc<Remote>>,
    AxumPath((project, token)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let path = lock(&remote.chat.files).resolve(&project, &token);
    match path {
        Some(path) => files::send(&path, content_type(&path), &headers).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new()
        .route("/v1/chat/uploads/{id}", post(upload_attachment).layer(DefaultBodyLimit::max(upload::PART_SIZE as usize + 64 * 1024)))
        .route("/v1/chat/files/{project}/{token}", get(get_file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn diff_sends_only_changed_rows_and_resets_on_conversation_switch() {
        let before = SentSnapshot {
            conversation: Some("a".repeat(32)),
            rows: vec![json!({"kind": "user", "text": "hi"}), json!({"kind": "assistant", "text": "Hel"})],
            status: json!({"state": "running"}),
            ..Default::default()
        };
        assert!(diff_snapshot("p", 2, &before, &before).is_none());

        let mut streaming = before.clone();
        streaming.rows[1] = json!({"kind": "assistant", "text": "Hello!"});
        let patch = diff_snapshot("p", 2, &before, &streaming).unwrap();
        assert_eq!(patch["from_row"], 1);
        assert_eq!(patch["row_count"], 2);
        assert_eq!(patch["rows"].as_array().unwrap().len(), 1);
        assert_eq!(patch["rows"][0]["text"], "Hello!");

        let mut switched = streaming.clone();
        switched.conversation = Some("b".repeat(32));
        switched.rows = vec![json!({"kind": "user", "text": "new"})];
        let reset = diff_snapshot("p", 3, &streaming, &switched).unwrap();
        assert_eq!(reset["from_row"], 0);
        assert_eq!(reset["row_count"], 1);
    }

    /// The phone keeps Send off while models load, so it has to hear when they are there.
    #[test]
    fn an_answer_leaves_the_event_for_other_phones_and_models_are_part_of_it() {
        let root = std::env::temp_dir().join(format!("plastic-chat-setup-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let project: Project = serde_json::from_value(json!({
            "id": "p", "name": "p", "canvas": {"width": 16, "height": 16, "fps": 30, "sample_rate": 48000}, "media": {}, "tracks": [],
        })).unwrap();
        let mut files = FileTokens::default();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut chat = ProjectChat::default();
        chat.discovery[Provider::Claude as usize] = Some(rx);
        let first = full_state(&mut chat, &root, "p", &project, &root, "r", &mut files);
        assert_eq!(first["setup"]["catalogs"]["claude"]["loading"], true);
        chat.sent = capture_snapshot(&chat, &root, "p", &project, &root, "r", &mut files);

        tx.send(models::Catalog::fallback(Provider::Claude)).unwrap();
        assert!(chat.poll_discovery());
        full_state(&mut chat, &root, "p", &project, &root, "r", &mut files); // another phone asks first
        assert!(chat.dirty);
        let next = capture_snapshot(&chat, &root, "p", &project, &root, "r", &mut files);
        let event = diff_snapshot("p", 1, &chat.sent, &next).expect("an event for the first phone");
        assert_eq!(event["setup"]["catalogs"]["claude"]["loading"], false);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn emit_rate_limits_to_ten_per_second() {
        let now = Instant::now();
        assert!(should_emit(None, now));
        assert!(!should_emit(Some(now), now + Duration::from_millis(50)));
        assert!(!should_emit(Some(now), now + Duration::from_millis(99)));
        assert!(should_emit(Some(now), now + Duration::from_millis(100)));
    }

    #[test]
    fn an_attachment_arrives_in_pieces_and_keeps_its_name() {
        let root = std::env::temp_dir().join(format!("plastic-chat-pieces-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let id = "a".repeat(32);
        let send = |offset, piece: &[u8]| store_piece(&root, &id, "../My clip.MOV", 6, offset, piece);
        assert_eq!(send(0, b"abc").unwrap(), (3, None));
        assert_eq!(send(0, b"abc").unwrap(), (3, None), "a repeated piece adds nothing");
        assert_eq!(send(5, b"f").unwrap(), (3, None), "a gap adds nothing");
        assert!(send(3, b"defg").is_err(), "more than the file has");
        let path = send(3, b"def").unwrap().1.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abcdef");
        assert_eq!(shown_name(&path), "My clip.mov");
        assert_eq!(send(3, b"def").unwrap(), (6, Some(path.clone())), "a lost answer comes again");
        assert_eq!(uploaded(&root, &id), Some(path));
        assert!(uploaded(&root, &"b".repeat(32)).is_none());
        assert!(attachment_name(&"é".repeat(300)).len() <= 180);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn answers_for_the_window_are_texts() {
        let question = json!({"questions": [
            {"options": [{"label": "Video"}, {"label": "Audio"}]},
            {"options": []},
        ]});
        assert_eq!(answer_texts(&question, &json!([{"options": [0, 1]}, {"text": " Short "}])).unwrap(), ["Video, Audio", "Short"]);
        for bad in [json!([{"options": [2]}, {"text": "x"}]), json!([{"options": [0]}]), json!([{"options": []}, {"text": "x"}])] {
            assert!(answer_texts(&question, &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_closed_conversation_stays_closed_and_a_deleted_one_goes() {
        let root = std::env::temp_dir().join(format!("plastic-chat-close-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let store = history::History::new(&root);
        let mut saved = Model::new(None);
        saved.rows.push(Row::User("Hello".into()));
        store.save(&mut saved).unwrap();
        let mut chat = ProjectChat::default();
        assert!(chat.sync_from_disk(&root), "the newest conversation opens");
        chat.reset();
        chat.stay_blank = true;
        assert!(!chat.sync_from_disk(&root));

        chat.stay_blank = false;
        assert!(chat.sync_from_disk(&root));
        store.delete(saved.conversation.unwrap()).unwrap();
        assert!(chat.sync_from_disk(&root));
        assert!(chat.conversation.model.rows.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_path_in_a_reply_is_not_enough_to_download_it() {
        let root = std::env::temp_dir().join(format!("plastic-chat-reach-{}", std::process::id()));
        let project = root.join("a.plastic");
        std::fs::create_dir_all(project.join("work")).unwrap();
        let (inside, secret, link) = (project.join("work/note.txt"), root.join("secret.txt"), project.join("work/link.txt"));
        std::fs::write(&inside, "x").unwrap();
        std::fs::write(&secret, "x").unwrap();
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let export = root.join("cut.mp4");
        std::fs::write(&export, "x").unwrap();
        let beside = root.canonicalize().unwrap();
        let reach = Reach { roots: vec![project.canonicalize().unwrap()], beside: Some(beside) };
        let mut files = FileTokens::default();
        let mut token = |path: &Path, label| describe_file("p", path, label, &reach, &mut files)["token"].is_string();
        assert!(token(&inside, Some("note")));
        assert!(token(&export, Some("cut")), "the Mac exports beside the project");
        assert!(!token(&secret, Some("secret")));
        assert!(!token(&link, Some("link")), "a link inside the project must not lead out of it");
        assert!(!token(&secret, None), "an attachment outside must be a picture or media");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn model_validation_checks_catalog_and_resets_effort() {
        let scratch = std::env::temp_dir().join(format!("plastic-remote-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();
        let fake = scratch.join("cli");
        std::fs::write(
            &fake,
            b"#!/bin/sh\nif [ \"$1\" = --help ]; then printf '%s\\n' '  --effort <level>  Effort level (low, medium, high)'; fi\n",
        ).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
        let catalog = models::Catalog::discover(Provider::Claude, &fake);
        let initial = models::Choice { model: Some("opus".into()), effort: Some("high".into()) };

        let changed = validate_model_choice(&catalog, &initial, Some(Some("sonnet")), None).unwrap();
        assert_eq!(changed.model.as_deref(), Some("sonnet"));
        assert_eq!(changed.effort, None);

        assert!(validate_model_choice(&catalog, &initial, Some(Some("unknown-model")), None).is_err());
        assert!(validate_model_choice(&catalog, &initial, Some(Some("haiku")), Some(Some("high"))).is_err());
        assert!(validate_model_choice(&catalog, &initial, Some(Some("-bad")), None).is_err());
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn parse_answers_supports_multi_select_and_free_text() {
        let incoming = Question::decode(
            crate::chat::f2_questions::RequestId::claude(&json!("q1")).unwrap(),
            &json!({
                "questions": [{
                    "question": "Which tracks?",
                    "multiSelect": true,
                    "options": [{"label": "Video"}, {"label": "Audio"}]
                }]
            }),
        );
        let crate::chat::f2_questions::Incoming::Ask(question) = incoming else { panic!("expected question") };
        let answers = parse_answers(&question, &json!([{ "options": [0, 1] }])).unwrap();
        let reply = question.reply(&answers).unwrap();
        assert_eq!(reply["response"]["response"]["updatedInput"]["answers"]["Which tracks?"], "Video, Audio");

        let free = parse_answers(&question, &json!([{ "text": "Captions only" }])).unwrap();
        let reply = question.reply(&free).unwrap();
        assert_eq!(reply["response"]["response"]["updatedInput"]["answers"]["Which tracks?"], "Captions only");
    }

    fn empty_project() -> Project {
        let mut project = crate::tests::project();
        for track in &mut project.tracks {
            track.items.clear();
        }
        project
    }

    #[test]
    fn window_busy_detects_live_window_chat_status() {
        let scratch = std::env::temp_dir().join(format!("plastic-remote-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let state = scratch.join(".plastic");
        std::fs::create_dir_all(&state).unwrap();
        let project = empty_project();
        plastic_core::history::save_with_history(&project, &scratch, "init").unwrap();
        crate::app::atomic_json(&state.join("app.json"), &json!({
            "chat_status": { "status": "running", "agent": "claude" }
        })).unwrap();
        // Without a live window lease, app.json is stale and must not block remote chat.
        assert!(window_chat_status(&scratch).is_none());
        let _lease = plastic_core::external_writer::register_window(&scratch).unwrap();
        assert!(window_chat_status(&scratch).is_some());
        assert!(ensure_window_idle(&scratch).is_err());
        drop(_lease);
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn fake_agent_turn_streams_saves_history_and_reloads() {
        let scratch = std::env::temp_dir().join(format!("plastic-remote-fake-chat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let state = scratch.join(".plastic");
        std::fs::create_dir_all(&state).unwrap();
        let project = empty_project();
        plastic_core::history::save_with_history(&project, &scratch, "init").unwrap();
        // Run the fake agent in preset/args-only mode so it needs no ops.json edit.
        std::fs::write(state.join("chat-proof-preset"), b"").unwrap();
        std::fs::write(state.join("chat-proof-args-only"), b"").unwrap();

        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/chat/fake-agent.sh");
        let agent = scratch.join("fake-agent.sh");
        std::fs::copy(&script, &agent).unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o700)).unwrap();

        let mut chat = ProjectChat::default();
        let request = process::Request {
            provider: Provider::Claude,
            agent: agent.clone(),
            dir: scratch.clone(),
            playhead: 1.5,
            selection: vec![],
            session: None,
            choice: models::Choice::default(),
            skills: vec![],
            user: "Check this project".into(),
            attachments: vec![],
        };
        let launched = chat.conversation.launch(request, process::x1_fake_turn);
        assert!(launched);
        let mut saw_running = false;
        let deadline = Instant::now() + Duration::from_secs(10);
        while chat.conversation.active.is_some() && Instant::now() < deadline {
            let (redraw, _) = chat.conversation.drain(&scratch);
            if redraw && serialize_status(&chat.conversation)["state"] == "running" {
                saw_running = true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(chat.conversation.active.is_none(), "fake agent turn did not finish");
        assert!(saw_running || chat.conversation.model.rows.iter().any(|r| matches!(r, Row::Assistant { .. })));
        let assistant_text = chat.conversation.model.rows.iter().find_map(|r| match r {
            Row::Assistant { text, .. } => Some(text.as_str()),
            _ => None,
        }).expect("assistant reply row");
        assert!(assistant_text.contains("I will move the title."), "reply was: {assistant_text}");
        let conv_id = chat.conversation.model.conversation.expect("saved conversation id");
        let reopened = history::History::new(&scratch).open(conv_id).unwrap();
        assert_eq!(reopened.rows.len(), chat.conversation.model.rows.len());
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn store_piece_rejects_overflow_oversized_and_playlist_reference() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let id = "c".repeat(32);
        assert!(store_piece(&scratch.path, &id, "huge.bin", MAX_ATTACHMENT_BYTES + 1, 0, b"a").is_err());
        assert!(store_piece(&scratch.path, &id, "bad.bin", 10, u64::MAX, b"a").is_err());
        assert!(store_piece(&scratch.path, &id, "bad.bin", u64::MAX, u64::MAX, b"a").is_err());

        let playlist = scratch.path.join("evil.png");
        std::fs::write(&playlist, b"#EXTM3U\n#EXT-X-VERSION:3\n#EXTINF:1.0,\n/etc/passwd\n").unwrap();
        assert!(validate_reference_image(&playlist).is_err());

        // FileTokens caps its map size.
        let mut tokens = FileTokens::default();
        let sample = scratch.path.join("sample.txt");
        std::fs::write(&sample, b"hi").unwrap();
        for i in 0..(MAX_FILE_TOKENS + 5) {
            tokens.issue(&format!("p-{i}"), &sample);
        }
        assert!(tokens.by_token.len() <= MAX_FILE_TOKENS);
    }

    #[test]
    fn chat_send_receipt_returns_even_if_window_busy_and_rejects_bad_op() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let dir = scratch.path.join("demo.plastic");
        let project = empty_project();
        project.save_new(&dir).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(8).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let session = Arc::new(session::Session::open("p", &dir).unwrap());
        lock(&remote.sessions).insert("p".into(), session);
        session::keep_receipt(&dir, "chat-op-0001");
        crate::app::atomic_json(&dir.join(".plastic/app.json"), &json!({
            "chat_status": { "status": "running", "agent": "claude" }
        })).unwrap();
        let _lease = plastic_core::external_writer::register_window(&dir).unwrap();
        // A retried send that already succeeded before restart must return repeated instead of window-busy error.
        let reply = handle_project_call(&remote, "chat.send", &json!({
            "project": "p", "op": "chat-op-0001", "text": "Hello"
        })).unwrap();
        assert_eq!(reply["repeated"], json!(true));
        // An op containing a newline must not be treated as a valid receipt ID.
        assert!(!session::valid_op_id("chat-op-0001\nfake-op"));
    }
}

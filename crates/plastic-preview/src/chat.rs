pub(crate) mod attachments;
pub(crate) mod activity;
pub(crate) mod dashboard;
pub(crate) mod history;
pub(crate) mod models;
pub(crate) mod process;
pub(crate) mod queue;
pub(crate) mod skills;
pub(crate) mod stream;
pub mod supervisor;
pub(crate) mod f2_provider_settings;
mod f2_codex;
pub(crate) mod f2_questions;
mod f2_chat_answers;
#[path = "app_chat.rs"]
mod app_chat;
#[path = "app_chat_turn.rs"]
mod app_chat_turn;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod u2_chat_attachments;
#[cfg(test)]
mod u2_chat_history;
#[cfg(test)]
mod u2_chat_messages;
#[cfg(test)]
mod u2_chat_queue;
#[cfg(test)]
mod u2_chat_tools;
#[cfg(test)]
mod x1_chat_close;
#[cfg(test)]
mod f2_structured_replies;

use super::*;
use crate::chrome::{flex_row, meta_text, panel_state, text_button as button};
use crate::icons::Icon;
use crate::theme as t;
use gpui::{AnyElement, FocusHandle, FontWeight, ScrollHandle};
use process::{Change, DiskSnapshot, Job, Request, UndoBlock, UndoBlocks, Update};
pub(crate) use process::{plastic_cli, tool_path};
use std::path::Path;

fn capture_only() -> bool {
    std::env::var_os("PLASTIC_PROOF_CAPTURE_ONLY").is_some()
}

fn proof_fixture() -> bool {
    crate::app::proof_build() && capture_only()
        && std::env::var("PLASTIC_PROOF_CHAT_FIXTURE").as_deref() == Ok("1")
}

pub(super) fn local_drop_file(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || !path.to_str().is_some_and(|s| {
        !s.starts_with("//") && !s.chars().any(char::is_control)
    }) {
        return None;
    }
    let path = path.canonicalize().ok()?;
    (path.is_file() && path.to_str().is_some()).then_some(path)
}

pub(super) fn proof_file(project: &Path, path: &Path) -> Option<PathBuf> {
    if !path.starts_with(project) {
        return None;
    }
    local_drop_file(path).filter(|path| path.starts_with(project))
}

#[test]
fn chat_proof_and_file_drop_accept_only_their_local_file_scope() -> Result<()> {
    use std::os::unix::fs::symlink;

    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).expect("remove file-scope fixture");
        }
    }
    let scratch = std::env::temp_dir().canonicalize()?.join(format!("plastic-proof-file-{}", std::process::id()));
    std::fs::create_dir(&scratch)?;
    let fixture = Cleanup(scratch);
    let project = fixture.0.join("fixture.plastic");
    let outside = fixture.0.join("fixture.plastic-outside.png");
    let inside = project.join("reference.png");
    let alias = project.join("inside.png");
    let escape = project.join("outside.png");
    std::fs::create_dir(&project)?;
    std::fs::write(&outside, b"outside image")?;
    std::fs::write(&inside, b"inside image")?;
    symlink(&inside, &alias)?;
    symlink(&outside, &escape)?;

    assert_eq!(proof_file(&project, &alias), Some(inside));
    assert_eq!(local_drop_file(&escape), Some(outside.clone()));
    for invalid in [&outside, &escape, &project.join("../fixture.plastic-outside.png")] {
        assert!(proof_file(&project, invalid).is_none(), "{invalid:?}");
    }
    for invalid in ["file:///tmp/reference.png", "https://example.invalid/a.png", "reference.png"] {
        assert!(local_drop_file(Path::new(invalid)).is_none());
    }
    assert!(local_drop_file(&project).is_none());
    Ok(())
}

fn proof_sidecars(project: &Path) -> Result<PathBuf> {
    let dir = project.join(".plastic");
    anyhow::ensure!(dir.symlink_metadata()?.is_dir(), "proof sidecars need a project directory");
    Ok(dir)
}

// The proof executable is its own fixture provider. Its location and program do
// not come from the mailbox, PATH, or a configurable agent executable.
pub(super) fn run_proof_fixture(args: &[String]) -> Result<()> {
    use std::os::unix::{fs::MetadataExt, process::CommandExt};
    let Some(kind @ ("--help" | "-p")) = args.first().map(String::as_str) else { return Ok(()) };
    if !proof_fixture() {
        return Ok(());
    }
    let mut script = include_str!("../tests/chat/fake-agent.sh").to_owned();
    if kind == "-p" {
        let project = std::env::current_dir()?;
        let sidecars = proof_sidecars(&project)?;
        for name in ["preset", "prompt", "expect-resume", "args", "agent", "args-only",
            "wait", "writer", "ops.json", "tool-result"]
        {
            match sidecars.join(format!("chat-proof-{name}")).symlink_metadata() {
                Ok(meta) => anyhow::ensure!(meta.is_file() && meta.nlink() == 1,
                    "proof fixture sidecars must be ordinary project files"),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        if sidecars.join("chat-proof-tool-result").is_file() {
            let edit = r#"plastic edit "$PWD" --ops .plastic/chat-proof-ops.json >/dev/null"#;
            let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"move","content":"Moved one second"}]}}"#;
            script = script.replace(edit, &format!("{edit}\nprintf '%s\\n' '{result}'"));
        }
    }
    Err(std::process::Command::new("/bin/sh")
        .args(["-c", &script, "plastic-chat-fixture"]).args(args).exec().into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Provider {
    Claude,
    Codex,
}

impl Provider {
    pub(crate) fn from_key(key: Option<&str>) -> Option<Self> {
        PROVIDERS.into_iter().find(|provider| Some(provider.key()) == key)
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    pub(crate) fn executable(self) -> Option<PathBuf> {
        process::executable(match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        })
    }
}

pub(crate) enum Row {
    User(String),
    Attachments(Vec<PathBuf>),
    Assistant {
        provider: Provider,
        codex_id: Option<String>,
        text: String,
    },
    Tool(stream::Tool),
    Error(String),
    Note(String),
    Edits {
        count: u64,
        undo: EditUndo,
    },
}

pub(crate) enum EditUndo {
    Available(Arc<Change>),
    Blocked(UndoBlock),
    Undone,
    Archived,
}

pub(crate) struct Model {
    pub(crate) conversation: Option<history::Id>,
    pub(crate) selected: Option<Provider>,
    pub(crate) sessions: [Option<String>; 2],
    pub(crate) session_choices: [Option<models::Choice>; 2],
    pub(crate) rows: Vec<Row>,
    pub(crate) turn_start: usize,
    pub(crate) invalidated: bool,
    pub(crate) seen: history::Seen,
}

pub(crate) fn activity_runs(rows: &[Row]) -> impl Iterator<Item = (usize, &[Row])> {
    let mut start = 0;
    std::iter::from_fn(move || {
        let first = rows.get(start)?;
        let end = if matches!(first, Row::Tool(_)) {
            start + rows[start..].iter().take_while(|row| matches!(row, Row::Tool(_))).count()
        } else {
            start + 1
        };
        let run = (start, &rows[start..end]);
        start = end;
        Some(run)
    })
}

impl Model {
    pub(crate) fn new(selected: Option<Provider>) -> Self {
        Self {
            conversation: None,
            selected,
            sessions: [None, None],
            session_choices: [None, None],
            rows: vec![],
            turn_start: 0,
            invalidated: false,
            seen: Default::default(),
        }
    }

    fn begin(&mut self, user: String) {
        self.rows.push(Row::User(user));
        self.turn_start = self.rows.len();
        self.invalidated = false;
    }

    fn copy_message(&self, index: usize, copy: impl FnOnce(String)) -> bool {
        match self.rows.get(index) {
            Some(Row::User(text) | Row::Assistant { text, .. }) => {
                copy(text.clone());
                true
            }
            _ => false,
        }
    }

    pub(crate) fn choice(&self, provider: Provider, preferences: &serde_json::Value) -> models::Choice {
        let index = provider as usize;
        if self.sessions[index].is_some()
            && let Some(choice) = &self.session_choices[index]
        {
            return choice.clone();
        }
        models::Choice::read(&preferences[provider.key()])
    }

    pub(crate) fn turn_choice(
        &self,
        provider: Provider,
        preferences: &serde_json::Value,
        catalog: Option<&models::Catalog>,
    ) -> Option<models::Choice> {
        let choice = self.choice(provider, preferences);
        if self.sessions[provider as usize].is_some() || choice == models::Choice::default() {
            return Some(choice);
        }
        Some(catalog?.resolve(choice))
    }

    pub(crate) fn editor_saved(&mut self) {
        self.invalidated = true;
        for row in &mut self.rows {
            if let Row::Edits {
                undo: undo @ EditUndo::Available(_),
                ..
            } = row
            {
                *undo = EditUndo::Blocked(UndoBlock::OutsideChat);
            }
        }
    }

    pub(crate) fn undo_candidates(&self) -> Vec<Arc<Change>> {
        self.rows.iter().filter_map(|row| match row {
            Row::Edits { undo: EditUndo::Available(change), .. } => Some(change.clone()),
            _ => None,
        }).collect()
    }

    pub(crate) fn apply_undo_blocks(&mut self, blocks: UndoBlocks) -> bool {
        let mut changed = false;
        for row in &mut self.rows {
            if let Row::Edits { undo, .. } = row
                && let EditUndo::Available(change) = undo
                && let Some((_, block)) = blocks.iter().find(|(candidate, _)| Arc::ptr_eq(candidate, change))
            {
                *undo = EditUndo::Blocked(*block);
                changed = true;
            }
        }
        changed
    }

    fn update(&mut self, provider: Provider, update: Update) {
        match update {
            Update::Stream(event) => match event {
                stream::Event::Session(id) => self.sessions[provider as usize] = Some(id),
                stream::Event::Text(delta) => {
                    if let Some(Row::Assistant { text, .. }) = self.rows[self.turn_start..].last_mut() {
                        append_reply(text, &delta);
                    } else {
                        let mut text = String::new();
                        append_reply(&mut text, &delta);
                        self.rows.push(Row::Assistant { provider, codex_id: None, text });
                    }
                }
                stream::Event::NewText(delta) => {
                    let mut text = String::new();
                    append_reply(&mut text, &delta);
                    self.rows.push(Row::Assistant { provider, codex_id: None, text });
                }
                event @ (stream::Event::CodexText { .. } | stream::Event::CodexDelta { .. }) => {
                    let (id, text, replace) = match event {
                        stream::Event::CodexText { id, text } => (id, text, true),
                        stream::Event::CodexDelta { id, text } => (id, text, false),
                        _ => unreachable!(),
                    };
                    if let Some(Row::Assistant { text: existing, .. }) = self.rows[self.turn_start..].iter_mut().find(|row| {
                        matches!(row, Row::Assistant { codex_id: Some(known), .. } if known == &id)
                    }) {
                        if replace { existing.clear(); }
                        append_reply(existing, &text);
                    } else {
                        let mut clipped = String::new();
                        append_reply(&mut clipped, &text);
                        self.rows.push(Row::Assistant { provider, codex_id: Some(id), text: clipped });
                    }
                }
                stream::Event::Question(_) | stream::Event::QuestionClosed(_) => {}
                stream::Event::ToolFinished { .. } | stream::Event::ToolProgress { .. } => {}
                stream::Event::Tool(tool) => self.rows.push(Row::Tool(tool)),
                stream::Event::ToolResult { id, result } => {
                    if let Some(Row::Tool(tool)) = self.rows[self.turn_start..].iter_mut().rev().find(|row| {
                        matches!(row, Row::Tool(tool) if tool.id.as_deref() == Some(id.as_str()))
                    }) {
                        tool.result = Some(result);
                    }
                }
            },
            Update::Done { stopped, error, change, .. } => {
                if stopped { self.rows.push(Row::Note("Stopped".into())); }
                if let Some(error) = error { self.rows.push(Row::Error(error)); }
                if let Some(change) = change {
                    let count = change.count;
                    let block = if self.invalidated {
                        Some(UndoBlock::OutsideChat)
                    } else {
                        change.blocked
                    };
                    let undo = match block {
                        Some(block) => EditUndo::Blocked(block),
                        None => EditUndo::Available(Arc::new(change)),
                    };
                    self.rows.push(Row::Edits { count, undo });
                }
            }
            Update::Undone(_) | Update::NeedsRepair(_) => unreachable!("not a transcript event"),
        }
    }
}

fn append_reply(text: &mut String, delta: &str) {
    const LIMIT: usize = 16 * 1024;
    const NOTICE: &str = "\n[Response truncated]";
    if text.len() > LIMIT {
        return;
    }
    let remaining = LIMIT.saturating_sub(text.len());
    if delta.len() <= remaining {
        text.push_str(delta);
    } else {
        text.push_str(&delta[..delta.floor_char_boundary(remaining)]);
        text.push_str(NOTICE);
    }
}

pub(crate) enum Active {
    Turn(Job, Provider),
    Undo(Job, usize),
}

impl Active {
    fn job(&self) -> &Job {
        match self {
            Self::Turn(job, _) | Self::Undo(job, _) => job,
        }
    }

    fn into_job(self) -> Job {
        match self {
            Self::Turn(job, _) | Self::Undo(job, _) => job,
        }
    }
}

pub(crate) struct Conversation {
    pub(crate) model: Model,
    pub(crate) queued: queue::Queue,
    pub(crate) active: Option<Active>,
    launched: Option<(usize, Arc<Request>)>,
    pub(crate) repair: Option<(Arc<Request>, f2_provider_settings::Blocked)>,
    pub(crate) questions: Vec<PendingQuestion>,
    pub(crate) stopping: bool,
    pub(crate) history_dirty: bool,
    last_checkpoint_error: Option<String>,
    checkpoint_retry_after: Option<Instant>,
    app_turn: Option<app_chat::Turn>,
    app_finished: Option<app_chat::Finished>,
    pub(crate) activity: activity::Activity,
    /// Held while a turn or an undo runs. See `History::claim_turn`.
    turn: Option<std::fs::File>,
    saved_live: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConversationExit {
    Close,
    New,
}

#[derive(Default)]
pub(crate) struct ComposerDraft {
    pub(crate) text: String,
    pub(crate) attachments: Vec<PathBuf>,
}

impl ComposerDraft {
    fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty()
    }
}

impl Conversation {
    pub(crate) fn new(selected: Option<Provider>) -> Self {
        Self {
            model: Model::new(selected),
            queued: Default::default(),
            active: None,
            launched: None,
            repair: None,
            questions: Vec::new(),
            stopping: false,
            history_dirty: false,
            last_checkpoint_error: None,
            checkpoint_retry_after: None,
            app_turn: None,
            app_finished: None,
            activity: Default::default(),
            turn: None,
            saved_live: None,
        }
    }

    /// A blank conversation picks up the project's most recently saved one, keeping its provider
    /// session and model choice, so a reopened editor continues instead of starting a second chat file.
    pub(crate) fn continue_latest(&mut self, dir: &Path) -> bool {
        let blank = self.model.conversation.is_none() && self.model.rows.is_empty()
            && self.active.is_none() && self.queued.is_empty() && self.repair.is_none();
        let store = history::History::new(dir);
        let Some(mut model) = blank
            .then(|| store.list().ok())
            .flatten()
            .and_then(|list| list.into_iter().find_map(|summary| store.open(summary.id).ok()))
        else {
            return false;
        };
        model.selected = model.selected.or(self.model.selected);
        self.model = model;
        true
    }

    /// Shows what the other editor added to this conversation, while nothing runs here.
    pub(crate) fn sync_saved(&mut self, dir: &Path) -> bool {
        self.active.is_none() && history::History::new(dir).refresh(&mut self.model).unwrap_or(false)
    }

    /// Call it before a turn or an undo. An error means that the other editor runs one.
    pub(crate) fn claim_turn(&mut self, dir: &Path) -> Result<()> {
        if self.turn.is_none() { self.turn = history::History::new(dir).claim_turn()?; }
        Ok(())
    }

    pub(crate) fn start_undo(&mut self, dir: &Path, row: usize, change: Arc<Change>) -> Result<()> {
        self.claim_turn(dir)?;
        match Job::undo(dir.to_owned(), change) {
            Ok(job) => self.active = Some(Active::Undo(job, row)),
            Err(error) => {
                self.turn = None;
                return Err(error);
            }
        }
        Ok(())
    }

    /// Saves a running turn once a second, so the other editor can show it and a crash loses little.
    fn save_live(&mut self, dir: &Path) {
        if self.history_dirty && self.model.rows.len() > self.model.turn_start
            && self.saved_live.is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
            && matches!(&self.active, Some(Active::Turn(job, _)) if job.prompt_accepted())
        {
            self.saved_live = Some(Instant::now());
            self.history_dirty = history::History::new(dir).save(&mut self.model).is_err();
        }
    }

    pub(crate) fn checkpoint(&mut self, dir: &Path) -> bool {
        if !self.history_dirty {
            return true;
        }
        if self.checkpoint_retry_after.is_some_and(|retry_after| Instant::now() < retry_after) {
            return false;
        }
        if matches!(&self.active, Some(Active::Turn(job, _)) if !job.prompt_accepted()) {
            // A blocked preflight still owns a draft, not a saved chat turn.
            return true;
        }
        match history::History::new(dir).save(&mut self.model) {
            Ok(()) => {
                self.history_dirty = false;
                self.last_checkpoint_error = None;
                self.checkpoint_retry_after = None;
                true
            }
            Err(error) => {
                let message = format!("Could not save conversation: {error:#}");
                if self.last_checkpoint_error.as_deref() != Some(&message) {
                    self.model.rows.push(Row::Error(message.clone()));
                }
                self.last_checkpoint_error = Some(message);
                self.checkpoint_retry_after = Some(Instant::now() + Duration::from_millis(100));
                false
            }
        }
    }

    pub(crate) fn close(&mut self, dir: &Path, draft: &ComposerDraft, exit: ConversationExit) -> std::result::Result<Option<Self>, ()> {
        if !draft.is_empty() {
            return Err(());
        }
        if !self.checkpoint(dir) {
            return Err(());
        }
        let replacement = Self::new(self.model.selected);
        let mut closed = std::mem::replace(self, replacement);
        if exit == ConversationExit::New {
            closed.queued.clear();
            closed.repair = None;
            closed.stop_turn();
        }
        Ok((closed.active.is_some() || !closed.queued.is_empty() || closed.repair.is_some()).then_some(closed))
    }

    pub(crate) fn stop_turn(&mut self) {
        if let Some(Active::Turn(job, _)) = &self.active {
            self.stopping = true;
            job.stop();
            self.questions.clear();
        }
    }

    fn pending_question(&mut self, request: &Arc<f2_questions::Question>) -> Option<&mut PendingQuestion> {
        self.questions.first_mut().filter(|question| Arc::ptr_eq(&question.request, request))
    }

    pub(crate) fn answer(&mut self, request: &Arc<f2_questions::Question>, answers: &[f2_questions::Answer]) -> Result<()> {
        let Some(Active::Turn(job, _)) = &self.active else { anyhow::bail!("This turn has ended.") };
        anyhow::ensure!(!self.stopping && self.questions.iter().any(|pending| Arc::ptr_eq(&pending.request, request)),
            "This question is no longer waiting for an answer.");
        job.answer(request, answers)?;
        self.questions.retain(|pending| !Arc::ptr_eq(&pending.request, request));
        Ok(())
    }

    pub(crate) fn launch_next(&mut self, start: impl FnOnce(Request) -> Result<Job>) -> bool {
        if self.repair.is_some() { return false; }
        let Some(dir) = self.queued.iter().next().map(|(_, request)| request.dir.clone()) else { return false };
        // The other editor's turn goes first. The message stays in the queue.
        if self.claim_turn(&dir).is_err() { return false; }
        self.queued.next().is_some_and(|request| self.launch(request, start))
    }

    pub(crate) fn retry(&mut self, expected: &Arc<Request>, agent: Option<PathBuf>, start: impl FnOnce(Request) -> Result<Job>) -> bool {
        if self.active.is_some() { return false; }
        let Some(agent) = agent else { return false };
        if !self.repair.as_ref().is_some_and(|(request, _)| Arc::ptr_eq(request, expected))
            || self.claim_turn(&expected.dir).is_err() { return false; }
        let Some(repair) = self.repair.take() else { return false };
        let mut request = repair.0.as_ref().clone();
        request.agent = agent;
        let accepted = self.launch(request, start);
        if !accepted { self.repair = Some(repair); }
        accepted
    }

    pub(crate) fn launch(&mut self, request: Request, start: impl FnOnce(Request) -> Result<Job>) -> bool {
        self.launch_with_resume(request, true, start)
    }

    fn launch_with_resume(&mut self, mut request: Request, resume: bool, start: impl FnOnce(Request) -> Result<Job>) -> bool {
        // The agent must go on from the newest turn, also when the other editor ran it.
        self.sync_saved(&request.dir);
        let provider = request.provider;
        let index = provider as usize;
        request.session = self.model.sessions[index].clone().filter(|_| resume);
        if request.session.is_some() && let Some(choice) = &self.model.session_choices[index] {
            request.choice = choice.clone();
        }
        let draft = Arc::new(request.clone());
        match self.claim_turn(&request.dir).and_then(|()| start(request)) {
            Ok(job) => {
                let row = self.model.rows.len();
                self.model.selected = Some(provider);
                if !resume { self.model.sessions[index] = None; }
                self.model.session_choices[index] = Some(draft.choice.clone());
                self.model.begin(draft.user.clone());
                self.history_dirty = true;
                if !draft.attachments.is_empty() {
                    self.model.rows.push(Row::Attachments(draft.attachments.clone()));
                    self.model.turn_start = self.model.rows.len();
                }
                self.active = Some(Active::Turn(job, provider));
                self.activity = Default::default();
                self.launched = Some((row, draft));
                true
            }
            Err(error) => {
                self.turn = None;
                if let Some(blocked) = error.downcast_ref::<f2_provider_settings::Blocked>() {
                    self.repair = Some((draft, *blocked));
                    // The conversation owns the draft until explicit Retry or Discard.
                    return true;
                }
                self.model.rows.push(Row::Error(format!("Could not start chat: {error:#}")));
                self.history_dirty = true;
                false
            }
        }
    }

    pub(crate) fn drain(&mut self, dir: &Path) -> (bool, Option<DiskSnapshot>) {
        let mut redraw = match &self.active {
            Some(Active::Turn(job, _)) => job.poll_activity(&mut self.activity),
            _ => false,
        };
        let mut disk = None;
        let deadline = Instant::now() + Duration::from_millis(2);
        for _ in 0..128 {
            let Some(active) = &self.active else { break };
            let update = match active.job().updates().try_recv() {
                Ok(update) => update,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let stopped = self.stopping;
                    let error = (!stopped).then_some("The chat worker stopped unexpectedly.");
                    self.finish_app_turn(stopped, error, None, None);
                    self.model.rows.push(match error {
                        Some(error) => Row::Error(error.into()),
                        None => Row::Note("Stopped".into()),
                    });
                    self.history_dirty = true;
                    self.active = None;
                    self.launched = None;
                    self.questions.clear();
                    redraw = true;
                    break;
                }
            };
            redraw = true;
            match (active, update) {
                (Active::Undo(_, row), Update::Undone(result)) => {
                    match result {
                        Ok(snapshot) => {
                            disk = snapshot;
                            if let Row::Edits { undo, .. } = &mut self.model.rows[*row] {
                                *undo = EditUndo::Undone;
                                self.history_dirty = true;
                            }
                        }
                        Err(error) => self
                            .model
                            .rows
                            .push(Row::Error(format!("Undo failed: {error:#}"))),
                    }
                    self.active = None;
                }
                (Active::Turn(job, provider), Update::Done { stopped, error, change, disk: snapshot }) => {
                    let provider = *provider;
                    if let Some(turn) = &mut self.app_turn && job.prompt_accepted() {
                        turn.start(vec![]);
                    }
                    let stopped = stopped || self.stopping;
                    let error = if stopped { None } else { error };
                    self.finish_app_turn(stopped, error.as_deref(), change.as_ref(), snapshot.as_deref());
                    disk = snapshot;
                    self.history_dirty = true;
                    self.model.update(provider, Update::Done { stopped, error, change, disk: None });
                    self.active = None;
                    self.launched = None;
                    self.questions.clear();
                }
                (Active::Turn(..), Update::NeedsRepair(blocked)) => {
                    let error = blocked.to_string();
                    self.finish_app_turn(self.stopping, (!self.stopping).then_some(error.as_str()), None, None);
                    if let Some((row, draft)) = self.launched.take() {
                        self.model.rows.truncate(row);
                        if self.stopping {
                            self.model.rows.push(Row::Note("Stopped".into()));
                            self.history_dirty = true;
                        } else {
                            self.repair = Some((draft, blocked));
                        }
                    }
                    self.active = None;
                    self.questions.clear();
                }
                (Active::Turn(..), Update::Stream(stream::Event::Question(question))) => {
                    if !self.stopping { self.questions.push(PendingQuestion::new(question)); }
                }
                (Active::Turn(..), Update::Stream(stream::Event::QuestionClosed(question))) => {
                    self.questions.retain(|pending| !Arc::ptr_eq(&pending.request, &question));
                }
                (Active::Turn(_, provider), update) => {
                    if let Update::Stream(event) = &update { self.activity.observe(event); }
                    self.history_dirty = true;
                    self.model.update(*provider, update);
                }
                _ => {}
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        // A worker snapshot can predate an editor save. Let the normal
        // disk poll reconcile that case against the newer saved draft.
        if self.model.invalidated {
            disk = None;
        }
        if self.active.is_none() {
            self.activity = Default::default();
            if redraw { self.stopping = false; }
            self.checkpoint(dir);
            self.turn = None;
        } else {
            if let Some(turn) = &mut self.app_turn
                && self.active.as_ref().is_some_and(|active| active.job().prompt_accepted())
            {
                turn.start(self.activity.report());
            }
            self.save_live(dir);
        }
        (redraw, disk)
    }
}

pub struct Chat {
    providers: Vec<(Provider, PathBuf)>,
    provider_check: Option<Instant>,
    provider_error: Option<String>,
    catalogs: [models::Catalog; 2],
    discovery: [Option<std::sync::mpsc::Receiver<models::Catalog>>; 2],
    picker: Option<Picker>,
    compact_settings: bool,
    desktop_settings: Option<bool>,
    running_tools_expanded: bool,
    skills: std::collections::BTreeSet<skills::Skill>,
    conversation: Conversation,
    background: Option<Conversation>,
    compose: editing::TextField,
    attachments: Vec<PathBuf>,
    preview_attachment: Option<PathBuf>,
    history: Option<HistoryView>,
    focus: FocusHandle,
    answer_focus: FocusHandle,
    answer_field: Option<(Arc<f2_questions::Question>, usize)>,
    scroll: ScrollHandle,
    follow_latest: bool,
    expanded_activity: std::collections::BTreeSet<usize>,
    expanded_messages: std::collections::BTreeSet<usize>,
    copied_message: Option<(usize, Instant)>,
    close_window: bool,
    undo_polled: Option<Instant>,
    undo_probe: Option<std::sync::mpsc::Receiver<UndoBlocks>>,
    saved_polled: Option<Instant>,
    /// The user pressed "New chat" in this window, so `app chat` must not pick the latest saved one back up.
    started_new: bool,
}

pub(crate) struct PendingQuestion {
    pub(crate) request: Arc<f2_questions::Question>,
    fields: Vec<AnswerField>,
    error: Option<String>,
}

struct AnswerField {
    options: std::collections::BTreeSet<usize>,
    custom: Option<editing::TextField>,
}

impl PendingQuestion {
    fn new(request: Arc<f2_questions::Question>) -> Self {
        let fields = request.prompts.iter().map(|prompt| AnswerField {
            options: Default::default(),
            custom: prompt.options.is_empty().then(|| editing::TextField::new("", false)),
        }).collect();
        Self { request, fields, error: None }
    }

    fn answers(&self) -> Vec<f2_questions::Answer> {
        self.fields.iter().map(|field| f2_questions::Answer {
            options: field.options.clone(),
            text: field.custom.as_ref().map(|text| text.text.clone()),
        }).collect()
    }
}

struct HistoryView {
    summaries: Vec<history::Summary>,
    query: editing::TextField,
    rename: Option<(history::Id, editing::TextField)>,
    confirm_delete: Option<(history::Id, String)>,
    error: Option<String>,
}

impl HistoryView {
    fn refresh(&mut self, store: &history::History) {
        match store.list() {
            Ok(summaries) => self.summaries = summaries,
            Err(error) => self.error = Some(format!("Could not read conversations: {error:#}")),
        }
    }

    fn new(store: &history::History) -> Self {
        let mut view = Self {
            summaries: vec![],
            query: editing::TextField::new("", false),
            rename: None,
            confirm_delete: None,
            error: None,
        };
        view.refresh(store);
        view
    }

    fn visible(&self) -> impl Iterator<Item = &history::Summary> {
        let query = self.query.text.trim().to_lowercase();
        self.summaries.iter().filter(move |summary| summary.title.to_lowercase().contains(&query))
    }

    fn request_delete(&mut self, id: history::Id, title: &str) {
        self.confirm_delete = Some((id, title.to_owned()));
        self.rename = None;
        self.error = None;
    }

    fn confirm_delete(&mut self, store: &history::History) -> Option<history::Id> {
        let (id, _) = self.confirm_delete.as_ref()?;
        let id = *id;
        match store.delete(id) {
            Ok(()) => {
                self.confirm_delete = None;
                self.error = None;
                self.refresh(store);
                Some(id)
            }
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                None
            }
        }
    }

    fn submit_rename(&mut self, store: &history::History) {
        if let Some((id, field)) = &self.rename {
            match store.rename(*id, &field.text) {
                Ok(()) => {
                    self.rename = None;
                    self.error = None;
                    self.refresh(store);
                }
                Err(error) => self.error = Some(format!("{error:#}")),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Picker {
    Model,
    Effort,
}

pub(crate) const PROVIDERS: [Provider; 2] = [Provider::Claude, Provider::Codex];

impl Chat {
    fn new(focus: FocusHandle, answer_focus: FocusHandle) -> Self {
        Self {
            providers: vec![],
            provider_check: None,
            provider_error: None,
            catalogs: PROVIDERS.map(models::Catalog::fallback),
            discovery: [None, None],
            picker: None,
            compact_settings: false,
            desktop_settings: None,
            running_tools_expanded: false,
            skills: Default::default(),
            conversation: Conversation::new(None),
            background: None,
            compose: editing::TextField::new("", true),
            attachments: vec![],
            preview_attachment: None,
            history: None,
            focus,
            answer_focus,
            answer_field: None,
            scroll: ScrollHandle::new(),
            follow_latest: true,
            expanded_activity: Default::default(),
            expanded_messages: Default::default(),
            copied_message: None,
            close_window: false,
            undo_polled: None,
            undo_probe: None,
            saved_polled: None,
            started_new: false,
        }
    }

    fn refresh_providers(&mut self) -> bool {
        self.provider_check = Some(Instant::now());
        let enabled = f2_provider_settings::Settings::current().and_then(|setup| setup.enabled());
        let error = enabled.as_ref().err().map(|error| format!("{error:#}"));
        let mut changed = self.provider_error != error;
        self.provider_error = error;
        let providers: Vec<_> = PROVIDERS
            .into_iter()
            .filter(|provider| enabled.as_ref().is_ok_and(|state| state[*provider as usize]))
            .filter_map(|provider| {
                let path = if capture_only() {
                    if !proof_fixture() || provider != Provider::Claude { return None; }
                    std::env::current_exe().ok()?
                } else {
                    provider.executable()?
                };
                Some((provider, path))
            })
            .collect();
        for (provider, path) in &providers {
            if !self.providers.contains(&(*provider, path.clone())) {
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let (provider, path) = (*provider, path.clone());
                let index = provider as usize;
                self.catalogs[index] = models::Catalog::fallback(provider);
                self.discovery[index] = Some(rx);
                let _ = std::thread::Builder::new()
                    .name("plastic-chat-models".into())
                    .spawn(move || {
                        let _ = tx.send(models::Catalog::discover(provider, &path));
                    });
            }
        }
        changed |= self.providers != providers;
        self.providers = providers;
        if self.conversation.active.is_none() {
            let selected = f2_provider_settings::reconcile(&self.providers, self.conversation.model.selected);
            changed |= self.conversation.model.selected != selected;
            if self.conversation.model.selected != selected {
                self.picker = None;
                self.conversation.model.selected = selected;
            }
        }
        changed
    }

    fn reset(&mut self) {
        self.conversation = Conversation::new(self.conversation.model.selected);
        self.compose = editing::TextField::new("", true);
        self.answer_field = None;
        self.attachments.clear();
        self.preview_attachment = None;
        self.history = None;
        self.undo_probe = None;
        self.undo_polled = None;
        self.picker = None;
        self.compact_settings = false;
        self.desktop_settings = None;
        self.running_tools_expanded = false;
        self.skills.clear();
        self.expanded_activity.clear();
        self.expanded_messages.clear();
        self.copied_message = None;
        self.jump_to_latest();
    }

    fn composer_draft(&self) -> ComposerDraft {
        ComposerDraft {
            text: self.compose.text.clone(),
            attachments: self.attachments.clone(),
        }
    }

    /// `app chat` continues the latest saved conversation unless the user chose "New chat" in this panel.
    fn can_continue_latest_for_app_chat(&self) -> bool {
        !self.started_new && self.background.is_none() && self.composer_draft().is_empty()
    }

    fn close_conversation(&mut self, dir: &Path, exit: ConversationExit) -> std::result::Result<(), &'static str> {
        let draft = self.composer_draft();
        if let Ok(background) = self.conversation.close(dir, &draft, exit) {
            self.started_new |= exit == ConversationExit::New;
            if background.is_some() {
                debug_assert!(self.background.is_none());
                self.background = background;
            }
            self.reset();
            Ok(())
        } else if !draft.is_empty() {
            Err("Send or clear the draft before closing this conversation.")
        } else {
            Err("Could not save the conversation before closing it.")
        }
    }

    fn reopen_background(&mut self) -> bool {
        if !self.compose.text.trim().is_empty() || !self.attachments.is_empty() {
            return false;
        }
        if let Some(background) = self.background.take() {
            self.reset();
            self.conversation = background;
            self.started_new = false;
            true
        } else {
            false
        }
    }

    fn jump_to_latest(&mut self) {
        self.follow_latest = true;
        self.scroll.scroll_to_bottom();
    }

    pub(crate) fn composer_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window) || self.answer_focus.is_focused(window)
    }

    pub(crate) fn stop_turn(&mut self) {
        self.conversation.stop_turn();
    }

    pub fn wait_to_close(&mut self) -> bool {
        let conversation = self.background.as_mut().unwrap_or(&mut self.conversation);
        if conversation.active.is_none() {
            return false;
        }
        self.close_window = true;
        conversation.queued.clear();
        conversation.stop_turn();
        true
    }

    pub fn take_job(&mut self) -> Option<Job> {
        let conversation = self.background.as_mut().unwrap_or(&mut self.conversation);
        let job = conversation.active.take()?.into_job();
        job.stop();
        Some(job)
    }

    pub(crate) fn stop_and_reap(&mut self) {
        self.conversation.queued.clear();
        if let Some(job) = self.conversation.active.take().map(Active::into_job) {
            job.reap();
        }
        self.conversation.turn = None;
        if let Some(background) = &mut self.background {
            background.queued.clear();
            if let Some(job) = background.active.take().map(Active::into_job) {
                job.reap();
            }
            background.turn = None;
        }
    }

    pub fn reconciling_disk(&self) -> bool {
        self.conversation.active.is_some()
            || self.background.as_ref().is_some_and(|background| background.active.is_some())
    }

    pub fn editor_saved(&mut self) {
        self.conversation.model.editor_saved();
        if let Some(background) = &mut self.background {
            background.model.editor_saved();
        }
    }

    fn catalog(&self, provider: Provider) -> Option<&models::Catalog> {
        let index = provider as usize;
        self.discovery[index].is_none().then_some(&self.catalogs[index])
    }

    fn displayed_choice(&self, provider: Provider, preferences: &serde_json::Value) -> models::Choice {
        self.conversation.model.turn_choice(provider, preferences, self.catalog(provider))
            .unwrap_or_else(|| self.conversation.model.choice(provider, preferences))
    }

    fn poll_undo(&mut self, dir: &Path, visible: bool) -> bool {
        if let Some(probe) = &self.undo_probe {
            return match probe.try_recv() {
                Err(TryRecvError::Empty) => false,
                result => {
                    self.undo_probe = None;
                    result.is_ok_and(|blocks| self.conversation.model.apply_undo_blocks(blocks))
                }
            };
        }
        if !visible
            || self
                .undo_polled
                .is_some_and(|last| last.elapsed() < Duration::from_millis(500))
        {
            return false;
        }
        self.undo_polled = Some(Instant::now());
        let candidates = self.conversation.model.undo_candidates();
        if !candidates.is_empty() {
            self.undo_probe = process::probe_undo(dir.to_owned(), candidates).ok();
        }
        false
    }

    fn send(&mut self, dir: &Path, playhead: f64, selection: Vec<String>, preferences: &serde_json::Value) {
        let user = self.compose.text.trim();
        if matches!(self.conversation.active, Some(Active::Undo(..))) || (user.is_empty() && self.attachments.is_empty())
            || self.close_window || self.background.is_some() || self.conversation.repair.is_some() {
            return;
        }
        if user.len() > 32 * 1024 {
            self.conversation.model.rows.push(Row::Error(
                "The message exceeds 32 KB. Shorten it and retry.".into(),
            ));
        } else if let Some((provider, agent)) = self
            .providers
            .iter()
            .find(|(provider, _)| Some(*provider) == self.conversation.model.selected)
        {
            let provider = *provider;
            let Some(choice) = self.conversation.model.turn_choice(provider, preferences, self.catalog(provider)) else { return };
            let request = Request {
                provider,
                agent: agent.clone(),
                dir: dir.to_path_buf(),
                playhead,
                selection,
                session: None,
                choice,
                skills: self.skills.iter().copied().collect(),
                user: user.into(),
                attachments: self.attachments.clone(),
            };
            let accepted = if self.conversation.active.is_none() && self.conversation.queued.is_empty() {
                let started = self.conversation.launch(request, Job::launch);
                if started {
                    self.picker = None;
                    self.compact_settings = false;
                }
                started
            } else if self.conversation.queued.add(request) {
                true
            } else {
                self.conversation.model.rows.push(Row::Error("Queue is full. Remove a queued message and retry.".into()));
                false
            };
            if accepted {
                self.compose = editing::TextField::new("", true);
                self.attachments.clear();
                self.preview_attachment = None;
            }
        }
        self.jump_to_latest();
    }

    fn steer_queued(&mut self, id: u64) {
        if !matches!(self.conversation.active, Some(Active::Turn(..))) || self.conversation.stopping {
            return;
        }
        if self.conversation.queued.steer(id) {
            // Match the reference editor's fallback for providers without in-turn input.
            self.stop_turn();
        }
    }

    fn undo(&mut self, row: usize, dir: &Path, revision: &str) {
        if self.conversation.active.is_some() || self.background.is_some() {
            return;
        }
        let Some(Row::Edits {
            undo: EditUndo::Available(change),
            ..
        }) = self.conversation.model.rows.get(row)
        else {
            return;
        };
        if !change.matches_revision(revision) {
            return;
        }
        let change = change.clone();
        if let Err(error) = self.conversation.start_undo(dir, row, change) {
            self.conversation.model.rows.push(Row::Error(format!("Undo failed: {error:#}")));
        }
        self.jump_to_latest();
    }
}

impl Preview {
    pub(super) fn open_dashboard_draft(&mut self, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_chat(window, cx);
        if let Some(chat) = &mut self.chat {
            chat.compose = editing::TextField::new(prompt, true);
        }
    }

    pub(crate) fn attach_chat_files(&mut self, paths: &[PathBuf], window: &mut Window) {
        if let Some(chat) = &mut self.chat {
            attachments::add(&mut chat.attachments, paths);
            window.focus(&chat.focus);
        }
    }

    pub(super) fn local_dropped_files(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        paths.iter().filter_map(|path| {
            if capture_only() { proof_file(&self.dir, path) } else { local_drop_file(path) }
        }).collect()
    }

    pub(crate) fn proof_chat(
        &mut self, action: crate::app::ChatAction, window: &mut Window, cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        use crate::app::ChatAction;
        anyhow::ensure!(self.no_activate && self.prompt.is_none() && !self.close_prompt.visible()
            && self.inline.is_none() && !self.export_dialog
            && self.chrome.panel_open(crate::chrome::SidePanel::Chat, f32::from(window.viewport_size().width)),
            "chat actions require the open background chat panel");
        let chat = self.chat.as_mut().context("chat is not open")?;
        match action {
            ChatAction::Draft { text } => {
                anyhow::ensure!(text.len() <= 32 * 1024, "chat draft exceeds 32 KB");
                if let Some(history) = &mut chat.history {
                    let field = history.rename.as_mut().map_or(&mut history.query, |(_, field)| field);
                    *field = editing::TextField::new(&text, false);
                } else {
                    chat.compose = editing::TextField::new(&text, true);
                }
            }
            ChatAction::Attach { path } => {
                anyhow::ensure!(chat.history.is_none(), "attach needs the composer");
                let path = proof_file(&self.dir, &path).context("attach needs a local file inside the project")?;
                let position = self.chrome.measured.point("chat_input").context("composer is not visible")?;
                anyhow::ensure!(self.chrome.measured.contains("chat_input", &position), "composer is not visible");
                self.route_file_drop(&[path], position, window);
            }
            ChatAction::Scroll { fraction } => {
                anyhow::ensure!(chat.history.is_none() && (0.0..=1.0).contains(&fraction),
                    "scroll needs the transcript and a fraction between 0 and 1");
                chat.follow_latest = fraction == 1.0;
                let offset = chat.scroll.max_offset().height * fraction;
                chat.scroll.set_offset(gpui::point(px(0.), -offset));
            }
        }
        cx.notify();
        Ok(())
    }

    /// The window's chat panel. On first use it shows the project's latest saved conversation,
    /// so a reopened editor and `app chat` continue the same chat the user sees.
    pub(crate) fn chat_or_latest(&mut self, cx: &mut Context<Self>) -> &mut Chat {
        if self.chat.is_none() {
            let mut chat = Chat::new(cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true));
            if chat.conversation.continue_latest(&self.dir) {
                chat.jump_to_latest();
            }
            self.chat = Some(chat);
        }
        self.chat.as_mut().expect("chat was just created")
    }

    pub fn toggle_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompt.is_some() || self.inline.is_some() || self.export_dialog {
            return;
        }
        let width = f32::from(window.viewport_size().width);
        let panel = crate::chrome::SidePanel::Chat;
        let open = !self.chrome.panel_open(panel, width);
        self.chrome.set_panel(panel, width, open);
        if !open {
            window.focus(&self.focus);
        } else {
            let chat = self.chat_or_latest(cx);
            chat.refresh_providers();
            window.focus(&chat.focus);
        }
        cx.notify();
    }

    fn send_chat(&mut self) {
        let playhead = self.playhead().secs();
        let selection = self.selection.iter().cloned().collect();
        if let Some(chat) = &mut self.chat {
            let previous = chat.conversation.model.selected;
            chat.refresh_providers();
            // The draft stays, and nothing is written into a conversation that the other editor is writing.
            if chat.conversation.active.is_none() && chat.background.is_none()
                && history::History::new(&self.dir).turn_elsewhere()
            {
                self.note = Some("A chat turn from your iPhone is running. Send this when it is done.".into());
                return;
            }
            if previous.is_none() || previous == chat.conversation.model.selected {
                chat.send(&self.dir, playhead, selection, &self.app.chat_models);
            }
        }
    }

    fn open_chat_agent_settings(&mut self, cx: &mut Context<Self>) {
        if capture_only() { return; }
        if let Err(error) = crate::u5_dashboard::open_agent_settings()
            && let Some(chat) = &mut self.chat
        {
            chat.provider_error = Some(format!("Could not open agent settings: {error:#}"));
            cx.notify();
        }
    }

    fn retry_chat_provider(&mut self, expected: Option<&Arc<Request>>, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.chat else { return };
        chat.refresh_providers();
        if let Some(request) = expected {
            let agent = chat.providers.iter().find(|(provider, _)| *provider == request.provider)
                .map(|(_, agent)| agent.clone());
            chat.conversation.retry(request, agent, Job::launch);
            chat.jump_to_latest();
        } else if chat.conversation.repair.is_none() {
            self.send_chat();
        }
        cx.notify();
    }

    pub fn chat_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let width = f32::from(window.viewport_size().width);
        if self.chrome.panel_open(crate::chrome::SidePanel::Chat, width)
            && self.chat.as_ref().is_some_and(|chat| chat.answer_focus.is_focused(window))
        {
            return self.chat_answer_key(key, window, cx);
        }
        if !self.chrome.panel_open(crate::chrome::SidePanel::Chat, width)
            || (key.key == "escape" && self.chrome.active_drawer(width) == Some(crate::chrome::SidePanel::Chat)
                && self.chat.as_ref().is_none_or(|chat| chat.history.is_none()))
        {
            return false;
        }
        let Some(chat) = self
            .chat
            .as_mut()
            .filter(|chat| chat.focus.is_focused(window))
        else {
            return false;
        };
        if key.key == "tab" {
            return false;
        }
        let paste = || crate::text_commands::paste(cx);
        if let Some(history) = &mut chat.history {
            let field = history.rename.as_mut().map_or(&mut history.query, |(_, field)| field);
            match field.key(key, paste) {
                editing::FieldKey::Commit => history.submit_rename(&history::History::new(&self.dir)),
                editing::FieldKey::Cancel => {
                    if history.rename.take().is_none() && history.confirm_delete.take().is_none() {
                        chat.history = None;
                    }
                }
                editing::FieldKey::Copy(text) => crate::text_commands::copy(cx, text),
                _ => {}
            }
            return true;
        }
        match chat.compose.key(key, paste) {
            editing::FieldKey::Commit => self.send_chat(),
            editing::FieldKey::Cancel => window.focus(&self.focus),
            editing::FieldKey::Copy(text) => {
                crate::text_commands::copy(cx, text)
            }
            _ => {}
        }
        true
    }

    pub fn poll_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let visible = self.chrome.panel_open(crate::chrome::SidePanel::Chat, f32::from(window.viewport_size().width));
        let Some(chat) = &mut self.chat else {
            return false;
        };
        if visible && chat.provider_check.is_none_or(|last| last.elapsed() >= Duration::from_secs(1))
            && chat.refresh_providers()
        {
            cx.notify();
        }
        for (catalog, pending) in chat.catalogs.iter_mut().zip(&mut chat.discovery) {
            if let Some(rx) = pending {
                match rx.try_recv() {
                    Ok(result) => {
                        *catalog = result;
                        *pending = None;
                        cx.notify();
                    }
                    Err(TryRecvError::Disconnected) => {
                        *pending = None;
                        cx.notify();
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
        }
        let detached = chat.background.is_some();
        let running = chat.background.as_mut().unwrap_or(&mut chat.conversation);
        if running.active.is_none() && running.repair.is_none() && !running.queued.is_empty() && !chat.close_window {
            if running.claim_turn(&self.dir).is_ok() {
                if !running.launch_next(Job::launch) {
                    running.checkpoint(&self.dir);
                }
                cx.notify();
            }
            return false;
        }
        if running.active.is_none() && !detached {
            if chat.copied_message.is_some_and(|(_, when)| when.elapsed() >= Duration::from_millis(1500)) {
                chat.copied_message = None;
                cx.notify();
            }
            if chat.poll_undo(&self.dir, visible) {
                cx.notify();
            }
            if chat.saved_polled.is_none_or(|last| last.elapsed() >= Duration::from_millis(500)) {
                chat.saved_polled = Some(Instant::now());
                if chat.conversation.sync_saved(&self.dir) {
                    if chat.follow_latest { chat.scroll.scroll_to_bottom(); }
                    cx.notify();
                }
            }
            return false;
        }
        let (redraw, disk) = running.drain(&self.dir);
        let status = running.app_status();
        let activity_changed = self.app.chat_status != status;
        self.app.chat_status = status;
        let app_finished = running.app_finished.take();
        if !detached && chat.answer_field.as_ref().is_some_and(|(request, _)| {
            !running.questions.first().is_some_and(|pending| Arc::ptr_eq(request, &pending.request))
        }) {
            chat.answer_field = None;
            if chat.answer_focus.is_focused(window) { window.focus(&chat.focus); }
        }
        let close = running.active.is_none() && std::mem::take(&mut chat.close_window);
        let finished_background = detached && running.active.is_none() && running.repair.is_none()
            && running.queued.is_empty() && !running.history_dirty;
        if finished_background {
            chat.background = None;
            if let Some(history) = &mut chat.history {
                history.refresh(&history::History::new(&self.dir));
            }
        }
        if redraw && !detached && chat.follow_latest {
            chat.scroll.scroll_to_bottom();
        }
        if let Some(disk) = disk {
            let (project, revision) = *disk;
            let disk = self.app.observe_disk(project, revision);
            self.merge_disk(disk);
        }
        if let Some(finished) = app_finished {
            finished.publish(&mut self.app);
        }
        if redraw || finished_background || (visible && activity_changed) {
            cx.notify();
        }
        if close && self.prepare_close(window) {
            window.remove_window();
            return true;
        }
        false
    }

    fn chat_message(&self, chat: &Chat, index: usize, provider: Option<Provider>, text: &str, cx: &mut Context<Self>) -> gpui::Div {
        let expanded = chat.expanded_messages.contains(&index);
        let can_expand = message_can_expand(text);
        let copied = chat.copied_message.is_some_and(|(row, _)| row == index);
        let body = div().id(("chat-message-text", index)).min_w(px(0.)).text_size(t::ui(t::BODY))
            .when(can_expand && !expanded, |body| body.max_h(px(146.)).overflow_hidden())
            .relative().child(self.chrome.measured.mark(format!("chat_body_{index}")))
            .child(text.to_owned());
        let bubble = div().flex().flex_col().gap(px(t::XS)).min_w(px(0.))
            .when(provider.is_none(), |bubble| bubble.max_w(gpui::relative(0.8)).p(px(t::SM))
                .rounded(px(t::LG)).bg(rgb(t::RAISED)))
            .child(body)
            .when(can_expand, |row| row.child(self.chrome.measured.editor_action(
                t::keyboard_button(button(("chat-expand", index), if expanded { "Show less" } else { "Show full message" }))
                    .h(px(22.)).text_size(t::ui(t::META)),
                format!("chat_expand_{index}"), cx, move |this, _, cx| {
                if let Some(chat) = &mut this.chat {
                    if !chat.expanded_messages.remove(&index) { chat.expanded_messages.insert(index); }
                    cx.notify();
                }
            })));
        div().flex().flex_col()
            .gap(px(t::XS))
            .when(provider.is_none(), |row| row.items_end())
            .when_some(provider, |row, provider| row
                .child(div().text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY)).child(provider.label()))
                .relative().child(self.chrome.measured.mark("chat_assistant")))
            .child(bubble)
            .children(attachments::linked_files(text).enumerate().map(|(file, (label, path))| {
                self.chat_file(chat, &format!("chat_link_{index}_{file}"), label, path, None, cx)
            }))
            .child(flex_row().when(provider.is_none(), |row| row.justify_end()).child(self.chrome.measured.editor_action(
                t::icon_button(("chat-copy", index), Icon::Copy, if copied { "Copied" }
                    else if provider.is_some() { "Copy reply" } else { "Copy message" }, copied)
                    .h(px(24.)).w(px(24.)),
                format!("chat_copy_{index}"), cx, move |this, _, cx| {
                if let Some(chat) = &mut this.chat
                    && chat.conversation.model.copy_message(index, |text| {
                        if capture_only() {
                            let _ = proof_sidecars(&this.dir).and_then(|dir|
                                crate::app::atomic_json(&dir.join("proof-chat-copy.json"), &text.into()));
                        } else {
                            crate::text_commands::copy(cx, text);
                        }
                    })
                {
                    chat.copied_message = Some((index, Instant::now()));
                    cx.notify();
                }
            })))
    }

    fn chat_file(&self, chat: &Chat, key: &str, label: &str, path: &Path, remove: Option<usize>, cx: &mut Context<Self>) -> gpui::Div {
        let project_path = capture_only().then(|| proof_file(&self.dir, path)).flatten();
        let path = if capture_only() {
            project_path.as_deref().unwrap_or(Path::new(""))
        } else { path };
        let local = attachments::local_file(path);
        let local_image = local && attachments::image(path);
        let expanded = chat.preview_attachment.as_deref() == Some(path) && local_image;
        let preview = path.to_owned();
        #[cfg(target_os = "macos")]
        let playback = path.to_owned();
        let reveal = path.to_owned();
        div().flex().flex_col().gap(px(t::XS))
            .child(flex_row()
                .min_w(px(0.)).gap(px(t::XS))
                .when(local_image, |row| row.child(self.chrome.measured.editor_action(
                    div().id(gpui::SharedString::from(format!("{key}_thumbnail"))).cursor_pointer().flex_none().size(px(28.))
                        .rounded(px(t::XS)).overflow_hidden()
                        .child(gpui::img(path).size_full().object_fit(gpui::ObjectFit::Cover)),
                    format!("{key}_thumbnail"), cx, move |this, _, cx| {
                    if let Some(chat) = &mut this.chat {
                        chat.preview_attachment = (chat.preview_attachment.as_ref() != Some(&preview)).then(|| preview.clone());
                        cx.notify();
                    }
                })))
                .child(div().flex_1().min_w(px(0.)).truncate().text_size(t::ui(t::META)).child(label.to_owned()))
                .when(cfg!(target_os = "macos") && !self.no_activate && attachments::playable(path), |row| {
                    #[cfg(target_os = "macos")]
                    let row = row.child(self.chrome.measured.editor_action(
                        t::keyboard_button(button(gpui::SharedString::from(format!("{key}_quick_look")), "Preview"))
                            .h(px(20.)).text_size(t::ui(t::META)),
                        format!("{key}_quick_look"), cx, move |this, _, cx| {
                            if let Err(error) = attachments::preview(&playback, this.no_activate || capture_only())
                                && let Some(chat) = &mut this.chat
                            {
                                chat.conversation.model.rows.push(Row::Error(format!("Could not preview attachment: {error}")));
                                cx.notify();
                            }
                        }));
                    row
                })
                .when(local, |row| row.child(self.chrome.measured.editor_action(
                    t::keyboard_button(button(gpui::SharedString::from(format!("{key}_reveal")), "Reveal")).h(px(20.)).text_size(t::ui(t::META)),
                    format!("{key}_reveal"), cx, move |this, _, cx| {
                    if !attachments::reveal(&reveal, |path| {
                        if capture_only() {
                            if let Some(path) = proof_file(&this.dir, path) {
                                let _ = proof_sidecars(&this.dir).and_then(|dir|
                                    crate::app::atomic_json(&dir.join("proof-chat-reveal.json"), &serde_json::json!(path)));
                            }
                        } else {
                            cx.reveal_path(path);
                        }
                    })
                        && let Some(chat) = &mut this.chat
                    {
                        chat.conversation.model.rows.push(Row::Error("The linked file is not available.".into()));
                        cx.notify();
                    }
                })))
                .when_some(remove, |row, index| row.child(self.chrome.measured.editor_action(
                    t::keyboard_button(button(gpui::SharedString::from(format!("{key}_remove")), "Remove")).h(px(20.)).text_size(t::ui(t::META)),
                    format!("{key}_remove"), cx, move |this, _, cx| {
                    if let Some(chat) = &mut this.chat && index < chat.attachments.len() {
                        let removed = chat.attachments.remove(index);
                        if chat.preview_attachment.as_ref() == Some(&removed) { chat.preview_attachment = None; }
                        cx.notify();
                    }
                }))))
            .when(expanded, |file| file.child(div().relative().w_full().h(px(118.))
                .child(self.chrome.measured.mark(format!("{key}_preview")))
                .child(gpui::img(path).size_full().object_fit(gpui::ObjectFit::Contain))))
    }

    fn chat_queue(&self, chat: &Chat, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        div().id("chat-queued").max_h(px(72.)).overflow_y_scroll()
            .text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY))
            .child("Queued messages")
            .children(chat.conversation.queued.iter().enumerate().map(|(index, (id, request))| {
                let id = *id;
                let label = if request.user.is_empty() { "Attachments only" } else { &request.user };
                flex_row().gap(px(t::XS))
                    .child(div().flex_1().min_w(px(0.)).truncate().child(label.to_owned()))
                    .when(!chat.conversation.stopping, |row| row.child(self.chrome.measured.editor_action(
                        t::keyboard_button(button(("chat-steer", id), "Steer")).h(px(22.)).text_size(t::ui(t::META)),
                        format!("chat_steer_{index}"), cx, move |this, _, cx| {
                        if let Some(chat) = &mut this.chat { chat.steer_queued(id); cx.notify(); }
                    })))
                    .child(self.chrome.measured.editor_action(
                        t::keyboard_button(button(("chat-withdraw", id), "Remove")).h(px(22.)).text_size(t::ui(t::META)),
                        format!("chat_withdraw_{index}"), cx, move |this, _, cx| {
                        if let Some(chat) = &mut this.chat {
                            chat.conversation.queued.withdraw(id);
                            cx.notify();
                        }
                    }))
            }))
    }

    fn chat_history(&self, chat: &Chat, history: &HistoryView, width: f32, focused: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let editing_name = history.rename.is_some();
        let field = history.rename.as_ref().map_or(&history.query, |(_, field)| field);
        let action = |id: &'static str, label: &'static str| {
            t::keyboard_button(button(id, label))
        };
        let measured = &self.chrome.measured;
        let mut list = div().id("chat-history-list").flex_1().min_h(px(0.)).overflow_y_scroll();
        for (index, summary) in history.visible().enumerate() {
            let id = summary.id;
            let title = summary.title.clone();
            let name = title.clone();
            let delete_name = title.clone();
            list = list.child(flex_row().flex_wrap().py(px(t::XS))
                .child(measured.editor_action(
                    t::keyboard_button(button(("history-open", index), title))
                        .max_w(px(width - 24.)).truncate(),
                    format!("chat_history_open_{index}"), cx, move |this, window, cx| {
                    let Some(chat) = &mut this.chat else { return };
                    if chat.conversation.active.is_some() || !chat.conversation.queued.is_empty() {
                        chat.history = None;
                        cx.notify();
                        return;
                    }
                    if chat.conversation.model.conversation != Some(id) && !chat.composer_draft().is_empty() {
                        this.note = Some("Send or clear the current draft before switching conversations.".into());
                    } else if chat.conversation.model.conversation != Some(id) && !chat.conversation.checkpoint(&this.dir) {
                        chat.history = None;
                    } else if chat.background.as_ref().is_some_and(|background| background.model.conversation == Some(id)) {
                        if chat.reopen_background() {
                            window.focus(&chat.focus);
                        } else {
                            this.note = Some("Send or clear the current draft before reopening the previous conversation.".into());
                        }
                    } else {
                        match history::History::new(&this.dir).open(id) {
                            Ok(model) => {
                                if chat.conversation.model.conversation != Some(id) {
                                    chat.reset();
                                    chat.conversation.model = model;
                                    chat.refresh_providers();
                                } else {
                                    chat.history = None;
                                }
                                chat.started_new = false;
                                window.focus(&chat.focus);
                            }
                            Err(error) => if let Some(view) = &mut chat.history {
                                view.error = Some(format!("Could not open conversation: {error:#}"));
                            },
                        }
                    }
                    cx.notify();
                }))
                .child(measured.editor_action(
                    t::keyboard_button(button(("history-rename", index), "Rename")), format!("chat_history_rename_{index}"),
                    cx, move |this, window, cx| {
                    if let Some(chat) = &mut this.chat && let Some(view) = &mut chat.history {
                        view.rename = Some((id, editing::TextField::new(&name, false)));
                        view.confirm_delete = None;
                        view.error = None;
                        window.focus(&chat.focus);
                        cx.notify();
                    }
                }))
                .child(measured.editor_action(
                    t::keyboard_button(button(("history-delete", index), "Delete")),
                    format!("chat_history_delete_{index}"), cx, move |this, _, cx| {
                    if let Some(chat) = &mut this.chat {
                        if chat.conversation.active.is_some() && chat.conversation.model.conversation == Some(id) {
                            chat.history = None;
                        } else if let Some(view) = &mut chat.history {
                            if chat.background.as_ref().is_some_and(|background| background.model.conversation == Some(id)) {
                                view.error = Some("Reopen the running conversation before deleting it.".into());
                            } else {
                                view.request_delete(id, &delete_name);
                            }
                        }
                        cx.notify();
                    }
                })));
        }
        div().id("chat-history-panel").flex_none().w(px(width)).h_full().min_h(px(0.))
            .flex().flex_col().gap(px(t::SM)).p(px(t::LG)).bg(rgb(t::SURFACE))
            .child(flex_row().justify_between().child("Conversation history")
                .child(measured.editor_action(action("chat_history_back", "Back"), "chat_history_back", cx, |this, window, cx| {
                    if let Some(chat) = &mut this.chat {
                        chat.history = None;
                        window.focus(&chat.focus);
                        cx.notify();
                    }
                })))
            .child(self.chrome.measured.target(div().id("history-field"), "chat_history_input")
                .track_focus(&chat.focus).p(px(t::SM)).rounded(px(t::MD)).bg(rgb(t::RAISED))
                .child(field_text(field, focused, if editing_name { "Conversation name" } else { "Find a conversation" }))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    if let Some(chat) = &this.chat { window.focus(&chat.focus); cx.notify(); }
                })))
            .when(editing_name, |panel| panel.child(measured.editor_action(
                action("chat_history_save_name", "Save name"), "chat_history_save_name", cx, |this, _, cx| {
                    if let Some(view) = this.chat.as_mut().and_then(|chat| chat.history.as_mut()) {
                        view.submit_rename(&history::History::new(&this.dir));
                        cx.notify();
                    }
                })))
            .when_some(history.error.clone(), |panel, error| panel.child(state_badge(&error, t::WARNING)))
            .when(history.visible().next().is_none(), |panel| panel.child(
                self.chrome.measured.target(div().id("history-empty").child("No conversations found"), "chat_history_empty")))
            .child(list)
            .when_some(history.confirm_delete.as_ref(), |panel, (_, title)| {
                panel.child(div().child(format!("Permanently delete “{title}”?")))
                    .child(flex_row().gap(px(t::SM))
                        .child(measured.editor_action(action("chat_history_cancel_delete", "Cancel"),
                            "chat_history_cancel_delete", cx, |this, _, cx| {
                            if let Some(view) = this.chat.as_mut().and_then(|chat| chat.history.as_mut()) {
                                view.confirm_delete = None;
                                view.error = None;
                                cx.notify();
                            }
                        }))
                        .child(measured.editor_single_click_action(action("chat_history_confirm_delete", "Confirm delete"),
                            "chat_history_confirm_delete", cx, |this, _, cx| {
                            if let Some(chat) = &mut this.chat {
                                let Some(target) = chat.history.as_ref()
                                    .and_then(|view| view.confirm_delete.as_ref())
                                    .map(|(id, _)| *id)
                                else {
                                    return;
                                };
                                if (chat.conversation.active.is_some() && Some(target) == chat.conversation.model.conversation)
                                    || chat.background.as_ref().is_some_and(|background| background.model.conversation == Some(target))
                                {
                                    chat.history = None;
                                } else if let Some(view) = &mut chat.history {
                                    let deleted = view.confirm_delete(&history::History::new(&this.dir));
                                    if deleted.is_some() && deleted == chat.conversation.model.conversation {
                                        chat.reset();
                                        chat.started_new = true;
                                    }
                                }
                                cx.notify();
                            }
                        })))
            })
    }

    fn chat_model_controls(&self, chat: &Chat, cx: &mut Context<Self>) -> gpui::Div {
        let mut controls = div().flex().flex_col().px(px(t::LG)).pb(px(t::XS)).flex_none();
        let Some(provider) = chat.conversation.model.selected else { return controls };
        let choice = chat.displayed_choice(provider, &self.app.chat_models);
        let catalog = &chat.catalogs[provider as usize];
        let efforts = catalog.efforts(choice.model.as_deref());
        let locked = chat.conversation.active.is_some() || chat.conversation.model.sessions[provider as usize].is_some();
        let mut row = flex_row().flex_wrap().gap(px(t::XS));
        for (kind, key, label) in [
            (Picker::Model, "model", format!("Model: {}", choice.model.as_deref().unwrap_or("Default"))),
            (Picker::Effort, "effort", format!("Effort: {}", choice.effort.as_deref().filter(|e| efforts.iter().any(|v| v == e)).unwrap_or("default"))),
        ] {
            if kind == Picker::Effort && efforts.is_empty() {
                continue;
            }
            if locked {
                row = row.child(div().text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY)).overflow_hidden().child(label));
            } else {
                let label = format!("{label} ⌄");
                row = row.child(self.chrome.measured.target(
                    t::keyboard_button(button(("chat-settings", kind as usize), label))
                        .h(px(24.)).text_size(t::ui(t::META)).truncate(),
                    format!("chat_{key}"),
                ).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(chat) = &mut this.chat {
                        chat.picker = (chat.picker != Some(kind)).then_some(kind);
                        cx.notify();
                    }
                })));
            }
        }
        controls = controls.child(row);
        if let Some(kind) = chat.picker.filter(|_| !locked) {
            let ids: Vec<_> = match kind {
                Picker::Model => catalog.ids().collect(),
                Picker::Effort => efforts.iter().map(String::as_str).collect(),
            };
            let current = match kind {
                Picker::Model => choice.model.as_deref(),
                Picker::Effort => choice.effort.as_deref(),
            };
            let options = std::iter::once(None).chain(ids.iter().copied().map(Some));
            controls = controls.child(div().id("chat-picker").flex().flex_col().max_h(px(120.))
                .overflow_y_scroll().bg(rgb(t::RAISED)).children(options.enumerate().map(|(index, id)| {
                    let label = id.unwrap_or("Default").to_owned();
                    let selected = id == current;
                    let value = id.map(str::to_owned);
                    let target = match kind {
                        Picker::Model => "chat_model_option",
                        Picker::Effort => "chat_effort_option",
                    };
                    self.chrome.measured.target(t::keyboard_button(button((target, index), label))
                        .h(px(24.)).justify_start().when(selected, |b| b.text_color(rgb(t::ACCENT))),
                        format!("{target}_{index}"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let Some(chat) = &mut this.chat else { return };
                            if chat.conversation.active.is_some() || chat.conversation.model.sessions[provider as usize].is_some() {
                                return;
                            }
                            let mut choice = chat.displayed_choice(provider, &this.app.chat_models);
                            match kind {
                                Picker::Model if choice.model != value => {
                                    choice.model = value.clone();
                                    choice.effort = None;
                                }
                                Picker::Model => {}
                                Picker::Effort => choice.effort = value.clone(),
                            }
                            if let Err(error) = this.app.save_chat_model(provider.key(), choice.json()) {
                                chat.conversation.model.rows.push(Row::Error(format!("Could not save chat settings: {error:#}")));
                            }
                            chat.picker = None;
                            window.focus(&chat.focus);
                            cx.notify();
                        }))
                })));
        }
        controls
    }

    fn chat_skill_controls(&self, chat: &Chat, cx: &mut Context<Self>) -> gpui::Div {
        flex_row().flex_none().flex_wrap().px(px(t::LG)).pb(px(t::XS)).gap(px(t::XS))
            .child(div().text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY)).child("Skills"))
            .children(skills::Skill::ALL.map(|skill| {
                let on = chat.skills.contains(&skill);
                self.chrome.measured.target(
                    t::keyboard_button(button(skill.topic(), skill.label()))
                        .h(px(22.)).px(px(t::XS)).text_size(t::ui(t::META))
                        .when(on, |b| b.bg(rgb(t::ACCENT)).text_color(rgb(t::TEXT)))
                        .when(!on, |b| b.text_color(rgb(t::SECONDARY))),
                    format!("chat_skill_{}", skill.topic()),
                ).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(chat) = &mut this.chat && chat.conversation.active.is_none() {
                        if !chat.skills.remove(&skill) {
                            chat.skills.insert(skill);
                        }
                        window.focus(&chat.focus);
                        cx.notify();
                    }
                }))
            }))
    }

    fn chat_activity(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let running = chat.background.as_ref().unwrap_or(&chat.conversation);
        if !matches!(running.active, Some(Active::Turn(..))) { return None; }
        let label = if running.stopping { "Stopping…" } else if !running.questions.is_empty() {
            "Waiting for your reply"
        } else { "Running" };
        let tools = running.activity.report();
        Some(div().flex_none().px(px(t::LG)).pb(px(t::XS))
            .child(flex_row().justify_between().child(state_badge(label, t::SELECTION))
                .when(!tools.is_empty(), |row| row.child(t::keyboard_button(button("chat-running-tools-toggle",
                    if chat.running_tools_expanded { "Hide activity" } else { "Activity ›" }))
                    .h(px(22.)).text_size(t::ui(t::META)).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(chat) = &mut this.chat { chat.running_tools_expanded = !chat.running_tools_expanded; }
                        cx.notify();
                    }))))
                .when(!running.stopping, |row| row.child(self.chrome.measured.editor_action(
                    t::keyboard_button(button("chat-stop", "Stop")), "chat_stop", cx, |this, window, cx| {
                        if this.stop_app_chat().is_ok() {
                            if let Some(chat) = &this.chat { window.focus(&chat.focus); }
                            cx.notify();
                        }
                    }))))
            .when(chat.running_tools_expanded, |row| row.child(div().id("chat-running-tools").max_h(px(78.)).overflow_y_scroll()
                .children(tools.iter().map(|tool| {
                    div().text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY)).child(activity::label(tool))
                })))))
    }

    pub fn chat_panel(&self, width: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(chat) = self.chat.as_ref() else {
            return div().into_any_element();
        };
        let busy = chat.conversation.active.is_some();
        let focused = chat.focus.is_focused(window);
        if let Some(history) = &chat.history {
            return self.chat_history(chat, history, width, focused, cx)
                .children(self.chat_activity(chat, cx)).into_any_element();
        }
        let compact = chrome::Chrome::compact(f32::from(window.viewport_size().width));
        let show_transcript = !compact || !chat.compact_settings;
        let following = chat.follow_latest;
        let scroll = chat.scroll.clone();
        let has_newer_messages = move || !following && scroll.max_offset().height + scroll.offset().y > px(2.);
        let show_latest = has_newer_messages();
        let entity = cx.entity().downgrade();
        let refresh_latest = gpui::canvas(|_, _, _| (), move |_, (), window, cx| {
            // A message can collapse without a wheel event. Read the offset
            // after layout so the button never outlives the overflow it describes.
            if has_newer_messages() != show_latest {
                let entity = entity.clone();
                window.defer(cx, move |_, cx| {
                    let _ = entity.update(cx, |_, cx| cx.notify());
                });
            }
        }).absolute().size(px(0.));
        let desktop_settings = chat.desktop_settings.unwrap_or(
            self.legacy_input_controls && chat.conversation.model.rows.is_empty() && !busy);
        let mut providers = flex_row().px(px(t::LG)).pb(px(if compact { t::XS } else { t::MD }));
        for &(provider, _) in &chat.providers {
            let selected = Some(provider) == chat.conversation.model.selected;
            let label = provider.label();
            providers = providers.child(
                t::keyboard_button(button(label, label))
                    .when(selected, |b| b.bg(rgb(t::ELEVATED)).text_color(rgb(t::TEXT)))
                    .when(!selected, |b| b.text_color(rgb(t::SECONDARY)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(chat) = &mut this.chat
                            && chat.conversation.active.is_none()
                        {
                            chat.conversation.model.selected = Some(provider);
                            chat.picker = None;
                            window.focus(&chat.focus);
                            cx.notify();
                        }
                    })),
            );
        }
        let mut messages = div()
            .id("chat-transcript")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&chat.scroll)
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                let Some(chat) = &mut this.chat else { return };
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(l) => l.y,
                };
                if dy > 0. && chat.scroll.max_offset().height > px(0.) {
                    chat.follow_latest = false;
                } else if dy < 0. {
                    let entity = cx.entity().downgrade();
                    window.on_next_frame(move |_, cx| {
                        if let Some(entity) = entity.upgrade() {
                            entity.update(cx, |this, cx| {
                                if let Some(chat) = &mut this.chat
                                    && chat.scroll.max_offset().height + chat.scroll.offset().y <= px(2.)
                                {
                                    chat.follow_latest = true;
                                    cx.notify();
                                }
                            });
                        }
                    });
                }
            }))
            .px(px(t::LG))
            .pt(px(if compact { t::XS } else { t::MD }))
            .pb(px(if compact { t::XS } else { t::LG }));
        let mut list = div().flex().flex_col().gap(px(t::MD));
        if chat.providers.is_empty() || chat.provider_error.is_some() || chat.conversation.repair.is_some() {
            let repair = chat.conversation.repair.as_ref();
            let retry = repair.map(|(request, _)| request.clone());
            let discard = retry.clone();
            let detail = repair.map(|(request, blocked)| {
                if *blocked == f2_provider_settings::Blocked::SignIn {
                    format!("Run `{}` in Terminal, then retry.", f2_provider_settings::login_command(request.provider))
                } else {
                    blocked.to_string()
                }
            }).or_else(|| chat.provider_error.clone())
                .unwrap_or_else(|| "Install or enable Claude Code or Codex in Settings.".into());
            let title = repair.map_or_else(|| "No enabled local agent".to_owned(), |(request, _)| {
                format!("{} needs attention", request.provider.label())
            });
            list = list.child(panel_state(Icon::Help, true, title,
                if repair.is_some() { "Your draft is kept. Resolve the provider issue and retry." }
                else { "Enable a local agent in Settings before sending." })
                .child(div().flex().gap(px(t::XS)).flex_wrap()
                    .child(t::keyboard_button(if repair.is_some() { button("chat-agent-settings", "Agent settings") }
                        else { crate::chrome::recovery_button("chat-agent-settings", "Agent settings") })
                        .on_click(cx.listener(|this, _, _, cx| this.open_chat_agent_settings(cx))))
                    .child(t::keyboard_button(if repair.is_some() { crate::chrome::recovery_button("chat-provider-retry", "Retry") }
                        else { button("chat-provider-retry", "Retry") })
                        .on_click(cx.listener(move |this, _, _, cx| this.retry_chat_provider(retry.as_ref(), cx))))
                    .when(repair.is_some(), |row| row.child(t::keyboard_button(button("chat-provider-discard", "Discard draft"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(chat) = &mut this.chat {
                                chat.conversation.repair.take_if(|(request, _)| discard.as_ref()
                                    .is_some_and(|expected| Arc::ptr_eq(expected, request)));
                                cx.notify();
                            }
                        })))))
                .child(flex_row().child(self.notice_details_button("chat-provider", &detail, cx)))
                .when(self.details_open("chat-provider", &detail), |panel| panel.child(self.notice_detail(&detail))));
        } else if chat.conversation.model.rows.is_empty() {
            let mut examples = div().flex().gap(px(t::XS));
            if compact {
                examples = examples.flex_wrap();
            } else {
                examples = examples.flex_col();
            }
            for (n, (label, prompt)) in EXAMPLE_PROMPTS.into_iter().enumerate() {
                let example = t::keyboard_button(button(("chat-example", n), if compact { label } else { prompt }))
                    .h_auto().min_h(px(28.)).whitespace_normal().justify_start();
                examples = examples.child(self.chrome.measured.editor_action(example, format!("chat_example_{n}"),
                    cx, move |this, window, cx| {
                        if let Some(chat) = &mut this.chat {
                            chat.compose = editing::TextField::new(prompt, false);
                            window.focus(&chat.focus);
                            cx.notify();
                        }
                    }));
            }
            list = list.child(if compact {
                div().flex().flex_col().gap(px(t::XS))
                    .child(crate::chrome::heading("Try an example")).child(examples)
            } else {
                panel_state(Icon::Text, false, "What would you like to edit?",
                    "Ask about this cut, or start with an example below.").child(examples)
            });
        }
        for (index, run) in activity_runs(&chat.conversation.model.rows) {
            list = list.child(match &run[0] {
                Row::User(text) => self.chat_message(chat, index, None, text, cx).into_any_element(),
                Row::Assistant { provider, text, .. } => self.chat_message(chat, index, Some(*provider), text, cx).into_any_element(),
                Row::Attachments(paths) => div().flex().flex_col().gap(px(t::XS))
                    .children(paths.iter().enumerate().map(|(file, path)| {
                        self.chat_file(chat, &format!("chat_file_{index}_{file}"), &attachments::name(path), path, None, cx)
                    })).into_any_element(),
                Row::Tool(tool) => {
                    let expanded = chat.expanded_activity.contains(&index);
                    let summary = tool_summary(&tool.label, run.len(), tool.result.is_some());
                    div().text_size(t::ui(t::META)).child(flex_row().min_w(px(0.)).px(px(t::XS))
                        .child(div().flex_1().min_w(px(0.)).text_color(rgb(t::SECONDARY)).child(summary))
                        .child(self.chrome.measured.editor_action(t::keyboard_button(crate::chrome::ghost_button(("chat-activity", index),
                            if expanded { "Details ⌄" } else { "Details ›" })),
                            format!("chat_tool_{index}"), cx, move |this, _, cx| {
                                if let Some(chat) = &mut this.chat {
                                    if !chat.expanded_activity.remove(&index) { chat.expanded_activity.insert(index); }
                                    cx.notify();
                                }
                            }).child(self.chrome.measured.mark("chat_tool"))))
                        .when(expanded, |list| list.child(div().id(("chat-trace", index))
                            .bg(rgb(t::SUNKEN)).rounded(px(t::SM))
                            .children(run.iter().enumerate().filter_map(|(tool_index, row)| {
                            let Row::Tool(tool) = row else { return None };
                            Some(div().px(px(t::MD)).py(px(t::XS)).text_color(rgb(t::SECONDARY))
                                .font_family(self.chrome.fonts.mono.clone())
                                .line_height(t::ui(t::META_LINE))
                                .child(tool.label.clone())
                                .when_some(tool.input.clone(), |row, input| row.child(
                                    div().text_color(rgb(t::TEXT)).relative().child(input)
                                        .child(self.chrome.measured.mark(format!("chat_command_{index}_{tool_index}")))
                                ))
                                .when_some(tool.result.clone(), |row, result| row.child(
                                    div().text_color(rgb(t::SECONDARY)).relative().child(result)
                                        .child(self.chrome.measured.mark(format!("chat_result_{index}_{tool_index}")))
                                )))
                        }))))
                        .into_any_element()
                }
                Row::Error(text) => {
                    let missing = self.library_missing();
                    let media_error = !missing.is_empty() || text.to_ascii_lowercase().contains("file is missing");
                    let id = (missing.len() == 1).then(|| missing[0].clone());
                    let previous = chat.conversation.model.rows[..index].iter().rev().find_map(|row| {
                        if let Row::User(text) = row { Some(text.clone()) } else { None }
                    });
                    div().id(("chat-error", index)).child(panel_state(Icon::Help, true,
                        if media_error { "Source media is missing" } else { "Chat couldn’t finish" },
                        if media_error { "Relink the file, then try your request again." } else { "Try sending your request again." })
                        .child(flex_row().flex_wrap()
                            .when(media_error, |row| row.child(t::keyboard_button(crate::chrome::recovery_button("chat-relink", "Relink media"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.ask_library_relink(id.clone());
                                    window.focus(&this.focus);
                                    cx.notify();
                                }))))
                            .when_some(previous.filter(|_| !media_error && chat.compose.text.is_empty()), |row, request|
                                row.child(t::keyboard_button(crate::chrome::recovery_button("chat-restore", "Restore request"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(chat) = &mut this.chat && chat.compose.text.is_empty() {
                                            chat.compose = editing::TextField::new(&request, false);
                                            window.focus(&chat.focus);
                                            cx.notify();
                                        }
                                    }))))
                            .child(self.notice_details_button("chat-reply", text, cx)))
                        .when(self.details_open("chat-reply", text), |panel| panel.child(self.notice_detail(text))))
                        .into_any_element()
                }
                Row::Note(text) => state_badge(text, t::WARNING).into_any_element(),
                Row::Edits { count, undo } => {
                    let (available, block) = match undo {
                        EditUndo::Available(change)
                            if change.matches_revision(&self.app.revision) => (true, None),
                        EditUndo::Available(_) => (false, Some(UndoBlock::OutsideChat)),
                        EditUndo::Blocked(block) => (false, Some(*block)),
                        EditUndo::Undone | EditUndo::Archived => (false, None),
                    };
                    let noun = if *count == 1 { "edit" } else { "edits" };
                    let label = if matches!(undo, EditUndo::Undone) {
                        format!("{count} {noun} undone")
                    } else if let Some(block) = block {
                        format!("{count} {noun} applied · {}", block.message())
                    } else if available && !self.conflicts.is_empty() {
                        format!("{count} {noun} on disk · conflict")
                    } else {
                        format!("{count} {noun} applied")
                    };
                    let hue = if matches!(undo, EditUndo::Undone) { t::SELECTION } else { t::WAVEFORM };
                    flex_row().justify_between()
                        .text_size(t::ui(t::UI))
                        .text_color(rgb(t::SECONDARY))
                        .child(state_badge(&label, hue))
                        .when(available && !busy, |row| {
                            row.child(
                                self.chrome
                                    .measured
                                    .target(
                                        t::keyboard_button(button(("chat-undo", index), "Undo")),
                                        "chat_undo",
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(chat) = &mut this.chat {
                                            chat.undo(index, &this.dir, &this.app.revision);
                                            window.focus(&chat.focus);
                                            cx.notify();
                                        }
                                    })),
                            )
                        })
                        .into_any_element()
                }
            });
        }
        if let Some(pending) = chat.conversation.questions.first() {
            list = list.child(self.chat_question(chat, pending, window, cx));
        }
        messages = messages.child(list);
        let composer = self
            .chrome
            .measured
            .target(div().id("chat-composer"), "chat_input")
            .track_focus(&chat.focus)
            .flex_none()
            .h(px(if compact { 42. } else { 56. }))
            .overflow_y_scroll()
            .px(px(t::MD))
            .py(px(t::SM))
            .rounded(px(t::MD))
            .bg(rgb(t::RAISED))
            .border_1()
            .border_color(rgb(t::FIELD_EDGE))
            .when(focused, t::focus_ring)
            .cursor(gpui::CursorStyle::IBeam)
            .child(field_text(&chat.compose, focused, "Describe an edit…"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(chat) = &this.chat {
                        window.focus(&chat.focus);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if this
                    .chat
                    .as_ref()
                    .is_some_and(|chat| chat.focus.is_focused(window))
                {
                    window.focus(&this.focus);
                    cx.notify();
                }
            }));
        let waiting_for_models = chat.conversation.model.selected.is_some_and(|provider| {
            chat.conversation.model.turn_choice(provider, &self.app.chat_models, chat.catalog(provider)).is_none()
        });
        let status = match &chat.conversation.active {
            Some(Active::Turn(..)) => div(),
            Some(Active::Undo(..)) => state_badge("Restoring revision…", t::SELECTION),
            None if waiting_for_models => state_badge("Checking models…", t::SELECTION),
            None => div().text_size(t::ui(t::META)).text_color(rgb(t::TERTIARY)).child("⇧⏎ New line"),
        };
        let settings = div().flex().flex_col().flex_none().child(providers)
            .child(self.chat_model_controls(chat, cx))
            .when(!chat.providers.is_empty(), |panel| panel.child(self.chat_skill_controls(chat, cx)));
        let settings = if compact {
            chat.compact_settings.then(|| div().id("chat-compact-settings-scroll")
                .flex_1().min_h(px(0.)).overflow_y_scroll().child(settings).into_any_element())
        } else {
            desktop_settings.then(|| settings.into_any_element())
        };
        let compact_model = chat.conversation.model.selected
            .map(|provider| chat.displayed_choice(provider, &self.app.chat_models).model
                .unwrap_or_else(|| "Default model".into()));
        div()
            .id("chat-panel")
            .flex_none()
            .w(px(width))
            .h_full()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(t::SURFACE))
            .border_l_1()
            .border_color(gpui::rgba(t::BORDER))
            .child(
                flex_row()
                    .h(px(if compact { 32. } else { 42. }))
                    .flex_none()
                    .px(px(if compact { t::SM } else { t::LG }))
                    .gap(px(2.))
                    .justify_between()
                    .child(
                        div()
                            .text_size(t::ui(t::PANEL_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Chat"),
                    )
                    .when(compact && compact_model.is_some(), |row| {
                        let label = if chat.compact_settings { "Done" } else { "Options ⌄" };
                        row.child(self.chrome.measured.target(
                            t::keyboard_button(button("chat-compact-settings", label))
                                .h(px(22.)).max_w(px(68.)).truncate().text_size(t::ui(t::META)),
                            "chat_compact_settings",
                        ).on_click(cx.listener(|this, _, window, cx| {
                            if let Some(chat) = &mut this.chat {
                                chat.compact_settings = !chat.compact_settings;
                                chat.picker = None;
                                window.focus(&chat.focus);
                                cx.notify();
                            }
                        })))
                    })
                    .child(self.chrome.measured.editor_action(t::keyboard_button(button("chat-history", "History"))
                        .px(px(t::XS)).text_size(t::ui(t::META)), "chat_history", cx, |this, window, cx| {
                            if let Some(chat) = &mut this.chat && chat.conversation.active.is_none() && chat.conversation.queued.is_empty() {
                                chat.history = Some(HistoryView::new(&history::History::new(&this.dir)));
                                window.focus(&chat.focus);
                                cx.notify();
                            }
                        }))
                    .when(!chat.conversation.model.rows.is_empty(), |row| row.child(self.chrome.measured.editor_action(
                        t::keyboard_button(button("chat-close", "Close")).px(px(t::XS)).text_size(t::ui(t::META)),
                        "chat_close", cx, |this, window, cx| {
                            if let Some(chat) = &mut this.chat {
                                match chat.close_conversation(&this.dir, ConversationExit::Close) {
                                    Ok(()) => window.focus(&chat.focus),
                                    Err(error) => this.note = Some(error.into()),
                                }
                                cx.notify();
                            }
                        })))
                    .child(self.chrome.measured.target(t::keyboard_button(button("chat-new", "New chat"))
                        .px(px(t::XS)).text_size(t::ui(t::META)), "chat_new").on_click(
                        cx.listener(|this, _, window, cx| {
                            if let Some(chat) = &mut this.chat {
                                match chat.close_conversation(&this.dir, ConversationExit::New) {
                                    Ok(()) => {
                                        if chat.conversation.active.is_none() {
                                            chat.refresh_providers();
                                        }
                                        window.focus(&chat.focus);
                                    }
                                    Err(error) => this.note = Some(error.into()),
                                }
                                cx.notify();
                            }
                        }),
                    )),
            )
            .children(self.chat_activity(chat, cx))
            .when(!compact, |panel| panel.child(flex_row().px(px(t::LG)).pb(px(t::XS)).justify_between()
                .child(self.chrome.measured.editor_action(t::keyboard_button(button("chat-desktop-settings",
                    if desktop_settings { "Configuration ⌄" } else { "Configuration ›" }))
                    .h(px(22.)).px(px(t::XS)).bg(gpui::rgba(t::CLEAR)).text_color(rgb(t::SECONDARY)),
                    "chat_desktop_settings", cx, move |this, _, cx| {
                        if let Some(chat) = &mut this.chat {
                            chat.desktop_settings = Some(!desktop_settings);
                            chat.picker = None;
                        }
                        cx.notify();
                    }))
                .when(!desktop_settings, |row| row.when_some(compact_model, |row, model| row.child(meta_text(model).truncate())))))
            .when(!self.no_activate && show_transcript, |panel| panel.child(
                div().px(px(t::LG)).pb(px(t::XS)).child(
                    t::keyboard_button(button("chat-generate-image", "Generate image"))
                        .h(px(24.)).on_click(cx.listener(|this, _, window, cx| {
                            this.open_u4_generation(window, cx);
                        })),
                )))
            .children(settings)
            .when(show_transcript, |panel| panel.child(messages).child(refresh_latest))
            .when(show_transcript && show_latest, |panel| panel.child(flex_row()
                .justify_end().px(px(t::LG)).pb(px(t::XS)).flex_none()
                .child(self.chrome.measured.editor_action(t::keyboard_button(button("chat-latest", "↓ Jump to latest"))
                    .h(px(22.)).text_size(t::ui(t::META)), "chat_latest", cx, |this, _, cx| {
                        if let Some(chat) = &mut this.chat { chat.jump_to_latest(); }
                        cx.notify();
                    }))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(if compact { t::XS } else { t::SM }))
                    .px(px(t::LG))
                    .py(px(if compact { t::XS } else { t::LG }))
                    .border_t_1()
                    .border_color(gpui::rgba(t::BORDER))
                    .when(chat.background.is_some(), |panel| panel.child(flex_row().justify_between()
                        .child(if chat.background.as_ref().is_some_and(|background| !background.questions.is_empty()) {
                            "Previous chat needs your reply"
                        } else if chat.background.as_ref().is_some_and(|background| background.repair.is_some()) {
                            "Previous chat needs agent setup"
                        } else { "Previous conversation is in the background" })
                        .child(t::keyboard_button(button("chat-reopen-background", "Reopen"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(chat) = &mut this.chat
                                    && chat.conversation.checkpoint(&this.dir)
                                {
                                    if chat.reopen_background() {
                                        window.focus(&chat.focus);
                                    } else {
                                        this.note = Some("Send or clear the current draft before reopening the previous conversation.".into());
                                    }
                                    cx.notify();
                                }
                            })))))
                    .when(!chat.conversation.queued.is_empty(), |panel| panel.child(self.chat_queue(chat, cx)))
                    .when(!chat.attachments.is_empty(), |panel| panel.child(div().id("chat-draft-files")
                        .max_h(px(112.)).overflow_y_scroll()
                        .children(chat.attachments.iter().enumerate().map(|(file, path)| {
                            self.chat_file(chat, &format!("chat_draft_file_{file}"), &attachments::name(path), path, Some(file), cx)
                        }))))
                    .child(composer)
                    .child(
                        flex_row()
                            .h(px(28.))
                            .gap(px(t::XS))
                            .justify_between()
                            .child(div().flex_1().min_w(px(0.)).overflow_hidden().child(status))
                            .child(self.chrome.measured.target(
                                t::keyboard_button(button("chat-attach", "Attach"))
                                    .h(px(28.)).w(px(58.)).flex_none().text_size(t::ui(t::META)).tooltip(t::tip("Attach files")),
                                "chat_attach",
                            ).on_click(cx.listener(|_, _, window, cx| {
                                let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                                    files: true, directories: false, multiple: true, prompt: Some("Attach files".into()),
                                });
                                cx.spawn_in(window, async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = paths.await {
                                        let _ = this.update_in(cx, |this, window, cx| {
                                            this.attach_chat_files(&paths, window);
                                            cx.notify();
                                        });
                                    }
                                }).detach();
                            })))
                            .child(div().w(px(75.)).flex_none().child(if chat.background.is_none()
                                && chat.conversation.repair.is_none() && !matches!(chat.conversation.active, Some(Active::Undo(..)))
                                && !waiting_for_models && chat.conversation.model.selected.is_some() {
                                let (label, target) = if busy { ("Queue ↵", "chat_queue_send") } else { ("Send ↵", "chat_send") };
                                if chat.compose.text.trim().is_empty() && chat.attachments.is_empty() {
                                    self.chrome.measured.target(crate::chrome::disabled_button("chat-send", label).w_full().h(px(28.)), target)
                                } else {
                                    self.chrome.measured.editor_action(t::keyboard_button(button("chat-send", label)).w_full().h(px(28.)), target, cx, |this, window, cx| {
                                            this.send_chat();
                                            if let Some(chat) = &this.chat {
                                                window.focus(&chat.focus);
                                            }
                                            cx.notify();
                                        })
                                }
                            } else { crate::chrome::disabled_button("chat-send", "Send ↵").w_full().h(px(28.)) })),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn chat_draft_len(&self) -> Option<usize> {
        self.chat.as_ref().map(|chat| chat.compose.text.len())
    }

    pub(crate) fn chat_scroll_position(&self) -> Option<[f32; 2]> {
        self.chat.as_ref().map(|chat| [
            -f32::from(chat.scroll.offset().y),
            f32::from(chat.scroll.max_offset().height),
        ])
    }
}

pub(crate) const EXAMPLE_PROMPTS: [(&str, &str); 3] = [
    ("Find pauses", "Find long pauses in this cut"),
    ("Draft captions", "Draft captions for the opening"),
    ("Add a marker", "Add a marker at the playhead"),
];

pub(crate) fn tool_summary(label: &str, count: usize, finished: bool) -> String {
    match (count, label, finished) {
        (1, "plastic source print", false) => "Reading timeline source".into(),
        (1, "plastic source print", true) => "Read timeline source".into(),
        (1, "plastic edit", false) => "Applying an edit".into(),
        (1, "plastic edit", true) => "Applied an edit".into(),
        (1, _, _) => "1 tool action".into(),
        (count, _, _) => format!("{count} tool actions"),
    }
}

#[cfg(test)]
#[test]
fn chat_activity_summary_does_not_publish_command_arguments() {
    assert_eq!(tool_summary("plastic source print", 1, false), "Reading timeline source");
    assert_eq!(tool_summary("shell --path /private/project", 1, false), "1 tool action");
    assert_eq!(tool_summary("shell --path /private/project", 2, true), "2 tool actions");
}

fn state_badge(label: &str, hue: u32) -> gpui::Div {
    flex_row().min_w(px(0.)).px(px(t::SM)).py(px(2.)).rounded(px(t::XS))
        .bg(rgb(t::RAISED)).text_size(t::ui(t::META)).text_color(rgb(hue))
        .child(div().size(px(5.)).flex_none().rounded_full().bg(rgb(hue)))
        .child(div().min_w(px(0.)).child(label.to_owned()))
}

pub(crate) fn message_can_expand(text: &str) -> bool {
    text.encode_utf16().count() > 600 || text.split('\n').take(9).count() > 8
}

pub(crate) fn field_text(field: &editing::TextField, focused: bool, placeholder: &'static str) -> gpui::Div {
    if field.text.is_empty() && !placeholder.is_empty() {
        return div()
            .text_color(rgb(t::TERTIARY))
            .child(placeholder);
    }
    if !focused {
        return div().child(field.text.clone());
    }
    let selection = field.selection();
    let mut offset = 0;
    let mut text = div().flex().flex_col();
    for line in field.text.split('\n') {
        let end = offset + line.len();
        let start_selection = selection.start.clamp(offset, end);
        let end_selection = selection.end.clamp(offset, end);
        let mut row = div()
            .flex()
            .items_center()
            .min_h(px(16.))
            .min_w(px(0.))
            .overflow_hidden()
            .child(field.text[offset..start_selection].to_owned());
        if !selection.is_empty() {
            row = row.child(
                div()
                    .bg(gpui::rgba(t::TEXT_SELECTION))
                    .child(field.text[start_selection..end_selection].to_owned()),
            );
        } else if (offset..=end).contains(&field.cursor) {
            row = row.child(div().flex_none().w(px(1.)).h(px(14.)).bg(rgb(t::TEXT)));
        }
        text = text.child(row.child(field.text[end_selection..end].to_owned()));
        offset = end + 1;
    }
    text
}

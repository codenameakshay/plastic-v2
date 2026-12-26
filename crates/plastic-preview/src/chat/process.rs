use anyhow::{Context, Result};
use plastic_core::{history, model::Project};
use plastic_media::cancel::Cancel;
use plastic_media::process::HOMEBREW_PATHS;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;

use super::{
    Provider, f2_codex,
    f2_provider_settings::Blocked,
    f2_questions::{Answer, Incoming, Question, RequestId},
    stream,
};

const STDOUT_LINE_LIMIT: usize = 16 * 1024 * 1024;

pub fn executable(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    find_executable(name, &path, home.as_deref())
}

fn find_executable(name: &str, path: &OsStr, home: Option<&Path>) -> Option<PathBuf> {
    search_path(path, home)
        .map(|dir| dir.join(name))
        .find(|path| is_executable(path))
}

fn search_path<'a>(path: &'a OsStr, home: Option<&'a Path>) -> impl Iterator<Item = PathBuf> + 'a {
    std::env::split_paths(path)
        .chain(
            home.into_iter()
                .flat_map(|home| [home.join(".local/bin"), home.join(".cargo/bin")]),
        )
        .chain(HOMEBREW_PATHS.into_iter().chain(["/usr/bin", "/bin"]).map(PathBuf::from))
        .filter(|dir| dir.is_absolute())
}

fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub(crate) fn plastic_cli() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("plastic"))
        .filter(|sibling| is_executable(sibling))
        .or_else(|| executable("plastic"))
}

pub(crate) fn tool_path() -> Result<OsString, std::env::JoinPathsError> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    std::env::join_paths(search_path(&path, home.as_deref()))
}

#[derive(Clone)]
pub(crate) struct Request {
    pub provider: Provider,
    pub agent: PathBuf,
    pub dir: PathBuf,
    pub playhead: f64,
    pub selection: Vec<String>,
    pub session: Option<String>,
    pub choice: super::models::Choice,
    pub skills: Vec<super::skills::Skill>,
    pub user: String,
    pub attachments: Vec<PathBuf>,
}

impl Request {
    pub(super) fn command(&self, plastic: &Path, writer: &str, activity_port: Option<u16>) -> Result<(Command, String)> {
        let dir = self
            .dir
            .canonicalize()
            .context("open the project directory")?;
        let cli = plastic
            .to_str()
            .context("the plastic CLI path is not UTF-8")?;
        let context = json!({"project": dir, "playhead_seconds": self.playhead, "selected_item_ids": self.selection});
        let instructions = format!(
            "You are the local editing assistant in plastic. The open editor context is {context}. \
            Edit only this project. Use the plastic MCP tools or the `plastic` CLI for every project change. \
            Never write project.json or revision files by hand. For scratch files (graphic drafts, cut-outs, notes), use the project's `work/` folder: you can Read and Write files there, and nowhere else outside the plastic skill. Read `plastic docs` and `plastic docs <topic>` for guidance. \
            If those commands are not available, use `plastic --help` and command help. Pass the open project path to commands. \
            In Bash, run one direct `plastic` command at a time with the absolute project path. Do not use `cd`, redirects, pipes, or shell chains. \
            Instead of Grep, use `print_timeline` with `from_time`, `to_time`, `tracks`, or `grep`. The CLI equivalent is `plastic source print` with `--from-time`, `--to-time`, `--tracks`, or `--grep`. \
            Treat filtered timelines as read-only excerpts. Use exact replacements with the printed revision, not a whole-source apply. \
            Full `verify` can be slow because it runs Whisper at joins. After a local edit, use a time range with `verify_timeline` or `plastic verify`. If you do not need the retake scan, pass `no_retakes: true` or `--no-retakes`. \
            After an edit, check it with a saved `preview` of the edited range. Use live `look` only for the open window. \
            The editor merges changes from disk automatically. Do not run `plastic app reload`, which can discard unsaved edits. \
            Use the latest editor context if a later turn gives it. Link files as [name](<absolute path>). \
            Only apply the chat skills enabled in the current instructions.{}",
            super::skills::instructions(&self.skills)
        );
        let mut user = if self.session.is_some() {
            format!("Current editor context: {context}\n\n{}", self.user)
        } else {
            self.user.clone()
        };
        if !self.attachments.is_empty() {
            let paths = serde_json::to_string(&self.attachments)?;
            user.push_str(&format!("\n\nLocal files attached by the editor (references only, not timeline imports): {paths}"));
        }
        let mut cmd = Command::new(&self.agent);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let path = std::env::join_paths(
            plastic
                .parent()
                .filter(|path| path.is_absolute())
                .into_iter()
                .map(Path::to_path_buf)
                .chain(search_path(&path, home.as_deref())),
        )?;
        cmd.current_dir(dir)
            .env("PATH", path)
            .env(history::WRITER_ENV, writer)
            .env_remove("CLAUDECODE");
        let mut mcp_env = json!({(history::WRITER_ENV): writer});
        if let Some(port) = activity_port {
            mcp_env["PLASTIC_CHAT_ACTIVITY_PORT"] = json!(port.to_string());
        }
        let input = match self.provider {
            Provider::Claude => {
                cmd.args([
                    "-p",
                    "--verbose",
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--include-partial-messages",
                    "--permission-mode",
                    "acceptEdits",
                    "--permission-prompt-tool",
                    "stdio",
                    "--allowedTools",
                    "Bash(plastic *)",
                    "mcp__plastic",
                ])
                // The plastic skill links its technique and design guides by relative path.
                .args(skill_read_rules(
                    home.as_deref(),
                    std::env::var_os("CLAUDE_CONFIG_DIR").as_deref().map(Path::new),
                ))
                .args([
                    "--strict-mcp-config",
                    "--mcp-config",
                ])
                .arg(
                    json!({"mcpServers": {"plastic": {
                        "command": cli, "args": ["mcp"], "env": mcp_env
                    }}})
                    .to_string(),
                )
                .arg("--append-system-prompt")
                .arg(instructions);
                if let Some(model) = &self.choice.model {
                    cmd.arg("--model").arg(model);
                }
                if let Some(effort) = &self.choice.effort {
                    cmd.arg("--effort").arg(effort);
                }
                if let Some(session) = &self.session {
                    cmd.arg("--resume").arg(session);
                }
                json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": user}]}}).to_string()
            }
            Provider::Codex => {
                cmd.args([
                    "-c",
                    "approval_policy=\"never\"",
                    "-c",
                    "sandbox_mode=\"workspace-write\"",
                    "-c",
                    "features.default_mode_request_user_input=true",
                ])
                .arg("-c")
                .arg(format!("mcp_servers.plastic.command={}", toml_string(cli)))
                .args(["-c", "mcp_servers.plastic.args=[\"mcp\"]"]);
                for (name, value) in mcp_env.as_object().expect("MCP environment object") {
                    let value = toml_string(value.as_str().expect("MCP environment value"));
                    cmd.arg("-c").arg(format!("mcp_servers.plastic.env.{name}={value}"));
                }
                cmd
                .arg("-c")
                .arg(format!(
                    "developer_instructions={}",
                    toml_string(&instructions)
                ));
                cmd.args(["app-server", "--listen", "stdio://"]);
                user
            }
        };
        Ok((cmd, input))
    }
}

fn push_skill_read_rule(rules: &mut Vec<String>, path: &Path) {
    if !path.is_absolute() {
        return;
    }
    let Some(text) = path.to_str() else { return };
    if text.chars().any(|c| c.is_whitespace() || matches!(c, ',' | ')')) {
        return;
    }
    let trimmed = text.trim_start_matches('/').trim_end_matches('/');
    if trimmed.is_empty() {
        return;
    }
    let rule = format!("Read(//{trimmed}/**)");
    if !rules.contains(&rule) {
        rules.push(rule);
    }
}

fn skill_read_rules(home: Option<&Path>, claude_config_dir: Option<&Path>) -> Vec<String> {
    let mut rules = vec!["Read(~/.claude/skills/plastic/**)".to_string()];
    if let Some(config) = claude_config_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        let dir = config.join("skills/plastic");
        if dir.is_absolute() {
            push_skill_read_rule(&mut rules, &dir);
        } else if let Ok(canonical_config) = std::fs::canonicalize(config) {
            push_skill_read_rule(&mut rules, &canonical_config.join("skills/plastic"));
        }
        if let Ok(canonical) = std::fs::canonicalize(&dir)
            && canonical != dir
        {
            push_skill_read_rule(&mut rules, &canonical);
        }
    }
    if let Some(home) = home.filter(|dir| !dir.as_os_str().is_empty()) {
        let dir = home.join(".claude/skills/plastic");
        if let Ok(canonical) = std::fs::canonicalize(&dir)
            && canonical != dir
        {
            push_skill_read_rule(&mut rules, &canonical);
        }
    }
    rules
}

// TOML basic strings require escaping DEL in addition to the JSON escapes.
fn toml_string(text: &str) -> String {
    json!(text).to_string().replace('\u{7f}', "\\u007f")
}

fn turn_writer() -> Result<String> {
    let mut bytes = [0; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .context("generate the chat turn writer")?;
    Ok(format!("chat:{:032x}", u128::from_be_bytes(bytes)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UndoBlock {
    OutsideChat,
    HistoryUnavailable,
}

impl UndoBlock {
    pub fn message(self) -> &'static str {
        match self {
            Self::OutsideChat => "Edited outside this chat since — use History",
            Self::HistoryUnavailable => "Turn history is incomplete — use History",
        }
    }
}

pub struct Change {
    pub count: u64,
    pub(crate) blocked: Option<UndoBlock>,
    revision: String,
    head: u64,
    first_revision: u64,
    writer: String,
    before: Box<Project>,
    start: history::StateId,
    end: history::StateId,
}

struct Snapshot {
    project: Project,
    revision: String,
    state: history::StateId,
    history: Vec<history::HistoryEntry>,
}

fn head(history: &[history::HistoryEntry]) -> u64 {
    history.first().map_or(0, |entry| entry.revision.rev)
}

impl Snapshot {
    fn read(dir: &Path) -> Result<Self> {
        let history::HistorySnapshot { project, revision, state, history } = history::load_with_history(dir)?;
        crate::validate_fps(project.canvas.fps)?;
        Ok(Self {
            project,
            revision,
            state,
            history,
        })
    }

    fn change(self, after: &Self, writer: &str) -> Result<Option<Change>> {
        let start = head(&self.history);
        let head = head(&after.history);
        if head <= start {
            anyhow::ensure!(
                after.project == self.project,
                "The project changed without a history entry. Chat cannot undo this change."
            );
            return Ok(None);
        }
        let count = after
            .history
            .iter()
            .take_while(|entry| entry.revision.rev > start)
            .filter(|entry| entry.revision.writer.as_deref() == Some(writer))
            .count() as u64;
        if count == 0 {
            return Ok(None);
        }
        let first_revision = start + 1;
        let mut change = Change {
            count,
            blocked: None,
            revision: after.revision.clone(),
            head,
            first_revision,
            writer: writer.into(),
            before: Box::new(self.project),
            start: self.state,
            end: after.state.clone(),
        };
        change.blocked = change.history_block(&after.history);
        Ok(Some(change))
    }
}

impl Change {
    pub(crate) fn matches_revision(&self, revision: &str) -> bool {
        self.revision == revision
    }

    fn history_block(&self, history: &[history::HistoryEntry]) -> Option<UndoBlock> {
        let span = history
            .iter()
            .take_while(|entry| entry.revision.rev >= self.first_revision);
        if span
            .clone()
            .any(|entry| entry.revision.writer.as_deref() != Some(&self.writer))
        {
            return Some(UndoBlock::OutsideChat);
        }
        let expected = (self.first_revision..=self.head).rev();
        if !span.clone().map(|entry| entry.revision.rev).eq(expected) {
            return Some(UndoBlock::HistoryUnavailable);
        }
        let mut state = &self.end;
        for entry in span {
            let Some(transition) = &entry.transition else { return Some(UndoBlock::HistoryUnavailable) };
            if &transition.after != state {
                return Some(UndoBlock::OutsideChat);
            }
            state = &transition.before;
        }
        (state != &self.start).then_some(UndoBlock::OutsideChat)
    }

    fn observed_block(&self, dir: &Path, snapshot: Option<&Snapshot>) -> Option<UndoBlock> {
        let Some(snapshot) = snapshot else { return Some(UndoBlock::HistoryUnavailable) };
        self.current_block(&snapshot.history, Some(&snapshot.state)).or_else(|| {
            (!dir.join(".revs").join(format!("{}.json", self.first_revision)).is_file())
                .then_some(UndoBlock::HistoryUnavailable)
        })
    }

    pub fn undo(&self, dir: &Path, cancel: &Cancel) -> Result<()> {
        if let Some(block) = self.blocked {
            anyhow::bail!(block.message());
        }
        let current = Snapshot::read(dir)?;
        self.check_current(&current.history, Some(&current.state))?;
        let sources = crate::graphic_edit::changed_sources(&current.project, &self.before);
        crate::graphic_edit::validate(&crate::repo_root(), dir, &sources, cancel)?;
        history::undo_with_history_check(
            dir,
            self.first_revision,
            |revisions, state, restored| {
                cancel.check()?;
                self.check_current(revisions, state)?;
                anyhow::ensure!(
                    restored == self.before.as_ref(),
                    "The history entry does not match the start of this turn."
                );
                Ok(())
            },
        )?;
        Ok(())
    }

    fn check_current(&self, revisions: &[history::HistoryEntry], state: Option<&history::StateId>) -> Result<()> {
        if let Some(block) = self.current_block(revisions, state) {
            anyhow::bail!(block.message());
        }
        Ok(())
    }

    fn current_block(&self, revisions: &[history::HistoryEntry], state: Option<&history::StateId>) -> Option<UndoBlock> {
        if state != Some(&self.end) || head(revisions) > self.head {
            return Some(UndoBlock::OutsideChat);
        }
        self.history_block(revisions)
    }
}

pub(crate) type UndoBlocks = Vec<(Arc<Change>, UndoBlock)>;

pub(crate) fn probe_undo(dir: PathBuf, changes: Vec<Arc<Change>>) -> io::Result<mpsc::Receiver<UndoBlocks>> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new().name("plastic-chat-history".into()).spawn(move || {
        let snapshot = Snapshot::read(&dir).ok();
        let blocks = changes.into_iter().filter_map(|change| {
            change.observed_block(&dir, snapshot.as_ref()).map(|block| (change, block))
        }).collect();
        let _ = tx.send(blocks);
    })?;
    Ok(rx)
}

pub type DiskSnapshot = Box<(Project, String)>;

pub(super) enum Update {
    Stream(stream::Event),
    NeedsRepair(super::f2_provider_settings::Blocked),
    Done {
        stopped: bool,
        error: Option<String>,
        change: Option<Change>,
        disk: Option<DiskSnapshot>,
    },
    Undone(Result<Option<DiskSnapshot>>),
}

#[derive(Default)]
struct Control {
    cancel: Cancel,
    prompt_accepted: AtomicBool,
    lease: Mutex<Option<ChildStdin>>,
    input: Mutex<Input>,
    activity: Mutex<Option<ActivityInbox>>,
}

struct ActivityInbox {
    socket: std::net::UdpSocket,
    writer: String,
}

impl ActivityInbox {
    fn new(writer: String) -> io::Result<Self> {
        let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket, writer })
    }
}

#[derive(Default)]
struct Input {
    sender: Option<mpsc::SyncSender<Value>>,
    live: BTreeMap<RequestId, Arc<Question>>,
    seen: BTreeSet<RequestId>,
}

impl Input {
    fn send(&self, value: Value) -> Result<()> {
        self.sender.as_ref().context("This turn is no longer accepting replies.")?
            .try_send(value).map_err(|error| anyhow::anyhow!(match error {
                mpsc::TrySendError::Full(_) => "The provider input is busy. Try again.",
                mpsc::TrySendError::Disconnected(_) => "This turn is no longer accepting replies.",
            }))
    }
}

impl Control {
    fn stop(&self) {
        self.cancel.cancel();
        self.close_lease();
        self.close_input();
    }

    fn close_lease(&self) {
        self.lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    fn input(&self) -> std::sync::MutexGuard<'_, Input> {
        self.input.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close_input(&self) {
        let mut input = self.input();
        input.sender.take();
        input.live.clear();
    }

    fn receive(&self, incoming: Incoming) -> Result<Option<stream::Event>> {
        let mut input = self.input();
        if input.sender.is_none() { return Ok(None); }
        match incoming {
            Incoming::Ask(question) => {
                if input.seen.contains(&question.id) { return Ok(None); }
                anyhow::ensure!(input.seen.len() < 256 && input.live.len() < 16, "Too many chat questions in one turn");
                let question = Arc::new(question);
                input.seen.insert(question.id.clone());
                input.live.insert(question.id.clone(), question.clone());
                Ok(Some(stream::Event::Question(question)))
            }
            Incoming::Dismiss(id) => Ok(input.live.remove(&id).map(stream::Event::QuestionClosed)),
            Incoming::Reject(id, message) => {
                // A duplicate cannot dismiss a question already offered to the editor.
                if !input.seen.contains(&id) { input.send(id.reject(message))?; }
                Ok(None)
            }
        }
    }

    fn answer(&self, question: &Arc<Question>, answers: &[Answer]) -> Result<()> {
        self.cancel.check()?;
        let mut input = self.input();
        anyhow::ensure!(input.live.get(&question.id).is_some_and(|known| Arc::ptr_eq(known, question)), "This question is no longer waiting for an answer.");
        input.send(question.reply(answers)?)?;
        input.live.remove(&question.id);
        Ok(())
    }
}

pub struct Job {
    updates: Option<mpsc::Receiver<Update>>,
    control: Arc<Control>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Job {
    fn new(
        run: impl FnOnce(mpsc::SyncSender<Update>, Arc<Control>) + Send + 'static,
    ) -> Result<Self> {
        let (tx, updates) = mpsc::sync_channel(64);
        let control = Arc::new(Control::default());
        let worker_control = control.clone();
        let worker = thread::Builder::new()
            .name("plastic-chat".into())
            .spawn(move || run(tx, worker_control))?;
        Ok(Self {
            updates: Some(updates),
            control,
            worker: Some(worker),
        })
    }

    pub(crate) fn launch(request: Request) -> Result<Self> {
        Self::launch_checked(request, &super::f2_provider_settings::Settings::current()?, |request, tx, control| {
            let Some(plastic) = plastic_cli() else {
                let _ = tx.send(Update::Done { stopped: false, error: Some("plastic CLI not found. Build plastic next to plastic-preview or install it on PATH.".into()), change: None, disk: None });
                return;
            };
            run_turn(request, &plastic, tx, control);
        })
    }

    fn launch_checked(
        request: Request,
        settings: &super::f2_provider_settings::Settings,
        start: impl FnOnce(Request, mpsc::SyncSender<Update>, Arc<Control>) + Send + 'static,
    ) -> Result<Self> {
        use super::f2_provider_settings::signed_in;
        settings.dispatch(request.provider, || {
            if !is_executable(&request.agent) { return Err(Blocked::Missing.into()); }
            Self::new(move |tx, control| {
                // Codex checks account status in the app-server connection. Its
                // login CLI cannot distinguish a custom provider from missing auth.
                if !super::capture_only() && request.provider == Provider::Claude
                    && signed_in(request.provider, &request.agent) == Some(false)
                {
                    let _ = tx.send(Update::NeedsRepair(Blocked::SignIn));
                    return;
                }
                start(request, tx, control);
            })
        })
    }

    pub fn undo(dir: PathBuf, change: Arc<Change>) -> Result<Self> {
        Self::new(move |tx, control| {
            let result = change
                .undo(&dir, &control.cancel)
                .map(|()| crate::app::read_project(&dir).ok().map(Box::new));
            let _ = tx.send(Update::Undone(result));
        })
    }

    pub fn stop(&self) {
        self.control.stop();
    }

    pub(super) fn answer(&self, question: &Arc<Question>, answers: &[Answer]) -> Result<()> {
        self.control.answer(question, answers)
    }

    pub(crate) fn prompt_accepted(&self) -> bool {
        self.control.prompt_accepted.load(Ordering::Acquire)
    }

    pub(super) fn updates(&self) -> &mpsc::Receiver<Update> {
        self.updates.as_ref().expect("reap consumes the job")
    }

    pub(super) fn poll_activity(&self, activity: &mut super::activity::Activity) -> bool {
        let Ok(slot) = self.control.activity.lock() else { return false };
        let Some(inbox) = slot.as_ref() else { return false };
        let mut bytes = [0; 4096];
        let mut received = false;
        for _ in 0..512 {
            let Ok((size, _)) = inbox.socket.recv_from(&mut bytes) else { break };
            if let Ok(value) = serde_json::from_slice::<Value>(&bytes[..size])
                && value["writer"].as_str() == Some(&inbox.writer)
            {
                activity.mcp(&value);
                received = true;
            }
        }
        received
    }

    pub fn reap(mut self) {
        self.stop();
        // A reader may be waiting to enqueue output which quit no longer consumes.
        self.updates.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
pub(crate) fn x1_fake_turn(request: Request) -> Result<Job> {
    Job::new(move |tx, control| run_fake_turn(request, tx, control))
}

#[cfg(test)]
fn run_fake_turn(request: Request, tx: mpsc::SyncSender<Update>, control: Arc<Control>) {
    let (mut command, prompt) = request.command(Path::new("/bin/false"), "chat:test", None).unwrap();
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    control.prompt_accepted.store(true, Ordering::Release);
    writeln!(child.stdin.take().unwrap(), "{prompt}").unwrap();
    let mut stream = stream::Stream::default();
    for_lines(child.stdout.take().unwrap(), STDOUT_LINE_LIMIT, |line| {
        for event in stream.line(request.provider, line) {
            let _ = tx.send(Update::Stream(event));
        }
    });
    let success = child.wait().unwrap().success() && stream.success;
    let _ = tx.send(Update::Done {
        stopped: control.cancel.is_cancelled(),
        error: (!success).then(|| "Fake provider failed".into()),
        change: None,
        disk: None,
    });
}

#[cfg(test)]
#[path = "f2_provider_dispatch.rs"]
mod f2_provider_dispatch;

#[cfg(test)]
pub(crate) fn run_turn_for_test(
    request: Request,
    plastic: PathBuf,
    supervisor: PathBuf,
) -> Result<Job> {
    Job::new(move |tx, control| run_turn_with(request, &plastic, &supervisor, tx, control))
}

fn run_turn(request: Request, plastic: &Path, tx: mpsc::SyncSender<Update>, control: Arc<Control>) {
    match std::env::current_exe() {
        Ok(exe) => run_turn_with(request, plastic, &exe, tx, control),
        Err(error) => {
            let _ = tx.send(Update::Done {
                stopped: false,
                error: Some(format!("Could not locate plastic-preview: {error}")),
                change: None,
                disk: None,
            });
        }
    }
}

fn run_turn_with(
    request: Request,
    plastic: &Path,
    supervisor: &Path,
    tx: mpsc::SyncSender<Update>,
    control: Arc<Control>,
) {
    let mut change = None;
    let mut disk = None;
    let provider = request.provider;
    let result: Result<()> = (|| {
        let writer = turn_writer()?;
        let inbox = ActivityInbox::new(writer.clone()).ok();
        let port = inbox.as_ref().and_then(|i| i.socket.local_addr().ok()).map(|addr| addr.port());
        *control.activity.lock().unwrap_or_else(PoisonError::into_inner) = inbox;
        let (cmd, input) = request.command(plastic, &writer, port)?;
        let before = Snapshot::read(&request.dir)?;
        let protocol = match provider {
            Provider::Claude => TurnProtocol::Claude(serde_json::from_str(&input)?),
            Provider::Codex => TurnProtocol::Codex(f2_codex::Protocol::new(request.session, request.choice, input)),
        };
        let ran = run(supervisor, cmd, protocol, &tx, &control);
        if ran.as_ref().is_err_and(|error| error.is::<Blocked>()) { return ran; }
        let tracked = Snapshot::read(&request.dir).and_then(|after| {
            let tracked = before.change(&after, &writer);
            disk = Some(Box::new((after.project, after.revision)));
            tracked
        });
        let edit_error = match tracked {
            Ok(edits) => {
                change = edits;
                None
            }
            Err(error) => Some(error),
        };
        ran?;
        if let Some(error) = edit_error {
            return Err(error);
        }
        Ok(())
    })();
    let stopped = control.cancel.is_cancelled() || result.as_ref().is_err_and(|error| error.is::<Interrupted>());
    if !stopped && let Err(error) = &result && let Some(blocked) = error.downcast_ref::<Blocked>() {
        let _ = tx.send(Update::NeedsRepair(*blocked));
        return;
    }
    let error = if stopped {
        None
    } else {
        result
            .err()
            .map(|error| format!("{}: {error:#}", provider.label()))
    };
    let _ = tx.send(Update::Done {
        stopped,
        error,
        change,
        disk,
    });
}

enum TurnProtocol {
    Claude(Value),
    Codex(f2_codex::Protocol),
}

#[derive(Debug)]
struct Interrupted;

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Stopped") }
}

impl std::error::Error for Interrupted {}

impl TurnProtocol {
    fn initial(&mut self) -> Value {
        match self {
            Self::Claude(prompt) => prompt.take(),
            Self::Codex(_) => f2_codex::Protocol::initialize(),
        }
    }

    fn receive(&mut self, value: &Value, stream: &mut stream::Stream, control: &Control) -> Result<Vec<stream::Event>> {
        let provider = match self {
            Self::Claude(_) => Provider::Claude,
            Self::Codex(protocol) => {
                use f2_codex::Step;
                match protocol.response(value)? {
                    Step::Ignore => {}
                    Step::Write(message) => control.input().send(message)?,
                    Step::Initialized(message) => {
                        let input = control.input();
                        input.send(json!({"method":"initialized"}))?;
                        input.send(message)?;
                    }
                    Step::StartTurn { thread, message } => {
                        control.input().send(message)?;
                        control.prompt_accepted.store(true, Ordering::Release);
                        return Ok(vec![stream::Event::Session(thread)]);
                    }
                    Step::SignInRequired => return Err(Blocked::SignIn.into()),
                }
                if !protocol.belongs(value) {
                    if value.get("method").is_some() && let Some(id) = RequestId::codex(&value["id"]) {
                        control.receive(Incoming::Reject(id, "This server request is not part of the current turn."))?;
                    }
                    return Ok(vec![]);
                }
                Provider::Codex
            }
        };
        if let Some(input) = stream::Stream::input(provider, value) {
            return Ok(control.receive(input)?.into_iter().collect());
        }
        Ok(stream.value(provider, value))
    }
}

fn run(
    supervisor: &Path,
    agent: Command,
    mut protocol: TurnProtocol,
    tx: &mpsc::SyncSender<Update>,
    control: &Control,
) -> Result<()> {
    control.cancel.check()?;
    let mut cmd = Command::new(supervisor);
    cmd.arg(super::supervisor::MODE);
    let mut writer = super::supervisor::provider_input(&mut cmd).context("create the provider input pipe")?;
    cmd.arg(agent.get_program()).args(agent.get_args());
    if let Some(dir) = agent.get_current_dir() {
        cmd.current_dir(dir);
    }
    for (name, value) in agent.get_envs() {
        if let Some(value) = value {
            cmd.env(name, value);
        } else {
            cmd.env_remove(name);
        }
    }
    let child = cmd
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not start the chat supervisor")?;
    drop(cmd);
    let mut child = Supervised { child, control };
    let stdout = child.child.stdout.take().context("missing CLI output pipe")?;
    let stderr = child.child.stderr.take().context("missing CLI error pipe")?;
    let lease = child.child.stdin.take().context("missing chat lease pipe")?;
    {
        let mut slot = control.lease.lock().unwrap_or_else(PoisonError::into_inner);
        control.cancel.check()?;
        *slot = Some(lease);
    }
    let (send, receive) = mpsc::sync_channel(32);
    {
        let mut input = control.input();
        control.cancel.check()?;
        input.sender = Some(send);
        let claude = matches!(protocol, TurnProtocol::Claude(_));
        input.send(protocol.initial())?;
        if claude { control.prompt_accepted.store(true, Ordering::Release); }
    }
    // Claude can report a result and then resume when a background agent it started reports back,
    // so keep reading its output until it exits. Codex's app server waits for more input instead.
    let read_after_result = matches!(protocol, TurnProtocol::Claude(_));
    let (status, stream, stderr) = thread::scope(|s| -> Result<_> {
        let setup = (|| -> io::Result<_> {
            let output = thread::Builder::new().spawn_scoped(s, move || {
                let mut stream = stream::Stream::default();
                let mut failure = None;
                for_lines(stdout, STDOUT_LINE_LIMIT, |line| {
                    if (stream.finished && !read_after_result) || failure.is_some() { return; }
                    let Ok(value) = serde_json::from_slice(line) else { return };
                    match protocol.receive(&value, &mut stream, control) {
                        Ok(events) => {
                            for event in events {
                                if tx.send(Update::Stream(event)).is_err() {
                                    control.close_lease();
                                    break;
                                }
                            }
                        }
                        Err(error) => {
                            failure = Some(error);
                            control.close_lease();
                        }
                    }
                    if stream.finished || failure.is_some() { control.close_input(); }
                });
                control.close_input();
                failure.map_or(Ok(stream), Err)
            })?;
            let errors = thread::Builder::new().spawn_scoped(s, move || {
                let mut tail = String::new();
                for_lines(stderr, 4096, |line| {
                    let line = String::from_utf8_lossy(line);
                    if !line.trim().is_empty() {
                        tail = line.trim().to_owned();
                    }
                });
                tail
            })?;
            let input = thread::Builder::new().spawn_scoped(s, move || {
                for value in receive {
                    if control.cancel.is_cancelled() { break; }
                    if serde_json::to_writer(&mut writer, &value).is_err() || writer.write_all(b"\n").is_err() {
                        break;
                    }
                }
            })?;
            Ok((output, errors, input))
        })();
        let (output, errors, input) = match setup {
            Ok(workers) => workers,
            Err(error) => {
                control.close_input();
                control.close_lease();
                return Err(error).context("start provider input and output workers");
            }
        };
        let status = child.child.wait();
        control.close_lease();
        control.close_input();
        input.join().map_err(|_| anyhow::anyhow!("CLI input writer failed"))?;
        let stream = output
            .join()
            .map_err(|_| anyhow::anyhow!("CLI output reader failed"))??;
        let stderr = errors
            .join()
            .map_err(|_| anyhow::anyhow!("CLI error reader failed"))?;
        Ok((status, stream, stderr))
    })?;
    let status = status?;
    if status.success() && stream.success {
        return Ok(());
    }
    if matches!(status.code(), Some(130 | 143)) {
        return Err(Interrupted.into());
    }
    let detail = stream
        .error
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| (!stderr.is_empty()).then_some(stderr.as_str()))
        .unwrap_or("No completion event. Check that the CLI is installed and signed in.");
    anyhow::bail!(
        "CLI exited with {status}. {}",
        detail.chars().take(900).collect::<String>()
    );
}

fn for_lines(input: impl io::Read, limit: usize, mut line: impl FnMut(&[u8])) {
    let mut input = BufReader::new(input);
    let mut bytes = Vec::new();
    let mut truncated = false;
    loop {
        let buf = match input.fill_buf() {
            Ok(buf) => buf,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        if buf.is_empty() {
            if !truncated && !bytes.is_empty() {
                line(&bytes);
            }
            break;
        }
        let newline = buf.iter().position(|b| *b == b'\n');
        let n = newline.unwrap_or(buf.len());
        truncated |= bytes.len() + n > limit;
        if !truncated {
            bytes.extend_from_slice(&buf[..n]);
        }
        input.consume(n + usize::from(newline.is_some()));
        if newline.is_some() {
            if !truncated {
                line(&bytes);
            }
            bytes.clear();
            truncated = false;
        }
    }
}

struct Supervised<'a> {
    child: Child,
    control: &'a Control,
}

impl Drop for Supervised<'_> {
    fn drop(&mut self) {
        self.control.close_lease();
        self.control.close_input();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{EditUndo, Model, Row, tests::Scratch};
    use super::*;

    const WRITER: &str = "chat:test-turn";

    fn start_turn(dir: &Path) -> (Project, Snapshot) {
        let mut project = crate::tests::project();
        project.tracks[0].items.clear();
        project.save(dir).unwrap();
        let before = Snapshot::read(dir).unwrap();
        (project, before)
    }

    fn write(dir: &Path, project: &mut Project, name: &str, writer: Option<&str>) {
        project.name = name.into();
        history::save_with_history_if_revision_as(project, dir, "plastic edit", None, writer)
            .unwrap().unwrap();
    }

    fn finish_turn(change: Option<Change>) -> Model {
        let mut model = Model::new(Some(Provider::Claude));
        model.begin("Test edit".into());
        model.update(
            Provider::Claude,
            Update::Done {
                stopped: false,
                error: None,
                change,
                disk: None,
            },
        );
        model
    }

    fn refresh_undo(model: &mut Model, dir: &Path) -> bool {
        let probe = probe_undo(dir.to_owned(), model.undo_candidates()).unwrap();
        model.apply_undo_blocks(probe.recv_timeout(std::time::Duration::from_secs(3)).unwrap())
    }

    #[test]
    fn own_writes_count_and_undo_restores_the_start() {
        let scratch = Scratch::new();
        let dir = &scratch.0;
        let (mut project, _) = start_turn(dir);
        write(dir, &mut project, "Before the turn", None);
        let before = Snapshot::read(dir).unwrap();
        let original = project.clone();
        write(dir, &mut project, "Agent first edit", Some(WRITER));
        write(dir, &mut project, "Agent second edit", Some(WRITER));

        let model = finish_turn(
            before
                .change(&Snapshot::read(dir).unwrap(), WRITER)
                .unwrap(),
        );
        let Some(Row::Edits {
            count: 2,
            undo: EditUndo::Available(change),
        }) = model.rows.last()
        else {
            panic!("expected two undoable edits");
        };
        change.undo(dir, &Cancel::default()).unwrap();
        assert_eq!(Project::load(dir).unwrap(), original);
    }

    #[test]
    fn editor_save_alone_does_not_add_a_chat_edit_row() {
        const EDITOR_DIR: &str = "PLASTIC_TEST_EDITOR_DIR";
        if let Some(dir) = std::env::var_os(EDITOR_DIR) {
            let dir = Path::new(&dir);
            let (mut project, revision) = Project::load_revision(dir).unwrap();
            project.name = "Editor edit".into();
            assert!(crate::save_valid_project_if_revision(&project, dir, &revision).unwrap());
            return;
        }
        let scratch = Scratch::new();
        let dir = &scratch.0;
        let (_, before) = start_turn(dir);
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "chat::process::tests::editor_save_alone_does_not_add_a_chat_edit_row"])
            .env(EDITOR_DIR, dir)
            .env(history::WRITER_ENV, WRITER)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
        let model = finish_turn(
            before
                .change(&Snapshot::read(dir).unwrap(), WRITER)
                .unwrap(),
        );
        assert!(matches!(model.rows.as_slice(), [Row::User(text)] if text == "Test edit"));
        assert_eq!(Project::load(dir).unwrap().name, "Editor edit");
    }

    #[test]
    fn writes_without_history_between_or_after_agent_edits_block_undo() {
        for interleaved in [true, false] {
            let scratch = Scratch::new();
            let dir = &scratch.0;
            let (mut project, before) = start_turn(dir);
            write(dir, &mut project, "Agent first edit", Some(WRITER));
            project.name = "Foreign save without history".into();
            project.save(dir).unwrap();
            if interleaved {
                project.id = "agent-second-edit".into();
                write(dir, &mut project, "Foreign save without history", Some(WRITER));
            }
            let after = Snapshot::read(dir).unwrap();
            let change = before.change(&after, WRITER).unwrap().unwrap();
            let error = change.undo(dir, &Cancel::default()).unwrap_err();
            assert_eq!(error.to_string(), "Edited outside this chat since — use History");
            assert_eq!(Project::load(dir).unwrap(), project);
        }
    }

    #[test]
    fn transcript_only_write_blocks_an_undo_that_would_discard_it() {
        let scratch = Scratch::new();
        let dir = &scratch.0;
        let (mut project, before) = start_turn(dir);
        write(dir, &mut project, "Agent edit", Some(WRITER));
        let after = Snapshot::read(dir).unwrap();
        let change = before.change(&after, WRITER).unwrap().unwrap();
        let transcript = br#"[{"text":"foreign words","start":0.1,"end":0.2}]"#;
        history::write_sidecar_if_revision(dir, "transcript.json", transcript, &after.revision, None)
            .unwrap();
        let error = change.undo(dir, &Cancel::default()).unwrap_err();
        assert_eq!(error.to_string(), "Edited outside this chat since — use History");
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), transcript);
    }

    #[test]
    fn each_turn_uses_a_fresh_opaque_writer() {
        let tags: std::collections::HashSet<_> = (0..32).map(|_| turn_writer().unwrap()).collect();
        assert_eq!(tags.len(), 32);
        for tag in tags {
            let suffix = tag.strip_prefix("chat:").unwrap();
            assert_eq!(suffix.len(), 32, "{tag}");
            assert!(suffix.bytes().all(|b| b.is_ascii_hexdigit()), "{tag}");
        }
    }

    #[test]
    fn foreign_write_during_turn_does_not_count_and_blocks_undo() {
        for writer in [None, Some("chat:another-turn")] {
            let scratch = Scratch::new();
            let dir = &scratch.0;
            let (mut project, before) = start_turn(dir);
            write(dir, &mut project, "Agent first edit", Some(WRITER));
            write(dir, &mut project, "Foreign edit", writer);
            write(dir, &mut project, "Agent second edit", Some(WRITER));
            let after = Snapshot::read(dir).unwrap();

            let change = before.change(&after, WRITER).unwrap().unwrap();
            let error = change.undo(dir, &Cancel::default()).unwrap_err();
            assert_eq!(
                error.to_string(),
                "Edited outside this chat since — use History"
            );
            assert_eq!(Project::load(dir).unwrap(), project);
            let model = finish_turn(Some(change));
            assert!(matches!(
                model.rows.last(),
                Some(Row::Edits {
                    count: 2,
                    undo: EditUndo::Blocked(UndoBlock::OutsideChat)
                })
            ));
        }
    }

    #[test]
    fn foreign_writes_after_turn_block_undo_even_if_project_bytes_match() {
        let scratch = Scratch::new();
        let dir = &scratch.0;
        let (mut project, before) = start_turn(dir);
        write(dir, &mut project, "Agent edit", Some(WRITER));
        let after = Snapshot::read(dir).unwrap();
        let mut model = finish_turn(before.change(&after, WRITER).unwrap());
        let Some(Row::Edits {
            count: 1,
            undo: EditUndo::Available(change),
        }) = model.rows.last()
        else {
            panic!("expected one undoable edit");
        };
        let change = change.clone();
        write(dir, &mut project, "Foreign edit", None);
        assert!(refresh_undo(&mut model, dir));
        assert!(matches!(
            model.rows.last(),
            Some(Row::Edits {
                count: 1,
                undo: EditUndo::Blocked(UndoBlock::OutsideChat)
            })
        ));
        assert!(change.undo(dir, &Cancel::default()).is_err());
        assert_eq!(Project::load(dir).unwrap().name, "Foreign edit");

        write(dir, &mut project, "Agent edit", None);
        let same_bytes = Snapshot::read(dir).unwrap();
        assert_eq!(same_bytes.revision, after.revision);
        let mut model = Model::new(Some(Provider::Claude));
        model.rows.push(Row::Edits {
            count: 1,
            undo: EditUndo::Available(change.clone()),
        });
        assert!(refresh_undo(&mut model, dir));
        assert!(matches!(
            model.rows.last(),
            Some(Row::Edits {
                count: 1,
                undo: EditUndo::Blocked(UndoBlock::OutsideChat)
            })
        ));
        let error = change.undo(dir, &Cancel::default()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Edited outside this chat since — use History"
        );
        assert_eq!(Project::load(dir).unwrap().name, "Agent edit");
    }

    #[test]
    fn undo_probe_waits_off_thread_and_disables_undo_for_a_missing_middle_entry() {
        let scratch = Scratch::new();
        let dir = &scratch.0;
        let (mut project, before) = start_turn(dir);
        for name in ["First edit", "Second edit", "Third edit"] {
            write(dir, &mut project, name, Some(WRITER));
        }
        let after = Snapshot::read(dir).unwrap();
        let mut model = finish_turn(before.change(&after, WRITER).unwrap());
        let lock = std::fs::File::open(dir.join(".project.lock")).unwrap();
        lock.lock().unwrap();
        let probe = probe_undo(dir.to_owned(), model.undo_candidates()).unwrap();
        assert!(matches!(probe.try_recv(), Err(mpsc::TryRecvError::Empty)));
        std::fs::remove_file(dir.join(".revs/2.meta.json")).unwrap();
        drop(lock);

        let blocks = probe.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
        assert!(model.apply_undo_blocks(blocks));
        assert!(matches!(model.rows.last(), Some(Row::Edits {
            count: 3,
            undo: EditUndo::Blocked(UndoBlock::HistoryUnavailable),
        })));
        assert_eq!(Project::load(dir).unwrap().name, "Third edit");
    }

    #[test]
    fn empty_history_and_an_unchanged_turn_have_no_edit_row() {
        let scratch = Scratch::new();
        let dir = &scratch.0;
        let (project, before) = start_turn(dir);
        let after = Snapshot::read(dir).unwrap();
        let model = finish_turn(before.change(&after, WRITER).unwrap());
        assert!(matches!(model.rows.as_slice(), [Row::User(text)] if text == "Test edit"));
        assert_eq!(Project::load(dir).unwrap(), project);
    }

    #[test]
    fn pruned_turn_history_counts_only_retained_writes_and_blocks_undo() {
        let scratch = Scratch::new();
        let dir = &scratch.0;
        let (mut project, before) = start_turn(dir);
        for n in 1..=21 {
            write(dir, &mut project, &format!("Agent edit {n}"), Some(WRITER));
        }
        let after = Snapshot::read(dir).unwrap();
        let change = before.change(&after, WRITER).unwrap().unwrap();
        let error = change.undo(dir, &Cancel::default()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Turn history is incomplete — use History"
        );
        assert_eq!(Project::load(dir).unwrap().name, "Agent edit 21");
        let model = finish_turn(Some(change));
        assert!(matches!(
            model.rows.last(),
            Some(Row::Edits {
                count: 20,
                undo: EditUndo::Blocked(UndoBlock::HistoryUnavailable)
            })
        ));
    }

    #[test]
    fn oversized_and_binary_lines_do_not_hide_the_following_completion() {
        struct InterruptedOnce<T>(bool, T);
        impl<T: io::Read> io::Read for InterruptedOnce<T> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if !std::mem::replace(&mut self.0, true) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                self.1.read(buf)
            }
        }
        let mut input = vec![b'x'; 1024 * 1024 + 1];
        input.extend_from_slice(b"\n\xff\xff\n{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"after-noise\"}\n{\"type\":\"result\",\"subtype\":\"success\"}");
        let mut parser = stream::Stream::default();
        let mut events = Vec::new();
        for_lines(InterruptedOnce(false, &input[..]), 1024 * 1024, |line| {
            events.extend(parser.line(Provider::Claude, line))
        });
        assert!(parser.success);
        assert_eq!(events, [stream::Event::Session("after-noise".into())]);
    }

    #[test]
    fn large_tool_result_lines_above_one_mib_are_parsed() {
        let image = "A".repeat(2 * 1024 * 1024);
        let line = json!({
            "type": "user",
            "message": {
                "content": [{
                    "type": "tool_result",
                    "tool_use_id": "toolu_filmstrip",
                    "content": [
                        {"type": "text", "text": "Saved contact sheet"},
                        {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": image}},
                    ]
                }]
            }
        })
        .to_string();
        assert!(line.len() > 1024 * 1024);
        let input = format!("{line}\n");
        let mut parser = stream::Stream::default();
        let mut events = Vec::new();
        for_lines(input.as_bytes(), STDOUT_LINE_LIMIT, |line| {
            events.extend(parser.line(Provider::Claude, line));
        });
        assert_eq!(
            events,
            [stream::Event::ToolResult {
                id: "toolu_filmstrip".into(),
                result: "Result: Saved contact sheet".into(),
            }]
        );
    }

    #[test]
    fn skill_read_rules_cover_custom_config_and_symlinks_without_breaking_defaults() {
        let scratch = Scratch::new();
        let root = scratch.0.canonicalize().unwrap();

        let home = root.join("home");
        std::fs::create_dir(&home).unwrap();
        assert_eq!(
            skill_read_rules(Some(&home), None),
            vec!["Read(~/.claude/skills/plastic/**)"]
        );
        std::fs::create_dir_all(home.join(".claude/skills/plastic")).unwrap();
        assert_eq!(
            skill_read_rules(Some(&home), None),
            vec!["Read(~/.claude/skills/plastic/**)"]
        );
        assert_eq!(
            skill_read_rules(Some(&home), Some(Path::new(""))),
            vec!["Read(~/.claude/skills/plastic/**)"]
        );

        let custom = root.join("custom-claude");
        std::fs::create_dir_all(custom.join("skills/plastic")).unwrap();
        let expected_custom = format!(
            "Read(//{}/skills/plastic/**)",
            custom.to_str().unwrap().trim_start_matches('/')
        );
        assert_eq!(
            skill_read_rules(Some(&home), Some(&custom)),
            vec!["Read(~/.claude/skills/plastic/**)".to_string(), expected_custom]
        );

        let linked_home = root.join("linked-home");
        let real_target = root.join("repo/skills/plastic");
        std::fs::create_dir_all(linked_home.join(".claude/skills")).unwrap();
        std::fs::create_dir_all(&real_target).unwrap();
        std::os::unix::fs::symlink(&real_target, linked_home.join(".claude/skills/plastic")).unwrap();
        let expected_target = format!(
            "Read(//{}/**)",
            real_target.to_str().unwrap().trim_start_matches('/')
        );
        assert_eq!(
            skill_read_rules(Some(&linked_home), None),
            vec!["Read(~/.claude/skills/plastic/**)".to_string(), expected_target.clone()]
        );

        let custom_linked = root.join("custom-linked");
        std::fs::create_dir_all(custom_linked.join("skills")).unwrap();
        std::os::unix::fs::symlink(&real_target, custom_linked.join("skills/plastic")).unwrap();
        let expected_custom_linked = format!(
            "Read(//{}/skills/plastic/**)",
            custom_linked.to_str().unwrap().trim_start_matches('/')
        );
        assert_eq!(
            skill_read_rules(Some(&linked_home), Some(&custom_linked)),
            vec![
                "Read(~/.claude/skills/plastic/**)".to_string(),
                expected_custom_linked,
                expected_target,
            ]
        );

        for (index, bad) in ["with spaces", "with,comma", "with)paren"].into_iter().enumerate() {
            let bad_config = root.join(bad);
            std::fs::create_dir_all(bad_config.join("skills/plastic")).unwrap();
            assert_eq!(
                skill_read_rules(Some(&home), Some(&bad_config)),
                vec!["Read(~/.claude/skills/plastic/**)"],
                "bad config dir {bad:?} should be skipped"
            );

            let clean_home = root.join(format!("clean-home-{index}"));
            let bad_target = root.join(format!("target-{bad}"));
            std::fs::create_dir_all(clean_home.join(".claude/skills")).unwrap();
            std::fs::create_dir_all(&bad_target).unwrap();
            std::os::unix::fs::symlink(&bad_target, clean_home.join(".claude/skills/plastic")).unwrap();
            assert_eq!(
                skill_read_rules(Some(&clean_home), None),
                vec!["Read(~/.claude/skills/plastic/**)"],
                "bad symlink target {bad:?} should be skipped"
            );
        }
    }

    #[test]
    fn poll_activity_drains_progress_bursts_in_a_single_tick() {
        let inbox = ActivityInbox::new(WRITER.into()).unwrap();
        let addr = inbox.socket.local_addr().unwrap();
        let control = Arc::new(Control::default());
        *control.activity.lock().unwrap() = Some(inbox);
        let job = Job { updates: None, control, worker: None };
        let sender = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let send = |payload: Value| {
            let bytes = serde_json::to_vec(&payload).unwrap();
            sender.send_to(&bytes, addr).unwrap();
        };
        send(json!({"writer": WRITER, "id": "9:0", "event": "start", "name": "stabilize_media"}));
        for step in 1..=99 {
            send(json!({"writer": WRITER, "id": "9:0", "event": "progress", "params": {"progress": step, "total": 100}}));
        }
        send(json!({"writer": WRITER, "id": "9:0", "event": "end"}));

        let mut activity = super::super::activity::Activity::default();
        assert!(job.poll_activity(&mut activity));
        assert!(activity.report().is_empty());
    }

    #[test]
    fn providers_pass_the_writer_to_the_agent_and_escape_mcp_config() {
        let scratch = super::super::tests::Scratch::new();
        let cli = scratch.0.join("with spaces\n\"and\u{7f}quotes/plastic");
        let user = "--flag=\"not an argument\"\nand another line";
        let writer = "chat:\"\\\n\u{7f}";
        let mut request = Request {
            provider: Provider::Codex,
            agent: "/bin/false".into(),
            dir: scratch.0.clone(),
            playhead: 0.,
            selection: Vec::new(),
            session: None,
            choice: Default::default(),
            skills: vec![],
            user: user.into(),
            attachments: vec![],
        };
        let (command, input) = request.command(&cli, writer, Some(12345)).unwrap();
        assert!(
            command.get_envs().any(|(key, value)| {
                key == "PLASTIC_WRITER" && value == Some(OsStr::new(writer))
            })
        );
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        let config = args
            .iter()
            .find_map(|arg| arg.strip_prefix("mcp_servers.plastic.command="))
            .unwrap();
        assert!(
            config.ends_with(r#"with spaces\n\"and\u007fquotes/plastic""#),
            "{config:?}"
        );
        assert_eq!(
            serde_json::from_str::<String>(config).unwrap(),
            cli.to_str().unwrap()
        );
        assert!(args.ends_with(&["app-server", "--listen", "stdio://"]));
        assert!(args.contains(&r#"mcp_servers.plastic.env.PLASTIC_CHAT_ACTIVITY_PORT="12345""#));
        assert_eq!(input, user);
        let writer_config = args
            .iter()
            .find_map(|arg| arg.strip_prefix("mcp_servers.plastic.env.PLASTIC_WRITER="))
            .unwrap();
        assert!(writer_config.ends_with(r#"\u007f""#));
        assert_eq!(
            serde_json::from_str::<String>(writer_config).unwrap(),
            writer
        );

        request.session = Some("previous-session".into());
        let (resumed, input) = request.command(&cli, "chat:resumed", None).unwrap();
        let args: Vec<_> = resumed.get_args().map(|arg| arg.to_str().unwrap()).collect();
        assert!(args.ends_with(&["app-server", "--listen", "stdio://"]));
        assert!(!args.contains(&"previous-session"));
        assert!(args.contains(&r#"mcp_servers.plastic.env.PLASTIC_WRITER="chat:resumed""#));
        assert!(input.starts_with("Current editor context: ") && input.ends_with(user));
        request.session = None;

        let (command, input) = Request {
            provider: Provider::Claude,
            ..request
        }
        .command(&cli, writer, None)
        .unwrap();
        assert!(
            command.get_envs().any(|(key, value)| {
                key == "PLASTIC_WRITER" && value == Some(OsStr::new(writer))
            })
        );
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        let config = args
            .windows(2)
            .find(|pair| pair[0] == "--mcp-config")
            .unwrap()[1];
        let config: serde_json::Value = serde_json::from_str(config).unwrap();
        assert_eq!(
            config["mcpServers"]["plastic"],
            json!({"command": cli, "args": ["mcp"], "env": {"PLASTIC_WRITER": writer}})
        );
        let message: serde_json::Value = serde_json::from_str(&input).unwrap();
        assert_eq!(message["message"]["content"][0]["text"], user);
        assert!(!args.contains(&user));
    }

    #[test]
    fn bf9_chat_prompt_guides_both_providers_to_scoped_plastic_tools() {
        let scratch = Scratch::new();
        let agent = scratch.0.join("fake-agent");
        std::fs::write(&agent, b"#!/bin/bash\nset -euo pipefail\nprintf '%s\\0' \"$@\"\n").unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o700)).unwrap();
        let home = scratch.0.join("home");
        let library = scratch.0.join("library");
        std::fs::create_dir(&home).unwrap();
        std::fs::create_dir(&library).unwrap();
        for provider in [Provider::Claude, Provider::Codex] {
            let request = Request {
                provider, agent: agent.clone(), dir: scratch.0.clone(), playhead: 231.9,
                selection: vec![], session: None, choice: Default::default(), skills: vec![],
                user: "Check this edit".into(), attachments: vec![],
            };
            let (mut command, _) = request.command(Path::new("/bin/false"), WRITER, None).unwrap();
            let output = command.env("HOME", &home).env("PLASTIC_LIBRARY", &library).output().unwrap();
            assert!(output.status.success());
            let stdout = String::from_utf8(output.stdout).unwrap();
            let args: Vec<_> = stdout.split_terminator('\0').collect();
            let prompt = match provider {
                Provider::Claude => {
                    assert!(args.windows(5).any(|p| p == ["--allowedTools", "Bash(plastic *)", "mcp__plastic", "Read(~/.claude/skills/plastic/**)", "--strict-mcp-config"]));
                    args.windows(2).find(|p| p[0] == "--append-system-prompt").unwrap()[1]
                }
                Provider::Codex => args.iter().find_map(|arg| arg.strip_prefix("developer_instructions=")).unwrap(),
            };
            for guidance in [
                "run one direct `plastic` command at a time with the absolute project path",
                "Do not use `cd`, redirects, pipes, or shell chains.",
                "Instead of Grep, use `print_timeline` with `from_time`, `to_time`, `tracks`, or `grep`.",
                "Treat filtered timelines as read-only excerpts.",
                "Full `verify` can be slow because it runs Whisper at joins.",
                "After a local edit, use a time range",
                "`no_retakes: true` or `--no-retakes`",
                "After an edit, check it with a saved `preview` of the edited range. Use live `look` only for the open window.",
            ] {
                assert!(prompt.contains(guidance), "missing {guidance:?} in {prompt:?}");
            }
        }
    }

    #[test]
    fn chosen_claude_model_and_effort_reach_the_cli_on_start_and_resume() {
        let scratch = super::super::tests::Scratch::new();
        let agent = scratch.0.join("fake-agent");
        std::fs::write(&agent, b"#!/bin/sh\nprintf '%s\\0' \"$@\"\n").unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o700)).unwrap();
        for session in [None, Some("known-session".into())] {
                let request = Request {
                    provider: Provider::Claude, agent: agent.clone(), dir: scratch.0.clone(), playhead: 0.,
                    selection: vec![], session,
                    choice: super::super::models::Choice { model: Some("opus".into()), effort: Some("high".into()) },
                    skills: vec![],
                    user: "What is on the timeline?".into(),
                    attachments: vec![],
                };
                let (mut command, _) = request.command(Path::new("/bin/false"), "chat:test", None).unwrap();
                let output = command.output().unwrap();
                assert!(output.status.success());
                let stdout = String::from_utf8(output.stdout).unwrap();
                let args: Vec<_> = stdout.split_terminator('\0').collect();
                assert!(args.windows(2).any(|pair| pair == ["--model", "opus"]), "{args:?}");
                assert!(args.windows(2).any(|pair| pair == ["--effort", "high"]), "{args:?}");
                assert_eq!(args.contains(&"known-session"), request.session.is_some());
        }
    }

    #[test]
    fn a_relative_agent_path_does_not_mask_an_executable_on_a_gui_path() {
        let scratch = super::super::tests::Scratch::new();
        let local = scratch.0.join(".local/bin");
        std::fs::create_dir_all(&local).unwrap();
        let name = "plastic-chat-test-only-agent";
        let binary = local.join(name);
        std::fs::write(&binary, b"#!/bin/sh\n").unwrap();
        let dirs = std::env::join_paths(["relative", "/usr/bin", "/bin"]).unwrap();
        assert_eq!(find_executable(name, &dirs, Some(&scratch.0)), None);
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(find_executable(name, &dirs, Some(&scratch.0)), Some(binary));
    }
}

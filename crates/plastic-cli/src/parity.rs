use anyhow::{Context, Result, bail, ensure};
use plastic_core::format_ids::LEGACY_GUI_REFERENCE;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write as _};
use std::num::NonZeroUsize;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[path = "parity/cargo_inputs.rs"]
mod cargo_inputs;
#[path = "../../../parity/tools/editor-build-inputs.rs"]
mod editor_build_inputs;
#[path = "parity/gui_receipts.rs"]
mod gui_receipts;
#[path = "parity/receipt_inputs.rs"]
mod receipt_inputs;

const VERIFIER_TIMEOUT: Duration = Duration::from_secs(300);
const VERIFIER_TIMEOUT_ENV: &str = "PLASTIC_PARITY_VERIFIER_TIMEOUT_SECS";

const CARGO_BATCH_SIZE: usize = 25;
const MAX_WITNESS_BYTES: u64 = 256 * 1024;
const GUI_JOBS: usize = 2;
const CRITICAL_GUI_IDLE_SECONDS: &str = "600";
const CLI_BINARY: &str = "target/release/plastic";
const PREVIEW_BINARY: &str = "target/release/plastic-preview";
const GUI_BINARIES: [&str; 2] = [CLI_BINARY, PREVIEW_BINARY];
const WORKFLOW_CRITICAL_PATH: &str = "parity/workflow-critical.json";
const DECISIONS_PATH: &str = "parity/DECISIONS.md";
type Specs<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;

fn verifier_timeout(value: Option<&OsStr>) -> Result<Duration> {
    let Some(value) = value else {
        return Ok(VERIFIER_TIMEOUT);
    };
    let invalid = || format!("{VERIFIER_TIMEOUT_ENV} must be whole seconds, got {value:?}");
    let secs: u64 = value
        .to_str()
        .with_context(invalid)?
        .trim()
        .parse()
        .with_context(invalid)?;
    ensure!(
        (1..=7200).contains(&secs),
        "{VERIFIER_TIMEOUT_ENV} must be between 1 and 7200 seconds, got {secs}"
    );
    Ok(Duration::from_secs(secs))
}

#[derive(clap::Args)]
pub(crate) struct RunModeArgs {
    /// Reuse passing receipts without opening GUI windows.
    #[arg(long, conflicts_with_all = ["full", "skip_kinds", "from_report"])]
    fast: bool,
    /// Run all verifiers fresh, including GUI. By default, reuse unchanged passes.
    #[arg(long, conflicts_with = "from_report")]
    full: bool,
    /// Run workflow-critical verifiers. Non-GUI proof always runs fresh.
    #[arg(long, conflicts_with_all = ["fast", "full", "area", "id", "svg", "from_report"])]
    critical: bool,
    /// GUI proof in critical mode: auto checks idle, carry never launches GUI,
    /// and fresh never reuses receipts. Fresh GUI proof requires 600 seconds of idle.
    #[arg(long, value_enum, requires = "critical")]
    gui: Option<GuiMode>,
}

#[derive(clap::Args)]
pub(crate) struct LedgerPublishArgs {
    /// Publish the status block (parity/STATUS.md) and heatmap from ledger statuses without running verifiers.
    #[arg(long, conflicts_with_all = ["area", "id", "report", "from_report", "jobs", "skip_kinds", "full", "fast", "critical", "gui"], requires = "last_full_run")]
    pub from_ledger: bool,
    /// With --from-ledger: the last full fresh re-run, shown in the status footnote.
    #[arg(long, value_name = "TEXT", requires = "from_ledger")]
    pub last_full_run: Option<String>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum GuiMode {
    #[default]
    Auto,
    Fresh,
    Carry,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RunMode {
    #[default]
    Full,
    Incremental,
    Fast,
    Critical(GuiMode),
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum ReportMode {
    #[default]
    Full,
    Incremental,
    Fast,
    Critical,
}

impl From<RunModeArgs> for RunMode {
    fn from(args: RunModeArgs) -> Self {
        if args.full {
            Self::Full
        } else if args.fast {
            Self::Fast
        } else if args.critical {
            Self::Critical(args.gui.unwrap_or_default())
        } else {
            Self::Incremental
        }
    }
}

impl RunMode {
    fn report_mode(self) -> ReportMode {
        match self {
            Self::Full => ReportMode::Full,
            Self::Incremental => ReportMode::Incremental,
            Self::Fast => ReportMode::Fast,
            Self::Critical(_) => ReportMode::Critical,
        }
    }
}

impl ReportMode {
    fn is_full(&self) -> bool {
        *self == Self::Full
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum VerifierKind {
    Cargo,
    Node,
    #[value(alias = "gui-proof")]
    Gui,
}

impl VerifierKind {
    fn from_prefix(prefix: &str) -> Option<Self> {
        match prefix {
            "cargo" => Some(Self::Cargo),
            "node" => Some(Self::Node),
            "gui" | "gui-proof" => Some(Self::Gui),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct VerifierOptions<'a> {
    pub jobs: Option<NonZeroUsize>,
    pub skip_kinds: &'a [VerifierKind],
    pub mode: RunMode,
}

impl VerifierOptions<'_> {
    fn jobs(self) -> usize {
        self.jobs.map_or_else(
            || {
                let cpus = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
                (cpus / 2).clamp(1, 6)
            },
            NonZeroUsize::get,
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Open,
    Partial,
    Verified,
    Excluded,
    /// Plastic differs from the reference editor on purpose, by a user decision recorded in
    /// `parity/DECISIONS.md`. Counts as closed, like `Excluded`, but is reported separately.
    Deliberate,
}

impl Status {
    /// Closed by a decision rather than by a proof, so its verifiers don't run.
    fn decided(self) -> bool {
        matches!(self, Status::Excluded | Status::Deliberate)
    }
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Verifier {
    kind: String,
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cmd: Option<String>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Obligation {
    id: String,
    area: String,
    title: String,
    reference_evidence: Vec<Value>,
    plastic_owner: String,
    verifiers: Vec<Verifier>,
    status: Status,
    notes: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Outcome {
    Passed,
    Failed,
    NotRunnable,
    Skipped,
    StaleGui,
    InputsChanged,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Receipt {
    outcome: Outcome,
    detail: String,
    execution: Execution,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt_age_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    carried_from: Option<gui_receipts::SourceRun>,
    #[serde(skip)]
    partial: bool,
    // A failed runner can exit without reaching the exact test or GUI step.
    // Keep that distinction for critical runs without changing full reports.
    #[serde(skip)]
    failure_witnessed: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Execution {
    Ran,
    Carried,
    NotRun,
}

impl Receipt {
    fn new(outcome: Outcome, detail: impl Into<String>) -> Self {
        let ran = !matches!(outcome, Outcome::Skipped | Outcome::StaleGui);
        Self {
            outcome,
            detail: detail.into(),
            execution: if ran {
                Execution::Ran
            } else {
                Execution::NotRun
            },
            receipt_age_seconds: ran.then_some(0),
            carried_from: None,
            partial: false,
            failure_witnessed: false,
        }
    }

    fn can_carry(&self) -> bool {
        !self.partial && self.outcome == Outcome::Passed
    }

    fn withhold(&mut self) {
        self.outcome = Outcome::InputsChanged;
        self.detail =
            "Verifier inputs changed or could not be fingerprinted; needs re-proof".to_owned();
        self.failure_witnessed = false;
        if self.execution == Execution::Carried {
            self.execution = Execution::NotRun;
            self.carried_from = None;
            self.receipt_age_seconds = None;
        }
    }

    fn not_runnable(error: anyhow::Error) -> Self {
        Self::new(Outcome::NotRunnable, format!("{error:#}"))
    }

    fn exited(status: ExitStatus) -> Self {
        // Raw test output can contain temporary paths and elapsed times.
        Self::new(Outcome::Failed, format!("Verifier exited with {status}"))
    }

    fn with_failure_witness(mut self, witnessed: bool) -> Self {
        self.failure_witnessed = witnessed;
        self
    }

    fn witnessed_fresh_result(&self) -> bool {
        self.execution == Execution::Ran
            && match self.outcome {
                Outcome::Passed => true,
                Outcome::Failed => self.failure_witnessed,
                _ => false,
            }
    }
}

#[derive(Default, Deserialize, Serialize, PartialEq, Eq)]
struct Counts {
    open: usize,
    partial: usize,
    verified: usize,
    excluded: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    deliberate: usize,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Counts {
    fn add(&mut self, status: Status) {
        match status {
            Status::Open => self.open += 1,
            Status::Partial => self.partial += 1,
            Status::Verified => self.verified += 1,
            Status::Excluded => self.excluded += 1,
            Status::Deliberate => self.deliberate += 1,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Item {
    #[serde(flatten)]
    obligation: Obligation,
    effective_status: Status,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending_gui: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    needs_reproof: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Report {
    area_filter: Option<String>,
    id_filter: Option<String>,
    #[serde(default)]
    mode: ReportMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    proof_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    verifier_inputs: BTreeMap<String, String>,
    counts: Counts,
    areas: BTreeMap<String, Counts>,
    items: Vec<Item>,
    verifiers: BTreeMap<String, Receipt>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    witnessed_failures: BTreeSet<String>,
}

impl Report {
    fn pending_gui_count(&self) -> usize {
        self.items.iter().filter(|item| item.pending_gui).count()
    }
}

// The ledger schema uses this closed subset of draft 2020-12. Unknown
// keywords are errors, so adding a constraint cannot silently disable it.
fn check_schema(schema: &Value, data: &Value, at: &str) -> Result<()> {
    let fields = schema.as_object().context("expected a schema object")?;
    for (key, rule) in fields {
        match key.as_str() {
            "$schema" | "title" | "description" => (),
            "type" => ensure!(
                match rule.as_str() {
                    Some("array") => data.is_array(),
                    Some("object") => data.is_object(),
                    Some("string") => data.is_string(),
                    _ => bail!("unsupported schema type {rule}"),
                },
                "{at}: expected {rule}"
            ),
            "enum" => ensure!(
                rule.as_array()
                    .context("expected enum array")?
                    .contains(data),
                "{at}: invalid value {data}; expected one of {rule}"
            ),
            "minItems" | "minLength" | "maxLength" => {
                let limit = rule.as_u64().context("expected an unsigned schema bound")?;
                let size = if key == "minItems" {
                    data.as_array()
                        .with_context(|| format!("{at}: expected array"))?
                        .len()
                } else {
                    data.as_str()
                        .with_context(|| format!("{at}: expected string"))?
                        .chars()
                        .count()
                } as u64;
                ensure!(
                    if key == "maxLength" {
                        size <= limit
                    } else {
                        size >= limit
                    },
                    "{at}: {key} {limit}, got {size}"
                );
            }
            "items" => {
                for (i, item) in data
                    .as_array()
                    .with_context(|| format!("{at}: expected array"))?
                    .iter()
                    .enumerate()
                {
                    check_schema(rule, item, &format!("{at}[{i}]"))?;
                }
            }
            "required" => {
                for field in rule.as_array().context("expected required array")? {
                    let field = field.as_str().context("expected required property name")?;
                    ensure!(data.get(field).is_some(), "{at}: missing {field}");
                }
            }
            "properties" => {
                for (field, child) in rule.as_object().context("expected properties object")? {
                    if let Some(value) = data.get(field) {
                        check_schema(child, value, &format!("{at}.{field}"))?;
                    }
                }
            }
            "additionalProperties" if rule == false => {
                let allowed = schema["properties"]
                    .as_object()
                    .context("expected properties object")?;
                for field in data
                    .as_object()
                    .with_context(|| format!("{at}: expected object"))?
                    .keys()
                {
                    ensure!(
                        allowed.contains_key(field),
                        "{at}: unexpected property {field}"
                    );
                }
            }
            _ => bail!("unsupported schema keyword {key}"),
        }
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<Value> {
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))
}

/// The `parity/DECISIONS.md#<anchor>` link a deliberate difference must carry in its notes.
fn decision_anchor(notes: &str) -> Option<&str> {
    let (before, rest) = notes.split_once("parity/DECISIONS.md#")?;
    if before
        .ends_with(|c: char| !c.is_whitespace() && !"([<`\"'".contains(c))
        || rest.starts_with(char::is_whitespace)
    {
        return None;
    }
    let token = rest.split_whitespace().next()?;
    let anchor = token
        .strip_suffix('.')
        .unwrap_or(token)
        .trim_end_matches([')', ']', '>', '`', '\'', '"']);
    (!anchor.is_empty()
        && anchor
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
    .then_some(anchor)
}

/// GitHub's anchor for the plain-text ATX headings used in the decision log.
fn heading_anchor(line: &str) -> Option<String> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let line = trimmed;
    let text = line.trim_start_matches('#');
    if !(1..=6).contains(&(line.len() - text.len())) || !text.starts_with([' ', '\t']) {
        return None;
    }
    let text = text.trim();
    let without_closer = text.trim_end_matches('#');
    let text = if without_closer.ends_with([' ', '\t']) {
        without_closer.trim_end()
    } else {
        text
    };
    Some(
        text.to_lowercase()
            .chars()
            .filter_map(|c| match c {
                ' ' => Some('-'),
                c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
                _ => None,
            })
            .collect(),
    )
}

fn check_decision_links(root: &Path, all: &[Obligation]) -> Result<()> {
    let linked = all
        .iter()
        .filter(|item| item.status == Status::Deliberate)
        .filter_map(|item| decision_anchor(&item.notes).map(|anchor| (&item.id, anchor)))
        .collect::<Vec<_>>();
    if linked.is_empty() {
        return Ok(());
    }
    let path = root.join(DECISIONS_PATH);
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let (mut fence, mut comment) = (None, false);
    let anchors = text
        .lines()
        .filter_map(|line| {
            if !comment {
                track_markdown_fence(&mut fence, line);
            }
            if fence.is_some() {
                return None;
            }
            if comment || line.trim_start().starts_with("<!--") {
                comment = !line.contains("-->");
                return None;
            }
            heading_anchor(line)
        })
        .collect::<BTreeSet<_>>();
    for (id, anchor) in linked {
        ensure!(
            anchors.contains(anchor),
            "{id}: parity/DECISIONS.md has no heading for #{anchor}"
        );
    }
    Ok(())
}

fn load(root: &Path) -> Result<Vec<Obligation>> {
    let schema = read_json(&root.join("parity/schema.json"))?;
    let mut paths = fs::read_dir(root.join("parity/obligations"))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "json"));
    paths.sort();
    let mut ids = BTreeSet::new();
    let mut all = Vec::new();
    for path in paths {
        let value = read_json(&path)?;
        check_schema(&schema, &value, &path.display().to_string())?;
        let entries: Vec<Obligation> = serde_json::from_value(value)?;
        for item in entries {
            ensure!(
                ids.insert(item.id.clone()),
                "duplicate obligation {}",
                item.id
            );
            ensure!(
                item.status != Status::Excluded || !item.notes.trim().is_empty(),
                "{}: exclusion needs a reason",
                item.id
            );
            ensure!(
                item.status != Status::Deliberate || decision_anchor(&item.notes).is_some(),
                "{}: a deliberate difference must link its parity/DECISIONS.md#<anchor> entry in notes",
                item.id
            );
            all.push(item);
        }
    }
    ensure!(!all.is_empty(), "parity ledger has no obligations");
    check_decision_links(root, &all)?;
    all.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(all)
}

fn effective(item: &Obligation, receipts: &BTreeMap<String, Receipt>) -> Status {
    if item.status.decided()
        || (!item.verifiers.is_empty()
            && item.verifiers.iter().all(|verifier| {
                receipts
                    .get(&verifier.id)
                    .is_some_and(|receipt| receipt.outcome == Outcome::Passed)
            }))
    {
        item.status
    } else {
        Status::Open
    }
}

fn needs_reproof(item: &Obligation, receipts: &BTreeMap<String, Receipt>) -> bool {
    !item.status.decided()
        && item.verifiers.iter().any(|verifier| {
            receipts
                .get(&verifier.id)
                .is_none_or(|receipt| receipt.outcome != Outcome::Passed)
        })
}

fn reported_status(
    item: &Obligation,
    receipts: &BTreeMap<String, Receipt>,
    reproof: bool,
) -> Status {
    if reproof {
        Status::Partial
    } else {
        effective(item, receipts)
    }
}

fn word(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct CargoTarget<'a> {
    package: &'a str,
    target: &'a str,
}

impl<'a> CargoTarget<'a> {
    fn parse(spec: &'a str, cmd: Option<&str>) -> Result<(Self, &'a str)> {
        let (package, test) = spec.split_once("::").context("missing Cargo test target")?;
        let (target, name) = test.split_once("::").context("missing Cargo test name")?;
        ensure!(
            word(package) && name.split("::").all(word),
            "invalid Cargo package or exact test name"
        );
        ensure!(
            word(target.strip_prefix("bin/").unwrap_or(target)),
            "invalid Cargo test target"
        );
        let group = Self { package, target };
        if cmd.is_some() {
            // Keep accepting the original per-test ledger declarations.
            let mut args = group.args("6");
            args.extend([
                name, "--", "--exact", "--format", "pretty", "--color", "never",
            ]);
            check_cmd(cmd, "cargo", &args)?;
        }
        Ok((group, name))
    }

    fn args(self, build_jobs: &'a str) -> Vec<&'a str> {
        let mut args = vec![
            "test",
            "--offline",
            "--locked",
            "--release",
            "-j",
            build_jobs,
            "-p",
            self.package,
        ];
        match self.target {
            "lib" => args.push("--lib"),
            target => match target.strip_prefix("bin/") {
                Some(bin) => args.extend(["--bin", bin]),
                None => args.extend(["--test", target]),
            },
        }
        args
    }
}

fn repository_file(root: &Path, name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    ensure!(
        !name.starts_with('-') && path.components().all(|c| matches!(c, Component::Normal(_))),
        "expected a repository-relative file"
    );
    let path = root
        .join(path)
        .canonicalize()
        .context("test file is missing")?;
    ensure!(
        path.starts_with(root) && path.is_file(),
        "test file is outside the repository"
    );
    Ok(path)
}

unsafe extern "C" {
    fn killpg(group: i32, signal: i32) -> i32;
}

fn stop_verifier(child: &mut Child) -> Option<ExitStatus> {
    // SAFETY: The group belongs to our unreaped child, created with process_group(0).
    if unsafe { killpg(child.id() as i32, 9) } != 0 {
        let _ = child.kill();
    }
    child.wait().ok()
}

struct Witness {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

struct WitnessReader {
    output: Arc<Mutex<Vec<u8>>>,
    done: Receiver<io::Result<()>>,
    complete: Cell<bool>,
    limit: u64,
}

impl WitnessReader {
    fn start(pipe: impl Read + Send + 'static, limit: u64) -> io::Result<Self> {
        let (send, done) = mpsc::channel();
        let output = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&output);
        std::thread::Builder::new().spawn(move || {
            let result = (|| {
                let mut pipe = pipe.take(limit + 1);
                let mut buf = [0; 4096];
                loop {
                    let n = pipe.read(&mut buf)?;
                    if n == 0 {
                        return Ok(());
                    }
                    sink.lock().unwrap().extend_from_slice(&buf[..n]);
                }
            })();
            let _ = send.send(result);
        })?;
        Ok(Self {
            output,
            done,
            complete: Cell::new(false),
            limit,
        })
    }

    fn finish(&self, remaining: Duration) -> std::result::Result<(), CaptureError> {
        if self.complete.get() {
            return Ok(());
        }
        match self.done.recv_timeout(remaining) {
            Ok(Ok(())) if self.output.lock().unwrap().len() as u64 <= self.limit => {
                self.complete.set(true);
                Ok(())
            }
            Ok(Ok(())) => Err(Receipt::new(
                Outcome::Failed,
                "Verifier output exceeded the witness limit",
            )
            .into()),
            Err(RecvTimeoutError::Timeout) => Err(CaptureError::TimedOut(None)),
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                Err(Receipt::new(Outcome::Failed, "Could not read verifier output").into())
            }
        }
    }

    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.output.lock().unwrap())
    }
}

fn timed_out() -> Receipt {
    Receipt::new(Outcome::Failed, "Verifier timed out")
}

enum CaptureError {
    TimedOut(Option<(ExitStatus, Vec<u8>)>),
    Failed(Receipt),
}

impl CaptureError {
    fn receipt(self) -> Receipt {
        match self {
            Self::TimedOut(_) => timed_out(),
            Self::Failed(receipt) => receipt,
        }
    }
}

impl From<Receipt> for CaptureError {
    fn from(receipt: Receipt) -> Self {
        Self::Failed(receipt)
    }
}

fn capture(command: &mut Command, timeout: Duration) -> std::result::Result<Witness, CaptureError> {
    capture_with_limit(command, timeout, MAX_WITNESS_BYTES)
}

fn capture_with_limit(
    command: &mut Command,
    timeout: Duration,
    stdout_limit: u64,
) -> std::result::Result<Witness, CaptureError> {
    let start = Instant::now();
    let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
    else {
        return Err(Receipt::new(Outcome::NotRunnable, "Could not start verifier").into());
    };
    let Some(stdout) = child.stdout.take() else {
        stop_verifier(&mut child);
        return Err(Receipt::new(Outcome::NotRunnable, "Could not capture verifier output").into());
    };
    let remaining = || timeout.saturating_sub(start.elapsed());
    // Read before reaping so a grandchild holding stdout open can still be
    // stopped by signaling the unreaped child's process group.
    let stdout = match WitnessReader::start(stdout, stdout_limit) {
        Ok(reader) => reader,
        Err(_) => {
            stop_verifier(&mut child);
            return Err(
                Receipt::new(Outcome::NotRunnable, "Could not read verifier output").into(),
            );
        }
    };
    let result = (|| {
        let stderr = child
            .stderr
            .take()
            .map(|pipe| WitnessReader::start(pipe, MAX_WITNESS_BYTES))
            .transpose()
            .map_err(|_| Receipt::new(Outcome::NotRunnable, "Could not read verifier output"))?;
        stdout.finish(remaining())?;
        if let Some(reader) = &stderr {
            reader.finish(remaining())?;
        }
        let status = loop {
            let remaining = remaining();
            if remaining.is_zero() {
                return Err(CaptureError::TimedOut(None));
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(remaining.min(Duration::from_millis(20))),
                Err(_) => {
                    return Err(Receipt::new(Outcome::Failed, "Could not wait for verifier").into());
                }
            }
        };
        Ok(Witness {
            status,
            stdout: stdout.take(),
            stderr: stderr.map_or_else(Vec::new, |reader| reader.take()),
        })
    })();
    match result {
        Ok(witness) => Ok(witness),
        Err(error) => {
            let status = stop_verifier(&mut child);
            // Drain output already in the pipe after stopping the process group.
            if matches!(error, CaptureError::TimedOut(_))
                && let Some(status) = status
                && stdout.finish(Duration::from_millis(100)).is_ok()
            {
                return Err(CaptureError::TimedOut(Some((status, stdout.take()))));
            }
            Err(error)
        }
    }
}

fn checked_output(
    command: &mut Command,
    timeout: Duration,
    positive: impl FnOnce(&str) -> bool,
    negative: impl FnOnce(&str, ExitStatus) -> bool,
) -> Receipt {
    let Witness { status, stdout, .. } = match capture(command, timeout) {
        Ok(witness) => witness,
        Err(error) => return error.receipt(),
    };
    let stdout = String::from_utf8_lossy(&stdout);
    let receipt = if !status.success() {
        Receipt::exited(status)
    } else if positive(&stdout) {
        return Receipt::new(Outcome::Passed, "Test ran and passed");
    } else {
        Receipt::new(Outcome::Failed, "No matching test reported a pass")
    };
    receipt.with_failure_witness(negative(&stdout, status))
}

fn cargo_result_prefix<'a, 'line>(
    mut lines: impl Iterator<Item = &'line str>,
    tests: &BTreeMap<&'a str, &'a str>,
) -> Option<(usize, BTreeMap<&'a str, &'static str>)> {
    let (count, unit) = lines.next()?.strip_prefix("running ")?.split_once(' ')?;
    let count: usize = count.parse().ok()?;
    if unit != if count == 1 { "test" } else { "tests" } || count > tests.len() {
        return None;
    }
    let mut results = BTreeMap::new();
    for line in lines.take(count) {
        let (name, outcome) = line.strip_prefix("test ")?.split_once(" ... ")?;
        let (&name, _) = tests.get_key_value(name)?;
        let outcome = match outcome {
            "ok" => "ok",
            "FAILED" => "failed",
            ignored_detail
                if ignored_detail == "ignored" || ignored_detail.starts_with("ignored, ") =>
            {
                "ignored"
            }
            _ => return None,
        };
        if results.insert(name, outcome).is_some() {
            return None;
        }
    }
    Some((count, results))
}

fn cargo_results<'a>(
    stdout: &str,
    stderr: &str,
    status: ExitStatus,
    tests: &BTreeMap<&'a str, &'a str>,
) -> Option<BTreeMap<&'a str, &'static str>> {
    let mut lines = stdout.lines().filter(|line| !line.is_empty());
    let (count, results) = cargo_result_prefix(&mut lines, tests)?;
    let passed = results.values().filter(|&&result| result == "ok").count();
    let failed = results
        .values()
        .filter(|&&result| result == "failed")
        .count();
    let ignored = results.len() - passed - failed;
    let result = if failed == 0 {
        if !status.success() {
            return None;
        }
        "ok"
    } else {
        // Cargo also exits 101 on a signal. In that case it appends a cause
        // after the rerun hint, even if libtest already printed its summary.
        let last = stderr.lines().rev().find(|line| !line.trim().is_empty())?;
        if status.code() != Some(101)
            || !last.starts_with("error: test failed, to rerun pass `")
            || !last.ends_with('`')
        {
            return None;
        }
        "FAILED"
    };
    let summary =
        format!("test result: {result}. {passed} passed; {failed} failed; {ignored} ignored;");
    (results.len() == count && lines.next_back()?.starts_with(&summary)).then_some(results)
}

fn run_cargo(
    root: &Path,
    target: CargoTarget<'_>,
    tests: &BTreeMap<&str, &str>,
    jobs: usize,
    timeout: Duration,
) -> BTreeMap<String, Receipt> {
    // The base deadline allows for Cargo startup and one test. Give each
    // additional test another tenth of that deadline (30 seconds by default).
    let batch_timeout = timeout + (timeout / 10) * (tests.len().saturating_sub(1) as u32);
    let batch_receipt = |receipt: Receipt| {
        tests
            .values()
            .map(|id| (id.to_string(), receipt.clone()))
            .collect()
    };
    match run_cargo_once(root, target, tests, jobs, batch_timeout) {
        Ok(receipts) => receipts,
        Err(CaptureError::Failed(receipt)) => batch_receipt(receipt),
        Err(CaptureError::TimedOut(None)) => batch_receipt(timed_out()),
        Err(CaptureError::TimedOut(Some((status, stdout)))) => {
            if status.signal() != Some(9) {
                // An exited Cargo may leave a descendant holding the witness
                // pipe. A pipe deadline must not hide its actual exit status.
                return batch_receipt(if status.success() {
                    timed_out()
                } else {
                    Receipt::exited(status)
                });
            }
            // libtest writes "test NAME ... " before the test finishes. Only
            // consume newline-terminated result lines, not that trailing prefix.
            let stdout = String::from_utf8_lossy(&stdout);
            let (complete, tail) = stdout.rsplit_once('\n').unwrap_or(("", &stdout));
            let lines = complete
                .lines()
                .map(|line| line.trim_end_matches('\r'))
                .filter(|line| !line.is_empty());
            let results = if stdout.trim().is_empty() {
                BTreeMap::new()
            } else if let Some((count, results)) = cargo_result_prefix(lines, tests)
                && results.len() < count
                && (tail.is_empty()
                    || tests.keys().any(|name| {
                        !results.contains_key(name) && format!("test {name} ... ").starts_with(tail)
                    }))
            {
                results
            } else {
                // Never retry ambiguous output: it may already contain a failure.
                return batch_receipt(timed_out());
            };
            tests
                .iter()
                .map(|(&name, &id)| {
                    let receipt = match results.get(name).copied() {
                        Some("ok") => {
                            let mut receipt = Receipt::new(Outcome::Passed, "Test ran and passed");
                            receipt.partial = true;
                            receipt
                        }
                        Some("failed") => Receipt::new(
                            Outcome::Failed,
                            "Cargo test failed before the batch deadline",
                        )
                        .with_failure_witness(true),
                        Some("ignored") => {
                            Receipt::new(Outcome::Failed, "Matching Cargo test was ignored")
                        }
                        _ => match run_cargo_once(
                            root,
                            target,
                            &BTreeMap::from([(name, id)]),
                            jobs,
                            timeout,
                        ) {
                            Ok(mut retry) => retry.remove(id).expect("single Cargo receipt"),
                            Err(error) => error.receipt(),
                        },
                    };
                    (id.to_owned(), receipt)
                })
                .collect()
        }
    }
}

fn cargo_process(root: &Path) -> Command {
    let rustup = Path::new("/opt/homebrew/opt/rustup/bin/cargo");
    let mut command = Command::new(if cfg!(target_os = "macos") && rustup.is_file() {
        rustup
    } else {
        Path::new("cargo")
    });
    command.current_dir(root);
    command
}

fn cargo_command(root: &Path, target: CargoTarget<'_>, jobs: usize) -> Command {
    let mut command = cargo_process(root);
    command
        .env("CARGO_TARGET_DIR", root.join("target/parity"))
        .args(target.args(&jobs.min(6).to_string()))
        .args(["--color", "never"])
        .stderr(Stdio::piped())
        .env_remove("RUST_TEST_NOCAPTURE");
    #[cfg(test)]
    if root.join(".parity-test-cargo-fixture").is_file() {
        command.env("CARGO_BUILD_BUILD_DIR", root.join("target/parity"));
    }
    command
}

const CARGO_TEST_ARGS: &[&str] = &[
    "--",
    "--exact",
    "--format",
    "pretty",
    "--color",
    "never",
    "--test-threads",
    "1",
];

fn run_cargo_once(
    root: &Path,
    target: CargoTarget<'_>,
    tests: &BTreeMap<&str, &str>,
    jobs: usize,
    timeout: Duration,
) -> std::result::Result<BTreeMap<String, Receipt>, CaptureError> {
    let mut command = cargo_command(root, target, jobs);
    command.args(CARGO_TEST_ARGS).args(tests.keys());
    let Witness {
        status,
        stdout,
        stderr,
    } = capture(&mut command, timeout)?;
    let results = cargo_results(
        &String::from_utf8_lossy(&stdout),
        &String::from_utf8_lossy(&stderr),
        status,
        tests,
    )
    .ok_or_else(|| {
        if status.success() {
            Receipt::new(
                Outcome::Failed,
                "Could not read complete Cargo test results",
            )
        } else {
            Receipt::exited(status)
        }
    })?;
    Ok(tests
        .iter()
        .map(|(name, id)| {
            let receipt = match results.get(name).copied() {
                Some("ok") => Receipt::new(Outcome::Passed, "Test ran and passed"),
                Some("failed") => Receipt::exited(status).with_failure_witness(true),
                Some("ignored") => Receipt::new(Outcome::Failed, "Matching Cargo test was ignored"),
                _ => Receipt::new(Outcome::Failed, "No matching test reported a pass"),
            };
            (id.to_string(), receipt)
        })
        .collect())
}

struct GuiScratch {
    path: PathBuf,
    keep: bool,
}

impl GuiScratch {
    fn new(purpose: &str) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = std::env::temp_dir()
            .canonicalize()
            .context("resolve GUI proof temporary directory")?;
        loop {
            let seq = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                "plastic-parity-{purpose}-{}-{seq}",
                std::process::id()
            ));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self { path, keep: false }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error).context("create GUI proof temporary directory"),
            }
        }
    }
}

impl Drop for GuiScratch {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn freeze_gui_binaries(root: &Path) -> Result<GuiScratch> {
    let scratch = GuiScratch::new("binaries")?;
    for name in GUI_BINARIES {
        match root.join(name).symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            metadata => metadata.with_context(|| format!("inspect {name}"))?,
        };
        let source = repository_file(root, name).with_context(|| format!("resolve {name}"))?;
        let (_, binary) = name.rsplit_once('/').expect("release binary name");
        fs::copy(source, scratch.path.join(binary)).with_context(|| format!("freeze {name}"))?;
    }
    Ok(scratch)
}

fn check_preview_build(root: &Path, frozen: Option<&Path>) -> Result<String> {
    let binary = match frozen {
        Some(dir) => repository_file(dir, "plastic-preview"),
        None => repository_file(root, PREVIEW_BINARY),
    }
    .context("missing release build: target/release/plastic-preview")?;
    let current = editor_build_inputs::fingerprint(root).context("hash GUI editor build inputs")?;
    let stamp = capture(
        Command::new(binary)
            .current_dir(root)
            .args(["--proof-build-fingerprint", "--no-activate"])
            .env_remove("PLASTIC_PROOF_INPUT_FD")
            .env_remove("PLASTIC_PROOF_STDIN_LEASE")
            .stderr(Stdio::null()),
        Duration::from_secs(10),
    )
    .map_err(|error| {
        anyhow::anyhow!(
            "read GUI editor build fingerprint: {}",
            error.receipt().detail
        )
    })?;
    ensure!(
        stamp.status.success(),
        "GUI editor has no build fingerprint; rebuild plastic-preview"
    );
    ensure!(
        std::str::from_utf8(&stamp.stdout)?.trim() == current,
        "GUI editor source hash changed; rebuild plastic-preview"
    );
    Ok(current)
}

fn run_verifier(
    root: &Path,
    frozen: Option<&Path>,
    id: &str,
    cmd: Option<&str>,
    timeout: Duration,
    critical_gui: bool,
) -> Receipt {
    let perform = || -> Result<Receipt> {
        let (runner, spec) = id
            .split_once(':')
            .context("missing verifier runner prefix")?;
        let mut command;
        match runner {
            "node" => {
                let (path, name) = spec
                    .split_once("::")
                    .context("missing exact Node test name")?;
                ensure!(
                    !name.trim().is_empty() && !name.contains(['\r', '\n']),
                    "invalid Node test name"
                );
                let file = repository_file(root, path)?;
                let helper = "parity/tools/node-verifier.mjs";
                let script = repository_file(root, helper)?;
                let args = [helper, path, name];
                check_cmd(cmd, "node", &args)?;
                command = Command::new("node");
                command.current_dir(root).arg(script).arg(file).arg(name);
                command.stderr(Stdio::null());
                let _browser_scratch = if matches!(
                    receipt_inputs::Profile::for_id(id),
                    Some(receipt_inputs::Profile::CodeRender(_))
                ) {
                    let chrome = plastic_media::code::chrome_path();
                    command.env("PLASTIC_CHROME", &chrome);
                    Some(plastic_media::code::BrowserScratch::for_command(
                        &mut command,
                    )?)
                } else {
                    None
                };
                if let Some(binary) = frozen
                    .map(|dir| dir.join("plastic"))
                    .filter(|path| path.is_file())
                {
                    let selector = match path {
                        "tools/library-proof/workflows.test.mjs"
                        | "tools/library-proof/crop.test.mjs" => Some("PLASTIC_LIBRARY_PROOF_BIN"),
                        "tools/code-render/docs.test.mjs" => Some("PLASTIC_BIN"),
                        _ => None,
                    };
                    if let Some(selector) = selector
                        && std::env::var_os(selector).is_none()
                    {
                        command.env(selector, binary);
                    }
                }
                Ok(checked_output(
                    &mut command,
                    timeout,
                    |stdout| stdout.lines().any(|line| line == "Exact Node test passed"),
                    |stdout, status| {
                        status.success()
                            && stdout.lines().any(|line| line == "Exact Node test failed")
                    },
                ))
            }
            "gui" | "gui-proof" => {
                ensure!(
                    !spec.trim().is_empty()
                        && !spec.starts_with('-')
                        && !spec.contains(['\r', '\n']),
                    "invalid GUI-proof step"
                );
                let script = repository_file(root, "tools/gui-proof/run.py")?;
                // The legacy script treats argv[1] as an output path and runs
                // the entire GUI proof. Do not probe it with --help or --only.
                let source = fs::read_to_string(&script)?;
                ensure!(
                    source.lines().any(|line| {
                        let line = line.trim_start();
                        !line.starts_with('#')
                            && line.split_once(".add_argument(").is_some_and(|(_, args)| {
                                args.starts_with("\"--only\"") || args.starts_with("'--only'")
                            })
                    }),
                    "GUI proof does not declare --only"
                );
                let args = gui_args(spec);
                check_cmd(cmd, "python3", &args)?;
                let frozen = frozen.context("GUI proof needs frozen release binaries")?;
                check_preview_build(root, Some(frozen))?;
                let mut scratch = GuiScratch::new("gui")?;
                let output = scratch.path.join("proof");
                fs::create_dir(&output).context("create GUI proof output directory")?;
                command = Command::new("python3");
                command
                    .current_dir(root)
                    .args(args)
                    .arg(&output)
                    .env("PLASTIC_HOME", root)
                    .env("PLASTIC_PROOF_BIN_DIR", frozen)
                    .env("TMPDIR", &scratch.path)
                    .env("PYTHONPYCACHEPREFIX", scratch.path.join("pycache"))
                    .env("PYTHONDONTWRITEBYTECODE", "1")
                    .stderr(fs::File::create(scratch.path.join("runner.stderr.log"))?);
                if critical_gui {
                    command.env("PLASTIC_GUI_MIN_IDLE_SECONDS", CRITICAL_GUI_IDLE_SECONDS);
                }
                let pass = format!("PASS {spec}: ");
                let fail = format!("FAIL {spec}: ");
                // A GUI editor has its own group. When capture kills the runner's
                // group, the runner's lease pipe closes and the editor kills its group.
                let receipt = checked_output(
                    &mut command,
                    timeout,
                    |stdout| stdout.lines().any(|line| line.starts_with(&pass)),
                    |stdout, status| {
                        status.code() == Some(1)
                            && stdout.lines().any(|line| line.starts_with(&fail))
                    },
                );
                if receipt.outcome == Outcome::Failed {
                    scratch.keep = true;
                    eprintln!("Kept GUI proof output: {}", output.display());
                }
                Ok(receipt)
            }
            _ => bail!("unknown verifier runner {runner}"),
        }
    };
    perform().unwrap_or_else(Receipt::not_runnable)
}

fn check_cmd(cmd: Option<&str>, executable: &str, args: &[&str]) -> Result<()> {
    if let Some(cmd) = cmd {
        ensure!(
            cmd == format!("{executable} {}", args.join(" ")),
            "cmd must match the command derived from the verifier id"
        );
    }
    Ok(())
}

fn gui_args(step: &str) -> [&str; 3] {
    ["tools/gui-proof/run.py", "--only", step]
}

fn gui_step(id: &str) -> Option<&str> {
    let (prefix, step) = id.split_once(':')?;
    (VerifierKind::from_prefix(prefix) == Some(VerifierKind::Gui)).then_some(step)
}

fn critical_gui_is_idle(root: &Path) -> bool {
    // Invoke the harness's guard without starting the proof or writing bytecode.
    capture(
        Command::new("python3")
            .current_dir(root)
            .args([
                "-IB",
                "-c",
                "import os, sys; sys.path.insert(0, 'tools/gui-proof'); from run import require_hid_idle; require_hid_idle(os.environ)",
            ])
            .env("PLASTIC_GUI_MIN_IDLE_SECONDS", CRITICAL_GUI_IDLE_SECONDS)
            .stderr(Stdio::null()),
        Duration::from_secs(10),
    )
    .is_ok_and(|sample| sample.status.success())
}

fn uses_real_gui_fixture(step: &str) -> bool {
    matches!(
        step,
        "fit-overview"
            | "drawer-library-frame"
            | "drawer-inspector-frame"
            | "drawer-chat-frame"
            | "waveforms-drawn"
            | "track-header-targets"
    )
}

fn real_gui_project(root: &Path) -> PathBuf {
    std::env::var_os("PLASTIC_BENCH_PROJECT").map_or_else(
        || root.join(".local/work/mah4.plastic"),
        |path| root.join(path),
    )
}

const GUI_NOW_REFERENCE: &str = "reference-now.png";

fn gui_now_reference(root: &Path) -> PathBuf {
    let references = root.join(".local/ui-ref");
    let neutral = references.join(GUI_NOW_REFERENCE);
    if neutral.is_file() {
        return neutral;
    }
    let legacy = references.join(LEGACY_GUI_REFERENCE);
    if legacy.is_file() { legacy } else { neutral }
}

fn hash_gui_fixture(
    root: &Path,
    project: &Path,
    sink: &mut impl io::Write,
    mut diagnostics: Option<&mut InputDigests>,
) -> Result<()> {
    fn copied_files(dir: &Path, files: &mut BTreeSet<PathBuf>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if matches!(entry.file_name().to_str(), Some(".plastic" | ".revs")) {
                continue;
            }
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                copied_files(&path, files)?;
            } else {
                ensure!(
                    path.is_file(),
                    "GUI fixture is not a regular file: {}",
                    path.display()
                );
                files.insert(path);
            }
        }
        Ok(())
    }
    let manifest = project.join("project.json");
    let mut files = BTreeSet::from([manifest.clone()]);
    if project.is_dir() {
        copied_files(project, &mut files)?;
    }
    files.extend(
        [
            "plastic-18-default.png",
            "plastic-18-small.png",
            "plastic-600-default.png",
            "plastic-600-small.png",
        ]
        .map(|name| root.join(".local/ui-ref").join(name)),
    );
    files.insert(gui_now_reference(root));
    if let Ok(payload) = read_json(&manifest)
        && let Some(media) = payload["project"]["media"].as_object()
    {
        files.extend(media.values().filter_map(|asset| {
            asset["path"]
                .as_str()
                .filter(|path| !path.is_empty())
                .map(|path| project.join(path))
        }));
    }
    for path in files {
        let label = path.strip_prefix(root).unwrap_or(&path);
        write_input(sink, diagnostics.as_deref_mut(), label, |sink| {
            if path.is_file() {
                // A local video fixture can be GB in size.
                let digest = Command::new("git")
                    .current_dir(root)
                    .args(["hash-object", "--no-filters", "--"])
                    .arg(&path)
                    .output()
                    .with_context(|| format!("hash GUI input {}", path.display()))?;
                ensure!(digest.status.success(), "hash GUI input {}", path.display());
                sink.write_all(&[1])?;
                sink.write_all(&digest.stdout)?;
            } else {
                sink.write_all(&[0])?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

type InputDigests = BTreeMap<PathBuf, [u8; 32]>;

struct ProofSnapshot {
    hash: String,
    diagnostics: Option<InputDigests>,
}

impl ProofSnapshot {
    fn report_changes(&self, after: &Self, frozen: Option<&Path>) {
        let (Some(before), Some(after)) = (&self.diagnostics, &after.diagnostics) else {
            return;
        };
        for path in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
            let change = match (before.get(path), after.get(path)) {
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                (Some(a), Some(b)) if a != b => "changed",
                _ => continue,
            };
            if let Some(dir) = frozen
                && GUI_BINARIES.map(Path::new).contains(&path.as_path())
            {
                let copy = dir.join(path.file_name().expect("release binary name"));
                eprintln!(
                    "Parity proof input {change}: {} (frozen copy: {})",
                    path.display(),
                    copy.display()
                );
            } else {
                eprintln!("Parity proof input {change}: {}", path.display());
            }
        }
    }
}

fn proof_fingerprint(
    root: &Path,
    specs: &Specs<'_>,
    mode: ReportMode,
    frozen: Option<&Path>,
    debug: bool,
) -> Result<Option<ProofSnapshot>> {
    if !root.join(".git").exists() {
        return Ok(None);
    }
    // Hash working-tree bytes so edits count before commit. Limit the paths to
    // proof inputs so publishing the status file or SVG does not invalidate the report.
    let files = proof_files(
        root,
        &[
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            ".cargo",
            "assets",
            "crates",
            "parity/contracts",
            "parity/obligations",
            "parity/tools",
            "recipes",
            "skills",
            "tools",
        ],
    )?;
    let mut paths = proof_paths(&files);
    paths.insert(Path::new("parity/schema.json"));
    if mode == ReportMode::Critical {
        paths.insert(Path::new(WORKFLOW_CRITICAL_PATH));
    }
    let mut real_gui_fixture = false;
    for id in specs.keys() {
        if let Some((runner, spec)) = id.split_once(':') {
            match runner {
                "node" => {
                    paths.insert(Path::new("parity/tools/node-verifier.mjs"));
                    if let Some((path, _)) = spec.split_once("::")
                        && !path.is_empty()
                        && path.bytes().next() != Some(b'-')
                        && Path::new(path)
                            .components()
                            .all(|c| matches!(c, Component::Normal(_)))
                    {
                        paths.insert(Path::new(path));
                    }
                    if receipt_inputs::uses_node_cli(id) {
                        paths.insert(Path::new(CLI_BINARY));
                    }
                }
                "gui" | "gui-proof" => {
                    paths.insert(Path::new("tools/gui-proof/run.py"));
                    paths.insert(Path::new(CLI_BINARY));
                    paths.insert(Path::new(PREVIEW_BINARY));
                    real_gui_fixture |= uses_real_gui_fixture(spec);
                }
                _ => {}
            }
        }
    }
    let mut diagnostics = debug.then(InputDigests::new);
    let hash = fingerprint_inputs(
        root,
        paths,
        frozen,
        diagnostics.as_mut(),
        |sink, diagnostics| {
            // Fast mode checks GUI fixtures through the carried receipt.
            if mode != ReportMode::Fast && real_gui_fixture {
                hash_gui_fixture(root, &real_gui_project(root), sink, diagnostics)?;
            }
            Ok(())
        },
    )?;
    Ok(Some(ProofSnapshot { hash, diagnostics }))
}

fn proof_files(root: &Path, scopes: &[&str]) -> Result<Vec<u8>> {
    let files = Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .args(scopes)
        .output()
        .context("list proof inputs with git")?;
    ensure!(
        files.status.success(),
        "list proof inputs: {}",
        String::from_utf8_lossy(&files.stderr).trim()
    );
    Ok(files.stdout)
}

fn proof_paths(files: &[u8]) -> BTreeSet<&Path> {
    files
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| Path::new(std::ffi::OsStr::from_bytes(path)))
        .collect()
}

fn fingerprint<'a>(
    root: &Path,
    paths: impl IntoIterator<Item = &'a Path>,
    extra: impl FnOnce(&mut std::process::ChildStdin) -> Result<()>,
) -> Result<String> {
    fingerprint_inputs(root, paths, None, None, |sink, _| extra(sink))
}

struct DigestingSink<'a> {
    sink: &'a mut dyn io::Write,
    digest: Sha256,
}

impl io::Write for DigestingSink<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.sink.write_all(bytes)?;
        self.digest.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.sink.flush()
    }
}

fn write_input(
    sink: &mut impl io::Write,
    diagnostics: Option<&mut InputDigests>,
    label: &Path,
    write: impl FnOnce(&mut dyn io::Write) -> Result<()>,
) -> Result<()> {
    let name = label.as_os_str().as_bytes();
    sink.write_all(&(name.len() as u64).to_le_bytes())?;
    sink.write_all(name)?;
    if let Some(diagnostics) = diagnostics {
        let mut writer = DigestingSink {
            sink,
            digest: Sha256::new(),
        };
        write(&mut writer)?;
        diagnostics.insert(label.to_owned(), writer.digest.finalize().into());
    } else {
        write(sink)?;
    }
    Ok(())
}

fn fingerprint_inputs<'a>(
    root: &Path,
    paths: impl IntoIterator<Item = &'a Path>,
    frozen: Option<&Path>,
    mut diagnostics: Option<&mut InputDigests>,
    extra: impl FnOnce(&mut std::process::ChildStdin, Option<&mut InputDigests>) -> Result<()>,
) -> Result<String> {
    let mut hash = Command::new("git")
        .current_dir(root)
        .args(["hash-object", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start proof fingerprint")?;
    let write = (|| -> Result<()> {
        let mut sink = hash.stdin.take().context("open proof fingerprint input")?;
        for relative in paths {
            let (base, name) = match frozen {
                Some(dir) if GUI_BINARIES.map(Path::new).contains(&relative) => (
                    dir,
                    Path::new(relative.file_name().expect("release binary name")),
                ),
                _ => (root, relative),
            };
            write_input(&mut sink, diagnostics.as_deref_mut(), relative, |sink| {
                write_file_input(base, name, sink)
            })?;
        }
        extra(&mut sink, diagnostics)
    })();
    let output = hash
        .wait_with_output()
        .context("finish proof fingerprint")?;
    write.context("hash proof inputs")?;
    ensure!(
        output.status.success(),
        "hash proof inputs: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn write_file_input(root: &Path, relative: &Path, sink: &mut dyn io::Write) -> Result<()> {
    let path = root.join(relative);
    let target = match path.canonicalize() {
        Ok(target) if target.starts_with(root) => target,
        Ok(_) => bail!("proof input resolves outside its scope: {}", path.display()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(sink.write_all(&[0])?);
        }
        Err(error) => return Err(error).with_context(|| format!("resolve {}", path.display())),
    };
    let metadata = fs::metadata(&target).with_context(|| format!("read {}", path.display()))?;
    if !metadata.is_file() {
        return Ok(sink.write_all(&[0])?);
    }
    sink.write_all(&[1])?;
    sink.write_all(&(metadata.permissions().mode() & 0o111).to_le_bytes())?;
    sink.write_all(&metadata.len().to_le_bytes())?;
    let mut file = fs::File::open(&target).with_context(|| format!("open {}", path.display()))?;
    let copied = io::copy(&mut file, sink)?;
    ensure!(
        copied == metadata.len(),
        "proof input changed: {}",
        path.display()
    );
    Ok(())
}

fn status_counts(items: &[Item]) -> (Counts, BTreeMap<String, Counts>) {
    let mut counts = Counts::default();
    let mut areas: BTreeMap<String, Counts> = BTreeMap::new();
    for item in items {
        counts.add(item.effective_status);
        areas
            .entry(item.obligation.area.clone())
            .or_default()
            .add(item.effective_status);
    }
    (counts, areas)
}

enum Job<'a> {
    Cargo(CargoTarget<'a>, BTreeMap<&'a str, &'a str>),
    Single {
        id: &'a str,
        cmd: Option<&'a str>,
        kind: VerifierKind,
        critical_gui: bool,
    },
}

impl Job<'_> {
    fn is_gui(&self) -> bool {
        matches!(
            self,
            Self::Single {
                kind: VerifierKind::Gui,
                ..
            }
        )
    }

    fn defer_gui(self) -> BTreeMap<String, Receipt> {
        let Self::Single { id, .. } = self else {
            unreachable!("only GUI jobs can defer");
        };
        BTreeMap::from([(
            id.to_owned(),
            Receipt::new(
                Outcome::Skipped,
                "GUI proof requires 600 seconds of HID idle time",
            ),
        )])
    }

    fn run(
        self,
        root: &Path,
        frozen: Option<&Path>,
        jobs: usize,
        timeout: Duration,
    ) -> BTreeMap<String, Receipt> {
        match self {
            Self::Cargo(target, tests) => run_cargo(root, target, &tests, jobs, timeout),
            Self::Single {
                id,
                cmd,
                critical_gui,
                ..
            } => BTreeMap::from([(
                id.to_owned(),
                run_verifier(root, frozen, id, cmd, timeout, critical_gui),
            )]),
        }
    }
}

fn run_jobs(
    root: &Path,
    frozen: Option<&Path>,
    options: VerifierOptions<'_>,
    mut pending: Vec<Job<'_>>,
    timeout: Duration,
) -> BTreeMap<String, Receipt> {
    // GUI steps are long, but only two can share the desktop at once.
    pending.sort_by_key(|job| !job.is_gui());
    let jobs = options.jobs();
    let auto = options.mode == RunMode::Critical(GuiMode::Auto);
    // Give auto one GUI slot so the next step observes activity during its predecessor.
    let gui_slots = if auto { 1 } else { GUI_JOBS };
    let carry_rest = AtomicBool::new(false);
    let workers = jobs.min(pending.len());
    let state = Mutex::new((VecDeque::from(pending), 0));
    let changed = Condvar::new();
    std::thread::scope(|scope| {
        let handles = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut receipts = BTreeMap::new();
                    loop {
                        let job = {
                            let mut state = changed
                                .wait_while(state.lock().unwrap(), |(queue, gui)| {
                                    !queue.is_empty()
                                        && *gui == gui_slots
                                        && queue.iter().all(Job::is_gui)
                                })
                                .unwrap();
                            let (queue, gui) = &mut *state;
                            let Some(index) = queue
                                .iter()
                                .position(|job| !job.is_gui() || *gui < gui_slots)
                            else {
                                return receipts;
                            };
                            let job = queue.remove(index).unwrap();
                            *gui += usize::from(job.is_gui());
                            job
                        };
                        let is_gui = job.is_gui();
                        if is_gui
                            && auto
                            && (carry_rest.load(Ordering::Relaxed) || !critical_gui_is_idle(root))
                        {
                            carry_rest.store(true, Ordering::Relaxed);
                            receipts.extend(job.defer_gui());
                        } else {
                            receipts.extend(job.run(root, frozen, jobs, timeout));
                        }
                        if is_gui {
                            state.lock().unwrap().1 -= 1;
                            changed.notify_all();
                        }
                    }
                })
            })
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap())
            .collect()
    })
}

fn run_verifiers(
    root: &Path,
    frozen: Option<&Path>,
    specs: &Specs<'_>,
    options: VerifierOptions<'_>,
    timeout: Duration,
) -> BTreeMap<String, Receipt> {
    let mut receipts = BTreeMap::new();
    let mut cargo = BTreeMap::<_, BTreeMap<_, _>>::new();
    let mut pending = Vec::new();
    for (&id, commands) in specs {
        let mut prepare = || -> Result<_> {
            let (prefix, spec) = id
                .split_once(':')
                .context("missing verifier runner prefix")?;
            let kind = VerifierKind::from_prefix(prefix)
                .with_context(|| format!("unknown verifier runner {prefix}"))?;
            if kind == VerifierKind::Gui && options.mode == RunMode::Fast {
                return Ok(None);
            }
            if options.skip_kinds.contains(&kind) {
                return Ok(Some(Receipt::new(
                    Outcome::Skipped,
                    "Verifier kind skipped by request",
                )));
            }
            ensure!(commands.len() <= 1, "Conflicting command declarations");
            let cmd = commands.first().copied();
            if kind == VerifierKind::Cargo {
                let (target, name) = CargoTarget::parse(spec, cmd)?;
                cargo.entry(target).or_default().insert(name, id);
            } else {
                pending.push(Job::Single {
                    id,
                    cmd,
                    kind,
                    critical_gui: matches!(options.mode, RunMode::Critical(_)),
                });
            }
            Ok(None)
        };
        match prepare() {
            Ok(None) => (),
            Ok(Some(receipt)) => {
                receipts.insert(id.to_owned(), receipt);
            }
            Err(error) => {
                receipts.insert(id.to_owned(), Receipt::not_runnable(error));
            }
        }
    }
    // Bound how many exact tests share a subprocess deadline and receipt.
    // An explicit budget is for one verifier, not an expanded batch deadline.
    let batch_size = if std::env::var_os(VERIFIER_TIMEOUT_ENV).is_some() {
        1
    } else {
        CARGO_BATCH_SIZE
    };
    for (target, tests) in cargo {
        let mut tests = tests.into_iter();
        loop {
            let batch: BTreeMap<_, _> = tests.by_ref().take(batch_size).collect();
            if batch.is_empty() {
                break;
            }
            pending.push(Job::Cargo(target, batch));
        }
    }
    receipts.extend(run_jobs(root, frozen, options, pending, timeout));
    receipts
}

fn verifier_specs(all: &[Obligation], matches: impl Fn(&Obligation) -> bool) -> Specs<'_> {
    let needed = all
        .iter()
        .filter(|item| matches(item) && !item.status.decided())
        .flat_map(|item| item.verifiers.iter().map(|verifier| verifier.id.as_str()))
        .collect::<BTreeSet<_>>();
    let mut specs = Specs::new();
    for item in all {
        if item.status.decided() {
            continue;
        }
        for verifier in item
            .verifiers
            .iter()
            .filter(|v| needed.contains(v.id.as_str()))
        {
            let declarations = specs.entry(&verifier.id).or_default();
            if let Some(cmd) = &verifier.cmd {
                declarations.insert(cmd.as_str());
            }
        }
    }
    specs
}

struct VerifierInputs {
    non_gui: receipt_inputs::Inputs,
    gui: Option<gui_receipts::Fingerprints>,
}

impl VerifierInputs {
    fn capture(root: &Path, specs: &Specs<'_>, frozen: Option<&Path>) -> Self {
        Self {
            non_gui: receipt_inputs::Inputs::capture(root, specs, frozen),
            gui: gui_receipts::Fingerprints::capture(
                root,
                frozen,
                specs.keys().copied().filter(|id| gui_step(id).is_some()),
                None,
            )
            .ok(),
        }
    }

    fn get(&self, id: &str) -> Option<&str> {
        if gui_step(id).is_some() {
            self.gui.as_ref().and_then(|gui| gui.get(id))
        } else {
            self.non_gui.get(id)
        }
    }
}

fn changed_verifiers<'a>(
    before: &VerifierInputs,
    after: &VerifierInputs,
    old_ledger: &[Obligation],
    new_ledger: &[Obligation],
    ids: impl Iterator<Item = &'a str>,
) -> BTreeSet<&'a str> {
    ids.filter(|&id| {
        before.get(id) != after.get(id)
            || (old_ledger != new_ledger
                && !gui_receipts::obligation_bindings(old_ledger, id)
                    .eq(gui_receipts::obligation_bindings(new_ledger, id)))
    })
    .collect()
}

fn selected_specs<'a>(specs: &Specs<'a>, ids: &BTreeSet<&str>) -> Specs<'a> {
    specs
        .iter()
        .filter(|(id, _)| ids.contains(**id))
        .map(|(&id, commands)| (id, commands.clone()))
        .collect()
}

fn evaluate(
    root: &Path,
    area: Option<&str>,
    id: Option<&str>,
    options: VerifierOptions<'_>,
    timeout: Duration,
) -> Result<(Report, Option<gui_receipts::Capture>)> {
    let mode = options.mode.report_mode();
    let all = load(root)?;
    let critical = if mode == ReportMode::Critical {
        Some(
            workflow_critical_ids(root, &all)?
                .context("--critical needs parity/workflow-critical.json")?,
        )
    } else {
        None
    };
    let matches = |item: &Obligation| {
        area.is_none_or(|area| area == item.area)
            && id.is_none_or(|id| id == item.id)
            && critical.as_ref().is_none_or(|ids| ids.contains(&item.id))
    };
    ensure!(
        all.iter().any(matches),
        if critical.is_some() {
            "workflow-critical.json lists no obligations"
        } else {
            "no obligations match the supplied filters"
        }
    );
    let unfiltered = area.is_none() && id.is_none();
    let specs = verifier_specs(&all, matches);
    if critical.is_some() {
        ensure!(
            !specs.is_empty(),
            "no workflow-critical verifiers are configured"
        );
    }
    let has_gui = specs.keys().any(|id| gui_step(id).is_some());
    let gui_idle = has_gui
        && !options.skip_kinds.contains(&VerifierKind::Gui)
        && matches!(
            options.mode,
            RunMode::Critical(GuiMode::Auto | GuiMode::Fresh)
        )
        && critical_gui_is_idle(root);
    let fresh_specs = specs
        .iter()
        .filter(|(id, _)| critical.is_none() || gui_idle || gui_step(id).is_none())
        .map(|(&id, commands)| (id, commands.clone()))
        .collect::<Specs<'_>>();
    let full_capture = unfiltered && mode.is_full() && options.skip_kinds.is_empty();
    let cache = mode == ReportMode::Incremental
        || full_capture
        || (mode == ReportMode::Fast && specs.keys().any(|id| gui_step(id).is_none()))
        || (mode == ReportMode::Full && root.join(gui_receipts::DIRECTORY).is_dir());
    let mut capture = if cache && !specs.is_empty() {
        match gui_receipts::Capture::start(root, full_capture) {
            Ok(capture) => Some(capture),
            Err(error) => {
                eprintln!("Parity: receipt store is not writable: {error:#}");
                None
            }
        }
    } else {
        None
    };
    let freeze = (mode != ReportMode::Fast
        && has_gui
        && (critical.is_none() || gui_idle)
        && !options.skip_kinds.contains(&VerifierKind::Gui))
        || specs.keys().any(|id| receipt_inputs::uses_node_cli(id));
    let binaries = if freeze {
        match freeze_gui_binaries(root) {
            Ok(binaries) => Some(binaries),
            Err(error) => {
                eprintln!("Parity: could not freeze release binaries: {error:#}");
                None
            }
        }
    } else {
        None
    };
    let frozen = binaries.as_ref().map(|dir| dir.path.as_path());
    let debug = std::env::var_os("PLASTIC_PARITY_DEBUG_INPUTS").is_some();
    // This broad snapshot guards re-publication of old reports only.
    let proof = (unfiltered && matches!(mode, ReportMode::Full | ReportMode::Fast))
        .then(|| {
            proof_fingerprint(root, &fresh_specs, mode, frozen, debug)
                .ok()
                .flatten()
        })
        .flatten();
    if critical.is_some() {
        ensure!(
            critical == workflow_critical_ids(root, &all)?,
            "workflow-critical IDs changed during parity; run parity again"
        );
    }
    let keyed = fresh_specs
        .iter()
        .filter(|&(&id, _)| {
            id.split_once(':')
                .and_then(|(kind, _)| VerifierKind::from_prefix(kind))
                .is_none_or(|kind| !options.skip_kinds.contains(&kind))
        })
        .map(|(&id, commands)| (id, commands.clone()))
        .collect::<Specs<'_>>();
    let (mut verifiers, fast_gui_keys) = if mode == ReportMode::Fast {
        gui_receipts::carry_gui_with_keys(root, &all, &specs)
    } else {
        (BTreeMap::new(), BTreeMap::new())
    };
    let mut before = VerifierInputs::capture(root, &keyed, frozen);
    if mode == ReportMode::Fast {
        // Compare against the actual carried binding, not a second observation
        // that may already see a newer version of the GUI inputs.
        if let Some(gui) = &mut before.gui {
            gui.replace_keys(&fast_gui_keys);
        }
    }
    if matches!(mode, ReportMode::Incremental | ReportMode::Fast)
        && let Some(capture) = &capture
    {
        verifiers.extend(capture.select(&all, &keyed, |id| {
            if mode == ReportMode::Fast && gui_step(id).is_some() {
                None
            } else {
                before.get(id)
            }
        }));
    }
    let pending = fresh_specs
        .iter()
        .filter(|(id, _)| !verifiers.contains_key(**id))
        .map(|(&id, commands)| (id, commands.clone()))
        .collect::<Specs<'_>>();
    let attempted = pending
        .iter()
        .filter(|(id, _)| keyed.contains_key(**id))
        .map(|(&id, commands)| (id, commands.clone()))
        .collect();
    if let Some(capture) = &mut capture {
        capture.invalidate(root, &attempted)?;
    }
    let mut fresh = run_verifiers(root, frozen, &pending, options, timeout);
    let proof = proof.filter(|before| {
        if let Ok(Some(after)) = proof_fingerprint(root, &fresh_specs, mode, frozen, debug) {
            if before.hash == after.hash {
                return true;
            }
            before.report_changes(&after, frozen);
        }
        false
    });
    let observed = load(root)?;
    let observed_specs = verifier_specs(&observed, matches);
    let eligible = |id: &str| {
        id.split_once(':')
            .and_then(|(kind, _)| VerifierKind::from_prefix(kind))
            .is_none_or(|kind| !options.skip_kinds.contains(&kind))
            && (gui_step(id).is_none()
                || (mode != ReportMode::Fast && (critical.is_none() || gui_idle)))
    };
    let observed_keys = observed_specs
        .iter()
        .filter(|(id, _)| eligible(id) || fast_gui_keys.contains_key(**id))
        .map(|(&id, commands)| (id, commands.clone()))
        .collect();
    let after = VerifierInputs::capture(root, &observed_keys, frozen);
    let changed = changed_verifiers(
        &before,
        &after,
        &all,
        &observed,
        specs.keys().chain(observed_specs.keys()).copied(),
    );
    let mut retry = selected_specs(&observed_specs, &changed);
    retry.retain(|id, _| eligible(id));
    if let Some(capture) = &mut capture {
        capture.invalidate(root, &selected_specs(&specs, &changed))?;
    }
    let mut attempted = attempted;
    // A second change is reported as partial. Do not chase a moving checkout.
    let retry_binaries = (!retry.is_empty()
        && frozen.is_some()
        && retry
            .keys()
            .any(|id| gui_step(id).is_some() || receipt_inputs::uses_node_cli(id)))
    .then(|| freeze_gui_binaries(root).ok())
    .flatten();
    let retry_frozen = retry_binaries
        .as_ref()
        .map_or(frozen, |dir| Some(dir.path.as_path()));
    let retry_inputs = retry_binaries
        .as_ref()
        .map(|_| VerifierInputs::capture(root, &retry, retry_frozen));
    let final_inputs = if retry.is_empty() {
        None
    } else {
        for &id in retry.keys() {
            verifiers.remove(id);
        }
        fresh.extend(run_verifiers(root, retry_frozen, &retry, options, timeout));
        attempted.extend(retry.clone());
        Some(VerifierInputs::capture(root, &observed_keys, retry_frozen))
    };
    let latest = load(root)?;
    let latest_specs = verifier_specs(&latest, matches);
    let final_keys = final_inputs.as_ref().unwrap_or(&after);
    let mut unstable = changed_verifiers(
        &after,
        final_keys,
        &observed,
        &latest,
        observed_specs
            .keys()
            .chain(latest_specs.keys())
            .copied()
            .filter(|id| !retry.contains_key(id)),
    );
    unstable.extend(changed_verifiers(
        retry_inputs.as_ref().unwrap_or(&after),
        final_keys,
        &observed,
        &latest,
        retry.keys().copied(),
    ));
    unstable.extend(changed.iter().copied().filter(|id| !retry.contains_key(id)));
    for (id, receipt) in fresh.iter_mut().chain(verifiers.iter_mut()) {
        if unstable.contains(id.as_str())
            || (receipt.outcome == Outcome::Passed
                && gui_step(id).is_some()
                && final_keys.get(id).is_none())
        {
            receipt.withhold();
        }
    }
    if let Some(capture) = &mut capture {
        capture.invalidate(root, &selected_specs(&observed_specs, &unstable))?;
        if full_capture || mode != ReportMode::Full {
            capture.prepare(
                &latest,
                &attempted,
                &fresh,
                |id| {
                    final_keys
                        .get(id)
                        .filter(|_| latest_specs.contains_key(id) && !unstable.contains(id))
                },
                final_keys.gui.as_ref(),
            );
        }
    }
    verifiers.extend(fresh);
    verifiers.retain(|id, _| latest_specs.contains_key(id.as_str()));
    for id in unstable.iter().filter(|id| latest_specs.contains_key(**id)) {
        verifiers
            .entry((*id).to_owned())
            .or_insert_with(|| {
                Receipt::new(Outcome::Skipped, "Ledger binding changed during parity")
            })
            .withhold();
    }
    if critical.is_some() {
        ensure!(
            critical == workflow_critical_ids(root, &all)?,
            "workflow-critical IDs changed during parity; run parity again"
        );
        let missing = specs
            .keys()
            .filter(|id| gui_step(id).is_none())
            .filter_map(|&id| match verifiers.get(id) {
                Some(receipt) if receipt.witnessed_fresh_result() => None,
                Some(receipt) => Some(format!("{id}: {}", receipt.detail)),
                None => Some(format!("{id}: no receipt")),
            })
            .collect::<Vec<_>>();
        ensure!(
            missing.is_empty(),
            "critical non-GUI verifiers did not run to a result:\n{}",
            missing.join("\n")
        );
        if matches!(
            options.mode,
            RunMode::Critical(GuiMode::Auto | GuiMode::Carry)
        ) {
            let deferred_gui = specs
                .iter()
                .filter(|(id, _)| {
                    gui_step(id).is_some()
                        && verifiers
                            .get(**id)
                            .is_none_or(|receipt| receipt.outcome == Outcome::Skipped)
                })
                .map(|(&id, commands)| (id, commands.clone()))
                .collect();
            verifiers.extend(gui_receipts::carry_gui(root, &all, &deferred_gui));
        }
        for &id in specs.keys().filter(|id| gui_step(id).is_some()) {
            let receipt = verifiers.entry(id.to_owned()).or_insert_with(|| {
                Receipt::new(
                    Outcome::StaleGui,
                    "GUI proof requires 600 seconds of HID idle time",
                )
            });
            if !receipt.witnessed_fresh_result()
                && !matches!(
                    (receipt.execution, receipt.outcome),
                    (Execution::Carried, Outcome::Passed) | (Execution::NotRun, Outcome::StaleGui)
                )
            {
                *receipt = Receipt::new(Outcome::StaleGui, std::mem::take(&mut receipt.detail));
            }
        }
    }
    let proof_fingerprint = proof
        .filter(|_| all == latest && changed.is_empty())
        .map(|proof| proof.hash);
    let verifier_inputs = verifiers
        .iter()
        .filter(|(id, receipt)| gui_step(id).is_none() && receipt.outcome == Outcome::Passed)
        .filter_map(|(id, _)| Some((id.clone(), final_keys.get(id)?.to_owned())))
        .collect();
    let items = latest
        .into_iter()
        .filter(matches)
        .map(|obligation| {
            let needs_reproof = critical.is_none() && needs_reproof(&obligation, &verifiers);
            Item {
                effective_status: reported_status(&obligation, &verifiers, needs_reproof),
                pending_gui: critical.is_some()
                    && obligation.verifiers.iter().any(|v| {
                        gui_step(&v.id).is_some()
                            && verifiers
                                .get(&v.id)
                                .is_none_or(|receipt| receipt.outcome == Outcome::StaleGui)
                    }),
                needs_reproof,
                obligation,
            }
        })
        .collect::<Vec<_>>();
    let (counts, areas) = status_counts(&items);
    let witnessed_failures = if mode == ReportMode::Critical {
        verifiers
            .iter()
            .filter(|(_, receipt)| receipt.failure_witnessed)
            .map(|(id, _)| id.clone())
            .collect()
    } else {
        BTreeSet::new()
    };
    Ok((
        Report {
            area_filter: area.map(str::to_owned),
            id_filter: id.map(str::to_owned),
            mode,
            proof_fingerprint,
            verifier_inputs,
            counts,
            areas,
            items,
            verifiers,
            witnessed_failures,
        },
        capture,
    ))
}

fn validate_cached_report(root: &Path, json: &Value) -> Result<Report> {
    ensure!(
        json.get("area_filter") == Some(&Value::Null)
            && json.get("id_filter") == Some(&Value::Null),
        "heatmap needs an unfiltered report"
    );
    let report =
        Report::deserialize(json).context("read complete parity report; run parity again")?;
    ensure!(
        report.mode != ReportMode::Critical,
        "--from-report needs a full-ledger report; critical-only reports cannot refresh published artifacts"
    );
    let ledger = load(root)?;
    let mut rows = report
        .items
        .iter()
        .map(|item| &item.obligation)
        .collect::<Vec<_>>();
    rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    ensure!(
        rows.into_iter().eq(&ledger),
        "report does not match the current ledger obligations; run parity again"
    );
    let expected_verifiers = ledger
        .iter()
        .filter(|item| !item.status.decided())
        .flat_map(|item| item.verifiers.iter().map(|verifier| verifier.id.as_str()))
        .collect::<BTreeSet<_>>();
    let (counts, areas) = status_counts(&report.items);
    ensure!(
        report.witnessed_failures.is_empty()
            && expected_verifiers
                .into_iter()
                .eq(report.verifiers.keys().map(String::as_str))
            && report.items.iter().all(|item| {
                !item.pending_gui
                    && item.needs_reproof == needs_reproof(&item.obligation, &report.verifiers)
                    && item.effective_status
                        == reported_status(&item.obligation, &report.verifiers, item.needs_reproof)
            })
            && report.counts == counts
            && report.areas == areas
            && report.verifiers.values().all(|receipt| {
                match receipt.execution {
                    Execution::Ran => {
                        receipt.carried_from.is_none()
                            && receipt.receipt_age_seconds == Some(0)
                            && !matches!(receipt.outcome, Outcome::Skipped | Outcome::StaleGui)
                    }
                    Execution::Carried => {
                        matches!(report.mode, ReportMode::Incremental | ReportMode::Fast)
                            && receipt.outcome == Outcome::Passed
                            && receipt.carried_from.is_some()
                            && receipt.receipt_age_seconds.is_some()
                    }
                    Execution::NotRun => {
                        receipt.carried_from.is_none()
                            && receipt.receipt_age_seconds.is_none()
                            && matches!(
                                receipt.outcome,
                                Outcome::Skipped | Outcome::StaleGui | Outcome::InputsChanged
                            )
                    }
                }
            }),
        "report has inconsistent receipts, statuses or counts; run parity again"
    );
    let specs = verifier_specs(&ledger, |_| true);
    if report.mode != ReportMode::Incremental {
        let expected = report
            .proof_fingerprint
            .as_deref()
            .context("report has no proof fingerprint; run parity again from a Git checkout")?;
        ensure!(
            proof_fingerprint(root, &specs, report.mode, None, false)?
                .is_some_and(|proof| proof.hash == expected),
            "report is stale: proof inputs changed or are unavailable; run parity again"
        );
    }
    let needs_gui_receipts =
        |id: &str, receipt: &Receipt| gui_step(id).is_some() && receipt.outcome == Outcome::Passed;
    if report
        .verifiers
        .iter()
        .any(|(id, receipt)| needs_gui_receipts(id, receipt))
    {
        let current = gui_receipts::carry_gui(root, &ledger, &specs);
        let label = if report.mode == ReportMode::Fast {
            "carried GUI receipts"
        } else {
            "full-run GUI receipts"
        };
        ensure!(
            report.verifiers.iter().all(|(id, receipt)| {
                if !needs_gui_receipts(id, receipt) {
                    return true;
                }
                current.get(id).is_some_and(|current| {
                    if receipt.execution == Execution::Carried {
                        return gui_receipts::same_receipt(current.clone(), receipt);
                    }
                    let mut fresh = current.clone();
                    fresh.execution = Execution::Ran;
                    fresh.receipt_age_seconds = Some(0);
                    fresh.carried_from.take().is_some() && fresh == *receipt
                })
            }),
            "report is stale: {label} changed or are unavailable; run parity again"
        );
    }
    let passed = specs
        .iter()
        .filter(|&(&id, _)| {
            gui_step(id).is_none() && report.verifiers[id].outcome == Outcome::Passed
        })
        .map(|(&id, commands)| (id, commands.clone()))
        .collect::<Specs<'_>>();
    let inputs = receipt_inputs::Inputs::capture(root, &passed, None);
    ensure!(
        gui_receipts::check_carried(root, &ledger, &passed, &report.verifiers, &inputs),
        "report is stale: carried verifier receipts changed or are unavailable; run parity again"
    );
    ensure!(
        report.verifier_inputs.len() == passed.len()
            && passed.keys().all(|id| {
                inputs.get(id).is_some_and(|key| {
                    report
                        .verifier_inputs
                        .get(*id)
                        .is_some_and(|expected| expected == key)
                })
            }),
        "report is stale: verifier inputs changed or are unavailable; run parity again"
    );
    Ok(report)
}

fn markdown(report: &Report) -> String {
    let mut out = String::from("# Plastic parity report\n\n");
    if report.mode == ReportMode::Critical {
        out.push_str("Scope: workflow-critical obligations only\n\n");
        let _ = writeln!(
            out,
            "{}\n",
            critical_summary(
                report.counts.verified,
                report.items.len(),
                report.pending_gui_count(),
            )
        );
    }
    if let Some(area) = &report.area_filter {
        let _ = writeln!(out, "Area filter: {area}\n");
    }
    if let Some(id) = &report.id_filter {
        let _ = writeln!(out, "ID filter: {id}\n");
    }
    out.push_str(
        "| Area | Open | Partial | Verified | Excluded | Deliberate |\n| --- | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for (area, counts) in report
        .areas
        .iter()
        .map(|(key, value)| (key.as_str(), value))
        .chain(std::iter::once(("**Total**", &report.counts)))
    {
        let _ = writeln!(
            out,
            "| {area} | {} | {} | {} | {} | {} |",
            counts.open, counts.partial, counts.verified, counts.excluded, counts.deliberate
        );
    }
    for (title, statuses) in [
        ("Open items", &[Status::Open, Status::Partial][..]),
        ("Verified items", &[Status::Verified][..]),
        ("Excluded items", &[Status::Excluded][..]),
        ("Deliberate differences", &[Status::Deliberate][..]),
    ] {
        let _ = writeln!(out, "\n## {title}\n");
        for item in report
            .items
            .iter()
            .filter(|item| statuses.contains(&item.effective_status))
        {
            let row = &item.obligation;
            let status = match item.effective_status {
                Status::Open if item.pending_gui => "open (pending GUI proof)",
                Status::Open => "open",
                Status::Partial if item.needs_reproof => "partial (needs re-proof)",
                Status::Partial => "partial",
                Status::Verified => "verified",
                Status::Excluded => "excluded",
                Status::Deliberate => "deliberate",
            };
            let _ = writeln!(
                out,
                "- `{}` — {status} — {}{}",
                row.id,
                row.title,
                if item.effective_status.decided() {
                    format!(" ({})", row.notes)
                } else {
                    String::new()
                }
            );
        }
    }
    out.push_str("\n## Verifier receipts\n\n");
    for (id, receipt) in &report.verifiers {
        let outcome = match receipt.outcome {
            Outcome::Passed => "passed",
            Outcome::Failed => "failed",
            Outcome::NotRunnable => "not-runnable",
            Outcome::Skipped => "skipped",
            Outcome::StaleGui => "stale-gui",
            Outcome::InputsChanged => "inputs-changed",
        };
        let source = receipt
            .carried_from
            .as_ref()
            .map_or_else(String::new, |run| {
                let source = if gui_step(id).is_some() {
                    "full run"
                } else {
                    "run"
                };
                format!(" (carried from {source} {}, {})", run.id, run.date)
            });
        let _ = writeln!(
            out,
            "- {id} — {outcome}{source} — {}",
            receipt
                .detail
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    out
}

#[derive(Default)]
pub(crate) struct HeatmapOptions<'a> {
    pub svg: Option<&'a Path>,
    pub readme: Option<&'a Path>,
    pub from_report: Option<&'a Path>,
    /// Publish ledger statuses as they stand on this checkout, without running any verifier.
    pub from_ledger: bool,
    /// Footnote text naming the last full fresh re-run, for example "2026-11-21 (a0d88d7)".
    pub last_full_run: Option<&'a str>,
}

const LEDGER_FOOTNOTE: &str = "Statuses from per-PR proofs; last full re-run: ";

/// Rewrite the README parity block and heatmap from the merged ledger. Each row's status was
/// proven by its own PR's verifier run and review, so this takes seconds and never runs a verifier.
fn publish_from_ledger(
    root: &Path,
    svg_path: Option<&Path>,
    readme: Option<&Path>,
    last_full_run: &str,
) -> Result<Value> {
    ensure!(
        svg_path.is_some() || readme.is_some(),
        "--from-ledger needs --readme or --svg"
    );
    ensure!(
        !last_full_run.trim().is_empty()
            && !last_full_run
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
            && !has_parity_marker(last_full_run),
        "--last-full-run must be one non-empty line without control characters or parity markers"
    );
    let svg_path = svg_path.map(output_path).transpose()?;
    let readme_path = readme.map(output_path).transpose()?;
    for output in svg_path.iter().chain(&readme_path) {
        protect_ledger(root, output, "heatmap")?;
        protect_gui_store(root, output)?;
    }
    if let (Some(a), Some(b)) = (&svg_path, &readme_path) {
        ensure!(!same_path(a, b), "heatmap output paths must be distinct");
    }
    let items: Vec<Item> = load(root)?
        .into_iter()
        .map(|obligation| Item {
            needs_reproof: false,
            effective_status: obligation.status,
            obligation,
            pending_gui: false,
        })
        .collect();
    let (counts, _areas) = status_counts(&items);
    let critical = workflow_critical(root, &items)?;
    let reserved: Vec<&Path> = svg_path
        .iter()
        .chain(&readme_path)
        .map(PathBuf::as_path)
        .collect();
    let _locks = lock_artifact_directories(&reserved)?;
    let mut outputs = Vec::new();
    if let Some(path) = &readme_path {
        let original =
            fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        let default = root.join("docs/parity.svg");
        let image = image_link(path, svg_path.as_deref().unwrap_or(&default));
        let block = readme_block(&original, &counts, critical, &image)?;
        outputs.push((
            path.clone(),
            with_ledger_footnote(block, last_full_run.trim())?,
        ));
    }
    if let Some(path) = &svg_path {
        let dots = items
            .iter()
            .map(|item| Dot {
                id: &item.obligation.id,
                area: &item.obligation.area,
                effective_status: item.effective_status,
            })
            .collect();
        outputs.push((path.clone(), svg(dots)));
    }
    for (path, data) in outputs {
        write_artifact(&path, &data).with_context(|| format!("write {}", path.display()))?;
    }
    Ok(
        serde_json::json!({ "mode": "ledger", "counts": counts, "critical": critical.map(|(v, t)| serde_json::json!({ "verified": v, "total": t })) }),
    )
}

/// Add the footnote to a freshly rendered block. The old block is already gone.
fn with_ledger_footnote(mut text: String, last_full_run: &str) -> Result<String> {
    let (_, end) = readme_parity_markers(&text)?.context("README parity block is missing")?;
    let nl = if text[..end].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    text.insert_str(end, &format!("{LEDGER_FOOTNOTE}{last_full_run}{nl}"));
    Ok(text)
}

struct Dot<'a> {
    id: &'a str,
    area: &'a str,
    effective_status: Status,
}

fn area_order(area: &str) -> (usize, &str) {
    let rank = [
        "cli",
        "mcp",
        "tsx",
        "render",
        "ui",
        "docs",
        "chat-skill",
        "recipe",
        "workflow",
    ]
    .iter()
    .position(|&name| name == area)
    .unwrap_or(9);
    (rank, area)
}

fn svg(mut dots: Vec<Dot<'_>>) -> String {
    const COLS: usize = 92;
    const PAD: usize = 20;
    const RADIUS: usize = 3;
    const PITCH: usize = 9;
    let extent = |n| 2 * PAD + n * PITCH - (PITCH - 2 * RADIUS);
    let width = extent(COLS);
    let height = extent(dots.len().div_ceil(COLS));
    dots.sort_unstable_by_key(|dot| (area_order(dot.area), dot.id));

    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-labelledby="title">
  <title id="title">Parity</title>
  <rect width="{width}" height="{height}" rx="18" fill="#16181D"/>
"##
    );
    for (i, dot) in dots.iter().enumerate() {
        let x = PAD + RADIUS + (i % COLS) * PITCH;
        let y = PAD + RADIUS + (i / COLS) * PITCH;
        let paint = match dot.effective_status {
            Status::Verified => r##"fill="#F0884A""##,
            Status::Partial => r##"fill="#F0884A" opacity="0.45""##,
            Status::Open => r##"fill="#4A5060""##,
            Status::Excluded => r##"fill="#4A5060" opacity="0.15""##,
            Status::Deliberate => r##"fill="#F0884A" opacity="0.2""##,
        };
        let _ = writeln!(out, r#"<circle cx="{x}" cy="{y}" r="{RADIUS}" {paint}/>"#);
    }
    out.push_str("</svg>\n");
    out
}

fn markdown_fence(line: &str) -> Option<(u8, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    let byte = *trimmed.as_bytes().first()?;
    if line.len() - trimmed.len() > 3 || !matches!(byte, b'`' | b'~') {
        return None;
    }
    let len = trimmed.bytes().take_while(|&b| b == byte).count();
    (len >= 3).then(|| (byte, len, &trimmed[len..]))
}

fn workflow_critical_ids<'a>(
    root: &Path,
    obligations: impl IntoIterator<Item = &'a Obligation>,
) -> Result<Option<BTreeSet<String>>> {
    let path = root.join(WORKFLOW_CRITICAL_PATH);
    if !path
        .try_exists()
        .with_context(|| format!("inspect {}", path.display()))?
    {
        return Ok(None);
    }
    let json = read_json(&path)?;
    let ids = json
        .get("ids")
        .and_then(Value::as_object)
        .with_context(|| {
            format!(
                "{} needs an \"ids\" object mapping obligation IDs to reasons",
                path.display()
            )
        })?;
    let status: BTreeMap<&str, Status> = obligations
        .into_iter()
        .map(|item| (item.id.as_str(), item.status))
        .collect();
    for (id, reason) in ids {
        ensure!(
            reason
                .as_str()
                .is_some_and(|reason| !reason.trim().is_empty()),
            "{}: {id} needs a non-empty string reason",
            path.display()
        );
        match status.get(id.as_str()) {
            Some(Status::Verified | Status::Open | Status::Partial) => (),
            Some(Status::Excluded) => bail!("workflow-critical.json lists {id}, which is excluded"),
            Some(Status::Deliberate) => {
                bail!("workflow-critical.json lists {id}, which is a deliberate difference")
            }
            None => bail!("workflow-critical.json lists {id}, which is not a ledger obligation"),
        }
    }
    Ok(Some(ids.keys().cloned().collect()))
}

fn workflow_critical(root: &Path, items: &[Item]) -> Result<Option<(usize, usize)>> {
    Ok(
        workflow_critical_ids(root, items.iter().map(|item| &item.obligation))?.map(|ids| {
            let verified = items
                .iter()
                .filter(|item| {
                    item.effective_status == Status::Verified && ids.contains(&item.obligation.id)
                })
                .count();
            (verified, ids.len())
        }),
    )
}

const README_START: &str = "<!-- parity:start -->";
const README_END: &str = "<!-- parity:end -->";

fn track_markdown_fence(fence: &mut Option<(u8, usize)>, line: &str) {
    if let Some((byte, len, rest)) = markdown_fence(line) {
        match *fence {
            Some((open_byte, open_len))
                if byte == open_byte && len >= open_len && rest.trim().is_empty() =>
            {
                *fence = None
            }
            None if byte != b'`' || !rest.contains('`') => *fence = Some((byte, len)),
            _ => {}
        }
    }
}

fn has_parity_marker(line: &str) -> bool {
    line.match_indices("<!--").any(|(index, _)| {
        let marker = line[index + 4..].trim_start();
        marker.starts_with("parity:start") || marker.starts_with("parity:end")
    })
}

fn readme_parity_markers(text: &str) -> Result<Option<(usize, usize)>> {
    let malformed =
        "README needs one ordered pair of parity markers on their own lines outside code fences";
    let (mut start, mut end, mut fence, mut offset) = (None, None, None, 0);
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\r', '\n']);
        track_markdown_fence(&mut fence, line);
        if has_parity_marker(line) {
            let marker = match line {
                README_START => &mut start,
                README_END => &mut end,
                _ => bail!("{malformed}"),
            };
            ensure!(
                fence.is_none() && marker.replace(offset).is_none(),
                "{malformed}"
            );
        }
        offset += raw.len();
    }
    match (start, end) {
        (Some(start), Some(end)) if start < end => Ok(Some((start, end))),
        (None, None) => Ok(None),
        _ => bail!("{malformed}"),
    }
}

fn critical_summary(verified: usize, total: usize, pending_gui: usize) -> String {
    let mut line = format!("workflow-critical: {verified}/{total} verified");
    if pending_gui > 0 {
        let _ = write!(line, " ({pending_gui} pending GUI proof)");
    }
    line
}

fn parse_critical_summary(line: &str) -> Option<(usize, usize, usize)> {
    let number = |s: &str| -> Option<usize> {
        s.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| s.parse().ok())
            .flatten()
    };
    let (counts, suffix) = line
        .strip_prefix("workflow-critical: ")?
        .split_once(" verified")?;
    let (verified, total) = counts.split_once('/')?;
    let (verified, total) = (number(verified)?, number(total)?);
    let pending_gui = if suffix.is_empty() {
        0
    } else {
        let count = suffix
            .strip_prefix(" (")?
            .strip_suffix(" pending GUI proof)")?;
        if count.starts_with('0') {
            return None;
        }
        number(count)?
    };
    (pending_gui <= total.checked_sub(verified)?).then_some((verified, total, pending_gui))
}

fn readme_critical_line(
    text: &str,
    verified: usize,
    total: usize,
    pending_gui: usize,
) -> Result<String> {
    let (start, end) = readme_parity_markers(text)?.context("README needs a parity block")?;
    let (mut offset, mut target, mut fence) = (start, None, None);
    let malformed = "README parity block needs exactly one workflow-critical count line";
    for raw in text[start..end].split_inclusive('\n') {
        let line = raw.trim_end_matches(['\r', '\n']);
        track_markdown_fence(&mut fence, line);
        if fence.is_none() && line.starts_with("workflow-critical:") {
            ensure!(
                parse_critical_summary(line).is_some()
                    && target.replace(offset..offset + line.len()).is_none(),
                "{malformed}"
            );
        }
        offset += raw.len();
    }
    let mut out = text.to_owned();
    out.replace_range(
        target.context(malformed)?,
        &critical_summary(verified, total, pending_gui),
    );
    Ok(out)
}

fn readme_block(
    text: &str,
    counts: &Counts,
    critical: Option<(usize, usize)>,
    image: &str,
) -> Result<String> {
    let nl = if text.find('\n').is_some_and(|i| text[..i].ends_with('\r')) {
        "\r\n"
    } else {
        "\n"
    };
    // A deliberate difference is in scope and closed by decision.
    let in_scope = counts.verified + counts.partial + counts.open + counts.deliberate;
    let percent = (100 * (counts.verified + counts.deliberate))
        .checked_div(in_scope)
        .unwrap_or(0);
    let deliberate = if counts.deliberate > 0 {
        format!(" · {} deliberate", counts.deliberate)
    } else {
        String::new()
    };
    let critical = critical
        .map(|(verified, total)| format!("{nl}{}", critical_summary(verified, total, 0)))
        .unwrap_or_default();
    let block = format!(
        "{README_START}{nl}![Parity]({image}){nl}{nl}{} verified · {} partial · {} open · {} excluded{deliberate} · {percent}% of in-scope{critical}{nl}{README_END}",
        counts.verified, counts.partial, counts.open, counts.excluded
    );
    match readme_parity_markers(text)? {
        Some((start, end)) => Ok(format!(
            "{}{block}{}",
            &text[..start],
            &text[end + README_END.len()..]
        )),
        None => {
            let mut lines = text.split_inclusive('\n').peekable();
            let mut offset = 0;
            if lines.peek().is_some_and(|line| line.starts_with("# ")) {
                offset += lines.next().unwrap().len();
            }
            while lines.peek().is_some_and(|line| line.trim().is_empty()) {
                offset += lines.next().unwrap().len();
            }
            offset += lines
                .take_while(|line| {
                    !line.trim().is_empty()
                        && !line.starts_with('#')
                        && markdown_fence(line).is_none()
                })
                .map(str::len)
                .sum::<usize>();
            let (before, after) = text.split_at(offset);
            let mut out = before.to_owned();
            if !before.is_empty() {
                if !before.ends_with(nl) {
                    out.push_str(nl);
                }
                if !out.ends_with(&format!("{nl}{nl}")) {
                    out.push_str(nl);
                }
            }
            out.push_str(&block);
            out.push_str(nl);
            if !after.is_empty() && !after.starts_with(nl) {
                out.push_str(nl);
            }
            out.push_str(after);
            Ok(out)
        }
    }
}

fn image_link(readme: &Path, svg: &Path) -> String {
    let mut from = readme
        .parent()
        .expect("canonical README has a parent")
        .components()
        .peekable();
    let mut to = svg.components().peekable();
    while from.peek().is_some() && from.peek() == to.peek() {
        from.next();
        to.next();
    }
    let mut url = "../".repeat(from.count());
    for (i, part) in to.enumerate() {
        if i != 0 {
            url.push('/');
        }
        for &byte in part.as_os_str().as_bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                url.push(char::from(byte));
            } else {
                let _ = write!(url, "%{byte:02X}");
            }
        }
    }
    url
}

pub(crate) fn run(
    area: Option<&str>,
    id: Option<&str>,
    report_path: Option<&Path>,
    verifiers: VerifierOptions<'_>,
    heatmap: HeatmapOptions<'_>,
) -> Result<Value> {
    let cwd = std::env::current_dir()?.canonicalize()?;
    let root = cwd
        .ancestors()
        .find(|path| path.join("parity/schema.json").is_file())
        .context("run plastic parity from the Plastic checkout")?;
    run_in(root, area, id, report_path, verifiers, heatmap)
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str()
        .as_encoded_bytes()
        .eq_ignore_ascii_case(b.as_os_str().as_encoded_bytes())
}

fn output_path(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().context("output needs a filename")?;
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()
        .with_context(|| format!("open output directory for {}", path.display()))?;
    Ok(parent.join(name))
}

fn protect_ledger(root: &Path, output: &Path, artifact: &str) -> Result<()> {
    let schema = root.join("parity/schema.json").canonicalize()?;
    let obligations = root.join("parity/obligations").canonicalize()?;
    let critical = output_path(&root.join(WORKFLOW_CRITICAL_PATH))?;
    let decisions = output_path(&root.join(DECISIONS_PATH))?;
    ensure!(
        !same_path(output, &schema)
            && !same_path(output, &critical)
            && !critical
                .canonicalize()
                .is_ok_and(|path| same_path(output, &path))
            && !same_path(output, &decisions)
            && !decisions
                .canonicalize()
                .is_ok_and(|path| same_path(output, &path))
            && !output.ancestors().any(|dir| same_path(dir, &obligations)),
        "{artifact} cannot overwrite or add a ledger input"
    );
    match fs::symlink_metadata(output) {
        Ok(metadata) => {
            ensure!(
                !metadata.is_symlink(),
                "{artifact} output cannot be a symlink"
            );
            ensure!(
                metadata.is_file(),
                "{artifact} output is not a regular file"
            );
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error).with_context(|| format!("inspect {}", output.display())),
    }
    Ok(())
}

fn protect_gui_store(root: &Path, output: &Path) -> Result<()> {
    let store_dir = root.join(gui_receipts::DIRECTORY);
    ensure!(
        !output.ancestors().any(|path| same_path(path, &store_dir)),
        "parity output cannot overwrite the full-run GUI receipt store"
    );
    Ok(())
}

fn output_paths(
    root: &Path,
    report_path: Option<&Path>,
    filtered: bool,
) -> Result<(PathBuf, PathBuf)> {
    let default = root.join(if filtered {
        "parity/REPORT.filtered.md"
    } else {
        "parity/REPORT.md"
    });
    let path = report_path.unwrap_or(&default);
    ensure!(
        path.extension()
            .is_none_or(|ext| !ext.as_encoded_bytes().eq_ignore_ascii_case(b"json")),
        "--report names the Markdown report, not the JSON sidecar"
    );
    let markdown = output_path(path)?;
    let json = markdown.with_extension("json");
    for output in [&markdown, &json] {
        protect_ledger(root, output, "report")?;
        protect_gui_store(root, output)?;
    }
    Ok((markdown, json))
}

fn protect_full_artifacts(root: &Path, output: &Path, report: bool) -> Result<()> {
    let mut reserved = vec!["docs/parity.svg", "parity/REPORT.md", "parity/REPORT.json"];
    if report {
        reserved.push("parity/STATUS.md");
    }
    ensure!(
        !output
            .extension()
            .is_some_and(|ext| ext.as_encoded_bytes().eq_ignore_ascii_case(b"svg"))
            && !reserved
                .into_iter()
                .map(|name| root.join(name))
                .any(|path| {
                    same_path(output, &path)
                        || output_path(&path).is_ok_and(|path| same_path(output, &path))
                }),
        "--critical cannot overwrite a full parity artifact: {}",
        output.display()
    );
    Ok(())
}

fn write_artifact(path: &Path, data: &str) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let permissions = match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(metadata.is_file(), "output is not a regular file");
            Some(metadata.permissions())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    // Replace the directory entry only after the data is written. A hard link
    // to another artifact or a failed write must not modify its existing bytes.
    let (temp, mut file) = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(".parity-{}-{n}.tmp", std::process::id()));
        match fs::File::create_new(&temp) {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    };
    let result = (|| -> io::Result<()> {
        file.write_all(data.as_bytes())?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.context("replace artifact")
}

fn lock_artifact_directories(paths: &[&Path]) -> Result<Vec<fs::File>> {
    let mut directories = BTreeMap::new();
    for parent in paths
        .iter()
        .filter_map(|path| path.parent())
        .collect::<BTreeSet<_>>()
    {
        let file = fs::File::open(parent).with_context(|| format!("open {}", parent.display()))?;
        let meta = file
            .metadata()
            .with_context(|| format!("inspect {}", parent.display()))?;
        directories.insert((meta.dev(), meta.ino()), (parent, file));
    }
    // Lock directory inodes in the same order even when paths use aliases.
    // The artifact inodes change on rename, so they cannot guard the pair.
    directories
        .into_values()
        .map(|(parent, file)| {
            file.lock()
                .with_context(|| format!("lock {}", parent.display()))?;
            Ok(file)
        })
        .collect()
}

fn run_in(
    root: &Path,
    area: Option<&str>,
    id: Option<&str>,
    report_path: Option<&Path>,
    verifiers: VerifierOptions<'_>,
    heatmap: HeatmapOptions<'_>,
) -> Result<Value> {
    let timeout = if heatmap.from_ledger || heatmap.from_report.is_some() {
        VERIFIER_TIMEOUT
    } else {
        verifier_timeout(std::env::var_os(VERIFIER_TIMEOUT_ENV).as_deref())?
    };
    run_with_timeout(root, area, id, report_path, verifiers, heatmap, timeout)
}

fn run_with_timeout(
    root: &Path,
    area: Option<&str>,
    id: Option<&str>,
    report_path: Option<&Path>,
    verifiers: VerifierOptions<'_>,
    heatmap: HeatmapOptions<'_>,
    timeout: Duration,
) -> Result<Value> {
    let HeatmapOptions {
        svg: svg_path,
        readme,
        from_report,
        from_ledger,
        last_full_run,
    } = heatmap;
    if from_ledger {
        ensure!(
            area.is_none()
                && id.is_none()
                && report_path.is_none()
                && from_report.is_none()
                && matches!(verifiers.mode, RunMode::Full | RunMode::Incremental)
                && verifiers.jobs.is_none()
                && verifiers.skip_kinds.is_empty(),
            "--from-ledger cannot be combined with verifier options, filters or reports"
        );
        return publish_from_ledger(
            root,
            svg_path,
            readme,
            last_full_run.context("--from-ledger needs --last-full-run")?,
        );
    }
    ensure!(
        last_full_run.is_none(),
        "--last-full-run only applies with --from-ledger"
    );
    let critical_only = matches!(verifiers.mode, RunMode::Critical(_));
    ensure!(
        !critical_only
            || (area.is_none() && id.is_none() && svg_path.is_none() && from_report.is_none()),
        "--critical cannot be combined with --area, --id, --svg, or --from-report"
    );
    ensure!(
        !critical_only
            || verifiers.skip_kinds.is_empty()
            || (verifiers
                .skip_kinds
                .iter()
                .all(|&kind| kind == VerifierKind::Gui)
                && verifiers.mode != RunMode::Critical(GuiMode::Fresh)),
        "--critical only allows --skip-kind gui, and not with --gui fresh"
    );
    let render = svg_path.is_some() || readme.is_some();
    ensure!(
        !(render || from_report.is_some()) || (area.is_none() && id.is_none()),
        "heatmap and --from-report need an unfiltered report"
    );
    ensure!(
        from_report.is_none() || report_path.is_none(),
        "--from-report does not write reports; omit --report"
    );
    let input = from_report
        .map(Path::canonicalize)
        .transpose()
        .context("open --from-report")?;
    let paths = if input.is_none() {
        Some(output_paths(
            root,
            report_path,
            critical_only || area.is_some() || id.is_some(),
        )?)
    } else {
        None
    };
    let svg_path = svg_path.map(output_path).transpose()?;
    let readme_path = readme.map(output_path).transpose()?;
    let mut reserved: Vec<&Path> = input.iter().map(PathBuf::as_path).collect();
    if let Some((md, json)) = &paths {
        if critical_only {
            protect_full_artifacts(root, md, true)?;
            protect_full_artifacts(root, json, true)?;
        }
        reserved.extend([md.as_path(), json.as_path()]);
    }
    for output in svg_path.iter().chain(&readme_path) {
        if critical_only {
            protect_full_artifacts(root, output, false)?;
        }
        protect_ledger(root, output, "heatmap")?;
        protect_gui_store(root, output)?;
        ensure!(
            !reserved.iter().any(|path| same_path(output, path)),
            "heatmap output paths must be distinct from each other and the reports"
        );
        reserved.push(output);
    }

    let (live_report, capture) = if paths.is_some() {
        let (report, capture) = evaluate(root, area, id, verifiers, timeout)?;
        (Some(report), capture)
    } else {
        (None, None)
    };
    let _locks = lock_artifact_directories(&reserved)?;
    let mut outputs = Vec::new();
    let (report, json) = if let Some((md_path, json_path)) = paths {
        let report = live_report.context("missing live report")?;
        let json = serde_json::to_value(&report)?;
        outputs.push((md_path, markdown(&report)));
        outputs.push((
            json_path,
            format!("{}\n", serde_json::to_string_pretty(&json)?),
        ));
        (report, json)
    } else {
        let json = read_json(input.as_ref().expect("cached mode has a report path"))?;
        (validate_cached_report(root, &json)?, json)
    };
    let readme = if let Some(path) = readme_path {
        let original =
            fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let updated = if critical_only {
            readme_critical_line(
                &original,
                report.counts.verified,
                report.items.len(),
                report.pending_gui_count(),
            )?
        } else {
            let default = root.join("docs/parity.svg");
            let image = image_link(&path, svg_path.as_deref().unwrap_or(&default));
            let critical = workflow_critical(root, &report.items)?;
            readme_block(&original, &report.counts, critical, &image)?
        };
        Some((path, updated))
    } else {
        None
    };
    if let Some(path) = svg_path {
        let dots = report
            .items
            .iter()
            .map(|item| Dot {
                id: &item.obligation.id,
                area: &item.obligation.area,
                effective_status: item.effective_status,
            })
            .collect();
        outputs.push((path, svg(dots)));
    }
    outputs.extend(readme);
    for (path, data) in outputs {
        write_artifact(&path, &data).with_context(|| format!("write {}", path.display()))?;
    }
    if let Some(capture) = capture {
        capture.publish(root)?;
    }
    Ok(json)
}

#[cfg(test)]
#[path = "../../../parity/tools/parity-tests.rs"]
mod tests;

//! Long work on the Mac. A job belongs to the Mac, not to the connection: the phone can leave, come back
//! and find it still running or finished.
use super::*;
use plastic_media::cancel::Cancel;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

const KEPT: usize = 40;
const MOST: usize = 8;

#[derive(Clone, serde::Serialize)]
pub(super) struct Report {
    id: String,
    title: String,
    /// What kind of work, so the right screen can show it: `media`, `captions`, `export`…
    kind: String,
    project: Option<String>,
    state: State,
    /// 0 to 1, when the work can tell.
    progress: Option<f64>,
    detail: String,
    result: Value,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum State { Running, Done, Failed, Cancelled }

#[derive(Default)]
pub(super) struct Jobs {
    list: Mutex<Vec<(Report, Cancel)>>,
    next: std::sync::atomic::AtomicU64,
}

/// What a running job uses to report and to run the command line.
pub(super) struct Handle {
    remote: Arc<Remote>,
    id: String,
    pub cancel: Cancel,
}

impl Jobs {
    pub fn busy(&self) -> bool {
        lock(&self.list).iter().any(|(report, _)| report.state == State::Running)
    }

    pub fn cancel_all(&self) {
        for (_, cancel) in lock(&self.list).iter() { cancel.cancel(); }
    }

    fn change(&self, remote: &Remote, id: &str, change: impl FnOnce(&mut Report)) {
        let report = {
            let mut list = lock(&self.list);
            let Some((report, _)) = list.iter_mut().find(|(report, _)| report.id == id) else { return };
            change(report);
            report.clone()
        };
        remote.emit(None, "job.changed", json!({"job": report}));
    }
}

/// A process ID comes back after a restart. Without the start time a new job could have the name of an old one: its
/// edit would count as made already, and a phone would take its video for one that is in Photos.
fn job_id(process: u32, started: u64, number: u64) -> String { format!("{process}-{started:x}-{number}") }

fn service_start() -> u64 {
    static START: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *START.get_or_init(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64))
}

/// Starts `work` on its own thread and returns the job at once.
pub(super) fn start(
    remote: &Arc<Remote>, kind: &str, title: &str, session: Option<&session::Session>,
    work: impl FnOnce(&Handle) -> Result<Value> + Send + 'static,
) -> Result<Value> {
    anyhow::ensure!(lock(&remote.jobs.list).iter().filter(|(report, _)| report.state == State::Running).count() < MOST,
        "Your Mac already runs {MOST} jobs. Wait for one to finish.");
    let number = remote.jobs.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = job_id(std::process::id(), service_start(), number);
    let cancel = Cancel::new();
    let report = Report {
        id: id.clone(), title: title.into(), kind: kind.into(), project: session.map(|session| session.id.clone()),
        state: State::Running, progress: None, detail: String::new(), result: Value::Null,
    };
    {
        let mut list = lock(&remote.jobs.list);
        list.push((report.clone(), cancel.clone()));
        while list.len() > KEPT {
            let Some(old) = list.iter().position(|(report, _)| report.state != State::Running) else { break };
            list.remove(old);
        }
    }
    let handle = Handle { remote: remote.clone(), id, cancel };
    std::thread::Builder::new().name("remote-job".into()).spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&handle)));
        let cancelled = handle.cancel.is_cancelled();
        handle.remote.jobs.change(&handle.remote, &handle.id, |report| match result {
            Ok(Ok(result)) => { report.state = State::Done; report.progress = Some(1.); report.result = result; }
            _ if cancelled => { report.state = State::Cancelled; report.detail = "Cancelled".into(); }
            Ok(Err(error)) => { report.state = State::Failed; report.detail = format!("{error:#}"); }
            Err(_) => { report.state = State::Failed; report.detail = "Plastic hit a problem with this job.".into(); }
        });
    })?;
    Ok(json!({"job": report}))
}

impl Handle {
    /// Saves a job's result on the project as it is now, so edits made while the job ran stay.
    pub fn edit(
        &self, session: &session::Session, label: &str, edit: impl Fn(&Project) -> Result<session::Next>,
    ) -> Result<Value> {
        self.cancel.check()?;
        session.change(&self.remote, &format!("job-{}", self.id), label, edit)
    }

    pub fn progress(&self, progress: Option<f64>, detail: &str) {
        self.remote.jobs.change(&self.remote, &self.id, |report| {
            report.progress = progress;
            report.detail = detail.into();
        });
    }

    /// Runs one `plastic --json` command and returns what it printed. Edits it saves become one undo step on
    /// the phone. Build `args` from checked values only: never pass text from the phone where a path or an
    /// option could be read from it, and put `--` before free text where the command allows it.
    pub fn plastic(&self, args: &[OsString]) -> Result<Value> {
        self.command(args, false)
    }

    /// As `plastic`, for a check: it prints its report and also exits with 1 when it found errors.
    pub fn plastic_report(&self, args: &[OsString]) -> Result<Value> {
        self.command(args, true)
    }

    fn command(&self, args: &[OsString], report: bool) -> Result<Value> {
        let cli = chat::plastic_cli().context("The plastic command is not next to the app.")?;
        let mut child = Command::new(cli).arg("--json").args(args)
            .env(plastic_core::history::WRITER_ENV, format!("{}{}", session::JOB_WRITER, self.id))
            .env("PLASTIC_TRANSCRIBE_PROGRESS", "1")
            // At login the service gets a short PATH. An agent for images can be in the user's own folders.
            .env("PATH", chat::tool_path()?)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            // Its own group, so cancelling also ends ffmpeg, whisper and the rest.
            .process_group(0).spawn().context("start plastic")?;
        let group = child.id() as i32;
        let mut stdout = child.stdout.take().context("read plastic")?;
        let stderr = child.stderr.take().context("read plastic")?;
        let output = std::thread::spawn(move || { let mut text = String::new(); let _ = stdout.read_to_string(&mut text); text });
        let (remote, id) = (self.remote.clone(), self.id.clone());
        let messages = std::thread::spawn(move || {
            let mut last = String::new();
            for line in BufReader::new(stderr).split(b'\r').flat_map(|part| part.ok()).flat_map(|part| {
                String::from_utf8_lossy(&part).lines().map(str::to_owned).collect::<Vec<_>>()
            }) {
                let line = line.trim();
                if line.is_empty() { continue; }
                if let Some(stage) = caption_jobs::stage_event(line) {
                    remote.jobs.change(&remote, &id, |report| report.detail = stage.into());
                    continue;
                }
                line.clone_into(&mut last);
                let percent = percent(line);
                remote.jobs.change(&remote, &id, |report| {
                    report.detail = line.chars().take(200).collect();
                    if percent.is_some() { report.progress = percent; }
                });
            }
            last
        });
        let status = loop {
            if let Some(status) = child.try_wait()? { break status; }
            if self.cancel.is_cancelled() {
                unsafe { kill(-group, 15) };
                std::thread::sleep(Duration::from_millis(500));
                unsafe { kill(-group, 9) };
                break child.wait()?;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let (output, last) = (output.join().unwrap_or_default(), messages.join().unwrap_or_default());
        self.cancel.check()?;
        let answer = last_json(&output);
        if report && status.code() == Some(1) && answer.is_object() { return Ok(answer); }
        anyhow::ensure!(status.success(), "{}", if last.is_empty() { "The command failed.".into() } else { last.trim_start_matches("Error: ").to_owned() });
        Ok(answer)
    }
}

/// Asks the command line something that changes nothing and answers soon. Checked values only, as for `plastic`.
pub(super) fn ask_plastic(args: &[OsString]) -> Result<Value> {
    let cli = chat::plastic_cli().context("The plastic command is not next to the app.")?;
    let output = Command::new(cli).arg("--json").args(args).env("PATH", chat::tool_path()?).stdin(Stdio::null()).output().context("start plastic")?;
    let error = String::from_utf8_lossy(&output.stderr);
    anyhow::ensure!(output.status.success(), "{}", error.lines().rev().find(|line| !line.trim().is_empty())
        .map_or("The command failed.", |line| line.trim().trim_start_matches("Error: ")));
    Ok(last_json(&String::from_utf8_lossy(&output.stdout)))
}

/// Some commands print progress lines first. The answer is the last JSON value.
fn last_json(output: &str) -> Value {
    serde_json::from_str(output).ok()
        .or_else(|| output.lines().rev().find_map(|line| serde_json::from_str(line).ok())).unwrap_or(Value::Null)
}

unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }

/// Reads "42%" or "42.5 %" from a progress line.
fn percent(line: &str) -> Option<f64> {
    let before = line[..line.find('%')?].trim_end();
    let start = before.char_indices().rev().find(|(_, c)| !c.is_ascii_digit() && *c != '.').map_or(0, |(at, c)| at + c.len_utf8());
    before[start..].parse::<f64>().ok().filter(|value| (0.0..=100.0).contains(value)).map(|value| value / 100.)
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        "jobs.list" => Ok(json!({"jobs": lock(&remote.jobs.list).iter().map(|(report, _)| report.clone()).collect::<Vec<_>>()})),
        "jobs.cancel" => {
            if let Some((_, cancel)) = lock(&remote.jobs.list).iter().find(|(report, _)| params["job"] == report.id.as_str()) { cancel.cancel(); }
            Ok(json!({}))
        }
        _ => return None,
    })
}

#[cfg(test)]
#[test]
fn a_job_after_a_restart_never_has_the_name_of_an_old_one() {
    let (old, new) = (job_id(612, 1_766_000_000_000, 0), job_id(612, 1_766_000_900_000, 0));
    assert_ne!(old, new);
    assert!(session::valid_op_id(&format!("job-{}", job_id(u32::MAX, u64::MAX, u64::MAX))));
}

#[cfg(test)]
#[test]
fn progress_lines_give_a_fraction() {
    assert_eq!(percent("encoding 42.5% done"), Some(0.425));
    assert_eq!(percent("7 %"), Some(0.07));
    assert_eq!(percent("300%"), None);
    assert_eq!(percent("no number %"), None);
}

#[cfg(test)]
#[test]
fn the_last_json_value_is_the_answer() {
    assert_eq!(last_json("working\n{\"ok\":false,\"errors\":1}\n"), json!({"ok": false, "errors": 1}));
    assert_eq!(last_json("no json"), Value::Null);
}

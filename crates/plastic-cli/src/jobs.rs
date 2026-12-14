use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::agent_cli::ExportArgs;
use crate::mcp_worker::{OutputStage, kill_group};

#[derive(Subcommand)]
pub enum JobsCmd {
    /// List saved export jobs.
    List,
    /// Read the state of an export job.
    Status { id: String },
    /// Stop an export without publishing its output.
    Cancel { id: String },
}

const RECORD: &str = "job.json";
const REQUEST: &str = "request.json";
const CANCEL: &str = "cancel";
const LIVE: &str = "worker.lock";
const COMMIT: &str = "publish.json";
const SCRATCH: &str = "render";
const POLL: Duration = Duration::from_millis(20);
const PROGRESS_POLL: Duration = Duration::from_millis(250);

fn root() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")?;
    ensure!(home.is_absolute(), "HOME must be an absolute path");
    Ok(home.join("Library/Application Support/plastic/jobs"))
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn send_worker() -> Result<Command> {
    let mut cmd = Command::new(crate::executable()?);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    Ok(cmd)
}

pub fn enqueue(mut args: ExportArgs) -> Result<Value> {
    args.normalize_out()?;
    ensure!(!args.srt, "--srt cannot be used with --no-wait yet; use a synchronous export");
    args.project = args.project.canonicalize()?;
    let parent = args
        .out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    args.out = parent
        .canonicalize()?
        .join(args.out.file_name().context("out needs a filename")?);
    args.srt_out = args.srt.then(|| args.out.with_extension("srt"));
    crate::mcp_tools::check_project_output(&args.project, &args.out)?;
    args.no_wait = false;
    let root = root()?;
    let project_lease = project_lease(&root, &args.project)?;
    let temp = crate::TempDir::new_in(&root)?;
    let dir = &temp.0;
    let live = lock_file(dir, LIVE)?;
    live.lock()?;
    let log = dir.join("export.log");
    let record = json!({
        "jobId": dir.file_name().and_then(|name| name.to_str()).context("job id")?,
        "state": "running", "status": "Starting export",
        "progress": 0, "startedAt": now()?, "finishedAt": null, "logPath": log,
        "out": args.out, "project": args.project
    });
    write(dir, RECORD, &record)?;
    write(dir, REQUEST, &serde_json::to_value(args)?)?;
    let mut child = send_worker()?
        .arg("--job-worker")
        .arg(dir)
        // Keep a kernel lease across exec without a PID or a startup race.
        // The supervisor never reads stdin, and its renderer gets a new pipe.
        .stdin(Stdio::from(live))
        // The supervisor does not write to stdout. This second lease prevents
        // another background export of the same canonical project.
        .stdout(Stdio::from(project_lease))
        .stderr(Stdio::from(File::create(log)?))
        .spawn()
        .context("start detached export worker")?;
    temp.keep();
    // A caller such as the MCP server can outlive the worker.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(record)
}

fn project_lease(root: &Path, project: &Path) -> Result<File> {
    let locks = root.join("projects");
    fs::create_dir_all(&locks)?;
    let key = hex::encode(Sha256::digest(project.as_os_str().as_encoded_bytes()));
    let file = lock_file(&locks, &key)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => bail!("export already running for {}", project.display()),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(super) fn claim_project(project: &Path) -> Result<File> {
    project_lease(&root()?, &project.canonicalize()?)
}

fn write(dir: &Path, name: &str, value: &Value) -> Result<()> {
    crate::agent_install::atomic_write(&dir.join(name), &serde_json::to_vec(value)?)
}

fn read(dir: &Path, name: &str) -> Result<Value> {
    let path = dir.join(name);
    serde_json::from_reader(File::open(&path).with_context(|| format!("open {}", path.display()))?)
        .with_context(|| format!("read {}", path.display()))
}

fn lock_file(dir: &Path, name: &str) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))?)
}

fn guard(dir: &Path) -> Result<File> {
    let file = lock_file(dir, "lock")?;
    file.lock()?;
    Ok(file)
}

fn job_dir(id: &str) -> Result<PathBuf> {
    let valid = id
        .strip_prefix("plastic-cli-")
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(pid, time)| {
            [pid, time]
                .iter()
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        });
    ensure!(valid, "invalid job id");
    let dir = root()?.join(id);
    ensure!(
        dir.symlink_metadata().is_ok_and(|m| m.is_dir()),
        "unknown job {id}"
    );
    Ok(dir)
}

fn stage_dir(dir: &Path, out: &Path) -> Result<PathBuf> {
    let id = dir.file_name().context("missing job directory name")?;
    let mut name = std::ffi::OsString::from(".");
    name.push(id);
    name.push("-export");
    Ok(out.parent().context("missing export directory")?.join(name))
}

fn private_dir(path: PathBuf) -> Result<crate::TempDir> {
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .with_context(|| format!("create {}", path.display()))?;
    Ok(crate::TempDir(path))
}

fn terminal_error(record: &mut Value, canceled: bool, error: String) -> Result<()> {
    let (state, message) = if canceled {
        ("cancelled", "Export cancelled")
    } else {
        ("failed", "Export failed")
    };
    record["state"] = state.into();
    record["status"] = message.into();
    record["error"] = error.into();
    record["finishedAt"] = now()?.into();
    Ok(())
}

// The caller holds the state lock. A dead supervisor closes the renderer's
// lease too. No status or recovery command needs to signal a saved PID.
fn reconcile(dir: &Path, mut record: Value) -> Result<Value> {
    if record["state"] != "running" {
        return Ok(record);
    }
    let live = lock_file(dir, LIVE)?;
    match live.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(record),
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }
    let out: PathBuf = serde_json::from_value(record["out"].clone())?;
    let stage = stage_dir(dir, &out)?;
    let staged = stage.join(out.file_name().context("out needs a filename")?);
    if dir.join(COMMIT).is_file() && stage.is_dir() && !staged.exists() {
        // Publishing is a rename. Only the rename consumes the staged file;
        // the supervisor retains the staging directory until it records done.
        record = read(dir, COMMIT)?;
    } else {
        let canceled = dir.join(CANCEL).exists();
        let error = if canceled {
            "export cancelled"
        } else {
            "export worker exited before completing the job"
        };
        terminal_error(&mut record, canceled, error.into())?;
    }
    for path in [stage, dir.join(SCRATCH)] {
        match fs::remove_dir_all(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("clean {}", path.display())),
        }
    }
    write(dir, RECORD, &record)?;
    let _ = fs::remove_file(dir.join(REQUEST));
    let _ = fs::remove_file(dir.join(COMMIT));
    Ok(record)
}

fn read_status(dir: &Path) -> Result<Value> {
    let record = read(dir, RECORD)?;
    if record["state"] != "running" {
        return Ok(record);
    }
    let _guard = guard(dir)?;
    reconcile(dir, read(dir, RECORD)?)
}

pub fn status(id: &str, wait: Duration) -> Result<Value> {
    let dir = job_dir(id)?;
    let started = Instant::now();
    loop {
        let record = read_status(&dir)?;
        if record["state"] != "running" || started.elapsed() >= wait {
            return Ok(record);
        }
        std::thread::sleep(POLL);
    }
}

fn cancel(id: &str) -> Result<(Value, bool)> {
    let dir = job_dir(id)?;
    {
        let _guard = guard(&dir)?;
        let record = reconcile(&dir, read(&dir, RECORD)?)?;
        if record["state"] != "running" {
            return Ok((record, true));
        }
        File::create(dir.join(CANCEL))?;
    }
    Ok((status(id, Duration::from_secs(2))?, false))
}

pub fn mcp_call(params: &Value) -> Option<Result<Value>> {
    let input = &params["arguments"];
    let a = crate::mcp_tools::Input(input);
    match params["name"].as_str()? {
        "export_video" if input.get("noWait").is_some_and(|v| v != false) => Some(
            crate::mcp_tools::export_args(a)
                .and_then(enqueue)
                .and_then(mcp_report),
        ),
        "export_video"
            if input.get("noWait").is_none()
                && std::env::var_os("PLASTIC_MCP_TIMEOUT_SECS").is_none() =>
        {
            Some((|| {
                let record = enqueue(crate::mcp_tools::export_args(a)?)?;
                let id = record["jobId"].as_str().context("missing job ID")?;
                let record = status(id, Duration::from_secs(4))?;
                if record["state"] == "done" {
                    Ok(json!({"content": crate::mcp::text(&record["result"]), "isError": false}))
                } else {
                    mcp_report(record)
                }
            })())
        }
        "job_status" => Some((|| {
            let id = a.required("job_id")?;
            let wait = if input.get("wait").is_none() || a.flag("wait")? {
                40
            } else {
                0
            };
            mcp_report(status(&id, Duration::from_secs(wait))?)
        })()),
        "cancel_job" => Some(a.required("job_id").and_then(|id| cancel(&id)).and_then(
            |(record, already_ended)| {
                let mut reply = mcp_report(record)?;
                if already_ended {
                    let job = &reply["structuredContent"]["job"];
                    let id = job["id"].as_str().context("missing job ID")?;
                    let status = match job["status"].as_str().context("missing job state")? {
                        "done" => "finished",
                        state => state,
                    };
                    reply["content"] =
                        json!([{ "type": "text", "text": format!("Job {id} already {status}.") }]);
                }
                Ok(reply)
            },
        )),
        _ => None,
    }
}

fn mcp_report(record: Value) -> Result<Value> {
    let state = record["state"].as_str().context("missing job state")?;
    let id = record["jobId"].as_str().context("missing job ID")?;
    let terminal = state != "running";
    let first_end = if terminal {
        let dir = job_dir(id)?;
        let _guard = guard(&dir)?;
        match File::create_new(dir.join("reported")) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e.into()),
        }
    } else {
        false
    };
    let error = record["error"].as_str();
    let content = if let Some(error) = error {
        vec![json!({ "type": "text", "text": error })]
    } else if state == "done" {
        crate::mcp::text(&record["result"])
    } else {
        vec![
            json!({ "type": "text", "text": format!("export_video is still running as job {id}. Use job_status with job_id {id:?}.") }),
        ]
    };
    Ok(json!({ "content": content, "isError": error.is_some(),
        "structuredContent": { "job": {
            "id": id, "tool": "export_video", "project": record["project"],
            "status": state, "startedAt": record["startedAt"], "finishedAt": record["finishedAt"],
            "percent": record["progress"], "message": record["status"], "firstEnd": first_end,
        } }
    }))
}

pub fn run(cmd: JobsCmd) -> Result<Value> {
    match cmd {
        JobsCmd::List => {
            let mut jobs = Vec::new();
            match fs::read_dir(root()?) {
                Ok(entries) => {
                    for entry in entries {
                        let entry = entry?;
                        if entry.file_type()?.is_dir()
                            && let Ok(record) = read_status(&entry.path())
                        {
                            jobs.push(record);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            jobs.sort_by_key(|record| std::cmp::Reverse(record["startedAt"].as_u64()));
            Ok(json!({ "jobs": jobs }))
        }
        JobsCmd::Status { id } => status(&id, Duration::ZERO),
        JobsCmd::Cancel { id } => cancel(&id).map(|(record, _)| record),
    }
}

pub fn worker(dir: &Path) -> Result<()> {
    let mut record = read(dir, RECORD)?;
    let mut args: ExportArgs = serde_json::from_value(read(dir, REQUEST)?)?;
    let result = render(dir, &mut args, &mut record);
    if let Err(error) = result {
        let _guard = guard(dir)?;
        let canceled = dir.join(CANCEL).exists();
        terminal_error(&mut record, canceled, format!("{error:#}"))?;
        write(dir, RECORD, &record)?;
    }
    let _ = fs::remove_file(dir.join(REQUEST));
    let _ = fs::remove_file(dir.join(COMMIT));
    Ok(())
}

// The render child appends diagnostics. Only the supervisor writes job.json.
struct ProgressLog {
    log: BufReader<File>,
    line: Vec<u8>,
}

impl ProgressLog {
    fn save(&mut self, dir: &Path, record: &mut Value) -> Result<()> {
        let mut changed = false;
        while self.log.read_until(b'\n', &mut self.line)? != 0 && self.line.ends_with(b"\n") {
            if let Ok(event) = serde_json::from_slice::<Value>(&self.line) {
                changed |= Self::apply(record, &event);
            }
            self.line.clear();
        }
        if changed {
            let _guard = guard(dir)?;
            write(dir, RECORD, record)?;
        }
        Ok(())
    }

    fn apply(record: &mut Value, event: &Value) -> bool {
        if event["event"] == "export.code_prerender.progress" {
            let (Some(done), Some(total), Some(elapsed)) = (
                event["done"].as_u64(), event["total"].as_u64(), event["elapsed_seconds"].as_f64(),
            ) else {
                return false;
            };
            if total == 0 || done > total || elapsed < 0.0 {
                return false;
            }
            let fps = (done > 0 && elapsed > 0.0).then(|| done as f64 / elapsed);
            let eta = fps.map(|rate| (total - done) as f64 / rate);
            let rate = fps.zip(eta).map_or_else(String::new, |(fps, eta)| {
                format!(", {fps:.1} fps, {eta:.0}s left")
            });
            let share = code_share(total, event["frames"].as_u64());
            record["stage"] = "code".into();
            record["status"] = format!("Preparing code graphics ({done}/{total} frames{rate})").into();
            record["progress"] = ((done as f64 / total as f64 * share) as u64).into();
            record["codePrerender"] = json!({
                "framesDone": done, "framesTotal": total, "framesPerSecond": fps, "etaSeconds": eta,
                "progressShare": share,
            });
            return true;
        }
        // Audio and video split what the graphics leave, 10:85 as when graphics take 5%.
        let code = record["codePrerender"]["progressShare"].as_f64().unwrap_or(5.0);
        let audio = (100.0 - code) * 10.0 / 95.0;
        let (Some(stage), Some(done), Some(total)) = (
            event["stage"].as_str(), event["done"].as_u64(), event["of"].as_u64(),
        ) else {
            return false;
        };
        let fraction = if total > 0 { done.min(total) as f64 / total as f64 } else { 0.0 };
        let (label, percent) = match stage {
            "code" if total == 0 => ("Counting code graphics", 0.0),
            "audio" => ("Mixing audio", code + audio * fraction),
            "video" => ("Encoding video", code + audio + (100.0 - code - audio) * fraction),
            _ => return false,
        };
        record["stage"] = stage.into();
        record["status"] = label.into();
        record["progress"] = (percent.min(99.0) as u64).into();
        true
    }
}

/// Percent of the bar for drawing code graphics, weighed against the output frames encoded after.
/// ponytail: fixed cost ratio (a graphic frame ≈ 10 encoded frames); measure per run if the bar
/// still stalls in one phase.
fn code_share(code_frames: u64, output_frames: Option<u64>) -> f64 {
    const CODE_FRAME_COST: f64 = 10.0;
    if code_frames == 0 {
        return 5.0;
    }
    let Some(output) = output_frames else { return 5.0 };
    let code = code_frames as f64 * CODE_FRAME_COST;
    (100.0 * code / (code + output as f64)).clamp(5.0, 90.0)
}

fn render(dir: &Path, args: &mut ExportArgs, record: &mut Value) -> Result<()> {
    ensure!(!dir.join(CANCEL).exists(), "export cancelled");
    let final_out = args.out.clone();
    crate::mcp_tools::check_project_output(&args.project, &args.out)?;
    let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is required to protect open-project media during export")?;
    let source_project = plastic_core::model::Project::load(&args.project)?;
    let sources = plastic_render::delivery::DeliverySources::discover(&home, &args.project, &source_project)?;
    let destinations = || vec![final_out.as_path()];
    crate::export_formats::ensure_destinations_do_not_alias_sources(&source_project, &args.project, sources.paths(), &destinations())?;
    let stage = OutputStage::in_dir(args.out.clone(), private_dir(stage_dir(dir, &args.out)?)?)?;
    let scratch = private_dir(dir.join(SCRATCH))?;
    args.out = stage.staged.clone();
    let input = scratch.0.join(REQUEST);
    let output = scratch.0.join("result.json");
    fs::write(&input, serde_json::to_vec(args)?)?;
    let log = dir.join("export.log");
    let mut progress = ProgressLog { log: BufReader::new(File::open(&log)?), line: Vec::new() };
    let mut child = send_worker()?
        .arg("--job-render")
        .arg(input)
        .env("TMPDIR", &scratch.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(File::create(&output)?))
        .stderr(Stdio::from(
            OpenOptions::new()
                .append(true)
                .open(log)?,
        ))
        .spawn()
        .context("start export render")?;
    let _lease = child.stdin.take();
    let mut next_progress = Instant::now();
    let mut progress_failed = false;
    let worker_status = loop {
        let cancelled = dir.join(CANCEL).exists();
        let waiting = if cancelled {
            Ok(None)
        } else {
            child.try_wait()
        };
        if cancelled || waiting.is_err() {
            if !kill_group(child.id() as i32) {
                let _ = child.kill();
            }
            child.wait().context("reap export worker")?;
            waiting.context("wait for export worker")?;
            bail!("export cancelled");
        }
        let state = waiting?;
        let now = Instant::now();
        if !progress_failed && (state.is_some() || now >= next_progress) {
            if let Err(error) = progress.save(dir, record) {
                eprintln!("Cannot save export job progress: {error:#}");
                progress_failed = true;
            }
            next_progress = now + PROGRESS_POLL;
        }
        if let Some(status) = state {
            break status;
        }
        std::thread::sleep(POLL);
    };
    let result = read(&scratch.0, "result.json")?;
    if let Some(error) = result["error"].as_str() {
        bail!("{error}");
    }
    ensure!(
        worker_status.success(),
        "export worker exited with {worker_status}"
    );
    let _guard = guard(dir)?;
    ensure!(!dir.join(CANCEL).exists(), "export cancelled");
    let mut complete = record.clone();
    complete["state"] = "done".into();
    complete["status"] = "Export complete".into();
    complete["stage"] = "done".into();
    complete["progress"] = 100.into();
    complete["finishedAt"] = now()?.into();
    complete["result"] = result;
    complete["result"]["out"] = record["out"].clone();
    write(dir, COMMIT, &complete)?;
    let publication_check = || {
        let current_sources = sources.refresh_paths(&source_project)?;
        crate::export_formats::ensure_destinations_do_not_alias_sources(&source_project, &args.project, &current_sources, &destinations())
    };
    if let Err(error) = stage.publish_file(|out| {
        crate::mcp_tools::check_project_output(&args.project, out)?;
        publication_check()
    }) {
        fs::remove_file(dir.join(COMMIT)).context("discard unpublished export record")?;
        return Err(error);
    }
    write(dir, RECORD, &complete)
}

pub fn render_worker(request: &Path) -> Result<()> {
    crate::mcp_worker::watch_parent_lease()?;
    let args: ExportArgs = serde_json::from_reader(File::open(request)?)?;
    let report = crate::agent_cli::render_export(args)
        .unwrap_or_else(|e| json!({ "error": format!("{e:#}") }));
    serde_json::to_writer(std::io::stdout().lock(), &report)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn percent(record: &mut Value, event: Value) -> u64 {
        assert!(ProgressLog::apply(record, &event), "{event}");
        record["progress"].as_u64().unwrap()
    }

    #[test]
    fn code_graphics_move_the_bar_in_proportion_to_their_work() {
        // A 41 s reel at 30 fps whose graphics need 2,600 drawn frames.
        let mut record = json!({});
        let code = |done| json!({ "event": "export.code_prerender.progress", "done": done, "total": 2600,
            "elapsed_seconds": 1.0, "frames": 1230 });
        let mut seen = vec![percent(&mut record, json!({ "stage": "code", "done": 0, "of": 0 }))];
        seen.extend((0..=2600).step_by(260).map(|done| percent(&mut record, code(done))));
        assert_eq!(seen[6], 45, "half the graphics is near half the bar: {seen:?}");
        seen.push(percent(&mut record, json!({ "stage": "audio", "done": 1, "of": 1 })));
        seen.extend((0..=1230).step_by(123).map(|done| percent(&mut record, json!({ "stage": "video", "done": done, "of": 1230 }))));
        assert!(seen.is_sorted(), "{seen:?}");
        assert_eq!(*seen.last().unwrap(), 99, "the supervisor sets 100 when the job commits");

        // Few graphic frames in a long video keep the small code band.
        assert_eq!(code_share(10, Some(18_000)), 5.0);
        // Events without an output frame count keep the old 5% band.
        let mut old = json!({});
        percent(&mut old, json!({ "event": "export.code_prerender.progress", "done": 1, "total": 1, "elapsed_seconds": 1.0 }));
        assert_eq!(old["progress"], 5);
        assert_eq!(percent(&mut old, json!({ "stage": "audio", "done": 1, "of": 1 })), 15);
    }

    #[test]
    fn code_share_handles_zero_code_and_output_frames_without_nan() {
        let share = code_share(0, Some(0));
        assert!(share.is_finite());
        assert_eq!(share, 5.0);
    }
}

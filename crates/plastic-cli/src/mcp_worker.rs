//! Run MCP tools in bounded process groups. Preview can outlive one call in the same session.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Gives `cmd` a temp folder that outlives this process. An MCP tool worker's own `TMPDIR` is
/// deleted when the call returns, so an editor that kept it could not draw one code graphic.
pub(super) fn keep_temp_dir(cmd: &mut Command) {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new(crate::MCP_WORKER_ARG))
        // `<server temp dir>/<call folder>/request.json`
        && let Some(temp) = args.next().as_deref().and_then(|input| Path::new(input).ancestors().nth(2))
    {
        cmd.env("TMPDIR", temp);
    }
}

pub fn call(params: &Value) -> Result<Value> {
    call_with_progress(params, None)
}

pub(super) type Progress<'a> = &'a mut dyn FnMut(u8, &'static str);

pub(super) fn call_with_progress(params: &Value, progress: Option<Progress<'_>>) -> Result<Value> {
    if matches!(params["name"].as_str(), Some("job_status" | "cancel_job"))
        && let Some(id) = params["arguments"]["job_id"].as_str().filter(|id| id.starts_with("preview-"))
    {
        return preview_job(id, params);
    }
    if let Some(reply) = crate::jobs::mcp_call(params) {
        return reply;
    }
    let is_preview = params["name"] == "preview";
    let seconds = std::env::var("PLASTIC_MCP_TIMEOUT_SECS")
        .ok()
        .map(|s| {
            s.parse::<u32>()
                .context("PLASTIC_MCP_TIMEOUT_SECS must be a positive integer")
        })
        .transpose()?
        .unwrap_or(if is_preview { 170 } else { 1800 });
    anyhow::ensure!(
        seconds > 0,
        "PLASTIC_MCP_TIMEOUT_SECS must be a positive integer"
    );
    if is_preview {
        return call_preview(params, seconds);
    }
    run_worker(params, seconds, None, progress)
}

#[derive(Clone, PartialEq)]
struct PreviewRequest {
    project: PathBuf,
    // Atomic saves replace the manifest; ctime also detects edits in place.
    manifest: (u64, u64, i64, i64),
    out: PathBuf,
    from: Option<f64>,
    to: Option<f64>,
}

impl PreviewRequest {
    fn resolve(args: &Value) -> Result<Self> {
        let input = crate::mcp_tools::Input(args);
        let project = crate::library::resolve_arg(&crate::shellexpand_home(&input.required("project")?))?.canonicalize()?;
        let manifest = project.join("project.json").metadata().context("read preview project manifest metadata")?;
        let out = input.path("out")?.unwrap_or_else(|| project.join(".plastic/preview.mp4"));
        crate::mcp_tools::check_project_output(&project, &out)?;
        let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        let out = parent.canonicalize()?.join(out.file_name().context("out needs a filename")?);
        Ok(Self {
            project, out,
            manifest: (manifest.dev(), manifest.ino(), manifest.ctime(), manifest.ctime_nsec()),
            from: input.num("from")?,
            to: input.num("to")?,
        })
    }
}

struct RunningPreview {
    result: Receiver<(Instant, Result<Value>)>,
    lease: Option<Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for RunningPreview {
    fn drop(&mut self) {
        drop(self.lease.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct PreviewJob {
    id: String,
    request: PreviewRequest,
    running: Option<RunningPreview>,
    finished: Option<(Instant, Value)>,
    collected: bool,
}

const KEEP_REPLIES: Duration = Duration::from_secs(300);
const PREVIEW_JOB_LIMIT: usize = 8;

thread_local! {
    // The stdio server calls tools on one thread. EOF drops the outstanding jobs.
    static PREVIEWS: RefCell<Vec<PreviewJob>> = const { RefCell::new(Vec::new()) };
}

impl PreviewJob {
    fn start(request: PreviewRequest, seconds: u32) -> Result<Self> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let (lease, stop) = mpsc::channel();
        let (send, result) = mpsc::channel();
        let target = request.clone();
        let mut params = json!({"name": "preview", "arguments": {"project": target.project}});
        if let Some(from) = target.from {
            params["arguments"]["from"] = json!(from);
        }
        if let Some(to) = target.to {
            params["arguments"]["to"] = json!(to);
        }
        let id = format!("preview-{}-{}-{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed));
        let worker = std::thread::Builder::new().name("plastic-mcp-preview".into()).spawn(move || {
            let result = run_worker(&params, seconds.max(1800), Some((&target, &stop)), None);
            let _ = send.send((Instant::now(), result));
        }).context("start preview job")?;
        Ok(Self {
            id, request, running: Some(RunningPreview { lease: Some(lease), result, worker: Some(worker) }),
            finished: None, collected: false,
        })
    }

    fn update(&mut self, wait: Duration) {
        let Some(running) = &self.running else { return };
        let (finished, result) = match running.result.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => return,
            Ok(result) => result,
            Err(e) => (Instant::now(), Err(anyhow::Error::new(e).context("preview job did not return a result"))),
        };
        self.running = None;
        let (status, mut reply) = match result {
            Ok(reply) if reply["isError"] == false => ("succeeded", reply),
            Ok(reply) => ("failed", reply),
            Err(err) => {
                let status = if err.is::<PreviewCancelled>() { "cancelled" } else { "failed" };
                (status, json!({"content": [{"type": "text", "text": format!("{err:#}")}], "isError": true}))
            }
        };
        reply["structuredContent"]["job"] = json!({"id": self.id, "status": status});
        self.finished = Some((finished, reply));
    }

    fn reply(&mut self) -> Value {
        if let Some((_, result)) = &self.finished {
            self.collected = true;
            return result.clone();
        }
        json!({
            "content": [{ "type": "text", "text": format!(
                "Preview is still running as job {}. Call preview again with the same arguments, or use job_status.", self.id
            ) }],
            "isError": false,
            "structuredContent": { "job": { "id": self.id, "status": "running" } },
        })
    }

    fn cancel(&mut self) {
        if let Some(running) = &mut self.running {
            drop(running.lease.take());
            if let Some(worker) = running.worker.take() {
                let _ = worker.join();
            }
        }
        self.update(Duration::ZERO);
    }
}

fn refresh_previews(jobs: &mut Vec<PreviewJob>) {
    for job in jobs.iter_mut() {
        job.update(Duration::ZERO);
    }
    jobs.retain(|job| job.finished.as_ref().is_none_or(|(at, _)| at.elapsed() < KEEP_REPLIES));
}

fn call_preview(params: &Value, seconds: u32) -> Result<Value> {
    let request = PreviewRequest::resolve(&params["arguments"])?;
    PREVIEWS.with(|previews| {
        let mut jobs = previews.borrow_mut();
        refresh_previews(&mut jobs);
        let index = if let Some(index) = jobs.iter().position(|j| !j.collected && j.request == request) {
            index
        } else {
            anyhow::ensure!(!jobs.iter().any(|job| job.running.is_some() && job.request.out == request.out),
                "Another preview is already writing {}; use a different output or wait for that job", request.out.display());
            if jobs.len() >= PREVIEW_JOB_LIMIT && let Some(index) = jobs.iter().position(|j| j.finished.is_some()) {
                jobs.remove(index);
            }
            anyhow::ensure!(jobs.len() < PREVIEW_JOB_LIMIT, "Too many preview jobs are running. Retry a pending preview first.");
            jobs.push(PreviewJob::start(request, seconds)?);
            jobs.len() - 1
        };
        let job = &mut jobs[index];
        job.update(Duration::from_secs(seconds.into()));
        Ok(job.reply())
    })
}

fn preview_job(id: &str, params: &Value) -> Result<Value> {
    PREVIEWS.with(|previews| {
        let mut jobs = previews.borrow_mut();
        refresh_previews(&mut jobs);
        let job = jobs.iter_mut().find(|job| job.id == id).context("unknown preview job in this session")?;
        if params["name"] == "cancel_job" {
            job.cancel();
        } else {
            let args = &params["arguments"];
            if args.get("wait").is_none() || crate::mcp_tools::Input(args).flag("wait")? {
                job.update(Duration::from_secs(40));
            }
        }
        Ok(job.reply())
    })
}

#[derive(Debug)]
struct PreviewCancelled;

impl std::fmt::Display for PreviewCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Preview cancelled")
    }
}

impl std::error::Error for PreviewCancelled {}

fn claim_preview_output(out: &Path) -> Result<File> {
    // Keep one stable lock inode per destination. Unlinking it would let a new
    // session lock a different inode while a previous writer still holds ours.
    let name = out.file_name().context("out needs a filename")?;
    let hash = Sha256::digest(name.to_string_lossy().to_lowercase().as_bytes());
    let lock = out.with_file_name(format!(".plastic-preview-{}.lock", hex::encode(hash)));
    let file = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(&lock).with_context(|| format!("open preview output lock {}", lock.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => bail!("Another preview is already writing {}; use a different output or wait for that job", out.display()),
        Err(fs::TryLockError::Error(e)) => Err(e).with_context(|| format!("lock preview output {}", out.display())),
    }
}

fn run_worker(
    params: &Value, seconds: u32, preview: Option<(&PreviewRequest, &Receiver<()>)>,
    mut progress: Option<Progress<'_>>,
) -> Result<Value> {
    let limit = Duration::from_secs(seconds.into());
    // A killed worker cannot run Drop. The server owns both scratch files and
    // output staging. Stage on the destination filesystem for atomic publish.
    let mut params = params.clone();
    let (_project_lease, stage, output_project, srt_stage, srt_output, vtt_stage, vtt_output) = match params["name"].as_str() {
        Some("export_video") => {
            let mut args = crate::mcp_tools::export_args(crate::mcp_tools::Input(&params["arguments"]))?;
            let delivery = crate::delivery_cmd::DeliveryArgs::from_mcp(&params["arguments"])?;
            args.normalize_out()?;
            crate::mcp_tools::check_project_output(&args.project, &args.out)?;
            let lease = crate::jobs::claim_project(&args.project)?;
            let srt_output = args.srt.then(|| args.out.with_extension("srt"));
            let srt_stage = srt_output.as_ref().map(|out| OutputStage::new(out.clone())).transpose()?;
            let vtt_output = delivery.vtt.then(|| args.out.with_extension("vtt"));
            let vtt_stage = vtt_output.as_ref().map(|out| OutputStage::new(out.clone())).transpose()?;
            (Some(lease), Some(OutputStage::new(args.out)?), Some(args.project), srt_stage, srt_output, vtt_stage, vtt_output)
        }
        Some("matte_media") => {
            let out = crate::mcp_tools::Input(&params["arguments"]).path("out")?;
            if let Some(out) = &out {
                crate::media_inspect::check_matte_output(out, None, matte_project(&params["arguments"]).as_deref())?;
                if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                    fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
                }
            }
            (None, out.map(OutputStage::new).transpose()?, None, None, None, None, None)
        }
        Some("preview") => {
            let (target, _) = preview.context("missing preview request")?;
            crate::mcp_tools::check_project_output(&target.project, &target.out)?;
            (Some(claim_preview_output(&target.out)?), Some(OutputStage::new(target.out.clone())?), Some(target.project.clone()), None, None, None, None)
        }
        _ => (None, None, None, None, None, None, None),
    };
    let delivery_project = output_project.as_ref().map(|dir| crate::Project::load(dir)).transpose()?;
    let export_output = stage.as_ref().map(|stage| stage.out.clone());
    let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is required to protect open-project media during export")?;
    let delivery_sources = output_project.as_ref().zip(delivery_project.as_ref()).map(|(dir, project)|
        plastic_render::delivery::DeliverySources::discover(&home, dir, project)
    ).transpose()?;
    if let (Some(stage), Some(project_dir), Some(project), Some(sources)) = (&stage, &output_project, &delivery_project, &delivery_sources) {
        let destinations = std::iter::once(stage.out.as_path()).chain(srt_output.as_deref()).chain(vtt_output.as_deref()).collect::<Vec<_>>();
        crate::export_formats::ensure_destinations_do_not_alias_sources(project, project_dir, sources.paths(), &destinations)?;
    }
    let temp = crate::TempDir::new()?;
    if let Some(stage) = &stage {
        params["arguments"]["out"] = serde_json::to_value(&stage.staged)?;
    }
    if let Some(stage) = &srt_stage {
        params["arguments"]["_srtOut"] = serde_json::to_value(&stage.staged)?;
    }
    if let Some(stage) = &vtt_stage {
        params["arguments"]["_vttOut"] = serde_json::to_value(&stage.staged)?;
    }
    let input = temp.0.join("request.json");
    let output = temp.0.join("response.json");
    fs::write(&input, serde_json::to_vec(&params)?)?;
    let mut command = Command::new(crate::executable()?);
    command.env("TMPDIR", &temp.0);
    let mut stages = progress.is_some().then(|| File::create_new(input.with_file_name("verify-progress"))).transpose()?;
    // Playwright can detach Chromium from the worker's process group. The
    // server's guard survives worker cancellation and owns its profile root.
    let _browser_scratch = preview.is_some()
        .then(|| plastic_media::code::BrowserScratch::for_command(&mut command))
        .transpose()?;
    let mut worker = command
        .arg(crate::MCP_WORKER_ARG)
        .arg(input)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(File::create(&output)?))
        .process_group(0)
        .spawn()
        .context("start MCP tool worker")?;
    let pid = worker.id();
    let _lease = worker.stdin.take();
    let start = Instant::now();
    let stopped = || preview.is_some_and(|(_, stop)| stop.try_recv() == Err(TryRecvError::Disconnected));
    let mut last = None;
    loop {
        let cancelled = stopped();
        let status = worker.try_wait();
        if let (Some(file), Some(notify)) = (&mut stages, &mut progress) {
            let mut stage = [0];
            while file.read(&mut stage)? == 1 {
                let step = stage[0];
                let label = if params["name"] == "stabilize_media" {
                    stabilize_stage_label(step)
                } else {
                    verify_stage_label(step)
                };
                if last.is_none_or(|previous| step > previous) && let Some(message) = label {
                    notify(step, message);
                    last = Some(step);
                }
            }
        }
        match status {
            Ok(Some(status)) => {
                if let Some((target, _)) = preview.filter(|_| !status.success()) {
                    crate::preview::cleanup_worker_segments(&target.project, pid)?;
                }
                if cancelled {
                    return Err(PreviewCancelled.into());
                }
                anyhow::ensure!(status.success(), "MCP tool worker exited with {status}");
                let mut reply: Value =
                    serde_json::from_reader(std::io::BufReader::new(File::open(output)?))
                        .context("read MCP tool response")?;
                if reply["isError"] != false {
                    return Ok(reply);
                }
                if let Some(stage) = stage {
                    if stopped() {
                        return Err(PreviewCancelled.into());
                    }
                    if params["name"] == "matte_media" && reply["isError"] == false {
                        let (_, report) = output_report(&mut reply)?;
                        let source = report["source"].as_str().context("missing matte source")?;
                        crate::media_inspect::check_matte_output(&stage.out, Some(Path::new(source)), matte_project(&params["arguments"]).as_deref())?;
                    }
                    stage.publish(&mut reply, |out| {
                        if let Some(dir) = &output_project {
                            crate::mcp_tools::check_project_output(dir, out)?;
                        }
                        if let (Some(project_dir), Some(project), Some(sources)) = (&output_project, &delivery_project, &delivery_sources) {
                            let current_sources = sources.refresh_paths(project)?;
                            let destinations = std::iter::once(out).chain(srt_output.as_deref()).chain(vtt_output.as_deref()).collect::<Vec<_>>();
                            crate::export_formats::ensure_destinations_do_not_alias_sources(project, project_dir, &current_sources, &destinations)?;
                        }
                        Ok(())
                    })?;
                    if let (Some(srt_stage), Some(srt_output)) = (&srt_stage, &srt_output) {
                        let (_, mut report) = output_report(&mut reply)?;
                        report["srt"] = serde_json::to_value(srt_output)?;
                        let text = &mut reply["content"][0]["text"];
                        *text = serde_json::to_string_pretty(&report)?.into();
                        srt_stage.publish_file(|out| {
                            if let Some(dir) = &output_project {
                                crate::mcp_tools::check_project_output(dir, out)?;
                            }
                            if let (Some(project_dir), Some(project), Some(sources)) = (&output_project, &delivery_project, &delivery_sources) {
                                let current_sources = sources.refresh_paths(project)?;
                                let destinations = export_output.as_deref().into_iter().chain(Some(out)).collect::<Vec<_>>();
                                crate::export_formats::ensure_destinations_do_not_alias_sources(project, project_dir, &current_sources, &destinations)?;
                            }
                            Ok(())
                        })?;
                    }
                    if let (Some(vtt_stage), Some(vtt_output)) = (&vtt_stage, &vtt_output) {
                        let (_, mut report) = output_report(&mut reply)?;
                        report["vtt"] = serde_json::to_value(vtt_output)?;
                        let text = &mut reply["content"][0]["text"];
                        *text = serde_json::to_string_pretty(&report)?.into();
                        vtt_stage.publish_file(|out| {
                            if let Some(dir) = &output_project {
                                crate::mcp_tools::check_project_output(dir, out)?;
                            }
                            if let (Some(project_dir), Some(project), Some(sources)) = (&output_project, &delivery_project, &delivery_sources) {
                                let current_sources = sources.refresh_paths(project)?;
                                let destinations = export_output.as_deref().into_iter().chain(Some(out)).collect::<Vec<_>>();
                                crate::export_formats::ensure_destinations_do_not_alias_sources(project, project_dir, &current_sources, &destinations)?;
                            }
                            Ok(())
                        })?;
                    }
                } else if params["name"] == "matte_media" && reply["isError"] == false {
                    retain_temporary_matte(&mut reply, &temp.0)?;
                }
                return Ok(reply);
            }
            Ok(None) if start.elapsed() < limit && !cancelled =>
                std::thread::sleep(Duration::from_millis(20)),
            wait => {
                if !kill_group(pid as i32) {
                    // It may have exited since try_wait. Kill the direct child as a fallback.
                    let _ = worker.kill();
                }
                worker.wait().context("reap MCP tool worker")?;
                if let Some((target, _)) = preview {
                    crate::preview::cleanup_worker_segments(&target.project, pid)?;
                }
                wait.context("wait for MCP tool worker")?;
                if cancelled {
                    return Err(PreviewCancelled.into());
                }
                bail!(
                    "MCP tool timed out after {seconds}s; retry with a smaller range or set PLASTIC_MCP_TIMEOUT_SECS"
                );
            }
        }
    }
}

fn verify_stage_label(step: u8) -> Option<&'static str> {
    Some(match step {
        0 => "Checking project structure",
        1 => "Checking audio joins",
        2 => "Checking graphics",
        3 => "Verification complete",
        _ => return None,
    })
}

fn stabilize_stage_label(step: u8) -> Option<&'static str> {
    (step <= 100).then_some("Tracking camera motion")
}

thread_local! {
    static VERIFY_PROGRESS: RefCell<Option<File>> = const { RefCell::new(None) };
}

pub(super) fn open_verify_progress(input: &Path) {
    let file = fs::OpenOptions::new().append(true).open(input.with_file_name("verify-progress")).ok();
    VERIFY_PROGRESS.set(file);
}

pub(super) fn verify_stage(step: u8) {
    VERIFY_PROGRESS.with_borrow_mut(|file| {
        if let Some(file) = file { let _ = file.write_all(&[step]); }
    });
}

pub(super) struct OutputStage {
    _dir: crate::TempDir,
    pub(super) staged: PathBuf,
    pub(super) out: PathBuf,
}

impl OutputStage {
    pub(super) fn new(out: PathBuf) -> Result<Self> {
        let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let stage = crate::TempDir::new_in(parent)?;
        Self::in_dir(out, stage)
    }

    pub(super) fn in_dir(out: PathBuf, stage: crate::TempDir) -> Result<Self> {
        let name = out.file_name().context("out needs a filename")?;
        let staged = stage.0.join(name);
        Ok(Self { _dir: stage, staged, out })
    }

    fn publish(self, reply: &mut Value, check: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        if reply["isError"] != false {
            return Ok(());
        }
        let (text, mut report) = output_report(reply)?;
        set_report_path(text, &mut report, &self.out)?;
        self.publish_file(check)
    }

    pub(super) fn publish_file(&self, check: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        check(&self.out)?;
        fs::rename(&self.staged, &self.out)
            .with_context(|| format!("publish {}", self.out.display()))
    }
}

fn output_report(reply: &mut Value) -> Result<(&mut Value, Value)> {
    let text = &mut reply["content"][0]["text"];
    let report = serde_json::from_str(text.as_str().context("missing output report")?)?;
    Ok((text, report))
}

fn set_report_path(text: &mut Value, report: &mut Value, path: &Path) -> Result<()> {
    report["out"] = serde_json::to_value(path)?;
    *text = serde_json::to_string_pretty(report)?.into();
    Ok(())
}

fn retain_temporary_matte(reply: &mut Value, scratch: &Path) -> Result<()> {
    let (text, mut report) = output_report(reply)?;
    // Still mattes are embedded in the reply. Only a completed video is kept.
    let Some(file) = report["out"].as_str().map(PathBuf::from) else { return Ok(()) };
    anyhow::ensure!(file.starts_with(scratch), "matte output must be in worker scratch");
    let dir = crate::TempDir::new()?;
    let path = dir.0.join(file.file_name().context("matte output has no filename")?);
    set_report_path(text, &mut report, &path)?;
    fs::rename(file, path).context("retain temporary video matte")?;
    dir.keep();
    Ok(())
}

pub(super) fn watch_parent_lease() -> Result<()> {
    let group = std::process::id() as i32;
    // SAFETY: getpgrp has no arguments or memory effects.
    anyhow::ensure!(
        unsafe { getpgrp() } == group,
        "MCP tool worker needs its own process group"
    );
    std::thread::Builder::new()
        .name("plastic-mcp-lease".into())
        .spawn(move || {
            // The MCP server can die on Chat Stop without running its own cleanup.
            let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
            kill_group(group);
        })
        .context("watch the MCP server's lifetime")?;
    Ok(())
}

unsafe extern "C" {
    fn getpgrp() -> i32;
    fn killpg(group: i32, signal: i32) -> i32;
}

pub(super) fn kill_group(group: i32) -> bool {
    // SAFETY: The group is either our own isolated group or our unreaped worker's group.
    (unsafe { killpg(group, 9) }) == 0
}

fn matte_project(arguments: &Value) -> Option<PathBuf> {
    crate::mcp_tools::Input(arguments).project().ok()
}

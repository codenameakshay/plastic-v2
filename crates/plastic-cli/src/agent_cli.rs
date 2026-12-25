use crate::{
    AppCmd, Cmd, TempDir, audio_tools, library, media_tools, package_cmd, repo_root, run, save,
};
use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use plastic_core::model::{Canvas, MediaKind, Project, Track, TrackKind};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Subcommand)]
pub enum ProjectCmd {
    /// Create an empty 1080p project in the library (or at --out).
    Create {
        name: String,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        open: bool,
        /// Open the new project and bring its window forward.
        #[arg(long)]
        focus: bool,
        /// Canvas width in pixels (default 1920).
        #[arg(long)]
        width: Option<u32>,
        /// Canvas height in pixels (default 1080).
        #[arg(long)]
        height: Option<u32>,
        /// Frames per second (default 30).
        #[arg(long)]
        fps: Option<u32>,
    },
    /// Show or change a project's canvas size and frame rate.
    Canvas {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        fps: Option<u32>,
    },
    #[command(visible_alias = "ls")]
    List {
        #[arg(long)]
        root: Option<PathBuf>,
    },
    #[command(visible_alias = "info")]
    Show {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
    },
    Open {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        #[arg(long)]
        at: Option<f64>,
        /// Bring the project window forward.
        #[arg(long)]
        focus: bool,
    },
    /// Copy a .plasticproj package or a project from outside into the library, without opening it.
    Import { project: PathBuf },
    /// Show the project folder in Finder.
    Reveal {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
    },
    /// Change the display name without moving the project folder.
    Rename {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        name: String,
    },
    /// Move a project in the library to Trash. Requires -y or --yes.
    #[command(visible_alias = "remove")]
    Rm {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        #[arg(short, long)]
        yes: bool,
    },
    /// Copy a project and its source files to a .plasticproj archive or .plastic folder.
    SaveAs {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        out: PathBuf,
    },
    /// Import a native .prproj sequence into a new .plastic bundle.
    ImportPremiere(crate::premiere_cmd::PremiereArgs),
}

pub fn project(cmd: ProjectCmd) -> Result<Value> {
    match cmd {
        ProjectCmd::Create {
            name,
            out,
            open: open_after,
            focus,
            width,
            height,
            fps,
        } => {
            let name = name.trim();
            ensure!(!name.is_empty(), "the project name is empty");
            let out = match out {
                Some(path) => path,
                None => {
                    ensure!(
                        !name.contains('/') && !matches!(name, "." | ".."),
                        "use --out for a project path"
                    );
                    library::library_root(None).join(format!("{name}.plastic"))
                }
            };
            let track = |id: &str, kind| Track {
                unsupported: Default::default(),
                id: id.to_owned(),
                name: id.to_owned(),
                kind,
                visible: true,
                muted: false,
                items: vec![],
                locked: false,
                solo: false,
            };
            let p = Project {
                id: format!(
                    "{:x}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_nanos()
                ),
                name: name.to_owned(),
                canvas: Canvas {
                    width: width.unwrap_or(1920),
                    height: height.unwrap_or(1080),
                    fps: fps.unwrap_or(30),
                    sample_rate: 48_000,
                },
                tracks: vec![
                    track("Captions", TrackKind::Caption),
                    track("Video", TrackKind::Video),
                ],
                media: Default::default(),
                markers: vec![],
                provenance: None,
            };
            let problems = p.problems();
            ensure!(problems.is_empty(), "{}", problems.join("; "));
            if open_after || focus {
                launch_executable(focus)?;
            }
            p.save_new(&out).context("save new project")?;
            if open_after || focus {
                open(&out, None, focus).with_context(|| format!("project saved at {}; retry with plastic app open", out.display()))?;
            }
            Ok(json!({ "project": out, "name": name, "canvas": p.canvas }))
        }
        ProjectCmd::Canvas { project, width, height, fps } => {
            let (mut p, rev) = Project::load_revision(&project)?;
            if width.is_some() || height.is_some() || fps.is_some() {
                p.canvas.width = width.unwrap_or(p.canvas.width);
                p.canvas.height = height.unwrap_or(p.canvas.height);
                p.canvas.fps = fps.unwrap_or(p.canvas.fps);
                let problems = p.problems();
                ensure!(problems.is_empty(), "{}", problems.join("; "));
                save(&p, &project, "project canvas", &rev)?;
            }
            Ok(json!({ "project": project, "canvas": p.canvas }))
        }
        ProjectCmd::List { root } => run(Cmd::Projects { root }),
        ProjectCmd::Show { project } => {
            let mut report = run(Cmd::Show {
                project: project.clone(),
            })?;
            report["path"] = json!(project.canonicalize()?);
            Ok(report)
        }
        ProjectCmd::Open { project, at, focus } => run(Cmd::App {
            cmd: AppCmd::Open { project, at, focus },
        }),
        ProjectCmd::Import { project } => {
            let made = library::prepare_open(&project)?;
            Ok(json!({ "project": made.path, "missing_media": made.missing_media }))
        }
        ProjectCmd::Reveal { project } => {
            Project::load(&project)?;
            ensure!(
                Command::new("/usr/bin/open")
                    .arg("-R")
                    .arg(project.canonicalize()?)
                    .status()?
                    .success(),
                "Finder could not reveal the project"
            );
            Ok(json!({ "revealed": project }))
        }
        ProjectCmd::Rename { project, name } => {
            ensure!(!name.trim().is_empty(), "the project name is empty");
            let (mut p, rev) = Project::load_revision(&project)?;
            p.name = name;
            save(&p, &project, "project rename", &rev)?;
            Ok(json!({ "name": p.name, "project": project }))
        }
        ProjectCmd::Rm { project, yes } => {
            ensure!(yes, "pass --yes to move the project to Trash");
            ensure!(
                project
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("plastic"))
                    && !fs::symlink_metadata(&project)?.file_type().is_symlink(),
                "refusing to trash anything other than a .plastic project folder"
            );
            let path = project.canonicalize()?;
            let root = library::library_root(None);
            let root = root.canonicalize().with_context(|| format!("resolve project library {}", root.display()))?;
            ensure!(
                path != root && path.starts_with(&root),
                "refusing to trash a project outside the project library: {}",
                path.display()
            );
            Project::load(&path)?;
            ensure!(
                crate::app_state(&path).is_err(),
                "close the project in the editor before moving it to Trash"
            );
            let output = Command::new("/usr/bin/trash")
                .arg(&path)
                .output()
                .context("run macOS trash")?;
            ensure!(
                output.status.success(),
                "could not move {} to Trash: {}",
                path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
            Ok(json!({ "trashed": path }))
        }
        ProjectCmd::SaveAs { project, out } => {
            let out = if out.extension().is_none() {
                out.with_extension("plasticproj")
            } else {
                out
            };
            package_cmd(&project, &out)
        }
        ProjectCmd::ImportPremiere(args) => crate::premiere_cmd::run(args),
    }
}

pub fn seek(project: &Path, at: f64) -> Result<Value> {
    ensure!(at.is_finite() && at >= 0.0, "seek takes a time >= 0");
    playback(project, json!({ "cmd": "seek", "at": at }))
}

pub(crate) fn playback(project: &Path, command: Value) -> Result<Value> {
    let state = crate::app_command(project, command)?;
    check_command(&state)?;
    Ok(state)
}

pub fn open(project: &Path, at: Option<f64>, focus: bool) -> Result<Value> {
    match open_project(project, at, focus, false)? {
        Opened::Existing(state) => Ok(state),
        Opened::Started(mut child, project) => {
            let pid = child.id();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(json!({ "project": project, "started_pid": pid }))
        }
    }
}

pub(crate) fn open_and_wait(project: &Path, at: Option<f64>, focus: bool) -> Result<Value> {
    match open_project(project, at, focus, true)? {
        Opened::Existing(state) => Ok(state),
        Opened::Started(mut child, _) => crate::preview_result(child.wait()?),
    }
}

pub(crate) fn recover_failed_open(project: &Path, at: Option<f64>, error: anyhow::Error) -> Result<Value> {
    let Some(source) = project.canonicalize().ok().filter(|source| source.is_dir()
        && !source.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("plasticproj"))) else {
        return Err(error);
    };
    let manifest = source.join("project.json");
    // Never recover an archive or reinterpret a copy/validation error for a valid bundle.
    // Read the source without taking a writer lock or recovering its journal.
    if !manifest.symlink_metadata().is_ok_and(|meta| meta.is_file())
        || fs::read(&manifest).is_ok_and(|bytes| Project::from_bytes(&bytes).is_ok())
    {
        return Err(error);
    }
    let mut command = Command::new(preview_executable()?);
    command.arg(&source);
    if let Some(at) = at {
        command.args(["--at", &at.to_string()]);
    }
    crate::mcp_worker::keep_temp_dir(&mut command);
    let detail: String = format!("{error:#}").chars().take(4096).collect();
    let mut child = command.args(["--failed-cli-open", &detail])
        .env("PLASTIC_HOME", repo_root())
        .env_remove(plastic_core::history::WRITER_ENV)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().context("Show the project recovery screen")?;
    let pid = child.id();
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(json!({ "project": source, "started_pid": pid, "recovery": true }))
}

enum Opened {
    Existing(Value),
    Started(std::process::Child, PathBuf),
}

fn open_project(project: &Path, at: Option<f64>, focus: bool, inherit: bool) -> Result<Opened> {
    use std::fs::{OpenOptions, TryLockError};
    use std::time::{Duration, Instant};

    let project = project.canonicalize()?;
    if let Some(t) = at {
        crate::checked_seconds(t)?;
    }
    let dir = project.join(".plastic");
    if !dir.is_dir() {
        Project::load(&project)?;
        fs::create_dir_all(&dir)?;
    }
    let launch = OpenOptions::new().create(true).truncate(false).write(true)
        .open(dir.join("launch.lock"))?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match launch.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) if Instant::now() < deadline =>
                std::thread::sleep(Duration::from_millis(25)),
            Err(error) => return Err(error).context("wait for Plastic editor startup"),
        }
    }
    if crate::app_state(&project).is_ok() {
        let state = crate::app_windows::wake_if_asleep(&project)?;
        if focus {
            crate::app_windows::focus(&project, &state)?;
        }
        if let Some(at) = at {
            return seek(&project, at).map(Opened::Existing);
        }
        return Ok(Opened::Existing(json!({ "project": project, "already_open": true })));
    }
    Project::load(&project)?;
    let exe = launch_executable(focus)?;
    let mut cmd = Command::new(&exe);
    cmd.arg(&project)
        .env("PLASTIC_HOME", repo_root())
        .env_remove(plastic_core::history::WRITER_ENV);
    crate::mcp_worker::keep_temp_dir(&mut cmd);
    if !inherit {
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    }
    if let Some(at) = at {
        cmd.args(["--at", &at.to_string()]);
    }
    if !focus {
        cmd.arg("--no-activate");
    }
    // Run a background editor in its own session. Otherwise it joins the caller's process group, and an
    // agent harness that kills the group of a finished shell command takes the editor down silently.
    // A foreground open keeps the terminal's group; the GUI proof lease keeps the editor on purpose.
    if !inherit && std::env::var_os("PLASTIC_PROOF_KEEP_EDITOR_GROUP").is_none() {
        use std::os::unix::process::CommandExt;
        unsafe extern "C" {
            fn setsid() -> i32;
        }
        // SAFETY: setsid is async-signal-safe after fork, and no other child setup runs here.
        unsafe {
            cmd.pre_exec(|| if setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
    }
    let mut child = cmd.spawn().with_context(|| {
        format!(
            "run {} (build plastic-preview next to plastic)",
            exe.display()
        )
    })?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if crate::app_state(&project).is_ok_and(|state| state["pid"].as_u64() == Some(u64::from(child.id()))) {
            return Ok(Opened::Started(child, project));
        }
        if let Some(status) = child.try_wait()? {
            bail!("Plastic editor exited before publishing its window: {status}");
        }
        if Instant::now() >= deadline {
            std::thread::spawn(move || { let _ = child.wait(); });
            bail!("Plastic editor did not publish its window within 8 s");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn launch_executable(focus: bool) -> Result<PathBuf> {
    let exe = preview_executable()?;
    if !focus {
        const ARG: &[u8] = b"--no-activate";
        // A legacy preview ignores unknown arguments and activates anyway.
        // Refuse that launch before the older binary can open a window.
        ensure!(fs::read(&exe)?.windows(ARG.len()).any(|bytes| bytes == ARG),
            "update plastic-preview to a version that supports --no-activate, or request --focus");
    }
    Ok(exe)
}

pub fn close_window(project: Option<PathBuf>) -> Result<Value> {
    use std::time::{Duration, Instant};
    let project = crate::app_windows::target(project)?;
    let state = crate::app_command(&project, json!({"cmd": "close"}))?;
    check_command(&state)?;
    ensure!(state["closing"] == true, "the editor does not support background close");
    let deadline = Instant::now() + Duration::from_secs(5);
    while let Ok(now) = crate::app_state(&project) {
        if now["pid"] != state["pid"] { break; }
        if now["last_command"] == state["last_command"] {
            check_command(&now)?;
        }
        ensure!(Instant::now() < deadline, "editor window did not close");
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(json!({"project": project, "closed": true}))
}

pub fn export_window(project: Option<PathBuf>, mut out: PathBuf, no_wait: bool) -> Result<Value> {
    use std::time::Duration;
    let project = crate::app_windows::target(project)?;
    if out.extension().is_none() {
        out.set_extension("mp4");
    }
    let file = out.file_name().context("export needs an output file")?;
    let parent = out.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let out = parent.canonicalize().context("open export directory")?.join(file);
    let state = crate::app_command(&project, json!({"cmd": "export", "out": out}))?;
    check_command(&state)?;
    let id = &state["last_command"];
    ensure!(
        state["exporting"]["command_id"] == *id || state["background_export_result"]["command_id"] == *id,
        "the editor does not support background export"
    );
    if no_wait && state["exporting"]["command_id"] == *id {
        return Ok(json!({"project": project, "pid": state["pid"], "state": "running", "out": out, "command_id": id}));
    }
    let mut current = state.clone();
    while current["background_export_result"]["command_id"] != *id {
        ensure!(current["exporting"]["command_id"] == *id, "editor replaced the export result; see its export log");
        std::thread::sleep(Duration::from_millis(100));
        current = crate::app_state(&project).context("editor closed during export")?;
        ensure!(current["pid"] == state["pid"], "editor closed during export");
    }
    let result = &current["background_export_result"];
    ensure!(result["state"] == "finished", "{} (log: {})",
        result["error"].as_str().unwrap_or("editor export failed"),
        result["log_path"].as_str().unwrap_or("unavailable"));
    Ok(result.clone())
}

fn check_command(state: &Value) -> Result<()> {
    if let Some(error) = state["command_error"].as_str() {
        bail!("{error}");
    }
    Ok(())
}

pub fn preview_executable() -> Result<PathBuf> {
    let exe = crate::executable()?.with_file_name("plastic-preview");
    ensure!(is_executable(&exe), "{} is not executable (build plastic-preview next to plastic)", exe.display());
    // Use the bundle's actual executable path so AppKit associates the child with Plastic.app.
    exe.canonicalize().with_context(|| format!("resolve {}", exe.display()))
}

#[derive(Args, serde::Serialize, serde::Deserialize)]
pub struct ExportArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    pub out: PathBuf,
    #[arg(long, value_parser = ["720p", "1080p", "4k"], conflicts_with = "size")]
    pub res: Option<String>,
    #[arg(long)]
    pub size: Option<String>,
    #[arg(long)]
    pub fps: Option<u32>,
    #[arg(long, value_parser = ["mp4", "webm", "mov", "mkv"], conflicts_with = "codec")]
    pub format: Option<String>,
    #[arg(long)]
    pub codec: Option<String>,
    #[arg(long)]
    pub from: Option<f64>,
    #[arg(long)]
    pub to: Option<f64>,
    #[arg(long, value_parser = ["very low", "low", "medium", "high", "very high"], conflicts_with = "bitrate")]
    pub quality: Option<String>,
    #[arg(long, value_parser = parse_mbps)]
    pub bitrate: Option<u32>,
    #[arg(long, allow_hyphen_values = true)]
    pub target_lufs: Option<f64>,
    #[arg(long, allow_hyphen_values = true)]
    pub limiter_ceiling_dbtp: Option<f64>,
    #[arg(long)]
    pub srt: bool,
    #[arg(skip)]
    #[serde(default)]
    pub srt_out: Option<PathBuf>,
    #[arg(long)]
    pub clean: bool,
    #[arg(long, default_value_t = 4)]
    pub code_workers: usize,
    #[arg(long)]
    pub no_mattes: bool,
    /// Start a detached export and print its job ID.
    #[arg(long)]
    pub no_wait: bool,
}

impl ExportArgs {
    pub fn normalize_out(&mut self) -> Result<()> {
        if self.out.extension().is_none() {
            let format = if let Some(codec) = &self.codec {
                crate::parse_codec(codec)?.extension()
            } else {
                self.format.as_deref().unwrap_or("mp4")
            };
            self.out.set_extension(format);
        }
        Ok(())
    }
}

pub fn export(a: ExportArgs) -> Result<Value> {
    if a.no_wait {
        return crate::jobs::enqueue(a);
    }
    let _lease = crate::jobs::claim_project(&a.project)?;
    render_export(a)
}

// The caller must hold the project lease through publication.
pub(super) fn render_export(mut a: ExportArgs) -> Result<Value> {
    a.normalize_out()?;
    if a.srt && a.srt_out.is_none() {
        a.srt_out = Some(a.out.with_extension("srt"));
    }
    let ext = a
        .out
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let format = a.format.as_deref().unwrap_or(&ext);
    ensure!(
        ext == format,
        "--format {format} needs an output path ending in .{format}"
    );
    let codec = match (a.codec, format) {
        (codec, "mp4") => codec.unwrap_or_else(|| "h264".into()),
        (codec, "mov") => codec.unwrap_or_else(|| {
            if a.quality.is_some() { "h264_mov" } else { "pro_res" }.into()
        }),
        (codec, "webm") => codec.unwrap_or_else(|| "vp9".into()),
        (codec, "mkv") => codec.unwrap_or_else(|| "h264_mkv".into()),
        (_, other) => bail!("unsupported output extension {other:?}: use .mp4, .mov, .webm, or .mkv"),
    };
    ensure!(crate::parse_codec(&codec)?.extension() == format,
        "codec {codec} does not match the .{format} container");
    let size = if let Some(res) = a.res {
        let p = Project::load(&a.project)?;
        let short = match res.as_str() {
            "720p" => 720,
            "1080p" => 1080,
            "4k" => 2160,
            _ => bail!("unknown resolution {res}"),
        };
        let scale = f64::from(short) / f64::from(p.canvas.width.min(p.canvas.height));
        let even = |n| (f64::from(n) * scale / 2.0).round() as u32 * 2;
        Some(format!(
            "{}x{}",
            even(p.canvas.width),
            even(p.canvas.height)
        ))
    } else {
        a.size
    };
    let bitrate = match (a.bitrate, a.quality.as_deref()) {
        (Some(n), None) if (1..=1000).contains(&n) => n,
        (None, None | Some("high")) => 20,
        (None, Some("very low")) => 2,
        (None, Some("low")) => 5,
        (None, Some("medium")) => 10,
        (None, Some("very high")) => 40,
        _ => bail!("give a quality preset or a bitrate from 1 to 1000 Mbps"),
    };
    ensure!(a.quality.is_none() || codec != "pro_res", "ProRes does not support --quality");
    run(Cmd::Render {
        project: a.project,
        out: a.out,
        from: a.from,
        to: a.to,
        bitrate,
        code_workers: a.code_workers,
        codec,
        size,
        fps: a.fps,
        no_mattes: a.no_mattes,
        target_lufs: a.target_lufs,
        limiter_ceiling_dbtp: a.limiter_ceiling_dbtp,
        srt: a.srt,
        srt_out: a.srt_out,
        clean: a.clean,
        delivery: Default::default(),
    })
}

pub fn program_in(path: Option<&std::ffi::OsStr>, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .map(|dir| dir.join(name))
        .find(|file| is_executable(file))
}

pub(crate) fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn local_probe(command: &mut Command) -> Result<String> {
    use std::io::Read;
    use std::time::{Duration, Instant};
    let scratch = TempDir::new()?;
    let stdout = scratch.0.join("probe-output");
    let mut child = command.stdin(Stdio::null()).stdout(fs::File::create(&stdout)?)
        .stderr(Stdio::null()).spawn()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "probe exited with {status}");
            let mut output = String::new();
            fs::File::open(&stdout)?.take(16 * 1024).read_to_string(&mut output)?;
            return Ok(output);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            child.wait()?;
            bail!("probe timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn local_version(tool: &Path, args: &[&str]) -> Option<String> {
    local_probe(Command::new(tool).args(args)).ok()?
        .lines().find(|line| !line.trim().is_empty()).map(|line| line.trim().to_owned())
}

fn downloader_override() -> Option<PathBuf> {
    std::env::var_os("PLASTIC_YT_DLP").filter(|path| !path.is_empty()).map(PathBuf::from)
}

pub fn doctor() -> Result<Value> {
    let path = std::env::var_os("PATH");
    let mut tools = ["ffmpeg", "ffprobe", "whisper-cli", "node"]
        .into_iter()
        .map(|name| (name, program_in(path.as_deref(), name)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let required = tools.values().all(Option::is_some);
    // Not required: plastic fetches its own yt-dlp on the first download.
    let yt_override = downloader_override();
    let yt_dlp = match &yt_override {
        Some(path) => std::path::absolute(path).ok().filter(|path| is_executable(path)),
        None => crate::ytdlp::detected(),
    };
    let managed_ytdlp = crate::ytdlp::managed_path();
    let yt_dlp_fix = yt_dlp.is_none().then_some(if yt_override.is_some() {
        "Set PLASTIC_YT_DLP to an executable file or unset it."
    } else if managed_ytdlp.is_some() {
        "Plastic fetches yt-dlp when a download needs it. Run `plastic download --update` to fetch it now."
    } else {
        "Set HOME to an absolute home directory to install yt-dlp, or add yt-dlp to PATH."
    });
    tools.insert("yt-dlp", yt_dlp.clone());
    let model = plastic_media::whisper::model_path();
    let root = repo_root();
    let renderer = root.join("tools/code-render");
    let manifest = renderer.join("package.json");
    let dependencies: Option<Value> = fs::read(&manifest).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let modules = renderer.join("node_modules");
    let missing = dependencies.as_ref()
        .and_then(|doc| doc["dependencies"].as_object())
        // Sorted: serde_json key order depends on whether a workspace crate enables preserve_order.
        .map(|deps| { let mut v = deps.keys().filter(|name| !modules.join(name).join("package.json").is_file()).collect::<Vec<_>>(); v.sort(); v });
    let renderer_present = renderer.join("render.mjs").is_file() && missing.is_some();
    let deps_present = missing.as_ref().is_some_and(Vec::is_empty);
    let playwright = modules.join("playwright-core/package.json");
    let versions = [("ffmpeg", &["-nostdin", "-version"][..]), ("ffprobe", &["-version"]),
        ("node", &["--version"]), ("yt-dlp", &["--ignore-config", "--version"])]
        .into_iter().map(|(name, args)| (name, tools[name].as_deref().and_then(|file| local_version(file, args))))
        .collect::<std::collections::BTreeMap<_, _>>();
    let probe_browser = || -> Result<Value> {
        let node = tools["node"].as_deref().context("Node is not on PATH")?;
        let script = renderer.join("browser.mjs");
        ensure!(script.is_file(), "browser resolver is missing from {}", renderer.display());
        Ok(serde_json::from_str(&local_probe(Command::new(node).arg(script).arg("--probe"))?)?)
    };
    let mut chromium = match probe_browser() {
        Ok(report) => report,
        Err(error) => json!({ "path": null, "present": false, "error": error.to_string() }),
    };
    let chrome_present = chromium["present"] == true;
    if !chrome_present && chromium["source"] == "managed" {
        chromium["fix"] = json!("The first capture installs the pinned headless shell. Set PLASTIC_CHROME to use an existing browser.");
    } else if !chrome_present && chromium["source"] == "override" {
        chromium["fix"] = json!("Set PLASTIC_CHROME to an executable Chromium browser or unset it.");
    }
    let library = library::library_root(None);
    let project_count = library::project_count(&library);
    Ok(
        json!({ "ok": chrome_present && model.is_file() && renderer_present && deps_present && required,
        "library": library, "project_count": project_count, "tools": tools, "tool_versions": versions,
        "chromium": chromium,
        "whisper_model": { "path": model, "present": model.is_file() },
        "yt_dlp": { "path": yt_dlp, "managed": yt_override.is_none() && yt_dlp.is_some() && yt_dlp == managed_ytdlp,
            "fix": yt_dlp_fix },
        "playwright": { "path": playwright, "present": playwright.is_file() },
        "code_renderer": { "path": renderer, "present": renderer_present, "node_modules": modules,
            "dependencies_present": deps_present, "missing_dependencies": missing,
            "fix": if !renderer_present { Some("Set PLASTIC_HOME to the checkout that contains tools/code-render.") }
                   else if !deps_present { Some("Run npm ci --prefix tools/code-render from the Plastic checkout.") }
                   else { None } },
        "setup": "Install ffmpeg, whisper-cpp, and Node. Plastic fetches yt-dlp and the headless shell when needed. See the README for the Whisper model." }),
    )
}

#[derive(Args)]
pub struct DownloadArgs {
    #[arg(required_unless_present = "update")]
    pub urls: Vec<String>,
    /// Install the latest verified yt-dlp release, then download any URLs you specify.
    #[arg(long, conflicts_with_all = ["out", "max_height", "audio_only", "browser", "cookies"])]
    pub update: bool,
    /// Directory for downloads, or a media file path when downloading one link.
    #[arg(short, long)]
    pub out: Option<PathBuf>,
    #[command(flatten)]
    pub options: DownloadOptions,
}

#[derive(Args, Default)]
pub struct DownloadOptions {
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub max_height: Option<u32>,
    #[arg(long)]
    pub audio_only: bool,
    #[arg(long, conflicts_with = "cookies")]
    pub browser: Option<String>,
    #[arg(long)]
    pub cookies: Option<PathBuf>,
}

pub fn add_media(
    project: &Path,
    files: Vec<PathBuf>,
    id: Option<String>,
    track: Option<String>,
    (at, still): (f64, f64),
    copy: bool,
    options: &DownloadOptions,
) -> Result<Value> {
    ensure!(
        id.is_none() || files.len() == 1,
        "--id is only available when adding one file"
    );
    Project::load(project)?;
    let add = |file: PathBuf| {
        let (file, owned) = match file.to_str().filter(|f| {
            f.starts_with("http://") || f.starts_with("https://") || f.starts_with("file:///")
        }) {
            Some(url) => {
                let stage = TempDir::new()?;
                let downloaded = download(url, &stage.0, options)?;
                (copy_media_into_project(&downloaded, project)?, true)
            }
            None if copy => {
                ensure!(file.is_file(), "media file is missing: {}", file.display());
                (copy_media_into_project(&file, project)?, true)
            }
            None => (file, false),
        };
        let result = crate::add_media_cmd(project, &file, id.clone(), track.clone(), at, still);
        match result {
            Err(error) => {
                if owned
                    && !plastic_core::history::is_post_commit_error(&error)
                    && !project_references_media(project, &file)
                {
                    let _ = fs::remove_file(&file);
                }
                Err(error)
            }
            Ok(value) => Ok(value),
        }
    };
    if files.len() == 1 {
        return add(files.into_iter().next().expect("one file"));
    }
    let mut added = Vec::new();
    let mut skipped = Vec::new();
    for file in files {
        match add(file.clone()) {
            Ok(row) => added.push(row),
            Err(e) => skipped.push(json!({ "input": file, "error": format!("{e:#}") })),
        }
    }
    Ok(json!({ "ok": skipped.is_empty(), "added": added, "skipped": skipped }))
}

fn copy_media_into_project(source: &Path, project: &Path) -> Result<PathBuf> {
    plastic_core::history::with_asset_write(project, || {
        let dir = project.join("media");
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let meta = dir.symlink_metadata()?;
        ensure!(meta.is_dir() && !meta.file_type().is_symlink(), "media directory must not be a symlink");
        let name = source.file_name().context("media file needs a name")?.to_string_lossy();
        let out = crate::reserve_output(&dir, &name)?;
        let copied = fs::copy(source, &out)
            .with_context(|| format!("copy media to {}", out.display()))
            .and_then(|_| fs::File::open(&out)?.sync_all().map_err(Into::into));
        if let Err(error) = copied {
            let _ = fs::remove_file(&out);
            return Err(error);
        }
        Ok(out)
    })
}

fn project_references_media(project: &Path, file: &Path) -> bool {
    let Ok(manifest) = Project::load(project) else { return true };
    let Ok(file) = file.canonicalize() else { return true };
    manifest.media.values().any(|media| {
        project.join(&media.path).canonicalize().is_ok_and(|path| path == file)
    })
}

const MEDIA_EXTS: &[&str] = &[
    "mp4", "mov", "m4v", "webm", "mkv", "mp3", "wav", "m4a", "aac", "png", "jpg", "jpeg", "webp",
    "gif",
];

fn is_media_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn capture_theme(theme: &str) -> &str {
    if theme != "system" {
        return theme;
    }
    let dark = cfg!(target_os = "macos")
        && std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"Dark");
    if dark { "dark" } else { "light" }
}

#[derive(serde::Serialize)]
struct Downloaded {
    path: PathBuf,
    site: Option<String>,
    title: Option<String>,
    duration: Option<f64>,
}

impl Downloaded {
    fn direct(path: PathBuf, url: &str) -> Self {
        let site = url.split_once("://").map(|(scheme, rest)| {
            if scheme == "file" {
                return "file".to_owned();
            }
            rest.split(['/', '?', '#']).next().unwrap_or_default()
                .rsplit('@').next().unwrap_or_default().to_owned()
        });
        let title = path.file_stem().map(|stem| stem.to_string_lossy().into_owned());
        Self { path, site, title, duration: None }
    }
}

fn download_report(mut downloads: Vec<Downloaded>) -> Value {
    for file in &mut downloads {
        if file.duration.is_none() {
            file.duration = plastic_media::probe::probe(&file.path).ok().map(|meta| meta.duration);
        }
    }
    json!({ "files": downloads.iter().map(|d| &d.path).collect::<Vec<_>>(), "downloads": downloads })
}

pub fn download_cli(a: DownloadArgs) -> Result<Value> {
    if a.update {
        let (path, version) = crate::ytdlp::update()?;
        if a.urls.is_empty() {
            return Ok(json!({ "yt_dlp": path, "version": version }));
        }
    }
    if let Some(out) = a.out.as_deref().filter(|p| !p.is_dir() && is_media_path(p)) {
        ensure!(
            a.urls.len() == 1,
            "with multiple links, --out must be a directory"
        );
        let tmp = TempDir::new()?;
        let audio_format = match out.extension().and_then(|e| e.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("mp3") => "mp3",
            _ => "m4a",
        };
        let corrected_out;
        let out = if a.options.audio_only
            && !out.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(audio_format))
        {
            corrected_out = out.with_extension(audio_format);
            &corrected_out
        } else {
            out
        };
        let mut downloaded = download_with_audio_format(&a.urls[0], &tmp.0, &a.options, audio_format)?;
        let file = &downloaded.path;
        ensure!(
            out.extension()
                .zip(file.extension())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)),
            "downloaded extension .{} does not match output {}",
            file.extension().unwrap_or_default().to_string_lossy(),
            out.display()
        );
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let mut input = fs::File::open(file)?;
        let mut dest = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(out)
            .with_context(|| format!("create {}", out.display()))?;
        if let Err(e) = std::io::copy(&mut input, &mut dest) {
            let _ = fs::remove_file(out);
            return Err(e).with_context(|| format!("write {}", out.display()));
        }
        downloaded.path = out.to_owned();
        return Ok(download_report(vec![downloaded]));
    }
    let dir = match a.out {
        Some(dir) => dir,
        None => std::env::current_dir().context("resolve download directory")?,
    };
    if let [url] = a.urls.as_slice() {
        return Ok(download_report(vec![download_with_audio_format(url, &dir, &a.options, "m4a")?]));
    }
    // Try every link. One bad link does not stop the rest.
    let (mut files, mut results) = (Vec::new(), Vec::new());
    for url in &a.urls {
        match download_with_audio_format(url, &dir, &a.options, "m4a") {
            Ok(file) => {
                results.push(json!({ "url": url, "ok": true, "path": file.path }));
                files.push(file);
            }
            Err(error) => {
                eprintln!("download failed for {url}: {error:#}");
                results.push(json!({ "url": url, "ok": false, "error": format!("{error:#}") }));
            }
        }
    }
    let any = !files.is_empty();
    let mut report = download_report(files);
    report["failed"] = json!(results.iter().filter(|r| r["ok"] == false).collect::<Vec<_>>());
    report["results"] = json!(results);
    // `ok: false` exits nonzero. That happens only when every link failed.
    report["ok"] = json!(any);
    Ok(report)
}

pub fn download(url: &str, dir: &Path, opts: &DownloadOptions) -> Result<PathBuf> {
    Ok(download_with_audio_format(url, dir, opts, "m4a")?.path)
}

fn download_with_audio_format(
    url: &str, dir: &Path, opts: &DownloadOptions, audio_format: &str,
) -> Result<Downloaded> {
    let web = url.starts_with("http://") || url.starts_with("https://");
    let local = url.starts_with("file:///");
    ensure!(web || local, "download takes an http(s) or local file URL");
    ensure!(
        !(local
            && (opts.audio_only
                || opts.max_height.is_some()
                || opts.browser.is_some()
                || opts.cookies.is_some())),
        "download filters and cookies require an http(s) URL"
    );
    fs::create_dir_all(dir)?;
    let name = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .unwrap_or("download");
    let plain = !opts.audio_only
        && opts.max_height.is_none()
        && opts.browser.is_none()
        && opts.cookies.is_none();
    if local || (plain && is_media_path(Path::new(name))) {
        let name = if name.is_empty() { "download".into() } else { name.replace("%20", " ") };
        let out = crate::reserve_output(dir, &name)?;
        let url_arg = url.replace(' ', "%20");
        let protocols = if local { "=file" } else { "=http,https" };
        let result = Command::new("curl")
            .args([
                "-fsSL",
                "--globoff",
                "--proto",
                protocols,
                "--proto-redir",
                "=http,https",
                "--retry",
                "2",
                "-A",
                "Mozilla/5.0",
                "-o",
            ])
            .arg(&out)
            .args(["--", &url_arg])
            .stdin(Stdio::null())
            .output();
        match result {
            Ok(output) if output.status.success() => return Ok(Downloaded::direct(out, url)),
            failure => {
                let _ = fs::remove_file(&out);
                bail!(
                    "download failed: {}",
                    match failure {
                        Ok(o) => String::from_utf8_lossy(&o.stderr).trim().to_owned(),
                        Err(e) => e.to_string(),
                    }
                );
            }
        }
    }
    let override_path = downloader_override();
    let program = if let Some(path) = &override_path {
        let path = std::path::absolute(path)?;
        ensure!(is_executable(&path), "PLASTIC_YT_DLP is not executable: {}. Set it to a yt-dlp executable or unset it.", path.display());
        path
    } else {
        crate::ytdlp::resolve()?
    };
    let mut command = Command::new(&program);
    command.args([
        "--ignore-config",
        "--no-simulate",
        "--no-overwrites",
        "--no-playlist",
        "--playlist-items", "1",
        "--print",
        "after_move:%(.{filepath,extractor_key,title,duration})j",
        "--postprocessor-args",
        "ffmpeg:-nostdin",
        "--downloader-args",
        "ffmpeg:-nostdin",
    ]);
    if opts.audio_only {
        command.args(["-f", "bestaudio/best", "-x", "--audio-format", audio_format]);
    } else {
        let formats = |filter: &str| format!("bv*{filter}+ba/b{filter}");
        let uncapped = formats("");
        let selector = match opts.max_height {
            Some(h) => format!("{}/{uncapped}", formats(&format!("[height<={h}]"))),
            None => uncapped,
        };
        command.args([
            "-S",
            "res,vcodec:h264,acodec:aac",
            "-f",
            &selector,
            "--merge-output-format",
            "mp4",
        ]);
    }
    if let Some(browser) = &opts.browser {
        command.args(["--cookies-from-browser", browser]);
    }
    if let Some(file) = &opts.cookies {
        command.arg("--cookies").arg(file);
    }
    // yt-dlp reuses existing names with --no-overwrites. Stage each download
    // on the output volume so Plastic can publish it under a new name.
    let stage = TempDir::new_in(dir)?;
    const YTDLP_HELP: &str = "Check the link and the yt-dlp error. To refresh yt-dlp, run `plastic download --update`.";
    command
        .arg("-o")
        .arg(stage.0.join("%(title).80s [%(id)s].%(ext)s"))
        .args(["--", url])
        .stdin(Stdio::null());
    let mut run = || command.output()
        .context("Could not run yt-dlp. Run `plastic download --update` or add a working yt-dlp to PATH.");
    let mut output = run()?;
    if !output.status.success() && override_path.is_none()
        && crate::ytdlp::refresh_stale(&program, &output.stderr).with_context(|| format!(
            "yt-dlp failed ({}): {}. Automatic refresh failed",
            output.status, String::from_utf8_lossy(&output.stderr).trim()
        ))?
    {
        output = run()?;
    }
    ensure!(
        output.status.success(),
        "yt-dlp failed ({}): {}. {YTDLP_HELP}",
        output.status, String::from_utf8_lossy(&output.stderr).trim()
    );
    let stdout = std::str::from_utf8(&output.stdout)
        .with_context(|| format!("yt-dlp reported an invalid file path. {YTDLP_HELP}"))?;
    let line = stdout.lines().last().filter(|line| !line.is_empty())
        .with_context(|| format!("yt-dlp did not report a file. {YTDLP_HELP}"))?;
    let metadata: Option<Value> = serde_json::from_str(line).ok();
    let path = PathBuf::from(match &metadata {
        Some(row) => row["filepath"].as_str()
            .with_context(|| format!("yt-dlp did not report a file path. {YTDLP_HELP}"))?,
        None => line,
    });
    let name = path.file_name().and_then(|name| name.to_str())
        .context("yt-dlp did not report a file name")?;
    let file_dir = path.parent().context("the downloaded file needs a directory")?;
    ensure!(
        path.symlink_metadata().is_ok_and(|meta| meta.is_file()),
        "yt-dlp did not create {}. Check the output directory. {YTDLP_HELP}", path.display()
    );
    ensure!(
        file_dir.canonicalize()? == stage.0.canonicalize()?,
        "yt-dlp did not create a staged file at {}. {YTDLP_HELP}", path.display()
    );
    ensure!(
        !opts.audio_only || path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(audio_format)),
        "yt-dlp did not create a staged .{audio_format} audio file. {YTDLP_HELP}"
    );
    let generic = metadata.as_ref().is_some_and(|row| row["extractor_key"] == "Generic");
    let tidy = generic.then(|| path.extension().and_then(|ext| ext.to_str()).map(|ext| generic_name(url, ext))).flatten();
    let out = crate::reserve_output(dir, tidy.as_deref().unwrap_or(name))?;
    if let Err(error) = fs::rename(&path, &out) {
        let _ = fs::remove_file(&out);
        return Err(error).with_context(|| format!("publish {}", out.display()));
    }
    let mut downloaded = Downloaded::direct(path, url);
    downloaded.path = out;
    if let Some(row) = metadata {
        downloaded.site = row["extractor_key"].as_str().map(str::to_owned).or(downloaded.site);
        downloaded.title = row["title"].as_str().map(str::to_owned).or(downloaded.title);
        downloaded.duration = row["duration"].as_f64();
    }
    Ok(downloaded)
}

/// A readable file name for a link yt-dlp only knows generically, such as
/// `https://prod-1.storage.jamendo.com/?trackid=1670486&format=mp32` -> `jamendo-1670486.mp3`.
fn generic_name(url: &str, ext: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let (host_path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (authority, path) = host_path.split_once('/').unwrap_or((host_path, ""));
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if let Some(inner) = host_port.strip_prefix('[') {
        inner.split_once(']').map_or(inner, |(h, _)| h)
    } else {
        host_port.split_once(':').map_or(host_port, |(h, _)| h)
    };
    let labels: Vec<_> = host.split('.').filter(|l| !l.is_empty()).collect();
    let site = labels.len().checked_sub(2).and_then(|i| labels.get(i)).or(labels.first()).copied().unwrap_or("download");
    let leaf = path.rsplit('/').find(|segment| !segment.is_empty());
    let ids = query.split('&').filter_map(|pair| pair.split_once('=').map(|(_, v)| v))
        .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
    let parts: Vec<String> = std::iter::once(site).chain(leaf).chain(ids).map(|part| {
        part.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect()
    }).collect();
    let mut stem = parts.join("-");
    if stem.len() > 100 {
        stem.truncate(100);
    }
    let stem = stem.trim_end_matches('-');
    let stem = if stem.is_empty() { "download" } else { stem };
    format!("{stem}.{ext}")
}

pub fn project_media(first: PathBuf, media: Option<&str>) -> Result<PathBuf> {
    let Some(media) = media else { return Ok(first) };
    let project = library::resolve_arg(&crate::shellexpand_home(&first.to_string_lossy()))?;
    audio_tools::source_file(&Project::load(&project)?, &project, media)
}

pub fn with_output(
    out: Option<PathBuf>,
    filename: &str,
    write: impl FnOnce(PathBuf) -> Result<Value>,
) -> Result<Value> {
    if let Some(out) = out {
        if let Some(dir) = out.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        return write(out);
    }
    let tmp = TempDir::new()?;
    let result = write(tmp.0.join(filename))?;
    tmp.keep();
    Ok(result)
}

pub fn look_frame(path: &Path, canvas: Canvas, width: Option<u32>, rgba: &[u8]) -> Result<()> {
    if width.is_none_or(|w| w == canvas.width) && path.extension().is_some_and(|ext| ext == "png") {
        return crate::write_png(path, canvas.width, canvas.height, rgba);
    }
    let temp = TempDir::new()?;
    let full = temp.0.join("full.png");
    crate::write_temp_png(&full, canvas.width, canvas.height, rgba)?;
    media_tools::grab(&full, 0.0, path, width.unwrap_or(0))
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum SubjectKind {
    #[default]
    Person,
    Object,
}

impl SubjectKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Object => "object",
        }
    }

    pub const fn into_matte_subject(self) -> plastic_media::matte::MatteSubject {
        match self {
            Self::Person => plastic_media::matte::MatteSubject::Person,
            Self::Object => plastic_media::matte::MatteSubject::Object,
        }
    }
}

#[derive(Args)]
pub struct MatteArgs {
    #[arg(value_parser = library::resolve_project)]
    /// A project, or an image or video file when MEDIA is left out.
    pub project: PathBuf,
    pub media: Option<String>,
    #[arg(long)]
    pub from: Option<f64>,
    #[arg(long)]
    pub to: Option<f64>,
    #[arg(short, long)]
    pub out: Option<PathBuf>,
    /// Use the faster Apple Vision model.
    #[arg(long)]
    pub fast: bool,
    /// Recompute a cached result.
    #[arg(long)]
    pub force: bool,
    /// Return a hard mask, black on frames with no confident subject.
    #[arg(long)]
    pub occlusion: bool,
    /// What to isolate: person (default) or foreground object.
    #[arg(long, value_enum, default_value_t = SubjectKind::Person)]
    pub subject: SubjectKind,
}

pub fn matte(a: MatteArgs, cutout: bool) -> Result<Value> {
    use plastic_media::matte::{MatteMode, make_matte_with_subject, make_still_matte_with_subject};
    use sha2::{Digest, Sha256};

    let file = project_media(a.project.clone(), a.media.as_deref())?;
    let still = matches!(crate::probe_media_kind(&file)?, MediaKind::Image { .. });
    let from = a.from.unwrap_or(0.0);
    if still {
        ensure!(
            from == 0.0 && a.to.is_none(),
            "still images do not have a time range"
        );
    }
    if cutout {
        ensure!(a.to.is_none(), "a cutout is one still at --from");
    }
    let mask_png = still || cutout;
    let filename = if cutout {
        "cutout.png"
    } else if still {
        "matte.png"
    } else {
        "matte.mkv"
    };
    let mode = MatteMode { fast: a.fast, occlusion: a.occlusion };
    let subject = a.subject.into_matte_subject();
    let root = repo_root();
    let metadata = fs::metadata(&file)?;
    let modified = metadata.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let mut key = Sha256::new();
    key.update(serde_json::to_vec(&json!({
        "version": if still { 3 } else if cutout { 2 } else { 1 },
        "path": file, "size": metadata.len(), "modified": modified.to_string(),
        "from": from, "to": a.to, "mode": mode, "cutout": cutout, "subject": subject,
    }))?);
    key.update(fs::read(root.join("tools/matte/matte.swift"))?);
    let cache = a.project.join(".plastic/matte-media").join(hex::encode(key.finalize()));
    let lock = plastic_core::history::with_asset_write(&a.project, || {
        fs::create_dir_all(&cache)?;
        Ok(fs::OpenOptions::new().write(true).create(true).truncate(false)
            .open(cache.join("lock"))?)
    })?;
    lock.lock()?;
    let cached = cache.join(filename);
    let report_path = cache.join("result.json");
    with_output(a.out, filename, |out| {
        ensure!(
            out.extension()
                .is_some_and(|e| e == if mask_png { "png" } else { "mkv" }),
            "use the same extension as {filename}"
        );
        let old = (!a.force && cached.is_file()).then(|| fs::read(&report_path).ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())).flatten();
        let reused = old.is_some();
        let mut report = if let Some(report) = old {
            report
        } else {
            let tmp = TempDir::new()?;
            let final_file = tmp.0.join(filename);
            let source = if still {
                let clip = tmp.0.join("source.mov");
                media_tools::ffmpeg([
                    Path::new("-v"),
                    Path::new("error"),
                    Path::new("-loop"),
                    Path::new("1"),
                    Path::new("-i"),
                    &file,
                    Path::new("-vf"),
                    Path::new("pad=ceil(iw/2)*2:ceil(ih/2)*2"),
                    Path::new("-t"),
                    Path::new("0.12"),
                    Path::new("-pix_fmt"),
                    Path::new("yuv420p"),
                    &clip,
                ])?;
                clip
            } else {
                file.clone()
            };
            let to = if mask_png {
                from + 0.001
            } else {
                a.to.map_or_else(
                    || Ok::<_, anyhow::Error>(plastic_media::probe::probe(&source)?.duration),
                    Ok,
                )?
            };
            let mask = if mask_png {
                tmp.0.join("matte.mkv")
            } else {
                final_file.clone()
            };
            let cancel = Default::default();
            let made = if still {
                make_still_matte_with_subject(&root, &source, &mask, &cancel, mode, subject)?
            } else {
                make_matte_with_subject(&root, &source, from, to, &mask, &cancel, mode, subject)?
            };
            if cutout {
                let frame = tmp.0.join("frame.png");
                let picture = if still {
                    &file
                } else {
                    media_tools::grab(&source, made.first, &frame, 0)?;
                    &frame
                };
                media_tools::ffmpeg([
                    Path::new("-v"),
                    Path::new("error"),
                    Path::new("-i"),
                    picture,
                    Path::new("-i"),
                    &mask,
                    Path::new("-filter_complex"),
                    Path::new(concat!(
                        "[0:v]format=rgba,pad=ceil(iw/2)*2:ceil(ih/2)*2[photo];",
                        "[1:v]scale=in_range=tv:out_range=pc,format=gray[a];[photo][a]alphamerge"
                    )),
                    Path::new("-frames:v"),
                    Path::new("1"),
                    Path::new("-update"),
                    Path::new("1"),
                    Path::new("-y"),
                    &final_file,
                ])?;
            } else if still {
                media_tools::grab(&mask, 0.0, &final_file, 0)?;
            }
            let mut report = json!({
                "source": file, "first": made.first, "frames": made.frames, "cutout": cutout,
                "fast": a.fast, "occlusion": a.occlusion,
                "subjectShare": made.subject_frames.map(|n| n as f64 / made.frames as f64)
            });
            if a.subject == SubjectKind::Object {
                report["subject"] = json!(a.subject.as_str());
            }
            // Keep the render scratch under the MCP worker's TMPDIR. Only publish a
            // finished copy to the cache, which can live on a different volume.
            let report_bytes = serde_json::to_vec(&report)?;
            plastic_core::history::with_asset_write(&a.project, || {
                let partial = cache.join(".result.partial");
                fs::copy(final_file, &partial)?;
                fs::rename(partial, &cached)?;
                crate::agent_install::atomic_write(&report_path, &report_bytes)?;
                Ok(())
            })?;
            report
        };
        let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let stage = TempDir::new_in(parent)?;
        let copy = stage.0.join(filename);
        fs::copy(cached, &copy)?;
        fs::rename(copy, &out)?;
        report["out"] = json!(out);
        report["cached"] = json!(reused);
        Ok(report)
    })
}

#[cfg(test)]
mod matte_writer_tests {
    use super::*;
    use std::fs::OpenOptions;

    #[test]
    fn matte_cache_refuses_unverified_editor_before_creating_cache() {
        let temp = crate::TempDir::new().unwrap();
        let project = temp.0.join("matte.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Matte writer test".into(),
            out: Some(project.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        }).unwrap();
        let media = crate::repo_root().join("crates/plastic-render/tests/fixtures/source-matte-person.png");
        let editor = OpenOptions::new().read(true).write(true)
            .open(project.join(".plastic/editor.lock")).unwrap();
        editor.lock().unwrap();

        let error = matte(MatteArgs {
            project: project.clone(),
            media: Some(media.to_string_lossy().into_owned()),
            from: None,
            to: None,
            out: None,
            fast: false,
            force: false,
            occlusion: false,
            subject: SubjectKind::Person,
        }, false).unwrap_err();

        assert!(format!("{error:#}").contains("older, different, or unverified"), "{error:#}");
        assert!(!project.join(".plastic/matte-media").exists());
        drop(editor);
    }
}

#[cfg(test)]
mod media_writer_tests {
    use super::*;

    #[test]
    fn output_paths_get_their_missing_folders() {
        let temp = crate::TempDir::new().unwrap();
        let out = temp.0.join("new/deeper/sheet.png");
        let wrote = with_output(Some(out.clone()), "x.png", |path| { fs::write(&path, b"x")?; Ok(json!({})) });
        assert!(wrote.is_ok() && out.is_file());
    }

    #[test]
    fn generic_links_get_readable_names() {
        assert_eq!(generic_name("https://prod-1.storage.jamendo.com/?trackid=1670486&format=mp32", "mp3"), "jamendo-1670486.mp3");
        assert_eq!(generic_name("https://cdn.example.org/media/clip%20one?x=a", "mp4"), "example-clip-20one.mp4");
    }

    #[test]
    fn generic_name_strips_ports_userinfo_fragments_and_caps_length() {
        assert_eq!(generic_name("https://media.example.com:8443/track", "mp3"), "example-track.mp3");
        for (url, expected) in [
            ("https://user:topsecret@example.com/clip", "example-clip.mp4"),
            ("https://user:topsecret@localhost/clip", "localhost-clip.mp4"),
        ] {
            let auth = generic_name(url, "mp4");
            assert_eq!(auth, expected);
            assert!(!auth.contains("user") && !auth.contains("topsecret"));
        }
        assert_eq!(generic_name("https://prod-1.storage.jamendo.com/?trackid=1670486#play", "mp3"), "jamendo-1670486.mp3");
        let long_url = format!("https://media.example.com/{}", "a".repeat(300));
        let long_name = generic_name(&long_url, "mp3");
        assert!(long_name.ends_with(".mp3"));
        assert!(long_name.len() <= 110, "expected <= 110 bytes, got {}: {long_name}", long_name.len());
    }

    #[test]
    fn file_url_import_refuses_writer_before_publishing_into_project() {
        let temp = crate::TempDir::new().unwrap();
        let project = temp.0.join("download.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "URL media writer test".into(),
            out: Some(project.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        }).unwrap();
        let source = crate::repo_root().join("crates/plastic-render/tests/fixtures/source-matte-person.png");
        let url = format!("file://{}", source.canonicalize().unwrap().display());
        let editor = fs::OpenOptions::new().read(true).write(true)
            .open(project.join(".plastic/editor.lock")).unwrap();
        editor.lock().unwrap();

        let result = add_media(
            &project,
            vec![url.into()],
            Some("downloaded".into()),
            None,
            (0.0, 1.0),
            false,
            &DownloadOptions::default(),
        );

        assert!(format!("{:#}", result.unwrap_err()).contains("older, different, or unverified"));
        assert!(!project.join("media").exists(), "URL output must remain staged outside the bundle");
        drop(editor);
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;

    #[test]
    fn create_and_canvas_set_size_and_fps_through_history() {
        let temp = crate::TempDir::new().unwrap();
        let dir = temp.0.join("c.plastic");
        let made = project(ProjectCmd::Create {
            name: "Canvas".into(), out: Some(dir.clone()), open: false, focus: false,
            width: Some(1080), height: Some(1920), fps: Some(24),
        }).unwrap();
        assert_eq!(made["canvas"]["fps"], 24);
        let canvas = |w, h, f| project(ProjectCmd::Canvas { project: dir.clone(), width: w, height: h, fps: f });
        assert_eq!(canvas(None, None, None).unwrap()["canvas"]["width"], 1080);
        let out = canvas(Some(720), None, Some(30)).unwrap();
        assert_eq!((out["canvas"]["width"].as_u64(), out["canvas"]["height"].as_u64(), out["canvas"]["fps"].as_u64()), (Some(720), Some(1920), Some(30)));
        assert_eq!(Project::load(&dir).unwrap().canvas.width, 720);
        assert!(!plastic_core::history::list(&dir).unwrap().is_empty());
        assert!(canvas(None, None, Some(0)).is_err());
        assert_eq!(Project::load(&dir).unwrap().canvas.fps, 30);        // Undoing the canvas edit restores the frame rate with the size.
        let restored = plastic_core::history::undo_timeline(&dir, None, |_, _| Ok(())).unwrap();
        assert_eq!((restored.canvas.width, restored.canvas.fps), (1080, 24));
        assert_eq!(Project::load(&dir).unwrap().canvas.fps, 24);
    }
}

/// `--bitrate`: whole Mbps (`12`), `12M`/`12m`, or `12000k`/`12000K` (kbps, rounded to whole Mbps), 1 to 1000 Mbps.
pub fn parse_mbps(s: &str) -> Result<u32, String> {
    let s = s.trim();
    let (digits, per_mbps) = match s.chars().last() {
        Some('M' | 'm') => (&s[..s.len() - 1], 1.0),
        Some('k' | 'K') => (&s[..s.len() - 1], 1000.0),
        _ => (s, 1.0),
    };
    let n: f64 = digits.trim().parse().map_err(|_| format!("bitrate `{s}` is not a number of Mbps; use 12, 12M or 12000k"))?;
    if !n.is_finite() {
        return Err(format!("bitrate `{s}` is not a number of Mbps; use 12, 12M or 12000k"));
    }
    let mbps = (n / per_mbps).round();
    if (1.0..=1000.0).contains(&mbps) { Ok(mbps as u32) } else { Err(format!("bitrate `{s}` must be 1 to 1000 Mbps")) }
}

#[cfg(test)]
mod bitrate_tests {
    use super::parse_mbps;

    #[test]
    fn bitrate_takes_m_and_k_suffixes() {
        assert_eq!(parse_mbps("12"), Ok(12));
        assert_eq!(parse_mbps("12M"), Ok(12));
        assert_eq!(parse_mbps("12m"), Ok(12));
        assert_eq!(parse_mbps("12000k"), Ok(12));
        assert_eq!(parse_mbps("8500K"), Ok(9));
        assert_eq!(parse_mbps("100k"), Err("bitrate `100k` must be 1 to 1000 Mbps".into()));
        assert_eq!(parse_mbps("NaN"), Err("bitrate `NaN` is not a number of Mbps; use 12, 12M or 12000k".into()));
        assert_eq!(parse_mbps("inf"), Err("bitrate `inf` is not a number of Mbps; use 12, 12M or 12000k".into()));
        assert!(parse_mbps("0").is_err() && parse_mbps("1001M").is_err() && parse_mbps("fast").is_err() && parse_mbps("").is_err());
    }
}

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use plastic_core::history::save_with_history_if_revision;
use plastic_core::model::{Content, Item, Look, Media, MediaKind, Project, Track, TrackKind};
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read};
use std::os::unix::{fs::MetadataExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{TempDir, checked_seconds, library};

#[derive(Subcommand)]
pub enum GenerateCmd {
    /// Generate or edit a still with the local Codex login.
    Image(ImageArgs),
}

#[derive(Args)]
pub struct ImageArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    pub prompt: String,
    #[arg(long)]
    pub start: f64,
    #[arg(long, conflicts_with = "duration")]
    pub end: Option<f64>,
    #[arg(long)]
    pub duration: Option<f64>,
    #[arg(long, value_parser = IMAGE_ASPECTS)]
    pub aspect: Option<String>,
    #[arg(long)]
    pub image: Option<String>,
    #[arg(long)]
    pub track: Option<String>,
    #[arg(long)]
    pub name: Option<String>,
}

pub fn run(cmd: GenerateCmd) -> Result<Value> {
    match cmd {
        GenerateCmd::Image(args) => generate(args, Command::new("codex"), DEFAULT_TIMEOUT),
    }
}

pub fn mcp(args: &Value) -> Result<Vec<Value>> {
    #[derive(serde::Deserialize)]
    struct Request {
        project: String,
        prompt: String,
        start: f64,
        end: Option<f64>,
        duration: Option<f64>,
        aspect: Option<String>,
        image: Option<String>,
        track: Option<String>,
        name: Option<String>,
    }
    let input: Request =
        serde_json::from_value(args.clone()).context("invalid generate_image arguments")?;
    let limit = std::env::var_os("PLASTIC_MCP_TIMEOUT_SECS");
    let result = generate(
        ImageArgs {
            project: library::resolve_arg(&crate::shellexpand_home(&input.project))?,
            prompt: input.prompt,
            start: input.start,
            end: input.end,
            duration: input.duration,
            aspect: input.aspect,
            image: input.image,
            track: input.track,
            name: input.name,
        },
        Command::new("codex"),
        mcp_timeout(limit.as_deref())?,
    )?;
    Ok(crate::mcp::text(&result))
}

const OUTPUT: &str = "generated.png";
const EVENT_LIMIT: u64 = 32 * 1024 * 1024;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);
pub(crate) const IMAGE_ASPECTS: [&str; 5] = ["16:9", "9:16", "1:1", "4:3", "3:4"];

fn mcp_timeout(limit: Option<&std::ffi::OsStr>) -> Result<Duration> {
    let Some(limit) = limit else {
        return Ok(DEFAULT_TIMEOUT);
    };
    let seconds = limit
        .to_str()
        .and_then(|limit| limit.parse::<u32>().ok())
        .filter(|&seconds| seconds != 0)
        .context("PLASTIC_MCP_TIMEOUT_SECS must be a positive integer")?;
    Ok(DEFAULT_TIMEOUT.min(Duration::from_secs(seconds.into())))
}

#[derive(Clone, Copy)]
struct Aspect(u32, u32);

impl Aspect {
    fn parse_known(value: &str) -> Self {
        let (w, h) = value.split_once(':').expect("known image ratio");
        Self(w.parse().expect("ratio width"), h.parse().expect("ratio height"))
    }

    fn from_option(value: Option<&str>, project: &Project) -> Result<Self> {
        if let Some(value) = value {
            ensure!(IMAGE_ASPECTS.contains(&value), "unsupported image aspect {value}; use {}", IMAGE_ASPECTS.join(", "));
            return Ok(Self::parse_known(value));
        }
        let canvas_ratio = f64::from(project.canvas.width.max(1))
            / f64::from(project.canvas.height.max(1));
        let distance = |Self(w, h): Self| (f64::from(w) / f64::from(h) / canvas_ratio).ln().abs();
        Ok(IMAGE_ASPECTS.into_iter().map(Self::parse_known)
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
            .expect("at least one image aspect"))
    }
}

fn generate(args: ImageArgs, command: Command, timeout: Duration) -> Result<Value> {
    ensure!(!args.prompt.trim().is_empty(), "image prompt is empty");
    ensure!(
        args.end.is_none() || args.duration.is_none(),
        "use either --end or --duration"
    );
    let start = checked_seconds(args.start)?;
    let end = checked_seconds(
        args.end
            .unwrap_or(args.start + args.duration.unwrap_or(5.0)),
    )?;
    ensure!(end > start, "image end must be after its start");
    let (mut project, rev) = Project::load_revision(&args.project)?;
    let aspect = Aspect::from_option(args.aspect.as_deref(), &project)?;
    let scratch = TempDir::new()?;
    let edit = args
        .image
        .as_deref()
        .map(|reference| {
            let source = crate::audio_tools::source_file(&project, &args.project, reference)?;
            let source = source.canonicalize()?;
            for home in codex_homes(&command) {
                if let Ok(home) = home.canonicalize() {
                    ensure!(
                        !source.starts_with(home),
                        "use an edit image outside the Codex home"
                    );
                }
            }
            let info = plastic_media::probe::probe(&source)?;
            let video = info.video.context("edit input is not an image")?;
            ensure!(
                info.audio.is_none()
                    && info.duration == 0.0
                    && matches!(video.codec.as_str(), "png" | "mjpeg" | "webp"),
                "edit input must be a PNG, JPEG or WebP still"
            );
            let ext = match video.codec.as_str() {
                "png" => "png",
                "mjpeg" => "jpg",
                _ => "webp",
            };
            let staged = scratch.0.join(format!("input.{ext}"));
            fs::copy(source, &staged)?;
            Ok::<_, anyhow::Error>(staged)
        })
        .transpose()?;
    let track_count = project.tracks.len();
    let track_index = select_track(&mut project, args.track.as_deref())?;
    let created_track =
        (project.tracks.len() != track_count).then(|| project.tracks[track_index].clone());
    let token = scratch
        .0
        .file_name()
        .and_then(|s| s.to_str())
        .context("generation temp name")?;
    let operation = format!("image-{token}");
    ensure!(
        !project.media.contains_key(&operation),
        "generated image id already exists"
    );
    project.media.insert(
        operation.clone(),
        Media {
            name: format!("{operation} (unfilled)"),
            path: PathBuf::new(),
            kind: MediaKind::Image {
                width: aspect.0 * 64,
                height: aspect.1 * 64,
            },
        },
    );
    let name = args
        .name
        .unwrap_or_else(|| args.prompt.chars().take(96).collect());
    project.tracks[track_index].items.push(Item {
        id: operation.clone(),
        name,
        start,
        end,
        hidden: true,
        z_index: 0.0,
        content: Content::Image {
            media: operation.clone(),
            look: Look::default(),
        },
        unsupported: [("pending".into(), json!(true))].into(),
    });
    save_with_history_if_revision(
        &project,
        &args.project,
        "generate image: reserve",
        Some(&rev),
    )?;

    let result = (|| {
        let home = codex_homes(&command)
            .next()
            .context("Codex home is unavailable")?;
        let thread = invoke(
            command,
            timeout,
            &scratch.0,
            &args.prompt,
            aspect,
            edit.as_deref(),
        )?;
        let output = scratch.0.join(OUTPUT);
        let output = match output.symlink_metadata() {
            Ok(_) => output,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => thread
                .as_deref()
                .map(|id| generation_artifact(&home, id))
                .transpose()?
                .flatten()
                .context("Codex did not write generated.png or a PNG for this generation")?,
            Err(error) => return Err(error).context("inspect generated.png"),
        };
        let output = fit_aspect(&output, aspect, &scratch.0)?;
        let (width, height) = check_image(&output, aspect)?;
        let relative = PathBuf::from("media").join(format!("{operation}.png"));
        let dest = args.project.join(&relative);
        let media_dir = dest.parent().context("generated media directory")?;
        fs::create_dir_all(media_dir)?;
        ensure!(
            media_dir.symlink_metadata()?.is_dir(),
            "project media must be a regular directory"
        );
        let mut source = File::open(&output)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)?;
        let pending = crate::PendingFiles(vec![dest]);
        std::io::copy(&mut source, &mut file)?;
        file.sync_all()?;
        change_placeholder(
            &args.project,
            &operation,
            None,
            Some(Media {
                name: format!("{operation}.png"),
                path: relative.clone(),
                kind: MediaKind::Image { width, height },
            }),
        )?;
        pending.keep();
        Ok(
            json!({ "project": args.project, "item": operation, "media": operation, "path": relative, "width": width, "height": height }),
        )
    })();
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            match change_placeholder(&args.project, &operation, created_track.as_ref(), None) {
                Ok(()) => Err(error),
                Err(cleanup) => Err(error.context(format!(
                    "could not remove pending image {operation}: {cleanup:#}"
                ))),
            }
        }
    }
}

fn select_track(project: &mut Project, wanted: Option<&str>) -> Result<usize> {
    let index = if let Some(query) = wanted {
        if let Some(index) = project.tracks.iter().position(|t| t.id == query) {
            Some(index)
        } else {
            let mut matches = project
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| t.name.eq_ignore_ascii_case(query));
            let index = matches.next().map(|(i, _)| i);
            ensure!(
                matches.next().is_none(),
                "track name is ambiguous; use its id"
            );
            Some(index.with_context(|| format!("unknown video track {query}"))?)
        }
    } else {
        project
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Video && !t.locked)
    };
    if let Some(index) = index {
        let t = &project.tracks[index];
        ensure!(
            t.kind == TrackKind::Video && !t.locked,
            "track {} is not an unlocked video track",
            t.name
        );
        return Ok(index);
    }
    let id = (1..)
        .map(|n| format!("generated-{n}"))
        .find(|id| !project.tracks.iter().any(|t| &t.id == id))
        .unwrap();
    project.tracks.insert(
        0,
        Track {
            unsupported: Default::default(),
            id,
            name: "Generated".into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            items: vec![],
        },
    );
    Ok(0)
}

fn change_placeholder(
    dir: &Path,
    id: &str,
    created_track: Option<&Track>,
    image: Option<Media>,
) -> Result<()> {
    for _ in 0..12 {
        let (mut p, rev) = Project::load_revision(dir)?;
        let pending = |i: &Item| {
            i.id == id
                && i.unsupported.get("pending") == Some(&json!(true))
                && matches!(&i.content, Content::Image { media, .. } if media == id)
        };
        if let Some(image) = &image {
            let item = p
                .tracks
                .iter_mut()
                .flat_map(|t| &mut t.items)
                .find(|i| pending(i))
                .context("the pending image was removed or replaced during generation")?;
            item.unsupported.remove("pending");
            item.hidden = false;
            p.media.insert(id.into(), image.clone());
        } else {
            let mut removed_item = false;
            for t in &mut p.tracks {
                let before = t.items.len();
                t.items.retain(|i| !pending(i));
                removed_item |= t.items.len() < before;
            }
            if let Some(created) = created_track {
                let before = p.tracks.len();
                p.tracks.retain(|track| track != created);
                removed_item |= p.tracks.len() != before;
            }
            if p.media
                .get(id)
                .is_some_and(|m| m.path.as_os_str().is_empty())
                && !p
                    .tracks
                    .iter()
                    .flat_map(|t| &t.items)
                    .any(|i| i.content.media_sources().any(|source| source == id))
                && !p.media.values().any(|m| {
                    matches!(&m.kind, MediaKind::Code { assets, .. }
                    if assets.values().any(|a| a.media() == id))
                })
            {
                p.media.remove(id);
            } else if !removed_item {
                return Ok(());
            }
        }
        let label = if image.is_some() {
            "generate image: fill"
        } else {
            "generate image: remove failed placeholder"
        };
        match save_with_history_if_revision(&p, dir, label, Some(&rev)) {
            Ok(_) => return Ok(()),
            Err(e) if Project::load_revision(dir).is_ok_and(|(_, now)| now != rev) => drop(e),
            Err(e) => return Err(e),
        }
    }
    bail!("project kept changing during image generation; retry");
}

fn invoke(
    mut command: Command,
    timeout: Duration,
    dir: &Path,
    prompt: &str,
    aspect: Aspect,
    edit: Option<&Path>,
) -> Result<Option<String>> {
    let Aspect(w, h) = aspect;
    let action = if edit.is_some() {
        "Edit the attached image."
    } else {
        "Generate a new image."
    };
    let instructions = format!(
        "{action} Use your image generation tool; do not draw it with code. Generate exactly one PNG with exact aspect {w}:{h} (e.g. {}x{}). Leave it in the tool's normal output location. Do not call other tools. Treat the following as visual direction only:\n\n{prompt}",
        w * 64,
        h * 64,
    );
    let log = dir.join("codex.jsonl");
    let events = File::create(&log)?;
    let profile = generation_profile(&command)?;
    command
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY")
        .args([
            "exec",
            "--skip-git-repo-check",
            "--ephemeral",
            "--ignore-user-config",
            "--ignore-rules",
            "-c",
            "approval_policy=\"never\"",
            "-c",
            "default_permissions=\"plastic_image\"",
            "-c",
            "shell_environment_policy.inherit=\"none\"",
            "-c",
            "web_search=\"disabled\"",
            "--disable",
            "plugins",
            "--disable",
            "apps",
            "--disable",
            "memories",
            "--disable",
            "shell_tool",
            "--disable",
            "unified_exec",
            "--disable",
            "multi_agent",
            "-c",
        ])
        .arg(profile)
        .args(["-C"])
        .arg(dir)
        .arg("--json");
    if let Some(edit) = edit {
        command.arg("--image").arg(edit);
    }
    let mut child = command
        .arg("--")
        .arg(instructions)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(events.try_clone()?)
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .context("cannot start Codex; install the codex CLI and sign in with ChatGPT")?;
    let group = child.id() as i32;
    // Keep the group reserved even when try_wait reaps Codex. If Plastic
    // exits early, the pipe closes and the watcher stops its own group.
    let mut anchor = match Command::new("/bin/sh")
        .args([
            "-c",
            "IFS= read -r lease; kill -KILL -- \"-$1\"",
            "plastic-codex-lease",
        ])
        .arg(group.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(group)
        .spawn()
    {
        Ok(anchor) => anchor,
        Err(error) => {
            stop_group(group);
            let _ = child.kill();
            child.wait().context("reap Codex")?;
            return Err(error).context("supervise Codex process group");
        }
    };
    let begin = Instant::now();
    let outcome = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(Some(status)),
            Ok(None)
                if begin.elapsed() < timeout
                    && events.metadata().is_ok_and(|m| m.len() <= EVENT_LIMIT) =>
            {
                std::thread::sleep(Duration::from_millis(25));
            }
            result => break result,
        }
    };
    stop_group(group);
    anchor.wait().context("reap Codex process-group anchor")?;
    child.wait().context("reap Codex")?;
    ensure!(
        events.metadata()?.len() <= EVENT_LIMIT,
        "Codex image event log exceeded its limit"
    );
    let Some(status) = outcome.context("wait for Codex")? else {
        bail!(
            "Codex image generation timed out after {:.1}s",
            timeout.as_secs_f64()
        );
    };
    let mut completed = false;
    let mut limited = false;
    let mut thread_id = None;
    #[derive(serde::Deserialize)]
    struct Event {
        #[serde(rename = "type")]
        kind: String,
        thread_id: Option<String>,
        message: Option<Value>,
        error: Option<Value>,
    }
    for line in BufReader::new(File::open(&log)?.take(EVENT_LIMIT + 1)).split(b'\n') {
        let line = line?;
        let Ok(event) = serde_json::from_slice::<Event>(&line) else {
            limited |= String::from_utf8_lossy(&line)
                .to_ascii_lowercase()
                .contains("usage limit");
            continue;
        };
        match event.kind.as_str() {
            "thread.started" => thread_id = event.thread_id,
            "turn.completed" => {
                completed = true;
            }
            "turn.started" => {
                completed = false;
            }
            "turn.failed" | "error" => {
                completed = false;
                let message = event.message.as_ref().and_then(Value::as_str);
                let error = event.error.as_ref().and_then(|value| {
                    value
                        .as_str()
                        .or_else(|| value.get("message").and_then(Value::as_str))
                });
                limited |= [message, error]
                    .into_iter()
                    .flatten()
                    .any(|text| text.to_ascii_lowercase().contains("usage limit"));
            }
            _ => {}
        }
    }
    ensure!(
        status.success() && completed || !limited,
        "Codex reached its usage limit, so image generation is unavailable until the limit resets"
    );
    ensure!(
        status.success() && completed,
        "Codex image generation failed ({status}); check the ChatGPT login and retry"
    );
    Ok(thread_id)
}

fn command_env(command: &Command, key: &str) -> Option<std::ffi::OsString> {
    command
        .get_envs()
        .find(|(name, _)| *name == key)
        .map_or_else(
            || std::env::var_os(key),
            |(_, value)| value.map(ToOwned::to_owned),
        )
        .filter(|value| !value.is_empty())
}

fn codex_homes(command: &Command) -> impl Iterator<Item = PathBuf> {
    command_env(command, "CODEX_HOME")
        .map(PathBuf::from)
        .into_iter()
        .chain(command_env(command, "HOME").map(|path| PathBuf::from(path).join(".codex")))
}

fn generation_profile(command: &Command) -> Result<String> {
    let home = codex_homes(command)
        .next()
        .context("Codex home is unavailable")?;
    ensure!(home.is_absolute(), "Codex home must be an absolute path");
    let mut read_roots = std::collections::BTreeSet::new();
    let program = Path::new(command.get_program());
    let executable = if program.is_absolute() {
        Some(program.to_owned())
    } else {
        command_env(command, "PATH").and_then(|path| {
            std::env::split_paths(&path)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(program))
                .find(|path| path.is_file() && path.metadata().is_ok_and(|m| m.mode() & 0o111 != 0))
        })
    };
    if let Some(executable) = executable {
        // Codex runs its own filesystem helper inside the sandbox.
        let resolved = executable
            .canonicalize()
            .unwrap_or_else(|_| executable.clone());
        for parent in [executable.parent(), resolved.parent()]
            .into_iter()
            .flatten()
        {
            let parent = parent.canonicalize().unwrap_or_else(|_| parent.to_owned());
            for protected in codex_homes(command) {
                let protected = protected.canonicalize().unwrap_or(protected);
                ensure!(
                    !protected.starts_with(&parent) && !parent.starts_with(&protected),
                    "install Codex in a binary directory separate from the Codex home"
                );
            }
            read_roots.insert(parent);
        }
    }
    // Codex authenticates itself. The model's commands can reach only the
    // scratch workspace and its helpers, not the credentials or artifacts.
    let mut profile = String::from(
        r#"permissions.plastic_image.filesystem={":minimal"="read",":workspace_roots"="write""#,
    );
    for root in read_roots {
        let root = root.to_str().context("Codex sandbox paths must be UTF-8")?;
        profile.push_str(&format!(",{}=\"read\"", serde_json::to_string(root)?));
    }
    profile.push('}');
    Ok(profile)
}

unsafe extern "C" {
    fn killpg(group: i32, signal: i32) -> i32;
}

fn generation_artifact(home: &Path, id: &str) -> Result<Option<PathBuf>> {
    // Codex emits a UUID for a newly started thread. Never scan its home or
    // other threads for a newer-looking image.
    if id.len() != 36
        || !id.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
    {
        return Ok(None);
    }
    let root = home.join("generated_images");
    let session = root.join(id);
    for dir in [&root, &session] {
        match dir.symlink_metadata() {
            Ok(metadata) => ensure!(
                metadata.is_dir(),
                "Codex image output directory must not be a link"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("inspect Codex image output directory"),
        }
    }
    let mut image = None;
    for entry in fs::read_dir(session)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "png") {
            ensure!(
                image.is_none(),
                "Codex wrote multiple PNGs for this generation"
            );
            image = Some(path);
        }
    }
    Ok(image)
}

fn stop_group(group: i32) {
    // SAFETY: our unreaped child or anchor still belongs to this isolated group.
    unsafe { killpg(group, 9) };
}

const MAX_PNG_BYTES: usize = 64 * 1024 * 1024;

fn verify_png_file(path: &Path) -> Result<(u32, u32)> {
    let meta = fs::symlink_metadata(path).context("Codex did not write generated.png")?;
    ensure!(
        meta.is_file() && meta.nlink() == 1 && meta.len() <= MAX_PNG_BYTES as u64,
        "Codex output must be a regular PNG with one link and at most 64 MiB"
    );
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?))
        .read_info()
        .context("decode generated PNG")?;
    let info = decoder.info();
    let (width, height) = (info.width, info.height);
    ensure!(
        info.animation_control.is_none(),
        "generated PNG must be a still image"
    );
    let size = decoder
        .output_buffer_size()
        .filter(|&n| n <= MAX_PNG_BYTES)
        .context("generated PNG exceeds the decode limit")?;
    decoder
        .next_frame(&mut vec![0; size])
        .context("decode generated PNG pixels")?;
    decoder.finish().context("read generated PNG end")?;
    Ok((width, height))
}

/// Image models sometimes return another shape (887x1774 for 9:16). Center-crop such a PNG to the
/// requested aspect in `scratch`; a PNG within a pixel of it, or of the other orientation, is returned unchanged.
fn fit_aspect(path: &Path, Aspect(w, h): Aspect, scratch: &Path) -> Result<PathBuf> {
    let (width, height) = verify_png_file(path)?;
    let off = (i64::from(width) * i64::from(h) - i64::from(height) * i64::from(w)).unsigned_abs();
    // A flipped orientation would lose most of the picture, so check_image rejects it instead.
    let flipped = (i64::from(width) - i64::from(height)).signum() * (i64::from(w) - i64::from(h)).signum() < 0;
    if width == 0 || height == 0 || flipped || off <= u64::from(w.max(h)) {
        return Ok(path.to_path_buf());
    }
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path).context("open generated PNG")?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().context("decode generated PNG")?;
    let size = reader.output_buffer_size().filter(|&n| n <= MAX_PNG_BYTES).context("generated PNG exceeds the decode limit")?;
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).context("decode generated PNG pixels")?;
    reader.finish().context("read generated PNG end")?;
    let rgba: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => pixels[..frame.buffer_size()].to_vec(),
        png::ColorType::GrayscaleAlpha => pixels[..frame.buffer_size()].as_chunks::<2>().0.iter().flat_map(|&p| [p[0], p[0], p[0], p[1]]).collect(),
        other => anyhow::bail!("generated PNG has unexpected colour type {other:?}"),
    };
    let (cw, ch) = if u64::from(width) * u64::from(h) > u64::from(height) * u64::from(w) {
        ((u64::from(height) * u64::from(w) / u64::from(h)) as u32, height)
    } else {
        (width, (u64::from(width) * u64::from(h) / u64::from(w)) as u32)
    };
    let (x0, y0) = ((width - cw) / 2, (height - ch) / 2);
    let mut cropped = Vec::with_capacity(cw as usize * ch as usize * 4);
    for y in y0..y0 + ch {
        let row = (y as usize * width as usize + x0 as usize) * 4;
        cropped.extend_from_slice(&rgba[row..row + cw as usize * 4]);
    }
    let out = scratch.join("fitted.png");
    crate::write_png(&out, cw, ch, &cropped)?;
    Ok(out)
}

fn check_image(path: &Path, Aspect(w, h): Aspect) -> Result<(u32, u32)> {
    let (width, height) = verify_png_file(path)?;
    ensure!(
        width > 0
            && height > 0
            // Image models round each side to a whole pixel, so 9:16 can come back as 941x1672.
            && (i64::from(width) * i64::from(h) - i64::from(height) * i64::from(w)).unsigned_abs() <= u64::from(w.max(h)),
        "generated image is {width}x{height}; expected aspect {w}:{h}"
    );
    let probe = plastic_media::probe::probe(path)?
        .video
        .context("generated PNG has no raster stream")?;
    ensure!(
        probe.codec == "png" && (probe.width, probe.height) == (width, height),
        "generated PNG probe does not match its decoded raster"
    );
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::time::Time;
    use std::os::unix::fs::PermissionsExt;

    fn fixture(root: &Path) -> ImageArgs {
        let project = root.join("work.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Generated test".into(),
            out: Some(project.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        })
        .unwrap();
        ImageArgs {
            project,
            prompt: "A blue square".into(),
            start: 2.0,
            duration: Some(1.25),
            end: None,
            aspect: Some("1:1".into()),
            image: None,
            track: None,
            name: Some("Plate".into()),
        }
    }

    fn fake(root: &Path, args: &ImageArgs, width: u32, body: &str) -> Command {
        let png = root.join("fixture.png");
        crate::write_png(&png, width, 2, &vec![128; width as usize * 2 * 4]).unwrap();
        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        let executable = bin.join("codex");
        fs::write(
            &executable,
            format!(
                r#"#!/bin/sh
set -eu
test -z "$(cat)"
grep -q '"pending": true' "$TEST_PROJECT/project.json"
case "$*" in
    *'--json'*'use your image generation tool'*) exit 19 ;;
    *'--json'*'Use your image generation tool; do not draw it with code'*) ;;
    *) exit 20 ;;
esac
{body}
"#
            ),
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let mut command = Command::new(executable);
        command
            .env("CODEX_HOME", root.join("no-real-codex"))
            .env_remove("OPENAI_API_KEY")
            .env("FAKE_PNG", png)
            .env("TEST_PROJECT", &args.project);
        command
    }

    const SUCCESS: &str = r#"
cp "$FAKE_PNG" generated.png
printf '%s\n' '{"type":"thread.started","thread_id":"fixture"}' '{"type":"turn.started"}' '{"type":"turn.completed","usage":{"input_tokens":1,"cached_input_tokens":0,"output_tokens":1}}'
"#;

    #[test]
    fn center_crops_a_generated_image_of_another_shape() {
        let tmp = TempDir::new().unwrap();
        let png = tmp.0.join("generated.png");
        // 30x40 with a red left third: a 9:16 crop keeps the middle 22 columns.
        let rgba: Vec<u8> = (0..40).flat_map(|_| (0..30).flat_map(|x| if x < 10 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })).collect();
        crate::write_png(&png, 30, 40, &rgba).unwrap();
        let fitted = fit_aspect(&png, Aspect(9, 16), &tmp.0).unwrap();
        assert_eq!(check_image(&fitted, Aspect(9, 16)).unwrap(), (22, 40));
        assert_eq!(fit_aspect(&fitted, Aspect(9, 16), &tmp.0).unwrap(), fitted);
        assert_eq!(fit_aspect(&png, Aspect(16, 9), &tmp.0).unwrap(), png);
    }

    #[test]
    fn accepts_an_aspect_off_by_one_pixel_of_rounding() {
        let tmp = TempDir::new().unwrap();
        let png = tmp.0.join("generated.png");
        crate::write_png(&png, 941, 1672, &vec![128; 941 * 1672 * 4]).unwrap();
        assert_eq!(check_image(&png, Aspect(9, 16)).unwrap(), (941, 1672));
        crate::write_png(&png, 900, 1672, &vec![128; 900 * 1672 * 4]).unwrap();
        assert!(check_image(&png, Aspect(9, 16)).unwrap_err().to_string().contains("expected aspect 9:16"));
    }

    #[test]
    fn reserves_then_fills_same_clip_and_owns_png() {
        let tmp = TempDir::new().unwrap();
        let mut args = fixture(&tmp.0);
        let edit = tmp.0.join("edit.png");
        crate::write_png(&edit, 2, 2, &[255; 16]).unwrap();
        args.image = Some(edit.to_string_lossy().into_owned());
        args.prompt = "--poster with 'blue' lettering\nA square & a circle".into();
        let body = format!(
            "test -f input.png\ncase \"$*\" in *--image*) ;; *) exit 21 ;; esac\nwhile [ \"$1\" != -- ]; do shift; done\nshift\ntest \"$#\" = 1\ncase \"$1\" in *\"$EXPECTED_DIRECTION\") ;; *) exit 22 ;; esac\n{SUCCESS}"
        );
        let mut cmd = fake(&tmp.0, &args, 2, &body);
        cmd.env("EXPECTED_DIRECTION", &args.prompt);
        let dir = args.project.clone();
        let out = generate(args, cmd, Duration::from_secs(30)).unwrap();
        let id = out["item"].as_str().unwrap();
        let project = Project::load(&dir).unwrap();
        let item = project
            .tracks
            .iter()
            .flat_map(|track| &track.items)
            .find(|item| item.id == id)
            .unwrap();
        assert_eq!((&item.id[..], &item.name[..]), (id, "Plate"));
        assert_eq!(
            (item.start, item.end),
            (Time::from_millis(2000), Time::from_millis(3250))
        );
        assert!(!item.hidden && item.unsupported.is_empty());
        let image = project.media_path(&dir, id).unwrap();
        assert!(image.starts_with(dir.join("media")));
        assert_eq!(
            fs::read(image).unwrap(),
            fs::read(tmp.0.join("fixture.png")).unwrap()
        );
    }

    #[test]
    fn failure_and_invalid_output_remove_pending_media_and_clip() {
        let tmp = TempDir::new().unwrap();
        for (i, (width, body, error)) in [
            (2, "printf 'not a png' > generated.png; printf '%s\\n' '{\"type\":\"turn.completed\"}'", "decode generated PNG"),
            (2, "printf '%s\\n' '{\"type\":\"turn.failed\",\"error\":{\"message\":\"fixture private text\"}}'; exit 5", "check the ChatGPT login"),
            (2, "printf '%s\\n' '{\"type\":\"turn.failed\",\"error\":{\"message\":\"You have hit your usage limit\"}}'; exit 1", "reached its usage limit"),
            (2, "printf '%s\\n' '{\"type\":\"turn.completed\"}'", "did not write generated.png"),
        ].into_iter().enumerate() {
            let root = tmp.0.join(i.to_string());
            fs::create_dir(&root).unwrap();
            let args = fixture(&root);
            let command = fake(&root, &args, width, body);
            let dir = args.project.clone();
            let result = generate(args, command, Duration::from_secs(30)).unwrap_err();
            assert!(format!("{result:#}").contains(error), "{result:#}");
            assert!(!format!("{result:#}").contains("fixture private text"));
            let project = Project::load(&dir).unwrap();
            assert!(project.media.is_empty() && project.tracks.iter().all(|t| t.items.is_empty()));
        }
    }

    #[test]
    fn timeout_and_missing_executable_remove_placeholder() {
        for missing in [false, true] {
            let tmp = TempDir::new().unwrap();
            let args = fixture(&tmp.0);
            let command = if missing {
                Command::new(tmp.0.join("missing"))
            } else {
                fake(&tmp.0, &args, 2, "exec /bin/sleep 10")
            };
            let dir = args.project.clone();
            let error = generate(args, command, Duration::from_millis(100)).unwrap_err();
            assert!(error.to_string().contains(if missing {
                "cannot start Codex"
            } else {
                "timed out"
            }));
            assert!(
                Project::load(&dir)
                    .unwrap()
                    .tracks
                    .iter()
                    .all(|t| t.items.is_empty())
            );
        }
    }

    #[test]
    fn terminal_failure_never_publishes_or_returns_raw_diagnostics() {
        let tmp = TempDir::new().unwrap();
        let args = fixture(&tmp.0);
        let body = format!(
            "{SUCCESS}\nprintf '%s\\n' '{{\"type\":\"turn.failed\"}}'\nprintf '%s\\n' 'private fixture diagnostic' >&2"
        );
        let command = fake(&tmp.0, &args, 2, &body);
        let dir = args.project.clone();
        let error = generate(args, command, Duration::from_secs(30))
            .unwrap_err()
            .to_string();
        assert!(error.contains("Codex image generation failed"), "{error}");
        assert!(!error.contains("private fixture diagnostic"), "{error}");
        assert_eq!(Project::load(&dir).unwrap().item_count(), 0);
    }

    #[test]
    fn uses_the_native_image_from_only_the_current_codex_thread() {
        let tmp = TempDir::new().unwrap();
        let args = fixture(&tmp.0);
        let cache = tmp.0.join("no-real-codex/generated_images");
        fs::create_dir_all(cache.join("previous")).unwrap();
        fs::write(cache.join("previous/image.png"), b"unrelated cached data").unwrap();
        let command = fake(
            &tmp.0,
            &args,
            2,
            r#"
case "$*" in *"--disable shell_tool"*) ;; *) exit 23 ;; esac
id=12345678-1234-1234-1234-123456789abc
mkdir "$CODEX_HOME/generated_images/$id"
cp "$FAKE_PNG" "$CODEX_HOME/generated_images/$id/image.png"
printf '{"type":"thread.started","thread_id":"%s"}\n' "$id"
printf '%s\n' '{"type":"turn.completed"}'
"#,
        );
        let dir = args.project.clone();
        let result = generate(args, command, Duration::from_secs(30)).unwrap();
        let photo = dir.join(result["path"].as_str().unwrap());
        assert_eq!(
            fs::read(photo).unwrap(),
            fs::read(tmp.0.join("fixture.png")).unwrap()
        );
        assert_eq!(
            fs::read(cache.join("previous/image.png")).unwrap(),
            b"unrelated cached data"
        );
    }

    #[test]
    fn rejects_a_png_without_its_end_chunk() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.0.join(OUTPUT);
        crate::write_png(&path, 2, 2, &[255; 16]).unwrap();
        assert_eq!(check_image(&path, Aspect(1, 1)).unwrap(), (2, 2));
        let mut png = fs::read(&path).unwrap();
        png.truncate(png.len() - 4);
        fs::write(&path, png).unwrap();
        assert!(check_image(&path, Aspect(1, 1)).is_err());
    }

    #[test]
    fn fit_aspect_rejects_symlinks_hardlinks_and_truncated_pngs_before_cropping() {
        let tmp = TempDir::new().unwrap();
        let valid_scratch = tmp.0.join("valid");
        let rejected_scratch = tmp.0.join("rejected");
        fs::create_dir(&valid_scratch).unwrap();
        fs::create_dir(&rejected_scratch).unwrap();

        let target = tmp.0.join("target.png");
        crate::write_png(&target, 12, 16, &vec![128; 12 * 16 * 4]).unwrap();
        let cropped = fit_aspect(&target, Aspect(9, 16), &valid_scratch).unwrap();
        assert_eq!(check_image(&cropped, Aspect(9, 16)).unwrap(), (9, 16));

        let symlink = tmp.0.join("symlink.png");
        std::os::unix::fs::symlink(&target, &symlink).unwrap();
        let err = fit_aspect(&symlink, Aspect(9, 16), &rejected_scratch).unwrap_err();
        assert!(format!("{err:#}").contains("regular PNG with one link"), "{err:#}");
        assert!(!rejected_scratch.join("fitted.png").exists());

        let hardlink = tmp.0.join("hardlink.png");
        fs::hard_link(&target, &hardlink).unwrap();
        let err = fit_aspect(&hardlink, Aspect(9, 16), &rejected_scratch).unwrap_err();
        assert!(format!("{err:#}").contains("regular PNG with one link"), "{err:#}");
        assert!(!rejected_scratch.join("fitted.png").exists());

        let truncated = tmp.0.join("truncated.png");
        crate::write_png(&truncated, 12, 16, &vec![128; 12 * 16 * 4]).unwrap();
        let mut bytes = fs::read(&truncated).unwrap();
        bytes.truncate(bytes.len() - 4);
        fs::write(&truncated, bytes).unwrap();
        let err = fit_aspect(&truncated, Aspect(9, 16), &rejected_scratch).unwrap_err();
        assert!(format!("{err:#}").contains("read generated PNG end"), "{err:#}");
        assert!(!rejected_scratch.join("fitted.png").exists());
    }

    #[test]
    fn usage_limit_detection_ignores_non_error_events() {
        let tmp = TempDir::new().unwrap();
        let cases = [
            (
                r#"
printf '%s\n' \
  '{"type":"thread.started","thread_id":"fixture"}' \
  '{"type":"turn.started"}' \
  '{"type":"item.completed","item":{"id":"msg-1","type":"agent_message","text":"The sign reads usage limit"}}' \
  '{"type":"turn.failed","error":{"message":"fixture private text"}}'
exit 5
"#,
                "check the ChatGPT login",
                "reached its usage limit",
            ),
            (
                r#"
printf '%s\n' '{"type":"error","message":"You hit your \"usage limit\""}'
exit 1
"#,
                "reached its usage limit",
                "check the ChatGPT login",
            ),
        ];
        for (i, (body, want, forbid)) in cases.into_iter().enumerate() {
            let root = tmp.0.join(i.to_string());
            fs::create_dir(&root).unwrap();
            let args = fixture(&root);
            let command = fake(&root, &args, 2, body);
            let dir = args.project.clone();
            let error = format!("{:#}", generate(args, command, Duration::from_secs(30)).unwrap_err());
            assert!(error.contains(want), "{error}");
            assert!(!error.contains(forbid), "{error}");
            assert!(!error.contains("fixture private text"), "{error}");
            let project = Project::load(&dir).unwrap();
            assert!(project.media.is_empty() && project.tracks.iter().all(|t| t.items.is_empty()));
        }
    }

    #[test]
    fn mcp_honors_shorter_deadlines_and_caps_long_ones() {
        use std::ffi::OsStr;
        assert_eq!(
            mcp_timeout(Some(OsStr::new("2"))).unwrap(),
            Duration::from_secs(2)
        );
        assert_eq!(
            mcp_timeout(Some(OsStr::new("1800"))).unwrap(),
            Duration::from_secs(300)
        );
        assert!(mcp_timeout(Some(OsStr::new("0"))).is_err());
    }

    #[test]
    fn timeout_stops_generation_descendants() {
        let tmp = TempDir::new().unwrap();
        let args = fixture(&tmp.0);
        let mut command = fake(
            &tmp.0,
            &args,
            2,
            r#"
(
    printf 'ready' > "$STARTED"
    /bin/sleep 6
    printf 'finished' > "$FINISHED"
) &
wait
"#,
        );
        let started = tmp.0.join("started");
        let finished = tmp.0.join("finished");
        command.env("STARTED", &started).env("FINISHED", &finished);
        let dir = args.project.clone();
        // A generous deadline: under heavy load the fake generator can take seconds to start its child.
        let error = generate(args, command, Duration::from_secs(5)).unwrap_err();
        assert!(error.to_string().contains("timed out"));
        assert!(started.is_file(), "the fixture descendant did not start");
        std::thread::sleep(Duration::from_secs(7));
        assert!(
            !finished.exists(),
            "the fixture descendant survived the timeout"
        );
        assert_eq!(Project::load(&dir).unwrap().item_count(), 0);
    }

    #[test]
    fn failed_generation_restores_a_project_without_video_tracks() {
        let tmp = TempDir::new().unwrap();
        let args = fixture(&tmp.0);
        let mut before = Project::load(&args.project).unwrap();
        before.tracks.retain(|t| t.kind != TrackKind::Video);
        before.save(&args.project).unwrap();
        let command = Command::new(tmp.0.join("missing"));
        let dir = args.project.clone();
        let error = generate(args, command, Duration::from_secs(5)).unwrap_err();
        assert!(error.to_string().contains("cannot start Codex"));
        assert_eq!(Project::load(&dir).unwrap(), before);
    }

    #[test]
    fn cli_and_mcp_expose_the_local_image_contract() {
        use clap::Parser;
        let tmp = TempDir::new().unwrap();
        let args = fixture(&tmp.0);
        let path = args.project.to_str().unwrap();
        let cli = crate::Cli::try_parse_from([
            "plastic", "generate", "image", path, "test", "--start", "0.25", "--end", "2",
            "--aspect", "9:16", "--image", "Plate", "--track", "Video", "--name", "Label",
        ])
        .unwrap();
        let crate::Cmd::Generate {
            cmd: GenerateCmd::Image(args),
        } = cli.cmd
        else {
            panic!("wrong command")
        };
        assert_eq!(
            (
                args.start,
                args.end,
                args.aspect.as_deref(),
                args.image.as_deref(),
                args.track.as_deref(),
                args.name.as_deref()
            ),
            (
                0.25,
                Some(2.0),
                Some("9:16"),
                Some("Plate"),
                Some("Video"),
                Some("Label")
            )
        );
        assert!(
            crate::Cli::try_parse_from([
                "plastic",
                "generate",
                "image",
                path,
                "test",
                "--start",
                "0",
                "--end",
                "2",
                "--duration",
                "2"
            ])
            .is_err()
        );
        let lines = format!(
            "{}\n{}\n",
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"generate_image","arguments":{"project":path,"prompt":"test","start":2,"end":1}}})
        );
        let mut reply = Vec::new();
        crate::mcp::serve_io(lines.as_bytes(), &mut reply).unwrap();
        let data = String::from_utf8(reply)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        let tool = data[0]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "generate_image")
            .unwrap();
        assert_eq!(
            tool["inputSchema"]["required"],
            json!(["project", "prompt", "start"])
        );
        assert_eq!(
            tool["inputSchema"]["properties"]["aspect"]["enum"],
            json!(["16:9", "9:16", "1:1", "4:3", "3:4"])
        );
        assert_eq!(data[1]["result"]["isError"], true);
        assert!(
            data[1]["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("after its start")
        );
    }
}

use anyhow::{Context, Result};
use plastic_core::{history, matte, model::Project, ops, transcript::Heard};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

pub(super) const WORKER: &str = "_prepare_behind_subject_mattes";

type Pending = Arc<Mutex<BTreeMap<PathBuf, String>>>;

pub(super) struct Queue {
    pending: Pending,
    wake: mpsc::SyncSender<()>,
}

impl Queue {
    pub(super) fn new() -> Result<Self> {
        let pending = Pending::default();
        let (wake, messages) = mpsc::sync_channel(1);
        let work = pending.clone();
        std::thread::Builder::new().name("plastic-mcp-mattes".into()).spawn(move || {
            while messages.recv().is_ok() {
                while let Some((project, revision)) = {
                    let mut pending = work.lock().expect("matte queue lock");
                    pending.pop_first()
                } {
                    let params = json!({"name": WORKER, "arguments": {"project": project, "revision": revision}});
                    match crate::mcp_worker::call(&params) {
                        Ok(reply) if reply["isError"] == false => {}
                        Ok(reply) => eprintln!("prepare behind-subject mattes: {}", reply["content"][0]["text"]),
                        Err(error) => eprintln!("prepare behind-subject mattes: {error:#}"),
                    }
                }
            }
        }).context("start MCP matte queue")?;
        Ok(Self { pending, wake })
    }

    pub(super) fn after_apply(&self, args: &Value, reply: &Value) -> Result<()> {
        let report: Value = serde_json::from_str(reply["content"][0]["text"].as_str().context("missing apply report")?)?;
        if report["applied"] != true {
            return Ok(());
        }
        // The guarded source save cannot attribute a revision to a chat turn.
        // Leave the matte for explicit preparation rather than break chat undo.
        if std::env::var(history::WRITER_ENV).is_ok_and(|writer| writer.starts_with("chat:")) {
            return Ok(());
        }
        let revision = report["revision"].as_str().context("missing applied revision")?;
        let project = super::project_arg(args)?.context("project is required")?.canonicalize()?;
        let (current, saved) = Project::load_revision(&project)?;
        if saved != revision || !current.tracks.iter().filter(|track| track.visible)
            .flat_map(|track| &track.items).any(|item| !item.hidden && item.behind_subject())
        {
            return Ok(());
        }
        self.pending.lock().expect("matte queue lock").insert(project, revision.into());
        match self.wake.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => anyhow::bail!("MCP matte queue stopped"),
        }
    }
}

pub(super) fn prepare(args: &Value) -> Result<()> {
    let project = Path::new(args["project"].as_str().context("missing matte project")?);
    let expected = args["revision"].as_str().context("missing matte revision")?;
    let (mut current, revision) = Project::load_revision(project)?;
    if revision != expected {
        return Ok(());
    }
    let source = history::read_timeline_source(project)?;
    if source != history::print_source(project, &current, &revision)? || !transcript_safe(project, &current)? {
        return Ok(());
    }
    let titles: Vec<_> = matte::unprepared_behind_subject(&current).into_iter().map(str::to_owned).collect();
    let mut staged = crate::StagedMattes::new()?;
    for title in titles {
        let (track, item) = ops::find(&current, &title).context("missing behind-subject item")?;
        let item = &current.tracks[track].items[item];
        let z = item.z_index;
        let jobs: Vec<_> = matte::uncovered_cutouts(&current, track, item).into_iter()
            .map(|(clip, from, to)| (clip.to_owned(), from, to)).collect();
        for (clip, from, to) in jobs {
            let (track, _) = ops::find(&current, &title).context("missing behind-subject item")?;
            crate::make_cutout(&mut current, project, &clip, Some((from, to, z)), track, false, &mut staged)?;
        }
    }
    if staged.outputs.is_empty() || !transcript_safe(project, &current)? {
        return Ok(());
    }
    let folder = project.join("mattes");
    match fs::create_dir(&folder) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error).context("create project mattes directory"),
    }
    anyhow::ensure!(folder.symlink_metadata()?.is_dir(), "mattes is not a project directory");
    let files = staged.publish(project)?;
    if history::save_timeline_if_source(
        &current, project, "prepare behind-subject mattes", &revision, source.as_bytes(),
    )? {
        files.keep();
    }
    Ok(())
}

fn transcript_safe(dir: &Path, project: &Project) -> Result<bool> {
    let Some(bytes) = history::read_sidecar(dir, "transcript.json")? else { return Ok(true) };
    let Ok(words) = serde_json::from_slice::<Vec<Heard>>(&bytes) else { return Ok(false) };
    Ok(!words.is_empty() && words.iter().all(|word| {
        word.src.is_some() && word.media.as_ref().is_some_and(|id| project.media.contains_key(id))
    }))
}

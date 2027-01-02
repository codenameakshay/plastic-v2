use anyhow::{Context, Result, bail, ensure};
use plastic_core::model::Project;
use serde_json::{Value, json};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

const POLL: Duration = Duration::from_millis(50);
const LOOK_TIMEOUT: Duration = Duration::from_secs(1);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
struct ReplyDir(PathBuf);

impl ReplyDir {
    fn new(dir: &Path, id: u64) -> Result<Self> {
        let path = dir.join(format!("live-look-{id}"));
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        let reply = Self(path);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(reply.snapshot())?;
        Ok(reply)
    }

    fn snapshot(&self) -> PathBuf {
        self.0.join("snapshot.json")
    }
}

impl Drop for ReplyDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Snapshot = (Project, f64, &'static str);

pub fn load(project: &Path) -> Result<Snapshot> {
    if let Ok((_, Some(snapshot))) = exchange(project, json!({"cmd": "snapshot"}), true, None) {
        return Ok(snapshot);
    }
    Ok((Project::load(project)?, 0., "saved"))
}

pub fn command(project: &Path, cmd: Value) -> Result<Value> {
    command_with_deadline(project, cmd, None)
}

pub fn command_with_deadline(project: &Path, cmd: Value, deadline: Option<Instant>) -> Result<Value> {
    Ok(exchange(project, cmd, false, deadline)?.0)
}

fn snapshot_state(project: &Path) -> Result<Value> {
    let state = super::app_state(project)?;
    ensure!(
        state["live_look"] == true,
        "editor has no live look support"
    );
    ensure!(
        state["project"].as_str().map(Path::new) == Some(project),
        "editor is not open on this project"
    );
    Ok(state)
}

/// The existing per-project mailbox, with a bounded lock/ack wait for `look`.
fn exchange(project: &Path, mut cmd: Value, snapshot: bool, limit: Option<Instant>) -> Result<(Value, Option<Snapshot>)> {
    let timeout = if snapshot {
        LOOK_TIMEOUT
    } else {
        COMMAND_TIMEOUT
    };
    let deadline = limit.map_or_else(|| Instant::now() + timeout, |limit| limit.min(Instant::now() + timeout));
    let canonical;
    let project = if snapshot {
        canonical = project.canonicalize()?;
        snapshot_state(&canonical)?;
        &canonical
    } else {
        project
    };
    let read_state = if snapshot {
        snapshot_state
    } else {
        super::app_state
    };
    let dir = project.join(".plastic");
    let lock_path = dir.join("command.lock");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| format!("open {}", lock_path.display()))?;
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
            }
            Err(e) => return Err(e).with_context(|| format!("lock {}", lock_path.display())),
        }
    }
    let state = read_state(project)?;
    ensure!(Instant::now() < deadline, "editor command deadline elapsed");
    let pid = state["pid"].clone();
    let command_path = dir.join("command.json");
    if let Ok(bytes) = std::fs::read(&command_path) {
        let pending: Value =
            serde_json::from_slice(&bytes).context("parse pending editor command")?;
        ensure!(
            pending["id"].as_u64() == state["last_command"].as_u64()
                || (!pending["pid"].is_null() && pending["pid"] != pid),
            "the editor still has an unacknowledged command; wait for it to finish before sending another"
        );
        remove_pending(&command_path, &pending["id"]);
    }
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_nanos()
        .min(u128::from(u64::MAX)) as u64;
    let id = now.max(
        state["last_command"]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(1),
    );
    cmd["id"] = json!(id);
    cmd["pid"] = pid.clone();
    let reply = snapshot.then(|| ReplyDir::new(&dir, id)).transpose()?;
    let tmp = dir.join(format!("command.json.{}.{}.tmp", std::process::id(), id));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .with_context(|| format!("create {}", tmp.display()))?;
    let sent = (|| -> Result<()> {
        file.write_all(&serde_json::to_vec(&cmd)?)?;
        file.sync_all().context("sync editor command")?;
        ensure!(Instant::now() < deadline, "editor command deadline elapsed");
        std::fs::rename(&tmp, &command_path).context("hand the command to the editor")
    })();
    if let Err(error) = sent {
        let _ = std::fs::remove_file(tmp);
        return Err(error);
    }
    let ack = (|| {
        let sent = Instant::now();
        while Instant::now() < deadline {
            // Look often at first: an editor answers within a few ms to a few hundred ms.
            let wait = (sent.elapsed() / 8).clamp(Duration::from_millis(1), POLL);
            std::thread::sleep(wait.min(deadline.saturating_duration_since(Instant::now())));
            let state = read_state(project)?;
            ensure!(
                state["pid"] == pid,
                "the editor window closed while running the command"
            );
            if state["last_command"].as_u64() == Some(id) {
                let snapshot = reply
                    .as_ref()
                    .map(|dir| -> Result<Snapshot> {
                        let (playhead, project): (f64, Project) =
                            serde_json::from_reader(BufReader::new(File::open(dir.snapshot())?))?;
                        ensure!(
                            playhead.is_finite() && playhead >= 0.,
                            "invalid live playhead"
                        );
                        Ok((project, playhead, "live"))
                    })
                    .transpose()?;
                ensure!(Instant::now() < deadline, "editor command deadline elapsed");
                return Ok((state, snapshot));
            }
        }
        if limit.is_some_and(|limit| limit <= deadline) {
            bail!("the editor did not run the command before the Chat deadline");
        }
        bail!("the editor did not run the command within {} s", timeout.as_secs())
    })();
    if ack.is_err() {
        remove_pending(&command_path, &cmd["id"]);
    }
    ack
}

fn remove_pending(path: &Path, id: &Value) {
    // The editor may already have claimed it; never remove a different request.
    if let Ok(bytes) = std::fs::read(path)
        && let Ok(current) = serde_json::from_slice::<Value>(&bytes)
        && current["id"] == *id
    {
        let _ = std::fs::remove_file(path);
    }
}

use anyhow::{Context, Result, bail, ensure};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::Path;

pub const BUILD_ID: &str = env!("PLASTIC_WRITER_BUILD_ID");
const BUILD_LEASE: &str = concat!("editor-build-", env!("PLASTIC_WRITER_BUILD_ID"), ".lock");
const SESSION_LEASE: &str = "editor-session.lock";

fn lease(path: &Path, create: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(create).truncate(false);
    #[cfg(target_os = "macos")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, 0x0100 | 0x0004); // O_NOFOLLOW | O_NONBLOCK
    #[cfg(target_os = "linux")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, 0x20000 | 0x800); // O_NOFOLLOW | O_NONBLOCK
    let file = options.open(path).with_context(|| format!("open editor lease {}", path.display()))?;
    ensure!(file.metadata()?.is_file(), "editor lease is not a regular file: {}", path.display());
    Ok(file)
}

fn ensure_state_dir(state: &Path) -> Result<()> {
    match state.symlink_metadata() {
        Ok(metadata) => ensure!(metadata.is_dir(), "project state must be a real directory: {}", state.display()),
        Err(error) if error.kind() == ErrorKind::NotFound => match fs::create_dir(state) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists && state.symlink_metadata()?.is_dir() => {}
            Err(error) => return Err(error).with_context(|| format!("create {}", state.display())),
        },
        Err(error) => return Err(error).with_context(|| format!("inspect {}", state.display())),
    }
    Ok(())
}

/// Register the editor under the same project lock that writers use to check its build.
pub fn register_window(project_dir: &Path) -> Result<(File, File, File)> {
    let project_dir = project_dir.canonicalize()
        .with_context(|| format!("resolve project directory {}", project_dir.display()))?;
    ensure!(project_dir.is_dir(), "project path is not a directory: {}", project_dir.display());
    let identity = fs::metadata(&project_dir)?;
    let _project = crate::history::lock_existing_project(&project_dir)?;
    let current = fs::metadata(&project_dir)
        .with_context(|| format!("recheck project directory {}", project_dir.display()))?;
    use std::os::unix::fs::MetadataExt;
    ensure!(identity.dev() == current.dev() && identity.ino() == current.ino(),
        "project bundle moved while opening the editor: {}", project_dir.display());
    let state_dir = project_dir.join(".plastic");
    ensure_state_dir(&state_dir)?;
    // Writers serialize on .project.lock before taking the exclusive window
    // lease. Holding that lock here makes an in-flight writer finish first.
    // The library mover takes the window lease before its nonblocking project
    // lock, so it cannot replace this bundle while registration is in progress.
    let window = lease(&state_dir.join("editor.lock"), true)?;
    window.try_lock_shared().context("lock editor window lease")?;
    let session = lease(&state_dir.join(SESSION_LEASE), true)?;
    session.try_lock().context("lock editor session lease")?;
    let build = lease(&state_dir.join(BUILD_LEASE), true)?;
    build.try_lock().context("lock editor build lease")?;
    Ok((window, session, build))
}

/// Return whether any editor (legacy exclusive or current shared) owns the
/// universal project window lease.
pub fn has_live_window_lease(state_dir: &Path) -> bool {
    let Ok(file) = lease(&state_dir.join("editor.lock"), false) else { return false };
    matches!(file.try_lock(), Err(TryLockError::WouldBlock))
}

/// With no window open, hold the legacy editor lock until the write finishes.
pub(crate) fn acquire(dir: &Path) -> Result<File> {
    let state = dir.join(".plastic");
    ensure_state_dir(&state)?;
    let editor = lease(&state.join("editor.lock"), true)?;
    match editor.try_lock() {
        Ok(()) => return Ok(editor),
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(error)) => return Err(error).context("check editor lease"),
    }
    let session_live = lease(&state.join(SESSION_LEASE), false)
        .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)));
    let build_live = lease(&state.join(BUILD_LEASE), false)
        .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)));
    if session_live && build_live {
        match editor.try_lock_shared() {
            Ok(()) => return Ok(editor),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error).context("share compatible editor lease"),
        }
    }
    bail!("this project is open in an older, different, or unverified Plastic build; restart Plastic to update, or close the editor and retry");
}

use super::*;
use crate::chrome::{flex_row, heading, text_button};
use crate::theme as t;
use plastic_media::cancel::Cancel;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

fn settings(home: &Path) -> PathBuf {
    home.join("Library/Application Support/plastic/library-root.json")
}

pub(crate) fn configured_path(home: &Path) -> PathBuf {
    let configured = fs::read(settings(home)).ok()
        .and_then(|bytes| serde_json::from_slice::<PathBuf>(&bytes).ok())
        .filter(|path| path.is_absolute());
    configured.unwrap_or_else(|| home.join("Movies/plastic"))
}

type Manifest = BTreeMap<PathBuf, Option<u64>>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileIdentity {
    device: u64,
    inode: u64,
    size: u64,
    mode: u32,
    modified: (i64, i64),
    changed: (i64, i64),
}

fn tree_identities(root: &Path, shape: &Manifest) -> Result<BTreeMap<PathBuf, FileIdentity>> {
    shape
        .keys()
        .map(|relative| {
            let metadata = root.join(relative).symlink_metadata()?;
            anyhow::ensure!(
                !metadata.file_type().is_symlink(),
                "Library changed to contain a symlink: {}",
                root.join(relative).display()
            );
            Ok((
                relative.clone(),
                FileIdentity {
                    device: metadata.dev(),
                    inode: metadata.ino(),
                    size: metadata.len(),
                    mode: metadata.mode(),
                    modified: (metadata.mtime(), metadata.mtime_nsec()),
                    changed: (metadata.ctime(), metadata.ctime_nsec()),
                },
            ))
        })
        .collect()
}

fn root_entries(root: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = fs::read_dir(root)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_unstable_by_key(fs::DirEntry::file_name);
    Ok(entries.into_iter().map(|entry| entry.path()).collect())
}

fn entry_names(entries: &[PathBuf]) -> Result<Vec<std::ffi::OsString>> {
    entries
        .iter()
        .map(|entry| {
            entry
                .file_name()
                .map(|name| name.to_os_string())
                .context("library entry has no name")
        })
        .collect()
}

fn walk(
    path: &Path,
    rel: &Path,
    out: Option<&Path>,
    cancel: &Cancel,
    manifest: &mut Manifest,
) -> Result<()> {
    cancel.check()?;
    let metadata = path.symlink_metadata()?;
    if metadata.is_dir() {
        if let Some(out) = out { fs::create_dir(out)?; }
        manifest.insert(rel.to_owned(), None);
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name();
            let to = out.map(|dir| dir.join(&name));
            walk(
                &entry.path(),
                &rel.join(&name),
                to.as_deref(),
                cancel,
                manifest,
            )?;
        }
        if let Some(out) = out {
            fs::set_permissions(out, metadata.permissions())?;
            File::open(out)?.set_times(fs::FileTimes::new().set_modified(metadata.modified()?))?;
        }
    } else {
        anyhow::ensure!(metadata.is_file(), "Cannot safely move {}", path.display());
        if let Some(out) = out {
            let mut output = fs::OpenOptions::new().write(true).create_new(true).open(out)?;
            let mut input = File::open(path)?;
            let mut buf = [0; 64 * 1024];
            loop {
                cancel.check()?;
                let amount = input.read(&mut buf)?;
                if amount == 0 { break; }
                output.write_all(&buf[..amount])?;
            }
            output.set_permissions(metadata.permissions())?;
            output.set_times(fs::FileTimes::new().set_modified(metadata.modified()?))?;
            output.sync_all()?;
        }
        manifest.insert(rel.to_owned(), Some(metadata.len()));
    }
    Ok(())
}

fn verify_copy(source: &Path, dest: &Path, mut size: u64, cancel: &Cancel) -> Result<()> {
    anyhow::ensure!(source.symlink_metadata()?.is_file() && dest.symlink_metadata()?.is_file(),
        "Library file changed while verifying: {}", source.display());
    let mut input = File::open(source)?;
    let mut copied = File::open(dest)?;
    let (mut a, mut b) = ([0; 64 * 1024], [0; 64 * 1024]);
    while size != 0 {
        cancel.check()?;
        let amount = size.min(a.len() as u64) as usize;
        input.read_exact(&mut a[..amount])?;
        copied.read_exact(&mut b[..amount])?;
        anyhow::ensure!(a[..amount] == b[..amount], "Library file differs: {}", source.display());
        size -= amount as u64;
    }
    anyhow::ensure!(input.read(&mut a[..1])? == 0 && copied.read(&mut b[..1])? == 0,
        "Library file grew while verifying: {}", source.display());
    Ok(())
}

fn relative_media_stays_in_library(bundle: &Path, root: &Path, media: &Path) -> bool {
    if media.is_absolute() {
        return true;
    }
    let mut resolved = bundle.to_path_buf();
    for component in media.components() {
        match component {
            std::path::Component::Normal(part) => resolved.push(part),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if resolved == root {
                    return false;
                }
                if !resolved.pop() {
                    return false;
                }
            }
            std::path::Component::RootDir | std::path::Component::Prefix(_) => return false,
        }
    }
    resolved.starts_with(root)
}

struct StagedLibrary(Option<PathBuf>);
impl Drop for StagedLibrary {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() { let _ = fs::remove_dir_all(path); }
    }
}

pub(crate) fn move_library(home: &Path, old: &Path, chosen: &Path, cancel: &Cancel) -> Result<PathBuf> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    cancel.check()?;
    anyhow::ensure!(home.is_absolute() && configured_path(home) == old, "The active library changed.");
    let config = settings(home);
    fs::create_dir_all(config.parent().context("Library settings folder")?)?;
    let move_lock = fs::OpenOptions::new().write(true).create(true).truncate(false)
        .open(config.with_extension("lock"))?;
    move_lock
        .try_lock()
        .context("Another library move is already running")?;
    anyhow::ensure!(
        !old.symlink_metadata()?.file_type().is_symlink(),
        "The current library must not be a symlink."
    );
    anyhow::ensure!(
        !chosen.symlink_metadata()?.file_type().is_symlink(),
        "Choose a destination folder, not a symlink."
    );
    anyhow::ensure!(chosen.is_dir(), "Choose a destination folder.");
    let root = old.canonicalize().context("Open the current library")?;
    let parent = chosen.canonicalize().context("Open the destination folder")?;
    let target = parent.join("Plastic Library");
    anyhow::ensure!(!parent.starts_with(&root) && !root.starts_with(&target),
        "Choose a destination outside the current library.");
    anyhow::ensure!(matches!(target.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound),
        "{} already exists; choose another folder.", target.display());
    let entries = root_entries(&root)?;
    let initial_names = entry_names(&entries)?;
    let bundles: Vec<_> = entries
        .iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("plastic"))
        })
        .cloned()
        .collect();
    let mut leases = Vec::new();
    for dir in &bundles {
        cancel.check()?;
        anyhow::ensure!(dir.symlink_metadata()?.is_dir(), "Project symlinks are not movable: {}", dir.display());
        let manifest = dir.join("project.json");
        anyhow::ensure!(
            manifest.symlink_metadata().is_ok_and(|meta| meta.is_file()),
            "Project bundle has no regular project.json: {}",
            dir.display()
        );
        let state = dir.join(".plastic");
        match state.symlink_metadata() {
            Ok(meta) => anyhow::ensure!(meta.is_dir(), "Project state must not be a symlink."),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let editor_lock = state.join("editor.lock");
        match editor_lock.symlink_metadata() {
            Ok(meta) => {
                anyhow::ensure!(meta.is_file(), "Invalid editor lock");
                let lease = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&editor_lock)?;
                lease.try_lock().with_context(|| {
                    format!("Close {} before moving the library", dir.display())
                })?;
                leases.push(lease);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let project_lock = dir.join(".project.lock");
        let lock_meta = project_lock
            .symlink_metadata()
            .context("Project must have a stable writer lock")?;
        anyhow::ensure!(
            lock_meta.is_file(),
            "Project writer lock is not a regular file: {}",
            dir.display()
        );
        let lease = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&project_lock)?;
        lease
            .try_lock()
            .with_context(|| format!("Project is being edited: {}", dir.display()))?;
        leases.push(lease);
        match dir.join(".project-transaction.json").symlink_metadata() {
            Ok(_) => anyhow::bail!("Project has an unfinished save: {}", dir.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        match state.join("editor-recovery.json").symlink_metadata() {
            Ok(_) => anyhow::bail!(
                "Project has an unresolved editor recovery draft: {}",
                dir.display()
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let project = Project::from_bytes(&fs::read(manifest)?)?;
        anyhow::ensure!(!project.media.values().any(|media| media.path.is_absolute()
            && (media.path.starts_with(old) || media.path.starts_with(&root)
                || media.path.canonicalize().is_ok_and(|file| file.starts_with(&root)))),
            "{} has absolute references into the old library. Make it portable before moving.",
            dir.display()
        );
        anyhow::ensure!(
            project
                .media
                .values()
                .all(|media| relative_media_stays_in_library(dir, &root, &media.path)),
            "{} has relative media paths that escape the library; make it portable before moving.",
            dir.display()
        );
    }
    let stage = parent.join(format!(".plastic-library-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&stage)?;
    let mut cleanup = StagedLibrary(Some(stage.clone()));
    let mut original = Manifest::new();
    let mut verified = Manifest::new();
    for entry in &entries {
        let name = entry.file_name().context("library entry name")?;
        let path = stage.join(name);
        walk(entry, Path::new(&name), Some(&path), cancel, &mut original)?;
        walk(&path, Path::new(&name), None, cancel, &mut verified)?;
    }
    anyhow::ensure!(
        original == verified && entry_names(&root_entries(&root)?)? == initial_names,
        "Library changed while copying."
    );
    let staged_identities = tree_identities(&stage, &verified)?;
    let initial_identities = tree_identities(&root, &original)?;
    for (relative, size) in &original {
        if let Some(size) = size {
            verify_copy(&root.join(relative), &stage.join(relative), *size, cancel)?;
        }
    }
    let mut current = Manifest::new();
    for entry in &entries {
        walk(
            entry,
            Path::new(entry.file_name().context("library entry name")?),
            None,
            cancel,
            &mut current,
        )?;
    }
    anyhow::ensure!(
        current == original
            && tree_identities(&root, &current)? == initial_identities
            && tree_identities(&stage, &verified)? == staged_identities
            && entry_names(&root_entries(&root)?)? == initial_names
            && configured_path(home) == old,
        "Library changed while verifying."
    );
    cancel.check()?;
    // Reserve the published name without overwriting a concurrently selected destination.
    fs::create_dir(&target)?;
    if let Err(error) = fs::rename(&stage, &target) {
        let _ = fs::remove_dir(&target);
        return Err(error).context("Publish the verified library copy");
    }
    cleanup.0 = None;
    let latest_entries = root_entries(&root)?;
    let mut latest = Manifest::new();
    for entry in &latest_entries {
        walk(
            entry,
            Path::new(entry.file_name().context("library entry name")?),
            None,
            cancel,
            &mut latest,
        )?;
    }
    anyhow::ensure!(
        latest == original
            && tree_identities(&root, &latest)? == initial_identities
            && entry_names(&latest_entries)? == initial_names
            && configured_path(home) == old,
        "Library changed before switching locations; the original remains active."
    );
    app::atomic_json(&config, &serde_json::json!(target))?;
    Ok(target)
}

#[derive(Default)]
pub(crate) struct StoragePanel {
    pub(crate) open: bool,
    job: Option<(Cancel, Receiver<Result<PathBuf>>, std::thread::JoinHandle<()>)>,
    status: Option<String>,
}

impl StoragePanel {
    pub(crate) fn moving(&self) -> bool { self.job.is_some() }

    pub(crate) fn stop_worker(&mut self) {
        if let Some((cancel, _, worker)) = self.job.take() {
            cancel.cancel();
            let _ = worker.join();
        }
    }
}

impl Drop for StoragePanel {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

impl Preview {
    pub(crate) fn poll_library_storage(&mut self) -> bool {
        let Some((_, worker, _)) = &self.chrome.storage.job else {
            return false;
        };
        let result = match worker.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("worker stopped unexpectedly")),
        };
        if let Some((_, _, worker)) = self.chrome.storage.job.take() { let _ = worker.join(); }
        self.chrome.storage.status = Some(match result {
            Ok(_) => "Verified and switched library. The old copy was kept.".into(),
            Err(error) => format!("Library not switched: {error:#}"),
        });
        true
    }

    pub(crate) fn library_storage_panel(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if !self.chrome.storage.open { return None; }
        self.chrome.measured.clear_actions();
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let override_root = std::env::var_os("PLASTIC_LIBRARY").filter(|p| !p.is_empty());
        let root = override_root.clone().map_or_else(|| configured_path(&home), PathBuf::from);
        let location = root.display().to_string();
        let busy = self.chrome.storage.job.is_some();
        let current = root.clone();
        let reveal = t::keyboard_button(text_button("reveal-library", "Reveal"))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.no_activate
                    && let Err(error) = std::process::Command::new("/usr/bin/open").arg(&current).spawn()
                {
                    this.chrome.storage.status = Some(format!("Could not reveal the library: {error}"));
                    cx.notify();
                }
            }),
        );
        let move_button = t::keyboard_button(text_button("move-library", "Move to…"))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !library_move_allowed(this.read_only(), this.no_activate,
                    this.chrome.storage.job.is_some(), this.chrome.storage.open) { return; }
                let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false, directories: true, multiple: false,
                    prompt: Some("Choose where to copy and verify Plastic Library".into()),
                });
                let current = root.clone();
                let home = home.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(paths))) = picked.await else {
                        return;
                    };
                    let Some(dest) = paths.into_iter().next() else {
                        return;
                    };
                    let _ = this.update_in(cx, |this, _, cx| {
                        if !library_move_allowed(this.read_only(), this.no_activate,
                            this.chrome.storage.job.is_some(), this.chrome.storage.open) { return; }
                        let (send, recv) = channel();
                        let cancel = Cancel::default();
                        let worker_cancel = cancel.clone();
                        let worker = match std::thread::Builder::new().name("plastic-library-move".into())
                            .spawn(move || { let _ = send.send(move_library(&home, &current, &dest, &worker_cancel)); }) {
                            Ok(worker) => worker,
                            Err(error) => {
                                this.chrome.storage.status = Some(format!("Could not start library move: {error}"));
                                cx.notify();
                                return;
                            }
                        };
                        this.chrome.storage.job = Some((cancel, recv, worker));
                        this.chrome.storage.status = Some("Copying and checking every project file…".into());
                        cx.notify();
                    });
                }).detach();
            }),
        );
        let close = t::keyboard_button(text_button(
            "close-storage",
            if busy { "Cancel move" } else { "Done" },
        ))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some((cancel, _, _)) = &this.chrome.storage.job { cancel.cancel(); }
                else { this.chrome.storage.open = false; }
                cx.notify();
            }));
        Some(div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099)).flex()
            .items_center().justify_center()
            .child(div().w(px(500.)).max_w_full().p(px(20.)).bg(rgb(t::DIALOG)).rounded(px(t::LG))
                .child(heading("Library storage"))
                .child(div().truncate().child(location))
                .child("Projects are copied, checked and switched. Originals stay at the old location.")
                .when_some(self.chrome.storage.status.clone(), |panel, status| panel.child(status))
                .child(flex_row().gap(px(t::SM)).child(close).when(!busy, |row| row.child(reveal)
                    .when(override_root.is_none(), |row| row.child(move_button)))))
            .into_any_element())
    }
}

fn library_move_allowed(read_only: bool, no_activate: bool, moving: bool, open: bool) -> bool {
    !read_only && !no_activate && !moving && open
}

#[cfg(test)]
#[path = "w2_timeline_wiring_storage.rs"]
mod tests;

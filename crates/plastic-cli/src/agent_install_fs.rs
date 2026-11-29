//! Stage all writes and rollback files before publishing any installer change.

use anyhow::{Context, Result, bail, ensure};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn resolve(path: &Path) -> Result<PathBuf> {
    if path.is_relative() {
        return resolve(&std::env::current_dir()?.join(path));
    }
    match path.canonicalize() {
        Ok(target) => Ok(target),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            ensure!(!path.is_symlink(), "dangling link {}", path.display());
            let parent = path.parent().context("missing parent directory")?;
            Ok(resolve(parent)?.join(path.file_name().context("missing file name")?))
        }
        Err(e) => Err(e).with_context(|| format!("resolve {}", path.display())),
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Entry {
    File(Vec<u8>, u32),
    Link(PathBuf),
}

impl Entry {
    pub(super) fn read(path: &Path) -> Result<Option<Self>> {
        match fs::symlink_metadata(path) {
            Ok(m) if m.is_symlink() => Ok(Some(Self::Link(fs::read_link(path)?))),
            Ok(m) if m.is_file() => Ok(Some(Self::File(
                fs::read(path)?,
                m.permissions().mode() & 0o777,
            ))),
            Ok(_) => bail!("{} is not a regular file", path.display()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
        }
    }

    pub(super) fn bytes(&self) -> Result<&[u8]> {
        match self {
            Self::File(bytes, _) => Ok(bytes),
            Self::Link(_) => bail!("unexpected symbolic link"),
        }
    }

    pub(super) fn file(before: Option<&Self>, bytes: Vec<u8>) -> Self {
        let mode = match before {
            Some(Self::File(_, mode)) => *mode,
            _ => 0o600,
        };
        Self::File(bytes, mode)
    }
}

#[derive(Default)]
pub(super) struct Batch(Vec<Change>);

struct Change {
    path: PathBuf,
    before: Option<Entry>,
    after: Option<Entry>,
}

impl Batch {
    pub(super) fn plan(
        &mut self,
        path: PathBuf,
        before: Option<Entry>,
        after: Option<Entry>,
    ) -> Result<()> {
        ensure!(
            self.0.iter().all(|change| change.path != path),
            "more than one install target resolves to {}",
            path.display()
        );
        self.0.push(Change {
            path,
            before,
            after,
        });
        Ok(())
    }

    pub(super) fn commit(self) -> Result<()> {
        self.commit_using(publish)
    }

    fn commit_using(
        self,
        apply: impl Fn(&Path, &Option<Staged>, bool) -> Result<()>,
    ) -> Result<()> {
        let mut staged = Vec::new();
        for change in self.0.into_iter().filter(|c| c.before != c.after) {
            let parent = change.path.parent().context("output parent is missing")?;
            fs::create_dir_all(parent)?;
            let before = stage(parent, &change.before)?;
            let after = stage(parent, &change.after)?;
            staged.push((change, before, after));
        }
        for (change, _, _) in &staged {
            unchanged(&change.path, &change.before)?;
        }
        for (idx, (change, _, next)) in staged.iter().enumerate() {
            let result = unchanged(&change.path, &change.before)
                .and_then(|()| apply(&change.path, next, change.before.is_some()));
            if let Err(error) = result {
                let mut failures = Vec::new();
                for (previous, backup, _) in staged[..idx].iter().rev() {
                    let result = unchanged(&previous.path, &previous.after)
                        .and_then(|()| publish(&previous.path, backup, previous.after.is_some()));
                    if let Err(error) = result {
                        failures.push(format!("{error:#}"));
                    }
                }
                ensure!(
                    failures.is_empty(),
                    "{error:#}; rollback failed: {}",
                    failures.join("; ")
                );
                return Err(error);
            }
        }
        Ok(())
    }
}

fn unchanged(path: &Path, before: &Option<Entry>) -> Result<()> {
    ensure!(
        Entry::read(path)? == *before,
        "{} changed during install; retry",
        path.display()
    );
    Ok(())
}

pub(super) fn lock(directory: &Path) -> Result<File> {
    fs::create_dir_all(directory)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(directory.join("install.lock"))?;
    file.lock().context("lock Plastic installer state")?;
    Ok(file)
}

struct Staged(PathBuf);

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn stage(parent: &Path, entry: &Option<Entry>) -> Result<Option<Staged>> {
    let Some(entry) = entry else { return Ok(None) };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = parent.join(format!(
        ".plastic-write-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    match entry {
        Entry::File(bytes, mode) => {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&path)?;
            let staged = Staged(path);
            file.write_all(bytes)?;
            file.set_permissions(fs::Permissions::from_mode(*mode))?;
            file.sync_all()?;
            Ok(Some(staged))
        }
        Entry::Link(target) => {
            symlink(target, &path)?;
            Ok(Some(Staged(path)))
        }
    }
}

fn publish(path: &Path, staged: &Option<Staged>, existed: bool) -> Result<()> {
    match staged {
        Some(staged) if existed => fs::rename(&staged.0, path),
        Some(staged) => fs::hard_link(&staged.0, path),
        None => fs::remove_file(path),
    }
    .with_context(|| format!("write {}", path.display()))
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let path = resolve(path)?;
    let before = Entry::read(&path)?;
    let after = Entry::file(before.as_ref(), bytes.to_vec());
    let mut batch = Batch::default();
    batch.plan(path, before, Some(after))?;
    batch.commit()
}

pub(super) fn link_path(link: &Path) -> Result<PathBuf> {
    Ok(resolve(link.parent().context("binary link parent")?)?.join(OsStr::new("plastic")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_publishing_later_target_restores_the_first_config() {
        let tmp = crate::TempDir::new().unwrap();
        let first = tmp.0.join("first.json");
        let second = tmp.0.join("second.json");
        fs::write(&first, b"{\"keep\":1}").unwrap();
        fs::write(&second, b"{\"keep\":2}").unwrap();
        let mut batch = Batch::default();
        for path in [&first, &second] {
            let before = Entry::read(path).unwrap();
            let after = Entry::file(before.as_ref(), b"new".to_vec());
            batch.plan(path.clone(), before, Some(after)).unwrap();
        }
        let error = batch
            .commit_using(|path, staged, existed| {
                if path == second {
                    assert_eq!(fs::read(&first)?, b"new");
                    bail!("simulated second rename failure");
                }
                publish(path, staged, existed)
            })
            .unwrap_err();
        assert!(error.to_string().contains("second rename failure"));
        assert_eq!(fs::read(first).unwrap(), b"{\"keep\":1}");
        assert_eq!(fs::read(second).unwrap(), b"{\"keep\":2}");
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 2);
    }
}

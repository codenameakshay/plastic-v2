//! The project library: `.plastic` folders under `~/Movies/plastic` (or `$PLASTIC_LIBRARY`) and the current directory,
//! and the resolver that lets every command take a bare project name instead of a path.

use anyhow::{Context, Result, ensure};
use plastic_core::model::{Project, ProjectFile};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

#[path = "project_package.rs"]
mod project_package;

pub fn absolute_root(root: &Path) -> Result<PathBuf> {
    let root = if let Ok(suffix) = root.strip_prefix("~") {
        let mut home = PathBuf::from(std::env::var_os("HOME").filter(|home| !home.is_empty())
            .context("set HOME to use ~ in --root")?);
        if !suffix.as_os_str().is_empty() {
            home.push(suffix);
        }
        home
    } else {
        root.to_owned()
    };
    std::path::absolute(root).context("resolve --root")
}

/// `--root`, else `$PLASTIC_LIBRARY`, else the verified editor choice or `~/Movies/plastic`.
pub fn library_root(root: Option<&Path>) -> PathBuf {
    if let Some(r) = root {
        return r.to_path_buf();
    }
    if let Some(r) = std::env::var_os("PLASTIC_LIBRARY").filter(|r| !r.is_empty()) {
        return PathBuf::from(r);
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    fs::read(home.join("Library/Application Support/plastic/library-root.json")).ok()
        .and_then(|bytes| serde_json::from_slice::<PathBuf>(&bytes).ok())
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join("Movies/plastic"))
}

/// Where projects are looked for: the library root, then the current directory.
fn search_roots(root: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = vec![library_root(root)];
    roots.extend(std::env::current_dir());
    roots
}

/// Every `*.plastic` folder holding a project.json directly under `roots`, once each.
fn scan(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<(PathBuf, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else { continue };
        for path in entries.flatten().map(|e| e.path()) {
            let is_project = path.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("plastic"))
                && path.join("project.json").is_file();
            if let (true, Ok(real)) = (is_project, std::fs::canonicalize(&path))
                && !found.iter().any(|(_, r)| *r == real)
            {
                found.push((path, real));
            }
        }
    }
    let mut paths: Vec<PathBuf> = found.into_iter().map(|(p, _)| p).collect();
    paths.sort();
    paths
}

fn stem(path: &Path) -> String {
    path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

fn read_saved_project(dir: &Path) -> Option<Project> {
    // The saved file is replaced atomically. Read it without locking the
    // bundle or recovering an unrelated transaction.
    let file = dir.join("project.json");
    let meta = std::fs::symlink_metadata(&file).ok()?;
    if !meta.is_file() {
        return None;
    }
    Project::from_bytes(&std::fs::read(file).ok()?).ok()
}

pub fn project_count(root: &Path) -> usize {
    scan(&[root.to_path_buf()]).iter()
        .filter(|path| read_saved_project(path).is_some())
        .count()
}

/// Resolve a path, then an exact ID, then a unique project name.
pub fn resolve_in(arg: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let path = PathBuf::from(arg);
    if path.exists() || arg.contains('/') {
        // Commands such as `open` hand the path to a process with another working directory.
        return Ok(std::path::absolute(&path).unwrap_or(path));
    }
    let lower = arg.to_lowercase();
    let want = lower.strip_suffix(".plastic").unwrap_or(&lower);
    let mut ids = Vec::new();
    let mut names = Vec::new();
    for path in scan(roots) {
        let project = read_saved_project(&path);
        if project.as_ref().is_some_and(|project| project.id == arg) {
            ids.push(path);
        } else if stem(&path).to_lowercase() == want
            || project.is_some_and(|project| project.name.to_lowercase() == lower)
        {
            names.push(path);
        }
    }
    let matches = if ids.is_empty() { names } else { ids };
    match matches.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("no project {arg}: not a path, folder name, display name, or ID in {}", roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join(" or "))),
        many => Err(format!("{arg} is ambiguous, it matches:\n{}", many.iter().map(|p| format!("  {}", p.display())).collect::<Vec<_>>().join("\n"))),
    }
}

/// clap value parser for every `project` argument.
pub fn resolve_project(arg: &str) -> Result<PathBuf, String> {
    if DEFER_PROJECT_RESOLUTION.get() {
        Ok(PathBuf::from(arg))
    } else {
        resolve_in(arg, &search_roots(None))
    }
}

thread_local! {
    static DEFER_PROJECT_RESOLUTION: Cell<bool> = const { Cell::new(false) };
}

/// In the first CLI pass, let clap find global flags without looking up project names.
pub fn with_unresolved_projects<T>(parse: impl FnOnce() -> T) -> T {
    DEFER_PROJECT_RESOLUTION.set(true);
    let parsed = parse();
    DEFER_PROJECT_RESOLUTION.set(false);
    parsed
}

/// Name, location, size and age of each project in the library and the current directory, newest first.
pub fn list(root: Option<&Path>) -> Result<Value> {
    let roots = search_roots(root);
    let mut rows: Vec<(u64, Value)> = Vec::new();
    for path in scan(&roots) {
        let modified = std::fs::metadata(path.join("project.json")).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let row = match Project::load(&path) {
            Ok(p) => json!({
                "id": p.id,
                "name": p.name,
                "path": path,
                "media_count": p.media.len(),
                "duration": p.duration().secs(),
                "tracks": p.tracks.len(),
                "items": p.item_count(),
                "modified": modified,
            }),
            Err(e) => json!({ "name": stem(&path), "path": path, "error": format!("{e:#}"), "modified": modified }),
        };
        rows.push((modified, row));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    Ok(json!({ "root": roots[0], "projects": rows.into_iter().map(|r| r.1).collect::<Vec<_>>() }))
}

/// Applies the resolver to a path argument that arrived as a string (MCP tool arguments).
pub fn resolve_arg(arg: &str) -> Result<PathBuf> {
    resolve_project(arg).map_err(anyhow::Error::msg).with_context(|| format!("project {arg}"))
}

fn copy_bundle_files(source: &Path, out: &Path, root: bool) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        // Dotfiles hold local state, not project assets. Write the saved
        // revisions and canonical timeline separately.
        if name.as_encoded_bytes().starts_with(b".")
            || root && matches!(name.to_str(), Some("cache" | "proxies" | "project.json" | "timeline.tsx"))
        {
            continue;
        }
        let kind = entry.file_type()?;
        let dest = out.join(name);
        if kind.is_dir() {
            fs::create_dir(&dest)?;
            copy_bundle_files(&entry.path(), &dest, false)?;
        } else if kind.is_file() {
            crate::media_tools::copy_or_clone(&entry.path(), &dest)?;
        }
        // A symlink is not a portable bundle file. Registered sources that
        // resolve through a link are copied explicitly below.
    }
    Ok(())
}

fn check_copy_journal(source: &Path) -> Result<()> {
    let journal = source.join(".project-transaction.json");
    match journal.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("check {}", journal.display())),
        Ok(_) => anyhow::bail!(
            "project has an unfinished save; recover it explicitly before copying: {}",
            source.display()
        ),
    }
}

fn with_copy_project<T>(source: &Path, copy: impl FnOnce(Project) -> Result<T>) -> Result<T> {
    let lock = source.join(".project.lock");
    let guard = match lock.symlink_metadata() {
        Ok(meta) => {
            ensure!(meta.is_file(), "project lock is not a regular file");
            let guard = fs::File::open(&lock)?;
            guard.lock_shared()?;
            Some(guard)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    // Project::load can recover a transaction by writing to the original.
    check_copy_journal(source)?;
    let manifest = source.join("project.json");
    ensure!(manifest.symlink_metadata()?.is_file(), "expected a regular project.json");
    let project = Project::from_bytes(&fs::read(&manifest)?)
        .with_context(|| format!("read {}", manifest.display()))?;
    let result = copy(project)?;
    check_copy_journal(source)?;
    if guard.is_none() {
        ensure!(
            matches!(lock.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound),
            "project acquired a writer lock while copying; retry: {}", source.display()
        );
    }
    Ok(result)
}

struct PortableMedia<'a> {
    source: &'a Path,
    out: &'a Path,
    paths: BTreeMap<(String, PathBuf), (PathBuf, bool)>,
    placeholders: Vec<PathBuf>,
    copied: usize,
    bytes: u64,
}

impl PortableMedia<'_> {
    fn rewrite(&mut self, project: &mut Project) -> Result<Vec<MissingMedia>> {
        let mut missing = Vec::new();
        for (id, media) in &mut project.media {
            if media.path.as_os_str().is_empty() {
                continue;
            }
            let key = (id.clone(), media.path.clone());
            let (path, absent) = if let Some(saved) = self.paths.get(&key) {
                saved.clone()
            } else {
                let saved = self.copy(id, &media.path)?;
                self.paths.insert(key, saved.clone());
                saved
            };
            if absent {
                missing.push(MissingMedia::new(id, media));
            }
            media.path = path;
        }
        Ok(missing)
    }

    fn copy(&mut self, id: &str, path: &Path) -> Result<(PathBuf, bool)> {
        let file = self.source.join(path);
        let canonical = match file.canonicalize() {
            Ok(path) => match path.metadata() {
                Ok(meta) if meta.is_file() => Some(path),
                Ok(_) => None,
                Err(error) => return Err(error).with_context(|| format!("read media {}", file.display())),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error).with_context(|| format!("resolve media {}", file.display())),
        };
        let Some(canonical) = canonical else {
            let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let placeholder = crate::reserve_output(&self.out.join("media"), &format!("{id}{ext}"))?;
            let relative = placeholder.strip_prefix(self.out)?.to_owned();
            self.placeholders.push(placeholder);
            return Ok((relative, true));
        };
        if let Ok(relative) = canonical.strip_prefix(self.source)
            && self.out.join(relative).is_file()
        {
            return Ok((relative.to_owned(), false));
        }
        let ext = canonical.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let name = format!("{id}{ext}");
        let dest = crate::reserve_output(&self.out.join("media"), &name)?;
        // The stage is private, so creating a clone at this reserved path
        // cannot race another packager.
        fs::remove_file(&dest)?;
        crate::media_tools::copy_or_clone(&canonical, &dest)?;
        self.bytes += dest.metadata()?.len();
        self.copied += 1;
        Ok((dest.strip_prefix(self.out)?.to_path_buf(), false))
    }
}

struct CopyReport {
    copied: usize,
    bytes: u64,
    missing: Vec<MissingMedia>,
    unresolved: Vec<String>,
}

fn portable_contents(mut project: Project, source: &Path, out: &Path) -> Result<CopyReport> {
    copy_bundle_files(source, out, true)?;
    fs::create_dir_all(out.join("media"))?;
    let mut media = PortableMedia {
        source, out, paths: BTreeMap::new(), placeholders: Vec::new(), copied: 0, bytes: 0,
    };
    let missing = media.rewrite(&mut project)?;
    project_package::make_portable(&mut project, out);
    let history = project_package::revision_files(source)?;
    if !history.is_empty() {
        fs::create_dir(out.join(".revs"))?;
    }
    for (file, kind) in history {
        let dest = out.join(".revs").join(file.file_name().context("revision needs a file name")?);
        match kind {
            project_package::RevisionFile::Snapshot => {
                let mut saved = Project::from_bytes(&fs::read(&file)?)
                    .with_context(|| format!("read revision {}", file.display()))?;
                // Undo can restore sources no longer in the current catalog.
                media.rewrite(&mut saved)?;
                project_package::make_portable(&mut saved, out);
                fs::write(dest, serde_json::to_vec_pretty(&ProjectFile::new(saved))?)?;
            }
            project_package::RevisionFile::Metadata => project_package::write_revision_metadata(&file, &dest)?,
            project_package::RevisionFile::Transcript => crate::media_tools::copy_or_clone(&file, &dest)?,
            project_package::RevisionFile::NoTranscript => fs::write(dest, [])?,
        }
    }
    for placeholder in media.placeholders {
        fs::remove_file(placeholder)?;
    }
    project.save_new(out)?;
    let reopened = Project::load(out)?;
    let unresolved = reopened.media.iter()
        .filter(|(_, media)| !media.path.as_os_str().is_empty() && !out.join(&media.path).is_file())
        .map(|(id, _)| id.clone())
        .collect();
    Ok(CopyReport { copied: media.copied, bytes: media.bytes, missing, unresolved })
}

/// Save a portable directory, or one ZIP-format file at a `.plasticproj` path.
pub(crate) fn package(project: &Path, out: &Path) -> Result<Value> {
    let source = project.canonicalize()?;
    let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new(".")).canonicalize()?;
    let dest = parent.join(out.file_name().context("package output needs a file name")?);
    ensure!(!dest.starts_with(&source), "package output cannot be inside the source project");
    ensure!(matches!(dest.symlink_metadata(), Err(ref e) if e.kind() == std::io::ErrorKind::NotFound),
        "package output already exists or is inaccessible: {}", dest.display());
    let report = if is_archive(&dest) {
        let stage = crate::TempDir::new_in(&parent)?;
        let bundle = stage.0.join("bundle");
        fs::create_dir(&bundle)?;
        let report = with_copy_project(&source, |project| portable_contents(project, &source, &bundle))?;
        let zip = stage.0.join("package.zip");
        project_package::write_zip(&bundle, &stage.0.join("entries"), &zip)?;
        fs::File::open(&zip)?.sync_all()?;
        fs::hard_link(zip, &dest).with_context(|| format!("publish package {}", dest.display()))?;
        report
    } else {
        fs::create_dir(&dest).with_context(|| format!("create package output {}", dest.display()))?;
        let pending = crate::TempDir(dest.clone());
        let report = with_copy_project(&source, |project| portable_contents(project, &source, &dest))?;
        pending.keep();
        report
    };
    Ok(json!({
        "out": out,
        "copied": report.copied,
        "bytes": report.bytes,
        "missing": report.missing.iter().map(|file| &file.id).collect::<Vec<_>>(),
        "unresolved_after_reopen": report.unresolved,
    }))
}

fn is_archive(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("plasticproj"))
}

fn extracted_project(archive: &Path, dir: &Path) -> Result<Project> {
    let mut signature = [0; 4];
    fs::File::open(archive)?.read_exact(&mut signature)?;
    ensure!(&signature == b"PK\x03\x04", "portable project must be a ZIP file");
    let result = std::process::Command::new("/usr/bin/tar")
        .args(["--no-same-owner", "--no-same-permissions", "--no-mac-metadata", "-xf"])
        .arg(archive).arg("-C").arg(dir).output()?;
    ensure!(result.status.success(), "read portable project: {}", String::from_utf8_lossy(&result.stderr));
    ensure!(dir.join("project.json").symlink_metadata()?.is_file(), "package needs a regular project.json");
    let p = Project::from_bytes(&fs::read(dir.join("project.json"))?)?;
    project_package::validate_media_paths(&p, dir)?;
    for (path, kind) in project_package::revision_files(dir)? {
        if kind == project_package::RevisionFile::Snapshot {
            project_package::validate_media_paths(&Project::from_bytes(&fs::read(path)?)?, dir)?;
        }
    }
    Ok(p)
}

#[derive(serde::Serialize)]
pub(crate) struct MissingMedia {
    id: String,
    name: String,
    path: PathBuf,
}

impl MissingMedia {
    fn new(id: &str, media: &plastic_core::model::Media) -> Self {
        Self { id: id.into(), name: media.name.clone(), path: media.path.clone() }
    }
}

pub(crate) struct PreparedOpen {
    pub(crate) path: PathBuf,
    pub(crate) missing_media: Vec<MissingMedia>,
}

impl PreparedOpen {
    fn new(path: PathBuf, missing_media: Vec<MissingMedia>) -> Self {
        for media in &missing_media {
            eprintln!("warning: missing media {:?} ({:?}): {:?}", media.name, media.id, media.path);
        }
        Self { path, missing_media }
    }
}

/// Give an outside bundle a new library identity before sending it to the editor.
pub(crate) fn prepare_open(project: &Path) -> Result<PreparedOpen> {
    let source = project.canonicalize()?;
    let library = library_root(None);
    let library = match library.canonicalize() {
        Ok(library) => {
            if source.is_dir() && source != library && source.starts_with(&library) {
                let project = Project::load(&source)?;
                let missing = project.media.iter()
                    .filter(|(_, media)| !media.path.as_os_str().is_empty() && !source.join(&media.path).is_file())
                    .map(|(id, media)| MissingMedia::new(id, media))
                    .collect();
                return Ok(PreparedOpen::new(source, missing));
            }
            ensure!(!library.starts_with(&source), "cannot open into a library inside the source bundle");
            library
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let requested = std::path::absolute(&library)?;
            for ancestor in requested.ancestors() {
                match ancestor.canonicalize() {
                    Ok(real) => {
                        ensure!(!real.starts_with(&source), "cannot open into a library inside the source bundle");
                        break;
                    }
                    Err(error) if error.kind() == ErrorKind::NotFound && ancestor.file_name().is_some() => {}
                    Err(error) => return Err(error).with_context(|| format!("resolve library {}", library.display())),
                }
            }
            fs::create_dir_all(&requested)?;
            requested.canonicalize()?
        }
        Err(error) => return Err(error).with_context(|| format!("resolve library {}", library.display())),
    };
    let stage = is_archive(&source).then(|| crate::TempDir::new_in(&library)).transpose()?;
    let from = stage.as_ref().map_or(source.as_path(), |stage| stage.0.as_path());
    let name = stem(&source);
    for n in 1.. {
        let out = library.join(if n == 1 { format!("{name}.plastic") } else { format!("{name}-{n}.plastic") });
        ensure!(!out.starts_with(from), "cannot open into a library inside the source bundle");
        match fs::create_dir(&out) {
            Ok(()) => {
                let pending = crate::TempDir(out.clone());
                let make_copy = |mut p: Project| -> Result<Vec<MissingMedia>> {
                    p.id = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos());
                    Ok(portable_contents(p, from, &out)?.missing)
                };
                let missing_media = if stage.is_some() {
                    make_copy(extracted_project(&source, from)?)?
                } else {
                    with_copy_project(from, make_copy)?
                };
                pending.keep();
                return Ok(PreparedOpen::new(out, missing_media));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!("unbounded project filename allocation")
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_existing_relative_path_resolves_to_an_absolute_one() {
        // cargo runs tests from the crate root, where src/ exists.
        let path = super::resolve_in("src", &[]).unwrap();
        assert!(path.is_absolute(), "{}", path.display());
        assert!(path.ends_with("src"));
    }

    use super::*;

    #[test]
    fn resolver_accepts_case_insensitive_project_suffix() {
        let root = std::env::temp_dir().join(format!("plastic-library-case-{}", std::process::id()));
        let project = root.join("Alpha.PLASTIC");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("project.json"), "{}").unwrap();
        assert_eq!(resolve_in("alpha.PLASTIC", std::slice::from_ref(&root)).unwrap(), project);
        let _ = std::fs::remove_dir_all(root);
    }
}

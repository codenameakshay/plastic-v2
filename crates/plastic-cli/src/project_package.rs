use anyhow::{Context, Result, ensure};
use plastic_core::color::LutSource;
use plastic_core::history::HistoryEntry;
use plastic_core::model::{Content, Project};
use std::collections::BTreeMap;
use std::fs::{self, File, FileTimes, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum RevisionFile {
    Snapshot,
    Metadata,
    Transcript,
    NoTranscript,
}

/// A saved revision has both a snapshot and metadata. Do not ship orphan sidecars.
pub(super) fn revision_files(bundle: &Path) -> Result<Vec<(PathBuf, RevisionFile)>> {
    let root = bundle.join(".revs");
    match root.symlink_metadata() {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Ok(Vec::new()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).with_context(|| format!("read {}", root.display())),
    }
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some((rev, suffix)) = name.split_once('.') else {
            continue;
        };
        let Ok(number) = rev.parse::<u64>() else {
            continue;
        };
        if number.to_string() != rev || !entry.file_type()?.is_file() {
            continue;
        }
        let kind = match suffix {
            "json" => RevisionFile::Snapshot,
            "meta.json" => RevisionFile::Metadata,
            "transcript" => RevisionFile::Transcript,
            "no-transcript" => RevisionFile::NoTranscript,
            _ => continue,
        };
        files.insert((number, kind), entry.path());
    }
    Ok(files
        .iter()
        .filter(|((rev, _), _)| {
            files.contains_key(&(*rev, RevisionFile::Snapshot))
                && files.contains_key(&(*rev, RevisionFile::Metadata))
        })
        .map(|((_, kind), path)| (path.clone(), *kind))
        .collect())
}

pub(super) fn write_revision_metadata(source: &Path, dest: &Path) -> Result<()> {
    let mut meta: HistoryEntry = serde_json::from_slice(&fs::read(source)?)
        .with_context(|| format!("read revision metadata {}", source.display()))?;
    // Writer attribution and content hashes apply to the original chat
    // session and its unmodified bundle, not to the portable copy.
    meta.revision.writer = None;
    meta.transition = None;
    fs::write(dest, serde_json::to_vec_pretty(&meta)?)?;
    Ok(())
}

pub(super) fn make_portable(project: &mut Project, bundle: &Path) {
    project.provenance = None;
    let included = |path: &Path| {
        path.components()
            .all(|part| matches!(part, Component::Normal(_)))
            && bundle.join(path).is_file()
    };
    for item in project.tracks.iter_mut().flat_map(|track| &mut track.items) {
        let color = match &mut item.content {
            Content::Video { look, .. }
            | Content::Image { look, .. }
            | Content::Code { look, .. }
            | Content::Text { look, .. } => {
                if let Some(mattes) = &mut look.source_mattes {
                    for matte in [
                        &mut mattes.background_removal,
                        &mut mattes.subject_occlusion,
                    ]
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_object_mut)
                    {
                        for key in ["matteImageUrl", "matteVideoPath", "matteLocalUrl"] {
                            if !matte
                                .get(key)
                                .and_then(serde_json::Value::as_str)
                                .is_some_and(|path| included(Path::new(path)))
                            {
                                matte.remove(key);
                            }
                        }
                    }
                }
                &mut look.color
            }
            Content::Adjustment { grade, .. } => grade,
            _ => continue,
        };
        // Keep the embedded LUT values even if the authoring file is absent.
        if let Some(lut) = &mut color.lut
            && let LutSource::Cube { file, .. } = &mut lut.source
            && file.as_deref().is_some_and(|path| !included(path))
        {
            *file = None;
        }
    }
}

pub(super) fn validate_media_paths(project: &Project, dir: &Path) -> Result<()> {
    for media in project.media.values() {
        ensure!(
            media
                .path
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
            "archive media path must be relative to its bundle"
        );
        if let Ok(path) = dir.join(&media.path).canonicalize() {
            ensure!(
                path.starts_with(dir),
                "archive media resolves outside its bundle"
            );
        }
    }
    Ok(())
}

fn write_entries(root: &Path, dir: &Path, list: &mut File) -> Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_unstable_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let relative = path.strip_prefix(root)?;
        if relative == Path::new(".project.lock") {
            continue;
        }
        let kind = entry.file_type()?;
        ensure!(
            kind.is_dir() || kind.is_file(),
            "unexpected archive entry {}",
            path.display()
        );
        list.write_all(relative.as_os_str().as_bytes())?;
        list.write_all(b"\0")?;
        if kind.is_dir() {
            write_entries(root, &path, list)?;
        }
        let file = File::open(&path)?;
        let executable = file.metadata()?.permissions().mode() & 0o111 != 0;
        let mode = if kind.is_dir() || executable {
            0o755
        } else {
            0o644
        };
        file.set_permissions(Permissions::from_mode(mode))?;
        // A ZIP date must be at least 1980. Normalize only the private staged copy.
        let ts = UNIX_EPOCH + Duration::from_secs(946_684_800);
        file.set_times(FileTimes::new().set_modified(ts))?;
    }
    Ok(())
}

pub(super) fn write_zip(bundle: &Path, entries: &Path, zip: &Path) -> Result<()> {
    write_entries(bundle, bundle, &mut File::create_new(entries)?)?;
    // The tar stream has no filesystem change times. A direct ZIP write
    // includes them even when the modification times are fixed.
    let mut tar = Command::new("/usr/bin/tar")
        .env("COPYFILE_DISABLE", "1")
        .args([
            "-cf",
            "-",
            "--format",
            "gnutar",
            "--no-mac-metadata",
            "--no-xattrs",
            "--no-acls",
            "--no-fflags",
            "--uid",
            "0",
            "--gid",
            "0",
            "--uname",
            "root",
            "--gname",
            "wheel",
            "--no-recursion",
            "-C",
        ])
        .arg(bundle)
        .args(["--null", "-T"])
        .arg(entries)
        .stdout(Stdio::piped())
        .spawn()
        .context("stream portable project files")?;
    let output = Command::new("/usr/bin/tar")
        .env("TZ", "UTC")
        .env("COPYFILE_DISABLE", "1")
        .args(["-cf"])
        .arg(zip)
        .args([
            "--format",
            "zip",
            "--options",
            "zip:compression=store",
            "@-",
        ])
        .stdin(tar.stdout.take().context("open project file stream")?)
        .output();
    let status = tar.wait()?;
    let output = output?;
    ensure!(
        output.status.success(),
        "write portable project: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ensure!(status.success(), "stream portable project files: {status}");
    Ok(())
}

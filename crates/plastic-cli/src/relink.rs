use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use plastic_core::model::{MediaKind, Project};
use serde_json::{Value, json};

fn replace(p: &mut Project, id: &str, path: &Path) -> Result<PathBuf> {
    let abs = path
        .canonicalize()
        .with_context(|| format!("resolve {}", path.display()))?;
    let kind = crate::probe_media_kind(&abs)?;
    let old = &p
        .media
        .get(id)
        .with_context(|| format!("unknown media {id}"))?
        .kind;
    ensure!(
        std::mem::discriminant(old) == std::mem::discriminant(&kind),
        "replacement for media {id} must be the same kind"
    );
    plastic_core::ops::relink_media(p, id, abs.clone())?;
    p.media
        .get_mut(id)
        .context("relinked media disappeared")?
        .kind = kind;
    Ok(abs)
}

pub fn one(project: &Path, id: &str, path: &Path) -> Result<Value> {
    let (original, rev) = Project::load_revision(project)?;
    let mut p = original.clone();
    let matched = if p.media.contains_key(id) {
        id.to_owned()
    } else {
        let mut matches = p
            .media
            .iter()
            .filter(|(_, m)| m.name == id)
            .map(|(id, _)| id);
        let matched = matches
            .next()
            .with_context(|| format!("unknown media {id}"))?;
        ensure!(
            matches.next().is_none(),
            "media name {id:?} is ambiguous; specify a media ID"
        );
        matched.clone()
    };
    let abs = replace(&mut p, &matched, path)?;
    save(
        project,
        p,
        &original,
        &rev,
        &format!("media relink {matched}"),
    )?;
    Ok(json!({ "relinked": matched, "path": abs }))
}

pub fn folder(project: &Path, path: &Path) -> Result<Value> {
    let root = path
        .canonicalize()
        .with_context(|| format!("resolve {}", path.display()))?;
    ensure!(root.is_dir(), "--folder needs a directory");
    let (original, rev) = Project::load_revision(project)?;
    let mut missing = BTreeMap::<OsString, Vec<&str>>::new();
    for (id, m) in &original.media {
        if !matches!(m.kind, MediaKind::Code { .. })
            && !original
                .media_path(project, id)
                .is_some_and(|file| file.is_file())
            && let Some(name) = m.path.file_name()
        {
            missing.entry(name.to_owned()).or_default().push(id);
        }
    }
    let mut found = BTreeMap::<OsString, Vec<PathBuf>>::new();
    let mut dirs = vec![root];
    while !missing.is_empty()
        && let Some(dir) = dirs.pop()
    {
        for entry in fs::read_dir(&dir).with_context(|| format!("list {}", dir.display()))? {
            let entry = entry?;
            let ty = entry.file_type()?;
            if ty.is_dir() {
                dirs.push(entry.path());
            } else if ty.is_file() && missing.contains_key(&entry.file_name()) {
                found
                    .entry(entry.file_name())
                    .or_default()
                    .push(entry.path());
            }
        }
    }
    let mut p = original.clone();
    let mut relinked = Vec::new();
    let mut skipped = Vec::new();
    for (name, ids) in missing {
        let paths = found.remove(&name).unwrap_or_default();
        let result = match (ids.as_slice(), paths.as_slice()) {
            (_, []) => Err(anyhow::anyhow!("no file with the same name")),
            ([id], [path]) => replace(&mut p, id, path),
            _ => Err(anyhow::anyhow!("ambiguous file name")),
        };
        match result {
            Ok(path) => relinked.push(json!({ "id": ids[0], "path": path })),
            Err(error) => skipped.push(json!({
                "ids": ids, "name": name.to_string_lossy(), "reason": format!("{error:#}")
            })),
        }
    }
    if !relinked.is_empty() {
        save(project, p, &original, &rev, "media relink folder")?;
    }
    Ok(json!({ "relinked": relinked, "skipped": skipped }))
}

fn save(project: &Path, p: Project, before: &Project, rev: &str, label: &str) -> Result<()> {
    crate::graphic_gate::require_clean(
        Some(before),
        &p,
        project,
        "not relinked, the project is unchanged",
    )?;
    crate::save_timeline(&p, project, label, rev)?;
    Ok(())
}

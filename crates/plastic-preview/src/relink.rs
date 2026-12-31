use super::*;
use plastic_core::model::{Content, MediaKind};
use plastic_media::probe::{self, ProbeKind};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub fn missing_export_media(project: &Project, dir: &Path) -> Vec<String> {
    let mut ids: BTreeSet<_> = plastic_core::plan::audio_segments_with_solo(project)
        .into_iter()
        .map(|segment| segment.media)
        .collect();
    for item in project
        .tracks
        .iter()
        .filter(|track| track.visible)
        .flat_map(|track| &track.items)
        .filter(|item| !item.hidden)
    {
        match &item.content {
            Content::Video { media, look, .. } | Content::Image { media, look } => {
                ids.insert(media.clone());
                ids.extend(look.matte.iter().map(|matte| matte.media.clone()));
            }
            Content::Code { media, .. } => {
                if let Some(MediaKind::Code { assets, .. }) =
                    project.media.get(media).map(|media| &media.kind)
                {
                    ids.extend(assets.values().map(|asset| asset.media().to_owned()));
                }
            }
            _ => {}
        }
    }
    ids.into_iter()
        .filter(|id| {
            project
                .media_path(dir, id)
                .is_some_and(|path| !path.is_file())
        })
        .collect()
}

pub(crate) fn check_replacement(kind: &MediaKind, path: &Path) -> Result<()> {
    anyhow::ensure!(path.is_file(), "Choose a regular media file");
    let info = probe::probe(path).context("Read the replacement media file")?;
    anyhow::ensure!(
        matches!(
            (kind, info.kind),
            (MediaKind::Video { .. }, ProbeKind::Video)
                | (MediaKind::Audio { .. }, ProbeKind::Audio)
                | (MediaKind::Image { .. }, ProbeKind::Image)
        ),
        "The replacement must be the same kind of media"
    );
    Ok(())
}

fn lexical_absolute(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

fn reject_symlink_components(
    path: &Path,
    boundary: Option<&Path>,
    description: &str,
) -> Result<()> {
    let absolute = lexical_absolute(path)?;
    let Some(boundary) = boundary else {
        let metadata = absolute
            .symlink_metadata()
            .with_context(|| format!("Open the {description}"))?;
        anyhow::ensure!(
            !metadata.file_type().is_symlink(),
            "The {description} must not be a symlink"
        );
        return Ok(());
    };
    let mut parent = boundary.canonicalize().context("Open relink boundary")?;
    let relative = absolute
        .strip_prefix(&parent)
        .with_context(|| format!("The {description} must stay inside the proof directory"))?;
    for component in relative.components() {
        if let std::path::Component::Normal(name) = component {
            parent.push(name);
            let metadata = parent
                .symlink_metadata()
                .with_context(|| format!("Open the {description}"))?;
            anyhow::ensure!(
                !metadata.file_type().is_symlink(),
                "A path component of the {description} must not be a symlink"
            );
        }
    }
    Ok(())
}

fn canonical_non_symlink(
    path: &Path,
    boundary: Option<&Path>,
    description: &str,
) -> Result<PathBuf> {
    reject_symlink_components(path, boundary, description)?;
    let resolved = lexical_absolute(path)?
        .canonicalize()
        .with_context(|| format!("Open the {description}"))?;
    if let Some(boundary) = boundary {
        let boundary = boundary.canonicalize().context("Open relink boundary")?;
        anyhow::ensure!(
            resolved.starts_with(boundary),
            "The {description} must stay inside the proof directory"
        );
    }
    Ok(resolved)
}

fn proof_relink_boundary(dir: &Path, no_activate: bool) -> Result<Option<PathBuf>> {
    if !no_activate {
        return Ok(None);
    }
    let boundary = dir
        .parent()
        .context("Proof project has no parent directory")?
        .canonicalize()
        .context("Open the proof directory")?;
    Ok(Some(boundary))
}

fn native_relink_boundary(dir: &Path, candidate: &Path) -> Result<Option<PathBuf>> {
    let project = dir.canonicalize().context("Open project folder")?;
    Ok(lexical_absolute(candidate)?
        .starts_with(&project)
        .then_some(project))
}

fn user_path(dir: &Path, input: &str) -> Result<PathBuf> {
    let input = Path::new(input);
    if input.is_absolute() {
        Ok(input.to_path_buf())
    } else {
        Ok(dir.canonicalize()?.join(input))
    }
}

pub(crate) fn relink_snapshot(
    current: &Project,
    replacements: impl IntoIterator<Item = (String, PathBuf)>,
) -> Result<Project> {
    let mut next = current.clone();
    for (id, path) in replacements {
        ops::relink_media(&mut next, &id, path)?;
    }
    anyhow::ensure!(
        locked_items_unchanged(current, &next),
        "Unlock the tracks that use the missing media before relinking"
    );
    Ok(next)
}

pub(crate) fn missing_library_media(project: &Project, dir: &Path) -> Vec<String> {
    project
        .media
        .iter()
        .filter(|(id, entry)| {
            !matches!(entry.kind, MediaKind::Code { .. })
                && project
                    .media_path(dir, id)
                    .is_some_and(|path| !path.is_file())
        })
        .map(|(id, _)| id.clone())
        .collect()
}

impl Preview {
    pub(crate) fn library_missing(&self) -> Vec<String> {
        missing_library_media(&self.project, &self.dir)
    }

    pub(crate) fn ask_library_relink(&mut self, id: Option<String>) {
        let label = if id.is_some() { "Replacement media path" } else { "Replacement folder path" };
        self.ask(label, "", String::new(), move |path| {
            DialogEdit::LibraryRelink(id.clone(), path)
        });
    }

    pub(crate) fn relink_library_media(&mut self, id: Option<&str>, input: &str) {
        let result = (|| {
            anyhow::ensure!(!input.trim().is_empty(), "Enter a replacement path");
            let raw_input = input.trim();
            let input = Path::new(raw_input);
            anyhow::ensure!(!self.no_activate || input.components().all(|part| matches!(part, std::path::Component::Normal(_))),
                "Background relinking requires a project-relative path");
            let candidate = user_path(&self.dir, raw_input)?;
            let boundary = if self.no_activate {
                Some(self.dir.canonicalize()?)
            } else {
                native_relink_boundary(&self.dir, &candidate)?
            };
            let path = canonical_non_symlink(&candidate, boundary.as_deref(), "replacement path")?;
            let missing = self.library_missing();
            let replacements = if let Some(id) = id {
                anyhow::ensure!(missing.iter().any(|missing| missing == id), "The media is no longer missing.");
                let media = &self.project.media[id];
                check_replacement(&media.kind, &path)?;
                vec![(id.to_owned(), path)]
            } else {
                anyhow::ensure!(path.is_dir(), "Choose a replacement folder");
                folder_replacements(&self.project, &missing, &path, boundary.as_deref())
            };
            let count = replacements.len();
            anyhow::ensure!(count > 0, "No matching missing media in this folder");
            Ok::<_, anyhow::Error>((relink_snapshot(&self.project, replacements)?, count))
        })();
        match result {
            Ok((next, count)) => {
                self.commit_snapshot(next);
                self.note = Some(format!("Relinked {count} file(s)"));
            }
            Err(error) => self.note = Some(format!("Relink failed: {error:#}")),
        }
    }

    pub fn ask_export_relink(&mut self, id: String) {
        let Some(media) = self.project.media.get(&id) else {
            return;
        };
        let current = media.path.clone();
        self.ask_checked(
            "Replacement media path",
            "",
            id,
            Some(Box::new(move |project, id| {
                project
                    .media
                    .get(id)
                    .is_some_and(|media| media.path == current)
            })),
            DialogEdit::RelinkMedia,
        );
    }

    pub fn relink_export_media(&mut self, id: &str, input: &str) {
        let result = (|| {
            let media = self
                .project
                .media
                .get(id)
                .context("Media no longer exists in the project")?;
            anyhow::ensure!(!input.trim().is_empty(), "Enter a replacement media path");
            let candidate = user_path(&self.dir, input.trim())?;
            let boundary = if self.no_activate {
                proof_relink_boundary(&self.dir, true)?
            } else {
                native_relink_boundary(&self.dir, &candidate)?
            };
            let path =
                canonical_non_symlink(&candidate, boundary.as_deref(), "replacement media file")?;
            check_replacement(&media.kind, &path)?;
            relink_snapshot(&self.project, [(id.to_owned(), path)])
        })();
        match result {
            Ok(project) => {
                self.commit_snapshot(project);
                self.note = Some("Media relinked".into());
            }
            Err(error) => self.note = Some(format!("Relink failed: {error:#}")),
        }
    }

    pub fn ask_export_relink_folder(&mut self) {
        self.ask(
            "Replacement folder path",
            "",
            String::new(),
            DialogEdit::RelinkFolder,
        );
    }

    pub fn relink_export_folder(&mut self, input: &str) {
        let result = (|| {
            anyhow::ensure!(!input.trim().is_empty(), "Enter a replacement folder path");
            let candidate = user_path(&self.dir, input.trim())?;
            let boundary = if self.no_activate {
                proof_relink_boundary(&self.dir, true)?
            } else {
                native_relink_boundary(&self.dir, &candidate)?
            };
            let folder =
                canonical_non_symlink(&candidate, boundary.as_deref(), "replacement folder")?;
            anyhow::ensure!(folder.is_dir(), "Choose a folder");
            let missing = missing_export_media(&self.project, &self.dir);
            let replacements =
                folder_replacements(&self.project, &missing, &folder, boundary.as_deref());
            let count = replacements.len();
            anyhow::ensure!(count > 0, "No matching media in this folder");
            let project = relink_snapshot(&self.project, replacements)?;
            Ok::<_, anyhow::Error>((project, count, missing.len() - count))
        })();
        match result {
            Ok((project, count, remaining)) => {
                self.commit_snapshot(project);
                self.note = Some(format!(
                    "Relinked {count} file(s), {remaining} still missing"
                ));
            }
            Err(error) => self.note = Some(format!("Relink failed: {error:#}")),
        }
    }
}

pub(crate) fn folder_replacements(
    project: &Project,
    missing: &[String],
    folder: &Path,
    boundary: Option<&Path>,
) -> Vec<(String, PathBuf)> {
    let mut by_name = BTreeMap::<_, Vec<_>>::new();
    for id in missing {
        let media = &project.media[id];
        if let Some(name) = media.path.file_name() {
            by_name.entry(name).or_default().push((id, media));
        }
    }
    let mut replacements = Vec::new();
    for (name, entries) in by_name {
        if entries.iter().any(|(_, media)| media.path != entries[0].1.path) {
            continue;
        }
        let Ok(path) =
            canonical_non_symlink(&folder.join(name), boundary, "replacement media file")
        else {
            continue;
        };
        if boundary.is_some_and(|root| !path.starts_with(root)) { continue; }
        for (id, media) in entries {
            if check_replacement(&media.kind, &path).is_ok() {
                replacements.push((id.clone(), path.clone()));
            }
        }
    }
    replacements
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relink_rejects_symlinked_replacement_paths() -> Result<()> {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = std::env::temp_dir()
            .canonicalize()?
            .join(format!("plastic-relink-symlink-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let _scratch = Scratch(root.clone());
        let target = root.join("real.mp4");
        std::fs::write(&target, b"not probed by path validation")?;
        let link = root.join("linked.mp4");
        std::os::unix::fs::symlink(&target, &link)?;

        assert!(canonical_non_symlink(&link, None, "replacement media file").is_err());
        assert_eq!(
            canonical_non_symlink(&target, None, "replacement media file")?,
            target.canonicalize()?
        );
        Ok(())
    }

    #[test]
    fn background_relink_checks_symlink_ancestors_and_keeps_external_fixture_paths() -> Result<()> {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = std::env::temp_dir()
            .canonicalize()?
            .join(format!("plastic-relink-boundary-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let _scratch = Scratch(root.clone());
        let project = root.join("project.plastic");
        std::fs::create_dir(&project)?;
        let external = root.join("replacement.mp4");
        std::fs::write(&external, b"fixture media")?;
        let linked = project.join("linked");
        std::os::unix::fs::symlink(&root, &linked)?;
        let external_alias = project.join("external-alias");
        std::os::unix::fs::symlink(&root, &external_alias)?;

        assert!(
            canonical_non_symlink(
                &linked.join("replacement.mp4"),
                Some(&root),
                "replacement media file"
            )
            .is_err()
        );
        let fixture_path = project.join("../replacement.mp4");
        assert_eq!(
            canonical_non_symlink(&fixture_path, Some(&root), "replacement media file")?,
            external.canonicalize()?
        );
        assert_eq!(
            canonical_non_symlink(
                &external_alias.join("replacement.mp4"),
                None,
                "replacement media file"
            )?,
            external.canonicalize()?
        );
        Ok(())
    }

    #[test]
    fn relink_refuses_locked_media_and_unlocked_relink_can_be_undone() {
        let mut project = super::super::tests::project();
        let old = PathBuf::from("missing/clip.mp4");
        let new = PathBuf::from("/replacement/clip.mp4");
        project.media.insert(
            "media".into(),
            plastic_core::model::Media {
                name: "Clip".into(),
                path: old.clone(),
                kind: MediaKind::Video {
                    duration: plastic_core::time::Time::from_millis(2000),
                    width: 320,
                    height: 180,
                    has_audio: false,
                },
            },
        );
        let replacements = [("media".into(), new.clone())];
        project.tracks[0].locked = true;
        assert!(relink_snapshot(&project, replacements.clone()).is_err());
        assert_eq!(project.media["media"].path, old);
        project.tracks[0].locked = false;

        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();
        let mut selected = None;
        let next = HistoryState {
            project: relink_snapshot(&project, replacements).unwrap(),
            selected: None,
        };
        assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future, next));
        assert_eq!(project.media["media"].path, new);
        assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
        assert_eq!(project.media["media"].path, old);
        assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
        assert_eq!(project.media["media"].path, new);
    }
}

//! Projects as the phone names them. An ID stands for a folder that this Mac lists itself, so a phone
//! can never name a path.
use super::*;
use plastic_core::model::{Canvas, Project};
use plastic_core::time::FLICKS_PER_SEC;
use sha2::Digest;
use std::path::Path;

pub(super) const FPS_OPTIONS: &[u32] = &[24, 25, 30, 48, 50, 60];
pub(super) const SHAPE_PRESETS: &[(&str, &str, u32, u32)] = &[
    ("landscape", "16:9 Landscape", 1920, 1080),
    ("portrait", "9:16 Vertical", 1080, 1920),
    ("square", "1:1 Square", 1080, 1080),
    ("classic", "4:3 Classic", 1440, 1080),
    ("tall", "4:5 Social", 1080, 1350),
    ("uhd", "4K Landscape", 3840, 2160),
];

pub(super) fn id(path: &Path) -> String {
    hex::encode(&sha2::Sha256::digest(path.as_os_str().as_encoded_bytes())[..8])
}

/// Library projects, then projects open in a window from anywhere else.
fn paths() -> Result<Vec<PathBuf>> {
    let mut paths: Vec<_> = u5_projects::list(&u5_projects::library_root()?)?.into_iter().map(|row| row.path).collect();
    for project in open_elsewhere() {
        if !paths.contains(&project) { paths.push(project); }
    }
    // A project whose folder just went away must not hide the others.
    Ok(paths.into_iter().filter_map(|path| path.canonicalize().ok()).collect())
}

fn open_elsewhere() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return vec![] };
    menu_windows::ordered(&home.join("Library/Application Support/plastic/editor-windows"))
        .into_iter().map(|window| window.project).collect()
}

pub(super) fn resolve(wanted: &str) -> Result<PathBuf> {
    paths()?.into_iter().find(|path| id(path) == wanted).context("That project is no longer on this Mac.")
}

pub(super) fn validate_canvas(width: u32, height: u32, fps: u32) -> Result<(u32, u32, u32)> {
    anyhow::ensure!(
        (160..=7680).contains(&width) && (160..=7680).contains(&height) && width % 2 == 0 && height % 2 == 0,
        "Choose even frame dimensions between 160 and 7680."
    );
    anyhow::ensure!(
        FPS_OPTIONS.contains(&fps) && FLICKS_PER_SEC % i64::from(fps) == 0,
        "Choose a supported frame rate (24, 25, 30, 48, 50 or 60 fps)."
    );
    Ok((width, height, fps))
}

pub(super) fn clean_folder_stem(name: &str) -> String {
    let mut s = name.trim();
    while let Some(rest) = s.strip_prefix("../").or_else(|| s.strip_prefix("..\\")) {
        s = rest;
    }
    let stem: String = s.chars()
        .map(|c| if c.is_ascii_control() || matches!(c, '/' | '\\' | ':' | '\0') { '-' } else { c })
        .collect();
    let stem = stem.trim_matches(|c: char| c.is_whitespace() || c == '.' || c == '-');
    let stem: String = stem.chars().take(80).collect();
    if stem.is_empty() { "Project".into() } else { stem }
}

pub(super) fn create_project(name: &str, width: u32, height: u32, fps: u32) -> Result<(String, PathBuf)> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "Enter a project name.");
    anyhow::ensure!(name.chars().count() <= 120, "Shorten the project name to 120 characters.");
    let (width, height, fps) = validate_canvas(width, height, fps)?;
    let root = u5_projects::library_root()?;
    std::fs::create_dir_all(&root).context("Create the project library")?;
    let root = root.canonicalize().context("Resolve the project library")?;
    let stage = u5_projects::StagedBundle::new(&root)?;
    let project = Project {
        id: u5_projects::unique_suffix(),
        name: name.to_owned(),
        canvas: Canvas { width, height, fps, sample_rate: 48_000 },
        media: Default::default(),
        tracks: Vec::new(),
        markers: Vec::new(),
        provenance: None,
    };
    project.save_new(stage.path())?;
    let path = stage.publish(&root, &clean_folder_stem(name))?.canonicalize()?;
    Ok((id(&path), path))
}

fn project_json(row: &u5_projects::ProjectRow, path: &Path) -> Value {
    // Not the lease alone: without a window, whoever saves the project holds it for a moment.
    let open = session::window_state(path).is_some();
    let (p1, p2) = u5_dashboard::poster_palette(&row.name);
    let fps = std::fs::read(path.join("project.json")).ok()
        .and_then(|bytes| Project::from_bytes(&bytes).ok())
        .map(|project| project.canvas.fps);
    json!({
        "id": id(path),
        "name": row.name,
        "open_on_mac": open,
        "modified": row.modified.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map(|at| at.as_secs()),
        "modified_label": row.modified_label(std::time::SystemTime::now()),
        "duration": row.duration.map(|time| time.0),
        "width": row.canvas.map(|size| size.0),
        "height": row.canvas.map(|size| size.1),
        "fps": fps,
        "readable": row.canvas.is_some(),
        "has_poster": row.thumbnail.is_some(),
        "palette": [p1, p2],
    })
}

fn list(params: &Value) -> Result<Value> {
    let root = u5_projects::library_root()?;
    let all = u5_projects::list(&root)?;
    let search = params["search"].as_str().unwrap_or("");
    let sort = params["sort"].as_str().unwrap_or("modified");
    let mut rows: Vec<_> = u5_projects::matching(&all, search)
        .filter_map(|row| Some((row, row.path.canonicalize().ok()?)))
        .collect();
    match sort {
        "name" => rows.sort_by(|(a, _), (b, _)| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.path.cmp(&b.path))),
        "duration" => rows.sort_by(|(a, _), (b, _)| b.duration.map(|t| t.0).unwrap_or(0).cmp(&a.duration.map(|t| t.0).unwrap_or(0)).then(a.path.cmp(&b.path))),
        _ => {}
    }
    let projects: Vec<_> = rows.iter().map(|(row, path)| project_json(row, path)).collect();
    let mut elsewhere = Vec::new();
    for path in open_elsewhere().into_iter().filter_map(|path| path.canonicalize().ok()) {
        if all.iter().any(|row| row.path.canonicalize().is_ok_and(|known| known == path)) { continue; }
        // The Mac's own reader of a folder makes the row, so both lists say the same.
        let beside = path.parent().and_then(|folder| u5_projects::list(folder).ok()).unwrap_or_default();
        elsewhere.extend(u5_projects::matching(&beside, search).filter(|row| row.path == path).map(|row| project_json(row, &path)));
    }
    let mut onboarding = u5_dashboard::u5_settings::Onboarding::at(std::env::var_os("HOME").map(PathBuf::from).as_deref());
    let shapes: Vec<_> = SHAPE_PRESETS.iter().map(|(id, label, w, h)| json!({
        "id": id, "label": label, "width": w, "height": h,
    })).collect();
    Ok(json!({
        "projects": projects,
        "elsewhere": elsewhere,
        // Unreadable settings show no welcome, as on the Mac's settings screen the error does.
        "welcome": onboarding.load().is_ok() && !onboarding.completed,
        "shapes": shapes,
        "fps_options": FPS_OPTIONS,
        "trash_count": count_trash(&root),
    }))
}

fn valid_trash_id(raw: &str) -> bool {
    !raw.is_empty() && raw.len() <= 128 && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn trash_root(root: &Path) -> PathBuf {
    root.join(".project-trash")
}

fn count_trash(root: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(trash_root(root)) else { return 0 };
    entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).count()
}

fn find_trash_bundle(holder: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(holder).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("plastic"))
            && path.symlink_metadata().is_ok_and(|meta| meta.is_dir())
            && path.join("project.json").symlink_metadata().is_ok_and(|meta| meta.is_file())
        {
            return Some(path);
        }
    }
    None
}

fn list_trash() -> Result<Value> {
    let root = u5_projects::library_root()?;
    let trash = trash_root(&root);
    let mut items = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&trash) {
        for entry in entries.flatten() {
            let holder = entry.path();
            let Ok(meta) = holder.symlink_metadata() else { continue };
            if !meta.is_dir() { continue; }
            let Some(trash_id) = entry.file_name().to_str().map(str::to_owned) else { continue };
            let Some(bundle) = find_trash_bundle(&holder) else { continue };
            let manifest = bundle.join("project.json");
            let project = std::fs::read(&manifest).ok().and_then(|bytes| Project::from_bytes(&bytes).ok());
            let name = project.as_ref().map(|p| p.name.clone())
                .unwrap_or_else(|| bundle.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            let deleted_at = meta.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map(|at| at.as_secs());
            items.push(json!({
                "trash_id": trash_id,
                "name": name,
                "deleted_at": deleted_at,
                "duration": project.as_ref().map(|p| p.duration().0),
                "width": project.as_ref().map(|p| p.canvas.width),
                "height": project.as_ref().map(|p| p.canvas.height),
            }));
        }
    }
    items.sort_by(|a, b| b["deleted_at"].as_u64().unwrap_or(0).cmp(&a["deleted_at"].as_u64().unwrap_or(0)));
    Ok(json!({ "trash": items }))
}

fn restore_trash(remote: &Arc<Remote>, trash_id: &str) -> Result<Value> {
    anyhow::ensure!(valid_trash_id(trash_id), "Invalid deleted project ID.");
    let root = u5_projects::library_root()?.canonicalize().context("Resolve the project library")?;
    let holder = trash_root(&root).join(trash_id);
    anyhow::ensure!(holder.symlink_metadata().is_ok_and(|meta| meta.is_dir()), "That deleted project is no longer in Trash.");
    let bundle = find_trash_bundle(&holder).context("Deleted project bundle is missing.")?;
    let stem = bundle.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stem = clean_folder_stem(&stem);
    let mut destination = None;
    for index in 1..=1000 {
        let suffix = if index == 1 { String::new() } else { format!(" {index}") };
        let candidate = root.join(format!("{stem}{suffix}.plastic"));
        if candidate.symlink_metadata().is_err() {
            destination = Some(candidate);
            break;
        }
    }
    let destination = destination.context("Could not find a free project folder name.")?;
    std::fs::rename(&bundle, &destination).context("Restore project from Trash")?;
    let _ = std::fs::remove_dir(&holder);
    let canonical = destination.canonicalize()?;
    let project_id = id(&canonical);
    let name = std::fs::read(canonical.join("project.json")).ok()
        .and_then(|bytes| Project::from_bytes(&bytes).ok())
        .map(|p| p.name).unwrap_or(stem);
    remote.emit(None, "library.changed", json!({}));
    Ok(json!({ "id": project_id, "name": name }))
}

fn empty_trash(trash_id: Option<&str>) -> Result<Value> {
    let root = u5_projects::library_root()?;
    let trash = trash_root(&root);
    if !trash.exists() { return Ok(json!({ "removed": 0 })); }
    anyhow::ensure!(trash.symlink_metadata().is_ok_and(|meta| meta.is_dir()), "Invalid trash folder.");
    let mut removed = 0usize;
    if let Some(id) = trash_id {
        anyhow::ensure!(valid_trash_id(id), "Invalid deleted project ID.");
        let holder = trash.join(id);
        if holder.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            std::fs::remove_dir_all(&holder).context("Delete project permanently")?;
            removed = 1;
        }
    } else {
        for entry in std::fs::read_dir(&trash)? {
            let entry = entry?;
            let path = entry.path();
            if path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
                std::fs::remove_dir_all(&path).context("Empty deleted projects")?;
                removed += 1;
            }
        }
    }
    Ok(json!({ "removed": removed }))
}

fn storage_report() -> Result<Value> {
    let root = u5_projects::library_root()?;
    let report = u5_projects::storage(&root)?;
    let overridden = std::env::var_os("PLASTIC_LIBRARY").is_some_and(|v| !v.is_empty());
    let projects: Vec<_> = report.projects.into_iter().map(|(name, bytes)| json!({
        "name": name, "bytes": bytes,
    })).collect();
    Ok(json!({
        "location": root.display().to_string(),
        "overridden": overridden,
        "project_bytes": report.project_bytes,
        "temporary_bytes": report.temporary_bytes,
        "deleted_bytes": report.deleted_bytes,
        "free_bytes": report.free_bytes,
        "projects": projects,
        "moving": library_moves(),
        "destinations": if overridden { vec![] } else {
            destinations(&root).into_iter().map(|(name, path, free)| json!({ "id": id(&path), "name": name, "free_bytes": free })).collect()
        },
    }))
}

/// True while a Plastic window or this service moves the library.
fn library_moves() -> bool {
    home().ok().and_then(|home| std::fs::File::open(home.join("Library/Application Support/plastic/library-root.lock")).ok())
        .is_some_and(|file| matches!(file.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))
}

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute()).context("Set HOME to an absolute path")
}

/// Where the library can go: the Movies folder and each other drive, as a name, a folder and its free space.
fn destinations(root: &Path) -> Vec<(String, PathBuf, u64)> {
    let drives = std::fs::read_dir("/Volumes").into_iter().flatten().flatten().map(|entry| entry.path());
    home().ok().map(|home| home.join("Movies")).into_iter().chain(drives).filter_map(|path| {
        let name = path.file_name()?.to_string_lossy().into_owned();
        if name.starts_with('.') { return None; }
        // The start-up drive is a link in /Volumes. The Movies folder is the place for that one.
        let meta = path.symlink_metadata().ok().filter(|meta| meta.is_dir())?;
        let taken = path.join("Plastic Library").symlink_metadata().is_ok() || root.canonicalize().is_ok_and(|root| path.starts_with(root));
        if taken || meta.permissions().readonly() { return None; }
        let free = u5_projects::disk_free(&path).ok()?;
        Some((name, path, free))
    }).collect()
}

fn move_library(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let root = u5_projects::library_root()?;
    anyhow::ensure!(std::env::var_os("PLASTIC_LIBRARY").is_none_or(|path| path.is_empty()), "PLASTIC_LIBRARY on your Mac sets this location.");
    let wanted = control::text(params, "destination")?;
    let (_, chosen, _) = destinations(&root).into_iter().find(|(_, path, _)| id(path) == wanted).context("That drive is no longer there.")?;
    // An edit that waits for the copy would land in the old library, where nobody looks for it.
    anyhow::ensure!(remote.phones.load(std::sync::atomic::Ordering::Relaxed) <= 1, "Another iPhone is connected. Close Plastic there first.");
    anyhow::ensure!(!remote.jobs.busy(), "Your Mac still runs a job. Wait for it to finish, or cancel it.");
    anyhow::ensure!(!chat_service::any_busy(remote), "A chat is still working. Wait for it to finish, or stop it.");
    anyhow::ensure!(!upload::busy(), "An upload is finishing. Wait for it before moving the library.");
    let shared = remote.clone();
    jobs::start(remote, "library_move", "Move the library", None, move |handle| {
        handle.progress(None, "Copying and checking every project file…");
        let moved = w2_library_storage::move_library(&home()?, &root, &chosen, &handle.cancel);
        // Project IDs come from their folders, so what is open now is the old copy.
        if moved.is_ok() {
            lock(&shared.sessions).clear();
            chat_service::clear_projects(&shared);
        }
        shared.emit(None, "library.changed", json!({}));
        Ok(json!({ "location": moved?.display().to_string() }))
    })
}

fn missing_report(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    let missing_ids = w2_project_recovery::missing_media(&project, &session.dir)?;
    let export_ids = relink::missing_export_media(&project, &session.dir);
    let items: Vec<_> = missing_ids.into_iter().filter_map(|id| {
        let media = project.media.get(&id)?;
        let kind = match media.kind {
            plastic_core::model::MediaKind::Video { .. } => "video",
            plastic_core::model::MediaKind::Audio { .. } => "audio",
            plastic_core::model::MediaKind::Image { .. } => "image",
            plastic_core::model::MediaKind::Code { .. } => "code",
        };
        let filename = media.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let blocks_export = export_ids.contains(&id);
        let clips: Vec<_> = project.tracks.iter().flat_map(|track| &track.items)
            .filter(|item| item.content.media_sources().any(|source| source == id)).map(|item| item.name.as_str()).collect();
        Some(json!({
            "id": id,
            "name": media.name,
            "kind": kind,
            "filename": filename,
            "blocks_export": blocks_export,
            "clips": clips,
        }))
    }).collect();
    Ok(json!({
        "missing": items,
        "export_missing_count": export_ids.len(),
    }))
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        "library.list" => list(params),
        "library.create" => (|| {
            // A project made from media needs no name, as with Import on the Mac's Projects screen.
            let name = params["name"].as_str().map(str::trim).filter(|name| !name.is_empty()).unwrap_or("Imported media");
            let width = params["width"].as_u64().unwrap_or(1920) as u32;
            let height = params["height"].as_u64().unwrap_or(1080) as u32;
            let fps = params["fps"].as_u64().unwrap_or(30) as u32;
            let (project_id, _) = create_project(name, width, height, fps)?;
            remote.emit(None, "library.changed", json!({}));
            Ok(json!({ "id": project_id, "name": name, "width": width, "height": height, "fps": fps }))
        })(),
        "library.sample" => (|| {
            let root = u5_projects::library_root()?;
            let path = u5_projects::create_sample(&root)?.canonicalize()?;
            remote.emit(None, "library.changed", json!({}));
            Ok(json!({ "id": id(&path), "name": "Sample edit" }))
        })(),
        "library.rename" => (|| {
            let project_id = control::text(params, "project")?;
            let name = control::text(params, "name")?;
            let root = u5_projects::library_root()?;
            let path = resolve(project_id)?;
            u5_projects::rename(&root, &path, name)?;
            if let Some(session) = lock(&remote.sessions).get(project_id).cloned() {
                session.poll(remote);
            }
            remote.emit(None, "library.changed", json!({}));
            Ok(json!({ "id": project_id, "name": name.trim() }))
        })(),
        "library.suggest_name" => (|| {
            let project_id = control::text(params, "project")?;
            let root = u5_projects::library_root()?;
            let path = resolve(project_id)?;
            let name = u5_projects::suggest_name(&root, &path)?;
            Ok(json!({ "name": name }))
        })(),
        "library.duplicate" => (|| {
            let project_id = control::text(params, "project")?;
            let root = u5_projects::library_root()?;
            let source = resolve(project_id)?;
            let copy = u5_projects::duplicate(&root, &source)?.canonicalize()?;
            let copy_id = id(&copy);
            let name = std::fs::read(copy.join("project.json")).ok()
                .and_then(|bytes| Project::from_bytes(&bytes).ok())
                .map(|p| p.name).unwrap_or_default();
            remote.emit(None, "library.changed", json!({}));
            Ok(json!({ "id": copy_id, "name": name }))
        })(),
        "library.delete" => (|| {
            const MAX_DELETE_BATCH: usize = 200;
            let root = u5_projects::library_root()?;
            let ids: Vec<String> = if let Some(arr) = params["projects"].as_array() {
                arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()
            } else if let Some(single) = params["project"].as_str() {
                vec![single.to_owned()]
            } else {
                anyhow::bail!("Choose at least one project to delete.");
            };
            anyhow::ensure!(!ids.is_empty(), "Choose at least one project to delete.");
            anyhow::ensure!(ids.len() <= MAX_DELETE_BATCH, "Delete at most {MAX_DELETE_BATCH} projects at a time.");
            let known: HashMap<String, PathBuf> = u5_projects::list(&root)?
                .into_iter()
                .filter_map(|row| {
                    let canon = row.path.canonicalize().ok()?;
                    Some((id(&canon), canon))
                })
                .collect();
            let mut trashed = Vec::new();
            let mut errors = Vec::new();
            for project_id in ids {
                let res = (|| -> Result<Value> {
                    anyhow::ensure!(
                        !chat_service::project_busy(remote, &project_id),
                        "Stop the running chat turn before deleting this project."
                    );
                    let path = known.get(&project_id).cloned().context("That project is no longer on this Mac.")?;
                    let name = std::fs::read(path.join("project.json")).ok()
                        .and_then(|bytes| Project::from_bytes(&bytes).ok())
                        .map(|p| p.name)
                        .unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
                    let destination = u5_projects::move_to_trash(&root, &path)?;
                    lock(&remote.sessions).remove(&project_id);
                    chat_service::drop_project(remote, &project_id);
                    let trash_id = destination.parent()
                        .and_then(|holder| holder.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    Ok(json!({ "id": project_id, "trash_id": trash_id, "name": name }))
                })();
                match res {
                    Ok(entry) => trashed.push(entry),
                    Err(error) => errors.push(json!({ "id": project_id, "error": format!("{error:#}") })),
                }
            }
            if !trashed.is_empty() {
                remote.emit(None, "library.changed", json!({}));
            }
            Ok(json!({ "trashed": trashed, "errors": errors }))
        })(),
        "library.trash" => list_trash(),
        "library.restore" => (|| restore_trash(remote, control::text(params, "trash_id")?))(),
        "library.empty_trash" => empty_trash(params["trash_id"].as_str().filter(|s| !s.is_empty())),
        "library.storage" => storage_report(),
        "library.move" => move_library(remote, params),
        "library.missing" => (|| missing_report(remote, control::text(params, "project")?))(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_folder_stem_rejects_traversal_and_separators() {
        assert_eq!(clean_folder_stem("../../evil/name"), "evil-name");
        assert_eq!(clean_folder_stem("..."), "Project");
        assert_eq!(clean_folder_stem("  My Edit: 2026\\v1  "), "My Edit- 2026-v1");
    }

    #[test]
    fn validate_canvas_enforces_even_bounds_and_fps() {
        assert!(validate_canvas(1920, 1080, 30).is_ok());
        assert!(validate_canvas(1921, 1080, 30).is_err());
        assert!(validate_canvas(100, 100, 30).is_err());
        assert!(validate_canvas(1920, 1080, 29).is_err());
    }

    #[test]
    fn library_delete_rejects_oversized_batches() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let too_many: Vec<String> = (0..201).map(|i| format!("p-{i}")).collect();
        let err = call(&remote, "library.delete", &json!({ "projects": too_many })).unwrap().unwrap_err();
        assert!(err.to_string().contains("at most 200"));
    }
}

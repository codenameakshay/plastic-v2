//! Files coming from the phone, resumable and checked before use.
//!
//! Protocol:
//!   POST   /v1/uploads              {name, size, project | new_project, place?, at?, relink_media?, batch?, client_id?}
//!   GET    /v1/uploads/{id}         → {id, name, size, part_size, parts, received, state, stage, project, result}
//!   PUT    /v1/uploads/{id}/{part}  raw bytes of chunk `part` (8 MB except the last)
//!   POST   /v1/uploads/{id}/finish  {sha256}
//!   DELETE /v1/uploads/{id}         cancel and delete staged parts
use super::*;
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Path as AxumPath},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post, put},
};
use plastic_core::fx::Duck;
use plastic_core::model::{Content, Gain, Item, Media, MediaKind, TrackKind};
use plastic_core::ops::Op;
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_media::probe::{self, ProbeKind};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const PART_SIZE: u64 = 8 * 1024 * 1024;
const MAX_UPLOAD_SIZE: u64 = 50 * 1024 * 1024 * 1024;
const MAX_ACTIVE_UPLOADS: usize = 64;
const MIN_FREE_BUFFER: u64 = 256 * 1024 * 1024;
const STALE_SECS: u64 = 7 * 24 * 3600;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum UploadTarget {
    /// A project file that becomes its own project.
    Library,
    Project { id: String },
    NewProject { name: String, width: u32, height: u32, fps: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum UploadState {
    Receiving,
    Finished,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct UploadMeta {
    id: String,
    name: String,
    size: u64,
    part_size: u64,
    parts: u32,
    target: UploadTarget,
    place: bool,
    #[serde(default)]
    at: Option<i64>,
    #[serde(default)]
    relink_media: Option<String>,
    /// Files that the user chose together.
    #[serde(default)]
    batch: Option<String>,
    /// The file is a song for under the video.
    #[serde(default)]
    music: Option<Song>,
    /// A `.plasticproj` file that becomes a project of the library.
    #[serde(default)]
    archive: bool,
    created_at: u64,
    updated_at: u64,
    state: UploadState,
    #[serde(default)]
    result: Option<Value>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn uploads_root(state: &Path) -> Result<PathBuf> {
    let dir = state.join("uploads");
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    anyhow::ensure!(dir.symlink_metadata()?.is_dir(), "Upload directory is not a regular folder.");
    Ok(dir)
}

fn valid_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Strips directory separators, traversal segments, leading dots and control characters.
pub(super) fn clean_filename(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = leaf.chars()
        .map(|c| if c.is_ascii_control() || matches!(c, '/' | '\\' | ':' | '\0') { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.').trim_start_matches('-');
    let trimmed = trimmed.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "upload".into();
    }
    let (stem, ext) = match trimmed.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() && e.len() <= 12 && e.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            (s, Some(e.to_ascii_lowercase()))
        }
        _ => (trimmed, None),
    };
    let stem: String = stem.chars().take(120).collect();
    let stem = stem.trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    let stem = if stem.is_empty() { "upload" } else { stem };
    match ext {
        Some(ext) => format!("{stem}.{ext}"),
        None => stem.into(),
    }
}

fn part_count(size: u64, part_size: u64) -> u32 {
    size.div_ceil(part_size) as u32
}

fn expected_part_len(size: u64, part_size: u64, part: u32) -> Option<u64> {
    let total = part_count(size, part_size);
    if part >= total { return None; }
    let start = u64::from(part).checked_mul(part_size)?;
    Some((size - start).min(part_size))
}

fn upload_dir(state: &Path, id: &str) -> Result<PathBuf> {
    anyhow::ensure!(valid_id(id), "Invalid upload ID.");
    Ok(uploads_root(state)?.join(id))
}

fn meta_path(dir: &Path) -> PathBuf { dir.join("meta.json") }
fn parts_dir(dir: &Path) -> PathBuf { dir.join("parts") }
fn part_path(dir: &Path, part: u32) -> PathBuf { parts_dir(dir).join(format!("{part}.part")) }

fn read_meta(dir: &Path) -> Result<UploadMeta> {
    let bytes = std::fs::read(meta_path(dir)).context("Upload not found.")?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn write_meta(dir: &Path, meta: &UploadMeta) -> Result<()> {
    let bytes = serde_json::to_vec(meta)?;
    let tmp = dir.join(format!("meta.{}.tmp", u5_projects::unique_suffix()));
    std::fs::write(&tmp, bytes)?;
    if let Err(error) = std::fs::rename(&tmp, meta_path(dir)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error.into());
    }
    Ok(())
}

fn received_parts(dir: &Path, meta: &UploadMeta) -> Vec<u32> {
    let mut found = Vec::new();
    for part in 0..meta.parts {
        let Some(expected) = expected_part_len(meta.size, meta.part_size, part) else { continue };
        if part_path(dir, part).symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == expected) {
            found.push(part);
        }
    }
    found
}

fn check_disk_space(dir: &Path, needed: u64, free_bytes: u64) -> Result<()> {
    let _ = dir;
    let required = needed.saturating_add(MIN_FREE_BUFFER);
    anyhow::ensure!(
        free_bytes >= required,
        "Not enough free disk space on your Mac ({} MB free, need {} MB).",
        free_bytes / (1024 * 1024),
        required / (1024 * 1024)
    );
    Ok(())
}

pub(super) fn ensure_space(dir: &Path, needed: u64) -> Result<()> {
    let free = u5_projects::disk_free(dir)?;
    check_disk_space(dir, needed, free)
}

fn cleanup_stale(state: &Path, max_age: Duration) -> usize {
    let Ok(root) = uploads_root(state) else { return 0 };
    let now = now_secs();
    let max_secs = max_age.as_secs();
    let mut removed = 0;
    let Ok(entries) = std::fs::read_dir(&root) else { return 0 };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) { continue; }
        let touched = path.symlink_metadata().ok().and_then(|m| m.modified().ok()?.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
        let updated = read_meta(&path).ok().map(|m| m.updated_at).max(touched);
        if updated.is_some_and(|at| now.saturating_sub(at) > max_secs) && std::fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Removes uploads nobody finished, and files that a phone has had time to fetch.
pub(super) fn cleanup(state: &Path) {
    cleanup_stale(state, Duration::from_secs(STALE_SECS));
    let old = |path: &Path, age: u64| path.symlink_metadata().ok().filter(|meta| meta.is_file()).and_then(|meta| meta.modified().ok()?.elapsed().ok())
        .is_some_and(|since| since > Duration::from_secs(age));
    let files = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    for folder in ["downloads", "packages"] {
        for path in files(state.join(folder)).filter(|path| old(path, 24 * 3600)) { let _ = std::fs::remove_file(path); }
    }
    // A chat can be opened again much later, so its attachments stay for a while.
    for project in files(state.join("chat-uploads")).filter(|path| path.symlink_metadata().is_ok_and(|m| m.is_dir())) {
        for path in files(project).filter(|path| old(path, 60 * 24 * 3600)) { let _ = std::fs::remove_file(path); }
    }
}

fn http_err(status: StatusCode, error: anyhow::Error) -> axum::response::Response {
    (status, Json(json!({ "error": format!("{error:#}") }))).into_response()
}

fn status_for_error(error: &anyhow::Error) -> StatusCode {
    let msg = format!("{error:#}").to_lowercase();
    let full = error.chain().any(|cause| cause.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::StorageFull));
    if full || msg.contains("not enough free disk space") { StatusCode::INSUFFICIENT_STORAGE }
    else if msg.contains("not found") || msg.contains("no longer on this mac") { StatusCode::NOT_FOUND }
    else if msg.contains("locked") { StatusCode::CONFLICT }
    else { StatusCode::BAD_REQUEST }
}

fn parse_target(body: &Value) -> Result<UploadTarget> {
    if let Some(new_proj) = body.get("new_project").filter(|v| v.is_object()) {
        let name = new_proj["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).context("Enter a project name.")?;
        anyhow::ensure!(name.chars().count() <= 120, "Shorten the project name to 120 characters.");
        let width = new_proj["width"].as_u64().unwrap_or(1920) as u32;
        let height = new_proj["height"].as_u64().unwrap_or(1080) as u32;
        let fps = new_proj["fps"].as_u64().unwrap_or(30) as u32;
        library::validate_canvas(width, height, fps)?;
        return Ok(UploadTarget::NewProject { name: name.to_owned(), width, height, fps });
    }
    let project_id = body["project"].as_str().filter(|s| !s.is_empty()).context("Choose a project for this upload.")?;
    let _ = library::resolve(project_id)?;
    Ok(UploadTarget::Project { id: project_id.to_owned() })
}

fn status_json(dir: &Path, meta: &UploadMeta) -> Value {
    let received = if meta.state == UploadState::Finished {
        (0..meta.parts).collect()
    } else {
        received_parts(dir, meta)
    };
    let project = match &meta.target {
        UploadTarget::Project { id } => json!(id),
        UploadTarget::NewProject { .. } | UploadTarget::Library => Value::Null,
    };
    json!({
        "id": meta.id,
        "name": meta.name,
        "size": meta.size,
        "part_size": meta.part_size,
        "parts": meta.parts,
        "received": received,
        "state": meta.state,
        "stage": lock(&FINISHING).get(&meta.id).filter(|work| Arc::strong_count(work) > 1).map(|work| *lock(&work.stage)),
        "project": project,
        "place": meta.place,
        "relink_media": meta.relink_media,
        "result": meta.result,
    })
}

fn create_upload(state: &Path, body: &Value, free_bytes: Option<u64>) -> Result<Value> {
    let name = clean_filename(body["name"].as_str().context("name is missing")?);
    let size = body["size"].as_u64().filter(|&s| s > 0).context("File size must be positive.")?;
    anyhow::ensure!(size <= MAX_UPLOAD_SIZE, "This file is too large to upload (limit 50 GB).");
    let archive = body["archive"] == true;
    anyhow::ensure!(!archive || name.to_lowercase().ends_with(".plasticproj"), "Choose a .plasticproj file.");
    let target = if archive { UploadTarget::Library } else { parse_target(body)? };
    let relink_media = body["relink_media"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    anyhow::ensure!(
        relink_media.is_none() || matches!(target, UploadTarget::Project { .. }),
        "Choose an existing project to relink media."
    );
    let music: Option<Song> = body.get("music").filter(|v| !v.is_null())
        .map(|music| serde_json::from_value(music.clone())).transpose().context("Invalid music settings.")?;
    anyhow::ensure!(music.as_ref().is_none_or(|music| music.volume <= 200), "Volume must be between 0 and 200.");
    let place = body["place"].as_bool().unwrap_or(false) && relink_media.is_none();
    anyhow::ensure!(
        music.is_none() || (!archive && relink_media.is_none() && place),
        "Music uploads must be placed on a project timeline."
    );
    let at = body["at"].as_i64().filter(|&t| t >= 0);
    let batch = body["batch"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    anyhow::ensure!(batch.as_ref().is_none_or(|batch| batch.len() <= 16 && batch.bytes().all(|b| b.is_ascii_alphanumeric())), "Invalid batch ID.");

    let root = uploads_root(state)?;
    let id = match body["client_id"].as_str().filter(|s| !s.is_empty()) {
        Some(client_id) => {
            anyhow::ensure!(valid_id(client_id), "Invalid upload ID.");
            client_id.to_owned()
        }
        None => u5_projects::unique_suffix(),
    };
    let dir = root.join(&id);
    if dir.exists() {
        let meta = read_meta(&dir)?;
        anyhow::ensure!(meta.size == size, "An upload with this ID already exists for a different file.");
        return Ok(status_json(&dir, &meta));
    }
    // Files still on their way have a claim to the space too.
    let active: Vec<_> = std::fs::read_dir(&root)?.flatten()
        .filter_map(|entry| read_meta(&entry.path()).ok().map(|meta| (entry.path(), meta)))
        .filter(|(_, meta)| meta.state == UploadState::Receiving)
        .collect();
    anyhow::ensure!(active.len() < MAX_ACTIVE_UPLOADS, "Too many unfinished uploads are in progress. Wait for some to finish or cancel them.");
    let coming: u64 = active.iter()
        .map(|(dir, meta)| meta.size.saturating_sub(received_parts(dir, meta).len() as u64 * meta.part_size)).sum();
    match free_bytes {
        Some(free) => check_disk_space(&root, size.saturating_add(coming), free)?,
        None => ensure_space(&root, size.saturating_add(coming))?,
    }
    std::fs::create_dir_all(parts_dir(&dir))?;
    let now = now_secs();
    let meta = UploadMeta {
        id: id.clone(),
        name,
        size,
        part_size: PART_SIZE,
        parts: part_count(size, PART_SIZE),
        target,
        place,
        at,
        relink_media,
        batch,
        music,
        archive,
        created_at: now,
        updated_at: now,
        state: UploadState::Receiving,
        result: None,
    };
    write_meta(&dir, &meta)?;
    Ok(status_json(&dir, &meta))
}

fn store_part(state: &Path, id: &str, part: u32, data: &[u8], free_bytes: Option<u64>) -> Result<Value> {
    let dir = upload_dir(state, id)?;
    let meta = read_meta(&dir)?;
    if meta.state == UploadState::Finished {
        return Ok(json!({ "id": id, "part": part, "complete": true, "state": "finished" }));
    }
    let expected = expected_part_len(meta.size, meta.part_size, part).context("Part number is out of range.")?;
    anyhow::ensure!(data.len() as u64 == expected, "Part {part} has {} bytes; expected {expected}.", data.len());
    let dest = part_path(&dir, part);
    if !dest.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == expected) {
        match free_bytes {
            Some(free) => check_disk_space(&dir, expected, free)?,
            None => ensure_space(&dir, expected)?,
        }
        let tmp = parts_dir(&dir).join(format!("{part}.{}.part.tmp", u5_projects::unique_suffix()));
        if let Err(error) = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, &dest)) {
            let _ = std::fs::remove_file(&tmp);
            return Err(error).context("Save upload part");
        }
    }
    // Only finishing writes the meta file. A late part that wrote it could undo a finish. The folder's time is enough here.
    let _ = std::fs::File::open(&dir).and_then(|dir| dir.set_modified(SystemTime::now()));
    let received = received_parts(&dir, &meta);
    Ok(json!({
        "id": id,
        "part": part,
        "received_count": received.len(),
        "parts": meta.parts,
        "complete": received.len() == meta.parts as usize,
    }))
}

fn assemble_and_verify(dir: &Path, meta: &UploadMeta, expected_sha256: &str) -> Result<PathBuf> {
    let expected = expected_sha256.trim().to_ascii_lowercase();
    anyhow::ensure!(
        expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_hexdigit()),
        "Provide a 64-character SHA-256 hash."
    );
    let received = received_parts(dir, meta);
    anyhow::ensure!(
        received.len() == meta.parts as usize,
        "Upload is incomplete ({} of {} parts received).",
        received.len(),
        meta.parts
    );
    let assembled = dir.join("assembled");
    let mut out = std::fs::File::create(&assembled).context("Create staged upload file")?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = vec![0u8; 256 * 1024];
    for part in 0..meta.parts {
        let mut input = std::fs::File::open(part_path(dir, part))
            .with_context(|| format!("Missing part {part}."))?;
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 { break; }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            total += n as u64;
        }
    }
    out.flush()?;
    drop(out);
    if total != meta.size {
        let _ = std::fs::remove_file(&assembled);
        anyhow::bail!("Upload size mismatch ({total} bytes; expected {}).", meta.size);
    }
    let actual = hex::encode(hasher.finalize());
    if actual != expected {
        let _ = std::fs::remove_file(&assembled);
        // One of the parts is wrong and nothing says which. Ask for all of them again.
        std::fs::remove_dir_all(parts_dir(dir))?;
        std::fs::create_dir_all(parts_dir(dir))?;
        anyhow::bail!("The file changed on the way to your Mac. Send it again.");
    }
    Ok(assembled)
}

pub(super) fn extension_for_probe(info: &probe::Probe, cleaned_name: &str) -> Result<(&'static str, bool)> {
    let orig_ext = Path::new(cleaned_name).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
    match info.kind {
        ProbeKind::Image => {
            let codec = info.video.as_ref().map(|v| v.codec.as_str()).unwrap_or("");
            let ext = match codec {
                "png" => "png",
                "mjpeg" | "ljpeg" => "jpg",
                "webp" => "webp",
                "gif" => "gif",
                "hevc" | "heic" => "heic",
                "tiff" => "tiff",
                "bmp" => "bmp",
                _ => match orig_ext.as_deref() {
                    Some("heic" | "heif") => "heic",
                    Some("tif" | "tiff") => "tiff",
                    Some("bmp") => "bmp",
                    Some("png") => "png",
                    Some("jpg" | "jpeg") => "jpg",
                    Some("webp") => "webp",
                    Some("gif") => "gif",
                    _ => "png",
                },
            };
            Ok((ext, true))
        }
        ProbeKind::Video => {
            let ext = match orig_ext.as_deref() {
                Some("mov") => "mov",
                Some("mp4" | "m4v") => "mp4",
                Some("mkv") => "mkv",
                Some("webm") => "webm",
                Some("avi") => "avi",
                Some("wmv") => "wmv",
                Some("flv") => "flv",
                Some("mts") => "mts",
                Some("m2ts") => "m2ts",
                _ => "mp4",
            };
            Ok((ext, false))
        }
        ProbeKind::Audio => {
            let codec = info.audio.as_ref().map(|a| a.codec.as_str()).unwrap_or("");
            let ext = match codec {
                "aac" => "m4a",
                "mp3" => "mp3",
                "flac" => "flac",
                "opus" => "opus",
                "vorbis" => "ogg",
                _ if codec.starts_with("pcm_") => "wav",
                _ => match orig_ext.as_deref() {
                    Some("m4a" | "mp3" | "wav" | "aif" | "aiff" | "flac" | "ogg" | "opus") => "m4a",
                    _ => "m4a",
                },
            };
            Ok((ext, false))
        }
        ProbeKind::Unknown => anyhow::bail!("This file is not a supported video, audio or image."),
    }
}

fn ensure_project_media_dir(project_dir: &Path) -> Result<PathBuf> {
    let media_dir = project_dir.canonicalize()?.join("media");
    match std::fs::create_dir(&media_dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    anyhow::ensure!(
        media_dir.symlink_metadata()?.is_dir() && media_dir.canonicalize()? == media_dir,
        "Project media folder must not be a symlink."
    );
    Ok(media_dir)
}

fn unique_media_file(media_dir: &Path, stem: &str, ext: &str) -> PathBuf {
    for n in 1..=10_000 {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem}-{n}.{ext}") };
        let candidate = media_dir.join(name);
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
    media_dir.join(format!("{stem}-{}.{ext}", u5_projects::unique_suffix()))
}

/// A new file in the project folder. It goes away again unless the edit that uses it was saved.
pub(super) struct Unsaved(pub PathBuf);

impl Drop for Unsaved {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() { let _ = std::fs::remove_file(&self.0); }
    }
}

/// Moves a checked file of our own into the project, converted first when the window's import would convert it too.
pub(super) fn take_into_project(project_dir: &Path, file: &Path, cancel: &Cancel, converting: impl FnOnce()) -> Result<PathBuf> {
    let name = file.file_name().and_then(|name| name.to_str()).unwrap_or("upload");
    let Some(conversion) = w2_media_ingest::Conversion::for_path(file) else {
        let ext = file.extension().and_then(|ext| ext.to_str()).unwrap_or("bin");
        return move_into_project(file, project_dir, name, ext);
    };
    converting();
    let converted = conversion.run(project_dir, file, cancel);
    let _ = std::fs::remove_file(file);
    converted
}

/// Files inside the project are stored relative to it, so the project can move.
pub(super) fn stored_path(project_dir: &Path, file: &Path) -> Result<PathBuf> {
    Ok(file.strip_prefix(project_dir.canonicalize()?).unwrap_or(file).to_path_buf())
}

pub(super) fn media_kind(info: &probe::Probe) -> Result<MediaKind> {
    let duration = Time::from_secs_ms(info.duration);
    Ok(match (&info.video, &info.audio) {
        (Some(v), _) if matches!(info.kind, ProbeKind::Image) => MediaKind::Image { width: v.width, height: v.height },
        // The video of a sound file is its cover.
        (_, Some(_)) if matches!(info.kind, ProbeKind::Audio) => MediaKind::Audio { duration },
        (Some(v), a) => MediaKind::Video { width: v.width, height: v.height, duration, has_audio: a.is_some() },
        (None, Some(_)) => MediaKind::Audio { duration },
        _ => anyhow::bail!("This file has no video, audio or image."),
    })
}

/// Adds a file to the library under a free ID, and to the timeline when `at` is given.
pub(super) fn add_media(next: &mut Project, media: Media, at: Option<Time>) -> Result<(String, Option<String>)> {
    let stem: String = Path::new(&media.name).file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
        .chars().take(40).map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let stem = Some(stem.trim_matches('-')).filter(|stem| !stem.is_empty()).unwrap_or("media");
    let id = std::iter::once(stem.to_owned()).chain((2..).map(|n| format!("{stem}-{n}")))
        .find(|id| !next.media.contains_key(id)).expect("free media id");
    ops::add_media(next, &id, media.clone())?;
    let fps = next.canvas.fps;
    let placed = match at {
        Some(at) => magnet::place(next, &id, media, at, fps)?.0,
        None => None,
    };
    Ok((id, placed))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Song {
    volume: u16,
    under_speech: bool,
    #[serde(default)]
    replace: bool,
}

/// Clears the unlocked music from `at` on, except `keep`. Music that began before plays until `at`.
pub(super) fn clear_music(project: &mut Project, at: Time, keep: Option<&str>) -> Result<bool> {
    let old: Vec<(String, bool)> = project.tracks.iter()
        .filter(|track| track.kind == TrackKind::Audio && !track.locked && track.name.to_ascii_lowercase().contains("music"))
        .flat_map(|track| &track.items)
        .filter(|item| item.end > at && keep != Some(item.id.as_str()))
        .map(|item| (item.id.clone(), item.start < at))
        .collect();
    for (item, earlier) in &old {
        let item = item.clone();
        ops::apply(project, &if *earlier { Op::TrimEnd { item, end: at } } else { Op::Delete { item } })?;
    }
    Ok(!old.is_empty())
}

/// Puts a song where `plastic music` puts its own, so transcription and cuts know that it is music. It ends with the video.
fn place_song(project: &mut Project, id: &str, media: &Media, at: Time, song: &Song) -> Result<Option<String>> {
    let MediaKind::Audio { duration } = media.kind else { anyhow::bail!("Choose a sound file for the music.") };
    anyhow::ensure!(duration > Time::ZERO, "This sound file is empty.");
    // Whoever has just watched the video has the playhead at its end, and wants the song under it.
    // How long the video is without its music.
    let mut silent = project.clone();
    clear_music(&mut silent, Time::ZERO, None)?;
    let video = silent.duration();
    let at = if at >= video { Time::ZERO } else { at };
    let full_end = Time(at.0.checked_add(duration.0).context("Start time is out of range.")?);
    if song.replace {
        clear_music(project, at, None)?;
    }
    let track = match project.tracks.iter().find(|track| track.kind == TrackKind::Audio && track.name == "Music" && !track.locked) {
        Some(track) => track.id.clone(),
        None => {
            let id = std::iter::once("music".to_owned()).chain((2..).map(|n| format!("music-{n}")))
                .find(|id| project.tracks.iter().all(|track| &track.id != id)).expect("free track id");
            ops::apply(project, &Op::AddTrack { id: id.clone(), name: "Music".into(), kind: TrackKind::Audio, index: usize::MAX })?;
            id
        }
    };
    let end = if video > at { full_end.min(video) } else { full_end };
    let mut gain = Gain { volume: song.volume, ..Gain::UNITY };
    // The values of `plastic audio duck`.
    gain.fx.duck = song.under_speech.then_some(Duck { amount_db: -12.0, threshold_db: -35.0, attack: 0.15, release: 0.4 });
    let item = Item {
        id: String::new(), name: media.name.clone(), start: at, end, hidden: false, z_index: 0.0, unsupported: Default::default(),
        content: Content::Audio { media: id.into(), src_in: Time::ZERO, gain, speed: Default::default() },
    };
    ops::apply(project, &Op::Insert { track, item: Box::new(item) })
}

/// Files of one batch go on the timeline one after another.
fn next_place(project: &Project, placed: &[String], at: Option<Time>) -> Time {
    placed.iter().filter_map(|id| ops::find(project, id)).map(|(row, index)| project.tracks[row].items[index].end).max()
        .or(at).unwrap_or_else(|| project.duration())
}

/// The clips that finished uploads of this batch made.
fn placed_in_batch(state: &Path, batch: &str) -> Vec<String> {
    let Ok(entries) = uploads_root(state).and_then(|root| Ok(std::fs::read_dir(root)?)) else { return vec![] };
    entries.flatten().filter_map(|entry| read_meta(&entry.path()).ok())
        .filter(|meta| meta.batch.as_deref() == Some(batch))
        .filter_map(|meta| meta.result?["item_id"].as_str().map(str::to_owned)).collect()
}

fn move_into_project(assembled: &Path, project_dir: &Path, cleaned_name: &str, ext: &str) -> Result<PathBuf> {
    let media_dir = ensure_project_media_dir(project_dir)?;
    let stem = Path::new(cleaned_name).file_stem().and_then(|s| s.to_str()).unwrap_or("upload");
    let stem = if stem.is_empty() { "upload" } else { stem };
    let destination = unique_media_file(&media_dir, stem, ext);
    if std::fs::rename(assembled, &destination).is_err() {
        std::fs::copy(assembled, &destination).context("Copy upload into project")?;
        let _ = std::fs::remove_file(assembled);
    }
    Ok(destination)
}

/// One upload that is being checked, converted and added.
#[derive(Default)]
struct Finishing {
    turn: Mutex<()>,
    cancel: Cancel,
    stage: Mutex<&'static str>,
}

impl Finishing {
    fn say(&self, stage: &'static str) { *lock(&self.stage) = stage; }
}

static FINISHING: Mutex<BTreeMap<String, Arc<Finishing>>> = Mutex::new(BTreeMap::new());
static FINISH_SLOTS: std::sync::LazyLock<tokio::sync::Semaphore> = std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(4));

pub(super) fn busy() -> bool {
    lock(&FINISHING).values().any(|work| Arc::strong_count(work) > 1)
}

/// Makes a project of the library from an uploaded `.plasticproj` file. The command line does the work: it takes
/// only media paths inside the file.
fn open_archive(remote: &Arc<Remote>, dir: &Path, mut meta: UploadMeta, assembled: &Path, work: &Finishing) -> Result<Value> {
    let named = dir.join(&meta.name);
    std::fs::rename(assembled, &named).context("Name the uploaded file")?;
    // A small file can hold very much. "3 files, 1200 bytes uncompressed, …"
    let listed = std::process::Command::new("/usr/bin/zipinfo").arg("-t").arg(&named).output().context("read the project file")?;
    let text = String::from_utf8_lossy(&listed.stdout).into_owned();
    let bytes = text.split(" bytes uncompressed").next().and_then(|start| start.rsplit([' ', ',']).next()?.parse::<u64>().ok())
        .filter(|_| listed.status.success()).context("This is not a Plastic project file.")?;
    // It is unpacked once and copied once.
    ensure_space(&u5_projects::library_root()?, bytes.saturating_mul(2))?;
    work.say("adding");
    let made = jobs::ask_plastic(&["project".into(), "import".into(), named.clone().into()])?;
    let path = PathBuf::from(made["project"].as_str().context("The project was not made.")?).canonicalize()?;
    let _ = std::fs::remove_file(&named);
    let result = json!({
        "id": meta.id, "project": library::id(&path), "name": path.file_stem().map(|stem| stem.to_string_lossy()),
        "missing_media": made["missing_media"].as_array().map_or(0, Vec::len), "created_project": true, "state": "finished",
    });
    meta.state = UploadState::Finished;
    meta.updated_at = now_secs();
    meta.result = Some(result.clone());
    write_meta(dir, &meta)?;
    let _ = std::fs::remove_dir_all(parts_dir(dir));
    remote.emit(None, "library.changed", json!({}));
    Ok(result)
}

fn finish_upload(remote: &Arc<Remote>, id: &str, sha256: &str) -> Result<Value> {
    // A phone that lost the answer asks again while the first request still runs. The second then finds the result.
    // One lock for each upload, so a large file does not hold up the others.
    let work = {
        let mut all = lock(&FINISHING);
        all.retain(|_, work| Arc::strong_count(work) > 1);
        all.entry(id.to_owned()).or_default().clone()
    };
    let _turn = lock(&work.turn);
    work.say("checking");
    let dir = upload_dir(&remote.state, id)?;
    let mut meta = read_meta(&dir)?;
    if meta.state == UploadState::Finished && let Some(result) = &meta.result {
        return Ok(result.clone());
    }
    ensure_space(&dir, meta.size)?;
    let assembled = assemble_and_verify(&dir, &meta, sha256)?;
    if meta.archive { return open_archive(remote, &dir, meta, &assembled, &work); }
    let info = probe::probe_untrusted(&assembled).map_err(|e| {
        let _ = std::fs::remove_file(&assembled);
        anyhow::anyhow!("This file is not a supported video, audio or image: {e:#}")
    })?;
    let (ext, _) = extension_for_probe(&info, &meta.name).map_err(|e| {
        let _ = std::fs::remove_file(&assembled);
        e
    })?;
    if meta.music.is_some() && !matches!(info.kind, ProbeKind::Audio) {
        let _ = std::fs::remove_file(&assembled);
        anyhow::bail!("Choose a sound file for the music.");
    }

    // Resolve or create the target project once, persisting the ID so a retried finish never duplicates it.
    let (project_id, project_dir, created_new) = match meta.target.clone() {
        UploadTarget::Project { id } => (id.clone(), library::resolve(&id)?, false),
        UploadTarget::Library => anyhow::bail!("Choose a project for this upload."),
        UploadTarget::NewProject { name, width, height, fps } => {
            let (proj_id, proj_dir) = library::create_project(&name, width, height, fps)?;
            meta.target = UploadTarget::Project { id: proj_id.clone() };
            meta.updated_at = now_secs();
            write_meta(&dir, &meta)?;
            (proj_id, proj_dir, true)
        }
    };

    // The file has its own name while it is converted, because the converted file is named after it.
    let named = dir.join(Path::new(&meta.name).with_extension(ext).file_name().context("upload filename")?);
    std::fs::rename(&assembled, &named).context("Name the uploaded file")?;
    let mut kept = Unsaved(take_into_project(&project_dir, &named, &work.cancel, || work.say("converting"))?);
    work.say("adding");
    let final_path = kept.0.canonicalize()?;
    let final_info = probe::probe_untrusted(&final_path).context("Read imported media file")?;
    let media = Media { name: meta.name.clone(), path: stored_path(&project_dir, &final_path)?, kind: media_kind(&final_info)? };
    let session = remote.session(&project_id)?;
    let op_id = match &meta.batch {
        // Files chosen together share the start of their edit ID.
        Some(batch) => format!("batch-{batch}-{id}"),
        None => format!("upload-{id}"),
    };
    let placed_before = meta.batch.as_deref().filter(|_| meta.place).map(|batch| placed_in_batch(&remote.state, batch)).unwrap_or_default();
    let ran = std::sync::atomic::AtomicBool::new(false);
    let label = if meta.relink_media.is_some() { "Relink media (iPhone)" } else { "Import media (iPhone)" };
    work.cancel.check()?;
    let edit_answer = session.change_extra(remote, &op_id, label, |current| {
        ran.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(target_id) = &meta.relink_media {
            let existing = current.media.get(target_id).context("Media is no longer in the project.")?;
            relink::check_replacement(&existing.kind, &final_path)?;
            let next = relink::relink_snapshot(current, [(target_id.clone(), media.path.clone())])?;
            return Ok((next, None, json!({ "media_id": target_id, "item_id": Value::Null })));
        }
        let mut next = current.clone();
        let at = meta.place.then(|| if meta.music.is_some() && placed_before.is_empty() {
            meta.at.map(Time).unwrap_or(Time::ZERO)
        } else {
            next_place(current, &placed_before, meta.at.map(Time))
        });
        let (media_id, mut selected) = add_media(&mut next, media.clone(), at.filter(|_| meta.music.is_none()))?;
        if let (Some(song), Some(at)) = (&meta.music, at) { selected = place_song(&mut next, &media_id, &media, at, song)?; }
        Ok((next, selected.clone(), json!({ "media_id": media_id, "item_id": selected })))
    })?;
    // An edit that was already saved keeps its own copy of the file. This one is then not used.
    if ran.load(std::sync::atomic::Ordering::Relaxed) { kept.0 = PathBuf::new(); }

    let media_id = edit_answer["media_id"].as_str().unwrap_or_default().to_owned();
    let item_id = edit_answer["item_id"].as_str().map(str::to_owned);
    let result = json!({
        "id": id,
        "project": project_id,
        "media_id": media_id,
        "item_id": item_id,
        "name": meta.name,
        "created_project": created_new,
        "relinked": meta.relink_media.is_some(),
        "state": "finished",
    });
    meta.state = UploadState::Finished;
    meta.updated_at = now_secs();
    meta.result = Some(result.clone());
    write_meta(&dir, &meta)?;
    let _ = std::fs::remove_dir_all(parts_dir(&dir));
    if created_new {
        remote.emit(None, "library.changed", json!({}));
    }
    remote.emit(Some(&project_id), "upload.finished", result.clone());
    Ok(result)
}

async fn post_create(State(remote): State<Arc<Remote>>, Json(body): Json<Value>) -> axum::response::Response {
    match tokio::task::spawn_blocking(move || create_upload(&remote.state, &body, None)).await {
        Ok(Ok(value)) => (StatusCode::CREATED, Json(value)).into_response(),
        Ok(Err(error)) => http_err(status_for_error(&error), error),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, anyhow::anyhow!("Could not start upload.")),
    }
}

async fn get_status(State(remote): State<Arc<Remote>>, AxumPath(id): AxumPath<String>) -> axum::response::Response {
    match tokio::task::spawn_blocking(move || {
        let dir = upload_dir(&remote.state, &id)?;
        let meta = read_meta(&dir)?;
        Ok::<_, anyhow::Error>(status_json(&dir, &meta))
    }).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => http_err(status_for_error(&error), error),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, anyhow::anyhow!("Could not read upload.")),
    }
}

async fn put_part(
    State(remote): State<Arc<Remote>>,
    AxumPath((id, part)): AxumPath<(String, u32)>,
    body: Bytes,
) -> axum::response::Response {
    match tokio::task::spawn_blocking(move || store_part(&remote.state, &id, part, &body, None)).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => http_err(status_for_error(&error), error),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, anyhow::anyhow!("Could not save upload part.")),
    }
}

async fn post_finish(
    State(remote): State<Arc<Remote>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let Ok(_permit) = FINISH_SLOTS.acquire().await else {
        return http_err(StatusCode::INTERNAL_SERVER_ERROR, anyhow::anyhow!("Could not finish upload."));
    };
    match tokio::task::spawn_blocking(move || {
        let sha256 = body["sha256"].as_str().context("sha256 is missing.")?;
        finish_upload(&remote, &id, sha256)
    }).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => http_err(status_for_error(&error), error),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, anyhow::anyhow!("Could not finish upload.")),
    }
}

async fn delete_upload(State(remote): State<Arc<Remote>>, AxumPath(id): AxumPath<String>) -> axum::response::Response {
    match tokio::task::spawn_blocking(move || {
        let dir = upload_dir(&remote.state, &id)?;
        if !dir.exists() { return Ok::<_, anyhow::Error>(json!({ "id": id, "deleted": false })); }
        // A conversion can take minutes. Stop it, then look at what is there.
        let work = lock(&FINISHING).get(&id).cloned();
        if let Some(work) = &work { work.cancel.cancel(); }
        let _turn = work.as_ref().map(|work| lock(&work.turn));
        if read_meta(&dir).is_ok_and(|meta| meta.state == UploadState::Finished) {
            return Ok(json!({ "id": id, "state": "finished", "deleted": false }));
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(json!({ "id": id, "deleted": true }))
    }).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => http_err(status_for_error(&error), error),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, anyhow::anyhow!("Could not cancel upload.")),
    }
}

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new()
        .route("/v1/uploads", post(post_create))
        .route("/v1/uploads/{id}", get(get_status).delete(delete_upload))
        .route("/v1/uploads/{id}/{part}", put(put_part).layer(DefaultBodyLimit::max(PART_SIZE as usize + 64 * 1024)))
        .route("/v1/uploads/{id}/finish", post(post_finish))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempState(PathBuf);
    impl TempState {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("plastic-upload-test-{label}-{}", u5_projects::unique_suffix()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempState {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn seed_meta(state: &Path, id: &str, name: &str, size: u64) -> PathBuf {
        let dir = uploads_root(state).unwrap().join(id);
        std::fs::create_dir_all(parts_dir(&dir)).unwrap();
        let meta = UploadMeta {
            id: id.into(),
            name: clean_filename(name),
            size,
            part_size: 4,
            parts: part_count(size, 4),
            target: UploadTarget::Project { id: "0123456789abcdef".into() },
            place: false,
            at: None,
            relink_media: None,
            batch: None,
            music: None,
            archive: false,
            created_at: now_secs(),
            updated_at: now_secs(),
            state: UploadState::Receiving,
            result: None,
        };
        write_meta(&dir, &meta).unwrap();
        dir
    }

    #[test]
    fn clean_filename_blocks_path_tricks() {
        assert_eq!(clean_filename("../../etc/passwd"), "passwd");
        assert_eq!(clean_filename("C:\\Users\\a\\..\\clip.MP4"), "clip.mp4");
        assert_eq!(clean_filename(".."), "upload");
        assert_eq!(clean_filename(".hidden"), "hidden");
        assert_eq!(clean_filename("good\0name.mov"), "good_name.mov");
        assert_eq!(clean_filename("--flag.mov"), "flag.mov");
        assert_eq!(clean_filename("---"), "upload");
    }

    #[test]
    fn create_upload_rejects_relink_on_new_project_and_caps_active_uploads() {
        let tmp = TempState::new("limits");
        assert!(create_upload(&tmp.0, &json!({
            "name": "a.mov", "size": 4, "new_project": {"name": "New"}, "relink_media": "m1"
        }), Some(1024 * 1024 * 1024)).is_err());
        for i in 0..MAX_ACTIVE_UPLOADS {
            seed_meta(&tmp.0, &format!("upload-{i:04}"), "a.mov", 4);
        }
        let err = create_upload(&tmp.0, &json!({
            "name": "extra.mov", "size": 4, "new_project": {"name": "New"}
        }), Some(1024 * 1024 * 1024)).unwrap_err();
        assert!(err.to_string().contains("Too many unfinished uploads"), "{err:#}");
    }

    #[test]
    fn lost_and_repeated_parts_resume_cleanly() {
        let tmp = TempState::new("parts");
        let dir = seed_meta(&tmp.0, "upload-test-1", "demo.bin", 10);
        // Send part 0 and part 2 (part 1 lost).
        store_part(&tmp.0, "upload-test-1", 0, b"abcd", Some(1024 * 1024 * 1024)).unwrap();
        store_part(&tmp.0, "upload-test-1", 2, b"ij", Some(1024 * 1024 * 1024)).unwrap();
        // Repeat part 0: idempotent.
        store_part(&tmp.0, "upload-test-1", 0, b"abcd", Some(1024 * 1024 * 1024)).unwrap();
        let status = status_json(&dir, &read_meta(&dir).unwrap());
        assert_eq!(status["received"], json!([0, 2]));
        // Finishing with a lost part fails.
        let hash = hex::encode(Sha256::digest(b"abcdefghij"));
        assert!(assemble_and_verify(&dir, &read_meta(&dir).unwrap(), &hash).is_err());
        // Simulate service restart: re-read from disk and upload missing part 1.
        store_part(&tmp.0, "upload-test-1", 1, b"efgh", Some(1024 * 1024 * 1024)).unwrap();
        let assembled = assemble_and_verify(&dir, &read_meta(&dir).unwrap(), &hash).unwrap();
        assert_eq!(std::fs::read(assembled).unwrap(), b"abcdefghij");
    }

    #[test]
    fn wrong_hash_rejects_and_removes_assembled_file() {
        let tmp = TempState::new("hash");
        let dir = seed_meta(&tmp.0, "upload-test-2", "clip.mp4", 4);
        store_part(&tmp.0, "upload-test-2", 0, b"data", Some(1024 * 1024 * 1024)).unwrap();
        let bad = "0".repeat(64);
        let err = assemble_and_verify(&dir, &read_meta(&dir).unwrap(), &bad).unwrap_err();
        assert!(format!("{err:#}").contains("changed on the way"));
        assert!(!dir.join("assembled").exists());
        assert!(received_parts(&dir, &read_meta(&dir).unwrap()).is_empty(), "a retry must send every part again");
    }

    #[test]
    fn disk_full_is_rejected_before_writing() {
        let tmp = TempState::new("disk");
        let dir = seed_meta(&tmp.0, "upload-test-3", "big.mov", 10);
        let err = store_part(&tmp.0, "upload-test-3", 0, b"abcd", Some(1024)).unwrap_err();
        assert!(format!("{err:#}").contains("Not enough free disk space"));
        assert!(!part_path(&dir, 0).exists());
    }

    #[test]
    fn stale_uploads_are_cleaned_up() {
        let tmp = TempState::new("stale");
        let old = seed_meta(&tmp.0, "upload-old-1", "old.mp4", 4);
        let mut meta = read_meta(&old).unwrap();
        meta.updated_at = now_secs().saturating_sub(STALE_SECS + 10);
        write_meta(&old, &meta).unwrap();
        // A part that arrived lately keeps an upload, whatever its meta file says.
        assert_eq!(cleanup_stale(&tmp.0, Duration::from_secs(STALE_SECS)), 0);
        std::fs::File::open(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(STALE_SECS + 10)).unwrap();
        let fresh = seed_meta(&tmp.0, "upload-fresh-1", "fresh.mp4", 4);
        assert_eq!(cleanup_stale(&tmp.0, Duration::from_secs(STALE_SECS)), 1);
        assert!(!old.exists());
        assert!(fresh.exists());
    }

    #[test]
    fn a_new_file_goes_away_unless_its_edit_was_saved() {
        let tmp = TempState::new("unsaved");
        let file = |name: &str| { let path = tmp.0.join(name); std::fs::write(&path, b"x").unwrap(); path };
        let lost = file("lost.mp4");
        drop(Unsaved(lost.clone()));
        assert!(!lost.exists());
        let saved = file("saved.mp4");
        let mut guard = Unsaved(saved.clone());
        guard.0 = PathBuf::new();
        drop(guard);
        assert!(saved.exists());
    }

    #[test]
    fn files_of_one_batch_follow_each_other() {
        let mut project = crate::tests::project();
        project.tracks.clear();
        let still = |name: &str| Media { name: name.into(), path: name.into(), kind: MediaKind::Image { width: 4, height: 4 } };
        let playhead = Time::from_millis(1000);
        let (first, one) = add_media(&mut project, still("IMG 1.png"), Some(playhead)).unwrap();
        let placed = vec![one.unwrap()];
        let at = next_place(&project, &placed, Some(playhead));
        assert_eq!(at, Time::from_millis(6000));
        let (second, _) = add_media(&mut project, still("IMG 1.png"), Some(at)).unwrap();
        assert_eq!((first.as_str(), second.as_str()), ("img-1", "img-1-2"));
        assert_eq!(project.tracks[0].items[1].start, at);
        // After an undo of the first file, the next one goes to the playhead again.
        assert_eq!(next_place(&project, &["gone".into()], Some(playhead)), playhead);
    }

    #[test]
    fn a_song_goes_under_the_video_as_music() {
        let mut project = crate::tests::project();
        let video = project.duration();
        assert!(video > Time::ZERO);
        let song = Media { name: "song.m4a".into(), path: "song.m4a".into(), kind: MediaKind::Audio { duration: video + Time::from_millis(60_000) } };
        let (id, none) = add_media(&mut project, song.clone(), None).unwrap();
        assert_eq!(none, None);
        let item = place_song(&mut project, &id, &song, Time::ZERO, &Song { volume: 25, under_speech: true, replace: false }).unwrap().unwrap();
        let (row, index) = ops::find(&project, &item).unwrap();
        let item = &project.tracks[row].items[index];
        assert_eq!((project.tracks[row].name.as_str(), item.start, item.end), ("Music", Time::ZERO, video));
        let Content::Audio { gain, .. } = &item.content else { panic!("not a sound") };
        assert_eq!((gain.volume, gain.fx.duck.is_some()), (25, true));
        let still = Media { name: "a.png".into(), path: "a.png".into(), kind: MediaKind::Image { width: 4, height: 4 } };
        assert!(place_song(&mut project, &id, &still, Time::ZERO, &Song { volume: 25, under_speech: false, replace: false }).is_err());
    }

    #[test]
    fn music_upload_limits_null_and_older_meta_are_handled() {
        let tmp = TempState::new("music-limits");
        let space = Some(1024 * 1024 * 1024);
        // Null music is treated as absent, and retries with the same client_id are idempotent.
        let created = create_upload(&tmp.0, &json!({
            "name": "a.mov", "size": 4, "new_project": {"name": "New"}, "music": null, "client_id": "upload-music-1"
        }), space).unwrap();
        let retry = create_upload(&tmp.0, &json!({
            "name": "a.mov", "size": 4, "new_project": {"name": "New"}, "music": null, "client_id": "upload-music-1"
        }), space).unwrap();
        assert_eq!(created["id"], retry["id"]);
        // Volume > 200, music + archive, and music with place=false are rejected.
        assert!(create_upload(&tmp.0, &json!({
            "name": "s.m4a", "size": 4, "new_project": {"name": "New"}, "place": true, "music": {"volume": 201, "under_speech": true}
        }), space).is_err());
        assert!(create_upload(&tmp.0, &json!({
            "name": "p.plasticproj", "size": 4, "archive": true, "place": true, "music": {"volume": 25, "under_speech": false}
        }), space).is_err());
        assert!(create_upload(&tmp.0, &json!({
            "name": "s.m4a", "size": 4, "new_project": {"name": "New"}, "place": false, "music": {"volume": 25, "under_speech": false}
        }), space).is_err());
        // Older UploadMeta on disk without the music field still loads.
        let older = json!({
            "id": "upload-old-meta", "name": "a.mov", "size": 4, "part_size": 4, "parts": 1,
            "target": {"kind": "project", "id": "0123456789abcdef"}, "place": true,
            "created_at": 1, "updated_at": 1, "state": "receiving"
        });
        let parsed: UploadMeta = serde_json::from_value(older).unwrap();
        assert!(parsed.music.is_none());
    }

    #[test]
    fn place_song_handles_empty_project_locked_music_overflow_and_atomic_replace() {
        let dur = Time::from_millis(30_000);
        let song = Media { name: "song.m4a".into(), path: "song.m4a".into(), kind: MediaKind::Audio { duration: dur } };
        let spec = Song { volume: 25, under_speech: true, replace: false };

        // Empty project: song keeps its full duration.
        let mut empty = crate::tests::project();
        empty.tracks.clear();
        let (id, _) = add_media(&mut empty, song.clone(), None).unwrap();
        let placed = place_song(&mut empty, &id, &song, Time::ZERO, &spec).unwrap().unwrap();
        let (row, idx) = ops::find(&empty, &placed).unwrap();
        assert_eq!((empty.tracks[row].items[idx].start, empty.tracks[row].items[idx].end), (Time::ZERO, dur));

        // A place after the end means under the video, and a huge one must not overflow. Sound without a length is refused.
        let late = place_song(&mut empty, &id, &song, Time(i64::MAX - 1), &spec).unwrap().unwrap();
        let (row, idx) = ops::find(&empty, &late).unwrap();
        assert_eq!(empty.tracks[row].items[idx].start, Time::ZERO);
        let zero = Media { name: "z.m4a".into(), path: "z.m4a".into(), kind: MediaKind::Audio { duration: Time::ZERO } };
        assert!(place_song(&mut empty, &id, &zero, Time::ZERO, &spec).is_err());

        // Locked Music track is left untouched; a new unlocked Music track is added.
        let mut locked = crate::tests::project();
        let video = locked.duration();
        let (id1, _) = add_media(&mut locked, song.clone(), None).unwrap();
        let first = place_song(&mut locked, &id1, &song, Time::ZERO, &spec).unwrap().unwrap();
        let (m_row, _) = ops::find(&locked, &first).unwrap();
        locked.tracks[m_row].locked = true;
        let second = place_song(&mut locked, &id1, &song, Time::ZERO, &Song { replace: true, ..spec.clone() }).unwrap().unwrap();
        let (m_row2, _) = ops::find(&locked, &second).unwrap();
        assert_ne!(m_row, m_row2);
        assert_eq!(locked.tracks[m_row].items.len(), 1, "locked Music track must not be modified");

        // Replace deletes unlocked music from `at` onward and trims the new song to the video duration.
        locked.tracks[m_row2].items[0].end = video + Time::from_millis(60_000);
        let song2 = Media { name: "song2.m4a".into(), path: "song2.m4a".into(), kind: MediaKind::Audio { duration: dur } };
        let (id2, _) = add_media(&mut locked, song2.clone(), None).unwrap();
        let third = place_song(&mut locked, &id2, &song2, Time::ZERO, &Song { replace: true, ..spec }).unwrap().unwrap();
        assert!(ops::find(&locked, &second).is_none(), "old unlocked music should be replaced");
        let (r3, i3) = ops::find(&locked, &third).unwrap();
        assert_eq!(locked.tracks[r3].items.len(), 1);
        assert_eq!(locked.tracks[r3].items[i3].end, video);

        // From the middle on, the old song plays until the new one begins.
        let middle = Time(video.0 / 2);
        let (id3, _) = add_media(&mut locked, song.clone(), None).unwrap();
        let fourth = place_song(&mut locked, &id3, &song, middle, &Song { volume: 25, under_speech: false, replace: true }).unwrap().unwrap();
        let span = |id: &str| ops::find(&locked, id).map(|(r, i)| (locked.tracks[r].items[i].start, locked.tracks[r].items[i].end));
        assert_eq!((span(&third), span(&fourth)), (Some((Time::ZERO, middle)), Some((middle, video))));
    }

    #[test]
    fn a_batch_finds_the_clips_it_made() {
        let tmp = TempState::new("batch");
        for (id, batch, item) in [("upload-b-1", Some("one"), "a"), ("upload-b-2", Some("two"), "b"), ("upload-b-3", None, "c")] {
            let dir = seed_meta(&tmp.0, id, "clip.mp4", 4);
            let mut meta = read_meta(&dir).unwrap();
            meta.batch = batch.map(Into::into);
            meta.result = Some(json!({"item_id": item}));
            write_meta(&dir, &meta).unwrap();
        }
        assert_eq!(placed_in_batch(&tmp.0, "one"), ["a"]);
    }

    #[test]
    fn extension_for_probe_does_not_trust_spoofed_name() {
        let img = probe::Probe {
            kind: ProbeKind::Image,
            duration: 0.0,
            video: Some(probe::VideoInfo {
                width: 64, height: 64, avg_fps: 1.0, time_base: (1, 1), codec: "png".into(),
                transfer: None, primaries: None, color_space: None,
            }),
            audio: None,
        };
        assert_eq!(extension_for_probe(&img, "fake.mp4").unwrap(), ("png", true));
    }
}

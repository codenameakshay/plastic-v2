//! Files that are already on this Mac: finding missing media again, and adding footage without an upload.
//!
//! The phone sees names and IDs, never paths. An ID works only for something this service listed itself.
//! Looking through folders is off until the user turns it on at the Mac. Without it the Mac still finds a missing
//! file by name near where it was, near the project's other media and in the library.
use super::*;
use plastic_media::cancel::Cancel;
use std::collections::{BTreeMap, HashSet, VecDeque};

/// Entries one search may look at, so a huge archive drive cannot keep a job busy for hours.
const MOST_ENTRIES: usize = 1_500_000;
const MOST_LISTED: usize = 2_000;
const MOST_TRACKED: usize = 20_000;
const MOST_MATCHES: usize = 12;
const MOST_ADDED: usize = 200;

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    dir: bool,
    browse: bool,
}

#[derive(Default)]
struct Registry {
    by_id: BTreeMap<String, Entry>,
    order: VecDeque<String>,
}

static LISTED: Mutex<Registry> = Mutex::new(Registry { by_id: BTreeMap::new(), order: VecDeque::new() });

fn give_id(path: &Path, dir: bool, browse: bool) -> String {
    let id = library::id(path);
    let mut reg = lock(&LISTED);
    if let Some(existing) = reg.by_id.get_mut(&id) {
        existing.path = path.to_owned();
        existing.dir = dir;
        // A file found without browse stays relinkable even if browse is later turned off.
        existing.browse &= browse;
        return id;
    }
    while reg.by_id.len() >= MOST_TRACKED {
        let Some(oldest) = reg.order.pop_front() else { break };
        reg.by_id.remove(&oldest);
    }
    reg.order.push_back(id.clone());
    reg.by_id.insert(id.clone(), Entry { path: path.to_owned(), dir, browse });
    id
}

fn listed(remote: &Remote, id: &str, want_dir: bool) -> Result<PathBuf> {
    let entry = lock(&LISTED).by_id.get(id).cloned().context("That list is old. Open it again.")?;
    if entry.browse { check_browse(remote)?; }
    anyhow::ensure!(entry.dir == want_dir, if want_dir { "Choose a folder." } else { "Choose a file." });
    // The place may have changed since it was listed.
    anyhow::ensure!(entry.path.canonicalize().is_ok_and(|now| now == entry.path), "That is no longer on your Mac.");
    anyhow::ensure!(entry.path.symlink_metadata().is_ok_and(|meta| if want_dir { meta.is_dir() } else { meta.is_file() }),
        "That is no longer on your Mac.");
    Ok(entry.path)
}

fn may_browse(remote: &Remote) -> bool {
    plastic_remote::settings::Settings::read(&remote.state).is_ok_and(|settings| settings.browse)
}

fn check_browse(remote: &Remote) -> Result<()> {
    anyhow::ensure!(may_browse(remote), "Your iPhone may not look through this Mac's folders. Allow it on the Mac in Settings › iPhone.");
    Ok(())
}

fn kind_of(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "mov" | "mp4" | "m4v" | "mkv" | "webm" | "avi" | "wmv" | "flv" | "mts" | "m2ts" => "video",
        "mp3" | "wav" | "m4a" | "aac" | "aif" | "aiff" | "flac" | "ogg" | "opus" => "audio",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "heic" | "heif" | "tif" | "tiff" | "bmp" => "image",
        _ => return None,
    })
}

fn is_lut(path: &Path) -> bool { path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cube")) }

/// The text of a listed colour table.
pub(super) fn lut(remote: &Remote, id: &str) -> Result<String> {
    let path = listed(remote, id, false)?;
    anyhow::ensure!(is_lut(&path), "Choose a .cube file.");
    anyhow::ensure!(path.metadata()?.len() <= 16 * 1024 * 1024, "The .cube file is over 16 MB.");
    Ok(std::fs::read_to_string(path)?)
}

/// A listed folder.
pub(super) fn folder(remote: &Remote, id: &str) -> Result<PathBuf> { listed(remote, id, true) }

/// Where footage usually is: the library, the media folders of this user, and mounted drives.
fn places() -> Vec<(String, PathBuf)> {
    let mut places = Vec::new();
    if let Ok(root) = u5_projects::library_root() { places.push(("Plastic library".to_owned(), root)); }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        places.extend(["Movies", "Downloads", "Desktop", "Pictures", "Music", "Documents"].map(|name| (name.to_owned(), home.join(name))));
    }
    places.extend(drives());
    places.into_iter().filter_map(|(name, path)| Some((name, path.canonicalize().ok().filter(|path| path.is_dir())?))).collect()
}

/// Mounted volumes. The startup disk is a link there, and its media folders are listed by themselves.
pub(super) fn drives() -> Vec<(String, PathBuf)> {
    let mut drives: Vec<_> = std::fs::read_dir("/Volumes").into_iter().flatten().flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path()))
        .filter(|(name, _)| !name.starts_with('.')).collect();
    drives.sort();
    drives
}

/// Hidden folders, apps and photo libraries hold files that are not the user's to pick.
fn enters(path: &Path) -> bool {
    !path.file_name().is_none_or(|name| name.as_encoded_bytes().starts_with(b"."))
        && !path.extension().and_then(|ext| ext.to_str())
            .is_some_and(|ext| ["app", "photoslibrary", "framework", "bundle"].iter().any(|skip| ext.eq_ignore_ascii_case(skip)))
}

/// Hands over every regular file under `roots`, near ones first. Returns false when it stopped at the limit.
fn walk(roots: Vec<PathBuf>, most: usize, cancel: &Cancel, mut found: impl FnMut(&Path)) -> Result<bool> {
    let mut seen = HashSet::new();
    let mut folders = VecDeque::from(roots);
    let mut left = most;
    while let Some(folder) = folders.pop_front() {
        cancel.check()?;
        if !seen.insert(folder.clone()) { continue; }
        // A folder that may not be read is not a reason to stop.
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            if left == 0 { return Ok(false); }
            left -= 1;
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            // Links are left alone, so nothing outside the places is reached.
            if kind.is_dir() { if enters(&path) { folders.push_back(path); } }
            else if kind.is_file() { found(&path); }
        }
    }
    Ok(true)
}

/// True when `folder` is safe to search without Browse: never the home folder, above it, or a top-level system folder.
fn safe_search_root(folder: &Path) -> Option<PathBuf> {
    let near = folder.canonicalize().ok().filter(|path| path.is_dir())?;
    let home = PathBuf::from(std::env::var_os("HOME")?).canonicalize().ok()?;
    (!home.starts_with(&near) && near.parent().is_some_and(|parent| parent != Path::new("/"))).then_some(near)
}

/// The folder a missing file was in, or the nearest one above it that still exists. Never the home folder or above.
fn old_home(path: &Path) -> Option<PathBuf> {
    let near = path.ancestors().skip(1).find(|folder| folder.is_dir())?;
    safe_search_root(near)
}

/// How a found file differs from what the project remembers. `None` means that it is the same as far as we can tell.
fn difference(old: &MediaKind, new: &MediaKind) -> Option<String> {
    let length = |a: Time, b: Time| {
        let seconds = (b - a).secs();
        (seconds.abs() > 0.1).then(|| format!("{:.1} s {}", seconds.abs(), if seconds > 0. { "longer" } else { "shorter" }))
    };
    let size = |a: (u32, u32), b: (u32, u32)| (a != b).then(|| format!("{}×{}, was {}×{}", b.0, b.1, a.0, a.1));
    let parts = match (old, new) {
        (MediaKind::Video { duration: a, width: aw, height: ah, .. }, MediaKind::Video { duration: b, width: bw, height: bh, .. }) =>
            vec![length(*a, *b), size((*aw, *ah), (*bw, *bh))],
        (MediaKind::Audio { duration: a }, MediaKind::Audio { duration: b }) => vec![length(*a, *b)],
        (MediaKind::Image { width: aw, height: ah }, MediaKind::Image { width: bw, height: bh }) => vec![size((*aw, *ah), (*bw, *bh))],
        _ => vec![Some("another kind of file".into())],
    };
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn same_kind(a: &MediaKind, b: &MediaKind) -> bool { std::mem::discriminant(a) == std::mem::discriminant(b) }

fn file_json(path: &Path, browse: bool) -> Value {
    let meta = path.metadata().ok();
    json!({
        "id": give_id(path, false, browse),
        "name": path.file_name().map(|name| name.to_string_lossy().into_owned()),
        "folder": path.parent().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()),
        "kind": kind_of(path),
        "bytes": meta.as_ref().map(std::fs::Metadata::len),
        "modified": meta.and_then(|meta| meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()).map(|at| at.as_secs()),
    })
}

/// Looks for every missing file by its name, in `folder` or in all the usual places.
pub(super) fn find_missing(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let missing = relink::missing_library_media(&project, &session.dir);
    anyhow::ensure!(!missing.is_empty(), "No media is missing.");
    let (local_roots, browse_roots) = match params["folder"].as_str() {
        Some(id) => { check_browse(remote)?; (Vec::new(), vec![listed(remote, id, true)?]) }
        // The old place and its neighbours are the best guess, then the folders of the media that is still there.
        None => {
            let local: Vec<PathBuf> = missing.iter().filter_map(|id| old_home(&project.media_path(&session.dir, id)?))
                .chain(project.media.keys().filter_map(|id| {
                    let parent = project.media_path(&session.dir, id)?.canonicalize().ok()?.parent()?.to_owned();
                    safe_search_root(&parent)
                }))
                .chain(u5_projects::library_root().ok().and_then(|root| root.canonicalize().ok()))
                .collect();
            let extra: Vec<PathBuf> = if may_browse(remote) {
                places().into_iter().map(|(_, path)| path).collect()
            } else {
                Vec::new()
            };
            (local, extra)
        }
    };
    jobs::start(remote, "media", "Finding missing media", Some(&session), move |handle| {
        handle.progress(None, "Looking through folders and drives…");
        let mut wanted: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for id in &missing {
            if let Some(name) = project.media[id].path.file_name() {
                wanted.entry(name.to_string_lossy().to_lowercase()).or_default().push(id.clone());
            }
        }
        let mut found: BTreeMap<String, Vec<(PathBuf, bool)>> = BTreeMap::new();
        let mut record = |path: &Path, browse: bool| {
            let Some(name) = path.file_name().map(|name| name.to_string_lossy().to_lowercase()) else { return };
            if !wanted.contains_key(&name) { return; }
            let files = found.entry(name).or_default();
            if let Some((_, existing_browse)) = files.iter_mut().find(|(file, _)| file == path) {
                *existing_browse &= browse;
            } else if files.len() < MOST_MATCHES {
                files.push((path.to_owned(), browse));
            }
        };
        let mut complete = walk(local_roots, MOST_ENTRIES, &handle.cancel, |path| record(path, false))?;
        if complete && !browse_roots.is_empty() {
            complete = walk(browse_roots, MOST_ENTRIES, &handle.cancel, |path| record(path, true))?;
        }
        handle.progress(None, "Checking the files…");
        let mut report = Vec::new();
        for id in &missing {
            let media = &project.media[id];
            let name = media.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let mut matches = Vec::new();
            for (path, from_browse) in found.get(&name.to_lowercase()).into_iter().flatten() {
                handle.cancel.check()?;
                let Ok(kind) = probe::probe_untrusted(path).and_then(|info| upload::media_kind(&info)) else { continue };
                if !same_kind(&media.kind, &kind) { continue; }
                let mut file = file_json(path, *from_browse);
                file["difference"] = json!(difference(&media.kind, &kind));
                matches.push(file);
            }
            // The same picture first, then the newest copy.
            matches.sort_by_key(|file| (!file["difference"].is_null(), std::cmp::Reverse(file["modified"].as_u64())));
            report.push(json!({"id": id, "name": media.name, "filename": name, "matches": matches}));
        }
        Ok(json!({"missing": report, "complete": complete}))
    })
}

/// Points missing media at files from the last search or list, all in one undo step.
pub(super) fn relink(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let picks = params["files"].as_object().filter(|picks| !picks.is_empty()).context("Choose at least one file.")?;
    let (project, _) = session.project();
    let mut replacements = Vec::new();
    for (media, file) in picks {
        let known = project.media.get(media).context("Media is no longer in the project.")?;
        let path = listed(remote, file.as_str().unwrap_or_default(), false)?;
        probe::probe_untrusted(&path).context("This file is not a supported video, audio or image.")?;
        relink::check_replacement(&known.kind, &path)?;
        replacements.push((media.clone(), upload::stored_path(&session.dir, &path)?));
    }
    session.change(remote, control::text(params, "op")?, "Relink media (iPhone)", |current| {
        let missing = relink::missing_library_media(current, &session.dir);
        for (id, _) in &replacements {
            let now = current.media.get(id).context("Media is no longer in the project.")?;
            anyhow::ensure!(missing.contains(id), "\"{}\" is no longer missing.", now.name);
            anyhow::ensure!(same_kind(&now.kind, &project.media[id].kind), "\"{}\" changed. Look for it again.", now.name);
        }
        Ok((relink::relink_snapshot(current, replacements.clone())?, None))
    })
}

/// The places to start from, or what one folder holds.
pub(super) fn list(remote: &Remote, params: &Value) -> Result<Value> {
    check_browse(remote)?;
    let luts = params["kind"] == "lut";
    let Some(id) = params["folder"].as_str() else {
        let folders: Vec<_> = places().into_iter().map(|(name, path)| json!({"id": give_id(&path, true, true), "name": name})).collect();
        return Ok(json!({"folders": folders, "files": []}));
    };
    let folder = listed(remote, id, true)?;
    let entries = std::fs::read_dir(&folder)
        .context("Your Mac does not let Plastic read this folder. Allow it in System Settings > Privacy & Security > Files and Folders.")?;
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() && enters(&path) { folders.push(path); }
        else if kind.is_file() && enters(&path) && (if luts { is_lut(&path) } else { kind_of(&path).is_some() }) { files.push(path); }
    }
    let by_name = |path: &PathBuf| path.file_name().map(|name| name.to_string_lossy().to_lowercase());
    folders.sort_by_key(by_name);
    files.sort_by_key(by_name);
    let more = folders.len() + files.len() > MOST_LISTED;
    folders.truncate(MOST_LISTED);
    files.truncate(MOST_LISTED - folders.len());
    Ok(json!({
        "folders": folders.iter().map(|path| json!({"id": give_id(path, true, true), "name": path.file_name().map(|name| name.to_string_lossy().into_owned())})).collect::<Vec<_>>(),
        "files": files.iter().map(|path| file_json(path, true)).collect::<Vec<_>>(),
        "more": more,
    }))
}

/// Adds files from this Mac where they are, as the window's import does. One undo step for all of them.
pub(super) fn import(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    check_browse(remote)?;
    let session = remote.session(control::text(params, "project")?)?;
    let ids: Vec<_> = params["files"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    anyhow::ensure!(!ids.is_empty(), "Choose at least one file.");
    anyhow::ensure!(ids.len() <= MOST_ADDED, "Choose at most {MOST_ADDED} files at a time.");
    let paths = ids.into_iter().map(|id| listed(remote, id, false)).collect::<Result<Vec<_>>>()?;
    let at = (params["place"] == true).then(|| parse_flicks(&params["at"], Time::ZERO));
    let title = if paths.len() == 1 { "Adding a file from your Mac".to_owned() } else { format!("Adding {} files from your Mac", paths.len()) };
    let edited = session.clone();
    jobs::start(remote, "media", &title, Some(&session), move |handle| {
        let mut made = Vec::new(); // Converted copies, which go away again when the edit fails.
        let mut entries = Vec::new();
        for (index, path) in paths.iter().enumerate() {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            handle.cancel.check()?;
            handle.progress(Some(index as f64 / paths.len() as f64), &name);
            // Check before any conversion so playlists and scripts are never opened by ffmpeg.
            let initial = probe::probe_untrusted(path).with_context(|| format!("Read {name}"))?;
            let (file, info) = match w2_media_ingest::Conversion::for_path(path) {
                Some(conversion) => {
                    let file = conversion.run(&edited.dir, path, &handle.cancel)?.canonicalize()?;
                    made.push(upload::Unsaved(file.clone()));
                    let info = probe::probe_untrusted(&file).with_context(|| format!("Read {name}"))?;
                    (file, info)
                }
                None => (path.clone(), initial),
            };
            entries.push(Media { name, path: upload::stored_path(&edited.dir, &file)?, kind: upload::media_kind(&info)? });
        }
        let added = Mutex::new(Vec::new());
        let mut answer = handle.edit(&edited, "Import media (iPhone)", |current| {
            let mut next = current.clone();
            let (mut media, mut first, mut place) = (Vec::new(), None, at);
            for entry in &entries {
                let (id, item) = upload::add_media(&mut next, entry.clone(), place)?;
                media.push(id);
                if let Some((row, index)) = item.as_deref().and_then(|id| ops::find(&next, id)) {
                    place = Some(next.tracks[row].items[index].end);
                }
                first = first.or(item);
            }
            *lock(&added) = media;
            Ok((next, first))
        })?;
        for file in &mut made { file.0 = PathBuf::new(); }
        answer["media"] = json!(*lock(&added));
        Ok(answer)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().canonicalize().unwrap().join(format!("plastic-mac-files-{}", u5_projects::unique_suffix()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
            path
        }
    }
    fn remote(folder: &Path) -> Remote {
        Remote { state: folder.join("state"), port: 0, sessions: Default::default(), events: broadcast::channel(64).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default() }
    }
    fn allowed(folder: &Path) -> Remote {
        let remote = remote(folder);
        plastic_remote::settings::Settings::change(&remote.state, |settings| settings.browse = true).unwrap();
        remote
    }
    impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[test]
    fn a_search_stays_out_of_links_hidden_folders_and_packages() {
        let (inside, outside) = (Folder::new(), Folder::new());
        let near = inside.file("clip.mov");
        let deep = inside.file("trip/day 1/clip.mov");
        for name in [".hidden/clip.mov", "Photos.photoslibrary/clip.mov", "Tool.app/clip.mov"] { inside.file(name); }
        outside.file("clip.mov");
        std::os::unix::fs::symlink(&outside.0, inside.0.join("link")).unwrap();
        let mut found = Vec::new();
        assert!(walk(vec![inside.0.clone(), inside.0.join("trip")], 100, &Cancel::new(), |path| found.push(path.to_owned())).unwrap());
        assert_eq!(found, [near, deep], "each file once, near ones first");
        assert!(!walk(vec![inside.0.clone()], 2, &Cancel::new(), |_| {}).unwrap(), "the limit is reported");
        let stop = Cancel::new();
        stop.cancel();
        assert!(walk(vec![inside.0.clone()], 100, &stop, |_| {}).is_err());
    }

    #[test]
    fn an_id_works_only_for_what_was_listed_and_still_is_there() {
        let folder = Folder::new();
        let clip = folder.file("clip.mov");
        folder.file("notes.txt");
        let remote = allowed(&folder.0);
        assert!(listed(&remote, &library::id(&clip), false).is_err(), "not listed yet");
        let dir_id = give_id(&folder.0, true, true);
        let listing = list(&remote, &json!({"folder": dir_id})).unwrap();
        assert_eq!(listing["files"].as_array().unwrap().len(), 1, "only media is shown");
        assert!(listing["files"][0].to_string().find(folder.0.to_str().unwrap()).is_none(), "no path reaches the phone");
        let id = listing["files"][0]["id"].as_str().unwrap();
        assert_eq!(listed(&remote, id, false).unwrap(), clip);
        assert!(listed(&remote, &dir_id, false).is_err(), "a folder ID is not a file");
        assert!(listed(&remote, id, true).is_err(), "a file ID is not a folder");
        // Turning Browse off immediately revokes IDs issued via Browse.
        plastic_remote::settings::Settings::change(&remote.state, |settings| settings.browse = false).unwrap();
        assert!(listed(&remote, id, false).unwrap_err().to_string().contains("Allow it on the Mac"));
        plastic_remote::settings::Settings::change(&remote.state, |settings| settings.browse = true).unwrap();
        std::fs::remove_file(&clip).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", &clip).unwrap();
        assert!(listed(&remote, id, false).is_err(), "a link that took its place is refused");
        assert!(listed(&remote, "/etc/hosts", false).is_err());
    }

    #[test]
    fn playlists_and_home_search_root_are_blocked() {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            assert!(safe_search_root(&home).is_none(), "never walk HOME when Browse is off");
        }
        assert!(safe_search_root(Path::new("/")).is_none());

        let folder = Folder::new();
        let dir = folder.0.join("edit.plastic");
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = crate::tests::project();
        project.tracks.clear();
        project.media.insert("talk".into(), Media {
            name: "Talk".into(), path: folder.0.join("old/Talk.mov"),
            kind: MediaKind::Video { duration: Time::from_millis(2000), width: 1920, height: 1080, has_audio: true },
        });
        project.save_new(&dir).unwrap();
        let fake = folder.file("drive/fake.mov");
        std::fs::write(&fake, b"ffconcat version 1.0\nfile '/etc/passwd'\n").unwrap();
        let remote = Arc::new(allowed(&folder.0));
        let session = Arc::new(session::Session::open("edit", &dir).unwrap());
        lock(&remote.sessions).insert("edit".into(), session);
        let listing = list(&remote, &json!({"folder": give_id(&folder.0.join("drive"), true, true)})).unwrap();
        let fake_id = listing["files"][0]["id"].as_str().unwrap();
        assert!(relink(&remote, &json!({"project": "edit", "op": "relink-playlist-1", "files": {"talk": fake_id}})).is_err(),
            "a concat playlist disguised as .mov must be refused by relink");
        // Disabling Browse revokes previously listed browse IDs for relink too.
        plastic_remote::settings::Settings::change(&remote.state, |settings| settings.browse = false).unwrap();
        let err = relink(&remote, &json!({"project": "edit", "op": "relink-revoked-1", "files": {"talk": fake_id}})).unwrap_err();
        assert!(err.to_string().contains("Allow it on the Mac"), "{err:#}");
    }

    /// Silence, as the smallest file that ffprobe reads.
    fn sound(path: &Path, seconds: u32) {
        let bytes = 8000 * seconds;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(wav.len() + bytes as usize, 128);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, wav).unwrap();
    }

    fn done(remote: &Arc<Remote>, started: &Value) -> Value {
        for _ in 0..400 {
            let list = jobs::call(remote, "jobs.list", &json!({})).unwrap().unwrap();
            let job = list["jobs"].as_array().unwrap().iter().find(|job| job["id"] == started["job"]["id"]).unwrap().clone();
            if job["state"] != "running" { assert_eq!(job["state"], "done", "{job}"); return job["result"].clone(); }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("the job did not end");
    }

    #[test]
    fn a_moved_file_is_found_and_linked_again_and_another_is_added_from_the_mac() {
        let folder = Folder::new();
        let dir = folder.0.join("edit.plastic");
        std::fs::create_dir_all(&dir).unwrap();
        let mut project = crate::tests::project();
        project.tracks.clear();
        project.media.insert("talk".into(), Media { name: "Talk".into(), path: folder.0.join("old/Talk.WAV"), kind: MediaKind::Audio { duration: Time::from_millis(2000) } });
        project.save_new(&dir).unwrap();
        sound(&folder.0.join("drive/a/talk.wav"), 3);
        sound(&folder.0.join("drive/b/talk.wav"), 2);
        let remote = Arc::new(remote(&folder.0));
        let session = Arc::new(session::Session::open("edit", &dir).unwrap());
        lock(&remote.sessions).insert("edit".into(), session.clone());

        let place = give_id(&folder.0.join("drive"), true, true);
        for refused in [find_missing(&remote, &json!({"project": "edit", "folder": place})), list(&remote, &json!({})),
            import(&remote, &json!({"project": "edit", "files": [place]}))] {
            assert!(refused.unwrap_err().to_string().contains("Allow it on the Mac"), "off until the Mac allows it");
        }
        plastic_remote::settings::Settings::change(&remote.state, |settings| settings.browse = true).unwrap();
        let found = done(&remote, &find_missing(&remote, &json!({"project": "edit", "folder": place})).unwrap());
        let matches = found["missing"][0]["matches"].as_array().unwrap();
        assert_eq!((matches[0]["folder"].as_str(), &matches[0]["difference"]), (Some("b"), &Value::Null), "the same length comes first");
        assert_eq!(matches[1]["difference"], "1.0 s longer");
        let ask = |op: &str| relink(&remote, &json!({"project": "edit", "op": op, "files": {"talk": matches[0]["id"]}}));
        ask("relink-test-1").unwrap();
        assert_eq!(session.project().0.media["talk"].path, folder.0.join("drive/b/talk.wav"));
        assert!(ask("relink-test-2").unwrap_err().to_string().contains("no longer missing"));

        let files = list(&remote, &json!({"folder": give_id(&folder.0.join("drive/a"), true, true)})).unwrap()["files"].clone();
        let id = &files[0]["id"];
        let added = done(&remote, &import(&remote, &json!({"project": "edit", "files": [id, id], "place": true, "at": Time::from_millis(500).0})).unwrap());
        let now = session.project().0;
        assert_eq!(added["media"], json!(["talk-2", "talk-3"]));
        let spans: Vec<_> = now.tracks[0].items.iter().map(|item| (item.start.secs(), item.end.secs())).collect();
        assert_eq!(spans, [(0.5, 3.5), (3.5, 6.5)], "one after another from the playhead");
        session.step(&remote, "undo-import-1", true, None).unwrap();
        assert!(session.project().0.tracks.is_empty(), "one undo takes back every file");
    }

    #[test]
    fn a_match_says_how_it_differs() {
        let video = |ms, width| MediaKind::Video { duration: Time::from_millis(ms), width, height: 1080, has_audio: true };
        assert_eq!(difference(&video(5000, 1920), &video(5040, 1920)), None);
        assert_eq!(difference(&video(5000, 1920), &video(3000, 1920)).unwrap(), "2.0 s shorter");
        assert_eq!(difference(&video(5000, 1920), &video(5000, 1280)).unwrap(), "1280×1080, was 1920×1080");
        assert!(!same_kind(&video(5000, 1920), &MediaKind::Audio { duration: Time::from_millis(5000) }));
    }
}

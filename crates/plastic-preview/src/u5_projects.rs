use anyhow::{Context, Result, ensure};
use plastic_core::model::{MediaKind, Project};
use std::{
    collections::BTreeSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) fn unique_suffix() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!("{:x}-{now:x}-{:x}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

pub(crate) fn library_root() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("PLASTIC_LIBRARY").filter(|path| !path.is_empty()) {
        return Ok(std::path::absolute(path)?);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .context("Set HOME to an absolute path")?;
    let configured = fs::read(home.join("Library/Application Support/plastic/library-root.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PathBuf>(&bytes).ok())
        .filter(|path| path.is_absolute());
    Ok(configured.unwrap_or_else(|| home.join("Movies/plastic")))
}

pub(crate) struct ProjectRow {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) duration: Option<plastic_core::time::Time>,
    pub(crate) canvas: Option<(u32, u32)>,
    pub(crate) thumbnail: Option<PathBuf>,
}

impl ProjectRow {
    pub(crate) fn modified_label(&self, now: SystemTime) -> String {
        let Some(modified) = self.modified else { return "Unknown date".into() };
        match now.duration_since(modified).unwrap_or_default().as_secs() / 86_400 {
            0 => "Today".into(),
            1 => "Yesterday".into(),
            days => format!("{days} days ago"),
        }
    }
}

pub(crate) fn thumbnail_source(project: &Project, path: &Path) -> Option<PathBuf> {
    project.tracks.iter().flat_map(|track| &track.items).flat_map(|item| item.content.media_sources())
        .chain(project.media.keys().map(String::as_str))
        .filter(|id| project.media.get(*id).is_some_and(|media|
            matches!(media.kind, MediaKind::Video { .. } | MediaKind::Image { .. })))
        .find_map(|id| project.media_path(path, id).filter(|media| media.is_file()))
}

#[derive(Default)]
pub(crate) struct Selection(BTreeSet<PathBuf>);

impl Selection {
    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.0.contains(path)
    }

    pub(crate) fn paths(&self) -> &BTreeSet<PathBuf> {
        &self.0
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn toggle(&mut self, path: &Path) {
        if !self.0.remove(path) {
            self.0.insert(path.to_path_buf());
        }
    }

    pub(crate) fn select_visible(&mut self, rows: &[ProjectRow], query: &str) {
        self.0 = matching(rows, query).map(|row| row.path.clone()).collect();
    }

    pub(crate) fn retain_visible(&mut self, rows: &[ProjectRow], query: &str) {
        let visible = matching(rows, query).map(|row| &row.path).collect::<BTreeSet<_>>();
        self.0.retain(|path| visible.contains(path));
    }
}

fn bundle(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("plastic"))
        && path.symlink_metadata().is_ok_and(|meta| meta.is_dir())
        && path.join("project.json").symlink_metadata().is_ok_and(|meta| meta.is_file())
}

fn member(root: &Path, path: &Path) -> Result<(PathBuf, PathBuf)> {
    let root = root.canonicalize().context("Resolve the project library")?;
    ensure!(bundle(path), "Choose a real Plastic project folder");
    let path = path.canonicalize().context("Resolve the project folder")?;
    ensure!(path.parent() == Some(root.as_path()), "Project is outside the library");
    Ok((root, path))
}

pub(crate) fn reveal(
    root: &Path,
    path: &Path,
    dispatch: impl FnOnce(Command) -> Result<()>,
) -> Result<()> {
    let (_, path) = member(root, path)?;
    let mut command = Command::new("/usr/bin/open");
    command.arg("-R").arg(path);
    dispatch(command)
}

pub(crate) fn rename(root: &Path, path: &Path, name: &str) -> Result<()> {
    let (_, path) = member(root, path)?;
    let name = name.trim();
    ensure!(!name.is_empty(), "Enter a project name");
    let (mut project, revision) = Project::load_revision(&path)?;
    if project.name != name {
        project.name = name.to_owned();
        plastic_core::history::save_with_history_if_revision_as(
            &project, &path, "project rename", Some(&revision), None,
        )?;
    }
    Ok(())
}

fn real_directory(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            ensure!(path.symlink_metadata()?.is_dir(), "{} is not a real folder", path.display());
            Ok(())
        }
        Err(error) => Err(error).with_context(|| format!("Create {}", path.display())),
    }
}

fn try_bundle_lock(path: &Path, message: &str) -> Result<fs::File> {
    let create = || fs::OpenOptions::new().write(true).create_new(true).open(path);
    let file = match create() {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            ensure!(path.symlink_metadata()?.is_file(), "Invalid project lock: {}", path.display());
            fs::File::open(path)?
        }
        Err(error) => return Err(error.into()),
    };
    file.try_lock().with_context(|| message.to_owned())?;
    Ok(file)
}

pub(crate) fn move_to_trash(root: &Path, path: &Path) -> Result<PathBuf> {
    let (root, path) = member(root, path)?;
    let state = path.join(".plastic");
    real_directory(&state)?;
    let _editor = try_bundle_lock(&state.join("editor.lock"), "Close the project before deleting it")?;
    let _writer = try_bundle_lock(&path.join(".project.lock"), "Wait for the project save before deleting it")?;
    ensure!(
        matches!(path.join(".project-transaction.json").symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound),
        "Open the project to recover its unfinished save before deleting it"
    );
    let trash = root.join(".project-trash");
    real_directory(&trash)?;
    let holder = trash.join(unique_suffix());
    fs::create_dir(&holder)?;
    let destination = holder.join(path.file_name().context("Project folder has no name")?);
    if let Err(error) = fs::rename(&path, &destination) {
        let _ = fs::remove_dir(&holder);
        return Err(error).context("Move the project to Deleted Projects");
    }
    Ok(destination)
}

pub(crate) fn duplicate(root: &Path, path: &Path) -> Result<PathBuf> {
    let (root, source) = member(root, path)?;
    let lock = source.join(".project.lock");
    let guard = match lock.symlink_metadata() {
        Ok(meta) => {
            ensure!(meta.is_file(), "Invalid project writer lock");
            let guard = fs::File::open(&lock)?;
            guard.try_lock_shared().context("Wait for the project save before duplicating it")?;
            Some(guard)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let journal = source.join(".project-transaction.json");
    let absent = |path: &Path| matches!(path.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound);
    ensure!(absent(&journal), "Open the project to recover its unfinished save before duplicating it");
    let manifest = source.join("project.json");
    let saved_bytes = fs::read(&manifest)?;
    let mut project = Project::from_bytes(&saved_bytes)?;
    let stage = StagedBundle::new(&root)?;
    copy_contents(&source, &stage.0, true)?;
    for media in project.media.values_mut().filter(|media| !media.path.as_os_str().is_empty()) {
        let joined = source.join(&media.path);
        let real = joined.canonicalize().unwrap_or_else(|_| joined.clone());
        media.path = match real.strip_prefix(&source) {
            Ok(relative) if relative.components().all(|part| matches!(part, std::path::Component::Normal(_)))
                && (!real.exists() || stage.0.join(relative).is_file()) => relative.to_path_buf(),
            _ if media.path.is_absolute() => media.path.clone(),
            _ => real,
        };
    }
    project.id = unique_suffix();
    project.name.push_str(" Copy");
    project.save_new(&stage.0)?;
    ensure!(
        absent(&journal) && (guard.is_some() || absent(&lock)) && fs::read(&manifest)? == saved_bytes,
        "Project changed while duplicating it. Try again."
    );
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    stage.publish(&root, &format!("{stem} Copy"))
}

pub(crate) struct StagedBundle(PathBuf);

impl StagedBundle {
    pub(crate) fn new(root: &Path) -> Result<Self> {
        let path = root.join(format!(".staged-project-{}", unique_suffix()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }

    pub(crate) fn path(&self) -> &Path { &self.0 }

    pub(crate) fn publish(self, root: &Path, name: &str) -> Result<PathBuf> {
        for index in 1..=1000 {
            let suffix = if index == 1 { String::new() } else { format!(" {index}") };
            let path = root.join(format!("{name}{suffix}.plastic"));
            match fs::create_dir(&path) {
                Ok(()) => {
                    if let Err(error) = fs::rename(&self.0, &path) {
                        let _ = fs::remove_dir(&path);
                        return Err(error).context("Publish the new project");
                    }
                    return Ok(path);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error).context("Reserve a name for the new project"),
            }
        }
        anyhow::bail!("Could not find a free project folder name")
    }
}

impl Drop for StagedBundle {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_contents(source: &Path, destination: &Path, root: bool) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".")
            || root && matches!(name.to_str(), Some("cache" | "proxies" | "project.json" | "timeline.tsx"))
        {
            continue;
        }
        let kind = entry.file_type()?;
        let out = destination.join(name);
        if kind.is_dir() {
            fs::create_dir(&out)?;
            copy_contents(&entry.path(), &out, false)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), out)?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Storage {
    pub(crate) project_bytes: u64,
    pub(crate) temporary_bytes: u64,
    pub(crate) deleted_bytes: u64,
    pub(crate) free_bytes: u64,
    pub(crate) projects: Vec<(String, u64)>,
}

pub(crate) fn storage(root: &Path) -> Result<Storage> {
    let mut report = Storage { free_bytes: disk_free(root)?, ..Default::default() };
    for row in list(root)? {
        let (owned, temporary) = bundle_sizes(&row.path, true)?;
        report.project_bytes = report.project_bytes.saturating_add(owned);
        report.temporary_bytes = report.temporary_bytes.saturating_add(temporary);
        report.projects.push((row.name, owned.saturating_add(temporary)));
    }
    report.projects.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    match bundle_sizes(&root.join(".project-trash"), false) {
        Ok((deleted, _)) => report.deleted_bytes = deleted,
        Err(error) if error.downcast_ref::<std::io::Error>().is_some_and(|error| error.kind() == ErrorKind::NotFound) => {}
        Err(error) => return Err(error),
    }
    Ok(report)
}

pub(crate) fn disk_free(root: &Path) -> Result<u64> {
    let mut path = root;
    while !path.exists() {
        path = path.parent().context("No filesystem for the library")?;
    }
    let output = Command::new("/bin/df").arg("-Pk").arg(path).output().context("Read available disk space")?;
    ensure!(output.status.success(), "Could not read disk space for {}", root.display());
    let text = String::from_utf8_lossy(&output.stdout);
    let available = text.lines().nth(1).and_then(|line| {
        let mut fields = line.split_whitespace();
        fields.nth(3)?.parse::<u64>().ok()
    }).context("Read available disk blocks")?;
    Ok(available.saturating_mul(1024))
}

fn bundle_sizes(path: &Path, split_cache: bool) -> Result<(u64, u64)> {
    let kind = path.symlink_metadata()?;
    if kind.is_file() {
        return Ok((kind.len(), 0));
    }
    if !kind.is_dir() {
        return Ok((0, 0));
    }
    let (mut owned, mut temporary) = (0u64, 0u64);
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let is_cache = split_cache && matches!(name.to_str(), Some("cache" | "proxies"));
        let (bytes, nested_cache) = bundle_sizes(&entry.path(), split_cache && name == ".plastic")?;
        if is_cache {
            temporary = temporary.saturating_add(bytes);
        } else {
            owned = owned.saturating_add(bytes);
            temporary = temporary.saturating_add(nested_cache);
        }
    }
    Ok((owned, temporary))
}

pub(crate) fn create_sample(root: &Path) -> Result<PathBuf> {
    use plastic_core::{
        model::{Canvas, Content, Item, Media, MediaKind, Track, TrackKind},
        time::Time,
    };
    fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let stage = StagedBundle::new(&root)?;
    fs::create_dir(stage.0.join("media"))?;
    let mut project = Project {
        id: unique_suffix(), name: "Sample edit".into(),
        canvas: Canvas { width: 320, height: 180, fps: 30, sample_rate: 48_000 },
        media: Default::default(), tracks: Vec::new(), markers: Vec::new(), provenance: None,
    };
    let colors = [
        ("Sunrise", [36u8, 30, 78], [241u8, 143, 81]),
        ("Tide", [20, 62, 105], [100, 214, 186]),
        ("Forest", [32, 68, 58], [220, 204, 96]),
    ];
    let mut items = Vec::new();
    for (index, (label, shadow, light)) in colors.into_iter().enumerate() {
        let id = format!("sample-{}", index + 1);
        let path = PathBuf::from(format!("media/{id}.ppm"));
        let mut still = b"P6\n320 180\n255\n".to_vec();
        for y in 0..180 {
            for x in 0..320 {
                let horizon = 90 + ((x as f64 / 33. + index as f64).sin() * 24.) as i32;
                let tint = if y >= horizon { (y + 25).min(180) } else { y / 3 };
                for (a, b) in shadow.into_iter().zip(light) {
                    still.push(((i32::from(a) * (180 - tint) + i32::from(b) * tint) / 180) as u8);
                }
            }
        }
        fs::write(stage.0.join(&path), still)?;
        project.media.insert(id.clone(), Media {
            name: label.into(), path, kind: MediaKind::Image { width: 320, height: 180 },
        });
        items.push(Item {
            id: format!("clip-{id}"), name: label.into(),
            start: Time::from_secs_ms(index as f64 * 2.),
            end: Time::from_secs_ms((index + 1) as f64 * 2.),
            content: Content::Image { media: id, look: Default::default() },
            hidden: false, z_index: 0., unsupported: Default::default(),
        });
    }
    project.tracks.push(Track {
        id: "sample-picture".into(), name: "Sample pictures".into(), kind: TrackKind::Video,
        visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(), items,
    });
    project.save_new(&stage.0)?;
    stage.publish(&root, "Sample edit")
}

pub(crate) fn create_from_media(root: &Path, paths: &[PathBuf]) -> Result<PathBuf> {
    ensure!(!paths.is_empty(), "Choose at least one media file");
    let paths = paths.iter().map(|path| {
        let path = path.canonicalize()?;
        ensure!(path.is_file(), "Choose media files, not a folder");
        Ok(path)
    }).collect::<Result<Vec<_>>>()?;
    let cli = crate::chat::plastic_cli().context("Find the Plastic importer")?;
    fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let stage = StagedBundle::new(&root)?;
    let mut commands = vec![vec!["project".into(), "create".into(), "--out".into(),
        stage.0.as_os_str().into(), "Imported media".into()]];
    commands.extend(paths.into_iter().map(|path| vec![
        "media".into(), "add".into(), "--no-proxy".into(), "--".into(),
        stage.0.as_os_str().into(), path.into_os_string(),
    ]));
    crate::project_menus::run_project_commands(&cli, commands)?;
    stage.publish(&root, "Imported media")
}

pub(crate) fn suggest_name(root: &Path, path: &Path) -> Result<Option<String>> {
    let (_, path) = member(root, path)?;
    let project = Project::from_bytes(&fs::read(path.join("project.json"))?)?;
    let suggested = project.media.values()
        .filter(|media| !matches!(media.kind, plastic_core::model::MediaKind::Code { .. }))
        .filter_map(|media| {
            let name = Path::new(&media.name).file_stem()?.to_str()?;
            let words: Vec<_> = name.split(|ch: char| !ch.is_alphanumeric())
                .filter(|word| word.len() > 2 && word.chars().any(char::is_alphabetic))
                .filter(|word| !matches!(word.to_ascii_lowercase().as_str(), "img" | "dsc" | "dji" | "mov" | "mp4" | "untitled"))
                .take(5).collect();
            (!words.is_empty() && words.iter().any(|word| word.chars().all(char::is_alphabetic))).then_some(words)
        })
        .max_by_key(Vec::len)
        .map(|words| words.into_iter().map(|word| {
            let mut chars = word.chars();
            let mut title = chars.next().into_iter().flat_map(char::to_uppercase).collect::<String>();
            title.push_str(&chars.as_str().to_lowercase());
            title
        }).collect::<Vec<_>>().join(" "));
    Ok(suggested)
}

pub(crate) fn list(root: &Path) -> Result<Vec<ProjectRow>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).context("Read the project library"),
    };
    let mut projects = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if !bundle(&path) {
            continue;
        }
        let manifest = path.join("project.json");
        let project = fs::read(&manifest).ok().and_then(|bytes| Project::from_bytes(&bytes).ok());
        let name = project.as_ref().map(|project| project.name.clone())
            .unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
        let modified = fs::metadata(manifest).and_then(|meta| meta.modified()).ok();
        let duration = project.as_ref().map(Project::duration);
        let canvas = project.as_ref().map(|project| (project.canvas.width, project.canvas.height));
        let thumbnail = project.as_ref().and_then(|project| thumbnail_source(project, &path));
        projects.push(ProjectRow { path, name, modified, duration, canvas, thumbnail });
    }
    projects.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.path.cmp(&b.path)));
    Ok(projects)
}

pub(crate) fn matching<'a>(
    projects: &'a [ProjectRow],
    query: &str,
) -> impl Iterator<Item = &'a ProjectRow> {
    let query = query.trim().to_lowercase();
    projects.iter().filter(move |row| {
        query.is_empty()
            || row.name.to_lowercase().contains(&query)
            || row.path.file_stem().is_some_and(|stem| stem.to_string_lossy().to_lowercase().contains(&query))
    })
}

#[cfg(test)]
#[path = "u5_projects_tests.rs"]
mod u5_projects_tests;

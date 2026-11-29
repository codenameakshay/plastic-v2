use super::*;
use plastic_core::model::Canvas;
use std::collections::BTreeMap;

pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("plastic-u5-{}", unique_suffix()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn project(name: &str) -> Project {
    Project {
        id: unique_suffix(),
        name: name.into(),
        canvas: Canvas { width: 1280, height: 720, fps: 30, sample_rate: 48_000 },
        media: BTreeMap::new(),
        tracks: Vec::new(),
        markers: Vec::new(),
        provenance: None,
    }
}

#[test]
fn u5_search_filters_by_saved_title_and_folder() -> Result<()> {
    let scratch = Scratch::new()?;
    let first = scratch.0.join("interviews.plastic");
    let second = scratch.0.join("mountain.plastic");
    project("Sydney Walks").save_new(&first)?;
    project("Alpine Trip").save_new(&second)?;
    fs::write(scratch.0.join("notes.txt"), "Sydney")?;
    std::os::unix::fs::symlink(&first, scratch.0.join("alias.plastic"))?;
    let projects = list(&scratch.0)?;
    let paths = |query| matching(&projects, query).map(|row| row.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths("  SYDNEY  "), [first]);
    assert_eq!(paths("mountain"), [second]);
    assert!(paths("notes").is_empty());
    assert_eq!(paths("").len(), 2);
    Ok(())
}

#[test]
fn u5_reveal_sends_only_the_exact_native_project_request() -> Result<()> {
    use std::ffi::OsStr;
    let scratch = Scratch::new()?;
    let library = scratch.0.join("Library");
    let within = library.join("A project with spaces.plastic");
    let outside = scratch.0.join("Outside.plastic");
    project("Within").save_new(&within)?;
    project("Outside").save_new(&outside)?;
    reveal(&library, &within, |command| {
        assert_eq!(command.get_program(), OsStr::new("/usr/bin/open"));
        let path = within.canonicalize()?;
        assert_eq!(command.get_args().collect::<Vec<_>>(), [OsStr::new("-R"), path.as_os_str()]);
        Ok(())
    })?;
    assert!(reveal(&library, &outside, |_| panic!("must not dispatch for an outside project")).is_err());
    Ok(())
}

#[test]
fn u5_rename_updates_the_saved_title_without_moving_the_bundle() -> Result<()> {
    let scratch = Scratch::new()?;
    let path = scratch.0.join("interview.plastic");
    let original = project("Original");
    original.save_new(&path)?;
    rename(&scratch.0, &path, "  New title  ")?;
    let saved = Project::load(&path)?;
    assert_eq!(saved.name, "New title");
    assert_eq!(saved.id, original.id);
    assert_eq!(list(&scratch.0)?[0].name, "New title");
    let (before, revision) = Project::load_revision(&path)?;
    assert!(rename(&scratch.0, &path, "  ").is_err());
    assert_eq!(Project::load_revision(&path)?, (before, revision));
    assert_eq!(plastic_core::history::list(&path)?.len(), 1);
    Ok(())
}

#[test]
fn u5_select_visible_never_keeps_hidden_projects_selected() -> Result<()> {
    let scratch = Scratch::new()?;
    let a = scratch.0.join("a.plastic");
    let b = scratch.0.join("b.plastic");
    let c = scratch.0.join("c.plastic");
    project("Day one").save_new(&a)?;
    project("Day two").save_new(&b)?;
    project("Interviews").save_new(&c)?;
    let rows = list(&scratch.0)?;
    let mut selection = Selection::default();
    selection.toggle(&c);
    selection.select_visible(&rows, "day");
    assert_eq!(selection.paths(), &BTreeSet::from([a.clone(), b.clone()]));
    selection.retain_visible(&rows, "two");
    assert!(!selection.contains(&a));
    assert!(selection.contains(&b));
    selection.toggle(&b);
    assert!(selection.paths().is_empty());
    selection.select_visible(&rows, "");
    assert_eq!(selection.paths().len(), 3);
    selection.clear();
    assert!(selection.paths().is_empty());
    Ok(())
}

#[test]
fn u5_delete_is_recoverable_and_never_follows_outside_links() -> Result<()> {
    let scratch = Scratch::new()?;
    let library = scratch.0.join("Library");
    let path = library.join("Inside.plastic");
    let outside = scratch.0.join("Outside.plastic");
    let original = project("Inside");
    original.save_new(&path)?;
    project("Outside").save_new(&outside)?;
    let source = scratch.0.join("external.mov");
    fs::write(&source, b"original media")?;
    std::os::unix::fs::symlink(&source, path.join("linked.mov"))?;
    let alias = library.join("Alias.plastic");
    std::os::unix::fs::symlink(&outside, &alias)?;
    assert!(move_to_trash(&library, &outside).is_err());
    assert!(move_to_trash(&library, &alias).is_err());

    let editor_lock = fs::OpenOptions::new().write(true).open(path.join(".plastic/editor.lock"))?;
    editor_lock.try_lock()?;
    assert!(move_to_trash(&library, &path).is_err(), "cannot trash an open project");
    drop(editor_lock);

    let redirected = library.join(".project-trash");
    std::os::unix::fs::symlink(&scratch.0, &redirected)?;
    assert!(move_to_trash(&library, &path).is_err(), "cannot move into a symlink");
    fs::remove_file(redirected)?;
    let trash = move_to_trash(&library, &path)?;
    assert!(!path.exists());
    assert!(trash.starts_with(library.canonicalize()?.join(".project-trash")));
    assert_eq!(Project::load(&trash)?, original);
    assert_eq!(fs::read_link(trash.join("linked.mov"))?, source);
    assert_eq!(fs::read(&source)?, b"original media");
    assert_eq!(Project::load(&outside)?.name, "Outside");
    assert!(list(&library)?.is_empty());
    Ok(())
}

#[test]
fn u5_duplicate_copies_owned_media_but_preserves_external_links() -> Result<()> {
    use plastic_core::model::{Media, MediaKind};
    let scratch = Scratch::new()?;
    let library = scratch.0.join("Library");
    let source = library.join("original.plastic");
    let mut original = project("Day One");
    let linked = scratch.0.join("external.png");
    fs::write(&linked, b"external bytes")?;
    let image = |path| Media {
        name: "Still".into(), path, kind: MediaKind::Image { width: 1, height: 1 },
    };
    original.media.insert("owned".into(), image(source.join("media/still.png")));
    original.media.insert("linked".into(), image(PathBuf::from("../../external.png")));
    original.save_new(&source)?;
    fs::create_dir(source.join("media"))?;
    fs::write(source.join("media/still.png"), b"owned bytes")?;
    fs::create_dir(source.join("cache"))?;
    fs::write(source.join("cache/preview"), b"temporary")?;
    let copy = duplicate(&library, &source)?;
    let current = Project::load(&copy)?;
    assert_ne!(current.id, original.id);
    assert_eq!(current.name, "Day One Copy");
    assert_eq!(current.media["owned"].path, PathBuf::from("media/still.png"));
    assert_eq!(fs::read(copy.join("media/still.png"))?, b"owned bytes");
    assert_eq!(current.media["linked"].path, linked.canonicalize()?);
    assert!(!copy.join("cache").exists());
    fs::write(copy.join("media/still.png"), b"edited copy")?;
    assert_eq!(fs::read(source.join("media/still.png"))?, b"owned bytes");
    assert_eq!(Project::load(&source)?, original);
    assert_ne!(duplicate(&library, &source)?, copy);
    assert_eq!(list(&library)?.len(), 3);
    Ok(())
}

#[test]
fn u5_storage_counts_owned_files_sorts_projects_and_reads_free_space() -> Result<()> {
    let scratch = Scratch::new()?;
    let library = scratch.0.join("Library");
    let small = library.join("small.plastic");
    let large = library.join("large.plastic");
    project("Small").save_new(&small)?;
    project("Large").save_new(&large)?;
    let before = storage(&library)?;
    fs::create_dir(large.join("cache"))?;
    fs::write(large.join("cache/preview"), vec![0; 2048])?;
    fs::write(large.join("owned.mov"), vec![0; 1024])?;
    let linked = scratch.0.join("external.mov");
    fs::write(&linked, vec![0; 8096])?;
    std::os::unix::fs::symlink(&linked, large.join("linked.mov"))?;
    let report = storage(&library)?;
    assert_eq!(report.project_bytes, before.project_bytes + 1024);
    assert_eq!(report.temporary_bytes, 2048);
    assert_eq!(report.projects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["Large", "Small"]);
    assert!(report.projects[0].1 > report.projects[1].1);
    assert!(report.free_bytes > 0);
    assert_eq!(report.deleted_bytes, 0);
    let _ = move_to_trash(&library, &large)?;
    let after = storage(&library)?;
    assert_eq!(after.projects.len(), 1);
    assert_eq!(after.deleted_bytes, report.projects[0].1);
    Ok(())
}

#[test]
fn u5_sample_project_opens_with_owned_media_and_placed_clips() -> Result<()> {
    let scratch = Scratch::new()?;
    let library = scratch.0.join("Library");
    let path = create_sample(&library)?;
    let sample = Project::load(&path)?;
    assert_eq!(sample.name, "Sample edit");
    assert_eq!(sample.item_count(), 3);
    assert_eq!(sample.duration().secs(), 6.);
    let items = &sample.tracks[0].items;
    assert!(items.windows(2).all(|pair| pair[0].end == pair[1].start));
    let first_pixels = items.iter().map(|item| {
        let asset = item.content.media().context("Sample item has no source")?;
        let file = sample.media_path(&path, asset).context("Sample media is not registered")?;
        assert!(file.canonicalize()?.starts_with(path.canonicalize()?));
        let bytes = fs::read(file)?;
        let header = b"P6\n320 180\n255\n";
        assert!(bytes.starts_with(header));
        assert_eq!(bytes.len(), header.len() + 320 * 180 * 3);
        Ok(bytes[header.len()..][..3].to_vec())
    }).collect::<Result<BTreeSet<_>>>()?;
    assert_eq!(first_pixels.len(), 3, "each clip has distinct source pixels");
    let another = create_sample(&library)?;
    assert_ne!(another, path);
    assert_ne!(Project::load(&another)?.id, sample.id);
    Ok(())
}

#[test]
fn u5_suggest_name_uses_descriptive_media_and_does_not_save() -> Result<()> {
    use plastic_core::model::{Media, MediaKind};
    let scratch = Scratch::new()?;
    let path = scratch.0.join("untitled.plastic");
    let mut initial = project("Untitled");
    for (id, name) in [("1", "IMG_0095.MOV"), ("2", "coastal-walk_sunset.mp4")] {
        initial.media.insert(id.into(), Media {
            name: name.into(), path: PathBuf::from(name),
            kind: MediaKind::Image { width: 1, height: 1 },
        });
    }
    initial.save_new(&path)?;
    let before = Project::load_revision(&path)?;
    assert_eq!(suggest_name(&scratch.0, &path)?.as_deref(), Some("Coastal Walk Sunset"));
    assert_eq!(Project::load_revision(&path)?, before);
    let blank = scratch.0.join("blank.plastic");
    project("Blank").save_new(&blank)?;
    assert_eq!(suggest_name(&scratch.0, &blank)?, None);
    Ok(())
}

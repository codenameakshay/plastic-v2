use anyhow::{Context, Result};
use plastic_core::model::{Content, Project};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use plastic_media::encode::Codec;
use std::collections::BTreeSet;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The CLI and editor export the same half-open interval on the output grid.
pub fn video_frames(duration: Time, from: Option<Time>, to: Option<Time>, fps: u32) -> Range<u64> {
    let total = plastic_core::plan::frames_before(duration, fps);
    from.map_or(0, |time| time.frame_ceil(fps))
        ..to.map_or(total, |time| plastic_core::plan::frames_before(time, fps).min(total))
}

type Cue<'a> = (Time, Time, &'a str);

/// Visible caption text clipped to an exact half-open timeline interval, relative to its start.
fn cues(project: &Project, interval: Range<Time>) -> Result<Vec<Cue<'_>>> {
    anyhow::ensure!(interval.start >= Time::ZERO && interval.end > interval.start, "caption export interval must be nonempty and nonnegative");
    let mut cues = Vec::new();
    for track in project.tracks.iter().filter(|track| track.visible) {
        for item in track.items.iter().filter(|item| !item.hidden) {
            let Content::Caption { text, style, .. } = &item.content else { continue };
            let spans = std::iter::once((item.start, item.end, text.as_str()))
                .filter(|_| style.segments.is_empty())
                .chain(style.segments.iter().map(|segment|
                    (item.start + segment.start, item.start + segment.end, segment.text.as_str())));
            for (start, end, text) in spans {
                let start = start.max(item.start).max(interval.start);
                let end = end.min(item.end).min(interval.end);
                let text = text.trim();
                if start >= end || text.is_empty() { continue; }
                cues.push((start - interval.start, end - interval.start, text));
            }
        }
    }
    cues.sort_by_key(|(start, end, _)| (*start, *end));
    Ok(cues)
}

/// An exact half-open timeline interval for an exported render.
pub fn caption_srt(project: &Project, interval: Range<Time>) -> Result<String> {
    let mut srt = String::new();
    for (index, (start, end, text)) in cues(project, interval)?.into_iter().enumerate() {
        use std::fmt::Write as _;
        writeln!(srt, "{}\n{} --> {}", index + 1, timestamp(start, ','), timestamp(end, ','))?;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            writeln!(srt, "{line}")?;
        }
        writeln!(srt)?;
    }
    Ok(srt)
}

/// The same cues as `caption_srt`, as WebVTT with `&`, `<` and `>` escaped.
pub fn caption_vtt(project: &Project, interval: Range<Time>) -> Result<String> {
    let mut vtt = String::from("WEBVTT\n\n");
    for (start, end, text) in cues(project, interval)? {
        use std::fmt::Write as _;
        writeln!(vtt, "{} --> {}", timestamp(start, '.'), timestamp(end, '.'))?;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            writeln!(vtt, "{}", line.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"))?;
        }
        writeln!(vtt)?;
    }
    Ok(vtt)
}

fn timestamp(time: Time, decimal: char) -> String {
    let millis = (time.0.max(0) as i128 * 1000 / i128::from(FLICKS_PER_SEC)) as u64;
    let (hours, rem) = (millis / 3_600_000, millis % 3_600_000);
    format!("{hours:02}:{:02}:{:02}{decimal}{:03}", rem / 60_000, rem % 60_000 / 1000, rem % 1000)
}

/// One delivery target, shared by `plastic export --preset` and the editor's preset buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub container: &'static str,
    pub codec: Codec,
    /// Output short side; `None` keeps the project size.
    pub short_side: Option<u32>,
    /// Width:height; `None` keeps the project aspect.
    pub aspect: Option<(u32, u32)>,
    /// `None` keeps the project frame rate.
    pub fps: Option<u32>,
    /// `None` for ProRes, which has no bitrate.
    pub bitrate_mbps: Option<u32>,
}

pub const PRESETS: [Preset; 5] = [
    Preset { id: "youtube", label: "YouTube 1080p (H.264)", container: "mp4", codec: Codec::H264, short_side: Some(1080), aspect: None, fps: None, bitrate_mbps: Some(10) },
    Preset { id: "reel", label: "Instagram Reel (1080×1920, 30 fps)", container: "mp4", codec: Codec::H264, short_side: Some(1080), aspect: Some((9, 16)), fps: Some(30), bitrate_mbps: Some(10) },
    Preset { id: "prores", label: "ProRes master", container: "mov", codec: Codec::ProRes, short_side: None, aspect: None, fps: None, bitrate_mbps: None },
    Preset { id: "alpha", label: "ProRes 4444 with alpha", container: "mov", codec: Codec::ProRes4444, short_side: None, aspect: None, fps: None, bitrate_mbps: None },
    Preset { id: "web-1080p30", label: "Web 1080p (H.264, 30 fps)", container: "mp4", codec: Codec::H264, short_side: Some(1080), aspect: None, fps: Some(30), bitrate_mbps: Some(8) },
];

pub fn preset(id: &str) -> Result<&'static Preset> {
    PRESETS.iter().find(|preset| preset.id == id).with_context(|| {
        format!("unknown preset {id}; choose {}", PRESETS.map(|preset| preset.id).join(", "))
    })
}

/// Return a render copy with every caption item suppressed, retaining all item
/// intervals so removing the final caption cannot shorten the project.
pub fn without_burned_captions(project: &Project) -> Project {
    let mut clean = project.clone();
    for track in &mut clean.tracks {
        for item in &mut track.items {
            if matches!(item.content, Content::Caption { .. }) {
                item.hidden = true;
            }
        }
    }
    clean
}

/// Snapshot of every project media path that must remain protected while an
/// export is published. Refresh its paths immediately before publication.
#[derive(Debug, Clone, PartialEq)]
pub struct DeliverySources {
    paths: Vec<PathBuf>,
    current_dir: PathBuf,
    registry: PathBuf,
    library_root: PathBuf,
    home: Option<PathBuf>,
}

impl DeliverySources {
    pub fn discover(home: &Path, current_dir: &Path, current_project: &Project) -> Result<Self> {
        let registry = home.join("Library/Application Support/plastic/editor-windows");
        let library_root = configured_library_root(home)?;
        let mut sources = Self::discover_with_roots(current_dir, current_project, registry, library_root)?;
        sources.home = Some(home.to_owned());
        Ok(sources)
    }

    fn discover_with_roots(current_dir: &Path, current_project: &Project, registry: PathBuf, library_root: PathBuf) -> Result<Self> {
        let paths = source_paths(current_dir, current_project, &registry, &library_root)?;
        Ok(Self {
            paths,
            current_dir: current_dir.to_owned(),
            registry,
            library_root,
            home: None,
        })
    }

    pub fn paths(&self) -> &[PathBuf] { &self.paths }

    /// Refresh protected paths immediately before publishing. This intentionally
    /// accepts normal registry/library changes and returns the latest set.
    pub fn refresh_paths(&self, current_project: &Project) -> Result<Vec<PathBuf>> {
        let library_root = self.home.as_deref().map(configured_library_root).transpose()?;
        source_paths(&self.current_dir, current_project, &self.registry, library_root.as_deref().unwrap_or(&self.library_root))
    }
}

fn configured_library_root(home: &Path) -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("PLASTIC_LIBRARY").filter(|path| !path.is_empty()) {
        return Ok(std::path::absolute(path)?);
    }
    Ok(fs::read(home.join("Library/Application Support/plastic/library-root.json")).ok()
        .and_then(|bytes| serde_json::from_slice::<PathBuf>(&bytes).ok()).filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join("Movies/plastic")))
}

fn source_paths(current_dir: &Path, current_project: &Project, registry: &Path, library_root: &Path) -> Result<Vec<PathBuf>> {
    let mut projects = BTreeSet::from([current_dir.to_owned()]);
    let mut live_sources = BTreeSet::new();
    discover_open_projects(registry, &mut projects, &mut live_sources)?;
    discover_library_projects(library_root, &mut projects)?;
    let mut paths = live_sources;
    add_project_sources(current_dir, current_project, &mut paths);
    let current_canonical = fs::canonicalize(current_dir).ok();
    for dir in projects {
        let is_current = dir == current_dir
            || current_canonical.as_deref().is_some_and(|canonical| {
                fs::canonicalize(&dir).is_ok_and(|path| path == canonical)
            });
        let bytes = fs::read(dir.join("project.json")).with_context(|| format!("read project media list from {}", dir.display()))?;
        match Project::from_bytes(&bytes) {
            Ok(project) => add_project_sources(&dir, &project, &mut paths),
            // Another project saved by a newer Plastic may have fields this build doesn't know.
            // Still protect its media, read leniently, instead of failing this export.
            Err(error) if !is_current && error.is::<plastic_core::compat::IncompatibleProject>() => {
                add_raw_media_paths(&dir, &bytes, &mut paths)
                    .with_context(|| format!("parse project media list from {}", dir.display()))?;
            }
            Err(error) => return Err(error).with_context(|| format!("parse project media list from {}", dir.display())),
        }
    }
    Ok(paths.into_iter().collect())
}

fn add_raw_media_paths(dir: &Path, bytes: &[u8], paths: &mut BTreeSet<PathBuf>) -> Result<()> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    anyhow::ensure!(
        value["format"].as_str() == Some(plastic_core::model::FORMAT)
            && value["version"].as_u64() == Some(u64::from(plastic_core::model::VERSION)),
        "not a {} v{} project envelope",
        plastic_core::model::FORMAT,
        plastic_core::model::VERSION
    );
    let media = value["project"]["media"].as_object().context("project.json has no media map")?;
    for (id, entry) in media {
        let path = entry
            .get("path")
            .and_then(serde_json::Value::as_str)
            .with_context(|| format!("media {id} has no string path"))?;
        if !path.is_empty() {
            let path = Path::new(path);
            paths.insert(if path.is_absolute() { path.to_owned() } else { dir.join(path) });
        }
    }
    Ok(())
}

fn add_project_sources(dir: &Path, project: &Project, paths: &mut BTreeSet<PathBuf>) {
    for (id, media) in &project.media {
        if !media.path.as_os_str().is_empty() && let Some(path) = project.media_path(dir, id) {
            paths.insert(path);
        }
    }
}

fn discover_open_projects(registry: &Path, projects: &mut BTreeSet<PathBuf>, live_sources: &mut BTreeSet<PathBuf>) -> Result<()> {
    let entries = match fs::read_dir(registry) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(bytes) = fs::read(entry.path()) else { continue };
        let Ok(project) = serde_json::from_slice::<PathBuf>(&bytes) else { continue };
        if !project.is_absolute() { continue; }
        if !plastic_core::external_writer::has_live_window_lease(&project.join(".plastic")) { continue; }
        projects.insert(project.clone());
        let state_path = project.join(".plastic/app.json");
        let state: serde_json::Value = match fs::read(state_path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()) {
            Some(state) => state,
            None => continue,
        };
        if state["pid"].as_u64() == Some(u64::from(pid)) && state["project"].as_str().map(Path::new) == Some(project.as_path())
            && let Some(sources) = state.get("media_sources")
        {
                let sources = sources.as_array().context("open editor media_sources must be an array")?;
                for source in sources {
                    let source = source.as_str().context("open editor media_sources entries must be paths")?;
                    let source = PathBuf::from(source);
                    anyhow::ensure!(source.is_absolute(), "open editor media_sources entries must be absolute paths");
                    // Media sources are collected separately from the saved
                    // manifest because an editor can have unsaved relinks.
                    live_sources.insert(source);
                }
        }
    }
    Ok(())
}

fn discover_library_projects(root: &Path, projects: &mut BTreeSet<PathBuf>) -> Result<()> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("plastic")) { continue; }
        if path.join("project.json").is_file() { projects.insert(path); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Canvas, Item, Media, MediaKind, Track, TrackKind};
    use plastic_core::time::Time;
    use std::collections::BTreeMap;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Result<Self> {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "plastic-delivery-{prefix}-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_library_project_from_a_newer_plastic_still_protects_its_media() -> Result<()> {
        let root = TempDir::new("newer")?;
        let current = root.path().join("a.plastic");
        let newer = root.path().join("b.plastic");
        let featured = root.path().join("c.plastic");
        let abs_media = root.path().join("external.wav");
        assert!(abs_media.is_absolute());
        for dir in [&current, &newer, &featured] {
            fs::create_dir_all(dir)?;
        }
        save_project(&current, &project())?;

        let mut raw = serde_json::to_value(plastic_core::model::ProjectFile::new(project()))?;
        raw["project"]["media"] = serde_json::json!({
            "clip": {"name": "clip", "path": "media/clip.mp4", "type": "future", "unknownField": true},
        });
        fs::write(newer.join("project.json"), serde_json::to_vec(&raw)?)?;
        let err = Project::from_bytes(&fs::read(newer.join("project.json"))?).unwrap_err();
        assert!(err.is::<plastic_core::compat::IncompatibleProject>(), "{err:#}");

        let mut featured_raw = serde_json::to_value(plastic_core::model::ProjectFile::new(project()))?;
        featured_raw["required_features"] = serde_json::json!(["future-v1"]);
        featured_raw["project"]["media"] = serde_json::json!({
            "inline": {"name": "inline", "path": "", "type": "code", "source": "export default () => null;", "width": 16, "height": 16},
            "rel": {"name": "rel", "path": "media/rel.mp4", "type": "video", "width": 16, "height": 16, "duration": "1s", "has_audio": false},
            "abs": {"name": "abs", "path": abs_media, "type": "audio", "duration": "1s"},
        });
        fs::write(featured.join("project.json"), serde_json::to_vec(&featured_raw)?)?;
        let err = Project::from_bytes(&fs::read(featured.join("project.json"))?).unwrap_err();
        assert!(err.is::<plastic_core::compat::IncompatibleProject>(), "{err:#}");

        let paths = source_paths(&current, &project(), &root.path().join("no-registry"), root.path())?;
        assert!(paths.contains(&newer.join("media/clip.mp4")), "{paths:?}");
        assert!(paths.contains(&featured.join("media/rel.mp4")), "{paths:?}");
        assert!(paths.contains(&abs_media), "{paths:?}");
        assert!(!paths.contains(&featured), "inline empty media path must not protect project dir: {paths:?}");
        Ok(())
    }

    #[test]
    fn source_paths_fails_strictly_for_current_project_even_through_a_symlink_alias() -> Result<()> {
        let root = TempDir::new("symlink-current")?;
        let real_library = root.path().join("m-real");
        let early_link = root.path().join("a-link");
        let late_link = root.path().join("z-link");
        let current = real_library.join("current.plastic");
        fs::create_dir_all(&current)?;
        std::os::unix::fs::symlink(&real_library, &early_link)?;
        std::os::unix::fs::symlink(&real_library, &late_link)?;

        let incompatible = serde_json::json!({
            "format": plastic_core::model::FORMAT,
            "version": plastic_core::model::VERSION,
            "required_features": ["future-v1"],
            "project": {},
        });
        fs::write(current.join("project.json"), serde_json::to_vec(&incompatible)?)?;
        let direct = Project::from_bytes(&fs::read(current.join("project.json"))?).unwrap_err();
        assert!(direct.is::<plastic_core::compat::IncompatibleProject>(), "{direct:#}");

        let err = source_paths(&current, &project(), &root.path().join("no-registry"), &early_link)
            .expect_err("current project discovered via symlinked library must fail strictly");
        assert!(err.is::<plastic_core::compat::IncompatibleProject>(), "{err:#}");

        let err = source_paths(&late_link.join("current.plastic"), &project(), &root.path().join("no-registry"), &real_library)
            .expect_err("symlinked current_dir discovered via canonical library must fail strictly");
        assert!(err.is::<plastic_core::compat::IncompatibleProject>(), "{err:#}");
        Ok(())
    }

    #[test]
    fn source_paths_fails_closed_on_corrupt_v2_or_non_string_media_path_in_other_project() -> Result<()> {
        let root = TempDir::new("fail-closed")?;
        let current = root.path().join("current.plastic");
        let other = root.path().join("other.plastic");
        for dir in [&current, &other] {
            fs::create_dir_all(dir)?;
        }
        save_project(&current, &project())?;

        let mut corrupt = serde_json::to_value(plastic_core::model::ProjectFile::new(project()))?;
        corrupt["project"]["media"] = serde_json::json!({
            "clip": {"name": "clip", "path": "media/clip.mp4"},
        });

        let mut v2 = serde_json::to_value(plastic_core::model::ProjectFile::new(project()))?;
        v2["version"] = serde_json::json!(plastic_core::model::VERSION + 1);
        v2["project"]["media"] = serde_json::json!({
            "clip": {"name": "clip", "path": "media/clip.mp4", "type": "audio", "duration": "1s"},
        });

        let mut wrong_format = serde_json::to_value(plastic_core::model::ProjectFile::new(project()))?;
        wrong_format["format"] = serde_json::json!("other-format");
        wrong_format["project"]["media"] = serde_json::json!({
            "clip": {"name": "clip", "path": "media/clip.mp4", "type": "audio", "duration": "1s"},
        });

        let mut non_string_path = serde_json::to_value(plastic_core::model::ProjectFile::new(project()))?;
        non_string_path["required_features"] = serde_json::json!(["future-v1"]);
        non_string_path["project"]["media"] = serde_json::json!({
            "clip": {"name": "clip", "path": 123, "type": "audio", "duration": "1s"},
        });

        let mut missing_path = serde_json::to_value(plastic_core::model::ProjectFile::new(project()))?;
        missing_path["required_features"] = serde_json::json!(["future-v1"]);
        missing_path["project"]["media"] = serde_json::json!({
            "clip": {"name": "clip", "type": "audio", "duration": "1s"},
        });

        let cases = [
            ("corrupt media missing type", corrupt, false, "missing field `type`"),
            ("v2 envelope", v2, true, "not a plastic-project v1 project envelope"),
            ("wrong envelope format", wrong_format, true, "not a plastic-project v1 project envelope"),
            ("non-string media path", non_string_path, true, "media clip has no string path"),
            ("missing media path", missing_path, true, "media clip has no string path"),
        ];
        for (label, raw, expect_incompatible, expected_msg) in cases {
            let bytes = serde_json::to_vec(&raw)?;
            let parse_err = Project::from_bytes(&bytes).unwrap_err();
            assert_eq!(
                parse_err.is::<plastic_core::compat::IncompatibleProject>(),
                expect_incompatible,
                "{label}: {parse_err:#}"
            );
            fs::write(other.join("project.json"), bytes)?;
            let err = source_paths(&current, &project(), &root.path().join("no-registry"), root.path())
                .expect_err(label);
            let formatted = format!("{err:#}");
            assert!(formatted.contains(expected_msg), "{label}: {formatted}");
        }
        Ok(())
    }

    #[test]
    fn a_millisecond_rounded_end_matches_the_export_frame_count() {
        let end = Time::from_millis(14_567);
        assert_eq!(video_frames(end, None, None, 30), 0..437);
        assert_eq!(video_frames(end, None, Some(end), 30), 0..437);
        assert_eq!(video_frames(Time::from_millis(14_568), None, None, 30), 0..438);
    }

    fn project() -> Project {
        let style = plastic_core::model::CaptionStyle {
            preset: "classic".into(), position: None, transform: None, opacity: 1.0,
            segments: vec![], highlight: String::new(), overrides: Default::default(),
        };
        Project {
            id: "delivery".into(), name: "delivery".into(),
            canvas: Canvas { width: 16, height: 16, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::new(),
            tracks: vec![Track {
                id: "captions".into(), name: "Captions".into(), kind: TrackKind::Caption,
                visible: true, muted: false, locked: false, solo: false,
                unsupported: BTreeMap::new(), items: vec![
                    Item { id: "early".into(), name: "early".into(), start: Time::from_millis(500), end: Time::from_millis(1500), content: Content::Caption { text: "  Edited line  ".into(), style: style.clone(), words: vec![] }, hidden: false, z_index: 0.0, unsupported: BTreeMap::new() },
                    Item { id: "blank".into(), name: "blank".into(), start: Time::from_millis(1500), end: Time::from_millis(2000), content: Content::Caption { text: " \n ".into(), style: style.clone(), words: vec![] }, hidden: false, z_index: 0.0, unsupported: BTreeMap::new() },
                    Item { id: "hidden".into(), name: "hidden".into(), start: Time::from_millis(2000), end: Time::from_millis(3000), content: Content::Caption { text: "Do not export".into(), style, words: vec![] }, hidden: true, z_index: 0.0, unsupported: BTreeMap::new() },
                ],
            }], markers: vec![], provenance: None,
        }
    }

    #[test]
    fn srt_uses_edited_caption_items_clipped_to_exact_interval_and_skips_blank_or_hidden() -> Result<()> {
        let project = project();
        assert_eq!(caption_srt(&project, Time::from_millis(1000)..Time::from_millis(2500))?,
            "1\n00:00:00,000 --> 00:00:00,500\nEdited line\n\n");
        Ok(())
    }

    #[test]
    fn vtt_keeps_numbers_and_commas_and_escapes_markup() -> Result<()> {
        let mut project = project();
        let Content::Caption { text, .. } = &mut project.tracks[0].items[0].content else { unreachable!() };
        *text = "2024\nYes, Tom & <Jerry>".into();
        assert_eq!(caption_vtt(&project, Time::from_millis(0)..Time::from_millis(2000))?,
            "WEBVTT\n\n00:00:00.500 --> 00:00:01.500\n2024\nYes, Tom &amp; &lt;Jerry&gt;\n\n");
        Ok(())
    }

    #[test]
    fn srt_keeps_edited_caption_segments_and_the_gap_between_them() -> Result<()> {
        use plastic_core::model::CaptionSegment;
        let mut project = project();
        let Content::Caption { style, .. } = &mut project.tracks[0].items[0].content else { unreachable!() };
        style.segments = vec![
            CaptionSegment { text: "First\r\n\r\nline".into(), start: Time::ZERO, end: Time::from_millis(300), words: vec![] },
            CaptionSegment { text: "Second".into(), start: Time::from_millis(700), end: Time::from_millis(1100), words: vec![] },
        ];
        assert_eq!(caption_srt(&project, Time::from_millis(600)..Time::from_millis(1600))?,
            "1\n00:00:00,000 --> 00:00:00,200\nFirst\nline\n\n2\n00:00:00,600 --> 00:00:00,900\nSecond\n\n");
        Ok(())
    }

    #[test]
    fn clean_caption_burn_preserves_project_duration_and_hides_caption_items() {
        let project = project();
        let clean = without_burned_captions(&project);
        assert_eq!(clean.duration(), project.duration());
        assert!(clean.tracks[0].items.iter().all(|item| item.hidden));
        assert!(project.tracks[0].items.iter().any(|item| !item.hidden), "the source project is unchanged");
    }

    #[test]
    fn destination_sources_include_current_project_media() -> Result<()> {
        let root = std::env::temp_dir().join(format!("plastic-delivery-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("project/.plastic"))?;
        fs::write(root.join("project/project.json"), serde_json::to_vec(&plastic_core::model::ProjectFile::new(project()))?)?;
        fs::write(root.join("project/source.mov"), b"input")?;
        let mut current = project();
        current.media.insert("source".into(), Media { name: "source".into(), path: "source.mov".into(), kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false } });
        fs::write(root.join("project/project.json"), serde_json::to_vec(&plastic_core::model::ProjectFile::new(current.clone()))?)?;
        let home = root.join("home"); fs::create_dir_all(&home)?;
        let sources = DeliverySources::discover(&home, &root.join("project"), &current)?;
        assert!(sources.paths().contains(&root.join("project/source.mov")));
        let mut saved = current.clone();
        saved.media.insert("new-source".into(), media("new.wav"));
        save_project(&root.join("project"), &saved)?;
        assert!(sources.refresh_paths(&current)?.contains(&root.join("project/new.wav")));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn destination_sources_include_live_open_project_paths_and_library_paths_and_refresh() -> Result<()> {
        let root = std::env::temp_dir().join(format!("plastic-delivery-scan-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()));
        fs::create_dir_all(&root)?;
        let home = root.join("home");
        let current_dir = root.join("current.plastic");
        let open_dir = root.join("open.plastic");
        let library = home.join("Movies/plastic");
        for dir in [&home, &current_dir, &open_dir, &library] { fs::create_dir_all(dir)?; }

        let current = project();
        save_project(&current_dir, &current)?;
        let mut open = project();
        open.media.insert("saved".into(), media("saved.wav"));
        save_project(&open_dir, &open)?;
        let live_source = root.join("unsaved-relink.wav");
        let open_saved = open_dir.join("saved.wav");
        let library_source = library.join("library.plastic/library.wav");
        fs::create_dir_all(library_source.parent().unwrap())?;
        fs::write(&live_source, b"live")?;
        fs::write(&open_saved, b"saved")?;
        fs::write(&library_source, b"library")?;
        let mut library_project = project();
        library_project.media.insert("library".into(), media("library.wav"));
        save_project(&library.join("library.plastic"), &library_project)?;

        let registry = home.join("Library/Application Support/plastic/editor-windows");
        fs::create_dir_all(&registry)?;
        fs::create_dir_all(open_dir.join(".plastic"))?;
        let pid = 91234;
        let lock = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(open_dir.join(".plastic/editor.lock"))?;
        lock.try_lock()?;
        fs::write(registry.join(pid.to_string()), serde_json::to_vec(&open_dir)?)?;
        let opening = DeliverySources::discover_with_roots(&current_dir, &current, registry.clone(), library.clone())?;
        assert!(opening.paths().contains(&open_saved), "a locked editor is protected before it publishes app state");
        fs::write(open_dir.join(".plastic/app.json"), serde_json::json!({
            "pid": pid, "project": open_dir, "media_sources": [live_source],
        }).to_string())?;
        lock.unlock()?;
        lock.try_lock_shared()?;

        let sources = DeliverySources::discover_with_roots(&current_dir, &current, registry.clone(), library.clone())?;
        assert!(sources.paths().contains(&open_saved), "a shared editor lease still protects the open project");
        assert!(sources.paths().contains(&library_source));
        assert!(sources.paths().contains(&root.join("unsaved-relink.wav")));

        let late = library.join("later.plastic/later.wav");
        fs::create_dir_all(late.parent().unwrap())?;
        fs::write(&late, b"later")?;
        let mut later_project = project();
        later_project.media.insert("later".into(), media("later.wav"));
        save_project(&library.join("later.plastic"), &later_project)?;
        let refreshed = sources.refresh_paths(&current)?;
        assert!(refreshed.contains(&late), "a fresh registry/library scan supplies the publish guard");
        let alias = root.join("export.wav");
        fs::hard_link(late, &alias)?;
        let error = crate::export::ensure_output_does_not_replace_sources(&current, &current_dir, &alias, &refreshed)
            .expect_err("an export may not overwrite a linked library source");
        assert!(error.to_string().contains("aliases project input"));
        drop(lock);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    fn media(path: &str) -> Media {
        Media { name: path.into(), path: path.into(), kind: MediaKind::Audio { duration: Time::from_millis(1000) } }
    }

    fn save_project(dir: &Path, project: &Project) -> Result<()> {
        fs::create_dir_all(dir)?;
        let envelope = plastic_core::model::ProjectFile::new(project.clone());
        fs::write(dir.join("project.json"), serde_json::to_vec(&envelope)?)?;
        Ok(())
    }
}

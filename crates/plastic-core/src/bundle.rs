use crate::color::{Curves, Lut, LutSource, LutStage, Sliders};
use crate::model::{
    AssetRef, BlendMode, CaptionPosition, CaptionStyle, Canvas, ColorWork, Content, Crop, Easing, Gain, Grade, Item, KeyProp, Keyframe,
    KeyframeTrack, Look, Media, MediaKind, Project, Provenance, Rgb, Speed, TextAlign, TextAnimation, TextDecoration, TextStyle, Track, TrackKind,
    Transform, Transition, Word,
};
use crate::time::Time;
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const FORMAT: &str = crate::format_ids::BUNDLE_FORMAT;
const VERSION: u64 = 1;
const SAMPLE_RATE: u32 = 48_000;
const WHEELS: [&str; 4] = ["offset", "lift", "gamma", "gain"];

const IGNORED_KEYS: &[&str] = &[
    "type",
    "id",
    "trackId",
    "mediaItemId",
    "startTime",
    "endTime",
    "trimStart",
    "trimEnd",
    "name",
    "codeComposition",
];
/// Keys every item may carry; `effects` only renders on effect adjustments, so it is dropped elsewhere as the reference editor does.
const COMMON_KEYS: &[&str] = &["hidden", "pending", "zIndex", "effects"];
const LOOK_KEYS: &[&str] = &[
    "transform",
    "crop",
    "borderRadius",
    "opacity",
    "colorGrade",
    "colorGrading",
    "keyframeTracks",
    "transitionIn",
    "transitionOut",
    "blendMode",
    "gaussianBlur",
];
const VIDEO_KEYS: &[&str] = &["muted", "volume", "audioFadeIn", "audioFadeOut", "playbackSpeed", "playbackDirection", "backgroundRemoval", "subjectOcclusion"];
const IMAGE_KEYS: &[&str] = &["backgroundRemoval"];
const CODE_KEYS: &[&str] = &[];
const AUDIO_KEYS: &[&str] = &["volume", "muted", "audioFadeIn", "audioFadeOut", "playbackSpeed", "playbackDirection"];
const TEXT_KEYS: &[&str] = &[
    "textContent",
    "fontFamily",
    "fontSize",
    "fontWeight",
    "fontStyle",
    "textDecoration",
    "color",
    "textAlign",
    "lineHeight",
    "letterSpacing",
    "strokeColor",
    "strokeWidth",
    "shadowColor",
    "shadowBlur",
    "shadowOffsetX",
    "shadowOffsetY",
    "backgroundColor",
    "backgroundOpacity",
    "backgroundPadding",
    "textAnimation",
    "textAnimationOut",
    "captionComposition",
    "textLayout",
    "borderColor",
    "borderWidth",
];
const ADJUSTMENT_KEYS: &[&str] = &["adjustmentKind", "lutPresetId", "lutIntensity", "colorGrade", "colorGrading", "effects"];
const CAPTION_KEYS: &[&str] = &[
    "captionPresetId",
    "captionHighlightColor",
    "captionPosition",
    "captionText",
    "captionSegments",
    "captionWordTimings",
    "captionFontSize",
    "captionFontFamily",
    "captionFontWeight",
    "captionFontStyle",
    "captionTextColor",
    "captionBackgroundColor",
    "captionBackgroundOpacity",
    "captionShadowColor",
    "captionShadowBlur",
    "captionShadowOffsetX",
    "captionShadowOffsetY",
    "captionLineHeight",
    "captionOffsetY",
    "captionTextDecoration",
    "transform",
    "opacity",
    "blendMode",
    "crop",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ImportReport {
    pub project: Project,
    pub warnings: Vec<String>,
}

fn read_bundle(bundle: &Path) -> Result<(Value, Vec<u8>)> {
    let project_path = bundle.join("project.json");
    let project_bytes =
        std::fs::read(&project_path).with_context(|| format!("read {}", project_path.display()))?;
    let root: Value = serde_json::from_slice(&project_bytes)
        .with_context(|| format!("parse {}", project_path.display()))?;
    if root.get("format").and_then(Value::as_str) != Some(FORMAT)
        || root.get("version").and_then(Value::as_u64) != Some(VERSION)
    {
        bail!("{}: not a {FORMAT} v{VERSION} file", project_path.display());
    }

    Ok((root, project_bytes))
}

fn raw_timeline(project: &Value) -> Result<(&[Value], &[Value])> {
    if project.get("tracks").is_none() && project.get("timelineItems").is_none() {
        // the reference editor omits both fields in an empty project.
        Ok((&[], &[]))
    } else {
        Ok((array_of(project, "tracks")?, array_of(project, "timelineItems")?))
    }
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct BundleFinding {
    #[serde(rename = "ruleId")]
    pub rule: &'static str,
    pub severity: &'static str,
    pub item: Option<String>,
    pub description: String,
    pub suggestion: &'static str,
}

fn detached_tracks(tracks: &[Value], items: &[Value]) -> Result<Vec<BundleFinding>> {
    let track_ids: BTreeSet<_> = tracks.iter().map(|track| str_of(track, "id")).collect::<Result<_>>()?;
    let mut findings = Vec::new();
    for (index, raw) in items.iter().enumerate() {
        let item = raw.get("id").and_then(Value::as_str).filter(|id| !id.is_empty());
        let label = item.map_or_else(|| format!("timelineItems[{index}]"), |id| format!("item {id}"));
        let description = match raw.get("trackId").and_then(Value::as_str) {
            Some(track) if track_ids.contains(track) && !track.is_empty() => continue,
            Some(track) if !track.is_empty() => format!("{label}: missing track {track} (trackId)"),
            _ => format!("{label}: missing or invalid trackId"),
        };
        findings.push(BundleFinding {
            rule: "missing-track", severity: "error", item: item.map(str::to_owned), description,
            suggestion: "Assign this item to an existing track in the reference editor before import.",
        });
    }
    Ok(findings)
}

/// Inspect foreign references on disk without converting, running graphics, or saving a bundle.
pub fn lint_bundle_references(bundle: &Path) -> Result<(String, Vec<BundleFinding>)> {
    let (root, _) = read_bundle(bundle)?;
    let project = req(&root, "project")?;
    let (tracks, items) = raw_timeline(project)?;
    let mut findings = detached_tracks(tracks, items)?;
    let referenced: BTreeSet<_> = items.iter().filter_map(|item| item.get("mediaItemId")?.as_str()).collect();
    for entry in array_of(project, "media")? {
        let id = str_of(entry, "id")?;
        let kind = str_of(req(entry, "data")?, "type")?;
        if matches!(kind, "code" | "text") && !referenced.contains(id) {
            findings.push(BundleFinding {
                rule: "orphaned-graphics", severity: "warning", item: None,
                description: format!("{kind} media {id} is not used by any item"),
                suggestion: "Apply the timeline TSX to remove the unused graphic record.",
            });
        }
    }
    Ok((str_of(project, "id")?.to_owned(), findings))
}

pub fn import_bundle(bundle: &Path) -> Result<ImportReport> {
    let bundle_dir = std::path::absolute(bundle).context("resolve bundle path")?;
    let bundle = bundle_dir.as_path();
    let (root, project_bytes) = read_bundle(bundle)?;
    let project_path = bundle.join("project.json");
    let pr = req(&root, "project")?;
    let mut top_media = BTreeMap::new();
    let mut duplicate_media = BTreeSet::new();
    for entry in array_of(&root, "media")? {
        if let Some(id) = entry.get("mediaId").and_then(Value::as_str)
            && top_media.insert(id, entry).is_some()
        {
            duplicate_media.insert(id);
        }
    }

    let aspect = str_of(pr, "aspectRatio")?;
    let (width, height) = canvas_size(aspect)?;
    // the reference editor uses pixels in the aspect preset; Plastic uses a 1080-high design space.
    let authored_height = match aspect {
        "4:3" => 960,
        "3:4" => 1280,
        _ => height,
    };
    let offset_scale = 1080. / authored_height as f32;
    let media_raw = array_of(pr, "media")?;
    let (tracks_raw, timeline_items) = raw_timeline(pr)?;
    let detached = detached_tracks(tracks_raw, timeline_items)?;
    if !detached.is_empty() {
        let descriptions: Vec<_> = detached.into_iter().map(|finding| finding.description).collect();
        bail!("The reference editor timeline has detached items:\n{}", descriptions.join("\n"));
    }
    let items_raw = normalize_caption_items(timeline_items);
    let referenced: BTreeSet<&str> =
        items_raw.iter().filter_map(|item| item.get("mediaItemId")?.as_str()).collect();

    let mut max_rate: Option<f64> = None;
    for entry in media_raw {
        let data = req(entry, "data")?;
        if str_of(data, "type")? == "video" && referenced.contains(str_of(entry, "id")?) {
            let id = str_of(entry, "id")?;
            let rate = req(data, "frameRate")?
                .as_f64()
                .with_context(|| format!("media {id}: frameRate is not a number"))?;
            max_rate = Some(max_rate.map_or(rate, |max| max.max(rate)));
        }
    }
    let canvas = Canvas { width, height, fps: pick_fps(max_rate), sample_rate: SAMPLE_RATE };

    let mut warnings = Vec::new();
    let mut hashes: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut media = BTreeMap::new();
    let mut text_media = BTreeMap::new();
    let mut seen_media = BTreeSet::new();
    let mut owned_paths = BTreeMap::new();
    for entry in media_raw {
        let id = str_of(entry, "id")?;
        anyhow::ensure!(seen_media.insert(id), "media {id}: duplicate project media ID");
        let data = req(entry, "data")?;
        let kind_name = str_of(data, "type")?;
        if kind_name == "text" {
            if referenced.contains(id) {
                text_media.insert(id, data.get("content").and_then(Value::as_str));
            } else {
                warnings.push(format!("unused legacy text media {id} was omitted"));
            }
            continue;
        }
        let name = str_of(data, "fileName")?.to_string();

        if kind_name == "code" {
            let code = req(data, "code")?;
            let kind = MediaKind::Code {
                source: str_of(code, "source")?.to_string(),
                width: dim(code, "width")?,
                height: dim(code, "height")?,
                assets: code_assets(code)?,
            };
            media.insert(id.to_string(), Media { name, path: PathBuf::new(), kind });
            continue;
        }

        let manifest = top_media.get(id).copied();
        let path = media_path(bundle, id, data, manifest, duplicate_media.contains(id))?;
        if manifest.is_some_and(|e| bool_or(e, "ownedByBundle", false)) {
            let fallback = data.get("filePath").is_none_or(Value::is_null);
            if let Some((other, other_fallback)) = owned_paths.insert(path.clone(), (id, fallback)) {
                anyhow::ensure!(
                    !fallback && !other_fallback,
                    "media {id}: ambiguous nativePath; media {other} also claims {}",
                    path.display()
                );
            }
        }
        let kind = match kind_name {
            "video" => MediaKind::Video {
                width: dim(data, "width")?,
                height: dim(data, "height")?,
                duration: secs(data, "duration")?,
                has_audio: bool_or(data, "hasAudio", false),
            },
            "audio" => MediaKind::Audio { duration: secs(data, "duration")? },
            "image" => MediaKind::Image { width: dim(data, "width")?, height: dim(data, "height")? },
            other => bail!("media {id}: unknown type {other}"),
        };

        if path.exists() {
            let meta = std::fs::metadata(&path).with_context(|| format!("stat {}", path.display()))?;
            let mtime = meta
                .modified()
                .with_context(|| format!("mtime {}", path.display()))?
                .duration_since(UNIX_EPOCH)
                .with_context(|| format!("mtime {} before epoch", path.display()))?
                .as_secs();
            hashes.insert(path.clone(), format!("size={} mtime={mtime}", meta.len()));
        } else {
            warnings.push(format!("missing media {name}: {}", path.display()));
        }
        media.insert(id.to_string(), Media { name, path, kind });
    }

    let mut track_raw: Vec<(i64, &Value)> = tracks_raw
        .iter()
        .map(|t| -> Result<(i64, &Value)> { Ok((i64_of(t, "order")?, t)) })
        .collect::<Result<_>>()?;
    track_raw.sort_by_key(|(order, _)| *order);
    let mut tracks: Vec<Track> = track_raw
        .iter()
        .map(|(_, t)| track_of(t))
        .collect::<Result<_>>()?;

    let mut unsupported_items = 0usize;
    for raw in &items_raw {
        let (track_id, mut item) = item_of(raw, bundle)?;
        // Plastic stores titles inline. A legacy text row supplies content
        // only when the item does not have its own textContent.
        if let Content::Text { text, .. } = &mut item.content
            && raw.get("textContent").and_then(Value::as_str).is_none()
            && let Some(Some(legacy)) = raw.get("mediaItemId").and_then(Value::as_str).and_then(|id| text_media.get(id))
        {
            *text = (*legacy).to_owned();
        }
        let index = tracks
            .iter()
            .position(|t| t.id == track_id)
            .with_context(|| format!("item {}: unknown trackId {track_id}", item.id))?;
        if !item.unsupported.is_empty() {
            unsupported_items += 1;
        }
        if let Content::Video { look, .. }
        | Content::Image { look, .. }
        | Content::Code { look, .. }
        | Content::Text { look, .. } = &mut item.content
        {
            look.transform.x *= offset_scale;
            look.transform.y *= offset_scale;
            for track in &mut look.keyframes {
                if matches!(track.property, KeyProp::X | KeyProp::Y) {
                    for key in &mut track.keyframes {
                        key.value *= offset_scale;
                    }
                }
            }
        }
        tracks[index].items.push(item);
    }
    for track in &mut tracks {
        track.items.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    }
    if unsupported_items > 0 {
        warnings.push(format!("{unsupported_items} items have unsupported attributes"));
    }

    hashes.insert(project_path.clone(), sha256_hex(&project_bytes));
    let timeline = bundle.join("timeline.tsx");
    if timeline.exists() {
        let bytes = std::fs::read(&timeline).with_context(|| format!("read {}", timeline.display()))?;
        hashes.insert(timeline, sha256_hex(&bytes));
    }

    let project = Project {
        id: str_of(pr, "id")?.to_string(),
        name: str_of(pr, "name")?.to_string(),
        canvas,
        media,
        tracks,
        markers: Vec::new(),
        provenance: Some(Provenance { source: bundle.to_path_buf(), hashes }),
    };
    let problems = project.problems();
    anyhow::ensure!(problems.is_empty(), "invalid project:\n{}", problems.join("\n"));
    Ok(ImportReport { project, warnings })
}

/// Copy a reference-editor recipe into the new project's recipe folder without changing the source.
pub fn copy_recipe(bundle: &Path, project: &Path) -> Result<()> {
    let source = bundle.join("recipe");
    match std::fs::symlink_metadata(&source) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("inspect {}", source.display())),
        Ok(meta) if !meta.is_dir() => bail!("{} is not a regular recipe directory", source.display()),
        Ok(_) => {}
    }
    copy_recipe_dir(&source, &project.join("recipe"))
        .with_context(|| format!("copy the reference editor recipe from {}", source.display()))
}

fn copy_recipe_dir(source: &Path, output: &Path) -> Result<()> {
    std::fs::create_dir(output)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let from = entry.path();
        let to = output.join(entry.file_name());
        if kind.is_dir() {
            copy_recipe_dir(&from, &to)?;
        } else if kind.is_file() {
            copy_recipe_file(&from, &to)?;
        } else {
            bail!("{} is not a regular recipe file or directory", from.display());
        }
    }
    Ok(())
}

fn copy_recipe_file(from: &Path, to: &Path) -> Result<()> {
    let mut input = std::fs::File::open(from).with_context(|| format!("open {}", from.display()))?;
    let mut destination = std::fs::File::create_new(to).with_context(|| format!("create {}", to.display()))?;
    std::io::copy(&mut input, &mut destination).with_context(|| format!("copy {}", from.display()))?;
    destination.set_permissions(input.metadata()?.permissions())
        .with_context(|| format!("set permissions on {}", to.display()))?;
    Ok(())
}

fn normalize_caption_items(items: &[Value]) -> Vec<Value> {
    let mut used: BTreeSet<String> = items.iter().filter_map(|item| item.get("id")?.as_str().map(str::to_string)).collect();
    let mut normalized = Vec::new();
    for item in items {
        let segments: Vec<_> = item.get("captionSegments").and_then(Value::as_array).into_iter().flatten()
            .filter(|segment| str_of(segment, "text").is_ok() && secs(segment, "startTime").is_ok() && secs(segment, "endTime").is_ok())
            .collect();
        if item.get("type").and_then(Value::as_str) != Some("caption") || segments.is_empty() {
            normalized.push(item.clone());
            continue;
        }
        let id = item.get("id").and_then(Value::as_str).unwrap_or("caption");
        for (index, segment) in segments.into_iter().enumerate() {
            let mut next = item.clone();
            if index > 0 {
                let mut suffix = index + 1;
                let next_id = loop {
                    let candidate = format!("{id}~segment-{suffix}");
                    if used.insert(candidate.clone()) { break candidate; }
                    suffix += 1;
                };
                next["id"] = Value::String(next_id);
            }
            next["startTime"] = segment["startTime"].clone();
            next["endTime"] = segment["endTime"].clone();
            next["trimStart"] = Value::from(0);
            next["trimEnd"] = Value::from(segment["endTime"].as_f64().unwrap() - segment["startTime"].as_f64().unwrap());
            next["captionText"] = segment["text"].clone();
            let object = next.as_object_mut().unwrap();
            object.remove("captionSegments");
            object.remove("captionWordTimings");
            if let Some(words) = segment.get("wordTimings") { object.insert("captionWordTimings".into(), words.clone()); }
            normalized.push(next);
        }
    }
    normalized
}

fn req<'a>(v: &'a Value, key: &str) -> Result<&'a Value> {
    v.get(key).with_context(|| format!("missing {key}"))
}

fn str_of<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    req(v, key)?.as_str().with_context(|| format!("{key} is not a string"))
}

fn array_of<'a>(v: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    req(v, key)?.as_array().with_context(|| format!("{key} is not an array"))
}

fn i64_of(v: &Value, key: &str) -> Result<i64> {
    req(v, key)?.as_i64().with_context(|| format!("{key} is not an integer"))
}

fn dim(v: &Value, key: &str) -> Result<u32> {
    let n = req(v, key)?.as_u64().with_context(|| format!("{key} is not an unsigned integer"))?;
    u32::try_from(n).with_context(|| format!("{key} is out of range"))
}

fn secs(v: &Value, key: &str) -> Result<Time> {
    let s = req(v, key)?.as_f64().with_context(|| format!("{key} is not a number"))?;
    import_time(s).with_context(|| format!("{key} is out of range"))
}

fn import_time(secs: f64) -> Result<Time> {
    let millis = (secs * 1000.0).round();
    let limit = i64::MAX / (crate::time::FLICKS_PER_SEC / 1000);
    if !millis.is_finite() || millis < -(limit as f64) || millis > limit as f64 {
        bail!("time cannot be represented in flicks");
    }
    Ok(Time::from_secs_ms(secs))
}

fn f32_or(v: &Value, key: &str, default: f32) -> f32 {
    v.get(key).and_then(Value::as_f64).map_or(default, |n| n as f32)
}

fn bool_or(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn canvas_size(aspect: &str) -> Result<(u32, u32)> {
    Ok(match aspect {
        "16:9" => (1920, 1080),
        "9:16" => (1080, 1920),
        "1:1" => (1080, 1080),
        "4:5" => (1080, 1350),
        "4:3" => (1440, 1080),
        "3:4" => (1080, 1440),
        other => bail!("unsupported aspectRatio {other}"),
    })
}

fn pick_fps(max_rate: Option<f64>) -> u32 {
    match max_rate {
        None => 30,
        // Rates such as 29.999 are NTSC 30 rounded down, so they count as 30.
        Some(rate) => [24u32, 30, 60].into_iter().find(|&fps| f64::from(fps) >= rate - 0.1).unwrap_or(60),
    }
}

fn media_path(bundle: &Path, id: &str, data: &Value, top: Option<&Value>, duplicate: bool) -> Result<PathBuf> {
    let file_path = data.get("filePath").filter(|v| !v.is_null());
    anyhow::ensure!(!duplicate, "media {id}: ambiguous nativePath (duplicate bundle media records)");
    if file_path.is_none() {
        let entry = top.with_context(|| format!("media {id}: no filePath or nativePath manifest record"))?;
        let raw = str_of(entry, "nativePath").with_context(|| format!("media {id}: no filePath or usable nativePath"))?;
        let path = Path::new(raw);
        anyhow::ensure!(!raw.is_empty(), "media {id}: nativePath is empty");
        let owned = entry.get("ownedByBundle").map(|v| {
            v.as_bool().with_context(|| format!("media {id}: ownedByBundle must be a boolean"))
        }).transpose()?.unwrap_or(false);
        let local = if owned {
            let name = path.file_name().with_context(|| format!("media {id}: nativePath has no file name"))?;
            let parent = path.parent().unwrap_or(Path::new(""));
            let current_media = bundle.canonicalize()?.join("media");
            let in_current_bundle = path.is_absolute()
                && parent.canonicalize().ok().as_ref() == Some(&current_media);
            // Absolute owned paths may refer to the original package. Accept an exact
            // same-name copy, or the library proof's deliberate package-extension staging
            // rename when the package stem is unchanged.
            let source_package = parent.parent().and_then(Path::file_name);
            let current_package = bundle.file_name();
            let same_package_name = source_package.zip(current_package).is_some_and(|(source, current)| {
                let source_path = Path::new(source);
                let current_path = Path::new(current);
                source == current || (
                    source_path.file_stem() == current_path.file_stem()
                        && source_path.extension() == Some(std::ffi::OsStr::new(crate::format_ids::BUNDLE_EXT.trim_start_matches('.')))
                        && current_path.extension() == Some(std::ffi::OsStr::new("bundle"))
                )
            });
            let in_named_bundle = path.is_absolute()
                && same_package_name
                && source_package.is_some_and(|name| parent.ends_with(Path::new(name).join("media")));
            anyhow::ensure!(
                (parent == Path::new("media") || in_current_bundle || in_named_bundle)
                    && !path.components().any(|c| matches!(c, std::path::Component::ParentDir)),
                "media {id}: invalid bundled nativePath {raw:?}; expected media/<file> or an absolute path in a same-name bundle's media directory"
            );
            bundle.join("media").join(name)
        } else {
            bundle.join(path)
        };
        anyhow::ensure!(local.is_file(), "media {id}: nativePath {raw:?} did not resolve to a file at {}", local.display());
        if owned {
            let canonical = local.canonicalize().with_context(|| format!("media {id}: resolve nativePath {}", local.display()))?;
            let expected = bundle.canonicalize()?.join("media").join(local.file_name().unwrap());
            anyhow::ensure!(canonical == expected, "media {id}: nativePath does not name a regular file in the bundle media directory: {}", local.display());
        }
        return Ok(local);
    }
    match top {
        Some(entry) if bool_or(entry, "ownedByBundle", false) => {
            let name = Path::new(str_of(data, "filePath")?)
                .file_name()
                .with_context(|| format!("media {id}: filePath has no file name"))?;
            Ok(bundle.join("media").join(name))
        }
        Some(entry) => Ok(PathBuf::from(str_of(entry, "nativePath")?)),
        None => Ok(PathBuf::from(str_of(data, "filePath")?)),
    }
}

fn code_assets(code: &Value) -> Result<BTreeMap<String, AssetRef>> {
    let mut out = BTreeMap::new();
    if let Some(assets) = code.get("assets").and_then(Value::as_object) {
        for (name, value) in assets {
            let asset = match value {
                Value::String(s) => AssetRef::from(s.as_str()),
                Value::Object(o) => {
                    let id = match o.get("src") {
                        Some(_) => str_of(value, "src")?,
                        None => str_of(value, "mediaItemId")?,
                    };
                    let offset = o.get("in").map_or(Ok(0.0), |v| v.as_f64().with_context(|| format!("asset {name}: in is not a number")))?;
                    AssetRef::new(id, offset, bool_or(value, "loop", false)).with_matte(bool_or(value, "matte", false))
                }
                _ => bail!("asset {name} is neither a string nor an object"),
            };
            out.insert(name.clone(), asset);
        }
    }
    Ok(out)
}

fn track_of(t: &Value) -> Result<Track> {
    let id = str_of(t, "id")?;
    let name = str_of(t, "name")?;
    let kind = match str_of(t, "type")? {
        "video" => TrackKind::Video,
        "layout" => TrackKind::Layout,
        "audio" => TrackKind::Audio,
        "caption" => TrackKind::Caption,
        "adjustment" => TrackKind::Adjustment,
        other => bail!("track {id}: unknown type {other}"),
    };
    const TRACK_KEYS: &[&str] = &["id", "name", "type", "order", "visible", "muted", "locked", "solo"];
    let unsupported = t
        .as_object()
        .into_iter()
        .flat_map(|fields| fields.iter())
        .filter(|(key, _)| !TRACK_KEYS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Ok(Track {
        unsupported,
        id: id.to_string(),
        name: name.to_string(),
        kind,
        visible: bool_or(t, "visible", true),
        muted: bool_or(t, "muted", false),
        locked: bool_or(t, "locked", false),
        solo: bool_or(t, "solo", false),
        items: Vec::new(),
    })
}

fn item_of(raw: &Value, bundle: &Path) -> Result<(String, Item)> {
    let id = str_of(raw, "id")?.to_string();
    let track_id = str_of(raw, "trackId")?.to_string();
    let kind = str_of(raw, "type")?;
    let layout = if kind == "adjustment" {
        crate::layout::decode(raw.as_object().context("adjustment must be an object")?)
            .with_context(|| format!("item {id}"))?
    } else {
        None
    };
    let time = |key: &str| {
        if layout.is_some() {
            let t = req(raw, key)?.as_f64().with_context(|| format!("item {id}: {key} must be a number"))?;
            Time::try_from_secs(t).with_context(|| format!("item {id}: {key} is out of range"))
        } else {
            secs(raw, key)
        }
    };
    let start = time("startTime")?;
    let end = time("endTime")?;
    let name = raw.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let mut unsupported = BTreeMap::new();
    let (content, known, has_look) = match kind {
        "video" => (video_content(raw, &mut unsupported, bundle)?, VIDEO_KEYS, true),
        "image" => (image_content(raw, &mut unsupported, bundle)?, IMAGE_KEYS, true),
        "code" => (code_content(raw, &mut unsupported, bundle)?, CODE_KEYS, true),
        "audio" => (audio_content(raw)?, AUDIO_KEYS, false),
        "caption" => (caption_content(raw, start)?, CAPTION_KEYS, false),
        "text" => (text_content(raw, &mut unsupported, bundle)?, TEXT_KEYS, true),
        "adjustment" => match layout {
                Some((content, keys)) => (content, keys, false),
                None => (adjustment_content(raw, &mut unsupported, bundle)?, ADJUSTMENT_KEYS, false),
            },
        "shader" => (shader_content(raw, &mut unsupported, bundle), &["shaderComposition"][..], false),
        other => bail!("item {id}: unknown type {other}"),
    };
    if let Some(obj) = raw.as_object() {
        for (key, value) in obj {
            let k = key.as_str();
            let auto_reframe = matches!(kind, "video" | "image")
                && raw.get("autoReframe").is_some_and(Value::is_boolean)
                && matches!(k, "autoReframe" | "autoReframeFallback" | "autoReframeSegmentationStatus");
            let known_here = auto_reframe || known.contains(&k) || COMMON_KEYS.contains(&k) || (has_look && LOOK_KEYS.contains(&k));
            if IGNORED_KEYS.contains(&k) || known_here || unsupported.contains_key(k) {
                continue;
            }
            unsupported.insert(key.clone(), value.clone());
        }
    }
    let hidden = bool_or(raw, "hidden", false) || bool_or(raw, "pending", false);
    let z_index = raw.get("zIndex").and_then(Value::as_f64).unwrap_or(0.0);
    Ok((track_id, Item { id, name, start, end, content, hidden, z_index, unsupported }))
}

fn speed_of(raw: &Value) -> Speed {
    let rate = raw.get("playbackSpeed").and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(1.0);
    Speed {
        rate,
        reverse: raw.get("playbackDirection").and_then(Value::as_str) == Some("reverse"),
        source_end: raw.get("trimEnd").and_then(Value::as_f64).and_then(|t| import_time(t).ok()),
        ..Speed::default()
    }
}

fn video_content(raw: &Value, unsupported: &mut BTreeMap<String, Value>, bundle: &Path) -> Result<Content> {
    let audio = if bool_or(raw, "muted", false) { None } else { Some(gain(raw, volume_of(raw))?) };
    Ok(Content::Video {
        audio_source: None,
        media: str_of(raw, "mediaItemId")?.to_string(),
        src_in: secs(raw, "trimStart")?,
        audio,
        look: look(raw, unsupported, true, bundle),
        speed: speed_of(raw),
    })
}

fn image_content(raw: &Value, unsupported: &mut BTreeMap<String, Value>, bundle: &Path) -> Result<Content> {
    Ok(Content::Image {
        media: str_of(raw, "mediaItemId")?.to_string(),
        look: look(raw, unsupported, true, bundle),
    })
}

fn code_content(raw: &Value, unsupported: &mut BTreeMap<String, Value>, bundle: &Path) -> Result<Content> {
    Ok(Content::Code {
        media: str_of(raw, "mediaItemId")?.to_string(),
        src_in: secs(raw, "trimStart")?,
        look: look(raw, unsupported, true, bundle),
    })
}

fn audio_content(raw: &Value) -> Result<Content> {
    Ok(Content::Audio {
        media: str_of(raw, "mediaItemId")?.to_string(),
        src_in: secs(raw, "trimStart")?,
        gain: Gain {
            muted: raw["muted"].as_bool(),
            ..gain(raw, volume_of(raw))?
        },
        speed: speed_of(raw),
    })
}

fn text_content(raw: &Value, unsupported: &mut BTreeMap<String, Value>, bundle: &Path) -> Result<Content> {
    let num = |k: &str, d: f32| raw.get(k).and_then(Value::as_f64).map_or(d, |v| v as f32);
    let text_of = |k: &str| raw.get(k).and_then(Value::as_str).map(str::to_string);
    let weight = match raw.get("fontWeight") {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(400.0) as u16,
        Some(Value::String(s)) => match s.as_str() {
            "bold" => 700,
            "normal" => 400,
            other => other.parse().unwrap_or(400),
        },
        _ => 400,
    };
    let animation = |key| {
        let a = raw.get(key)?.as_object()?;
        let number = |name| a.get(name).and_then(Value::as_f64).map(|n| n as f32);
        Some(TextAnimation {
            preset: a.get("preset")?.as_str()?.to_owned(),
            time: number("time").unwrap_or_default(),
            delay: number("delay").unwrap_or_default(),
            duration: number("duration"),
            extras: a.iter().filter(|(key, _)| !matches!(key.as_str(), "preset" | "time" | "delay" | "duration"))
                .map(|(key, value)| (key.clone(), value.clone())).collect(),
        })
    };
    let defaults = TextStyle::default();
    let style = TextStyle {
        font_family: text_of("fontFamily").map(reference_family).unwrap_or(defaults.font_family),
        font_size: num("fontSize", defaults.font_size),
        font_weight: weight,
        italic: text_of("fontStyle").as_deref() == Some("italic"),
        decoration: match text_of("textDecoration").as_deref() {
            Some("underline") => TextDecoration::Underline,
            Some("line-through") => TextDecoration::LineThrough,
            _ => TextDecoration::None,
        },
        color: text_of("color").unwrap_or(defaults.color),
        align: match raw.get("textAlign").and_then(Value::as_str) {
            Some("left") => TextAlign::Left,
            Some("justify") => TextAlign::Justify,
            Some("right") => TextAlign::Right,
            _ => TextAlign::Center,
        },
        line_height: num("lineHeight", defaults.line_height),
        letter_spacing: num("letterSpacing", 0.0),
        stroke_width: num("strokeWidth", 0.0),
        stroke_color: text_of("strokeColor"),
        shadow_color: text_of("shadowColor"),
        shadow_blur: num("shadowBlur", 0.0),
        shadow_x: num("shadowOffsetX", 0.0),
        shadow_y: num("shadowOffsetY", 0.0),
        background_color: text_of("backgroundColor"),
        background_opacity: num("backgroundOpacity", 1.0),
        background_padding: raw.get("backgroundPadding").and_then(Value::as_f64).map(|v| v as f32),
        paragraph_width: raw.get("textLayout").filter(|layout| layout.get("mode").and_then(Value::as_str) == Some("paragraph")).and_then(|layout| layout.get("width")).and_then(Value::as_f64).map(|v| v as f32),
        border_color: text_of("borderColor"),
        border_width: num("borderWidth", 0.0),
        animation: animation("textAnimation"),
        animation_out: animation("textAnimationOut").map(Box::new),
        source_caption_composition: raw.get("captionComposition").filter(|v| !v.is_null()).cloned().map(Box::new),
    };
    Ok(Content::Text { text: str_of(raw, "textContent").unwrap_or("").to_string(), style, look: look(raw, unsupported, true, bundle) })
}

fn adjustment_content(raw: &Value, unsupported: &mut BTreeMap<String, Value>, bundle: &Path) -> Result<Content> {
    let effects = match raw.get("adjustmentKind").and_then(Value::as_str) {
        None | Some("lut") => Vec::new(),
        Some("effect") => {
            let effects = raw.get("effects").and_then(Value::as_array).cloned().unwrap_or_default();
            if effects.is_empty() {
                unsupported.insert("adjustmentKind".into(), Value::String("effect".into()));
            }
            effects
        }
        Some(other) => {
            unsupported.insert("adjustmentKind".into(), Value::String(other.to_string()));
            Vec::new()
        }
    };
    let mut work = color_work(raw, unsupported, bundle);
    if let Some(id) = raw.get("lutPresetId").and_then(Value::as_str).filter(|id| crate::color::is_known_preset(id)) {
        let intensity = raw.get("lutIntensity").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        work.preset = Some((id.to_string(), intensity));
    }
    Ok(Content::Adjustment { grade: Box::new(work), effects })
}

/// A shader item: inline `source`, or a `template` .glsl resolved through the shaders.json beside it.
fn shader_content(raw: &Value, unsupported: &mut BTreeMap<String, Value>, bundle: &Path) -> Content {
    use crate::model::{ShaderControl, ShaderItem, ShaderRegion};
    // A shader that cannot be read still lives on its video track; `unsupported` makes export refuse it.
    let empty = || Content::Shader(Box::new(ShaderItem { source: String::new(), params: BTreeMap::new(), amount: 1.0, fade_in: 0.0, fade_out: 0.0, region: ShaderRegion::All, param_keys: Default::default(), layer: None }));
    let Some(comp) = raw.get("shaderComposition").filter(|c| c.is_object()) else {
        unsupported.insert("shaderComposition".into(), Value::Null);
        return empty();
    };
    let to_params = |v: Option<&Value>| -> BTreeMap<String, Vec<f32>> {
        v.and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| {
                        let number = |x: &Value| x.as_f64().map(|f| f as f32).filter(|f| f.is_finite());
                        let vals = match v {
                            Value::Number(_) => vec![number(v)?],
                            Value::Array(a) => a.iter().map(number).collect::<Option<Vec<_>>>()?,
                            _ => return None,
                        };
                        Some((k.clone(), vals))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let (source, defaults) = if let Some(src) = comp.get("source").and_then(Value::as_str) {
        (src.to_string(), None)
    } else if let Some(template) = comp.get("template").and_then(Value::as_str) {
        let file = bundle.join(template);
        let defaults = file
            .parent()
            .and_then(|dir| std::fs::read_to_string(dir.join("shaders.json")).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|j| {
                let base = file.file_name()?.to_str()?.to_string();
                let stem = file.file_stem()?.to_str()?.to_string();
                let obj = j.as_object()?;
                obj.values().find(|e| e.get("file").and_then(Value::as_str) == Some(base.as_str())).or_else(|| obj.get(&stem)).cloned()
            });
        match std::fs::read_to_string(&file) {
            Ok(src) => (src, defaults),
            Err(_) => {
                unsupported.insert("shaderComposition".into(), comp.clone());
                return empty();
            }
        }
    } else {
        unsupported.insert("shaderComposition".into(), comp.clone());
        return empty();
    };
    let (glsl, mut controls) = ShaderItem::split_source(&source);
    let mut params = to_params(defaults.as_ref().and_then(|d| d.get("params")));
    params.extend(to_params(comp.get("params")));
    // Store the same inert projection that TSX uses. An imported bundle's
    // relative file path need not exist in the new Plastic project.
    let mut reset = serde_json::Map::new();
    for fields in [defaults.as_ref(), Some(comp)].into_iter().flatten()
        .filter_map(|d| d.get("defaults").and_then(Value::as_object))
    {
        reset.extend(fields.clone());
    }
    reset.retain(|name, value| {
        let Some(current) = params.get(name) else { return false };
        let parts = value.as_array().map_or(std::slice::from_ref(value), Vec::as_slice);
        (1..=4).contains(&parts.len()) && parts.len() == current.len()
            && parts.iter().all(|v| v.as_f64().is_some_and(|n| (n as f32).is_finite()))
    });
    if !reset.is_empty() {
        unsupported.insert("shaderComposition".into(), serde_json::json!({"defaults": reset}));
    }
    for fields in [defaults.as_ref(), Some(comp)].into_iter().flatten()
        .filter_map(|d| d.get("controls").and_then(Value::as_object))
    {
        controls.extend(fields.iter().filter_map(|(name, fields)| {
            Some((name.clone(), serde_json::from_value::<ShaderControl>(fields.clone()).ok()?))
        }));
    }
    controls.retain(|name, control| params.contains_key(name)
        && control.step.is_none_or(|s| s > 0.)
        && !matches!((control.min, control.max), (Some(min), Some(max)) if min > max));
    let num = |k: &str, d: f32| comp.get(k).and_then(Value::as_f64).map_or(d, |v| v as f32);
    Content::Shader(Box::new(ShaderItem {
        source: glsl.to_owned(),
        params,
        amount: num("amount", 1.0),
        fade_in: num("fadeIn", 0.0),
        fade_out: num("fadeOut", 0.0),
        region: match comp.get("region").and_then(Value::as_str) {
            Some("subject") => ShaderRegion::Subject,
            Some("background") => ShaderRegion::Background,
            _ => ShaderRegion::All,
        },
        param_keys: Default::default(), layer: None,
    }.with_controls(controls)))
}

fn caption_content(raw: &Value, start: Time) -> Result<Content> {
    let segments = raw
        .get("captionSegments")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let caption_text = raw.get("captionText").and_then(Value::as_str).filter(|text| !text.is_empty());

    let text = match caption_text {
        Some(text) => text.to_string(),
        None => segments
            .iter()
            .filter_map(|segment| segment.get("text")?.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    };

    let mut words = Vec::new();
    for segment in segments.iter().filter(|_| caption_text.is_none()) {
        for timing in segment.get("wordTimings").and_then(Value::as_array).into_iter().flatten() {
            if let (Ok(text), Ok(ws), Ok(we)) = (str_of(timing, "word"), secs(timing, "start"), secs(timing, "end")) {
                words.push(Word { text: text.to_string(), start: ws - start, end: we - start });
            }
        }
    }
    if caption_text.is_some() && let Some(timings) = raw.get("captionWordTimings").and_then(Value::as_array) {
        words.clear();
        for timing in timings {
            if let (Ok(text), Ok(ws), Ok(we)) = (str_of(timing, "word"), secs(timing, "start"), secs(timing, "end")) {
                words.push(Word { text: text.to_string(), start: ws - start, end: we - start });
            }
        }
    }

    let position = match raw.get("captionPosition").and_then(Value::as_str) {
        Some("top") => Some(CaptionPosition::Top),
        Some("center") => Some(CaptionPosition::Center),
        Some("bottom") => Some(CaptionPosition::Bottom),
        Some(other) => bail!("unknown captionPosition {other}"),
        None => None,
    };
    let num = |k: &str| raw.get(k).and_then(Value::as_f64).map(|v| v as f32);
    let text_of = |k: &str| raw.get(k).and_then(Value::as_str).map(str::to_string);
    let overrides = crate::model::CaptionOverrides {
        source_segment_ids: None,
        blend: raw.get("blendMode").and_then(|value| serde_json::from_value(value.clone()).ok()),
        crop: raw.get("crop").map(crop_edges),
        font_size: num("captionFontSize"),
        font_family: text_of("captionFontFamily").map(reference_family),
        font_weight: raw.get("captionFontWeight").and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok())).map(|w| w as u16),
        italic: text_of("captionFontStyle").map(|s| s == "italic"),
        text_color: text_of("captionTextColor"),
        text_decoration: text_of("captionTextDecoration"),
        background_color: text_of("captionBackgroundColor"),
        background_opacity: num("captionBackgroundOpacity"),
        shadow_color: text_of("captionShadowColor"),
        shadow_blur: num("captionShadowBlur"),
        shadow_x: num("captionShadowOffsetX"),
        shadow_y: num("captionShadowOffsetY"),
        line_height: num("captionLineHeight"),
        offset_y: num("captionOffsetY"),
    };
    // the reference editor falls back to butter-serif when the preset is missing; an empty highlight means "the preset's".
    let style = CaptionStyle {
        preset: raw.get("captionPresetId").and_then(Value::as_str).unwrap_or("butter-serif").to_string(),
        position,
        transform: raw.get("transform").map(|t| Transform {
            x: f32_or(t, "x", 0.0), y: f32_or(t, "y", 0.0), scale: f32_or(t, "scale", 1.0),
            rotation: f32_or(t, "rotation", 0.0), flip_x: bool_or(t, "flipX", false),
        }),
        opacity: f32_or(raw, "opacity", 1.0),
        segments: if caption_text.is_some() { Vec::new() } else {
            segments.iter().filter_map(|segment| {
                let begin = secs(segment, "startTime").ok()? - start;
                let end = secs(segment, "endTime").ok()? - start;
                let words = segment.get("wordTimings").and_then(Value::as_array).into_iter().flatten().filter_map(|timing| {
                    Some(Word { text: str_of(timing, "word").ok()?.to_string(), start: secs(timing, "start").ok()? - start, end: secs(timing, "end").ok()? - start })
                }).collect();
                Some(crate::model::CaptionSegment { text: str_of(segment, "text").ok()?.to_string(), start: begin, end, words })
            }).collect()
        },
        highlight: raw.get("captionHighlightColor").and_then(Value::as_str).unwrap_or("").to_string(),
        overrides,
    };
    Ok(Content::Caption { text, style, words })
}

fn volume_of(raw: &Value) -> u16 {
    raw.get("volume").and_then(Value::as_f64).unwrap_or(100.0) as u16
}

fn easing_of(v: Option<&Value>) -> Easing {
    match v.and_then(Value::as_str) {
        Some("linear") => Easing::Linear,
        Some("ease-in") => Easing::EaseIn,
        Some("ease-out") => Easing::EaseOut,
        _ => Easing::EaseInOut,
    }
}

fn gain(raw: &Value, volume: u16) -> Result<Gain> {
    Ok(Gain {
        volume,
        muted: None,
        fade_in: fade(raw, "audioFadeIn")?,
        fade_out: fade(raw, "audioFadeOut")?,
        fade_in_easing: easing_of(raw.get("audioFadeIn").and_then(|f| f.get("easing"))),
        fade_out_easing: easing_of(raw.get("audioFadeOut").and_then(|f| f.get("easing"))),
        fx: Default::default(),
    })
}

fn fade(raw: &Value, key: &str) -> Result<Option<Time>> {
    match raw.get(key).and_then(|f| f.get("duration")).filter(|d| !d.is_null()) {
        None => Ok(None),
        Some(d) => {
            let s = d.as_f64().with_context(|| format!("{key}.duration is not a number"))?;
            Ok(Some(import_time(s).with_context(|| format!("{key}.duration is out of range"))?))
        }
    }
}

fn crop_edges(c: &Value) -> Crop {
    Crop {
        top: f32_or(c, "top", 0.0),
        right: f32_or(c, "right", 0.0),
        bottom: f32_or(c, "bottom", 0.0),
        left: f32_or(c, "left", 0.0),
    }
}

fn look(raw: &Value, unsupported: &mut BTreeMap<String, Value>, with_grade: bool, bundle: &Path) -> Look {
    let transform = raw.get("transform").map_or_else(Transform::default, |t| Transform {
        x: f32_or(t, "x", 0.0),
        y: f32_or(t, "y", 0.0),
        scale: f32_or(t, "scale", 1.0),
        rotation: f32_or(t, "rotation", 0.0),
        flip_x: bool_or(t, "flipX", false),
    });
    let crop = raw.get("crop").map_or_else(Crop::default, crop_edges);
    let grade = if with_grade { grade(raw, unsupported) } else { None };
    let mut color = if with_grade { color_work(raw, unsupported, bundle) } else { ColorWork::default() };
    color.wheels = None;
    let keyframes = raw
        .get("keyframeTracks")
        .and_then(Value::as_array)
        .map(|tracks| {
            tracks
                .iter()
                .filter_map(|t| {
                    let property = match t.get("property")?.as_str()? {
                        "x" => KeyProp::X,
                        "y" => KeyProp::Y,
                        "scale" => KeyProp::Scale,
                        "rotation" => KeyProp::Rotation,
                        "opacity" => KeyProp::Opacity,
                        "gaussianBlur" => KeyProp::GaussianBlur,
                        "borderRadius" => KeyProp::BorderRadius,
                        _ => return None,
                    };
                    let keyframes = t
                        .get("keyframes")?
                        .as_array()?
                        .iter()
                        .filter_map(|k| Some(Keyframe { time: import_time(k.get("time")?.as_f64()?).ok()?, value: k.get("value")?.as_f64()? as f32, ease: None }))
                        .collect();
                    Some(KeyframeTrack { property, keyframes, ease_in_out: t.get("easing").and_then(Value::as_str) == Some("ease-in-out"), repeat: None })
                })
                .collect()
        })
        .unwrap_or_default();
    let transition = |key: &str| {
        let t = raw.get(key).filter(|v| !v.is_null())?;
        // the reference editor renders transitions by presetId; a bare `type` draws nothing there either.
        let preset = t.get("presetId").and_then(Value::as_str)?.to_string();
        Some(Transition {
            preset,
            duration: t.get("duration").and_then(Value::as_f64).and_then(|d| import_time(d).ok()),
            direction: t.get("direction").and_then(Value::as_str).map(str::to_string),
            easing: t.get("easing").map(|e| easing_of(Some(e))),
        })
    };
    let blend = match raw.get("blendMode").and_then(Value::as_str) {
        Some("multiply") => BlendMode::Multiply,
        Some("screen") => BlendMode::Screen,
        Some("overlay") => BlendMode::Overlay,
        Some("darken") => BlendMode::Darken,
        Some("lighten") => BlendMode::Lighten,
        Some("color-dodge") => BlendMode::ColorDodge,
        Some("color-burn") => BlendMode::ColorBurn,
        _ => BlendMode::Normal,
    };
    let matte = |key: &str| raw.get(key).filter(|v| !v.is_null()).cloned();
    let background_removal = match raw.get("type").and_then(Value::as_str) {
        Some("video" | "image") => matte("backgroundRemoval"),
        _ => None,
    };
    let subject_occlusion = (raw["type"] == "video").then(|| matte("subjectOcclusion")).flatten();
    let source_mattes = (background_removal.is_some() || subject_occlusion.is_some())
        .then(|| Box::new(crate::model::SourceMattes { background_removal, subject_occlusion }));
    Look {
        transform,
        stabilize: None,
        anchor: raw.get("transform").and_then(|t| t.get("anchor"))
            .and_then(|a| serde_json::from_value(a.clone()).ok()),
        auto_reframe: match raw.get("type").and_then(Value::as_str) {
            Some("video" | "image") => raw.get("autoReframe").and_then(Value::as_bool),
            _ => None,
        },
        crop,
        radius_px: f32_or(raw, "borderRadius", 0.0),
        opacity: f32_or(raw, "opacity", 1.0),
        grade,
        color,
        keyframes,
        blur: f32_or(raw, "gaussianBlur", 0.0).clamp(0.0, 50.0),
        blend,
        nits: None,
        transition_in: transition("transitionIn"),
        transition_out: transition("transitionOut"),
        matte: None,
        matte_binding: None,
        source_mattes,
        fx: Default::default(),
        extensions: Default::default(),
    }
}

/// Sliders (`colorGrading`) and the curves, LUT and wheels of `colorGrade`.
fn color_work(raw: &Value, unsupported: &mut BTreeMap<String, Value>, bundle: &Path) -> ColorWork {
    let sliders = raw.get("colorGrading").filter(|v| v.is_object()).and_then(|v| serde_json::from_value::<Sliders>(v.clone()).ok());
    let cg = raw.get("colorGrade").filter(|v| v.is_object());
    let curves = cg.and_then(|g| g.get("curves")).filter(|c| c.is_object()).map(|c| {
        let pts = |k: &str| -> Vec<[f32; 2]> {
            c.get(k).and_then(Value::as_array).map_or_else(Vec::new, |a| {
                a.iter().filter_map(|p| Some([p.get(0)?.as_f64()? as f32, p.get(1)?.as_f64()? as f32])).collect()
            })
        };
        Curves {
            master: pts("master"),
            red: pts("red"),
            green: pts("green"),
            blue: pts("blue"),
            hue_vs_sat: pts("hueVsSat"),
            hue_vs_hue: pts("hueVsHue"),
            hue_vs_lum: pts("hueVsLum"),
            lum_vs_sat: pts("lumVsSat"),
        }
    });
    let lut = cg.and_then(|g| g.get("lut")).filter(|l| l.is_object()).and_then(|l| {
        let intensity = l.get("intensity").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let stage = if l.get("stage").and_then(Value::as_str) == Some("input") { LutStage::Input } else { LutStage::Look };
        let source = if let Some(name) = l.get("preset").and_then(Value::as_str) {
            LutSource::Preset { name: name.to_string() }
        } else {
            let file = l.get("file").and_then(Value::as_str)?;
            match std::fs::read_to_string(bundle.join(file)).map_err(anyhow::Error::from).and_then(|t| crate::color::parse_cube(&t)) {
                Ok(parsed) => parsed.source,
                Err(_) => {
                    unsupported.insert("colorGrade.lut".into(), l.clone());
                    return None;
                }
            }
        };
        Some(Lut { source, intensity, stage })
    });
    ColorWork { sliders, wheels: cg.and_then(parse_grade), curves, lut, preset: None }
}

fn grade(raw: &Value, unsupported: &mut BTreeMap<String, Value>) -> Option<Grade> {
    let cg = raw.get("colorGrade").filter(|v| !v.is_null())?;
    let parsed = parse_grade(cg);
    if parsed.is_none() && cg.get("wheels").is_some() {
        unsupported.insert("colorGrade".to_string(), cg.clone());
    }
    parsed
}

fn parse_grade(cg: &Value) -> Option<Grade> {
    let obj = cg.as_object()?;
    // `match` is resolved by the reference editor into wheels/curves on apply, so the stored values already hold it.
    if obj.keys().any(|k| !["wheels", "saturation", "curves", "lut", "match"].contains(&k.as_str())) {
        return None;
    }
    let empty = Map::new();
    let wheels = match obj.get("wheels") {
        None => &empty,
        Some(w) => w.as_object()?,
    };
    if wheels.keys().any(|k| !WHEELS.contains(&k.as_str())) {
        return None;
    }

    let channel = |name: &str, key: &str| wheels.get(name).map_or(0.0, |w| f32_or(w, key, 0.0));
    let wheel = |name: &str| {
        let y = channel(name, "y");
        Rgb::new(y + channel(name, "r"), y + channel(name, "g"), y + channel(name, "b"))
    };
    Some(Grade {
        offset: wheel("offset"),
        lift: wheel("lift"),
        gamma: wheel("gamma"),
        gain: wheel("gain"),
        saturation: f32_or(cg, "saturation", 1.0),
    })
}

/// The reference editor renders Helvetica and Helvetica Neue as Inter, so an import keeps that look.
fn reference_family(family: String) -> String {
    let first = family.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).trim().to_ascii_lowercase();
    if matches!(first.as_str(), "helvetica" | "helvetica neue") { "Inter".into() } else { family }
}

#[cfg(test)]
mod tests {
    #[test]
    fn imported_helvetica_keeps_the_reference_inter_look() {
        assert_eq!(super::reference_family("Helvetica Neue".into()), "Inter");
        assert_eq!(super::reference_family("'helvetica', Arial".into()), "Inter");
        assert_eq!(super::reference_family("Arial".into()), "Arial");
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn imports_caption_compositor_fields_without_blocking_export() {
        let raw = json!({
            "id": "title", "trackId": "captions", "type": "caption",
            "startTime": 0, "endTime": 2, "captionText": "Red Sky",
            "blendMode": "multiply", "crop": { "top": 25, "left": 40 }
        });
        let (_, item) = item_of(&raw, Path::new(".")).unwrap();
        assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
        let Content::Caption { style, .. } = item.content else { panic!("expected caption") };
        assert_eq!(style.overrides.blend, Some(BlendMode::Multiply));
        assert_eq!(style.overrides.crop, Some(Crop { top: 25., left: 40., ..Default::default() }));
    }

    #[test]
    fn imported_caption_helvetica_maps_to_inter() {
        for (input, expected) in [
            ("Helvetica Neue", "Inter"),
            ("helvetica", "Inter"),
            ("Arial", "Arial"),
        ] {
            let raw = json!({
                "id": "caption", "trackId": "captions", "type": "caption",
                "startTime": 0, "endTime": 2, "captionText": "Hello",
                "captionFontFamily": input
            });
            let (_, item) = item_of(&raw, Path::new(".")).unwrap();
            assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
            let Content::Caption { style, .. } = item.content else { panic!("expected caption") };
            assert_eq!(style.overrides.font_family, Some(expected.to_string()), "{input}");
        }
    }

    fn temp_bundle(project: &Value) -> PathBuf {
        static NEXT_BUNDLE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let bundle = loop {
            let n = NEXT_BUNDLE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("plastic-bundle-{}-{n}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create {}: {e}", path.display()),
            }
        };
        std::fs::write(bundle.join("project.json"), project.to_string()).unwrap();
        bundle
    }

    fn minimal_project() -> Value {
        json!({
            "format": crate::format_ids::BUNDLE_FORMAT, "version": 1, "media": [],
            "project": {"id": "p", "name": "P", "aspectRatio": "16:9", "media": [],
                "tracks": [{"id": "t", "name": "Caption", "type": "caption", "order": 0}],
                "timelineItems": [{"id": "i", "trackId": "t", "type": "caption", "startTime": 0, "endTime": 1, "captionText": "Displayed"}]}
        })
    }

    fn camera_screen_fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/layout.bundle/project.json")).unwrap()
    }

    #[test]
    fn recipe_copy_preserves_occupied_entries() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) { std::fs::remove_dir_all(&self.0).unwrap(); }
        }
        let scratch = Scratch(temp_bundle(&minimal_project()));
        let source = scratch.0.join("source.md");
        let occupied = scratch.0.join("occupied.md");
        let alias = scratch.0.join("alias.md");
        std::fs::write(&source, b"new recipe").unwrap();
        std::fs::write(&occupied, b"existing recipe").unwrap();
        std::os::unix::fs::symlink(&occupied, &alias).unwrap();
        for path in [&occupied, &alias] {
            let error = copy_recipe_file(&source, path).unwrap_err();
            assert_eq!(error.downcast_ref::<std::io::Error>().unwrap().kind(), std::io::ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(&occupied).unwrap(), b"existing recipe");
        }
        assert_eq!(std::fs::read_link(&alias).unwrap(), occupied);
    }

    #[test]
    fn import_accepts_bundles_saved_empty_timeline() {
        let mut input = minimal_project();
        let p = input["project"].as_object_mut().unwrap();
        p.remove("tracks");
        p.remove("timelineItems");
        let bundle = temp_bundle(&input);
        let report = import_bundle(&bundle).unwrap();
        assert_eq!(report.project.duration(), Time::ZERO);
        assert!(report.project.tracks.is_empty());
        input["project"]["timelineItems"] = json!([]);
        std::fs::write(bundle.join("project.json"), input.to_string()).unwrap();
        assert_eq!(import_bundle(&bundle).unwrap_err().to_string(), "missing tracks");
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn import_retains_unknown_track_attributes_as_inert_metadata() {
        let mut input = minimal_project();
        input["project"]["tracks"][0]["futureTrackOption"] = json!({"mode": "future", "values": [1, 2]});
        input["project"]["tracks"][0]["kind"] = json!("future-track-kind");
        input["project"]["tracks"][0]["solo"] = json!(true);
        let bundle = temp_bundle(&input);
        let report = import_bundle(&bundle).unwrap();
        let track = &report.project.tracks[0];
        assert_eq!(track.unsupported["futureTrackOption"], json!({"mode": "future", "values": [1, 2]}));
        assert_eq!(track.unsupported["kind"], json!("future-track-kind"));
        assert!(track.solo);

        let reopened: Project = serde_json::from_value(serde_json::to_value(&report.project).unwrap()).unwrap();
        assert_eq!(reopened.tracks[0].unsupported, track.unsupported);
        let mut collision = reopened;
        collision.tracks[0].unsupported.insert("__proto__".into(), json!({"safe": true}));
        collision.tracks[0].unsupported.insert("id".into(), json!({"opaque": true}));
        collision.tracks[0].unsupported.insert("visible".into(), json!("future-visibility"));
        let source = crate::tsx::print(&collision, "fixture");
        assert!(source.contains("plastic:source-metadata:v1"));
        let round_trip = crate::tsx::apply(None, &collision, &source, &bundle, true).unwrap().project;
        assert_eq!(round_trip.tracks[0].kind, collision.tracks[0].kind);
        assert_eq!(round_trip.tracks[0].unsupported, collision.tracks[0].unsupported);
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn camera_screen_layout_imports_and_round_trips_through_source() {
        use crate::layout::{Binding, Preset, Zoom};
        let bundle = temp_bundle(&camera_screen_fixture());
        std::fs::create_dir(bundle.join("media")).unwrap();
        for file in ["camera.mp4", "screen.mp4"] {
            std::fs::write(bundle.join("media").join(file), b"fixture path").unwrap();
        }
        let report = import_bundle(&bundle).unwrap();
        let p = report.project;
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(p.media["camera"].path, bundle.join("media/camera.mp4"));
        assert_eq!(p.tracks[0].kind, TrackKind::Layout);
        let slots = vec![Binding { slot_index: 0, track_id: "display".into() }, Binding { slot_index: 1, track_id: "cam".into() }];
        assert_eq!(p.tracks[0].items[0].content, Content::LayoutSwitch { preset: Preset::SplitHorizontal, slots: slots.clone() });
        assert_eq!(p.tracks[0].items[1].content, Content::LayoutSwitch { preset: Preset::PipBottomRight, slots: slots.clone() });
        assert_eq!(p.tracks[0].items[2].content, Content::LayoutZoom { zoom: Zoom { scale: 1.4, center_x: 0.5, center_y: 0.5, ease_duration: 0.8 } });
        assert_eq!(p.tracks[0].items[2].start, Time::from_millis(4200));

        let text = crate::tsx::print(&p, "fixture");
        let round_trip = crate::tsx::apply(None, &p, text.as_str(), &bundle, true).unwrap();
        assert_eq!(round_trip.project, p);
        assert!(round_trip.ops.is_empty());
        let changes = text.replace("pip-bottom-right", "pip-top-left").replace("zoomScale={1.4}", "zoomScale={1.7}");
        let edited = crate::tsx::apply(None, &p, changes.as_str(), &bundle, true).unwrap();
        assert_eq!(edited.ops.len(), 2);
        assert_eq!(edited.project.tracks[0].items[1].content, Content::LayoutSwitch { preset: Preset::PipTopLeft, slots });
        let Content::LayoutZoom { zoom } = edited.project.tracks[0].items[2].content else { panic!("missing zoom") };
        assert_eq!((zoom.scale, zoom.center_x, zoom.ease_duration), (1.7, 0.5, 0.8));
        assert_eq!(&edited.project.tracks[1..], &p.tracks[1..]);

        // Reference output from the installed the reference editor compositor (see reference.mjs).
        // Float edges agree to 0.001 px before the compositor's integer clipping.
        let mut actual = Vec::new();
        for ms in [0, 2000, 4000, 4600] {
            let time = Time::from_millis(ms);
            let state = crate::layout::Frame::at(&p, time);
            for layer in crate::plan::plan_at(&p, time) {
                let slot = state.slot(layer.track_id).unwrap_or(crate::layout::Slot([0., 0., 1., 1.]));
                actual.push((layer.item.id.as_str(), crate::layout::clip_rect(slot, state.zoom, (640, 360))));
            }
            assert_eq!(state.dim, match ms { 2000 | 4000 => Some(0.88), _ => None });
        }
        let reference = [
            ("camera-shot", [0., 0., 640., 360.]),
            ("screen-shot", [0., 0., 320., 360.]), ("camera-shot", [320., 0., 640., 360.]),
            ("screen-shot", [0., 0., 640., 360.]), ("camera-shot", [416., 234., 608., 342.]),
            ("screen-shot", [-168., -94.5, 696., 391.5]), ("camera-shot", [393.6, 221.4, 652.8, 367.2]),
        ];
        assert_eq!(actual.len(), reference.len());
        for ((id, actual), (expected_id, expected)) in actual.iter().zip(reference) {
            assert_eq!(*id, expected_id);
            assert!(actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.001), "{actual:?} ≠ {expected:?}");
        }
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn bundle_native_path_requires_an_unambiguous_existing_file() {
        let mut input = camera_screen_fixture();
        let bundle = temp_bundle(&input);
        let error = import_bundle(&bundle).unwrap_err().to_string();
        assert!(error.contains("media camera: nativePath") && error.contains("did not resolve to a file"), "{error}");
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"bundled").unwrap();
        assert_eq!(import_bundle(&bundle).unwrap().project.media["camera"].path, bundle.join("media/camera.mp4"));
        input["media"][0]["nativePath"] = json!(bundle.join("media/camera.mp4"));
        std::fs::write(bundle.join("project.json"), input.to_string()).unwrap();
        assert_eq!(import_bundle(&bundle).unwrap().project.media["camera"].path, bundle.join("media/camera.mp4"));
        input["media"].as_array_mut().unwrap().push(json!({"mediaId":"camera", "nativePath":"media/other.mp4", "ownedByBundle":true}));
        std::fs::write(bundle.join("project.json"), input.to_string()).unwrap();
        assert!(import_bundle(&bundle).unwrap_err().to_string().contains("media camera: ambiguous nativePath"));
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn copy_resolves_owned_native_path_inside_the_copy() {
        let mut input = camera_screen_fixture();
        let scratch = temp_bundle(&input);
        let package = format!("Recording{}", crate::format_ids::BUNDLE_EXT);
        let original = scratch.join("original").join(&package);
        let copied = scratch.join("copied").join(&package);
        let staged = scratch.join("staged/Recording.bundle");
        let old = original.join("media/camera.mp4");
        let new = copied.join("media/camera.mp4");
        let staged_media = staged.join("media/camera.mp4");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::create_dir_all(staged_media.parent().unwrap()).unwrap();
        std::fs::write(&old, b"original").unwrap();
        std::fs::write(&new, b"copy").unwrap();
        std::fs::write(&staged_media, b"staged copy").unwrap();
        input["media"][0]["nativePath"] = json!(old);
        std::fs::write(copied.join("project.json"), input.to_string()).unwrap();
        let imported = import_bundle(&copied);
        std::fs::write(staged.join("project.json"), input.to_string()).unwrap();
        let staged_import = import_bundle(&staged);
        let unrelated = scratch.join("staged/Other.bundle");
        std::fs::create_dir_all(unrelated.join("media")).unwrap();
        std::fs::write(unrelated.join("media/camera.mp4"), b"unrelated copy").unwrap();
        std::fs::write(unrelated.join("project.json"), input.to_string()).unwrap();
        let unrelated_import = import_bundle(&unrelated);
        std::fs::remove_dir_all(&scratch).unwrap();
        assert_eq!(imported.unwrap().project.media["camera"].path, new);
        assert_eq!(staged_import.unwrap().project.media["camera"].path, staged_media);
        assert!(unrelated_import.unwrap_err().to_string().contains("invalid bundled nativePath"));
    }

    #[test]
    fn native_path_never_substitutes_a_same_named_file_or_uses_the_working_directory() {
        let mut input = camera_screen_fixture();
        let bundle = temp_bundle(&input);
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"wrong file").unwrap();
        let project_path = bundle.join("project.json");
        let import = |value: &Value| {
            std::fs::write(&project_path, value.to_string()).unwrap();
            import_bundle(&bundle)
        };
        input["media"][0]["nativePath"] = json!("other/camera.mp4");
        let unrelated_owned = import(&input);
        input["media"][0]["nativePath"] = json!("/old/Recording.bundle/media/camera.mp4");
        let stale_absolute = import(&input);
        input["media"][0] = json!({"mediaId":"camera", "nativePath":"linked/camera.mp4"});
        let missing_external = import(&input);
        std::fs::create_dir(bundle.join("linked")).unwrap();
        let linked = bundle.join("linked/camera.mp4");
        std::fs::write(&linked, b"linked file").unwrap();
        let found = import(&input);
        input["media"][0]["ownedByBundle"] = json!(true);
        input["media"][0]["nativePath"] = json!("media/camera.mp4");
        input["project"]["media"][1]["data"]["filePath"] = json!("media/camera.mp4");
        let duplicate_claim = import(&input);
        std::fs::remove_file(bundle.join("media/camera.mp4")).unwrap();
        std::os::unix::fs::symlink(&linked, bundle.join("media/camera.mp4")).unwrap();
        let aliased_owned = import(&input);
        std::fs::remove_dir_all(&bundle).unwrap();
        assert!(unrelated_owned.unwrap_err().to_string().contains("media camera: invalid bundled nativePath"));
        assert!(stale_absolute.unwrap_err().to_string().contains("media camera: invalid bundled nativePath"));
        assert!(missing_external.unwrap_err().to_string().contains("media camera: nativePath"));
        assert_eq!(found.unwrap().project.media["camera"].path, linked);
        assert!(duplicate_claim.unwrap_err().to_string().contains("ambiguous nativePath; media camera also claims"));
        assert!(aliased_owned.unwrap_err().to_string().contains("media camera: nativePath"));
    }

    #[test]
    fn imported_layout_switch_starts_on_the_exact_bundle_frame() {
        use crate::layout::{Frame, Slot};
        let mut input = camera_screen_fixture();
        input["project"]["timelineItems"][2]["endTime"] = json!(62. / 30.);
        input["project"]["timelineItems"][3]["startTime"] = json!(62. / 30.);
        let bundle = temp_bundle(&input);
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"fixture path").unwrap();
        let p = import_bundle(&bundle).unwrap().project;
        let print = crate::tsx::print(&p, "fixture");
        let round_trip = crate::tsx::apply(None, &p, print.as_str(), &bundle, true).unwrap();
        std::fs::remove_dir_all(&bundle).unwrap();
        assert_eq!(round_trip.project, p);
        let before = Frame::at(&p, Time::of_frame(61, 30));
        assert_eq!(before.slot("cam"), Some(Slot([0.5, 0., 0.5, 1.])));
        assert!((before.dim.unwrap() - 0.8886806).abs() < 0.000001);
        let at = Frame::at(&p, Time::of_frame(62, 30));
        assert_eq!(at.slot("cam"), Some(Slot([1. - 0.05 - 0.3, 1. - 0.05 - 0.3, 0.3, 0.3])));
        assert_eq!(at.dim, Some(0.88));
    }

    #[test]
    fn auto_reframe_on_a_layout_bound_clip_keeps_the_baked_framing_without_blocking_export() {
        let mut input = camera_screen_fixture();
        let clip = &mut input["project"]["timelineItems"][0];
        clip["autoReframe"] = json!(true);
        clip["transform"] = json!({"x":60,"y":0,"scale":1.25,"rotation":0});
        clip["keyframeTracks"] = json!([{"property":"x","keyframes":[{"time":0,"value":60},{"time":2,"value":-30}]}]);
        let bundle = temp_bundle(&input);
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"fixture path").unwrap();
        let p = import_bundle(&bundle).unwrap().project;
        let print = crate::tsx::print(&p, "fixture");
        let round_trip = crate::tsx::apply(None, &p, print.as_str(), &bundle, true).unwrap();
        std::fs::remove_dir_all(&bundle).unwrap();
        assert_eq!(p.unsupported_count(), 0);
        assert!(print.lines().any(|line| line.trim() == "autoReframe"));
        assert_eq!(round_trip.project, p);
        let Content::Video { look, .. } = &p.tracks[1].items[0].content else { panic!("missing camera") };
        assert_eq!((look.transform.scale, crate::motion::animate(look, Time::from_millis(2000)).x), (1.25, -30.));
    }

    #[test]
    fn portrait_import_preserves_manual_and_baked_camera_framing() {
        let mut input = camera_screen_fixture();
        input["project"]["aspectRatio"] = json!("9:16");
        let clip = &mut input["project"]["timelineItems"][0];
        clip["autoReframe"] = json!(false);
        clip["transform"] = json!({"x": -160, "y": 640, "scale": 3.1605, "rotation": 0});
        let mut baked = clip.clone();
        baked["id"] = json!("baked");
        baked["startTime"] = json!(20);
        baked["endTime"] = json!(23);
        baked["autoReframe"] = json!(true);
        baked["transform"] = json!({"x": 0, "y": 0, "scale": 3.1605, "rotation": 0});
        baked["keyframeTracks"] = json!([
            {"property":"x","keyframes":[{"time":0,"value":80},{"time":2,"value":-160}]},
            {"property":"y","keyframes":[{"time":0,"value":0},{"time":2,"value":320}]},
            {"property":"scale","keyframes":[{"time":0,"value":3.1605},{"time":2,"value":3.5}]}
        ]);
        input["project"]["timelineItems"].as_array_mut().unwrap().push(baked);
        let bundle = temp_bundle(&input);
        std::fs::create_dir(bundle.join("media")).unwrap();
        for file in ["camera.mp4", "screen.mp4"] {
            std::fs::write(bundle.join("media").join(file), b"fixture path").unwrap();
        }
        let result = import_bundle(&bundle);
        std::fs::remove_dir_all(&bundle).unwrap();
        let p = result.unwrap().project;
        assert_eq!((p.canvas.width, p.canvas.height), (1080, 1920));
        let camera = &p.tracks[1].items;
        let Content::Video { look, .. } = &camera[0].content else { panic!("missing camera") };
        assert_eq!((look.transform.x, look.transform.y, look.transform.scale, look.auto_reframe),
            (-90., 360., 3.1605, Some(false)));
        let item = camera.iter().find(|i| i.id == "baked").unwrap();
        let Content::Video { look, .. } = &item.content else { panic!("missing baked framing") };
        let pose = crate::motion::animate(look, Time::from_millis(2000));
        assert_eq!((pose.x, pose.y, pose.scale, look.auto_reframe), (-90., 180., 3.5, Some(true)));
    }

    #[test]
    fn imported_offsets_match_each_canvas_and_slot_after_save_and_source_apply() -> Result<()> {
        use crate::layout::{Frame, cover};

        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                std::fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let mut input = camera_screen_fixture();
        let clip = &mut input["project"]["timelineItems"][0];
        clip["autoReframe"] = json!(true);
        clip["transform"] = json!({"x": 80, "y": -64, "scale": 3});
        clip["keyframeTracks"] = json!([
            {"property":"x","keyframes":[{"time":0,"value":16},{"time":3,"value":160}]},
            {"property":"y","keyframes":[{"time":0,"value":32},{"time":3,"value":-128}]}
        ]);

        let bundle = Scratch(temp_bundle(&input));
        std::fs::create_dir(bundle.0.join("media"))?;
        for file in ["camera.mp4", "screen.mp4"] {
            std::fs::write(bundle.0.join("media").join(file), b"fixture path")?;
        }
        // Output pixels relative to the slot center, for the reference editor's preset sizes.
        for (aspect, canvas, static_xy, animated_xy) in [
            ("16:9", (1920, 1080), [80., -64.], [160., -128.]),
            ("9:16", (1080, 1920), [80., -64.], [160., -128.]),
            ("1:1", (1080, 1080), [80., -64.], [160., -128.]),
            ("4:5", (1080, 1350), [80., -64.], [160., -128.]),
            ("4:3", (1440, 1080), [90., -72.], [180., -144.]),
            ("3:4", (1080, 1440), [90., -72.], [180., -144.]),
        ] {
            input["project"]["aspectRatio"] = json!(aspect);
            std::fs::write(bundle.0.join("project.json"), input.to_string())?;
            let imported = import_bundle(&bundle.0)?.project;
            let output = bundle.0.join(aspect.replace(':', "-") + ".plastic");
            imported.save_new(&output)?;
            let (loaded, revision) = Project::load_revision(&output)?;
            let printed = crate::tsx::print(&loaded, &revision);
            let applied = crate::tsx::apply(None, &loaded, &printed, &output, true)?.project;
            assert_eq!(applied, imported, "{aspect}: a Plastic load or TSX apply changed framing");
            assert_eq!((applied.canvas.width, applied.canvas.height), canvas);

            let Content::Video { look, .. } = &applied.tracks[1].items[0].content else {
                panic!("missing camera");
            };
            assert_eq!((look.auto_reframe, look.transform.scale), (Some(true), 3.));
            let at = Time::from_millis(3000);
            let slot = Frame::at(&applied, at).slot("cam").expect("active camera slot");
            let design = f64::from(canvas.1) / 1080.;
            let mut centered = Transform { x: 0., y: 0., ..look.transform };
            cover(&mut centered, slot, canvas, (640, 360), design);
            let pose = crate::motion::animate(look, at);
            for (mut transform, expected) in [
                (look.transform, static_xy),
                (Transform { x: pose.x, y: pose.y, ..look.transform }, animated_xy),
            ] {
                cover(&mut transform, slot, canvas, (640, 360), design);
                for (actual, expected) in [transform.x - centered.x, transform.y - centered.y]
                    .into_iter().map(|value| f64::from(value) * design).zip(expected)
                {
                    assert!((actual - expected).abs() < 0.001, "{aspect}: {actual} != {expected}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn layout_source_cannot_edit_a_lane_locked_after_the_printed_revision() {
        let bundle = temp_bundle(&camera_screen_fixture());
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"fixture path").unwrap();
        let base = import_bundle(&bundle).unwrap().project;
        let source = crate::tsx::print(&base, "fixture").replace("zoomScale={1.4}", "zoomScale={1.8}");
        let mut locked = base.clone();
        locked.tracks[0].locked = true;
        let result = crate::tsx::apply(Some(&base), &locked, source.as_str(), &bundle, true);
        let unlocked = crate::tsx::apply(Some(&base), &base, source.as_str(), &bundle, true).unwrap();
        std::fs::remove_dir_all(&bundle).unwrap();
        let error = result.unwrap_err().to_string();
        assert!(error.contains("Layout") && error.contains("locked"), "{error}");
        let Content::LayoutZoom { zoom } = unlocked.project.tracks[0].items[2].content else { panic!("missing zoom") };
        assert_eq!(zoom.scale, 1.8);
    }

    #[test]
    fn layout_cuts_follow_slot_geometry_and_adjacent_zoom_windows_share_a_midpoint() {
        use crate::layout::{Frame, Preset};
        let bundle = temp_bundle(&camera_screen_fixture());
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"fixture path").unwrap();
        let mut project = import_bundle(&bundle).unwrap().project;
        std::fs::remove_dir_all(bundle).unwrap();
        let items = &mut project.tracks[0].items;
        let Content::LayoutSwitch { preset, slots } = &mut items[1].content else { panic!("missing layout") };
        *preset = Preset::SplitHorizontal;
        slots.reverse();
        let mut next = items[2].clone();
        next.id = "zoom-next".into();
        next.start = items[2].end;
        next.end = Time::from_millis(6400);
        let Content::LayoutZoom { zoom } = &mut next.content else { panic!("missing zoom") };
        zoom.scale = 1.8;
        zoom.center_y = -0.5;
        items.push(next);

        assert_eq!(Frame::at(&project, Time::from_millis(4000)).dim, None);
        let state = Frame::at(&project, Time::from_millis(6000));
        assert_eq!(state.dim, Some(0.88));
        assert_eq!(state.slot("cam"), None);
        let zoom = state.zoom.unwrap();
        assert!((zoom.scale - 1.6).abs() < 1e-9);
        assert_eq!((zoom.center_x, zoom.center_y), (0.5, 0.));
        let peak = Frame::at(&project, Time::from_millis(6200)).zoom.unwrap();
        assert_eq!(peak.scale, 1.8);
        project.tracks[0].visible = false;
        let state = Frame::at(&project, Time::from_millis(4600));
        assert!(state.slot("cam").is_none() && state.zoom.is_none() && state.dim.is_none());
    }

    #[test]
    fn layout_zoom_composes_with_the_resolved_clip_transform() {
        use crate::layout::{Frame, clip_rect, cover, zoom};
        let mut input = camera_screen_fixture();
        let items = input["project"]["timelineItems"].as_array_mut().unwrap();
        items[0]["transform"] = json!({"x":0,"y":-200,"scale":1.25,"rotation":0});
        items[0]["keyframeTracks"] = json!([
            {"property":"x","keyframes":[{"time":0,"value":800},{"time":1,"value":1000}]},
            {"property":"rotation","keyframes":[{"time":0,"value":15},{"time":1,"value":45}]}
        ]);
        items[2]["startTime"] = json!(0);
        let control = &mut items[4];
        control["startTime"] = json!(0);
        control["endTime"] = json!(4);
        control["zoomEaseDuration"] = json!(1);
        control["zoomScale"] = json!(1.5);
        control["zoomCenterY"] = json!(-0.25);
        let bundle = temp_bundle(&input);
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"fixture path").unwrap();
        let project = import_bundle(&bundle).unwrap().project;
        std::fs::remove_dir_all(bundle).unwrap();
        let ms = Time::from_millis;
        let at = Frame::at(&project, ms(500));
        let value = at.zoom.unwrap();
        assert_eq!(value.scale, 1.4375);
        assert_eq!(Frame::at(&project, ms(3500)).zoom.unwrap().scale, 1.4375);
        assert_eq!(Frame::at(&project, ms(1000)).zoom.unwrap().scale, 1.5);
        assert!(Frame::at(&project, ms(4000)).zoom.is_none());
        let Content::Video { look, .. } = &project.tracks[1].items[0].content else { panic!("missing camera") };
        let pose = crate::motion::animate(look, ms(500));
        let mut transform = Transform { x: pose.x, y: pose.y, scale: pose.scale, rotation: pose.rotation, ..look.transform };
        let canvas = (1920, 1080);
        let slot = at.slot("cam").unwrap();
        cover(&mut transform, slot, canvas, (640, 360), 1.);
        assert_eq!((transform.x, transform.y, transform.scale, transform.rotation), (1200., -135., 1.25, 30.));
        zoom(&mut transform, value, canvas, 1.);
        assert_eq!((transform.x, transform.y, transform.scale, transform.rotation), (1515., -135., 1.796875, 30.));
        assert_eq!(clip_rect(slot, Some(value), canvas), [750., -177.1875, 2130., 1375.3125]);
    }

    #[test]
    fn split_trim_and_ripple_move_layout_windows_without_changing_their_bindings() {
        use crate::layout::{Frame, Slot};
        use crate::ops::{Op, apply, find};
        let bundle = temp_bundle(&camera_screen_fixture());
        std::fs::create_dir(bundle.join("media")).unwrap();
        std::fs::write(bundle.join("media/camera.mp4"), b"fixture path").unwrap();
        let mut p = import_bundle(&bundle).unwrap().project;
        std::fs::remove_dir_all(&bundle).unwrap();
        let ms = Time::from_millis;
        let right = apply(&mut p, &Op::Split { item: "split".into(), at: ms(3000) }).unwrap().unwrap();
        assert_eq!(Frame::at(&p, ms(3000)).dim, None);
        assert_eq!(Frame::at(&p, ms(3000)).slot("cam"), Some(Slot([0.5, 0., 0.5, 1.])));
        apply(&mut p, &Op::TrimEnd { item: right, end: ms(3750) }).unwrap();
        assert_eq!(Frame::at(&p, ms(3750)).slot("cam"), None);
        crate::edit::ripple_delete(&mut p, &[(ms(1750), ms(2250)), (ms(3750), ms(4250))]);
        let (t, i) = find(&p, "zoom").unwrap();
        let zoom = &p.tracks[t].items[i];
        assert_eq!((zoom.start, zoom.end), (ms(3250), ms(5000)));
        let at = Frame::at(&p, ms(3650));
        assert_eq!(at.slot("cam"), Some(Slot([1. - 0.05 - 0.3, 1. - 0.05 - 0.3, 0.3, 0.3])));
        assert!((at.zoom.unwrap().scale - 1.35).abs() < 1e-10);
    }

    #[test]
    fn legacy_layout_lane_keeps_direct_clip_framing_and_keyframes() {
        let project = json!({
            "format": crate::format_ids::BUNDLE_FORMAT, "version": 1, "media": [],
            "project": {
                "id": "p", "name": "P", "aspectRatio": "16:9",
                "media": [
                    {"id":"screen", "data":{"type":"video","fileName":"screen.mp4","filePath":"/nonexistent-plastic/screen.mp4","width":1920,"height":1080,"duration":3,"frameRate":30}},
                    {"id":"camera", "data":{"type":"video","fileName":"camera.mp4","filePath":"/nonexistent-plastic/camera.mp4","width":640,"height":360,"duration":3,"frameRate":30}}
                ],
                "tracks": [{"id":"layout","name":"Two up","type":"layout","order":0}],
                "timelineItems": [
                    {"id":"screen","trackId":"layout","type":"video","mediaItemId":"screen","startTime":0,"endTime":3,"trimStart":0,
                        "transform":{"x":-480,"scale":0.5}},
                    {"id":"camera","trackId":"layout","type":"video","mediaItemId":"camera","startTime":0,"endTime":3,"trimStart":0,
                        "transform":{"x":480,"scale":0.5}, "keyframeTracks":[{"property":"scale","keyframes":[{"time":1,"value":0.5},{"time":2,"value":0.75}]}]}
                ]
            }
        });
        let bundle = temp_bundle(&project);
        let result = import_bundle(&bundle);
        std::fs::remove_dir_all(bundle).unwrap();
        let report = result.unwrap();
        assert_eq!(report.project.problems(), Vec::<String>::new());
        let track = &report.project.tracks[0];
        assert_eq!((track.name.as_str(), track.kind), ("Two up", TrackKind::Layout));
        let framing: Vec<_> = track.items.iter().map(|i| {
            let Content::Video { look, .. } = &i.content else { panic!("not a video") };
            (i.id.as_str(), look.transform.x, look.transform.scale, look.keyframes.first().map(|track| {
                track.keyframes.iter().map(|key| (key.time.secs(), key.value)).collect::<Vec<_>>()
            }))
        }).collect();
        assert_eq!(framing, [("camera", 480.0, 0.5, Some(vec![(1.0, 0.5), (2.0, 0.75)])),
            ("screen", -480.0, 0.5, None)]);
    }

    #[test]
    fn imports_synthetic_bundle() {
        let bundle = std::env::temp_dir().join(format!("plastic-bundle-synthetic-{}", std::process::id()));
        std::fs::create_dir_all(&bundle).unwrap();
        let project = json!({
            "format": crate::format_ids::BUNDLE_FORMAT,
            "version": 1,
            "media": [
                {"mediaId": "m-cam", "nativePath": "/nonexistent-plastic/cam.mov", "ownedByBundle": false},
                {"mediaId": "m-voice", "nativePath": "/nonexistent-plastic/voice.wav", "ownedByBundle": false}
            ],
            "project": {
                "id": "p1",
                "name": "Synthetic",
                "aspectRatio": "16:9",
                "media": [
                    {"id": "m-cam", "data": {"type": "video", "fileName": "cam.mov", "filePath": "/nonexistent-plastic/cam.mov", "width": 1920, "height": 1080, "duration": 10.0, "frameRate": 30, "hasAudio": true}},
                    {"id": "m-voice", "data": {"type": "audio", "fileName": "voice.wav", "filePath": "/nonexistent-plastic/voice.wav", "duration": 10.0}}
                ],
                "tracks": [
                    {"id": "tv", "name": "Video", "type": "video", "order": 2},
                    {"id": "ta", "name": "Audio", "type": "audio", "order": 1},
                    {"id": "tc", "name": "Captions", "type": "caption", "order": 0}
                ],
                "timelineItems": [
                    {"id": "v1", "type": "video", "trackId": "tv", "mediaItemId": "m-cam", "name": "Clip", "startTime": 0.5, "endTime": 3.0, "trimStart": 1.0, "trimEnd": 3.5, "muted": true, "transform": {"x": 10, "y": 0, "scale": 1, "rotation": 0, "flipX": false}, "colorGrade": {"wheels": {"gamma": {"y": 0.1, "r": -0.05}}}, "keyframeTracks": [], "mysteryAttr": 1},
                    {"id": "a1", "type": "audio", "trackId": "ta", "mediaItemId": "m-voice", "name": "", "startTime": 0.0, "endTime": 2.0, "trimStart": 0.0, "trimEnd": 2.0, "volume": 100},
                    {"id": "a2", "type": "audio", "trackId": "ta", "mediaItemId": "m-cam", "name": "Detached audio", "startTime": 0.5, "endTime": 3.0, "trimStart": 1.0, "trimEnd": 3.5, "volume": 50},
                    {"id": "c1", "type": "caption", "trackId": "tc", "name": "", "startTime": 0.0, "endTime": 2.0, "trimStart": 0.0, "trimEnd": 2.0, "captionText": "Hello there", "captionSegments": [{"text": "Hello there", "startTime": 0.0, "endTime": 2.0, "wordTimings": [{"word": "Hello", "start": 0.0, "end": 1.0}]}]}
                ]
            }
        });
        std::fs::write(bundle.join("project.json"), project.to_string()).unwrap();

        let report = import_bundle(&bundle).unwrap();
        let tracks = &report.project.tracks;
        let names: Vec<&str> = tracks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Captions", "Audio", "Video"]);

        let video = &tracks[2].items[0];
        let Content::Video { audio, look, .. } = &video.content else { panic!("expected a video item") };
        assert!(audio.is_none());
        let gamma = look.grade.unwrap().gamma;
        assert!((gamma.r - 0.05).abs() < 1e-6);
        assert!((gamma.g - 0.1).abs() < 1e-6);
        assert!((gamma.b - 0.1).abs() < 1e-6);
        assert!(video.unsupported.contains_key("mysteryAttr") && !video.unsupported.contains_key("keyframeTracks"));
        assert!(report.project.problems().is_empty(), "{:?}", report.project.problems());
        let segments = crate::plan::audio_segments(&report.project);
        let detached = &segments[1];
        assert_eq!((detached.media.as_str(), detached.src_start, detached.dst_start, detached.dst_end, detached.gain),
            ("m-cam", 48_000, 24_000, 144_000, 0.5));
        let mut silent = report.project.clone();
        if let MediaKind::Video { has_audio, .. } = &mut silent.media.get_mut("m-cam").unwrap().kind {
            *has_audio = false;
        }
        assert_eq!(silent.problems(), ["item a2: wrong media kind for m-cam"]);

        let Content::Caption { words, .. } = &tracks[0].items[0].content else { panic!("expected a caption item") };
        assert_eq!(words.len(), 1);
        assert_eq!((words[0].start, words[0].end), (Time::ZERO, Time::from_millis(1000)));

        std::fs::remove_dir_all(&bundle).unwrap();
    }

    #[test]
    #[ignore]
    fn imports_fixture_bundle() {
        let bundle = std::env::var_os("PLASTIC_FIXTURE").map(PathBuf::from).unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../.local/fixtures")
                .join(format!("My Agents Have Agents{}", crate::format_ids::BUNDLE_EXT))
        });
        let before = sha256_hex(&std::fs::read(bundle.join("project.json")).unwrap());

        let report = import_bundle(&bundle).unwrap();
        let p = &report.project;
        assert_eq!(p.item_count(), 5111);
        assert_eq!(p.unsupported_count(), 0);
        assert_eq!(p.tracks.len(), 8);
        assert_eq!(p.tracks[0].name, "Captions");
        assert_eq!(p.tracks[7].name, "Voice");
        assert_eq!(p.media.len(), 43);
        assert_eq!(p.media.values().filter(|m| matches!(m.kind, MediaKind::Code { .. })).count(), 27);
        assert_eq!(p.duration(), Time::from_millis(2_550_818));
        assert_eq!(p.canvas, Canvas { width: 1920, height: 1080, fps: 60, sample_rate: 48_000 });
        assert!(p.problems().is_empty());
        for track in &p.tracks {
            for item in &track.items {
                if let Content::Caption { words, .. } = &item.content {
                    assert!(!words.is_empty());
                }
            }
        }

        let audio = p
            .media
            .values()
            .find(|m| matches!(m.kind, MediaKind::Audio { .. }))
            .unwrap();
        assert_eq!(audio.path.extension().and_then(|e| e.to_str()), Some("wav"));
        assert!(audio.path.exists());

        let after = sha256_hex(&std::fs::read(bundle.join("project.json")).unwrap());
        assert_eq!(before, after);
    }

    #[test]
    fn ignores_malformed_word_timings_when_caption_text_is_present() {
        let mut raw = minimal_project();
        raw["project"]["timelineItems"][0]["captionSegments"] = json!([{"wordTimings": [{}]}]);
        let bundle = temp_bundle(&raw);
        let report = import_bundle(&bundle).unwrap();
        let Content::Caption { text, words, .. } = &report.project.tracks[0].items[0].content else { panic!() };
        assert_eq!(text, "Displayed");
        assert!(words.is_empty());
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn imports_caption_placement_opacity_decoration_and_text_box_attributes() {
        let raw = json!({"id":"c", "trackId":"t", "type":"caption", "startTime":0, "endTime":1,
            "captionText":"Hi", "captionPosition":"center", "captionTextDecoration":"underline",
            "transform":{"x":12,"y":24,"scale":1.5,"rotation":10}, "opacity":0.4});
        let (_, item) = item_of(&raw, Path::new("/tmp")).unwrap();
        assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
        let value = serde_json::to_value(&item.content).unwrap();
        assert_eq!(value["style"]["position"], "center");
        assert_eq!(value["style"]["transform"]["x"].as_f64(), Some(12.0));
        assert!((value["style"]["opacity"].as_f64().unwrap() - 0.4).abs() < 1e-6);
        assert_eq!(value["style"]["overrides"]["text_decoration"], "underline");
        let (_, item) = item_of(&json!({"id":"c", "trackId":"t", "type":"caption", "startTime":0, "endTime":1, "captionText":"Hi"}), Path::new("/tmp")).unwrap();
        let value = serde_json::to_value(&item.content).unwrap();
        assert!(value["style"]["position"].is_null());
        assert!(value["style"]["transform"].is_null());
        assert_eq!(value["style"]["opacity"].as_f64(), Some(1.0));

        let (_, item) = item_of(&json!({"id":"text", "trackId":"t", "type":"text", "startTime":0, "endTime":1,
            "textContent":"Hi", "textLayout":{"mode":"paragraph","width":400}, "borderColor":"#123456", "borderWidth":3}), Path::new("/tmp")).unwrap();
        assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
        let value = serde_json::to_value(&item.content).unwrap();
        assert_eq!(value["style"]["paragraph_width"].as_f64(), Some(400.0));
        assert_eq!(value["style"]["border_color"], "#123456");
        assert_eq!(value["style"]["border_width"].as_f64(), Some(3.0));
    }

    #[test]
    fn imported_playback_keeps_the_stored_source_end() {
        let (_, item) = item_of(&json!({"id":"v", "trackId":"t", "type":"video", "startTime":0, "endTime":2,
            "mediaItemId":"m", "trimStart":10, "trimEnd":14, "playbackDirection":"reverse"}), Path::new("/tmp")).unwrap();
        let value = serde_json::to_value(item.content).unwrap();
        assert_eq!(value["speed"]["source_end"].as_i64(), Some(Time::from_millis(14_000).0));
    }

    #[test]
    fn imports_text_paragraph_layout_and_box_outline() {
        let (_, item) = item_of(&json!({"id":"text", "trackId":"t", "type":"text", "startTime":0, "endTime":1,
            "textContent":"Hi", "textLayout":{"mode":"paragraph","width":400}, "borderColor":"#123456", "borderWidth":3}), Path::new("/tmp")).unwrap();
        assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
        let Content::Text { style, .. } = item.content else { panic!() };
        assert_eq!((style.paragraph_width, style.border_color.as_deref(), style.border_width), (Some(400.0), Some("#123456"), 3.0));
    }

    #[test]
    fn unknown_adjustment_presets_do_not_suppress_farther_valid_presets() {
        let adjustment = |preset: &str| {
            let (_, item) = item_of(&json!({"id":"a", "trackId":"t", "type":"adjustment", "startTime":0, "endTime":1, "lutPresetId":preset}), Path::new("/tmp")).unwrap();
            let Content::Adjustment { grade, .. } = item.content else { panic!() };
            grade
        };
        let unknown = adjustment("unknown");
        let known = adjustment("warm");
        assert!(unknown.preset.is_none());
        assert_eq!(known.preset, Some(("warm".into(), 1.0)));
    }

    #[test]
    fn imported_neutral_adjustments_leave_the_farther_preset_first_in_the_plan() {
        for (neutral, expected) in [
            (json!({"lutPresetId":"unknown"}), vec![Some("warm")]),
            (json!({}), vec![Some("warm")]),
            (json!({"colorGrading":{"exposure":0,"gamma":1}}), vec![Some("warm")]),
            (json!({"colorGrade":{"wheels":{"lift":{"r":0}},"saturation":1,"curves":{"master":[]}}}), vec![Some("warm")]),
            (json!({"colorGrade":{"lut":{"preset":"cool","intensity":0}}}), vec![Some("warm")]),
            (json!({"colorGrading":{"exposure":1}}), vec![None, Some("warm")]),
            (json!({"colorGrade":{"wheels":{"lift":{"r":0.1}}}}), vec![None, Some("warm")]),
            (json!({"colorGrade":{"saturation":0.5}}), vec![None, Some("warm")]),
            (json!({"colorGrade":{"curves":{"master":[[0,0],[1,1]]}}}), vec![None, Some("warm")]),
            (json!({"colorGrade":{"lut":{"preset":"cool","intensity":1}}}), vec![None, Some("warm")]),
        ] {
            let mut raw = minimal_project();
            raw["project"]["tracks"] = json!([
                {"id":"far", "name":"Far", "type":"adjustment", "order":0},
                {"id":"near", "name":"Near", "type":"adjustment", "order":1},
                {"id":"picture", "name":"Picture", "type":"video", "order":2}
            ]);
            let mut near = json!({"id":"near", "trackId":"near", "type":"adjustment", "startTime":0, "endTime":1});
            near.as_object_mut().unwrap().extend(neutral.as_object().unwrap().clone());
            raw["project"]["timelineItems"] = json!([
                {"id":"far", "trackId":"far", "type":"adjustment", "startTime":0, "endTime":1, "lutPresetId":"warm"},
                near,
                {"id":"picture", "trackId":"picture", "type":"text", "startTime":0, "endTime":1, "textContent":"Picture"}
            ]);
            let bundle = temp_bundle(&raw);
            let report = import_bundle(&bundle).unwrap();
            let layers = crate::plan::plan_at(&report.project, Time::from_millis(500));
            let presets: Vec<_> = layers[0].adjustments.iter().map(|grade| grade.preset.as_ref().map(|preset| preset.0.as_str())).collect();
            assert_eq!(presets, expected, "{neutral}");
            std::fs::remove_dir_all(bundle).unwrap();
        }
    }

    #[test]
    fn imported_fractional_z_indices_sort_across_tracks() {
        let mut raw = minimal_project();
        raw["project"]["tracks"] = json!([
            {"id":"top", "name":"Top", "type":"caption", "order":0},
            {"id":"bottom", "name":"Bottom", "type":"caption", "order":1}
        ]);
        raw["project"]["timelineItems"] = json!([
            {"id":"low", "trackId":"top", "type":"caption", "startTime":0, "endTime":1, "captionText":"Low", "zIndex":0.1},
            {"id":"high", "trackId":"bottom", "type":"caption", "startTime":0, "endTime":1, "captionText":"High", "zIndex":0.5}
        ]);
        let bundle = temp_bundle(&raw);
        let report = import_bundle(&bundle).unwrap();
        let layers = crate::plan::plan_at(&report.project, Time::from_millis(500));
        assert_eq!(layers.iter().map(|l| l.item.id.as_str()).collect::<Vec<_>>(), ["low", "high"]);
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn imports_explicit_caption_word_timings_before_segment_fallback() {
        let (_, item) = item_of(&json!({"id":"c", "trackId":"t", "type":"caption", "startTime":10, "endTime":12,
            "captionText":"Shown", "captionWordTimings":[{"word":"Shown", "start":10.2, "end":10.8}],
            "captionSegments":[{"text":"Other", "wordTimings":[{"word":"Other", "start":10, "end":11}]}]}), Path::new("/tmp")).unwrap();
        assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
        let Content::Caption { text, words, .. } = item.content else { panic!() };
        assert_eq!(text, "Shown");
        assert_eq!(words, vec![Word { text: "Shown".into(), start: Time::from_millis(200), end: Time::from_millis(800) }]);
    }

    #[test]
    fn explicit_caption_text_does_not_borrow_segment_word_timings() {
        let (_, item) = item_of(&json!({"id":"c", "trackId":"t", "type":"caption", "startTime":0, "endTime":1,
            "captionText":"Shown", "captionSegments":[{"text":"Other", "startTime":0, "endTime":1, "wordTimings":[{"word":"Other", "start":0, "end":1}]}]}), Path::new("/tmp")).unwrap();
        let Content::Caption { text, style, words } = item.content else { panic!() };
        assert_eq!(text, "Shown");
        assert!(words.is_empty());
        assert!(style.segments.is_empty());
        let (_, item) = item_of(&json!({"id":"c", "trackId":"t", "type":"caption", "startTime":0, "endTime":1,
            "captionText":"", "captionSegments":[{"text":"Other", "startTime":0, "endTime":1}]}), Path::new("/tmp")).unwrap();
        let Content::Caption { text, style, .. } = item.content else { panic!() };
        assert_eq!(text, "Other");
        assert_eq!(style.segments.len(), 1);
    }

    #[test]
    fn imports_caption_segment_boundaries_for_time_selected_presets() {
        let (_, item) = item_of(&json!({"id":"c", "trackId":"t", "type":"caption", "startTime":10, "endTime":14,
            "captionSegments":[{"text":"First", "startTime":10, "endTime":11, "wordTimings":[{"word":"First", "start":10.2, "end":10.8}]},
                {"text":"Second", "startTime":12, "endTime":14, "wordTimings":[{"word":"Second", "start":12.2, "end":12.8}]}]}), Path::new("/tmp")).unwrap();
        let value = serde_json::to_value(&item.content).unwrap();
        assert_eq!(value["style"]["segments"][1]["text"], "Second");
        assert_eq!(value["style"]["segments"][1]["start"].as_i64(), Some(Time::from_millis(2000).0));
        assert_eq!(value["style"]["segments"][1]["words"][0]["start"].as_i64(), Some(Time::from_millis(2200).0));
    }

    #[test]
    fn bundle_load_expands_caption_segments_before_rendering() {
        let mut raw = minimal_project();
        raw["project"]["timelineItems"][0] = json!({"id":"c", "trackId":"t", "type":"caption", "startTime":0, "endTime":4,
            "captionText":"Wrong direct text", "captionWordTimings":[{"word":"Wrong", "start":0, "end":4}], "captionPresetId":"classic",
            "captionSegments":[{"text":"First", "startTime":0, "endTime":1, "wordTimings":[{"word":"First", "start":0.2, "end":0.8}]},
                {"text":"Second", "startTime":2, "endTime":4, "wordTimings":[{"word":"Second", "start":2.2, "end":2.8}]}]});
        let bundle = temp_bundle(&raw);
        let report = import_bundle(&bundle).unwrap();
        let clips = &report.project.tracks[0].items;
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].start, clips[0].end, clips[1].start, clips[1].end), (Time::ZERO, Time::from_millis(1000), Time::from_millis(2000), Time::from_millis(4000)));
        let Content::Caption { text, style, words } = &clips[1].content else { panic!() };
        assert_eq!(text, "Second");
        assert_eq!(words, &vec![Word { text:"Second".into(), start:Time::from_millis(200), end:Time::from_millis(800) }]);
        assert!(style.segments.is_empty());
        assert!(crate::plan::plan_at(&report.project, Time::from_millis(1500)).is_empty());
        assert_eq!(crate::plan::plan_at(&report.project, Time::from_millis(2500))[0].item.id, clips[1].id);
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn normalized_caption_ids_and_parent_metadata_are_preserved() {
        let items = vec![json!({"id":"c", "trackId":"t", "type":"caption", "startTime":0, "endTime":4, "name":"Caption",
            "hidden":true, "pending":true, "zIndex":0.5, "opacity":0.3, "captionPresetId":"landmark", "transform":{"x":12},
            "captionSegments":[{"text":"First", "startTime":0, "endTime":1}, {"text":"Second", "startTime":2, "endTime":4}]}),
            json!({"id":"c~segment-2", "trackId":"t", "type":"caption", "startTime":5, "endTime":6, "captionText":"Existing"})];
        let normalized = normalize_caption_items(&items);
        assert_eq!(normalized.iter().map(|i| i["id"].as_str().unwrap()).collect::<Vec<_>>(), ["c", "c~segment-3", "c~segment-2"]);
        for item in &normalized[..2] {
            assert_eq!(item["name"], "Caption");
            assert_eq!(item["hidden"], true);
            assert_eq!(item["pending"], true);
            assert_eq!(item["zIndex"].as_f64(), Some(0.5));
            assert_eq!(item["opacity"].as_f64(), Some(0.3));
            assert_eq!(item["captionPresetId"], "landmark");
            assert_eq!(item["transform"]["x"], 12);
            assert!(item.get("captionSegments").is_none());
        }
    }

    #[test]
    fn imports_bundle_shader_controls_and_round_trips_them_through_tsx() {
        let mut raw = minimal_project();
        raw["project"]["tracks"][0]["type"] = json!("video");
        let glsl = "void main() { fragColor = vec4(gain); }";
        raw["project"]["timelineItems"][0] = json!({"id":"shader", "trackId":"t", "type":"shader",
            "startTime":0, "endTime":2, "shaderComposition":{"source":glsl,"params":{"gain":0.5},
            "controls":{"gain":{"label":"Level */\ncontrol","min":0.25,"max":1,"step":0.05}}}});
        let bundle = temp_bundle(&raw);
        let imported = import_bundle(&bundle).unwrap().project;
        let reopened: Project = serde_json::from_value(serde_json::to_value(&imported).unwrap()).unwrap();
        let tsx = crate::tsx::print(&reopened, "r");
        let applied = crate::tsx::apply(None, &reopened, &tsx, &bundle, true).unwrap().project;
        std::fs::remove_dir_all(bundle).unwrap();
        let Content::Shader(shader) = &applied.tracks[0].items[0].content else { panic!("expected a shader") };
        let (source, controls) = shader.source_and_controls();
        assert_eq!(source, glsl);
        assert_eq!(json!(controls), json!({"gain":{"label":"Level */\ncontrol","min":0.25,"max":1.0,"step":0.05}}));
    }

    #[test]
    fn r1_render_import_preserves_authored_shader_reset_values() {
        let raw = json!({"id":"shader", "trackId":"t", "type":"shader", "startTime":0, "endTime":2,
            "shaderComposition": {
                "source":"void main() { fragColor = vec4(tint * gain, 1.0); }",
                "params":{"gain":0.5,"tint":[1,0,0],"other":[0,0]},
                "defaults":{"gain":0.25,"tint":[0,1,0],"other":[0,"invalid"],"absent":1}
            }});
        let dir = std::env::current_dir().unwrap();
        let (_, item) = item_of(&raw, &dir).unwrap();
        let reopened: Item = serde_json::from_value(serde_json::to_value(item).unwrap()).unwrap();
        let Content::Shader(shader) = &reopened.content else { panic!("expected a shader") };
        assert_eq!(shader.params["gain"], [0.5]);
        assert_eq!(shader.params["tint"], [1.0, 0.0, 0.0]);
        assert!(reopened.inert_source_attribute("shaderComposition"));
        assert_eq!(reopened.unsupported["shaderComposition"]["defaults"],
                   json!({"gain":0.25,"tint":[0,1,0]}));
    }

    #[test]
    fn imports_code_assets_with_src_in_and_loop() {
        let assets = code_assets(&json!({"assets": {
            "a": "m1",
            "b": {"src": "m2", "in": 12.0, "loop": true},
            "c": {"mediaItemId": "m3"},
        }}))
        .unwrap();
        assert_eq!(assets["a"], AssetRef::new("m1", 0.0, false));
        assert_eq!(assets["b"], AssetRef::new("m2", 12.0, true));
        assert_eq!(assets["c"], AssetRef::new("m3", 0.0, false));
    }

    #[test]
    fn imports_pending_items_as_hidden_instead_of_blocking_export() {
        let mut raw = minimal_project();
        raw["project"]["timelineItems"][0]["pending"] = json!(true);
        let bundle = temp_bundle(&raw);
        let report = import_bundle(&bundle).unwrap();
        let item = &report.project.tracks[0].items[0];
        assert!(item.hidden);
        assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
        assert!(crate::plan::plan_at(&report.project, Time::from_millis(500)).is_empty());
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn imports_round_three_motion_color_and_audio_attributes() {
        let raw = json!({"id":"v", "trackId":"t", "type":"video", "startTime":1, "endTime":3, "mediaItemId":"m", "trimStart":4, "trimEnd":8,
            "playbackSpeed":2, "playbackDirection":"reverse", "zIndex":4.25, "muted":false, "volume":75,
            "audioFadeIn":{"duration":0.3,"easing":"ease-in"}, "audioFadeOut":{"duration":0.4,"easing":"ease-out"},
            "transform":{"x":12,"y":24,"scale":1.2,"rotation":30,"flipX":true},
            "crop":{"top":1,"right":2,"bottom":3,"left":4}, "borderRadius":12, "opacity":0.7, "blendMode":"screen", "gaussianBlur":7,
            "keyframeTracks":[{"property":"x","easing":"ease-in-out","keyframes":[{"time":0.5,"value":40}]}],
            "transitionIn":{"presetId":"push","duration":0.25,"direction":"top","easing":"linear"},
            "transitionOut":{"presetId":"dissolve"},
            "colorGrading":{"exposure":1,"gamma":2,"brightness":3,"contrast":4,"saturation":5,"vibrance":6,"highlights":7,"shadows":8,"temperature":9,"tint":10},
            "colorGrade":{"wheels":{"lift":{"r":0.1},"offset":{"y":0.2},"gamma":{"b":0.3},"gain":{"g":0.4}},"saturation":1.5,
                "curves":{"master":[[0.1,0.2]],"red":[[0.2,0.3]],"green":[[0.3,0.4]],"blue":[[0.4,0.5]],"hueVsSat":[[0.5,0.6]],"hueVsHue":[[0.6,0.7]],"hueVsLum":[[0.7,0.8]],"lumVsSat":[[0.8,0.9]]},
                "lut":{"preset":"warm","intensity":0.6,"stage":"input"}}});
        let (_, item) = item_of(&raw, Path::new("/tmp")).unwrap();
        assert!(item.unsupported.is_empty(), "{:?}", item.unsupported);
        assert_eq!(item.z_index, 4.25);
        let Content::Video { src_in, speed, audio, look, .. } = item.content else { panic!() };
        assert_eq!(src_in, Time::from_millis(4000));
        assert_eq!(speed, Speed { rate: 2.0, reverse: true, source_end: Some(Time::from_millis(8000)), ..Default::default() });
        let gain = audio.unwrap();
        assert_eq!((gain.volume, gain.fade_in, gain.fade_out, gain.fade_in_easing, gain.fade_out_easing),
            (75, Some(Time::from_millis(300)), Some(Time::from_millis(400)), Easing::EaseIn, Easing::EaseOut));
        assert_eq!(look.transform, Transform { x:12.0, y:24.0, scale:1.2, rotation:30.0, flip_x:true });
        assert_eq!(look.crop, Crop { top:1.0, right:2.0, bottom:3.0, left:4.0 });
        assert_eq!((look.radius_px, look.opacity, look.blur, look.blend), (12.0, 0.7, 7.0, BlendMode::Screen));
        assert_eq!(look.keyframes, vec![KeyframeTrack { property:KeyProp::X, ease_in_out:true, keyframes:vec![Keyframe { time:Time::from_millis(500), value:40.0, ease: None }], repeat: None }]);
        assert_eq!(look.transition_in, Some(Transition { preset:"push".into(), duration:Some(Time::from_millis(250)), direction:Some("top".into()), easing:Some(Easing::Linear) }));
        assert_eq!(look.transition_out.unwrap().preset, "dissolve");
        let sliders = look.color.sliders.unwrap();
        assert_eq!([sliders.exposure,sliders.gamma,sliders.brightness,sliders.contrast,sliders.saturation,sliders.vibrance,sliders.highlights,sliders.shadows,sliders.temperature,sliders.tint], [1.,2.,3.,4.,5.,6.,7.,8.,9.,10.]);
        let grade = look.grade.unwrap();
        assert_eq!((grade.offset, grade.lift.r, grade.gamma.b, grade.gain.g, grade.saturation), (Rgb::new(0.2, 0.2, 0.2), 0.1, 0.3, 0.4, 1.5));
        let curves = look.color.curves.unwrap();
        assert_eq!([curves.master,curves.red,curves.green,curves.blue,curves.hue_vs_sat,curves.hue_vs_hue,curves.hue_vs_lum,curves.lum_vs_sat],
            [vec![[0.1,0.2]],vec![[0.2,0.3]],vec![[0.3,0.4]],vec![[0.4,0.5]],vec![[0.5,0.6]],vec![[0.6,0.7]],vec![[0.7,0.8]],vec![[0.8,0.9]]]);
        assert_eq!(look.color.lut, Some(Lut { source:LutSource::Preset { name:"warm".into() }, intensity:0.6, stage:LutStage::Input }));
    }

    #[test]
    fn oversized_import_times_return_errors_without_panicking() {
        let mut raw = minimal_project();
        raw["project"]["timelineItems"][0]["endTime"] = json!(1e300);
        let bundle = temp_bundle(&raw);
        assert!(import_bundle(&bundle).is_err());
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn oversized_fades_return_errors_without_panicking() {
        let mut raw = minimal_project();
        raw["project"]["media"] = json!([{"id": "a", "data": {"type": "audio", "fileName": "voice.wav", "filePath": "/nonexistent-plastic/voice.wav", "duration": 1}}]);
        raw["project"]["tracks"][0]["type"] = json!("audio");
        raw["project"]["timelineItems"][0] = json!({"id": "i", "trackId": "t", "type": "audio", "mediaItemId": "a", "startTime": 0, "endTime": 1, "trimStart": 0, "audioFadeIn": {"duration": 1e300}});
        let bundle = temp_bundle(&raw);
        assert!(import_bundle(&bundle).is_err());
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn owned_media_paths_are_absolute_for_relative_bundles() {
        let mut raw = minimal_project();
        raw["media"] = json!([{"mediaId": "image", "ownedByBundle": true}]);
        raw["project"]["media"] = json!([{"id": "image", "data": {"type": "image", "fileName": "image.png", "filePath": "old/image.png", "width": 16, "height": 16}}]);
        let bundle = temp_bundle(&raw);
        let mut relative = PathBuf::new();
        for _ in std::env::current_dir().unwrap().components().skip(1) {
            relative.push("..");
        }
        relative.push(bundle.strip_prefix("/").unwrap());
        let report = import_bundle(&relative).unwrap();
        let path = &report.project.media["image"].path;
        assert!(path.is_absolute());
        assert!(path.ends_with("media/image.png"));
        let provenance = report.project.provenance.as_ref().unwrap();
        assert!(provenance.source.is_absolute());
        for original in provenance.hashes.keys() {
            assert!(original.is_absolute());
            assert!(std::fs::read(original).is_ok());
        }
        std::fs::remove_dir_all(bundle).unwrap();
    }

    #[test]
    fn concurrent_temp_bundles_do_not_share_project_files() {
        let barrier = std::sync::Barrier::new(16);
        let bundles = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..16).map(|worker| {
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    (0..64).map(|n| {
                        let value = json!({"worker": worker, "n": n});
                        (temp_bundle(&value), value)
                    }).collect::<Vec<_>>()
                })
            }).collect();
            handles.into_iter().flat_map(|h| h.join().unwrap()).collect::<Vec<_>>()
        });
        let unique: BTreeSet<_> = bundles.iter().map(|(path, _)| path).collect();
        assert_eq!(unique.len(), 1024);
        for (path, expected) in bundles {
            let actual: Value = serde_json::from_slice(&std::fs::read(path.join("project.json")).unwrap()).unwrap();
            assert_eq!(actual, expected);
            std::fs::remove_dir_all(path).unwrap();
        }
    }
}

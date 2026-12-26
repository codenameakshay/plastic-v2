//! Exports, their options, quick verify, progress and finished files for the iPhone remote.
use super::*;
use crate::bf18_verify;
use crate::export_progress;
use crate::panels::{
    DELIVERY_PRESETS, EXPORT_ASPECTS, EXPORT_QUALITY, EXPORT_RATES, EXPORT_SIZES, ExportRate,
    ExportSettings,
};
use crate::pro_export;
use crate::relink;
use crate::u7b_export_dialog::{Destination, ExportMode, VIDEO_FORMATS};
use crate::u7c_gif::{self, GifSettings};
use crate::video_export_range::{self, Mode as RangeMode, Span};
use axum::extract::{Path as AxumPath, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use image::ImageEncoder as _;
use plastic_core::model::MediaKind;
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_media::encode::Codec;
use plastic_render::delivery;
use plastic_render::export::{
    AudioExportOptions, ExportOptions, Frames, TimelineFormat, Watermark,
};
use std::collections::BTreeMap;
use std::fs;
use std::ops::{Range, RangeInclusive};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

const REGISTRY_FILE: &str = ".plastic/remote-exports.json";
const EXPORTS_DIR: &str = ".plastic/exports";
/// The folder that every project has, and the only one that exports used at first.
const PROJECT_FOLDER: &str = "project";
const THUMBS_DIR: &str = ".plastic/exports/.thumbs";
const MAX_NAME_CHARS: usize = 80;
const LUFS_MIN: f64 = -36.0;
const LUFS_MAX: f64 = 0.0;
const PEAK_CEILINGS: [f64; 2] = [-1.5, -1.0];
const PEAK_MIN: f64 = -20.0;
const PEAK_MAX: f64 = 0.0;
/// What `plastic export --bitrate` takes.
const BITRATES: RangeInclusive<u32> = 1..=1000;
const AUDIO_FORMATS: [(&str, &str); 2] = [("m4a", "AAC (.m4a)"), ("wav", "WAV (.wav)")];
const SUBTITLE_FORMATS: [(&str, &str); 2] = [("srt", "SubRip (.srt)"), ("vtt", "WebVTT (.vtt)")];

/// Maps 32-hex export file IDs to their project, so `GET /v1/exports/{id}` needs no path or project ID.
static FILE_INDEX: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// Serializes registry read-modify-write updates.
static REGISTRY_LOCK: LazyLock<Mutex<()>> = LazyLock::new(Default::default);

fn project_folder() -> String { PROJECT_FOLDER.into() }

/// One finished file, or one failed export with its reason.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct ExportRecord {
    id: String,
    name: String,
    kind: String,
    #[serde(default = "project_folder")]
    folder: String,
    /// The job that made it. The first record of a job is its main file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(default)]
    summary: Vec<(String, String)>,
    extension: String,
    content_type: String,
    size: u64,
    created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration_secs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preset: Option<String>,
    #[serde(default)]
    warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    log_file: Option<String>,
    #[serde(default)]
    can_save_to_photos: bool,
    #[serde(default)]
    has_thumbnail: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Registry {
    version: u32,
    files: Vec<ExportRecord>,
}

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new()
        .route("/v1/exports/{id}", get(download_file))
        .route("/v1/exports/{id}/thumb", get(download_thumb))
        .route("/v1/exports/{project}/watermark", get(watermark_preview))
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        "export.options" => options(remote, params),
        "export.estimate" => estimate(remote, params),
        "export.save_options" => save_options(remote, params),
        "export.parse_time" => parse_time_method(remote, params),
        "export.gif_range" => gif_range(remote, params),
        "export.strip" => strip(remote, params),
        "export.check" => check(remote, params),
        "export.start" => start(remote, params),
        "export.list" => list(remote, params),
        "export.delete" => delete(remote, params),
        "export.log" => read_log(remote, params),
        "edit.canvas_fps" => edit_canvas_fps(remote, params),
        _ => return None,
    })
}

// MARK: - HTTP routes

async fn download_file(
    State(remote): State<Arc<Remote>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    if !is_hex_32(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let resolved = tokio::task::spawn_blocking(move || resolve_export_file(&remote, &id))
        .await
        .ok()
        .flatten();
    let Some((path, content_type)) = resolved else {
        return StatusCode::NOT_FOUND.into_response();
    };
    files::send(&path, &content_type, &headers).await
}

async fn download_thumb(
    State(remote): State<Arc<Remote>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    if !is_hex_32(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let thumb = tokio::task::spawn_blocking(move || resolve_or_make_thumb(&remote, &id))
        .await
        .ok()
        .flatten();
    let Some(path) = thumb else {
        return StatusCode::NOT_FOUND.into_response();
    };
    files::send(&path, "image/jpeg", &headers).await
}

#[derive(serde::Deserialize)]
struct WatermarkQuery {
    #[serde(default)]
    frame: u64,
    #[serde(default)]
    marked: bool,
}

async fn watermark_preview(
    State(remote): State<Arc<Remote>>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<WatermarkQuery>,
) -> Response {
    let png = tokio::task::spawn_blocking(move || {
        render_watermark_corner(&remote, &project_id, query.frame, query.marked)
    })
    .await;
    match png {
        Ok(Ok(bytes)) => (
            [(axum::http::header::CONTENT_TYPE, "image/png")],
            bytes,
        )
            .into_response(),
        Ok(Err(err)) => (StatusCode::BAD_REQUEST, format!("{err:#}")).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn render_watermark_corner(
    remote: &Arc<Remote>,
    project_id: &str,
    frame: u64,
    marked: bool,
) -> Result<Vec<u8>> {
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    let total = frame_count(&project);
    anyhow::ensure!(total > 0, "Add clips to the project to preview the watermark.");
    let target = frame.min(total - 1);
    let (w, h) = preview_dimensions(project.canvas.width, project.canvas.height, 960);
    let mut frames = Frames::new(project.clone(), &session.dir, w, h)?;
    let _ = frames.use_code_renderer(&repo_root());
    let rgba = frames.render(target)?;
    let (crop_w, crop_h) = (w.min(320), h.min(128));
    let mut wm = Watermark::new(w, h);
    let pixels = if marked { wm.apply(rgba, 3.0) } else { rgba };
    let chunks = pixels.as_chunks::<4>().0;
    let crop = image::RgbaImage::from_fn(crop_w, crop_h, |x, y| {
        let idx = (y + h - crop_h) as usize * w as usize + (x + w - crop_w) as usize;
        image::Rgba(chunks[idx])
    });
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(
        crop.as_raw(),
        crop_w,
        crop_h,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(out)
}

fn preview_dimensions(width: u32, height: u32, max_long: u32) -> (u32, u32) {
    let long = width.max(height).max(1);
    if long <= max_long {
        return (width.max(2), height.max(2));
    }
    let scale = f64::from(max_long) / f64::from(long);
    let even = |v: f64| ((v / 2.0).round() as u32).saturating_mul(2).max(2);
    (even(f64::from(width) * scale), even(f64::from(height) * scale))
}

// MARK: - Options catalogue

fn options(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    session.poll(remote);
    let (project, _) = session.project();
    let dir = &session.dir;
    let saved = ExportSettings::for_project(dir, false);
    let canvas = &project.canvas;
    let total_frames = frame_count(&project);
    let duration = project.duration();

    let presets: Vec<Value> = delivery::PRESETS
        .iter()
        .map(|p| {
            let dialog_index = pro_export::PRESETS.iter().position(|dp| dp.label == p.label);
            let format = VIDEO_FORMATS
                .iter()
                .position(|(label, _)| label.eq_ignore_ascii_case(p.container));
            let codec = format.and_then(|fi| {
                VIDEO_FORMATS[fi]
                    .1
                    .iter()
                    .position(|(_, codec, extra)| *codec == p.codec && extra.is_none())
            });
            let size = EXPORT_SIZES
                .iter()
                .position(|(_, short)| *short == p.short_side.unwrap_or(0));
            let aspect = p.aspect.map_or(Some(0), |(w, h)| {
                EXPORT_ASPECTS
                    .iter()
                    .position(|label| label.ends_with(&format!(" {w}:{h}")))
            });
            let rate = p.fps.map_or(ExportRate::SameAsProject, ExportRate::Fixed);
            let fps = EXPORT_RATES.iter().position(|(_, r)| *r == rate);
            let quality = p
                .bitrate_mbps
                .and_then(|mbps| EXPORT_QUALITY.iter().position(|(_, b)| *b == mbps));
            json!({
                "id": p.id,
                "label": p.label,
                "container": p.container,
                "short_side": p.short_side,
                "aspect": p.aspect.map(|(w, h)| json!({"width": w, "height": h})),
                "fps": p.fps,
                "bitrate_mbps": p.bitrate_mbps,
                "alpha": p.codec == Codec::ProRes4444,
                "in_window_row": dialog_index.is_some(),
                "format_index": format,
                "codec_index": codec,
                "size_index": size,
                "aspect_index": aspect,
                "fps_index": fps,
                "quality_index": quality,
            })
        })
        .collect();

    let delivery_presets: Vec<Value> = DELIVERY_PRESETS
        .iter()
        .map(|(id, label, size, aspect, fps)| {
            json!({
                "id": id,
                "label": label,
                "size_index": size,
                "aspect_index": aspect,
                "fps_index": fps,
            })
        })
        .collect();

    let formats: Vec<Value> = VIDEO_FORMATS
        .iter()
        .enumerate()
        .map(|(fi, (label, codecs))| {
            let codecs: Vec<Value> = codecs
                .iter()
                .enumerate()
                .map(|(ci, (name, codec, extra))| {
                    json!({
                        "index": ci,
                        "label": name,
                        "extension": codec.extension(),
                        "has_bitrate": *codec != Codec::ProRes && *codec != Codec::ProRes4444,
                        "is_prores": *codec == Codec::ProRes || *codec == Codec::ProRes4444,
                        "extra": extra.map(|e| e.encoder()),
                    })
                })
                .collect();
            json!({ "index": fi, "label": label, "extension": label.to_ascii_lowercase(), "codecs": codecs })
        })
        .collect();

    let sizes: Vec<Value> = EXPORT_SIZES
        .iter()
        .enumerate()
        .map(|(i, (label, short))| json!({ "index": i, "label": label, "short_side": short }))
        .collect();

    let aspects: Vec<Value> = EXPORT_ASPECTS
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let short_label = label.split_whitespace().last().unwrap_or(label);
            json!({ "index": i, "label": label, "short_label": short_label })
        })
        .collect();

    let rates: Vec<Value> = EXPORT_RATES
        .iter()
        .enumerate()
        .map(|(i, (label, rate))| {
            let (kind, value) = match rate {
                ExportRate::SameAsProject => ("project", None),
                ExportRate::Auto => ("auto", None),
                ExportRate::Fixed(fps) => ("fixed", Some(*fps)),
            };
            json!({ "index": i, "label": label, "kind": kind, "fps": value })
        })
        .collect();

    let quality: Vec<Value> = EXPORT_QUALITY
        .iter()
        .enumerate()
        .map(|(i, (label, mbps))| json!({ "index": i, "label": label, "bitrate_mbps": mbps }))
        .collect();

    let destination = |kind: Kind, short_label: &str, steps: Option<Destination>| json!({
        "id": kind.id(), "label": kind.label(), "short_label": short_label,
        "checks": kind.uses_media(), "takes_range": kind.takes_range(),
        "copies_media": steps.is_some(),
        "import_steps": steps.map_or(&[][..], Destination::import_steps).iter()
            .map(|(title, detail)| json!({ "title": title, "detail": detail })).collect::<Vec<_>>(),
    });
    let timeline = |format| Kind::Timeline { format, include_media: false };
    let destinations = [
        destination(Kind::Video, "Video", None),
        destination(Kind::Audio { format: "m4a".into() }, "Audio", None),
        destination(Kind::Gif, "GIF", None),
        destination(Kind::Frame { frame: None }, "Frame", None),
        destination(timeline(TimelineFormat::Fcpxml), "Final Cut", Some(Destination::FinalCut)),
        destination(timeline(TimelineFormat::Premiere), "Premiere", Some(Destination::Premiere)),
        destination(timeline(TimelineFormat::Edl), "EDL", None),
        destination(timeline(TimelineFormat::Otio), "OTIO", None),
        destination(Kind::Subtitles { format: "srt".into() }, "Subtitles", None),
        destination(Kind::Package, "Package", None),
    ];

    let range_saved = &saved.video_range.saved;
    let range_mode = match range_saved.mode {
        RangeMode::Entire => "entire",
        RangeMode::Selection => "selection",
        RangeMode::Custom => "custom",
    };

    let default_name = clean_output_name(&format!("{}-export", project.name), &project.name);

    Ok(json!({
        "presets": presets,
        "delivery_presets": delivery_presets,
        "destinations": destinations,
        "formats": formats,
        "sizes": sizes,
        "aspects": aspects,
        "rates": rates,
        "quality": quality,
        "gif": {
            "sizes": u7c_gif::SIZES,
            "rates": plastic_render::export::GIF_RATES,
            "palettes": plastic_render::export::GIF_PALETTES,
            "dithers": u7c_gif::DITHERS.iter().enumerate().map(|(i, (label, _))| json!({ "index": i, "label": label })).collect::<Vec<_>>(),
            "max_seconds": u7c_gif::MAX_SPAN.secs(),
            "defaults": { "size_index": 0, "rate_index": 1, "palette_index": 2, "dither_index": 1 },
        },
        "audio": {
            "formats": AUDIO_FORMATS.iter().map(|(id, label)| json!({ "id": id, "label": label })).collect::<Vec<_>>(),
            "default_target_lufs": -14.0,
            "lufs_min": LUFS_MIN,
            "lufs_max": LUFS_MAX,
            "peak_ceilings": PEAK_CEILINGS,
            "peak_min": PEAK_MIN,
            "peak_max": PEAK_MAX,
        },
        "subtitles": {
            "formats": SUBTITLE_FORMATS.iter().map(|(id, label)| json!({ "id": id, "label": label })).collect::<Vec<_>>(),
        },
        "range_modes": [
            { "id": "entire", "label": "Entire timeline" },
            { "id": "selection", "label": "Timeline selection" },
            { "id": "custom", "label": "Custom in/out" },
        ],
        "canvas_fps_rates": crate::CANVAS_FPS_RATES,
        "saved": {
            "preset": fs::read_to_string(dir.join(PRESET_FILE)).ok().filter(|id| !id.is_empty()),
            "format_index": saved.format,
            "codec_index": saved.codec,
            "size_index": saved.size,
            "aspect_index": saved.resolution_aspect,
            "fps_index": saved.fps,
            "quality_index": saved.quality,
            "range_mode": range_mode,
            "custom_start_flicks": range_saved.custom.map(|s| s.start.0),
            "custom_end_flicks": range_saved.custom.map(|s| s.end.0),
        },
        "canvas": {
            "width": canvas.width,
            "height": canvas.height,
            "fps": canvas.fps,
            "sample_rate": canvas.sample_rate,
        },
        "duration_flicks": duration.0,
        "duration_secs": duration.secs(),
        "frames": total_frames,
        "folders": folders(dir).iter().map(|(id, _, _)| json!({ "id": id, "label": folder_label(dir, id) })).collect::<Vec<_>>(),
        "bitrate_mbps": { "min": BITRATES.start(), "max": BITRATES.end() },
        "default_name": default_name,
    }))
}

// MARK: - Folders

/// Where a finished file may go. The phone gets this list and names a folder by its ID.
fn folders(dir: &Path) -> Vec<(&'static str, &'static str, PathBuf)> {
    let beside = dir.parent().unwrap_or(dir).to_owned();
    let movies = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Movies"))
        .filter(|path| path.is_dir() && *path != beside);
    [(PROJECT_FOLDER, "In the project", dir.join(EXPORTS_DIR)), ("beside", "Beside the project", beside)].into_iter()
        .chain(movies.map(|path| ("movies", "Movies", path))).collect()
}

/// Folders of the Mac that a phone chose for an export, by the ID it knows them by. Kept on disk, so the files
/// in them can still be fetched after a restart.
const CHOSEN_FOLDERS: &str = "export-folders.json";

fn chosen_folder(id: &str) -> Option<PathBuf> {
    let known: BTreeMap<String, PathBuf> = serde_json::from_slice(&fs::read(plastic_remote::state_dir().ok()?.join(CHOSEN_FOLDERS)).ok()?).ok()?;
    known.get(id).cloned().filter(|path| path.is_dir())
}

/// Checks a `mac:` folder that the phone names, and remembers it. The user allows it at the Mac.
fn choose_folder(remote: &Remote, wanted: &str) -> Result<()> {
    let Some(id) = wanted.strip_prefix("mac:") else { return Ok(()) };
    let path = media::mac_folder(remote, id)?;
    if chosen_folder(id).is_some() { return Ok(()); }
    let file = remote.state.join(CHOSEN_FOLDERS);
    let mut known: BTreeMap<String, PathBuf> = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    known.insert(id.to_owned(), path);
    fs::write(&file, serde_json::to_vec_pretty(&known)?).context("Remember the export folder")
}

fn folder(dir: &Path, id: &str) -> Result<PathBuf> {
    if let Some(id) = id.strip_prefix("mac:") { return chosen_folder(id).context("That folder is no longer there. Choose another one."); }
    folders(dir).into_iter().find(|(known, _, _)| *known == id).map(|(_, _, path)| path)
        .context("Choose one of the folders in the list.")
}

fn folder_label(dir: &Path, id: &str) -> String {
    if let Some(id) = id.strip_prefix("mac:") {
        return chosen_folder(id).and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
    }
    let Some((_, label, path)) = folders(dir).into_iter().find(|(known, _, _)| *known == id) else { return String::new() };
    match path.file_name().filter(|_| id == "beside") {
        Some(name) => format!("{label}, in “{}”", name.to_string_lossy()),
        None => label.into(),
    }
}

// MARK: - Option parsing & validation

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Video,
    Audio { format: String },
    Gif,
    Frame { frame: Option<u64> },
    Timeline { format: TimelineFormat, include_media: bool },
    Subtitles { format: String },
    Package,
}

impl Kind {
    fn id(&self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio { .. } => "audio",
            Self::Gif => "gif",
            Self::Frame { .. } => "frame",
            Self::Timeline { format, .. } => match format {
                TimelineFormat::Fcpxml => "fcpxml",
                TimelineFormat::Premiere => "premiere",
                TimelineFormat::Edl => "edl",
                TimelineFormat::Otio => "otio",
            },
            Self::Subtitles { .. } => "subtitles",
            Self::Package => "package",
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Video => Destination::Video.label(),
            Self::Audio { .. } => "Audio Only",
            Self::Gif => Destination::Gif.label(),
            Self::Frame { .. } => "Still Frame",
            Self::Timeline { format, .. } => match format {
                TimelineFormat::Fcpxml => Destination::FinalCut.label(),
                TimelineFormat::Premiere => Destination::Premiere.label(),
                TimelineFormat::Edl => "Cut List (EDL)",
                TimelineFormat::Otio => "OpenTimelineIO",
            },
            Self::Subtitles { .. } => "Subtitles",
            Self::Package => "Portable Project",
        }
    }

    fn extension(&self, settings: &ExportSettings, preset: Option<&delivery::Preset>) -> &'static str {
        match self {
            Self::Video => preset.map_or_else(|| settings.codec().extension(), |p| p.container),
            Self::Audio { format } if format == "wav" => "wav",
            Self::Audio { .. } => "m4a",
            Self::Gif => "gif",
            Self::Frame { .. } => "png",
            Self::Timeline { include_media: true, .. } => "zip",
            Self::Timeline { format, .. } => timeline_extension(*format),
            Self::Subtitles { format } if format == "vtt" => "vtt",
            Self::Subtitles { .. } => "srt",
            Self::Package => "plasticproj",
        }
    }

    /// Kinds that read the timeline's media, so missing files stop them and quick verify can judge them.
    fn uses_media(&self) -> bool {
        matches!(self, Self::Video | Self::Gif | Self::Audio { .. } | Self::Timeline { .. })
    }

    fn takes_range(&self) -> bool {
        matches!(self, Self::Video | Self::Audio { .. } | Self::Subtitles { .. })
    }
}

fn timeline_extension(format: TimelineFormat) -> &'static str {
    match format {
        TimelineFormat::Fcpxml => "fcpxml",
        TimelineFormat::Premiere => "xml",
        TimelineFormat::Edl => "edl",
        TimelineFormat::Otio => "otio",
    }
}

struct ParsedOptions {
    kind: Kind,
    settings: ExportSettings,
    preset: Option<&'static delivery::Preset>,
    /// A size and a bitrate that the user typed. They win over the lists.
    size: Option<(u32, u32)>,
    bitrate: Option<u32>,
    audio_lufs: Option<f64>,
    audio_peak_dbtp: Option<f64>,
    burn_captions: bool,
    srt_sidecar: bool,
    vtt_sidecar: bool,
    subtitle_track: bool,
    watermark: bool,
    range_mode: RangeMode,
    custom_span: Option<Span>,
    selection: Vec<String>,
    gif_rate: usize,
    name: Option<String>,
    folder: String,
}

impl ParsedOptions {
    fn extension(&self) -> &'static str {
        self.kind.extension(&self.settings, self.preset)
    }

    /// Endings of the files that a video writes next to itself.
    fn sidecars(&self) -> Vec<&'static str> {
        [("srt", self.srt_sidecar), ("vtt", self.vtt_sidecar)].into_iter()
            .filter(|(_, on)| *on && self.kind == Kind::Video).map(|(ext, _)| ext).collect()
    }

    fn stem(&self, project: &Project) -> String {
        let name = match (&self.name, &self.kind) {
            (Some(name), _) => without_known_ending(name).to_owned(),
            (None, Kind::Frame { frame }) => format!("frame-{}", frame.unwrap_or(0)),
            (None, _) => format!("{}-export", project.name),
        };
        clean_output_name(&name, &project.name)
    }
}

/// `cut.mp4` typed as a name must not become `cut.mp4.mp4`.
fn without_known_ending(name: &str) -> &str {
    const ENDINGS: [&str; 16] = ["mp4", "mov", "mkv", "webm", "m4a", "wav", "gif", "png", "fcpxml", "xml", "edl", "otio", "srt", "vtt", "zip", "plasticproj"];
    let name = name.trim();
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.trim().is_empty() && ENDINGS.contains(&end.to_ascii_lowercase().as_str()) => stem,
        _ => name,
    }
}

fn parse_options(project: &Project, value: &Value) -> Result<ParsedOptions> {
    let dest_str = value["destination"].as_str().unwrap_or("video");
    let include_media = value["include_media"].as_bool().unwrap_or(false);
    let kind = match dest_str {
        "video" => Kind::Video,
        "audio" => {
            let format = value["audio_format"].as_str().unwrap_or("m4a");
            anyhow::ensure!(
                AUDIO_FORMATS.iter().any(|(id, _)| *id == format),
                "Choose AAC (.m4a) or WAV (.wav) for audio export."
            );
            Kind::Audio { format: format.to_owned() }
        }
        "gif" => Kind::Gif,
        "frame" => {
            let frame = match value.get("frame") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_u64().context("Frame number must be a whole number zero or greater.")?),
            };
            Kind::Frame { frame }
        }
        "fcpxml" => Kind::Timeline { format: TimelineFormat::Fcpxml, include_media },
        "premiere" => Kind::Timeline { format: TimelineFormat::Premiere, include_media },
        "edl" => Kind::Timeline { format: TimelineFormat::Edl, include_media: false },
        "otio" => Kind::Timeline { format: TimelineFormat::Otio, include_media: false },
        "subtitles" => {
            let format = value["subtitle_format"].as_str().unwrap_or("srt");
            anyhow::ensure!(
                SUBTITLE_FORMATS.iter().any(|(id, _)| *id == format),
                "Choose SubRip (.srt) or WebVTT (.vtt) for subtitle export."
            );
            Kind::Subtitles { format: format.to_owned() }
        }
        "package" => Kind::Package,
        other => anyhow::bail!("Unknown export destination \"{other}\"."),
    };

    let preset = match value["preset"].as_str().filter(|s| !s.is_empty()) {
        Some(id) => Some(delivery::preset(id).map_err(|_| anyhow::anyhow!("Unknown export preset \"{id}\"."))?),
        None => None,
    }.filter(|_| kind == Kind::Video);

    let mut settings = ExportSettings::default();
    let index = |key: &str, default: usize, count: usize, refusal: &str| -> Result<usize> {
        let index = value[key].as_u64().map_or(default, |index| index as usize);
        anyhow::ensure!(index < count, "{refusal}");
        Ok(index)
    };
    settings.format = index("format_index", 0, VIDEO_FORMATS.len(), "Invalid export container.")?;
    let (container, codecs) = VIDEO_FORMATS[settings.format];
    settings.codec = match index("codec_index", 0, codecs.len(), &format!("Invalid codec for {container}.")) {
        // A preset brings its own codec, so what the lists still show does not matter.
        Err(_) if preset.is_some() => 0,
        codec => codec?,
    };
    settings.size = index("size_index", 1, EXPORT_SIZES.len(), "Invalid output size.")?;
    settings.resolution_aspect = index("aspect_index", 0, EXPORT_ASPECTS.len(), "Invalid output aspect ratio.")?;
    settings.fps = index("fps_index", 4, EXPORT_RATES.len(), "Invalid output frame rate.")?;
    settings.quality = index("quality_index", 0, EXPORT_QUALITY.len(), "Invalid video quality.")?;

    let whole = |key: &str| value[key].as_u64().map(|number| u32::try_from(number).unwrap_or(u32::MAX));
    let video = kind == Kind::Video;
    let size = match (whole("custom_width"), whole("custom_height")) {
        (Some(w), Some(h)) if video => library::validate_canvas(w, h, project.canvas.fps).map(|(w, h, _)| Some((w, h)))?,
        _ => None,
    };
    let bitrate = whole("bitrate_mbps").filter(|_| video);
    anyhow::ensure!(bitrate.is_none_or(|mbps| BITRATES.contains(&mbps)),
        "The bitrate must be between {} and {} Mbps.", BITRATES.start(), BITRATES.end());

    let normalize_loudness = value["normalize_loudness"].as_bool().unwrap_or(false);
    let (audio_lufs, audio_peak_dbtp) = if normalize_loudness {
        let lufs = value["target_lufs"].as_f64().unwrap_or(-14.0);
        anyhow::ensure!(
            lufs.is_finite() && (LUFS_MIN..=LUFS_MAX).contains(&lufs),
            "Loudness target must be between -36 and 0 LUFS."
        );
        let peak = value["peak_dbtp"].as_f64().unwrap_or(-1.5);
        anyhow::ensure!(
            peak.is_finite() && (PEAK_MIN..=PEAK_MAX).contains(&peak),
            "True peak ceiling must be between -20 and 0 dBTP."
        );
        (Some(lufs), Some(peak))
    } else {
        (None, None)
    };
    settings.normalize_loudness = normalize_loudness;
    settings.target_lufs = audio_lufs.unwrap_or(-14.0);
    settings.peak_dbtp = audio_peak_dbtp.unwrap_or(-1.5);

    let burn_captions = value["burn_captions"].as_bool().unwrap_or(true);
    let srt_sidecar = value["srt_sidecar"].as_bool().unwrap_or(false);
    let vtt_sidecar = value["vtt_sidecar"].as_bool().unwrap_or(false);
    let subtitle_track = video && value["subtitle_track"].as_bool().unwrap_or(false);
    let watermark = value["watermark"].as_bool().unwrap_or(false);
    settings.clean = !burn_captions;
    settings.srt = srt_sidecar;
    settings.keep_watermark = watermark;
    settings.include_media = include_media;
    settings.destination = match kind {
        Kind::Gif => Destination::Gif,
        Kind::Timeline { format: TimelineFormat::Fcpxml, .. } => Destination::FinalCut,
        Kind::Timeline { format: TimelineFormat::Premiere, .. } => Destination::Premiere,
        _ => Destination::Video,
    };
    anyhow::ensure!(!subtitle_track || matches!(kind.extension(&settings, preset), "mp4" | "mov"),
        "A subtitle track needs an MP4 or MOV file.");

    let range_mode = match value["range_mode"].as_str().unwrap_or("entire") {
        "entire" => RangeMode::Entire,
        "selection" => RangeMode::Selection,
        "custom" => RangeMode::Custom,
        other => anyhow::bail!("Unknown export range \"{other}\"."),
    };
    // The window remembers this range also while another one is chosen, and cuts it to the timeline when it is used.
    let flicks = |start: &str, end: &str| value[start].as_i64().map(Time).zip(value[end].as_i64().map(Time));
    let custom = flicks("custom_start_flicks", "custom_end_flicks");
    let custom_span = custom.filter(|(start, end)| *start >= Time::ZERO && end > start).map(|(start, end)| Span { start, end });
    anyhow::ensure!(range_mode != RangeMode::Custom || !kind.takes_range() || custom.is_none() || custom_span.is_some(),
        "Export range In must be before Out.");
    let selection = value["selection"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    settings.video_range.saved.mode = range_mode;
    settings.video_range.saved.custom = custom_span;

    let gif_size = index("gif_size_index", 0, u7c_gif::SIZES.len(), "Invalid GIF size.")?;
    let gif_rate = index("gif_rate_index", 1, plastic_render::export::GIF_RATES.len(), "Invalid GIF frame rate.")?;
    let gif_palette = index("gif_palette_index", 2, plastic_render::export::GIF_PALETTES.len(), "Invalid GIF colour count.")?;
    let gif_dither = index("gif_dither_index", 1, u7c_gif::DITHERS.len(), "Invalid GIF dithering option.")?;
    let gif_range = flicks("gif_start_flicks", "gif_end_flicks").filter(|_| kind == Kind::Gif);
    if let Some((from, to)) = gif_range {
        anyhow::ensure!(from >= Time::ZERO && to > from, "The GIF range must start before it ends.");
        anyhow::ensure!(to - from <= u7c_gif::MAX_SPAN, "The GIF range cannot exceed 30 seconds.");
    }
    settings.gif = GifSettings::with_choices(gif_range, gif_size, gif_rate, gif_palette, gif_dither);

    let name = value["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let folder = value["folder"].as_str().unwrap_or(PROJECT_FOLDER).to_owned();

    Ok(ParsedOptions {
        kind,
        settings,
        preset,
        size,
        bitrate,
        audio_lufs,
        audio_peak_dbtp,
        burn_captions,
        srt_sidecar,
        vtt_sidecar,
        subtitle_track,
        watermark,
        range_mode,
        custom_span,
        selection,
        gif_rate,
        name,
        folder,
    })
}

fn resolved_span(parsed: &ParsedOptions, project: &Project) -> Result<Option<Span>> {
    if !parsed.kind.takes_range() { return Ok(None); }
    match parsed.range_mode {
        RangeMode::Entire => Ok(None),
        RangeMode::Selection => video_export_range::selection_span(project, &parsed.selection).map(Some)
            .context("Select clips in the timeline, or choose another export range."),
        RangeMode::Custom => Ok(Some(
            parsed
                .custom_span
                .unwrap_or(Span { start: Time::ZERO, end: project.duration() }),
        )),
    }
}

/// The span as output frames, cut to the timeline.
fn span_frames(span: Option<Span>, project: &Project, fps: u32) -> Result<Option<Range<u64>>> {
    let frames = span.map(|span| span.frames(project.duration(), fps));
    anyhow::ensure!(!frames.as_ref().is_some_and(Range::is_empty), "Choose an export range with at least one output frame.");
    Ok(frames)
}

/// The rate to pass on, and the rate that the file gets.
fn resolved_output_fps(parsed: &ParsedOptions, project: &Project, auto: impl FnOnce() -> u32) -> (Option<u32>, u32) {
    let fps = match parsed.preset {
        Some(preset) => preset.fps,
        None => match parsed.settings.rate() {
            ExportRate::SameAsProject => None,
            ExportRate::Fixed(fps) => Some(fps),
            ExportRate::Auto => Some(auto()),
        },
    };
    (fps, fps.unwrap_or(project.canvas.fps))
}

/// Auto reads every source file. While the user moves a handle, one answer per project version is enough.
fn remembered_auto_fps(session: &session::Session) -> u32 {
    static KNOWN: LazyLock<Mutex<HashMap<String, (u64, u32)>>> = LazyLock::new(Default::default);
    let (project, version) = session.project();
    let known = lock(&KNOWN).get(&session.id).copied();
    if let Some((_, fps)) = known.filter(|(at, _)| *at == version) { return fps; }
    let fps = bf18_verify::auto_delivery_fps(&project, &session.dir);
    lock(&KNOWN).insert(session.id.clone(), (version, fps));
    fps
}

fn resolved_size(parsed: &ParsedOptions, project: &Project) -> Option<(u32, u32)> {
    if parsed.size.is_some() { return parsed.size; }
    if let Some(p) = parsed.preset {
        return preset_resolution(p, project.canvas.width, project.canvas.height);
    }
    parsed.settings.resolution(project.canvas.width, project.canvas.height)
}

fn preset_resolution(preset: &delivery::Preset, width: u32, height: u32) -> Option<(u32, u32)> {
    let short = preset.short_side?;
    let even = |value: f64| ((value / 2.0).round() as u32).saturating_mul(2).max(2);
    if let Some((num, den)) = preset.aspect {
        return Some(if num >= den {
            (even(f64::from(short) * f64::from(num) / f64::from(den)), short)
        } else {
            (short, even(f64::from(short) * f64::from(den) / f64::from(num)))
        });
    }
    Some(if width >= height {
        (even(f64::from(width) / f64::from(height.max(1)) * f64::from(short)), short)
    } else {
        (short, even(f64::from(height) / f64::from(width.max(1)) * f64::from(short)))
    })
}

fn resolved_codec(parsed: &ParsedOptions) -> Codec {
    parsed.preset.map_or_else(|| parsed.settings.codec(), |p| p.codec)
}

fn resolved_bitrate(parsed: &ParsedOptions) -> u32 {
    parsed.bitrate
        .or_else(|| parsed.preset.and_then(|p| p.bitrate_mbps))
        .unwrap_or_else(|| parsed.settings.bitrate())
}

/// What the window lists as Output on every export page.
fn summary(parsed: &ParsedOptions, project: &Project, fps: u32, frames: Option<&Range<u64>>) -> Vec<(String, String)> {
    let canvas = &project.canvas;
    let (w, h) = resolved_size(parsed, project).unwrap_or((canvas.width, canvas.height));
    let format = parsed.extension().to_uppercase();
    let range = frames.map_or_else(|| "Entire timeline".to_owned(), |frames| Span::from_frames(frames.clone(), fps).label());
    let mut rows = vec![("Kind", parsed.kind.label().to_owned())];
    match &parsed.kind {
        Kind::Video => rows.extend([("Format", format), ("Frame size", format!("{w} × {h}")), ("Frame rate", format!("{fps} fps")), ("Range", range)]),
        Kind::Audio { .. } | Kind::Subtitles { .. } => rows.extend([("Format", format), ("Range", range)]),
        Kind::Gif => rows.push(("Output", parsed.settings.gif.summary(canvas, project.duration()))),
        Kind::Frame { .. } => rows.push(("Frame size", format!("{} × {}", canvas.width, canvas.height))),
        Kind::Timeline { include_media, .. } => rows.extend([("Format", format), ("Range", range),
            ("Media", if *include_media { "Copied" } else { "Linked on your Mac" }.to_owned())]),
        Kind::Package => {}
    }
    rows.into_iter().map(|(label, value)| (label.to_owned(), value)).collect()
}

// MARK: - Estimate, save options, time parsing

fn estimate(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    choose_folder(remote, params["options"]["folder"].as_str().unwrap_or_default())?;
    let parsed = parse_options(&project, &params["options"])?;
    let duration = project.duration();
    let canvas = &project.canvas;
    let (_, fps) = resolved_output_fps(&parsed, &project, || remembered_auto_fps(&session));
    let (frames, problem) = match resolved_span(&parsed, &project).and_then(|span| span_frames(span, &project, fps)) {
        Ok(frames) => (frames, None),
        Err(error) => (None, Some(format!("{error:#}"))),
    };

    let place = folder(&session.dir, &parsed.folder)?;
    let (stem, ext) = (parsed.stem(&project), parsed.extension());
    let wanted = place.join(format!("{stem}.{ext}"));
    let free = next_available_path(&place, &stem, ext, &parsed.sidecars());
    let filename = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();

    let (width, height) = match parsed.kind {
        Kind::Gif => parsed.settings.gif.size(canvas.width, canvas.height),
        Kind::Frame { .. } => (canvas.width, canvas.height),
        _ => resolved_size(&parsed, &project).unwrap_or((canvas.width, canvas.height)),
    };
    let gif_fps = plastic_render::export::GIF_RATES[parsed.gif_rate];
    let gif_range = parsed.settings.gif.range(duration);
    let (count, secs) = match parsed.kind {
        Kind::Gif => {
            let secs = (gif_range.1 - gif_range.0).secs().max(0.0);
            ((secs * f64::from(gif_fps)).round() as u64, secs)
        }
        Kind::Frame { .. } => (1, 0.0),
        _ => {
            let range = frames.clone().unwrap_or(0..plastic_core::plan::frames_before(duration, fps));
            let count = range.end.saturating_sub(range.start);
            (count, count as f64 / f64::from(fps.max(1)))
        }
    };

    let mbps = match &parsed.kind {
        Kind::Video => {
            let codec = resolved_codec(&parsed);
            Some((pro_export::video_mbps(codec, resolved_bitrate(&parsed), (width, height), fps), pro_export::audio_mbps(codec, canvas.sample_rate)))
        }
        Kind::Audio { format } if format == "wav" => Some((0.0, f64::from(canvas.sample_rate) * 2.0 * 32.0 / 1_000_000.0)),
        Kind::Audio { .. } => Some((0.0, 0.192)),
        _ => None,
    };
    let bytes = mbps.map(|(video, audio)| pro_export::estimate_bytes(video, audio, secs));
    let span = frames.as_ref().map(|frames| Span::from_frames(frames.clone(), fps));

    Ok(json!({
        "bytes": bytes,
        "label": bytes.map(pro_export::size_label),
        "width": width,
        "height": height,
        "fps": if parsed.kind == Kind::Gif { gif_fps } else { fps },
        "frames": count,
        "duration_secs": secs,
        "filename": filename(&free),
        "wanted_filename": filename(&wanted),
        "taken": free != wanted,
        "folder_label": folder_label(&session.dir, &parsed.folder),
        "problem": problem,
        "summary": summary(&parsed, &project, fps, frames.as_ref()),
        "span_label": span.map(Span::label),
        "span_start_flicks": span.map(|s| s.start.0),
        "span_end_flicks": span.map(|s| s.end.0),
        "gif_start_flicks": gif_range.0.0,
        "gif_end_flicks": gif_range.1.0,
    }))
}

/// The window's own settings have no place for the preset, and some presets have a codec that its lists do not.
const PRESET_FILE: &str = ".plastic/remote-export-preset";

fn remember_preset(dir: &Path, options: &Value) {
    let preset = options["preset"].as_str().filter(|id| delivery::preset(id).is_ok()).unwrap_or_default();
    // Not worth a refusal: the choice is only not there next time.
    let _ = fs::write(dir.join(PRESET_FILE), preset);
}

fn save_options(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    choose_folder(remote, params["options"]["folder"].as_str().unwrap_or_default())?;
    let parsed = parse_options(&project, &params["options"])?;
    parsed.settings.save_for_project(&session.dir, false)?;
    remember_preset(&session.dir, &params["options"]);
    Ok(json!({ "saved": true }))
}

/// The window's fields take seconds or HH:MM:SS. The phone shows M:SS too, and its number pad may have a comma.
fn typed_time(text: &str) -> String {
    let text = text.trim().replace(',', ".");
    if text.matches(':').count() == 1 { format!("0:{text}") } else { text }
}

fn typed_seconds(text: &str) -> Result<f64> {
    video_export_range::parse_time(&typed_time(text)).context("Enter seconds (12.5), minutes (1:05) or hours (0:01:05).")
}

/// Moves one end of the custom range to a typed time, on the grid of the output frames.
fn parse_time_method(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let text = control::text(params, "text")?;
    typed_seconds(text)?;
    let edge = match params["edge"].as_str() {
        Some("in") => video_export_range::Edge::In,
        Some("out") => video_export_range::Edge::Out,
        _ => anyhow::bail!("edge must be \"in\" or \"out\"."),
    };
    choose_folder(remote, params["options"]["folder"].as_str().unwrap_or_default())?;
    let parsed = parse_options(&project, &params["options"])?;
    let (_, fps) = resolved_output_fps(&parsed, &project, || remembered_auto_fps(&session));
    let duration = project.duration();
    let total = plastic_core::plan::frames_before(duration, fps);
    let now = parsed.custom_span.map_or(0..total, |span| span.frames(duration, fps));
    let next = video_export_range::edit_edge(now, edge, &typed_time(text), total, fps)
        .context("Enter a time within the timeline. In must be at least one frame before Out.")?;
    let span = Span::from_frames(next, fps);
    Ok(json!({ "start_flicks": span.start.0, "end_flicks": span.end.0 }))
}

/// Reads a typed GIF range with the window's own rule.
fn gif_range(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let duration = session.project().0.duration();
    let (start, end) = (typed_seconds(control::text(params, "start")?)?, typed_seconds(control::text(params, "end")?)?);
    let mut gif = GifSettings::default();
    gif.set_range(&format!("{start}, {end}"), duration)?;
    let (start, end) = gif.range(duration);
    Ok(json!({ "start_flicks": start.0, "end_flicks": end.0 }))
}

/// Which pictures a range strip shows. The phone has the pictures themselves from its timeline.
fn strip(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let fps = project.canvas.fps;
    let edge = |key: &str| params[key].as_i64().map(Time);
    let view = delivery::video_frames(project.duration(), edge("from").map(|at| at.max(Time::ZERO)), edge("to"), fps);
    if view.is_empty() { return Ok(json!({ "tiles": [] })); }
    let tiles: Vec<_> = video_export_range::strip_times(view, fps)
        .map(|at| u7c_gif::strip_sample(&project, at).map(|(media, at)| json!({ "media": media, "at": at.map(Time::secs) })))
        .collect();
    Ok(json!({ "tiles": tiles }))
}

// MARK: - Quick verify

/// Names what a check looked at. The window compares the same three things before it trusts a result.
fn check_token(project: &Project, fps: u32, frames: Option<&Range<u64>>) -> Result<String> {
    let seen = json!([project, fps, frames.map(|frames| [frames.start, frames.end])]);
    Ok(plastic_core::merge::revision(&serde_json::to_vec(&seen)?))
}

fn check(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    session.poll(remote);
    let (project, _) = session.project();
    choose_folder(remote, params["options"]["folder"].as_str().unwrap_or_default())?;
    let parsed = parse_options(&project, &params["options"])?;
    let (_, output_fps) = resolved_output_fps(&parsed, &project, || bf18_verify::auto_delivery_fps(&project, &session.dir));
    let span = resolved_span(&parsed, &project)?;
    let frames = span_frames(span, &project, output_fps)?;
    let missing = if parsed.kind.uses_media() { missing_media_json(&project, &session.dir) } else { Vec::new() };
    if !missing.is_empty() {
        return Ok(json!({ "missing_media": missing, "warnings": [] }));
    }
    let warnings = if parsed.kind.uses_media() {
        bf18_verify::quick_verify(&project, &session.dir, Some(output_fps), span).unwrap_or_else(|error| vec![bf18_verify::Warning {
            message: format!("Quick verify could not finish: {error:#}"), item: None, at: None,
        }])
    } else { Vec::new() };
    let items: Vec<Value> = warnings
        .into_iter()
        .map(|w| {
            let at = w.at.or_else(|| {
                w.item.as_deref().and_then(|id| {
                    let (ti, ii) = ops::find(&project, id)?;
                    Some(project.tracks[ti].items[ii].start)
                })
            });
            json!({
                "message": w.message,
                "item": w.item,
                "frame": at.map(|t| t.frame_ceil(project.canvas.fps)),
                "time_label": at.map(video_export_range::time_label),
            })
        })
        .collect();
    Ok(json!({
        "checked": check_token(&project, output_fps, frames.as_ref())?,
        "missing_media": [],
        "warnings": items,
    }))
}

fn missing_media_json(project: &Project, dir: &Path) -> Vec<Value> {
    relink::missing_export_media(project, dir)
        .into_iter()
        .map(|id| {
            let media = project.media.get(&id);
            let kind = media.map(|media| match media.kind {
                MediaKind::Video { .. } => "video",
                MediaKind::Audio { .. } => "audio",
                MediaKind::Image { .. } => "image",
                _ => "other",
            });
            json!({ "name": media.map_or(id.as_str(), |m| m.name.as_str()), "kind": kind, "id": id })
        })
        .collect()
}

// MARK: - Canvas FPS edit (goes through session.change for order, idempotency, undo)

fn edit_canvas_fps(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let op = control::text(params, "op")?;
    let next = params["fps"].as_u64().context("Choose a project frame rate.")? as u32;
    anyhow::ensure!(
        crate::CANVAS_FPS_RATES.contains(&next),
        "Canvas frame rate must be one of 24, 25, 30, 48, 50 or 60 fps."
    );
    crate::validate_fps(next)?;
    session.change(remote, op, "Change canvas FPS (iPhone)", move |project| {
        if project.canvas.fps == next {
            return Ok((project.clone(), None));
        }
        let mut updated = project.clone();
        updated.canvas.fps = next;
        anyhow::ensure!(
            updated.problems().is_empty(),
            "Canvas frame rate {next} fps is not valid for this project."
        );
        Ok((updated, None))
    })
}

// MARK: - Starting an export job

/// The export that runs for each project, as `export.list` reports it. Like the window, one at a time.
static RUNNING: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Default::default);

struct Running(String);

impl Running {
    fn claim(project: &str, what: Value) -> Result<Self> {
        let mut running = lock(&RUNNING);
        anyhow::ensure!(!running.contains_key(project), "This project is being exported now. Wait for it, or cancel it.");
        running.insert(project.to_owned(), what);
        Ok(Self(project.to_owned()))
    }
}

impl Drop for Running {
    fn drop(&mut self) { lock(&RUNNING).remove(&self.0); }
}

fn start(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    session.poll(remote);
    let (project, _) = session.project();
    choose_folder(remote, params["options"]["folder"].as_str().unwrap_or_default())?;
    let parsed = parse_options(&project, &params["options"])?;
    let dir = session.dir.clone();

    if parsed.kind.uses_media() && let Some(id) = relink::missing_export_media(&project, &dir).first() {
        let name = project.media.get(id).map_or(id.as_str(), |m| m.name.as_str());
        anyhow::bail!("Missing media: {name}. Relink it before exporting.");
    }
    let (output_fps, fps) = resolved_output_fps(&parsed, &project, || bf18_verify::auto_delivery_fps(&project, &dir));
    let frames = span_frames(resolved_span(&parsed, &project)?, &project, fps)?;
    if let Some(checked) = params["checked"].as_str() && checked != check_token(&project, fps, frames.as_ref())? {
        // The project, the rate or the range is not what quick verify saw. The phone checks again.
        return Ok(json!({ "recheck": true }));
    }
    let total = plastic_core::plan::frames_before(project.duration(), fps);
    let range = frames.clone().unwrap_or(0..total);
    let interval = Time::of_frame(range.start, fps)..Time::of_frame(range.end, fps);
    let vtt = (parsed.subtitle_track || parsed.sidecars().contains(&"vtt"))
        .then(|| delivery::caption_vtt(&project, interval.clone())).transpose()?;
    anyhow::ensure!(!parsed.subtitle_track || vtt.as_deref().is_some_and(|text| text.contains("-->")),
        "There are no visible captions in this range for a subtitle track.");

    let place = folder(&dir, &parsed.folder)?;
    if parsed.folder == PROJECT_FOLDER { ensure_exports_dir(&dir)?; }
    let (stem, ext) = (parsed.stem(&project), parsed.extension());
    let replace = params["replace"].as_bool().unwrap_or(false);
    let out = if replace { place.join(format!("{stem}.{ext}")) } else { next_available_path(&place, &stem, ext, &parsed.sidecars()) };
    let outputs: Vec<_> = std::iter::once(out.clone()).chain(parsed.sidecars().into_iter().map(|ext| out.with_extension(ext))).collect();
    crate::check_export_destinations(&project, &dir, &outputs)?;
    if replace && parsed.folder != PROJECT_FOLDER {
        // Outside the project a phone replaces only what it exported, never another file with the same name.
        let made = read_registry(&dir).files;
        let theirs = outputs.iter().filter(|path| path.symlink_metadata().is_ok())
            .find(|path| !made.iter().any(|record| record.error.is_none() && record.folder == parsed.folder && path.file_name().is_some_and(|name| name == record.name.as_str())));
        if let Some(path) = theirs {
            anyhow::bail!("\"{}\" was not exported from this project. Choose Keep both, or another name.", path.file_name().unwrap_or_default().to_string_lossy());
        }
    }

    // Remember the export choices for this project, matching the Mac window.
    if matches!(parsed.kind, Kind::Video | Kind::Gif | Kind::Timeline { .. }) {
        let _ = parsed.settings.save_for_project(&dir, false);
        remember_preset(&dir, &params["options"]);
    }

    let filename = out.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let summary = summary(&parsed, &project, fps, frames.as_ref());
    // A still is ready in seconds and shares no name with the other kinds, so it may run beside a long export.
    let still = matches!(parsed.kind, Kind::Frame { .. });
    let running = (!still).then(|| Running::claim(&session.id, json!({
        "name": filename, "folder_label": folder_label(&dir, &parsed.folder), "summary": summary,
    }))).transpose()?;

    let canvas = &project.canvas;
    let size = if parsed.kind == Kind::Gif { Some(parsed.settings.gif.size(canvas.width, canvas.height)) } else { resolved_size(&parsed, &project) };
    let work = Work {
        project_id: session.id.clone(),
        dir,
        size,
        codec: resolved_codec(&parsed),
        bitrate_mbps: resolved_bitrate(&parsed),
        mode: match &parsed.kind {
            Kind::Video => ExportMode::Video {
                extra: if parsed.preset.is_some() { None } else { VIDEO_FORMATS[parsed.settings.format].1[parsed.settings.codec].2 },
                watermark: parsed.watermark,
                audio: AudioExportOptions { target_lufs: parsed.audio_lufs, limiter_ceiling_dbtp: parsed.audio_peak_dbtp },
                srt: parsed.srt_sidecar,
                clean: !parsed.burn_captions,
            },
            Kind::Timeline { format, include_media } => ExportMode::Timeline { format: *format, include_media: *include_media },
            _ => parsed.settings.mode(),
        },
        gif: (plastic_render::export::GIF_RATES[parsed.gif_rate], {
            let (from, to) = parsed.settings.gif.range(project.duration());
            (to - from).secs()
        }),
        audio: (parsed.audio_lufs, parsed.audio_peak_dbtp),
        subtitle_track: parsed.subtitle_track,
        vtt_sidecar: parsed.vtt_sidecar && parsed.kind == Kind::Video,
        kind: parsed.kind,
        folder: parsed.folder,
        preset: parsed.preset.map(|p| p.id.to_owned()),
        project,
        out,
        replace,
        output_fps,
        fps,
        frames,
        range,
        interval,
        vtt,
        summary,
        ignored: params["override_warnings"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
    };

    let (tell, job) = std::sync::mpsc::channel::<String>();
    let service = remote.clone();
    let answer = jobs::start(remote, if still { "frame" } else { "export" }, &format!("Export {filename}"), Some(&session), move |handle| {
        let _running = running;
        work.run(&service, handle, &job.recv()?)
    })?;
    if let Some(id) = answer["job"]["id"].as_str() {
        if !still && let Some(running) = lock(&RUNNING).get_mut(&session.id) { running["job"] = json!(id); }
        let _ = tell.send(id.to_owned());
    }
    Ok(answer)
}

/// Everything one export needs, fixed at its start.
struct Work {
    project: Arc<Project>,
    project_id: String,
    dir: PathBuf,
    kind: Kind,
    folder: String,
    preset: Option<String>,
    out: PathBuf,
    replace: bool,
    size: Option<(u32, u32)>,
    codec: Codec,
    bitrate_mbps: u32,
    mode: ExportMode,
    /// Frame rate and length in seconds.
    gif: (u32, f64),
    /// Loudness target and true peak ceiling.
    audio: (Option<f64>, Option<f64>),
    subtitle_track: bool,
    vtt_sidecar: bool,
    output_fps: Option<u32>,
    fps: u32,
    /// `None` exports the whole timeline; `range` is what that comes to.
    frames: Option<Range<u64>>,
    range: Range<u64>,
    interval: Range<Time>,
    vtt: Option<String>,
    summary: Vec<(String, String)>,
    /// Quick verify findings that the user exported in spite of.
    ignored: Vec<String>,
}

/// Removes an unfinished file, also when the work stops halfway.
struct Staged(PathBuf);

impl Drop for Staged {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

impl Staged {
    /// Shows the finished file under its name. Only a confirmed Replace may take the place of another file.
    fn publish(&self, out: &Path, replace: bool) -> Result<()> {
        if replace {
            return fs::rename(&self.0, out).with_context(|| format!("save {}", out.display()));
        }
        match fs::hard_link(&self.0, out) {
            Ok(()) => {
                let _ = fs::remove_file(&self.0);
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                anyhow::bail!("{} already exists.", out.file_name().unwrap_or_default().to_string_lossy());
            }
            Err(error) => Err(error).with_context(|| format!("save {}", out.display())),
        }
    }
}

struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) { self.0.store(true, Ordering::Release); }
}

#[derive(Default)]
struct Notes {
    warnings: Vec<String>,
    log: Option<String>,
}

impl Work {
    fn run(self, remote: &Remote, handle: &jobs::Handle, job: &str) -> Result<Value> {
        let mut notes = Notes::default();
        let made = self.make(remote, handle, job, &mut notes);
        if let Err(error) = &made && !handle.cancel.is_cancelled() {
            // Keeps the reason and the log within reach after the job list forgets this job.
            let _ = add_record(&self.project_id, &self.dir, ExportRecord { error: Some(format!("{error:#}")), ..self.record(job, &notes) });
        }
        made?;
        handle.progress(Some(0.96), "Finalizing…");
        let mut files = Vec::new();
        let sidecars = [("srt", matches!(self.mode, ExportMode::Video { srt: true, .. })), ("vtt", self.vtt_sidecar)];
        for (ext, _) in sidecars.into_iter().filter(|(_, on)| *on) {
            files.push(self.finished(&self.out.with_extension(ext), ExportRecord {
                kind: "subtitles".into(), warnings: Vec::new(), log_file: None, width: None, height: None, fps: None, preset: None,
                ..self.record(job, &notes)
            })?);
        }
        let main = self.finished(&self.out, self.record(job, &notes))?;
        // Warm the thumbnail in-band for fast presentation on the result card.
        let _ = make_thumbnail(&self.dir, &self.out, &main);
        files.insert(0, main);
        Ok(json!({ "files": files }))
    }

    fn record(&self, job: &str, notes: &Notes) -> ExportRecord {
        let canvas = &self.project.canvas;
        let picture = matches!(self.kind, Kind::Video | Kind::Gif | Kind::Frame { .. });
        let (width, height) = self.size.filter(|_| !matches!(self.kind, Kind::Frame { .. })).unwrap_or((canvas.width, canvas.height));
        ExportRecord {
            id: random_hex_32(),
            name: self.out.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            kind: self.kind.id().into(),
            folder: self.folder.clone(),
            job: Some(job.to_owned()),
            created: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            width: picture.then_some(width),
            height: picture.then_some(height),
            fps: match self.kind {
                Kind::Video => Some(self.fps),
                Kind::Gif => Some(self.gif.0),
                _ => None,
            },
            duration_secs: match self.kind {
                Kind::Gif => Some(self.gif.1),
                Kind::Frame { .. } | Kind::Package => None,
                _ => Some((self.range.end - self.range.start) as f64 / f64::from(self.fps.max(1))),
            },
            preset: self.preset.clone(),
            summary: self.summary.clone(),
            warnings: notes.warnings.clone(),
            log_file: notes.log.clone(),
            ..Default::default()
        }
    }

    fn finished(&self, path: &Path, record: ExportRecord) -> Result<ExportRecord> {
        let extension = path.extension().unwrap_or_default().to_string_lossy().into_owned();
        add_record(&self.project_id, &self.dir, ExportRecord {
            id: random_hex_32(),
            name: path.file_name().context("export has no file name")?.to_string_lossy().into_owned(),
            content_type: content_type_for_extension(&extension).into(),
            size: fs::metadata(path).context("read finished export file")?.len(),
            extension,
            ..record
        })
    }

    /// A hidden file in the destination's own folder, so showing it at the end is one rename.
    fn staged(&self, job: &str, ext: &str) -> Staged {
        Staged(self.out.with_file_name(format!(".plastic-export-{job}.{ext}")))
    }

    fn make(&self, remote: &Remote, handle: &jobs::Handle, job: &str, notes: &mut Notes) -> Result<()> {
        let tell = |stage: &str, label: &str, percent: u8, elapsed: f64, remaining: Option<f64>, speed: Option<f64>| {
            remote.emit(Some(&self.project_id), "export.progress", json!({
                "project": self.project_id, "job": job, "stage": stage, "stage_label": label, "percent": percent,
                "elapsed_secs": elapsed, "remaining_secs": remaining, "speed": speed,
            }));
        };
        let ext = self.out.extension().unwrap_or_default().to_string_lossy().into_owned();
        match &self.kind {
            Kind::Video | Kind::Gif => {
                let secs = (self.range.end - self.range.start) as f64 / f64::from(self.fps.max(1));
                let progress = Arc::new(Mutex::new(export_progress::Progress::new(Instant::now())));
                let stop = AtomicBool::new(false);
                std::thread::scope(|scope| {
                    scope.spawn(|| {
                        let mut shown = None;
                        while !stop.load(Ordering::Acquire) {
                            let snap = lock(&progress).snapshot(Instant::now());
                            let elapsed = snap.elapsed.as_secs_f64();
                            let speed = (snap.stage == "video" && elapsed > 0.5 && secs > 0.0).then(|| secs * snap.fraction / elapsed);
                            tell(snap.stage, snap.label, snap.percent, elapsed, snap.remaining.map(|d| d.as_secs_f64()), speed);
                            if shown != Some((snap.percent, snap.label)) {
                                // The job list survives a lost connection; progress events do not.
                                handle.progress(Some(f64::from(snap.percent) / 100.0), snap.label);
                                shown = Some((snap.percent, snap.label));
                            }
                            std::thread::sleep(Duration::from_millis(350));
                        }
                    });
                    // Also ends the thread above when the export panics.
                    let _stop = StopOnDrop(&stop);
                    self.run_like_the_window(handle, &self.out, progress.clone(), notes)
                })?;
                if self.vtt_sidecar && let Some(text) = &self.vtt {
                    let staged = self.staged(job, "vtt");
                    fs::write(&staged.0, text)?;
                    staged.publish(&self.out.with_extension("vtt"), self.replace)?;
                }
                if self.subtitle_track && let Some(text) = &self.vtt {
                    handle.progress(Some(0.95), "Adding the subtitle track…");
                    if let Err(error) = self.add_subtitle_track(job, &ext, text) {
                        notes.warnings.push(format!("The subtitle track could not be added: {error:#}"));
                    }
                }
            }
            Kind::Timeline { include_media: false, .. } => {
                handle.progress(Some(0.2), "Writing timeline file…");
                self.run_like_the_window(handle, &self.out, Arc::new(Mutex::new(export_progress::Progress::new(Instant::now()))), notes)?;
            }
            Kind::Timeline { format, include_media: true } => {
                let stem = self.out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                // Must live until the archive is written: it deletes its folder when it is dropped.
                let stage = crate::PreviewCache::new(true)?;
                let root = stage.path.join(&stem);
                fs::create_dir(&root)?;
                let file = root.join(format!("{stem}.{}", timeline_extension(*format)));
                handle.progress(Some(0.2), "Copying media…");
                self.run_like_the_window(handle, &file, Arc::new(Mutex::new(export_progress::Progress::new(Instant::now()))), notes)?;
                handle.cancel.check()?;
                let text = fs::read_to_string(&file)?;
                fs::write(&file, relative_media(&text, &format!("{stem}.media")))?;
                handle.progress(Some(0.8), "Packaging timeline and media…");
                let staged = self.staged(job, &ext);
                zip_folder(&root, &staged.0, &handle.cancel)?;
                staged.publish(&self.out, self.replace)?;
            }
            Kind::Audio { format } => {
                let mut project = (*self.project).clone();
                crate::audio_out::apply_solo(&mut project);
                let segments = plastic_core::plan::audio_segments_with_solo(&project);
                let rate = project.canvas.sample_rate;
                let sample = |frame: u64| (frame as f64 / f64::from(self.fps.max(1)) * f64::from(rate)).round() as u64;
                let samples = sample(self.range.start)..sample(self.range.end);
                anyhow::ensure!(!samples.is_empty(), "Choose an export range with at least one sample.");
                handle.progress(Some(0.1), "Mixing audio…");
                tell("audio", "Mixing audio", 10, 0.0, None, None);
                let lookup = |media: &str| project.media_path(&self.dir, media);
                let staged = self.staged(job, &ext);
                let (lufs, peak) = self.audio;
                let (over, loudest, mastered) = if format == "wav" && lufs.is_none() {
                    let (started, mut last) = (Instant::now(), 10);
                    let total = (samples.end - samples.start) as f64;
                    let stats = plastic_media::audio::mix_range_to_wav(&segments, &lookup, samples, rate, &staged.0, &mut |done| {
                        let percent = (done as f64 / total * 95.0) as u8;
                        if percent > last {
                            last = percent;
                            handle.progress(Some(f64::from(percent) / 100.0), "Mixing audio…");
                            tell("audio", "Mixing audio", percent, started.elapsed().as_secs_f64(), None, None);
                        }
                    }, &handle.cancel)?;
                    (stats.over_unity, stats.peak, None)
                } else if format == "wav" {
                    let mut pcm = mix(&segments, &lookup, samples, rate, &handle.cancel)?;
                    handle.progress(Some(0.7), "Setting loudness…");
                    let mastered = plastic_media::loudness::master_pcm_in_memory(&mut pcm, rate, lufs, peak)?;
                    handle.cancel.check()?;
                    write_wav(&staged.0, &pcm, rate)?;
                    (0, 0.0, Some((mastered.integrated_lufs, mastered.true_peak_dbtp, mastered.gain_db)))
                } else {
                    let mastered = plastic_media::audio::mix_and_master_to_aac(
                        &segments, &lookup, samples, rate, lufs, peak, &staged.0, &handle.cancel,
                    )?;
                    (mastered.over_unity, mastered.peak, lufs.map(|_| (mastered.lufs, mastered.true_peak_dbtp, mastered.gain_db)))
                };
                handle.cancel.check()?;
                staged.publish(&self.out, self.replace)?;
                notes.warnings.extend(self.ignored.iter().cloned());
                if over > 0 && mastered.is_none() {
                    notes.warnings.push(format!("Audio exceeded full scale at {over} samples (peak {loudest:.2})."));
                }
                if let Some((lufs, peak, gain)) = mastered {
                    notes.warnings.push(format!("Audio measured: {lufs:.1} LUFS integrated, {peak:.1} dBTP true peak; gain {gain:+.1} dB."));
                }
            }
            Kind::Frame { frame } => {
                let total = frame_count(&self.project);
                anyhow::ensure!(total > 0, "Add clips to the timeline before exporting a frame.");
                let (w, h) = (self.project.canvas.width, self.project.canvas.height);
                handle.progress(Some(0.25), &format!("Rendering {w} × {h} frame…"));
                let mut frames = Frames::new(self.project.clone(), &self.dir, w, h)?;
                let _ = frames.use_code_renderer(&repo_root());
                handle.cancel.check()?;
                let bgra = crate::to_bgra(frames.render(frame.unwrap_or(0).min(total - 1))?);
                handle.cancel.check()?;
                handle.progress(Some(0.8), "Saving PNG…");
                let staged = self.staged(job, &ext);
                crate::frame_export::write_frame_png(&staged.0, &bgra, w, h)?;
                staged.publish(&self.out, self.replace)?;
            }
            Kind::Subtitles { format } => {
                handle.progress(Some(0.3), "Writing subtitles…");
                anyhow::ensure!(self.interval.end > self.interval.start, "Choose a nonempty subtitle range.");
                let text = if format == "vtt" {
                    delivery::caption_vtt(&self.project, self.interval.clone())?
                } else {
                    delivery::caption_srt(&self.project, self.interval.clone())?
                };
                anyhow::ensure!(text.contains("-->"), "This project has no visible captions in the selected range.");
                let staged = self.staged(job, &ext);
                fs::write(&staged.0, text)?;
                staged.publish(&self.out, self.replace)?;
            }
            Kind::Package => {
                handle.progress(Some(0.2), "Packaging project and media…");
                // `plastic project save-as` refuses a destination inside the project folder, so it writes beside it.
                let beside = Staged(self.dir.parent().unwrap_or(&self.dir).join(format!(".plastic-export-{job}.plasticproj")));
                handle.plastic(&["project".into(), "save-as".into(), self.dir.clone().into_os_string(), beside.0.clone().into_os_string()])?;
                handle.cancel.check()?;
                match beside.publish(&self.out, self.replace) {
                    Ok(()) => {}
                    Err(error) if !self.replace && self.out.symlink_metadata().is_ok() => return Err(error),
                    Err(_) => {
                        // The two folders may be on different disks.
                        let staged = self.staged(job, &ext);
                        fs::copy(&beside.0, &staged.0).context("save the package")?;
                        staged.publish(&self.out, self.replace)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn run_like_the_window(
        &self, handle: &jobs::Handle, out: &Path, progress: Arc<Mutex<export_progress::Progress>>, notes: &mut Notes,
    ) -> Result<()> {
        let opts = ExportOptions {
            out: out.to_owned(),
            frames: self.frames.clone(),
            bitrate_mbps: self.bitrate_mbps,
            repo_root: repo_root(),
            code_workers: 4,
            cancel: handle.cancel.clone(),
            codec: self.codec,
            size: self.size,
            fps: self.output_fps,
        };
        let (result, mut diagnostics) = crate::run_export_mode((*self.project).clone(), self.dir.clone(), opts, self.replace, self.mode, progress);
        crate::append_verify_warnings(&mut diagnostics, &self.ignored);
        notes.warnings.extend(diagnostics.warnings);
        notes.log = diagnostics.log.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        result.map(|_| ()).map_err(|message| anyhow::anyhow!("{message}"))
    }

    /// Adds the captions as a track that a player can turn on, without encoding again.
    fn add_subtitle_track(&self, job: &str, ext: &str, text: &str) -> Result<()> {
        let (captions, muxed) = (self.staged(job, "vtt"), self.staged(job, ext));
        fs::write(&captions.0, text)?;
        let output = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-i"]).arg(&self.out).arg("-i").arg(&captions.0)
            .args(["-map", "0", "-map", "1:0", "-c", "copy", "-c:s", "mov_text", "-movflags", "+faststart"]).arg(&muxed.0)
            .output().context("start ffmpeg")?;
        anyhow::ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
        muxed.publish(&self.out, true)
    }
}

const MAX_MASTERED_WAV_BYTES: usize = 1024 * 1024 * 1024;

fn mix(
    segments: &[plastic_core::plan::AudioSeg], lookup: &dyn Fn(&str) -> Option<PathBuf>, samples: Range<u64>, rate: u32, cancel: &Cancel,
) -> Result<Vec<f32>> {
    const CHUNK: u64 = 4800;
    let total_samples = usize::try_from(samples.end.saturating_sub(samples.start))
        .ok()
        .and_then(|frames| frames.checked_mul(2))
        .filter(|samples| samples.checked_mul(4).is_some_and(|bytes| bytes <= MAX_MASTERED_WAV_BYTES))
        .context("This range is too long to normalize as WAV in memory. Choose a shorter range or AAC.")?;
    let mut mixer = plastic_media::audio::Mixer::new(segments.to_vec(), Box::new(lookup), rate, 0);
    // Effects carry state, so the part before the range is mixed too and thrown away.
    let mut discard = vec![0_f32; CHUNK as usize * 2];
    while mixer.position() < samples.start {
        cancel.check()?;
        let frames = (samples.start - mixer.position()).min(CHUNK) as usize;
        mixer.fill(&mut discard[..frames * 2])?;
    }
    let mut pcm = vec![0_f32; total_samples];
    for chunk in pcm.chunks_mut(CHUNK as usize * 2) {
        cancel.check()?;
        mixer.fill(chunk)?;
    }
    Ok(pcm)
}

/// Stereo 32-bit float, the same format as a WAV without a loudness target.
fn write_wav(path: &Path, pcm: &[f32], rate: u32) -> Result<()> {
    use std::io::Write as _;
    let bytes = u32::try_from(pcm.len() * 4).ok().filter(|bytes| *bytes < u32::MAX - 50)
        .context("This range is too long for one WAV file. Choose a shorter range or AAC.")?;
    let mut file = std::io::BufWriter::new(fs::File::create(path)?);
    file.write_all(b"RIFF")?;
    file.write_all(&(bytes + 50).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&18_u32.to_le_bytes())?;
    for field in [3_u16, 2] { file.write_all(&field.to_le_bytes())?; }
    for field in [rate, rate * 8] { file.write_all(&field.to_le_bytes())?; }
    for field in [8_u16, 32, 0] { file.write_all(&field.to_le_bytes())?; }
    file.write_all(b"fact")?;
    for field in [4_u32, bytes / 8] { file.write_all(&field.to_le_bytes())?; }
    file.write_all(b"data")?;
    file.write_all(&bytes.to_le_bytes())?;
    for sample in pcm { file.write_all(&sample.to_le_bytes())?; }
    file.flush()?;
    Ok(())
}

/// The writer names copied media by its full path in a folder that is gone when the archive is opened.
/// A path from the file itself works wherever the archive is unpacked.
fn relative_media(text: &str, folder: &str) -> String {
    use std::fmt::Write as _;
    let mut marker = String::from("/");
    for byte in folder.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) { marker.push(char::from(byte)); }
        else { let _ = write!(marker, "%{byte:02X}"); }
    }
    marker.push('/');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("file://") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(['"', '<']).unwrap_or(rest.len());
        let url = &rest[..end];
        out.push_str(url.find(&marker).map_or(url, |at| &url[at + 1..]));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn zip_folder(folder: &Path, zip: &Path, cancel: &Cancel) -> Result<()> {
    let mut child = Command::new("/usr/bin/ditto").args(["-c", "-k", "--keepParent"]).arg(folder).arg(zip)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().context("package timeline media archive")?;
    loop {
        if let Some(status) = child.try_wait()? {
            anyhow::ensure!(status.success(), "Could not create timeline media archive.");
            return Ok(());
        }
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            cancel.check()?;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// MARK: - List, delete, log

fn list(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let files = load_live_records(&session.id, &session.dir);
    let running = lock(&RUNNING).get(&session.id).cloned();
    Ok(json!({ "exports": files, "running": running }))
}

fn delete(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let id = control::text(params, "id")?;
    anyhow::ensure!(is_hex_32(id), "Invalid export ID.");
    let _guard = lock(&REGISTRY_LOCK);
    let mut reg = read_registry(&session.dir);
    let Some(pos) = reg.files.iter().position(|r| r.id == id) else {
        anyhow::bail!("That export was not found.");
    };
    let record = reg.files.remove(pos);
    if let Some(path) = record_file(&session.dir, &record) {
        fs::remove_file(&path).context("Could not delete the file on your Mac.")?;
    }
    let _ = fs::remove_file(session.dir.join(THUMBS_DIR).join(format!("{id}.jpg")));
    if let Some(log) = record.log_file.as_deref().filter(|l| valid_log_name(l)) {
        let _ = fs::remove_file(session.dir.join(".plastic").join(log));
    }
    write_registry(&session.dir, &reg)?;
    lock(&FILE_INDEX).remove(id);
    Ok(json!({ "deleted": id }))
}

fn read_log(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let id = control::text(params, "id")?;
    anyhow::ensure!(is_hex_32(id), "Invalid export ID.");
    let reg = {
        let _guard = lock(&REGISTRY_LOCK);
        read_registry(&session.dir)
    };
    let record = reg.files.iter().find(|r| r.id == id).context("That export was not found.")?;
    let log_name = record.log_file.as_deref().filter(|l| valid_log_name(l)).context("No log is saved for this export.")?;
    let log_path = session.dir.join(".plastic").join(log_name);
    let text = fs::read_to_string(&log_path).context("The export log is no longer available.")?;
    Ok(json!({ "id": id, "log": text }))
}

fn valid_log_name(name: &str) -> bool {
    name.starts_with("export-")
        && name.ends_with(".log")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
}

// MARK: - Registry & file safety

fn ensure_exports_dir(dir: &Path) -> Result<PathBuf> {
    let path = dir.join(EXPORTS_DIR);
    fs::create_dir_all(&path).with_context(|| format!("create {}", path.display()))?;
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o700));
    Ok(path)
}

fn read_registry(dir: &Path) -> Registry {
    let Ok(bytes) = fs::read(dir.join(REGISTRY_FILE)) else {
        return Registry { version: 1, files: Vec::new() };
    };
    serde_json::from_slice(&bytes).unwrap_or(Registry { version: 1, files: Vec::new() })
}

fn write_registry(dir: &Path, reg: &Registry) -> Result<()> {
    crate::app::atomic_json(&dir.join(REGISTRY_FILE), &serde_json::to_value(reg)?)
}

/// Photos on the phone imports these and nothing else.
fn fits_photos(kind: &str, extension: &str) -> bool {
    match kind {
        "video" => matches!(extension, "mp4" | "mov"),
        "gif" | "frame" => true,
        _ => false,
    }
}

fn add_record(project_id: &str, dir: &Path, mut record: ExportRecord) -> Result<ExportRecord> {
    const FAILED_KEPT: usize = 10;
    let done = record.error.is_none();
    record.can_save_to_photos = done && fits_photos(&record.kind, &record.extension);
    record.has_thumbnail = done && matches!(record.kind.as_str(), "video" | "gif" | "frame");
    let _guard = lock(&REGISTRY_LOCK);
    let mut reg = read_registry(dir);
    reg.version = 1;
    let mut evicted = Vec::new();
    if done {
        // Replaced on disk, so its old entry would now open the new file.
        reg.files.retain(|r| {
            let keep = r.error.is_some() || (&r.folder, &r.name) != (&record.folder, &record.name);
            if !keep { evicted.push(r.id.clone()); }
            keep
        });
    }
    reg.files.insert(0, record.clone());
    let mut failed = 0;
    reg.files.retain(|r| {
        let keep = r.error.is_none() || { failed += 1; failed <= FAILED_KEPT };
        if !keep { evicted.push(r.id.clone()); }
        keep
    });
    write_registry(dir, &reg)?;
    let mut index = lock(&FILE_INDEX);
    for old_id in &evicted {
        index.remove(old_id);
        let _ = fs::remove_file(dir.join(THUMBS_DIR).join(format!("{old_id}.jpg")));
    }
    index.insert(record.id.clone(), project_id.to_owned());
    Ok(record)
}

fn load_live_records(project_id: &str, dir: &Path) -> Vec<ExportRecord> {
    let _guard = lock(&REGISTRY_LOCK);
    let mut reg = read_registry(dir);
    let before = reg.files.len();
    reg.files.retain(|r| r.error.is_some() || record_file(dir, r).is_some());
    if reg.files.len() != before {
        let _ = write_registry(dir, &reg);
    }
    let mut index = lock(&FILE_INDEX);
    index.retain(|_, project| project != project_id);
    for r in &mut reg.files {
        index.insert(r.id.clone(), project_id.to_owned());
        r.can_save_to_photos = r.error.is_none() && fits_photos(&r.kind, &r.extension);
    }
    reg.files
}

/// The finished file of a record, if it is still the one that was exported. The list travels with a project, so
/// outside the project's own folder a name alone is not enough to open or delete a file.
fn record_file(dir: &Path, record: &ExportRecord) -> Option<PathBuf> {
    if record.error.is_some() {
        return None;
    }
    let path = contained_export_file(&folder(dir, &record.folder).ok()?, &record.name)?;
    (record.folder == PROJECT_FOLDER || fs::metadata(&path).ok()?.len() == record.size).then_some(path)
}

/// The project folder, the record and the file for an ID.
fn find_export(remote: &Arc<Remote>, id: &str) -> Option<(PathBuf, ExportRecord, PathBuf)> {
    let find = |project: &str, dir: PathBuf| {
        let record = load_live_records(project, &dir).into_iter().find(|r| r.id == id)?;
        let file = record_file(&dir, &record)?;
        Some((dir, record, file))
    };
    let known = lock(&FILE_INDEX).get(id).cloned();
    if let Some(project) = known && let Ok(session) = remote.session(&project) {
        return find(&project, session.dir.clone());
    }
    // Cold-start fallback: scan open sessions and library projects.
    let mut candidates: Vec<(String, PathBuf)> = lock(&remote.sessions)
        .values()
        .map(|s| (s.id.clone(), s.dir.clone()))
        .collect();
    if let Ok(root) = u5_projects::library_root()
        && let Ok(rows) = u5_projects::list(&root)
    {
        for row in rows {
            if let Ok(canon) = row.path.canonicalize() {
                let pid = library::id(&canon);
                if !candidates.iter().any(|(id, _)| id == &pid) {
                    candidates.push((pid, canon));
                }
            }
        }
    }
    candidates.into_iter().find_map(|(project, dir)| find(&project, dir))
}

fn resolve_export_file(remote: &Arc<Remote>, id: &str) -> Option<(PathBuf, String)> {
    let (_, _, path) = find_export(remote, id)?;
    let content_type = content_type_for_extension(path.extension().and_then(|e| e.to_str()).unwrap_or(""));
    Some((path, content_type.to_owned()))
}

fn resolve_or_make_thumb(remote: &Arc<Remote>, id: &str) -> Option<PathBuf> {
    let (dir, record, file) = find_export(remote, id)?;
    make_thumbnail(&dir, &file, &record)
}

fn make_thumbnail(project_dir: &Path, file_path: &Path, rec: &ExportRecord) -> Option<PathBuf> {
    let thumb_dir = project_dir.join(THUMBS_DIR);
    fs::create_dir_all(&thumb_dir).ok()?;
    let thumb_path = thumb_dir.join(format!("{}.jpg", rec.id));
    if thumb_path.is_file() {
        return Some(thumb_path);
    }
    let tmp_path = thumb_dir.join(format!(".{}-{}.jpg", rec.id, u5_projects::unique_suffix()));
    let made = match rec.kind.as_str() {
        "frame" | "gif" => {
            let img = image::open(file_path).ok()?;
            let scaled = img.thumbnail(480, 480).into_rgb8();
            let mut buf = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 80)
                .encode_image(&image::DynamicImage::ImageRgb8(scaled))
                .ok()?;
            fs::write(&tmp_path, buf).is_ok()
        }
        "video" => Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(file_path)
            .args(["-frames:v", "1", "-vf", "scale='min(480,iw)':-2", "-q:v", "4"])
            .arg(&tmp_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success() && tmp_path.is_file()),
        _ => false,
    };
    if made && fs::rename(&tmp_path, &thumb_path).is_ok() {
        Some(thumb_path)
    } else {
        let _ = fs::remove_file(&tmp_path);
        None
    }
}

fn contained_export_file(exports_dir: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return None;
    }
    let candidate = exports_dir.join(name);
    let meta = fs::symlink_metadata(&candidate).ok()?;
    if !meta.file_type().is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let base = exports_dir.canonicalize().ok()?;
    let canon = candidate.canonicalize().ok()?;
    (canon.parent() == Some(base.as_path())).then_some(canon)
}

pub(crate) fn clean_output_name(raw: &str, fallback: &str) -> String {
    let stripped = raw
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim_start_matches('.');
    let mut out = String::with_capacity(stripped.len().min(MAX_NAME_CHARS));
    for ch in stripped.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('-');
        } else {
            out.push(ch);
        }
        if out.chars().count() >= MAX_NAME_CHARS {
            break;
        }
    }
    let out = out.trim_matches([' ', '.', '-']).to_owned();
    if !out.is_empty() {
        return out;
    }
    let fb = fallback
        .chars()
        .map(|ch| if ch.is_alphanumeric() || ch == '-' || ch == '_' { ch } else { '-' })
        .take(40)
        .collect::<String>()
        .trim_matches('-')
        .to_owned();
    if fb.is_empty() { "plastic-export".into() } else { format!("{fb}-export") }
}

fn next_available_path(dir: &Path, stem: &str, ext: &str, sidecars: &[&str]) -> PathBuf {
    for n in 1u32.. {
        let name = if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let path = dir.join(&name);
        let free = |path: &Path| path.symlink_metadata().is_err();
        if free(&path) && sidecars.iter().all(|ext| free(&path.with_extension(ext))) {
            return path;
        }
    }
    unreachable!("positive export suffix")
}

fn content_type_for_extension(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "gif" => "image/gif",
        "png" => "image/png",
        "fcpxml" | "xml" => "application/xml",
        "edl" => "text/plain",
        "otio" => "application/json",
        "srt" => "application/x-subrip",
        "vtt" => "text/vtt",
        "zip" | "plasticproj" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn is_hex_32(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn random_hex_32() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = fs::File::open("/dev/urandom") {
        use std::io::Read as _;
        let _ = file.read_exact(&mut bytes);
    }
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_project() -> Project {
        serde_json::from_value(json!({
            "id": "demo",
            "name": "Demo Project",
            "canvas": { "width": 1920, "height": 1080, "fps": 30, "sample_rate": 48000 },
            "media": {},
            "tracks": [{
                "id": "v1",
                "name": "Video",
                "kind": "video",
                "visible": true,
                "muted": false,
                "items": [{
                    "id": "c1",
                    "name": "Clip",
                    "type": "text",
                    "text": "Hello",
                    "style": plastic_core::model::TextStyle::default(),
                    "start": "0s",
                    "end": "5s",
                    "look": plastic_core::model::Look::default()
                }]
            }]
        }))
        .unwrap()
    }

    #[test]
    fn clean_output_name_strips_paths_and_unsafe_chars() {
        assert_eq!(clean_output_name("../../secret:cut?.mp4", "Demo"), "secret-cut-.mp4");
        assert_eq!(clean_output_name("...", "Demo"), "Demo-export");
        assert_eq!(clean_output_name("  My Final Cut  ", "Demo"), "My Final Cut");
        assert_eq!(clean_output_name("", ""), "plastic-export");
        assert!(clean_output_name(&"a".repeat(200), "Demo").chars().count() <= MAX_NAME_CHARS);
    }

    #[test]
    fn next_available_path_never_replaces_existing_or_srt() {
        let dir = crate::PreviewCache::new(true).unwrap();
        let first = next_available_path(&dir.path, "cut", "mp4", &["srt"]);
        assert_eq!(first.file_name().unwrap(), "cut.mp4");
        fs::write(&first, b"a").unwrap();
        let second = next_available_path(&dir.path, "cut", "mp4", &["srt"]);
        assert_eq!(second.file_name().unwrap(), "cut-2.mp4");
        fs::write(second.with_extension("srt"), b"captions").unwrap();
        let third = next_available_path(&dir.path, "cut", "mp4", &["srt"]);
        assert_eq!(third.file_name().unwrap(), "cut-3.mp4");
    }

    #[test]
    fn parse_options_rejects_out_of_range_values() {
        let project = test_project();
        assert!(parse_options(&project, &json!({ "destination": "shell" })).is_err());
        assert!(parse_options(&project, &json!({ "format_index": 99 })).is_err());
        assert!(parse_options(&project, &json!({ "format_index": 0, "codec_index": 99 })).is_err());
        assert!(parse_options(&project, &json!({ "size_index": 99 })).is_err());
        assert!(parse_options(&project, &json!({ "aspect_index": 99 })).is_err());
        assert!(parse_options(&project, &json!({ "fps_index": 99 })).is_err());
        assert!(parse_options(&project, &json!({ "quality_index": 99 })).is_err());
        assert!(parse_options(&project, &json!({ "normalize_loudness": true, "target_lufs": -50.0 })).is_err());
        assert!(parse_options(&project, &json!({ "normalize_loudness": true, "target_lufs": 2.0 })).is_err());
        assert!(parse_options(&project, &json!({ "normalize_loudness": true, "peak_dbtp": 3.0 })).is_err());
        assert!(parse_options(&project, &json!({ "destination": "audio", "audio_format": "flac" })).is_err());
        assert!(parse_options(&project, &json!({ "destination": "subtitles", "subtitle_format": "ass" })).is_err());
        assert!(parse_options(&project, &json!({ "preset": "nonexistent" })).is_err());
        assert!(parse_options(&project, &json!({ "gif_size_index": 99 })).is_err());
        assert!(parse_options(&project, &json!({ "range_mode": "custom", "custom_start_flicks": 1000, "custom_end_flicks": 500 })).is_err());

        let ok = parse_options(&project, &json!({
            "destination": "video",
            "preset": "reel",
            "normalize_loudness": true,
            "target_lufs": -14.0,
            "peak_dbtp": -1.0,
            "srt_sidecar": true,
            "burn_captions": false,
        }))
        .unwrap();
        assert_eq!(ok.preset.unwrap().id, "reel");
        assert_eq!(resolved_size(&ok, &project), Some((1080, 1920)));
        assert_eq!(resolved_codec(&ok), Codec::H264);
        assert_eq!(ok.audio_lufs, Some(-14.0));
        assert_eq!(ok.audio_peak_dbtp, Some(-1.0));
        assert!(ok.srt_sidecar);
        assert!(!ok.burn_captions);
    }

    fn flicks(secs: i64) -> i64 { Time::from_millis(secs * 1000).0 }

    fn frames_of(options: Value) -> Result<Option<Range<u64>>> {
        let project = test_project();
        let parsed = parse_options(&project, &options)?;
        span_frames(resolved_span(&parsed, &project)?, &project, 30)
    }

    #[test]
    fn a_range_that_is_not_in_use_never_blocks_an_export() {
        let old = |mode: &str, kind: &str| json!({ "destination": kind, "range_mode": mode,
            "custom_start_flicks": 0, "custom_end_flicks": flicks(60), "gif_start_flicks": 0, "gif_end_flicks": flicks(60) });
        assert_eq!(frames_of(old("entire", "video")).unwrap(), None);
        assert_eq!(frames_of(old("custom", "fcpxml")).unwrap(), None);
        assert_eq!(frames_of(old("custom", "video")).unwrap(), Some(0..150), "cut to the five seconds of the timeline");
        assert!(frames_of(old("entire", "gif")).is_err(), "more than 30 seconds");
        let gone = json!({ "range_mode": "custom", "custom_start_flicks": flicks(8), "custom_end_flicks": flicks(9) });
        assert!(frames_of(gone).is_err(), "nothing left of this range");
        let parsed = parse_options(&test_project(), &old("entire", "video")).unwrap();
        assert!(parsed.settings.video_range.saved.custom.is_some(), "the window still remembers it");
        let gif = parse_options(&test_project(), &json!({ "destination": "gif", "gif_start_flicks": flicks(2), "gif_end_flicks": flicks(20) })).unwrap();
        assert_eq!(gif.settings.gif.range(Time(flicks(5))), (Time(flicks(2)), Time(flicks(5))));
        assert_eq!(frames_of(json!({ "range_mode": "selection", "selection": ["c1"] })).unwrap(), Some(0..150));
        assert!(frames_of(json!({ "range_mode": "selection" })).is_err());
    }

    #[test]
    fn a_check_counts_only_for_what_it_saw() {
        let project = test_project();
        let token = |project: &Project, fps, frames: Option<Range<u64>>| check_token(project, fps, frames.as_ref()).unwrap();
        let seen = token(&project, 30, None);
        assert_eq!(seen, token(&project, 30, None));
        assert_ne!(seen, token(&project, 60, None));
        assert_ne!(seen, token(&project, 30, Some(0..150)));
        let mut edited = project.clone();
        edited.tracks[0].items[0].end = Time(flicks(4));
        assert_ne!(seen, token(&edited, 30, None));
    }

    #[test]
    fn typed_times_take_minutes_and_commas() {
        for (text, secs) in [("12.5", 12.5), ("12,5", 12.5), ("1:05", 65.0), ("1:05,25", 65.25), ("00:01:05", 65.0), (" 7s ", 7.0)] {
            assert_eq!(typed_seconds(text).unwrap(), secs, "{text}");
        }
        for text in ["", "abc", "1:75", "-3", "1:2:3:4"] { assert!(typed_seconds(text).is_err(), "{text}"); }
    }

    #[test]
    fn names_lose_only_a_known_ending() {
        let project = test_project();
        let stem = |options: Value| parse_options(&project, &options).unwrap().stem(&project);
        assert_eq!(stem(json!({ "name": "cut.mp4" })), "cut");
        assert_eq!(stem(json!({ "name": "cut v1.2" })), "cut v1.2");
        assert_eq!(stem(json!({ "name": ".mp4" })), "mp4");
        assert_eq!(stem(json!({})), "Demo Project-export");
        assert_eq!(stem(json!({ "destination": "frame", "frame": 12 })), "frame-12");
    }

    #[test]
    fn typed_size_and_bitrate_win_over_the_lists() {
        let project = test_project();
        let own = parse_options(&project, &json!({ "preset": "reel", "custom_width": 640, "custom_height": 800, "bitrate_mbps": 33 })).unwrap();
        assert_eq!((resolved_size(&own, &project), resolved_bitrate(&own)), (Some((640, 800)), 33));
        assert!(parse_options(&project, &json!({ "custom_width": 641, "custom_height": 800 })).is_err());
        assert!(parse_options(&project, &json!({ "bitrate_mbps": 0 })).is_err());
        assert!(parse_options(&project, &json!({ "subtitle_track": true, "format_index": 3 })).is_err(), "WebM has no such track");
        assert!(parse_options(&project, &json!({ "subtitle_track": true })).is_ok());
    }

    #[test]
    fn copied_media_is_named_from_the_timeline_file() {
        let text = r#"<a src="file://localhost/var/x%20y/My%20cut/My%20cut.media/1-a%20b.mp4"/><p>file://localhost/Users/me/own.mp4</p>"#;
        assert_eq!(relative_media(text, "My cut.media"),
            r#"<a src="My%20cut.media/1-a%20b.mp4"/><p>file://localhost/Users/me/own.mp4</p>"#);
    }

    #[test]
    fn a_wav_header_names_the_samples_it_holds() {
        let dir = crate::PreviewCache::new(true).unwrap();
        let path = dir.path.join("a.wav");
        write_wav(&path, &[0.5, -0.5, 0.25, -0.25], 48_000).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 58 + 16);
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize, bytes.len() - 8);
        assert_eq!(bytes[54..58], 16_u32.to_le_bytes());
        assert_eq!(bytes[58..62], 0.5_f32.to_le_bytes());
    }

    #[test]
    fn records_keep_failures_forget_replaced_files_and_guard_other_folders() {
        let root = crate::PreviewCache::new(true).unwrap();
        let dir = root.path.join("demo.plastic");
        ensure_exports_dir(&dir).unwrap();
        let record = |name: &str, folder: &str| ExportRecord {
            id: random_hex_32(), name: name.into(), kind: "video".into(), extension: "mp4".into(), folder: folder.into(), size: 3, ..Default::default()
        };
        fs::write(dir.join(EXPORTS_DIR).join("cut.mp4"), b"one").unwrap();
        fs::write(root.path.join("cut.mp4"), b"two").unwrap();
        let old = add_record("p", &dir, record("cut.mp4", PROJECT_FOLDER)).unwrap();
        let new = add_record("p", &dir, record("cut.mp4", PROJECT_FOLDER)).unwrap();
        let beside = add_record("p", &dir, record("cut.mp4", "beside")).unwrap();
        for _ in 0..12 { add_record("p", &dir, ExportRecord { error: Some("no".into()), ..record("cut.mp4", PROJECT_FOLDER) }).unwrap(); }
        let ids = |records: &[ExportRecord]| records.iter().filter(|r| r.error.is_none()).map(|r| r.id.clone()).collect::<Vec<_>>();
        let live = load_live_records("p", &dir);
        assert_eq!(ids(&live), [beside.id.clone(), new.id.clone()], "{} was replaced", old.id);
        assert_eq!(live.len(), 12);
        assert!(new.can_save_to_photos && !live[0].can_save_to_photos);
        fs::write(root.path.join("cut.mp4"), b"another file by now").unwrap();
        assert_eq!(ids(&load_live_records("p", &dir)), [new.id]);
    }

    #[test]
    fn photos_gets_only_what_it_can_import() {
        assert!(fits_photos("video", "mp4") && fits_photos("video", "mov") && fits_photos("frame", "png"));
        assert!(!fits_photos("video", "mkv") && !fits_photos("video", "webm") && !fits_photos("audio", "wav"));
    }

    #[test]
    fn one_export_at_a_time_for_each_project() {
        let first = Running::claim("one-at-a-time", json!({})).unwrap();
        assert!(Running::claim("one-at-a-time", json!({})).is_err());
        assert!(Running::claim("one-at-a-time-2", json!({})).is_ok());
        drop(first);
        assert!(Running::claim("one-at-a-time", json!({})).is_ok());
    }

    #[test]
    fn contained_export_file_blocks_traversal_and_symlinks() {
        let dir = crate::PreviewCache::new(true).unwrap();
        let exports = dir.path.join("exports");
        fs::create_dir(&exports).unwrap();
        let outside = dir.path.join("secret.mp4");
        fs::write(&outside, b"nope").unwrap();
        let good = exports.join("ok.mp4");
        fs::write(&good, b"ok").unwrap();
        let link = exports.join("link.mp4");
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        assert!(contained_export_file(&exports, "ok.mp4").is_some());
        assert!(contained_export_file(&exports, "../secret.mp4").is_none());
        assert!(contained_export_file(&exports, "a/b.mp4").is_none());
        assert!(contained_export_file(&exports, "link.mp4").is_none());
        assert!(!valid_log_name("../project.json"));
        assert!(valid_log_name("export-123-456.log"));
    }

    #[test]
    fn failed_export_record_never_resolves_or_deletes_an_existing_export_file() {
        let root = crate::PreviewCache::new(true).unwrap();
        let dir = root.path.join("demo.plastic");
        test_project().save_new(&dir).unwrap();
        ensure_exports_dir(&dir).unwrap();
        let good_file = dir.join(EXPORTS_DIR).join("cut.mp4");
        fs::write(&good_file, b"good-video").unwrap();
        let good = add_record("p", &dir, ExportRecord {
            id: random_hex_32(), name: "cut.mp4".into(), kind: "video".into(), extension: "mp4".into(),
            folder: PROJECT_FOLDER.into(), size: 10, ..Default::default()
        }).unwrap();
        let failed = add_record("p", &dir, ExportRecord {
            id: random_hex_32(), name: "cut.mp4".into(), kind: "video".into(), extension: "mp4".into(),
            folder: PROJECT_FOLDER.into(), error: Some("encoder failed".into()), ..Default::default()
        }).unwrap();
        assert!(record_file(&dir, &good).is_some());
        assert!(record_file(&dir, &failed).is_none());

        let remote = Arc::new(Remote {
            state: root.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        lock(&remote.sessions).insert("p".into(), Arc::new(session::Session::open("p", &dir).unwrap()));
        delete(&remote, &json!({"project": "p", "id": failed.id})).unwrap();
        assert!(good_file.is_file(), "deleting a failed record must not remove the earlier export");
    }

    #[test]
    fn staged_publish_does_not_overwrite_when_replace_is_false_and_mix_rejects_huge_wav() {
        let dir = crate::PreviewCache::new(true).unwrap();
        let target = dir.path.join("out.mp4");
        fs::write(&target, b"original").unwrap();
        let staged = Staged(dir.path.join(".staged.mp4"));
        fs::write(&staged.0, b"replacement").unwrap();
        assert!(staged.publish(&target, false).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        staged.publish(&target, true).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"replacement");

        let huge_end = (MAX_MASTERED_WAV_BYTES as u64 / 8) + 1;
        let err = mix(&[], &|_| None, 0..huge_end, 48_000, &Cancel::new()).unwrap_err();
        assert!(err.to_string().contains("too long"));
    }
}

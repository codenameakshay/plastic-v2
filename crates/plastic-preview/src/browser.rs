//! Background thumbnail and waveform cache. Media identity includes file metadata.
use super::*;
use crate::chrome::{SidePanel, flex_row, heading, short_time, text_button};
use crate::f4_layouts::{LayoutChoice, slot_media};
use crate::icons::Icon;
use crate::media_details::{
    Decoder, DetailDisk, Envelope, FILM_CAPACITY, FilmKey, MAX_PEAKS, PEAK_FILE_LIMIT, Peaks,
    decode_envelope, film_times, read_cache, render_png,
};
use crate::theme as t;
use gpui::{AnyElement, Pixels, canvas, point};
use plastic_core::layout::Preset;
use plastic_core::model::{Content, Gain, Item, Look, MediaKind, TextAlign, TextStyle, TrackKind};
use plastic_core::time::Time;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

#[cfg(test)]
#[path = "f4_preset_tests.rs"]
mod f4_preset_tests;

#[derive(Default)]
pub struct Asset {
    pub thumbnail: Option<Arc<RenderImage>>,
    pub levels: Envelope,
}

enum AssetStatus {
    Preview,
    Complete,
    Failed,
    Cancelled,
}

type AssetResult = (String, String, Asset, AssetStatus, bool);

fn request_library_import<T>(choose: impl FnOnce(gpui::PathPromptOptions) -> T) -> T {
    choose(gpui::PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some("Add media".into()),
    })
}

#[test]
fn u6d_library_import_requests_multiple_files_not_directories() {
    let mut requests = Vec::new();
    request_library_import(|options| requests.push(options));
    let [request] = requests.as_slice() else { panic!("expected one native request") };
    assert!(request.files);
    assert!(!request.directories);
    assert!(request.multiple);
    assert_eq!(request.prompt.as_ref().map(|prompt| prompt.as_ref()), Some("Add media"));
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum LibraryFilter {
    #[default]
    All,
    Video,
    Audio,
    Graphics,
    Titles,
    Transitions,
    Looks,
    Layouts,
    LayoutMedia,
}

impl LibraryFilter {
    fn title(self) -> &'static str {
        match self {
            Self::All => "Library",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Graphics => "Graphics",
            Self::Titles => "Text & Typography",
            Self::Transitions => "Transitions",
            Self::Looks => "Effects",
            Self::Layouts => "Layout",
            Self::LayoutMedia => "From library",
        }
    }

    fn matches(self, kind: &MediaKind) -> bool {
        matches!((self, kind),
            (Self::All, _) | (Self::Video, MediaKind::Video { .. })
            | (Self::Audio, MediaKind::Audio { .. })
            | (Self::Graphics, MediaKind::Image { .. } | MediaKind::Code { .. })
        )
    }

    fn catalog(self) -> bool {
        matches!(self, Self::Titles | Self::Transitions | Self::Looks | Self::Layouts | Self::LayoutMedia)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TransitionPreset {
    pub id: &'static str,
    label: &'static str,
    group: &'static str,
}

struct TransitionBadge(TransitionPreset);

impl Render for TransitionBadge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p(px(t::SM)).rounded(px(t::SM)).bg(rgb(t::ACCENT)).text_color(rgb(t::WHITE)).child(self.0.label)
    }
}

fn transition_catalog(query: &str) -> impl Iterator<Item = TransitionPreset> + '_ {
    let query = query.to_lowercase();
    panels::transition_groups().iter().flat_map(move |&(group, presets)| {
        let query = query.clone();
        presets.iter().filter_map(move |&(id, label)| {
            catalog_matches(&query, &[group, id, label]).then_some(TransitionPreset { id, label, group })
        })
    })
}

#[test]
fn u6d_transition_catalog_applies_a_filtered_preset_only_to_its_cut() {
    let preset = transition_catalog("styled missing").next();
    assert!(preset.is_none());
    let mut matches = transition_catalog("stylized film");
    let preset = matches.next().unwrap();
    assert!(matches.next().is_none());
    let clip = |id, start, end| serde_json::json!({"id":id, "name":id, "type":"image", "media":"plate",
        "start":Time::from_millis(start), "end":Time::from_millis(end), "look":Look::default()});
    let mut project = panels::u1_inspector_color::fixture(serde_json::json!([{
        "id":"stills","name":"Stills","kind":"video","visible":true,"muted":false,
        "items":[clip("left",0,1000), clip("right",1000,2000), clip("gap",3000,4000)]
    }]), serde_json::json!({"plate":{"name":"Plate","path":"plate.png","type":"image","width":320,"height":180}}));
    let apply = |project: &Project, at| panels::transition_drop_edit(project, 0, Time::from_millis(at), Time::from_millis(60), preset.id);
    assert!(apply(&project, 2990).is_none());
    let op = apply(&project, 1015).unwrap();
    ops::apply(&mut project, &op).unwrap();
    let look = |index: usize| panels::look_of(&project.tracks[0].items[index]).unwrap();
    let outgoing = look(0).transition_out.as_ref().unwrap();
    assert_eq!(outgoing.preset, "film-burn");
    assert_eq!(look(1).transition_in.as_ref(), Some(outgoing));
    assert!(look(0).transition_in.is_none() && look(1).transition_out.is_none() && look(2).transition_in.is_none());
    project.tracks[0].locked = true;
    assert!(apply(&project, 1000).is_none());
}

#[derive(Clone, Copy)]
pub(crate) struct TitlePreset {
    pub(crate) name: &'static str,
    pub(crate) text: &'static str,
    pub(crate) family: &'static str,
    pub(crate) size: f32,
    pub(crate) weight: u16,
    pub(crate) y: f32,
    pub(crate) background: Option<&'static str>,
    pub(crate) search: &'static str,
}

pub(crate) const TITLES: &[TitlePreset] = &[
    TitlePreset { name: "Title", text: "Title", family: "Inter", size: 96., weight: 700, y: 0., background: None, search: "heading" },
    TitlePreset { name: "Lower Third", text: "Name · Role", family: "Inter", size: 54., weight: 600, y: 340., background: Some("#171717"), search: "caption name credits" },
    TitlePreset { name: "Label & Badge", text: "Label", family: "Inter", size: 52., weight: 650, y: 0., background: Some("#234E89"), search: "tag badge" },
    TitlePreset { name: "Quote", text: "“Your quote”", family: "Georgia", size: 72., weight: 400, y: 0., background: None, search: "callout serif" },
    TitlePreset { name: "Bold Impact", text: "Big idea", family: "Inter", size: 132., weight: 900, y: 0., background: None, search: "headline bold" },
    TitlePreset { name: "Minimal", text: "A quiet moment", family: "Inter", size: 56., weight: 400, y: 0., background: None, search: "clean simple" },
];

pub(crate) fn catalog_matches(query: &str, fields: &[&str]) -> bool {
    query.split_whitespace().all(|word| fields.iter().any(|field| field.to_lowercase().contains(word)))
}

fn title_catalog(query: &str) -> impl Iterator<Item = TitlePreset> + '_ {
    let query = query.to_lowercase();
    TITLES.iter().copied().filter(move |preset| catalog_matches(&query, &[preset.name, preset.family, preset.search]))
}

impl TitlePreset {
    fn card(self) -> gpui::Div {
        let background = self.background.and_then(|c| u32::from_str_radix(&c[1..], 16).ok());
        div().size_full().px(px(t::XS)).flex().justify_center()
            .when(self.y > 0., |tile| tile.items_end().pb(px(5.)))
            .when(self.y == 0., |tile| tile.items_center())
            .bg(rgb(0x171923)).child(div().truncate().font_family(self.family)
                .font_weight(gpui::FontWeight(f32::from(self.weight))).text_size(px((self.size * 0.2).clamp(t::META, 24.)))
                .when_some(background, |sample, color| sample.bg(rgb(color)).px(px(3.)).rounded(px(2.)))
                .text_color(rgb(t::WHITE)).child(self.text))
    }
}

impl TransitionPreset {
    fn card(self) -> gpui::Div {
        let (left, right, symbol) = match self.id {
            "dissolve" => (0x404b88, 0x743f85, "◐"),
            "fade" => (0x202436, 0x56628e, "◒"),
            "push" => (0x2a4670, 0x2b707f, "→"),
            "wipe" => (0x245e68, 0x417483, "◧"),
            "zoom" => (0x4b3a76, 0x71509a, "⊞"),
            "fly" => (0x234f79, 0x3e6da6, "↗"),
            "light-leak" => (0x693262, 0xb46d49, "✦"),
            "film-burn" => (0x7b393e, 0xbb5c3d, "◉"),
            "glitch" => (0x54377b, 0x2b7c79, "≋"),
            "chromatic-aberration" => (0x254f85, 0x984572, "◇"),
            "ink-bleed" => (0x293244, 0x684b87, "●"),
            "radial-wipe" => (0x3c4787, 0x865f8c, "◔"),
            "whip-pan" => (0x24506b, 0x4a86a3, "⇉"),
            "spin" => (0x3a3f7d, 0x6a58a8, "↻"),
            "cross-zoom" => (0x43407a, 0x7a5aa0, "⊕"),
            "flash" => (0x6b6540, 0xb5a765, "✺"),
            "pixelate" => (0x2f4f57, 0x5b7f6a, "▦"),
            "iris" => (0x2d3f66, 0x5f7dae, "◎"),
            "clock-wipe" => (0x35506a, 0x6a7f9a, "◴"),
            "blinds" => (0x3b4a55, 0x6d8290, "▤"),
            "luma-wipe" => (0x4a4a4a, 0xc9c9b8, "◐"),
            "ripple" => (0x1f5a70, 0x4fa3b5, "≈"),
            "page-curl" => (0x6a5f4c, 0xd8cdb4, "◥"),
            _ => (0x33453d, 0x637d52, "▧"),
        };
        div().size_full().relative().flex()
            .child(div().h_full().flex_1().bg(rgb(left)))
            .child(div().h_full().flex_1().bg(rgb(right)))
            .child(div().absolute().inset_0().flex().items_center().justify_center()
                .text_size(t::ui(24.)).text_color(rgb(t::WHITE)).child(symbol))
    }
}

fn catalog_tile(
    width: f32, name: impl Into<gpui::SharedString>, detail: &'static str, visual: impl IntoElement,
) -> gpui::Div {
    div().w(t::ui(width)).flex_none().flex().flex_col().gap(t::ui(t::XS)).p(t::ui(t::XS))
        .rounded(px(t::MD)).border_1().border_color(gpui::rgba(t::BORDER)).bg(rgb(t::SURFACE))
        .child(div().h(t::ui(62.)).rounded(px(t::SM)).overflow_hidden().child(visual))
        .child(div().px(px(3.)).truncate().font_weight(gpui::FontWeight::SEMIBOLD)
            .text_size(t::ui(t::UI)).child(name.into()))
        .child(div().px(px(3.)).truncate().text_size(t::ui(t::META))
            .text_color(rgb(t::SECONDARY)).child(detail))
}

fn tile_actions() -> gpui::Div {
    flex_row().flex_wrap().gap(px(t::XS))
}

fn tile_button(id: impl Into<gpui::ElementId>, label: &'static str) -> gpui::Stateful<gpui::Div> {
    t::keyboard_button(text_button(id, label).px(px(t::XS)).h(t::ui(22.)).text_size(t::ui(t::META)))
}

pub(crate) fn title_insert(project: &Project, at: Time, preset: TitlePreset) -> Op {
    let end = at + Time::from_millis(3000);
    let mut ops = Vec::new();
    let track = project.tracks.iter().find(|track| {
        track.id == "titles" && !track.locked && track.kind == TrackKind::Video
            && track.items.iter().all(|item| item.end <= at || item.start >= end)
    }).map(|track| track.id.clone()).unwrap_or_else(|| {
        let id = std::iter::once("titles".to_owned()).chain((2..).map(|n| format!("titles-{n}")))
            .find(|id| !project.tracks.iter().any(|track| track.id == *id)).expect("free title track");
        ops.push(Op::AddTrack { id: id.clone(), name: "Titles".into(), kind: TrackKind::Video, index: 0 });
        id
    });
    let style = TextStyle { font_family: preset.family.into(), font_size: preset.size, font_weight: preset.weight,
        align: TextAlign::Center, italic: preset.family == "Georgia", background_color: preset.background.map(str::to_owned),
        background_padding: preset.background.map(|_| 14.), ..TextStyle::default() };
    let mut look = Look::default();
    look.transform.y = preset.y;
    let item = Item { id: String::new(), name: preset.name.into(), start: at, end,
        content: Content::Text { text: preset.text.into(), style, look }, hidden: false,
        z_index: 0., unsupported: Default::default() };
    ops.push(Op::Insert { track, item: Box::new(item) });
    Op::Batch { ops }
}

#[test]
fn u6d_title_catalog_search_inserts_the_chosen_style_at_the_playhead() {
    let mut project = crate::panels::u1_inspector_color::fixture(serde_json::json!([]), serde_json::json!({}));
    let mut matches = title_catalog("inter lower");
    let preset = matches.next().unwrap();
    assert!(matches.next().is_none());
    assert!(title_catalog("nonexistent").next().is_none());
    let op = title_insert(&project, Time::from_millis(500), preset);
    ops::apply(&mut project, &op).unwrap();
    let item = &project.tracks[0].items[0];
    assert_eq!(item.name, "Lower Third");
    assert_eq!(item.start, Time::from_millis(500));
    assert_eq!(item.end, Time::from_millis(3500));
    let Content::Text { text, style, look } = &item.content else { panic!("title lost") };
    assert_eq!(text, "Name · Role");
    assert_eq!(style.font_size, 54.);
    assert_eq!(style.background_color.as_deref(), Some("#171717"));
    assert_eq!(look.transform.y, 340.);
}

fn library_wave(levels: &Envelope) -> impl IntoElement {
    let values = levels.card_wave();
    canvas(|_, _, _| (), move |bounds: Bounds<Pixels>, (), window, _| {
        let center = bounds.origin.y + bounds.size.height / 2.;
        let step = bounds.size.width / values.len() as f32;
        for (n, level) in values.iter().copied().enumerate().filter(|(_, level)| *level > 0.) {
            let h = bounds.size.height * (level * 0.42);
            let x = bounds.origin.x + step * (n as f32 + 0.2);
            let size = size(step * 0.6, h);
            window.paint_quad(gpui::fill(Bounds { origin: point(x, center - h), size }, rgb(t::WAVEFORM)));
            window.paint_quad(gpui::fill(Bounds { origin: point(x, center), size }, rgb(t::WAVEFORM_SHADOW)));
        }
    }).size_full()
}
pub struct MediaCache {
    decoder: Decoder,
    requested: BTreeMap<String, String>,
    in_flight: BTreeMap<String, String>,
    retry_after: BTreeMap<String, Instant>,
    jobs: BTreeMap<String, (PathBuf, bool, bool)>,
    pub assets: BTreeMap<String, Asset>,
    pub missing: BTreeSet<String>,
    failed_previews: BTreeSet<String>,
    used: BTreeSet<String>,
    pending: std::collections::VecDeque<String>,
    peaks_per_asset: usize,
    thumbnail_age: std::collections::VecDeque<String>,
    visible_cards: BTreeSet<String>,
    retired: Vec<Arc<RenderImage>>,
    tx: Option<Sender<AssetJob>>,
    rx: Receiver<AssetResult>,
    worker: Option<std::thread::JoinHandle<()>>,
}

struct AssetJob {
    id: String,
    key: String,
    path: PathBuf,
    visual: bool,
    audible: bool,
    peaks_per_asset: usize,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CutThumbKey {
    path: PathBuf,
    fingerprint: String,
    at: plastic_core::time::Time,
}

#[derive(Default)]
pub(super) struct CutThumbnails {
    images: BTreeMap<CutThumbKey, Option<Arc<RenderImage>>>,
    pending: Option<PendingCutThumb>,
}

struct PendingCutThumb {
    key: CutThumbKey,
    result: Receiver<Option<Arc<RenderImage>>>,
}

impl CutThumbnails {
    pub(super) fn refresh(&mut self, visible: Vec<CutThumbKey>, window: &mut Window) -> bool {
        let mut redraw = false;
        self.images.retain(|key, image| {
            if visible.contains(key) {
                return true;
            }
            if let Some(image) = image.take() {
                let _ = window.drop_image(image);
                redraw = true;
            }
            false
        });
        if let Some(pending) = &self.pending {
            let image = match pending.result.try_recv() {
                Ok(image) => image,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => return redraw,
            };
            if visible.contains(&pending.key) {
                redraw |= image.is_some();
                self.images.insert(pending.key.clone(), image);
            }
            self.pending = None;
        }
        if let Some(key) = visible.into_iter().find(|key| !self.images.contains_key(key)) {
            let (tx, rx) = channel();
            let request = key.clone();
            if std::thread::Builder::new().name("plastic-cut-thumbnail".into()).spawn(move || {
                let _ = tx.send(cut_thumbnail(&request).ok());
            }).is_ok() {
                self.pending = Some(PendingCutThumb { key, result: rx });
            } else {
                self.images.insert(key, None);
            }
        }
        redraw
    }
}

fn cut_thumbnail(key: &CutThumbKey) -> Result<Arc<RenderImage>> {
    const SIZE: (u32, u32) = (112, 64);
    let image = image::RgbaImage::from_raw(SIZE.0, SIZE.1, to_bgra(&source_still(&key.path, key.at, SIZE)?))
        .context("invalid cut thumbnail pixels")?;
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(image)])))
}

/// One source frame, fitted into `size`, as RGBA.
pub(crate) fn source_still(path: &Path, at: Time, size: (u32, u32)) -> Result<Vec<u8>> {
    use plastic_render::gpu::{Compositor, DrawLayer, Pixels};
    let mut source = plastic_media::video::VideoSource::open(path)?;
    let frame = source.frame_at(at)?;
    let rgba = Compositor::new(size.0, size.1)?.render(&[DrawLayer {
        key: "cut-endpoint", version: 0, fit: true, nudge_y: 0., alpha: 1.,
        pixels: Pixels::video(source.width, source.height, &frame, source.hlg),
        look: &Default::default(), fx: Default::default(),
    }])?.to_vec();
    Ok(rgba)
}

pub(crate) fn fingerprint(path: &Path) -> (String, bool) {
    let metadata = std::fs::metadata(path).ok();
    let mut input = format!(
        "{}:{:?}:{:?}",
        path.display(),
        metadata.as_ref().map(|m| m.len()),
        metadata.as_ref().and_then(|m| m.modified().ok())
    );
    #[cfg(unix)]
    if let Some(metadata) = &metadata {
        use std::fmt::Write;
        use std::os::unix::fs::MetadataExt;
        let _ = write!(input, ":{}:{}:{}:{}", metadata.dev(), metadata.ino(), metadata.ctime(), metadata.ctime_nsec());
    }
    (plastic_core::merge::revision(input.as_bytes()), metadata.is_none_or(|m| !m.is_file()))
}

const ASSET_RETRY_BACKOFF: Duration = Duration::from_secs(2);
const THUMBNAIL_CAPACITY: usize = 128;

fn retry_due(failed_at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(failed_at) >= ASSET_RETRY_BACKOFF
}

impl MediaCache {
    pub fn new(dir: &Path) -> Self {
        let cache = dir.join(".plastic/media");
        let decoder = Decoder::default();
        let worker = decoder.clone();
        let (tx, jobs) = channel::<AssetJob>();
        let (results, rx) = channel();
        let worker = std::thread::spawn(move || {
            let mut disk = DetailDisk::new(cache.clone(), 64 * 1024 * 1024);
            while let Ok(AssetJob { id, key, path, visual, audible, peaks_per_asset }) = jobs.recv() {
                if worker.blocked() { break; }
                let _ = std::fs::create_dir_all(&cache);
                let mut cancelled = worker.blocked();
                let mut thumbnail = None;
                if visual {
                    let hlg_png = cache.join(format!("{key}-hlg.png"));
                    thumbnail = read_cache(&hlg_png, 64 * 1024).and_then(|bytes| render_png(&bytes));
                    if thumbnail.is_none() && !cancelled {
                        let hlg_size = crate::media_details::probe_hlg_size(&path);
                        let png = if hlg_size.is_some() {
                            hlg_png
                        } else {
                            cache.join(format!("{key}.png"))
                        };
                        if hlg_size.is_none() {
                            thumbnail = read_cache(&png, 64 * 1024).and_then(|bytes| render_png(&bytes));
                        }
                        if thumbnail.is_none() && !worker.blocked() {
                            let (bytes, stopped) = crate::media_details::extract_thumbnail_png(
                                &worker, &path, None, 128, 72, false, hlg_size,
                            );
                            cancelled = stopped;
                            if let Some(bytes) = bytes {
                                thumbnail = render_png(&bytes);
                                if thumbnail.is_some() {
                                    let temp = cache.join(format!("{key}.{}.tmp.png", std::process::id()));
                                    if std::fs::write(&temp, &bytes).and_then(|()| std::fs::rename(&temp, &png)).is_ok() {
                                        disk.record(png);
                                    } else {
                                        let _ = std::fs::remove_file(temp);
                                    }
                                }
                            }
                        } else if thumbnail.is_none() {
                            cancelled = true;
                        }
                    }
                }
                let levels_file = cache.join(format!("{key}.peaks.json"));
                let mut peaks = audible.then(|| read_cache(&levels_file, PEAK_FILE_LIMIT))
                    .flatten().and_then(|bytes| serde_json::from_slice::<(usize, Vec<f32>)>(&bytes).ok())
                    .map(|(bins_per_level, levels)| Peaks { bins_per_level, levels })
                    .filter(Peaks::valid);
                if audible && peaks.is_none() && thumbnail.is_some()
                    && results.send((
                        id.clone(), key.clone(), Asset { thumbnail: thumbnail.clone(), levels: Envelope::default() }, AssetStatus::Preview, path.is_file(),
                    )).is_err()
                {
                    break;
                }
                if audible && peaks.is_none() && !cancelled {
                    let (decoded, stopped) = decode_envelope(&worker, &path);
                    cancelled = stopped;
                    peaks = decoded.filter(Peaks::valid);
                    if let Some(peaks) = &peaks
                        && app::atomic_json(&levels_file, &serde_json::json!([peaks.bins_per_level, peaks.levels])).is_ok()
                    {
                        disk.record(levels_file);
                    }
                }
                let state = if cancelled {
                    AssetStatus::Cancelled
                } else if (!visual || thumbnail.is_some()) && (!audible || peaks.is_some()) {
                    AssetStatus::Complete
                } else {
                    AssetStatus::Failed
                };
                let levels = peaks.map_or_else(Envelope::default, |mut peaks| {
                    peaks.fit(peaks_per_asset);
                    Envelope::new(peaks)
                });
                if results
                    .send((id, key, Asset { thumbnail, levels }, state, path.is_file()))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            decoder,
            requested: BTreeMap::new(),
            in_flight: BTreeMap::new(),
            retry_after: BTreeMap::new(),
            jobs: BTreeMap::new(),
            assets: BTreeMap::new(),
            missing: BTreeSet::new(),
            failed_previews: BTreeSet::new(),
            used: BTreeSet::new(),
            pending: Default::default(),
            peaks_per_asset: MAX_PEAKS,
            thumbnail_age: Default::default(),
            visible_cards: Default::default(),
            retired: Vec::new(),
            tx: Some(tx),
            rx,
            worker: Some(worker),
        }
    }

    pub fn update(&mut self, project: &Project, dir: &Path) -> bool {
        // Called after edits/reloads rather than at playback rate.
        self.used = project.tracks.iter().flat_map(|track| &track.items)
            .flat_map(|item| item.content.media_sources().map(str::to_owned)).collect();
        let valid = |id: &String| project.media.get(id).is_some_and(|m| !matches!(m.kind, MediaKind::Code { .. }));
        self.requested.retain(|id, _| valid(id));
        self.jobs.retain(|id, _| valid(id));
        self.retry_after.retain(|id, _| valid(id));
        self.failed_previews.retain(|id| valid(id));
        self.assets.retain(|id, asset| {
            let present = valid(id);
            if !present {
                self.retired.extend(asset.thumbnail.take());
            }
            present
        });
        let mut media: Vec<_> = project.media.iter()
            .filter(|(_, media)| !matches!(media.kind, MediaKind::Code { .. })).collect();
        media.sort_by_key(|(_, media)| media_order(&media.kind));
        self.pending.clear();
        self.missing.clear();
        let audible_count = media.iter().filter(|(_, media)| matches!(media.kind,
            MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }
        )).count();
        let budget = 1 << (1_048_576 / audible_count.max(1)).clamp(2, MAX_PEAKS).ilog2();
        let budget_changed = budget != self.peaks_per_asset;
        self.peaks_per_asset = budget;
        for (id, media) in media {
            let Some(path) = project.media_path(dir, id) else {
                self.missing.insert(id.clone());
                continue;
            };
            let visual = matches!(
                media.kind,
                MediaKind::Video { .. } | MediaKind::Image { .. }
            );
            let audible = matches!(
                media.kind,
                MediaKind::Video {
                    has_audio: true,
                    ..
                } | MediaKind::Audio { .. }
            );
            let (file, missing) = fingerprint(&path);
            if missing {
                self.missing.insert(id.clone());
            }
            let key = plastic_core::merge::revision(format!("{file}:{visual}:{audible}").as_bytes());
            if self.requested.get(id) == Some(&key) && !(audible && budget_changed) {
                if !self.assets.contains_key(id) && !self.retry_after.contains_key(id) {
                    self.pending.push_back(id.clone());
                }
                continue;
            }
            self.requested.insert(id.clone(), key.clone());
            if let Some(asset) = self.assets.remove(id) {
                self.retired.extend(asset.thumbnail);
            }
            self.retry_after.remove(id);
            self.failed_previews.remove(id);
            self.jobs.insert(id.clone(), (path, visual, audible));
            self.pending.push_back(id.clone());
        }
        self.thumbnail_age.retain(|id| self.assets.get(id).is_some_and(|asset| asset.thumbnail.is_some()));
        self.schedule();
        !self.retired.is_empty()
    }

    pub fn block(&self, blocked: bool) {
        self.decoder.block(blocked);
    }

    pub(crate) fn stop(&mut self) {
        self.block(true);
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub fn drain(&mut self, mut evict: impl FnMut(Arc<RenderImage>)) -> bool {
        let mut changed = false;
        while let Ok((id, key, mut asset, status, source_present)) = self.rx.try_recv() {
            if !matches!(status, AssetStatus::Preview) && self.in_flight.get(&id) == Some(&key) {
                self.in_flight.remove(&id);
            }
            if self.requested.get(&id) == Some(&key)
                && asset.levels.len() <= self.peaks_per_asset
                && self.jobs.get(&id).is_some_and(|(_, visual, audible)| {
                    (*visual || asset.thumbnail.is_none()) && (*audible || asset.levels.is_empty())
                })
            {
                if !matches!(status, AssetStatus::Cancelled) {
                    changed |= if source_present { self.missing.remove(&id) } else { self.missing.insert(id.clone()) };
                }
                if matches!(status, AssetStatus::Complete) || asset.thumbnail.is_some() || !asset.levels.is_empty() {
                    if let Some(old) = self.assets.get_mut(&id) {
                        if old.thumbnail.is_some() {
                            asset.thumbnail = old.thumbnail.take();
                        }
                        if asset.levels.is_empty() {
                            asset.levels = std::mem::take(&mut old.levels);
                        }
                    }
                    self.store_asset(&id, asset);
                    changed = true;
                }
                match status {
                    AssetStatus::Preview => {}
                    AssetStatus::Complete => {
                        self.retry_after.remove(&id);
                        changed |= self.failed_previews.remove(&id);
                    }
                    AssetStatus::Failed => {
                        changed |= self.failed_previews.insert(id.clone());
                        self.retry_after.insert(id, Instant::now());
                    }
                    AssetStatus::Cancelled => { self.retry_after.insert(id, Instant::now() - ASSET_RETRY_BACKOFF); }
                }
            }
        }
        self.retired.drain(..).for_each(&mut evict);
        self.schedule();
        changed
    }

    fn store_asset(&mut self, id: &str, asset: Asset) {
        if asset.thumbnail.is_some() && !self.assets.get(id).is_some_and(|old| old.thumbnail.is_some()) {
            self.thumbnail_age.retain(|old| old != id);
            self.thumbnail_age.push_back(id.to_owned());
        }
        self.assets.insert(id.to_owned(), asset);
        if self.thumbnail_age.len() > THUMBNAIL_CAPACITY {
            let slot = self.thumbnail_age.iter().position(|old| !self.visible_cards.contains(old)).unwrap_or(0);
            if let Some(old) = self.thumbnail_age.remove(slot)
                && let Some(asset) = self.assets.get_mut(&old)
            {
                self.retired.extend(asset.thumbnail.take());
            }
        }
    }

    fn visible_preview_miss(&self, now: Instant) -> Option<String> {
        self.visible_cards.iter().find(|id| {
            self.jobs.get(*id).is_some_and(|(_, visual, audible)| {
                let asset = self.assets.get(*id);
                *visual && asset.is_none_or(|a| a.thumbnail.is_none())
                    || *audible && asset.is_none_or(|a| a.levels.is_empty())
            })
                && self.retry_after.get(*id).is_none_or(|at| retry_due(*at, now))
        }).cloned()
    }

    fn schedule(&mut self) {
        if !self.in_flight.is_empty() || self.decoder.blocked() {
            return;
        }
        let now = Instant::now();
        let pick = self.visible_preview_miss(now)
            .or_else(|| std::iter::from_fn(|| self.pending.pop_front())
                .find(|id| !self.assets.contains_key(id) && !self.retry_after.contains_key(id)))
            .or_else(|| self.retry_after.iter()
                .find(|(_, at)| retry_due(**at, now))
                .map(|(id, _)| id.clone()));
        let Some(id) = pick else { return };
        let Some((path, visual, audible)) = self.jobs.get(&id).cloned() else { return };
        let key = self.requested[&id].clone();
        if self.tx.as_ref().is_some_and(|tx| tx.send(AssetJob {
            id: id.clone(), key: key.clone(), path, visual, audible, peaks_per_asset: self.peaks_per_asset,
        }).is_ok()) {
            self.retry_after.remove(&id);
            self.in_flight.insert(id, key);
        } else {
            self.retry_after.insert(id, now);
        }
    }
}

impl Drop for MediaCache {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) fn place_browser_media(
    project: &mut Project,
    id: &str,
    media: plastic_core::model::Media,
    at: plastic_core::time::Time,
    fps: u32,
) -> Result<Option<String>> {
    let (content, len) = match media.kind {
        MediaKind::Video {
            duration,
            has_audio,
            ..
        } => (
            Content::Video {
                audio_source: None,
                media: id.into(),
                src_in: plastic_core::time::Time::ZERO,
                audio: has_audio.then_some(Gain::UNITY),
                look: Default::default(),
                speed: Default::default(),
            },
            duration,
        ),
        MediaKind::Audio { duration } => (
            Content::Audio {
                media: id.into(),
                src_in: plastic_core::time::Time::ZERO,
                gain: Gain::UNITY,
                speed: Default::default(),
            },
            duration,
        ),
        MediaKind::Image { .. } => (
            Content::Image {
                media: id.into(),
                look: Default::default(),
            },
            plastic_core::time::Time::from_millis(5000),
        ),
        MediaKind::Code { .. } => (
            Content::Code {
                media: id.into(),
                src_in: plastic_core::time::Time::ZERO,
                look: Default::default(),
            },
            plastic_core::time::Time::from_millis(5000),
        ),
    };
    let kind = content.track_kind();
    let track = if let Some(track) = project.tracks.iter().find(|t| t.kind == kind && !t.locked) {
        track.id.clone()
    } else {
        let stem = if kind == TrackKind::Audio {
            "audio"
        } else {
            "video"
        };
        let id = (1..)
            .map(|n| format!("{stem}-{n}"))
            .find(|id| !project.tracks.iter().any(|t| &t.id == id))
            .context("track id")?;
        ops::apply(
            project,
            &Op::AddTrack {
                id: id.clone(),
                name: stem.into(),
                kind,
                index: usize::MAX,
            },
        )?;
        id
    };
    let item = Item {
        id: String::new(),
        name: media.name,
        start: at,
        end: at + len.max(plastic_core::time::Time::of_frame(1, fps)),
        content,
        hidden: false,
        z_index: 0.,
        unsupported: Default::default(),
    };
    ops::apply(
        project,
        &Op::Insert {
            track,
            item: Box::new(item),
        },
    )
}

type EffectLayer = Rc<dyn Fn(&Project, Time, Option<&str>) -> Option<(Op, Time, String)>>;

pub(crate) fn color_grade_layer(project: &Project, at: Time) -> Option<Op> {
    let base = project.tracks.iter().enumerate()
        .filter(|(_, track)| track.visible)
        .flat_map(|(order, track)| track.items.iter().map(move |item| (order, item)))
        .filter(|(_, item)| !item.hidden && item.start <= at && at < item.end
            && matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Code { .. }
                | Content::Text { .. } | Content::Shader(_)))
        .min_by_key(|(order, _)| *order);
    let end = base.map_or(at + Time::from_secs_ms(10.), |(_, item)| item.end);
    let end = end.max(at + Time::of_frame(1, project.canvas.fps));
    let item = Item {
        id: String::new(), name: "Color grade".into(), start: at, end,
        content: Content::Adjustment { grade: Default::default(), effects: Vec::new() },
        hidden: false, z_index: 0., unsupported: Default::default(),
    };
    let reusable = base.and_then(|(base_order, _)| project.tracks.iter().enumerate()
        .find(|(order, track)| *order < base_order && track.kind == TrackKind::Adjustment
            && track.visible && !track.muted && !track.locked
            && !track.items.iter().any(|existing| existing.start < end && at < existing.end))
        .map(|(_, track)| track.id.clone()));
    let track = reusable.or_else(|| (1..).map(|n| format!("color-grade-{n}"))
        .find(|id| !project.tracks.iter().any(|track| &track.id == id)))?;
    let mut ops = Vec::new();
    if !project.tracks.iter().any(|existing| existing.id == track) {
        ops.push(Op::AddTrack { id: track.clone(), name: "Color grade".into(), kind: TrackKind::Adjustment, index: 0 });
    }
    ops.push(Op::Insert { track, item: Box::new(item) });
    Some(Op::Batch { ops })
}

#[cfg(test)]
mod color_grade_layer_tests {
    use super::*;

    #[test]
    fn color_grade_layer_spans_from_playhead_to_active_picture_end() {
        let mut project = crate::panels::u1_inspector_color::fixture(serde_json::json!([{
            "id":"picture", "name":"Picture", "kind":"video", "visible":true, "muted":false,
            "items":[{"id":"shot", "name":"Shot", "type":"image", "media":"shot",
                "start":0, "end":plastic_core::time::Time::from_millis(4000), "look":plastic_core::model::Look::default()}]
        }]), serde_json::json!({"shot":{"name":"Shot","path":"shot.png","type":"image","width":320,"height":180}}));
        let op = color_grade_layer(&project, Time::from_millis(1250)).unwrap();
        let id = ops::apply(&mut project, &op).unwrap().unwrap();
        let (track, index) = ops::find(&project, &id).unwrap();
        assert_eq!(project.tracks[track].kind, TrackKind::Adjustment);
        let item = &project.tracks[track].items[index];
        assert_eq!((item.start, item.end), (Time::from_millis(1250), Time::from_millis(4000)));
        assert!(matches!(item.content, Content::Adjustment { .. }));
    }
}

impl Preview {
    pub(super) fn cut_thumb_key(&self, item: &Item, outgoing: bool) -> Option<CutThumbKey> {
        let (media, at) = u1_inspector_preview::source_endpoint(item, outgoing, self.fps)?;
        self.video_thumb_key(media, at)
    }

    pub(super) fn video_thumb_key(&self, media: &str, at: Time) -> Option<CutThumbKey> {
        let fingerprint = self.media_cache.requested.get(media)?.clone();
        let (path, ..) = self.media_cache.jobs.get(media)?;
        Some(CutThumbKey { path: path.clone(), fingerprint, at })
    }

    pub(super) fn cut_thumb_image(&self, item: &Item, outgoing: bool) -> Option<Arc<RenderImage>> {
        if let Content::Image { media, .. } = &item.content {
            return self.asset_thumb_image(media);
        }
        self.video_thumb_image(&self.cut_thumb_key(item, outgoing)?)
    }

    pub(super) fn video_thumb_image(&self, key: &CutThumbKey) -> Option<Arc<RenderImage>> {
        self.cut_thumbnails.images.get(key)?.clone()
    }

    pub(super) fn asset_thumb_image(&self, media: &str) -> Option<Arc<RenderImage>> {
        self.media_cache.assets.get(media)?.thumbnail.clone()
    }

    pub fn waveform_evidence(&self, window_width: f32) -> (usize, usize) {
        let library = self.media_cache.visible_cards.iter().filter(|id| {
            self.media_cache.assets.get(*id).is_some_and(|asset| {
                let wave = asset.levels.card_wave();
                let hi = wave.iter().copied().fold(0., f32::max);
                let lo = wave.iter().copied().fold(1., f32::min);
                hi - lo >= 0.1
            })
        }).count();
        let visible = self.project.tracks.iter().flat_map(|track| &track.items).filter(|item| {
            timeline::clip_pixels(&self.view, item, window_width).is_some()
                && item.content.sound().and_then(|(media, ..)| self.media_cache.assets.get(media))
                    .is_some_and(|asset| !asset.levels.is_empty() && asset.levels.peak(0, asset.levels.len()) > 0.)
        }).count();
        (library, visible)
    }

    pub fn add_browser_media(&mut self, id: &str) {
        let Some(media) = self.project.media.get(id).cloned() else {
            return;
        };
        let at = self.playhead();
        let mut project = self.project.clone();
        let result = place_browser_media(&mut project, id, media, at, self.fps);
        match result {
            Ok(selected) => {
                let lint = graphic_edit::changed_sources(&self.project, &project);
                self.approve_graphic_edit(lint, move |this| {
                    commit_project_edit(
                        &mut this.project, &mut this.selected, &mut this.history, &mut this.future,
                        HistoryState { project, selected },
                    );
                    this.after_edit();
                    this.note = Some("added media at playhead".into());
                });
            }
            Err(e) => {
                self.note = Some(format!("add media failed: {e:#}"));
            }
        }
    }

    pub fn library_rail(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.chrome.panel_open(SidePanel::Library, width);
        let mut rail = div().id("library-rail").w(t::ui(t::RAIL_W)).h_full().flex_none().flex().flex_col()
            .overflow_y_scroll()
            .items_center().gap(t::ui(t::MD)).pt(t::ui(t::LG)).bg(rgb(t::RAIL));
        for (n, (filter, icon, label)) in [
            (LibraryFilter::All, Icon::Library, "Library"),
            (LibraryFilter::Video, Icon::Video, "Video"),
            (LibraryFilter::Audio, Icon::Audio, "Audio"),
            (LibraryFilter::Graphics, Icon::Code, "Graphics"),
            (LibraryFilter::Titles, Icon::Text, "Text & Typography"),
            (LibraryFilter::Transitions, Icon::Split, "Transitions"),
            (LibraryFilter::Looks, Icon::Effects, "Effects"),
            (LibraryFilter::Layouts, Icon::Panel, "Layout"),
        ].into_iter().enumerate() {
            rail = rail.child(self.chrome.measured.target(
                t::keyboard_button(t::icon_control(("library-filter", n), icon,
                    open && self.chrome.library_filter == filter))
                    .tooltip(t::measured_tip(label, &self.chrome.measured)), format!("rail_{n}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let width = f32::from(window.viewport_size().width);
                    let open = !this.chrome.panel_open(SidePanel::Library, width)
                        || this.chrome.library_filter != filter;
                    this.show_library_filter(filter, open, window);
                    cx.notify();
                })));
        }
        rail.child(self.chrome.measured.target(t::icon_button("library-captions", Icon::Caption, "Project transcript", self.panel == Some(panels::Panel::Transcript)), "rail_captions")
            .on_click(cx.listener(|this, _, window, cx| {
                if this.panel != Some(panels::Panel::Transcript) { this.reset_transcript_search(); }
                this.reveal_inspector(panels::Panel::Transcript, window);
                cx.notify();
            })))
    }

    pub(crate) fn show_library_filter(&mut self, filter: LibraryFilter, open: bool, window: &mut Window) {
        if self.chrome.library_filter != filter && (filter.catalog() || self.chrome.library_filter.catalog()) {
            self.chrome.search = editing::TextField::new("", false);
            self.chrome.search_active = false;
        }
        if !open || self.chrome.library_filter != filter {
            self.close_preset_preview(window);
        }
        if !open || filter != LibraryFilter::LayoutMedia {
            self.f4_layout_slot = None;
        }
        self.chrome.set_panel(SidePanel::Library, f32::from(window.viewport_size().width), open);
        self.chrome.library_filter = filter;
    }

    pub(crate) fn add_title(&mut self) {
        self.insert_title_preset(TITLES[0]);
    }

    fn insert_title_preset(&mut self, preset: TitlePreset) {
        let previous = self.selected.clone();
        self.edit(title_insert(&self.project, self.playhead(), preset));
        if self.selected != previous {
            self.selection = self.selected.iter().cloned().collect();
        }
    }

    fn catalog_browser(&self, filter: LibraryFilter, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let card_width = ((self.chrome.layout_width(width) - 2. * t::LG - t::SM) / 2.).max(1.);
        let mut cards = Vec::new();
        let mut motion = None;
        let mut effects: Vec<(&str, Vec<gpui::Div>)> = Vec::new();
        let (hint, empty, description) = match filter {
            LibraryFilter::Titles => {
                for (index, preset) in title_catalog(&self.chrome.search.text).enumerate() {
                    let apply = self.chrome.measured.editor_action(
                        tile_button(("title-catalog", index), "Add"),
                        format!("title_catalog_{index}"), cx, move |this, window, cx| {
                            this.close_preset_preview(window);
                            this.chrome.search_active = false;
                            this.insert_title_preset(preset);
                            cx.notify();
                        });
                    let preview = self.chrome.measured.editor_action(
                        tile_button(("title-preview", index), "Preview"),
                        format!("title_preview_{index}"), cx, move |this, window, cx| {
                            let at = this.playhead();
                            let edit = title_insert(&this.project, at, preset);
                            this.preview_preset(preset.name, Some((edit, at)), "", window, cx);
                            cx.notify();
                        });
                    cards.push(catalog_tile(card_width, preset.name, preset.family, preset.card())
                        .child(tile_actions().child(preview).child(apply)));
                }
                ("Title, lower third, or caption", "No styles match.", "Add and style text")
            }
            LibraryFilter::Transitions => {
                for (index, preset) in transition_catalog(&self.chrome.search.text).enumerate() {
                    let apply = self.chrome.measured.editor_action(
                        tile_button(("transition-catalog", index), "Apply")
                            .tooltip(t::tip("Apply at the playhead on the selected track")),
                        format!("transition_catalog_{}", preset.id), cx, move |this, window, cx| {
                            this.close_preset_preview(window);
                            this.chrome.search_active = false;
                            this.apply_transition_preset_at_playhead(preset);
                            cx.notify();
                        });
                    let preview = self.chrome.measured.editor_action(
                        tile_button(("transition-preview", index), "Preview"),
                        format!("transition_preview_{}", preset.id), cx, move |this, window, cx| {
                            let row = this.selected.as_deref().and_then(|id| ops::find(&this.project, id)).map(|(row, _)| row)
                                .or_else(|| this.layout_track.as_ref().and_then(|id| this.project.tracks.iter().position(|track| &track.id == id)));
                            let tolerance = Time::from_secs_ms(12. / f64::from(this.view.zoom)).min(Time::from_millis(500));
                            let edit = row.and_then(|row| panels::transition_catalog_edit(
                                &this.project, row, this.playhead(), tolerance, preset.id));
                            this.preview_preset(preset.label, edit, "Select a video track and put the playhead on a cut.", window, cx);
                            cx.notify();
                        });
                    cards.push(catalog_tile(card_width, preset.label, preset.group,
                        preset.card().id(("transition-drag", index)).cursor(gpui::CursorStyle::OpenHand)
                            .tooltip(t::tip("Drag to a cut between clips"))
                            .on_drag(preset, |preset, _, _, cx| cx.new(|_| TransitionBadge(*preset))))
                        .child(tile_actions().child(preview).child(apply)));
                }
                ("Search transitions…", "No transitions match.", "Add transitions between clips")
            }
            LibraryFilter::Looks => {
                let add_grade = self.chrome.measured.editor_action(
                    t::keyboard_button(text_button("library-effects-color-grade", "Add color grade layer")),
                    "library_effects_color_grade", cx, move |this, window, cx| {
                        this.close_preset_preview(window);
                        this.chrome.search_active = false;
                        if let Some(op) = color_grade_layer(&this.project, this.playhead()) {
                            this.edit(op);
                            if let Some(id) = this.selected.clone() {
                                this.select_item(id, false, false);
                                this.reveal_inspector(panels::Panel::Colour, window);
                            }
                        }
                        cx.notify();
                    });
                let query = self.chrome.search.text.to_lowercase();
                if catalog_matches(&query, &["Color grade", "Wheels, curves, and LUTs"]) {
                    cards.push(catalog_tile(card_width, "Color grade", "Wheels, curves, and LUTs on a new layer",
                        div().size_full().flex().items_center().justify_center().bg(rgb(t::RAIL))
                            .text_color(rgb(t::SECONDARY)).child("Wheels · Curves · LUTs"))
                        .child(tile_actions().child(add_grade)));
                }
                for group in ["Stylize", "Overlays", "Distort", "Backgrounds"] {
                    let tiles = plastic_core::shader_presets::catalog().iter()
                        .filter(|preset| preset.group == group && catalog_matches(&query, &[group, &preset.id, &preset.name, "effect shader"]))
                        .map(|preset| self.effect_card(preset.id.clone(), &preset.name, group, card_width,
                            Rc::new(move |project, at, selected| crate::shader_ui::shader_layer(project, at, selected, preset)), cx))
                        .collect::<Vec<_>>();
                    effects.push((group, tiles));
                }
                effects.push(("Film and texture", crate::shader_ui::BUILT_INS.into_iter()
                    .filter(|(kind, name)| catalog_matches(&query, &["Film and texture", kind, name, "effect"]))
                    .map(|(kind, name)| self.effect_card(kind.into(), name, "Film and texture", card_width,
                        Rc::new(move |project, at, selected| crate::shader_ui::effect_layer(project, at, selected, kind, name)), cx))
                    .collect()));
                for preset in crate::f4_presets::looks(&self.chrome.search.text) {
                    let preview = self.chrome.measured.editor_action(
                        tile_button(gpui::SharedString::from(format!("look-preview-{}", preset.id)), "Preview"),
                        format!("look_preview_{}", preset.id), cx, move |this, window, cx| {
                            let edit = this.color_look_target(preset).map(|(op, at, _)| (op, at));
                            this.preview_preset(preset.label, edit, crate::f4_presets::NO_LOOK_TARGET, window, cx);
                            cx.notify();
                        });
                    let apply = self.chrome.measured.editor_action(
                        tile_button(gpui::SharedString::from(format!("look-apply-{}", preset.id)), "Apply"),
                        format!("look_apply_{}", preset.id), cx, move |this, window, cx| {
                            this.close_preset_preview(window);
                            this.chrome.search_active = false;
                            this.apply_color_look(preset);
                            cx.notify();
                        });
                    cards.push(catalog_tile(card_width, preset.label, preset.description, preset.swatch())
                        .child(tile_actions().child(preview).child(apply)));
                }
                ("Search effects and looks…", "No effects match.", "Add effects, backgrounds and color looks")
            }
            LibraryFilter::Layouts => {
                let query = self.chrome.search.text.to_lowercase();
                for (index, (preset, label)) in Preset::OPTIONS.into_iter().enumerate() {
                    if !catalog_matches(&query, &[label, "screen camera layout"]) { continue; }
                    let detail = if preset.slot(3).is_some() { "4 slots" }
                        else if preset.slot(2).is_some() { "3 slots" } else { "2 slots" };
                    cards.push(self.layout_preset_card(LayoutChoice::Arrangement(preset), index, detail, card_width, cx));
                }
                let zoom = LayoutChoice::DynamicZoom;
                if catalog_matches(&query, &[zoom.label(), "camera motion"]) {
                    motion = Some(self.layout_preset_card(zoom, Preset::OPTIONS.len(), "Smooth camera zoom", card_width, cx));
                }
                ("Search layouts or camera motion…", "No presets match.", "Arrange clips and add camera moves")
            }
            _ => unreachable!("non-catalog library filter"),
        };
        effects.retain(|(_, tiles)| !tiles.is_empty());
        let has_cards = !cards.is_empty() || !effects.is_empty();
        let mut results = div().id("catalog-results").flex_1().min_h(px(0.)).overflow_y_scroll()
            .px(t::ui(t::LG)).pb(t::ui(t::LG)).flex().flex_col().gap(t::ui(t::SM));
        if filter == LibraryFilter::Looks && !cards.is_empty() {
            results = results.child(heading("Color looks"));
        }
        if filter == LibraryFilter::Layouts && has_cards {
            results = results.child(heading("Layout presets"));
        }
        let mut cards = cards.into_iter();
        while let Some(left) = cards.next() {
            results = results.child(div().flex().gap(t::ui(t::SM)).child(left).children(cards.next()));
        }
        for (group, tiles) in effects {
            results = results.child(heading(group));
            let mut tiles = tiles.into_iter();
            while let Some(left) = tiles.next() {
                results = results.child(div().flex().gap(t::ui(t::SM)).child(left).children(tiles.next()));
            }
        }
        if let Some(card) = motion {
            results = results.child(heading("Camera motion")).child(card);
        } else if !has_cards {
            results = results.child(div().text_color(rgb(t::SECONDARY)).child(empty));
        }
        let clear = t::keyboard_button(text_button("catalog-clear", "Clear search"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.chrome.search = editing::TextField::new("", false);
                this.chrome.search_active = true;
                window.focus(&this.focus);
                cx.notify();
            }));
        div().flex_none().w(px(width)).h_full().flex().flex_col().bg(rgb(t::SUNKEN))
            .border_r_1().border_color(gpui::rgba(t::BORDER))
            .child(div().flex_none().px(px(t::LG)).py(px(t::MD)).flex().flex_col().gap(px(t::XS))
                .child(flex_row().justify_between().child(heading(filter.title()))
                    .when(filter == LibraryFilter::Looks, |row| row.child(
                        t::keyboard_button(text_button("library-effects", "Shaders"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.reveal_inspector(panels::Panel::Graphic, window);
                                cx.notify();
                            })))))
                .child(div().text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY)).child(description)))
            .child(flex_row().flex_none().px(px(t::LG)).pb(px(t::MD))
                .child(self.library_search(hint, cx))
                .when(!self.chrome.search.text.is_empty(), |row| row.child(clear)))
            .children(self.preset_preview_card(cx))
            .child(results).into_any_element()
    }

    fn effect_card(&self, id: String, name: &'static str, group: &'static str, width: f32, layer: EffectLayer, cx: &Context<Self>) -> gpui::Div {
        const NO_TARGET: &str = "Select a clip or put the playhead over one.";
        let add = layer.clone();
        let preview = self.chrome.measured.editor_action(tile_button(gpui::SharedString::from(format!("effect-preview-{id}")), "Preview"),
            format!("effect_preview_{id}"), cx, move |this, window, cx| {
                let edit = layer(&this.project, this.playhead(), this.selected.as_deref()).map(|(op, at, _)| (op, at));
                this.preview_preset(name, edit, NO_TARGET, window, cx);
                cx.notify();
            });
        let apply = self.chrome.measured.editor_action(tile_button(gpui::SharedString::from(format!("effect-apply-{id}")), "Apply")
            .tooltip(t::tip(if group == "Backgrounds" { "Adds a layer below the clip" } else { "Adds an effect layer above the clip" })),
            format!("effect_apply_{id}"), cx, move |this, window, cx| {
                this.close_preset_preview(window);
                this.chrome.search_active = false;
                match add(&this.project, this.playhead(), this.selected.as_deref()) {
                    Some((op, _, place)) => {
                        this.edit(op);
                        this.note.get_or_insert(place);
                    }
                    None => this.note = Some(NO_TARGET.into()),
                }
                cx.notify();
            });
        catalog_tile(width, name, group, div().size_full().flex().items_center().justify_center().bg(rgb(t::RAIL))
            .child(Icon::Effects.draw(rgb(t::SECONDARY), 19.)))
            .child(tile_actions().child(preview).child(apply))
    }

    fn layout_preset_card(&self, choice: LayoutChoice, index: usize, detail: &'static str, width: f32,
        cx: &Context<Self>) -> gpui::Div {
        let target = if matches!(choice, LayoutChoice::DynamicZoom) { "camera_motion_dynamic_zoom".into() }
            else { format!("layout_catalog_{index}") };
        let preview = self.chrome.measured.editor_action(tile_button(("layout-preview", index), "Preview"),
            format!("{target}_preview"), cx, move |this, window, cx| {
                match choice.edit(&this.project, this.playhead()) {
                    Ok(edit) => this.preview_preset(choice.label(), Some(edit), "", window, cx),
                    Err(error) => this.note = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        let apply = self.chrome.measured.editor_action(tile_button(("layout-apply", index), "Apply"),
            target, cx, move |this, window, cx| {
                match choice.edit(&this.project, this.playhead()) {
                    Ok((op, _)) => {
                        this.close_preset_preview(window);
                        this.edit(op);
                        if this.note.is_none() && let Some(id) = this.selected.clone() {
                            this.select_item(id, false, false);
                            this.chrome.set_panel(SidePanel::Inspector, f32::from(window.viewport_size().width), true);
                        }
                    }
                    Err(error) => this.note = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        catalog_tile(width, choice.label(), detail, choice.diagram()).child(tile_actions().child(preview).child(apply))
    }

    fn slot_library_browser(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(target) = self.f4_layout_slot.clone() else {
            self.hide_library_cards();
            return div().into_any_element();
        };
        let query = self.chrome.search.text.to_lowercase();
        let mut choices = self.project.media.iter().filter(|(id, media)| {
            slot_media(&media.kind) && catalog_matches(&query, &[id, &media.name])
        }).collect::<Vec<_>>();
        choices.sort_by_cached_key(|(id, media)| (media.name.to_lowercase(), (*id).clone()));
        let first = self.chrome.library_scroll.top_item().min(choices.len().saturating_sub(1) / 2);
        let rows = self.chrome.library_scroll.bottom_item().saturating_sub(first) + 3;
        self.media_cache.visible_cards = choices.iter().skip(2 * first).take((2 * rows).min(THUMBNAIL_CAPACITY / 2))
            .map(|(id, _)| (*id).clone()).collect();
        let mut results = div().id("slot-media-results").min_h(px(0.)).flex_1()
            .overflow_y_scroll().track_scroll(&self.chrome.library_scroll)
            .flex().flex_col().gap(t::ui(t::SM)).px(t::ui(t::LG)).pb(t::ui(t::LG));
        let card_width = ((self.chrome.layout_width(width) - 2. * t::LG - t::SM) / 2.).max(1.);
        for row in choices.chunks(2) {
            let mut line = div().flex().gap(t::ui(t::SM));
            for &(id, media) in row {
                let preview = self.media_cache.assets.get(id).and_then(|asset| asset.thumbnail.clone());
                let visual = match preview {
                    Some(image) => img(image).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
                    None => div().size_full().flex().items_center().justify_center().bg(rgb(t::RAISED))
                        .child(Icon::Image.draw(rgb(t::SECONDARY), 19.)).into_any_element(),
                };
                let missing = self.media_cache.missing.contains(id);
                let detail = if missing { "Offline" } else if matches!(media.kind, MediaKind::Image { .. }) { "Image" } else { "Video" };
                let mut card = catalog_tile(card_width, media.name.clone(), detail, visual);
                if !missing {
                    let target = target.clone();
                    let id = id.clone();
                    card = card.child(self.chrome.measured.editor_action(
                        tile_button(gpui::SharedString::from(format!("slot-media-{id}")), "Use"),
                        format!("layout_library_media_{id}"), cx, move |this, window, cx| {
                            if this.f4_layout_slot.as_ref() == Some(&target) {
                                this.apply_library_slot(&target, &id, window);
                            }
                            cx.notify();
                        }));
                }
                line = line.child(card);
            }
            results = results.child(line);
        }
        if choices.is_empty() {
            results = results.child(div().py(px(t::MD)).text_color(rgb(t::SECONDARY))
                .child(if query.is_empty() { "Import a video or image to fill this slot." } else { "No media match." }));
        }
        div().w(px(width)).h_full().flex_none().flex().flex_col().bg(rgb(t::SUNKEN))
            .border_r_1().border_color(gpui::rgba(t::BORDER))
            .child(flex_row().justify_between().px(px(t::LG)).h(t::ui(42.)).flex_none()
                .child(heading(format!("Fill slot {}", target.index + 1)))
                .child(tile_button("cancel-slot-fill", "Cancel").on_click(cx.listener(|this, _, window, cx| {
                    this.finish_slot_picker(window);
                    cx.notify();
                }))))
            .child(flex_row().px(px(t::LG)).pb(px(t::SM)).child(self.library_search("Search library…", cx)))
            .child(div().px(px(t::LG)).pb(px(t::MD)).child(tile_button("layout-import-media", "Import to library…")
                .on_click(cx.listener(|this, _, window, cx| this.pick_import_media(window, cx)))))
            .child(results).into_any_element()
    }

    fn library_search(&self, hint: &'static str, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let search = &self.chrome.search;
        let selection = search.selection();
        let search_text = if search.text.is_empty() {
            div().min_w(px(0.)).truncate().text_color(rgb(t::SEARCH_HINT)).child(hint)
        } else if self.chrome.search_active {
            div().flex().items_center().min_w(px(0.)).overflow_hidden().whitespace_nowrap()
                .child(search.text[..selection.start].to_owned())
                .when(selection.is_empty(), |row| row.child(div().w(px(1.)).h(px(14.)).bg(rgb(t::TEXT))))
                .when(!selection.is_empty(), |row| row.child(div().bg(gpui::rgba(t::TEXT_SELECTION))
                    .child(search.text[selection.clone()].to_owned())))
                .child(search.text[selection.end..].to_owned())
        } else {
            div().min_w(px(0.)).truncate().child(search.text.clone())
        };
        flex_row().id("library-search").flex_1().min_w(px(0.)).h(t::ui(29.))
            .px(px(t::MD)).rounded(px(t::MD)).bg(rgb(t::RAISED))
            .border_1().border_color(rgb(t::FIELD_EDGE))
            .when(self.chrome.search_active, t::focus_ring)
            .text_size(t::ui(t::UI)).cursor(gpui::CursorStyle::IBeam)
            .relative().child(self.chrome.measured.mark("library_search"))
            .child(Icon::Search.draw(rgb(t::SEARCH_HINT), 12.)).child(search_text)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                window.focus(&this.focus);
                this.chrome.search_active = true;
                cx.notify();
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if std::mem::take(&mut this.chrome.search_active) { cx.notify(); }
            }))
    }

    pub fn add_media_button(&self, id: &'static str, label: &'static str, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        self.chrome.measured.target(t::keyboard_button(text_button(id, label)).tooltip(t::tip("Import files")), id)
            .on_click(cx.listener(|_, _, window, cx| {
                let paths = request_library_import(|options| cx.prompt_for_paths(options));
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = paths.await {
                        let _ = this.update_in(cx, |this, _, cx| {
                            this.ingest_files(&paths);
                            cx.notify();
                        });
                    }
                }).detach();
            }))
    }

    pub fn media_browser(&mut self, width: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let filter = self.chrome.library_filter;
        if filter == LibraryFilter::LayoutMedia {
            return self.slot_library_browser(width, cx);
        }
        if filter.catalog() {
            self.hide_library_cards();
            return self.catalog_browser(filter, width, cx);
        }
        if let Some(insights) = self.library_insights(|media| filter.matches(&media.kind), cx) {
            // Keep the bin's query, selection, and scroll handle untouched while this view owns the dock.
            return div().flex_none().w(px(width)).h_full().flex().flex_col().bg(rgb(t::SUNKEN))
                .border_r_1().border_color(gpui::rgba(t::BORDER)).child(insights).into_any_element();
        }
        let query = self.chrome.search.text.trim().to_lowercase();
        self.update_media_insight_query(&query);
        self.chrome.library_card_focus.retain(|id, _| self.project.media.contains_key(id));
        let mut media: Vec<_> = self.project.media.iter().filter(|(id, media)| {
            filter.matches(&media.kind) && (query.is_empty() || media.name.to_lowercase().contains(&query)
                || self.media_insights_match(id, media, &query))
        }).collect();
        media.sort_by_cached_key(|(id, m)| (media_order(&m.kind), m.name.to_lowercase(), (*id).clone()));
        let (more, batch_actions) = self.library_batch_actions(media.iter().map(|(id, _)| (*id).clone()).collect(),
            !self.media_cache.missing.is_empty(), cx);
        let columns = if self.chrome.library_list { 1 } else { 2 };
        let first = self.chrome.library_scroll.top_item().min(media.len().saturating_sub(1) / columns);
        let rows = self.chrome.library_scroll.bottom_item().saturating_sub(first) + 3;
        self.media_cache.visible_cards = media.iter().skip(columns * first).take((columns * rows).min(THUMBNAIL_CAPACITY / 2))
            .map(|(id, _)| (*id).clone()).collect();
        let list = self.chrome.library_list;
        let show_card_hints = self.chrome.library_menu.is_none();
        let card_w = (self.chrome.layout_width(width) - 2. * t::LG - if list { 0. } else { t::MD })
            / columns as f32;
        let mut grid = div().id("library-grid").min_h(px(0.)).flex_1()
            .overflow_y_scroll().track_scroll(&self.chrome.library_scroll)
            .flex().flex_col().gap(t::ui(t::MD)).px(t::ui(t::LG)).pb(t::ui(t::LG));
        for (row, cells) in media.chunks(columns).enumerate() {
            let mut pair = flex_row().gap(t::ui(t::MD)).flex_none();
            for (column, &(id, media)) in cells.iter().enumerate() {
                let n = row * columns + column;
                let (icon, duration) = match media.kind {
                    MediaKind::Video { duration, .. } => (Icon::Video, Some(duration)),
                    MediaKind::Audio { duration } => (Icon::Audio, Some(duration)),
                    MediaKind::Image { .. } => (Icon::Image, None),
                    MediaKind::Code { .. } => (Icon::Code, None),
                };
                let asset = self.media_cache.assets.get(id);
                let missing = self.media_cache.missing.contains(id);
                let preview_state = if missing { "missing" } else if asset.is_some_and(|a| {
                    a.thumbnail.is_some() || !a.levels.is_empty()
                }) { "ready" } else if self.media_cache.failed_previews.contains(id) { "failed" } else { "loading" };
                let is_selected = self.browser_selected.as_ref() == Some(id);
                let is_checked = self.chrome.library_selected.contains(id);
                let focus = self.chrome.library_card_focus.entry(id.clone()).or_insert_with(|| cx.focus_handle()).clone();
                let fitted = if list { media.name.clone().into() }
                    else { t::fit_words(&media.name, card_w - 31., &self.chrome.fonts.ui, cx) };
                let reveal_name = show_card_hints && focus.is_focused(window) && fitted.as_ref() != media.name;
                let shown_name = if fitted.as_ref() == "…" {
                    match media.kind { MediaKind::Audio { .. } => "Audio clip", MediaKind::Video { .. } => "Video clip",
                        MediaKind::Image { .. } => "Still image", MediaKind::Code { .. } => "Graphic" }.into()
                } else { fitted };
                let controls = focus.contains_focused(window, cx) || self.chrome.library_menu.as_ref() == Some(id);
                let selected = id.clone();
                let insert = id.clone();
                let badge = |label: String| div()
                    .flex_none().rounded(px(t::XS)).px(px(t::XS)).bg(gpui::rgba(t::BADGE))
                    .text_color(rgb(t::WHITE)).text_size(t::ui(t::BADGE_TEXT)).child(label);
                let thumb = div().relative().w(t::ui(if list { 48. } else { card_w - 2. }))
                    .h(t::ui(if list { 32. } else { card_w * 0.81 })).flex_none()
                    .when(list, |thumb| thumb.rounded(px(t::XS)))
                    .overflow_hidden().bg(rgb(t::RAISED)).flex().items_center().justify_center()
                    .child(self.chrome.measured.mark(format!("library_preview_{preview_state}_{n}")))
                    .child(if list && matches!(preview_state, "missing" | "failed") {
                        icon.draw(rgb(t::WARNING), 16.).into_any_element()
                    } else if missing {
                        div().text_size(t::ui(t::META)).text_color(rgb(t::WARNING)).child("Missing file").into_any_element()
                    } else if let Some(image) = asset.and_then(|a| a.thumbnail.as_ref()) {
                        img(image.clone()).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element()
                    } else if let Some(a) = asset.filter(|a| !a.levels.is_empty()) {
                        library_wave(&a.levels).into_any_element()
                    } else if self.media_cache.failed_previews.contains(id) {
                        div().flex().gap(px(t::XS)).items_center().text_size(t::ui(t::META))
                            .text_color(rgb(t::WARNING)).child("Preview failed").into_any_element()
                    } else if list && !matches!(media.kind, MediaKind::Code { .. }) {
                        div().flex().flex_col().gap(px(t::XS)).w(px(26.))
                            .child(div().h(px(8.)).rounded(px(t::XS)).bg(rgb(t::ELEVATED)))
                            .child(div().w(px(16.)).h(px(3.)).rounded_full().bg(rgb(t::FIELD_EDGE)))
                            .into_any_element()
                    } else if !matches!(media.kind, MediaKind::Code { .. }) {
                        div().size_full().p(px(t::MD)).flex().flex_col().justify_center().gap(px(t::SM))
                            .child(div().w_full().h(px(18.)).rounded(px(t::XS)).bg(rgb(t::ELEVATED)))
                            .child(div().w(gpui::relative(0.64)).h(px(4.)).rounded_full().bg(rgb(t::ACCENT)))
                            .child(div().text_size(t::ui(t::BADGE_TEXT)).text_color(rgb(t::TERTIARY))
                                .child(if self.playing.is_some() { "Preview paused" } else { "Loading preview" }))
                            .into_any_element()
                    } else {
                        icon.draw(rgb(t::DISABLED), 23.).into_any_element()
                    })
                    .when(!list, |thumb| thumb.child(div().absolute().top(px(t::XS)).left(px(t::XS))
                        .when(!controls && !is_checked && self.chrome.library_selected.is_empty(), |el|
                            el.opacity(0.).group_hover("media-card", |s| s.opacity(1.)))
                        .child(self.library_choose(id, n, cx))))
                    .child(div().absolute().inset_0().rounded(px(t::XS)).border_1().border_color(gpui::rgba(t::MEDIA_EDGE)))
                    .when(!list, |thumb| thumb.child(flex_row().absolute().bottom(px(t::SM)).left(px(t::XS))
                        .child(div().when_some(duration, |el, time| el.child(badge(short_time(time.secs()))
                            .font_family(self.chrome.fonts.mono.clone()))))));
                let actions = flex_row().flex_none().gap(px(2.))
                        .when(!list, |el| el.absolute().top(px(t::XS)).right(px(t::XS)))
                        .when(!controls,
                            |el| el.opacity(0.).group_hover("media-card", |s| s.opacity(1.))).child(
                        self.chrome.measured.target(
                            t::keyboard_button(t::icon_button(("library-insert", n), Icon::Plus, "Insert at playhead", false))
                                .bg(gpui::rgba(t::BADGE)), format!("library_insert_{n}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.chrome.search_active = false;
                                this.browser_selected = Some(insert.clone());
                                this.add_browser_media(&insert);
                                cx.notify();
                            })));
                let actions = if list {
                    flex_row().gap_0().flex_none()
                        .when(!self.chrome.library_selected.is_empty(), |row| row.child(self.library_choose(id, n, cx)))
                        .child(self.library_card_menu(id, n, missing, cx))
                } else { actions.child(self.library_card_menu(id, n, missing, cx)) };
                let (thumb, list_actions) = if list { (thumb, Some(actions)) } else { (thumb.child(actions), None) };
                pair = pair.child(t::keyboard_button(div().id(("media", n)).relative()).track_focus(&focus)
                    .group("media-card")
                    .w(t::ui(card_w)).flex_none().flex().when(!list, |el| el.flex_col()).overflow_hidden()
                    .when(list, |el| el.min_h(t::ui(48.)).px(t::ui(t::SM)).py(t::ui(t::XS)).items_center())
                    .border_1().border_color(gpui::rgba(t::BORDER))
                    .when(is_selected || is_checked, |card| card.border_color(rgb(t::SELECTION)))
                    .rounded(px(t::SM)).bg(rgb(t::BACKGROUND))
                    .hover(move |s| s.bg(rgb(t::SURFACE)).border_color(if is_selected || is_checked {
                        rgb(t::SELECTION)
                    } else { gpui::rgba(t::BORDER_STRONG) })).cursor_pointer()
                    .when(show_card_hints, |card| card.tooltip(t::tip(format!("{} · {}", media.name, match preview_state {
                        "missing" => "Missing file",
                        "failed" => "Preview failed",
                        "loading" if !matches!(media.kind, MediaKind::Code { .. }) && self.playing.is_some() => "Preview paused",
                        "loading" if !matches!(media.kind, MediaKind::Code { .. }) => "Loading preview",
                        _ if self.media_cache.used.contains(id) => "Used on timeline",
                        _ => "Double-click to insert",
                    }))))
                    .child(thumb)
                    .child(flex_row().min_w(px(0.)).flex_1().min_h(t::ui(26.)).px(t::ui(t::SM))
                        .when(!list, |el| el.pr(px(t::SM)).child(icon.draw(rgb(t::TERTIARY), 11.)))
                        .text_size(t::ui(t::META)).line_height(t::ui(t::META_LINE)).text_color(rgb(t::TEXT))
                        .child(div().flex_1().min_w(px(0.)).flex().flex_col()
                            .child(div().when(!list, |el| el.whitespace_nowrap()).child(shown_name))
                            .when_some(duration.filter(|_| list), |text, time| text.child(
                                div().text_size(t::ui(t::BADGE_TEXT)).text_color(rgb(t::SECONDARY))
                                    .font_family(self.chrome.fonts.mono.clone()).child(short_time(time.secs()))))))
                    .children(list_actions)
                    .when(reveal_name, |card| card.child(div().absolute().top_full().left_0().size(px(0.))
                        .child(gpui::deferred(gpui::anchored().snap_to_window().child(
                            crate::chrome::meta_text(media.name.clone()).max_w(px(214.)).px(px(t::MD)).py(px(t::SM))
                                .rounded(px(t::CONTROL_RADIUS)).border_1().border_color(gpui::rgba(t::BORDER_STRONG))
                                .bg(rgb(t::DIALOG)).shadow_md(),
                        )))))
                    .when(n == 0, |card| card.child(self.chrome.measured.mark("library_first")))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        this.chrome.library_menu = None;
                        this.chrome.search_active = false;
                        this.browser_selected = Some(selected.clone());
                        if insert_on_card_click(ev.click_count(), ev.modifiers().platform) {
                            this.add_browser_media(&selected);
                        }
                        cx.notify();
                    })));
            }
            grid = grid.child(pair);
        }
        if media.is_empty() {
            let transcript_owns_import = self.project.media.is_empty() && self.panel == Some(crate::panels::Panel::Transcript)
                && self.chrome.panel_open(SidePanel::Inspector, f32::from(window.viewport_size().width));
            let state = crate::chrome::panel_state(Icon::Library, false,
                if query.is_empty() { "No media yet" } else { "No matching media" },
                if query.is_empty() { "Bring video, audio or images into this project." } else { "Try a different name or clear your search." },
            );
            let import = self.add_media_button("import-empty-media", "Import media", cx).bg(rgb(t::PRIMARY_BUTTON))
                .text_color(rgb(t::PRIMARY_INK)).hover(|b| b.bg(rgb(t::PRIMARY_HOVER)));
            let clear_search = t::keyboard_button(crate::chrome::primary_button("clear-media-search", "Clear search"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.chrome.search = editing::TextField::new("", false);
                    this.update_media_insight_query("");
                    cx.notify();
                }));
            grid = grid.child(crate::chrome::panel_card()
                .child(state.when(!transcript_owns_import || !query.is_empty(),
                    |state| state.child(div().child(if query.is_empty() { import } else { clear_search })))));
        }
        div().flex_none().w(px(width)).h_full().flex().flex_col()
            .bg(rgb(t::SUNKEN)).border_r_1().border_color(gpui::rgba(t::BORDER))
            .relative().child(self.chrome.measured.mark(format!("library_results_{}", media.len())))
            .child(flex_row().h(t::ui(42.)).flex_none().justify_between().px(px(t::LG)).child(heading(filter.title()))
                .child(flex_row().gap(px(t::XS)).child(self.add_media_button("add-media", "Add", cx)).child(more)
                .child(t::icon_button("collapse-library", Icon::Panel, "Hide library", false)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.chrome.set_panel(SidePanel::Library, f32::from(window.viewport_size().width), false);
                        cx.notify();
                    })))))
            .child(flex_row().flex_none().px(px(t::LG)).pb(px(t::MD))
                .child(self.library_search("Search media…", cx)))
            .when(!query.is_empty(), |bin| bin.child(crate::chrome::meta_text(format!(
                "{} of {} assets", media.len(), self.project.media.values().filter(|m| filter.matches(&m.kind)).count()
            )).px(px(t::LG)).pb(px(t::MD))))
            .child(batch_actions)
            .children(self.reference_card(cx))
            .children(self.ingest_cards())
            .when_some(self.browser_selected.as_ref().filter(|id| {
                matches!(self.project.media.get(*id).map(|media| &media.kind), Some(MediaKind::Video { .. } | MediaKind::Audio { .. }))
            }), |library, id| {
                if let Some(player) = self.source_preview.as_ref().filter(|_| self.chrome.replacement.is_none()) {
                    library.when(!player.expanded, |library| library.child(self.source_transport(false, cx)))
                } else {
                    let id = id.clone();
                    library.child(div().px(px(t::LG)).pb(px(t::MD)).child(
                        self.chrome.measured.target(t::keyboard_button(text_button("library-source", "Preview source")), "library_source_open")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_source_preview(&id);
                                cx.notify();
                            }))))
                }
            })
            .child(grid)
            .into_any_element()
    }

    pub fn hide_library_cards(&mut self) {
        self.media_cache.visible_cards.clear();
    }

    fn film_tiles(&self, item: &Item, x: f32, width: f32, tile_width: f32) -> Vec<Arc<RenderImage>> {
        let Content::Video { media, .. } = &item.content else { return Vec::new() };
        let Some(fingerprint) = self.media_cache.requested.get(media) else { return Vec::new() };
        let frames: Vec<_> = film_times(self.view, item, x, width, tile_width)
            .map(|millis| self.filmstrips.image(&FilmKey { fingerprint: fingerprint.clone(), millis }))
            .collect();
        media_details::fill_film_tiles(frames, self.media_cache.assets.get(media).and_then(|asset| asset.thumbnail.clone()))
    }

    pub fn timeline_clip_art(&self, item: &Item, x: f32, width: f32, height: f32) -> crate::timeline_art::ClipArt {
        let tile_width = height * 16. / 9.;
        crate::timeline_art::ClipArt {
            tiles: self.film_tiles(item, x, width, tile_width),
            tile_width,
            wave: self.waveform_columns(item, x, width).unwrap_or_default(),
            wave_band: crate::timeline_art::wave_band(height, matches!(item.content, Content::Audio { .. })),
        }
    }

    pub fn request_filmstrip(&mut self, window: &Window) {
        if self.filmstrips.busy() || !self.chrome.timeline || self.playing.is_some()
            || self.chrome.fit_previous.is_some() || self.view.zoom < 1.
            || self.shown != self.target || self.drag.is_some()
        {
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last_film_scan) < Duration::from_millis(40) {
            return;
        }
        self.last_film_scan = now;
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let scroll = self.track_scroll(height);
        let bottom = scroll + self.timeline_height(height) - t::RULER_H;
        let from = self.view.scroll;
        let to = from + self.view.span((width - t::LABEL_W).max(1.));
        let mut remaining = FILM_CAPACITY;
        let rows: Vec<_> = self.timeline_rows(timeline::Density::for_height(height)).collect();
        for (track, (top, row_h)) in self.project.tracks.iter().zip(rows) {
            if top + row_h <= scroll || top >= bottom {
                continue;
            }
            for item in track.items.iter().filter(|item| item.end.secs() > from && item.start.secs() < to) {
                let Content::Video { media, .. } = &item.content else { continue };
                let Some(fingerprint) = self.media_cache.requested.get(media) else { continue };
                let Some((path, ..)) = self.media_cache.jobs.get(media) else { continue };
                let Some((x, w)) = timeline::clip_pixels(&self.view, item, width) else { continue };
                for millis in film_times(self.view, item, x, w, (row_h - 3.) * 16. / 9.) {
                    if remaining == 0 {
                        return;
                    }
                    remaining -= 1;
                    let key = FilmKey { fingerprint: fingerprint.clone(), millis };
                    if self.filmstrips.request(key, path) {
                        return;
                    }
                }
            }
        }
    }

    fn waveform_columns(&self, item: &Item, x0: f32, width: f32) -> Option<Vec<f32>> {
        let (media, src_in, _, speed) = item.content.sound()?;
        let asset = self.media_cache.assets.get(media).filter(|asset| !asset.levels.is_empty())?;
        let view = self.view;
        Some((0..((width / 3.).ceil() as usize).min(512)).map(|n| {
            let at = |offset: f32| plastic_core::time::Time::from_secs_ms(view.secs_at(x0 + offset))
                .clamp(item.start, item.end);
            let (a, b) = plastic_core::motion::source_span(speed, src_in, item.start, item.end,
                (at(n as f32 * 3.), at((n + 1) as f32 * 3.)));
            asset.levels.between(a.secs(), b.secs())
        }).collect())
    }
}

pub(crate) fn media_order(kind: &MediaKind) -> u8 {
    match kind {
        MediaKind::Video { .. } => 0,
        MediaKind::Audio { .. } => 1,
        MediaKind::Image { .. } => 2,
        MediaKind::Code { .. } => 3,
    }
}

fn insert_on_card_click(clicks: usize, command: bool) -> bool {
    clicks == 2 && !command
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    #[test]
    fn waveform_columns_preserve_silence_and_transients() {
        let mut bins = vec![0.; 48 * 4];
        bins[4] = 0.8;
        bins[8..12].fill(0.8);
        let levels = Envelope::new(Peaks { bins_per_level: 1, levels: bins });
        assert_eq!(&levels.card_wave()[..4], &[0., 0.5, 1., 0.]);
        assert_eq!(levels.peak(4, 8), 0.8);
    }

    fn browser_project() -> Project {
        serde_json::from_value(serde_json::json!({
            "id":"p","name":"p","canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},
            "media":{"still":{"name":"Still","path":"still.png","type":"image","width":320,"height":180}},
            "tracks":[
                {"id":"video-1","name":"Locked","kind":"video","visible":true,"muted":false,"locked":true,"items":[]},
                {"id":"open","name":"Open","kind":"video","visible":true,"muted":false,"items":[]}
            ]
        })).unwrap()
    }

    fn add_still(project: &mut Project) -> String {
        use plastic_core::time::Time;
        let media = project.media["still"].clone();
        place_browser_media(project, "still", media, Time::from_millis(1000), 30)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn command_double_click_remains_selection_only() {
        assert!(!insert_on_card_click(2, true));
        assert!(!insert_on_card_click(1, false));
        assert!(insert_on_card_click(2, false));
    }

    #[test]
    fn removed_media_cannot_publish_a_late_thumbnail() {
        let dir = std::env::temp_dir().join(format!("plastic-removed-media-{}", std::process::id()));
        let mut cache = MediaCache::new(&dir);
        cache.block(true);
        let mut p = browser_project();
        cache.update(&p, Path::new("/nonexistent"));
        let key = cache.requested["still"].clone();
        p.media.clear();
        cache.update(&p, Path::new("/nonexistent"));
        assert_ne!(cache.requested.get("still"), Some(&key));
        assert!(!cache.jobs.contains_key("still"));
        assert!(!cache.assets.contains_key("still"));
    }

    #[test]
    fn stopping_cache_drops_queued_work_without_post_return_disk_mutation() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-cache-stop-{}-{nonce}", std::process::id()));
        let cache_dir = dir.join(".plastic/media");
        let mut cache = MediaCache::new(&dir);
        cache.block(true);
        cache.tx.as_ref().unwrap().send(AssetJob {
            id: "queued".into(), key: "0123456789ab".into(), path: dir.join("source.mov"),
            visual: true, audible: false, peaks_per_asset: MAX_PEAKS,
        }).unwrap();

        cache.stop();
        cache.stop();

        assert!(!cache_dir.exists(), "queued work must not create a cache after stop");
        std::thread::sleep(Duration::from_millis(30));
        assert!(!cache_dir.exists(), "no worker may mutate cache storage after stop returns");
    }

    #[test]
    fn changing_media_capabilities_invalidates_the_background_job() {
        use plastic_core::time::Time;
        let dir = std::env::temp_dir();
        let mut cache = MediaCache::new(&dir);
        cache.block(true);
        let mut p = browser_project();
        cache.update(&p, &dir);
        let old_job = cache.requested["still"].clone();
        p.media.get_mut("still").unwrap().kind = MediaKind::Audio { duration: Time::from_millis(1000) };
        cache.update(&p, &dir);
        assert_ne!(cache.requested["still"], old_job);
    }

    #[test]
    fn thumbnail_cache_caps_residency_and_can_reload_a_visible_eviction() {
        let mut cache = MediaCache::new(&std::env::temp_dir());
        cache.block(true);
        let image = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::new(1, 1))]));
        cache.visible_cards.insert("first".into());
        for id in std::iter::once("first".into()).chain((0..THUMBNAIL_CAPACITY).map(|n| n.to_string())) {
            cache.jobs.insert(id.clone(), (PathBuf::from(&id), true, false));
            cache.store_asset(&id, Asset { thumbnail: Some(image.clone()), levels: Envelope::default() });
        }
        let thumb = |id: &str| cache.assets[id].thumbnail.is_some();
        assert_eq!(cache.assets.values().filter(|asset| asset.thumbnail.is_some()).count(), THUMBNAIL_CAPACITY);
        assert!(thumb("first"));
        assert!(!thumb("0"));
        assert_eq!(cache.retired.len(), 1);
        cache.visible_cards = [String::from("0")].into();
        assert_eq!(cache.visible_preview_miss(Instant::now()).as_deref(), Some("0"));
    }

    #[cfg(unix)]
    #[test]
    fn replacing_media_keeps_no_cache_entry_even_with_the_same_size_and_timestamp() {
        let dir = std::env::temp_dir().join(format!("plastic-media-replacement-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("still.png");
        let replacement = dir.join("replacement.png");
        std::fs::write(&path, b"old").unwrap();
        std::fs::write(&replacement, b"new").unwrap();
        std::fs::File::open(&replacement).unwrap()
            .set_modified(path.metadata().unwrap().modified().unwrap()).unwrap();
        let old_key = fingerprint(&path);
        std::fs::rename(replacement, &path).unwrap();
        let replacement_key = fingerprint(&path);
        std::fs::remove_dir_all(dir).unwrap();
        assert_ne!(old_key, replacement_key);
    }

    #[test]
    fn browser_refuses_to_place_a_graphic_that_fails_lint_or_draw() {
        use plastic_core::time::Time;
        let mut p = browser_project();
        let graphic = |source: &str| plastic_core::model::Media { name: "g".into(), path: Default::default(),
            kind: MediaKind::Code { source: source.into(), width: 16, height: 16, assets: Default::default() } };
        let bad = graphic("export default function Graphic() { return <div>{Math.random()}</div>; }");
        let throwing = graphic("export default function G({time}) { if (time > 0.5) throw new Error('browser draw boom'); return <div>Before</div>; }");
        let good = graphic("export default function Graphic({ time }) { return <div>{time}</div>; }");
        p.media.insert("bad".into(), bad.clone());
        p.media.insert("throwing".into(), throwing.clone());
        p.media.insert("good".into(), good.clone());
        let candidate = |id, media| {
            let mut next = p.clone();
            let selected = place_browser_media(&mut next, id, media, Time::ZERO, 30).unwrap().unwrap();
            let sources = graphic_edit::changed_sources(&p, &next);
            graphic_edit::Approval::start((next, selected), move |cancel| graphic_edit::validate(&repo_root(), std::path::Path::new("."), &sources, cancel))?.finish()
        };
        let err = candidate("bad", bad).unwrap_err();
        assert!(format!("{err:#}").contains("graphic bad") && format!("{err:#}").contains("[nondeterministic-random]"), "{err:#}");
        let err = candidate("throwing", throwing).unwrap_err();
        assert!(format!("{err:#}").contains("graphic throwing") && format!("{err:#}").contains("browser draw boom"), "{err:#}");
        assert!(p.tracks.iter().all(|track| track.items.is_empty()));
        let (next, selected) = candidate("good", good).unwrap();
        let (track, item) = ops::find(&next, &selected).unwrap();
        assert_eq!(next.tracks[track].items[item].content.media(), Some("good"));
    }

    #[test]
    fn browser_uses_the_first_editable_compatible_track() {
        let mut p = browser_project();
        let id = add_still(&mut p);
        assert_eq!(p.tracks.len(), 2);
        let (track, item) = ops::find(&p, &id).unwrap();
        assert_eq!(p.tracks[track].id, "open");
        assert_eq!(p.tracks[track].items[item].start.0, 705_600_000);
        assert_eq!(p.tracks[track].items[item].end.0, 4_233_600_000);
        assert!(p.tracks[0].items.is_empty());
    }

    #[test]
    fn browser_adds_a_compatible_track_when_every_match_is_locked() {
        let mut p = browser_project();
        p.tracks[1].locked = true;
        let id = add_still(&mut p);
        assert_eq!(p.tracks.len(), 3);
        let (track, item) = ops::find(&p, &id).unwrap();
        assert_eq!(p.tracks[track].id, "video-2");
        assert_eq!(p.tracks[track].items[item].content.media(), Some("still"));
        assert!(p.tracks[..2].iter().all(|t| t.locked && t.items.is_empty()));
    }

    #[test]
    fn cached_waveform_levels_are_ready_to_draw() {
        let dir = std::env::temp_dir().join(format!("plastic-wave-cache-{}", std::process::id()));
        let media_dir = dir.join(".plastic/media");
        std::fs::create_dir_all(&media_dir).unwrap();
        std::fs::write(media_dir.join("fixture.peaks.json"), "[2,[0,0.5,1]]").unwrap();
        let cache = MediaCache::new(&dir);
        cache.tx.as_ref().unwrap().send(AssetJob {
            id: "m".into(), key: "fixture".into(), path: dir.join("unused.wav"),
            visual: false, audible: true, peaks_per_asset: MAX_PEAKS,
        }).unwrap();
        let (_, _, asset, status, _) = cache.rx.recv_timeout(Duration::from_secs(2)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(status, AssetStatus::Complete));
        assert_eq!(asset.levels.peak(0, 1), 0.);
        assert_eq!(asset.levels.peak(1, 2), 0.5);
        assert_eq!(asset.levels.peak(0, 3), 1.);
        assert_eq!(asset.levels.between(0.02, 0.03), 0.);
        assert_eq!(asset.levels.between(0.06, 0.07), 0.5);
    }

    #[test]
    fn failed_asset_jobs_become_retryable_after_backoff() {
        let failed = Instant::now();
        assert!(!retry_due(failed, failed));
        assert!(!retry_due(failed, failed + Duration::from_millis(1999)));
        assert!(retry_due(failed, failed + Duration::from_secs(2)));
    }

    #[test]
    fn drain_resubmits_failed_cache_jobs_after_backoff() {
        let (tx, jobs) = channel();
        let (_results_tx, results) = channel();
        let failed = Instant::now() - ASSET_RETRY_BACKOFF;
        let mut cache = MediaCache {
            decoder: Decoder::default(),
            requested: BTreeMap::from([("m".into(), "fingerprint".into())]),
            in_flight: BTreeMap::new(),
            retry_after: BTreeMap::from([("m".into(), failed)]),
            jobs: BTreeMap::from([("m".into(), (PathBuf::from("missing.mov"), true, false))]),
            assets: BTreeMap::new(),
            missing: BTreeSet::new(),
            failed_previews: BTreeSet::new(),
            used: BTreeSet::new(),
            pending: Default::default(),
            peaks_per_asset: MAX_PEAKS,
            thumbnail_age: Default::default(),
            visible_cards: Default::default(),
            retired: Vec::new(),
            tx: Some(tx),
            rx: results,
            worker: None,
        };

        cache.drain(|_| {});

        assert_eq!(
            cache.in_flight.get("m").map(String::as_str),
            Some("fingerprint")
        );
        let AssetJob { id, key, path, visual, audible, .. } = jobs.try_recv().unwrap();
        assert_eq!((id.as_str(), key.as_str()), ("m", "fingerprint"));
        assert_eq!(path, PathBuf::from("missing.mov"));
        assert!(visual);
        assert!(!audible);
        assert!(!cache.retry_after.contains_key("m"));
    }

    #[test]
    fn a_retry_publishes_failure_and_clears_missing_after_recovery() {
        let (tx, _jobs) = channel();
        let (results, rx) = channel();
        let mut cache = MediaCache {
            decoder: Decoder::default(),
            requested: BTreeMap::from([("m".into(), "initial".into())]),
            in_flight: BTreeMap::from([("m".into(), "initial".into())]),
            retry_after: BTreeMap::new(),
            jobs: BTreeMap::from([("m".into(), (PathBuf::from("still.png"), true, false))]),
            assets: BTreeMap::new(),
            missing: BTreeSet::new(),
            failed_previews: BTreeSet::new(),
            used: BTreeSet::new(),
            pending: Default::default(),
            peaks_per_asset: MAX_PEAKS,
            thumbnail_age: Default::default(),
            visible_cards: Default::default(),
            retired: Vec::new(),
            tx: Some(tx),
            rx,
            worker: None,
        };
        results.send(("m".into(), "initial".into(), Asset::default(), AssetStatus::Failed, true)).unwrap();
        assert!(cache.drain(|_| {}), "a failed preview must redraw the card");
        assert!(cache.failed_previews.contains("m"));
        results.send(("m".into(), "initial".into(), Asset::default(), AssetStatus::Failed, true)).unwrap();
        assert!(!cache.drain(|_| {}), "an unchanged failure must not redraw the card");

        cache.missing.insert("m".into());
        let thumbnail = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::new(2, 3))]));
        let preview = |thumbnail| Asset { thumbnail: Some(thumbnail), ..Asset::default() };
        results.send(("m".into(), "initial".into(), preview(thumbnail.clone()), AssetStatus::Complete, false)).unwrap();
        assert!(cache.drain(|_| {}));
        assert!(cache.missing.contains("m"), "a cached thumbnail does not prove the source exists");
        results.send(("m".into(), "initial".into(), preview(thumbnail), AssetStatus::Complete, true)).unwrap();
        assert!(cache.drain(|_| {}));
        let size = cache.assets["m"].thumbnail.as_ref().unwrap().size(0);
        assert_eq!((size.width.0, size.height.0), (2, 3));
        assert!(!cache.missing.contains("m"));
    }
}

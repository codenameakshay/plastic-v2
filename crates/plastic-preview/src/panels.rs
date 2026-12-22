use super::*;
use crate::chrome::{flex_row, heading, meta_text, panel_state, primary_button, short_time, text_button};
use crate::icons::Icon;
use crate::theme as t;
use plastic_core::color::{Lut, LutStage};
use plastic_core::layout::{Binding, Preset};
use plastic_core::model::{BlendMode, CaptionPosition, CaptionStyle, ColorWork, Content, Easing, Grade, Item, KeyProp, Look, TextAlign, TextDecoration, Track, TrackKind, Transition, Word};
use plastic_core::time::Time;
use plastic_media::encode::Codec;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

pub(crate) fn transcript_matches_phrase(text: &str, query: &str) -> bool {
    let phrase = query.trim();
    phrase.is_empty() || text.to_lowercase().contains(&phrase.to_lowercase())
}

#[path = "gui2_caption_presets.rs"]
mod caption_presets;
#[path = "motion_inspector.rs"]
mod motion_inspector;
#[path = "motion_presets.rs"]
mod motion_presets;

#[cfg(test)]
#[path = "u1_inspector_color.rs"]
pub(crate) mod u1_inspector_color;
#[cfg(test)]
#[path = "u1_inspector_transition.rs"]
mod u1_inspector_transition;

#[derive(Clone, Default, PartialEq)]
struct GradeClipboard {
    legacy: Option<Grade>,
    color: ColorWork,
}

struct CopiedGrade {
    project: PathBuf,
    grade: GradeClipboard,
}

impl gpui::Global for CopiedGrade {}

impl GradeClipboard {
    fn from_look(look: &Look) -> Self {
        Self { legacy: look.grade, color: look.color.clone() }
    }

    fn replace(&self, item: &Item) -> Option<Op> {
        let current = GradeClipboard::from_look(color_look(item)?.as_ref());
        if current == *self {
            return None;
        }
        if matches!(item.content, Content::Adjustment { .. }) {
            let mut color = self.color.clone();
            if color.wheels.is_none() { color.wheels = self.legacy; }
            let mut ops = vec![Op::Patch { item: item.id.clone(), set: serde_json::json!({"grade": {
                "sliders": null, "wheels": null, "curves": null, "lut": null, "preset": null
            }}) }];
            if !color.is_empty() {
                ops.push(Op::Patch { item: item.id.clone(), set: serde_json::json!({"grade": color}) });
            }
            return Some(Op::Batch { ops });
        }
        // A patch merges objects. Clear optional fields before pasting so destination-only
        // curves, LUT metadata and legacy RGB balance cannot leak into the copied grade.
        let mut ops = vec![Op::Patch {
            item: item.id.clone(),
            set: serde_json::json!({"look": {"grade": null, "color": {
                "sliders": null, "wheels": null, "curves": null, "lut": null, "preset": null
            }}}),
        }];
        if *self != Self::default() {
            ops.push(Op::Patch {
                item: item.id.clone(),
                set: serde_json::json!({"look": {"grade": self.legacy, "color": self.color}}),
            });
        }
        Some(Op::Batch { ops })
    }
}

/// Replaces the grade of `item` with the one in `look`.
pub(crate) fn paste_grade(look: &Look, item: &Item) -> Option<Op> {
    GradeClipboard::from_look(look).replace(item)
}

fn grade_targets<'a>(project: &'a Project, selection: &'a std::collections::BTreeSet<String>, primary: &'a str) -> impl Iterator<Item = &'a Item> {
    crate::fx_inspector::targets(project, selection, primary)
        .filter(move |item| color_look(item).is_some() && (selection.len() < 2 || !matches!(item.content, Content::Adjustment { .. })))
}

/// `grade` on every selected clip that takes one, as one undo step.
fn grade_edit(project: &Project, selection: &std::collections::BTreeSet<String>, primary: &str, grade: &GradeClipboard) -> Op {
    Op::Batch { ops: grade_targets(project, selection, primary).filter_map(|item| grade.replace(item)).collect() }
}

impl CopiedGrade {
    fn for_project(&self, project: &std::path::Path) -> GradeClipboard {
        let mut grade = self.grade.clone();
        if self.project != project && grade.color.lut.as_ref().is_some_and(|lut| {
            matches!(lut.source, plastic_core::color::LutSource::Cube { .. })
        }) {
            grade.color.lut = None;
        }
        grade
    }
}

fn single_inspector_target(selected: Option<&Item>, count: usize) -> Option<&Item> {
    selected.filter(|_| count <= 1)
}

fn import_cube(path: &std::path::Path) -> Result<Lut> {
    use std::io::Read as _;

    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    anyhow::ensure!(path.extension().and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("cube")), "Choose a .cube file.");
    let info = std::fs::metadata(path)?;
    anyhow::ensure!(info.is_file() && info.len() <= MAX_BYTES,
        "Choose a regular .cube file under 16 MiB.");
    let file = std::fs::File::open(path)?;
    anyhow::ensure!(file.metadata()?.is_file(), "Choose a regular .cube file.");
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    anyhow::ensure!(text.len() as u64 <= MAX_BYTES, "The .cube file is over 16 MiB.");
    plastic_core::color::parse_cube(&text)
}

pub(crate) fn replace_lut(id: &str, lut: Option<Lut>) -> Op {
    replace_lut_path(id, false, lut)
}

fn replace_item_lut(item: &Item, lut: Option<Lut>) -> Op {
    replace_lut_path(&item.id, matches!(item.content, Content::Adjustment { .. }), lut)
}

fn replace_lut_path(id: &str, adjustment: bool, lut: Option<Lut>) -> Op {
    let path: &[&str] = if adjustment { &["grade", "lut"] }
        else { &["look", "color", "lut"] };
    let patch = |lut| Op::Patch { item: id.to_owned(), set: nested(path, lut) };
    let clear = patch(serde_json::Value::Null);
    match lut {
        Some(lut) => Op::Batch { ops: vec![clear, patch(serde_json::json!(lut))] },
        None => clear,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    Caption,
    Colour,
    Motion,
    Words,
    Keys,
    Graphic,
    Transcript,
    CaptionPresets,
}

pub(crate) struct TranscriptEdit {
    pub(crate) original: Item,
    pub(crate) field: crate::editing::TextField,
}

#[derive(Clone, Copy)]
pub enum LayoutField { Start, End, Amount, Ease }

pub(crate) fn layout_preset_edit(project: &Project, item: String, preset: Preset) -> Op {
    let slots = layout_preset_bindings(project, Some(&item), preset);
    Op::Patch { item, set: serde_json::json!({"preset":preset, "slots":slots}) }
}

pub(crate) fn layout_preset_bindings(project: &Project, existing: Option<&str>, preset: Preset) -> Vec<Binding> {
    let saved = existing.and_then(|id| ops::find(project, id))
        .and_then(|(row, column)| match &project.tracks[row].items[column].content {
            Content::LayoutSwitch { slots, .. } => Some(slots.as_slice()),
            _ => None,
        }).unwrap_or_default();
    let mut authored = project.tracks.iter().rev().filter(|track| {
        track.kind == TrackKind::Video && !crate::f4_layouts::generated_source(track)
            && !saved.iter().any(|slot| slot.track_id == track.id && preset.slot(slot.slot_index).is_some())
    });
    (0..).take_while(|&slot_index| preset.slot(slot_index).is_some())
        .filter_map(|slot_index| {
            saved.iter().find(|slot| slot.slot_index == slot_index).cloned()
                .or_else(|| authored.next().map(|track| Binding { slot_index, track_id: track.id.clone() }))
        }).collect()
}

impl LayoutField {
    fn label(self) -> &'static str {
        match self { Self::Start => "Start (s)", Self::End => "End (s)", Self::Amount => "Zoom (%)", Self::Ease => "Ease (s)" }
    }

    fn target(self) -> &'static str {
        match self { Self::Start => "layout_start", Self::End => "layout_end", Self::Amount => "layout_amount", Self::Ease => "layout_ease" }
    }

    pub fn patch(self, value: &str) -> Result<serde_json::Value> {
        let v: f64 = value.trim().parse().map_err(|_| anyhow::anyhow!("Enter a number for {}", self.label()))?;
        anyhow::ensure!(v.is_finite() && (0.0..=1e9).contains(&v), "{} is out of range", self.label());
        Ok(match self {
            Self::Start => serde_json::json!({"start":Time::try_from_secs(v).context("start is out of range")?}),
            Self::End => serde_json::json!({"end":Time::try_from_secs(v).context("end is out of range")?}),
            Self::Amount => serde_json::json!({"zoom":{"scale":v / 100.}}),
            Self::Ease => serde_json::json!({"zoom":{"ease_duration":v}}),
        })
    }
}

impl Panel {
    fn applies_to(self, item: &Item) -> bool {
        match self {
            Self::Caption | Self::CaptionPresets | Self::Words => matches!(item.content, Content::Caption { .. }),
            Self::Colour => color_look(item).is_some(),
            Self::Motion | Self::Keys => look_of(item).is_some(),
            Self::Graphic => matches!(item.content, Content::Code { .. } | Content::Shader(_)),
            Self::Transcript => false,
        }
    }
}

#[derive(Clone)]
struct ExportControlFocus {
    handle: gpui::FocusHandle,
    active: Rc<Cell<bool>>,
}

pub struct ExportSettings {
    pub(crate) destination: u7b_export_dialog::Destination,
    pub(crate) include_media: bool,
    export_scroll: gpui::ScrollHandle,
    scroll_focus: RefCell<HashMap<&'static str, ExportControlFocus>>,
    pub(crate) gif: u7c_gif::GifSettings,
    pub(super) video_range: crate::video_export_range::VideoRange,
    pub(crate) keep_watermark: bool,
    pub(crate) advanced: bool,
    advanced_menu: Option<AdvancedExportField>,
    pub(crate) normalize_loudness: bool,
    pub(crate) target_lufs: f64,
    pub(crate) peak_dbtp: f64,
    pub(crate) srt: bool,
    pub(crate) clean: bool,
    codec: usize,
    format: usize,
    quality: usize,
    pub size: usize,
    resolution_aspect: usize,
    pub fps: usize,
    /// Chosen output file; None exports next to the project.
    pub path: Option<PathBuf>,
    /// Existing output awaiting an explicit Replace or Cancel.
    pub confirmed: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportRate { SameAsProject, Auto, Fixed(u32) }

#[derive(Clone, Copy, PartialEq, Eq)]
enum AdvancedExportField { Format, Codec, Rate, Quality }

impl AdvancedExportField {
    fn key(self) -> &'static str {
        match self {
            Self::Format => "format", Self::Codec => "codec", Self::Rate => "fps", Self::Quality => "quality",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Format => "Format", Self::Codec => "Codec", Self::Rate => "Frame rate", Self::Quality => "Quality",
        }
    }
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            destination: Default::default(), include_media: false,
            export_scroll: Default::default(), scroll_focus: Default::default(),
            gif: Default::default(), video_range: Default::default(), keep_watermark: false, advanced: false, advanced_menu: None,
            normalize_loudness: false, target_lufs: -14.0, peak_dbtp: -1.5, srt: false, clean: false,
            codec: 0, format: 0, quality: 0, size: 1, resolution_aspect: 0, fps: 4,
            path: None, confirmed: None,
        }
    }
}

pub const EXPORT_SIZES: [(&str, u32); 5] = [("Source", 0), ("1080p", 1080), ("720p", 720), ("480p", 480), ("4K", 2160)];
pub(crate) const EXPORT_ASPECTS: [&str; 7] = ["Project", "Landscape 16:9", "Portrait 9:16", "Square 1:1", "Landscape 4:3", "Portrait 3:4", "Portrait 4:5"];
pub const EXPORT_RATES: [(&str, ExportRate); 7] = [("Same as project", ExportRate::SameAsProject), ("30", ExportRate::Fixed(30)),
    ("60", ExportRate::Fixed(60)), ("24", ExportRate::Fixed(24)), ("Auto", ExportRate::Auto),
    ("25", ExportRate::Fixed(25)), ("50", ExportRate::Fixed(50))];
use u7b_export_dialog::VIDEO_FORMATS as EXPORT_FORMATS;
pub(crate) const EXPORT_QUALITY: [(&str, u32); 5] = [("High", 20), ("Very High", 40), ("Very Low", 1), ("Low", 4), ("Medium", 10)];

impl ExportSettings {
    pub(crate) fn reset_advanced(&mut self, advanced: bool) {
        self.advanced = advanced;
        self.advanced_menu = None;
    }

    pub(super) fn reveal_on_focus(&self, key: &'static str, button: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Preview>) -> gpui::Stateful<gpui::Div> {
        let ExportControlFocus { handle, active } = self.scroll_focus.borrow_mut().entry(key)
            .or_insert_with(|| ExportControlFocus {
                handle: cx.focus_handle().tab_index(0).tab_stop(true),
                active: Rc::default(),
            }).clone();
        let scroll = self.export_scroll.clone();
        button.track_focus(&handle).child(gpui::canvas(move |bounds, window, _| {
            let focused = handle.is_focused(window);
            if !active.replace(focused) && focused {
                let viewport = scroll.bounds();
                let margin = px(t::FOCUS_WIDTH + 2.);
                let offset = scroll.offset();
                let shift = if bounds.top() < viewport.top() + margin {
                    viewport.top() + margin - bounds.top()
                } else if bounds.bottom() > viewport.bottom() - margin {
                    viewport.bottom() - margin - bounds.bottom()
                } else { px(0.) };
                if shift != px(0.) {
                    let scroll = scroll.clone();
                    window.on_next_frame(move |window, _| {
                        if scroll.offset() == offset {
                            scroll.set_offset(gpui::point(offset.x, offset.y + shift));
                            window.refresh();
                        }
                    });
                }
            }
        }, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
    }

    pub(crate) fn with_advanced(advanced: bool) -> Self {
        if advanced { Self { advanced, size: 0, fps: 0, ..Default::default() } } else { Self::default() }
    }

    pub(crate) fn for_project(dir: &Path, advanced: bool) -> Self {
        let mut settings = Self::with_advanced(advanced);
        let Ok(bytes) = std::fs::read(dir.join(".plastic/export-preset.json")) else { return settings };
        let Ok(saved) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return settings };
        if saved["version"].as_u64() != Some(1) { return settings; }
        settings.video_range.saved = crate::video_export_range::SavedRange::from_json(&saved["video_range"]);
        if let Some(format) = saved["format"].as_str()
            && let Some(index) = EXPORT_FORMATS.iter().position(|(label, _)| *label == format)
        {
            settings.format = index;
        }
        if let Some(codec) = saved["codec"].as_str()
            && let Some(index) = EXPORT_FORMATS[settings.format].1.iter().position(|(label, _, _)| *label == codec)
        {
            settings.codec = index;
        }
        if let Some(size) = saved["size"].as_str()
            && let Some(index) = EXPORT_SIZES.iter().position(|(label, _)| *label == size)
        {
            settings.size = index;
        }
        if let Some(aspect) = saved["aspect"].as_str()
            && let Some(index) = EXPORT_ASPECTS.iter().position(|label| *label == aspect)
        {
            settings.resolution_aspect = index;
        }
        if let Some(fps) = saved["fps"].as_str()
            && let Some(index) = EXPORT_RATES.iter().position(|(label, _)| *label == fps)
        {
            settings.fps = index;
        }
        if let Some(quality) = saved["quality"].as_str()
            && let Some(index) = EXPORT_QUALITY.iter().position(|(label, _)| *label == quality)
        {
            settings.quality = index;
        }
        settings
    }

    pub(crate) fn save_for_project(&self, dir: &Path, read_only: bool) -> Result<()> {
        anyhow::ensure!(!read_only, "read-only project settings cannot be changed");
        let aspect = EXPORT_ASPECTS[self.resolution_aspect];
        crate::app::atomic_json(&dir.join(".plastic/export-preset.json"), &serde_json::json!({
            "version": 1,
            "format": EXPORT_FORMATS[self.format].0,
            "codec": EXPORT_FORMATS[self.format].1[self.codec].0,
            "size": EXPORT_SIZES[self.size].0,
            "aspect": aspect,
            "fps": EXPORT_RATES[self.fps].0,
            "quality": EXPORT_QUALITY[self.quality].0,
            "video_range": self.video_range.saved.to_json(),
        }))
    }

    pub(crate) fn mode(&self) -> u7b_export_dialog::ExportMode {
        use u7b_export_dialog::{Destination, ExportMode};
        match self.destination {
            Destination::Video => ExportMode::Video {
                extra: EXPORT_FORMATS[self.format].1[self.codec].2,
                watermark: self.keep_watermark,
                audio: plastic_render::export::AudioExportOptions {
                    target_lufs: self.normalize_loudness.then_some(self.target_lufs),
                    limiter_ceiling_dbtp: self.normalize_loudness.then_some(self.peak_dbtp),
                },
                srt: self.srt,
                clean: self.clean,
            },
            Destination::Gif => ExportMode::Gif { settings: self.gif, watermark: self.keep_watermark },
            destination => ExportMode::new(destination, self.include_media),
        }
    }

    pub(crate) fn requires_new_destination(&self) -> bool {
        self.destination.timeline() && self.include_media
    }

    pub(crate) fn apply_shortcut(&mut self, key: &str) {
        use u7b_export_dialog::Destination;
        match (self.destination, key) {
            (Destination::Gif, "s") => self.gif.cycle_size(),
            (Destination::Gif, "f") => self.gif.cycle_rate(),
            (Destination::Video, "c") => self.cycle_codec(),
            (Destination::Video, "s") => self.size = (self.size + 1) % EXPORT_SIZES.len(),
            (Destination::Video, "f") => self.fps = (self.fps + 1) % EXPORT_RATES.len(),
            _ => {}
        }
    }

    pub(crate) fn apply_preset(&mut self, preset: &crate::pro_export::Preset) {
        (self.format, self.codec, self.size, self.resolution_aspect, self.fps) =
            (preset.format, preset.codec, preset.size, preset.aspect, preset.fps);
        if let Some(quality) = preset.quality { self.quality = quality; }
        self.advanced_menu = None;
    }

    /// The preset the settings still match; any hand edit to a preset field clears it.
    pub(crate) fn active_preset(&self) -> Option<usize> {
        crate::pro_export::PRESETS.iter().position(|p| {
            (self.format, self.codec, self.size, self.resolution_aspect, self.fps) == (p.format, p.codec, p.size, p.aspect, p.fps)
                && p.quality.is_none_or(|quality| quality == self.quality)
        })
    }

    pub fn codec(&self) -> Codec { EXPORT_FORMATS[self.format].1[self.codec].1 }
    pub fn bitrate(&self) -> u32 { EXPORT_QUALITY[self.quality].1 }

    pub(crate) fn rate(&self) -> ExportRate { EXPORT_RATES[self.fps].1 }

    fn rate_label(&self, canvas_fps: u32) -> String {
        match self.rate() {
            ExportRate::SameAsProject => format!("{canvas_fps} fps · Same as project"),
            ExportRate::Auto => "Auto fps".into(),
            ExportRate::Fixed(fps) => format!("{fps} fps"),
        }
    }

    pub fn cycle_codec(&mut self) {
        self.codec = (self.codec + 1) % EXPORT_FORMATS[self.format].1.len();
    }

    pub(crate) fn cycle_format(&mut self) {
        let current = EXPORT_FORMATS[self.format].1[self.codec].0;
        self.format = (self.format + 1) % EXPORT_FORMATS.len();
        self.codec = EXPORT_FORMATS[self.format].1.iter().position(|(label, _, _)| *label == current).unwrap_or(0);
    }

    pub(crate) fn codec_label(&self) -> &'static str { EXPORT_FORMATS[self.format].1[self.codec].0 }

    pub fn resolution(&self, width: u32, height: u32) -> Option<(u32, u32)> {
        self.resolution_for_size(self.size, width, height)
    }

    fn resolution_for_size(&self, size: usize, width: u32, height: u32) -> Option<(u32, u32)> {
        let short = EXPORT_SIZES[size].1;
        if short == 0 {
            return None;
        }
        let ratio = match self.resolution_aspect {
            1 => Some((16, 9)),
            2 => Some((9, 16)),
            3 => Some((1, 1)),
            4 => Some((4, 3)),
            5 => Some((3, 4)),
            6 => Some((4, 5)),
            _ => None,
        };
        if let Some((numerator, denominator)) = ratio {
            let even = |value: f64| ((value / 2.).round() as u32).saturating_mul(2);
            return Some(if numerator >= denominator {
                (even(f64::from(short) * f64::from(numerator) / f64::from(denominator)), short)
            } else {
                (short, even(f64::from(short) * f64::from(denominator) / f64::from(numerator)))
            });
        }
        let other = |long: u32, old_short: u32| {
            ((f64::from(long) / f64::from(old_short) * f64::from(short) / 2.).round() as u32).saturating_mul(2)
        };
        Some(if width >= height { (other(width, height), short) } else { (short, other(height, width)) })
    }

    fn summary(&self, canvas: &plastic_core::model::Canvas, duration: plastic_core::time::Time) -> String {
        use u7b_export_dialog::Destination;
        match self.destination {
            Destination::Video => {
                let (w, h) = self.resolution(canvas.width, canvas.height).unwrap_or((canvas.width, canvas.height));
                format!("{} · {w} × {h} · {} · Entire timeline", EXPORT_FORMATS[self.format].0, self.rate_label(canvas.fps))
            }
            Destination::Gif => self.gif.summary(canvas, duration),
            destination => {
                let format = destination.extension("").to_uppercase();
                let media = if self.include_media { "Copy media" } else { "Link original media" };
                format!("{format} · Entire timeline · {media}")
            }
        }
    }
}

pub enum ExportOutcome {
    Ready(PathBuf, Option<crate::video_export_range::Span>),
    Cancelled,
    Failed(String),
}

impl ExportOutcome {
    pub fn status(&self) -> String {
        match self {
            Self::Ready(path, _) => format!("exported {}", path.display()),
            Self::Cancelled => "export cancelled".into(),
            Self::Failed(error) => error.clone(),
        }
    }
}

const TRANSITIONS: [&str; 27] = [
    "none",
    "fade",
    "dissolve",
    "fly",
    "push-left",
    "push-right",
    "wipe-left",
    "wipe-right",
    "zoom",
    "cross-zoom",
    "light-leak",
    "film-burn",
    "chromatic-aberration",
    "glitch",
    "radial-wipe",
    "mask-glitch",
    "whip-pan",
    "spin",
    "flash",
    "iris",
    "clock-wipe",
    "blinds",
    "pixelate",
    "luma-wipe",
    "ripple",
    "page-curl",
    "ink-bleed",
];

type TransitionChoices = &'static [(&'static str, &'static str)];

pub(crate) fn transition_groups() -> &'static [(&'static str, TransitionChoices)] {
    &[
        ("Simple", &[("dissolve", "Dissolve"), ("fade", "Fade"), ("push", "Push"),
            ("wipe", "Wipe"), ("zoom", "Zoom"), ("fly", "Fly")]),
        ("Stylized", &[("light-leak", "Light Leak"), ("film-burn", "Film Burn"),
            ("glitch", "Glitch"), ("chromatic-aberration", "Chromatic"),
            ("ink-bleed", "Ink Bleed"), ("radial-wipe", "Radial Wipe"), ("mask-glitch", "Mask Glitch"),
            ("flash", "Flash"), ("pixelate", "Pixelate"), ("ripple", "Ripple")]),
        ("Camera", &[("whip-pan", "Whip Pan"), ("spin", "Spin"), ("cross-zoom", "Cross Zoom")]),
        ("Shapes", &[("iris", "Iris"), ("clock-wipe", "Clock Wipe"), ("blinds", "Blinds"),
            ("luma-wipe", "Luma Wipe"), ("page-curl", "Page Curl")]),
    ]
}

#[test]
fn u6c_transition_groups_offer_simple_and_stylized_presets() {
    let groups = transition_groups();
    let ids = |choices: TransitionChoices| choices.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    assert_eq!(groups.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["Simple", "Stylized", "Camera", "Shapes"]);
    assert_eq!(ids(groups[0].1), ["dissolve", "fade", "push", "wipe", "zoom", "fly"]);
    assert_eq!(ids(groups[1].1), ["light-leak", "film-burn", "glitch", "chromatic-aberration",
        "ink-bleed", "radial-wipe", "mask-glitch", "flash", "pixelate", "ripple"]);
    for preset in plastic_core::motion::TRANSITIONS.into_iter().filter(|preset| *preset != "morph-cut") {
        assert!(groups.iter().any(|(_, choices)| ids(choices).contains(&preset)), "{preset} has no button");
        assert!(TRANSITIONS.iter().any(|known| known.strip_suffix("-left").unwrap_or(known) == preset), "{preset} is not in the cycle");
    }
}
const SLIDERS: [&str; 7] = [
    "exposure",
    "contrast",
    "temperature",
    "tint",
    "saturation",
    "highlights",
    "shadows",
];
const COLOUR_LABELS: [&str; 7] = [
    "Exposure", "Contrast", "Temperature", "Tint", "Saturation", "Highlights", "Shadows",
];
const COLOUR_PATHS: [&[&str]; 7] = [
    &["look", "color", "sliders", "exposure"],
    &["look", "color", "sliders", "contrast"],
    &["look", "color", "sliders", "temperature"],
    &["look", "color", "sliders", "tint"],
    &["look", "color", "sliders", "saturation"],
    &["look", "color", "sliders", "highlights"],
    &["look", "color", "sliders", "shadows"],
];
const ADJUSTMENT_COLOUR_PATHS: [&[&str]; 7] = [
    &["grade", "sliders", "exposure"], &["grade", "sliders", "contrast"],
    &["grade", "sliders", "temperature"], &["grade", "sliders", "tint"],
    &["grade", "sliders", "saturation"], &["grade", "sliders", "highlights"],
    &["grade", "sliders", "shadows"],
];
const COLOUR_TARGETS: [&str; 7] = [
    "colour_0", "colour_1", "colour_2", "colour_3", "colour_4", "colour_5", "colour_6",
];

fn colour_fields(item: &Item, look: &Look) -> [Field; 7] {
    let sliders = serde_json::to_value(look.color.sliders.clone().unwrap_or_default())
        .unwrap_or_default();
    std::array::from_fn(|n| {
        let limit = if n == 0 { 5. } else { 100. };
        Field {
            label: COLOUR_LABELS[n], value: sliders[SLIDERS[n]].as_f64().unwrap_or(0.),
            step: if n == 0 { 0.1 } else { 5. }, min: -limit, max: limit,
            path: if matches!(item.content, Content::Adjustment { .. }) { ADJUSTMENT_COLOUR_PATHS[n] } else { COLOUR_PATHS[n] },
        }
    })
}

pub fn look_of(item: &Item) -> Option<&Look> {
    match &item.content {
        Content::Video { look, .. }
        | Content::Image { look, .. }
        | Content::Text { look, .. }
        | Content::Code { look, .. } => Some(look),
        _ => None,
    }
}

pub(crate) fn color_look(item: &Item) -> Option<Cow<'_, Look>> {
    match &item.content {
        Content::Adjustment { grade, effects } if effects.is_empty() => Some(Cow::Owned(Look {
            color: (**grade).clone(), grade: grade.wheels, ..Look::default()
        })),
        Content::Adjustment { .. } => None,
        _ => look_of(item).map(Cow::Borrowed),
    }
}

fn cycle<'a>(values: &'a [&str], current: &str, delta: i32) -> &'a str {
    let n = values.iter().position(|v| *v == current).unwrap_or(0) as i32;
    values[(n + delta).rem_euclid(values.len() as i32) as usize]
}

fn transition_direction(direction: &str) -> Option<&'static str> {
    match direction {
        "left" => Some("left"),
        "right" => Some("right"),
        "top" | "up" => Some("top"),
        "bottom" | "down" => Some("bottom"),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Cut<'a> {
    outgoing: &'a Item,
    incoming: &'a Item,
}

impl Cut<'_> {
    fn transition(self) -> Option<Transition> {
        look_of(self.outgoing).and_then(|look| look.transition_out.clone())
            .or_else(|| look_of(self.incoming).and_then(|look| look.transition_in.clone()))
    }

    fn maximum(self, preset: &str) -> Time {
        let length = |item: &Item| Time(item.end.0.saturating_sub(item.start.0));
        let cap = Time::from_millis(2000).min(length(self.outgoing)).min(length(self.incoming));
        let step = Time::from_millis(if preset == "mask-glitch" { 10 } else { 100 });
        if cap < step { cap } else { Time(cap.0 / step.0 * step.0) }
    }

    fn accepts(self, preset: &str) -> bool {
        preset != "mask-glitch" || matches!(self.incoming.content, Content::Video { .. })
    }

    fn edits(self, mut transition: Option<Transition>) -> Vec<Op> {
        if let Some(tr) = &mut transition {
            if !self.accepts(&tr.preset) {
                return Vec::new();
            }
            let duration = tr.duration.unwrap_or_else(|| transition_default(&tr.preset));
            tr.duration = Some(duration.min(self.maximum(&tr.preset)));
        }
        [
            transition_edit(self.outgoing, false, transition.as_ref()),
            transition_edit(self.incoming, true, transition.as_ref()),
        ].into()
    }
}

fn transition_default(preset: &str) -> Time {
    Time::from_secs_ms(f64::from(plastic_core::motion::default_duration(preset)))
}

fn transition_edit(item: &Item, incoming: bool, transition: Option<&Transition>) -> Op {
    let value = transition.map_or(serde_json::Value::Null, |tr| serde_json::json!({
        "preset":tr.preset, "duration":tr.duration, "direction":tr.direction, "easing":tr.easing
    }));
    Op::Patch {
        item: item.id.clone(),
        set: nested(&["look", if incoming { "transition_in" } else { "transition_out" }], value),
    }
}

fn track_cuts(track: &Track) -> impl Iterator<Item = Cut<'_>> {
    let mut clips: Vec<_> = track.items.iter().filter(|item| {
        item.start < item.end && item.bound_matte().is_none()
            && matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Text { .. })
    }).collect();
    clips.sort_by_key(|item| item.start);
    clips.into_iter().scan(None, |previous, incoming| {
        let cut = previous.replace(incoming).and_then(|outgoing: &Item| {
            (outgoing.end.0.abs_diff(incoming.start.0) < Time::from_millis(10).0 as u64)
                .then_some(Cut { outgoing, incoming })
        });
        Some(cut)
    }).flatten()
}

fn cuts(project: &Project) -> impl Iterator<Item = Cut<'_>> {
    project.tracks.iter().filter(|track| !track.locked).flat_map(track_cuts)
}

pub(crate) fn transition_drop_edit(project: &Project, row: usize, at: Time, tolerance: Time, preset: &str) -> Option<Op> {
    transition_catalog_edit(project, row, at, tolerance, preset).map(|(op, _)| op)
}

pub(crate) fn transition_catalog_edit(project: &Project, row: usize, at: Time, tolerance: Time, preset: &str) -> Option<(Op, Time)> {
    let track = project.tracks.get(row).filter(|track| track.kind == TrackKind::Video && !track.locked && track.visible)?;
    let (_, cut) = track_cuts(track).filter(|cut| !cut.outgoing.hidden && !cut.incoming.hidden)
        .map(|cut| (cut.incoming.start.0.abs_diff(at.0), cut)).filter(|(distance, _)| *distance <= tolerance.0 as u64)
        .min_by_key(|(distance, cut)| (*distance, cut.incoming.start))?;
    let ops = cut.edits(Some(Transition { preset: preset.into(), duration: None, direction: None, easing: None }));
    let duration = transition_default(preset).min(cut.maximum(preset));
    let sample_at = cut.incoming.start - Time(duration.0 / 2);
    (!ops.is_empty()).then_some((Op::Batch { ops }, sample_at))
}

fn cut_for<'a>(project: &'a Project, item: &Item, incoming: bool) -> Option<Cut<'a>> {
    cuts(project).find(|cut| (if incoming { cut.incoming } else { cut.outgoing }).id == item.id)
}

fn transition_at(project: &Project, item: &Item, incoming: bool) -> Option<Transition> {
    let look = look_of(item)?;
    if let Some(cut) = cut_for(project, item, incoming) {
        return cut.transition();
    }
    if incoming { look.transition_in.clone() } else { look.transition_out.clone() }
}

fn apply_all_cuts(project: &Project, mut transition: Transition) -> Op {
    transition.duration.get_or_insert(Time::from_millis(500));
    Op::Batch {
        ops: cuts(project).flat_map(|cut| cut.edits(Some(transition.clone()))).collect(),
    }
}

fn audio_fade(item: &Item, incoming: bool) -> Option<(&'static str, &'static str, Easing)> {
    let (_, _, gain, _) = item.content.sound()?;
    let gain_key = if matches!(item.content, Content::Video { .. }) { "audio" } else { "gain" };
    let (duration, key, easing) = if incoming {
        (gain.fade_in, "fade_in_easing", gain.fade_in_easing)
    } else {
        (gain.fade_out, "fade_out_easing", gain.fade_out_easing)
    };
    (duration? > Time::ZERO).then_some((gain_key, key, easing))
}

fn audio_fade_edit(item: &Item, incoming: bool, easing: Easing) -> Option<Op> {
    let (gain, key, current) = audio_fade(item, incoming)?;
    (current != easing).then(|| Op::Patch {
        item: item.id.clone(),
        set: nested(&[gain, key], serde_json::json!(easing)),
    })
}

fn caption_reset(item: &Item) -> Option<Op> {
    if !matches!(item.content, Content::Caption { .. }) {
        return None;
    }
    let set = serde_json::json!({"style": {
        "position": null, "transform": null, "opacity": 1.0, "highlight": "",
        "overrides": {
            "font_size": null, "font_family": null, "font_weight": null,
            "italic": null, "text_color": null, "text_decoration": null,
            "background_color": null, "background_opacity": null,
            "shadow_color": null, "shadow_blur": null, "shadow_x": null, "shadow_y": null,
            "offset_y": null
        }
    }});
    Some(Op::Patch { item: item.id.clone(), set })
}

fn caption_reset_with_composition(project: &Project, item: &Item) -> Option<Op> {
    let Content::Caption { style, .. } = &item.content else { return None };
    if crate::editing::track_locked(project, &item.id) {
        return None;
    }
    let mut ops = caption_layer::composition_edits(
        project,
        std::slice::from_ref(&item.id),
        caption_presets::subject_preset(&style.preset),
    );
    ops.push(caption_reset(item)?);
    Some(Op::Batch { ops })
}

#[test]
fn u6d_caption_reset_restores_the_preset_composition() {
    use serde_json::json;
    for (preset, override_mode, behind) in [("landmark", "front", true), ("classic", "behind-subject", false)] {
        let base = u1_inspector_color::fixture(json!([{
            "id":"captions", "name":"Captions", "kind":"caption", "visible":true, "muted":false,
            "items":[{"id":"caption", "name":"Caption", "type":"caption", "start":0,
                "end":Time::from_millis(1000), "text":"same words", "words":[],
                "style":{"preset":preset,"highlight":"","transform":{"x":120,"y":0,"scale":1,"rotation":0}},
                "unsupported":{"captionComposition":{"mode":override_mode}}}]
        }, {
            "id":"video", "name":"Video", "kind":"video", "visible":true, "muted":false,
            "items":[{"id":"speaker", "name":"Speaker", "type":"video", "media":"source",
                "start":0, "end":Time::from_millis(1000), "src_in":0,
                "look":Look::default()}]
        }]), json!({"source":{"name":"Speaker","path":"speaker.mp4","type":"video",
            "width":320,"height":180,"duration":Time::from_millis(1000),"has_audio":false}}));
        let caption = &base.tracks[0].items[0];
        let op = caption_reset_with_composition(&base, caption).unwrap();
        let next = prepare_project_edit(&base, &op).unwrap().project;
        let reset = &next.tracks[0].items[0];
        assert_eq!(reset.behind_subject(), behind);
        assert_eq!((reset.start, reset.end), (caption.start, caption.end));
        let Content::Caption { text, style, .. } = &reset.content else { panic!("caption lost") };
        assert_eq!(text, "same words");
        assert_eq!(style.preset, preset);
        assert!(style.transform.is_none());
        let Content::Video { look, .. } = &next.tracks[1].items[0].content else { panic!("video lost") };
        assert_eq!(look.source_mattes.as_ref().is_some_and(|v| v.subject_occlusion.is_some()), behind);
    }
}

fn text_format(item: &Item, control: &str) -> Option<(&'static [&'static str], serde_json::Value, bool)> {
    let (path, value, active): (&'static [&'static str], _, _) = match (&item.content, control) {
        (Content::Text { style, .. }, "format_bold") =>
            (&["style", "font_weight"], serde_json::json!(if style.font_weight >= 600 { 400 } else { 700 }), style.font_weight >= 600),
        (Content::Text { style, .. }, "format_italic") =>
            (&["style", "italic"], serde_json::json!(!style.italic), style.italic),
        (Content::Text { style, .. }, "format_underline" | "format_strike") => {
            let decoration = if control == "format_underline" { TextDecoration::Underline } else { TextDecoration::LineThrough };
            let active = style.decoration == decoration;
            let next = if active { TextDecoration::None } else { decoration };
            (&["style", "decoration"], serde_json::json!(next), active)
        }
        (Content::Text { style, .. }, "format_left" | "format_center" | "format_right" | "format_justify") => {
            let align = match control {
                "format_left" => TextAlign::Left,
                "format_right" => TextAlign::Right,
                "format_justify" => TextAlign::Justify,
                _ => TextAlign::Center,
            };
            (&["style", "align"], serde_json::json!(align), style.align == align)
        }
        _ => return None,
    };
    Some((path, nested(path, value), active))
}

#[cfg(test)]
#[test]
fn u6b_title_format_changes_and_toggles_decoration() {
    let mut project = u1_inspector_color::fixture(serde_json::json!([{
        "id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,
        "items":[{"id":"title","name":"Title","type":"text","text":"A title","start":0,
            "end":Time::from_millis(2000),"look":Look::default(),"style":{"italic":true}}]
    }]), serde_json::json!({}));
    for (control, expected_align, expected_decoration) in [
        ("format_justify", TextAlign::Justify, TextDecoration::None),
        ("format_underline", TextAlign::Justify, TextDecoration::Underline),
        ("format_strike", TextAlign::Justify, TextDecoration::LineThrough),
        ("format_strike", TextAlign::Justify, TextDecoration::None),
    ] {
        let item = &project.tracks[0].items[0];
        let (_, set, _) = text_format(item, control).expect("title formatting action exists");
        let op = Op::Patch { item: item.id.clone(), set };
        ops::apply(&mut project, &op).unwrap();
        let Content::Text { text, style, .. } = &project.tracks[0].items[0].content else { panic!("expected title") };
        assert_eq!((style.align, style.decoration), (expected_align, expected_decoration));
        assert!(style.italic);
        assert_eq!(text, "A title");
    }
}

fn title_style_to_tracks(project: &Project, source: &Item, selection: &[String]) -> Option<Op> {
    let Content::Text { style, look, .. } = &source.content else { return None };
    let original = serde_json::to_value(style).ok()?;
    let fields = ["font_family", "font_size", "font_weight", "italic", "color", "align",
        "line_height", "letter_spacing", "stroke_color", "stroke_width", "shadow_color",
        "shadow_blur", "shadow_x", "shadow_y", "background_color", "background_opacity",
        "border_color", "border_width"];
    let mut copied: serde_json::Map<_, _> = fields.into_iter()
        .map(|key| (key.to_owned(), original[key].clone())).collect();
    copied.insert("decoration".into(), serde_json::json!(style.decoration));
    let set = serde_json::json!({"style": copied, "look": {"radius_px": look.radius_px}});
    let ops: Vec<_> = project.tracks.iter()
        .filter(|track| !track.locked && track.items.iter().any(|item| selection.contains(&item.id)))
        .flat_map(|track| &track.items)
        .filter(|item| item.id != source.id && matches!(item.content, Content::Text { .. }))
        .map(|item| Op::Patch { item: item.id.clone(), set: set.clone() }).collect();
    (!ops.is_empty()).then_some(Op::Batch { ops })
}

/// Keys what shows at the playhead on four properties, without disturbing other animation tracks.
pub fn keyframes(item: &Item, at: plastic_core::time::Time) -> Option<serde_json::Value> {
    let look = look_of(item)?;
    if item.end < item.start { return None; }
    let local = crate::keyed_edit::local_time(item, at);
    let mut tracks = look.keyframes.clone();
    for property in [KeyProp::X, KeyProp::Y, KeyProp::Scale, KeyProp::Opacity] {
        crate::keyed_edit::set_key(&mut tracks, property, local, crate::keyed_edit::shown_value(look, property, local));
    }
    Some(serde_json::json!({"look":{"keyframes": tracks}}))
}

fn evenly_spaced_words(text: &str, duration: plastic_core::time::Time) -> Result<Vec<Word>> {
    let tokens: Vec<_> = text.split_whitespace().collect();
    let n = i64::try_from(tokens.len()).context("too many caption words")?;
    if n == 0 {
        return Ok(Vec::new());
    }
    anyhow::ensure!(
        duration.0 >= n,
        "caption is too short to give every word a positive span"
    );
    Ok(tokens
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let start = duration.0 as i128 * i as i128 / n as i128;
            let end = duration.0 as i128 * (i as i128 + 1) / n as i128;
            Word {
                text: (*text).into(),
                start: plastic_core::time::Time(start as i64),
                end: plastic_core::time::Time(end as i64),
            }
        })
        .collect())
}

pub fn button(id: &'static str, label: impl Into<gpui::SharedString>) -> gpui::Stateful<gpui::Div> {
    text_button(id, label)
}

pub fn row() -> gpui::Div {
    flex_row().flex_none().h(px(28.))
}

pub(crate) fn section(title: &'static str) -> gpui::Div {
    div().flex().flex_col().gap(px(t::MD)).pb(px(t::LG)).mb(px(t::XL))
        .border_b_1().border_color(gpui::rgba(t::BORDER))
        .child(inspector_heading(title).pb(px(t::XS)))
}

fn inspector_heading(title: &str) -> gpui::Div {
    div().flex().items_center().gap(px(t::SECTION * 0.06)).font_weight(gpui::FontWeight::SEMIBOLD)
        .text_size(t::ui(t::SECTION)).line_height(t::ui(t::META_LINE)).text_color(rgb(t::SECONDARY))
        .children(title.to_uppercase().chars().map(|letter| if letter == ' ' { div().w(px(3.)) }
            else { div().child(letter.to_string()) }))
}

fn caption_group(title: &'static str) -> gpui::Div {
    div().flex().flex_col().gap(px(t::MD)).child(inspector_heading(title))
}

fn clip_time_fields(start: Time, end: Time) -> [(&'static str, String); 3] {
    let ms = |time: Time| (time.secs() * 1000.).round() as u64;
    let (start, end) = (ms(start), ms(end));
    let label = crate::chrome::timecode_millis;
    [("Start", label(start)), ("End", label(end)), ("Duration", label(end.saturating_sub(start)))]
}

fn panel_owns_key(panel: Panel, key: &str) -> bool {
    panel == Panel::Caption && matches!(key, "-" | "+" | "=" | "p")
}

impl Preview {
    pub(super) fn visible_cut_thumbs(&self, window: &Window) -> Vec<crate::browser::CutThumbKey> {
        if self.asleep() || self.panel != Some(Panel::Motion)
            || !self.chrome.panel_open(crate::chrome::SidePanel::Inspector, f32::from(window.viewport_size().width))
        {
            return Vec::new();
        }
        let Some(item) = self.selected_item() else { return Vec::new() };
        [true, false].into_iter().filter_map(|incoming| cut_for(&self.project, item, incoming))
            .filter(|cut| cut.transition().is_some())
            .flat_map(|cut| [(cut.outgoing, true), (cut.incoming, false)])
            .filter_map(|(item, outgoing)| self.cut_thumb_key(item, outgoing)).collect()
    }

    fn transition_thumbs(&self, cut: Cut<'_>, group: usize) -> gpui::Div {
        let mut row = flex_row().gap(px(t::SM)).w_full().items_start();
        for (item, outgoing, label, side) in [
            (cut.outgoing, true, "Outgoing clip", "out"),
            (cut.incoming, false, "Incoming clip", "in"),
        ] {
            row = row.child(div().flex_1().min_w(px(0.)).flex().flex_col()
                .text_size(t::ui(t::META)).child(label)
                .child(div().truncate().child(item.name.clone()))
                .when_some(self.cut_thumb_image(item, outgoing), |column, image| {
                    column.child(div().relative().w_full().h(px(56.))
                        .child(self.chrome.measured.mark(format!("transition_thumb_{group}_{side}")))
                        .child(img(image).size_full().object_fit(gpui::ObjectFit::Contain)))
                }));
        }
        row
    }

    pub fn conflict_banner(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.conflicts.is_empty() {
            return div().into_any_element();
        }
        let (message, can_keep_ours) = super::conflict_presentation(
            self.conflicts.len(),
            self.merge_blocked,
        );
        let mut banner = row()
            .px_3()
            .h(px(36.))
            .bg(rgb(t::CONFLICT))
            .text_size(t::ui(t::UI))
            .child(div().id("conflict-message").flex_1().min_w(px(0.)).truncate()
                .tooltip(t::tip(message.clone())).child(message))
            .child(
                self.chrome.measured.target(button("take-theirs", "Take theirs"), "take_theirs")
                    .on_click(cx.listener(|this, _, _, cx| {
                    this.take_theirs();
                    cx.notify();
                })),
            );
        if can_keep_ours {
            banner = banner.child(
                button("keep-ours", "Keep yours").on_click(cx.listener(|this, _, _, cx| {
                    this.save(true);
                    cx.notify();
                })),
            );
        }
        banner.into_any_element()
    }
    /// Keys the open tab takes before the shortcuts.
    pub fn panel_key(&mut self, key: &str) -> bool {
        if !self.panel.is_some_and(|panel| panel_owns_key(panel, key)
            && self.selected_item().is_some_and(|item| panel.applies_to(item)))
        {
            return false;
        }
        match key {
            "-" | "+" | "=" => self.caption_words(if key == "-" { -1 } else { 1 }),
            _ => {
                use plastic_core::model::CaptionPosition;
                let Some(Item {
                    content: Content::Caption { style, .. },
                    ..
                }) = self.selected_item()
                else {
                    return false;
                };
                let position = match style.position {
                    Some(CaptionPosition::Top) => "center",
                    Some(CaptionPosition::Center) => "bottom",
                    _ => "top",
                };
                self.patch_selected(serde_json::json!({"style":{"position":position}}));
            }
        }
        true
    }
    pub fn inspector(&self, width: f32, compact: bool, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut panel = div().id("inspector").w(px(width)).h_full().flex_none().flex().flex_col()
            .bg(rgb(t::SURFACE)).border_l_1().border_color(gpui::rgba(t::BORDER_STRONG))
            .child(flex_row().h(t::ui(if compact { 34. } else { 40. })).flex_none().px(px(t::LG))
                .border_b_1().border_color(gpui::rgba(t::BORDER))
                .justify_between().child(heading(if self.panel == Some(Panel::Transcript) { "Transcript" } else { "Inspector" }))
                .child(self.chrome.measured.editor_action(t::keyboard_button(button("transcript-tab",
                    if self.panel == Some(Panel::Transcript) { "Properties" } else { "Transcript" })), "caption_transcript", cx,
                    |this, _, cx| {
                        this.reset_transcript_search();
                        this.panel = if this.panel == Some(Panel::Transcript)
                            && this.selected_item().is_some_and(|item| Panel::Caption.applies_to(item))
                        { Some(Panel::Caption) } else if this.panel == Some(Panel::Transcript)
                        { None } else { Some(Panel::Transcript) };
                        cx.notify();
                    }))
                .when(compact && self.chrome.layout_width(width) >= 256. && self.selected.is_some(), |r| r.child(div().text_size(t::ui(t::META))
                    .text_color(rgb(t::TERTIARY)).child("Scroll for more"))));
        if self.panel == Some(Panel::Transcript) {
            return panel.child(self.transcript(window, cx)).into_any_element();
        }
        let Some(item) = self.selected_item() else {
            if let Some(track) = self.layout_track.as_ref().and_then(|id| self.project.tracks.iter().find(|t| &t.id == id)) {
                let mut list = section("Layout windows");
                for (n, item) in track.items.iter().enumerate() {
                    let label = match item.content {
                        Content::LayoutSwitch { preset, .. } => preset.label().to_owned(),
                        Content::LayoutZoom { zoom } => format!("Zoom · {:.0}%", zoom.scale * 100.),
                        _ => continue,
                    };
                    let id = item.id.clone();
                    list = list.child(self.chrome.measured.target(
                        text_button(("layout-window", n), "")
                            .child(meta_text(crate::chrome::timecode_secs(item.start.secs()))
                                .font_family(self.chrome.fonts.mono.clone()))
                            .child(label),
                        format!("layout_window_{n}"),
                    ).on_click(cx.listener(move |this, _, _, cx| {
                        this.select_item(id.clone(), false, false);
                        cx.notify();
                    })));
                }
                if track.items.is_empty() {
                    list = list.child(div().text_color(rgb(t::SECONDARY)).child("No layout or zoom windows."));
                }
                return panel.child(div().id("layout-inspector-list").flex_1().min_h(px(0.))
                    .overflow_y_scroll().px(px(t::LG)).text_size(t::ui(t::UI)).child(list)).into_any_element();
            }
            let format = self.project.canvas;
            let items: usize = self.project.tracks.iter().map(|track| track.items.len()).sum();
            let mut summary = section("Project");
            for (label, value) in [
                ("Duration", crate::timeline_ui::timecode(self.total, self.fps)),
                ("Canvas", format!("{} × {}", format.width, format.height)),
                ("Frame rate", format!("{} fps", self.fps)),
                ("Tracks", self.project.tracks.len().to_string()),
                ("Timeline items", items.to_string()),
            ] {
                summary = summary.child(flex_row().justify_between().h(px(24.))
                    .child(crate::chrome::meta_text(label))
                    .child(crate::chrome::number(&self.chrome.fonts.mono, 112., value)));
            }
            let next = if items == 0 { ("No clips on the timeline", "Clip properties appear here when you select a timeline item.") }
                else { ("Select a clip", "Choose a timeline clip to edit its properties here.") };
            return panel.child(div().id("project-summary").relative().flex_1().min_h(px(0.))
                .overflow_y_scroll().p(px(t::LG)).text_size(t::ui(t::UI))
                .child(self.chrome.measured.mark("project_summary"))
                .child(crate::chrome::panel_state(Icon::Cursor, false, next.0, next.1).pb(px(t::XL)))
                .child(summary.text_color(rgb(t::TERTIARY)))
                .when(items != 0, |summary| summary.child(self.add_media_button("summary-add-media", "Add media", cx)))).into_any_element();
        };
        let kind = match &item.content {
            Content::Video { .. } => ("Video", Icon::Video),
            Content::Audio { .. } => ("Audio", Icon::Audio),
            Content::Image { .. } => ("Image", Icon::Image),
            Content::Text { .. } => ("Title", Icon::Text),
            Content::Caption { .. } => ("Caption", Icon::Caption),
            Content::Code { .. } => ("Graphic", Icon::Code),
            Content::Adjustment { .. } => ("Adjustment", Icon::Effects),
            Content::LayoutSwitch { .. } => ("Layout", Icon::Effects),
            Content::LayoutZoom { .. } => ("Track zoom", Icon::Effects),
            Content::Shader(_) => ("Shader", Icon::Effects),
        };
        panel = panel.child(div().flex_none().mx(px(t::LG)).mt(px(t::MD)).px(px(t::MD)).py(px(if compact { t::XS } else { t::SM }))
            .rounded(px(t::CONTROL_RADIUS)).bg(rgb(t::SUNKEN)).border_1().border_color(gpui::rgba(t::BORDER))
            .child(flex_row().text_color(rgb(t::SECONDARY)).text_size(t::ui(t::META))
                .child(Icon::Marker.draw(rgb(timeline::color(&item.content)), 9.))
                .child(kind.1.draw(rgb(t::TERTIARY), 12.)).child(
                    if compact { div().min_w(px(0.)).font_weight(gpui::FontWeight::SEMIBOLD).truncate().child(item.name.clone()) } else { div().child(kind.0) }
                ))
            .when(!compact, |card| card.child(div().pt(px(2.)).font_weight(gpui::FontWeight::SEMIBOLD).truncate().child(item.name.clone())))
            .child(div().pt(px(if compact { 2. } else { t::XS })).flex().flex_col()
                .gap(px(if compact { 0. } else { 3. }))
                .children(clip_time_fields(item.start, item.end).map(|(label, value)| {
                    flex_row().justify_between().gap(px(t::XS)).pr(px(t::XL))
                        .child(meta_text(label).line_height(t::ui(14.)))
                        .child(crate::chrome::number(&self.chrome.fonts.mono, t::TIME_W, value).line_height(t::ui(14.)))
                }))));
        if matches!(item.content, Content::LayoutSwitch { .. } | Content::LayoutZoom { .. }) {
            return panel.child(self.layout_properties(item, cx)).into_any_element();
        }
        let measure = &self.chrome.measured;
        let mut tabs = vec![("clip_properties", "Clip", None)];
        if color_look(item).is_some() {
            tabs.push(("colour_panel", "Colour", Some(Panel::Colour)));
        }
        if look_of(item).is_some() {
            tabs.push(("motion_panel", "Motion", Some(Panel::Motion)));
            tabs.push(("keys_editor", "Keyframes", Some(Panel::Keys)));
        }
        if matches!(item.content, Content::Caption { .. }) {
            tabs.push(("caption_style", "General", Some(Panel::Caption)));
            tabs.push(("caption_presets", "Presets", Some(Panel::CaptionPresets)));
            tabs.push(("caption_words_editor", "Words", Some(Panel::Words)));
        }
        if matches!(item.content, Content::Code { .. } | Content::Shader(_)) {
            tabs.push(("graphics_editor", "Source", Some(Panel::Graphic)));
        }
        let active = self.panel.filter(|active| tabs.iter().any(|(_, _, tab)| *tab == Some(*active)));
        if tabs.len() > 1 {
            let mut bar = flex_row().px(px(t::LG)).py(px(if compact { t::XS } else { t::SM })).gap(px(3.)).flex_none().flex_wrap()
                .border_b_1().border_color(gpui::rgba(t::BORDER));
            for (id, label, tab) in tabs {
                let button = t::keyboard_button(button(id, label).h(t::ui(if compact { 23. } else { 26. })).px(px(t::SM)).bg(gpui::rgba(t::CLEAR)))
                    .when(active == tab, |btn| {
                        btn.bg(rgb(t::ACCENT)).font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(measure.mark(format!("active_{id}")))
                    })
                    .when(tab == Some(Panel::Colour), |btn| btn.tooltip(t::tip("Colour adjustments (G)")));
                bar = bar.child(measure.editor_action(button, id, cx, move |this, _, cx| {
                    this.panel = tab;
                    cx.notify();
                }));
            }
            panel = panel.child(bar);
        }
        let scroll_key = active.map_or(0, |tab| tab as usize + 1);
        let mut scroll = div().id(("inspector-scroll", scroll_key))
            .flex_1().min_h(px(0.)).overflow_y_scroll();
        let scroll_handle = {
            let mut tracked = self.chrome.proof_inspector_scroll.borrow_mut();
            if tracked.as_ref().is_none_or(|(key, _)| *key != scroll_key) {
                *tracked = Some((scroll_key, gpui::ScrollHandle::default()));
            }
            tracked.as_ref().expect("the inspector has a scroll handle").1.clone()
        };
        scroll = scroll.track_scroll(&scroll_handle);
        let scroll_cue = gpui::canvas(|_, _, _| (), move |bounds, (), window, _| {
            let overflow = f32::from(scroll_handle.max_offset().height);
            let position = -f32::from(scroll_handle.offset().y);
            if overflow > 2. {
                let height = f32::from(bounds.size.height);
                let thumb = (height * height / (height + overflow)).max(16.).min(height);
                let origin = bounds.origin + gpui::point(px(0.), px((height - thumb) * (position / overflow).clamp(0., 1.)));
                window.paint_quad(gpui::fill(gpui::Bounds { origin, size: gpui::size(px(3.), px(thumb)) },
                    gpui::rgba(0xffffff55)));
            }
        }).absolute().right(px(2.)).top_0().bottom_0().w(px(3.));
        let wrap_scroll = |content| div().relative().flex().flex_col().flex_1().min_h(px(0.))
            .child(content).child(scroll_cue);
        if let Some(active) = active {
            return panel.child(wrap_scroll(scroll.child(self.detail_panel(item, active, width, cx)))).into_any_element();
        }

        let shown = crate::keyed_edit::shown_item(item, self.playhead());
        let item = shown.as_ref();
        let fields = fields_of(item);
        let batch_titles = self.selection.len() > 1
            && self.project.tracks.iter().flat_map(|track| &track.items)
                .filter(|item| self.selection.contains(&item.id))
                .all(|item| matches!(item.content, Content::Text { .. }));
        if batch_titles && self.project.tracks.iter().filter(|track| !track.locked)
            .any(|track| track.items.iter().any(|i| self.selection.contains(&i.id))
                && track.items.iter().any(|i| matches!(i.content, Content::Text { .. })
                    && !self.selection.contains(&i.id)))
        {
            panel = panel.child(div().px(px(t::LG)).py(px(t::XS)).flex_none()
                .child(measure.editor_action(
                    t::keyboard_button(button("title_style_all", "Apply style to tracks")),
                    "title_style_all", cx, |this, _, cx| {
                        if let Some(op) = this.selected_item().and_then(|item| {
                            title_style_to_tracks(&this.project, item, &this.selection_ids())
                        }) {
                            this.edit_with_selection(op, true);
                        }
                        cx.notify();
                    })));
        }
        let mut properties = div().flex_none()
            .px(px(t::LG)).pt(px(t::SM)).pb(px(t::XL)).text_size(t::ui(t::UI));
        if let Some(fields) = motion_inspector::fields(self, item, cx) {
            properties = properties.child(fields);
        }
        let mut groups = [
            ("Typography", &["Size", "Line height", "Letter spacing"][..]),
            ("Transform", &["X", "Y", "Scale", "Rotate"][..]),
            ("Look", &["Opacity", "Blur", "Corner radius"][..]),
            ("Audio", &["Volume", "Fade in", "Fade out"][..]),
            ("Text colors", &["Background opacity"][..]),
            ("Outline", &["Outline width"][..]),
            ("Shadow", &["Shadow blur", "Shadow X", "Shadow Y"][..]),
        ];
        if compact {
            groups.swap(0, 1);
        }
        for (title, labels) in groups {
            let mut group = section(title);
            let mut show = false;
            if title == "Typography" && let Content::Text { style, .. } = &item.content
                && (self.selection.len() <= 1 || batch_titles)
                && !crate::editing::track_locked(&self.project, &item.id)
            {
                let font = button("title_font", format!("Font: {} ›", style.font_family));
                let item = item.id.clone();
                group = group.child(measure.editor_action(t::keyboard_button(font), "title_font", cx,
                    move |this, window, cx| {
                        window.focus(&this.focus);
                        let mut families = cx.text_system().all_font_names();
                        if !families.iter().any(|name| name == "Inter") {
                            families.push("Inter".into());
                        }
                        this.search_title_fonts(item.clone(), families);
                        cx.notify();
                    }));
                show = true;
            }
            for f in fields.iter().copied().filter(|f| labels.contains(&f.label)) {
                let f = f.for_title_selection(batch_titles);
                let (id, slider) = match f.label {
                    "Scale" => ("scale", true),
                    "Opacity" => ("opacity", true),
                    "Blur" => ("blur", true),
                    "X" => ("transform_x", false),
                    "Y" => ("transform_y", false),
                    "Rotate" => ("rotation", false),
                    "Corner radius" => ("corner_radius", false),
                    "Fade in" => ("fade_in", false),
                    "Fade out" => ("fade_out", false),
                    "Size" => ("font_size", false),
                    "Line height" => ("line_height", false),
                    "Letter spacing" => ("letter_spacing", false),
                    "Background opacity" => ("title_background_opacity", false),
                    "Outline width" => ("outline_width", false),
                    "Shadow blur" => ("shadow_blur", false),
                    "Shadow X" => ("shadow_x", false),
                    "Shadow Y" => ("shadow_y", false),
                    _ => ("volume", false),
                };
                let control = self.numeric_row(item, f, id, slider, cx);
                if matches!(id, "fade_in" | "fade_out") && let Some(easing) = self.audio_fade_choices(item, id == "fade_in", cx) {
                    group = group.child(div().pb(px(t::MD)).mb(px(t::SM))
                        .border_b_1().border_color(gpui::rgba(t::BORDER))
                        .child(control).child(easing));
                } else {
                    group = group.child(control);
                }
                show = true;
            }
            if show {
                if title == "Transform" && matches!(item.content, Content::Video { .. } | Content::Image { .. })
                    && let Some(look) = look_of(item)
                {
                    let flip = !look.transform.flip_x;
                    group = group.child(self.stabilize_button("transform_flip", "Flip horizontally", !flip, self.fx_disabled(item), cx,
                        move |this| if let Some(id) = this.selected.clone() {
                            this.edit_inspector_property(&id, &["look", "transform", "flip_x"],
                                serde_json::json!({"look":{"transform":{"flip_x": flip}}}));
                        }));
                }
                if title == "Transform" && let Some(anchor) = self.anchor_control(item, cx) {
                    group = group.child(anchor);
                }
                if let Content::Text { style, .. } = &item.content {
                    if title == "Typography" {
                        group = group.child(self.text_formatting(item, cx));
                    } else if title == "Text colors" {
                        group = group
                            .child(self.style_colour(item, "Fill colour", "title_fill_colour", Some(&style.color), &["style", "color"], cx))
                            .child(self.style_colour(item, "Background colour", "title_background_colour", style.background_color.as_deref(), &["style", "background_color"], cx));
                    }
                    let color = match title {
                        "Outline" => Some(("Outline colour", "outline_colour", style.stroke_color.as_deref(), &["style", "stroke_color"][..])),
                        "Shadow" => Some(("Shadow colour", "shadow_colour", style.shadow_color.as_deref(), &["style", "shadow_color"][..])),
                        _ => None,
                    };
                    if let Some((label, target, value, path)) = color {
                        group = group.child(self.style_colour(item, label, target, value, path, cx));
                    }
                }
                if title == "Look" && let Some(look) = look_of(item) {
                    let current = BlendMode::ALL.iter().find(|(mode, _)| *mode == look.blend).map_or("Normal", |(_, label)| label);
                    let choices = BlendMode::ALL.into_iter().map(|(mode, label)| {
                        let action: crate::fx_inspector::Action = std::rc::Rc::new(move |this: &mut Preview| {
                            if let Some(id) = this.selected.clone() {
                                this.edit_inspector_property(&id, &["look", "blend"], serde_json::json!({"look":{"blend":mode}}));
                            }
                        });
                        (label.to_owned(), mode == look.blend, action)
                    }).collect();
                    group = group.child(self.choice_menu("clip_blend".into(), format!("Blend: {current}"),
                        "How the clip mixes with the picture below it", choices, self.fx_disabled(item), cx));
                }
                properties = properties.child(group);
            }
            // Right after Transform and Look, so the clip's framing controls stay above the fold.
            if title == "Look" && let Some(stabilize) = self.stabilize_section(item, cx) {
                properties = properties.child(stabilize);
            }
            if title == "Look" {
                properties = properties.children(self.fx_sections(item, cx));
            }
            if title == "Audio" && let Some(audio) = self.audio_fx_section(item, cx) {
                properties = properties.child(audio);
            }
        }
        if let Some(animation) = motion_inspector::title_animation(self, item, cx) {
            properties = properties.child(animation);
        }
        if let Some(speed) = self.speed_section(item, cx) {
            properties = properties.child(speed);
        }
        if let Content::Video { speed, .. } = &item.content {
            let reverse = !speed.reverse;
            properties = properties.child(measure.target(
                button("clip-reverse", if reverse { "Reverse playback" } else { "Restore forward playback" }),
                "clip_reverse",
            ).on_click(cx.listener(move |this, _, _, cx| {
                let Some(Content::Video { speed, .. }) = this.selected_item().map(|item| &item.content) else {
                    return;
                };
                let speed = plastic_core::model::Speed { reverse, ..*speed };
                this.patch_selected(serde_json::json!({"speed":speed}));
                cx.notify();
            })));
        }
        if let Some(effects) = self.built_in_effects(item, cx) {
            properties = properties.child(effects);
        }
        let hidden = !item.hidden;
        properties = properties.child(measure.target(
            button("clip-visibility", if hidden { "Hide selection" } else { "Show selection" }),
            "clip_visibility",
        ).on_click(cx.listener(move |this, _, _, cx| {
            let ops = this.selection_ids().into_iter()
                .filter(|id| !crate::editing::track_locked(&this.project, id))
                .map(|item| Op::Patch { item, set: serde_json::json!({"hidden":hidden}) })
                .collect::<Vec<_>>();
            if !ops.is_empty() {
                this.edit_with_selection(Op::Batch { ops }, true);
            }
            cx.notify();
        })));
        let edit_button = |id, label, kind| button(id, label).on_click(cx.listener(move |this, _, _, cx| {
            this.open_dialog(kind);
            cx.notify();
        }));
        if matches!(item.content, Content::Text { .. } | Content::Caption { .. }) {
            let caption = matches!(item.content, Content::Caption { .. });
            properties = properties.child(section(if caption { "Captions" } else { "Text" })
                .child(flex_row().flex_wrap()
                    .child(edit_button("edit-text", "Edit text…", "text"))
                    .child(edit_button("edit-color", if caption { "Highlight…" } else { "Colour…" }, "color"))));
        }
        panel.child(wrap_scroll(scroll.child(properties))).into_any_element()
    }

    fn layout_properties(&self, item: &Item, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = crate::editing::track_locked(&self.project, &item.id);
        let mut group = section("Layout controls").child(self.chrome.measured.editor_action(
            t::keyboard_button(button("browse-layout-presets", "Browse layout & camera presets")),
            "layout_browse_presets", cx, |this, window, cx| {
                this.show_library_filter(crate::browser::LibraryFilter::Layouts, true, window);
                cx.notify();
            },
        ));
        let mut fields = vec![(LayoutField::Start, item.start.secs()), (LayoutField::End, item.end.secs())];
        match &item.content {
            Content::LayoutSwitch { preset, slots } => {
                let index = Preset::OPTIONS.iter().position(|(p, _)| p == preset).unwrap();
                let mut chooser = row().justify_between()
                    .child(div().text_color(rgb(t::SECONDARY)).child("Preset"))
                    .child(div().child(preset.label()));
                if !locked {
                    for (label, id, delta) in [("‹", "layout_previous", -1), ("›", "layout_next", 1)] {
                        let preset = Preset::OPTIONS[(index as isize + delta).rem_euclid(Preset::OPTIONS.len() as isize) as usize].0;
                        let item_id = item.id.clone();
                        chooser = chooser.child(self.chrome.measured.target(button(id, label), id)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit(layout_preset_edit(&this.project, item_id.clone(), preset));
                                cx.notify();
                            })));
                    }
                }
                group = group.child(chooser);
                if !locked {
                    group = group.child(self.layout_library_controls(item, *preset, cx));
                }
                group = group.child(self.layout_slot_pickers(item, *preset, slots, locked, cx));
            }
            Content::LayoutZoom { zoom } => {
                fields.insert(0, (LayoutField::Amount, zoom.scale * 100.));
                fields.push((LayoutField::Ease, zoom.ease_duration));
            }
            _ => unreachable!(),
        }
        for (field, value) in fields {
            let text = format!("{value:.3}");
            let text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
            let line = row().justify_between().child(div().text_color(rgb(t::SECONDARY)).child(field.label()));
            let control = if locked {
                div().child(text).into_any_element()
            } else {
                let id = item.id.clone();
                let current = value.to_string();
                self.chrome.measured.target(button(field.target(), text), field.target())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ask(field.label(), &current, id.clone(), move |value| DialogEdit::LayoutValue(field, value));
                        cx.notify();
                    })).into_any_element()
            };
            group = group.child(line.child(control));
        }
        div().id("layout-inspector-properties").flex_1().min_h(px(0.)).overflow_y_scroll()
            .px(px(t::LG)).pt(px(t::LG)).text_size(t::ui(t::UI)).child(group)
    }
    pub fn patch_selected(&mut self, set: serde_json::Value) {
        if let Some(id) = self.selected.clone() {
            self.edit(Op::Patch { item: id, set });
        }
    }

    /// A button that opens a list, for choices too many to show as buttons.
    pub(crate) fn choice_menu(&self, id: String, label: String, tip: &str, choices: Vec<(String, bool, crate::fx_inspector::Action)>,
        disabled: bool, cx: &Context<Self>) -> gpui::Div
    {
        let measure = &self.chrome.measured;
        let button = text_button(gpui::SharedString::from(id.clone()), format!("{label} ▾"));
        if disabled { return div().child(button.opacity(0.45).cursor_default()); }
        let open = self.chrome.open_choice.as_ref() == Some(&id);
        let trigger_id = id.clone();
        let button = t::keyboard_button(button).when(!open, |button| button.tooltip(t::tip(tip.to_owned())));
        let trigger = measure.editor_action(button, id.clone(), cx, move |this, _, cx| {
            this.chrome.open_choice = (this.chrome.open_choice.as_ref() != Some(&trigger_id)).then(|| trigger_id.clone());
            cx.notify();
        });
        let root = div().relative().flex_none().child(trigger);
        if !open { return root; }
        let outside = id.clone();
        let popup = crate::chrome::menu_surface("choice-menu").max_h(px(420.)).overflow_y_scroll()
            .on_mouse_down_out(cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                if !this.chrome.measured.contains(&outside, &ev.position) {
                    this.chrome.open_choice = None;
                    cx.notify();
                }
            }))
            .children(choices.into_iter().enumerate().map(|(n, (label, active, action))| {
                measure.editor_action(text_button(("choice", n), label.clone()).flex_none().w_full().h(t::ui(t::MENU_ROW)).justify_between()
                    .child(if active { "✓" } else { "" }),
                    format!("{id}:{label}"), cx, move |this, window, cx| {
                        this.chrome.open_choice = None;
                        action(this);
                        window.focus(&this.focus);
                        cx.notify();
                    })
            }));
        root.child(div().absolute().left_0().top_full().size(px(0.)).child(gpui::deferred(
            gpui::anchored().snap_to_window_with_margin(px(t::MD)).child(popup)).priority(1)))
    }

    pub(crate) fn style_colour(
        &self, item: &Item, label: &'static str, target: &'static str, value: Option<&str>,
        path: &'static [&'static str], cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let current = value.unwrap_or_default().to_owned();
        let id = item.id.clone();
        let color = value.and_then(|s| s.strip_prefix('#')).and_then(|hex| match hex.len() {
            6 => u32::from_str_radix(hex, 16).ok().map(|value| (value << 8) | 0xff),
            8 => u32::from_str_radix(hex, 16).ok(),
            _ => None,
        });
        let swatch = div().size(px(16.)).flex_none().rounded(px(t::XS)).border_1()
            .border_color(rgb(t::FIELD_EDGE)).bg(gpui::rgba(color.unwrap_or(t::CLEAR)));
        let control = t::keyboard_button(crate::chrome::ghost_button(target, "").h(px(30.)).w_full()
            .px(px(t::XS)).gap(px(t::MD)).justify_start().text_color(rgb(t::TEXT))
            .child(swatch).child(div().flex_1().child(label))
            .child(meta_text(if color.is_none() { "Default" } else { "Edit" }).text_size(t::ui(t::META))));
        self.chrome.measured.editor_action(control, target, cx,
            move |this, window, cx| {
                window.focus(&this.focus);
                this.ask_style_color(label, &current, id.clone(), path);
                cx.notify();
            })
    }

    fn transcript_caption_set(item: &Item, text: &str) -> Option<serde_json::Value> {
        let Content::Caption { words, .. } = &item.content else { return None };
        let words = crate::workflow::transcript_words_for_text(words, item.end - item.start, text);
        crate::workflow::word_patch(item, words).ok()
    }

    pub(crate) fn reset_transcript_search(&mut self) {
        self.transcript_search = crate::editing::TextField::new("", false);
    }

    pub(crate) fn transcript_search_focused(&self, window: &Window) -> bool {
        self.panel == Some(Panel::Transcript) && self.transcript_search_focus.is_focused(window)
            && self.chrome.panel_open(crate::chrome::SidePanel::Inspector, f32::from(window.viewport_size().width))
    }

    pub(crate) fn transcript_search_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) {
        if key.key == "escape" {
            self.reset_transcript_search();
            return;
        }
        match self.transcript_search.key(key, || crate::text_commands::paste(cx)) {
            crate::editing::FieldKey::Edited | crate::editing::FieldKey::Moved => cx.notify(),
            crate::editing::FieldKey::Copy(text) => crate::text_commands::copy(cx, text),
            _ => {}
        }
    }

    fn begin_transcript_edit(&mut self, id: &str, caret: Option<usize>) {
        if crate::editing::track_locked(&self.project, id) { return; }
        let Some((track, index)) = ops::find(&self.project, id) else { return };
        let original = self.project.tracks[track].items[index].clone();
        let Content::Caption { text, .. } = &original.content else { return };
        self.pause();
        let mut field = crate::editing::TextField::new(text, false);
        if let Some(caret) = caret.filter(|&caret| text.is_char_boundary(caret)) {
            field.cursor = caret;
            field.anchor = caret;
        }
        self.transcript_edit = Some(TranscriptEdit {
            original,
            field,
        });
    }

    pub(crate) fn transcript_edit_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) {
        let action = self.transcript_edit.as_mut().map(|edit| {
            edit.field.key(key, || crate::text_commands::paste(cx))
        });
        match action {
            Some(crate::editing::FieldKey::Edited) => {
                let Some(edit) = &self.transcript_edit else { return };
                if !edit.field.text.trim().is_empty()
                    && let Some(set) = Self::transcript_caption_set(&edit.original, &edit.field.text)
                {
                    let id = edit.original.id.clone();
                    self.show_draft(&id, set);
                } else {
                    self.drop_draft();
                }
            }
            Some(crate::editing::FieldKey::Commit) => self.commit_transcript_edit(),
            Some(crate::editing::FieldKey::Cancel) => {
                self.transcript_edit = None;
                self.drop_draft();
            }
            Some(crate::editing::FieldKey::Copy(text)) => crate::text_commands::copy(cx, text),
            _ => {}
        }
    }

    pub(crate) fn commit_transcript_edit(&mut self) {
        let Some(edit) = self.transcript_edit.take() else { return };
        self.drop_draft();
        let Some((track, index)) = ops::find(&self.project, &edit.original.id) else {
            self.note = Some("transcript edit cancelled because the caption was removed".into());
            return;
        };
        if self.project.tracks[track].locked || self.project.tracks[track].items[index] != edit.original {
            self.note = Some("transcript edit cancelled because the caption changed".into());
            return;
        }
        let text = edit.field.text.trim();
        if text.is_empty() || matches!(&edit.original.content, Content::Caption { text: original, .. } if original == text) {
            return;
        }
        if let Some(set) = Self::transcript_caption_set(&edit.original, text) {
            self.edit(Op::Patch { item: edit.original.id, set });
        }
    }

    fn delete_transcript_caption(&mut self, id: &str) {
        if crate::editing::track_locked(&self.project, id) { return; }
        self.transcript_edit = None;
        self.drop_draft();
        self.edit(Op::Delete { item: id.to_owned() });
    }

    fn transcript(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut captions: Vec<_> = self.project.tracks.iter().flat_map(|track| &track.items)
            .filter_map(|item| match &item.content {
                Content::Caption { text, .. } => Some((item, text)),
                _ => None,
            }).collect();
        captions.sort_by(|(a, _), (b, _)| (a.start, &a.id).cmp(&(b.start, &b.id)));
        let has_captions = !captions.is_empty();
        let query = self.transcript_search.text.trim();
        if !query.is_empty() {
            captions.retain(|(_, text)| transcript_matches_phrase(text, query));
        }
        let mut list = div().id("project-transcript").flex_1().min_h(px(0.))
            .overflow_y_scroll().p(px(t::LG)).flex().flex_col().gap(px(t::MD)).text_size(t::ui(t::UI));
        use crate::chrome as ui;
        let search_focused = self.transcript_search_focus.is_focused(window);
        let search_field = div().id("transcript-search-control")
            .track_focus(&self.transcript_search_focus).tab_index(0)
            .flex().flex_1().items_center().min_w(px(0.)).overflow_hidden()
            .p(px(t::SM)).rounded(px(t::CONTROL_RADIUS))
            .border_1().border_color(rgb(if search_focused { t::RING } else { t::FIELD_EDGE }))
            .bg(rgb(t::BACKGROUND)).when(!search_focused, |field| {
                field.hover(|field| field.border_color(gpui::rgba(t::BORDER_STRONG)))
            })
            .text_color(rgb(t::TEXT)).child(crate::chat::field_text(
                &self.transcript_search,
                search_focused,
                "Search exact phrase",
            ))
            .on_click(cx.listener(|this, _, window, _| window.focus(&this.transcript_search_focus)));
        let search = flex_row().flex_none().items_center().gap(px(t::SM)).px(px(t::LG)).pt(px(t::MD))
            .text_size(t::ui(t::UI))
            .child(self.chrome.measured.target(search_field, "transcript_search"))
            .when(!self.transcript_search.text.is_empty(), |row| {
                row.child(self.chrome.measured.editor_action(
                    t::keyboard_button(button("clear-transcript-search", "Clear")),
                    "transcript_search_clear", cx, |this, window, cx| {
                        this.reset_transcript_search();
                        window.focus(&this.transcript_search_focus);
                        cx.notify();
                    }))
            });
        use crate::caption_jobs::{TranscriptionFailure, transcription_failure_kind};
        let error = self.note.as_deref().filter(|note| note.starts_with("Transcription failed:"));
        let failure = error.and_then(transcription_failure_kind);
        if let Some(job) = &self.transcription {
            let setup = job.is_model_setup();
            list = list.child(ui::panel_state(Icon::Caption, false,
                if setup { "Installing local speech model" } else { "Preparing transcript" }, job.stage())
                .child(ui::skeleton_rows())
                .child(div().child(self.chrome.measured.editor_action(t::keyboard_button(button("cancel-transcription",
                    if setup { "Cancel download" } else { "Cancel transcription" })),
                    "caption_transcribe_cancel", cx, |this, window, cx| {
                        window.focus(&this.focus);
                        if let Some(job) = this.transcription.take() {
                            this.note = Some(if job.is_model_setup() {
                                "Transcription failed: Whisper model download canceled".into()
                            } else { "Transcription canceled".into() });
                        }
                        cx.notify();
                    }))));
        } else {
            let label = match failure {
                Some(TranscriptionFailure::WhisperModelMissing) => "Download model",
                Some(TranscriptionFailure::WhisperDownload) => "Retry download",
                Some(_) => "Retry transcription",
                None if !has_captions => "Transcribe",
                None => "Regenerate captions",
            };
            let control = if error.is_some() { ui::recovery_button("transcribe", label) }
                else if !has_captions { ui::primary_button("transcribe", label) }
                else { button("transcribe", label) };
            let action = self.chrome.measured.editor_action(t::keyboard_button(control),
                "caption_transcribe", cx, |this, window, cx| {
                    window.focus(&this.focus);
                    if this.note.as_deref().and_then(transcription_failure_kind)
                        .is_some_and(TranscriptionFailure::can_install_model)
                    { this.start_whisper_setup(); } else { this.start_transcription(); }
                    cx.notify();
                });
            list = if self.project.media.is_empty() && error.is_none() {
                list.child(ui::panel_state(Icon::Caption, false, "No audio to transcribe",
                    "Captions need spoken audio from a video or audio clip on the timeline.")
                    .child(flex_row().flex_wrap().child(self.add_media_button("caption-import-media", "Import media", cx)
                        .bg(rgb(t::PRIMARY_BUTTON)).text_color(rgb(t::PRIMARY_INK)).hover(|b| b.bg(rgb(t::PRIMARY_HOVER))))
                    .child(self.chrome.measured.target(ui::disabled_button("transcribe", "Transcribe"), "caption_transcribe"))))
            } else if let Some(error) = error {
                let panel = match failure {
                    Some(TranscriptionFailure::WhisperModelMissing) =>
                        ui::panel_state_content(Icon::Caption, true, "Local speech model isn’t installed",
                            self.chrome.measured.recovery_copy("transcript-whisper-setup",
                                "Download Whisper (574 MB). Transcription starts after installation.")),
                    Some(TranscriptionFailure::WhisperDownload) =>
                        ui::panel_state_content(Icon::Caption, true, "Download didn’t finish",
                            self.chrome.measured.recovery_copy("transcript-whisper-retry",
                                "Retry the download, or check the details for the cause.")),
                    Some(TranscriptionFailure::SourceMediaMissing) =>
                        ui::panel_state_content(Icon::Caption, true, "Source media is missing",
                            self.chrome.measured.recovery_copy("transcript-media-relink",
                                "Relink the missing source file, then try transcription again.")),
                    _ => ui::panel_state(Icon::Caption, true, "Couldn’t transcribe this project",
                        "Try transcription again. If the problem continues, inspect the error details."),
                };
                let missing = self.library_missing();
                let relink_id = (missing.len() == 1).then(|| missing[0].clone());
                let relink_name = if relink_id.is_some() { "caption-relink" } else { "caption-relink-folder" };
                let relink_label = if relink_id.is_some() { "Relink media…" } else { "Locate media folder…" };
                let row = ui::flex_row().flex_wrap().child(action)
                    .when(failure == Some(TranscriptionFailure::SourceMediaMissing), |row| {
                        row.child(self.chrome.measured.editor_action(
                            t::keyboard_button(ui::recovery_button(relink_name, relink_label)),
                            relink_name, cx, move |this, window, cx| {
                                this.ask_library_relink(relink_id.clone());
                                window.focus(&this.focus);
                                cx.notify();
                            }))
                    });
                list.child(panel.flex_none().child(row)
                    .when(matches!(failure, Some(TranscriptionFailure::Other | TranscriptionFailure::WhisperDownload)), |state| {
                        state.child(self.notice_details_button("transcript", error, cx))
                            .when(self.details_open("transcript", error), |state| state.child(self.notice_detail(error)))
                    }))
            } else if !has_captions {
                list.child(ui::panel_state(Icon::Caption, false, "No captions yet", "Transcribe spoken audio to make it searchable.")
                    .child(div().child(action)))
            } else {
                list.child(div().child(action))
            };
        }
        if has_captions && captions.is_empty() {
            list = list.child(meta_text("No matching captions"));
        }
        for (n, (item, text)) in captions.into_iter().enumerate() {
            let at = ui::timecode_secs(item.start.secs());
            let can_edit = !crate::editing::track_locked(&self.project, &item.id);
            let mut text = self.transcript_edit.as_ref()
                .filter(|edit| edit.original.id == item.id)
                .map_or_else(|| text.to_string(), |edit| edit.field.text.clone());
            let editing = self.transcript_edit.as_ref().is_some_and(|edit| edit.original.id == item.id);
            let input_text = if editing {
                let edit = self.transcript_edit.as_ref().unwrap();
                let selection = edit.field.selection();
                if selection.is_empty() {
                    text.insert(edit.field.cursor, '│');
                    gpui::StyledText::new(text)
                } else {
                    gpui::StyledText::new(text).with_highlights([(
                        selection,
                        gpui::HighlightStyle {
                            background_color: Some(rgb(t::ACCENT).into()),
                            ..Default::default()
                        },
                    )])
                }
            } else {
                gpui::StyledText::new(text)
            };
            let layout = input_text.layout().clone();
            let mut caption_text = div().id(("transcript-caption-text", n)).min_w(px(0.))
                .flex_1().p(px(t::XS)).rounded(px(t::XS)).cursor_pointer()
                .bg(rgb(if editing { t::ELEVATED } else { t::BACKGROUND }))
                .child(input_text);
            if editing {
                caption_text = caption_text.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.commit_transcript_edit();
                    cx.notify();
                }));
            }
            let text_id = item.id.clone();
            let caption_text = if editing || !can_edit {
                caption_text
            } else {
                self.chrome.measured.target(t::keyboard_button(caption_text), format!("transcript_caption_text_{n}"))
                    .on_click(cx.listener(move |this, click: &gpui::ClickEvent, window, cx| {
                        let caret = click.mouse_position().map(|point| {
                            layout.index_for_position(point).unwrap_or_else(|index| index)
                        });
                        this.begin_transcript_edit(&text_id, caret);
                        window.focus(&this.focus);
                        cx.notify();
                    }))
            };
            let seek_id = item.id.clone();
            let seek_time = self.chrome.measured.editor_action(
                t::keyboard_button(div().id(("transcript-time", n)).cursor_pointer()
                    .child(ui::number(&self.chrome.fonts.mono, t::TIME_W, at))),
                format!("transcript_caption_{n}"), cx, move |this, window, cx| {
                    if this.seek_transcript_caption(&seek_id) {
                        this.reveal_inspector(Panel::Transcript, window);
                        cx.notify();
                    }
                });
            let mut caption_row = flex_row().flex_none().items_start().gap(px(t::MD))
                .p(px(t::MD)).rounded(px(t::CONTROL_RADIUS)).bg(rgb(t::SUNKEN))
                .when(self.selected.as_ref() == Some(&item.id), |row| {
                    row.bg(rgb(t::INTERACTION_TINT)).border_color(rgb(t::SELECTION))
                })
                .child(seek_time)
                .child(caption_text);
            if can_edit {
                let delete_id = item.id.clone();
                caption_row = caption_row.child(self.chrome.measured.editor_action(
                    t::keyboard_button(div().id(("transcript-delete", n)).p(px(t::XS)).cursor_pointer()
                        .rounded(px(t::XS)).hover(|control| control.bg(rgb(t::RAISED)))
                        .child(Icon::Delete.draw(rgb(t::SECONDARY), 13.)))
                        .tooltip(t::tip("Delete caption")),
                    format!("transcript_caption_delete_{n}"), cx,
                    move |this, window, cx| {
                        window.focus(&this.focus);
                        this.delete_transcript_caption(&delete_id);
                        cx.notify();
                    },
                ));
            }
            list = list.child(caption_row);
            if editing {
                list = list.child(div().ml(px(t::TIME_W + t::MD)).text_size(t::ui(t::META))
                    .text_color(rgb(t::TERTIARY)).child("Return or click away to save · Esc to cancel"));
            }
        }
        div().flex().flex_col().flex_1().min_h(px(0.)).child(search).child(list).into_any_element()
    }

    fn caption_style_targets<'a>(&'a self, style: &'a CaptionStyle, behind: bool) -> impl Iterator<Item = &'a Item> {
        use plastic_render::caption::effective_style_at_raster;
        let h = self.project.canvas.height;
        let (width, height) = u6d_aspect::raster(&self.project.canvas);
        let source = effective_style_at_raster(style, width, height, h);
        self.project.tracks.iter().filter(|track| !track.locked)
            .flat_map(|track| &track.items)
            .filter(move |item| {
                let Content::Caption { style: target, .. } = &item.content else { return false };
                if self.selected.as_ref() == Some(&item.id) {
                    return false;
                }
                behind != item.behind_subject() || source != effective_style_at_raster(target, width, height, h)
            })
    }

    fn apply_caption_style_to_all(&mut self) {
        let Some(source) = self.selected_item() else { return };
        let Content::Caption { style, .. } = &source.content else {
            return;
        };
        // Copy styling without changing the destination's words, segment IDs, crop or blend.
        let mut overrides = style.overrides.clone();
        overrides.source_segment_ids = None;
        overrides.crop = None;
        overrides.blend = None;
        let set = serde_json::json!({"style":{
            "preset":style.preset, "position":style.position, "transform":style.transform,
            "opacity":style.opacity, "highlight":style.highlight, "overrides":overrides,
        }});
        let behind = source.behind_subject();
        let targets: Vec<_> = self.caption_style_targets(style, behind).map(|item| item.id.clone()).collect();
        let mut ops = caption_layer::composition_edits(&self.project, &targets, behind);
        ops.extend(targets.into_iter().map(|item| Op::Patch { item, set: set.clone() }));
        if !ops.is_empty() {
            self.edit_with_selection(Op::Batch { ops }, true);
        }
    }

    /// Re-split this caption into word-timed segments, preserving word times.
    fn caption_words(&mut self, delta: i32) {
        let Some(Item {
            content: Content::Caption { text, words, style },
            start,
            end,
            ..
        }) = self.selected_item()
        else {
            return;
        };
        let current = style
            .segments
            .first()
            .map_or(words.len().max(1), |s| s.words.len().max(1));
        let count = (current as i32 + delta).clamp(1, 20) as usize;
        let mut words = words.clone();
        if words.is_empty() {
            let Some(duration) = end.0.checked_sub(start.0).map(plastic_core::time::Time) else {
                self.note = Some("caption duration is not representable".into());
                return;
            };
            match evenly_spaced_words(text, duration) {
                Ok(generated) => words = generated,
                Err(e) => {
                    self.note = Some(e.to_string());
                    return;
                }
            }
        }
        let segments: Vec<_> = words.chunks(count).map(|w| serde_json::json!({"text": w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), "start": w[0].start, "end": w[w.len()-1].end, "words":w})).collect();
        self.patch_selected(serde_json::json!({"words": words, "style":{"segments":segments}}));
    }

    pub fn add_keyframe(&mut self) {
        match self.selected_item().and_then(|item| keyframes(item, self.playhead())) {
            Some(set) => self.patch_selected(set),
            None => self.note = Some("Select a clip to add a keyframe.".into()),
        }
    }

    fn transition_change(&mut self, incoming: bool, delta: i32, duration: bool) {
        let Some(item) = self.selected_item() else {
            return;
        };
        let mut tr = transition_at(&self.project, item, incoming)
            .unwrap_or(Transition { preset: "none".into(), duration: None, direction: None, easing: None });
        if duration {
            if tr.preset == "none" { tr.preset = "fade".into(); }
            let seconds = tr.duration.unwrap_or_else(|| transition_default(&tr.preset)).secs();
            let step = if tr.preset == "mask-glitch" { 0.01 } else { 0.1 };
            tr.duration = Some(Time::from_secs_ms((seconds + f64::from(delta) * step).clamp(step, 10.)));
        } else {
            tr.preset = cycle(&TRANSITIONS, &tr.preset, delta).into();
            if tr.preset == "mask-glitch"
                && cut_for(&self.project, item, incoming).is_some_and(|cut| !cut.accepts(&tr.preset))
            {
                tr.preset = cycle(&TRANSITIONS, &tr.preset, delta).into();
            }
        }
        self.set_transition(incoming, (tr.preset != "none").then_some(tr));
    }

    fn set_transition(&mut self, incoming: bool, transition: Option<Transition>) {
        let Some(item) = self.selected_item().filter(|item| look_of(item).is_some()) else { return };
        let op = if let Some(cut) = cut_for(&self.project, item, incoming) {
            let ops = cut.edits(transition);
            if ops.is_empty() {
                self.note = Some("Mask Glitch needs an incoming video".into());
                return;
            }
            Op::Batch { ops }
        } else {
            transition_edit(item, incoming, transition.as_ref())
        };
        self.edit_with_selection(op, true);
    }

    fn grouped_transition_choices(&self, item: &Item, incoming: bool, cx: &Context<Self>) -> gpui::Div {
        let edge = usize::from(!incoming);
        let current = transition_at(&self.project, item, incoming);
        let cut = cut_for(&self.project, item, incoming);
        let locked = crate::editing::track_locked(&self.project, &item.id);
        let mut choices = div().flex().flex_col().gap(px(t::SM));
        for &(group, presets) in transition_groups() {
            let mut buttons = flex_row().flex_wrap();
            for &(preset, label) in presets {
                let supported = !locked && (preset != "mask-glitch" || cut.is_some_and(|cut| cut.accepts(preset)));
                let active = current.as_ref().is_some_and(|tr| {
                    tr.preset == preset || matches!((preset, tr.preset.as_str()),
                        ("push", "push-left" | "push-right" | "push-up" | "push-down")
                        | ("wipe", "wipe-left" | "wipe-right" | "wipe-up" | "wipe-down")
                        | ("whip-pan", "whip-pan-left" | "whip-pan-right" | "whip-pan-up" | "whip-pan-down"))
                });
                let control = text_button((preset, edge), label).when(active, |button| button.bg(rgb(t::ACCENT)));
                let button = if supported {
                    let item_id = item.id.clone();
                    self.chrome.measured.target(t::keyboard_button(control), format!("transition_{edge}_{preset}"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(item) = this.selected_item().filter(|item| item.id == item_id) {
                                let current = transition_at(&this.project, item, incoming);
                                let transition = Transition {
                                    preset: preset.into(),
                                    duration: current.as_ref().and_then(|tr| tr.duration),
                                    direction: current.as_ref().and_then(|tr| tr.direction.clone()),
                                    easing: current.and_then(|tr| tr.easing),
                                };
                                this.set_transition(incoming, Some(transition));
                                cx.notify();
                            }
                        }))
                } else {
                    control.opacity(0.45)
                };
                buttons = buttons.child(button);
            }
            choices = choices.child(div().text_color(rgb(t::SECONDARY)).child(group)).child(buttons);
        }
        choices
    }

    fn detail_panel(&self, item: &Item, panel: Panel, width: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let measure = &self.chrome.measured;
        if matches!(panel, Panel::Words | Panel::Keys | Panel::Graphic) {
            return self.workflow_panel(panel, cx);
        }
        let mut body = div().flex_none().px_3().py_2().bg(rgb(t::BACKGROUND)).text_size(t::ui(t::UI));
        match panel {
            Panel::Caption | Panel::CaptionPresets => {
                let Content::Caption { style, words, .. } = &item.content else {
                    return div().into_any_element();
                };
                let browse = panel == Panel::CaptionPresets;
                body = body.flex().flex_col().gap(px(t::XL));
                let preset = caption_group("Preset").child(caption_presets::Controls(cx.entity().downgrade(), browse));
                let mut scope = row().gap(px(t::XS)).h(px(30.)).child(div().flex_1().child("Preset scope"))
                    .child(measure.target(t::keyboard_button(button("caption-preset-scope",
                    if self.caption_preset_all { "All captions" } else { "This caption" }).h(px(30.))),
                    "caption_preset_scope").on_click(cx.listener(|this, _, _, cx| {
                        this.caption_preset_all = !this.caption_preset_all;
                        cx.notify();
                    })));
                if browse {
                    return body.child(preset.child(scope)).into_any_element();
                }
                if !crate::editing::track_locked(&self.project, &item.id) {
                    scope = scope.child(measure.editor_action(t::keyboard_button(
                        crate::chrome::ghost_button("caption-reset", "Reset").h(px(30.))),
                        "caption_reset", cx, |this, _, cx| {
                            if let Some(op) = this.selected_item().and_then(|item| caption_reset_with_composition(&this.project, item)) {
                                this.edit_with_selection(op, true);
                            }
                            cx.notify();
                        }));
                }
                let count = style
                    .segments
                    .first()
                    .map_or(words.len().max(1), |s| s.words.len());
                body = body.child(preset.child(scope));
                let mut layout = caption_group("Layout").child(
                    row().h(px(30.)).justify_between()
                        .child("Words per line")
                        .child(
                            measure.target(t::keyboard_button(button("words-dec", "−").size(px(30.))), "caption_words_less").on_click(cx.listener(|this, _, _, cx| {
                                this.caption_words(-1);
                                cx.notify();
                            })),
                        )
                        .child(crate::chrome::number(&self.chrome.fonts.mono, 18., count.to_string()))
                        .child(
                            t::keyboard_button(button("words-inc", "+").size(px(30.))).on_click(cx.listener(|this, _, _, cx| {
                                this.caption_words(1);
                                cx.notify();
                            })),
                        ),
                );
                let mut positions = row().w_full().h(px(30.)).gap(px(2.)).p(px(2.))
                    .rounded(px(t::CONTROL_RADIUS)).bg(rgb(t::SUNKEN));
                for (id, label, position) in [
                    ("pos-auto", "Auto", None),
                    ("pos-top", "Top", Some(CaptionPosition::Top)),
                    ("pos-center", "Center", Some(CaptionPosition::Center)),
                    ("pos-bottom", "Bottom", Some(CaptionPosition::Bottom)),
                ] {
                    let cell = t::keyboard_button(crate::chrome::ghost_button(id, label)
                        .flex_1().h_full().px(px(t::XS))
                        .when(style.position == position, |cell| cell.bg(rgb(t::ELEVATED)).text_color(rgb(t::WHITE))
                            .font_weight(gpui::FontWeight::SEMIBOLD)));
                    positions = positions.child(measure.target(cell, id).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.patch_selected(serde_json::json!({"style":{"position":position}}));
                            cx.notify();
                        },
                    )));
                }
                layout = layout.child(positions);
                body = body.child(layout);
                let background = style.overrides.background_color.as_ref().map(|color| {
                    if color.len() == 7
                        && let Some(opacity) = style.overrides.background_opacity.filter(|a| *a < 1.0)
                    {
                        format!("{color}{:02X}", (opacity.clamp(0.0, 1.0) * 255.0).round() as u8)
                    } else {
                        color.clone()
                    }
                });
                let mut colors = caption_group("Colors");
                for (label, target, value, path) in [
                    ("Text colour", "caption_text_colour", style.overrides.text_color.as_deref(), &["style", "overrides", "text_color"][..]),
                    ("Spoken word colour", "caption_spoken_colour", Some(style.highlight.as_str()), &["style", "highlight"][..]),
                    ("Background colour", "caption_background_colour", background.as_deref(), &["style", "overrides", "background_color"][..]),
                ] {
                    colors = colors.child(self.style_colour(item, label, target, value, path, cx));
                }
                body = body.child(colors);
                let apply = button("caption-style-all", "Apply style to all captions");
                let apply = caption_group("Apply").child(if self.caption_style_targets(style, item.behind_subject()).next().is_some() {
                    measure.editor_action(t::keyboard_button(apply), "caption_style_all", cx,
                        |this, window, cx| {
                            window.focus(&this.focus);
                            this.apply_caption_style_to_all();
                            cx.notify();
                        })
                } else {
                    measure.target(crate::chrome::disabled_button("caption-style-all", "Apply style to all captions")
                        .tooltip(t::tip("All captions already match")), "caption_style_all_disabled")
                });
                let label = if item.behind_subject() { "Bring caption in front" } else { "Put caption behind subject" };
                body = body.child(apply.child(measure.editor_action(t::keyboard_button(button("caption-subject-layer", label)),
                    "caption_subject_layer", cx, |this, window, cx| {
                        window.focus(&this.focus);
                        this.toggle_caption_layer();
                        cx.notify();
                    })));
                if self.caption_matte_failed(item) {
                    body = body.child(row().flex_wrap().child("Couldn't prepare the subject matte")
                        .child(measure.editor_action(t::keyboard_button(button("retry-caption-matte", "Retry")),
                            "caption_subject_retry", cx, |this, _, cx| {
                                this.retry_caption_matte();
                                cx.notify();
                            })));
                } else if let Some((label, target)) = self.caption_detection(item) {
                    body = body.child(div().relative().child(label).child(measure.mark(target)));
                } else if self.caption_matte_pending(item) {
                    body = body.child("Waiting for the frame with the subject matte…");
                }
            }
            Panel::Colour => {
                let Some(look) = color_look(item) else {
                    return div().into_any_element();
                };
                body = body.w(px(width - 1.)).flex().flex_col().pt(px(t::XS));
                if single_inspector_target(Some(item), self.selection.len()).is_some() {
                    body = body.child(self.colour_actions(item, &look, cx));
                    if matches!(item.content, Content::Video { .. } | Content::Image { .. }) {
                        body = body.child(section("Looks").child(measure.editor_action(
                            t::keyboard_button(button("browse-looks", "Browse color looks")),
                            "colour_browse_looks", cx, |this, window, cx| {
                                this.show_library_filter(crate::browser::LibraryFilter::Looks, true, window);
                                cx.notify();
                            },
                        )));
                    }
                    body = body.child(crate::inspector_control::ColorScopes {
                        image: self.image.clone(),
                        playing: self.playing.is_some(),
                        measure: self.chrome.measured.clone(),
                    });
                    body = body.child(self.colour_lut(item, &look, cx));
                } else {
                    body = body.child(self.colour_actions(item, &look, cx));
                }
                let mut tools = flex_row().gap(px(t::XS)).flex_wrap();
                for tool in crate::u6d_color::Tool::ALL {
                    let label = tool.label();
                    let button = t::keyboard_button(button(label, label))
                        .when(self.u6d_color_tool == tool, |button| button.bg(rgb(t::ACCENT)));
                    tools = tools.child(measure.editor_action(button, format!("colour_tools_{}", label.to_ascii_lowercase()), cx,
                        move |this, _, cx| { this.u6d_color_tool = tool; cx.notify(); }));
                }
                body = body.child(tools);
                match self.u6d_color_tool {
                    crate::u6d_color::Tool::Adjust => {
                        for (n, field) in colour_fields(item, &look).into_iter().enumerate() {
                            body = body.child(self.numeric_row(item, field, COLOUR_TARGETS[n], true, cx));
                        }
                    }
                    crate::u6d_color::Tool::Wheels if self.selection.len() == 1 => {
                        body = body.child(self.grade_wheels(item, &look, cx));
                    }
                    crate::u6d_color::Tool::Curves if self.selection.len() == 1 => {
                        body = body.child(self.grade_curves(item, &look, cx));
                    }
                    _ => body = body.child("Select one clip to grade."),
                }
            }
            Panel::Motion => {
                if look_of(item).is_none() {
                    return div().into_any_element();
                }
                body = body.child(
                    row()
                        .child(
                            measure.target(button("keyframe", "+ Keyframe at playhead"), "motion_keyframe")
                                .tooltip(t::tip(format!("Add position, scale and opacity keyframes at the playhead ({})",
                                    cx.global::<crate::x2_bindings::Bindings>().label(crate::x2_bindings::Command::Keyframe)))).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.add_keyframe();
                                    cx.notify();
                                }),
                            ),
                        ),
                );
                if let Some(presets) = motion_presets::motion_presets_section(self, item, cx) {
                    body = body.child(presets);
                }
                for (n, incoming) in [(0usize, true), (1usize, false)] {
                    let tr = transition_at(&self.project, item, incoming);
                    let cut = cut_for(&self.project, item, incoming);
                    let preset = tr.as_ref().map_or("none", |t| t.preset.as_str());
                    let duration = tr.as_ref().and_then(|t| t.duration).map_or_else(
                        || plastic_core::motion::default_duration(preset) as f64,
                        |t| t.secs(),
                    );
                    let precision = if preset == "mask-glitch" { 2 } else { 1 };
                    let direction = tr.as_ref()
                        .and_then(|t| t.direction.as_deref())
                        .and_then(transition_direction)
                        .or_else(|| preset.rsplit_once('-').and_then(|(_, suffix)| transition_direction(suffix)))
                        .unwrap_or(if preset == "fly" { "bottom" } else { "left" });
                    let easing = tr.as_ref().and_then(|t| t.easing)
                        .and_then(|value| serde_json::to_value(value).ok());
                    let easing = easing.as_ref().and_then(|v| v.as_str())
                        .unwrap_or(if matches!(preset, "glitch" | "mask-glitch") { "linear" } else { "ease-in-out" });
                    let directional = matches!(preset.split('-').next(), Some("fly" | "push" | "wipe" | "whip"));
                    let mut options = flex_row().flex_wrap();
                    for (key, label, current, choices, available) in [
                        ("direction", "Direction", Some(direction),
                            &[("left", "Left"), ("right", "Right"), ("top", "Up"), ("bottom", "Down")][..],
                            directional),
                        ("easing", "Easing", Some(easing),
                            &[("linear", "Linear"), ("ease-in", "Ease in"), ("ease-out", "Ease out"),
                              ("ease-in-out", "Ease in and out")][..],
                            tr.is_some() && preset != "none"),
                    ] {
                        if !available { continue; }
                        let index = choices.iter().position(|(value, _)| Some(*value) == current);
                        let shown = index.map_or("Preset default", |i| choices[i].1);
                        let next = choices[index.map_or(0, |i| (i + 1) % choices.len())].0;
                        let id = match (key, incoming) {
                            ("direction", true) => "transition_direction_0",
                            ("direction", false) => "transition_direction_1",
                            (_, true) => "transition_easing_0",
                            (_, false) => "transition_easing_1",
                        };
                        options = options.child(measure.editor_action(
                            t::keyboard_button(text_button((key, n), format!("{label}: {shown} ›"))),
                            id, cx, move |this, _, cx| {
                            if let Some(mut tr) = this.selected_item().and_then(|item| transition_at(&this.project, item, incoming)) {
                                if key == "direction" {
                                    tr.direction = Some(next.to_owned());
                                } else {
                                    tr.easing = serde_json::from_value(serde_json::json!(next)).ok();
                                }
                                this.set_transition(incoming, Some(tr));
                            }
                            cx.notify();
                        }));
                    }
                    if let Some(cut) = cut {
                        options = options.child(div().w_full().truncate().child(format!(
                            "{} → {}", cut.outgoing.name, cut.incoming.name
                        )));
                        if let Some(tr) = &tr {
                            let count = cuts(&self.project).filter(|cut| cut.accepts(&tr.preset)).count();
                            if count > 1 {
                                let id = if incoming { "transition_in_apply_all" } else { "transition_out_apply_all" };
                                options = options.child(measure.editor_action(t::keyboard_button(button(id, format!("Use on all {count} cuts"))),
                                    id, cx, move |this, _, cx| {
                                        if let Some(tr) = this.selected_item()
                                            .filter(|item| cut_for(&this.project, item, incoming).is_some())
                                            .and_then(|item| transition_at(&this.project, item, incoming))
                                        {
                                            let op = apply_all_cuts(&this.project, tr);
                                            this.edit_with_selection(op, true);
                                        }
                                        cx.notify();
                                    }));
                            }
                        }
                        if tr.is_some() {
                            options = options.child(self.transition_thumbs(cut, n));
                        }
                    }
                    body = body.child(
                        section(if incoming { "In" } else { "Out" })
                            .child(row().justify_between()
                                .child("Preset")
                                .child(flex_row().gap(px(2.))
                                    .child(measure.target(text_button(("tr-prev", n), "‹"), format!("transition_previous_{n}")).tooltip(t::tip("Previous preset"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.transition_change(incoming, -1, false);
                                            cx.notify();
                                        })))
                                    .child(div().max_w(px(96.)).truncate().child(preset.to_owned()))
                                    .child(measure.target(text_button(("tr-next", n), "›"), format!("transition_next_{n}"))
                                        .tooltip(t::tip("Next preset")).on_click(cx.listener(move |this, _, _, cx| {
                                            this.transition_change(incoming, 1, false);
                                            cx.notify();
                                        })))))
                            .child(self.grouped_transition_choices(item, incoming, cx))
                            .child(row().justify_between().child("Duration")
                                .child(flex_row().gap(px(2.))
                                    .child(text_button(("tr-shorter", n), "−").tooltip(t::tip("Shorten transition"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.transition_change(incoming, -1, true);
                                            cx.notify();
                                        })))
                                    .child(format!("{duration:.precision$} s"))
                                    .child(measure.editor_action(t::keyboard_button(text_button(("tr-longer", n), "+"))
                                        .tooltip(t::tip("Lengthen transition")),
                                        if incoming { "transition_longer_0" } else { "transition_longer_1" }, cx, move |this, _, cx| {
                                            this.transition_change(incoming, 1, true);
                                            cx.notify();
                                        }))))
                            .child(options),
                    );
                }
            }
            Panel::Words | Panel::Keys | Panel::Graphic | Panel::Transcript => unreachable!(),
        }
        body.into_any_element()
    }

    fn colour_actions(&self, item: &Item, look: &Look, cx: &Context<Self>) -> gpui::Div {
        let grade = GradeClipboard::from_look(look);
        let graded = grade != GradeClipboard::default();
        let many = self.selection.len() > 1;
        let clips = grade_targets(&self.project, &self.selection, &item.id).count();
        let editable = clips > 0;
        let any_graded = grade_targets(&self.project, &self.selection, &item.id)
            .any(|item| color_look(item).is_some_and(|look| GradeClipboard::from_look(&look) != GradeClipboard::default()));
        let item_id = item.id.clone();
        let menu_open = self.chrome.grade_menu.as_deref() == Some(&item.id);
        let measure = &self.chrome.measured;
        let mut actions = row().h_auto().flex_wrap().justify_between();
        if graded && !many {
            let label = if self.grade_compare.is_some() { "Original" } else { "Hold to compare" };
            actions = actions.child(self.chrome.measured.editor_hold_action(
                t::keyboard_button(button("compare-grade", label)).w(px(130.)),
                "colour_compare_hold", "colour_compare_release",
                self.grade_compare_focus.clone(), cx, Preview::set_grade_compare,
            ));
        }
        let menu = measure.editor_action(t::keyboard_button(button("grade-actions", "Grade actions ›")),
            "colour_actions", cx, move |this, _, cx| {
                this.chrome.grade_menu = (this.chrome.grade_menu.as_ref() != Some(&item_id)).then(|| item_id.clone());
                cx.notify();
            });
        if !menu_open { return actions.child(menu); }
        let mut entries = crate::chrome::menu_surface("grade-menu")
            .on_mouse_down_out(cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                if !this.chrome.measured.contains("colour_actions", &ev.position) {
                    this.chrome.grade_menu = None;
                    cx.notify();
                }
            }));
        let adjustment = matches!(item.content, Content::Adjustment { .. });
        for (id, label, icon, enabled) in [
            ("colour_copy", "Copy grade".to_owned(), Icon::Copy, graded && !adjustment && !many),
            ("colour_paste", if many { format!("Paste grade to {}", crate::editing::count(clips, "clip")) } else { "Paste grade".into() },
                Icon::Download, editable && (many || !adjustment) && cx.try_global::<CopiedGrade>().is_some()),
            ("colour_reset", if many { format!("Reset grade on {}", crate::editing::count(clips, "clip")) } else { "Reset all".into() },
                Icon::Undo, editable && any_graded),
        ] {
            if id == "colour_reset" { entries = entries.child(crate::chrome::menu_separator()); }
            let control = crate::chrome::menu_row(id, icon, &label, "", id == "colour_reset");
            entries = entries.child(if enabled {
                self.chrome.measured.editor_action(t::keyboard_button(control), id, cx,
                    move |this, window, cx| {
                        this.chrome.grade_menu = None;
                        if id == "colour_copy" {
                            if let Some(look) = single_inspector_target(this.selected_item(), this.selection.len()).and_then(color_look) {
                                cx.set_global(CopiedGrade {
                                    project: this.dir.clone(), grade: GradeClipboard::from_look(&look),
                                });
                            }
                        } else if let Some(primary) = this.selected.clone() {
                            let grade = if id == "colour_reset" {
                                window.focus(&this.focus);
                                Some(GradeClipboard::default())
                            } else {
                                cx.try_global::<CopiedGrade>().map(|copied| copied.for_project(&this.dir))
                            };
                            if let Some(grade) = grade {
                                let op = grade_edit(&this.project, &this.selection, &primary, &grade);
                                this.edit_with_selection(op, true);
                            }
                        }
                        cx.notify();
                    })
            } else {
                control.cursor_default().opacity(0.55)
            });
        }
        actions.child(div().relative().child(menu).child(div().absolute().top_full().right_0().size(px(0.))
            .child(gpui::deferred(gpui::anchored().anchor(gpui::Corner::TopRight)
                .snap_to_window_with_margin(px(t::MD)).child(entries)).priority(1))))
    }

    pub(crate) fn import_inspector_lut(&mut self, item: &str, path: &str) {
        if !single_inspector_target(self.selected_item(), self.selection.len())
            .is_some_and(|selected| selected.id == item && color_look(selected).is_some())
            || crate::editing::track_locked(&self.project, item)
        {
            return;
        }
        let file = self.dir.join(path.trim());
        match import_cube(&file) {
            Ok(lut) => {
                if let Some(selected) = self.selected_item().filter(|selected| selected.id == item).cloned() {
                    self.edit_with_selection(replace_item_lut(&selected, Some(lut)), true)
                }
            }
            Err(err) => self.note = Some(format!("Cannot import LUT: {err:#}")),
        }
    }

    fn colour_lut(&self, item: &Item, look: &Look, cx: &mut Context<Self>) -> gpui::Div {
        let locked = crate::editing::track_locked(&self.project, &item.id);
        let mut body = section("LUT");
        if !locked {
            let id = item.id.clone();
            body = body.child(self.chrome.measured.editor_action(
                t::keyboard_button(button("lut_import", "Import .cube…")), "lut_import", cx,
                move |this, window, cx| {
                    window.focus(&this.focus);
                    this.ask_lut_path(id.clone());
                    cx.notify();
                }));
        }
        let Some(lut) = &look.color.lut else { return body };
        let path = if matches!(item.content, Content::Adjustment { .. }) {
            &["grade", "lut", "intensity"][..]
        } else { &["look", "color", "lut", "intensity"][..] };
        let field = Field { label: "LUT intensity", value: f64::from(lut.intensity),
            step: 0.01, min: 0., max: 1., path };
        body = body.child(self.numeric_row(item, field, "lut_intensity", true, cx));
        let mut order = row().h_auto().flex_wrap();
        for (id, label, stage) in [("lut_first", "First", LutStage::Input), ("lut_last", "Last", LutStage::Look)] {
            let control = button(id, label).when(lut.stage == stage, |btn| btn.bg(rgb(t::ACCENT)));
            order = order.child(if locked { control.cursor_default() } else {
                let item = item.id.clone();
                self.chrome.measured.editor_action(t::keyboard_button(control), id, cx, move |this, _, cx| {
                    let path = if this.selected_item().is_some_and(|selected| selected.id == item
                        && matches!(selected.content, Content::Adjustment { .. })) {
                        &["grade", "lut", "stage"][..]
                    } else { &["look", "color", "lut", "stage"][..] };
                    if single_inspector_target(this.selected_item(), this.selection.len()).is_some_and(|selected| selected.id == item
                        && color_look(selected).is_some_and(|look| look.color.lut.is_some()))
                    {
                        this.edit_inspector_property(&item, path, nested(path, serde_json::json!(stage)));
                    }
                    cx.notify();
                })
            });
        }
        if !locked {
            let item = item.id.clone();
            order = order.child(self.chrome.measured.editor_action(t::keyboard_button(button("lut_remove", "Remove")),
                "lut_remove", cx, move |this, _, cx| {
                    if let Some(selected) = single_inspector_target(this.selected_item(), this.selection.len())
                        .filter(|selected| selected.id == item)
                    {
                        this.edit_with_selection(replace_item_lut(selected, None), true);
                    }
                    cx.notify();
                }));
        }
        body.child(order)
    }

    fn audio_fade_choices(&self, item: &Item, incoming: bool, cx: &Context<Self>) -> Option<gpui::Div> {
        let (_, _, current) = audio_fade(item, incoming)?;
        let locked = crate::editing::track_locked(&self.project, &item.id);
        let key = (item.id.clone(), incoming);
        let open = self.chrome.fade_menu.as_ref() == Some(&key);
        let options = [
            (Easing::Linear, "Linear", "fade_in_linear", "fade_out_linear"),
            (Easing::EaseIn, "Ease in", "fade_in_ease_in", "fade_out_ease_in"),
            (Easing::EaseOut, "Ease out", "fade_in_ease_out", "fade_out_ease_out"),
            (Easing::EaseInOut, "Ease in and out", "fade_in_ease_in_out", "fade_out_ease_in_out"),
        ];
        let current_label = options.iter().find(|(easing, ..)| *easing == current).map_or("Linear", |(_, label, ..)| *label);
        let trigger_id = if incoming { "fade_in_curve" } else { "fade_out_curve" };
        let trigger = button(trigger_id,
            format!("{current_label} {}", if open { "▴" } else { "▾" }))
            .h(px(32.)).min_w(px(t::VALUE_W)).justify_end();
        let mut choices = div().flex().flex_col().gap(px(t::XS)).pt(px(t::XS))
            .child(flex_row().justify_between().child(crate::chrome::meta_text("Curve"))
                .child(if locked { trigger.cursor_default() } else {
                    self.chrome.measured.editor_action(t::keyboard_button(trigger), trigger_id, cx, move |this, _, cx| {
                        this.chrome.fade_menu = (!open).then(|| key.clone());
                        cx.notify();
                    })
                }));
        if !open || locked { return Some(choices); }
        let mut menu = crate::chrome::panel_card().p(px(t::SM)).gap(px(t::XS));
        for (easing, label, fade_in, fade_out) in options {
            let id = if incoming { fade_in } else { fade_out };
            let control = button(id, label).when(current == easing, |btn| btn.bg(rgb(t::ACCENT)));
            menu = menu.child(self.chrome.measured.editor_action(t::keyboard_button(control), id, cx, move |this, _, cx| {
                    if let Some(op) = this.selected_item().and_then(|item| audio_fade_edit(item, incoming, easing)) {
                        this.edit_with_selection(op, true);
                    }
                    this.chrome.fade_menu = None;
                    cx.notify();
                }));
        }
        choices = choices.child(menu);
        Some(choices)
    }

    fn text_formatting(&self, item: &Item, cx: &Context<Self>) -> gpui::Div {
        let mut formatting = row().gap(px(t::XS));
        let mut alignment = row().gap(px(t::XS));
        let locked = crate::editing::track_locked(&self.project, &item.id);
        for (n, (id, label, tip)) in [
            ("format_bold", "B", "Bold"), ("format_italic", "I", "Italic"),
            ("format_underline", "U", "Underline"), ("format_strike", "S", "Strikethrough"),
            ("format_left", "Left", "Align left"), ("format_center", "Center", "Center"),
            ("format_right", "Right", "Align right"), ("format_justify", "Justify", "Justify"),
        ].into_iter().enumerate() {
            let Some((_, _, active)) = text_format(item, id) else { continue };
            let control = button(id, label).flex_1().min_w(px(0.)).justify_center().tooltip(t::tip(tip))
                .when(n == 0, |b| b.font_weight(gpui::FontWeight::SEMIBOLD))
                .when(n == 1, |b| b.italic()).when(n == 2, |b| b.underline())
                .when(n == 3, |b| b.line_through())
                .when(active, |btn| btn.bg(rgb(t::ACCENT)));
            let control = if locked {
                control.cursor_default()
            } else {
                self.chrome.measured.editor_action(t::keyboard_button(control), id, cx, move |this, _, cx| {
                    if let Some((item, (path, set, _))) = this.selected_item()
                        .and_then(|item| Some((item.id.clone(), text_format(item, id)?)))
                    {
                        this.edit_inspector_property(&item, path, set);
                    }
                    cx.notify();
                })
            };
            if n < 4 { formatting = formatting.child(control); }
            else { alignment = alignment.child(control); }
        }
        div().flex().flex_col().gap(px(t::XS)).child(formatting).child(alignment)
    }

    pub(crate) fn export_sheet_visible(&self) -> bool {
        self.export_dialog || self.export_missing.is_some() || self.export_preflight.is_some()
    }

    fn export_resolution_presets(&self, cx: &mut Context<Self>) -> gpui::Div {
        let s = &self.export_settings;
        let canvas = &self.project.canvas;
        let measure = &self.chrome.measured;
        let presets = [
            ("export_preset_same", "Same as project", 0, 0, 0),
            ("export_preset_youtube_1080p60", "YouTube 1080p60", 1, 1, 2),
            ("export_preset_youtube_4k60", "YouTube 4K60", 4, 1, 2),
            ("export_preset_reels_30", "Reels 1080×1920 30", 1, 2, 1),
            ("export_preset_reels_60", "Reels 1080×1920 60", 1, 2, 2),
        ];
        let delivery = presets.into_iter().map(|(id, label, size, aspect, fps)| {
            let selected = (s.size, s.resolution_aspect, s.fps) == (size, aspect, fps);
            measure.target(t::keyboard_button(button(id, label).when(selected, |b| b.bg(rgb(t::SELECTION)))), id)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let read_only = this.read_only();
                    let s = &mut this.export_settings;
                    (s.size, s.resolution_aspect, s.fps) = (size, aspect, fps);
                    if let Err(error) = s.save_for_project(&this.dir, read_only) {
                        this.note = Some(format!("Could not remember the delivery preset: {error:#}"));
                    }
                    cx.notify();
                }))
        });
        let aspects = ["Project", "16:9", "9:16", "1:1", "4:3", "3:4", "4:5"].into_iter().enumerate().map(|(index, label)| {
            measure.target(t::keyboard_button(div().id(("export-aspect", index)).rounded(t::ui(t::SM))
                .px(px(t::SM)).py(px(t::XS)).cursor_pointer().bg(rgb(if index == s.resolution_aspect { t::SELECTION } else { t::SUNKEN }))
                .child(label)), format!("export_aspect_{index}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.export_settings.resolution_aspect = index;
                    if this.export_settings.size == 0 { this.export_settings.size = 1; }
                    cx.notify();
                }))
        });
        let sizes = [3, 2, 1, 4].into_iter().map(|index| {
            let (w, h) = s.resolution_for_size(index, canvas.width, canvas.height).expect("preset dimensions");
            measure.target(t::keyboard_button(div().id(("export-resolution", index)).rounded(t::ui(t::SM))
                .flex_1().min_w(px(96.)).p(px(t::SM)).cursor_pointer().flex().flex_col().items_center()
                .bg(rgb(if index == s.size { t::SELECTION } else { t::SUNKEN }))
                .child(EXPORT_SIZES[index].0).child(meta_text(format!("{w} × {h}")))), format!("export_resolution_{index}"))
                .on_click(cx.listener(move |this, _, _, cx| { this.export_settings.size = index; cx.notify(); }))
        });
        div().flex().flex_col().gap(px(t::SM))
            .child(meta_text("Delivery preset"))
            .child(flex_row().flex_wrap().children(delivery))
            .child(flex_row().flex_wrap().children(aspects))
            .child(flex_row().flex_wrap().children(sizes))
    }

    fn export_delivery_options(&self, cx: &mut Context<Self>) -> gpui::Div {
        let s = &self.export_settings;
        let measure = &self.chrome.measured;
        let toggle = |id, label: &str, on| measure.target(t::keyboard_button(button(id,
            format!("{} {label}", if on { "☑" } else { "☐" }))), id);
        export_group("Delivery options")
            .child(flex_row().flex_wrap()
                .child(toggle("export_audio_enable", "Normalize loudness", s.normalize_loudness)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.normalize_loudness = !this.export_settings.normalize_loudness;
                        cx.notify();
                    })))
                .child(toggle("export_burn_captions", "Burn in captions", !s.clean)
                    .on_click(cx.listener(|this, _, _, cx| { this.export_settings.clean = !this.export_settings.clean; cx.notify(); })))
                .child(toggle("export_srt_sidecar", "Also export subtitles (.srt) from the Captions track", s.srt)
                    .on_click(cx.listener(|this, _, _, cx| { this.export_settings.srt = !this.export_settings.srt; cx.notify(); }))))
            .when(s.normalize_loudness, |group| group.child(flex_row().flex_wrap()
                .child(measure.target(t::keyboard_button(button("export-target-lufs", format!("Target {:.1} LUFS", s.target_lufs))), "export_audio_target")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask("Target loudness (−36 to 0 LUFS)", &this.export_settings.target_lufs.to_string(),
                            String::new(), DialogEdit::ExportLufs);
                        window.focus(&this.focus);
                        cx.notify();
                    })))
                .child(measure.target(t::keyboard_button(button("export-peak-ceiling", format!("True peak ≤ {:.1} dBTP", s.peak_dbtp))), "export_audio_ceiling")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.peak_dbtp = if this.export_settings.peak_dbtp == -1.5 { -1.0 } else { -1.5 };
                        cx.notify();
                    })))))
    }

    fn advanced_export_field(&self, field: AdvancedExportField, cx: &mut Context<Self>) -> gpui::Div {
        let s = &self.export_settings;
        let (options, selected): (Vec<&str>, _) = match field {
            AdvancedExportField::Format => (EXPORT_FORMATS.iter().map(|(name, _)| *name).collect(), s.format),
            AdvancedExportField::Codec => (EXPORT_FORMATS[s.format].1.iter().map(|(name, _, _)| *name).collect(), s.codec),
            AdvancedExportField::Rate => (EXPORT_RATES.iter().map(|(name, _)| *name).collect(), s.fps),
            AdvancedExportField::Quality => (EXPORT_QUALITY.iter().map(|(name, _)| *name).collect(), s.quality),
        };
        let measure = &self.chrome.measured;
        let key = field.key();
        let target = format!("export_{key}");
        let open = s.advanced_menu == Some(field);
        let trigger = s.reveal_on_focus(key, measure.target(t::keyboard_button(div().id(gpui::SharedString::from(format!("export-select-{key}")))
            .flex().justify_between().items_center().px(px(t::SM)).py(px(t::XS)).cursor_pointer()
            .rounded(t::ui(t::SM)).bg(rgb(t::SUNKEN)).child(options[selected]).child(if open { "▴" } else { "▾" })), target), cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                let s = &mut this.export_settings;
                s.advanced_menu = (s.advanced_menu != Some(field)).then_some(field);
                cx.notify();
            }));
        let mut column = div().flex().flex_col().flex_1().min_w(px(0.)).gap(px(t::XS))
            .child(meta_text(field.label())).child(trigger);
        if open {
            let choices = options.into_iter().enumerate().map(|(index, label)| {
                measure.target(t::keyboard_button(div().id((key, index)).px(px(t::SM)).py(px(t::XS))
                    .rounded(t::ui(t::SM)).cursor_pointer().bg(rgb(if index == selected { t::SELECTION } else { t::SURFACE }))
                    .child(label)), format!("export_{key}_{index}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let s = &mut this.export_settings;
                        match field {
                            AdvancedExportField::Format => { s.format = index; s.codec = 0; }
                            AdvancedExportField::Codec => s.codec = index,
                            AdvancedExportField::Rate => s.fps = index,
                            AdvancedExportField::Quality => s.quality = index,
                        }
                        s.advanced_menu = None;
                        cx.notify();
                    }))
            });
            column = column.child(div().flex().flex_col().gap(px(t::XS)).children(choices));
        }
        column
    }

    pub fn export_dialog_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.prompt.is_some() || !self.export_sheet_visible() {
            self.export_settings.export_scroll.set_offset(gpui::point(px(0.), px(0.)));
            self.export_settings.scroll_focus.get_mut().clear();
            self.watermark_comparison.clear(window);
            return div().into_any_element();
        }
        let show_watermark = self.export_dialog && self.export.is_none() && self.export_outcome.is_none()
            && self.export_missing.is_none() && self.export_settings.confirmed.is_none()
            && self.export_settings.advanced
            && !self.export_settings.destination.timeline();
        if !show_watermark {
            self.watermark_comparison.clear(window);
        } else if self.error.is_none() && !self.shown_missing_graphics {
            self.watermark_comparison.sample(self.image.as_deref());
        }
        let s = &self.export_settings;
        let canvas = &self.project.canvas;
        let (w, h) = s.resolution(canvas.width, canvas.height).unwrap_or((canvas.width, canvas.height));
        let size = format!("{w} × {h}");
        let rate = s.rate_label(canvas.fps);
        let video = s.destination == u7b_export_dialog::Destination::Video;
        let interval = match (&self.export, &self.export_outcome) {
            (Some(job), _) => job.interval,
            (_, Some(ExportOutcome::Ready(_, interval))) => *interval,
            _ => self.export_video_span().ok().flatten(),
        };
        let output_summary = || export_group("Output")
            .when(video, |group| group
                .child(export_field("Kind", div().child(s.destination.label())))
                .child(export_field("Format", heading(EXPORT_FORMATS[s.format].0)))
                .child(export_field("Frame size", self.export_number(size.clone())))
                .child(export_field("Frame rate", self.export_number(rate.clone())))
                .child(export_field("Range", div().child(interval
                    .map_or_else(|| "Entire timeline".to_owned(), crate::video_export_range::Span::label)))))
            .when(!video, |group| group.child(crate::chrome::body_text(s.summary(canvas, self.project.duration()))));
        let measure = &self.chrome.measured;
        let scroll = s.export_scroll.clone();
        let panel_base = || div().id("export-popover").relative().w(px(640.)).max_w_full()
            .max_h_full().occlude().shadow_lg()
            .flex().flex_col().gap(px(t::XL)).p(px(t::XL))
            .rounded(px(t::PANEL_RADIUS)).border_1().border_color(gpui::rgba(t::BORDER_STRONG))
            .bg(rgb(t::DIALOG)).text_size(t::ui(t::UI));
        let panel = panel_base().overflow_y_scroll().track_scroll(&scroll);
        let sheet = |panel| div().absolute().top(px(t::TITLE_H)).bottom_0().left_0().right_0()
            .occlude().bg(gpui::rgba(0x00000099)).flex().items_center().justify_center().p(px(t::XL))
            .child(panel).into_any_element();
        if let Some(job) = &self.export {
            let p = job.snapshot();
            let cancelling = job.cancel.is_cancelled();
            let remaining = p.remaining.map_or_else(|| "Estimating…".to_owned(), |d| short_time(d.as_secs_f64().ceil()));
            return sheet(panel.child(panel_state(Icon::Video, false,
                if cancelling { "Cancelling export…" } else { p.label }, "Plastic is preparing your file."))
                .child(output_summary())
                .child(self.export_location(&job.out, None, None, cx))
                .child(flex_row().justify_between().child(meta_text("Progress"))
                    .child(crate::chrome::number(&self.chrome.fonts.mono, 58., format!("{}%", p.percent))))
                .child(div().relative().h(px(5.)).rounded_full().bg(rgb(t::ACCENT))
                    .child(measure.mark("export_progress"))
                    .child(div().h_full().rounded_full().w(gpui::relative(f32::from(p.percent) / 100.))
                        .bg(rgb(t::SELECTION))))
                .child(flex_row().justify_between()
                    .child(meta_text(format!("Elapsed {}", short_time(p.elapsed.as_secs_f64())))
                        .font_family(self.chrome.fonts.mono.clone()))
                    .child(meta_text(format!("Remaining {remaining}")).font_family(self.chrome.fonts.mono.clone())))
                .when(self.confirm_export_cancel, |panel| panel.child("Cancel this export?"))
                .when(!self.confirm_export_cancel && !cancelling, |panel| panel.child(flex_row().justify_end()
                    .child(measure.target(t::keyboard_button(button("export-progress-dismiss", "Continue in background")), "export_progress_dismiss")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.export_dialog = false;
                            window.focus(&this.focus);
                            cx.notify();
                        })))))
                .child(flex_row().justify_end().when(job.can_cancel() && !cancelling, |r| {
                    if self.confirm_export_cancel {
                        r.child(measure.target(t::keyboard_button(button("export-keep", "Keep exporting")), "export_keep")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_export_cancel = false;
                                window.focus(&this.focus);
                                cx.notify();
                            })))
                            .child(measure.target(t::keyboard_button(button("export-confirm-cancel", "Cancel export")), "export_confirm_cancel")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(job) = &this.export { job.cancel.cancel(); }
                                    this.confirm_export_cancel = false;
                                    window.focus(&this.focus);
                                    cx.notify();
                                })))
                    } else {
                        r.child(measure.target(t::keyboard_button(button("export-cancel", "Cancel")), "export_cancel")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_export_cancel = true;
                            window.focus(&this.focus);
                            cx.notify();
                        })))
                    }
                })));
        }
        if let Some(ExportPreflight::Running { .. }) = &self.export_preflight {
            return sheet(panel.child(panel_state(Icon::Video, false, "Quick verify", "Checking the current timeline before export."))
                .child(output_summary())
                .child(flex_row().justify_end().child(measure.target(t::keyboard_button(button("export-verify-cancel", "Cancel check")), "export_verify_cancel")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_export_dialog();
                        window.focus(&this.focus);
                        cx.notify();
                    })))));
        }
        if let Some(ExportPreflight::Warnings { warnings, .. }) = &self.export_preflight {
            let warnings = warnings.clone();
            let warning_list = warnings.iter().enumerate().fold(div().flex().flex_col().gap(px(t::SM)), |list, (index, warning)| {
                let target = format!("export_warning_jump_{index}");
                list.child(flex_row().items_start().gap(px(t::SM))
                    .child(div().min_w(px(0.)).flex_1().text_color(rgb(t::TEXT)).child(warning.message.clone()))
                    .child(measure.target(t::keyboard_button(div().id(("export-warning-jump", index))
                        .rounded(px(t::SM)).px(px(t::MD)).py(px(t::XS)).bg(rgb(t::SURFACE)).child("Jump")), target)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_to_export_warning(index);
                            cx.notify();
                        }))))
            });
            return sheet(panel.child(panel_state(Icon::Video, true, "Review quick verify", "Export is paused until you review the findings or choose Export anyway."))
                .child(output_summary())
                .child(warning_list)
                .child(flex_row().justify_end().flex_wrap()
                    .child(measure.target(t::keyboard_button(button("export-verify", "Run quick verify again")), "export_verify")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.export_preflight = None;
                            this.request_export(false, false);
                            cx.notify();
                        })))
                    .child(measure.target(t::keyboard_button(crate::chrome::ghost_button("export-dismiss", "Cancel")), "export_dismiss")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_export_dialog();
                            window.focus(&this.focus);
                            cx.notify();
                        })))
                    .child(measure.target(t::keyboard_button(primary_button("export-anyway", "Export anyway")), "export_anyway")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.export_anyway();
                            cx.notify();
                        })))));
        }
        if let Some(outcome) = &self.export_outcome {
            let diagnostics = &self.export_diagnostics;
            let (title, message, path) = match outcome {
                ExportOutcome::Ready(path, _) if !diagnostics.warnings.is_empty() => (
                    "Export complete with warnings", "Your file is ready. Review the warnings in Details.", Some(path.clone()),
                ),
                ExportOutcome::Ready(path, _) => ("Export complete", "Your file is ready.", Some(path.clone())),
                ExportOutcome::Cancelled => ("Export cancelled", "No new file was saved.", None),
                ExportOutcome::Failed(error) if error.contains("not writable") || error.contains("Permission denied") =>
                    ("Export couldn’t finish", "Plastic can’t write to this folder. Your output settings are kept.", None),
                ExportOutcome::Failed(_) => ("Export couldn’t finish", "Your settings are kept. Try a different folder.", None),
            };
            let failed = matches!(outcome, ExportOutcome::Failed(_));
            let detail = [match outcome { ExportOutcome::Failed(error) => Some(error.clone()), _ => None },
                (!diagnostics.warnings.is_empty()).then(|| diagnostics.warnings.join("\n")),
                diagnostics.log.as_ref().map(|log| format!("Log: {}", log.display())),
            ].into_iter().flatten().collect::<Vec<_>>().join("\n");
            return sheet(panel
                .child(div().id("export-outcome-detail").relative()
                    .child(measure.mark("export_outcome")).child(panel_state(Icon::Video, failed, title, message)))
                .child(output_summary())
                .child(self.export_location(&path.clone().unwrap_or_else(|| self.export_path()), None, None, cx))
                .when(!detail.is_empty(), |panel| panel.child(flex_row().relative()
                    .when(!diagnostics.warnings.is_empty(), |r| r.child(measure.mark("export_warnings")))
                    .when(diagnostics.log.is_some(), |r| r.child(measure.mark("export_log")))
                    .child(self.notice_details_button("export", &detail, cx)))
                    .when(self.details_open("export", &detail), |panel| panel.child(self.notice_detail(&detail))))
                .child(flex_row().justify_end().flex_wrap()
                    .when_some(path, |row, path| row.child(measure.target(t::keyboard_button(button("export-reveal", "Reveal in Finder")),
                        "export_reveal").on_click(cx.listener(move |this, _, _, cx| {
                            if this.no_activate {
                                if crate::app::proof_build() {
                                    let _ = crate::app::atomic_json(&this.dir.join(".plastic/export-reveal-request.json"), &serde_json::json!({
                                        "executable": "/usr/bin/open", "args": ["-R", path.display().to_string()],
                                    }));
                                }
                            } else {
                                let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(&path).spawn();
                            }
                            cx.notify();
                        }))))
                    .child(measure.target(t::keyboard_button(crate::chrome::ghost_button("export-done", "Done")), "export_done")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_export_dialog();
                            window.focus(&this.focus);
                            cx.notify();
                        })))
                    .when(failed, |row| row.child(t::keyboard_button(crate::chrome::recovery_button(
                        "export-recover-folder", "Choose another folder"))
                        .on_click(cx.listener(|this, _, window, cx| this.choose_export_folder(window, cx))))))
                );
        }
        if let Some(missing) = &self.export_missing {
            let mut panel = panel.child(panel_state(Icon::Library, !missing.is_empty(),
                if missing.is_empty() { "Ready to retry" } else { "Missing media" },
                if missing.is_empty() { "The media is linked again." } else { "Relink the source files before exporting." }));
            if let Some(id) = missing.first().filter(|id| self.project.media.contains_key(*id)) {
                let id = id.clone();
                panel = panel.child(self.project.media[&id].name.clone())
                    .child(format!("{} file(s) to relink", missing.len()))
                    .child(measure.target(t::keyboard_button(button("export-relink", "Relink media…")), "export_relink")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.focus);
                            this.ask_export_relink(id.clone());
                            cx.notify();
                        })))
                    .child(measure.target(t::keyboard_button(button("export-relink-folder", "Locate Folder…")), "export_relink_folder")
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus);
                            this.ask_export_relink_folder();
                            cx.notify();
                        })));
            }
            return sheet(panel.child(output_summary()).child(self.export_location(&self.export_path(), None, None, cx)).child(flex_row().justify_end()
                .child(measure.target(t::keyboard_button(button("export-relink-dismiss", "Cancel")), "export_dismiss")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_export_dialog();
                        window.focus(&this.focus);
                        cx.notify();
                    })))
                .child(measure.target(t::keyboard_button(button("export-retry", "Retry export")), "export_retry")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_export(false, true);
                        window.focus(&this.focus);
                        cx.notify();
                    }))))
                );
        }
        let replace = s.confirmed.is_some();
        let path = self.export_path();
        use u7b_export_dialog::Destination;
        let heading = heading(if replace { "Replace existing file?" } else {
            match s.destination {
                Destination::Video => "Export video",
                Destination::Gif => "Export GIF",
                _ => "Export Timeline",
            }
        }).text_size(t::ui(15.));
        let resolution_presets = self.export_resolution_presets(cx);
        let preset_row = self.export_preset_row(cx);
        let output = export_group("Output")
            .when(video, |output| output.child(preset_row))
            .child(export_field("Kind", self.export_destination_controls(cx)))
            .when(video, |output| output.child(resolution_presets))
            .child(export_field("Canvas FPS", measure.target(t::keyboard_button(button(
                "export-canvas-fps", format!("{} fps ›", canvas.fps),
            ).font_family(self.chrome.fonts.mono.clone())), "export_canvas_fps")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cycle_canvas_fps();
                    cx.notify();
                }))))
            .when(s.destination == Destination::Gif, |output| output.child(self.gif_export_controls(cx)))
            .when(matches!(self.export_preflight.as_ref(), Some(ExportPreflight::Passed { .. })), |output| output
                .child(div().text_color(rgb(t::SECONDARY)).child("Quick verify passed.")))
            .when(video, |output| output.child(self.video_export_range_controls(cx)));
        let advanced = div().id("export-advanced-settings").flex_none()
            .flex().flex_col().gap(px(t::MD))
            .when(!s.destination.timeline(), |advanced| advanced
                .child(flex_row().flex_none().child(s.reveal_on_focus("advanced",
                    measure.target(t::keyboard_button(crate::chrome::ghost_button("export-advanced",
                        if s.advanced { "Advanced ▾" } else { "Advanced ›" })), "export_advanced"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.reset_advanced(!this.export_settings.advanced);
                        cx.notify();
                    })))))
            .when(s.advanced && s.destination == Destination::Video && !self.legacy_export_controls, |advanced| {
                let rate = self.advanced_export_field(AdvancedExportField::Rate, cx);
                let quality = (s.codec() != Codec::ProRes).then(|| self.advanced_export_field(AdvancedExportField::Quality, cx));
                let format = self.advanced_export_field(AdvancedExportField::Format, cx);
                let codec = self.advanced_export_field(AdvancedExportField::Codec, cx);
                advanced.child(flex_row().items_start().children([rate]).children(quality))
                    .child(flex_row().items_start().children([format, codec]))
            })
            .when(s.advanced && s.destination == Destination::Video && self.legacy_export_controls, |advanced| advanced.child(flex_row().flex_none().flex_wrap()
                .child(s.reveal_on_focus("format", measure.target(t::keyboard_button(button("export-format",
                    format!("Format: {} ›", EXPORT_FORMATS[s.format].0))), "export_format"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.cycle_format();
                        cx.notify();
                    })))
                .child(s.reveal_on_focus("size", measure.target(t::keyboard_button(button("export-size",
                    format!("Frame size: {}{} ›", if s.size == 0 { "Same as project · " } else { "" }, size))
                    .font_family(self.chrome.fonts.mono.clone())), "export_size"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.size = (this.export_settings.size + 1) % EXPORT_SIZES.len();
                        cx.notify();
                    })))
                .child(s.reveal_on_focus("fps", measure.target(t::keyboard_button(button("export-fps",
                    format!("Frame rate: {rate} ›")).font_family(self.chrome.fonts.mono.clone())), "export_fps"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.fps = (this.export_settings.fps + 1) % EXPORT_RATES.len();
                        cx.notify();
                    })))
                .child(s.reveal_on_focus("codec", measure.target(t::keyboard_button(button("export-codec",
                    format!("Codec: {} ›", s.codec_label()))), "export_codec"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.cycle_codec();
                        cx.notify();
                    })))
                .when(s.codec() != Codec::ProRes, |row| row.child(s.reveal_on_focus("quality",
                    measure.target(t::keyboard_button(button("export-quality",
                    format!("Quality: {} ›", EXPORT_QUALITY[s.quality].0))), "export_quality"), cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.quality = (this.export_settings.quality + 1) % EXPORT_QUALITY.len();
                        cx.notify();
                    }))))))
            .when(show_watermark, |advanced| advanced.child(self.export_watermark_controls(cx)));
        let edit_path = (!replace).then(|| measure.target(t::keyboard_button(
            crate::chrome::ghost_button("export-path", "Edit path…")), "export_path")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask_export_path();
                        window.focus(&this.focus);
                        cx.notify();
                    })));
        let choose_folder = (!replace).then(|| t::keyboard_button(button("export-folder", "Choose folder…"))
            .on_click(cx.listener(|this, _, window, cx| this.choose_export_folder(window, cx))));
        let actions = flex_row().justify_end().flex_none()
                .child(s.reveal_on_focus("cancel", measure.target(t::keyboard_button(button("export-dismiss", "Cancel")), "export_dismiss"), cx)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_export_dialog();
                        window.focus(&this.focus);
                        cx.notify();
                    })))
                .child(measure.target(t::keyboard_button(crate::chrome::ghost_button("export-verify", "Quick verify")), "export_verify")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.export_preflight = None;
                        this.request_export(false, false);
                        window.focus(&this.focus);
                        cx.notify();
                    })))
                .child(s.reveal_on_focus("go", measure.target(t::keyboard_button(primary_button("export-go", if replace { "Replace" }
                    else if s.destination == Destination::Gif { "Export GIF" } else { "Export" })),
                    if replace { "export_replace" } else { "export_go" }), cx)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.request_export(replace, true);
                        window.focus(&this.focus);
                        cx.notify();
                    })));
        let body = div().id("export-settings-scroll").flex().flex_col()
            .max_h(px((f32::from(window.viewport_size().height) - 176.).max(96.)))
            .overflow_y_scroll().track_scroll(&scroll)
            .child(div().flex_none().flex().flex_col().gap(px(t::MD)).p(px(t::FOCUS_WIDTH + 2.))
            .when(!replace, |panel| panel.child(output))
            .child(self.export_location(&path, edit_path, choose_folder, cx).flex_none())
            .when(!replace && video, |panel| panel.child(self.export_delivery_options(cx)))
            .when(!replace && !s.destination.timeline(), |panel| panel.child(advanced))
            .when(replace, |panel| panel.child(div().text_color(rgb(t::SECONDARY))
                .child("The existing file stays in place until the new export finishes."))));
        sheet(panel_base().overflow_hidden().child(heading.flex_none()).child(body).child(actions))
    }

    fn export_number(&self, value: String) -> gpui::Div {
        div().font_family(self.chrome.fonts.mono.clone()).child(value)
    }

    fn export_location(&self, path: &Path, edit: Option<gpui::Stateful<gpui::Div>>,
        choose: Option<gpui::Stateful<gpui::Div>>, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let name = path.file_name().map_or_else(|| "Untitled".into(), |part| part.to_string_lossy().into_owned());
        let folder = path.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        let full = folder.display().to_string();
        let display = compact_export_folder(folder);
        let expanded = self.details_open("export-folder", &full);
        let field = || div().min_w(px(0.)).flex_1().h(px(28.)).flex().items_center()
            .rounded(px(t::SM)).px(px(t::MD)).bg(rgb(t::SUNKEN))
            .border_1().border_color(rgb(t::FIELD_EDGE));
        let folder_field = self.chrome.measured.editor_action(t::keyboard_button(field().id("export-folder-location"))
            .border_color(rgb(t::FIELD_EDGE)).justify_between().cursor_pointer()
            .tooltip(t::tip(full.clone())).child(div().truncate().child(display))
            .child(div().flex_none().text_color(rgb(t::SECONDARY)).child(if expanded { "⌄" } else { "›" })),
            "export_folder_details", cx, {
                let full = full.clone();
                move |this, _, cx| {
                    this.notice_details = (!this.details_open("export-folder", &full)).then(|| ("export-folder", full.clone()));
                    cx.notify();
                }
            });
        export_group("Destination").id("export-destination")
            .child(export_field("Filename", flex_row().min_w(px(0.)).flex_1()
                .child(field().id("export-filename").tooltip(t::tip(name.clone()))
                    .child(div().truncate().child(name))).children(edit)))
            .child(export_field("Folder", flex_row().min_w(px(0.)).flex_1()
                .child(folder_field).children(choose)))
            .child(meta_text(path.display().to_string()).pl(px(84.)))
            .when(expanded, |group| group.child(meta_text(full).pl(px(84.))))
    }

    fn choose_export_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.no_activate { return; }
        let failed = matches!(self.export_outcome, Some(ExportOutcome::Failed(_)));
        let current = self.export_path();
        let Some(filename) = current.file_name().map(std::ffi::OsStr::to_owned) else { return };
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false, directories: true, multiple: false, prompt: Some("Choose export folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await && let Some(folder) = paths.into_iter().next() {
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.export_path() != current || this.is_exporting() ||
                        !(if failed { matches!(this.export_outcome, Some(ExportOutcome::Failed(_))) }
                          else { this.export_dialog && this.export_outcome.is_none() }) { return; }
                    let advanced = this.export_settings.advanced;
                    this.close_export_dialog();
                    this.export_settings.advanced = advanced;
                    this.note = None;
                    this.export_settings.path = Some(folder.join(filename));
                    this.export_dialog = true;
                    window.focus(&this.focus);
                    cx.notify();
                });
            }
        }).detach();
    }

    pub fn ask_export_path(&mut self) {
        let current = self.export_path().display().to_string();
        self.ask("Export to", &current, String::new(), DialogEdit::ExportPath);
    }

    pub fn export_path(&self) -> PathBuf {
        let extension = self.export_settings.destination.extension(self.export_settings.codec().extension());
        if let Some(path) = &self.export_settings.path {
            return path.with_extension(extension);
        }
        if self.legacy_export_controls {
            return self.dir.with_extension(extension);
        }
        default_delivery_path(&self.dir, extension, self.export_settings.srt)
    }
}

fn default_delivery_path(project: &Path, extension: &str, srt: bool) -> PathBuf {
    let stem = project.file_stem().unwrap_or_default().to_string_lossy();
    (1..).map(|n| {
        let name = if n == 1 { format!("{stem}-export.{extension}") }
            else { format!("{stem}-export-{n}.{extension}") };
        project.with_file_name(name)
    }).find(|path| {
        let available = |p: &Path| p.symlink_metadata().is_err();
        available(path) && (!srt || available(&path.with_extension("srt")))
    }).expect("positive delivery suffix")
}

fn export_group(label: &'static str) -> gpui::Div {
    div().flex().flex_col().gap(px(t::XS)).rounded(px(t::CONTROL_RADIUS))
        .p(px(t::MD)).bg(rgb(t::SURFACE)).flex_none()
        .child(inspector_heading(label).pb(px(t::XS)))
}

fn export_field(label: &'static str, value: impl IntoElement) -> gpui::Div {
    flex_row().min_h(px(28.)).gap(px(t::MD))
        .child(meta_text(label).w(px(76.)).flex_none()).child(value)
}

fn compact_export_folder(folder: &Path) -> String {
    let full = folder.to_string_lossy();
    if full.chars().count() <= 24 { return full.into_owned(); }
    let tail = folder.file_name().map_or(full.clone(), |name| name.to_string_lossy());
    if tail.chars().count() <= 22 { return format!("…/{tail}"); }
    let prefix: String = tail.chars().take(7).collect();
    let suffix: String = tail.chars().skip(tail.chars().count() - 12).collect();
    format!("…/{prefix}…{suffix}")
}

#[test]
fn export_path_keeps_the_destination_component_and_elides_long_ancestors() {
    assert_eq!(compact_export_folder(Path::new("/deliveries")), "/deliveries");
    assert_eq!(compact_export_folder(Path::new("/Volumes/External Disk/Client/Deliveries/Coastline")),
        "…/Coastline");
    let compact = compact_export_folder(Path::new("/Volumes/Camera/海辺の非常に長い海辺の非常に長い海辺の非常に長い納品先"));
    assert_eq!(compact.chars().count(), 22);
    assert!(compact.starts_with("…/海辺の") && compact.ends_with("納品先"), "{compact}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Keyframe, KeyframeTrack};
    use plastic_core::time::Time;
    use serde_json::json;

    #[test]
    fn inspector_clip_timings_reconcile_at_the_display_precision() {
        assert_eq!(clip_time_fields(Time::try_from_secs(1.0006).unwrap(),
            Time::try_from_secs(2.0004).unwrap()),
            [("Start", "00:00:01.001".into()), ("End", "00:00:02.000".into()), ("Duration", "00:00:00.999".into())]);
    }

    #[test]
    fn export_resolutions_keep_landscape_portrait_and_square_aspects() {
        let mut settings = ExportSettings { size: 0, ..Default::default() };
        assert_eq!(settings.resolution(1920, 1080), None);
        for (size, wide, short) in [(1, 1920, 1080), (2, 1280, 720), (3, 854, 480), (4, 3840, 2160)] {
            settings.size = size;
            assert_eq!(settings.resolution(1920, 1080), Some((wide, short)));
            assert_eq!(settings.resolution(1080, 1920), Some((short, wide)));
            assert_eq!(settings.resolution(1080, 1080), Some((short, short)));
        }
        settings.size = 1;
        for (aspect, expected) in [(1, (1920, 1080)), (2, (1080, 1920)), (3, (1080, 1080)),
            (4, (1440, 1080)), (5, (1080, 1440)), (6, (1080, 1350))] {
            settings.resolution_aspect = aspect;
            assert_eq!(settings.resolution(1920, 1080), Some(expected));
        }
    }

    #[test]
    fn export_summary_uses_resolved_canvas_and_rate() {
        let canvas = plastic_core::model::Canvas { width: 1920, height: 1080, fps: 30, sample_rate: 48_000 };
        let mut settings = ExportSettings { fps: 1, ..Default::default() };
        assert_eq!(settings.summary(&canvas, Time::ZERO), "MP4 · 1920 × 1080 · 30 fps · Entire timeline");
        settings.size = 2;
        settings.fps = 3;
        settings.cycle_format();
        assert_eq!(settings.summary(&canvas, Time::ZERO), "MOV · 1280 × 720 · 24 fps · Entire timeline");
    }

    #[test]
    fn export_preset_round_trips_per_project_and_ignores_invalid_values() -> Result<()> {
        let scratch = PreviewCache::new(true)?;
        let settings = ExportSettings { format: 1, codec: 1, size: 2, resolution_aspect: 2, fps: 2, quality: 3, ..Default::default() };
        settings.save_for_project(&scratch.path, false)?;

        let loaded = ExportSettings::for_project(&scratch.path, false);
        assert_eq!(EXPORT_FORMATS[loaded.format].0, "MOV");
        assert_eq!(loaded.codec_label(), "ProRes");
        assert_eq!(EXPORT_SIZES[loaded.size].0, "720p");
        assert_eq!(loaded.resolution_aspect, 2);
        assert_eq!(EXPORT_RATES[loaded.fps].0, "60");
        assert_eq!(EXPORT_QUALITY[loaded.quality].0, "Low");

        std::fs::write(scratch.path.join(".plastic/export-preset.json"),
            r#"{"version":1,"format":"Missing","codec":"Missing","size":"Missing","fps":"Missing","quality":"Missing"}"#)?;
        let fallback = ExportSettings::for_project(&scratch.path, false);
        assert_eq!(fallback.format, ExportSettings::default().format);
        assert_eq!(fallback.size, ExportSettings::default().size);
        assert_eq!(fallback.resolution_aspect, ExportSettings::default().resolution_aspect);
        Ok(())
    }

    #[test]
    fn read_only_export_settings_leave_existing_preset_untouched() -> Result<()> {
        let scratch = PreviewCache::new(true)?;
        let path = scratch.path.join(".plastic/export-preset.json");
        let original = br#"{"version":1,"format":"MOV","codec":"ProRes","size":"720p"}"#;
        std::fs::create_dir_all(scratch.path.join(".plastic"))?;
        std::fs::write(&path, original)?;
        let settings = ExportSettings { size: 4, ..Default::default() };

        assert!(settings.save_for_project(&scratch.path, true).is_err());
        assert_eq!(std::fs::read(path)?, original);
        Ok(())
    }

    fn item() -> Item {
        serde_json::from_value(json!({"id":"title","name":"Title","start":1411200000i64,"end":3528000000i64,"type":"text","text":"Hello","style":{"font_size":96,"font_weight":700,"color":"#ffffff"},"look":{"transform":{"x":30,"y":-20,"scale":1.5,"rotation":0},"opacity":0.75}})).unwrap()
    }

    #[test]
    fn keyframe_patch_uses_item_local_time_and_upserts_current_fields() {
        let mut item = item();
        let patch = keyframes(&item, Time::from_millis(2500)).unwrap();
        let tracks: Vec<KeyframeTrack> =
            serde_json::from_value(patch["look"]["keyframes"].clone()).unwrap();
        assert_eq!(tracks.len(), 4);
        assert_eq!(
            tracks[0].keyframes,
            vec![Keyframe {
                time: Time::from_millis(500),
                value: 30.,
                ease: None,
            }]
        );
        assert_eq!(tracks[1].keyframes[0].value, -20.);
        assert_eq!(tracks[2].keyframes[0].value, 1.5);
        assert_eq!(tracks[3].keyframes[0].value, 0.75);
        if let Content::Text { look, .. } = &mut item.content {
            look.keyframes = tracks;
            look.transform.x = 90.;
        }
        let updated = keyframes(&item, Time::from_millis(2500)).unwrap();
        assert_eq!(
            updated["look"]["keyframes"][0]["keyframes"],
            json!([{"time":352800000,"value":30.}]),
            "the base value does not show once the property is animated"
        );
        assert_eq!(updated["look"]["keyframes"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn add_keyframe_records_the_animated_value_not_the_base() {
        let mut item = item();
        if let Content::Text { look, .. } = &mut item.content {
            look.keyframes = serde_json::from_value(json!([{"property":"scale","ease_in_out":false,
                "keyframes":[{"time":0,"value":1},{"time":"1s","value":3}]}])).unwrap();
        }
        let patch = keyframes(&item, Time::from_millis(2500)).unwrap();
        let tracks: Vec<KeyframeTrack> = serde_json::from_value(patch["look"]["keyframes"].clone()).unwrap();
        assert_eq!(tracks[0].keyframes.iter().map(|key| key.value).collect::<Vec<_>>(), [1., 2., 3.]);
    }

    #[test]
    fn only_the_caption_style_tab_takes_keys_from_the_timeline() {
        for panel in [Panel::Motion, Panel::Colour, Panel::Caption, Panel::CaptionPresets] {
            for key in ["left", "right", "up", "down"] {
                assert!(!panel_owns_key(panel, key), "{panel:?} takes {key}");
            }
        }
        for key in ["-", "=", "+"] {
            assert!(!panel_owns_key(Panel::Motion, key));
            assert!(panel_owns_key(Panel::Caption, key));
        }
    }

    #[test]
    fn keyframe_times_stay_inside_item_when_playhead_is_outside_it() {
        let item = item();
        let before = keyframes(&item, Time(0)).unwrap();
        let after = keyframes(&item, Time(i64::MAX)).unwrap();
        assert_eq!(
            before["look"]["keyframes"][0]["keyframes"][0]["time"],
            json!(0)
        );
        assert_eq!(
            after["look"]["keyframes"][0]["keyframes"][0]["time"],
            json!(item.end.0 - item.start.0)
        );
    }

    #[test]
    fn evenly_spaced_caption_words_never_get_zero_length_spans() {
        let words = evenly_spaced_words("one two three", Time(3)).unwrap();
        assert!(words.iter().all(|word| word.end > word.start));
        assert!(evenly_spaced_words("one two", Time(1)).is_err());
    }

    #[test]
    fn transcript_search_matches_a_case_insensitive_contiguous_phrase() {
        assert!(transcript_matches_phrase("A quiet Violet Harbor Lantern appears", "  violet harbor lantern "));
        assert!(!transcript_matches_phrase("A quiet violet blue harbor lantern appears", "violet harbor lantern"));
        assert!(!transcript_matches_phrase("A quiet violet harbor, lantern appears", "violet harbor lantern"));
        assert!(transcript_matches_phrase("Any transcript", "  "));
    }

    #[test]
    fn cycling_presets_wraps_both_directions() {
        assert_eq!(cycle(&TRANSITIONS, "none", -1), "ink-bleed");
        assert_eq!(cycle(&TRANSITIONS, "ink-bleed", 1), "none");
        assert_eq!(cycle(&TRANSITIONS, "fade", 1), "dissolve");
    }
}

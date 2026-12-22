use crate::time::Time;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const FORMAT: &str = "plastic-project";
pub const VERSION: u32 = 1;

/// On-disk envelope of `<name>.plastic/project.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectFile {
    pub format: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_features: Vec<String>,
    pub project: Project,
}

impl ProjectFile {
    pub fn new(project: Project) -> Self {
        let required_features = crate::compat::required_features(&project);
        Self { format: FORMAT.into(), version: VERSION, required_features, project }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub canvas: Canvas,
    /// Keyed by media id.
    pub media: BTreeMap<String, Media>,
    /// Index 0 is the top layer.
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub id: String,
    pub at: Time,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub name: String,
    /// Absolute path, or relative to the project folder for media the project owns.
    pub path: PathBuf,
    #[serde(flatten)]
    pub kind: MediaKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum MediaKind {
    Video { width: u32, height: u32, duration: Time, has_audio: bool },
    Audio { duration: Time },
    Image { width: u32, height: u32 },
    /// A React/TSX motion graphic. `assets` maps a name the source reads to an image or video media.
    Code { source: String, width: u32, height: u32, #[serde(default)] assets: BTreeMap<String, AssetRef> },
}

/// A media entry a code graphic draws. Old project files hold the bare media id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "AssetRaw", into = "AssetRaw")]
pub struct AssetRef {
    media: String,
    offset: f64,
    looping: bool,
    /// Give the graphic the person cut out on transparency instead of the full frame.
    matte: bool,
}

#[derive(Serialize)]
#[serde(untagged)]
enum AssetRaw {
    Id(String),
    Full {
        media: String,
        #[serde(rename = "in", default)]
        offset: f64,
        #[serde(rename = "loop", default)]
        looping: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        matte: bool,
    },
}

impl<'de> Deserialize<'de> for AssetRaw {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            media: String,
            #[serde(rename = "in", default)]
            offset: f64,
            #[serde(rename = "loop", default)]
            looping: bool,
            #[serde(default)]
            matte: bool,
        }

        match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::String(media) => Ok(Self::Id(media)),
            value @ serde_json::Value::Object(_) => {
                let full: Full = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
                Ok(Self::Full { media: full.media, offset: full.offset, looping: full.looping, matte: full.matte })
            }
            _ => Err(serde::de::Error::custom("asset reference must be a media id or object")),
        }
    }
}

impl From<AssetRaw> for AssetRef {
    fn from(raw: AssetRaw) -> Self {
        match raw {
            AssetRaw::Id(media) => AssetRef { media, offset: 0.0, looping: false, matte: false },
            AssetRaw::Full { media, offset, looping, matte } => AssetRef { media, offset, looping, matte },
        }
    }
}

impl From<AssetRef> for AssetRaw {
    fn from(a: AssetRef) -> Self {
        if a.offset == 0.0 && !a.looping && !a.matte {
            AssetRaw::Id(a.media)
        } else {
            AssetRaw::Full { media: a.media, offset: a.offset, looping: a.looping, matte: a.matte }
        }
    }
}

impl AssetRef {
    pub fn new(media: impl Into<String>, offset: f64, looping: bool) -> Self {
        AssetRef { media: media.into(), offset, looping, matte: false }
    }

    pub fn with_matte(self, matte: bool) -> Self {
        AssetRef { matte, ..self }
    }

    pub fn with_media(self, media: impl Into<String>) -> Self {
        AssetRef { media: media.into(), ..self }
    }

    pub fn media(&self) -> &str {
        &self.media
    }

    /// Seconds into the media at graphic time 0 (video only).
    pub fn offset(&self) -> f64 {
        self.offset
    }

    pub fn looping(&self) -> bool {
        self.looping
    }

    pub fn matte(&self) -> bool {
        self.matte
    }
}

impl From<&str> for AssetRef {
    fn from(media: &str) -> Self {
        AssetRef::new(media, 0.0, false)
    }
}

impl From<String> for AssetRef {
    fn from(media: String) -> Self {
        AssetRef::new(media, 0.0, false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
    Caption,
    /// Colour adjustments and effects that grade the tracks beneath them.
    Adjustment,
    /// Timed layout and zoom controls for other tracks.
    Layout,
}

impl TrackKind {
    pub fn accepts(self, content: &Content) -> bool {
        let kind = content.track_kind();
        self == kind
            // the reference editor renders visual items placed directly on the layout lane.
            || (self == Self::Layout && matches!(kind, Self::Video | Self::Caption))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub kind: TrackKind,
    pub visible: bool,
    pub muted: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solo: bool,
    /// Unrecognized TSX track attributes, retained as inert metadata.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unsupported: BTreeMap<String, serde_json::Value>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub start: Time,
    pub end: Time,
    #[serde(flatten)]
    pub content: Content,
    /// Skipped for picture and sound.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Higher draws on top regardless of track (default 0).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub z_index: f64,
    /// Source attributes plastic does not render yet. Rendering refuses while any remain.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unsupported: BTreeMap<String, serde_json::Value>,
}

/// Timeline colour label, kept in `Item::unsupported`. `null` clears it.
pub const COLOR_LABEL_KEY: &str = "colorLabel";

impl Item {
    /// The label name, if one is set.
    pub fn color_label(&self) -> Option<&str> {
        self.unsupported.get(COLOR_LABEL_KEY).and_then(serde_json::Value::as_str)
    }

    /// Extra attributes that do not block rendering.
    pub fn inert_source_attribute(&self, key: &str) -> bool {
        if key == crate::audio_join::CUT_KEY {
            return true; // The audio plan owns this metadata.
        }
        if key == COLOR_LABEL_KEY {
            return true; // A timeline tag only; it never changes the render.
        }
        if matches!(key, "transitionIn" | "transitionOut") {
            return !matches!(&self.content, Content::Video { .. } | Content::Image { .. } | Content::Text { .. } | Content::Code { .. })
                || self.unsupported.get(key).and_then(serde_json::Value::as_object)
                    .is_some_and(|fields| !fields.contains_key("presetId") && !fields.contains_key("preset"));
        }
        // the reference editor's appearance pass only reads effects from adjustment
        // items in effect mode. The common TSX field is inert on other items.
        if key == "effects" && !matches!(&self.content, Content::Adjustment { .. }) {
            return true;
        }
        if key == "subjectOcclusion" && matches!(&self.content, Content::Image { .. }) {
            return true;
        }
        // Only items with a visual Look sample the common keyframe tracks.
        if key == "keyframeTracks" {
            return matches!(&self.content, Content::Audio { .. } | Content::Caption { .. }
                | Content::Shader(_) | Content::Adjustment { .. }
                | Content::LayoutSwitch { .. } | Content::LayoutZoom { .. });
        }
        if matches!(key, "blendMode" | "opacity" | "borderRadius" | "gaussianBlur" | "crop" | "transform")
            && matches!(&self.content, Content::Audio { .. } | Content::Shader(_)
                | Content::Adjustment { .. } | Content::LayoutSwitch { .. } | Content::LayoutZoom { .. })
        {
            return true;
        }
        if matches!(key, "borderRadius" | "gaussianBlur") && matches!(&self.content, Content::Caption { .. }) {
            return true;
        }
        if matches!(key, "in" | "out") {
            return !matches!(&self.content, Content::Video { .. } | Content::Audio { .. })
                && (key == "out" || !matches!(&self.content, Content::Code { .. }));
        }
        if key == "shaderComposition" {
            return matches!(&self.content, Content::Shader(shader) if !shader.source.is_empty())
                && self.unsupported.get(key).and_then(serde_json::Value::as_object)
                    .is_some_and(|fields| fields.keys().all(|k| matches!(k.as_str(), "template" | "defaults")));
        }
        if key == "codeComposition" {
            return matches!(&self.content, Content::Code { .. })
                && self.unsupported.get(key).and_then(serde_json::Value::as_object)
                    .is_some_and(|fields| fields.get("template").is_some_and(serde_json::Value::is_string)
                        && fields.keys().all(|k| matches!(k.as_str(), "template" | "props")));
        }
        if key == "captionComposition" {
            let Some(composition) = self.unsupported.get(key).and_then(serde_json::Value::as_object) else {
                return false;
            };
            return !matches!(&self.content, Content::Code { .. } | Content::Caption { .. } | Content::Text { .. })
                || matches!(composition.get("mode").and_then(serde_json::Value::as_str), None | Some("front"));
        }
        matches!(&self.content, Content::Adjustment { effects, .. } if effects.is_empty())
            && matches!((key, self.unsupported.get("adjustmentKind").and_then(serde_json::Value::as_str)),
                ("effects", None | Some("lut")) | ("adjustmentKind", Some("lut" | "effect")))
    }

    pub fn behind_subject(&self) -> bool {
        matches!(self.content, Content::Code { .. } | Content::Caption { .. } | Content::Text { .. })
            && self.unsupported.get("captionComposition").and_then(|c| c.get("mode")).and_then(|m| m.as_str()) == Some("behind-subject")
    }

    pub fn caption_fallback(&self) -> Option<CaptionFallback> {
        if !matches!(&self.content, Content::Code { .. } | Content::Caption { .. })
            || !self.behind_subject()
        {
            return None;
        }
        match self.unsupported["captionComposition"]["fallback"].as_str()? {
            "front" => Some(CaptionFallback::Front),
            "hide" => Some(CaptionFallback::Hide),
            _ => None,
        }
    }

    pub fn bound_matte(&self) -> Option<(&MatteBinding, &MatteRef)> {
        let Content::Video { look, .. } = &self.content else { return None };
        Some((look.matte_binding.as_ref()?, look.matte.as_ref()?))
    }
}

// ponytail: Copy Speed and Gain carry inline key arrays, so Video is ~2.6 KB; box the variant if item lists get large.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Content {
    Video {
        media: String,
        src_in: Time,
        audio: Option<Gain>,
        /// Sound from this media uses the picture's source clock, trim and speed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        audio_source: Option<String>,
        look: Look,
        #[serde(default, skip_serializing_if = "Speed::is_normal")]
        speed: Speed,
    },
    Image { media: String, look: Look },
    Code { media: String, src_in: Time, look: Look },
    Audio {
        media: String,
        src_in: Time,
        gain: Gain,
        #[serde(default, skip_serializing_if = "Speed::is_normal")]
        speed: Speed,
    },
    Caption { text: String, style: CaptionStyle, words: Vec<Word> },
    Text { text: String, style: TextStyle, look: Look },
    /// Grades the visual layers on tracks beneath it while active; with `effects`, also runs a full-frame effect pass.
    Adjustment { grade: Box<ColorWork>, #[serde(default, skip_serializing_if = "Vec::is_empty")] effects: Vec<serde_json::Value> },
    LayoutSwitch { preset: crate::layout::Preset, slots: Vec<crate::layout::Binding> },
    LayoutZoom { zoom: crate::layout::Zoom },
    /// A GLSL ES 3.00 fragment shader that redraws everything beneath it (the reference editor's shader item).
    Shader(Box<ShaderItem>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderRegion {
    #[default]
    All,
    Subject,
    Background,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShaderItem {
    pub source: String,
    #[serde(default)]
    pub params: BTreeMap<String, Vec<f32>>,
    #[serde(default = "one")]
    pub amount: f32,
    #[serde(default)]
    pub fade_in: f32,
    #[serde(default)]
    pub fade_out: f32,
    #[serde(default)]
    pub region: ShaderRegion,
    /// Keyframes of single-number params, in item time. They replace the value in `params`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub param_keys: BTreeMap<String, Vec<Keyframe>>,
    /// The item the program reads as `u_layer`. That item is not drawn itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
}

fn param_track(keys: &[Keyframe]) -> KeyframeTrack {
    KeyframeTrack { property: KeyProp::X, keyframes: keys.to_vec(), ease_in_out: false, repeat: None }
}

impl ShaderItem {
    /// The params as they are at item time `local`.
    pub fn params_at(&self, local: Time) -> BTreeMap<String, Vec<f32>> {
        let mut params = self.params.clone();
        for (name, keys) in &self.param_keys {
            if let Some(value) = crate::motion::keyframe_value(&param_track(keys), local) {
                params.insert(name.clone(), vec![value]);
            }
        }
        params
    }

    /// `layer` as a matte reference: the item is drawn off screen for this shader alone.
    pub fn layer_ref(&self) -> Option<crate::fx::TrackMatte> {
        Some(crate::fx::TrackMatte { item: self.layer.clone()?, mode: Default::default(), invert: false })
    }

    pub(crate) fn window(&mut self, from: Time, len: Time, first: bool, last: bool) {
        if !first { self.fade_in = 0.0; }
        if !last { self.fade_out = 0.0; }
        for keys in self.param_keys.values_mut() {
            let mut track = param_track(keys);
            track.window(from, len);
            *keys = track.keyframes;
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderFormat {
    #[default]
    Number,
    Percent,
    Seconds,
    Color,
    Point,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShaderControl {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ShaderFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toggle: Option<bool>,
}

impl ShaderItem {
    // The GLSL comment keeps the JSON item schema and Rust struct literals
    // compatible. Appending it preserves diagnostic lines in authored GLSL.
    const CONTROLS: &'static str = "\n// @plastic-shader-controls ";

    pub fn source_and_controls(&self) -> (&str, BTreeMap<String, ShaderControl>) {
        Self::split_source(&self.source)
    }

    pub(crate) fn split_source(glsl: &str) -> (&str, BTreeMap<String, ShaderControl>) {
        let mut glsl = glsl;
        let mut controls = BTreeMap::new();
        while let Some((source, suffix)) = glsl.rsplit_once(Self::CONTROLS) {
            let suffix = suffix.trim_end_matches(['\r', '\n']);
            if suffix.contains(['\r', '\n']) {
                break;
            }
            let Ok(fields) = serde_json::from_str::<BTreeMap<_, _>>(suffix) else { break };
            for (name, control) in fields {
                controls.entry(name).or_insert(control);
            }
            glsl = source;
        }
        (glsl, controls)
    }

    pub fn with_controls(mut self, controls: BTreeMap<String, ShaderControl>) -> Self {
        self.source = self.source_and_controls().0.to_owned();
        if !controls.is_empty() {
            self.source.push_str(Self::CONTROLS);
            // A label must neither close a GLSL block comment nor look like
            // a matte uniform to the renderer's source token scan.
            let json = serde_json::to_string(&controls).expect("serializable shader controls");
            self.source.push_str(&json.replace('/', "\\u002f").replace('_', "\\u005f"));
        }
        self
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// Playback rate and direction of a media item.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Speed {
    /// 1 is realtime.
    pub rate: f32,
    #[serde(default)]
    pub reverse: bool,
    /// Stored source trim end. Older projects infer it from duration times rate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_end: Option<Time>,
    /// Rate keys in local time. With a ramp, `rate` holds the mean and `source_end` is always stored.
    // ponytail: 16 speed keys; raise the cap when a retime needs more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp: Option<crate::fx::Keys<16>>,
    #[serde(default, skip_serializing_if = "crate::fx::Interpolation::is_nearest")]
    pub interpolation: crate::fx::Interpolation,
}

impl Default for Speed {
    fn default() -> Speed {
        Speed { rate: 1.0, reverse: false, source_end: None, ramp: None, interpolation: crate::fx::Interpolation::Nearest }
    }
}

impl Speed {
    pub fn is_normal(&self) -> bool {
        *self == Speed::default()
    }
}

/// Stored and written in TSX as a name (`back-out`) or `cubic-bezier(x1,y1,x2,y2)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EqualPower,
    #[default]
    EaseInOut,
    /// Stay on the first value until the next key.
    Hold,
    ExpoIn,
    ExpoOut,
    ExpoInOut,
    BackIn,
    BackOut,
    ElasticOut,
    BounceOut,
    /// CSS control points in thousandths, so the type stays `Eq`.
    CubicBezier([i16; 4]),
}

impl Easing {
    pub const NAMED: [(&'static str, Easing); 13] = [
        ("linear", Easing::Linear),
        ("ease-in", Easing::EaseIn),
        ("ease-out", Easing::EaseOut),
        ("ease-in-out", Easing::EaseInOut),
        ("hold", Easing::Hold),
        ("expo-in", Easing::ExpoIn),
        ("expo-out", Easing::ExpoOut),
        ("expo-in-out", Easing::ExpoInOut),
        ("back-in", Easing::BackIn),
        ("back-out", Easing::BackOut),
        ("elastic-out", Easing::ElasticOut),
        ("bounce-out", Easing::BounceOut),
        ("equal-power", Easing::EqualPower),
    ];
}

impl std::str::FromStr for Easing {
    type Err = String;

    fn from_str(text: &str) -> Result<Easing, String> {
        if let Some((_, easing)) = Easing::NAMED.iter().find(|(name, _)| *name == text) {
            return Ok(*easing);
        }
        let points = text.strip_prefix("cubic-bezier(").and_then(|rest| rest.strip_suffix(')'))
            .map(|list| list.split(',').map(|n| n.trim().parse::<f32>()).collect::<Result<Vec<_>, _>>());
        if let Some(Ok(points)) = points
            && let [x1, y1, x2, y2] = points[..]
            && (0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2)
            && (-10.0..=10.0).contains(&y1) && (-10.0..=10.0).contains(&y2)
        {
            return Ok(Easing::CubicBezier([x1, y1, x2, y2].map(|v| (v * 1000.0).round() as i16)));
        }
        let names = Easing::NAMED.map(|(name, _)| name).join(", ");
        Err(format!("unknown easing {text:?}; use one of {names}, or cubic-bezier(x1,y1,x2,y2) with x from 0 to 1 and y from -10 to 10"))
    }
}

impl TryFrom<String> for Easing {
    type Error = String;

    fn try_from(text: String) -> Result<Easing, String> {
        text.parse()
    }
}

impl From<Easing> for String {
    fn from(easing: Easing) -> String {
        if let Easing::CubicBezier(points) = easing {
            let [x1, y1, x2, y2] = points.map(|v| f32::from(v) / 1000.0);
            return format!("cubic-bezier({x1},{y1},{x2},{y2})");
        }
        Easing::NAMED.iter().find(|(_, e)| *e == easing).map_or("linear", |(name, _)| name).into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyProp {
    X,
    Y,
    Scale,
    Rotation,
    Opacity,
    GaussianBlur,
    BorderRadius,
    MaskX,
    MaskY,
    MaskFeather,
    DirectionalBlur,
    Sharpen,
    GlowIntensity,
    ShadowOpacity,
    /// A `cornerPin` corner coordinate: top-left, top-right, bottom-right, bottom-left; x then y.
    CornerTlX,
    CornerTlY,
    CornerTrX,
    CornerTrY,
    CornerBrX,
    CornerBrY,
    CornerBlX,
    CornerBlY,
    /// Width and height factors on top of `Scale`.
    ScaleX,
    ScaleY,
    /// Percent of the picture cut from each edge.
    CropLeft,
    CropTop,
    CropRight,
    CropBottom,
    MaskW,
    MaskH,
    MaskExpand,
    TiltX,
    TiltY,
}

impl KeyProp {
    /// The `cornerPin` corner index and axis a corner property drives.
    pub fn corner(self) -> Option<(usize, usize)> {
        Some(match self {
            KeyProp::CornerTlX => (0, 0),
            KeyProp::CornerTlY => (0, 1),
            KeyProp::CornerTrX => (1, 0),
            KeyProp::CornerTrY => (1, 1),
            KeyProp::CornerBrX => (2, 0),
            KeyProp::CornerBrY => (2, 1),
            KeyProp::CornerBlX => (3, 0),
            KeyProp::CornerBlY => (3, 1),
            _ => return None,
        })
    }

    pub const CORNERS: [KeyProp; 8] = [
        KeyProp::CornerTlX, KeyProp::CornerTlY, KeyProp::CornerTrX, KeyProp::CornerTrY,
        KeyProp::CornerBrX, KeyProp::CornerBrY, KeyProp::CornerBlX, KeyProp::CornerBlY,
    ];
}

/// `time` is seconds from the item start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keyframe {
    pub time: Time,
    pub value: f32,
    /// Curve from this key to the next one. `None` follows the track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<Easing>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyframeTrack {
    pub property: KeyProp,
    pub keyframes: Vec<Keyframe>,
    /// Linear unless ease-in-out (the reference editor keyframes know only those two).
    #[serde(default)]
    pub ease_in_out: bool,
    /// Plays the keys again after the last one, until the item ends.
    #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Repeat {
    /// From the first key again.
    Repeat,
    /// Backwards, then forwards.
    PingPong,
}

impl KeyframeTrack {
    /// The curve that leaves `key`.
    pub fn ease_from(&self, key: &Keyframe) -> Easing {
        key.ease.unwrap_or(if self.ease_in_out { Easing::EaseInOut } else { Easing::Linear })
    }

    /// The track as local `[from, from + len)` plays it, with `from` moved to 0. A linear cut gets a
    /// key at the edge. A curve cut in the middle keeps its outer key, outside the item, so the
    /// remaining motion is exactly the original.
    pub fn window(&mut self, from: Time, len: Time) {
        let to = from + len;
        self.keyframes.sort_by_key(|key| key.time);
        if self.repeat.is_some() {
            for key in &mut self.keyframes {
                key.time = key.time - from;
            }
            return;
        }
        for at in [from, to] {
            let next = self.keyframes.partition_point(|key| key.time < at);
            if next > 0
                && self.keyframes.get(next).is_some_and(|key| key.time > at)
                && self.ease_from(&self.keyframes[next - 1]) == Easing::Linear
                && let Some(value) = crate::motion::keyframe_value(self, at)
            {
                let ease = self.keyframes[next - 1].ease;
                self.keyframes.insert(next, Keyframe { time: at, value, ease });
            }
        }
        let first = self.keyframes.partition_point(|key| key.time <= from).saturating_sub(1);
        let last = self.keyframes.partition_point(|key| key.time < to);
        self.keyframes.truncate(last + 1);
        self.keyframes.drain(..first);
        for key in &mut self.keyframes {
            key.time = key.time - from;
        }
    }
}

/// A transition preset at an item's start (`in`) or end (`out`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    /// the reference editor presetId: fade, dissolve, fly, push(-dir), wipe(-dir), zoom, cross-zoom, ...
    pub preset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing: Option<Easing>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    Add,
    Subtract,
    Difference,
    Exclusion,
    SoftLight,
    HardLight,
    LinearLight,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl BlendMode {
    /// Every mode with its label, in menu order.
    pub const ALL: [(BlendMode, &'static str); 19] = [
        (BlendMode::Normal, "Normal"),
        (BlendMode::Multiply, "Multiply"),
        (BlendMode::Screen, "Screen"),
        (BlendMode::Overlay, "Overlay"),
        (BlendMode::Darken, "Darken"),
        (BlendMode::Lighten, "Lighten"),
        (BlendMode::ColorDodge, "Color Dodge"),
        (BlendMode::ColorBurn, "Color Burn"),
        (BlendMode::Add, "Add"),
        (BlendMode::Subtract, "Subtract"),
        (BlendMode::Difference, "Difference"),
        (BlendMode::Exclusion, "Exclusion"),
        (BlendMode::SoftLight, "Soft Light"),
        (BlendMode::HardLight, "Hard Light"),
        (BlendMode::LinearLight, "Linear Light"),
        (BlendMode::Hue, "Hue"),
        (BlendMode::Saturation, "Saturation"),
        (BlendMode::Color, "Color"),
        (BlendMode::Luminosity, "Luminosity"),
    ];
}

/// Every colour operation on a layer or adjustment, applied in the reference editor's order:
/// sliders (per pixel), then input LUT, wheels, curves + saturation, look LUT, then an adjustment preset.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct ColorWork {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sliders: Option<crate::color::Sliders>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheels: Option<Grade>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curves: Option<crate::color::Curves>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lut: Option<crate::color::Lut>,
    /// Adjustment-only LUT preset by name, with its intensity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<(String, f32)>,
}

impl ColorWork {
    pub fn is_empty(&self) -> bool {
        self == &ColorWork::default()
    }

    pub fn qualifies_adjustment(&self) -> bool {
        self.preset.as_ref().is_some_and(|(name, _)| crate::color::is_known_preset(name))
            || self.sliders.as_ref().is_some_and(|s| s != &crate::color::Sliders::default())
            || self.wheels.as_ref().is_some_and(|g| g.saturation != 1.0
                || [&g.offset, &g.lift, &g.gamma, &g.gain].iter().any(|c| !c.is_neutral()))
            || self.curves.as_ref().is_some_and(|c| c != &crate::color::Curves::default())
            || self.lut.as_ref().is_some_and(|l| l.intensity > 0.0)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextDecoration {
    #[default]
    None,
    Underline,
    LineThrough,
}

impl TextDecoration {
    fn is_none(&self) -> bool {
        *self == Self::None
    }
}

/// the reference editor text item style; sizes are design pixels (1080-high canvas) unless noted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct TextStyle {
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    #[serde(skip_serializing_if = "TextDecoration::is_none")]
    pub decoration: TextDecoration,
    pub color: String,
    pub align: TextAlign,
    pub line_height: f32,
    pub letter_spacing: f32,
    /// Output pixels (the reference editor does not scale these).
    pub stroke_width: f32,
    pub stroke_color: Option<String>,
    pub shadow_color: Option<String>,
    pub shadow_blur: f32,
    pub shadow_x: f32,
    pub shadow_y: f32,
    pub background_color: Option<String>,
    pub background_opacity: f32,
    pub background_padding: Option<f32>,
    pub paragraph_width: Option<f32>,
    pub border_color: Option<String>,
    pub border_width: f32,
    /// Entrance animation preset (fade, rise, pop, typewriter, ...), with its timing options.
    pub animation: Option<TextAnimation>,
    /// Exit preset evaluated backwards from the end, independently of the entrance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation_out: Option<Box<TextAnimation>>,
    /// the reference editor keeps this on plain text but only composites captions and code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_caption_composition: Option<Box<serde_json::Value>>,
}

impl Default for TextStyle {
    fn default() -> TextStyle {
        TextStyle {
            font_family: "Inter".into(),
            font_size: 32.0,
            font_weight: 400,
            italic: false,
            decoration: TextDecoration::None,
            color: "#ffffff".into(),
            align: TextAlign::Center,
            line_height: 1.2,
            letter_spacing: 0.0,
            stroke_width: 0.0,
            stroke_color: None,
            shadow_color: None,
            shadow_blur: 0.0,
            shadow_x: 0.0,
            shadow_y: 0.0,
            background_color: None,
            background_opacity: 1.0,
            background_padding: None,
            paragraph_width: None,
            border_color: None,
            border_width: 0.0,
            animation: None,
            animation_out: None,
            source_caption_composition: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextAnimation {
    pub preset: String,
    #[serde(default)]
    pub time: f32,
    #[serde(default)]
    pub delay: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f32>,
    #[serde(flatten)]
    pub extras: BTreeMap<String, serde_json::Value>,
}

impl Content {
    pub fn track_kind(&self) -> TrackKind {
        match self {
            Content::Video { .. } | Content::Image { .. } | Content::Code { .. } | Content::Text { .. } | Content::Shader(_) => TrackKind::Video,
            Content::Audio { .. } => TrackKind::Audio,
            Content::Caption { .. } => TrackKind::Caption,
            Content::Adjustment { .. } => TrackKind::Adjustment,
            Content::LayoutSwitch { .. } | Content::LayoutZoom { .. } => TrackKind::Layout,
        }
    }

    pub fn media(&self) -> Option<&str> {
        match self {
            Content::Video { media, .. }
            | Content::Image { media, .. }
            | Content::Code { media, .. }
            | Content::Audio { media, .. } => Some(media),
            _ => None,
        }
    }

    pub fn audio_source_override(&self) -> Option<&str> {
        match self {
            Content::Video { audio_source, .. } => audio_source.as_deref(),
            _ => None,
        }
    }

    pub fn media_sources(&self) -> impl Iterator<Item = &str> {
        self.media().into_iter().chain(self.audio_source_override())
    }

    /// Effective sound source and its source clock, before track, gain or direction filtering.
    pub fn sound(&self) -> Option<(&str, Time, Gain, Speed)> {
        match self {
            Content::Audio { media, src_in, gain, speed } => Some((media, *src_in, *gain, *speed)),
            Content::Video { media, src_in, audio: Some(gain), audio_source, speed, .. } => {
                Some((audio_source.as_deref().unwrap_or(media), *src_in, *gain, *speed))
            }
            _ => None,
        }
    }
}

/// Audio level of an item. `volume` is a percent, 0..=200, 100 = unity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gain {
    pub volume: u16,
    /// Mute without discarding the authored volume or fades.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_in: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_out: Option<Time>,
    #[serde(default, skip_serializing_if = "is_default_easing")]
    pub fade_in_easing: Easing,
    #[serde(default, skip_serializing_if = "is_default_easing")]
    pub fade_out_easing: Easing,
    #[serde(default, skip_serializing_if = "crate::fx::AudioFx::is_none")]
    pub fx: crate::fx::AudioFx,
}

fn is_default_easing(e: &Easing) -> bool {
    *e == Easing::EaseInOut
}

impl Gain {
    pub const UNITY: Gain = Gain { volume: 100, muted: None, fade_in: None, fade_out: None, fade_in_easing: Easing::EaseInOut, fade_out_easing: Easing::EaseInOut, fx: crate::fx::AudioFx::NONE };

    /// Volume keys, when present, replace `volume`.
    pub fn is_silent(self) -> bool {
        self.muted == Some(true) || match self.fx.volume_keyframes.filter(|keys| !keys.is_empty()) {
            Some(keys) => keys.as_slice().iter().all(|key| key.value == 0.0),
            None => self.volume == 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub transform: Transform,
    /// Video-only temporal stabilization settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stabilize: Option<crate::stabilize::Stabilize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<TransformAnchor>,
    /// the reference editor's auto-reframe setting. The generated framing lives in transform and keyframes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_reframe: Option<bool>,
    #[serde(default)]
    pub crop: Crop,
    #[serde(default)]
    pub radius_px: f32,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<Grade>,
    /// Sliders, curves and LUTs beyond the wheels in `grade`.
    #[serde(default, skip_serializing_if = "ColorWork::is_empty")]
    pub color: ColorWork,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyframes: Vec<KeyframeTrack>,
    /// Gaussian blur radius in output pixels (0..50).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub blur: f32,
    #[serde(default, skip_serializing_if = "is_normal_blend")]
    pub blend: BlendMode,
    /// HDR exports only: this item's reference white in nits instead of 203. SDR ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nits: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_in: Option<Transition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_out: Option<Transition>,
    /// Keep only the person (or, inverted, the background) using a matte made by `plastic cutout`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<MatteRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte_binding: Option<MatteBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mattes: Option<Box<SourceMattes>>,
    #[serde(default, skip_serializing_if = "crate::fx::ClipFx::is_empty")]
    pub fx: crate::fx::ClipFx,
    /// Native clip attributes not yet understood by this version of Plastic.
    #[serde(default, flatten)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

/// Authored TSX attributes. The renderer resolves saved masks or generates local masks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceMattes {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_removal: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_occlusion: Option<serde_json::Value>,
}

/// A person matte: a lossless video whose luma is alpha. Matte time 0 is source time `first`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatteRef {
    pub media: String,
    pub first: Time,
    #[serde(default)]
    pub invert: bool,
}

/// A prepared matte covers `[from, to)` in the bound clip's source clock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatteBinding {
    pub clip: String,
    pub from: Time,
    pub to: Time,
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

fn is_normal_blend(b: &BlendMode) -> bool {
    *b == BlendMode::Normal
}

fn one() -> f32 {
    1.0
}

impl Default for Look {
    fn default() -> Look {
        Look {
            transform: Transform::default(),
            stabilize: None,
            anchor: None,
            auto_reframe: None,
            crop: Crop::default(),
            radius_px: 0.0,
            opacity: 1.0,
            grade: None,
            color: ColorWork::default(),
            keyframes: Vec::new(),
            blur: 0.0,
            blend: BlendMode::Normal,
            nits: None,
            transition_in: None,
            transition_out: None,
            matte: None,
            matte_binding: None,
            source_mattes: None,
            fx: crate::fx::ClipFx::default(),
            extensions: BTreeMap::new(),
        }
    }
}

/// Pivot relative to the centre of the uncropped source, in source-width and
/// source-height fractions, y down. The corners are at ±0.5.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct TransformAnchor {
    pub x: f32,
    pub y: f32,
}

/// Pixels from the frame centre in the 1920x1080 design space, y down. Degrees clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub rotation: f32,
    #[serde(default)]
    pub flip_x: bool,
}

impl Default for Transform {
    fn default() -> Transform {
        Transform { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, flip_x: false }
    }
}

/// Percent of each source edge removed, 0..100.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    /// the reference editor's shared wheel component, added to each RGB channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
}

impl Rgb {
    pub fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, y: None }
    }

    pub fn channels(self) -> [f32; 3] {
        self.y.map_or([self.r, self.g, self.b], |y| [y + self.r, y + self.g, y + self.b])
    }

    pub fn is_neutral(self) -> bool {
        self.channels().into_iter().all(|channel| channel == 0.0)
    }
}

/// Editable color wheels. Older imports can store the effective RGB values.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grade {
    pub offset: Rgb,
    pub lift: Rgb,
    pub gamma: Rgb,
    pub gain: Rgb,
    pub saturation: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionPosition {
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionFallback {
    Front,
    Hide,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptionStyle {
    pub preset: String,
    pub position: Option<CaptionPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform: Option<Transform>,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<CaptionSegment>,
    /// `#RRGGBB`. Only used when `words` is non-empty.
    pub highlight: String,
    /// Per-item changes to the preset and caption source metadata.
    #[serde(default, skip_serializing_if = "CaptionOverrides::is_empty")]
    pub overrides: CaptionOverrides,
}

/// Caption segment and word times relative to the containing item's start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptionSegment {
    pub text: String,
    pub start: Time,
    pub end: Time,
    pub words: Vec<Word>,
}

impl CaptionStyle {
    pub fn clip_segments(&mut self, shift: Time, len: Time) {
        let overlaps = |segment: &CaptionSegment| segment.start < shift + len && segment.end > shift;
        if let Some(ids) = self.overrides.source_segment_ids.take() {
            let kept: Vec<_> = self.segments.iter().enumerate()
                .filter(|(_, segment)| overlaps(segment))
                .map(|(index, _)| ids.get(index).cloned().flatten())
                .collect();
            self.overrides.source_segment_ids = kept.iter().any(Option::is_some).then_some(kept);
        }
        self.segments = self.segments.iter().filter(|segment| overlaps(segment)).map(|segment| {
            let words: Vec<_> = segment.words.iter().filter(|w| w.start < shift + len && w.end > shift).map(|w| Word {
                text: w.text.clone(), start: (w.start - shift).max(Time::ZERO).min(len), end: (w.end - shift).max(Time::ZERO).min(len),
            }).collect();
            CaptionSegment {
                text: if words.is_empty() { segment.text.clone() } else { words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") },
                start: (segment.start - shift).max(Time::ZERO).min(len),
                end: (segment.end - shift).max(Time::ZERO).min(len), words,
            }
        }).collect();
    }
}

/// Optional caption style overrides; None keeps the preset's value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct CaptionOverrides {
    /// Authored TSX IDs in segment order. IDs do not select the painted segment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_segment_ids: Option<Vec<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blend: Option<BlendMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    /// Design pixels (1080-high canvas).
    pub font_size: Option<f32>,
    pub font_family: Option<String>,
    pub font_weight: Option<u16>,
    pub italic: Option<bool>,
    /// `#RRGGBB`.
    pub text_color: Option<String>,
    pub text_decoration: Option<String>,
    pub background_color: Option<String>,
    pub background_opacity: Option<f32>,
    pub shadow_color: Option<String>,
    pub shadow_blur: Option<f32>,
    pub shadow_x: Option<f32>,
    pub shadow_y: Option<f32>,
    pub line_height: Option<f32>,
    /// Design pixels from the edge for top and bottom positions.
    pub offset_y: Option<f32>,
}

impl CaptionOverrides {
    pub fn is_empty(&self) -> bool {
        self == &CaptionOverrides::default()
    }
}

/// A word with times relative to the item start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub text: String,
    pub start: Time,
    pub end: Time,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub source: PathBuf,
    /// sha256 hex of every file read during import, for the unchanged-originals check.
    pub hashes: BTreeMap<PathBuf, String>,
}

impl Project {
    pub fn duration(&self) -> Time {
        self.tracks.iter().flat_map(|t| &t.items).filter(|i| i.bound_matte().is_none()).map(|i| i.end).max().unwrap_or(Time::ZERO)
    }

    pub fn item_count(&self) -> usize {
        self.tracks.iter().map(|t| t.items.len()).sum()
    }

    pub fn unsupported_count(&self) -> usize {
        self.tracks.iter().flat_map(|t| &t.items)
            .filter(|i| i.unsupported.keys().any(|k| !i.inert_source_attribute(k))).count()
    }

    /// Every broken invariant, one line each.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut marker_ids = std::collections::HashSet::new();
        for marker in &self.markers {
            if marker.id.is_empty() || !marker_ids.insert(&marker.id) || marker.at < Time::ZERO {
                out.push(format!("marker {}: needs a unique id and nonnegative time", marker.id));
            }
        }
        if self.canvas.width == 0 || self.canvas.height == 0 {
            out.push("canvas: dimensions must be positive".into());
        }
        for (name, rate) in [("fps", self.canvas.fps), ("sample rate", self.canvas.sample_rate)] {
            if rate == 0 || crate::time::FLICKS_PER_SEC % i64::from(rate) != 0 {
                out.push(format!("canvas: {name} must be positive and divide flicks per second"));
            }
        }
        let mut track_ids = std::collections::HashSet::new();
        let mut item_ids = std::collections::HashSet::new();
        for t in &self.tracks {
            if t.id.is_empty() || !track_ids.insert(&t.id) {
                out.push(format!("track {}: needs a unique id", t.id));
            }
            for i in &t.items {
                if i.id.is_empty() || !item_ids.insert(&i.id) {
                    out.push(format!("item {}: needs a unique id", i.id));
                }
                if i.end <= i.start || i.start < Time::ZERO {
                    out.push(format!("item {}: bad span", i.id));
                }
                if let Content::Caption { words, style, .. } = &i.content {
                    if words.iter().any(|word| i.start.0.checked_add(word.end.0).is_none()) {
                        out.push(format!("item {}: caption word time overflows", i.id));
                    }
                    for segment in &style.segments {
                        if i.start.0.checked_add(segment.start.0).is_none()
                            || i.start.0.checked_add(segment.end.0).is_none()
                            || segment.words.iter().any(|word| i.start.0.checked_add(word.end.0).is_none())
                        {
                            out.push(format!("item {}: caption segment time overflows", i.id));
                        }
                    }
                }
                if !t.kind.accepts(&i.content) {
                    out.push(format!("item {}: wrong kind for track {}", i.id, t.name));
                }
                let look = match &i.content {
                    Content::Video { look, .. }
                    | Content::Image { look, .. }
                    | Content::Code { look, .. }
                    | Content::Text { look, .. } => Some(look),
                    _ => None,
                };
                if let Some(stabilize) = look.and_then(|look| look.stabilize.as_ref()) {
                    if !matches!(&i.content, Content::Video { .. }) {
                        out.push(format!("item {}: stabilization is only supported for video", i.id));
                    }
                    if let Err(error) = stabilize.validate() {
                        out.push(format!("item {}: {error}", i.id));
                    }
                }
                if let Some(nits) = look.and_then(|look| look.nits)
                    && !(nits.is_finite() && nits > 0.0)
                {
                    out.push(format!("item {}: nits must be a finite number above 0, got {nits}", i.id));
                }
                out.extend(crate::fx::problems(i));
                if let Content::LayoutZoom { zoom } = i.content
                    && let Err(error) = zoom.validate()
                {
                    out.push(format!("item {}: {error}", i.id));
                }
                if let Some(id) = i.content.media() {
                    match self.media.get(id) {
                        None => out.push(format!("item {}: unknown media {id}", i.id)),
                        Some(m) => {
                            let matches = matches!((&i.content, &m.kind),
                                (Content::Video { .. }, MediaKind::Video { .. })
                                | (Content::Audio { .. }, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. })
                                | (Content::Image { .. }, MediaKind::Image { .. })
                                | (Content::Code { .. }, MediaKind::Code { .. }));
                            if !matches {
                                out.push(format!("item {}: wrong media kind for {id}", i.id));
                            }
                        }
                    }
                }
                if let Some(id) = i.content.audio_source_override()
                    && !matches!(self.media.get(id).map(|m| &m.kind), Some(MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }))
                {
                    out.push(format!("item {}: audio source {id} is not media with sound in this project", i.id));
                }
                if let Content::Video { look: Look { matte: Some(m), .. }, .. } = &i.content
                    && !matches!(self.media.get(&m.media).map(|x| &x.kind), Some(MediaKind::Video { .. }))
                {
                    out.push(format!("item {}: matte {} is not a video in this project", i.id, m.media));
                }
                if matches!(&i.content,
                    Content::Video { src_in, .. } | Content::Code { src_in, .. } | Content::Audio { src_in, .. }
                    if *src_in < Time::ZERO)
                {
                    out.push(format!("item {}: negative source start", i.id));
                }
                // The frame and audio plans compute src_in + elapsed * rate; it must stay in range.
                let source = match &i.content {
                    Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. } => Some((*src_in, if speed.rate.is_finite() && speed.rate > 0.0 { f64::from(speed.rate) } else { 1.0 })),
                    Content::Code { src_in, .. } => Some((*src_in, 1.0)),
                    _ => None,
                };
                if let Some((src_in, rate)) = source
                    && (src_in.0 as f64 + (i.end.0 as f64 - i.start.0 as f64).abs() * rate) >= i64::MAX as f64
                {
                    out.push(format!("item {}: source time out of range", i.id));
                }
            }
        }
        for (id, media) in &self.media {
            if let MediaKind::Code { assets, .. } = &media.kind {
                for (name, asset) in assets {
                    match self.media.get(asset.media()).map(|media| &media.kind) {
                        None => out.push(format!("media {id}: code asset {name} references missing media {}", asset.media())),
                        Some(MediaKind::Image { .. } | MediaKind::Video { .. }) => {}
                        Some(_) => out.push(format!("media {id}: code asset {name} is not an image or video")),
                    }
                }
            }
        }
        out
    }

    pub fn load(dir: &Path) -> Result<Project> {
        Self::load_revision(dir).map(|(project, _)| project)
    }

    /// The project and the revision (`merge::revision`) of the same bytes, for a later guarded save.
    pub fn load_revision(dir: &Path) -> Result<(Project, String)> {
        let path = dir.join("project.json");
        let bytes = crate::history::read_project_snapshot(dir)?;
        let project = Self::from_bytes(&bytes).with_context(|| path.display().to_string())?;
        Ok((project, crate::merge::revision(&bytes)))
    }

    /// Parses and validates the contents of a project.json (or a history revision of one).
    pub fn from_bytes(bytes: &[u8]) -> Result<Project> {
        let project = Self::parse_enveloped(bytes)?;
        let problems = project.problems();
        if !problems.is_empty() {
            bail!("invalid project:\n{}", problems.join("\n"));
        }
        Ok(project)
    }

    /// Parses a checked project envelope but leaves semantic problems for
    /// callers that present them as editable-source diagnostics.
    pub fn parse_enveloped(bytes: &[u8]) -> Result<Project> {
        crate::compat::check_envelope(bytes)?;
        let file: ProjectFile = match serde_json::from_slice(bytes).map_err(crate::compat::classify_decode_error) {
            Ok(file) => file,
            Err(error) if error.is::<crate::compat::IncompatibleProject>() => return Err(error),
            Err(error) => return Err(error).context("parse project"),
        };
        if file.format != FORMAT || file.version != VERSION {
            bail!("not a {FORMAT} v{VERSION} file");
        }
        Ok(file.project)
    }

    /// Parses a bare project JSON object and checks compatibility, leaving
    /// semantic problems available to callers that present diagnostics.
    pub fn parse_bare(bytes: &[u8]) -> Result<Project> {
        let project: Project = match serde_json::from_slice(bytes).map_err(crate::compat::classify_decode_error) {
            Ok(project) => project,
            Err(error) if error.is::<crate::compat::IncompatibleProject>() => return Err(error),
            Err(error) => return Err(error).context("parse bare project"),
        };
        Ok(project)
    }

    /// Writes `<dir>/project.json` atomically, under the project's writer lock.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let _lock = crate::history::lock_writer(dir)?;
        crate::history::recover_project_locked(dir)?;
        self.save_locked(dir)
    }

    /// Creates a new project without replacing a project another process may have created meanwhile.
    pub fn save_new(&self, dir: &Path) -> Result<()> {
        let _lock = crate::history::lock_writer(dir)?;
        crate::history::recover_project_locked(dir)?;
        let path = dir.join("project.json");
        match std::fs::symlink_metadata(&path) {
            Ok(_) => bail!("{} already exists", dir.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("check {}", path.display())),
        }
        self.save_locked(dir)
    }

    /// `save` for a caller that already holds `history::lock_project`.
    pub(crate) fn save_locked(&self, dir: &Path) -> Result<()> {
        crate::history::save_project_locked(self, dir)
    }

    /// Absolute path of a media file.
    pub fn media_path(&self, dir: &Path, id: &str) -> Option<PathBuf> {
        self.media.get(id).map(|m| if m.path.is_absolute() { m.path.clone() } else { dir.join(&m.path) })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn asset_ref_reads_both_forms_and_keeps_old_form_byte_identical() {
        use super::AssetRef;
        let plain: AssetRef = serde_json::from_str(r#""m1""#).unwrap();
        assert_eq!(plain, AssetRef::new("m1", 0.0, false));
        assert_eq!(serde_json::to_string(&plain).unwrap(), r#""m1""#);
        let full: AssetRef = serde_json::from_str(r#"{"media":"m2","in":1.5,"loop":true}"#).unwrap();
        assert_eq!((full.media(), full.offset(), full.looping()), ("m2", 1.5, true));
        assert_eq!(serde_json::to_string(&full).unwrap(), r#"{"media":"m2","in":1.5,"loop":true}"#);
        let defaults: AssetRef = serde_json::from_str(r#"{"media":"m3"}"#).unwrap();
        assert_eq!(serde_json::to_string(&defaults).unwrap(), r#""m3""#);
    }
    use super::*;

    #[test]
    fn project_file_before_audio_overrides_keeps_its_native_video_sound() {
        let p = Project::from_bytes(br#"{
          "format":"plastic-project","version":1,"project":{
            "id":"old","name":"Before audio overrides",
            "canvas":{"width":96,"height":64,"fps":30,"sample_rate":48000},
            "media":{"camera":{"name":"camera.mov","path":"camera.mov","type":"video","width":96,"height":64,"duration":"8s","has_audio":true}},
            "tracks":[{"id":"v","name":"Video","kind":"video","visible":true,"muted":false,"items":[{
              "id":"clip","name":"Camera","start":"2s","end":"5s","type":"video","media":"camera",
              "src_in":"1s","audio":{"volume":75},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0}}
            }]}]
          }
        }"#).unwrap();
        let s = &crate::plan::audio_segments(&p)[0];
        assert_eq!(s.media, "camera");
        assert_eq!((s.dst_start, s.dst_end, s.src_start, s.gain), (96_000, 240_000, 48_000, 0.75));
        let saved = serde_json::to_value(&p.tracks[0].items[0]).unwrap();
        assert!(!saved.as_object().unwrap().contains_key("audio_source"));
    }

    #[test]
    fn code_media_assets_must_reference_images_or_video() {
        let code = || super::Media {
            name: "Graphic".into(),
            path: "graphic.tsx".into(),
            kind: super::MediaKind::Code {
                source: String::new(),
                width: 10,
                height: 10,
                assets: std::collections::BTreeMap::from([(
                    "asset".into(),
                    super::AssetRef::new("still", 0.0, false),
                )]),
            },
        };
        let mut project = super::Project {
            id: "p".into(),
            name: "P".into(),
            canvas: super::Canvas {
                width: 10,
                height: 10,
                fps: 30,
                sample_rate: 48_000,
            },
            media: std::collections::BTreeMap::from([
                ("graphic".into(), code()),
                (
                    "still".into(),
                    super::Media {
                        name: "Still".into(),
                        path: "still.png".into(),
                        kind: super::MediaKind::Image {
                            width: 10,
                            height: 10,
                        },
                    },
                ),
            ]),
            tracks: Vec::new(),
            provenance: None,
            markers: Vec::new(),
        };
        assert!(project.problems().is_empty());
        project.media.remove("still");
        assert!(
            project
                .problems()
                .iter()
                .any(|problem| problem.contains("code asset asset references missing media still"))
        );
        project.media.insert(
            "still".into(),
            super::Media {
                name: "Still".into(),
                path: "still.wav".into(),
                kind: super::MediaKind::Audio {
                    duration: super::Time::from_millis(10),
                },
            },
        );
        assert!(
            project
                .problems()
                .iter()
                .any(|problem| problem.contains("code asset asset is not an image or video"))
        );
    }

    #[test]
    fn save_new_never_replaces_an_existing_project() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-save-new-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut original = super::Project {
            id: "test".into(),
            name: "original".into(),
            canvas: super::Canvas {
                width: 2,
                height: 2,
                fps: 60,
                sample_rate: 48_000,
            },
            media: BTreeMap::new(),
            tracks: Vec::new(),
            provenance: None,
            markers: Default::default(),
        };
        original.save_new(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        original.name = "replacement".into();
        let error = original.save_new(&dir).unwrap_err();
        assert!(error.to_string().contains("already exists"), "{error}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_refuses_to_overwrite_existing_unknown_native_look_fields() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-save-incompatible-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut raw = serde_json::to_value(ProjectFile::new(sample())).unwrap();
        raw["project"]["tracks"][0]["items"][0]["look"]["futureNativeLook"] = serde_json::json!({"mode":"cinematic"});
        let bytes = serde_json::to_vec(&raw).unwrap();
        std::fs::write(dir.join("project.json"), &bytes).unwrap();

        let mut replacement = sample();
        replacement.name = "should not replace the current project".into();
        let error = replacement.save(&dir).unwrap_err();
        assert!(error.is::<crate::compat::IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("futureNativeLook"));
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), bytes);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn loading_without_transaction_journal_does_not_create_a_lockfile() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-read-only-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = super::Project {
            id: "test".into(),
            name: "read".into(),
            canvas: super::Canvas {
                width: 2,
                height: 2,
                fps: 60,
                sample_rate: 48_000,
            },
            media: BTreeMap::new(),
            tracks: Vec::new(),
            provenance: None,
            markers: Default::default(),
        };
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = serde_json::to_vec_pretty(&super::ProjectFile::new(project))
        .unwrap();
        std::fs::write(dir.join("project.json"), bytes).unwrap();

        super::Project::load_revision(&dir).unwrap();

        assert!(
            !dir.join(".project.lock").exists(),
            "read-only load created a lock file"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn model_validation_rejects_empty_and_duplicate_track_and_item_ids() {
        let mut project = super::Project {
            id: "test".into(),
            name: "test".into(),
            canvas: super::Canvas {
                width: 2,
                height: 2,
                fps: 60,
                sample_rate: 48_000,
            },
            media: BTreeMap::new(),
            tracks: Vec::new(),
            provenance: None,
            markers: Default::default(),
        };
        let item = |id: &str| super::Item {
            id: id.into(),
            name: "title".into(),
            start: super::Time::ZERO,
            end: super::Time::from_millis(1),
            content: super::Content::Text {
                text: "x".into(),
                style: Default::default(),
                look: Default::default(),
            },
            hidden: false,
            z_index: 0.0,
            unsupported: Default::default(),
        };
        let track = |id: &str, item| super::Track {
            unsupported: Default::default(),
            id: id.into(),
            name: "titles".into(),
            kind: super::TrackKind::Video,
            visible: true,
            muted: false,
            items: vec![item],
            locked: false,
            solo: false,
        };
        project.tracks = vec![track("", item("")), track("", item(""))];

        let problems = project.problems().join("\n");
        assert!(problems.contains("track : needs a unique id"), "{problems}");
        assert!(problems.contains("item : needs a unique id"), "{problems}");

        project.tracks = vec![
            track("same", item("duplicate")),
            track("same", item("duplicate")),
        ];
        let problems = project.problems().join("\n");
        assert!(
            problems.contains("track same: needs a unique id"),
            "{problems}"
        );
        assert!(
            problems.contains("item duplicate: needs a unique id"),
            "{problems}"
        );
        let dir = std::env::temp_dir().join(format!(
            "plastic-invalid-save-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(project.save_new(&dir).is_err());
        assert!(!dir.join("project.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn model_validation_keeps_legacy_caption_word_timings_but_rejects_overflow() {
        let project: Project = serde_json::from_value(serde_json::json!({
            "id":"p","name":"P",
            "canvas":{"width":16,"height":16,"fps":30,"sample_rate":48000},
            "media":{},
            "tracks":[{"id":"captions","name":"Captions","kind":"caption","visible":true,"muted":false,"items":[{
                "id":"caption","name":"Caption","start":0,"end":100,
                "type":"caption","text":"legacy","words":[{"text":"legacy","start":0,"end":200}],
                "style":{"preset":"word-pop","highlight":"#ffffff","segments":[]}
            }]}]
        })).unwrap();

        assert!(
            project.problems().is_empty(),
            "legacy caption timings must remain loadable: {:?}",
            project.problems()
        );

        let overflow: Project = serde_json::from_value(serde_json::json!({
            "id":"p","name":"P",
            "canvas":{"width":16,"height":16,"fps":30,"sample_rate":48000},
            "media":{},
            "tracks":[{"id":"captions","name":"Captions","kind":"caption","visible":true,"muted":false,"items":[{
                "id":"caption","name":"Caption","start":i64::MAX - 10,"end":i64::MAX,
                "type":"caption","text":"overflow","words":[{"text":"overflow","start":0,"end":20}],
                "style":{"preset":"word-pop","highlight":"#ffffff","segments":[]}
            }]}]
        })).unwrap();
        assert!(
            overflow
                .problems()
                .iter()
                .any(|p| p.contains("caption word time overflows"))
        );
    }
    fn sample() -> Project {
        let mut media = BTreeMap::new();
        media.insert("v".into(), Media {
            name: "cam.mov".into(),
            path: "/abs/cam.mov".into(),
            kind: MediaKind::Video { width: 1920, height: 1080, duration: Time::from_millis(10_000), has_audio: true },
        });
        Project {
            id: "p".into(),
            name: "P".into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 60, sample_rate: 48_000 },
            media,
            tracks: vec![Track {
                unsupported: Default::default(),
                id: "t".into(),
                name: "Camera".into(),
                kind: TrackKind::Video,
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                items: vec![Item {
                    id: "i".into(),
                    name: "Camera".into(),
                    start: Time::ZERO,
                    end: Time::from_millis(1967),
                    content: Content::Video { audio_source: None, media: "v".into(), src_in: Time::from_millis(9300), audio: None, look: Look::default(), speed: Default::default(), },
                    unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }],
            }],
            provenance: None,
            markers: vec![],
        }
    }

    #[test]
    fn editor_metadata_defaults_preserve_old_json() {
        let p = sample();
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("\"markers\""));
        assert!(!json.contains("\"locked\""));
        assert!(!json.contains("\"solo\""));
        let loaded: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&loaded).unwrap(), json);
        let mut changed = loaded;
        changed.tracks[0].locked = true;
        changed.tracks[0].solo = true;
        changed.markers.push(Marker { id: "m".into(), at: Time::of_frame(1, 60), name: "Cut".into() });
        assert_eq!(serde_json::from_str::<Project>(&serde_json::to_string(&changed).unwrap()).unwrap(), changed);
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = std::env::temp_dir().join(format!("plastic-model-{}", std::process::id()));
        let p = sample();
        p.save(&dir).unwrap();
        assert_eq!(Project::load(&dir).unwrap(), p);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_project_fields_load_with_round_three_defaults() {
        let dir = std::env::temp_dir().join(format!("plastic-model-legacy-{}", std::process::id()));
        let expected = sample();
        let mut value = serde_json::to_value(ProjectFile::new(expected.clone())).unwrap();
        let item = value["project"]["tracks"][0]["items"][0].as_object_mut().unwrap();
        item.remove("speed");
        item.remove("hidden");
        item.insert("z_index".into(), serde_json::json!(0));
        let look = item["look"].as_object_mut().unwrap();
        for key in ["color", "keyframes", "blur", "blend", "transition_in", "transition_out"] { look.remove(key); }
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.json"), serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(Project::load(&dir).unwrap(), expected);
        let audio: Content = serde_json::from_value(serde_json::json!({"type":"audio", "media":"a", "src_in":0, "gain":{"volume":100}})).unwrap();
        assert_eq!(audio, Content::Audio { media: "a".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Speed::default() });
        let caption: Content = serde_json::from_value(serde_json::json!({"type":"caption", "text":"Hi", "style":{"preset":"classic", "position":"bottom", "highlight":"#FFFFFF"}, "words":[]})).unwrap();
        let Content::Caption { style, .. } = caption else { panic!() };
        assert_eq!(style.position, Some(CaptionPosition::Bottom));
        assert_eq!((style.opacity, style.transform, style.overrides), (1.0, None, CaptionOverrides::default()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_project_saved_before_pro_effects_resaves_to_the_same_bytes() {
        // Saved by the build before pro effects: a split, a 2x clip, a stabilised clip, volume and a fade.
        let saved: &[u8] = include_bytes!("../tests/fixtures/saved-before-pro-effects.project.json");
        let project = Project::from_bytes(saved).unwrap();
        assert_eq!(project.problems(), Vec::<String>::new());
        let resaved = serde_json::to_vec_pretty(&ProjectFile::new(project)).unwrap();
        assert_eq!(String::from_utf8_lossy(&resaved), String::from_utf8_lossy(saved));
    }

    #[test]
    fn project_json_preserves_native_look_extensions_and_known_look_fields() {
        let mut project = sample();
        let Content::Video { look, speed, .. } = &mut project.tracks[0].items[0].content else {
            panic!("sample's first item should be video");
        };
        look.radius_px = 9.0;
        look.grade = Some(Grade {
            offset: Rgb::new(0.1, 0.2, 0.3),
            lift: Rgb::default(),
            gamma: Rgb::default(),
            gain: Rgb::default(),
            saturation: 1.2,
        });
        look.color.sliders = Some(crate::color::Sliders { exposure: 1.3, ..Default::default() });
        speed.rate = 1.75;
        speed.reverse = true;

        let input = std::env::temp_dir().join(format!("plastic-look-input-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&input).unwrap();
        let mut raw = serde_json::to_value(ProjectFile::new(project.clone())).unwrap();
        raw["project"]["tracks"][0]["items"][0]["look"]["futureNativeLook"] = serde_json::json!({"mode":"cinematic","nested":[null,{"enabled":true}]});
        raw["project"]["tracks"][0]["items"][0]["look"]["futureNativeCurve"] = serde_json::json!({"controlPoints":[[0.0,0.0],[0.5,0.75],[1.0,1.0]]});
        std::fs::write(input.join("project.json"), serde_json::to_vec(&raw).unwrap()).unwrap();

        let loaded = Project::load(&input).unwrap();
        let Content::Video { look, .. } = &loaded.tracks[0].items[0].content else { panic!("sample's first item should be video"); };
        assert_eq!(look.extensions["futureNativeLook"], serde_json::json!({"mode":"cinematic","nested":[null,{"enabled":true}]}));
        let bytes = serde_json::to_vec_pretty(&ProjectFile::new(loaded.clone())).unwrap();
        let reopened = Project::from_bytes(&bytes).unwrap();
        assert_eq!(reopened, loaded);
        let bytes_again = serde_json::to_vec_pretty(&ProjectFile::new(reopened)).unwrap();
        assert_eq!(bytes_again, bytes, "round-trip serialization must not churn project JSON");
        assert_eq!(crate::merge::revision(&bytes_again), crate::merge::revision(&bytes));
        assert_eq!(String::from_utf8_lossy(&bytes).matches("futureNativeLook").count(), 1);
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let look = &saved["project"]["tracks"][0]["items"][0]["look"];
        assert_eq!(look["futureNativeLook"], serde_json::json!({"mode":"cinematic","nested":[null,{"enabled":true}]}));
        assert_eq!(look["futureNativeCurve"], serde_json::json!({"controlPoints":[[0.0,0.0],[0.5,0.75],[1.0,1.0]]}));
        assert_eq!(look["radius_px"], 9.0);
        assert_eq!(look["grade"]["saturation"], 1.2);
        assert_eq!(look["color"]["sliders"]["exposure"], 1.3);
        let speed = &saved["project"]["tracks"][0]["items"][0]["speed"];
        assert_eq!(speed["rate"], 1.75);
        assert_eq!(speed["reverse"], true);
        std::fs::remove_dir_all(&input).unwrap();
    }

    #[test]
    fn reports_problems() {
        let mut p = sample();
        assert!(p.problems().is_empty());
        p.tracks[0].items[0].end = Time::ZERO;
        p.tracks[0].kind = TrackKind::Audio;
        p.media.clear();
        assert_eq!(p.problems().len(), 3);
    }

    #[test]
    fn rejects_other_formats() {
        let dir = std::env::temp_dir().join(format!("plastic-model-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.json"), r#"{"format":"x","version":1,"project":{}}"#).unwrap();
        assert!(Project::load(&dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_canvas_values_that_would_panic_or_truncate_time_math() {
        let accepted: Vec<_> = [(0, 48_000), (60, 0), (59, 48_000), (60, 48_001)].into_iter().map(|(fps, sample_rate)| {
            let mut p = sample();
            p.canvas.fps = fps;
            p.canvas.sample_rate = sample_rate;
            p.problems().is_empty()
        }).collect();
        assert_eq!(accepted, [false, false, false, false]);
    }

    #[test]
    fn rejects_zero_sized_canvas() {
        let mut p = sample();
        p.canvas.width = 0;
        assert!(!p.problems().is_empty());
    }

    #[test]
    fn rejects_mismatched_media_kinds() {
        let mut p = sample();
        p.media.get_mut("v").unwrap().kind = MediaKind::Audio { duration: Time::from_millis(1000) };
        assert!(!p.problems().is_empty());
    }

    #[test]
    fn rejects_negative_source_times() {
        let mut p = sample();
        let Content::Video { src_in, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        *src_in = Time(-1);
        assert!(!p.problems().is_empty());
    }

    #[test]
    fn save_does_not_clobber_a_preexisting_temporary_path() {
        let dir = std::env::temp_dir().join(format!("plastic-save-sentinel-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        let sentinel = dir.join("project.json.tmp");
        std::fs::write(&sentinel, "unrelated data").unwrap();
        sample().save(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "unrelated data");
        assert_eq!(Project::load(&dir).unwrap(), sample());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_rejects_invalid_canvas_before_time_math() {
        let dir = std::env::temp_dir().join(format!("plastic-load-invalid-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let mut p = sample();
        p.canvas.fps = 0;
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = serde_json::to_vec_pretty(&ProjectFile::new(p)).unwrap();
        std::fs::write(dir.join("project.json"), bytes).unwrap();
        assert!(Project::load(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

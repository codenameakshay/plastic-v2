use super::*;
use crate::chrome::{flex_row, heading, text_button};
use crate::theme as t;
use gpui::{AnyElement, Div, Pixels, Point, relative};
use plastic_core::model::{Content, Item, ShaderControl, ShaderFormat, ShaderItem, TrackKind};
use plastic_core::time::Time;
use serde_json::{Value, json};

const APP_DOCS: &str = plastic_core::format_ids::APP_CLI;
const SLIDER_W: f32 = 51.;
const PAD_W: f32 = 97.;
const PAD_H: f32 = 44.;

pub(crate) const BUILT_INS: [(&str, &str); 5] = [
    ("grain", "Grain"), ("vignette", "Vignette"), ("halation", "Halation"),
    ("tile-shift", "Tile Shift"),
    ("paper-cutout", "Paper Cutout"),
];
type EffectFieldSpec = (&'static str, &'static str, &'static [&'static str], f64, f64, f64);

pub(crate) const PAPER_FIELDS: &[EffectFieldSpec] = &[
    ("paper_roughness", "Edge Roughness", &["effects", "paper-cutout", "roughness"], 0., 1., 0.01),
    ("paper_shift", "Tile Shift", &["effects", "paper-cutout", "shift"], 0., 0.1, 0.005),
    ("paper_tiles", "Tiles per side", &["effects", "paper-cutout", "tiles"], 3., 7., 1.),
    ("paper_entry", "Entry Duration", &["effects", "paper-cutout", "entryDuration"], 0.1, 10., 0.1),
    ("paper_exit", "Exit Duration", &["effects", "paper-cutout", "exitDuration"], 0.1, 10., 0.1),
];

/// The clip a new effect goes with: the selected one, or the top picture under the playhead from there on.
fn effect_target(project: &Project, at: Time, selected: Option<&str>) -> Option<Item> {
    let picture = |item: &Item| !item.hidden && (crate::panels::look_of(item).is_some() || matches!(item.content, Content::Shader(_)));
    let visible = || project.tracks.iter().filter(|track| track.visible).flat_map(|track| &track.items).filter(|item| picture(item));
    if let Some(item) = visible().find(|item| Some(item.id.as_str()) == selected) { return Some(item.clone()); }
    let mut item = visible().find(|item| item.start <= at && at < item.end)?.clone();
    item.start = at;
    Some(item)
}

/// A bundled shader as a layer above its clip, or below it for a background.
/// Returns the edit, a time that shows it, and where it went.
pub(crate) fn shader_layer(project: &Project, at: Time, selected: Option<&str>, preset: &plastic_core::shader_presets::Preset) -> Option<(Op, Time, String)> {
    let background = preset.group == "Backgrounds";
    let target = effect_target(project, at, selected);
    if target.is_none() && !background { return None; }
    let (index, place) = match &target {
        Some(item) => {
            let (row, _) = ops::find(project, &item.id)?;
            (row + usize::from(background), format!("{} added {} \"{}\"", preset.name, if background { "below" } else { "above" }, item.name))
        }
        None => (usize::MAX, format!("{} added", preset.name)),
    };
    let (start, end) = target.as_ref().map_or((at, at + Time::from_secs_ms(5.)), |item| (item.start, item.end));
    let mut item = Item { id: String::new(), name: preset.name.clone(), start, end,
        content: Content::Adjustment { grade: Default::default(), effects: Vec::new() }, hidden: false,
        z_index: target.map_or(0., |item| item.z_index), unsupported: Default::default() };
    preset.replace_on(&mut item);
    let track = (1..).map(|n| format!("{}-fx-{n}", preset.id))
        .find(|id| !project.tracks.iter().any(|track| &track.id == id))?;
    let op = Op::Batch { ops: vec![
        Op::AddTrack { id: track.clone(), name: preset.name.clone(), kind: TrackKind::Video, index },
        Op::Insert { track, item: Box::new(item) },
    ] };
    Some((op, if start <= at && at < end { at } else { start }, place))
}

/// Grain, Vignette and the other built-in effects, from the library.
pub(crate) fn effect_layer(project: &Project, at: Time, selected: Option<&str>, kind: &str, name: &str) -> Option<(Op, Time, String)> {
    let target = effect_target(project, at, selected)?;
    let time = if target.start <= at && at < target.end { at } else { target.start };
    Some((insert_effect(project, &target, kind, name)?, time, format!("{name} added above \"{}\"", target.name)))
}

#[cfg(test)]
#[test]
fn library_shaders_go_above_the_clip_and_backgrounds_below() {
    use crate::fx_inspector::tests::{commit, project};
    use plastic_core::shader_presets::{catalog, get};
    let base = project();
    let track_of = |project: &Project, name: &str| project.tracks.iter().position(|track| track.name == name).unwrap();
    let (op, at, place) = shader_layer(&base, Time::ZERO, Some("b"), get("vhs").unwrap()).unwrap();
    let above = commit(&base, &op);
    let row = track_of(&above, "VHS");
    let item = &above.tracks[row].items[0];
    assert_eq!((row, track_of(&above, "V1")), (0, 1));
    assert_eq!((item.start, item.end, at), (Time::from_millis(1000), Time::from_millis(2000), Time::from_millis(1000)));
    assert_eq!(place, "VHS added above \"b\"");
    let half = Time::from_millis(500);
    let (op, at, _) = shader_layer(&base, half, None, get("aurora").unwrap()).unwrap();
    let below = commit(&base, &op);
    let row = track_of(&below, "Aurora");
    assert_eq!((track_of(&below, "V1"), row), (0, 1));
    assert_eq!((below.tracks[row].items[0].start, below.tracks[row].items[0].end, at), (half, Time::from_millis(1000), half));
    let empty = Time::from_millis(9000);
    assert!(shader_layer(&base, empty, None, get("vhs").unwrap()).is_none(), "an effect needs a picture");
    assert!(shader_layer(&base, empty, None, get("aurora").unwrap()).is_some());
    assert!(effect_layer(&base, half, None, "grain", "Grain").is_some());
    for preset in catalog() { assert!(shader_layer(&base, half, None, preset).is_some(), "{}", preset.id); }
}

pub(crate) fn insert_effect(project: &Project, source: &Item, kind: &str, name: &str) -> Option<Op> {
    let (index, _) = ops::find(project, &source.id)?;
    let track = (1..).map(|n| format!("{kind}-fx-{n}"))
        .find(|id| !project.tracks.iter().any(|track| &track.id == id))?;
    let effect = match kind {
        "grain" => json!({"type":kind,"intensity":0.3,"size":1.5,"monochrome":true}),
        "vignette" => json!({"type":kind,"intensity":0.35,"radius":0.5,"softness":0.4}),
        "halation" => json!({"type":kind,"intensity":0.3,"threshold":0.6,"radius":8}),
        "tile-shift" => json!({"type":kind,"tiles":4,"shift":0.07}),
        "paper-cutout" => json!({"type":kind,"roughness":0.82,"tiles":4,"shift":0.07,
            "animate":true,"entryDuration":0.65,"exitDuration":0.45}),
        _ => return None,
    };
    let item = Item { id: String::new(), name: name.into(), start: source.start, end: source.end,
        content: Content::Adjustment { grade: Default::default(), effects: vec![effect] }, hidden: false,
        z_index: source.z_index, unsupported: Default::default() };
    Some(Op::Batch { ops: vec![
        Op::AddTrack { id: track.clone(), name: name.into(), kind: TrackKind::Adjustment, index },
        Op::Insert { track, item: Box::new(item) },
    ] })
}

pub(crate) fn effect_edit(item: &Item, kind: &str, key: &str, value: Value) -> Option<Op> {
    let Content::Adjustment { effects, .. } = &item.content else { return None };
    let mut effects = effects.clone();
    let first = effects.first_mut()?.as_object_mut()?;
    if first.get("type")?.as_str()? != kind { return None; }
    first.insert(key.to_owned(), value);
    Some(Op::Patch { item: item.id.clone(), set: json!({"effects": effects}) })
}

#[test]
fn u6d_paper_cutout_controls_save_separate_settings() {
    let mut project = crate::panels::u1_inspector_color::fixture(json!([{
        "id":"stills", "name":"Stills", "kind":"video", "visible":true, "muted":false,
        "items":[{"id":"plate", "name":"Plate", "type":"image", "media":"plate",
            "start":0, "end":plastic_core::time::Time::from_millis(2000), "look":plastic_core::model::Look::default()}]
    }]), json!({"plate":{"name":"Plate","path":"plate.png","type":"image","width":320,"height":180}}));
    let &(preset, name) = BUILT_INS.iter().find(|(_, name)| *name == "Paper Cutout").unwrap();
    let insert = insert_effect(&project, &project.tracks[0].items[0], preset, name).unwrap();
    let item = ops::apply(&mut project, &insert).unwrap().unwrap();
    for (label, value) in [("Edge Roughness", 0.37), ("Tile Shift", 0.05), ("Tiles per side", 7.),
        ("Entry Duration", 1.2), ("Exit Duration", 0.3)] {
        let &(_, _, path, _, _, _) = PAPER_FIELDS.iter().find(|(_, name, ..)| *name == label).unwrap();
        let (track, index) = ops::find(&project, &item).unwrap();
        let op = effect_edit(&project.tracks[track].items[index], path[1], path[2], json!(value)).unwrap();
        ops::apply(&mut project, &op).unwrap();
    }
    let (track, index) = ops::find(&project, &item).unwrap();
    let op = effect_edit(&project.tracks[track].items[index], preset, "animate", json!(false)).unwrap();
    ops::apply(&mut project, &op).unwrap();
    let Content::Adjustment { effects, .. } = &project.tracks[track].items[index].content else { panic!("effect lost") };
    assert_eq!(effects, &[json!({"type":"paper-cutout", "roughness":0.37, "shift":0.05,
        "tiles":7.0, "entryDuration":1.2, "exitDuration":0.3, "animate":false})]);
}

#[derive(Clone, PartialEq)]
pub(crate) enum Key {
    Setting(&'static str),
    Param(String, usize),
}

#[derive(Clone)]
pub(crate) struct ShaderField {
    pub(crate) key: Key,
    pub(crate) label: String,
    pub(crate) value: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) step: f64,
    pub(crate) format: ShaderFormat,
    pub(crate) toggle: bool,
}

impl ShaderField {
    pub(crate) fn fade(key: &'static str, label: &str, value: f32, item: &Item) -> Self {
        let duration = (item.end.secs() - item.start.secs()).clamp(0.1, 5.);
        Self::setting(key, label, value, duration, 0.1, ShaderFormat::Seconds)
    }

    pub(crate) fn setting(
        key: &'static str,
        label: &str,
        value: f32,
        max: f64,
        step: f64,
        format: ShaderFormat,
    ) -> Self {
        Self {
            key: Key::Setting(key),
            label: label.into(),
            value: value.into(),
            min: 0.,
            max,
            step,
            format,
            toggle: false,
        }
    }

    pub(crate) fn param(
        shader: &ShaderItem,
        name: &str,
        n: usize,
        value: f32,
        control: Option<&ShaderControl>,
    ) -> Self {
        let format = control.and_then(|c| c.format).unwrap_or_default();
        let (fallback_min, fallback_max, fallback_step) = match format {
            ShaderFormat::Percent | ShaderFormat::Color | ShaderFormat::Point => (0., 1., 0.01),
            ShaderFormat::Seconds => (0., 60., 0.01),
            ShaderFormat::Number => {
                crate::workflow::parameter_range(&shader.source, name, value.into())
            }
        };
        let min = control.and_then(|c| c.min).unwrap_or(fallback_min);
        let max = control.and_then(|c| c.max).unwrap_or(fallback_max);
        let (min, max) = if min.is_finite() && max.is_finite() && min <= max {
            (min, max)
        } else {
            (fallback_min, fallback_max)
        };
        let step = control
            .and_then(|c| c.step)
            .filter(|s| s.is_finite() && *s > 0.)
            .unwrap_or(fallback_step);
        let label = control
            .and_then(|c| c.label.as_deref())
            .unwrap_or(name)
            .to_owned();
        Self {
            key: Key::Param(name.to_owned(), n),
            label,
            value: value.into(),
            min,
            max,
            step,
            format,
            toggle: control.and_then(|c| c.toggle).unwrap_or(false),
        }
    }

    pub(crate) fn quantize(&self, value: f64) -> f64 {
        let value = value.clamp(self.min, self.max);
        if value == self.min || value == self.max {
            return value;
        }
        let snapped = self.min + ((value - self.min) / self.step).round() * self.step;
        snapped.clamp(self.min, self.max)
    }

    fn fraction(&self, value: f64) -> f32 {
        if self.min == self.max {
            0.
        } else {
            ((value - self.min) / (self.max - self.min)).clamp(0., 1.) as f32
        }
    }

    fn at_fraction(&self, value: f32) -> f64 {
        self.quantize(self.min + f64::from(value.clamp(0., 1.)) * (self.max - self.min))
    }

    pub(crate) fn display(&self, value: f64) -> (String, &'static str) {
        if self.toggle {
            return (if value >= 0.5 { "On" } else { "Off" }.into(), "");
        }
        let (scale, unit) = match self.format {
            ShaderFormat::Percent => (100., "%"),
            ShaderFormat::Seconds => (1., " s"),
            _ => (1., ""),
        };
        let decimals = (-(self.step * scale).log10().floor()).clamp(0., 6.) as usize;
        (format!("{:.*}", decimals, value * scale), unit)
    }

    pub fn typed(&self, input: &str) -> Option<f64> {
        let input = input
            .trim()
            .trim_end_matches(['%', 's'])
            .trim()
            .replace(',', ".");
        let value = input.parse::<f64>().ok()?;
        let scale = if self.format == ShaderFormat::Percent {
            100.
        } else {
            1.
        };
        value.is_finite().then(|| self.quantize(value / scale))
    }

    pub(crate) fn set(&self, shader: &ShaderItem, value: f64) -> Option<Value> {
        match &self.key {
            Key::Setting(key) => Some(json!({*key:value})),
            Key::Param(name, n) => {
                let mut values = shader.params.get(name)?.clone();
                *values.get_mut(*n)? = value as f32;
                Some(json!({"params":{name:values}}))
            }
        }
    }
}

pub(crate) struct ShaderDrag {
    item: String,
    field: ShaderField,
    other: Option<ShaderField>,
    center: Point<Pixels>,
    values: Option<Value>,
    display: (f64, Option<f64>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Preset {
    group: String,
    id: String,
    name: String,
    bundled: bool,
}

#[derive(Default)]
pub(crate) enum Catalog {
    #[default]
    Closed,
    Loading,
    Ready(Vec<Preset>),
    Failed(String),
}

fn preset_catalog(markdown: &str) -> Vec<Preset> {
    let mut group = "";
    markdown
        .lines()
        .filter_map(|line| {
            if let Some(heading) = line.strip_prefix("## ") {
                group = heading.split_once(" — ").map_or(heading, |(name, _)| name);
            }
            let (id, rest) = line.strip_prefix("- `")?.split_once("` — ")?;
            let (name, _) = rest.split_once(':')?;
            (!id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
            .then(|| Preset {
                group: group.into(),
                id: id.into(),
                name: name.into(),
                bundled: false,
            })
        })
        .collect()
}

fn docs(topic: &str) -> Result<String> {
    let output = std::process::Command::new(APP_DOCS)
        .args(["docs", topic])
        .stdin(std::process::Stdio::null())
        .output()
        .context("The reference editor preset documentation is not installed")?;
    anyhow::ensure!(
        output.status.success(),
        "The reference editor did not return this preset"
    );
    Ok(String::from_utf8(output.stdout)?)
}

pub(crate) fn preset_edit(item: &Item, track: &str, preset: ShaderItem) -> Op {
    let mut replacement = item.clone();
    replacement.content = Content::Shader(Box::new(preset));
    replacement.unsupported.remove("shaderComposition");
    Op::Batch {
        ops: vec![
            Op::Delete {
                item: item.id.clone(),
            },
            Op::Insert {
                track: track.into(),
                item: Box::new(replacement),
            },
        ],
    }
}

pub(crate) fn bundled_preset_edit(item: &Item, track: &str, preset: &plastic_core::shader_presets::Preset) -> Op {
    let mut replacement = item.clone();
    preset.replace_on(&mut replacement);
    Op::Batch {
        ops: vec![
            Op::Delete {
                item: item.id.clone(),
            },
            Op::Insert {
                track: track.into(),
                item: Box::new(replacement),
            },
        ],
    }
}

#[cfg(test)]
#[path = "u6b_shader_tests.rs"]
mod u6b_shader_tests;

fn parameter_defaults(item: &Item) -> Option<&serde_json::Map<String, Value>> {
    item.unsupported
        .get("shaderComposition")?
        .get("defaults")?
        .as_object()
}

pub(crate) fn changed_defaults(item: &Item, shader: &ShaderItem) -> serde_json::Map<String, Value> {
    parameter_defaults(item)
        .into_iter()
        .flatten()
        .filter_map(|(name, default)| {
            let current = shader.params.get(name)?;
            let values = default.as_array().map_or(std::slice::from_ref(default), Vec::as_slice);
            let reset: Vec<f32> = values.iter().map(|v| v.as_f64().map(|n| n as f32))
                .collect::<Option<_>>()?;
            (reset.len() == current.len() && reset.iter().all(|v| v.is_finite()) && reset != *current)
                .then(|| (name.clone(), json!(reset)))
        })
        .collect()
}

/// The first change of a shader's parameters also saves the old values, so Reset can bring them back.
pub(crate) fn keeping_defaults(original: &Item, mut set: Value) -> Value {
    if let Content::Shader(shader) = &original.content
        && let Some(params) = set.get("params").and_then(Value::as_object)
        && parameter_defaults(original).is_none()
        && params.iter().any(|(name, value)| json!(shader.params.get(name)) != *value)
    {
        set["unsupported"]["shaderComposition"]["defaults"] = json!(shader.params);
    }
    set
}

/// The other editor's presets as (group, ID, name), when its program is installed.
pub(crate) fn reference_presets() -> Result<Vec<(String, String, String)>> {
    let list = preset_catalog(&docs("shader-presets")?);
    anyhow::ensure!(!list.is_empty(), "No shader presets found");
    Ok(list.into_iter().map(|preset| (preset.group, preset.id, preset.name)).collect())
}

pub(crate) fn reference_preset(id: &str) -> Result<ShaderItem> {
    plastic_core::tsx::shader_from_preset_doc(&docs(&format!("shader-presets/{id}"))?)
}

impl Preview {
    pub(crate) fn built_in_effects(&self, item: &Item, cx: &mut Context<Self>) -> Option<Div> {
        let mut controls = crate::panels::section("Effects");
        let locked = editing::track_locked(&self.project, &item.id);
        if matches!(item.content, Content::Video { .. } | Content::Image { .. }) && !locked {
            let mut choices = flex_row().flex_wrap();
            for (kind, name) in BUILT_INS {
                choices = choices.child(self.chrome.measured.editor_action(t::keyboard_button(text_button(kind, name)),
                    kind, cx, move |this, _, cx| {
                        if let Some(op) = this.selected_item().filter(|item| !editing::track_locked(&this.project, &item.id))
                            .and_then(|item| insert_effect(&this.project, item, kind, name))
                        {
                            let before = this.selected.clone();
                            this.edit(op);
                            if this.selected != before {
                                this.selection = this.selected.iter().cloned().collect();
                            }
                        }
                        cx.notify();
                    }));
            }
            return Some(controls.child(choices));
        }
        let Content::Adjustment { effects, .. } = &item.content else { return None };
        let first = effects.first()?;
        let kind = first.get("type")?.as_str()?;
        let (name, specs): (_, &[EffectFieldSpec]) = match kind {
            "grain" => ("Grain", &[
                ("grain_intensity", "Intensity", &["effects", "grain", "intensity"], 0., 1., 0.01),
                ("grain_size", "Grain Size", &["effects", "grain", "size"], 1., 5., 0.1),
            ]),
            "vignette" => ("Vignette", &[
                ("vignette_intensity", "Intensity", &["effects", "vignette", "intensity"], 0., 1., 0.01),
                ("vignette_radius", "Radius", &["effects", "vignette", "radius"], 0., 1., 0.01),
                ("vignette_softness", "Softness", &["effects", "vignette", "softness"], 0., 1., 0.01),
            ]),
            "halation" => ("Halation", &[
                ("halation_intensity", "Intensity", &["effects", "halation", "intensity"], 0., 1., 0.01),
                ("halation_threshold", "Threshold", &["effects", "halation", "threshold"], 0., 1., 0.01),
                ("halation_radius", "Radius", &["effects", "halation", "radius"], 2., 32., 1.),
            ]),
            "tile-shift" => ("Tile Shift", &[
                ("tile_shift_amount", "Tile Shift", &["effects", "tile-shift", "shift"], 0., 0.1, 0.005),
                ("tile_shift_tiles", "Tiles", &["effects", "tile-shift", "tiles"], 3., 7., 1.),
            ]),
            "paper-cutout" => ("Paper Cutout", PAPER_FIELDS),
            _ => return None,
        };
        controls = crate::panels::section(name);
        let animate = first["animate"].as_bool().unwrap_or(true);
        for &(id, label, path, min, max, step) in specs {
            let key = path[2];
            let timing = matches!(key, "entryDuration" | "exitDuration");
            if timing && !animate { continue; }
            let max = if timing { (item.end - item.start).secs().clamp(min, max) } else { max };
            let default = match key { "softness" => 0.4, "threshold" => 0.6, "radius" if kind == "vignette" => 0.5,
                "radius" => 8., "size" => 1., "shift" => 0.07, "tiles" => 4., "roughness" => 0.82,
                "entryDuration" => 0.65, "exitDuration" => 0.45, _ => 0. };
            let value = first[key].as_f64().unwrap_or(default);
            let field = Field { label, value: if timing { value.clamp(min, max) } else { value }, min, max, step, path };
            controls = controls.child(self.numeric_row(item, field, id, true, cx));
        }
        if kind == "paper-cutout" {
            let id = item.id.clone();
            let button = text_button("paper_animate", if animate { "Animate In & Out: On" } else { "Animate In & Out: Off" });
            controls = controls.child(if locked { button.opacity(0.45) } else {
                self.chrome.measured.editor_action(t::keyboard_button(button), "paper_animate", cx, move |this, _, cx| {
                    if let Some(op) = this.selected_item().filter(|item| item.id == id && !editing::track_locked(&this.project, &id))
                        .and_then(|item| effect_edit(item, "paper-cutout", "animate", json!(!animate)))
                    {
                        this.edit_with_selection(op, true);
                        cx.notify();
                    }
                })
            });
        }
        if kind == "grain" {
            let mono = first["monochrome"].as_bool().unwrap_or(true);
            let mut swatches = flex_row().flex_wrap().child("Color");
            for (value, id, label) in [(true, "grain_mono", "Mono"), (false, "grain_color", "Color")] {
                let button = text_button(id, label).when(mono == value, |b| b.bg(rgb(t::ACCENT)));
                swatches = swatches.child(if locked { button.cursor_default() } else {
                    self.chrome.measured.editor_action(t::keyboard_button(button), id, cx, move |this, _, cx| {
                        if let Some(op) = this.selected_item().and_then(|item| effect_edit(item, "grain", "monochrome", json!(value))) {
                            this.edit_with_selection(op, true);
                        }
                        cx.notify();
                    })
                });
            }
            controls = controls.child(swatches);
        }
        Some(controls)
    }

    pub(crate) fn shader_draft_value(&self) -> Option<f64> {
        self.shader_drag.as_ref().map(|drag| drag.display.0)
    }

    fn toggle_presets(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !matches!(self.shader_catalog, Catalog::Closed) {
            self.shader_catalog = Catalog::Closed;
            cx.notify();
            return;
        }
        self.shader_catalog = Catalog::Loading;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async {
                    reference_presets().map(|list| list.into_iter()
                        .map(|(group, id, name)| Preset { group, id, name, bundled: false }).collect())
                })
                .await;
            let _ = this.update_in(cx, |this, _, cx| {
                if matches!(this.shader_catalog, Catalog::Loading) {
                    this.shader_catalog = match result {
                        Ok(list) => Catalog::Ready(list),
                        Err(e) => Catalog::Failed(e.to_string()),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_preset(&mut self, preset: Preset, window: &Window, cx: &mut Context<Self>) {
        let Some(item_id) = self.selected.clone() else {
            return;
        };
        if preset.bundled {
            if let Some(preset) = plastic_core::shader_presets::get(&preset.id)
                && !editing::track_locked(&self.project, &item_id)
                && let Some((row, index)) = ops::find(&self.project, &item_id)
            {
                let track = &self.project.tracks[row];
                let item = &track.items[index];
                if matches!(item.content, Content::Shader(_)) {
                    self.edit(bundled_preset_edit(item, &track.id, preset));
                    self.shader_catalog = Catalog::Closed;
                }
            }
            cx.notify();
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { reference_preset(&preset.id) })
                .await;
            let _ = this.update_in(cx, move |this, _, cx| {
                if this.selected.as_ref() != Some(&item_id) {
                    return;
                }
                match result {
                    Ok(shader) => {
                        if let Some((row, item)) = ops::find(&this.project, &item_id) {
                            let track = &this.project.tracks[row];
                            if matches!(track.items[item].content, Content::Shader(_)) {
                                this.edit(preset_edit(&track.items[item], &track.id, shader));
                                this.shader_catalog = Catalog::Closed;
                            }
                        }
                    }
                    Err(e) => this.shader_catalog = Catalog::Failed(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn apply_shader_field(&mut self, item: &str, field: &ShaderField, value: f64) {
        if let Some((t, i)) = ops::find(&self.project, item)
            && let Content::Shader(shader) = &self.project.tracks[t].items[i].content
            && let Some(set) = field.set(shader, value)
        {
            self.apply_shader_patch(item.into(), set);
        }
    }

    fn apply_shader_patch(&mut self, item: String, set: Value) {
        if let Some((t, i)) = ops::find(&self.project, &item) {
            let set = keeping_defaults(&self.project.tracks[t].items[i], set);
            self.edit(Op::Patch { item, set });
        }
    }

    pub(crate) fn move_shader_drag(&mut self, position: Point<Pixels>) {
        let Some(drag) = &mut self.shader_drag else {
            return;
        };
        let Some((t, i)) = ops::find(&self.project, &drag.item) else {
            return;
        };
        let Content::Shader(shader) = &self.project.tracks[t].items[i].content else {
            return;
        };
        let p = position - drag.center;
        let width = if drag.other.is_some() {
            PAD_W
        } else {
            SLIDER_W
        };
        let x = drag.field.at_fraction(f32::from(p.x) / width + 0.5);
        let y = drag
            .other
            .as_ref()
            .map(|field| field.at_fraction(0.5 - f32::from(p.y) / PAD_H));
        if drag.values.is_some() && drag.display == (x, y) {
            return;
        }
        let Some(mut set) = drag.field.set(shader, x) else {
            return;
        };
        if let Some(Key::Param(name, n)) = drag.other.as_ref().map(|f| &f.key)
            && let Some(y) = y
        {
            set["params"][name][*n] = json!(y as f32);
        }
        drag.display = (x, y);
        drag.values = Some(set.clone());
        let id = drag.item.clone();
        self.show_draft(&id, set);
    }

    pub(crate) fn finish_shader_drag(&mut self, apply: bool) {
        if let Some(drag) = self.shader_drag.take() {
            self.drop_draft();
            if apply && let Some(set) = drag.values {
                self.apply_shader_patch(drag.item, set);
            }
        }
    }

    fn begin_shader_drag(
        &mut self,
        item: String,
        field: ShaderField,
        other: Option<ShaderField>,
        center: Point<Pixels>,
        position: Point<Pixels>,
    ) {
        self.numeric_input = None;
        self.shader_drag = Some(ShaderDrag {
            item,
            field,
            other,
            center,
            values: None,
            display: (0., None),
        });
        self.move_shader_drag(position);
    }

    fn shader_slider(
        &self,
        item: &Item,
        field: ShaderField,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let locked = editing::track_locked(&self.project, &item.id);
        let value = self
            .shader_drag
            .as_ref()
            .filter(|d| d.item == item.id && d.field.key == field.key)
            .map_or(field.value, |d| d.display.0);
        let (shown, unit) = field.display(value);
        let item_id = item.id.clone();
        let mut row = flex_row().h(px(28.)).gap(px(t::XS)).child(
            div()
                .id(("shader-label", n))
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_color(rgb(t::SECONDARY))
                .tooltip(t::tip(field.label.clone()))
                .child(field.label.clone()),
        );
        if locked {
            return row.child(format!("{shown}{unit}"));
        }
        let slider_id = format!("shader_param_{n}_slider");
        let fraction = field.fraction(value);
        let drag_field = field.clone();
        let drag_item = item.id.clone();
        if !field.toggle {
            row = row.child(
                self.chrome
                    .measured
                    .target(
                        div()
                            .id(gpui::SharedString::from(slider_id.clone()))
                            .w(px(SLIDER_W))
                            .h(px(25.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .tooltip(t::tip(format!("Adjust {}", field.label)))
                            .child(
                                div()
                                    .w_full()
                                    .h(px(3.))
                                    .rounded_full()
                                    .bg(rgb(t::ACCENT))
                                    .child(
                                        div()
                                            .w(relative(fraction))
                                            .h_full()
                                            .rounded_full()
                                            .bg(rgb(t::SELECTION)),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(relative(fraction))
                                    .top(px(9.))
                                    .ml(px(-4.))
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(rgb(t::TEXT)),
                            ),
                        slider_id.clone(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            if let Some(center) = this.chrome.measured.point(&slider_id) {
                                window.focus(&this.focus);
                                this.begin_shader_drag(
                                    drag_item.clone(),
                                    drag_field.clone(),
                                    None,
                                    center,
                                    ev.position,
                                );
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }),
                    ),
            );
        }
        let value_field = field.clone();
        let value_shown = shown.clone();
        let value_control = crate::inspector_control::value_button(
            gpui::SharedString::from(format!("shader-val-{n}")),
            format!("{shown}{unit}"),
            self.chrome.fonts.mono.clone(),
        ).tooltip(t::tip(if field.toggle { "Toggle" } else { "Type a value · Return applies, Esc cancels" }));
        let edit = move |this: &mut Preview, window: &mut Window, cx: &mut Context<Self>| {
            if value_field.toggle {
                this.apply_shader_field(&item_id, &value_field, if value >= 0.5 { 0. } else { 1. });
            } else {
                let field = value_field.clone();
                this.ask("Shader value", &value_shown, item_id.clone(), move |value| {
                    DialogEdit::ShaderValue(field.clone(), value)
                });
                window.focus(&this.focus);
            }
            cx.notify();
        };
        let measured = &self.chrome.measured;
        let value_control = match field.key {
            Key::Setting("fade_in") => measured.editor_action(value_control, "shader_param_1_value", cx, edit),
            Key::Setting("fade_out") => measured.editor_action(value_control, "shader_param_2_value", cx, edit),
            _ => measured.target(value_control, format!("shader_param_{n}_value"))
                .on_click(cx.listener(move |this, _, window, cx| edit(this, window, cx))),
        };
        row = row.child(value_control);
        if !field.toggle {
            let id = item.id.clone();
            row = row.child(
                self.chrome
                    .measured
                    .target(
                        t::keyboard_button(text_button(("shader-nudge", n), "+"))
                            .w(px(22.))
                            .tooltip(t::tip(format!("Increase {}", field.label))),
                        format!("shader_param_{n}_1"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_shader_field(&id, &field, field.quantize(value + field.step));
                        cx.notify();
                    })),
            );
        }
        row
    }

    fn shader_point(
        &self,
        item: &Item,
        x: ShaderField,
        y: ShaderField,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = item.id.clone();
        let target = format!("shader_point_{n}");
        let (vx, vy) = self
            .shader_drag
            .as_ref()
            .filter(|d| d.item == id && d.field.key == x.key)
            .map_or((x.value, y.value), |d| {
                (d.display.0, d.display.1.unwrap_or(y.value))
            });
        let locked = editing::track_locked(&self.project, &id);
        flex_row().justify_between().child(x.label.clone()).child(
            self.chrome
                .measured
                .target(
                    div()
                        .id(gpui::SharedString::from(target.clone()))
                        .w(px(PAD_W))
                        .h(px(PAD_H))
                        .relative()
                        .rounded(px(t::XS))
                        .border_1()
                        .border_color(gpui::rgba(t::BORDER_STRONG))
                        .bg(rgb(t::SUNKEN))
                        .cursor(if locked {
                            gpui::CursorStyle::OperationNotAllowed
                        } else {
                            gpui::CursorStyle::Crosshair
                        })
                        .child(
                            div()
                                .absolute()
                                .top(relative(0.5))
                                .left_0()
                                .right_0()
                                .h(px(1.))
                                .bg(rgb(t::ACCENT)),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(relative(0.5))
                                .top_0()
                                .bottom_0()
                                .w(px(1.))
                                .bg(rgb(t::ACCENT)),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(relative(x.fraction(vx)))
                                .top(relative(1. - y.fraction(vy)))
                                .ml(px(-3.))
                                .mt(px(-3.))
                                .size(px(7.))
                                .rounded_full()
                                .bg(rgb(t::SELECTION)),
                        ),
                    target.clone(),
                )
                .tooltip(t::tip("Place point · X and Y below"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        if !locked && let Some(center) = this.chrome.measured.point(&target) {
                            window.focus(&this.focus);
                            this.begin_shader_drag(
                                id.clone(),
                                x.clone(),
                                Some(y.clone()),
                                center,
                                ev.position,
                            );
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }),
                ),
        )
    }

    pub(crate) fn shader_controls(
        &self,
        item: &Item,
        shader: &ShaderItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (_, controls) = shader.source_and_controls();
        let mut body = div().flex().flex_col().gap(px(t::XS)).child(
            self.chrome
                .measured
                .target(
                    t::keyboard_button(text_button("shader-presets", "Browse shader presets ›")),
                    "shader_presets",
                )
                .on_click(cx.listener(|this, _, window, cx| this.toggle_presets(window, cx))),
        );
        body = body.child(self.chrome.measured.target(
            t::keyboard_button(text_button("shader-bundled-presets", "Browse bundled presets ›")),
            "shader_bundled_presets",
        ).on_click(cx.listener(|this, _, _, cx| {
            this.shader_catalog = Catalog::Ready(plastic_core::shader_presets::catalog().iter().map(|preset| Preset {
                group: preset.group.clone(), id: preset.id.clone(), name: preset.name.clone(), bundled: true,
            }).collect());
            cx.notify();
        })));
        match &self.shader_catalog {
            Catalog::Closed => {}
            Catalog::Loading => body = body.child("Loading presets…"),
            Catalog::Failed(msg) => {
                body = body.child(div().text_color(rgb(t::WARNING)).child(msg.clone()))
            }
            Catalog::Ready(list) => {
                let mut catalog = div()
                    .id("shader-preset-list")
                    .flex()
                    .flex_col()
                    .max_h(px(136.))
                    .overflow_y_scroll()
                    .gap(px(t::XS));
                let mut group = "";
                for preset in list {
                    if group != preset.group {
                        group = &preset.group;
                        catalog = catalog.child(heading(group.to_owned()));
                    }
                    let entry = preset.clone();
                    catalog = catalog.child(
                        self.chrome
                            .measured
                            .target(
                                t::keyboard_button(text_button(
                                    gpui::SharedString::from(format!("preset-{}", preset.id)),
                                    preset.name.clone(),
                                )),
                                format!("shader_preset_{}", preset.id),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                window.focus(&this.focus);
                                this.choose_preset(entry.clone(), window, cx)
                            })),
                    );
                }
                body = body.child(div().relative().child(catalog)
                    .child(self.chrome.measured.mark("shader_preset_viewport")));
            }
        }
        for (n, field) in [
            ShaderField::setting(
                "amount",
                "Blend",
                shader.amount,
                1.,
                0.01,
                ShaderFormat::Percent,
            ),
            ShaderField::fade(
                "fade_in",
                "Fade in",
                shader.fade_in,
                item,
            ),
            ShaderField::fade(
                "fade_out",
                "Fade out",
                shader.fade_out,
                item,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            body = body.child(self.shader_slider(item, field, n, cx));
        }
        let defaults = changed_defaults(item, shader);
        if !defaults.is_empty() && !editing::track_locked(&self.project, &item.id) {
            let id = item.id.clone();
            body = body.child(self.chrome.measured.target(
                t::keyboard_button(text_button("shader-reset-parameters", "Reset parameters")),
                "shader_reset_parameters",
            ).on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.focus);
                this.apply_shader_patch(id.clone(), json!({"params": defaults}));
                cx.notify();
            })));
        }
        if !editing::track_locked(&self.project, &item.id) {
            body = body.child(crate::u6d_shader_code::Editor {
                editor: cx.entity().downgrade(), item: item.id.clone(), source: shader.source.clone(),
            });
        }
        let mut n = 3;
        for (name, values) in &shader.params {
            let mut fields: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, v)| ShaderField::param(shader, name, i, *v, controls.get(name)))
                .collect();
            if let [r, g, b, ..] = fields.as_slice()
                && r.format == ShaderFormat::Color
            {
                let channel = |f: &ShaderField| (f.value.clamp(0., 1.) * 255.).round() as u32;
                body = body.child(
                    flex_row().justify_between().child(r.label.clone()).child(
                        div()
                            .w(px(29.))
                            .h(px(17.))
                            .rounded(px(t::XS))
                            .border_1()
                            .border_color(gpui::rgba(t::BORDER_STRONG))
                            .bg(rgb((channel(r) << 16) | (channel(g) << 8) | channel(b))),
                    ),
                );
                for (field, label) in fields.iter_mut().zip(["Red", "Green", "Blue", "Alpha"]) {
                    field.label = label.into();
                }
            } else if let [x, y] = fields.as_slice()
                && x.format == ShaderFormat::Point
            {
                body = body.child(self.shader_point(item, x.clone(), y.clone(), n, cx));
                fields[0].label = "X".into();
                fields[1].label = "Y".into();
            } else if fields.len() > 1 {
                for (i, field) in fields.iter_mut().enumerate() {
                    field.label = format!("{} · {}", field.label, i + 1);
                }
            }
            for field in fields {
                body = body.child(self.shader_slider(item, field, n, cx));
                n += 1;
            }
        }
        body.into_any_element()
    }
}

#[cfg(test)]
#[path = "u1_inspector_shader.rs"]
mod u1_inspector_shader;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_control_comments_do_not_mask_glsl_preflight_errors() {
        let parse = |source: &str| {
            let document = format!("```tsx\n<shader shaderComposition={{{}}} />\n```", json!({
                "source": source,
                "params": {"gain": 0.5},
                "controls": {"gain": {"label": "Gain */\n u_matte"}},
            }));
            plastic_core::tsx::shader_from_preset_doc(&document).unwrap()
        };
        let good = parse("void main() { fragColor = vec4(gain); }");
        plastic_render::pass::validate_shader("gain", &good).unwrap();
        let invalid = parse("void main() {}\n// @plastic-shader-controls {\n  \"gain\": {}\n}");
        let error = plastic_render::pass::validate_shader("gain", &invalid).unwrap_err().to_string();
        assert!(error.contains("shader gain: source line 3"), "{error}");
    }

    #[test]
    fn preset_mapping_reads_categories_and_safe_ids_from_docs() {
        let list = preset_catalog(
            "## Distort — bends\n- `twirl` — Twirl: Spins.\n- `../bad` — Bad: Not a preset.\n## Backgrounds — fills\n- `aurora` — Aurora: Light.",
        );
        assert_eq!(
            list,
            [
                Preset {
                    group: "Distort".into(),
                    id: "twirl".into(),
                    name: "Twirl".into(),
                    bundled: false,
                },
                Preset {
                    group: "Backgrounds".into(),
                    id: "aurora".into(),
                    name: "Aurora".into(),
                    bundled: false,
                },
            ]
        );
    }

    #[test]
    fn pointer_and_typed_values_share_the_authored_percent_step() {
        let shader = plastic_core::tsx::shader_from_preset_doc(r#"```tsx
<shader shaderComposition={{source:"void main(){}", params:{strength:0.35}, controls:{strength:{label:"Strength",min:0.1,max:0.9,step:0.05,format:"percent"}}}} />
```"#).unwrap();
        let (_, controls) = shader.source_and_controls();
        let field = ShaderField::param(&shader, "strength", 0, 0.35, controls.get("strength"));
        assert_eq!(field.display(field.at_fraction(0.415)), ("45".into(), "%"));
        assert_eq!(
            field.set(&shader, field.typed("46%").unwrap()),
            Some(json!({"params":{"strength":[0.45f32]}}))
        );
    }
}

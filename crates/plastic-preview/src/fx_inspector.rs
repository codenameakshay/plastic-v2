//! Inspector controls for the pro effects. Every control edits the saved model (`look.fx`,
//! `audio.fx` / `gain.fx`, `speed`, `look.stabilize`): the same properties as the TSX attributes
//! and `plastic fx set`, one undo step per edit, on every selected clip.

use super::*;
use crate::chrome::{flex_row, meta_text};
use crate::theme as t;
use gpui::Div;
use plastic_core::fx::{
    Amount, ClipFx, CornerPin, DirBlur, Echo, EchoMode, FaceBlur, FaceBlurStyle, Glow, Key, Lens, LogInput, Mask, MotionBlur,
    PosterizeTime, Shadow, Shake, Shape, Sharpen, Stretch, Stroke, Tilt,
};
use plastic_core::model::{Content, Item};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::rc::Rc;

pub(crate) type Action = Rc<dyn Fn(&mut Preview)>;

/// Where an effect path lives: `look.fx` on pictures, or `audio.fx` / `gain.fx` (written `sound.fx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Root {
    Look,
    Sound,
}

impl Root {
    fn of(path: &[&str]) -> Option<Root> {
        match path {
            ["look", "fx", _, ..] => Some(Root::Look),
            ["sound", "fx", _, ..] => Some(Root::Sound),
            _ => None,
        }
    }
}

/// The item's key for `root` and its effect settings as JSON, or None when it has none.
pub(crate) fn fx_json(item: &Item, root: Root) -> Option<(&'static str, Value)> {
    match (root, &item.content) {
        (Root::Look, Content::Video { look, .. } | Content::Image { look, .. }) => Some(("look", json!(look.fx))),
        (Root::Sound, Content::Video { audio: Some(gain), .. }) => Some(("audio", json!(gain.fx))),
        (Root::Sound, Content::Audio { gain, .. }) => Some(("gain", json!(gain.fx))),
        _ => None,
    }
}

pub(crate) fn owns(path: &[&str]) -> bool {
    Root::of(path).is_some()
}

/// Selected clips on unlocked tracks, or just `primary` when it is not part of a multi-selection.
pub(crate) fn targets<'a>(project: &'a Project, selection: &'a BTreeSet<String>, primary: &'a str) -> impl Iterator<Item = &'a Item> {
    let many = selection.len() > 1 && selection.contains(primary);
    project.tracks.iter().filter(|track| !track.locked).flat_map(|track| &track.items)
        .filter(move |item| if many { selection.contains(&item.id) } else { item.id == primary })
}

/// `f` maps each target's current effect value (null when absent) to its new value, or None to
/// leave it. Every change is in one batch: one undo step.
pub(crate) fn effect_map(project: &Project, selection: &BTreeSet<String>, primary: &str, root: Root, effect: &str,
    f: impl Fn(&Value) -> Option<Value>) -> Op
{
    let mut ops = Vec::new();
    for item in targets(project, selection, primary) {
        let Some((key, fx)) = fx_json(item, root) else { continue };
        let current = &fx[effect];
        let Some(next) = f(current).filter(|next| next != current) else { continue };
        let patch = |value: Value| Op::Patch { item: item.id.clone(), set: json!({key: {"fx": {effect: value}}}) };
        if current.is_object() && next.is_object() {
            // A merge patch keeps keys the new value lacks (a rect's roundness on an ellipse), so clear first.
            ops.push(patch(Value::Null));
        }
        ops.push(patch(next));
    }
    Op::Batch { ops }
}

fn pointer(keys: &[&str]) -> String {
    keys.iter().map(|key| format!("/{key}")).collect()
}

/// `current` with `leaf` set to `value`, or None when the clip has no such leaf. A leaf inside a
/// tagged value (a chroma or luma key, a mask shape) changes only values of the primary's kind.
fn set_leaf(current: &Value, primary: &Value, leaf: &[&str], value: &Value) -> Option<Value> {
    if value.is_null() || current.is_null() {
        return None;
    }
    for depth in 0..leaf.len() {
        let kind = |v: &Value| v.pointer(&pointer(&leaf[..depth])).and_then(|v| v.get("type")).cloned();
        if kind(current) != kind(primary) {
            return None;
        }
    }
    let mut next = current.clone();
    if let [key] = leaf && let Some(fields) = next.as_object_mut() {
        // A field at its default is not saved, so it can be missing here.
        fields.insert((*key).to_owned(), value.clone());
    } else {
        *next.pointer_mut(&pointer(leaf))? = value.clone();
    }
    Some(next)
}

/// One field changed on every selected clip that has the effect, as one undo step. A path that
/// ends at the effect (`pan`, `logInput`) sets the whole value.
pub(crate) fn field_edit(project: &Project, selection: &BTreeSet<String>, primary: &str, path: &[&str], set: &Value) -> Op {
    let (Some(root), Some(&effect)) = (Root::of(path), path.get(2)) else { return Op::Batch { ops: Vec::new() } };
    let mut value = path.iter().fold(set, |value, key| &value[*key]).clone();
    if path.last() == Some(&"color") && let Some(hex) = value.as_str().filter(|hex| hex.len() == 9 && hex.is_ascii()) {
        // The renderer reads #RRGGBB; the picker adds alpha when it is not opaque.
        value = json!(&hex[..7]);
    }
    let leaf = &path[3..];
    if leaf.is_empty() {
        return effect_map(project, selection, primary, root, effect, |_| Some(value.clone()));
    }
    let primary_value = plastic_core::ops::find(project, primary)
        .and_then(|(t, i)| fx_json(&project.tracks[t].items[i], root))
        .map_or(Value::Null, |(_, fx)| fx[effect].clone());
    effect_map(project, selection, primary, root, effect, |current| set_leaf(current, &primary_value, leaf, &value))
}

/// Turns an effect on with `on` or off. A clip that already has an effect of that kind keeps its settings.
pub(crate) fn toggle(current: &Value, on: Option<&Value>) -> Option<Value> {
    let kind = |v: &Value| (v.get("type").cloned(), v.pointer("/shape/type").cloned());
    match on {
        None => (!current.is_null()).then_some(Value::Null),
        Some(value) if !current.is_null() && (current == value || (value.is_object() && kind(current) == kind(value))) => None,
        Some(value) => Some(value.clone()),
    }
}

/// The mask with a `kind` shape ("rect" or "ellipse"). It keeps its feather, expand, invert, track and box.
pub(crate) fn mask_shape(current: &Value, kind: &str) -> Option<Value> {
    if current.pointer("/shape/type").and_then(Value::as_str) == Some(kind) {
        return None;
    }
    let mut mask = if current.is_object() {
        current.clone()
    } else {
        json!(Mask { shape: Shape::Ellipse { x: 0.5, y: 0.5, w: 0.5, h: 0.5 }, feather: 20., expand: 0., invert: false, track: None, path: Vec::new() })
    };
    let old = mask["shape"].clone();
    let n = |key: &str| old[key].as_f64().unwrap_or(0.5);
    let (x, y, w, h) = (n("x"), n("y"), n("w"), n("h"));
    mask["shape"] = match kind {
        "rect" => json!(Shape::Rect { x, y, w, h, roundness: 0. }),
        _ => json!(Shape::Ellipse { x, y, w, h }),
    };
    Some(mask)
}

/// The settings an effect starts with when it is switched on.
pub(crate) fn default_effect(project: &Project, effect: &str) -> Value {
    match effect {
        "keyer" => json!(Key::Chroma { color: "#00B140".into(), tolerance: 0.25, softness: 0.08, spill: 0.6 }),
        "denoise" => json!(Amount { amount: 0.4 }),
        "sharpen" => json!(Sharpen { amount: 0.6, radius: 1.5 }),
        "directionalBlur" => json!(DirBlur { amount: 12., angle: 90. }),
        "deflicker" => json!(Amount { amount: 1. }),
        "faceBlur" => json!(FaceBlur { amount: 30., expand: 1.3, style: FaceBlurStyle::Blur }),
        "lensCorrection" => json!(Lens { k1: -0.1, k2: 0. }),
        "cornerPin" => {
            // Design pixels from the frame centre: the frame is 1080 tall.
            let w = 540. * f64::from(project.canvas.width) / f64::from(project.canvas.height.max(1));
            json!(CornerPin { corners: [[-w, -540.], [w, -540.], [w, 540.], [-w, 540.]] })
        }
        "motionBlur" => json!(MotionBlur { shutter: 0.5 }),
        "dropShadow" => json!(Shadow { color: "#000000".into(), opacity: 0.6, distance: 12., angle: 135., blur: 18. }),
        "stroke" => json!(Stroke { color: "#FFFFFF".into(), width: 4. }),
        "shake" => json!(Shake { amount: 12., frequency: 8., rotation: 0.6, decay: 0., seed: 0., offset: 0. }),
        "echo" => json!(Echo { count: 3, delay: 0.08, decay: 0.6, mode: EchoMode::Front }),
        "posterizeTime" => json!(PosterizeTime { fps: 12. }),
        "tilt" => json!(Tilt { x: 6., y: 20., perspective: 1.5 }),
        "stretch" => json!(Stretch { x: 1.2, y: 1. }),
        "glow" => json!(Glow { color: "#FFD27A".into(), radius: 20., intensity: 0.8 }),
        _ => Value::Null,
    }
}

/// The pro effects an item uses, for the timeline badge.
pub(crate) fn names(item: &Item) -> Vec<&'static str> {
    let mut out = Vec::new();
    if let Some(look) = crate::panels::look_of(item) {
        let fx = &look.fx;
        for (on, name) in [
            (fx.log_input.is_some(), "Log input"), (fx.keyer.is_some(), "Key"), (fx.mask.is_some(), "Mask"),
            (fx.secondary.is_some(), "Secondary grade"), (fx.denoise.is_some(), "Denoise"), (fx.sharpen.is_some(), "Sharpen"),
            (fx.directional_blur.is_some(), "Directional blur"), (fx.lens_correction.is_some(), "Lens correction"),
            (fx.corner_pin.is_some(), "Corner pin"), (fx.drop_shadow.is_some(), "Drop shadow"), (fx.stroke.is_some(), "Stroke"),
            (fx.glow.is_some(), "Glow"), (fx.motion_blur.is_some(), "Motion blur"), (fx.deflicker.is_some(), "Deflicker"),
            (fx.face_blur.is_some(), "Face blur"), (fx.pin.is_some(), "Pin"),
            (fx.shake.is_some(), "Shake"), (fx.echo.is_some(), "Echo"), (fx.posterize_time.is_some(), "Posterize time"),
            (fx.tilt.is_some(), "Tilt"), (fx.stretch.is_some(), "Stretch"), (fx.track_matte.is_some(), "Track matte"),
        ] {
            if on { out.push(name); }
        }
    }
    if let Some(speed) = crate::fx_sound::speed_of(item) {
        if speed.ramp.is_some() { out.push("Speed ramp"); }
        if !speed.interpolation.is_nearest() { out.push("Interpolation"); }
    }
    if let Some((_, _, gain, _)) = item.content.sound() {
        let fx = gain.fx;
        for (on, name) in [
            (fx.pan != 0., "Pan"), (!fx.eq.is_empty(), "EQ"), (fx.de_esser.is_some(), "De-esser"),
            (fx.duck.is_some(), "Duck"), (fx.volume_keyframes.is_some(), "Volume keyframes"),
            (fx.reverb.is_some(), "Reverb"), (fx.delay.is_some(), "Delay"), (fx.low_pass_keyframes.is_some(), "Low-pass sweep"),
        ] {
            if on { out.push(name); }
        }
    }
    out
}

pub(crate) fn field(label: &'static str, value: f64, step: f64, min: f64, max: f64, path: &'static [&'static str]) -> Field {
    Field { label, value, step, min, max, path }
}

pub(crate) fn label_cell(label: &'static str) -> Div {
    div().w(px(72.)).flex_none().line_height(t::ui(13.)).text_color(rgb(t::SECONDARY)).child(label)
}

/// A line for a setting the Inspector shows but does not edit.
pub(crate) fn note_row(label: &'static str, text: impl Into<gpui::SharedString>) -> Div {
    flex_row().min_h(px(24.)).gap(px(t::MD)).child(label_cell(label)).child(meta_text(text).flex_1().min_w(px(0.)))
}

pub(crate) fn effect_action(root: Root, effect: &'static str, f: impl Fn(&Project, &Value) -> Option<Value> + 'static) -> Action {
    Rc::new(move |this: &mut Preview| {
        let Some(primary) = this.selected.clone() else { return };
        let op = effect_map(&this.project, &this.selection, &primary, root, effect, |current| f(&this.project, current));
        this.edit_with_selection(op, true);
    })
}

fn toggle_action(root: Root, effect: &'static str, on: bool) -> Action {
    effect_action(root, effect, move |project, current| toggle(current, on.then(|| default_effect(project, effect)).as_ref()))
}

fn set_action(effect: &'static str, value: Value) -> Action {
    effect_action(Root::Look, effect, move |_, current| toggle(current, (!value.is_null()).then_some(&value)))
}

fn mask_action(kind: &'static str) -> Action {
    effect_action(Root::Look, "mask", move |_, current| mask_shape(current, kind))
}

impl Preview {
    pub(crate) fn fx_disabled(&self, item: &Item) -> bool {
        self.read_only() || editing::track_locked(&self.project, &item.id)
    }

    /// A row of mutually exclusive buttons, like Stabilize's Mode row. A row right under its
    /// section heading leaves out the label, so three or four buttons fit on one line.
    pub(crate) fn choice_row(&self, label: Option<&'static str>, choices: Vec<(&'static str, &'static str, bool, Action)>,
        disabled: bool, cx: &Context<Self>) -> Div
    {
        let mut group = flex_row().flex_1().min_w(px(0.)).flex_wrap().gap(px(3.));
        for (id, name, active, action) in choices {
            group = group.child(self.stabilize_button(id, name, active, disabled, cx, move |this| action(this)));
        }
        flex_row().min_h(px(32.)).gap(px(t::MD)).children(label.map(label_cell)).child(group)
    }

    /// Buttons that switch effects on and off, like the Effects section's buttons.
    pub(crate) fn chip_row(&self, chips: Vec<(&'static str, &'static str, bool, Option<&'static str>, Action)>,
        disabled: bool, cx: &Context<Self>) -> Div
    {
        let mut row = flex_row().flex_wrap().gap(px(3.)).py(px(t::XS));
        for (id, name, active, blocked, action) in chips {
            let button = self.stabilize_button(id, name, active, disabled || blocked.is_some(), cx, move |this| action(this));
            row = row.child(match blocked { Some(why) => button.tooltip(t::tip(why)), None => button });
        }
        row
    }

    /// An On/Off button for a true/false setting at `path`.
    pub(crate) fn flag_row(&self, label: &'static str, id: &'static str, on: bool, path: &'static [&'static str],
        disabled: bool, cx: &Context<Self>) -> Div
    {
        let set = nested(path, json!(!on));
        flex_row().min_h(px(32.)).gap(px(t::MD)).child(label_cell(label))
            .child(self.stabilize_button(id, if on { "On" } else { "Off" }, on, disabled, cx, move |this| {
                if let Some(primary) = this.selected.clone() {
                    this.edit_inspector_property(&primary, path, set.clone());
                }
            }))
    }

    /// The Clip tab's pro-effect sections for video and image clips. Each shows one row while its effects are off.
    pub(crate) fn fx_sections(&self, item: &Item, cx: &mut Context<Self>) -> Vec<Div> {
        let fx = match &item.content {
            Content::Video { look, .. } | Content::Image { look, .. } => &look.fx,
            _ => return Vec::new(),
        };
        let disabled = self.fx_disabled(item);
        let video = matches!(item.content, Content::Video { .. });
        vec![
            self.key_section(item, fx, disabled, cx),
            self.mask_section(item, fx, disabled, cx),
            self.detail_section(item, fx, video, disabled, cx),
            self.style_section(item, fx, disabled, cx),
            self.distort_section(item, fx, disabled, cx),
            self.motion_section(item, fx, disabled, cx),
            self.input_section(fx, disabled, cx),
        ]
    }

    fn key_section(&self, item: &Item, fx: &ClipFx, disabled: bool, cx: &mut Context<Self>) -> Div {
        let kind = match &fx.keyer { None => "off", Some(Key::Chroma { .. }) => "chroma", Some(Key::Luma { .. }) => "luma" };
        let luma = json!(Key::Luma { low: 0., high: 0.25, softness: 0.05, invert: false });
        let mut section = crate::panels::section("Key").child(self.chrome.measured.mark(format!("fx_key_state:{kind}")))
            .child(self.choice_row(None, vec![
                ("fx_key_off", "Off", kind == "off", set_action("keyer", Value::Null)),
                ("fx_key_chroma", "Chroma", kind == "chroma", set_action("keyer", default_effect(&self.project, "keyer"))),
                ("fx_key_luma", "Luma", kind == "luma", set_action("keyer", luma)),
            ], disabled, cx));
        match &fx.keyer {
            Some(Key::Chroma { color, tolerance, softness, spill }) => {
                section = section
                    .child(self.style_colour(item, "Key colour", "fx_key_color", Some(color.as_str()), &["look", "fx", "keyer", "color"], cx))
                    .child(self.numeric_row(item, field("Tolerance", *tolerance, 0.01, 0., 1., &["look", "fx", "keyer", "tolerance"]), "fx_key_tolerance", true, cx))
                    .child(self.numeric_row(item, field("Softness", *softness, 0.01, 0., 1., &["look", "fx", "keyer", "softness"]), "fx_key_softness", true, cx))
                    .child(self.numeric_row(item, field("Spill", *spill, 0.05, 0., 1., &["look", "fx", "keyer", "spill"]), "fx_key_spill", true, cx));
            }
            Some(Key::Luma { low, high, softness, invert }) => {
                section = section
                    .child(self.numeric_row(item, field("Low", *low, 0.01, 0., *high, &["look", "fx", "keyer", "low"]), "fx_key_low", true, cx))
                    .child(self.numeric_row(item, field("High", *high, 0.01, *low, 1., &["look", "fx", "keyer", "high"]), "fx_key_high", true, cx))
                    .child(self.numeric_row(item, field("Softness", *softness, 0.01, 0., 1., &["look", "fx", "keyer", "softness"]), "fx_key_softness", true, cx))
                    .child(self.flag_row("Invert", "fx_key_invert", *invert, &["look", "fx", "keyer", "invert"], disabled, cx));
            }
            None => {}
        }
        if fx.secondary.is_some() {
            section = section.child(note_row("Secondary", "A secondary grade is set. Edit it in TSX or with plastic fx set."));
        }
        section
    }

    fn mask_section(&self, item: &Item, fx: &ClipFx, disabled: bool, cx: &mut Context<Self>) -> Div {
        let kind = match fx.mask.as_ref().map(|mask| &mask.shape) {
            None => "off",
            Some(Shape::Rect { .. }) => "rect",
            Some(Shape::Ellipse { .. }) => "ellipse",
            Some(Shape::Polygon { .. }) => "polygon",
        };
        let mut section = crate::panels::section("Mask").child(self.chrome.measured.mark(format!("fx_mask_state:{kind}")))
            .child(self.choice_row(None, vec![
                ("fx_mask_off", "Off", kind == "off", set_action("mask", Value::Null)),
                ("fx_mask_rect", "Rectangle", kind == "rect", mask_action("rect")),
                ("fx_mask_ellipse", "Ellipse", kind == "ellipse", mask_action("ellipse")),
            ], disabled, cx));
        let Some(mask) = &fx.mask else { return section };
        match &mask.shape {
            Shape::Rect { x, y, w, h, .. } | Shape::Ellipse { x, y, w, h } => {
                for (label, value, path, id) in [
                    ("Centre X", *x, &["look", "fx", "mask", "shape", "x"][..], "fx_mask_x"),
                    ("Centre Y", *y, &["look", "fx", "mask", "shape", "y"][..], "fx_mask_y"),
                    ("Width", *w, &["look", "fx", "mask", "shape", "w"][..], "fx_mask_w"),
                    ("Height", *h, &["look", "fx", "mask", "shape", "h"][..], "fx_mask_h"),
                ] {
                    let (min, max) = if matches!(label, "Width" | "Height") { (0.01, 2.) } else { (-1., 2.) };
                    section = section.child(self.numeric_row(item, field(label, value, 0.01, min, max, path), id, false, cx));
                }
            }
            Shape::Polygon { points } => {
                section = section.child(note_row("Shape", format!("Polygon, {} points. Edit it in TSX or with plastic fx set.", points.len())));
            }
        }
        if let Shape::Rect { roundness, .. } = &mask.shape {
            section = section.child(self.numeric_row(item, field("Roundness", *roundness, 0.05, 0., 1., &["look", "fx", "mask", "shape", "roundness"]), "fx_mask_roundness", true, cx));
        }
        section = section
            .child(self.numeric_row(item, field("Feather", mask.feather, 2., 0., 400., &["look", "fx", "mask", "feather"]), "fx_mask_feather", false, cx))
            .child(self.numeric_row(item, field("Expand", mask.expand, 2., -400., 400., &["look", "fx", "mask", "expand"]), "fx_mask_expand", false, cx))
            .child(self.flag_row("Invert", "fx_mask_invert", mask.invert, &["look", "fx", "mask", "invert"], disabled, cx));
        if let Some(track) = mask.track {
            section = section.child(note_row("Tracking", format!("Follows a point tracked from {:.2} s.", track.at.secs())));
        }
        section
    }

    fn detail_section(&self, item: &Item, fx: &ClipFx, video: bool, disabled: bool, cx: &mut Context<Self>) -> Div {
        let mut chips = vec![
            ("fx_denoise", "Denoise", fx.denoise.is_some(), None, toggle_action(Root::Look, "denoise", fx.denoise.is_none())),
            ("fx_sharpen", "Sharpen", fx.sharpen.is_some(), None, toggle_action(Root::Look, "sharpen", fx.sharpen.is_none())),
            ("fx_directional_blur", "Directional blur", fx.directional_blur.is_some(), None,
                toggle_action(Root::Look, "directionalBlur", fx.directional_blur.is_none())),
        ];
        if video {
            chips.push(("fx_deflicker", "Deflicker", fx.deflicker.is_some(), None, toggle_action(Root::Look, "deflicker", fx.deflicker.is_none())));
            chips.push(("fx_face_blur", "Face blur", fx.face_blur.is_some(), None, toggle_action(Root::Look, "faceBlur", fx.face_blur.is_none())));
        }
        let mut section = crate::panels::section("Detail").child(self.chip_row(chips, disabled, cx));
        if let Some(denoise) = fx.denoise {
            section = section.child(self.numeric_row(item, field("Denoise", denoise.amount, 0.05, 0., 1., &["look", "fx", "denoise", "amount"]), "fx_denoise_amount", true, cx));
        }
        if let Some(sharpen) = fx.sharpen {
            section = section
                .child(self.numeric_row(item, field("Sharpen", sharpen.amount, 0.05, 0., 1., &["look", "fx", "sharpen", "amount"]), "fx_sharpen_amount", true, cx))
                .child(self.numeric_row(item, field("Sharpen radius", sharpen.radius, 0.25, 0.25, 10., &["look", "fx", "sharpen", "radius"]), "fx_sharpen_radius", false, cx));
        }
        if let Some(blur) = fx.directional_blur {
            section = section
                .child(self.numeric_row(item, field("Blur length", blur.amount, 1., 0., 200., &["look", "fx", "directionalBlur", "amount"]), "fx_directional_blur_amount", false, cx))
                .child(self.numeric_row(item, field("Blur angle", blur.angle, 5., -180., 180., &["look", "fx", "directionalBlur", "angle"]), "fx_directional_blur_angle", false, cx));
        }
        if let Some(deflicker) = fx.deflicker {
            section = section.child(self.numeric_row(item, field("Deflicker", deflicker.amount, 0.05, 0., 1., &["look", "fx", "deflicker", "amount"]), "fx_deflicker_amount", true, cx));
        }
        if let Some(face) = fx.face_blur {
            let pixelate = face.style == FaceBlurStyle::Pixelate;
            section = section
                .child(self.numeric_row(item, field("Face blur", face.amount, 1., 0., 100., &["look", "fx", "faceBlur", "amount"]), "fx_face_blur_amount", false, cx))
                .child(self.numeric_row(item, field("Box scale", face.expand, 0.05, 0.5, 3., &["look", "fx", "faceBlur", "expand"]), "fx_face_blur_expand", false, cx))
                .child(self.choice_row(Some("Style"), vec![
                    ("fx_face_blur_blur", "Blur", !pixelate, style_action("blur")),
                    ("fx_face_blur_pixelate", "Pixelate", pixelate, style_action("pixelate")),
                ], disabled, cx));
        }
        section
    }

    fn style_section(&self, item: &Item, fx: &ClipFx, disabled: bool, cx: &mut Context<Self>) -> Div {
        let mut section = crate::panels::section("Style").child(self.chip_row(vec![
            ("fx_drop_shadow", "Shadow", fx.drop_shadow.is_some(), None, toggle_action(Root::Look, "dropShadow", fx.drop_shadow.is_none())),
            ("fx_stroke", "Stroke", fx.stroke.is_some(), None, toggle_action(Root::Look, "stroke", fx.stroke.is_none())),
            ("fx_glow", "Glow", fx.glow.is_some(), None, toggle_action(Root::Look, "glow", fx.glow.is_none())),
        ], disabled, cx));
        if let Some(shadow) = &fx.drop_shadow {
            section = section
                .child(self.style_colour(item, "Shadow colour", "fx_shadow_color", Some(shadow.color.as_str()), &["look", "fx", "dropShadow", "color"], cx))
                .child(self.numeric_row(item, field("Opacity", shadow.opacity, 0.05, 0., 1., &["look", "fx", "dropShadow", "opacity"]), "fx_shadow_opacity", true, cx))
                .child(self.numeric_row(item, field("Distance", shadow.distance, 1., 0., 200., &["look", "fx", "dropShadow", "distance"]), "fx_shadow_distance", false, cx))
                .child(self.numeric_row(item, field("Light angle", shadow.angle, 5., -180., 360., &["look", "fx", "dropShadow", "angle"]), "fx_shadow_angle", false, cx))
                .child(self.numeric_row(item, field("Shadow blur", shadow.blur, 1., 0., 200., &["look", "fx", "dropShadow", "blur"]), "fx_shadow_blur", false, cx));
        }
        if let Some(stroke) = &fx.stroke {
            section = section
                .child(self.style_colour(item, "Stroke colour", "fx_stroke_color", Some(stroke.color.as_str()), &["look", "fx", "stroke", "color"], cx))
                .child(self.numeric_row(item, field("Thickness", stroke.width, 1., 0., 100., &["look", "fx", "stroke", "width"]), "fx_stroke_width", false, cx));
        }
        if let Some(glow) = &fx.glow {
            section = section
                .child(self.style_colour(item, "Glow colour", "fx_glow_color", Some(glow.color.as_str()), &["look", "fx", "glow", "color"], cx))
                .child(self.numeric_row(item, field("Glow radius", glow.radius, 1., 0., 200., &["look", "fx", "glow", "radius"]), "fx_glow_radius", false, cx))
                .child(self.numeric_row(item, field("Intensity", glow.intensity, 0.05, 0., 2., &["look", "fx", "glow", "intensity"]), "fx_glow_intensity", true, cx));
        }
        section
    }

    fn distort_section(&self, item: &Item, fx: &ClipFx, disabled: bool, cx: &mut Context<Self>) -> Div {
        const CONFLICT: &str = "Turn off the others first: only one of Corner pin, Motion blur and Tilt works at a time";
        let (pin, blur, tilt) = (fx.corner_pin.is_some(), fx.motion_blur.is_some(), fx.tilt.is_some());
        let blocked = |on: bool, others: bool| (!on && others).then_some(CONFLICT);
        let mut section = crate::panels::section("Distort").child(self.chip_row(vec![
            ("fx_lens", "Lens correction", fx.lens_correction.is_some(), None,
                toggle_action(Root::Look, "lensCorrection", fx.lens_correction.is_none())),
            ("fx_corner_pin", "Corner pin", pin, blocked(pin, blur || tilt),
                toggle_action(Root::Look, "cornerPin", fx.corner_pin.is_none())),
            ("fx_motion_blur", "Motion blur", blur, blocked(blur, pin || tilt),
                toggle_action(Root::Look, "motionBlur", fx.motion_blur.is_none())),
            ("fx_tilt", "Tilt", tilt, blocked(tilt, pin || blur), toggle_action(Root::Look, "tilt", !tilt)),
            ("fx_stretch", "Stretch", fx.stretch.is_some(), None, toggle_action(Root::Look, "stretch", fx.stretch.is_none())),
        ], disabled, cx));
        if let Some(lens) = fx.lens_correction {
            section = section
                .child(self.numeric_row(item, field("K1", lens.k1, 0.01, -1., 1., &["look", "fx", "lensCorrection", "k1"]), "fx_lens_k1", true, cx))
                .child(self.numeric_row(item, field("K2", lens.k2, 0.01, -1., 1., &["look", "fx", "lensCorrection", "k2"]), "fx_lens_k2", true, cx));
        }
        if let Some(pin) = fx.corner_pin {
            const CORNERS: [(&str, &str, &[&str], &[&str]); 4] = [
                ("TL X", "TL Y", &["look", "fx", "cornerPin", "corners", "0", "0"], &["look", "fx", "cornerPin", "corners", "0", "1"]),
                ("TR X", "TR Y", &["look", "fx", "cornerPin", "corners", "1", "0"], &["look", "fx", "cornerPin", "corners", "1", "1"]),
                ("BR X", "BR Y", &["look", "fx", "cornerPin", "corners", "2", "0"], &["look", "fx", "cornerPin", "corners", "2", "1"]),
                ("BL X", "BL Y", &["look", "fx", "cornerPin", "corners", "3", "0"], &["look", "fx", "cornerPin", "corners", "3", "1"]),
            ];
            const IDS: [[&str; 2]; 4] = [["fx_pin_0_x", "fx_pin_0_y"], ["fx_pin_1_x", "fx_pin_1_y"], ["fx_pin_2_x", "fx_pin_2_y"], ["fx_pin_3_x", "fx_pin_3_y"]];
            section = section.child(meta_text("Top-left, top-right, bottom-right and bottom-left corners, from the frame centre."));
            for (n, (x_label, y_label, x_path, y_path)) in CORNERS.into_iter().enumerate() {
                section = section
                    .child(self.numeric_row(item, field(x_label, pin.corners[n][0], 10., -8000., 8000., x_path), IDS[n][0], false, cx))
                    .child(self.numeric_row(item, field(y_label, pin.corners[n][1], 10., -8000., 8000., y_path), IDS[n][1], false, cx));
            }
        }
        if let Some(blur) = fx.motion_blur {
            section = section.child(self.numeric_row(item, field("Shutter", blur.shutter, 0.05, 0., 1., &["look", "fx", "motionBlur", "shutter"]), "fx_motion_blur_shutter", true, cx));
        }
        if let Some(tilt) = fx.tilt {
            section = section
                .child(self.numeric_row(item, field("Tilt X", tilt.x, 1., -85., 85., &["look", "fx", "tilt", "x"]), "fx_tilt_x", true, cx))
                .child(self.numeric_row(item, field("Tilt Y", tilt.y, 1., -85., 85., &["look", "fx", "tilt", "y"]), "fx_tilt_y", true, cx))
                .child(self.numeric_row(item, field("Perspective", tilt.perspective, 0.1, 0.5, 20., &["look", "fx", "tilt", "perspective"]), "fx_tilt_perspective", false, cx));
        }
        if let Some(stretch) = fx.stretch {
            section = section
                .child(self.numeric_row(item, field("Width", stretch.x, 0.05, 0.05, 10., &["look", "fx", "stretch", "x"]), "fx_stretch_x", false, cx))
                .child(self.numeric_row(item, field("Height", stretch.y, 0.05, 0.05, 10., &["look", "fx", "stretch", "y"]), "fx_stretch_y", false, cx));
        }
        if let Some(pin) = &fx.pin {
            section = section.child(note_row("Pin", format!("Follows a point on {}. Edit it in TSX or with plastic track.", pin.clip)));
        }
        section
    }

    fn motion_section(&self, item: &Item, fx: &ClipFx, disabled: bool, cx: &mut Context<Self>) -> Div {
        let mut section = crate::panels::section("Movement").child(self.chip_row(vec![
            ("fx_shake", "Shake", fx.shake.is_some(), None, toggle_action(Root::Look, "shake", fx.shake.is_none())),
            ("fx_echo", "Echo", fx.echo.is_some(), None, toggle_action(Root::Look, "echo", fx.echo.is_none())),
            ("fx_posterize", "Posterize time", fx.posterize_time.is_some(), None,
                toggle_action(Root::Look, "posterizeTime", fx.posterize_time.is_none())),
        ], disabled, cx));
        if let Some(shake) = fx.shake {
            section = section
                .child(self.numeric_row(item, field("Shake", shake.amount, 1., 0., 400., &["look", "fx", "shake", "amount"]), "fx_shake_amount", false, cx))
                .child(self.numeric_row(item, field("Per second", shake.frequency, 1., 0., 60., &["look", "fx", "shake", "frequency"]), "fx_shake_frequency", false, cx))
                .child(self.numeric_row(item, field("Shake turn", shake.rotation, 0.1, 0., 45., &["look", "fx", "shake", "rotation"]), "fx_shake_rotation", false, cx))
                .child(self.numeric_row(item, field("Stops after", shake.decay, 0.1, 0., 60., &["look", "fx", "shake", "decay"]), "fx_shake_decay", false, cx))
                .child(meta_text("0 keeps shaking."));
        }
        if let Some(echo) = fx.echo {
            section = section
                .child(self.numeric_row(item, field("Copies", echo.count.into(), 1., 1., 8., &["look", "fx", "echo", "count"]), "fx_echo_count", false, cx))
                .child(self.numeric_row(item, field("Copy delay", echo.delay, 0.01, 0.01, 5., &["look", "fx", "echo", "delay"]), "fx_echo_delay", false, cx))
                .child(self.numeric_row(item, field("Copy opacity", echo.decay, 0.05, 0., 1., &["look", "fx", "echo", "decay"]), "fx_echo_decay", true, cx))
                .child(self.choice_row(Some("Draw"), [("fx_echo_front", "In front", EchoMode::Front), ("fx_echo_behind", "Behind", EchoMode::Behind),
                    ("fx_echo_lighten", "Light trails", EchoMode::Lighten)].into_iter().map(|(id, name, mode)| {
                        let action = effect_action(Root::Look, "echo", move |_, current| set_leaf(current, current, &["mode"], &json!(mode)));
                        (id, name, echo.mode == mode, action)
                    }).collect(), disabled, cx));
        }
        if let Some(posterize) = fx.posterize_time {
            section = section.child(self.numeric_row(item, field("Frame rate", posterize.fps, 1., 0.5, 120., &["look", "fx", "posterizeTime", "fps"]), "fx_posterize_fps", false, cx));
        }
        section
    }

    fn input_section(&self, fx: &ClipFx, disabled: bool, cx: &mut Context<Self>) -> Div {
        let log = |value: LogInput| json!(value);
        let current = fx.log_input;
        crate::panels::section("Input").child(self.choice_row(None, vec![
            ("fx_log_none", "None", current.is_none(), set_action("logInput", Value::Null)),
            ("fx_log_slog3", "S-Log3", current == Some(LogInput::SLog3), set_action("logInput", log(LogInput::SLog3))),
            ("fx_log_vlog", "V-Log", current == Some(LogInput::VLog), set_action("logInput", log(LogInput::VLog))),
            ("fx_log_apple", "Apple Log", current == Some(LogInput::AppleLog), set_action("logInput", log(LogInput::AppleLog))),
        ], disabled, cx))
    }

    /// Proof state for the pro-effect controls: what they show for the selected clip.
    pub(crate) fn fx_proof_state(&self) -> Value {
        let item = self.selected_item();
        json!({
            "item": item.map(|item| &item.id),
            "look": item.and_then(|item| fx_json(item, Root::Look)).map(|(_, fx)| fx),
            "sound": item.and_then(|item| fx_json(item, Root::Sound)).map(|(_, fx)| fx),
            "speed": item.and_then(crate::fx_sound::speed_of),
            "badge": item.map(names),
            "hold": self.fx.hold,
        })
    }
}

fn style_action(style: &'static str) -> Action {
    effect_action(Root::Look, "faceBlur", move |_, current| {
        let mut next = current.clone();
        *next.pointer_mut("/style")? = json!(style);
        Some(next)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use plastic_core::ops;

    pub(crate) fn project() -> Project {
        let clip = |id: &str, start: i64| json!({
            "id": id, "name": id, "type": "video", "media": "cam", "start": start, "end": start + 705600000,
            "src_in": 0, "look": plastic_core::model::Look::default(),
            "audio": {"volume": 100},
        });
        serde_json::from_value(json!({
            "id": "p", "name": "p", "canvas": {"width": 1920, "height": 1080, "fps": 30, "sample_rate": 48000},
            "media": {
                "cam": {"name": "cam", "path": "cam.mp4", "type": "video", "width": 1920, "height": 1080, "duration": 705600000_i64 * 4, "has_audio": true},
                "still": {"name": "still", "path": "still.png", "type": "image", "width": 640, "height": 360},
            },
            "tracks": [
                {"id": "v1", "name": "V1", "kind": "video", "visible": true, "muted": false, "locked": false, "solo": false, "items": [
                    clip("a", 0), clip("b", 705600000),
                    {"id": "img", "name": "img", "type": "image", "media": "still", "start": 705600000 * 2, "end": 705600000 * 3,
                        "look": plastic_core::model::Look::default()},
                ]},
                {"id": "v2", "name": "V2", "kind": "video", "visible": true, "muted": false, "locked": true, "solo": false, "items": [
                    clip("locked", 0),
                ]},
            ],
        })).unwrap()
    }

    pub(crate) fn select(ids: &[&str]) -> BTreeSet<String> { ids.iter().map(|id| id.to_string()).collect() }

    /// Applies `op` the way the editor commits an edit and checks that one undo restores `project`.
    pub(crate) fn commit(project: &Project, op: &Op) -> Project {
        let mut current = project.clone();
        let mut selected = None;
        let (mut history, mut future) = (Vec::new(), Vec::new());
        let next = prepare_project_edit(&current, op).unwrap();
        assert!(commit_project_edit(&mut current, &mut selected, &mut history, &mut future, next), "the edit changed nothing");
        assert_eq!(history.len(), 1, "one edit is one undo step");
        let edited = current.clone();
        assert!(commit_history(&mut current, &mut selected, &mut history, &mut future));
        assert_eq!(&current, project, "undo restores the project");
        assert!(commit_history(&mut current, &mut selected, &mut future, &mut history));
        assert_eq!(current, edited, "redo replays the edit");
        edited
    }

    pub(crate) fn fx(project: &Project, id: &str) -> Value {
        let (t, i) = ops::find(project, id).unwrap();
        fx_json(&project.tracks[t].items[i], Root::Look).unwrap().1
    }

    fn set(path: &'static [&'static str], value: Value) -> Value { nested(path, value) }

    #[test]
    fn key_choice_and_fields_write_look_fx_keyer() {
        let base = project();
        let chroma = default_effect(&base, "keyer");
        let on = commit(&base, &effect_map(&base, &select(&["a", "b", "img", "locked"]), "a", Root::Look, "keyer",
            |c| toggle(c, Some(&chroma))));
        for id in ["a", "b", "img"] {
            assert_eq!(fx(&on, id), json!({"keyer": {"type": "chroma", "color": "#00B140", "tolerance": 0.25, "softness": 0.08, "spill": 0.6}}));
        }
        assert_eq!(fx(&on, "locked"), json!({}), "locked tracks are skipped");
        let field = field("Tolerance", 0.25, 0.01, 0., 1., &["look", "fx", "keyer", "tolerance"]);
        let tighter = commit(&on, &field_edit(&on, &select(&["a"]), "a", field.path, &field.patch(field.offset(2.))));
        assert_eq!(fx(&tighter, "a")["keyer"]["tolerance"], json!(0.27));
        assert_eq!(fx(&tighter, "b")["keyer"]["tolerance"], json!(0.25), "a single selection edits one clip");
        let picked = commit(&tighter, &field_edit(&tighter, &select(&["a"]), "a", &["look", "fx", "keyer", "color"],
            &crate::u6d_picker::style_color_patch(&["look", "fx", "keyer", "color"], "#FF00FF80").unwrap()));
        assert_eq!(fx(&picked, "a")["keyer"]["color"], json!("#FF00FF"), "alpha is dropped for the renderer");
        assert_eq!(field_edit(&picked, &select(&["a"]), "a", &["look", "fx", "keyer", "color"],
            &json!({"look": {"fx": {"keyer": {"color": null}}}})), Op::Batch { ops: Vec::new() }, "a key colour cannot be cleared");
        let luma = json!(Key::Luma { low: 0., high: 0.25, softness: 0.05, invert: false });
        let mixed = commit(&picked, &effect_map(&picked, &select(&["b"]), "b", Root::Look, "keyer", |c| toggle(c, Some(&luma))));
        assert_eq!(fx(&mixed, "b"), json!({"keyer": {"type": "luma", "low": 0.0, "high": 0.25, "softness": 0.05, "invert": false}}));
        // A chroma field on a mixed selection changes only the chroma keys.
        let spill = commit(&mixed, &field_edit(&mixed, &select(&["a", "b"]), "a", &["look", "fx", "keyer", "spill"],
            &json!({"look": {"fx": {"keyer": {"spill": 0.2}}}})));
        assert_eq!(fx(&spill, "a")["keyer"]["spill"], json!(0.2));
        assert_eq!(fx(&spill, "b"), fx(&mixed, "b"));
        let invert = commit(&spill, &field_edit(&spill, &select(&["b"]), "b", &["look", "fx", "keyer", "invert"],
            &set(&["look", "fx", "keyer", "invert"], json!(true))));
        assert_eq!(fx(&invert, "b")["keyer"]["invert"], json!(true));
        let off = commit(&invert, &effect_map(&invert, &select(&["a", "b", "img"]), "a", Root::Look, "keyer", |c| toggle(c, None)));
        assert!(["a", "b", "img"].iter().all(|id| fx(&off, id) == json!({})));
    }

    #[test]
    fn mask_shape_switch_keeps_the_box_feather_and_track() {
        let base = project();
        let on = commit(&base, &effect_map(&base, &select(&["a"]), "a", Root::Look, "mask", |c| mask_shape(c, "ellipse")));
        assert_eq!(fx(&on, "a"), json!({"mask": {"shape": {"type": "ellipse", "x": 0.5, "y": 0.5, "w": 0.5, "h": 0.5},
            "feather": 20.0, "expand": 0.0, "invert": false}}));
        let moved = commit(&on, &field_edit(&on, &select(&["a"]), "a", &["look", "fx", "mask", "shape", "x"],
            &set(&["look", "fx", "mask", "shape", "x"], json!(0.3))));
        let tracked = commit(&moved, &Op::Patch { item: "a".into(), set: json!({"look": {"fx": {"mask": {"feather": 40.0,
            "track": {"at": 705600000, "x": 0.3, "y": 0.5, "size": 0.1}}}}}) });
        let rect = commit(&tracked, &effect_map(&tracked, &select(&["a"]), "a", Root::Look, "mask", |c| mask_shape(c, "rect")));
        assert_eq!(fx(&rect, "a"), json!({"mask": {"shape": {"type": "rect", "x": 0.3, "y": 0.5, "w": 0.5, "h": 0.5, "roundness": 0.0},
            "feather": 40.0, "expand": 0.0, "invert": false, "track": {"at": 705600000, "x": 0.3, "y": 0.5, "size": 0.1}}}));
        let round = field("Roundness", 0., 0.05, 0., 1., &["look", "fx", "mask", "shape", "roundness"]);
        let rounded = commit(&rect, &field_edit(&rect, &select(&["a"]), "a", round.path, &round.patch(round.offset(1.))));
        assert_eq!(fx(&rounded, "a")["mask"]["shape"]["roundness"], json!(0.05));
        let back = commit(&rounded, &effect_map(&rounded, &select(&["a"]), "a", Root::Look, "mask", |c| mask_shape(c, "ellipse")));
        assert_eq!(fx(&back, "a")["mask"]["shape"], json!({"type": "ellipse", "x": 0.3, "y": 0.5, "w": 0.5, "h": 0.5}));
        assert_eq!(field_edit(&back, &select(&["a"]), "a", round.path, &round.patch(0.2)), Op::Batch { ops: Vec::new() },
            "an ellipse has no roundness");
        let invert = commit(&back, &field_edit(&back, &select(&["a"]), "a", &["look", "fx", "mask", "invert"],
            &set(&["look", "fx", "mask", "invert"], json!(true))));
        assert_eq!(fx(&invert, "a")["mask"]["invert"], json!(true));
    }

    #[test]
    fn detail_style_distort_and_input_chips_write_their_defaults() {
        let base = project();
        let mut p = base.clone();
        for effect in ["denoise", "sharpen", "directionalBlur", "dropShadow", "stroke", "glow", "lensCorrection", "cornerPin"] {
            let value = default_effect(&p, effect);
            p = commit(&p, &effect_map(&p, &select(&["a"]), "a", Root::Look, effect, |c| toggle(c, Some(&value))));
        }
        assert_eq!(fx(&p, "a"), json!({
            "denoise": {"amount": 0.4}, "sharpen": {"amount": 0.6, "radius": 1.5},
            "lensCorrection": {"k1": -0.1, "k2": 0.0}, "directionalBlur": {"amount": 12.0, "angle": 90.0},
            "cornerPin": {"corners": [[-960.0, -540.0], [960.0, -540.0], [960.0, 540.0], [-960.0, 540.0]]},
            "dropShadow": {"color": "#000000", "opacity": 0.6, "distance": 12.0, "angle": 135.0, "blur": 18.0},
            "stroke": {"color": "#FFFFFF", "width": 4.0}, "glow": {"color": "#FFD27A", "radius": 20.0, "intensity": 0.8},
        }));
        let pin = commit(&p, &field_edit(&p, &select(&["a"]), "a", &["look", "fx", "cornerPin", "corners", "2", "1"],
            &set(&["look", "fx", "cornerPin", "corners", "2", "1"], json!(500.0))));
        assert_eq!(fx(&pin, "a")["cornerPin"]["corners"], json!([[-960.0, -540.0], [960.0, -540.0], [960.0, 500.0], [-960.0, 540.0]]));
        let blur = default_effect(&pin, "motionBlur");
        assert!(prepare_project_edit(&pin, &effect_map(&pin, &select(&["a"]), "a", Root::Look, "motionBlur",
            |c| toggle(c, Some(&blur)))).is_err(), "corner pin and motion blur are refused together");
        let log = commit(&pin, &field_edit(&pin, &select(&["a", "b"]), "a", &["look", "fx", "logInput"],
            &set(&["look", "fx", "logInput"], json!("apple-log"))));
        assert_eq!((fx(&log, "a")["logInput"].clone(), fx(&log, "b")), (json!("apple-log"), json!({"logInput": "apple-log"})));
        let face = default_effect(&log, "faceBlur");
        let faced = commit(&log, &effect_map(&log, &select(&["b"]), "b", Root::Look, "faceBlur", |c| toggle(c, Some(&face))));
        assert_eq!(fx(&faced, "b")["faceBlur"], json!({"amount": 30.0, "expand": 1.3, "style": "blur"}));
        let off = commit(&faced, &effect_map(&faced, &select(&["a"]), "a", Root::Look, "denoise", |c| toggle(c, None)));
        assert_eq!(fx(&off, "a").get("denoise"), None);
    }

    #[test]
    fn movement_chips_write_working_defaults_and_their_fields_edit() {
        let base = project();
        let mut p = base.clone();
        for effect in ["shake", "echo", "posterizeTime", "tilt", "stretch"] {
            let value = default_effect(&p, effect);
            p = commit(&p, &effect_map(&p, &select(&["a", "b"]), "a", Root::Look, effect, |c| toggle(c, Some(&value))));
        }
        assert_eq!(fx(&p, "b"), json!({
            "shake": {"amount": 12.0, "frequency": 8.0, "rotation": 0.6}, "echo": {"count": 3, "delay": 0.08, "decay": 0.6, "mode": "front"},
            "posterizeTime": {"fps": 12.0}, "tilt": {"x": 6.0, "y": 20.0, "perspective": 1.5}, "stretch": {"x": 1.2, "y": 1.0},
        }));
        let decay = field("Stops after", 0., 0.1, 0., 60., &["look", "fx", "shake", "decay"]);
        p = commit(&p, &field_edit(&p, &select(&["a"]), "a", decay.path, &decay.patch(0.5)));
        assert_eq!(fx(&p, "a")["shake"]["decay"], json!(0.5), "a field that was not saved yet can be set");
        let copies = field("Copies", 3., 1., 1., 8., &["look", "fx", "echo", "count"]);
        p = commit(&p, &field_edit(&p, &select(&["a"]), "a", copies.path, &copies.patch(copies.offset(2.))));
        assert_eq!(fx(&p, "a")["echo"]["count"], json!(5));
        let (t, i) = ops::find(&p, "a").unwrap();
        assert_eq!(names(&p.tracks[t].items[i]), ["Shake", "Echo", "Posterize time", "Tilt", "Stretch"]);
    }

    #[test]
    fn badge_names_list_the_pro_effects_in_use() {
        let base = project();
        let (t, i) = ops::find(&base, "a").unwrap();
        assert!(names(&base.tracks[t].items[i]).is_empty());
        let edited = commit(&base, &Op::Patch { item: "a".into(), set: json!({"look": {"fx": {"glow": default_effect(&base, "glow")}},
            "audio": {"fx": {"pan": -0.5}}}) });
        let (t, i) = ops::find(&edited, "a").unwrap();
        assert_eq!(names(&edited.tracks[t].items[i]), ["Glow", "Pan"]);
    }
}

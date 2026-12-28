//! Which controls an item has, and their values, so the phone draws them without a copy of the Mac's rules.
use super::*;
use crate::bf22_stabilize as stabilize;
use crate::fx_inspector::{self, Root};
use crate::fx_sound;
use crate::inspector_control::{self, ANCHOR_LABELS, anchor_choice};
use crate::keyed_edit;
use crate::panels::{self, GradeClipboard, motion_inspector, motion_presets};
use crate::shader_ui;
use crate::u6d_color::{self, Wheel};
use crate::u6d_curves::{self, Channel};
use crate::u6d_picker;
use crate::u6d_shader_code;
use crate::workflow;
use plastic_core::color::LutStage;
use plastic_core::fx::{BandKind, EchoMode, FaceBlurStyle, Interpolation, Key, LogInput, Shape};
use plastic_core::model::{BlendMode, CaptionPosition, Content, Easing, Item, Keyframe, KeyProp, MediaKind, Repeat, ShaderFormat, ShaderItem, ShaderRegion, Transition};
use plastic_core::time::Time;
use std::collections::BTreeSet;
use std::sync::LazyLock;

static GRADE: Mutex<Option<(PathBuf, GradeClipboard)>> = Mutex::new(None);
/// Copied keyframes, also for the timeline's lanes.
pub(super) static KEYFRAMES: Mutex<Option<workflow::CopiedKeyframes>> = Mutex::new(None);
/// LUT files on their way from a phone, by the ID that the phone made up.
static LUTS: LazyLock<Mutex<Vec<(String, String)>>> = LazyLock::new(Default::default);
const MAX_LUT: usize = 16 * 1024 * 1024;

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new().route("/v1/projects/{id}/cut/{item}/{edge}/{side}", axum::routing::get(cut_still))
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        "inspector.get" => get(remote, params),
        "inspector.fonts" => Ok(json!({ "fonts": list_fonts() })),
        "inspector.presets" => presets(params),
        "inspector.grade_copy" => grade_copy(remote, params),
        "inspector.keyframes_copy" => keyframes_copy(remote, params),
        "inspector.stabilize_analyse" => stabilize_analyse(remote, params),
        "inspector.colour" => colour_forms(params),
        "inspector.curve" => curve_samples(params),
        "inspector.lut_part" => lut_part(params),
        "edit.graphic_new" => graphic_new(remote, params),
        "edit.import_lut" => import_lut(remote, params),
        "edit.inspector" => edit(remote, params),
        _ => return None,
    })
}

pub(super) fn items_param(params: &Value) -> (BTreeSet<String>, Option<String>) {
    let list: Vec<String> = params["items"].as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)).collect())
        .unwrap_or_default();
    let primary = params["primary"].as_str().filter(|s| !s.is_empty()).map(str::to_owned)
        .or_else(|| list.first().cloned());
    let set = list.into_iter().collect();
    (set, primary)
}

pub(super) fn playhead_time(project: &Project, params: &Value) -> Time {
    let frame = params["frame"].as_u64().unwrap_or(0);
    Time::of_frame(frame, project.canvas.fps)
}

pub(super) fn find_item<'a>(project: &'a Project, id: &str) -> Option<(usize, &'a Item)> {
    let (ti, ii) = ops::find(project, id)?;
    Some((ti, &project.tracks[ti].items[ii]))
}

pub(super) fn track_locked(project: &Project, id: &str) -> bool {
    crate::editing::track_locked(project, id)
}

fn presets(params: &Value) -> Result<Value> {
    let kind = params["kind"].as_str().unwrap_or("shader");
    Ok(match kind {
        "shader" => json!({"presets": plastic_core::shader_presets::catalog().iter().map(|p| {
            json!({"id": p.id, "group": p.group, "name": p.name})
        }).collect::<Vec<_>>()}),
        "transition" => json!({"groups": transition_groups_json()}),
        "title_animation" => json!({"groups": title_animation_groups_json()}),
        "motion" => json!({"presets": motion_presets::MotionPreset::ALL.iter().map(|p| {
            json!({"id": p.id(), "label": p.label()})
        }).collect::<Vec<_>>()}),
        "caption" => json!({"presets": plastic_render::caption::preset_ids()}),
        "shader_reference" => json!({"presets": shader_ui::reference_presets()?.into_iter()
            .map(|(group, id, name)| json!({"id": id, "group": group, "name": name})).collect::<Vec<_>>()}),
        _ => anyhow::bail!("Unknown preset list \"{kind}\"."),
    })
}

fn transition_groups_json() -> Vec<Value> {
    panels::transition_groups().iter().map(|(title, items)| {
        json!({
            "title": title,
            "items": items.iter().map(|(id, label)| json!({"id": id, "label": label})).collect::<Vec<_>>(),
        })
    }).collect()
}

fn title_animation_groups_json() -> Vec<Value> {
    motion_inspector::TITLE_ANIMATIONS.iter().map(|(title, items)| {
        json!({
            "title": title,
            "items": items.iter().map(|(id, label)| json!({"id": id, "label": label})).collect::<Vec<_>>(),
        })
    }).collect()
}

/// Installed macOS font families (via CoreText, no window needed) plus Inter and bundled caption fonts.
pub(super) fn list_fonts() -> Vec<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    for family in mac_font_families() {
        set.insert(family);
    }
    set.insert("Inter".into());
    for caption_family in ["Anton", "Caveat", "Manrope", "Oswald", "Playfair Display", "Rubik"] {
        set.insert(caption_family.into());
    }
    set.into_iter().collect()
}

#[cfg(target_os = "macos")]
fn mac_font_families() -> Vec<String> {
    use std::ffi::c_void;
    type CFArrayRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFIndex = isize;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        fn CTFontManagerCopyAvailableFontFamilyNames() -> CFArrayRef;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(array: CFArrayRef) -> CFIndex;
        fn CFArrayGetValueAtIndex(array: CFArrayRef, idx: CFIndex) -> *const c_void;
        fn CFStringGetLength(s: CFStringRef) -> CFIndex;
        fn CFStringGetMaximumSizeForEncoding(length: CFIndex, encoding: u32) -> CFIndex;
        fn CFStringGetCString(s: CFStringRef, buf: *mut i8, size: CFIndex, encoding: u32) -> u8;
        fn CFRelease(cf: *mut c_void);
    }

    let mut out = Vec::new();
    unsafe {
        let array = CTFontManagerCopyAvailableFontFamilyNames();
        if array.is_null() { return out; }
        let count = CFArrayGetCount(array);
        for i in 0..count {
            let s = CFArrayGetValueAtIndex(array, i);
            if s.is_null() { continue; }
            let len = CFStringGetLength(s);
            let max = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
            if max <= 1 { continue; }
            let mut buf = vec![0i8; max as usize];
            if CFStringGetCString(s, buf.as_mut_ptr(), max, K_CF_STRING_ENCODING_UTF8) != 0 {
                let bytes: Vec<u8> = buf.iter().take_while(|&&b| b != 0).map(|&b| b as u8).collect();
                if let Ok(name) = String::from_utf8(bytes) && !name.starts_with('.') {
                    out.push(name);
                }
            }
        }
        CFRelease(array as *mut c_void);
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn mac_font_families() -> Vec<String> { Vec::new() }

// MARK: Reading the inspector

fn get(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let at = playhead_time(&project, params);
    let (selection, primary) = items_param(params);
    let (has_grade, has_keyframes) = (lock(&GRADE).is_some(), lock(&KEYFRAMES).is_some());

    let Some(primary_id) = primary.as_deref() else {
        let items: usize = project.tracks.iter().map(|t| t.items.len()).sum();
        let frames = frame_count(&project);
        let duration = crate::timeline_ui::timecode(frames, project.canvas.fps);
        return Ok(json!({
            "mode": "summary",
            "summary": {
                "duration": duration,
                "canvas": format!("{} × {}", project.canvas.width, project.canvas.height),
                "fps": project.canvas.fps,
                "tracks": project.tracks.len(),
                "items": items,
                "empty": items == 0,
            },
            "sections": project_sections(&project),
            "tabs": [],
            "copy_state": { "has_grade": has_grade, "has_keyframes": has_keyframes },
        }));
    };

    let Some((_, raw_item)) = find_item(&project, primary_id) else {
        anyhow::bail!("That clip is no longer in the project.");
    };
    // The window opened a project that this version cannot save. The service could not save it either.
    let read_only = session::window_state(&session.dir).filter(|state| state["read_only"] == true)
        .map(|state| state["read_only_reason"].as_str().unwrap_or("This project is read-only on your Mac.").to_owned());
    let locked = read_only.is_some() || track_locked(&project, primary_id);
    let shown = keyed_edit::shown_item(raw_item, at);
    let item = shown.as_ref();
    let [(_, start_label), (_, end_label), (_, duration_label)] = panels::clip_time_fields(raw_item.start, raw_item.end);
    let kind = item_kind_label(raw_item);
    let badges = fx_inspector::names(raw_item);
    let card = json!({
        "id": raw_item.id,
        "kind": kind,
        "name": raw_item.name,
        "start": raw_item.start.0,
        "end": raw_item.end.0,
        "duration": raw_item.end.0.saturating_sub(raw_item.start.0),
        "start_label": start_label,
        "end_label": end_label,
        "duration_label": duration_label,
        "locked": locked,
        "read_only": read_only,
        "selected_count": selection.len().max(1),
        "badges": badges,
        "media": raw_item.content.media(),
        "behind_subject": raw_item.behind_subject(),
    });

    let mut tabs = Vec::new();
    let frame = params["frame"].as_u64().unwrap_or(0);
    tabs.push(json!({
        "id": "clip",
        "title": "Clip",
        "sections": clip_sections(&project, &session.dir, raw_item, item, &selection, at, locked, read_only.is_some()),
    }));
    if let Some(look) = panels::color_look(raw_item) {
        tabs.push(json!({
            "id": "colour",
            "title": "Colour",
            "sections": colour_sections(&project, raw_item, &look, &selection, has_grade, locked, read_only.is_some()),
        }));
    }
    if panels::look_of(raw_item).is_some() {
        tabs.push(json!({
            "id": "motion",
            "title": "Motion",
            "sections": motion_sections(&project, raw_item, &selection, locked),
        }));
        tabs.push(json!({
            "id": "keyframes",
            "title": "Keyframes",
            "sections": keyframes_sections(&project, raw_item, frame, has_keyframes, locked),
        }));
    }
    if let Content::Caption { style, words, text } = &raw_item.content {
        tabs.push(json!({
            "id": "caption_general",
            "title": "General",
            "sections": caption_general_sections(&project, raw_item, style, words, text, locked),
        }));
    }
    if matches!(raw_item.content, Content::Code { .. } | Content::Shader(_)) {
        tabs.push(json!({
            "id": "source",
            "title": "Source",
            "sections": source_sections(&project, raw_item, locked),
        }));
    }

    // Every clip in a drag would travel in each draft, so a large group previews its first clip only.
    let group = selection.len() > 1;
    let drawn = if selection.len() > 24 { BTreeSet::new() } else { selection };
    let mut tabs = Value::Array(tabs);
    add_drafts(&mut tabs, group && !drawn.is_empty(), &|control, value| control_edit(&project, &session.dir, &drawn, primary_id, at, control, value));
    Ok(json!({
        "mode": "item",
        "card": card,
        "tabs": tabs,
        "copy_state": { "has_grade": has_grade, "has_keyframes": has_keyframes },
    }))
}

fn item_kind_label(item: &Item) -> &'static str {
    match &item.content {
        Content::Video { .. } => "Video",
        Content::Audio { .. } => "Audio",
        Content::Image { .. } => "Image",
        Content::Text { .. } => "Title",
        Content::Caption { .. } => "Caption",
        Content::Code { .. } => "Graphic",
        Content::Adjustment { .. } => "Adjustment",
        Content::LayoutSwitch { .. } => "Layout",
        Content::LayoutZoom { .. } => "Track zoom",
        Content::Shader(_) => "Shader",
    }
}

/// What `edit` would save, with its values left open. A number that follows the values becomes `{"$": [c, k, …]}`,
/// which means `c + k·v + …`, or `{"#": …}` when only a whole number fits. So a drag shows what its release saves.
fn open_edit<const N: usize>(from: [f64; N], reach: [f64; N], edit: impl Fn([f64; N]) -> Result<Edit>) -> Option<Value> {
    fn open(node: &mut Value, moved: &[&Value], from: &[f64], reach: &[f64]) -> Option<()> {
        if moved.iter().all(|moved| *moved == node) { return Some(()); }
        match node {
            Value::Number(number) => {
                let base = number.as_f64()?;
                let mut line = vec![base];
                for (n, moved) in moved.iter().enumerate() {
                    let slope = (moved.as_f64()? - base) / reach[n];
                    line[0] -= slope * from[n];
                    line.push(slope);
                }
                *node = json!({(if number.is_f64() { "$" } else { "#" }): line});
            }
            Value::Array(list) => {
                if moved.iter().any(|moved| moved.as_array().is_none_or(|other| other.len() != list.len())) { return None; }
                for (n, node) in list.iter_mut().enumerate() {
                    open(node, &moved.iter().map(|moved| &moved[n]).collect::<Vec<_>>(), from, reach)?;
                }
            }
            Value::Object(map) => {
                if moved.iter().any(|moved| moved.as_object().is_none_or(|other| other.len() != map.len())) { return None; }
                for (key, node) in map.iter_mut() {
                    open(node, &moved.iter().map(|moved| &moved[key.as_str()]).collect::<Vec<_>>(), from, reach)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
    let saved = |at| match edit(at).ok()? { Edit::Op(op) => serde_json::to_value(op).ok(), Edit::Project(_) => None };
    if reach.contains(&0.) { return None; }
    let mut base = saved(from)?;
    let moved = (0..N).map(|n| { let mut at = from; at[n] += reach[n]; saved(at) }).collect::<Option<Vec<_>>>()?;
    open(&mut base, &moved.iter().collect::<Vec<_>>(), &from, &reach)?;
    Some(base)
}

/// Replaces `"draft": true` on every control with its open edit.
fn add_drafts(node: &mut Value, group: bool, edit: &dyn Fn(&str, &Value) -> Result<Edit>) {
    if node["draft"] == true {
        let id = node["id"].as_str().unwrap_or_default();
        let number = |key: &str| node[key].as_f64().unwrap_or(0.);
        let pair = |[x, y]: [f64; 2]| edit(id, &json!({"x": x, "y": y}));
        let open = match node["kind"].as_str() {
            Some("wheel") => open_edit([0., 0.], [1., 1.], pair),
            Some("color") => open_edit([0.; 4], [1.; 4], |rgba| edit(id, &json!(u6d_picker::Color(rgba.map(|v| (v * 255.).round() as u8)).hex()))),
            Some("shader_point") => {
                let (x, y) = (number("min_x"), number("min_y"));
                open_edit([x, y], [number("max_x") - x, number("max_y") - y], pair)
            }
            _ => {
                let (min, max, grid) = (number("min").max(-4096.), number("max").min(4096.), number("grid"));
                let at = |part: f64| min + ((max - min) / grid * part).floor() * grid;
                let between = |a: f64, b: f64| open_edit([at(a)], [at(b) - at(a)], |[value]| edit(id, &json!(value)));
                // A clip that already has the tried value gets no edit, so the draft would miss it. Then other values are tried.
                between(0.237, 0.761).or_else(|| between(0.41, 0.93))
            }
        };
        if group && node["note"].is_null() && open.as_ref().is_some_and(|open| open["op"] == "patch") {
            node["note"] = json!("Changes only the clip named above.");
        }
        node["draft"] = json!(open);
        return;
    }
    match node {
        Value::Array(list) => for node in list { add_drafts(node, group, edit); },
        Value::Object(map) => for node in map.values_mut() { add_drafts(node, group, edit); },
        _ => {}
    }
}

fn number_control(id: &str, f: Field, item: &Item, slider: bool, disabled: bool) -> Value {
    let (shown, unit) = f.present(f.value);
    json!({
        "id": id,
        "kind": "number",
        "label": f.label,
        "value": f.value,
        "min": f.min,
        "max": f.max,
        "step": f.step,
        "grid": if matches!(f.label, "Volume" | "Copies") { 1. } else { f.grid() },
        "unit": unit.trim(),
        "percent": f.fraction_as_percent(),
        "log": matches!(f.label, "Scale" | "Frequency"),
        // Over a range of millions, a touch on a slider would throw the value away.
        "slider": slider || f.max - f.min <= 20_000.,
        "animated": keyed_edit::animated_at(item, f.path).is_some(),
        "display": format!("{shown}{unit}"),
        "disabled": disabled,
        // Sound and the settings of the panel itself do not show in the picture.
        "draft": !disabled && !matches!(f.path, ["audio" | "gain" | "sound" | "editor", ..]),
    })
}

fn shader_number(id: &str, label: &str, field: &shader_ui::ShaderField, disabled: bool) -> Value {
    let (shown, unit) = field.display(field.value);
    json!({
        "id": id, "kind": "number", "label": label, "value": field.value, "min": field.min, "max": field.max,
        "step": field.step, "grid": field.step, "unit": unit.trim(), "percent": field.format == ShaderFormat::Percent,
        "log": false, "slider": true, "animated": false, "display": format!("{shown}{unit}"), "disabled": disabled, "draft": !disabled,
    })
}

/// Adds a line of help under a control.
fn with_note(mut control: Value, note: &str) -> Value {
    control["note"] = json!(note);
    control
}

fn toggle_control(id: &str, label: &str, value: bool, disabled: bool) -> Value {
    json!({"id": id, "kind": "toggle", "label": label, "value": value, "disabled": disabled})
}

fn choice_control(id: &str, label: &str, value: &str, options: Vec<Value>, style: &str, disabled: bool) -> Value {
    json!({"id": id, "kind": "choice", "label": label, "value": value, "options": options, "style": style, "disabled": disabled})
}

fn color_control(id: &str, label: &str, value: Option<&str>, allow_clear: bool, disabled: bool) -> Value {
    json!({
        "id": id,
        "kind": "color",
        "label": label,
        "value": value,
        "allow_clear": allow_clear,
        "swatches": u6d_picker::SWATCHES.iter().map(|(n, c)| json!({"name": n, "hex": c.hex()})).collect::<Vec<_>>(),
        "disabled": disabled,
    })
}

fn action_control(id: &str, label: &str, disabled: bool, destructive: bool) -> Value {
    json!({"id": id, "kind": "action", "label": label, "disabled": disabled, "destructive": destructive})
}

/// A button that starts work on the Mac. The phone adds the selection and the playhead to `params`.
/// With `pick`, the phone first asks for a point in the picture.
fn job_control(id: &str, label: &str, method: &str, params: Value, disabled: bool) -> Value {
    json!({"id": id, "kind": "action", "label": label, "job": method, "params": params, "disabled": disabled})
}

fn options<'a>(list: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<Value> {
    list.into_iter().map(|(id, label)| json!({"id": id, "label": label})).collect()
}

const EASINGS: [(&str, &str); 4] = [("linear", "Linear"), ("ease-in", "Ease In"), ("ease-out", "Ease Out"), ("ease-in-out", "Ease In Out")];

fn readout_control(id: &str, label: &str, value: impl Into<String>) -> Value {
    json!({"id": id, "kind": "readout", "label": label, "value": value.into()})
}

fn clip_sections(
    project: &Project, dir: &std::path::Path, raw_item: &Item, item: &Item,
    selection: &BTreeSet<String>, at: Time, locked: bool, read_only: bool,
) -> Vec<Value> {
    if matches!(item.content, Content::LayoutSwitch { .. } | Content::LayoutZoom { .. }) {
        return vec![layout_section(raw_item, project.canvas.fps, locked), visibility_section(project, raw_item, selection, read_only)];
    }
    let mut sections = Vec::new();
    let fields = fields_of(item);
    let batch_titles = selection.len() > 1
        && project.tracks.iter().flat_map(|t| &t.items)
            .filter(|i| selection.contains(&i.id))
            .all(|i| matches!(i.content, Content::Text { .. }));

    if let Some(params_ctrl) = template_params_control(project, raw_item, locked) {
        sections.push(json!({"id": "template", "title": "Template", "controls": [params_ctrl]}));
    }

    if batch_titles && project.tracks.iter().filter(|t| !t.locked)
        .any(|t| t.items.iter().any(|i| selection.contains(&i.id))
            && t.items.iter().any(|i| matches!(i.content, Content::Text { .. }) && !selection.contains(&i.id)))
    {
        sections.push(json!({
            "id": "batch_title",
            "title": "Style",
            "controls": [action_control("title_style_all", "Apply style to tracks", locked, false)],
        }));
    }

    let groups: [(&str, &str, &[&str]); 7] = [
        ("typography", "Typography", &["Size", "Line height", "Letter spacing"]),
        ("transform", "Transform", &["X", "Y", "Scale", "Rotate"]),
        ("look", "Look", &["Opacity", "Blur", "Corner radius"]),
        ("audio", "Audio", &["Volume", "Fade in", "Fade out"]),
        ("text_colors", "Text colors", &["Background opacity"]),
        ("outline", "Outline", &["Outline width"]),
        ("shadow", "Shadow", &["Shadow blur", "Shadow X", "Shadow Y"]),
    ];

    for (sec_id, title, labels) in groups {
        let mut controls = Vec::new();
        if sec_id == "typography" && let Content::Text { style, .. } = &item.content
            && (selection.len() <= 1 || batch_titles)
        {
            controls.push(json!({
                "id": "title_font",
                "kind": "font",
                "label": "Font",
                "value": style.font_family,
                "disabled": locked,
            }));
        }
        for f in fields.iter().copied().filter(|f| labels.contains(&f.label)) {
            let f = f.for_title_selection(batch_titles);
            let (id, slider) = field_id_and_slider(f.label);
            controls.push(number_control(id, f, raw_item, slider, locked));
            if matches!(id, "fade_in" | "fade_out") && let Some((_, _, current)) = panels::audio_fade(raw_item, id == "fade_in") {
                let options = [Easing::Linear, Easing::EaseIn, Easing::EaseOut, Easing::EaseInOut]
                    .into_iter().map(|e| json!({"id": serde_json::to_value(e).unwrap_or(json!("linear")), "label": workflow::curve_label(e)})).collect();
                let cid = if id == "fade_in" { "fade_in_curve" } else { "fade_out_curve" };
                let cur = serde_json::to_value(current).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "linear".into());
                controls.push(choice_control(cid, "Fade curve", &cur, options, "menu", locked));
            }
        }
        if !controls.is_empty() {
            if sec_id == "transform" && matches!(item.content, Content::Video { .. } | Content::Image { .. })
                && let Some(look) = panels::look_of(item)
            {
                controls.push(toggle_control("transform_flip", "Flip horizontally", look.transform.flip_x, locked));
            }
            if sec_id == "transform" && let Some(look) = panels::look_of(item) {
                let current = look.anchor.unwrap_or_default();
                let idx = (0..9).find(|&i| anchor_choice(i) == current).map_or(-1, |i| i as i64);
                let name = if idx >= 0 { ANCHOR_LABELS[idx as usize] } else { "Custom" };
                controls.push(json!({
                    "id": "anchor",
                    "kind": "anchor",
                    "label": "Anchor point",
                    "value": idx,
                    "x": current.x,
                    "y": current.y,
                    "name": name,
                    "labels": ANCHOR_LABELS,
                    "disabled": locked || selection.len() != 1,
                }));
            }
            if let Content::Text { style, .. } = &item.content {
                if sec_id == "typography" {
                    for (id, label, active) in [
                        ("format_bold", "Bold", style.font_weight >= 600),
                        ("format_italic", "Italic", style.italic),
                        ("format_underline", "Underline", style.decoration == plastic_core::model::TextDecoration::Underline),
                        ("format_strike", "Strikethrough", style.decoration == plastic_core::model::TextDecoration::LineThrough),
                    ] {
                        controls.push(toggle_control(id, label, active, locked));
                    }
                    let align = serde_json::to_value(style.align).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "center".into());
                    let align_opts = vec![
                        json!({"id": "left", "label": "Left"}),
                        json!({"id": "center", "label": "Center"}),
                        json!({"id": "right", "label": "Right"}),
                        json!({"id": "justify", "label": "Justify"}),
                    ];
                    controls.push(choice_control("title_align", "Align", &align, align_opts, "segmented", locked));
                } else if sec_id == "text_colors" {
                    controls.push(color_control("title_fill_colour", "Fill colour", Some(&style.color), false, locked));
                    controls.push(color_control("title_background_colour", "Background colour", style.background_color.as_deref(), true, locked));
                } else if sec_id == "outline" {
                    controls.push(color_control("outline_colour", "Outline colour", style.stroke_color.as_deref(), true, locked));
                } else if sec_id == "shadow" {
                    controls.push(color_control("shadow_colour", "Shadow colour", style.shadow_color.as_deref(), true, locked));
                }
            }
            if sec_id == "look" && let Some(look) = panels::look_of(item) {
                let options = BlendMode::ALL.into_iter().map(|(mode, label)| {
                    json!({"id": serde_json::to_value(mode).unwrap_or(json!("normal")), "label": label})
                }).collect();
                let cur = serde_json::to_value(look.blend).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "normal".into());
                controls.push(choice_control("clip_blend", "Blend", &cur, options, "menu", locked));
            }
            sections.push(json!({"id": sec_id, "title": title, "controls": controls}));
        }

        if sec_id == "look" {
            if let Some(stab) = stabilize_section(project, dir, raw_item, selection, locked) {
                sections.push(stab);
            }
            sections.extend(cutout_section(raw_item, locked));
            sections.extend(fx_sections(project, raw_item, item, at, locked));
            sections.extend(pin_section(project, raw_item, at, locked));
        }
        if sec_id == "audio" && let Some(afx) = audio_fx_section(raw_item, locked) {
            sections.push(afx);
        }
    }

    if let Some(anim) = title_animation_section(raw_item, selection, locked) {
        sections.push(anim);
    }
    if let Some(speed) = speed_section(raw_item, at, locked) {
        sections.push(speed);
    }
    if let Content::Video { speed, .. } = &raw_item.content {
        sections.push(json!({
            "id": "playback",
            "title": "Playback",
            "controls": [
                toggle_control("clip_reverse", "Reverse playback", speed.reverse, locked),
            ],
        }));
    }
    if let Some(fx_sec) = built_in_effects_section(raw_item, locked) {
        sections.push(fx_sec);
    }
    sections.push(visibility_section(project, raw_item, selection, read_only));
    match &raw_item.content {
        Content::Text { text, .. } => sections.push(json!({
            "id": "text_content",
            "title": "Text",
            "controls": [json!({"id": "title_text", "kind": "multiline", "label": "Text", "value": text, "disabled": locked})],
        })),
        Content::Caption { text, .. } => sections.push(json!({
            "id": "caption_text_content",
            "title": "Caption",
            "controls": [json!({"id": "caption_text", "kind": "multiline", "label": "Text", "value": text, "disabled": locked})],
        })),
        _ => {}
    }

    sections
}

/// Hiding works on every unlocked clip of the selection, so one locked clip does not switch it off.
fn visibility_section(project: &Project, item: &Item, selection: &BTreeSet<String>, read_only: bool) -> Value {
    let locked = read_only || track_locked(project, &item.id) && selection.iter().all(|id| track_locked(project, id));
    json!({"id": "visibility", "title": "Visibility", "controls": [toggle_control("clip_visibility", "Hidden", item.hidden, locked)]})
}

fn layout_section(item: &Item, fps: u32, locked: bool) -> Value {
    let field = |label, value, step, min, max| fx_inspector::field(label, value, step, min, max, &["layout"]);
    let number = |id, f| number_control(id, f, item, false, locked);
    let frame = Time::of_frame(1, fps).secs();
    let (start, end) = (item.start.secs(), item.end.secs());
    let mut controls = Vec::new();
    match &item.content {
        Content::LayoutSwitch { preset, .. } => {
            let list = plastic_core::layout::Preset::OPTIONS.iter().map(|(preset, label)| json!({"id": preset, "label": label})).collect();
            controls.push(choice_control("layout_preset", "Preset", json!(preset).as_str().unwrap_or_default(), list, "menu", locked));
            controls.push(readout_control("layout_slots", "Slots", "Choose what fills each slot under Canvas."));
        }
        Content::LayoutZoom { zoom } => {
            controls.push(number("layout_zoom", field("Scale", zoom.scale, 0.05, 0.01, 100.)));
            controls.push(number("layout_ease", field("Duration", zoom.ease_duration, 0.05, 0., (end - start).max(zoom.ease_duration))));
            controls[0]["label"] = json!("Zoom");
            controls[1]["label"] = json!("Ease");
        }
        _ => {}
    }
    for (id, label, control) in [
        ("layout_start", "Start", field("Duration", start, frame, 0., end - frame)),
        ("layout_end", "End", field("Duration", end, frame, start + frame, 1e6)),
    ] {
        let mut control = number(id, control);
        control["label"] = json!(label);
        controls.push(control);
    }
    json!({"id": "layout", "title": "Layout", "controls": controls})
}

fn cutout_section(item: &Item, locked: bool) -> Option<Value> {
    let Content::Video { look, .. } = &item.content else { return None };
    let controls = match &look.matte {
        Some(matte) => vec![
            toggle_control("cutout_invert", "Show the background instead", matte.invert, locked),
            action_control("cutout_remove", "Bring the background back", locked, true),
        ],
        None => {
            let job = |id, label, subject: &str, copy: bool| {
                job_control(id, label, "subject.cutout", json!({"subject": subject, "copy": copy}), locked)
            };
            vec![
                job("cutout_person", "Remove background behind a person", "person", false),
                job("cutout_object", "Remove background behind an object", "object", false),
                with_note(job("cutout_copy", "Cut the person out on a track above", "person", true),
                    "Move a title between the two tracks to put it behind the person."),
            ]
        }
    };
    Some(json!({"id": "cutout", "title": "Cutout", "controls": controls}))
}

/// Buttons that make `use` follow a point of `clip`, or None while the playhead is outside it.
fn follow_control(project: &Project, clip: &Item, at: Time, label: &str, purpose: &str, locked: bool) -> Option<Value> {
    if !(clip.start <= at && at < clip.end) { return None; }
    let mut control = job_control(&format!("follow:{purpose}:{}", clip.id), label, "subject.track", json!({"use": purpose, "clip": clip.id}), locked);
    control["pick"] = json!({"title": clip.name, "width": subject::width_on_canvas(project, clip, at)?});
    Some(control)
}

/// Pins the clip to a moving point of a video under the playhead.
fn pin_section(project: &Project, item: &Item, at: Time, locked: bool) -> Option<Value> {
    let look = panels::look_of(item)?;
    let name = |id: &str| find_item(project, id).map_or("a clip that is gone", |(_, clip)| clip.name.as_str()).to_owned();
    let mut controls = Vec::new();
    if let Some(pin) = &look.fx.pin {
        controls.push(readout_control("pin_note", "Follows", format!("A point on {}", name(&pin.clip))));
        controls.push(action_control("pin_remove", "Stop following", locked, true));
    }
    controls.extend(project.tracks.iter().filter(|track| track.visible).flat_map(|track| &track.items)
        .filter(|clip| clip.id != item.id && !clip.hidden && matches!(clip.content, Content::Video { .. }))
        .filter_map(|clip| follow_control(project, clip, at, &format!("Follow a point on {}…", clip.name), "pin", locked)).take(4));
    (!controls.is_empty()).then(|| json!({"id": "pin", "title": "Follow", "controls": controls}))
}

/// What the panel offers while nothing is selected.
fn project_sections(project: &Project) -> Value {
    let current = crate::u6d_aspect::label(&project.canvas);
    json!([
        {"id": "reframe", "title": "Reshape", "controls": [{
            "id": "reframe", "kind": "reframe", "label": "Reshape the video", "value": current.unwrap_or_default(),
            "options": crate::u6d_aspect::ASPECTS.iter().map(|(label, ..)| *label).filter(|label| Some(*label) != current).collect::<Vec<_>>(),
            "note": "Background clips are scaled to fill the new frame.",
            "disabled": !project.tracks.iter().any(|track| !track.items.is_empty()),
        }]},
        {"id": "graphic", "title": "Graphic", "controls": [
            with_note(action_control("graphic_new", "New code graphic at the playhead", false, false), "Edit its source under Source."),
        ]},
    ])
}

fn field_id_and_slider(label: &str) -> (&'static str, bool) {
    match label {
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
    }
}

fn stabilize_section(
    project: &Project, dir: &std::path::Path, item: &Item, selection: &BTreeSet<String>, locked: bool,
) -> Option<Value> {
    if !matches!(item.content, Content::Video { .. }) { return None; }
    let settings = stabilize::settings_of(item);
    let source = stabilize::source_of(project, dir, item);
    let status = source.as_ref().map_or(plastic_media::stabilize::Status::Missing, |s| plastic_media::stabilize::status_for(dir, s, settings.map(|s| s.model).unwrap_or_default()));
    let count = stabilize::targets(project, selection, &item.id).len();
    let label = if count > 1 { format!("Stabilize · {count} clips") } else { "Stabilize".to_owned() };
    let mut controls = vec![toggle_control("stabilize_toggle", &label, settings.is_some(), locked)];
    if let Some(s) = settings {
        let mode = if s.mode == plastic_core::stabilize::StabilizeMode::Smooth { "smooth" } else { "lock" };
        controls.push(choice_control("stabilize_mode", "Mode", mode, vec![
            json!({"id": "lock", "label": "Lock"}),
            json!({"id": "smooth", "label": "Smooth"}),
        ], "segmented", locked));
        controls.push(number_control("stabilize_strength", Field { value: f64::from(s.strength), ..stabilize::STRENGTH }, item, true, locked));
        let manual = s.zoom == plastic_core::stabilize::StabilizeZoom::Manual;
        controls.push(choice_control("stabilize_zoom_mode", "Zoom", if manual { "manual" } else { "auto" }, vec![
            json!({"id": "auto", "label": "Auto"}),
            json!({"id": "manual", "label": "Manual"}),
        ], "segmented", locked));
        let zoom = Field { value: f64::from(s.max_zoom), ..if manual { stabilize::ZOOM } else { stabilize::MAX_ZOOM } };
        controls.push(number_control("stabilize_max_zoom", zoom, item, false, locked));
        let persp = s.model == plastic_core::stabilize::StabilizeModel::Perspective;
        controls.push(choice_control("stabilize_model", "Model", if persp { "perspective" } else { "similarity" }, vec![
            json!({"id": "similarity", "label": "Similarity"}),
            json!({"id": "perspective", "label": "Perspective"}),
        ], "segmented", locked));
        controls.push(number_control("stabilize_rolling_shutter", Field { value: s.rolling_shutter.unwrap_or(0.), ..stabilize::ROLLING }, item, true, locked));

        let numbers = source.as_ref().filter(|_| status == plastic_media::stabilize::Status::Current)
            .and_then(|src| plastic_media::stabilize::load_model(dir, src, s.model).ok())
            .and_then(|a| a.prepare(s).ok().map(|p| stabilize::Numbers::of(p.report())));
        let chosen = numbers.map_or("—".to_owned(), |n| match n.required_zoom {
            Some(need) if !manual && need > n.zoom + 1e-6 => format!("{:.2}× (needs {need:.2}×)", n.zoom),
            _ => format!("{:.2}×", n.zoom),
        });
        let rows: Vec<Value> = numbers.map(|n| {
            [("X", " px"), ("Y", " px"), ("Rotation", "°"), ("Scale", "%")].into_iter().enumerate().map(|(i, (label, unit))| {
                json!({"label": label, "unit": unit, "before": format!("{:.2}{unit}", n.before[i]), "after": format!("{:.2}{unit}", n.after[i])})
            }).collect()
        }).unwrap_or_default();
        controls.push(json!({
            "id": "stabilize_report",
            "kind": "stabilize_report",
            "label": "Analysis",
            "status": stabilize::status_key(status),
            "status_label": stabilize::status_label(status),
            "chosen_zoom": chosen,
            "rows": rows,
        }));
    } else {
        controls.push(readout_control("stabilize_status", "Analysis", stabilize::status_label(status)));
    }
    let analyse_label = if status == plastic_media::stabilize::Status::Missing { "Analyse" } else { "Refresh" };
    controls.push(job_control("stabilize_analyse", analyse_label, "inspector.stabilize_analyse", json!({}), locked || source.is_none()));
    if settings.is_some() {
        let clips = stabilize::same_source(project, dir, item).len();
        controls.push(action_control("stabilize_apply_all", &format!("Apply to all {clips} clip{}", if clips == 1 { "" } else { "s" }), locked, false));
    }
    Some(json!({"id": "stabilize", "title": "Stabilize", "controls": controls}))
}

fn fx_sections(project: &Project, raw_item: &Item, item: &Item, at: Time, locked: bool) -> Vec<Value> {
    let fx = match &item.content {
        Content::Video { look, .. } | Content::Image { look, .. } => &look.fx,
        _ => return Vec::new(),
    };
    let video = matches!(item.content, Content::Video { .. });
    let mut out = Vec::new();

    // Key
    let key_kind = match &fx.keyer { None => "off", Some(Key::Chroma { .. }) => "chroma", Some(Key::Luma { .. }) => "luma" };
    let mut key_controls = vec![choice_control("fx_key_mode", "Key", key_kind, vec![
        json!({"id": "off", "label": "Off"}), json!({"id": "chroma", "label": "Chroma"}), json!({"id": "luma", "label": "Luma"}),
    ], "segmented", locked)];
    match &fx.keyer {
        Some(Key::Chroma { color, tolerance, softness, spill }) => {
            key_controls.push(color_control("fx_key_color", "Key colour", Some(color), false, locked));
            key_controls.push(number_control("fx_key_tolerance", fx_inspector::field("Tolerance", *tolerance, 0.01, 0., 1., &["look", "fx", "keyer", "tolerance"]), raw_item, true, locked));
            key_controls.push(number_control("fx_key_softness", fx_inspector::field("Softness", *softness, 0.01, 0., 1., &["look", "fx", "keyer", "softness"]), raw_item, true, locked));
            key_controls.push(number_control("fx_key_spill", fx_inspector::field("Spill", *spill, 0.05, 0., 1., &["look", "fx", "keyer", "spill"]), raw_item, true, locked));
        }
        Some(Key::Luma { low, high, softness, invert }) => {
            key_controls.push(number_control("fx_key_low", fx_inspector::field("Low", *low, 0.01, 0., *high, &["look", "fx", "keyer", "low"]), raw_item, true, locked));
            key_controls.push(number_control("fx_key_high", fx_inspector::field("High", *high, 0.01, *low, 1., &["look", "fx", "keyer", "high"]), raw_item, true, locked));
            key_controls.push(number_control("fx_key_softness", fx_inspector::field("Softness", *softness, 0.01, 0., 1., &["look", "fx", "keyer", "softness"]), raw_item, true, locked));
            key_controls.push(toggle_control("fx_key_invert", "Invert", *invert, locked));
        }
        None => {}
    }
    if fx.secondary.is_some() {
        key_controls.push(readout_control("fx_secondary_note", "Secondary", "A secondary grade is set. Edit it in TSX or with plastic fx set."));
    }
    out.push(json!({"id": "fx_key", "title": "Key", "controls": key_controls}));

    // Mask
    let mask_kind = match fx.mask.as_ref().map(|m| &m.shape) {
        None => "off", Some(Shape::Rect { .. }) => "rect", Some(Shape::Ellipse { .. }) => "ellipse", Some(Shape::Polygon { .. }) => "polygon",
    };
    let mut mask_controls = vec![choice_control("fx_mask_mode", "Mask", mask_kind, vec![
        json!({"id": "off", "label": "Off"}), json!({"id": "rect", "label": "Rectangle"}), json!({"id": "ellipse", "label": "Ellipse"}),
    ], "segmented", locked)];
    if let Some(mask) = &fx.mask {
        match &mask.shape {
            Shape::Rect { x, y, w, h, .. } | Shape::Ellipse { x, y, w, h } => {
                mask_controls.push(number_control("fx_mask_x", fx_inspector::field("Centre X", *x, 0.01, -1., 2., &["look", "fx", "mask", "shape", "x"]), raw_item, false, locked));
                mask_controls.push(number_control("fx_mask_y", fx_inspector::field("Centre Y", *y, 0.01, -1., 2., &["look", "fx", "mask", "shape", "y"]), raw_item, false, locked));
                mask_controls.push(number_control("fx_mask_w", fx_inspector::field("Width", *w, 0.01, 0.01, 2., &["look", "fx", "mask", "shape", "w"]), raw_item, false, locked));
                mask_controls.push(number_control("fx_mask_h", fx_inspector::field("Height", *h, 0.01, 0.01, 2., &["look", "fx", "mask", "shape", "h"]), raw_item, false, locked));
            }
            Shape::Polygon { points } => {
                mask_controls.push(readout_control("fx_mask_polygon", "Shape", format!("Polygon, {} points. Edit it in TSX or with plastic fx set.", points.len())));
            }
        }
        if let Shape::Rect { roundness, .. } = &mask.shape {
            mask_controls.push(number_control("fx_mask_roundness", fx_inspector::field("Roundness", *roundness, 0.05, 0., 1., &["look", "fx", "mask", "shape", "roundness"]), raw_item, true, locked));
        }
        mask_controls.push(number_control("fx_mask_feather", fx_inspector::field("Feather", mask.feather, 2., 0., 400., &["look", "fx", "mask", "feather"]), raw_item, false, locked));
        mask_controls.push(number_control("fx_mask_expand", fx_inspector::field("Expand", mask.expand, 2., -400., 400., &["look", "fx", "mask", "expand"]), raw_item, false, locked));
        mask_controls.push(toggle_control("fx_mask_invert", "Invert", mask.invert, locked));
        if let Some(track) = mask.track {
            mask_controls.push(readout_control("fx_mask_track", "Tracking", format!("Follows a point tracked from {:.2} s.", track.at.secs())));
            mask_controls.push(action_control("fx_mask_untrack", "Stop following", locked, true));
        }
        if video {
            mask_controls.extend(follow_control(project, raw_item, at, "Follow a point…", "mask", locked));
        }
    }
    out.push(json!({"id": "fx_mask", "title": "Mask", "controls": mask_controls}));

    // Detail
    let mut detail = vec![
        toggle_control("fx_denoise", "Denoise", fx.denoise.is_some(), locked),
        toggle_control("fx_sharpen", "Sharpen", fx.sharpen.is_some(), locked),
        toggle_control("fx_directional_blur", "Directional blur", fx.directional_blur.is_some(), locked),
    ];
    if video {
        detail.push(toggle_control("fx_deflicker", "Deflicker", fx.deflicker.is_some(), locked));
        let mut faces = toggle_control("fx_face_blur", "Face blur", fx.face_blur.is_some(), locked);
        // The renderer needs the faces first, so switching it on is work, not an edit.
        faces["job"] = json!("subject.faces");
        detail.push(faces);
    }
    if let Some(d) = fx.denoise {
        detail.push(number_control("fx_denoise_amount", fx_inspector::field("Denoise", d.amount, 0.05, 0., 1., &["look", "fx", "denoise", "amount"]), raw_item, true, locked));
    }
    if let Some(s) = fx.sharpen {
        detail.push(number_control("fx_sharpen_amount", fx_inspector::field("Sharpen", s.amount, 0.05, 0., 1., &["look", "fx", "sharpen", "amount"]), raw_item, true, locked));
        detail.push(number_control("fx_sharpen_radius", fx_inspector::field("Sharpen radius", s.radius, 0.25, 0.25, 10., &["look", "fx", "sharpen", "radius"]), raw_item, false, locked));
    }
    if let Some(b) = fx.directional_blur {
        detail.push(number_control("fx_directional_blur_amount", fx_inspector::field("Blur length", b.amount, 1., 0., 200., &["look", "fx", "directionalBlur", "amount"]), raw_item, false, locked));
        detail.push(number_control("fx_directional_blur_angle", fx_inspector::field("Blur angle", b.angle, 5., -180., 180., &["look", "fx", "directionalBlur", "angle"]), raw_item, false, locked));
    }
    if let Some(d) = fx.deflicker {
        detail.push(number_control("fx_deflicker_amount", fx_inspector::field("Deflicker", d.amount, 0.05, 0., 1., &["look", "fx", "deflicker", "amount"]), raw_item, true, locked));
    }
    if let Some(f) = fx.face_blur {
        detail.push(number_control("fx_face_blur_amount", fx_inspector::field("Face blur", f.amount, 1., 0., 100., &["look", "fx", "faceBlur", "amount"]), raw_item, false, locked));
        detail.push(number_control("fx_face_blur_expand", fx_inspector::field("Box scale", f.expand, 0.05, 0.5, 3., &["look", "fx", "faceBlur", "expand"]), raw_item, false, locked));
        let st = if f.style == FaceBlurStyle::Pixelate { "pixelate" } else { "blur" };
        detail.push(choice_control("fx_face_blur_style", "Style", st, vec![
            json!({"id": "blur", "label": "Blur"}), json!({"id": "pixelate", "label": "Pixelate"}),
        ], "segmented", locked));
        detail.push(job_control("fx_faces_find", "Find the faces again", "subject.faces", json!({}), locked));
    }
    out.push(json!({"id": "fx_detail", "title": "Detail", "controls": detail}));

    // Style
    let mut style = vec![
        toggle_control("fx_drop_shadow", "Shadow", fx.drop_shadow.is_some(), locked),
        toggle_control("fx_stroke", "Stroke", fx.stroke.is_some(), locked),
        toggle_control("fx_glow", "Glow", fx.glow.is_some(), locked),
    ];
    if let Some(sh) = &fx.drop_shadow {
        style.push(color_control("fx_shadow_color", "Shadow colour", Some(&sh.color), false, locked));
        style.push(number_control("fx_shadow_opacity", fx_inspector::field("Opacity", sh.opacity, 0.05, 0., 1., &["look", "fx", "dropShadow", "opacity"]), raw_item, true, locked));
        style.push(number_control("fx_shadow_distance", fx_inspector::field("Distance", sh.distance, 1., 0., 200., &["look", "fx", "dropShadow", "distance"]), raw_item, false, locked));
        style.push(number_control("fx_shadow_angle", fx_inspector::field("Light angle", sh.angle, 5., -180., 360., &["look", "fx", "dropShadow", "angle"]), raw_item, false, locked));
        style.push(number_control("fx_shadow_blur", fx_inspector::field("Shadow blur", sh.blur, 1., 0., 200., &["look", "fx", "dropShadow", "blur"]), raw_item, false, locked));
    }
    if let Some(st) = &fx.stroke {
        style.push(color_control("fx_stroke_color", "Stroke colour", Some(&st.color), false, locked));
        style.push(number_control("fx_stroke_width", fx_inspector::field("Thickness", st.width, 1., 0., 100., &["look", "fx", "stroke", "width"]), raw_item, false, locked));
    }
    if let Some(gl) = &fx.glow {
        style.push(color_control("fx_glow_color", "Glow colour", Some(&gl.color), false, locked));
        style.push(number_control("fx_glow_radius", fx_inspector::field("Glow radius", gl.radius, 1., 0., 200., &["look", "fx", "glow", "radius"]), raw_item, false, locked));
        style.push(number_control("fx_glow_intensity", fx_inspector::field("Intensity", gl.intensity, 0.05, 0., 2., &["look", "fx", "glow", "intensity"]), raw_item, true, locked));
    }
    out.push(json!({"id": "fx_style", "title": "Style", "controls": style}));

    // Distort
    let (pin, blur, tilt) = (fx.corner_pin.is_some(), fx.motion_blur.is_some(), fx.tilt.is_some());
    let mut distort = vec![
        toggle_control("fx_lens", "Lens correction", fx.lens_correction.is_some(), locked),
        toggle_control("fx_corner_pin", "Corner pin", pin, locked || (!pin && (blur || tilt))),
        toggle_control("fx_motion_blur", "Motion blur", blur, locked || (!blur && (pin || tilt))),
        toggle_control("fx_tilt", "Tilt", tilt, locked || (!tilt && (pin || blur))),
        toggle_control("fx_stretch", "Stretch", fx.stretch.is_some(), locked),
    ];
    if (pin as u8 + blur as u8 + tilt as u8) > 0 {
        distort.push(readout_control("fx_distort_conflict", "Note", "Only one of Corner pin, Motion blur and Tilt works at a time."));
    }
    if let Some(l) = fx.lens_correction {
        distort.push(number_control("fx_lens_k1", fx_inspector::field("K1", l.k1, 0.01, -1., 1., &["look", "fx", "lensCorrection", "k1"]), raw_item, true, locked));
        distort.push(number_control("fx_lens_k2", fx_inspector::field("K2", l.k2, 0.01, -1., 1., &["look", "fx", "lensCorrection", "k2"]), raw_item, true, locked));
    }
    if let Some(cp) = fx.corner_pin {
        distort.push(readout_control("fx_corner_pin_note", "Corners", fx_inspector::CORNER_NOTE));
        distort.extend(fx_inspector::corner_fields(&cp).into_iter().map(|(id, f)| number_control(id, f, raw_item, false, locked)));
    }
    if let Some(mb) = fx.motion_blur {
        distort.push(number_control("fx_motion_blur_shutter", fx_inspector::field("Shutter", mb.shutter, 0.05, 0., 1., &["look", "fx", "motionBlur", "shutter"]), raw_item, true, locked));
    }
    if let Some(t) = fx.tilt {
        distort.push(number_control("fx_tilt_x", fx_inspector::field("Tilt X", t.x, 1., -85., 85., &["look", "fx", "tilt", "x"]), raw_item, true, locked));
        distort.push(number_control("fx_tilt_y", fx_inspector::field("Tilt Y", t.y, 1., -85., 85., &["look", "fx", "tilt", "y"]), raw_item, true, locked));
        distort.push(number_control("fx_tilt_perspective", fx_inspector::field("Perspective", t.perspective, 0.1, 0.5, 20., &["look", "fx", "tilt", "perspective"]), raw_item, false, locked));
    }
    if let Some(s) = fx.stretch {
        distort.push(number_control("fx_stretch_x", fx_inspector::field("Width", s.x, 0.05, 0.05, 10., &["look", "fx", "stretch", "x"]), raw_item, false, locked));
        distort.push(number_control("fx_stretch_y", fx_inspector::field("Height", s.y, 0.05, 0.05, 10., &["look", "fx", "stretch", "y"]), raw_item, false, locked));
    }
    out.push(json!({"id": "fx_distort", "title": "Distort", "controls": distort}));

    // Movement
    let mut mov = vec![
        toggle_control("fx_shake", "Shake", fx.shake.is_some(), locked),
        toggle_control("fx_echo", "Echo", fx.echo.is_some(), locked),
        toggle_control("fx_posterize", "Posterize time", fx.posterize_time.is_some(), locked),
    ];
    if let Some(sh) = fx.shake {
        mov.push(number_control("fx_shake_amount", fx_inspector::field("Shake", sh.amount, 1., 0., 400., &["look", "fx", "shake", "amount"]), raw_item, false, locked));
        mov.push(number_control("fx_shake_frequency", fx_inspector::field("Per second", sh.frequency, 1., 0., 60., &["look", "fx", "shake", "frequency"]), raw_item, false, locked));
        mov.push(number_control("fx_shake_rotation", fx_inspector::field("Shake turn", sh.rotation, 0.1, 0., 45., &["look", "fx", "shake", "rotation"]), raw_item, false, locked));
        mov.push(with_note(number_control("fx_shake_decay", fx_inspector::field("Stops after", sh.decay, 0.1, 0., 60., &["look", "fx", "shake", "decay"]), raw_item, false, locked), "0 keeps shaking."));
    }
    if let Some(ec) = fx.echo {
        mov.push(number_control("fx_echo_count", fx_inspector::field("Copies", ec.count.into(), 1., 1., 8., &["look", "fx", "echo", "count"]), raw_item, false, locked));
        mov.push(number_control("fx_echo_delay", fx_inspector::field("Copy delay", ec.delay, 0.01, 0.01, 5., &["look", "fx", "echo", "delay"]), raw_item, false, locked));
        mov.push(number_control("fx_echo_decay", fx_inspector::field("Copy opacity", ec.decay, 0.05, 0., 1., &["look", "fx", "echo", "decay"]), raw_item, true, locked));
        let mode = match ec.mode { EchoMode::Front => "front", EchoMode::Behind => "behind", EchoMode::Lighten => "lighten" };
        mov.push(choice_control("fx_echo_mode", "Draw", mode, vec![
            json!({"id": "front", "label": "In front"}), json!({"id": "behind", "label": "Behind"}), json!({"id": "lighten", "label": "Light trails"}),
        ], "segmented", locked));
    }
    if let Some(pt) = fx.posterize_time {
        mov.push(number_control("fx_posterize_fps", fx_inspector::field("Frame rate", pt.fps, 1., 0.5, 120., &["look", "fx", "posterizeTime", "fps"]), raw_item, false, locked));
    }
    out.push(json!({"id": "fx_movement", "title": "Movement", "controls": mov}));

    out.push(track_matte_section(project, raw_item, fx.track_matte.as_ref(), locked));

    // Input
    let log = match fx.log_input {
        None => "none", Some(LogInput::SLog3) => "s-log3", Some(LogInput::VLog) => "v-log", Some(LogInput::AppleLog) => "apple-log",
    };
    out.push(json!({
        "id": "fx_input",
        "title": "Input",
        "controls": [choice_control("fx_log_input", "Log input", log, vec![
            json!({"id": "none", "label": "None"}), json!({"id": "s-log3", "label": "S-Log3"}),
            json!({"id": "v-log", "label": "V-Log"}), json!({"id": "apple-log", "label": "Apple Log"}),
        ], "segmented", locked)],
    }));

    out
}

/// Another clip's shape or brightness decides where this one shows.
fn track_matte_section(project: &Project, item: &Item, matte: Option<&plastic_core::fx::TrackMatte>, locked: bool) -> Value {
    let mut shapes = options([("", "None")]);
    shapes.extend(matte_shapes(project, item).map(|shape| json!({"id": shape.id, "label": shape.name})));
    let mut controls = vec![with_note(choice_control("fx_track_matte", "Shape from", matte.map_or("", |m| &m.item), shapes, "menu", locked),
        "This clip shows only inside the other one, which is then not drawn itself.")];
    if let Some(matte) = matte {
        let mode = if matte.mode == plastic_core::fx::MatteMode::Luma { "luma" } else { "alpha" };
        controls.push(choice_control("fx_track_matte_mode", "Use its", mode, options([("alpha", "Shape"), ("luma", "Brightness")]), "segmented", locked));
        controls.push(toggle_control("fx_track_matte_invert", "Invert", matte.invert, locked));
    }
    json!({"id": "fx_track_matte", "title": "Track matte", "controls": controls})
}

/// The clips that can shape `item`: pictures at the same time that no other clip shapes.
fn matte_shapes<'a>(project: &'a Project, item: &'a Item) -> impl Iterator<Item = &'a Item> {
    project.tracks.iter().filter(|track| track.visible).flat_map(|track| &track.items)
        .filter(|other| other.id != item.id && !other.hidden && other.start < item.end && item.start < other.end)
        .filter(|other| panels::look_of(other).is_some_and(|look| look.fx.track_matte.is_none()))
}

fn audio_fx_section(item: &Item, locked: bool) -> Option<Value> {
    let (_, _, gain, _) = item.content.sound()?;
    let fx = gain.fx;
    let eq_on = !fx.eq.is_empty();
    let mut controls = vec![
        number_control("fx_pan", fx_inspector::field("Pan", fx.pan, 0.05, -1., 1., &["sound", "fx", "pan"]), item, true, locked),
        toggle_control("fx_eq", "EQ", eq_on, locked),
        toggle_control("fx_de_esser", "De-esser", fx.de_esser.is_some(), locked),
        toggle_control("fx_duck", "Duck under speech", fx.duck.is_some(), locked),
        toggle_control("fx_reverb", "Reverb", fx.reverb.is_some(), locked),
        toggle_control("fx_delay", "Delay", fx.delay.is_some(), locked),
    ];
    for (n, band) in fx.eq.as_slice().iter().enumerate() {
        let [kind_path, freq_path, gain_path, q_path] = fx_sound::BAND_PATHS[n];
        let kind_str = fx_sound::KINDS.iter().find(|(k, ..)| *k == band.kind).map_or("peak", |(_, id, _)| *id);
        let opts = fx_sound::KINDS.iter().map(|(_, id, label)| json!({"id": id, "label": label})).collect();
        controls.push(choice_control(&format!("fx_eq_{n}_kind"), fx_sound::BANDS[n], kind_str, opts, "menu", locked));
        controls.push(number_control(&format!("fx_eq_{n}_freq"), fx_inspector::field("Frequency", band.freq, fx_sound::frequency_step(band.freq), 20., 20000., freq_path), item, false, locked));
        if !matches!(band.kind, BandKind::HighPass | BandKind::LowPass) {
            controls.push(number_control(&format!("fx_eq_{n}_gain"), fx_inspector::field("Band gain", band.gain_db, 0.5, -24., 24., gain_path), item, false, locked));
        }
        controls.push(number_control(&format!("fx_eq_{n}_q"), fx_inspector::field("Q", band.q, 0.1, 0.1, 10., q_path), item, false, locked));
        controls.push(action_control(&format!("fx_eq_{n}_remove"), &format!("Remove {}", fx_sound::BANDS[n]), locked, true));
        let _ = kind_path;
    }
    if eq_on && fx.eq.as_slice().len() < 4 {
        controls.push(action_control("fx_eq_add", "Add EQ band", locked, false));
    }
    if let Some(d) = fx.de_esser {
        controls.push(number_control("fx_de_ess_amount", fx_inspector::field("De-ess", d.amount, 0.05, 0., 1., &["sound", "fx", "deEsser", "amount"]), item, true, locked));
        controls.push(number_control("fx_de_ess_freq", fx_inspector::field("Frequency", d.freq, fx_sound::frequency_step(d.freq), 1000., 16000., &["sound", "fx", "deEsser", "freq"]), item, false, locked));
    }
    if let Some(d) = fx.duck {
        controls.push(number_control("fx_duck_amount", fx_inspector::field("Duck by", d.amount_db, 1., -40., 0., &["sound", "fx", "duck", "amountDb"]), item, false, locked));
        controls.push(number_control("fx_duck_threshold", fx_inspector::field("Threshold", d.threshold_db, 1., -70., 0., &["sound", "fx", "duck", "thresholdDb"]), item, false, locked));
        controls.push(number_control("fx_duck_attack", fx_inspector::field("Attack", d.attack, 0.05, 0., 2., &["sound", "fx", "duck", "attack"]), item, false, locked));
        controls.push(number_control("fx_duck_release", fx_inspector::field("Release", d.release, 0.05, 0., 5., &["sound", "fx", "duck", "release"]), item, false, locked));
    }
    if let Some(r) = fx.reverb {
        controls.push(number_control("fx_reverb_mix", fx_inspector::field("Reverb mix", r.mix, 0.05, 0., 1., &["sound", "fx", "reverb", "mix"]), item, true, locked));
        controls.push(number_control("fx_reverb_decay", fx_inspector::field("Decay", r.decay, 0.1, 0.1, 8., &["sound", "fx", "reverb", "decay"]), item, false, locked));
        controls.push(number_control("fx_reverb_pre_delay", fx_inspector::field("Pre-delay", r.pre_delay, 0.01, 0., 0.5, &["sound", "fx", "reverb", "preDelay"]), item, false, locked));
    }
    if let Some(d) = fx.delay {
        controls.push(number_control("fx_delay_time", fx_inspector::field("Delay time", d.time, 0.05, 0.01, 2., &["sound", "fx", "delay", "time"]), item, false, locked));
        controls.push(number_control("fx_delay_feedback", fx_inspector::field("Feedback", d.feedback, 0.05, 0., 0.95, &["sound", "fx", "delay", "feedback"]), item, true, locked));
        controls.push(number_control("fx_delay_mix", fx_inspector::field("Delay mix", d.mix, 0.05, 0., 1., &["sound", "fx", "delay", "mix"]), item, true, locked));
    }
    if let Some(keys) = fx.volume_keyframes {
        controls.push(readout_control("fx_volume_keys", "Volume keys", format!("{} keys replace the volume. Edit them in Audio › Volume over time.", keys.as_slice().len())));
    }
    if let Some(keys) = fx.low_pass_keyframes {
        controls.push(readout_control("fx_low_pass_keys", "Low-pass keys", format!("{} keys sweep the cutoff. Edit them in Audio › Volume over time.", keys.as_slice().len())));
    }
    Some(json!({"id": "audio_fx", "title": "Audio effects", "controls": controls}))
}

fn title_animation_section(item: &Item, selection: &BTreeSet<String>, locked: bool) -> Option<Value> {
    if !matches!(item.content, Content::Text { .. }) || selection.len() > 1 { return None; }
    let max_duration = (item.end - item.start).secs().max(0.05);
    let edge_json = |edge: motion_inspector::TitleEdge, id: &str| {
        let cur = edge.current(item);
        let preset = cur.map_or("none", |a| a.preset.as_str());
        let number = |leaf: &str, label, value, min, path| {
            number_control(&format!("title_animation_{id}_{leaf}"), fx_inspector::field(label, value, 0.05, min, max_duration, path), item, true, locked)
        };
        let [duration, delay] = edge.fields();
        json!({
            "preset": preset,
            "timing": [
                number("duration", "Duration", cur.and_then(|a| a.duration).unwrap_or(0.6).into(), 0.05, duration),
                number("delay", "Delay", cur.map_or(0., |a| a.delay).into(), 0., delay),
            ],
            "easing": cur.and_then(|a| a.extras.get("easing")).and_then(Value::as_str).unwrap_or("ease-in-out"),
        })
    };
    Some(json!({
        "id": "title_animation",
        "title": "Animation",
        "controls": [json!({
            "id": "title_animation",
            "kind": "title_animation",
            "label": "Animation",
            "in": edge_json(motion_inspector::TitleEdge::In, "in"),
            "out": edge_json(motion_inspector::TitleEdge::Out, "out"),
            "groups": title_animation_groups_json(),
            "easings": options(EASINGS),
            "disabled": locked,
        })],
    }))
}

fn speed_section(item: &Item, at: Time, locked: bool) -> Option<Value> {
    let speed = *fx_sound::speed_of(item)?;
    let slowed = fx_sound::slowed(&speed);
    let ramp_info = speed.ramp.map(|keys| {
        let rates = keys.as_slice().iter().map(|k| k.value);
        let (low, high) = rates.fold((f32::MAX, f32::MIN), |(lo, hi), r| (lo.min(r), hi.max(r)));
        format!("{} keys, {low:.2}× to {high:.2}×.", keys.as_slice().len())
    });
    let points = speed.ramp.map(|keys| ramp_controls(keys.as_slice(), item, locked)).unwrap_or_default();
    let interp = serde_json::to_value(speed.interpolation).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "nearest".into());
    Some(json!({
        "id": "speed",
        "title": "Speed",
        "controls": [json!({
            "id": "speed",
            "kind": "speed",
            "label": "Speed",
            "rate": speed.rate,
            "number": number_control("speed_rate", fx_inspector::field(if speed.ramp.is_some() { "Average" } else { "Speed" },
                speed.rate.into(), 0.25, 0.05, 16., fx_sound::RATE), item, true, locked),
            "hold": number_control("freeze_hold", fx_inspector::field("Hold", 1., 0.25, 0.05, 30., fx_sound::HOLD), item, true, locked),
            "note": "The clip keeps its length. Faster speeds use more of the source.",
            "points": points,
            "ramp": speed.ramp.is_some(),
            "ramp_info": ramp_info,
            "show_interpolation": matches!(item.content, Content::Video { .. }) && slowed,
            "interpolation": interp,
            "interpolations": [
                {"id": "nearest", "label": "Nearest"},
                {"id": "blend", "label": "Blend"},
                {"id": "flow", "label": "Flow"},
            ],
            "presets": [
                {"id": "0.25", "label": "0.25×", "rate": 0.25},
                {"id": "0.5", "label": "0.5×", "rate": 0.5},
                {"id": "1", "label": "1×", "rate": 1.0},
                {"id": "1.5", "label": "1.5×", "rate": 1.5},
                {"id": "2", "label": "2×", "rate": 2.0},
                {"id": "4", "label": "4×", "rate": 4.0},
            ],
            "ramps": fx_sound::RAMPS.iter().enumerate().map(|(i, (id, label, _))| {
                json!({"id": id, "index": i, "label": label})
            }).collect::<Vec<_>>(),
            "inside": item.start < at && at < item.end,
            "disabled": locked,
        })],
    }))
}

/// The rate of a ramp at `local`. Rates change in straight lines between points.
fn ramp_rate(keys: &[Keyframe], local: Time) -> f32 {
    let next = keys.partition_point(|key| key.time <= local);
    match (next.checked_sub(1).and_then(|n| keys.get(n)), keys.get(next)) {
        (Some(a), Some(b)) => a.value + (b.value - a.value) * ((local - a.time).0 as f32 / (b.time - a.time).0 as f32),
        (Some(key), None) | (None, Some(key)) => key.value,
        (None, None) => 1.,
    }
}

/// Every point of a speed ramp as a time, a rate and a Remove button.
fn ramp_controls(keys: &[Keyframe], item: &Item, locked: bool) -> Vec<Value> {
    let end = item.end - item.start;
    keys.iter().enumerate().flat_map(|(n, key)| {
        let from = n.checked_sub(1).map_or(Time::ZERO, |n| keys[n].time);
        let to = keys.get(n + 1).map_or(end, |next| next.time);
        let number = |leaf: &str, label: &str, f| {
            let mut control = number_control(&format!("speed_key:{n}:{leaf}"), f, item, true, locked);
            control["label"] = json!(format!("Point {} {label}", n + 1));
            control
        };
        [
            number("time", "at", fx_inspector::field("Hold", key.time.secs(), 0.1, from.secs(), to.secs(), fx_sound::RATE)),
            number("rate", "speed", fx_inspector::field("Speed", key.value.into(), 0.05, 0., 16., fx_sound::RATE)),
            action_control(&format!("speed_key:{n}:remove"), &format!("Remove point {}", n + 1), locked, true),
        ]
    }).collect()
}

fn built_in_effects_section(item: &Item, locked: bool) -> Option<Value> {
    if matches!(item.content, Content::Video { .. } | Content::Image { .. }) && !locked {
        let controls = shader_ui::BUILT_INS.iter().map(|(kind, name)| {
            action_control(&format!("effect_add_{kind}"), &format!("Add {name}"), locked, false)
        }).collect::<Vec<_>>();
        return Some(json!({"id": "effects", "title": "Effects", "controls": controls}));
    }
    let Content::Adjustment { effects, .. } = &item.content else { return None };
    let first = effects.first()?;
    let kind = first.get("type")?.as_str()?;
    let (name, specs): (_, &[(&'static str, &'static str, &'static [&'static str], f64, f64, f64)]) = match kind {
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
        "paper-cutout" => ("Paper Cutout", shader_ui::PAPER_FIELDS),
        _ => return None,
    };
    let animate = first["animate"].as_bool().unwrap_or(true);
    let mut controls = Vec::new();
    for &(id, label, path, min, max, step) in specs {
        let key = path[2];
        let timing = matches!(key, "entryDuration" | "exitDuration");
        if timing && !animate { continue; }
        let max = if timing { (item.end - item.start).secs().clamp(min, max) } else { max };
        let default = match key {
            "softness" => 0.4, "threshold" => 0.6, "radius" if kind == "vignette" => 0.5,
            "radius" => 8., "size" => 1., "shift" => 0.07, "tiles" => 4., "roughness" => 0.82,
            "entryDuration" => 0.65, "exitDuration" => 0.45, _ => 0.,
        };
        let value = first[key].as_f64().unwrap_or(default);
        let f = Field { label, value: if timing { value.clamp(min, max) } else { value }, min, max, step, path };
        controls.push(number_control(id, f, item, true, locked));
    }
    if kind == "paper-cutout" {
        controls.push(toggle_control("paper_animate", "Animate In & Out", animate, locked));
    }
    if kind == "grain" {
        let mono = first["monochrome"].as_bool().unwrap_or(true);
        controls.push(choice_control("grain_mode", "Color", if mono { "mono" } else { "color" }, vec![
            json!({"id": "mono", "label": "Mono"}), json!({"id": "color", "label": "Color"}),
        ], "segmented", locked));
    }
    Some(json!({"id": "effects", "title": name, "controls": controls}))
}

fn colour_sections(
    project: &Project, item: &Item, look: &plastic_core::model::Look,
    selection: &BTreeSet<String>, has_grade: bool, locked: bool, read_only: bool,
) -> Vec<Value> {
    let mut sections = Vec::new();
    let grade = GradeClipboard::from_look(look);
    let graded = grade != GradeClipboard::default();
    let many = selection.len() > 1;
    let adjustment = matches!(item.content, Content::Adjustment { .. });
    let targets_count = panels::grade_targets(project, selection, &item.id).count();
    let any_graded = panels::grade_targets(project, selection, &item.id)
        .any(|i| panels::color_look(i).is_some_and(|l| GradeClipboard::from_look(&l) != GradeClipboard::default()));

    // Actions
    let paste_label = if many { format!("Paste grade to {targets_count} clips") } else { "Paste grade".into() };
    let reset_label = if many { format!("Reset grade on {targets_count} clips") } else { "Reset all grading".into() };
    let actions = vec![
        action_control("grade_copy", "Copy grade", !(graded && !adjustment && !many), false),
        action_control("grade_paste", &paste_label,
            read_only || !(targets_count > 0 && (many || !adjustment) && has_grade), false),
        action_control("grade_reset", &reset_label,
            read_only || !(targets_count > 0 && any_graded), true),
    ];
    sections.push(json!({"id": "colour_actions", "title": "Grade", "controls": actions}));

    if !many && matches!(item.content, Content::Video { .. } | Content::Image { .. }) {
        let references: Vec<Value> = project.media.iter()
            .filter(|(_, media)| matches!(media.kind, MediaKind::Video { .. } | MediaKind::Image { .. }))
            .map(|(id, media)| json!({"id": id, "name": media.name})).collect();
        sections.push(json!({"id": "colour_auto", "title": "Automatic", "controls": [
            job_control("auto_wb", "Balance white", "subject.auto_colour", json!({"mode": "wb"}), locked),
            job_control("auto_levels", "Set exposure and contrast", "subject.auto_colour", json!({"mode": "color"}), locked),
            json!({"id": "match_look", "kind": "match_look", "label": "Match a picture…", "media": references,
                "strength": {"min": 0., "max": 1., "value": 1.}, "disabled": locked}),
        ]}));
    }

    // LUT
    if !many {
        let mut lut_controls = vec![action_control("lut_import", "Import .cube LUT…", locked, false)];
        if let Some(lut) = &look.color.lut {
            let path = if adjustment { &["grade", "lut", "intensity"][..] } else { &["look", "color", "lut", "intensity"][..] };
            let f = Field { label: "LUT intensity", value: f64::from(lut.intensity), step: 0.01, min: 0., max: 1., path };
            lut_controls.push(number_control("lut_intensity", f, item, true, locked));
            let stage = if lut.stage == LutStage::Input { "input" } else { "look" };
            lut_controls.push(choice_control("lut_stage", "Order", stage, vec![
                json!({"id": "input", "label": "First"}), json!({"id": "look", "label": "Last"}),
            ], "segmented", locked));
            lut_controls.push(action_control("lut_remove", "Remove LUT", locked, true));
        }
        sections.push(json!({"id": "colour_lut", "title": "LUT", "controls": lut_controls}));
    }

    // Adjust sliders
    let sliders: Vec<Value> = panels::colour_fields(item, look).into_iter().enumerate()
        .map(|(n, f)| number_control(&format!("colour_{n}"), f, item, true, locked))
        .collect();
    sections.push(json!({"id": "colour_adjust", "title": "Adjust", "controls": sliders}));

    // Wheels (single clip)
    if !many {
        let mut g = u6d_color::grade(item, look);
        let wheels: Vec<Value> = Wheel::ALL.into_iter().map(|wheel| {
            let (key, label, _) = wheel.field();
            let (x, y) = u6d_color::puck(*wheel.balance(&mut g));
            json!({"id": format!("wheel:{key}"), "kind": "wheel", "label": label, "x": x, "y": y, "draft": !locked})
        }).collect();
        let mut controls = vec![json!({"id": "grade_wheels", "kind": "wheels", "label": "Colour wheels", "wheels": wheels, "disabled": locked})];
        for wheel in Wheel::ALL {
            let (key, label, path) = wheel.field();
            let luma = fx_inspector::field("Luma", wheel.balance(&mut g).y.unwrap_or_default().into(), 0.01, -0.5, 0.5, path);
            let mut luma = number_control(&format!("wheel_luma:{key}"), luma, item, true, locked);
            luma["label"] = json!(format!("{label} luma"));
            controls.push(luma);
        }
        let saturation = fx_inspector::field("Grade saturation", g.saturation.into(), 0.01, 0., 2., &["look", "grade", "saturation"]);
        controls.push(number_control("grade_saturation", saturation, item, true, locked));
        sections.push(json!({"id": "colour_wheels", "title": "Wheels", "controls": controls}));

        // Curves (single clip)
        let channels: Vec<Value> = Channel::TONE.into_iter().chain(Channel::KEYED).map(|ch| {
            let (id, label, color) = ch.field();
            let points = u6d_curves::curve_points(look, ch);
            // A single known point shows where the phone puts its own.
            let marker = [[0.25, 0.75]];
            let mut draft = json!(ch.edit(item, &marker));
            fill(&mut draft, &json!(marker), &json!("$points"));
            json!({
                "id": id, "label": label, "color": format!("#{color:06X}"),
                "tone": ch.is_tone(),
                "points": points,
                "samples": samples(ch, &points),
                "edit": if locked { Value::Null } else { draft },
            })
        }).collect();
        sections.push(json!({
            "id": "colour_curves",
            "title": "Curves",
            "controls": [json!({
                "id": "grade_curves",
                "kind": "curves",
                "label": "Curves",
                "channels": channels,
                "gap": u6d_curves::GAP,
                "disabled": locked,
            })],
        }));
    } else {
        sections.push(json!({
            "id": "colour_single_hint",
            "title": "Wheels & Curves",
            "controls": [readout_control("colour_single_hint", "Note", "Select one clip to grade wheels and curves.")],
        }));
    }

    sections.push(json!({
        "id": "colour_scopes",
        "title": "Scopes",
        "controls": [action_control("scopes_open", "Show scopes", false, false)],
    }));

    sections
}

fn fill(node: &mut Value, marker: &Value, with: &Value) {
    if node == marker { node.clone_from(with); return; }
    match node {
        Value::Array(list) => for node in list { fill(node, marker, with); },
        Value::Object(map) => for node in map.values_mut() { fill(node, marker, with); },
        _ => {}
    }
}

/// The curve as the window draws it: 65 heights from left to right, 0 at the bottom.
fn samples(channel: Channel, points: &[[f32; 2]]) -> Vec<f64> {
    (0..=64).map(|n| thousandth(channel.to_graph(channel.sample(points, n as f32 / 64.)).into())).collect()
}

fn motion_sections(project: &Project, item: &Item, selection: &BTreeSet<String>, locked: bool) -> Vec<Value> {
    let mut sections = vec![json!({
        "id": "motion_keyframe",
        "title": "Keyframe",
        "controls": [action_control("key_add_four", "+ Keyframe at playhead", locked, false)],
    })];
    if motion_presets::is_picture_clip(item) && selection.len() <= 1 {
        let presets: Vec<Value> = motion_presets::MotionPreset::ALL.iter().map(|p| {
            json!({
                "id": p.id(),
                "label": p.label(),
                "detail": motion_presets::tooltip(item, *p),
            })
        }).collect();
        sections.push(json!({
            "id": "motion_presets",
            "title": "Motion presets",
            "controls": [json!({"id": "motion_presets", "kind": "motion_presets", "label": "Motion presets", "presets": presets, "disabled": locked})],
        }));
    }
    let total_cuts = panels::cuts(project).count();
    for (edge, incoming, label) in [("in", true, "In"), ("out", false, "Out")] {
        let tr = panels::transition_at(project, item, incoming);
        let cut = panels::cut_for(project, item, incoming);
        let preset = tr.as_ref().map_or("none", |t| t.preset.as_str());
        let duration = tr.as_ref().and_then(|t| t.duration).map_or_else(
            || f64::from(plastic_core::motion::default_duration(preset)),
            Time::secs,
        );
        let step = if preset == "mask-glitch" { 0.01 } else { 0.1 };
        let max_duration = cut.map_or(10., |c| c.maximum(preset).secs().max(step));
        let direction = tr.as_ref().and_then(|t| t.direction.as_deref()).and_then(panels::transition_direction)
            .or_else(|| preset.rsplit_once('-').and_then(|(_, s)| panels::transition_direction(s)))
            .unwrap_or(if preset == "fly" { "bottom" } else { "left" });
        let easing = tr.as_ref().and_then(|t| t.easing)
            .and_then(|v| serde_json::to_value(v).ok()).and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| if matches!(preset, "glitch" | "mask-glitch") { "linear".into() } else { "ease-in-out".into() });
        let directional = matches!(preset.split('-').next(), Some("fly" | "push" | "wipe" | "whip"));
        let cut_info = cut.map(|c| json!({
            "outgoing": c.outgoing.name,
            "incoming": c.incoming.name,
            "outgoing_key": still_key(c.outgoing, true, project.canvas.fps),
            "incoming_key": still_key(c.incoming, false, project.canvas.fps),
            "count": total_cuts,
        }));
        let length = fx_inspector::field("Duration", duration, step, step, max_duration, &["look", "transition"]);
        sections.push(json!({
            "id": format!("transition_{edge}"),
            "title": format!("Transition · {label}"),
            "controls": [json!({
                "id": format!("transition_{edge}"),
                "kind": "transition",
                "edge": edge,
                "label": label,
                "preset": preset,
                "length": number_control(&format!("transition_{edge}_length"), length, item, true, locked || preset == "none"),
                "directional": directional,
                "direction": direction,
                "directions": options([("left", "←"), ("right", "→"), ("top", "↑"), ("bottom", "↓")]),
                "easings": options(EASINGS),
                "easing": easing,
                "groups": transition_groups_json(),
                "cut": cut_info,
                "disabled": locked,
            })],
        }));
    }
    sections
}

fn keyframes_sections(project: &Project, item: &Item, frame: u64, has_clipboard: bool, locked: bool) -> Vec<Value> {
    let Some(look) = panels::look_of(item) else { return Vec::new() };
    let fps = project.canvas.fps;
    let total = frame_count(project);
    let beside = |forward| workflow::neighbour_key(item, frame, fps, total, forward);
    let local = keyed_edit::local_time(item, Time::of_frame(frame, fps));
    let duration = item.end.0.saturating_sub(item.start.0);
    let properties: Vec<Value> = workflow::PROPERTIES.into_iter().filter(|(prop, _)| workflow::property_visible_in_keys(look, *prop))
        .map(|(prop, label)| {
            let prop_id = serde_json::to_value(prop).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            let track = look.keyframes.iter().find(|t| t.property == prop);
            let loop_mode = match track.and_then(|t| t.repeat) {
                None => "off",
                Some(Repeat::Repeat) => "repeat",
                Some(Repeat::PingPong) => "ping_pong",
            };
            let keys: Vec<Value> = track.map(|t| t.keyframes.iter().map(|k| {
                let ease = t.ease_from(k);
                let ease_str = String::from(ease);
                let bezier = if let Easing::CubicBezier(pts) = ease {
                    Some(pts.map(|v| f64::from(v) / 1000.))
                } else { None };
                json!({
                    "time": k.time.0,
                    "secs": k.time.secs(),
                    "value": k.value,
                    "ease": ease_str,
                    "ease_label": workflow::curve_label(ease),
                    "bezier": bezier,
                })
            }).collect()).unwrap_or_default();
            json!({
                "id": prop_id,
                "label": label,
                "loop": loop_mode,
                "curve": track.and_then(|track| workflow::row_curve(track, None)).map(String::from),
                "keys": keys,
            })
        }).collect();
    let named: Vec<Value> = Easing::NAMED.iter().map(|(id, e)| json!({"id": id, "label": workflow::curve_label(*e)})).collect();
    vec![json!({
        "id": "keyframes",
        "title": "Keyframes",
        "controls": [json!({
            "id": "keyframes",
            "kind": "keyframes",
            "label": "Keyframes",
            "playhead_local": local.0,
            "previous": beside(false),
            "next": beside(true),
            "duration": duration,
            "fps": fps,
            "has_clipboard": has_clipboard,
            "clipboard_property": lock(&KEYFRAMES).as_ref().map(|copied| copied.property),
            "properties": properties,
            "named_easings": named,
            "disabled": locked,
        })],
    })]
}

fn caption_general_sections(
    project: &Project, item: &Item, style: &plastic_core::model::CaptionStyle,
    words: &[plastic_core::model::Word], text: &str, locked: bool,
) -> Vec<Value> {
    let count = style.segments.first().map_or(words.len().max(1), |s| s.words.len());
    let position = match style.position {
        None => "auto",
        Some(CaptionPosition::Top) => "top",
        Some(CaptionPosition::Center) => "center",
        Some(CaptionPosition::Bottom) => "bottom",
    };
    let background = style.overrides.background_color.as_ref().map(|color| {
        if color.len() == 7 && let Some(opacity) = style.overrides.background_opacity.filter(|a| *a < 1.0) {
            format!("{color}{:02X}", (opacity.clamp(0.0, 1.0) * 255.0).round() as u8)
        } else {
            color.clone()
        }
    });
    let behind = item.behind_subject();
    let _ = (project, text);
    vec![
        json!({
            "id": "caption_layout",
            "title": "Layout",
            "controls": [
                json!({"id": "caption_words_per_line", "kind": "number", "label": "Words per line", "value": count, "min": 1, "max": 20, "step": 1, "grid": 1, "unit": "", "percent": false, "log": false, "slider": false, "animated": false, "display": count.to_string(), "disabled": locked}),
                choice_control("caption_position", "Position", position, vec![
                    json!({"id": "auto", "label": "Auto"}), json!({"id": "top", "label": "Top"}),
                    json!({"id": "center", "label": "Center"}), json!({"id": "bottom", "label": "Bottom"}),
                ], "segmented", locked),
            ],
        }),
        json!({
            "id": "caption_colors",
            "title": "Colors",
            "controls": [
                color_control("caption_text_colour", "Text colour", style.overrides.text_color.as_deref(), true, locked),
                color_control("caption_spoken_colour", "Spoken word colour", Some(&style.highlight), false, locked),
                color_control("caption_background_colour", "Background colour", background.as_deref(), true, locked),
            ],
        }),
        json!({
            "id": "caption_apply",
            "title": "Apply",
            "controls": [
                action_control("caption_style_all", "Apply style to all captions", locked, false),
                toggle_control("caption_layer", "Behind subject", behind, locked),
                action_control("caption_reset", "Reset caption styling", locked, true),
            ],
        }),
    ]
}

fn template_params_control(project: &Project, item: &Item, locked: bool) -> Option<Value> {
    let (_, source) = motion_inspector::composition(project, item)?;
    let (template, data) = motion_inspector::templates::restore(source)?;
    let fields: Vec<Value> = template.fields().iter().map(|(key, schema)| {
        let (text, multiline, summary) = motion_inspector::field_text(schema, &data["params"][key]);
        json!({
            "key": key,
            "description": schema["description"].as_str().unwrap_or(""),
            "text": text,
            // As text: a phone that reads 6.0 sends back 6, which is another value here.
            "base": data["params"][key].to_string(),
            "multiline": multiline,
            "summary": summary,
            "options": if schema["type"] == "boolean" { json!(["true", "false"]) } else { schema["enum"].clone() },
        })
    }).collect();
    Some(json!({
        "id": "template_params",
        "kind": "template_params",
        "label": format!("Template · {}", template.id()),
        "template_id": template.id(),
        "fields": fields,
        "disabled": locked,
    }))
}

fn source_sections(project: &Project, item: &Item, locked: bool) -> Vec<Value> {
    match &item.content {
        Content::Shader(shader) => shader_source_sections(item, shader, locked),
        Content::Code { media, .. } => graphic_source_sections(project, item, media, locked),
        _ => Vec::new(),
    }
}

fn shader_source_sections(item: &Item, shader: &ShaderItem, locked: bool) -> Vec<Value> {
    let (_, controls_map) = shader.source_and_controls();
    let region = match shader.region {
        ShaderRegion::All => "all", ShaderRegion::Subject => "subject", ShaderRegion::Background => "background",
    };
    let mut settings = vec![
        choice_control("shader_region", "Region", region, vec![
            json!({"id": "all", "label": "All"}),
            json!({"id": "subject", "label": "Subject"}),
            json!({"id": "background", "label": "Background"}),
        ], "segmented", locked),
    ];
    for (key, label, field) in [
        ("amount", "Blend", shader_ui::ShaderField::setting("amount", "Blend", shader.amount, 1., 0.01, ShaderFormat::Percent)),
        ("fade_in", "Fade in", shader_ui::ShaderField::fade("fade_in", "Fade in", shader.fade_in, item)),
        ("fade_out", "Fade out", shader_ui::ShaderField::fade("fade_out", "Fade out", shader.fade_out, item)),
    ] {
        settings.push(shader_number(&format!("shader_setting:{key}"), label, &field, locked));
    }
    let defaults = shader_ui::changed_defaults(item, shader);
    if !defaults.is_empty() && !locked {
        settings.push(action_control("shader_reset", "Reset parameters", false, false));
    }
    let mut params = Vec::new();
    for (name, values) in &shader.params {
        let meta = controls_map.get(name);
        let fields: Vec<_> = values.iter().enumerate()
            .map(|(i, v)| shader_ui::ShaderField::param(shader, name, i, *v, meta)).collect();
        if let [r, g, b, ..] = fields.as_slice() && r.format == ShaderFormat::Color {
            let ch = |f: &shader_ui::ShaderField| (f.value.clamp(0., 1.) * 255.).round() as u8;
            let mut hex = format!("#{:02X}{:02X}{:02X}", ch(r), ch(g), ch(b));
            if let Some(alpha) = fields.get(3) { hex += &format!("{:02X}", ch(alpha)); }
            let mut control = color_control(&format!("shader_color:{name}"), &r.label, Some(&hex), false, locked);
            control["draft"] = json!(!locked);
            params.push(control);
            continue;
        }
        if let [x, y] = fields.as_slice() && x.format == ShaderFormat::Point {
            params.push(json!({
                "id": format!("shader_point:{name}"),
                "kind": "shader_point",
                "label": x.label,
                "x": x.value, "y": y.value,
                "min_x": x.min, "max_x": x.max,
                "min_y": y.min, "max_y": y.max,
                "disabled": locked,
                "draft": !locked,
            }));
            params.push(shader_number(&format!("shader_param:{name}:0"), &format!("{} X", x.label), x, locked));
            params.push(shader_number(&format!("shader_param:{name}:1"), &format!("{} Y", y.label), y, locked));
            continue;
        }
        for (i, field) in fields.into_iter().enumerate() {
            if field.toggle {
                params.push(toggle_control(&format!("shader_param:{name}:{i}"), &field.label, field.value >= 0.5, locked));
            } else {
                let label = if values.len() > 1 { format!("{} · {}", field.label, i + 1) } else { field.label.clone() };
                params.push(shader_number(&format!("shader_param:{name}:{i}"), &label, &field, locked));
            }
        }
    }
    let mut sections = vec![
        json!({"id": "shader_settings", "title": "Shader", "controls": settings}),
    ];
    if !params.is_empty() {
        sections.push(json!({"id": "shader_params", "title": "Parameters", "controls": params}));
    }
    sections.push(json!({
        "id": "shader_presets",
        "title": "Presets",
        "controls": [json!({
            "id": "shader_preset",
            "kind": "choice",
            "label": "Preset",
            "value": "",
            "style": "menu",
            "options": plastic_core::shader_presets::catalog().iter().map(|p| {
                json!({"id": p.id, "label": format!("{} — {}", p.group, p.name)})
            }).collect::<Vec<_>>(),
            "disabled": locked,
        }), json!({"id": "shader_reference", "kind": "reference_presets", "label": "More presets from this Mac…", "disabled": locked})],
    }));
    sections.push(json!({
        "id": "shader_code",
        "title": "Source",
        "controls": [json!({
            "id": "shader_source",
            "kind": "shader_source",
            "label": "Effect code",
            "value": shader.source,
            "disabled": locked,
        })],
    }));
    sections
}

fn graphic_source_sections(project: &Project, item: &Item, media_id: &str, locked: bool) -> Vec<Value> {
    let mut sections = Vec::new();
    if let Some(params) = template_params_control(project, item, locked) {
        sections.push(json!({"id": "graphic_template", "title": "Template", "controls": [params]}));
    }
    let Some(MediaKind::Code { source, assets, .. }) = project.media.get(media_id).map(|m| &m.kind) else {
        return sections;
    };
    let shared = project.tracks.iter().flat_map(|t| &t.items)
        .filter(|i| matches!(&i.content, Content::Code { media, .. } if media == media_id)).count() > 1;
    sections.push(json!({
        "id": "graphic_source",
        "title": "Source",
        "controls": [json!({
            "id": "graphic_source",
            "kind": "graphic_source",
            "label": "Graphic source (TSX)",
            "value": source,
            "media_id": media_id,
            "shared": shared,
            "disabled": locked,
        })],
    }));
    let bound: Vec<Value> = assets.iter().map(|(name, asset)| {
        json!({
            "name": name,
            "media": asset.media(),
            "media_name": project.media.get(asset.media()).map_or(asset.media(), |m| m.name.as_str()),
            "offset": asset.offset(),
            "looping": asset.looping(),
            "matte": asset.matte(),
        })
    }).collect();
    let library_media: Vec<Value> = project.media.iter()
        .filter_map(|(id, m)| match m.kind {
            MediaKind::Video { .. } => Some(json!({"id": id, "name": m.name, "kind": "video"})),
            MediaKind::Image { .. } => Some(json!({"id": id, "name": m.name, "kind": "image"})),
            _ => None,
        }).collect();
    sections.push(json!({
        "id": "graphic_assets",
        "title": "Assets",
        "controls": [json!({
            "id": "graphic_assets",
            "kind": "graphic_assets",
            "label": "Bound media",
            "assets": bound,
            "library_media": library_media,
            "disabled": locked,
        })],
    }));
    sections
}

// MARK: Non-edit actions

fn grade_copy(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let (_, primary) = items_param(params);
    let primary_id = primary.context("Select a clip to copy its grade.")?;
    let (_, item) = find_item(&project, &primary_id).context("That clip is no longer in the project.")?;
    anyhow::ensure!(!matches!(item.content, Content::Adjustment { .. }), "Adjustment grades cannot be copied.");
    let look = panels::color_look(item).context("This clip cannot be graded.")?;
    let grade = GradeClipboard::from_look(&look);
    anyhow::ensure!(grade != GradeClipboard::default(), "This clip has no grading to copy.");
    *lock(&GRADE) = Some((session.dir.clone(), grade));
    Ok(json!({"ok": true}))
}

fn keyframes_copy(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let (_, primary) = items_param(params);
    let primary_id = primary.context("Select a clip first.")?;
    let prop_name = control::text(params, "property")?;
    let property: KeyProp = serde_json::from_value(json!(prop_name)).context("Unknown animated property.")?;
    let (_, item) = find_item(&project, &primary_id).context("That clip is no longer in the project.")?;
    let copied = workflow::copy_keyframes(item, property).context("This property has no keyframes to copy.")?;
    let count = copied.keyframes.len();
    *lock(&KEYFRAMES) = Some(copied);
    Ok(json!({"ok": true, "property": prop_name, "count": count}))
}

fn stabilize_analyse(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let (_, primary) = items_param(params);
    let primary_id = primary.context("Select a video clip first.")?;
    let (_, item) = find_item(&project, &primary_id).context("That clip is no longer in the project.")?;
    let source = stabilize::source_of(&project, &session.dir, item)
        .filter(|p| p.is_file()).context("This clip's source file is missing.")?;
    let model = stabilize::settings_of(item).map(|settings| settings.model).unwrap_or_default();
    let refresh = params["refresh"].as_bool()
        .unwrap_or_else(|| plastic_media::stabilize::status(&session.dir, &source) == plastic_media::stabilize::Status::Current);
    start_stabilize_job(remote, &session, source, model, refresh)
}

/// Sources under analysis. Two analyses of one file would write the same path.
static ANALYSING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

struct Analysing(PathBuf);

impl Drop for Analysing {
    fn drop(&mut self) { lock(&ANALYSING).remove(&self.0); }
}

fn start_stabilize_job(
    remote: &Arc<Remote>, session: &session::Session, source: PathBuf,
    model: plastic_core::stabilize::StabilizeModel, refresh: bool,
) -> Result<Value> {
    let dir = session.dir.clone();
    anyhow::ensure!(lock(&ANALYSING).insert(source.clone()), "Your Mac already analyses this clip.");
    let busy = Analysing(source.clone());
    jobs::start(remote, "stabilize", "Analysing camera motion", Some(session), move |handle| {
        let _busy = busy;
        let mut last_pct = -1i32;
        player::analyse(&dir, &source, model, refresh, &handle.cancel, |done, total| {
            let pct = if total == 0 { 0 } else { (done * 100 / total) as i32 };
            if pct != last_pct {
                last_pct = pct;
                let frac = if total == 0 { None } else { Some((done as f64 / total as f64).clamp(0., 1.)) };
                handle.progress(frac, &format!("Tracking {done}/{total} frames"));
            }
        })?;
        Ok(json!({"analysed": true}))
    })
}

fn import_lut(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (_, primary) = items_param(params);
    let primary_id = primary.context("Select a clip first.")?;
    let file = params["mac_file"].as_str().map(|id| media::mac_lut(remote, id)).transpose()?;
    let upload = if file.is_some() { "" } else { control::text(params, "upload")? };
    let answer = session.change(remote, control::text(params, "op")?, "Import LUT", |project| {
        // Read here, so a repeated request still gets its first answer after the file is gone.
        let text = file.clone().or_else(|| lock(&LUTS).iter().find(|(id, _)| id == upload).map(|(_, text)| text.clone()))
            .context("Your Mac no longer has this LUT file. Import it again.")?;
        let lut = plastic_core::color::parse_cube(&text).context("Could not read this .cube LUT.")?;
        anyhow::ensure!(!track_locked(project, &primary_id), "This track is locked. Unlock it first.");
        let (_, item) = find_item(project, &primary_id).context("That clip is no longer in the project.")?;
        anyhow::ensure!(panels::color_look(item).is_some(), "This clip cannot use a LUT.");
        let state = prepare_project_edit(project, &panels::replace_item_lut(item, Some(lut)))?;
        Ok((state.project, state.selected))
    })?;
    lock(&LUTS).retain(|(id, _)| id != upload);
    Ok(answer)
}

/// Takes one piece of a `.cube` file. A whole file can be larger than one request may be.
fn lut_part(params: &Value) -> Result<Value> {
    let (id, part) = (control::text(params, "upload")?, control::text(params, "text")?);
    anyhow::ensure!(id.len() <= 64, "The LUT file needs an ID.");
    let mut files = lock(&LUTS);
    if params["first"] == true {
        files.retain(|(known, _)| known != id);
        // One for each phone that may import at the same time. An import that never finished goes first.
        if files.len() >= 4 { files.remove(0); }
        files.push((id.into(), String::new()));
    }
    let (_, text) = files.iter_mut().find(|(known, _)| known == id).context("Import the LUT file again.")?;
    anyhow::ensure!(text.len() as u64 == params["at"].as_u64().unwrap_or(0), "Import the LUT file again.");
    anyhow::ensure!(text.len() + part.len() <= MAX_LUT, "The .cube file is over 16 MB.");
    text.push_str(part);
    Ok(json!({}))
}

/// Reads a colour in any form that the window's picker takes: hex, `rgb()`, `rgba()` or `hsl()`.
fn parse_colour(text: &str, alpha: u8) -> Option<u6d_picker::Color> {
    u6d_picker::Format::ALL.into_iter().find_map(|format| format.parse(text, alpha))
}

fn colour_forms(params: &Value) -> Result<Value> {
    // RGB and HSL say nothing about opacity. The colour keeps what it had.
    let alpha = params["alpha"].as_u64().and_then(|alpha| u8::try_from(alpha).ok()).unwrap_or(255);
    let colour = parse_colour(params["text"].as_str().unwrap_or(""), alpha)
        .context(BAD_COLOUR)?;
    Ok(json!({"hex": colour.hex(), "forms": u6d_picker::Format::ALL.into_iter()
        .map(|format| json!({"label": format.label(), "text": colour.format(format)})).collect::<Vec<_>>()}))
}

const MAX_CURVE_POINTS: usize = 64;

fn read_points(value: &Value) -> Result<Vec<[f32; 2]>> {
    let arr = value.as_array().context("Points must be a list.")?;
    anyhow::ensure!(arr.len() <= MAX_CURVE_POINTS, "Too many curve points.");
    let mut points = arr.iter()
        .map(|point| Ok([(as_num(&point[0], "X")? as f32).clamp(0., 1.), (as_num(&point[1], "Y")? as f32).clamp(-1., 1.)]))
        .collect::<Result<Vec<_>>>()?;
    points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    Ok(points)
}

fn curve_samples(params: &Value) -> Result<Value> {
    let channel = find_channel(control::text(params, "channel")?)?;
    Ok(json!({"samples": samples(channel, &read_points(&params["points"])?)}))
}

/// What the picture beside a cut shows, so the phone asks for it once. None when the clip has no picture file.
fn still_key(item: &Item, outgoing: bool, fps: u32) -> Option<String> {
    match &item.content {
        Content::Image { media, .. } => Some(media.clone()),
        _ => crate::u1_inspector_preview::source_endpoint(item, outgoing, fps).map(|(media, at)| format!("{media}@{}", at.0)),
    }
}

/// The last picture before a cut (`out`) or the first one after it (`in`), without effects.
async fn cut_still(
    State(remote): State<Arc<Remote>>, axum::extract::Path((id, item, edge, side)): axum::extract::Path<(String, String, String, String)>,
) -> Response {
    use axum::{http::{StatusCode, header}, response::IntoResponse};
    const SIZE: (u32, u32) = (256, 144);
    let picture = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let session = remote.session(&id)?;
        let (project, _) = session.project();
        let (_, item) = find_item(&project, &item).context("That clip is no longer in the project.")?;
        let cut = panels::cut_for(&project, item, edge == "in").context("There is no cut here.")?;
        let outgoing = side == "out";
        let clip = if outgoing { cut.outgoing } else { cut.incoming };
        let file = |media: &str| project.media_path(&session.dir, media).context("The source file is missing.");
        let image = if let Content::Image { media, .. } = &clip.content {
            image::open(file(media)?)?.thumbnail(SIZE.0, SIZE.1).into_rgb8()
        } else {
            let (media, at) = crate::u1_inspector_preview::source_endpoint(clip, outgoing, project.canvas.fps).context("This clip has no source picture.")?;
            let rgba = browser::source_still(&file(media)?, at, SIZE)?;
            image::DynamicImage::from(image::RgbaImage::from_raw(SIZE.0, SIZE.1, rgba).context("Read the picture.")?).into_rgb8()
        };
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80).encode_image(&image)?;
        Ok(jpeg)
    }).await;
    match picture {
        Ok(Ok(jpeg)) => ([(header::CONTENT_TYPE, "image/jpeg")], jpeg).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// An empty graphic to write in, five seconds from the playhead on.
fn graphic_new(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    use plastic_core::model::{Look, Media, TrackKind};
    let session = remote.session(control::text(params, "project")?)?;
    session.change(remote, control::text(params, "op")?, "Add graphic", |project| {
        let start = playhead_time(project, params);
        let end = start + Time::from_millis(5000);
        let mut next = project.clone();
        let free = |id: &str| !project.tracks.iter().any(|track| track.id == id);
        let track = match project.tracks.iter().find(|track| track.id.starts_with("graphics") && track.kind == TrackKind::Video && !track.locked
            && track.items.iter().all(|item| item.end <= start || end <= item.start)) {
            Some(track) => track.id.clone(),
            None => {
                let id = (1..).map(|n| if n == 1 { "graphics".to_owned() } else { format!("graphics-{n}") }).find(|id| free(id)).expect("a free ID");
                ops::apply(&mut next, &Op::AddTrack { id: id.clone(), name: "Graphics".into(), kind: TrackKind::Video, index: 0 })?;
                id
            }
        };
        let media = (1..).map(|n| format!("gfx-graphic-{n}")).find(|id| !project.media.contains_key(id)).expect("a free ID");
        ops::add_media(&mut next, &media, Media { name: "Graphic".into(), path: PathBuf::new(), kind: MediaKind::Code {
            source: NEW_GRAPHIC.into(), width: project.canvas.width, height: project.canvas.height, assets: Default::default(),
        } })?;
        let item = Item { id: String::new(), name: "Graphic".into(), start, end, hidden: false, z_index: 0., unsupported: Default::default(),
            content: Content::Code { media, src_in: Time::ZERO, look: Look::default() } };
        let placed = ops::apply(&mut next, &Op::Insert { track, item: Box::new(item) })?;
        Ok((next, placed))
    })
}

const NEW_GRAPHIC: &str = r#"export default function Graphic({ time, width, height }) {
  const opacity = Math.min(1, time / 0.4);
  return (
    <div style={{ width, height, opacity, display: "flex", alignItems: "center", justifyContent: "center", color: "white", fontSize: height / 9 }}>
      New graphic
    </div>
  );
}
"#;

// MARK: Editing

fn edit(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let op_id = control::text(params, "op")?;
    let control_id = control::text(params, "control")?;
    let value = params["value"].clone();
    let (selection, primary) = items_param(params);
    let primary_id = primary.context("Select a clip first.")?;

    let frame = params["frame"].as_u64().unwrap_or(0);
    if control_id == "shader_reference" {
        // This runs the other editor's program, so it happens before the project is held for the edit.
        let id = value.as_str().context("Choose a shader preset.")?;
        anyhow::ensure!(shader_ui::reference_presets()?.iter().any(|(_, known, _)| known == id), "Unknown shader preset.");
        let preset = shader_ui::reference_preset(id)?;
        return session.change(remote, op_id, "Shader preset", |project| {
            let (track, item) = find_item(project, &primary_id).context("That clip is no longer in the project.")?;
            anyhow::ensure!(matches!(item.content, Content::Shader(_)), "Select a shader clip.");
            anyhow::ensure!(!project.tracks[track].locked, "This track is locked. Unlock it first.");
            let op = shader_ui::preset_edit(item, &project.tracks[track].id, preset.clone());
            prepare_project_edit(project, &op).map(|state| (state.project, state.selected))
        });
    }
    // Project History shows this. The phone sends the words on the control.
    let label = params["name"].as_str().map(|name| name.chars().filter(|c| !c.is_control()).take(60).collect::<String>())
        .filter(|name| !name.trim().is_empty()).unwrap_or_else(|| control_id.to_owned());
    let (needs_stabilize_job, answer) = (control_id == "stabilize_toggle" && value.as_bool() == Some(true), session.change(remote, op_id, &label, |project| {
        let at = Time::of_frame(frame, project.canvas.fps);
        let next = apply_control(project, &session.dir, &selection, &primary_id, at, control_id, &value)?;
        Ok(next)
    })?);
    if needs_stabilize_job {
        let (project, _) = session.project();
        if let Some((_, item)) = find_item(&project, &primary_id)
            && let Some(source) = stabilize::source_of(&project, &session.dir, item)
            && source.is_file()
            && plastic_media::stabilize::status(&session.dir, &source) != plastic_media::stabilize::Status::Current
            && let Ok(started) = start_stabilize_job(remote, &session, source, Default::default(), false)
        {
            let mut merged = answer;
            merged["job"] = started["job"].clone();
            return Ok(merged);
        }
    }
    Ok(answer)
}

/// What a control changes. Graphics keep their source in the media list, which no op can change.
enum Edit { Op(Op), Project(Project) }

/// `value` on the thousandth that the window's number fields keep.
fn thousandth(value: f64) -> f64 { (value * 1000.).round() / 1000. }

fn apply_control(
    project: &Project, dir: &std::path::Path, selection: &BTreeSet<String>, primary: &str,
    at: Time, control: &str, value: &Value,
) -> Result<session::Next> {
    match control_edit(project, dir, selection, primary, at, control, value)? {
        Edit::Op(op) => prepare_project_edit(project, &op).map(|state| (state.project, state.selected)),
        Edit::Project(next) => Ok((next, Some(primary.into()))),
    }
}

fn edit_property(project: &Project, selection: &BTreeSet<String>, primary: &str, path: &[&str], set: Value, at: Time) -> Result<Edit> {
    if let Some((_, item)) = find_item(project, primary)
        && keyed_edit::animated_at(item, path).is_some() && !(item.start <= at && at < item.end)
    {
        anyhow::bail!("{}", keyed_edit::OUTSIDE);
    }
    let op = keyed_edit::fx_op(project, selection, primary, path, &set, at)
        .unwrap_or_else(|| keyed_edit::keyed_op(project, inspector_control::base_property_edit(project, selection, primary, path, set), at));
    Ok(Edit::Op(op))
}

fn as_num(value: &Value, label: &str) -> Result<f64> {
    value.as_f64().filter(|n| n.is_finite()).with_context(|| format!("{label} needs a number."))
}

fn parse_easing(value: &Value) -> Result<Easing> {
    let s = value.as_str().context("Choose an easing curve.")?;
    s.parse::<Easing>().map_err(|e| anyhow::anyhow!(e))
}

fn control_edit(
    project: &Project, dir: &std::path::Path, selection: &BTreeSet<String>, primary: &str,
    at: Time, control: &str, value: &Value,
) -> Result<Edit> {
    let (_, raw_item) = find_item(project, primary).context("That clip is no longer in the project.")?;
    let locked = track_locked(project, primary);

    // Controls that work across multi-selection or don't require unlocked primary
    if control == "grade_paste" {
        let copied = lock(&GRADE).clone().context("Copy a grade first.")?;
        let mut grade = copied.1;
        if copied.0 != dir && grade.color.lut.as_ref().is_some_and(|l| matches!(l.source, plastic_core::color::LutSource::Cube { .. })) {
            grade.color.lut = None;
        }
        return Ok(Edit::Op(panels::grade_edit(project, selection, primary, &grade)));
    }
    if control == "grade_reset" {
        return Ok(Edit::Op(panels::grade_edit(project, selection, primary, &GradeClipboard::default())));
    }
    if control == "clip_visibility" {
        let hidden = value.as_bool().context("Visibility needs true or false.")?;
        let ids: Vec<String> = if selection.len() > 1 && selection.contains(primary) { selection.iter().cloned().collect() } else { vec![primary.to_owned()] };
        let ops: Vec<Op> = ids.into_iter().filter(|id| !track_locked(project, id))
            .map(|id| Op::Patch { item: id, set: json!({"hidden": hidden}) }).collect();
        anyhow::ensure!(!ops.is_empty(), "This track is locked. Unlock it first.");
        return Ok(Edit::Op(Op::Batch { ops }));
    }

    // Standard numeric fields from fields_of
    let batch_titles = selection.len() > 1
        && project.tracks.iter().flat_map(|t| &t.items)
            .filter(|i| selection.contains(&i.id))
            .all(|i| matches!(i.content, Content::Text { .. }));
    if let Some(f) = fields_of(raw_item).into_iter().find(|f| field_id_and_slider(f.label).0 == control) {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let f = f.for_title_selection(batch_titles);
        let n = f.quantize(as_num(value, f.label)?);
        return edit_property(project, selection, primary, f.path, f.patch(n), at);
    }

    // Colour sliders
    if let Some(rest) = control.strip_prefix("colour_") && let Ok(idx) = rest.parse::<usize>() && idx < 7 {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let look = panels::color_look(raw_item).context("This clip cannot be graded.")?;
        let f = panels::colour_fields(raw_item, &look)[idx];
        let n = f.quantize(as_num(value, f.label)?);
        return edit_property(project, selection, primary, f.path, f.patch(n), at);
    }

    // Shader controls
    if let Some(key) = control.strip_prefix("shader_setting:") {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let Content::Shader(shader) = &raw_item.content else { anyhow::bail!("Select a shader clip.") };
        let field = match key {
            "amount" => shader_ui::ShaderField::setting("amount", "Blend", shader.amount, 1., 0.01, ShaderFormat::Percent),
            "fade_in" => shader_ui::ShaderField::fade("fade_in", "Fade in", shader.fade_in, raw_item),
            "fade_out" => shader_ui::ShaderField::fade("fade_out", "Fade out", shader.fade_out, raw_item),
            _ => anyhow::bail!("Unknown shader setting."),
        };
        let v = field.quantize(as_num(value, &field.label)?);
        let set = field.set(shader, v).context("Could not update shader.")?;
        return Ok(Edit::Op(Op::Patch { item: primary.into(), set }));
    }
    if let Some(rest) = control.strip_prefix("shader_param:") {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let Content::Shader(shader) = &raw_item.content else { anyhow::bail!("Select a shader clip.") };
        let (name, idx_str) = rest.rsplit_once(':').context("Bad shader parameter.")?;
        let idx: usize = idx_str.parse().context("Bad shader parameter index.")?;
        let raw_val = *shader.params.get(name).and_then(|v| v.get(idx)).context("Unknown shader parameter.")?;
        let (_, controls) = shader.source_and_controls();
        let field = shader_ui::ShaderField::param(shader, name, idx, raw_val, controls.get(name));
        let v = if field.toggle {
            if value.as_bool().unwrap_or_else(|| value.as_f64().is_some_and(|n| n >= 0.5)) { 1. } else { 0. }
        } else {
            field.quantize(as_num(value, &field.label)?)
        };
        let set = field.set(shader, v).context("Could not update shader parameter.")?;
        return Ok(Edit::Op(Op::Patch { item: primary.into(), set: shader_ui::keeping_defaults(raw_item, set) }));
    }
    if let Some(name) = control.strip_prefix("shader_color:") {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let Content::Shader(shader) = &raw_item.content else { anyhow::bail!("Select a shader clip.") };
        let mut vals = shader.params.get(name).context("Unknown shader colour.")?.clone();
        let colour = parse_colour(value.as_str().unwrap_or(""), 255).context(BAD_COLOUR)?;
        for (value, channel) in vals.iter_mut().zip(colour.0) { *value = f32::from(channel) / 255.; }
        return Ok(Edit::Op(Op::Patch { item: primary.into(), set: shader_ui::keeping_defaults(raw_item, json!({"params": {name: vals}})) }));
    }
    if let Some(name) = control.strip_prefix("shader_point:") {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let Content::Shader(shader) = &raw_item.content else { anyhow::bail!("Select a shader clip.") };
        let x_in = as_num(&value["x"], "X")?;
        let y_in = as_num(&value["y"], "Y")?;
        let cur = shader.params.get(name).context("Unknown shader point.")?;
        anyhow::ensure!(cur.len() >= 2, "Not a point parameter.");
        let (_, controls) = shader.source_and_controls();
        let fx = shader_ui::ShaderField::param(shader, name, 0, cur[0], controls.get(name));
        let fy = shader_ui::ShaderField::param(shader, name, 1, cur[1], controls.get(name));
        let mut vals = cur.clone();
        vals[0] = fx.quantize(x_in) as f32;
        vals[1] = fy.quantize(y_in) as f32;
        return Ok(Edit::Op(Op::Patch { item: primary.into(), set: shader_ui::keeping_defaults(raw_item, json!({"params": {name: vals}})) }));
    }

    // The numbers of a transition or a title animation change one field of it.
    for (suffix, field) in [("_length", "duration"), ("_duration", "duration"), ("_delay", "delay")] {
        if let Some(owner) = control.strip_suffix(suffix) && (owner.starts_with("transition_") || owner.starts_with("title_animation_")) {
            return control_edit(project, dir, selection, primary, at, owner, &json!({field: as_num(value, field)?}));
        }
    }
    if let Some(key) = control.strip_prefix("wheel") && let Some((action, key)) = key.split_once(':') {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let look = panels::color_look(raw_item).context("This clip cannot be graded.")?;
        let wheel = Wheel::ALL.into_iter().find(|wheel| wheel.field().0 == key).context("Unknown colour wheel.")?;
        let mut grade = u6d_color::grade(raw_item, &look);
        let balance = wheel.balance(&mut grade);
        match action {
            "" => {
                let x = as_num(&value["x"], "X")? as f32;
                let y = as_num(&value["y"], "Y")? as f32;
                anyhow::ensure!(x.is_finite() && y.is_finite(), "Wheel coordinates must be finite.");
                u6d_color::set_puck(balance, x, y);
            }
            "_reset" => u6d_color::set_puck(balance, 0., 0.),
            "_luma" => balance.y = Some(thousandth(as_num(value, "Luma")?.clamp(-0.5, 0.5)) as f32),
            _ => anyhow::bail!("Unknown wheel control."),
        }
        return Ok(Edit::Op(u6d_color::grade_edit(raw_item, grade)));
    }
    if let Some(rest) = control.strip_prefix("speed_key") {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        return speed_key(project, raw_item, at, rest, value);
    }
    if control.starts_with("fx_pin_") {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let pin = panels::look_of(raw_item).and_then(|look| look.fx.corner_pin).context("Turn Corner pin on first.")?;
        let (_, f) = fx_inspector::corner_fields(&pin).into_iter().find(|(id, _)| *id == control).context("Unknown corner.")?;
        return edit_property(project, selection, primary, f.path, f.patch(f.quantize(as_num(value, f.label)?)), at);
    }

    // Add built-in effect layers
    if let Some(kind) = control.strip_prefix("effect_add_") {
        anyhow::ensure!(!locked, "This track is locked. Unlock it first.");
        let &(_, name) = shader_ui::BUILT_INS.iter().find(|(k, _)| *k == kind).context("Unknown effect.")?;
        let op = shader_ui::insert_effect(project, raw_item, kind, name).context("Could not add this effect.")?;
        return Ok(Edit::Op(op));
    }

    // EQ bands
    if let Some(rest) = control.strip_prefix("fx_eq_") && let Some((idx_s, leaf)) = rest.split_once('_') && let Ok(idx) = idx_s.parse::<usize>() {
        anyhow::ensure!(!locked && idx < 4, "This track is locked or the band does not exist.");
        let [kind_path, freq_path, gain_path, q_path] = fx_sound::BAND_PATHS[idx];
        return match leaf {
            "kind" => {
                let kind_id = value.as_str().context("Choose an EQ filter type.")?;
                anyhow::ensure!(fx_sound::KINDS.iter().any(|(_, id, _)| *id == kind_id), "Unknown EQ filter type.");
                edit_property(project, selection, primary, kind_path, nested(kind_path, json!(kind_id)), at)
            }
            "freq" => {
                let n = as_num(value, "Frequency")?.clamp(20., 20000.);
                edit_property(project, selection, primary, freq_path, nested(freq_path, json!(n)), at)
            }
            "gain" => {
                let n = as_num(value, "Band gain")?.clamp(-24., 24.);
                edit_property(project, selection, primary, gain_path, nested(gain_path, json!(n)), at)
            }
            "q" => {
                let n = as_num(value, "Q")?.clamp(0.1, 10.);
                edit_property(project, selection, primary, q_path, nested(q_path, json!(n)), at)
            }
            "remove" => {
                let op = fx_inspector::effect_map(project, selection, primary, Root::Sound, "eq", |c| fx_sound::eq_remove(c, idx));
                Ok(Edit::Op(op))
            }
            _ => anyhow::bail!("Unknown EQ control."),
        };
    }

    anyhow::ensure!(!locked, "This track is locked. Unlock it first.");

    match control {
        "transform_flip" => {
            let flip = value.as_bool().context("Flip needs true or false.")?;
            edit_property(project, selection, primary, &["look", "transform", "flip_x"], json!({"look": {"transform": {"flip_x": flip}}}), at)
        }
        "anchor" => {
            let idx = value.as_u64().context("Anchor needs an index from 0 to 8.")? as usize;
            anyhow::ensure!(idx < 9, "Anchor must be from 0 to 8.");
            let anchor = anchor_choice(idx);
            edit_property(project, selection, primary, &["look", "anchor"], json!({"look": {"anchor": anchor}}), at)
        }
        "clip_blend" => {
            let mode: BlendMode = serde_json::from_value(value.clone()).context("Unknown blend mode.")?;
            edit_property(project, selection, primary, &["look", "blend"], json!({"look": {"blend": mode}}), at)
        }
        "clip_reverse" => {
            let Content::Video { speed, .. } = &raw_item.content else { anyhow::bail!("Select a video clip.") };
            let rev = value.as_bool().context("Reverse needs true or false.")?;
            let next = plastic_core::model::Speed { reverse: rev, ..*speed };
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"speed": next}) }))
        }
        "fade_in_curve" | "fade_out_curve" => {
            let easing = parse_easing(value)?;
            let op = panels::audio_fade_edit(raw_item, control == "fade_in_curve", easing).unwrap_or_else(|| Op::Batch { ops: vec![] });
            Ok(Edit::Op(op))
        }

        // Title styling
        "title_font" => {
            let name = value.as_str().filter(|s| !s.trim().is_empty()).context("Choose a font.")?;
            edit_property(project, selection, primary, &["style", "font_family"], json!({"style": {"font_family": name}}), at)
        }
        "format_bold" | "format_italic" | "format_underline" | "format_strike" => {
            let (path, set, active) = panels::text_format(raw_item, control).context("Not a title.")?;
            // The phone says what it wants. Someone else may have switched it already.
            if value.as_bool() == Some(active) { return Ok(Edit::Op(Op::Batch { ops: vec![] })); }
            edit_property(project, selection, primary, path, set, at)
        }
        "title_align" => {
            let id = match value.as_str().unwrap_or("") {
                "left" => "format_left", "center" => "format_center", "right" => "format_right", "justify" => "format_justify",
                _ => anyhow::bail!("Unknown alignment."),
            };
            let (path, set, _) = panels::text_format(raw_item, id).context("Not a title.")?;
            edit_property(project, selection, primary, path, set, at)
        }
        "title_fill_colour" => style_color_edit(project, selection, primary, &["style", "color"], value, at),
        "title_background_colour" => style_color_edit(project, selection, primary, &["style", "background_color"], value, at),
        "outline_colour" => style_color_edit(project, selection, primary, &["style", "stroke_color"], value, at),
        "shadow_colour" => style_color_edit(project, selection, primary, &["style", "shadow_color"], value, at),
        "title_style_all" => {
            let ids: Vec<String> = selection.iter().cloned().collect();
            let op = panels::title_style_to_tracks(project, raw_item, &ids).context("Select titles to apply style.")?;
            Ok(Edit::Op(op))
        }
        "title_text" => {
            let Content::Text { text: current, .. } = &raw_item.content else { anyhow::bail!("Select a title.") };
            let text = changed_text(value, current)?;
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"text": text}) }))
        }

        // Caption styling
        "caption_text" => {
            let Content::Caption { text: current, .. } = &raw_item.content else { anyhow::bail!("Select a caption.") };
            let set = canvas::text_patch(raw_item, changed_text(value, current)?).context("The caption is too short for this many words.")?;
            Ok(Edit::Op(Op::Patch { item: primary.into(), set }))
        }
        "caption_text_colour" => style_color_edit(project, selection, primary, &["style", "overrides", "text_color"], value, at),
        "caption_spoken_colour" => style_color_edit(project, selection, primary, &["style", "highlight"], value, at),
        "caption_background_colour" => style_color_edit(project, selection, primary, &["style", "overrides", "background_color"], value, at),
        "caption_words_per_line" => {
            let Content::Caption { text, words, .. } = &raw_item.content else { anyhow::bail!("Select a caption.") };
            let count = (as_num(value, "Words per line")?.round() as i64).clamp(1, 20) as usize;
            let mut words = words.clone();
            if words.is_empty() {
                let dur = raw_item.end.0.checked_sub(raw_item.start.0).map(Time).context("Bad caption length.")?;
                words = panels::evenly_spaced_words(text, dur)?;
            }
            let segments: Vec<_> = words.chunks(count).map(|w| json!({
                "text": w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                "start": w[0].start, "end": w[w.len() - 1].end, "words": w,
            })).collect();
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"words": words, "style": {"segments": segments}}) }))
        }
        "caption_position" => {
            let pos = match value.as_str().unwrap_or("auto") {
                "auto" => None,
                "top" => Some(CaptionPosition::Top),
                "center" => Some(CaptionPosition::Center),
                "bottom" => Some(CaptionPosition::Bottom),
                _ => anyhow::bail!("Unknown caption position."),
            };
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"style": {"position": pos}}) }))
        }
        "caption_reset" => {
            let op = panels::caption_reset_with_composition(project, raw_item).context("Could not reset this caption.")?;
            Ok(Edit::Op(op))
        }
        "caption_layer" => {
            let behind = value.as_bool().context("Layer needs true or false.")?;
            let (track, _) = find_item(project, primary).context("That caption is no longer in the project.")?;
            anyhow::ensure!(!behind || crate::caption_layer::underlays(project, track, raw_item).next().is_some(), "No video under this caption.");
            let ops = crate::caption_layer::composition_edits(project, &[primary.to_owned()], behind);
            Ok(Edit::Op(Op::Batch { ops }))
        }
        "caption_style_all" => {
            let Content::Caption { style, .. } = &raw_item.content else { anyhow::bail!("Select a caption.") };
            use plastic_render::caption::effective_style_at_raster;
            let (w, h) = crate::u6d_aspect::raster(&project.canvas);
            let ch = project.canvas.height;
            let source = effective_style_at_raster(style, w, h, ch);
            let behind = raw_item.behind_subject();
            let targets: Vec<String> = project.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.items)
                .filter(|i| {
                    let Content::Caption { style: target, .. } = &i.content else { return false };
                    i.id != primary && (behind != i.behind_subject() || source != effective_style_at_raster(target, w, h, ch))
                }).map(|i| i.id.clone()).collect();
            let mut overrides = style.overrides.clone();
            overrides.source_segment_ids = None;
            overrides.crop = None;
            overrides.blend = None;
            let set = json!({"style": {
                "preset": style.preset, "position": style.position, "transform": style.transform,
                "opacity": style.opacity, "highlight": style.highlight, "overrides": overrides,
            }});
            let mut ops = crate::caption_layer::composition_edits(project, &targets, behind);
            ops.extend(targets.into_iter().map(|id| Op::Patch { item: id, set: set.clone() }));
            Ok(Edit::Op(Op::Batch { ops }))
        }

        // Stabilize
        "stabilize_toggle" => {
            let on = value.as_bool().context("Stabilize needs true or false.")?;
            Ok(Edit::Op(stabilize::toggle_edit(project, selection, primary, on)))
        }
        "stabilize_mode" => {
            let mode = match value.as_str().unwrap_or("") { "lock" => "lock", "smooth" => "smooth", _ => anyhow::bail!("Unknown stabilize mode.") };
            edit_property(project, selection, primary, &["look", "stabilize", "mode"], json!({"look": {"stabilize": {"mode": mode}}}), at)
        }
        "stabilize_zoom_mode" => {
            let z = match value.as_str().unwrap_or("") { "auto" => "auto", "manual" => "manual", _ => anyhow::bail!("Unknown zoom mode.") };
            edit_property(project, selection, primary, &["look", "stabilize", "zoom"], json!({"look": {"stabilize": {"zoom": z}}}), at)
        }
        "stabilize_model" => {
            let m = match value.as_str().unwrap_or("") { "similarity" => "similarity", "perspective" => "perspective", _ => anyhow::bail!("Unknown stabilize model.") };
            edit_property(project, selection, primary, &["look", "stabilize", "model"], json!({"look": {"stabilize": {"model": m}}}), at)
        }
        "stabilize_strength" => {
            let v = stabilize::STRENGTH.quantize(as_num(value, "Strength")?);
            edit_property(project, selection, primary, stabilize::STRENGTH.path, stabilize::STRENGTH.patch(v), at)
        }
        "stabilize_max_zoom" => {
            let v = stabilize::MAX_ZOOM.quantize(as_num(value, "Max zoom")?);
            edit_property(project, selection, primary, stabilize::MAX_ZOOM.path, stabilize::MAX_ZOOM.patch(v), at)
        }
        "stabilize_rolling_shutter" => {
            let v = stabilize::ROLLING.quantize(as_num(value, "Rolling shutter")?);
            edit_property(project, selection, primary, stabilize::ROLLING.path, stabilize::ROLLING.patch(v), at)
        }
        "stabilize_apply_all" => {
            let (op, _) = stabilize::apply_all_edit(project, dir, raw_item).context("Turn stabilization on first.")?;
            Ok(Edit::Op(op))
        }

        // Pro FX
        "fx_key_mode" => {
            let next = match value.as_str().unwrap_or("off") {
                "off" => Value::Null,
                "chroma" => fx_inspector::default_effect(project, "keyer"),
                "luma" => json!(Key::Luma { low: 0., high: 0.25, softness: 0.05, invert: false }),
                _ => anyhow::bail!("Unknown keyer."),
            };
            let op = fx_inspector::effect_map(project, selection, primary, Root::Look, "keyer",
                |c| fx_inspector::toggle(c, (!next.is_null()).then_some(&next)));
            Ok(Edit::Op(op))
        }
        "fx_key_color" => style_color_edit(project, selection, primary, &["look", "fx", "keyer", "color"], value, at),
        "fx_key_tolerance" => fx_num(project, selection, primary, &["look", "fx", "keyer", "tolerance"], 0., 1., value, at),
        "fx_key_softness" => fx_num(project, selection, primary, &["look", "fx", "keyer", "softness"], 0., 1., value, at),
        "fx_key_spill" => fx_num(project, selection, primary, &["look", "fx", "keyer", "spill"], 0., 1., value, at),
        "fx_key_low" => fx_num(project, selection, primary, &["look", "fx", "keyer", "low"], 0., 1., value, at),
        "fx_key_high" => fx_num(project, selection, primary, &["look", "fx", "keyer", "high"], 0., 1., value, at),
        "fx_key_invert" => fx_flag(project, selection, primary, &["look", "fx", "keyer", "invert"], value, at),
        "fx_mask_mode" => {
            let op = match value.as_str().unwrap_or("off") {
                "off" => fx_inspector::effect_map(project, selection, primary, Root::Look, "mask", |c| fx_inspector::toggle(c, None)),
                kind @ ("rect" | "ellipse") => fx_inspector::effect_map(project, selection, primary, Root::Look, "mask", |c| fx_inspector::mask_shape(c, kind)),
                _ => anyhow::bail!("Unknown mask shape."),
            };
            Ok(Edit::Op(op))
        }
        "fx_mask_x" => fx_num(project, selection, primary, &["look", "fx", "mask", "shape", "x"], -1., 2., value, at),
        "fx_mask_y" => fx_num(project, selection, primary, &["look", "fx", "mask", "shape", "y"], -1., 2., value, at),
        "fx_mask_w" => fx_num(project, selection, primary, &["look", "fx", "mask", "shape", "w"], 0.01, 2., value, at),
        "fx_mask_h" => fx_num(project, selection, primary, &["look", "fx", "mask", "shape", "h"], 0.01, 2., value, at),
        "fx_mask_roundness" => fx_num(project, selection, primary, &["look", "fx", "mask", "shape", "roundness"], 0., 1., value, at),
        "fx_mask_feather" => fx_num(project, selection, primary, &["look", "fx", "mask", "feather"], 0., 400., value, at),
        "fx_mask_expand" => fx_num(project, selection, primary, &["look", "fx", "mask", "expand"], -400., 400., value, at),
        "fx_mask_invert" => fx_flag(project, selection, primary, &["look", "fx", "mask", "invert"], value, at),
        "fx_denoise" => fx_toggle(project, selection, primary, Root::Look, "denoise", value),
        "fx_sharpen" => fx_toggle(project, selection, primary, Root::Look, "sharpen", value),
        "fx_directional_blur" => fx_toggle(project, selection, primary, Root::Look, "directionalBlur", value),
        "fx_deflicker" => fx_toggle(project, selection, primary, Root::Look, "deflicker", value),
        "fx_face_blur" => {
            // Without this analysis the renderer cannot draw the clip at all.
            anyhow::ensure!(value == false || subject::faces_ready(project, dir, selection, primary), "Your Mac has to find the faces first.");
            fx_toggle(project, selection, primary, Root::Look, "faceBlur", value)
        }
        "fx_mask_untrack" => Ok(Edit::Op(fx_inspector::effect_map(project, selection, primary, Root::Look, "mask", |mask| {
            let mut mask = mask.clone();
            mask.as_object_mut()?.remove("track")?;
            Some(mask)
        }))),
        "pin_remove" => Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"look": {"fx": {"pin": null}}}) })),
        "cutout_remove" => Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"look": {"matte": null}}) })),
        "cutout_invert" => {
            let on = value.as_bool().context("Toggle needs true or false.")?;
            anyhow::ensure!(panels::look_of(raw_item).is_some_and(|look| look.matte.is_some()), "This clip has no cutout.");
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"look": {"matte": {"invert": on}}}) }))
        }
        "fx_track_matte" => {
            let shape = value.as_str().unwrap_or_default();
            anyhow::ensure!(shape.is_empty() || matte_shapes(project, raw_item).any(|other| other.id == shape), "Choose another clip at the same time.");
            let next = if shape.is_empty() { Value::Null } else { json!(plastic_core::fx::TrackMatte { item: shape.into(), mode: Default::default(), invert: false }) };
            Ok(Edit::Op(fx_inspector::effect_map(project, &BTreeSet::new(), primary, Root::Look, "trackMatte", |_| Some(next.clone()))))
        }
        "fx_track_matte_mode" => {
            let mode: plastic_core::fx::MatteMode = serde_json::from_value(value.clone()).context("Choose Shape or Brightness.")?;
            edit_property(project, &BTreeSet::new(), primary, &["look", "fx", "trackMatte", "mode"], nested(&["look", "fx", "trackMatte", "mode"], json!(mode)), at)
        }
        "fx_track_matte_invert" => fx_flag(project, &BTreeSet::new(), primary, &["look", "fx", "trackMatte", "invert"], value, at),

        // Layout windows
        "layout_preset" => {
            let preset = plastic_core::layout::Preset::OPTIONS.iter().map(|(preset, _)| *preset).find(|preset| json!(preset) == *value)
                .context("Choose a supported layout preset.")?;
            anyhow::ensure!(matches!(raw_item.content, Content::LayoutSwitch { .. }), "Select a layout window.");
            Ok(Edit::Op(panels::layout_preset_edit(project, primary.into(), preset)))
        }
        "layout_start" | "layout_end" | "layout_zoom" | "layout_ease" => {
            let number = as_num(value, "Layout")?;
            let time = Time::from_secs_ms(number);
            let (field, number) = match control {
                "layout_start" => { anyhow::ensure!(time < raw_item.end, "Start must be before the end."); (panels::LayoutField::Start, number) }
                "layout_end" => { anyhow::ensure!(time > raw_item.start, "End must be after the start."); (panels::LayoutField::End, number) }
                "layout_zoom" => { anyhow::ensure!(number > 0. && number <= 100., "Zoom must be between 1% and 10000%."); (panels::LayoutField::Amount, number * 100.) }
                _ => (panels::LayoutField::Ease, number),
            };
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: field.patch(&number.to_string())? }))
        }
        "fx_drop_shadow" => fx_toggle(project, selection, primary, Root::Look, "dropShadow", value),
        "fx_stroke" => fx_toggle(project, selection, primary, Root::Look, "stroke", value),
        "fx_glow" => fx_toggle(project, selection, primary, Root::Look, "glow", value),
        "fx_lens" => fx_toggle(project, selection, primary, Root::Look, "lensCorrection", value),
        "fx_corner_pin" => fx_toggle(project, selection, primary, Root::Look, "cornerPin", value),
        "fx_motion_blur" => fx_toggle(project, selection, primary, Root::Look, "motionBlur", value),
        "fx_tilt" => fx_toggle(project, selection, primary, Root::Look, "tilt", value),
        "fx_stretch" => fx_toggle(project, selection, primary, Root::Look, "stretch", value),
        "fx_shake" => fx_toggle(project, selection, primary, Root::Look, "shake", value),
        "fx_echo" => fx_toggle(project, selection, primary, Root::Look, "echo", value),
        "fx_posterize" => fx_toggle(project, selection, primary, Root::Look, "posterizeTime", value),
        "fx_denoise_amount" => fx_num(project, selection, primary, &["look", "fx", "denoise", "amount"], 0., 1., value, at),
        "fx_sharpen_amount" => fx_num(project, selection, primary, &["look", "fx", "sharpen", "amount"], 0., 1., value, at),
        "fx_sharpen_radius" => fx_num(project, selection, primary, &["look", "fx", "sharpen", "radius"], 0.25, 10., value, at),
        "fx_directional_blur_amount" => fx_num(project, selection, primary, &["look", "fx", "directionalBlur", "amount"], 0., 200., value, at),
        "fx_directional_blur_angle" => fx_num(project, selection, primary, &["look", "fx", "directionalBlur", "angle"], -180., 180., value, at),
        "fx_deflicker_amount" => fx_num(project, selection, primary, &["look", "fx", "deflicker", "amount"], 0., 1., value, at),
        "fx_face_blur_amount" => fx_num(project, selection, primary, &["look", "fx", "faceBlur", "amount"], 0., 100., value, at),
        "fx_face_blur_expand" => fx_num(project, selection, primary, &["look", "fx", "faceBlur", "expand"], 0.5, 3., value, at),
        "fx_face_blur_style" => {
            let st = match value.as_str().unwrap_or("") { "blur" => "blur", "pixelate" => "pixelate", _ => anyhow::bail!("Unknown face blur style.") };
            edit_property(project, selection, primary, &["look", "fx", "faceBlur", "style"], nested(&["look", "fx", "faceBlur", "style"], json!(st)), at)
        }
        "fx_shadow_color" => style_color_edit(project, selection, primary, &["look", "fx", "dropShadow", "color"], value, at),
        "fx_shadow_opacity" => fx_num(project, selection, primary, &["look", "fx", "dropShadow", "opacity"], 0., 1., value, at),
        "fx_shadow_distance" => fx_num(project, selection, primary, &["look", "fx", "dropShadow", "distance"], 0., 200., value, at),
        "fx_shadow_angle" => fx_num(project, selection, primary, &["look", "fx", "dropShadow", "angle"], -180., 360., value, at),
        "fx_shadow_blur" => fx_num(project, selection, primary, &["look", "fx", "dropShadow", "blur"], 0., 200., value, at),
        "fx_stroke_color" => style_color_edit(project, selection, primary, &["look", "fx", "stroke", "color"], value, at),
        "fx_stroke_width" => fx_num(project, selection, primary, &["look", "fx", "stroke", "width"], 0., 100., value, at),
        "fx_glow_color" => style_color_edit(project, selection, primary, &["look", "fx", "glow", "color"], value, at),
        "fx_glow_radius" => fx_num(project, selection, primary, &["look", "fx", "glow", "radius"], 0., 200., value, at),
        "fx_glow_intensity" => fx_num(project, selection, primary, &["look", "fx", "glow", "intensity"], 0., 2., value, at),
        "fx_lens_k1" => fx_num(project, selection, primary, &["look", "fx", "lensCorrection", "k1"], -1., 1., value, at),
        "fx_lens_k2" => fx_num(project, selection, primary, &["look", "fx", "lensCorrection", "k2"], -1., 1., value, at),
        "fx_motion_blur_shutter" => fx_num(project, selection, primary, &["look", "fx", "motionBlur", "shutter"], 0., 1., value, at),
        "fx_tilt_x" => fx_num(project, selection, primary, &["look", "fx", "tilt", "x"], -85., 85., value, at),
        "fx_tilt_y" => fx_num(project, selection, primary, &["look", "fx", "tilt", "y"], -85., 85., value, at),
        "fx_tilt_perspective" => fx_num(project, selection, primary, &["look", "fx", "tilt", "perspective"], 0.5, 20., value, at),
        "fx_stretch_x" => fx_num(project, selection, primary, &["look", "fx", "stretch", "x"], 0.05, 10., value, at),
        "fx_stretch_y" => fx_num(project, selection, primary, &["look", "fx", "stretch", "y"], 0.05, 10., value, at),
        "fx_shake_amount" => fx_num(project, selection, primary, &["look", "fx", "shake", "amount"], 0., 400., value, at),
        "fx_shake_frequency" => fx_num(project, selection, primary, &["look", "fx", "shake", "frequency"], 0., 60., value, at),
        "fx_shake_rotation" => fx_num(project, selection, primary, &["look", "fx", "shake", "rotation"], 0., 45., value, at),
        "fx_shake_decay" => fx_num(project, selection, primary, &["look", "fx", "shake", "decay"], 0., 60., value, at),
        "fx_echo_count" => {
            let n = (as_num(value, "Copies")?.round() as i64).clamp(1, 8) as u8;
            edit_property(project, selection, primary, &["look", "fx", "echo", "count"], nested(&["look", "fx", "echo", "count"], json!(n)), at)
        }
        "fx_echo_delay" => fx_num(project, selection, primary, &["look", "fx", "echo", "delay"], 0.01, 5., value, at),
        "fx_echo_decay" => fx_num(project, selection, primary, &["look", "fx", "echo", "decay"], 0., 1., value, at),
        "fx_echo_mode" => {
            let mode = match value.as_str().unwrap_or("") { "front" => "front", "behind" => "behind", "lighten" => "lighten", _ => anyhow::bail!("Unknown echo mode.") };
            edit_property(project, selection, primary, &["look", "fx", "echo", "mode"], nested(&["look", "fx", "echo", "mode"], json!(mode)), at)
        }
        "fx_posterize_fps" => fx_num(project, selection, primary, &["look", "fx", "posterizeTime", "fps"], 0.5, 120., value, at),
        "fx_log_input" => {
            let val = match value.as_str().unwrap_or("none") {
                "none" => Value::Null,
                "s-log3" => json!(LogInput::SLog3),
                "v-log" => json!(LogInput::VLog),
                "apple-log" => json!(LogInput::AppleLog),
                _ => anyhow::bail!("Unknown log input."),
            };
            let op = fx_inspector::effect_map(project, selection, primary, Root::Look, "logInput",
                |c| fx_inspector::toggle(c, (!val.is_null()).then_some(&val)));
            Ok(Edit::Op(op))
        }

        // Audio FX
        "fx_pan" => fx_num(project, selection, primary, &["sound", "fx", "pan"], -1., 1., value, at),
        "fx_eq" => {
            let on = value.as_bool().context("EQ needs true or false.")?;
            Ok(Edit::Op(fx_inspector::effect_map(project, selection, primary, Root::Sound, "eq", |c| fx_sound::eq_toggle(c, on))))
        }
        "fx_eq_add" => Ok(Edit::Op(fx_inspector::effect_map(project, selection, primary, Root::Sound, "eq", fx_sound::eq_add))),
        "fx_de_esser" => fx_sound_toggle(project, selection, primary, "deEsser", value),
        "fx_duck" => fx_sound_toggle(project, selection, primary, "duck", value),
        "fx_reverb" => fx_sound_toggle(project, selection, primary, "reverb", value),
        "fx_delay" => fx_sound_toggle(project, selection, primary, "delay", value),
        "fx_de_ess_amount" => fx_num(project, selection, primary, &["sound", "fx", "deEsser", "amount"], 0., 1., value, at),
        "fx_de_ess_freq" => fx_num(project, selection, primary, &["sound", "fx", "deEsser", "freq"], 1000., 16000., value, at),
        "fx_duck_amount" => fx_num(project, selection, primary, &["sound", "fx", "duck", "amountDb"], -40., 0., value, at),
        "fx_duck_threshold" => fx_num(project, selection, primary, &["sound", "fx", "duck", "thresholdDb"], -70., 0., value, at),
        "fx_duck_attack" => fx_num(project, selection, primary, &["sound", "fx", "duck", "attack"], 0., 2., value, at),
        "fx_duck_release" => fx_num(project, selection, primary, &["sound", "fx", "duck", "release"], 0., 5., value, at),
        "fx_reverb_mix" => fx_num(project, selection, primary, &["sound", "fx", "reverb", "mix"], 0., 1., value, at),
        "fx_reverb_decay" => fx_num(project, selection, primary, &["sound", "fx", "reverb", "decay"], 0.1, 8., value, at),
        "fx_reverb_pre_delay" => fx_num(project, selection, primary, &["sound", "fx", "reverb", "preDelay"], 0., 0.5, value, at),
        "fx_delay_time" => fx_num(project, selection, primary, &["sound", "fx", "delay", "time"], 0.01, 2., value, at),
        "fx_delay_feedback" => fx_num(project, selection, primary, &["sound", "fx", "delay", "feedback"], 0., 0.95, value, at),
        "fx_delay_mix" => fx_num(project, selection, primary, &["sound", "fx", "delay", "mix"], 0., 1., value, at),

        // Built-in effect fields
        "grain_intensity" => eff_num(raw_item, "grain", "intensity", 0., 1., 0.01, value),
        "grain_size" => eff_num(raw_item, "grain", "size", 1., 5., 0.1, value),
        "grain_mode" => {
            let mono = match value.as_str().unwrap_or("") { "mono" => true, "color" => false, _ => anyhow::bail!("Choose Mono or Color.") };
            let op = shader_ui::effect_edit(raw_item, "grain", "monochrome", json!(mono)).context("Not a Grain effect.")?;
            Ok(Edit::Op(op))
        }
        "vignette_intensity" => eff_num(raw_item, "vignette", "intensity", 0., 1., 0.01, value),
        "vignette_radius" => eff_num(raw_item, "vignette", "radius", 0., 1., 0.01, value),
        "vignette_softness" => eff_num(raw_item, "vignette", "softness", 0., 1., 0.01, value),
        "halation_intensity" => eff_num(raw_item, "halation", "intensity", 0., 1., 0.01, value),
        "halation_threshold" => eff_num(raw_item, "halation", "threshold", 0., 1., 0.01, value),
        "halation_radius" => eff_num(raw_item, "halation", "radius", 2., 32., 1., value),
        "tile_shift_amount" => eff_num(raw_item, "tile-shift", "shift", 0., 0.1, 0.005, value),
        "tile_shift_tiles" => eff_num(raw_item, "tile-shift", "tiles", 3., 7., 1., value),
        "paper_roughness" => eff_num(raw_item, "paper-cutout", "roughness", 0., 1., 0.01, value),
        "paper_shift" => eff_num(raw_item, "paper-cutout", "shift", 0., 0.1, 0.005, value),
        "paper_tiles" => eff_num(raw_item, "paper-cutout", "tiles", 3., 7., 1., value),
        "paper_entry" => eff_num(raw_item, "paper-cutout", "entryDuration", 0.1, 10., 0.1, value),
        "paper_exit" => eff_num(raw_item, "paper-cutout", "exitDuration", 0.1, 10., 0.1, value),
        "paper_animate" => {
            let on = value.as_bool().context("Animate needs true or false.")?;
            let op = shader_ui::effect_edit(raw_item, "paper-cutout", "animate", json!(on)).context("Not a Paper Cutout effect.")?;
            Ok(Edit::Op(op))
        }

        // Speed
        "speed_rate" => {
            let rate = as_num(value, "Speed")?.clamp(0.05, 16.) as f32;
            let op = fx_sound::speed_edit(project, selection, primary, fx_sound::Pace::Constant(rate)).map_err(|e| anyhow::anyhow!(e))?;
            Ok(Edit::Op(op))
        }
        "speed_ramp" => {
            let idx = value.as_u64().context("Choose a ramp.")? as usize;
            anyhow::ensure!(idx < fx_sound::RAMPS.len(), "Unknown speed ramp.");
            let op = fx_sound::speed_edit(project, selection, primary, fx_sound::Pace::Ramp(idx)).map_err(|e| anyhow::anyhow!(e))?;
            Ok(Edit::Op(op))
        }
        "speed_clear_ramp" => Ok(Edit::Op(fx_sound::clear_ramp_edit(project, selection, primary))),
        "speed_interpolation" => {
            let interp: Interpolation = serde_json::from_value(value.clone()).context("Unknown interpolation.")?;
            Ok(Edit::Op(fx_sound::interpolation_edit(project, selection, primary, interp)))
        }
        "speed_freeze" => {
            let secs = as_num(value, "Hold")?.clamp(0.05, 30.);
            let hold = fx_sound::hold_time(secs, project.canvas.fps);
            let op = fx_sound::freeze_edit(project, selection, primary, at, hold)
                .context("Move the playhead inside the clip to freeze a frame.")?;
            Ok(Edit::Op(op))
        }

        // LUT
        "lut_intensity" => {
            let v = as_num(value, "LUT intensity")?.clamp(0., 1.);
            let path: &[&str] = if matches!(raw_item.content, Content::Adjustment { .. }) { &["grade", "lut", "intensity"] } else { &["look", "color", "lut", "intensity"] };
            edit_property(project, selection, primary, path, nested(path, json!(v)), at)
        }
        "lut_stage" => {
            let stage = match value.as_str().unwrap_or("") { "input" => LutStage::Input, "look" => LutStage::Look, _ => anyhow::bail!("Unknown LUT order.") };
            let path: &[&str] = if matches!(raw_item.content, Content::Adjustment { .. }) { &["grade", "lut", "stage"] } else { &["look", "color", "lut", "stage"] };
            edit_property(project, selection, primary, path, nested(path, json!(stage)), at)
        }
        "lut_remove" => Ok(Edit::Op(panels::replace_item_lut(raw_item, None))),

        // Wheels & Curves
        "grade_saturation" => {
            let sat = thousandth(as_num(value, "Grade saturation")?.clamp(0., 2.)) as f32;
            let op = u6d_color::wheel_numeric_edit(raw_item, &["look", "grade", "saturation"], sat).context("This clip cannot be graded.")?;
            Ok(Edit::Op(op))
        }
        "curve_set" => {
            let channel = find_channel(value["channel"].as_str().unwrap_or(""))?;
            let points = read_points(&value["points"])?;
            Ok(Edit::Op(channel.edit(raw_item, &points)))
        }
        "curve_add" => {
            let look = panels::color_look(raw_item).context("This clip cannot be graded.")?;
            let channel = find_channel(value["channel"].as_str().unwrap_or(""))?;
            let points = u6d_curves::curve_points(&look, channel);
            let next = u6d_curves::add_point(&points, channel);
            Ok(Edit::Op(channel.edit(raw_item, &next)))
        }
        "curve_remove" => {
            let look = panels::color_look(raw_item).context("This clip cannot be graded.")?;
            let channel = find_channel(value["channel"].as_str().unwrap_or(""))?;
            let index = value["index"].as_u64().context("Missing point index.")? as usize;
            let points = u6d_curves::curve_points(&look, channel);
            anyhow::ensure!(index < points.len(), "That curve point is gone.");
            Ok(Edit::Op(channel.edit(raw_item, &u6d_curves::without_point(&points, index))))
        }
        "curve_clear" => {
            let channel = find_channel(value["channel"].as_str().unwrap_or(""))?;
            Ok(Edit::Op(channel.edit(raw_item, &[])))
        }

        // Motion presets & Title animation
        "motion_preset" => {
            let id = value.as_str().context("Choose a motion preset.")?;
            let preset = motion_presets::MotionPreset::ALL.into_iter().find(|p| p.id() == id).context("Unknown motion preset.")?;
            let op = motion_presets::preset_op(project, primary, preset).context("This clip cannot use motion presets.")?;
            Ok(Edit::Op(op))
        }
        "title_animation_in" | "title_animation_out" => {
            let edge = if control == "title_animation_in" { motion_inspector::TitleEdge::In } else { motion_inspector::TitleEdge::Out };
            if let Some(preset) = value["preset"].as_str() {
                let valid = preset == "none" || motion_inspector::TITLE_ANIMATIONS.iter().any(|(_, items)| items.iter().any(|(id, _)| *id == preset));
                anyhow::ensure!(valid, "Unknown title animation.");
                return Ok(Edit::Op(edge.preset(raw_item, preset)));
            }
            let max = (raw_item.end - raw_item.start).secs().max(0.05);
            let mut patch = serde_json::Map::new();
            if let Some(d) = value["duration"].as_f64() { patch.insert("duration".into(), json!(d.clamp(0.05, max))); }
            if let Some(d) = value["delay"].as_f64() { patch.insert("delay".into(), json!(d.clamp(0., max))); }
            if let Some(e) = value["easing"].as_str() {
                anyhow::ensure!(matches!(e, "linear" | "ease-in" | "ease-out" | "ease-in-out"), "Unknown easing.");
                patch.insert("easing".into(), json!(e));
            }
            Ok(Edit::Op(edge.patch(raw_item, Value::Object(patch))))
        }

        // Transitions
        "transition_in" | "transition_out" => {
            let incoming = control == "transition_in";
            let action = value["action"].as_str().unwrap_or("set");
            match action {
                "cycle" => {
                    let delta = value["delta"].as_i64().unwrap_or(1).clamp(-1, 1) as i32;
                    let mut tr = panels::transition_at(project, raw_item, incoming)
                        .unwrap_or(Transition { preset: "none".into(), duration: None, direction: None, easing: None });
                    tr.preset = panels::cycle(&panels::TRANSITIONS, &tr.preset, delta).into();
                    let next = (tr.preset != "none").then_some(tr);
                    apply_transition(project, raw_item, incoming, next)
                }
                "apply_all" => {
                    let tr = panels::transition_at(project, raw_item, incoming).context("Choose a transition first.")?;
                    Ok(Edit::Op(panels::apply_all_cuts(project, tr)))
                }
                _ => {
                    let mut tr = panels::transition_at(project, raw_item, incoming)
                        .unwrap_or(Transition { preset: "fade".into(), duration: None, direction: None, easing: None });
                    if let Some(preset) = value["preset"].as_str() {
                        if preset == "none" { return apply_transition(project, raw_item, incoming, None); }
                        anyhow::ensure!(plastic_core::motion::TRANSITIONS.contains(&preset) || panels::TRANSITIONS.contains(&preset), "Unknown transition preset.");
                        tr.preset = preset.into();
                    }
                    if let Some(d) = value["duration"].as_f64() {
                        let step = if tr.preset == "mask-glitch" { 0.01 } else { 0.1 };
                        tr.duration = Some(Time::from_secs_ms(d.clamp(step, 10.)));
                    }
                    if let Some(dir) = value["direction"].as_str() {
                        let dir = panels::transition_direction(dir).context("Unknown transition direction.")?;
                        tr.direction = Some(dir.into());
                    }
                    if !value["easing"].is_null() {
                        tr.easing = Some(parse_easing(&value["easing"])?);
                    }
                    apply_transition(project, raw_item, incoming, Some(tr))
                }
            }
        }

        // Keyframes
        "key_add_four" => {
            let set = panels::keyframes(raw_item, at).context("This clip cannot be animated.")?;
            Ok(Edit::Op(Op::Patch { item: primary.into(), set }))
        }
        "key_add" => {
            let look = panels::look_of(raw_item).context("This clip cannot be animated.")?;
            let prop: KeyProp = serde_json::from_value(value["property"].clone()).context("Unknown property.")?;
            let local = value["time"].as_i64().map(Time)
                .unwrap_or_else(|| keyed_edit::local_time(raw_item, at));
            let len = raw_item.end.0.saturating_sub(raw_item.start.0);
            anyhow::ensure!(local.0 >= 0 && local.0 <= len, "Keyframes must stay inside the clip.");
            let val = match value.get("value").filter(|v| !v.is_null()) {
                Some(v) => {
                    let n = as_num(v, "Value")? as f32;
                    anyhow::ensure!(n.is_finite(), "Keyframe value must be a finite number.");
                    n
                }
                None => keyed_edit::shown_value(look, prop, local),
            };
            let mut tracks = look.keyframes.clone();
            keyed_edit::set_key(&mut tracks, prop, local, val);
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"look": {"keyframes": tracks}}) }))
        }
        "key_set" => {
            let look = panels::look_of(raw_item).context("This clip cannot be animated.")?;
            let prop: KeyProp = serde_json::from_value(value["property"].clone()).context("Unknown property.")?;
            let old_time = Time(value["time"].as_i64().context("Missing keyframe time.")?);
            let mut tracks = look.keyframes.clone();
            let track = tracks.iter_mut().find(|t| t.property == prop).context("This property has no keyframes.")?;
            let key_idx = track.keyframes.iter().position(|k| k.time == old_time).context("That keyframe is gone.")?;
            if let Some(new_val) = value["value"].as_f64() {
                let n = new_val as f32;
                anyhow::ensure!(new_val.is_finite() && n.is_finite(), "Keyframe value must be a finite number.");
                track.keyframes[key_idx].value = n;
            }
            if !value["ease"].is_null() {
                track.keyframes[key_idx].ease = Some(parse_easing(&value["ease"])?);
            }
            if let Some(new_time) = value["new_time"].as_i64() {
                let len = raw_item.end.0.saturating_sub(raw_item.start.0);
                anyhow::ensure!(new_time >= 0 && new_time <= len, "Keyframes must stay inside the clip.");
                anyhow::ensure!(!track.keyframes.iter().enumerate().any(|(i, k)| i != key_idx && k.time.0 == new_time),
                    "There is already a keyframe at that time.");
                track.keyframes[key_idx].time = Time(new_time);
                track.keyframes.sort_by_key(|k| k.time);
            }
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"look": {"keyframes": tracks}}) }))
        }
        "key_delete" => {
            let prop: KeyProp = serde_json::from_value(value["property"].clone()).context("Unknown property.")?;
            let time = Time(value["time"].as_i64().context("Missing keyframe time.")?);
            let sel = workflow::KeySelection::new(primary.into(), prop, time);
            let op = workflow::delete_key_op(project, &sel).context("That keyframe is gone.")?;
            Ok(Edit::Op(op))
        }
        "key_curve" => {
            let look = panels::look_of(raw_item).context("This clip cannot be animated.")?;
            let prop: KeyProp = serde_json::from_value(value["property"].clone()).context("Unknown property.")?;
            let ease = parse_easing(&value["ease"])?;
            let key_index = value["time"].as_i64().and_then(|t| {
                look.keyframes.iter().find(|tr| tr.property == prop)?.keyframes.iter().position(|k| k.time.0 == t)
            });
            let set = workflow::curve_edit(look, prop, key_index, ease);
            Ok(Edit::Op(Op::Patch { item: primary.into(), set }))
        }
        "key_loop" => {
            let look = panels::look_of(raw_item).context("This clip cannot be animated.")?;
            let prop: KeyProp = serde_json::from_value(value["property"].clone()).context("Unknown property.")?;
            let repeat = match value["loop"].as_str().unwrap_or("off") {
                "off" => None,
                "repeat" => Some(Repeat::Repeat),
                "ping_pong" => Some(Repeat::PingPong),
                _ => anyhow::bail!("Unknown loop mode."),
            };
            let set = workflow::repeat_edit(look, prop, repeat);
            Ok(Edit::Op(Op::Patch { item: primary.into(), set }))
        }
        "key_paste" => {
            let copied = lock(&KEYFRAMES).clone().context("Copy keyframes first.")?;
            let op = workflow::paste_keyframes_op(project, primary, &copied, at)
                .context("Could not paste keyframes at this playhead position.")?;
            Ok(Edit::Op(op))
        }

        // Shader
        "shader_region" => {
            let region = match value.as_str().unwrap_or("") {
                "all" => "all", "subject" => "subject", "background" => "background",
                _ => anyhow::bail!("Unknown shader region."),
            };
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"region": region}) }))
        }
        "shader_reset" => {
            let Content::Shader(shader) = &raw_item.content else { anyhow::bail!("Select a shader clip.") };
            let defaults = shader_ui::changed_defaults(raw_item, shader);
            Ok(Edit::Op(Op::Patch { item: primary.into(), set: json!({"params": defaults}) }))
        }
        "shader_preset" => {
            let id = value.as_str().context("Choose a shader preset.")?;
            let preset = plastic_core::shader_presets::get(id).context("Unknown shader preset.")?;
            let (ti, _) = ops::find(project, primary).context("Shader clip is gone.")?;
            let track = project.tracks[ti].id.clone();
            Ok(Edit::Op(shader_ui::bundled_preset_edit(raw_item, &track, preset)))
        }
        "shader_source" => {
            let base = value["base"].as_str().context("Missing original shader source.")?;
            let source = value["source"].as_str().context("Missing shader source.")?;
            let op = u6d_shader_code::shader_source_edit(raw_item, base, source)?;
            Ok(Edit::Op(op))
        }

        // Graphic source, template params & assets
        "template_param" => {
            let key = value["key"].as_str().context("Missing template parameter.")?;
            let text = value["text"].as_str().context("Missing parameter value.")?;
            let (_, source) = motion_inspector::composition(project, raw_item).context("Select a motion graphic.")?;
            let (_, data) = motion_inspector::templates::restore(source).context("The graphic's source changed.")?;
            anyhow::ensure!(value["base"] == data["params"][key].to_string(), "This value changed while you were editing. Cancel to see the new one.");
            let next = motion_inspector::prepare_change(project, primary, &data, key, text)?;
            Ok(Edit::Project(next))
        }
        "graphic_source" => {
            let source = value["source"].as_str().context("Missing graphic source.")?;
            let base = value["base"].as_str().unwrap_or("");
            let Content::Code { media, .. } = &raw_item.content else { anyhow::bail!("Select a graphic clip.") };
            anyhow::ensure!(!workflow::graphic_on_locked_track(project, media), "A clip using this graphic is on a locked track.");
            let mut next = project.clone();
            let MediaKind::Code { source: current, .. } = &mut next.media.get_mut(media).context("Graphic media is gone.")?.kind else {
                anyhow::bail!("Not a graphic.");
            };
            if !base.is_empty() {
                anyhow::ensure!(current == base, "This graphic changed in the project. Reload and try again.");
            }
            *current = source.to_owned();
            Ok(Edit::Project(next))
        }
        "graphic_asset_bind" => {
            let name = value["name"].as_str().context("Enter an asset name.")?;
            anyhow::ensure!(
                !name.is_empty() && name.chars().enumerate().all(|(n, c)| c == '_' || c.is_ascii_alphabetic() || (n > 0 && c.is_ascii_digit())),
                "Asset name must be an identifier."
            );
            let media_id = value["media"].as_str().context("Choose media to bind.")?;
            anyhow::ensure!(matches!(project.media.get(media_id).map(|m| &m.kind), Some(MediaKind::Video { .. } | MediaKind::Image { .. })),
                "Assets need video or image media.");
            let Content::Code { media, .. } = &raw_item.content else { anyhow::bail!("Select a graphic clip.") };
            anyhow::ensure!(!workflow::graphic_on_locked_track(project, media), "A clip using this graphic is on a locked track.");
            let mut next = project.clone();
            if let Some(MediaKind::Code { assets, .. }) = next.media.get_mut(media).map(|m| &mut m.kind) {
                assets.insert(name.into(), plastic_core::model::AssetRef::new(media_id, 0., false));
            }
            Ok(Edit::Project(next))
        }
        "graphic_asset_action" => {
            let name = value["name"].as_str().context("Missing asset name.")?;
            let action = value["action"].as_u64().context("Missing asset action.")? as usize;
            anyhow::ensure!(action <= 2, "Unknown asset action.");
            let Content::Code { media, .. } = &raw_item.content else { anyhow::bail!("Select a graphic clip.") };
            anyhow::ensure!(!workflow::graphic_on_locked_track(project, media), "A clip using this graphic is on a locked track.");
            let mut next = project.clone();
            if let Some(MediaKind::Code { assets, .. }) = next.media.get_mut(media).map(|m| &mut m.kind) {
                let asset = assets.get(name).cloned().context("That asset is gone.")?;
                assets.insert(name.into(), workflow::asset_control(&asset, action, f64::from(project.canvas.fps)));
            }
            Ok(Edit::Project(next))
        }
        "graphic_asset_remove" => {
            let name = value["name"].as_str().context("Missing asset name.")?;
            let Content::Code { media, .. } = &raw_item.content else { anyhow::bail!("Select a graphic clip.") };
            anyhow::ensure!(!workflow::graphic_on_locked_track(project, media), "A clip using this graphic is on a locked track.");
            let mut next = project.clone();
            if let Some(MediaKind::Code { assets, .. }) = next.media.get_mut(media).map(|m| &mut m.kind) {
                assets.remove(name);
            }
            Ok(Edit::Project(next))
        }

        _ => anyhow::bail!("Unknown inspector control \"{control}\"."),
    }
}

const BAD_COLOUR: &str = "Enter a colour such as #FF8800, rgb(255, 136, 0) or hsl(32, 100%, 50%).";

/// The new text, unless the clip's text is no longer the one that the phone showed.
fn changed_text<'a>(value: &'a Value, current: &str) -> Result<&'a str> {
    anyhow::ensure!(value["base"] == current, "This text changed while you were editing. Cancel to see the new one.");
    value["text"].as_str().context("Enter the text.")
}

/// `_add` puts a point at the playhead, `:<n>:time`, `:<n>:rate` and `:<n>:remove` change one.
fn speed_key(project: &Project, item: &Item, at: Time, action: &str, value: &Value) -> Result<Edit> {
    let speed = fx_sound::speed_of(item).context("This clip has no speed.")?;
    let mut keys = speed.ramp.map(|keys| keys.as_slice().to_vec()).unwrap_or_default();
    if action == "_add" {
        anyhow::ensure!(item.start <= at && at < item.end, "Move the playhead over the clip first.");
        let local = keyed_edit::local_time(item, at);
        // A first point needs a second one, or the whole clip would follow it.
        if keys.is_empty() { keys.push(Keyframe { time: Time::ZERO, value: speed.rate, ease: None }); }
        anyhow::ensure!(keys.iter().all(|key| key.time != local), "Move the playhead away from the last point.");
        let rate = ramp_rate(&keys, local);
        keys.push(Keyframe { time: local, value: rate, ease: None });
        keys.sort_by_key(|key| key.time);
    } else {
        let (n, leaf) = action.strip_prefix(':').and_then(|rest| rest.split_once(':')).context("Unknown speed control.")?;
        let n: usize = n.parse().context("Unknown speed point.")?;
        anyhow::ensure!(n < keys.len(), "That speed point is gone.");
        match leaf {
            "time" => {
                let from = n.checked_sub(1).map_or(Time::ZERO, |n| keys[n].time);
                let to = keys.get(n + 1).map_or(item.end - item.start, |next| next.time);
                keys[n].time = Time::from_secs_ms(as_num(value, "Time")?).clamp(from, to);
            }
            "rate" => keys[n].value = thousandth(as_num(value, "Speed")?.clamp(0., 16.)) as f32,
            "remove" => { keys.remove(n); }
            _ => anyhow::bail!("Unknown speed control."),
        }
    }
    if keys.is_empty() { return Ok(Edit::Op(fx_sound::clear_ramp_edit(project, &BTreeSet::new(), &item.id))); }
    anyhow::ensure!(keys.iter().any(|key| key.value > 0.), "Give one point a speed above 0.");
    let keys = plastic_core::fx::Keys::new(&keys).context("A ramp can have at most 16 points.")?;
    fx_sound::speed_edit(project, &BTreeSet::new(), &item.id, fx_sound::Pace::Custom(keys)).map(Edit::Op).map_err(|e| anyhow::anyhow!(e))
}

fn style_color_edit(project: &Project, selection: &BTreeSet<String>, primary: &str, path: &[&str], value: &Value, at: Time) -> Result<Edit> {
    let text = value.as_str().unwrap_or("").trim();
    let hex = if text.is_empty() { String::new() } else { parse_colour(text, 255).context(BAD_COLOUR)?.hex() };
    let set = u6d_picker::style_color_patch(path, &hex).context("Choose a colour.")?;
    edit_property(project, selection, primary, path, set, at)
}

fn fx_toggle(project: &Project, selection: &BTreeSet<String>, primary: &str, root: Root, effect: &str, value: &Value) -> Result<Edit> {
    let on = value.as_bool().context("Toggle needs true or false.")?;
    let op = fx_inspector::effect_map(project, selection, primary, root, effect,
        |c| fx_inspector::toggle(c, on.then(|| fx_inspector::default_effect(project, effect)).as_ref()));
    Ok(Edit::Op(op))
}

fn fx_sound_toggle(project: &Project, selection: &BTreeSet<String>, primary: &str, effect: &str, value: &Value) -> Result<Edit> {
    let on = value.as_bool().context("Toggle needs true or false.")?;
    let op = fx_inspector::effect_map(project, selection, primary, Root::Sound, effect,
        |c| fx_inspector::toggle(c, on.then(|| fx_sound::default_sound(effect)).as_ref()));
    Ok(Edit::Op(op))
}

fn fx_num(project: &Project, selection: &BTreeSet<String>, primary: &str, path: &[&str], min: f64, max: f64, value: &Value, at: Time) -> Result<Edit> {
    let n = as_num(value, path.last().copied().unwrap_or("value"))?.clamp(min, max);
    edit_property(project, selection, primary, path, nested(path, json!(thousandth(n))), at)
}

fn fx_flag(project: &Project, selection: &BTreeSet<String>, primary: &str, path: &[&str], value: &Value, at: Time) -> Result<Edit> {
    let on = value.as_bool().context("Toggle needs true or false.")?;
    edit_property(project, selection, primary, path, nested(path, json!(on)), at)
}

fn eff_num(item: &Item, kind: &str, key: &str, min: f64, max: f64, step: f64, value: &Value) -> Result<Edit> {
    let v = as_num(value, key)?;
    let snapped = (min + ((v - min) / step).round() * step).clamp(min, max);
    let op = shader_ui::effect_edit(item, kind, key, json!(snapped)).context("Not matching this effect.")?;
    Ok(Edit::Op(op))
}

fn find_channel(id: &str) -> Result<Channel> {
    Channel::TONE.into_iter().chain(Channel::KEYED).find(|c| c.field().0 == id).context("Unknown curve channel.")
}

fn apply_transition(project: &Project, item: &Item, incoming: bool, transition: Option<Transition>) -> Result<Edit> {
    let op = if let Some(cut) = panels::cut_for(project, item, incoming) {
        Op::Batch { ops: cut.edits(transition) }
    } else {
        panels::transition_edit(item, incoming, transition.as_ref())
    };
    Ok(Edit::Op(op))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> Project {
        crate::fx_inspector::tests::project()
    }

    #[test]
    fn inspector_describes_clip_colour_motion_and_keyframes_tabs() {
        let project = demo();
        let (_, item) = find_item(&project, "a").unwrap();
        let shown = keyed_edit::shown_item(item, Time::ZERO);
        let tabs = vec![
            clip_sections(&project, std::path::Path::new("/none"), item, shown.as_ref(), &BTreeSet::from(["a".into()]), Time::ZERO, false, false),
            colour_sections(&project, item, panels::color_look(item).unwrap().as_ref(), &BTreeSet::from(["a".into()]), false, false, false),
            motion_sections(&project, item, &BTreeSet::from(["a".into()]), false),
            keyframes_sections(&project, item, 0, false, false),
        ];
        assert!(tabs[0].iter().any(|s| s["id"] == "transform"));
        assert!(tabs[0].iter().any(|s| s["id"] == "look"));
        assert!(tabs[0].iter().any(|s| s["id"] == "stabilize"));
        assert!(tabs[0].iter().any(|s| s["id"] == "speed"));
        assert!(tabs[1].iter().any(|s| s["id"] == "colour_wheels"));
        assert!(tabs[1].iter().any(|s| s["id"] == "colour_curves"));
        assert!(tabs[2].iter().any(|s| s["id"] == "motion_presets"));
        assert!(tabs[2].iter().any(|s| s["id"] == "transition_in"));
        assert!(tabs[3][0]["controls"][0]["properties"].as_array().unwrap().len() >= 7);
    }

    #[test]
    fn edit_respects_ranges_keyed_values_and_batching() {
        let mut base = demo();
        let sel = BTreeSet::from(["a".into(), "b".into()]);
        // Opacity batches across both selected clips.
        let (next, _) = apply_control(&base, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "opacity", &json!(0.4)).unwrap();
        assert_eq!(panels::look_of(find_item(&next, "a").unwrap().1).unwrap().opacity, 0.4);
        assert_eq!(panels::look_of(find_item(&next, "b").unwrap().1).unwrap().opacity, 0.4);
        // X is clamped to range and edits only the primary clip.
        let (next, _) = apply_control(&base, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "transform_x", &json!(99999)).unwrap();
        assert_eq!(panels::look_of(find_item(&next, "a").unwrap().1).unwrap().transform.x, 4000.);
        assert_eq!(panels::look_of(find_item(&next, "b").unwrap().1).unwrap().transform.x, 0.);
        // Animated property writes a keyframe at playhead, and refuses outside clip.
        base = crate::fx_inspector::tests::commit(&base, &Op::Patch { item: "a".into(), set: json!({"look": {"keyframes": [
            {"property": "x", "ease_in_out": false, "keyframes": [{"time": 0, "value": 0}, {"time": "1s", "value": 100}]}
        ]}}) });
        let err = apply_control(&base, std::path::Path::new("/none"), &BTreeSet::from(["a".into()]), "a", Time::from_millis(2000), "transform_x", &json!(50)).unwrap_err();
        assert_eq!(err.to_string(), keyed_edit::OUTSIDE);
        let (keyed, _) = apply_control(&base, std::path::Path::new("/none"), &BTreeSet::from(["a".into()]), "a", Time::from_millis(500), "transform_x", &json!(77)).unwrap();
        let look = panels::look_of(find_item(&keyed, "a").unwrap().1).unwrap();
        assert_eq!(keyed_edit::shown_value(look, KeyProp::X, Time::from_millis(500)), 77.);
    }

    #[test]
    fn fonts_list_contains_inter_and_caption_fonts() {
        let fonts = list_fonts();
        assert!(fonts.iter().any(|f| f == "Inter"));
        assert!(fonts.iter().any(|f| f == "Anton"));
        assert!(fonts.windows(2).all(|w| w[0] < w[1]));
    }

    /// Reads an open edit as the phone does.
    fn close(node: &Value, values: &[f64]) -> Value {
        let line = |line: &Value| {
            let line: Vec<f64> = line.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect();
            line[0] + line[1..].iter().zip(values).map(|(k, v)| k * v).sum::<f64>()
        };
        match node {
            Value::Object(map) if map.contains_key("$") => json!(line(&map["$"])),
            Value::Object(map) if map.contains_key("#") => json!(line(&map["#"]).round() as i64),
            Value::Object(map) => map.iter().map(|(key, node)| (key.clone(), close(node, values))).collect::<serde_json::Map<_, _>>().into(),
            Value::Array(list) => list.iter().map(|node| close(node, values)).collect(),
            node => node.clone(),
        }
    }

    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(key, value)| b.get(key).is_some_and(|other| same(value, other))),
            (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
            (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-3,
            (a, b) => a == b,
        }
    }

    /// Every section of `id`, with drafts.
    fn described(project: &Project, id: &str, selection: &BTreeSet<String>, at: Time) -> Value {
        let (_, item) = find_item(project, id).unwrap();
        let shown = keyed_edit::shown_item(item, at);
        let dir = std::path::Path::new("/none");
        let mut sections = clip_sections(project, dir, item, shown.as_ref(), selection, at, false, false);
        if let Some(look) = panels::color_look(item) { sections.extend(colour_sections(project, item, &look, selection, false, false, false)); }
        if panels::look_of(item).is_some() { sections.extend(motion_sections(project, item, selection, false)); }
        if let Content::Shader(shader) = &item.content { sections.extend(shader_source_sections(item, shader, false)); }
        let mut sections = Value::Array(sections);
        add_drafts(&mut sections, selection.len() > 1, &|control, value| control_edit(project, dir, selection, id, at, control, value));
        sections
    }

    fn drafted(node: &Value, out: &mut Vec<Value>) {
        match node {
            Value::Object(map) if map.get("draft").is_some_and(Value::is_object) => out.push(node.clone()),
            Value::Object(map) => for node in map.values() { drafted(node, out); },
            Value::Array(list) => for node in list { drafted(node, out); },
            _ => {}
        }
    }

    /// Checks each drag of `id` against the edit that its release saves, and returns the controls that draw one.
    fn check_drafts(project: &Project, id: &str, selection: &BTreeSet<String>, at: Time) -> Vec<String> {
        let mut controls = Vec::new();
        drafted(&described(project, id, selection, at), &mut controls);
        controls.iter().map(|control| {
            let name = control["id"].as_str().unwrap();
            let n = |key: &str| control[key].as_f64().unwrap();
            let (values, value) = match control["kind"].as_str() {
                Some("number") => {
                    let (min, max, grid) = (n("min").max(-900.), n("max").min(900.), n("grid"));
                    let value = min + ((max - min) / grid * 0.617).round() * grid;
                    (vec![value], json!(value))
                }
                Some("color") => (vec![0.2, 0.4, 0.6, 1.], json!("#336699FF")),
                _ => {
                    let (x, y) = if control["kind"] == "wheel" { (0.3, -0.4) } else { (0.25, 0.75) };
                    (vec![x, y], json!({"x": x, "y": y}))
                }
            };
            let Edit::Op(saved) = control_edit(project, std::path::Path::new("/none"), selection, id, at, name, &value).unwrap() else { panic!("{name} is not an op") };
            let (shown, saved) = (close(&control["draft"], &values), json!(saved));
            assert!(same(&shown, &saved), "{name} at {value}\n shows {shown}\n saves {saved}");
            assert!(serde_json::from_value::<Op>(shown).is_ok(), "{name} drafts an op");
            name.to_owned()
        }).collect()
    }

    #[test]
    fn a_drag_shows_exactly_what_its_release_saves() {
        let mut base = demo();
        let dir = std::path::Path::new("/none");
        let both = BTreeSet::from(["a".to_owned(), "b".to_owned()]);
        for effect in ["fx_sharpen", "fx_corner_pin", "fx_drop_shadow", "fx_echo", "fx_shake", "fx_mask_mode"] {
            let value = if effect == "fx_mask_mode" { json!("rect") } else { json!(true) };
            base = apply_control(&base, dir, &both, "a", Time::ZERO, effect, &value).unwrap().0;
        }
        let names = check_drafts(&base, "a", &both, Time::ZERO);
        for wanted in ["opacity", "blur", "scale", "transform_x", "colour_0", "fx_pin_2_x", "fx_echo_count", "fx_mask_w"] {
            assert!(names.iter().any(|name| name == wanted), "{wanted} draws while it moves: {names:?}");
        }
        assert!(!names.iter().any(|name| name == "volume" || name == "fx_pan" || name == "fade_in"), "sound has no picture");
        let one = BTreeSet::from(["a".to_owned()]);
        let names = check_drafts(&base, "a", &one, Time::ZERO);
        assert_eq!(names.iter().filter(|name| name.starts_with("wheel:") || name.starts_with("wheel_luma:")).count(), 8);
        // Also when a clip already has the first value that the draft is tried with.
        let two = apply_control(&base, dir, &both, "a", Time::ZERO, "fx_echo_count", &json!(2)).unwrap().0;
        assert!(check_drafts(&two, "a", &both, Time::ZERO).iter().any(|name| name == "fx_echo_count"));
        // An animated value moves the key at the playhead.
        let (keyed, _) = apply_control(&base, dir, &one, "a", Time::ZERO, "key_add", &json!({"property": "opacity", "value": 0.5})).unwrap();
        assert!(check_drafts(&keyed, "a", &both, Time::from_millis(500)).iter().any(|name| name == "opacity"));
        assert!(!check_drafts(&keyed, "a", &one, Time::from_millis(1500)).iter().any(|name| name == "opacity"), "the playhead is outside the clip");
    }

    #[test]
    fn a_drag_covers_every_selected_clip_in_one_batch() {
        let base = demo();
        let sections = described(&base, "a", &BTreeSet::from(["a".into(), "b".into()]), Time::ZERO);
        let mut controls = Vec::new();
        drafted(&sections, &mut controls);
        let opacity = controls.iter().find(|control| control["id"] == "opacity").unwrap();
        let ops = opacity["draft"]["ops"].as_array().unwrap();
        assert_eq!(ops.iter().map(|op| op["item"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b"]);
        let note = |id: &str| controls.iter().find(|control| control["id"] == id).unwrap()["note"].clone();
        assert_eq!((note("opacity"), note("scale")), (Value::Null, json!("Changes only the clip named above.")));
    }

    fn titled() -> Project {
        let mut project = demo();
        project.tracks.push(serde_json::from_value(json!({"id": "t", "name": "T", "kind": "video", "visible": true, "muted": false, "items": [
            {"id": "one", "name": "one", "type": "text", "text": "Hello", "start": 0, "end": 705600000,
                "look": plastic_core::model::Look::default(), "style": {"shadow_color": "#ff0000"}},
        ]})).unwrap());
        project
    }

    #[test]
    fn a_title_keeps_its_shadow_and_never_takes_text_meant_for_an_older_one() {
        let base = titled();
        let dir = std::path::Path::new("/none");
        let one = BTreeSet::from(["one".to_owned()]);
        let sections = described(&base, "one", &one, Time::ZERO).to_string();
        let sections: Value = serde_json::from_str(&sections).unwrap();
        let shadow = sections.as_array().unwrap().iter().find(|section| section["id"] == "shadow").unwrap();
        let x = shadow["controls"].as_array().unwrap().iter().find(|control| control["id"] == "shadow_x").unwrap();
        assert_eq!(x["slider"], false, "a slider over the whole range would throw the shadow away");
        let text = |base_text: &str| apply_control(&base, dir, &one, "one", Time::ZERO, "title_text", &json!({"base": base_text, "text": "New"}));
        assert!(text("Other").is_err());
        assert!(matches!(&find_item(&text("Hello").unwrap().0, "one").unwrap().1.content, Content::Text { text, .. } if text == "New"));
        let (moving, _) = apply_control(&base, dir, &one, "one", Time::ZERO, "title_animation_in", &json!({"preset": "fade"})).unwrap();
        let names = check_drafts(&moving, "one", &one, Time::ZERO);
        assert!(names.iter().any(|name| name == "title_animation_in_duration"), "{names:?}");
    }

    #[test]
    fn template_values_change_also_when_the_length_is_whole_seconds() {
        let source = motion_inspector::templates::Template::find("explainer-title-v2").unwrap().build(&Default::default(), 3.).unwrap().source;
        let mut base = demo();
        base.media.insert("gfx".into(), serde_json::from_value(json!({"name": "gfx", "path": "", "type": "code", "source": source, "width": 1920, "height": 1080, "assets": {}})).unwrap());
        base.tracks.push(serde_json::from_value(json!({"id": "g", "name": "G", "kind": "video", "visible": true, "muted": false, "items": [
            {"id": "gfx-1", "name": "g", "type": "code", "media": "gfx", "src_in": 0, "start": 0, "end": 705600000 * 3_i64, "look": plastic_core::model::Look::default()},
        ]})).unwrap());
        let (_, item) = find_item(&base, "gfx-1").unwrap();
        let control = template_params_control(&base, item, false).unwrap();
        let title = control["fields"].as_array().unwrap().iter().find(|field| field["key"] == "title").unwrap()["base"].clone();
        let send = |sent: &Value| apply_control(&base, std::path::Path::new("/none"), &BTreeSet::new(), "gfx-1", Time::ZERO, "template_param",
            &json!({"key": "title", "text": "Changed", "base": sent}));
        let (next, _) = send(&title).unwrap();
        let (_, item) = find_item(&next, "gfx-1").unwrap();
        let fields = template_params_control(&next, item, false).unwrap()["fields"].clone();
        assert!(fields.as_array().unwrap().iter().any(|field| field["key"] == "title" && field["text"] == "Changed"));
        assert!(send(&json!("{}")).is_err());
    }

    #[test]
    fn shader_edits_keep_the_way_back_and_the_alpha() {
        let mut base = demo();
        base.tracks.push(serde_json::from_value(json!({"id": "s", "name": "S", "kind": "video", "visible": true, "muted": false, "items": [
            {"id": "fx", "name": "fx", "type": "shader", "start": 0, "end": 705600000, "source": "void main() { fragColor = tint; }",
                "params": {"tint": [1.0, 0.0, 0.0, 0.5], "gain": [0.25]}, "amount": 1.0, "fade_in": 0.0, "fade_out": 0.0},
        ]})).unwrap());
        let shader = |project: &Project| match &find_item(project, "fx").unwrap().1.content { Content::Shader(shader) => (**shader).clone(), _ => panic!("a shader") };
        let old = shader(&base).params;
        let set = |project: &Project, control: &str, value: Value| apply_control(project, std::path::Path::new("/none"), &BTreeSet::new(), "fx", Time::ZERO, control, &value).unwrap().0;
        let next = set(&base, "shader_color:tint", json!("rgba(0, 255, 0, 0.2)"));
        assert_eq!(shader(&next).params["tint"], [0., 1., 0., 0.2]);
        let again = set(&next, "shader_param:gain:0", json!(0.75));
        assert_eq!(shader(&set(&again, "shader_reset", json!(true))).params, old);
        assert!(check_drafts(&base, "fx", &BTreeSet::from(["fx".into()]), Time::ZERO).iter().any(|name| name == "shader_param:gain:0"));
    }

    #[test]
    fn a_wheel_reset_keeps_its_luma() {
        let base = demo();
        let set = |project: &Project, control: &str, value: Value| apply_control(project, std::path::Path::new("/none"), &BTreeSet::new(), "a", Time::ZERO, control, &value).unwrap().0;
        let next = set(&set(&base, "wheel_luma:gain", json!(0.2)), "wheel:gain", json!({"x": 0.5, "y": 0.}));
        let gain = |project: &Project| panels::look_of(find_item(project, "a").unwrap().1).unwrap().grade.unwrap().gain;
        assert!(u6d_color::puck(gain(&next)).0 > 0.4);
        let reset = gain(&set(&next, "wheel_reset:gain", json!(true)));
        assert_eq!((u6d_color::puck(reset), reset.y), ((0., 0.), Some(0.2)));
    }

    #[test]
    fn speed_points_add_move_and_remove() {
        let base = demo();
        let set = |project: &Project, control: &str, value: Value| apply_control(project, std::path::Path::new("/none"), &BTreeSet::new(), "a", Time::from_millis(500), control, &value);
        let ramp = |project: &Project| fx_sound::speed_of(find_item(project, "a").unwrap().1).unwrap().ramp
            .map(|keys| keys.as_slice().iter().map(|key| (key.time.secs(), key.value)).collect::<Vec<_>>()).unwrap_or_default();
        let next = set(&base, "speed_key_add", json!(true)).unwrap().0;
        assert_eq!(ramp(&next), [(0., 1.), (0.5, 1.)]);
        let next = set(&next, "speed_key:1:rate", json!(0.5)).unwrap().0;
        let next = set(&next, "speed_key:1:time", json!(9.)).unwrap().0;
        assert_eq!(ramp(&next), [(0., 1.), (1., 0.5)], "a point stays in its clip");
        assert_eq!(ramp(&set(&next, "speed_key_add", json!(true)).unwrap().0)[1], (0.5, 0.75), "a new point does not change the speed");
        let next = set(&set(&next, "speed_key:0:remove", json!(true)).unwrap().0, "speed_key:0:rate", json!(0.)).unwrap_err();
        assert_eq!(next.to_string(), "Give one point a speed above 0.");
    }

    #[test]
    fn a_large_lut_arrives_in_pieces_and_a_lost_piece_starts_over() {
        let part = |id: &str, at: usize, text: &str| lut_part(&json!({"upload": id, "first": at == 0, "at": at, "text": text}));
        part("lut-test", 0, "TITLE").unwrap();
        assert!(part("lut-test", 9, "x").is_err(), "a piece is missing");
        part("lut-test", 5, " x").unwrap();
        assert_eq!(lock(&LUTS).iter().find(|(id, _)| id == "lut-test").unwrap().1, "TITLE x");
        part("lut-test", 0, "again").unwrap();
        assert!(part("lut-test", 5, &"0".repeat(MAX_LUT)).is_err());
        assert!(part("unknown", 5, "x").is_err());
    }

    #[test]
    fn colours_can_be_typed_in_every_form_of_the_picker() {
        for text in ["#FF8800", "rgb(255, 136, 0)", "rgba(255, 136, 0, 1)", "hsl(32, 100%, 50%)"] {
            assert_eq!(colour_forms(&json!({"text": text})).unwrap()["hex"], "#FF8800", "{text}");
        }
        assert_eq!(colour_forms(&json!({"text": "orange"})).unwrap_err().to_string(), BAD_COLOUR);
        let forms = colour_forms(&json!({"text": "#00FF0080"})).unwrap()["forms"].clone();
        assert_eq!(forms[2], json!({"label": "RGBA", "text": "rgba(0, 255, 0, 0.502)"}));
    }

    #[test]
    fn layout_windows_change_in_adjust_and_keep_their_order() {
        let mut base = demo();
        base.tracks.push(serde_json::from_value(json!({"id": "l", "name": "L", "kind": "layout", "visible": true, "muted": false, "items": [
            {"id": "zoom", "name": "zoom", "type": "layout_zoom", "start": 0, "end": 705600000, "zoom": {"scale": 1.5, "center_x": 0.0, "center_y": 0.0, "ease_duration": 0.75}},
        ]})).unwrap());
        let one = BTreeSet::from(["zoom".to_owned()]);
        let set = |control: &str, value: f64| apply_control(&base, std::path::Path::new("/none"), &one, "zoom", Time::ZERO, control, &json!(value));
        assert!(set("layout_start", 1.).is_err());
        assert_eq!(find_item(&set("layout_end", 2.5).unwrap().0, "zoom").unwrap().1.end, Time::from_millis(2500));
        let names = check_drafts(&base, "zoom", &one, Time::ZERO);
        assert!(names.iter().any(|name| name == "layout_zoom"), "{names:?}");
    }

    #[test]
    fn fx_conflict_and_easing_bezier_are_enforced() {
        let base = demo();
        let sel = BTreeSet::from(["a".into()]);
        let (pin, _) = apply_control(&base, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "fx_corner_pin", &json!(true)).unwrap();
        assert!(apply_control(&pin, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "fx_motion_blur", &json!(true)).is_err());
        let (k, _) = apply_control(&base, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "key_add", &json!({"property": "opacity", "value": 0.5})).unwrap();
        let (k2, _) = apply_control(&k, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "key_curve", &json!({"property": "opacity", "time": 0, "ease": "cubic-bezier(0.2,0.8,0.4,1.0)"})).unwrap();
        let look = panels::look_of(find_item(&k2, "a").unwrap().1).unwrap();
        assert_eq!(look.keyframes[0].keyframes[0].ease, Some(Easing::CubicBezier([200, 800, 400, 1000])));
    }

    #[test]
    fn curve_points_and_f32_overflow_values_are_bounded() {
        let too_many: Vec<Value> = (0..=MAX_CURVE_POINTS).map(|i| json!([i as f64 / 100.0, 0.0])).collect();
        assert!(read_points(&json!(too_many)).is_err());

        let base = demo();
        let sel = BTreeSet::from(["a".into()]);
        assert!(apply_control(&base, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "wheel:gain", &json!({"x": 1e300, "y": 0.0})).is_err());
        assert!(apply_control(&base, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "key_add", &json!({"property": "opacity", "value": 1e300})).is_err());
        let (k, _) = apply_control(&base, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "key_add", &json!({"property": "opacity", "value": 0.5})).unwrap();
        assert!(apply_control(&k, std::path::Path::new("/none"), &sel, "a", Time::ZERO, "key_set", &json!({"property": "opacity", "time": 0, "value": 1e300})).is_err());
    }
}

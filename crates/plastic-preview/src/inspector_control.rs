use super::*;
use plastic_render::export::scopes::ScopeKind;
use crate::chrome::flex_row;
use crate::editing::{FieldKey, TextField};
use crate::icons::Icon;
use crate::theme as t;
use plastic_core::model::{Content, Item, TransformAnchor};

pub(crate) const SINGLE_TITLE_SHADOW_BLUR_MAX: f64 = 40.;
const SLIDER_INSET: f32 = 3.;
const STEPPER_W: f32 = 28.;

pub(crate) const ANCHOR_LABELS: [&str; 9] = [
    "Top Left", "Top", "Top Right", "Left", "Center", "Right", "Bottom Left", "Bottom", "Bottom Right",
];

pub(crate) fn base_property_edit(
    project: &Project, selection: &std::collections::BTreeSet<String>, id: &str, path: &[&str], set: serde_json::Value,
) -> Op {
    if crate::fx_inspector::owns(path) {
        return crate::fx_inspector::field_edit(project, selection, id, path, &set);
    }
    if path.starts_with(&["look", "stabilize"]) {
        return crate::bf22_stabilize::field_edit(project, selection, id, &set);
    }
    let primary = plastic_core::ops::find(project, id).map(|(t, i)| &project.tracks[t].items[i]);
    if let ["effects", kind, key] = path {
        return primary
            .and_then(|item| crate::shader_ui::effect_edit(item, kind, key, set["effects"][*kind][*key].clone()))
            .unwrap_or_else(|| Op::Batch { ops: Vec::new() });
    }
    if path.starts_with(&["look", "grade"]) {
        let value = path.iter().fold(&set, |value, key| &value[*key]);
        return primary.filter(|_| !editing::track_locked(project, id))
            .and_then(|item| crate::u6d_color::wheel_numeric_edit(item, path, value.as_f64()? as f32))
            .unwrap_or_else(|| Op::Batch { ops: Vec::new() });
    }
    let single = |set| Op::Patch { item: id.to_owned(), set };
    if selection.len() < 2 || !selection.contains(id) {
        return single(set);
    }
    let Some(primary) = primary else {
        return single(set);
    };
    if editing::track_locked(project, id) {
        return single(set);
    }
    let title_only = matches!(path,
        ["style", "line_height" | "letter_spacing" | "stroke_width" | "stroke_color"
            | "shadow_color" | "shadow_blur" | "shadow_x" | "shadow_y"
            | "color" | "background_color" | "background_opacity"
            | "font_weight" | "italic" | "align" | "font_family" | "decoration"])
        || (path == ["look", "radius_px"] && matches!(primary.content, Content::Text { .. }));
    if !title_only && !matches!(path, ["look", "opacity" | "blend" | "blur"]) {
        return single(set);
    }
    if title_only && project.tracks.iter().flat_map(|track| &track.items).any(|item| {
        selection.contains(&item.id) && !matches!(item.content, Content::Text { .. })
    }) {
        return single(set);
    }
    let ops: Vec<_> = project.tracks.iter()
        .filter(|track| !track.locked)
        .flat_map(|track| &track.items)
        .filter(|item| selection.contains(&item.id))
        .filter(|item| crate::panels::look_of(item).is_some())
        .map(|item| Op::Patch { item: item.id.clone(), set: set.clone() })
        .collect();
    if ops.is_empty() { single(set) } else { Op::Batch { ops } }
}

pub(crate) fn anchor_choice(index: usize) -> TransformAnchor {
    TransformAnchor { x: (index % 3) as f32 * 0.5 - 0.5, y: (index / 3) as f32 * 0.5 - 0.5 }
}

fn measured_stepper(id: &str, increase: bool) -> Option<&'static str> {
    match (id, increase) {
        ("lut_intensity", false) => Some("lut_intensity_decrease"),
        ("fade_in", true) => Some("fade_in_increase"),
        ("fade_out", true) => Some("fade_out_increase"),
        ("grain_size", true) => Some("grain_size_increase"),
        ("vignette_radius", false) => Some("vignette_radius_decrease"),
        ("halation_radius", true) => Some("halation_radius_increase"),
        ("stabilize_strength", false) => Some("stabilize_strength_decrease"),
        ("stabilize_max_zoom", true) => Some("stabilize_max_zoom_increase"),
        ("stabilize_rolling_shutter", true) => Some("stabilize_rolling_shutter_increase"),
        _ => None,
    }
}

#[cfg(test)]
#[path = "u1_inspector_scopes.rs"]
mod u1_inspector_scopes;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    Waveform,
    Parade,
    Vector,
    Histogram,
}

const SCOPE_W: usize = plastic_render::export::scopes::SCOPE_W;
const SCOPE_H: usize = plastic_render::export::scopes::SCOPE_H;
const SCOPE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);
type ScopeData = Vec<[u32; 3]>;

fn scope_data(scope: Scope, bgra: &[u8], width: usize, height: usize) -> ScopeData {
    if width.checked_mul(height).and_then(|area| area.checked_mul(4)) != Some(bgra.len()) {
        return vec![[0; 3]; SCOPE_W * SCOPE_H];
    }
    let rgba: Vec<_> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    plastic_render::export::scopes::scope_data(plot_kind(scope), &rgba, width, height, (SCOPE_W, SCOPE_H), Some((160, 90)))
}

fn plot_kind(scope: Scope) -> ScopeKind {
    match scope {
        Scope::Waveform => ScopeKind::Waveform,
        Scope::Parade => ScopeKind::Parade,
        Scope::Vector => ScopeKind::Vectorscope,
        Scope::Histogram => ScopeKind::Histogram,
    }
}

/// Lines across and down a scope, as parts of its size.
pub(crate) fn scope_lines(kind: ScopeKind) -> (&'static [f32], &'static [f32]) {
    match kind {
        ScopeKind::Waveform => (&[0., 0.25, 0.5, 0.75], &[]),
        ScopeKind::Parade => (&[0., 0.25, 0.5, 0.75], &[1. / 3., 2. / 3.]),
        ScopeKind::Vectorscope => (&[0.5], &[0.5]),
        ScopeKind::Histogram => (&[], &[0.25, 0.5, 0.75]),
    }
}

/// Where the vectorscope marks pure colours at 75%.
pub(crate) const HUES: &[(&str, [f32; 3])] = &[
    ("R", [0.75, 0., 0.]), ("Mg", [0.75, 0., 0.75]), ("B", [0., 0., 0.75]),
    ("Cy", [0., 0.75, 0.75]), ("G", [0., 0.75, 0.]), ("Yl", [0.75, 0.75, 0.]),
];

fn scope_guides(kind: Scope) -> gpui::Div {
    let mut guides = div().absolute().inset_0();
    let (horizontal, vertical) = scope_lines(plot_kind(kind));
    for &y in horizontal {
        guides = guides.child(div().absolute().left_0().top(gpui::relative(y)).w_full().h(px(1.)).bg(rgb(0x353535)));
    }
    for &x in vertical {
        guides = guides.child(div().absolute().top_0().left(gpui::relative(x)).h_full().w(px(1.)).bg(rgb(0x353535)));
    }
    if kind == Scope::Vector {
        for &(label, [r, g, b]) in HUES {
            let (x, y) = plastic_render::export::scopes::vector_position(
                r, b, plastic_render::export::scopes::scope_luma(r, g, b),
            );
            guides = guides.child(flex_row().absolute().left(gpui::relative(x)).top(gpui::relative(y))
                .mt(px(-5.)).ml(px(-2.)).h(px(10.)).gap(px(2.))
                .text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY))
                .child(div().size(px(4.)).border_1().border_color(rgb(0x777777))).child(label));
        }
    }
    guides
}

#[derive(Default)]
struct ScopeState {
    open: bool,
    kind: Scope,
    plot: Option<ScopePlot>,
}

struct ScopePlot {
    source: gpui::ImageId,
    kind: Scope,
    sampled_at: std::time::Instant,
    image: Arc<gpui::RenderImage>,
}

impl ScopePlot {
    fn needs_sample(
        cached: Option<&Self>, source: gpui::ImageId, kind: Scope,
        playing: bool, now: std::time::Instant,
    ) -> bool {
        cached.is_none_or(|plot| {
            plot.kind != kind || (plot.source != source
                && (!playing || now.duration_since(plot.sampled_at) >= SCOPE_INTERVAL))
        })
    }

    fn sample(source: &gpui::RenderImage, kind: Scope, sampled_at: std::time::Instant) -> Self {
        let size = source.size(0);
        let bins = scope_data(kind, source.as_bytes(0).unwrap_or_default(),
            u32::from(size.width) as usize, u32::from(size.height) as usize);
        let peak = bins.iter().flatten().copied().max().unwrap_or(0).max(1) as f32;
        let pixels = bins.into_iter().flat_map(|counts| {
            let [r, g, b] = counts.map(|n| (230. * (n as f32 / peak).sqrt()) as u8);
            [b, g, r, if counts == [0; 3] { 0 } else { 255 }]
        }).collect();
        let pixels = image::RgbaImage::from_raw(SCOPE_W as u32, SCOPE_H as u32, pixels)
            .expect("scope raster has one pixel per bin");
        Self {
            source: source.id,
            kind,
            sampled_at,
            image: Arc::new(gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)])),
        }
    }
}

impl ScopeState {
    fn discard_plot(&mut self, window: &mut Window) {
        if let Some(plot) = self.plot.take() {
            let _ = window.drop_image(plot.image);
        }
    }
}

#[derive(gpui::IntoElement)]
pub(crate) struct ColorScopes {
    pub image: Option<Arc<gpui::RenderImage>>,
    pub playing: bool,
    pub measure: crate::chrome::Measured,
}

impl gpui::RenderOnce for ColorScopes {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        self.draw("inspector-color-scopes", false, window, cx)
    }
}

/// The scopes in the viewer's dock: always open, with state of its own.
#[derive(gpui::IntoElement)]
pub(crate) struct DockedScopes(pub ColorScopes);

impl gpui::RenderOnce for DockedScopes {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        self.0.draw("viewer-color-scopes", true, window, cx)
    }
}

impl ColorScopes {
    fn draw(self, key: &'static str, docked: bool, window: &mut Window, cx: &mut gpui::App) -> gpui::Div {
        let state = window.use_keyed_state(key, cx, |window, cx| {
            window.observe_release(&cx.entity(), cx, |scope: &mut ScopeState, window, _| {
                scope.discard_plot(window);
            }).detach();
            ScopeState::default()
        });
        let open = docked || state.read(cx).open;
        let kind = state.read(cx).kind;
        let name = |id: &str| if docked { format!("dock_{id}") } else { id.to_owned() };
        let mut body = div().flex().flex_col().gap(px(t::XS));
        if !docked {
            body = body.child(self.measure.action(t::keyboard_button(crate::panels::button(
                "scope-toggle", if open { "Hide scopes" } else { "Show scopes" })),
                "colour_scope_toggle", {
                    let state = state.clone();
                    move |window, cx| state.update(cx, |scope, cx| {
                        scope.open = !scope.open;
                        if !scope.open { scope.discard_plot(window); }
                        cx.notify();
                    })
                }));
        }
        if !open {
            return body;
        }
        let mut choices = flex_row().flex_wrap().gap(px(t::XS));
        for (id, label, next) in [
            ("scope_waveform", "Waveform", Scope::Waveform), ("scope_parade", "Parade", Scope::Parade),
            ("scope_vector", "Vector", Scope::Vector), ("scope_histogram", "Histogram", Scope::Histogram),
        ] {
            let state = state.clone();
            let button = t::keyboard_button(crate::panels::button(id, label))
                .when(kind == next, |btn| btn.bg(rgb(t::ACCENT)));
            choices = choices.child(self.measure.action(button, name(id), move |_, cx| {
                state.update(cx, |scope, cx| { scope.kind = next; cx.notify(); });
            }));
        }
        body = body.child(choices);
        let Some(picture) = self.image else {
            return body.child("Waiting for a rendered frame");
        };
        let now = std::time::Instant::now();
        if ScopePlot::needs_sample(state.read(cx).plot.as_ref(), picture.id, kind, self.playing, now) {
            state.update(cx, |scope, _| {
                scope.discard_plot(window);
                scope.plot = Some(ScopePlot::sample(&picture, kind, now));
            });
        }
        let raster = state.read(cx).plot.as_ref().expect("scope plot sampled").image.clone();
        body.child(div().relative().h(px(if docked { 160. } else { 112. })).bg(rgb(t::SUNKEN))
            .child(scope_guides(kind))
            .child(self.measure.mark(name("colour_scope_plot")))
            .child(self.measure.mark(name(match kind {
                Scope::Waveform => "scope_plot_waveform", Scope::Parade => "scope_plot_parade",
                Scope::Vector => "scope_plot_vector", Scope::Histogram => "scope_plot_histogram",
            })))
            .child(div().absolute().left_0().top_0().h_full().w(px(1.))
                .child(self.measure.mark(name("scope_plot_left"))))
            .child(gpui::canvas(|_, _, _| (), move |bounds, (), window, _| {
                let _ = window.paint_image(bounds, Default::default(), raster, 0, false);
            }).size_full()))
    }
}

pub(crate) struct NumericInput {
    item: String,
    field: Field,
    buffer: TextField,
}

pub(crate) struct SliderDrag {
    item: String,
    field: Field,
    left: f32,
    travel: f32,
    value: f64,
}

impl NumericInput {
    fn key(&mut self, key: &gpui::Keystroke, paste: impl FnOnce() -> Option<String>) -> FieldKey {
        let m = &key.modifiers;
        if !m.platform && !m.control && !matches!(key.key.as_str(), "enter" | "escape" | "space")
            && key.key_char.as_deref().is_some_and(|text| !text.chars().all(|c| {
                c.is_ascii_digit() || ".,-+eE".contains(c) || self.field.unit().contains(c)
            }))
        {
            return FieldKey::Ignored;
        }
        self.buffer.key(key, paste)
    }
}

impl Field {
    pub(crate) fn for_title_selection(mut self, batch: bool) -> Self {
        if !batch {
            match self.path {
                ["style", "shadow_blur"] => self.max = SINGLE_TITLE_SHADOW_BLUR_MAX,
                ["style", "shadow_x" | "shadow_y"] => {
                    self.min = -f64::from(f32::MAX);
                    self.max = f64::from(f32::MAX);
                }
                _ => {}
            }
        }
        self
    }

    pub(crate) fn fraction_as_percent(self) -> bool {
        matches!(self.label, "Opacity" | "Background opacity" | "Scale" | "LUT intensity" | "Strength"
            | "Tolerance" | "Softness" | "Spill" | "Low" | "High" | "Centre X" | "Centre Y" | "Width" | "Height"
            | "Copy opacity" | "Roundness" | "Denoise" | "Sharpen" | "Deflicker" | "Shutter" | "De-ess")
            || matches!(self.path, ["effects", _, "intensity" | "softness" | "threshold"]
                | ["effects", "vignette", "radius"] | ["effects", "paper-cutout", "roughness" | "shift"])
    }

    pub(crate) fn unit(self) -> &'static str {
        if self.fraction_as_percent() { return "%"; }
        match self.label {
            "Volume" => "%",
            "Rotate" | "Blur angle" | "Light angle" | "Tilt X" | "Tilt Y" | "Shake turn" => "°",
            "Max zoom" | "Zoom level" | "Box scale" | "Speed" | "Average" => "×",
            "X" | "Y" | "Corner radius" | "Letter spacing" | "Outline width" | "Shadow blur" | "Shadow X" | "Shadow Y"
                | "Feather" | "Expand" | "Blur" | "Shake" | "Sharpen radius" | "Blur length" | "Distance" | "Thickness" | "Glow radius"
                | "TL X" | "TL Y" | "TR X" | "TR Y" | "BR X" | "BR Y" | "BL X" | "BL Y" => " px",
            "Fade in" | "Fade out" | "Entry Duration" | "Exit Duration" | "Duration" | "Delay"
                | "Attack" | "Release" | "Hold" | "Copy delay" | "Stops after" => " s",
            "Frequency" => " Hz",
            "Band gain" | "Duck by" | "Threshold" => " dB",
            _ => "",
        }
    }

    pub(crate) fn present(self, value: f64) -> (String, &'static str) {
        let text = match self.label {
            _ if self.fraction_as_percent() => format!("{:.1}", value * 100.),
            "Volume" | "Rotate" => format!("{value:.1}"),
            "Fade in" | "Fade out" => format!("{value:.3}"),
            "Frequency" => format!("{value:.0}"),
            _ => format!("{value:.2}"),
        };
        (text, self.unit())
    }

    fn stepped(self) -> bool {
        matches!(self.path, ["effects", ..] | ["look", "color", "lut", "intensity"])
    }

    /// The distance between two values that `quantize` keeps apart.
    pub(crate) fn grid(self) -> f64 {
        if self.stepped() { return self.step; }
        // The single-title slider snaps to pixels. The batch field accepts fractions.
        if self.path == ["style", "shadow_blur"] && self.max == SINGLE_TITLE_SHADOW_BLUR_MAX { 1. } else { 0.001 }
    }

    pub(crate) fn quantize(self, value: f64) -> f64 {
        if self.stepped() {
            return (self.min + ((value - self.min) / self.step).round() * self.step).clamp(self.min, self.max);
        }
        let precision = self.grid().recip().round();
        ((value.clamp(self.min, self.max) * precision).round() / precision).clamp(self.min, self.max)
    }

    pub(crate) fn parse(self, input: &str) -> Option<f64> {
        let input = input.trim();
        let input = input.strip_suffix(self.unit().trim()).unwrap_or(input).trim();
        let value: f64 = if input.contains(',') && !input.contains('.') {
            input.replace(',', ".").parse().ok()?
        } else {
            input.parse().ok()?
        };
        value.is_finite().then(|| {
            self.quantize(if self.fraction_as_percent() {
                value / 100.
            } else {
                value
            })
        })
    }

    fn slider_value(self, fraction: f32) -> f64 {
        if self.max <= self.min {
            return self.min;
        }
        let fraction = f64::from(fraction.clamp(0., 1.));
        let value = if self.label == "Scale" {
            self.min * (self.max / self.min).powf(fraction)
        } else {
            self.min + fraction * (self.max - self.min)
        };
        self.quantize(value)
    }

    pub(crate) fn slider_fraction(self, value: f64) -> f32 {
        if self.max <= self.min {
            return 0.;
        }
        let value = value.clamp(self.min, self.max);
        if self.label == "Scale" {
            ((value / self.min).ln() / (self.max / self.min).ln()) as f32
        } else {
            ((value - self.min) / (self.max - self.min)) as f32
        }
    }

    pub(crate) fn offset(self, steps: f64) -> f64 {
        self.quantize(self.value + self.step * steps)
    }

    pub(crate) fn patch(self, value: f64) -> serde_json::Value {
        let value = if self.label == "Volume" {
            // Both clip kinds store volume as a whole percent (u16).
            serde_json::json!(value.round() as u16)
        } else if self.label == "Copies" {
            serde_json::json!(value.round() as u8)
        } else if matches!(self.label, "Fade in" | "Fade out") {
            if value <= 0. {
                let easing = if self.label == "Fade in" { "fade_in_easing" } else { "fade_out_easing" };
                let mut patch = nested(self.path, serde_json::Value::Null);
                patch[self.path[0]][easing] = serde_json::json!(plastic_core::model::Easing::default());
                return patch;
            }
            serde_json::json!(plastic_core::time::Time::from_secs_ms(value))
        } else {
            serde_json::json!(value)
        };
        nested(self.path, value)
    }
}

#[cfg(test)]
#[test]
fn u6b_title_shadow_accepts_large_signed_offsets_only_for_one_title() {
    let mut project = crate::panels::u1_inspector_color::fixture(serde_json::json!([{
        "id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,
        "items":[{"id":"title","name":"Title","type":"text","text":"A title","start":0,
            "end":plastic_core::time::Time::from_millis(2000),
            "look":plastic_core::model::Look::default(),"style":{"shadow_color":"#ff0000"}}]
    }]), serde_json::json!({}));
    for (label, typed, limit) in [("Shadow X", "-162.5 px", -50.), ("Shadow Y", "325 px", 50.)] {
        let item = &project.tracks[0].items[0];
        let field = fields_of(item).into_iter().find(|field| field.label == label).unwrap();
        assert_eq!(field.for_title_selection(true).parse(typed), Some(limit));
        let value = field.for_title_selection(false).parse(typed).unwrap();
        let set = nested(field.path, serde_json::json!(value));
        let op = Op::Patch { item: item.id.clone(), set };
        ops::apply(&mut project, &op).unwrap();
    }
    let Content::Text { style, .. } = &project.tracks[0].items[0].content else { panic!("expected title") };
    assert_eq!((style.shadow_x, style.shadow_y), (-162.5, 325.));
    assert_eq!(style.shadow_color.as_deref(), Some("#ff0000"));
}

pub(crate) fn value_button(
    id: impl Into<gpui::ElementId>,
    content: impl IntoElement,
    mono: gpui::SharedString,
) -> gpui::Stateful<gpui::Div> {
    t::keyboard_button(
        flex_row()
            .id(id)
            .flex_none()
            .justify_end()
            .h(px(23.))
            .w(t::ui(t::VALUE_W))
            .px(px(t::MD))
            .rounded(px(t::SM))
            .bg(rgb(t::SUNKEN))
            .hover(|s| s.bg(rgb(t::ELEVATED)))
            .cursor_pointer()
            .font_family(mono)
            .text_size(t::ui(t::UI))
            .child(content),
    )
}

impl Preview {
    pub(crate) fn anchor_control(&self, item: &Item, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let look = crate::panels::look_of(item)?;
        let current = look.anchor.unwrap_or_default();
        let locked = editing::track_locked(&self.project, &item.id) || self.selection.len() != 1;
        let current_label = (0..9).find(|&index| anchor_choice(index) == current)
            .map_or("Custom", |index| ANCHOR_LABELS[index]);
        let mut control = flex_row().pt(px(t::MD)).justify_between().items_start()
            .child(div().flex().flex_col().gap(px(t::XS))
                .child(crate::chrome::section_heading("Anchor point"))
                .child(crate::chrome::meta_text(current_label)));
        let mut grid = div().flex().flex_col().gap(px(t::XS));
        for (row, labels) in ANCHOR_LABELS.as_chunks::<3>().0.iter().enumerate() {
            let mut line = flex_row().gap(px(t::XS));
            for (column, &label) in labels.iter().enumerate() {
                let index = row * 3 + column;
                let anchor = anchor_choice(index);
                let id = item.id.clone();
                let button = div().id(("anchor", index)).size(px(28.)).flex_none().flex()
                    .items_center().justify_center().rounded(px(t::SM))
                    .bg(rgb(t::SUNKEN)).cursor_pointer().tooltip(t::tip(label))
                    .hover(|button| button.bg(rgb(t::RAISED)))
                    .child(div().size(px(7.)).rounded_full()
                        .bg(rgb(if current == anchor { t::INTERACTION } else { t::TERTIARY })));
                line = line.child(if locked { button.opacity(0.45) } else {
                    self.chrome.measured.editor_action(t::keyboard_button(button)
                        .when(current == anchor, |b| b.bg(rgb(t::INTERACTION_TINT)).border_color(rgb(t::SELECTION))),
                        format!("transform_anchor_{index}"), cx,
                        move |this, _, cx| {
                            if this.selected.as_deref() == Some(id.as_str())
                                && this.selection.len() == 1 && !editing::track_locked(&this.project, &id)
                            {
                                this.edit_inspector_property(&id, &["look", "anchor"], serde_json::json!({"look":{"anchor":anchor}}));
                                cx.notify();
                            }
                        })
                });
            }
            grid = grid.child(line);
        }
        control = control.child(grid);
        Some(control)
    }

    fn inspector_property_edit(
        &self, id: &str, path: &[&str], set: serde_json::Value,
    ) -> Op {
        let at = self.playhead();
        crate::keyed_edit::fx_op(&self.project, &self.selection, id, path, &set, at)
            .unwrap_or_else(|| crate::keyed_edit::keyed_op(&self.project, self.base_property_edit(id, path, set), at))
    }

    fn base_property_edit(
        &self, id: &str, path: &[&str], set: serde_json::Value,
    ) -> Op {
        base_property_edit(&self.project, &self.selection, id, path, set)
    }

    pub(crate) fn edit_inspector_property(&mut self, id: &str, path: &[&str], set: serde_json::Value) {
        if let Some(hold) = crate::fx_sound::hold_value(path, &set) {
            self.fx.hold = hold;
            return;
        }
        if path == crate::fx_sound::RATE {
            if let Some(rate) = set["editor"]["speedRate"].as_f64() { self.set_speed(crate::fx_sound::Pace::Constant(rate as f32)); }
            return;
        }
        let at = self.playhead();
        if self.selected_item().filter(|item| item.id == id).is_some_and(|item| {
            crate::keyed_edit::animated_at(item, path).is_some() && !(item.start <= at && at < item.end)
        }) {
            self.note = Some(crate::keyed_edit::OUTSIDE.into());
            return;
        }
        let op = self.inspector_property_edit(id, path, set);
        let keep_selection = matches!(op, Op::Batch { .. });
        self.edit_with_selection(op, keep_selection);
    }

    pub(crate) fn slider_events(&self, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        gpui::canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let mover = entity.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture
                        && let Some(entity) = mover.upgrade()
                    {
                        entity.update(cx, |this, cx| {
                            this.move_slider(f32::from(ev.position.x));
                            cx.notify();
                        });
                    }
                });
                let release = entity.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture
                        && ev.button == MouseButton::Left
                        && let Some(entity) = release.upgrade()
                    {
                        entity.update(cx, |this, cx| {
                            this.move_slider(f32::from(ev.position.x));
                            this.finish_slider(true);
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(crate) fn numeric_row(
        &self,
        item: &Item,
        field: Field,
        id: &'static str,
        slider: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let measure = &self.chrome.measured;
        // Read-only projects show values without edit controls, like locked tracks.
        let locked = editing::track_locked(&self.project, &item.id) || self.read_only();
        let value = self
            .slider_drag
            .as_ref()
            .filter(|drag| drag.field.path == field.path && drag.item == item.id)
            .map_or(field.value, |drag| drag.value);
        let (shown, unit) = field.present(value);
        let unit_in_label = unit.starts_with(' ');
        let label = if unit_in_label { format!("{} ({})", field.label, unit.trim()) }
            else { field.label.to_owned() };
        let display = format!("{}{}", shown.trim_end_matches(".0"), if unit_in_label { "" } else { unit });
        let edit = self
            .numeric_input
            .as_ref()
            .filter(|input| input.item == item.id && input.field.path == field.path);
        let mut line = flex_row().h(px(32.)).gap(px(t::MD)).child(
            div()
                .w(px(72.))
                .flex_none()
                .line_height(t::ui(13.))
                .text_color(rgb(t::SECONDARY))
                .child(label),
        );
        if crate::keyed_edit::animated_at(item, field.path).is_some() {
            line = line.child(div().id(gpui::SharedString::from(format!("{id}_animated"))).flex_none()
                .tooltip(t::tip("Animated. Changes add a keyframe at the playhead."))
                .child(crate::w2_keyframe_lanes::diamond(rgb(t::SELECTION))));
        }
        if locked {
            return line.child(div().flex_1()).child(
                crate::chrome::number(&self.chrome.fonts.mono, t::VALUE_W, display),
            );
        }
        let slider_control = slider.then(|| {
            let fraction = field.slider_fraction(value);
            let slider_id = format!("{id}_slider");
            let measured_id = slider_id.clone();
            let item = item.id.clone();
            measure
                    .target(
                        div()
                            .id(gpui::SharedString::from(slider_id.clone()))
                            .flex_1()
                            .min_w(px(0.))
                            .h(px(32.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .tooltip(t::tip(format!("Drag to adjust {}", field.label)))
                            .child(div().mx(px(SLIDER_INSET)).relative().h(px(3.)).flex_1()
                                .rounded_full().bg(rgb(t::FIELD_EDGE))
                                .child(div().w(gpui::relative(fraction)).h_full().rounded_full().bg(rgb(t::SELECTION)))
                                .child(div().absolute().right_0().top_0().size(px(0.))
                                    .child(measure.mark(format!("{slider_id}_max"))))
                                .child(div().absolute().left(gpui::relative(fraction)).ml(px(-4.))
                                    .top(px(-2.5)).size(px(8.)).rounded_full().bg(rgb(t::WHITE)))),
                        slider_id,
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            if let Some(bounds) = this.chrome.measured.bounds(&measured_id) {
                                this.numeric_input = None;
                                window.focus(&this.focus);
                                this.slider_drag = Some(SliderDrag {
                                    item: item.clone(),
                                    field,
                                    left: f32::from(bounds.origin.x) + SLIDER_INSET,
                                    travel: (f32::from(bounds.size.width) - 2. * SLIDER_INSET).max(1.),
                                    value: field.value,
                                });
                                this.move_slider(f32::from(ev.position.x));
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }),
                    )
        });
        line = line.children(slider_control).when(!slider, |row| row.child(div().flex_1()));
        let stepper = |increase| {
            let (name, icon, action, delta) = if increase {
                ("increase", Icon::Plus, "Increase", 1.)
            } else {
                ("decrease", Icon::Minus, "Decrease", -1.)
            };
            let target = if let Some(n) = id.strip_prefix("colour_") {
                format!("colour_{name}_{n}")
            } else {
                format!("{id}_{name}")
            };
            let item = item.id.clone();
            let button = t::keyboard_button(t::icon_control(
                gpui::SharedString::from(target.clone()), icon, false,
            )).tooltip(t::tip(format!("{action} {}", field.label))).w(t::ui(STEPPER_W)).h(px(15.));
            let edit = move |this: &mut Preview, _: &mut Window, cx: &mut Context<Preview>| {
                this.edit_inspector_property(&item, field.path, field.patch(field.offset(delta)));
                cx.notify();
            };
            if let Some(id) = measured_stepper(id, increase).map(str::to_owned)
                .or_else(|| id.starts_with("fx_").then(|| target.clone()))
            {
                measure.editor_action(button, id, cx, edit)
            } else {
                measure.target(button, target).on_click(cx.listener(move |this, _, window, cx| edit(this, window, cx)))
            }
        };
        let item_id = item.id.clone();
        let content = edit.map_or_else(
            || div().min_w(px(0.)).truncate().child(display),
            |input| crate::chat::field_text(&input.buffer, true, ""),
        );
        line.child(
            flex_row()
                .gap_0()
                .flex_none()
                .w(t::ui(t::VALUE_W))
                .rounded(px(t::SM))
                .bg(rgb(t::SUNKEN))
                .child(
                    measure
                        .target(
                            value_button(
                                gpui::SharedString::from(format!("{id}_value")),
                                content,
                                self.chrome.fonts.mono.clone(),
                            )
                            .w(t::ui(t::VALUE_W - STEPPER_W)).px(px(3.)).text_size(t::ui(t::META))
                            .border_color(rgb(t::FIELD_EDGE))
                            .when(edit.is_some(), t::focus_ring)
                            .tooltip(t::tip(format!("{}: {shown}{unit} · Click to edit", field.label))),
                            format!("{id}_value"),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.numeric_input.as_ref().is_none_or(|input| {
                                input.field.path != field.path || input.item != item_id
                            }) {
                                this.numeric_input = Some(NumericInput {
                                    item: item_id.clone(),
                                    field,
                                    buffer: TextField::new(&shown, false),
                                });
                            }
                            window.focus(&this.focus);
                            cx.notify();
                        }))
                        .when(edit.is_some(), |b| {
                            b.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.numeric_input = None;
                                cx.notify();
                            }))
                        }),
                )
                .child(div().flex().flex_col().flex_none().child(stepper(true)).child(stepper(false))),
        )
    }

    pub(crate) fn numeric_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(input) = &mut self.numeric_input else {
            return false;
        };
        let m = &key.modifiers;
        if input.item != self.selected.as_deref().unwrap_or_default()
            || key.key == "tab"
            || (m.platform && key.key == "s")
            || (!m.modified() && matches!(key.key.as_str(), "space" | "s"))
        {
            self.numeric_input = None;
            return false;
        }
        match input.key(key, || crate::text_commands::paste(cx)) {
            FieldKey::Commit => {
                if let Some(value) = input.field.parse(&input.buffer.text) {
                    let item = input.item.clone();
                    let field = input.field;
                    self.numeric_input = None;
                    self.edit_inspector_property(&item, field.path, field.patch(value));
                } else {
                    self.note = Some(format!("Enter a number for {}.", input.field.label));
                }
            }
            FieldKey::Cancel => self.numeric_input = None,
            FieldKey::Copy(text) => crate::text_commands::copy(cx, text),
            FieldKey::Ignored if m.platform && matches!(key.key.as_str(), "z" | "a" | "c" | "x" | "v") => {}
            FieldKey::Ignored => {
                self.numeric_input = None;
                return false;
            }
            _ => {}
        }
        true
    }

    pub(crate) fn move_slider(&mut self, x: f32) {
        if !x.is_finite() {
            return;
        }
        let Some(drag) = &mut self.slider_drag else {
            return;
        };
        let value = drag.field.slider_value((x - drag.left) / drag.travel);
        if value != drag.value {
            drag.value = value;
            let (item, field) = (drag.item.clone(), drag.field);
            self.show_draft_edit(&self.inspector_property_edit(&item, field.path, field.patch(value)));
        }
    }

    pub(crate) fn finish_slider(&mut self, apply: bool) {
        if let Some(drag) = self.slider_drag.take() {
            self.drop_draft();
            if apply && drag.value != drag.field.value {
                self.edit_inspector_property(&drag.item, drag.field.path, drag.field.patch(drag.value));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_numeric_draft_does_not_consume_editor_shortcuts() {
        use gpui::{Keystroke, Modifiers};
        let mut input = NumericInput {
            item: "clip".into(),
            field: Field { label: "X", value: 22., step: 1., min: -100., max: 100., path: &[] },
            buffer: TextField::new("22", false),
        };
        for (key, text, modifiers) in [
            ("b", Some("b"), Modifiers::default()),
            ("m", Some("m"), Modifiers::default()),
            ("d", None, Modifiers { platform: true, ..Default::default() }),
        ] {
            assert!(matches!(input.key(&Keystroke { key: key.into(), key_char: text.map(str::to_owned), modifiers }, || None), FieldKey::Ignored));
            assert_eq!(input.buffer.text, "22");
        }
        let number = Keystroke { key: "7".into(), key_char: Some("7".into()), modifiers: Default::default() };
        assert!(matches!(input.key(&number, || None), FieldKey::Edited));
        assert_eq!(input.field.parse(&input.buffer.text), Some(7.));
    }

    #[test]
    fn slider_maps_pointer_and_typed_percent_to_the_same_opacity_patch() {
        let opacity = Field {
            label: "Opacity",
            value: 1.,
            step: 0.05,
            min: 0.,
            max: 1.,
            path: &["look", "opacity"],
        };
        assert_eq!(
            opacity.patch(opacity.slider_value(0.375)),
            serde_json::json!({"look":{"opacity":0.375}})
        );
        assert_eq!(opacity.parse("37.5%"), Some(0.375));
        assert_eq!(opacity.parse("37,5 %"), Some(0.375));
        assert_eq!(opacity.parse("150"), Some(1.));
        assert_eq!(opacity.parse("-10%"), Some(0.));
        assert_eq!(opacity.parse("NaN"), None);
        assert_eq!(opacity.parse("inf%"), None);
        assert_eq!(opacity.parse("1,2.3%"), None);
        assert_eq!(opacity.parse("37px"), None);
    }

    #[test]
    fn volume_controls_write_whole_percent_for_video_and_audio() {
        for property in ["audio", "gain"] {
            let path = if property == "audio" { &["audio", "volume"] } else { &["gain", "volume"] };
            let field = Field { label: "Volume", value: 100., step: 5., min: 0., max: 200., path };
            for (value, expected) in [(field.offset(1.), 105), (field.parse("65.6%").unwrap(), 66)] {
                let gain: plastic_core::model::Gain =
                    serde_json::from_value(field.patch(value)[property].clone()).unwrap();
                assert_eq!(gain.volume, expected);
            }
        }
    }

    #[test]
    fn scale_reserves_most_of_its_left_half_for_subtle_changes() {
        let scale = Field {
            label: "Scale",
            value: 1.,
            step: 0.05,
            min: 0.05,
            max: 10.,
            path: &[],
        };
        assert_eq!(scale.slider_value(-0.1), 0.05);
        assert_eq!(scale.slider_value(0.5), 0.707);
        assert_eq!(scale.slider_value(1.2), 10.);
        assert_eq!(scale.parse("125"), Some(1.25));
    }

    #[test]
    fn zero_length_fade_slider_has_a_finite_fixed_range() {
        let item: Item = serde_json::from_value(serde_json::json!({
            "id": "empty", "name": "Empty", "type": "audio", "media": "audio",
            "start": 0, "end": 0, "src_in": 0, "gain": {"volume": 100}
        })).unwrap();
        let fade = crate::fields_of(&item).into_iter().find(|f| f.label == "Fade in").unwrap();
        assert_eq!(fade.parse("1"), Some(0.));
        assert_eq!(fade.offset(1.), 0.);
        assert_eq!(fade.slider_fraction(fade.value), 0.);
        assert_eq!(fade.slider_value(0.5), 0.);
        assert_eq!(fade.slider_value(f32::NAN), 0.);
    }
}

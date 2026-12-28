//! The picture: where each item is drawn, on-canvas move / scale / crop, and inline text editing.
use super::*;
use crate::theme as t;
use editing::{FieldKey, TextField};
use gpui::{Bounds, Pixels, Point};
use plastic_core::model::{Content, Item, Look, MediaKind};
use plastic_core::motion;
use plastic_core::plan::{Source, plan_frame};
use plastic_render::caption::{CaptionInput, CaptionPainter};
use plastic_render::text::{TextPaintOptions, TextPainter};

/// A drawn box in preview canvas pixels: centre and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn contains(&self, x: f32, y: f32) -> bool {
        (x - self.cx).abs() <= self.w / 2. && (y - self.cy).abs() <= self.h / 2.
    }
}

/// One visual item on the current frame. `full` is the quad before cropping; `rect` what shows.
pub struct Placed {
    pub id: String,
    pub full: Rect,
    pub rect: Rect,
    /// Text title or caption: double-click edits it inline.
    pub text: bool,
    /// Has a transform the canvas can drag (captions do not).
    pub movable: bool,
    /// Font size on the canvas for a text title, in canvas pixels.
    pub font: Option<f32>,
    pub(crate) axes: u6d_crop::Axes,
}

pub struct Painters {
    text: TextPainter,
    caption: CaptionPainter,
}

impl Painters {
    pub fn new() -> Self {
        Self { text: TextPainter::new(), caption: CaptionPainter::new() }
    }
}

fn transformed_bounds(center: (f32, f32), size: (f32, f32), anim: motion::Animated, look: &Look) -> (Rect, Rect) {
    let size = (size.0 * anim.stretch[0], size.1 * anim.stretch[1]);
    let (sin, cos) = anim.rotation.to_radians().sin_cos();
    let map = |x: f32, y: f32| {
        let x = x * anim.scale * if look.transform.flip_x { -1. } else { 1. };
        let y = y * anim.scale;
        (x * cos - y * sin, x * sin + y * cos)
    };
    let anchor = look.anchor.unwrap_or_default();
    let pivot = (anchor.x * size.0, anchor.y * size.1);
    let mapped = map(pivot.0, pivot.1);
    let full = Rect {
        cx: center.0 + pivot.0 - mapped.0,
        cy: center.1 + pivot.1 - mapped.1,
        w: (size.0 * anim.scale).abs(),
        h: (size.1 * anim.scale).abs(),
    };
    let c = &anim.crop;
    let shift = map(size.0 * (c.left - c.right) / 200., size.1 * (c.top - c.bottom) / 200.);
    let w = full.w * (1. - (c.left + c.right) / 100.);
    let h = full.h * (1. - (c.top + c.bottom) / 100.);
    let rect = Rect { cx: full.cx + shift.0, cy: full.cy + shift.1,
        w: (w * cos.abs() + h * sin.abs()).max(1.), h: (w * sin.abs() + h * cos.abs()).max(1.) };
    (full, rect)
}

#[test]
fn u6d_anchor_places_the_cropped_selection_around_the_fixed_pivot() {
    let look = Look {
        anchor: Some(crate::inspector_control::anchor_choice(0)),
        transform: plastic_core::model::Transform { scale: 2., rotation: 90., flip_x: true, ..Default::default() },
        crop: plastic_core::model::Crop { left: 25., ..Default::default() },
        ..Look::default()
    };
    let anim = motion::animate(&look, plastic_core::time::Time::ZERO);
    let (full, bounds) = transformed_bounds((200., 150.), (100., 60.), anim, &look);
    // The uncropped upper left remains at (150, 120). Flipping then turning
    // clockwise puts the cropped left edge 50 px above that point.
    let near = |v: f32, expected: f32| assert!((v - expected).abs() < 0.002, "{v} ≠ {expected}");
    near(full.cx, 90.);
    near(full.cy, 20.);
    near(bounds.cx, 90.);
    near(bounds.cy, -5.);
    near(bounds.w, 120.);
    near(bounds.h, 150.);
}

/// Where items sit at frame `k`, bottom layer first.
pub fn placed(project: &Project, k: u64, painters: &mut Painters) -> Vec<Placed> {
    let (width, height) = u6d_aspect::raster(&project.canvas);
    let (cw, ch) = (width as f32, height as f32);
    let design = ch / 1080.;
    let mut out = Vec::new();
    for layer in plan_frame(project, k).into_iter().filter(|layer| !layer.echo) {
        let look = layer.look.cloned().unwrap_or_default();
        let anim = motion::animate(&look, layer.local);
        let center = (cw / 2. + anim.x * design, ch / 2. + anim.y * design);
        let media_size = |m: &str| match project.media.get(m).map(|m| &m.kind) {
            Some(MediaKind::Video { width, height, .. })
            | Some(MediaKind::Image { width, height })
            | Some(MediaKind::Code { width, height, .. }) => Some((*width as f32, *height as f32)),
            _ => None,
        };
        let (size, text, font) = match &layer.source {
            Source::Video { media, .. } | Source::Image { media } | Source::Code { media, .. } => {
                let Some((sw, sh)) = media_size(media).filter(|(w, h)| *w > 0. && *h > 0.) else {
                    continue;
                };
                let k = (cw / sw).min(ch / sh);
                ((sw * k, sh * k), false, None)
            }
            Source::Text { text, style } => {
                let options = TextPaintOptions {
                    chars: None,
                    box_radius: anim.radius,
                    blur: 0.,
                    border_progress: None,
                    letters: None,
                };
                let r = painters.text.paint(text, style, width, height, options);
                (
                    (r.width as f32, r.height as f32),
                    true,
                    Some(style.font_size * design * anim.scale),
                )
            }
            Source::Caption {
                text,
                style,
                words,
                since_start,
            } => {
                let input = CaptionInput {
                    text,
                    words,
                    style,
                    since_start: *since_start,
                    project_height: project.canvas.height,
                };
                let Some(f) = painters.caption.paint(&input, width, height) else {
                    continue;
                };
                let rect = Rect {
                    cx: cw / 2. + f.x,
                    cy: ch / 2. + f.y,
                    w: f.raster.width as f32 * f.scale,
                    h: f.raster.height as f32 * f.scale,
                };
                out.push(Placed {
                    id: layer.item.id.clone(),
                    full: rect,
                    rect,
                    text: true,
                    movable: false,
                    font: None,
                    axes: u6d_crop::Axes::new(0., false),
                });
                continue;
            }
            _ => continue,
        };
        let (full, rect) = transformed_bounds(center, size, anim, &look);
        out.push(Placed {
            id: layer.item.id.clone(),
            full,
            rect,
            text,
            movable: true,
            font,
            axes: u6d_crop::Axes::new(anim.rotation, look.transform.flip_x),
        });
    }
    out
}

/// What a press on a selected item's frame does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Move,
    Scale,
    /// ⌥ on an edge handle: 0 left, 1 top, 2 right, 3 bottom.
    Crop(usize),
}

const HANDLE: f32 = 9.;
const SELECTION_KNOB: f32 = 8.;
pub(crate) const SNAP: f32 = 6.;
pub(crate) const SCALE: [f32; 2] = [0.05, 10.];

fn selection_knob_axis(center: f32, extent: f32) -> Option<f32> {
    (extent >= SELECTION_KNOB && (-0.5..=extent + 0.5).contains(&center))
        .then(|| (center - SELECTION_KNOB / 2.).clamp(0., extent - SELECTION_KNOB))
}

#[test]
fn selection_knob_fits_the_stage_edge_and_keeps_its_grip() {
    for (x, y, left, top, alt, grip) in [
        (0., 0., 0., 0., false, Grip::Scale),
        (160., 0., 156., 0., true, Grip::Crop(1)),
        (320., 180., 312., 172., false, Grip::Scale),
    ] {
        assert_eq!(selection_knob_axis(x, 320.), Some(left));
        assert_eq!(selection_knob_axis(y, 180.), Some(top));
        let center = (left + SELECTION_KNOB / 2., top + SELECTION_KNOB / 2.);
        assert_eq!(grip_at([0., 0., 320., 180.], center.0, center.1, alt), Some(grip));
    }
    assert_eq!(selection_knob_axis(-16., 320.), None);
}
/// The grip under `(x, y)` (window points) for a frame drawn at `r` (window points: x0, y0, x1, y1).
pub fn grip_at(r: [f32; 4], x: f32, y: f32, alt: bool) -> Option<Grip> {
    let near = |px: f32, py: f32| (x - px).abs() <= HANDLE && (y - py).abs() <= HANDLE;
    let (mx, my) = ((r[0] + r[2]) / 2., (r[1] + r[3]) / 2.);
    if [(r[0], r[1]), (r[2], r[1]), (r[0], r[3]), (r[2], r[3])]
        .iter()
        .any(|&(px, py)| near(px, py))
    {
        return Some(Grip::Scale);
    }
    if alt {
        for (n, (px, py)) in [(r[0], my), (mx, r[1]), (r[2], my), (mx, r[3])]
            .into_iter()
            .enumerate()
        {
            if near(px, py) {
                return Some(Grip::Crop(n));
            }
        }
    }
    (x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]).then_some(Grip::Move)
}

pub struct CanvasDrag {
    pub item: String,
    pub original: Item,
    pub grip: Grip,
    /// Window point of the press, and the same point on the canvas.
    pub origin: (f32, f32),
    pub start: (f32, f32),
    pub look: Look,
    pub full: Rect,
    pub rect: Rect,
    /// Canvas-to-window scale of the picture, per axis.
    pub s: (f32, f32),
    pub raster: (u32, u32),
    crop_axes: Option<u6d_crop::Axes>,
    pub set: Option<serde_json::Value>,
}

fn round3(v: f32) -> f64 {
    (v as f64 * 1000.).round() / 1000.
}

fn item_in<'a>(project: &'a Project, id: &str) -> Option<&'a Item> {
    let (t, i) = ops::find(project, id)?;
    Some(&project.tracks[t].items[i])
}

fn editable_item<'a>(project: &'a Project, id: &str) -> Option<&'a Item> {
    let (t, i) = ops::find(project, id)?;
    (!project.tracks[t].locked).then_some(&project.tracks[t].items[i])
}

fn drag_commit(project: &Project, drag: CanvasDrag) -> Result<Option<Op>> {
    let Some(set) = drag.set else { return Ok(None) };
    anyhow::ensure!(
        item_in(project, &drag.item) == Some(&drag.original),
        "canvas edit refused: its target changed during the drag"
    );
    Ok(Some(Op::Patch {
        item: drag.item,
        set,
    }))
}

/// Snaps a moved box's centre to the frame centre and its edges to the frame edges (canvas pixels).
pub(crate) fn snap_axis(center: f32, half: f32, extent: f32, tolerance: f32) -> f32 {
    for (edge, target) in [
        (center, extent / 2.),
        (center - half, 0.),
        (center + half, extent),
    ] {
        if (edge - target).abs() <= tolerance {
            return center + target - edge;
        }
    }
    center
}

/// The patch a drag to window point `(x, y)` writes: the fields the inspector edits.
pub fn drag_patch(d: &CanvasDrag, x: f32, y: f32) -> Option<serde_json::Value> {
    let (dx, dy) = ((x - d.origin.0) / d.s.0, (y - d.origin.1) / d.s.1);
    if !dx.is_finite() || !dy.is_finite() {
        return None;
    }
    let (width, height) = (d.raster.0 as f32, d.raster.1 as f32);
    let design = height / 1080.;
    let t = &d.look.transform;
    Some(match d.grip {
        Grip::Move => {
            let cx = snap_axis(d.rect.cx + dx, d.rect.w / 2., width, SNAP / d.s.0) - d.rect.cx;
            let cy = snap_axis(d.rect.cy + dy, d.rect.h / 2., height, SNAP / d.s.1) - d.rect.cy;
            let (x, y) = (t.x + cx / design, t.y + cy / design);
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            serde_json::json!({"look":{"transform":{"x": round3(x), "y": round3(y)}}})
        }
        Grip::Scale => {
            // The transform has one uniform scale, so every corner drag keeps the aspect (Shift or not).
            let (ox, oy) = (d.start.0 - d.full.cx, d.start.1 - d.full.cy);
            let (nx, ny) = (ox + dx, oy + dy);
            let ratio = (nx.hypot(ny) / ox.hypot(oy).max(1.)).max(0.01);
            let scale = (t.scale * ratio).clamp(SCALE[0], SCALE[1]);
            if !scale.is_finite() {
                return None;
            }
            serde_json::json!({"look":{"transform":{"scale": round3(scale)}}})
        }
        Grip::Crop(edge) => {
            let c = &d.look.crop;
            let (fx, fy) = (dx / d.full.w.max(1.) * 100., dy / d.full.h.max(1.) * 100.);
            let (name, value, opposite) = match edge {
                0 => ("left", c.left + fx, c.right),
                1 => ("top", c.top + fy, c.bottom),
                2 => ("right", c.right - fx, c.left),
                _ => ("bottom", c.bottom - fy, c.top),
            };
            if !value.is_finite() || !(0. ..=99.).contains(&opposite) {
                return None;
            }
            serde_json::json!({"look":{"crop":{ name: round3(value.clamp(0., 99. - opposite)) }}})
        }
    })
}

pub struct Inline {
    pub item: String,
    /// Item snapshot at edit start; a concurrent project reload must not turn a stale buffer into a write.
    pub original: Item,
    pub field: TextField,
    /// Font size in window points for the caret overlay.
    pub font: f32,
}

impl Inline {
    fn open(project: &Project, id: String, font: Option<f32>, height: f32) -> Option<Self> {
        let item = editable_item(project, &id)?.clone();
        let (text, caption) = match &item.content {
            Content::Text { text, .. } => (text, false),
            Content::Caption { text, .. } => (text, true),
            _ => return None,
        };
        let lines = text.lines().count().max(1) as f32;
        let font = font.unwrap_or(height / lines * 0.6).clamp(9., 200.);
        let field = TextField::new(text, !caption);
        Some(Self {
            item: id,
            original: item,
            field,
            font,
        })
    }

    fn commit(self, project: &Project) -> Result<Option<Op>> {
        let target = item_in(project, &self.item);
        anyhow::ensure!(
            target == Some(&self.original),
            "text edit refused: its target changed while editing"
        );
        anyhow::ensure!(
            !self.field.text.trim().is_empty(),
            "text cannot be empty; edit cancelled"
        );
        Ok(target
            .and_then(|target| text_patch(target, &self.field.text))
            .map(|set| Op::Patch {
                item: self.item,
                set,
            }))
    }
}

pub(crate) fn text_patch(item: &Item, text: &str) -> Option<serde_json::Value> {
    match &item.content {
        Content::Caption { words, .. } => {
            let words = editing::retime_words(words, item.end - item.start, text);
            workflow::word_patch(item, words).ok()
        }
        _ => Some(serde_json::json!({ "text": text })),
    }
}

/// What the picture shows while `text` is typed. Here it may be empty, but an empty text is never saved.
pub(crate) fn text_draft(item: &Item, text: &str) -> Option<serde_json::Value> {
    if text.trim().is_empty() { Some(serde_json::json!({"text": text})) } else { text_patch(item, text) }
}

/// The one clip that "Remove failed clip" may delete for the viewer error `detail` at `frame`.
pub(crate) fn failed_clip(project: &Project, dir: &std::path::Path, frame: u64, detail: &str) -> Option<String> {
    // A graphic's error can come from the machine, and can name the camera file it draws. Neither
    // means a clip is bad, so do not offer to delete one.
    if detail.starts_with("rendering graphic:") || detail.starts_with("preparing graphic:") {
        return None;
    }
    let candidates: std::collections::BTreeSet<_> =
        plan_frame(project, frame).into_iter()
            .filter(|layer| match layer.source {
                Source::Video { media, .. } | Source::Image { media } => {
                    project.media_path(dir, media).is_some_and(|path| {
                        !path.is_file() || detail.contains(path.to_string_lossy().as_ref())
                    })
                }
                _ => false,
            })
            .map(|layer| layer.item.id.clone())
            .collect();
    if candidates.len() == 1 { candidates.into_iter().next() } else { None }
}

impl Preview {
    fn failed_visible_clip(&self) -> Option<String> {
        let (Some(frame), detail) = self.error.as_ref()? else { return None };
        failed_clip(&self.project, &self.dir, *frame, detail)
    }

    fn placed_now(&mut self) -> Vec<Placed> {
        if self.asleep() {
            return Vec::new();
        }
        let mut painters = self.painters.take().unwrap_or_else(|| {
            Box::new(Painters {
                text: TextPainter::new(),
                caption: CaptionPainter::new(),
            })
        });
        let project = self
            .draft
            .clone()
            .unwrap_or_else(|| Arc::new(self.project.clone()));
        let out = placed(&project, self.target, &mut painters);
        self.painters = Some(painters);
        out
    }

    /// The selected item's frame on the current picture, cached per selection, frame and edit.
    pub fn selected_frame(&mut self) -> Option<&Placed> {
        let key = (self.selected.clone()?, self.target, self.generation);
        if self.frame_cache.as_ref().is_none_or(|(k, _)| *k != key) {
            let id = key.0.clone();
            let found = self.placed_now().into_iter().find(|p| p.id == id);
            self.frame_cache = Some((key, found));
        }
        self.frame_cache.as_ref().and_then(|(_, p)| p.as_ref())
    }

    /// Canvas scale and origin for the actual fitted frame, excluding letterbox margins.
    fn picture_view(&self) -> Option<(f32, f32, f32, f32)> {
        let b = self.picture_bounds.get()?;
        let (bx, by, bw, bh) = (
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height),
        );
        let (width, height) = u6d_aspect::raster(&self.project.canvas);
        (bw > 0. && bh > 0.).then(|| (bw / width as f32, bh / height as f32, bx, by))
    }

    fn to_window(&self, r: Rect) -> Option<[f32; 4]> {
        let (sx, sy, ox, oy) = self.picture_view()?;
        Some([
            ox + (r.cx - r.w / 2.) * sx,
            oy + (r.cy - r.h / 2.) * sy,
            ox + (r.cx + r.w / 2.) * sx,
            oy + (r.cy + r.h / 2.) * sy,
        ])
    }

    fn crop_quad(&self, full: Rect, axes: u6d_crop::Axes, crop: plastic_core::model::Crop) -> Option<[Point<Pixels>; 4]> {
        let (sx, sy, ox, oy) = self.picture_view()?;
        Some(axes.border(full.w, full.h, crop).map(|(x, y)|
            gpui::point(px(ox + (full.cx + x) * sx), px(oy + (full.cy + y) * sy))))
    }

    /// The selected item's frame for agents and the GUI proof: centre and size in window points, y up from the bottom.
    pub fn item_frame_json(&mut self, viewport_h: f32) -> serde_json::Value {
        if self.playing.is_some() {
            return serde_json::Value::Null;
        }
        let Some(rect) = self.selected_frame().map(|p| p.rect) else {
            return serde_json::Value::Null;
        };
        match self.to_window(rect) {
            Some(r) => {
                serde_json::json!({"x": (r[0] + r[2]) / 2., "y": viewport_h - (r[1] + r[3]) / 2., "w": r[2] - r[0], "h": r[3] - r[1]})
            }
            None => serde_json::Value::Null,
        }
    }

    /// Shows a not-yet-committed version of the project on the picture.
    pub(crate) fn show_draft(&mut self, id: &str, set: serde_json::Value) {
        self.show_draft_edit(&Op::Patch { item: id.into(), set });
    }

    pub(crate) fn show_draft_edit(&mut self, edit: &Op) {
        let mut draft = self.project.clone();
        if ops::apply(&mut draft, edit).is_ok() {
            let draft = Arc::new(draft);
            self.draft = Some(draft.clone());
            self.send_project(draft);
        }
    }

    pub(crate) fn drop_draft(&mut self) {
        if self.draft.take().is_some() {
            self.send_project(Arc::new(self.project.clone()));
        }
    }

    pub fn picture_down(&mut self, ev: &gpui::MouseDownEvent) {
        if self.visible_picture_playhead().is_none() {
            return;
        }
        let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
        if self.inline.is_some() {
            self.commit_inline();
        }
        let Some((sx, sy, ox, oy)) = self.picture_view() else {
            return;
        };
        let (cx, cy) = ((x - ox) / sx, (y - oy) / sy);
        let raster = u6d_aspect::raster(&self.project.canvas);
        if !(0. ..=raster.0 as f32).contains(&cx) || !(0. ..=raster.1 as f32).contains(&cy) {
            return;
        }
        if ev.click_count >= 2 && self.u6d_crop.is_none() {
            if let Some(p) = self
                .placed_now()
                .into_iter()
                .rev()
                .find(|p| p.text && p.rect.contains(cx, cy))
            {
                self.open_inline(p.id, p.font.map(|f| f * sy), p.rect.h * sy);
            }
            return;
        }
        // The selected item's handles win; otherwise a press selects the topmost item under the pointer.
        let selected = self
            .selected_frame()
            .filter(|p| p.movable)
            .map(|p| (p.id.clone(), p.full, p.rect, p.axes));
        let mut target = selected.and_then(|(id, full, rect, axes)| {
            if let Some(crop) = &self.u6d_crop {
                let edge = crop_edges(self.crop_quad(full, axes, crop.crop)?).iter()
                    .position(|p| (x - f32::from(p.x)).abs() <= HANDLE && (y - f32::from(p.y)).abs() <= HANDLE)?;
                Some((id, full, rect, Grip::Crop(edge), Some(axes)))
            } else {
                let grip = grip_at(self.to_window(rect)?, x, y, ev.modifiers.alt)?;
                Some((id, full, rect, grip, None))
            }
        });
        if self.u6d_crop.is_none() && target.is_none()
            && let Some(p) = self
                .placed_now()
                .into_iter()
                .rev()
                .find(|p| p.rect.contains(cx, cy))
        {
            self.select_item(p.id.clone(), false, false);
            target = p.movable.then_some((p.id, p.full, p.rect, Grip::Move, None));
        }
        let Some((item, full, rect, grip, crop_axes)) = target else {
            return;
        };
        let Some(original) = editable_item(&self.project, &item).cloned() else {
            return;
        };
        let shown = keyed_edit::shown_item(&original, self.playhead());
        let Some(mut look) = panels::look_of(&shown).cloned() else {
            return;
        };
        if let Some(crop) = &self.u6d_crop {
            if crop.original != original { return; }
            look.crop = crop.crop;
        }
        if self.playing.is_some() {
            self.toggle();
        }
        self.canvas_drag = Some(CanvasDrag {
            item,
            original,
            grip,
            origin: (x, y),
            start: (cx, cy),
            look,
            full,
            rect,
            s: (sx, sy),
            raster,
            crop_axes,
            set: None,
        });
    }

    pub fn picture_move(&mut self, position: Point<Pixels>) {
        let Some(d) = &mut self.canvas_drag else {
            return;
        };
        if let Some(crop) = &mut self.u6d_crop && let (Grip::Crop(edge), Some(axes)) = (d.grip, d.crop_axes) {
            let (x, y) = axes.to_source(((f32::from(position.x) - d.origin.0) / d.s.0,
                (f32::from(position.y) - d.origin.1) / d.s.1));
            let (x, y) = (x / d.full.w * 100., y / d.full.h * 100.);
            let before = crop.crop;
            crop.drag(d.look.crop, edge, [x, y, -x, -y][edge]);
            if before != crop.crop {
                let edit = keyed_edit::keyed_op(&self.project, crop.draft(), self.playhead());
                self.show_draft_edit(&edit);
            }
            return;
        }
        let Some(set) = drag_patch(d, f32::from(position.x), f32::from(position.y)) else {
            return;
        };
        if d.set.as_ref() == Some(&set) {
            return;
        }
        d.set = Some(set.clone());
        let edit = Op::Patch { item: d.item.clone(), set };
        self.show_draft_edit(&keyed_edit::keyed_op(&self.project, edit, self.playhead()));
    }

    /// Ends a canvas drag with one undoable patch.
    pub fn picture_up(&mut self) {
        let Some(d) = self.canvas_drag.take() else {
            return;
        };
        if self.u6d_crop.is_some() { return; }
        self.drop_draft();
        match drag_commit(&self.project, d) {
            Ok(Some(op)) => self.edit(keyed_edit::keyed_op(&self.project, op, self.playhead())),
            Ok(None) => {}
            Err(error) => self.note = Some(error.to_string()),
        }
    }

    fn begin_crop(&mut self) {
        if self.prompt.is_some() || self.draft.is_some() || self.editor_modal_open() { return; }
        let Some(selected) = self.selected_frame().filter(|p| !p.text && p.movable) else { return };
        let (id, full) = (selected.id.clone(), selected.full);
        let Some(item) = editable_item(&self.project, &id) else { return };
        let shown = keyed_edit::shown_item(item, self.playhead());
        let Some(look) = panels::look_of(&shown) else { return };
        let edit = u6d_crop::Session::new(item.clone(), look.crop, full.w / full.h);
        self.pause();
        self.canvas_drag = None;
        self.commit_inline();
        self.u6d_crop = Some(edit);
    }

    pub(crate) fn finish_crop(&mut self, apply: bool) {
        let Some(crop) = self.u6d_crop.take() else { return };
        self.canvas_drag = None;
        self.drop_draft();
        match crop.finish(&self.project, apply) {
            Ok(Some(op)) => self.edit(keyed_edit::keyed_op(&self.project, op, self.playhead())),
            Ok(None) => {}
            Err(error) => self.note = Some(error.to_string()),
        }
    }

    fn crop_toolbar(&self, cx: &Context<Self>) -> gpui::AnyElement {
        use crate::chrome::text_button;
        let button = |id, label| t::keyboard_button(text_button(id, label));
        let toolbar = div().absolute().top(px(t::XS)).left(px(t::SM))
            .flex().flex_wrap().gap(px(t::XS))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let Some(crop) = &self.u6d_crop else {
            return toolbar.child(self.chrome.measured.editor_action(button("crop-open", "Crop"), "viewer_crop", cx,
                |this, window, cx| { window.focus(&this.focus); this.begin_crop(); cx.notify(); })).into_any_element();
        };
        let selected = crop.aspect;
        let mut toolbar = toolbar.right(px(125.)).id("crop-aspects").p(px(t::XS)).rounded(px(t::SM)).bg(rgb(t::SUNKEN));
        for (label, aspect) in u6d_crop::CHOICES {
            let control = button(label, label).when(aspect == selected, |el| el.border_1().border_color(rgb(t::ACCENT)));
            toolbar = toolbar.child(self.chrome.measured.editor_action(control, format!("viewer_crop_{label}"), cx,
                move |this, _, cx| {
                    if let Some(crop) = &mut this.u6d_crop {
                        crop.choose(aspect);
                        let op = keyed_edit::keyed_op(&this.project, crop.draft(), this.playhead());
                        this.show_draft_edit(&op);
                    }
                    cx.notify();
                }));
        }
        toolbar.child(self.chrome.measured.editor_action(button("crop-cancel", "Cancel"), "viewer_crop_cancel", cx,
                |this, _, cx| { this.finish_crop(false); cx.notify(); }))
            .child(self.chrome.measured.editor_action(button("crop-apply", "Apply"), "viewer_crop_apply", cx,
                |this, _, cx| { this.finish_crop(true); cx.notify(); }))
            .into_any_element()
    }

    fn aspect_chooser(&self, cx: &Context<Self>) -> gpui::AnyElement {
        use crate::chrome::text_button;
        let current = u6d_aspect::label(&self.project.canvas);
        let label = current.map_or_else(|| format!("{} × {}", self.project.canvas.width, self.project.canvas.height), str::to_owned);
        let button = t::keyboard_button(text_button("viewer-aspect", format!("{label} ▾")))
            .tooltip(t::tip("Project aspect ratio"));
        let mut menu = div().flex().flex_col().items_end().gap(px(t::XS))
            .child(self.chrome.measured.editor_action(button, "viewer_aspect_ratio", cx, |this, _, cx| {
                this.u6d_aspect_open = !this.u6d_aspect_open;
                cx.notify();
            }));
        if self.u6d_aspect_open {
            let mut choices = div().flex().flex_col().p(px(t::XS)).gap(px(t::XS)).rounded(px(t::SM)).bg(rgb(t::SUNKEN));
            for (name, _, _) in u6d_aspect::ASPECTS {
                let choice = t::keyboard_button(text_button(name, name))
                    .when(current == Some(name), |b| b.bg(rgb(t::ACCENT)));
                choices = choices.child(self.chrome.measured.editor_action(choice, format!("viewer_aspect_{name}"), cx,
                    move |this, window, cx| {
                        this.u6d_aspect_open = false;
                        this.finish_crop(false);
                        if let Some(project) = u6d_aspect::change(&this.project, name) {
                            this.pause();
                            this.commit_snapshot(project);
                        }
                        window.focus(&this.focus);
                        cx.notify();
                    }));
            }
            menu = menu.child(choices);
        }
        div().absolute().top(px(t::XS)).right(px(49. + t::LG)).flex().items_start().gap(px(t::XS))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The crop bar needs this room in a narrow viewer.
            .when(self.u6d_crop.is_none(), |bar| bar.child(self.quality_menu(cx)))
            .child(self.zoom_menu(cx))
            .child(menu)
            .into_any_element()
    }

    pub fn open_inline(&mut self, id: String, font: Option<f32>, height: f32) {
        let Some(edit) = Inline::open(&self.project, id.clone(), font, height) else {
            return;
        };
        if self.playing.is_some() {
            self.toggle();
        }
        self.select_item(id, false, false);
        self.inline = Some(edit);
    }

    /// The patch that writes `text` into the item: captions keep the timings of unchanged words.
    pub fn text_patch(&self, id: &str, text: &str) -> Option<serde_json::Value> {
        text_patch(item_in(&self.project, id)?, text)
    }

    pub fn inline_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) {
        let Some(edit) = &mut self.inline else { return };
        match edit
            .field
            .key(key, || crate::text_commands::paste(cx))
        {
            FieldKey::Commit => self.commit_inline(),
            FieldKey::Cancel => {
                self.inline = None;
                self.drop_draft();
            }
            FieldKey::Copy(text) => {
                crate::text_commands::copy(cx, text);
                self.inline_changed();
            }
            FieldKey::Edited => self.inline_changed(),
            FieldKey::Moved | FieldKey::Ignored => {}
        }
    }

    /// Renders the typed text live, without an undo step.
    fn inline_changed(&mut self) {
        let Some(edit) = &self.inline else { return };
        let (id, text) = (edit.item.clone(), edit.field.text.clone());
        if let Some(set) = item_in(&self.project, &id).and_then(|item| text_draft(item, &text)) {
            self.show_draft(&id, set);
        }
    }

    pub fn commit_inline(&mut self) {
        let Some(edit) = self.inline.take() else {
            return;
        };
        self.drop_draft();
        match edit.commit(&self.project) {
            Ok(Some(op)) => self.edit(op),
            Ok(None) => {}
            Err(error) => self.note = Some(error.to_string()),
        }
    }

    /// Frame, handles and the inline editor, positioned in the picture area (`origin` is its top-left).
    fn picture_overlay(&mut self, origin: (f32, f32), size: (f32, f32)) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        if self.playing.is_some() {
            return out;
        }
        let Some((rect, movable, full, axes)) = self.selected_frame().map(|p| (p.rect, p.movable, p.full, p.axes)) else {
            return out;
        };
        if let Some(quad) = self.u6d_crop.as_ref().and_then(|crop| self.crop_quad(full, axes, crop.crop)) {
            let selection = rgb(t::SELECTION);
            out.push(gpui::canvas(|_, _, _| (), move |_, (), window, _| {
                let mut stroke = gpui::PathBuilder::stroke(px(1.));
                stroke.move_to(quad[0]);
                for vertex in &quad[1..] { stroke.line_to(*vertex); }
                stroke.close();
                if let Ok(path) = stroke.build() { window.paint_path(path, selection); }
            }).size_full().into_any_element());
            for point in crop_edges(quad) {
                out.push(div().absolute().left(point.x - px(origin.0 + 5.))
                    .top(point.y - px(origin.1 + 5.)).size(px(10.)).rounded_full()
                    .border_1().border_color(rgb(t::GUTTER)).bg(selection).into_any_element());
            }
            return out;
        }
        let Some(r) = self.to_window(rect) else {
            return out;
        };
        let (x0, y0, x1, y1) = (
            r[0] - origin.0,
            r[1] - origin.1,
            r[2] - origin.0,
            r[3] - origin.1,
        );
        let selection = rgb(t::SELECTION);
        out.push(
            div()
                .absolute()
                .left(px(x0))
                .top(px(y0))
                .w(px(x1 - x0))
                .h(px(y1 - y0))
                .border_1()
                .border_color(selection)
                .into_any_element(),
        );
        if let Some(edit) = &self.inline {
            out.push(inline_view(edit, (x0, y0, x1, y1)));
        } else if movable {
            let (mx, my) = ((x0 + x1) / 2., (y0 + y1) / 2.);
            for (hx, hy) in [
                (x0, y0),
                (x1, y0),
                (x0, y1),
                (x1, y1),
                (x0, my),
                (mx, y0),
                (x1, my),
                (mx, y1),
            ] {
                let (Some(left), Some(top)) = (selection_knob_axis(hx, size.0), selection_knob_axis(hy, size.1))
                else { continue; };
                out.push(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .size(px(SELECTION_KNOB)).rounded(px(2.)).border_2().border_color(rgb(t::GUTTER))
                        .bg(selection)
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// The picture: rendered frame, overlay, and the mouse handlers for canvas editing.
    pub fn picture_area(&mut self, drawer: Option<crate::chrome::SidePanel>, library_open: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.u6d_crop.as_ref().is_some_and(|crop| {
            self.selected.as_ref() != Some(&crop.original.id) || self.playing.is_some()
                || editable_item(&self.project, &crop.original.id) != Some(&crop.original)
        }) { self.finish_crop(false); }
        let exact_usable_picture = self.exact_preview_picture_ready();
        let picture_visible = self.visible_picture_playhead().is_some() || exact_usable_picture;
        let can_crop = picture_visible && (self.u6d_crop.is_some() || (self.playing.is_none()
            && self.selected_frame().is_some_and(|p| p.movable && !p.text)));
        let raster = u6d_aspect::raster(&self.project.canvas);
        let cell = self.picture_bounds.clone();
        let origin = self.picture_origin.clone();
        let (zoom, pan, guides, reach) = (self.viewer.zoom, self.viewer.pan, self.viewer.guides, self.viewer.reach());
        let entity = cx.entity().downgrade();
        let overlays = self.picture_bounds.get().filter(|_| picture_visible).map(|bounds| {
            let (left, top) = origin.get();
            let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            div().absolute().left(px(x - left)).top(px(y - top))
                .w(bounds.size.width).h(bounds.size.height).overflow_hidden()
                .children(self.picture_overlay((x, y), (f32::from(bounds.size.width), f32::from(bounds.size.height))))
        });
        let scrub_picture_visible = self.timeline_scrub.is_some() && self.shown != u64::MAX && self.error.is_none();
        let picture = self.image.clone().filter(|_| picture_visible || scrub_picture_visible);
        use crate::icons::Icon;
        // A stale stabilization stamp fails every frame of that camera file. Offer the restamp, never
        // "Remove failed clip", which would delete the user's camera clips.
        let stale_stabilization = self.error.as_ref()
            .and_then(|(_, detail)| crate::bf22_stabilize::stale_source(&self.project, &self.dir, detail));
        let message = if self.asleep() {
            Some((Icon::Video, false, "Project asleep", "Switch back to this project to resume the preview."))
        } else if stale_stabilization.is_some() {
            Some((Icon::Video, true, "Stabilization out of date",
                "Re-stabilize to check this camera file again. Unchanged footage reuses its saved analysis."))
        } else if self.error.is_some() {
            Some((Icon::Video, true, "Preview unavailable", "Retry the frame or check which clip couldn’t be read."))
        } else if self.total == 0 && !library_open {
            Some((Icon::Library, false, "Start with media", "Import files or drop them here to start editing."))
        } else if self.total == 0 {
            None
        } else if self.buffering.is_some() && !exact_usable_picture {
            Some((Icon::Image, false, "Preparing graphics", "The preview will update when the graphics are ready."))
        } else if picture.is_none() {
            Some((Icon::Play, false, "Rendering preview", "Preparing the current frame."))
        } else if self.shown_missing_graphics {
            Some((Icon::Image, false, "Finishing graphics", "The preview will update when the graphics are ready."))
        } else {
            None
        };
        div()
            .id("picture")
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_hidden()
            .bg(rgb(if drawer.is_some() { t::RAIL } else { t::VIEWER }))
            .flex()
            .items_center()
            .justify_center()
            .child(gpui::canvas(
                move |bounds: Bounds<Pixels>, window, _| {
                    let fit = fitted_stage(bounds, drawer.is_some(), raster);
                    let (fit, limit) = crate::pro_viewer::zoomed_stage(
                        fit, (f32::from(bounds.size.width), f32::from(bounds.size.height)), raster, zoom, pan);
                    reach.set(limit);
                    origin.set((f32::from(bounds.origin.x), f32::from(bounds.origin.y)));
                    if cell.replace(Some(fit)) != Some(fit) {
                        let entity = entity.clone();
                        window.on_next_frame(move |_, cx| {
                            let _ = entity.update(cx, |_, cx| cx.notify());
                        });
                    }
                    fit
                },
                move |viewer: Bounds<Pixels>, fit: Bounds<Pixels>, window, _| {
                    if fit.size.width > px(0.) && fit.size.height > px(0.) {
                        if let Some(image) = picture.as_ref() {
                            let _ = window.paint_image(fit, gpui::Corners::default(), image.clone(), 0, false);
                        } else {
                            window.paint_quad(gpui::fill(fit, rgb(t::GUTTER)));
                        }
                        let edge = px(1.);
                        let ring = Bounds { origin: fit.origin - gpui::point(edge, edge), size: fit.size + size(edge * 2., edge * 2.) };
                        window.paint_quad(gpui::outline(ring, gpui::rgba(t::VIEWER_EDGE), gpui::BorderStyle::default()));
                        if guides {
                            crate::pro_viewer::paint_guides(window, fit, viewer);
                        }
                    }
                },
            ).absolute().top_0().left_0().size_full())
            .when_some(overlays, |el, overlay| el.child(overlay))
            .when(can_crop, |el| el.child(self.crop_toolbar(cx)))
            .when(picture_visible && self.total > 0, |el| {
                el.child(div().absolute().top(px(t::XS)).right(px(t::LG))
                    .rounded(px(t::XS)).bg(gpui::rgba(t::BADGE))
                    .child(self.chrome.measured.action(t::icon_button(
                        "viewer-export-frame", crate::icons::Icon::Camera, "Export frame (⌘⇧E)", false,
                    ), "viewer_export_frame", |window, cx| {
                        window.dispatch_action(Box::new(crate::frame_export::ExportFrame), cx);
                    })))
                    .children(self.stabilize_compare_button(cx).map(|chip| div().absolute().bottom(px(t::XS))
                        .right(px(t::LG)).rounded(px(t::XS)).bg(gpui::rgba(t::BADGE)).child(chip)))
            })
            .when_some(message, |el, (icon, error, title, description)| el.child(
                crate::chrome::panel_card().w(px(304.)).max_w(gpui::relative(0.82)).items_start()
                    .child(crate::chrome::panel_state(icon, error, title, description))
                    .when(self.total > 0 && !error && !self.asleep(), |state| {
                        state.child(div().w_full().child(crate::chrome::skeleton_rows()))
                    })
                    .when_some(self.error.as_ref(), |message, (frame, detail)| {
                        message.child(self.chrome.measured.mark("viewer_preview_error"))
                            .child(self.notice_details_button("preview", detail, cx))
                            .when(self.details_open("preview", detail), |message| message.child(self.notice_detail(detail)))
                            .when_some(stale_stabilization.clone(), |message, (source, model)| {
                                message.child(self.chrome.measured.editor_action(t::keyboard_button(crate::chrome::primary_button(
                                    "restabilize-source", "Re-stabilize")), "viewer_restabilize", cx, move |this, window, cx| {
                                        window.focus(&this.focus);
                                        this.pause();
                                        this.start_stabilize_analysis_for(source.clone(), model, false);
                                        cx.notify();
                                    }))
                            })
                            .when_some(frame.filter(|_| stale_stabilization.is_none()), |message, frame| {
                                message.child(self.chrome.measured.target(t::keyboard_button(crate::chrome::primary_button(
                                    "retry-preview", "Retry preview")), "viewer_retry_preview")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        window.focus(&this.focus);
                                        this.pause();
                                        this.send_project(Arc::new(this.project.clone()));
                                        this.seek(frame);
                                        cx.notify();
                                    })))
                            })
                            .when_some(self.failed_visible_clip().filter(|_| stale_stabilization.is_none()), |message, item| {
                                message.child(self.chrome.measured.target(t::keyboard_button(panels::button(
                                    "remove-failed-clip", "Remove failed clip")), "viewer_remove_failed_clip")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if this.failed_visible_clip().as_ref() == Some(&item) {
                                            window.focus(&this.focus);
                                            this.edit(Op::Delete { item: item.clone() });
                                            cx.notify();
                                        }
                                    })))
                            })
                    })
                    .when(self.total == 0 && !library_open, |message|
                        message.child(self.add_media_button("viewer-add-media", "Import media", cx)
                            .bg(rgb(t::PRIMARY_BUTTON)).text_color(rgb(t::PRIMARY_INK))))
            ))
            .child(self.aspect_chooser(cx))
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(20.));
                if this.viewer.pan_by(f32::from(delta.x), f32::from(delta.y)) {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    if let Some(dock) = drawer && this.picture_bounds.get().is_some_and(|b| !b.contains(&ev.position)) {
                        this.toggle_dock(dock, window);
                        cx.notify();
                        return;
                    }
                    if this.total > 0 {
                        this.picture_down(ev);
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
    }
}

fn crop_edges(vertices: [Point<Pixels>; 4]) -> [Point<Pixels>; 4] {
    [3, 0, 1, 2].map(|i| (vertices[i] + vertices[(i + 1) % 4]) * 0.5)
}

pub(crate) fn fitted_stage(bounds: Bounds<Pixels>, drawer_open: bool, raster: (u32, u32)) -> Bounds<Pixels> {
    let inset = if drawer_open { t::VIEWER_INSET + 15. } else { t::VIEWER_INSET };
    fitted_picture_with_inset(bounds, inset, raster)
}

fn fitted_picture_with_inset(bounds: Bounds<Pixels>, inset: f32, raster: (u32, u32)) -> Bounds<Pixels> {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let usable = |side: f32| (side - 2. * inset.min(side / 4.)).max(0.);
    let (rw, rh) = (raster.0 as f32, raster.1 as f32);
    let scale = (usable(w) / rw).min(usable(h) / rh);
    let fitted = size(px(rw * scale), px(rh * scale));
    Bounds {
        origin: bounds.origin + gpui::point((bounds.size.width - fitted.width) / 2., (bounds.size.height - fitted.height) / 2.),
        size: fitted,
    }
}

/// The editable text over the item: invisible glyphs that place a visible caret and selection over the live render.
// ponytail: the overlay uses the window font, so the caret lines up only approximately with the rendered text.
fn inline_view(edit: &Inline, (x0, y0, x1, y1): (f32, f32, f32, f32)) -> gpui::AnyElement {
    let f = &edit.field;
    let sel = f.selection();
    let clear = gpui::rgba(t::CLEAR);
    let mut column = div()
        .absolute()
        .left(px(x0))
        .top(px(y0))
        .w(px(x1 - x0))
        .h(px(y1 - y0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_size(px(edit.font))
        .line_height(px(edit.font * 1.2))
        .text_color(clear);
    let mut offset = 0;
    for line in f.text.split('\n') {
        let (start, end) = (offset, offset + line.len());
        offset = end + 1;
        let mut row = div().flex().flex_row().whitespace_nowrap();
        let cut = |a: usize, b: usize| f.text[a.clamp(start, end)..b.clamp(start, end)].to_string();
        let (s0, s1) = (sel.start.clamp(start, end), sel.end.clamp(start, end));
        row = row.child(div().child(cut(start, s0)));
        if sel.is_empty() {
            if f.cursor >= start && f.cursor <= end {
                row = row.child(div().w(px(2.)).h(px(edit.font * 1.1)).bg(rgb(t::SELECTION)));
            }
        } else {
            row = row.child(div().bg(gpui::rgba(t::TEXT_SELECTION)).child(cut(s0, s1)));
        }
        row = row.child(div().child(cut(s1, end)));
        column = column.child(row);
    }
    column.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_and_wide_panes_keep_the_whole_frame_centered() {
        let origin = gpui::point(px(230.), px(38.));
        for raster in [(960, 540), (540, 960)] {
            for (w, h) in [(370., 720.), (820., 280.), (10., 10.)] {
                let fit = fitted_picture_with_inset(Bounds { origin, size: size(px(w), px(h)) }, t::VIEWER_INSET, raster);
                assert!((fit.size.width / fit.size.height - raster.0 as f32 / raster.1 as f32).abs() < 0.001);
                assert_eq!(fit.origin.x + fit.size.width / 2., origin.x + px(w / 2.));
                assert_eq!(fit.origin.y + fit.size.height / 2., origin.y + px(h / 2.));
                assert!(fit.size.width < px(w) && fit.size.height < px(h));
            }
        }
    }

    #[test]
    fn only_a_media_error_offers_to_remove_a_clip() {
        let mut project = crate::tests::project();
        project.media.insert("media".into(), plastic_core::model::Media {
            name: "Camera".into(), path: "camera.mp4".into(),
            kind: MediaKind::Video { duration: plastic_core::time::Time::from_millis(2000), width: 320, height: 180, has_audio: false },
        });
        // The camera file does not exist in this folder.
        let dir = std::path::Path::new("/nonexistent");
        let missing = "open /nonexistent/camera.mp4: No such file or directory";
        assert_eq!(failed_clip(&project, dir, 0, missing).as_deref(), Some("clip"));
        for step in ["rendering graphic", "preparing graphic"] {
            assert_eq!(failed_clip(&project, dir, 0, &format!("{step}: {missing}")), None,
                "a graphic error must not offer to delete the camera clip");
        }
    }

    fn title_project() -> Project {
        serde_json::from_value(serde_json::json!({
            "id":"p","name":"p","canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},"media":{},"markers":[],"tracks":[
                {"id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,"locked":false,"solo":false,"items":[{"id":"t","name":"Title","start":0,"end":100,"type":"text","text":"old","style":{"font_size":40,"font_weight":700,"color":"#fff"},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}}]}
            ]})).unwrap()
    }

    fn patch_title(project: &mut Project, set: serde_json::Value) {
        ops::apply(
            project,
            &Op::Patch {
                item: "t".into(),
                set,
            },
        )
        .unwrap();
    }

    #[test]
    fn inline_commit_preserves_text_changed_after_the_editor_opened() {
        let mut p = title_project();
        let mut inline = Inline::open(&p, "t".into(), Some(20.), 40.).unwrap();
        inline.field.text = "draft text".into();
        let mut fresh = p.clone();
        let mut fresh_inline = Inline::open(&p, "t".into(), None, 40.).unwrap();
        fresh_inline.field.text = "fresh text".into();
        let op = fresh_inline.commit(&fresh).unwrap().unwrap();
        ops::apply(&mut fresh, &op).unwrap();
        assert!(
            matches!(&fresh.tracks[0].items[0].content, Content::Text { text, .. } if text == "fresh text")
        );

        patch_title(&mut p, serde_json::json!({"text":"external edit"}));
        let outcome = inline.commit(&p);
        if let Ok(Some(ref op)) = outcome {
            ops::apply(&mut p, op).unwrap();
        }
        assert!(
            matches!(&p.tracks[0].items[0].content, Content::Text { text, .. } if text == "external edit")
        );
        assert!(outcome.unwrap_err().to_string().contains("target changed"));
    }

    #[test]
    fn canvas_drag_cannot_overwrite_a_newer_position() {
        let mut p = title_project();
        let mut d = drag(Grip::Move);
        d.set = drag_patch(&d, 630., 270.);
        let mut fresh_drag = drag(Grip::Move);
        fresh_drag.set = d.set.clone();
        let mut fresh = p.clone();
        let op = drag_commit(&fresh, fresh_drag).unwrap().unwrap();
        ops::apply(&mut fresh, &op).unwrap();
        let x = |p: &Project| panels::look_of(&p.tracks[0].items[0]).unwrap().transform.x;
        assert_eq!(x(&fresh), 60.);

        patch_title(&mut p, serde_json::json!({"look":{"transform":{"x":120.}}}));
        let outcome = drag_commit(&p, d);
        if let Ok(Some(ref op)) = outcome {
            ops::apply(&mut p, op).unwrap();
        }
        assert_eq!(x(&p), 120.);
        assert!(outcome.unwrap_err().to_string().contains("target changed"));
    }

    #[test]
    fn inline_editor_will_not_open_on_a_locked_track() {
        let mut p = title_project();
        assert_eq!(
            Inline::open(&p, "t".into(), None, 40.).unwrap().field.text,
            "old"
        );
        p.tracks[0].locked = true;
        assert!(Inline::open(&p, "t".into(), None, 40.).is_none());
    }

    #[test]
    fn grips_prefer_corners_then_alt_edges_then_inside() {
        let r = [100., 100., 300., 200.];
        assert_eq!(grip_at(r, 102., 198., false), Some(Grip::Scale));
        assert_eq!(grip_at(r, 100., 150., true), Some(Grip::Crop(0)));
        assert_eq!(grip_at(r, 100., 150., false), Some(Grip::Move));
        assert_eq!(grip_at(r, 200., 203., true), Some(Grip::Crop(3)));
        assert_eq!(grip_at(r, 50., 50., false), None);
    }

    fn drag(grip: Grip) -> CanvasDrag {
        let rect = Rect {
            cx: 600.,
            cy: 270.,
            w: 100.,
            h: 50.,
        };
        CanvasDrag {
            item: "t".into(),
            original: title_project().tracks[0].items[0].clone(),
            grip,
            origin: (600., 270.),
            start: (600., 270.),
            look: Look::default(),
            full: rect,
            rect,
            s: (1., 1.),
            raster: (960, 540),
            crop_axes: None,
            set: None,
        }
    }

    #[test]
    fn a_layer_flipped_with_a_negative_stretch_keeps_its_place_and_size() {
        let mut look = Look::default();
        look.fx.stretch = Some(plastic_core::fx::Stretch { x: -1., y: -0.5 });
        let (full, bounds) = transformed_bounds((200., 150.), (100., 60.), motion::animate(&look, plastic_core::time::Time::ZERO), &look);
        assert_eq!([full.w, full.h, bounds.w, bounds.h], [100., 30., 100., 30.]);
    }

    #[test]
    fn dragging_an_animated_title_moves_what_shows_at_the_playhead() {
        let mut p = title_project();
        patch_title(&mut p, serde_json::json!({"look":{"keyframes":[{"property":"x","ease_in_out":false,
            "keyframes":[{"time":0,"value":0.},{"time":100,"value":200.}]}]}}));
        let at = plastic_core::time::Time(50);
        let title = p.tracks[0].items[0].clone();
        let mut d = drag(Grip::Move);
        d.look = panels::look_of(&keyed_edit::shown_item(&title, at)).unwrap().clone();
        d.original = title;
        d.set = drag_patch(&d, 630., 270.);
        let op = keyed_edit::keyed_op(&p, drag_commit(&p, d).unwrap().unwrap(), at);
        ops::apply(&mut p, &op).unwrap();
        let look = panels::look_of(&p.tracks[0].items[0]).unwrap();
        assert_eq!(motion::animate(look, at).x, 160., "100 shown at the playhead plus a 60 px drag");
        assert_eq!(look.transform.x, 0.);
    }

    #[test]
    fn move_writes_design_pixels_and_snaps_to_centre_and_edges() {
        let d = drag(Grip::Move);
        // 30 preview px right = 60 design px at 960x540.
        assert_eq!(
            drag_patch(&d, 630., 270.).unwrap(),
            serde_json::json!({"look":{"transform":{"x":60.0,"y":0.0}}})
        );
        // Within 6 px of the frame centre (480) the centre snaps onto it.
        assert_eq!(
            drag_patch(&d, 484., 272.).unwrap()["look"]["transform"]["x"],
            serde_json::json!(-240.0)
        );
        // The right edge (centre + 50) snaps to the frame edge at 960.
        assert_eq!(
            drag_patch(&d, 908., 270.).unwrap()["look"]["transform"]["x"],
            serde_json::json!(620.0)
        );
    }

    #[test]
    fn corner_scales_uniformly_and_alt_edge_crops_in_percent() {
        let mut d = drag(Grip::Scale);
        // Window and canvas differ (picture offset 100 px, scale 2): the corner math uses canvas points.
        (d.origin, d.start, d.s) = ((1400., 690.), (650., 295.), (2., 2.));
        assert_eq!(
            drag_patch(&d, 1500., 740.).unwrap()["look"]["transform"]["scale"],
            serde_json::json!(2.0)
        );
        let mut d = drag(Grip::Crop(0));
        d.origin = (550., 270.);
        assert_eq!(
            drag_patch(&d, 570., 270.).unwrap(),
            serde_json::json!({"look":{"crop":{"left":20.0}}})
        );
        let mut d = drag(Grip::Crop(2));
        d.origin = (650., 270.);
        assert_eq!(
            drag_patch(&d, 640., 270.).unwrap(),
            serde_json::json!({"look":{"crop":{"right":10.0}}})
        );
    }

    #[test]
    fn nonfinite_pointer_motion_does_not_produce_a_null_transform_patch() {
        let d = drag(Grip::Move);
        assert_eq!(
            drag_patch(&d, 630., 270.).unwrap()["look"]["transform"]["x"],
            60.
        );
        assert!(drag_patch(&d, f32::INFINITY, 270.).is_none());
    }

    #[test]
    fn finite_pointer_motion_that_overflows_a_transform_is_rejected() {
        let moved = drag(Grip::Move);
        assert!(drag_patch(&moved, f32::MAX, 270.).is_none());
        let mut scaled = drag(Grip::Scale);
        scaled.look.transform.scale = 0.;
        assert!(drag_patch(&scaled, f32::MAX, f32::MAX).is_none());
    }

    #[test]
    fn overcropped_opposite_edge_cannot_panic_the_drag() {
        let mut d = drag(Grip::Crop(0));
        d.look.crop.right = 90.;
        assert_eq!(
            drag_patch(&d, 630., 270.).unwrap()["look"]["crop"]["left"],
            9.
        );
        d.look.crop.right = 100.;
        assert!(drag_patch(&d, 630., 270.).is_none());
    }
}

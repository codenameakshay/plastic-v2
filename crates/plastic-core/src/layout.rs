use crate::model::{Content, Item, KeyProp, Keyframe, KeyframeTrack, MediaKind, Project, TrackKind, Transform};
use crate::time::Time;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    SplitHorizontal,
    SplitVertical,
    #[serde(rename = "3up-horizontal")]
    ThreeColumns,
    #[serde(rename = "3up-vertical")]
    ThreeRows,
    #[serde(rename = "4up-horizontal")]
    FourColumns,
    #[serde(rename = "4up-vertical")]
    FourRows,
    #[serde(rename = "grid-2x2")]
    Grid2x2,
    PipBottomRight,
    PipBottomLeft,
    PipTopRight,
    PipTopLeft,
    HeroTop,
    HeroBottom,
    HeroLeft,
    HeroRight,
}

/// Left, top, width and height as fractions of the output canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot(pub [f64; 4]);

impl Preset {
    pub const OPTIONS: [(Self, &'static str); 15] = [
        (Self::SplitHorizontal, "Side by Side"),
        (Self::SplitVertical, "Top & Bottom"),
        (Self::ThreeColumns, "3 Columns"),
        (Self::ThreeRows, "3 Rows"),
        (Self::FourColumns, "4 Columns"),
        (Self::FourRows, "4 Rows"),
        (Self::Grid2x2, "2×2 Grid"),
        (Self::PipBottomRight, "PiP · Bottom Right"),
        (Self::PipBottomLeft, "PiP · Bottom Left"),
        (Self::PipTopRight, "PiP · Top Right"),
        (Self::PipTopLeft, "PiP · Top Left"),
        (Self::HeroTop, "Hero on Top"),
        (Self::HeroBottom, "Hero on Bottom"),
        (Self::HeroLeft, "Hero on Left"),
        (Self::HeroRight, "Hero on Right"),
    ];

    pub fn label(self) -> &'static str {
        Self::OPTIONS
            .iter()
            .find(|(preset, _)| *preset == self)
            .unwrap()
            .1
    }

    pub fn slot(self, index: usize) -> Option<Slot> {
        use Preset::*;
        let strips = |n: usize, vertical: bool| {
            let d = 1.0 / n as f64;
            let start = index as f64 * d;
            (index < n).then_some(if vertical {
                [0., start, 1., d]
            } else {
                [start, 0., d, 1.]
            })
        };
        let pip = |x, y| match index {
            0 => Some([0., 0., 1., 1.]),
            1 => Some([x, y, 0.3, 0.3]),
            _ => None,
        };
        let grid = [
            [0., 0., 0.5, 0.5],
            [0.5, 0., 0.5, 0.5],
            [0., 0.5, 0.5, 0.5],
            [0.5, 0.5, 0.5, 0.5],
        ];
        let hero = |main, a: usize, b: usize| [main, grid[a], grid[b]].get(index).copied();
        match self {
            SplitHorizontal => strips(2, false),
            SplitVertical => strips(2, true),
            ThreeColumns => strips(3, false),
            ThreeRows => strips(3, true),
            FourColumns => strips(4, false),
            FourRows => strips(4, true),
            Grid2x2 => grid.get(index).copied(),
            PipBottomRight => pip(1. - 0.05 - 0.3, 1. - 0.05 - 0.3),
            PipBottomLeft => pip(0.05, 1. - 0.05 - 0.3),
            PipTopRight => pip(1. - 0.05 - 0.3, 0.05),
            PipTopLeft => pip(0.05, 0.05),
            HeroTop => hero([0., 0., 1., 0.5], 2, 3),
            HeroBottom => hero([0., 0.5, 1., 0.5], 0, 1),
            HeroLeft => hero([0., 0., 0.5, 1.], 1, 3),
            HeroRight => hero([0.5, 0., 0.5, 1.], 0, 2),
        }
        .map(Slot)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub slot_index: usize,
    pub track_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zoom {
    pub scale: f64,
    pub center_x: f64,
    pub center_y: f64,
    /// Seconds per ramp. Short windows use half their duration instead.
    pub ease_duration: f64,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            scale: 1.5,
            center_x: 0.,
            center_y: 0.,
            ease_duration: 0.75,
        }
    }
}

impl Zoom {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.scale.is_finite() && self.scale > 0. && self.scale <= f64::from(f32::MAX),
            "zoom scale must be positive and finite"
        );
        ensure!(
            self.center_x.is_finite() && self.center_y.is_finite(),
            "zoom focal coordinates must be finite"
        );
        ensure!(
            self.ease_duration.is_finite() && self.ease_duration >= 0.,
            "zoom ease duration must be nonnegative and finite"
        );
        Ok(())
    }

    fn between(self, other: Self, t: f64) -> Self {
        let lerp = |a, b| a + (b - a) * t;
        Self {
            scale: lerp(self.scale, other.scale),
            center_x: lerp(self.center_x, other.center_x),
            center_y: lerp(self.center_y, other.center_y),
            ..self
        }
    }

    fn identity(self) -> Self {
        Self { scale: 1., ..self }
    }
}

pub(crate) const SWITCH_KEYS: &[&str] = &["adjustmentKind", "layoutPresetId", "layoutSlots"];
pub(crate) const ZOOM_KEYS: &[&str] = &[
    "adjustmentKind",
    "zoomScale",
    "zoomCenterX",
    "zoomCenterY",
    "zoomEaseDuration",
];

/// The importer and TSX reader use the same reference-style adjustment attributes.
pub(crate) fn decode(
    raw: &serde_json::Map<String, Value>,
) -> Result<Option<(Content, &'static [&'static str])>> {
    Ok(match raw.get("adjustmentKind").and_then(Value::as_str) {
        Some("layout") => {
            let preset = serde_json::from_value(
                raw.get("layoutPresetId")
                    .context("missing layoutPresetId")?
                    .clone(),
            )
            .context("invalid layoutPresetId")?;
            let slots = raw
                .get("layoutSlots")
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .context("invalid layoutSlots")?
                .unwrap_or_default();
            Some((Content::LayoutSwitch { preset, slots }, SWITCH_KEYS))
        }
        Some("zoom") => {
            let defaults = Zoom::default();
            let number = |key, default| {
                raw.get(key)
                    .filter(|v| !v.is_null())
                    .map_or(Ok(default), |v| {
                        v.as_f64()
                            .with_context(|| format!("{key} must be a number"))
                    })
            };
            let zoom = Zoom {
                scale: number("zoomScale", defaults.scale)?,
                center_x: number("zoomCenterX", 0.)?,
                center_y: number("zoomCenterY", 0.)?,
                ease_duration: number("zoomEaseDuration", defaults.ease_duration)?,
            };
            zoom.validate()?;
            Some((Content::LayoutZoom { zoom }, ZOOM_KEYS))
        }
        _ => None,
    })
}

#[derive(Default)]
pub struct Frame<'a> {
    layout: Option<(&'a Preset, &'a [Binding])>,
    pub zoom: Option<Zoom>,
    /// Layer-opacity multiplier during a layout cut.
    pub dim: Option<f32>,
}

pub fn has_controls(project: &Project) -> bool {
    project.tracks.iter().any(|track| track.visible && track.kind == TrackKind::Layout
        && track.items.iter().any(|item| !item.hidden && item.content.track_kind() == TrackKind::Layout))
}

fn slot_map(preset: Preset, slots: &[Binding]) -> BTreeMap<&str, [f64; 4]> {
    slots
        .iter()
        .filter_map(|binding| {
            preset
                .slot(binding.slot_index)
                .map(|slot| (binding.track_id.as_str(), slot.0))
        })
        .collect()
}

fn layout_changed(a: Option<(&Preset, &[Binding])>, b: Option<(&Preset, &[Binding])>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some((ap, a)), Some((bp, b))) => {
            ap != bp || (a != b && slot_map(*ap, a) != slot_map(*bp, b))
        }
        _ => true,
    }
}

impl Frame<'_> {
    pub fn at(project: &Project, time: Time) -> Frame<'_> {
        let controls = || {
            project
                .tracks
                .iter()
                .filter(|t| t.visible && t.kind == TrackKind::Layout)
                .flat_map(|t| t.items.iter().filter(|i| !i.hidden))
        };
        let t = time.secs();
        let active = |at| {
            controls()
                .find_map(|item| match &item.content {
                    Content::LayoutSwitch { preset, slots }
                        if item.start.secs() <= at && at < item.end.secs() =>
                    {
                        Some((preset, slots.as_slice()))
                    }
                    _ => None,
                })
                .filter(|(preset, slots)| slots.iter().any(|b| preset.slot(b.slot_index).is_some()))
        };
        let mut dim: f64 = 1.;
        for item in controls().filter(|i| matches!(i.content, Content::LayoutSwitch { .. })) {
            for boundary in [item.start.secs(), item.end.secs()] {
                let d = (t - boundary).abs() / 0.08;
                if d < 1.
                    && layout_changed(
                        active((boundary - 0.0001).max(0.)),
                        active(boundary + 0.0001),
                    )
                {
                    dim = dim.min(0.88 + 0.12 * d.powi(3));
                }
            }
        }
        let mut zooms: Vec<(&Item, Zoom)> = controls()
            .filter_map(|i| match i.content {
                Content::LayoutZoom { zoom } => Some((i, zoom)),
                _ => None,
            })
            .collect();
        zooms.sort_by_key(|(item, _)| item.start);
        let zoom = zooms
            .iter()
            .position(|(item, _)| item.start <= time && time < item.end)
            .map(|n| {
                let (item, target) = zooms[n];
                let ramp = target
                    .ease_duration
                    .min((item.end - item.start).secs() / 2.);
                let entering = (time - item.start).secs();
                let leaving = (item.end - time).secs();
                let near = |a: Time, b: Time| a.0.abs_diff(b.0) < Time::from_millis(1).0 as u64;
                if ramp > 0. && entering < ramp {
                    let from = n
                        .checked_sub(1)
                        .and_then(|n| zooms.get(n))
                        .filter(|(i, _)| near(i.end, item.start))
                        .map_or(target.identity(), |(_, prev)| target.between(*prev, 0.5));
                    from.between(target, 1. - (1. - entering / ramp).powi(3))
                } else if ramp > 0. && leaving < ramp {
                    let to = zooms
                        .get(n + 1)
                        .filter(|(i, _)| near(item.end, i.start))
                        .map_or(target.identity(), |(_, next)| target.between(*next, 0.5));
                    target.between(to, (1. - leaving / ramp).powi(3))
                } else {
                    target
                }
            })
            .filter(|zoom| zoom.scale != 1.);
        Frame {
            layout: active(t),
            zoom,
            dim: (dim < 0.999).then_some(dim as f32),
        }
    }

    pub fn slot(&self, track: &str) -> Option<Slot> {
        let (preset, slots) = self.layout?;
        slots
            .iter()
            .rev()
            .filter(|b| b.track_id == track)
            .find_map(|b| preset.slot(b.slot_index))
    }
}

/// Frame-space position of the slot after zoom. The rectangle stays axis-aligned.
pub fn clip_rect(slot: Slot, zoom: Option<Zoom>, canvas: (u32, u32)) -> [f64; 4] {
    let Slot([x, y, w, h]) = slot;
    let (cw, ch) = (f64::from(canvas.0), f64::from(canvas.1));
    let mut rect = [cw * x, ch * y, cw * (x + w), ch * (y + h)];
    if let Some(z) = zoom {
        let pivot_x = cw * (1. + z.center_x) / 2.;
        let pivot_y = ch * (1. + z.center_y) / 2.;
        for (edge, pivot) in rect.iter_mut().zip([pivot_x, pivot_y, pivot_x, pivot_y]) {
            *edge = pivot + (*edge - pivot) * z.scale;
        }
    }
    rect
}

/// Replace contain with slot cover fit. `design` converts stored offsets to output pixels.
pub fn cover(
    transform: &mut Transform,
    slot: Slot,
    canvas: (u32, u32),
    source: (u32, u32),
    design: f64,
) {
    let [left, top, right, bottom] = clip_rect(slot, None, canvas);
    let (cw, ch) = (f64::from(canvas.0), f64::from(canvas.1));
    let (sw, sh) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
    let (w, h) = ((right - left).max(1.), (bottom - top).max(1.));
    let scale = (w / sw).max(h / sh) * f64::from(transform.scale.max(1.));
    let (mx, my) = (
        ((sw * scale - w) / 2.).max(0.),
        ((sh * scale - h) / 2.).max(0.),
    );
    transform.x = ((left + right - cw) / (2. * design)
        + f64::from(transform.x).clamp(-mx / design, mx / design)) as f32;
    transform.y = ((top + bottom - ch) / (2. * design)
        + f64::from(transform.y).clamp(-my / design, my / design)) as f32;
    transform.scale = (scale / (cw / sw).min(ch / sh)) as f32;
    transform.flip_x = false;
}

pub fn zoom(transform: &mut Transform, value: Zoom, canvas: (u32, u32), design: f64) {
    let z = value.scale;
    transform.x = (f64::from(transform.x) * z
        - value.center_x * f64::from(canvas.0) * (z - 1.) / (2. * design)) as f32;
    transform.y = (f64::from(transform.y) * z
        - value.center_y * f64::from(canvas.1) * (z - 1.) / (2. * design)) as f32;
    transform.scale = (f64::from(transform.scale) * z) as f32;
}

/// Bake the centered TSX drop framing onto new, unplaced items. Refit
/// unedited auto-framed background or layout clips on an aspect edit.
pub(crate) fn frame_source(
    base: &Project,
    file: &mut Project,
    implicit: &std::collections::BTreeSet<String>,
    unprobed: &[std::path::PathBuf],
) -> BTreeMap<String, String> {
    use crate::model::Look;
    let changed = (base.canvas.width, base.canvas.height) != (file.canvas.width, file.canvas.height);
    let prior: BTreeMap<_, _> = base.tracks.iter()
        .flat_map(|t| t.items.iter().map(|i| (i.id.as_str(), (t.id.as_str(), i))))
        .collect();
    let first = file.tracks.iter().position(|t| t.kind == TrackKind::Video);
    let old_boundaries = if changed { framing_boundaries(base) } else { Vec::new() };
    fn placement(c: &Content) -> Option<(&str, &Look)> {
        match c {
            Content::Video { media, look, .. } | Content::Image { media, look } => Some((media, look)),
            _ => None,
        }
    }
    let is_motion = |look: &Look| look.keyframes.iter().any(|k| {
        matches!(k.property, KeyProp::X | KeyProp::Y | KeyProp::Scale | KeyProp::Rotation)
            && !k.keyframes.is_empty()
    });
    let mut deferred = BTreeMap::new();
    let mut updates = BTreeMap::new();
    for (ti, track) in file.tracks.iter().enumerate() {
        for item in track.items.iter().filter(|i| !i.hidden) {
            let Some((media, look)) = placement(&item.content) else { continue };
            if look.auto_reframe == Some(false) {
                continue;
            }
            let was = prior.get(item.id.as_str()).copied();
            let replay = was.and_then(|(_, i)| placement(&i.content)).is_some_and(|(old_media, old)| {
                old_media == media
                    && old.auto_reframe == Some(true)
                    && !is_motion(old)
                    && base.media.get(media).and_then(|m| match m.kind {
                        MediaKind::Image { width, height } | MediaKind::Video { width, height, .. } =>
                            centered_scale(width, height, base.canvas.width, base.canvas.height),
                        _ => None,
                    }).is_some_and(|scale| {
                        old.transform == Transform::default()
                            || old.transform == (Transform { scale, ..Transform::default() })
                    })
            });
            let new = !is_motion(look)
                && (replay || was.is_none_or(|(_, i)| i.unsupported.get("pending") == Some(&Value::Bool(true))))
                && implicit.contains(&item.id) && look.transform == Transform::default();
            let refit = changed && look.auto_reframe == Some(true) && was.is_some_and(|(track, i)| {
                placement(&i.content).is_some_and(|(old_media, old)| old_media == media
                    && old.auto_reframe == Some(true)
                    && look.transform == old.transform && look.keyframes == old.keyframes
                    && old.transform.x == 0.0 && old.transform.y == 0.0
                    && old.transform.rotation == 0.0 && !old.transform.flip_x
                    && (!is_motion(old) || prior_generated_scale(base, track, i, old, media, &old_boundaries)))
            });
            if !new && !refit {
                continue;
            }
            let selection = if file.media.get(media).is_some_and(|m| unprobed.contains(&m.path)) {
                deferred.insert(item.id.clone(), media.to_owned());
                continue;
            } else {
                new || Some(ti) == first
            };
            updates.insert(item.id.clone(), (media.to_owned(), selection));
        }
    }
    bake_source_framing(file, &updates);
    deferred
}

pub(crate) fn frame_ingested(file: &mut Project, pending: BTreeMap<String, String>) {
    let selected = pending.into_iter().map(|(id, media)| (id, (media, true))).collect();
    bake_source_framing(file, &selected);
}

fn framing_boundaries(file: &Project) -> Vec<Time> {
    let mut boundaries: Vec<_> = file.tracks.iter().filter(|t| t.visible && t.kind == TrackKind::Layout)
        .flat_map(|t| &t.items).filter(|i| !i.hidden && matches!(i.content, Content::LayoutSwitch { .. }))
        .flat_map(|i| [i.start, i.end]).collect();
    boundaries.sort_unstable();
    boundaries.dedup();
    boundaries
}

fn framing_keys(
    file: &Project,
    track: &str,
    item: &Item,
    media: &str,
    boundaries: &[Time],
    allow_unbound: bool,
) -> Option<Vec<Keyframe>> {
    let (sw, sh) = match file.media.get(media)?.kind {
        MediaKind::Image { width, height } | MediaKind::Video { width, height, .. } => (width, height),
        _ => return None,
    };
    let full = centered_scale(sw, sh, file.canvas.width, file.canvas.height)?;
    let cuts = boundaries.partition_point(|&t| t <= item.start);
    let contexts = std::iter::once(item.start)
        .chain(boundaries[cuts..].iter().copied().take_while(|&t| t < item.end))
        .map(|at| (at, Frame::at(file, at).slot(track).is_some()))
        .collect::<Vec<_>>();
    if !allow_unbound && !contexts.iter().any(|&(_, slotted)| slotted) {
        return None;
    }
    let scale = |slotted| if slotted { 1.0 } else { full };
    let mut value = scale(contexts[0].1);
    let mut keys = vec![Keyframe { time: Time::ZERO, value, ease: None }];
    for (at, slotted) in contexts.into_iter().skip(1) {
        let next = scale(slotted);
        if next == value {
            continue;
        }
        let time = at - item.start;
        if time - Time(1) > keys.last().unwrap().time {
            keys.push(Keyframe { time: time - Time(1), value, ease: None });
        }
        keys.push(Keyframe { time, value: next, ease: None });
        value = next;
    }
    Some(keys)
}

fn prior_generated_scale(
    base: &Project,
    track: &str,
    item: &Item,
    look: &crate::model::Look,
    media: &str,
    boundaries: &[Time],
) -> bool {
    let Some(keys) = framing_keys(base, track, item, media, boundaries, false) else {
        return false;
    };
    if keys.len() <= 1 || look.transform.scale != keys[0].value {
        return false;
    }
    let mut motion = look.keyframes.iter().filter(|k| {
        matches!(k.property, KeyProp::X | KeyProp::Y | KeyProp::Scale | KeyProp::Rotation)
            && !k.keyframes.is_empty()
    });
    motion.next().is_some_and(|k| {
        k.property == KeyProp::Scale && !k.ease_in_out && k.keyframes == keys
    }) && motion.next().is_none()
}

fn bake_source_framing(file: &mut Project, selected: &BTreeMap<String, (String, bool)>) {
    if selected.is_empty() || file.canvas.width == 0 || file.canvas.height == 0 {
        return;
    }
    let boundaries = framing_boundaries(file);
    let mut updates = Vec::new();
    for (ti, track) in file.tracks.iter().enumerate() {
        for (ii, item) in track.items.iter().enumerate() {
            let Some((media, allow_unbound)) = selected.get(&item.id) else { continue };
            if !matches!(&item.content, Content::Video { media: m, .. } | Content::Image { media: m, .. } if m == media) {
                continue;
            }
            if let Some(keys) = framing_keys(file, &track.id, item, media, &boundaries, *allow_unbound) {
                updates.push((ti, ii, keys));
            }
        }
    }
    for (ti, ii, keys) in updates {
        let item = &mut file.tracks[ti].items[ii];
        let (Content::Video { look, .. } | Content::Image { look, .. }) = &mut item.content
            else { unreachable!() };
        look.auto_reframe = Some(true);
        look.transform.scale = keys[0].value;
        look.keyframes.retain(|t| t.property != KeyProp::Scale
            || (keys.len() == 1 && t.keyframes.is_empty()));
        if keys.len() > 1 {
            look.keyframes.push(KeyframeTrack { property: KeyProp::Scale, keyframes: keys, ease_in_out: false, repeat: None });
        }
    }
}

fn centered_scale(sw: u32, sh: u32, w: u32, h: u32) -> Option<f32> {
    (sw > 0 && sh > 0 && w > 0 && h > 0).then(|| {
        (f64::from(sw) * f64::from(h) / (f64::from(sh) * f64::from(w))).max(1.0) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::Preset;

    #[test]
    fn preset_ids_match_the_bundle_table() {
        let ids = [
            "split-horizontal",
            "split-vertical",
            "3up-horizontal",
            "3up-vertical",
            "4up-horizontal",
            "4up-vertical",
            "grid-2x2",
            "pip-bottom-right",
            "pip-bottom-left",
            "pip-top-right",
            "pip-top-left",
            "hero-top",
            "hero-bottom",
            "hero-left",
            "hero-right",
        ];
        // the reference editor frameLayout, slot bounds on a 120 by 120 canvas.
        let br = [0, 0, 120, 120];
        let tl = [0, 0, 60, 60];
        let tr = [60, 0, 120, 60];
        let bl = [0, 60, 60, 120];
        let q4 = [60, 60, 120, 120];
        let left = [0, 0, 60, 120];
        let right = [60, 0, 120, 120];
        let top = [0, 0, 120, 60];
        let bottom = [0, 60, 120, 120];
        let bounds: [&[[i32; 4]]; 15] = [
            &[left, right],
            &[top, bottom],
            &[[0, 0, 40, 120], [40, 0, 80, 120], [80, 0, 120, 120]],
            &[[0, 0, 120, 40], [0, 40, 120, 80], [0, 80, 120, 120]],
            &[[0, 0, 30, 120], [30, 0, 60, 120], [60, 0, 90, 120], [90, 0, 120, 120]],
            &[[0, 0, 120, 30], [0, 30, 120, 60], [0, 60, 120, 90], [0, 90, 120, 120]],
            &[tl, tr, bl, q4],
            &[br, [78, 78, 114, 114]],
            &[br, [6, 78, 42, 114]],
            &[br, [78, 6, 114, 42]],
            &[br, [6, 6, 42, 42]],
            &[top, bl, q4],
            &[bottom, tl, tr],
            &[left, tr, q4],
            &[right, tl, bl],
        ];
        for (((preset, _), id), expected) in Preset::OPTIONS.into_iter().zip(ids).zip(bounds) {
            let value = serde_json::json!(id);
            assert_eq!(serde_json::to_value(preset).unwrap(), value);
            assert_eq!(serde_json::from_value::<Preset>(value).unwrap(), preset);
            for (i, want) in expected.iter().enumerate() {
                let rect = super::clip_rect(preset.slot(i).unwrap(), None, (120, 120));
                assert!(rect.iter().zip(want).all(|(a, b)| (a - f64::from(*b)).abs() < 1e-10), "{id} slot {i}: {rect:?}");
            }
            assert_eq!(preset.slot(expected.len()), None, "{id}");
        }
    }
}

//! Pro timeline clips: colour labels, audio fade handles and track height presets.
use crate::theme as t;
use plastic_core::model::{COLOR_LABEL_KEY, Content, Item};
use plastic_core::ops::Op;
use plastic_core::time::Time;
use serde_json::json;
use std::cell::Cell;

pub const LABELS: [(&str, u32); 7] = [
    ("red", 0xe5484d),
    ("orange", 0xf76b15),
    ("yellow", 0xffc53d),
    ("green", 0x30a46c),
    ("blue", 0x3e63dd),
    ("purple", 0x8e4ec6),
    ("pink", 0xd6409f),
];

pub fn label_color(name: &str) -> Option<u32> {
    LABELS.iter().find(|(label, _)| *label == name).map(|(_, color)| *color)
}

/// `None` clears the label: `merge` cannot delete keys, so it writes `null`.
pub fn label_op(item: &str, label: Option<&str>) -> Op {
    Op::Patch { item: item.into(), set: json!({"unsupported": {COLOR_LABEL_KEY: label}}) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrackSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl TrackSize {
    pub const ALL: [(Self, &'static str, &'static str); 3] = [
        (Self::Small, "S", "Small tracks"),
        (Self::Medium, "M", "Medium tracks"),
        (Self::Large, "L", "Large tracks"),
    ];

    /// Row height for a non-empty track whose medium height is `base`.
    pub fn row(self, base: f32) -> f32 {
        match self {
            Self::Small => (base * 0.75).round().clamp(t::ROW_H.min(base), base),
            Self::Medium => base,
            Self::Large => (base * 1.4).round(),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Small => "timeline_tracks_small",
            Self::Medium => "timeline_tracks_medium",
            Self::Large => "timeline_tracks_large",
        }
    }
}

// ponytail: thread-local because `row_height` has no state to read; the UI runs on one thread. Move it into `Chrome` if rows ever need per-window sizes.
thread_local! {
    static SIZE: Cell<TrackSize> = const { Cell::new(TrackSize::Medium) };
}

pub fn track_size() -> TrackSize {
    SIZE.with(Cell::get)
}

pub fn set_track_size(size: TrackSize) {
    SIZE.with(|slot| slot.set(size));
}

#[derive(Clone, Debug, PartialEq)]
pub struct FadeDrag {
    pub item: String,
    pub incoming: bool,
    pub fade: Time,
    pub revision: u64,
    /// Window x of the clip edge this fade grows from.
    pub edge_x: f32,
    pub zoom: f32,
    pub duration: Time,
    pub other: Time,
}

impl FadeDrag {
    pub fn to(&self, pointer_x: f32) -> Time {
        let from_edge = if self.incoming { pointer_x - self.edge_x } else { self.edge_x - pointer_x };
        fade_from_drag(from_edge, self.zoom, self.duration, self.other)
    }
}

/// The fade to draw: the live drag if this clip is being dragged, else the stored one.
pub fn shown_fade(item: &Item, incoming: bool, drag: Option<&FadeDrag>) -> Time {
    if let Some(drag) = drag.filter(|drag| drag.item == item.id && drag.incoming == incoming) {
        return drag.fade;
    }
    stored_fade(item, incoming)
}

pub fn stored_fade(item: &Item, incoming: bool) -> Time {
    item.content.sound().and_then(|(_, _, gain, _)| if incoming { gain.fade_in } else { gain.fade_out })
        .unwrap_or(Time::ZERO)
}

/// A fade length from the pointer's distance to the clip edge, rounded to a millisecond.
/// The two fades together may not outrun the clip.
pub fn fade_from_drag(from_edge_px: f32, zoom: f32, duration: Time, other: Time) -> Time {
    let room = (duration.0 - other.0).max(0);
    let secs = f64::from(from_edge_px.max(0.)) / f64::from(zoom.max(f32::EPSILON));
    Time::from_secs_ms(secs).min(Time(room)).max(Time::ZERO)
}

pub fn fade_op(item: &Item, incoming: bool, fade: Time) -> Option<Op> {
    item.content.sound()?;
    let gain = if matches!(item.content, Content::Video { .. }) { "audio" } else { "gain" };
    let key = if incoming { "fade_in" } else { "fade_out" };
    let value = (fade > Time::ZERO).then_some(fade.0);
    (fade != stored_fade(item, incoming))
        .then(|| Op::Patch { item: item.id.clone(), set: json!({gain: {key: value}}) })
}

pub fn fade_op_for_revision(drag: &FadeDrag, item: &Item, revision: u64) -> Option<Op> {
    if drag.revision != revision || drag.item != item.id {
        return None;
    }
    fade_op(item, drag.incoming, drag.fade)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio_item() -> Item {
        serde_json::from_value(json!({
            "id": "a", "name": "A", "start": 0, "end": Time::from_millis(4000).0,
            "type": "audio", "media": "m", "src_in": 0, "gain": {"volume": 100},
        })).unwrap()
    }

    #[test]
    fn label_colours_are_fixed() {
        assert_eq!(label_color("red"), Some(0xe5484d));
        assert_eq!(label_color("pink"), Some(0xd6409f));
        assert_eq!(label_color("teal"), None);
        assert_eq!(LABELS.len(), 7);
    }

    #[test]
    fn label_op_sets_and_clears_through_the_unsupported_map() {
        assert_eq!(label_op("a", Some("red")), Op::Patch { item: "a".into(), set: json!({"unsupported": {"colorLabel": "red"}}) });
        assert_eq!(label_op("a", None), Op::Patch { item: "a".into(), set: json!({"unsupported": {"colorLabel": null}}) });
    }

    #[test]
    fn track_sizes_scale_the_medium_height() {
        assert_eq!(TrackSize::Medium.row(50.), 50.);
        assert_eq!(TrackSize::Small.row(50.), 38.);
        assert_eq!(TrackSize::Small.row(42.), 32.);
        assert_eq!(TrackSize::Small.row(34.), 29.);
        assert_eq!(TrackSize::Small.row(29.), 29.);
        assert_eq!(TrackSize::Large.row(50.), 70.);
        assert_eq!(TrackSize::Large.row(34.), 48.);
    }

    #[test]
    fn fade_from_drag_rounds_and_clamps() {
        let four = Time::from_millis(4000);
        assert_eq!(fade_from_drag(60., 120., four, Time::ZERO), Time::from_millis(500));
        assert_eq!(fade_from_drag(-30., 120., four, Time::ZERO), Time::ZERO);
        assert_eq!(fade_from_drag(1000., 120., four, Time::from_millis(1000)), Time::from_millis(3000));
        assert_eq!(fade_from_drag(10., 120., four, four), Time::ZERO);
    }

    #[test]
    fn fade_op_patches_the_right_gain_and_skips_no_ops() {
        let mut item = audio_item();
        let op = fade_op(&item, true, Time::from_millis(500)).unwrap();
        assert_eq!(op, Op::Patch { item: "a".into(), set: json!({"gain": {"fade_in": Time::from_millis(500).0}}) });
        assert_eq!(fade_op(&item, true, Time::ZERO), None);
        if let Content::Audio { gain, .. } = &mut item.content {
            gain.fade_out = Some(Time::from_millis(250));
        }
        assert_eq!(fade_op(&item, false, Time::ZERO), Some(Op::Patch {
            item: "a".into(), set: json!({"gain": {"fade_out": null}}),
        }));
        assert_eq!(fade_op(&item, false, Time::from_millis(250)), None);
    }

    #[test]
    fn fade_completion_rejects_a_stale_revision_even_when_the_item_id_matches() {
        let item = audio_item();
        let drag = FadeDrag {
            item: "a".into(), incoming: true, fade: Time::from_millis(500),
            revision: 3, edge_x: 0., zoom: 100., duration: Time::from_millis(4000), other: Time::ZERO,
        };
        assert!(fade_op_for_revision(&drag, &item, 4).is_none());
        assert!(fade_op_for_revision(&drag, &item, 3).is_some());
    }
}

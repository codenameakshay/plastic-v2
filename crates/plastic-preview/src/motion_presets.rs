//! One-click motion for video and image clips. Each preset writes ordinary keyframes in one undo
//! step, relative to the clip's own scale. For a whip between two shots, use the `whip-pan` transition.

use super::{Preview, button, flex_row, look_of, section, t};
use crate::editing::track_locked;
use crate::{Context, ops};
use gpui::{prelude::*, px};
use plastic_core::model::{Content, Easing, Item, KeyProp, Keyframe, KeyframeTrack, Project};
use plastic_core::ops::Op;
use plastic_core::time::Time;
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MotionPreset {
    SlowPushIn,
    SlowPullOut,
    PunchIn,
    RackFocusIn,
}

impl MotionPreset {
    pub(crate) const ALL: [Self; 4] = [Self::SlowPushIn, Self::SlowPullOut, Self::PunchIn, Self::RackFocusIn];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::SlowPushIn => "motion_preset_slow_push_in",
            Self::SlowPullOut => "motion_preset_slow_pull_out",
            Self::PunchIn => "motion_preset_punch_in",
            Self::RackFocusIn => "motion_preset_rack_focus_in",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::SlowPushIn => "Slow push in",
            Self::SlowPullOut => "Slow pull out",
            Self::PunchIn => "Punch in",
            Self::RackFocusIn => "Rack focus in",
        }
    }

    pub(crate) fn property(self) -> KeyProp {
        if self == Self::RackFocusIn { KeyProp::GaussianBlur } else { KeyProp::Scale }
    }
}

pub(crate) fn is_picture_clip(item: &Item) -> bool {
    matches!(item.content, Content::Video { .. } | Content::Image { .. })
}

pub(crate) fn tooltip(item: &Item, preset: MotionPreset) -> &'static str {
    let replaces = look_of(item).is_some_and(|look| look.keyframes.iter().any(|k| k.property == preset.property() && !k.keyframes.is_empty()));
    match (replaces, preset) {
        (false, _) => "Adds keyframes you can edit.",
        (true, MotionPreset::RackFocusIn) => "Replaces this clip's blur keyframes.",
        (true, _) => "Replaces this clip's scale keyframes.",
    }
}

/// `None` when the item is missing, locked, empty or not a video or image clip.
pub(crate) fn preset_op(project: &Project, item_id: &str, preset: MotionPreset) -> Option<Op> {
    let (row, index) = ops::find(project, item_id)?;
    let item = &project.tracks[row].items[index];
    if project.tracks[row].locked || !is_picture_clip(item) || item.end <= item.start {
        return None;
    }
    let look = look_of(item)?;
    let len = item.end - item.start;
    let s = look.transform.scale;
    let (from, to, time, ease) = match preset {
        MotionPreset::SlowPushIn => (s, s * 1.12, len, Easing::EaseInOut),
        MotionPreset::SlowPullOut => (s * 1.12, s, len, Easing::EaseInOut),
        MotionPreset::PunchIn => (s, s * 1.15, Time::from_millis(250).min(len), Easing::EaseOut),
        MotionPreset::RackFocusIn => (40.0, 0.0, Time::from_millis(600).min(len), Easing::EaseInOut),
    };
    let mut tracks = look.keyframes.clone();
    tracks.retain(|track| track.property != preset.property());
    tracks.push(KeyframeTrack {
        property: preset.property(),
        keyframes: vec![Keyframe { time: Time::ZERO, value: from, ease: Some(ease) }, Keyframe { time, value: to, ease: None }],
        ease_in_out: false,
        repeat: None,
    });
    Some(Op::Patch { item: item.id.clone(), set: json!({ "look": { "keyframes": tracks } }) })
}

pub(super) fn motion_presets_section(view: &Preview, item: &Item, cx: &mut Context<Preview>) -> Option<gpui::Div> {
    if !is_picture_clip(item) || view.selection.len() > 1 {
        return None;
    }
    let locked = track_locked(&view.project, &item.id);
    let mut choices = flex_row().flex_wrap().gap(px(t::XS));
    for preset in MotionPreset::ALL {
        let id = item.id.clone();
        let control = button(preset.id(), preset.label()).tooltip(t::tip(tooltip(item, preset)));
        choices = choices.child(if locked {
            control.opacity(0.45)
        } else {
            view.chrome.measured.editor_action(t::keyboard_button(control), preset.id(), cx, move |this, _, cx| {
                if let Some(op) = preset_op(&this.project, &id, preset) {
                    this.edit_with_selection(op, true);
                    cx.notify();
                }
            })
        });
    }
    Some(section("Motion presets").child(choices))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::motion::animate;

    fn picture_project(width: u32, height: u32, media_w: u32, media_h: u32, scale: f32) -> Project {
        serde_json::from_value(json!({
            "id": "p",
            "name": "Presets",
            "canvas": { "width": width, "height": height, "fps": 30, "sample_rate": 48000 },
            "media": {
                "a": { "name": "A", "path": "a.png", "type": "image", "width": media_w, "height": media_h },
                "b": { "name": "B", "path": "b.png", "type": "image", "width": media_w, "height": media_h }
            },
            "tracks": [{
                "id": "v1",
                "name": "Video 1",
                "kind": "video",
                "visible": true,
                "muted": false,
                "items": [
                    {
                        "id": "clip-a",
                        "name": "A",
                        "type": "image",
                        "media": "a",
                        "start": 0,
                        "end": "2s",
                        "look": { "transform": { "x": 0, "y": 0, "scale": scale, "rotation": 0 }, "opacity": 1 }
                    },
                    {
                        "id": "clip-b",
                        "name": "B",
                        "type": "image",
                        "media": "b",
                        "start": "2s",
                        "end": "4s",
                        "look": { "transform": { "x": 0, "y": 0, "scale": scale, "rotation": 0 }, "opacity": 1 }
                    }
                ]
            }]
        }))
        .unwrap()
    }

    #[test]
    fn slow_push_in_pull_out_and_punch_in_multiply_current_scale_and_animate_start_middle_end() {
        let base = picture_project(1920, 1080, 1920, 1080, 1.5);
        let ms = Time::from_millis;

        // Slow push in: 1.5 -> 1.68 over full 2s clip.
        let mut p = base.clone();
        let op = preset_op(&p, "clip-a", MotionPreset::SlowPushIn).unwrap();
        ops::apply(&mut p, &op).unwrap();
        let look = look_of(&p.tracks[0].items[0]).unwrap();
        let start = animate(look, ms(0)).scale;
        let mid = animate(look, ms(1000)).scale;
        let end = animate(look, ms(2000)).scale;
        assert!((start - 1.5).abs() < 1e-4, "start={start}");
        assert!((mid - 1.5 * 1.06).abs() < 1e-4, "mid={mid}");
        assert!((end - 1.5 * 1.12).abs() < 1e-4, "end={end}");

        // Slow pull out: 1.68 -> 1.5 over full 2s clip.
        let mut p = base.clone();
        let op = preset_op(&p, "clip-a", MotionPreset::SlowPullOut).unwrap();
        ops::apply(&mut p, &op).unwrap();
        let look = look_of(&p.tracks[0].items[0]).unwrap();
        assert!((animate(look, ms(0)).scale - 1.5 * 1.12).abs() < 1e-4);
        assert!((animate(look, ms(1000)).scale - 1.5 * 1.06).abs() < 1e-4);
        assert!((animate(look, ms(2000)).scale - 1.5).abs() < 1e-4);

        // Punch in: 1.5 -> 1.725 quickly, then holds through middle and end.
        let mut p = base.clone();
        let op = preset_op(&p, "clip-a", MotionPreset::PunchIn).unwrap();
        ops::apply(&mut p, &op).unwrap();
        let look = look_of(&p.tracks[0].items[0]).unwrap();
        let p_start = animate(look, ms(0)).scale;
        let p_ramp = animate(look, ms(125)).scale;
        let p_mid = animate(look, ms(1000)).scale;
        let p_end = animate(look, ms(2000)).scale;
        assert!((p_start - 1.5).abs() < 1e-4);
        assert!(p_ramp > p_start && p_ramp < 1.5 * 1.15, "ramp={p_ramp}");
        assert!((p_mid - 1.5 * 1.15).abs() < 1e-4);
        assert!((p_end - 1.5 * 1.15).abs() < 1e-4);
    }

    #[test]
    fn rack_focus_in_clears_blur_and_preserves_other_keyframe_tracks() {
        let mut p = picture_project(1920, 1080, 1920, 1080, 1.0);
        let ms = Time::from_millis;
        // Seed an unrelated opacity track to prove presets only replace their own property.
        ops::apply(
            &mut p,
            &Op::Patch {
                item: "clip-a".into(),
                set: json!({
                    "look": {
                        "keyframes": [{
                            "property": "opacity",
                            "ease_in_out": false,
                            "keyframes": [{"time": 0, "value": 0.5}]
                        }]
                    }
                }),
            },
        )
        .unwrap();

        let op = preset_op(&p, "clip-a", MotionPreset::RackFocusIn).unwrap();
        ops::apply(&mut p, &op).unwrap();
        let look = look_of(&p.tracks[0].items[0]).unwrap();
        assert!((animate(look, ms(0)).blur - 40.0).abs() < 1e-4);
        assert!((animate(look, ms(300)).blur - 20.0).abs() < 1e-4);
        assert!((animate(look, ms(2000)).blur - 0.0).abs() < 1e-4);
        assert!((animate(look, ms(0)).opacity - 0.5).abs() < 1e-4, "unrelated track must stay");
    }

    #[test]
    fn tooltip_warns_when_replacing_keyframes_and_locked_or_missing_clips_are_refused() {
        let mut p = picture_project(1920, 1080, 1920, 1080, 1.0);
        assert_eq!(
            tooltip(&p.tracks[0].items[0], MotionPreset::SlowPushIn),
            "Adds keyframes you can edit."
        );

        let op = preset_op(&p, "clip-a", MotionPreset::SlowPushIn).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert_eq!(
            tooltip(&p.tracks[0].items[0], MotionPreset::SlowPushIn),
            "Replaces this clip's scale keyframes."
        );
        assert_eq!(
            tooltip(&p.tracks[0].items[0], MotionPreset::RackFocusIn),
            "Adds keyframes you can edit."
        );

        // Missing item (empty selection) never panics.
        assert!(preset_op(&p, "", MotionPreset::SlowPushIn).is_none());
        assert!(preset_op(&p, "missing", MotionPreset::PunchIn).is_none());

        // Locked tracks never change.
        p.tracks[0].locked = true;
        for preset in MotionPreset::ALL {
            assert!(preset_op(&p, "clip-a", preset).is_none());
        }
    }

    #[test]
    fn preset_keyframes_round_trip_through_tsx_unchanged() {
        for preset in MotionPreset::ALL {
            let mut p = picture_project(1920, 1080, 1920, 1080, 1.25);
            let op = preset_op(&p, "clip-a", preset).unwrap();
            ops::apply(&mut p, &op).unwrap();
            let tsx = plastic_core::tsx::print(&p, "presets");
            let reapplied = plastic_core::tsx::apply(None, &p, &tsx, &std::env::temp_dir(), true)
                .unwrap()
                .project;
            assert_eq!(
                reapplied.tracks[0].items, p.tracks[0].items,
                "TSX round-trip changed preset {preset:?}"
            );
        }
    }

    #[test]
    fn rendered_frames_reflect_push_in_and_rack_focus_presets() {
        use plastic_render::export::Frames;
        use std::sync::Arc;

        let dir = std::env::temp_dir().join(format!("plastic-motion-presets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make_pattern = |path: &std::path::Path, accent: [u8; 4]| {
            let mut img = image::RgbaImage::new(64, 36);
            for (x, y, px) in img.enumerate_pixels_mut() {
                *px = if ((x / 8) + (y / 8)) % 2 == 0 {
                    image::Rgba(accent)
                } else {
                    image::Rgba([20, 20, 24, 255])
                };
            }
            img.save(path).unwrap();
        };
        make_pattern(&dir.join("a.png"), [240, 200, 60, 255]);
        make_pattern(&dir.join("b.png"), [60, 180, 240, 255]);

        let base = picture_project(64, 36, 64, 36, 1.0);
        for (preset, f_start, f_mid, f_end) in [
            (MotionPreset::SlowPushIn, 0, 30, 59),
            (MotionPreset::RackFocusIn, 0, 9, 30),
        ] {
            let mut p = base.clone();
            let op = preset_op(&p, "clip-a", preset).unwrap();
            ops::apply(&mut p, &op).unwrap();
            let mut frames = Frames::new(Arc::new(p), &dir, 64, 36).unwrap();
            let a = frames.render(f_start).unwrap().to_vec();
            let b = frames.render(f_mid).unwrap().to_vec();
            let c = frames.render(f_end).unwrap().to_vec();
            assert_ne!(a, b, "{preset:?} start and mid frames should differ");
            assert_ne!(b, c, "{preset:?} mid and end frames should differ");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

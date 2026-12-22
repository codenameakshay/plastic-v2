use super::*;
use plastic_core::model::{Content, Easing, Keyframe};
use plastic_core::time::Time;

fn lane_project() -> Project {
    let mut project = crate::tests::project();
    project.media.insert(
        "media".into(),
        plastic_core::model::Media {
            name: "Clip".into(),
            path: "clip.mp4".into(),
            kind: plastic_core::model::MediaKind::Video {
                width: 1920,
                height: 1080,
                duration: Time::from_millis(5000),
                has_audio: false,
            },
        },
    );
    let track = &mut project.tracks[0];
    let item = &mut track.items[0];
    let ms = Time::from_millis;
    item.start = ms(1000);
    item.end = ms(2000);
    let Content::Video { look, .. } = &mut item.content else { panic!("expected video") };
    let property = |property, times: &[i64]| KeyframeTrack {
        property,
        keyframes: times.iter().map(|&time| Keyframe { time: ms(time), value: 1., ease: None }).collect(),
        ease_in_out: false,
        repeat: None,
    };
    look.keyframes = vec![property(KeyProp::Scale, &[750, 250, -5, 1000]), property(KeyProp::X, &[500])];
    project
}

#[test]
fn navigation_stays_in_the_chosen_property_and_visible_clip_range() {
    let project = lane_project();
    let track = &project.tracks[0];
    let entries: Vec<_> = lanes(track).collect();
    assert_eq!(entries.len(), 2);
    let (item, scale) = entries[0];
    let (_, x) = entries[1];
    assert_eq!(lane_target(item, scale, 30, 60, true), Some(75));
    assert_eq!(lane_target(item, scale, 75, 60, true), Some(105));
    assert_eq!(lane_target(item, scale, 105, 60, true), None);
    assert_eq!(lane_target(item, scale, 105, 60, false), Some(75));
    assert_eq!(lane_target(item, scale, 75, 60, false), None);
    assert_eq!(lane_target(item, x, 75, 60, true), Some(90));
}

#[test]
fn clicking_dragging_and_deleting_a_lane_keyframe_seeks_clamps_and_keeps_the_clip() {
    let mut project = lane_project();
    let ms = Time::from_millis;
    let id = project.tracks[0].items[0].id.clone();

    // Selecting a diamond seeks to item.start + key.time on the timeline.
    assert_eq!(keyframe_seek_frame(&project.tracks[0].items[0], ms(250), 60), 75);

    // Dragging past the clip start clamps to 0; dragging onto an existing key at 750ms refuses collision.
    let sel = workflow::KeySelection::new(id.clone(), KeyProp::Scale, ms(250));
    assert_eq!(clamped_drag_frames(&project, &sel, -50, 60), Some(-15));
    assert_eq!(clamped_drag_frames(&project, &sel, 30, 60), None, "750ms already has a key");
    assert_eq!(clamped_drag_frames(&project, &sel, 6, 60), Some(6));

    // Commit one whole-frame drag (6 frames @ 60fps = +100ms -> 350ms).
    let (op, moved) = workflow::move_key_by_frames(&project, &sel, 6, 60).unwrap();
    ops::apply(&mut project, &op).unwrap();
    assert_eq!(moved.time(), ms(350));
    assert_eq!(moved.indices(&project.tracks[0].items[0]), Some((0, 1)));

    // Delete removes only the selected keyframe; the clip and other keys remain.
    let del = workflow::delete_key_op(&project, &moved).unwrap();
    ops::apply(&mut project, &del).unwrap();
    assert_eq!(project.tracks[0].items.len(), 1, "clip must stay after keyframe delete");
    let scale_lane = &panels::look_of(&project.tracks[0].items[0]).unwrap().keyframes[0];
    assert!(!scale_lane.keyframes.iter().any(|k| k.time == ms(350)));
}

#[test]
fn lane_context_actions_toggle_easing_copy_paste_and_refuse_locked_tracks() {
    let mut project = lane_project();
    let ms = Time::from_millis;
    let id = project.tracks[0].items[0].id.clone();

    // Toggle easing to EaseInOut, then back to Linear, and verify TSX round-trip.
    let ease_op = workflow::lane_easing_op(&project, &id, KeyProp::Scale, Easing::EaseInOut).unwrap();
    ops::apply(&mut project, &ease_op).unwrap();
    assert!(panels::look_of(&project.tracks[0].items[0]).unwrap().keyframes[0].ease_in_out);
    let printed = plastic_core::tsx::print(&project, "lanes");
    let reapplied = plastic_core::tsx::apply(None, &project, &printed, &std::env::temp_dir(), true)
        .unwrap()
        .project;
    assert_eq!(reapplied.tracks[0].items, project.tracks[0].items);

    let linear_op = workflow::lane_easing_op(&project, &id, KeyProp::Scale, Easing::Linear).unwrap();
    ops::apply(&mut project, &linear_op).unwrap();
    assert!(!panels::look_of(&project.tracks[0].items[0]).unwrap().keyframes[0].ease_in_out);

    // Copy X keyframes and paste at playhead 1.2s (local 200ms).
    let copied = workflow::copy_keyframes(&project.tracks[0].items[0], KeyProp::X).unwrap();
    let paste_op = workflow::paste_keyframes_op(&project, &id, &copied, ms(1200)).unwrap();
    ops::apply(&mut project, &paste_op).unwrap();
    let x_lane = panels::look_of(&project.tracks[0].items[0])
        .unwrap()
        .keyframes
        .iter()
        .find(|t| t.property == KeyProp::X)
        .unwrap();
    assert_eq!(x_lane.keyframes.len(), 2);
    assert_eq!(x_lane.keyframes[0].time, ms(200));
    assert_eq!(x_lane.keyframes[1].time, ms(500));

    // Locked tracks refuse drag clamping, easing, paste, and delete.
    project.tracks[0].locked = true;
    let sel = workflow::KeySelection::new(id.clone(), KeyProp::X, ms(200));
    assert_eq!(clamped_drag_frames(&project, &sel, 3, 60), None);
    assert!(workflow::lane_easing_op(&project, &id, KeyProp::Scale, Easing::EaseInOut).is_none());
    assert!(workflow::paste_keyframes_op(&project, &id, &copied, ms(1300)).is_none());
    assert!(workflow::delete_key_op(&project, &sel).is_none());
}

#[test]
fn every_diamond_keeps_its_own_place_in_the_lane() {
    let measured = crate::chrome::Measured::default();
    let mut diamond = placed(&measured, gpui::div().id("key"), "key".into(), 40.);
    assert_eq!(diamond.style().position, Some(gpui::Position::Absolute), "relative diamonds stack below the lane");
}

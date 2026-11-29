use super::*;
use plastic_core::layout::{Frame, Slot};
use plastic_core::model::{Media, MediaKind};
use plastic_core::time::Time;

#[test]
fn rebinding_and_clearing_a_slot_changes_only_its_layout() {
    let mut project = crate::tests::project();
    project.media.insert("media".into(), Media {
        name: "Picture".into(), path: "picture.mp4".into(),
        kind: MediaKind::Video { duration: Time::from_millis(6000), width: 320, height: 180, has_audio: false },
    });
    let original = project.tracks[0].id.clone();
    for (id, kind) in [("camera", TrackKind::Video), ("layout", TrackKind::Layout), ("sound", TrackKind::Audio)] {
        ops::apply(&mut project, &Op::AddTrack { id: id.into(), name: id.into(), kind, index: usize::MAX }).unwrap();
    }
    let start = Time::ZERO;
    project.tracks[2].items.push(Item {
        id: "grid".into(), name: "Grid".into(), start, end: Time::from_millis(2000),
        content: Content::LayoutSwitch { preset: Preset::SplitHorizontal, slots: vec![
            Binding { slot_index: 0, track_id: original.clone() },
            Binding { slot_index: 1, track_id: "camera".into() },
        ] },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    });
    let before = project.clone();
    assert!(bind_slot(&project, "grid", 0, Some("sound")).is_none());
    assert!(bind_slot(&project, "grid", 2, Some("camera")).is_none());
    assert!(bind_slot(&project, "grid", 1, Some("camera")).is_none());
    let edit = bind_slot(&project, "grid", 0, Some("camera")).unwrap();
    ops::apply(&mut project, &edit).unwrap();
    let frame = Frame::at(&project, start);
    assert_eq!(frame.slot("camera"), Some(Slot([0., 0., 0.5, 1.])));
    assert_eq!(frame.slot(&original), None);
    let clear = bind_slot(&project, "grid", 0, None).unwrap();
    ops::apply(&mut project, &clear).unwrap();
    assert_eq!(Frame::at(&project, start).slot("camera"), None);
    assert_eq!(project.tracks[0..2], before.tracks[0..2]);
    project.tracks[2].locked = true;
    assert!(bind_slot(&project, "grid", 0, Some(&original)).is_none());
}

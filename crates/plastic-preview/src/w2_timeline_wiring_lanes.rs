use super::*;
use plastic_core::model::{Content, Keyframe};
use plastic_core::time::Time;

#[test]
fn navigation_stays_in_the_chosen_property_and_visible_clip_range() {
    let mut project = crate::tests::project();
    let track = &mut project.tracks[0];
    let item = &mut track.items[0];
    let ms = Time::from_millis;
    item.start = ms(1000);
    item.end = ms(2000);
    let Content::Video { look, .. } = &mut item.content else { panic!("expected video") };
    let property = |property, times: &[i64]| KeyframeTrack {
        property,
        keyframes: times.iter().map(|&time| Keyframe { time: ms(time), value: 0., ease: None }).collect(),
        ease_in_out: false,
        repeat: None,
    };
    look.keyframes = vec![property(KeyProp::Scale, &[750, 250, -5, 1000]), property(KeyProp::X, &[500])];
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

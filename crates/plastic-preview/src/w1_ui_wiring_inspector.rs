use super::*;
use plastic_core::model::{Grade, Rgb, Speed};

#[test]
fn grade_compare_keeps_framing_and_other_clips_untouched() {
    let mut project = crate::tests::project();
    let title = &mut project.tracks[0].items[0];
    let Content::Video { look, .. } = &mut title.content else { panic!("expected video") };
    look.opacity = 0.65;
    look.transform.x = 18.;
    let neutral = Rgb { r: 0., g: 0., b: 0., y: None };
    look.grade = Some(Grade { offset: neutral, lift: neutral, gamma: neutral, gain: neutral, saturation: 1. });
    look.color = serde_json::from_value(serde_json::json!({"sliders":{"exposure":1.0}})).unwrap();
    let mut other = title.clone();
    other.id = "other".into();
    project.tracks[0].items.push(other);
    let snapshot = project.clone();

    let raw = without_grade(&project, "clip").expect("grade to bypass");
    let look = crate::panels::look_of(&raw.tracks[0].items[0]).unwrap();
    assert!(look.grade.is_none() && look.color.is_empty());
    assert_eq!(look.opacity, 0.65);
    assert_eq!(look.transform.x, 18.);
    assert_eq!(raw.tracks[0].items[1], snapshot.tracks[0].items[1]);
    assert!(without_grade(&raw, "clip").is_none());
    assert_eq!(project, snapshot, "preview compare must not edit the project");
}

#[test]
fn cut_thumbnails_sample_trimmed_first_and_last_output_frames() {
    let mut item = crate::tests::project().tracks[0].items[0].clone();
    item.start = Time::from_millis(1000);
    item.end = Time::from_millis(3000);
    let Content::Video { src_in, speed, .. } = &mut item.content else { panic!("expected video") };
    *src_in = Time::from_millis(2000);
    *speed = Speed { rate: 2., source_end: Some(Time::from_millis(6000)), ..Default::default() };
    assert_eq!(source_endpoint(&item, false, 24).unwrap().1, Time::from_millis(2000));
    assert_eq!(source_endpoint(&item, true, 24).unwrap().1, Time::from_millis(6000) - Time::of_frame(2, 24));
    let Content::Video { speed, .. } = &mut item.content else { unreachable!() };
    speed.reverse = true;
    let incoming = source_endpoint(&item, false, 24).unwrap().1;
    let outgoing = source_endpoint(&item, true, 24).unwrap().1;
    assert!(incoming < Time::from_millis(6000) && incoming > Time::from_millis(5999), "{incoming:?}");
    assert!(outgoing > Time::from_millis(2082) && outgoing < Time::from_millis(2084), "{outgoing:?}");
}

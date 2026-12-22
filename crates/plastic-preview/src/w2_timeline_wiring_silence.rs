use super::*;
use plastic_core::model::{Gain, Speed};

#[test]
fn silence_fragments_keep_reverse_source_order_and_shift_only_their_lane() -> Result<()> {
    let mut project = crate::tests::project();
    let ms = Time::from_millis;
    let track = &mut project.tracks[0];
    let item = &mut track.items[0];
    let Content::Video { audio, src_in, speed, .. } = &mut item.content else { unreachable!() };
    *audio = Some(Gain::UNITY);
    *src_in = ms(1000);
    *speed = Speed { rate: 2., reverse: true, source_end: Some(ms(5000)), ..Default::default() };
    let mut following = item.clone();
    following.id = "following".into();
    following.start = ms(2400);
    following.end = ms(4400);
    track.items.push(following);
    let mut other = track.clone();
    other.id = "other".into();
    for item in &mut other.items { item.id.push_str("-other"); }
    project.tracks.push(other.clone());
    project.media.insert("media".into(), plastic_core::model::Media {
        name: "Media".into(), path: PathBuf::from("media.wav"),
        kind: MediaKind::Video { duration: ms(6000), width: 320, height: 180, has_audio: true },
    });
    replace_silences(&mut project, "clip", &[(ms(2250), ms(3750))])?;
    let [first, second, tail] = project.tracks[0].items.as_slice() else { panic!("expected two kept spans and a tail") };
    assert_eq!((first.start, first.end, first.content.sound().unwrap().1), (ms(0), ms(625), ms(3750)));
    assert_eq!((second.start, second.end, second.content.sound().unwrap().1), (ms(625), ms(1250), ms(1000)));
    assert_eq!((tail.start, tail.end), (ms(1650), ms(3650)));
    assert_eq!(project.tracks[1], other);
    Ok(())
}

#[test]
fn cutting_silence_preserves_animation_on_retained_frames() -> Result<()> {
    use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack};
    let mut project = crate::tests::project();
    let item = &mut project.tracks[0].items[0];
    let ms = Time::from_millis;
    let Content::Video { audio, look, .. } = &mut item.content else { unreachable!() };
    *audio = Some(Gain::UNITY);
    look.keyframes = vec![KeyframeTrack { property: KeyProp::X, ease_in_out: false,
        keyframes: vec![Keyframe { time: ms(0), value: 0., ease: None }, Keyframe { time: ms(2000), value: 200., ease: None }], repeat: None }];
    let parts = clip_segments(item, &[(ms(500), ms(1000))])?;
    for (part, value) in parts.iter().zip([25., 125.]) {
        let Content::Video { look, .. } = &part.content else { unreachable!() };
        assert_eq!(plastic_core::motion::keyframe_value(&look.keyframes[0], ms(250)), Some(value));
    }
    assert_eq!(parts.len(), 2);
    let Content::Video { look, .. } = &mut item.content else { unreachable!() };
    look.keyframes[0].ease_in_out = true;
    let eased = look.keyframes[0].clone();
    for (part, start) in clip_segments(item, &[(ms(500), ms(1000))])?.iter().zip([0, 1000]) {
        let Content::Video { look, .. } = &part.content else { unreachable!() };
        for t in [0, 250, 450] {
            let value = |track, at| plastic_core::motion::keyframe_value(track, ms(at)).unwrap();
            assert!((value(&look.keyframes[0], t) - value(&eased, start + t)).abs() < 0.01);
        }
    }
    Ok(())
}

#[test]
fn cutting_silence_keeps_the_shake_and_the_mask_outline_running() -> Result<()> {
    use plastic_core::fx::{Mask, PathKey, Shake, Shape};
    let mut project = crate::tests::project();
    let item = &mut project.tracks[0].items[0];
    let ms = Time::from_millis;
    let Content::Video { audio, look, .. } = &mut item.content else { unreachable!() };
    *audio = Some(Gain::UNITY);
    let path = |at| PathKey { time: ms(at), points: vec![[0., 0.], [1., 0.], [1., 1.]] };
    look.fx.shake = Some(Shake { amount: 9., frequency: 8., rotation: 0., decay: 0., seed: 0., offset: 0. });
    look.fx.mask = Some(Mask { shape: Shape::Polygon { points: path(0).points }, feather: 0., expand: 0., invert: false, track: None, path: vec![path(0), path(2000)] });
    let parts = clip_segments(item, &[(ms(500), ms(1000))])?;
    let Content::Video { look, .. } = &parts[1].content else { unreachable!() };
    assert_eq!((look.fx.shake.unwrap().offset, look.fx.mask.as_ref().unwrap().path[1].time), (1., ms(1000)));
    Ok(())
}

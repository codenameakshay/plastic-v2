use super::*;
use plastic_core::model::{Gain, Media, Speed};
use plastic_core::plan::{audio_clips_with_solo, audio_segments_with_solo, plan_at};
use plastic_core::time::Time;

fn fixture() -> Project {
    let mut project = crate::tests::project();
    let content = &mut project.tracks[0].items[0].content;
    let Content::Video { media, src_in, audio, audio_source, speed, .. } = content else {
        panic!("expected video");
    };
    project.media.insert(media.clone(), Media {
        name: media.clone(), path: "picture.mp4".into(),
        kind: MediaKind::Video {
            duration: Time::from_millis(20_000), width: 320, height: 180, has_audio: true,
        },
    });
    project.media.insert("voice".into(), Media {
        name: "Voice".into(), path: "voice.wav".into(),
        kind: MediaKind::Audio { duration: Time::from_millis(20_000) },
    });
    *src_in = Time::from_millis(500);
    *audio = Some(Gain { volume: 63, fade_in: Some(Time::from_millis(100)), ..Gain::UNITY });
    *audio_source = Some("voice".into());
    *speed = Speed { rate: 1.5, ..Speed::default() };
    assert!(project.problems().is_empty(), "{:?}", project.problems());
    project
}

#[test]
fn detach_moves_the_trimmed_mix_to_an_editable_audio_track_without_changing_picture() {
    let original = fixture();
    let mut project = original.clone();
    let ids = [project.tracks[0].items[0].id.clone()];
    let before = audio_clips_with_solo(&project);
    assert_eq!(before.len(), 1);
    let track_count = project.tracks.len();
    let op = detach_op(&project, &ids).unwrap();
    ops::apply(&mut project, &op).unwrap();
    assert_eq!(project.tracks.len(), track_count + 1);
    assert_eq!(project.tracks.last().unwrap().kind, TrackKind::Audio);
    assert_eq!(project.tracks.last().unwrap().items[0].content.sound(), original.tracks[0].items[0].content.sound());
    assert!(project.tracks[0].items[0].content.sound().is_none());
    assert_eq!(audio_clips_with_solo(&project), before);
    let at = Time::from_millis(500);
    assert_eq!(plan_at(&project, at)[0].item.id, plan_at(&original, at)[0].item.id);
    assert!(detach_op(&project, &ids).is_none(), "a second detach must not duplicate the audio");
}

#[test]
fn mixed_selection_mutes_together_and_unmutes_with_original_levels() {
    let mut project = fixture();
    let video = project.tracks[0].items[0].id.clone();
    let mut second = project.tracks[0].items[0].clone();
    second.id = "already-muted".into();
    second.start = Time::from_millis(2500);
    second.end = Time::from_millis(4500);
    let Content::Video { audio: Some(gain), .. } = &mut second.content else { panic!("missing gain") };
    gain.muted = Some(true);
    gain.volume = 44;
    let ids = [video, second.id.clone()];
    project.tracks[0].items.push(second);
    let original = audio_clips_with_solo(&project);
    assert_eq!(original.len(), 1);
    assert_eq!(mute_intent(&project, &ids), Some(true));
    let op = mute_op(&project, &ids).unwrap();
    ops::apply(&mut project, &op).unwrap();
    assert!(audio_clips_with_solo(&project).is_empty());
    assert_eq!(mute_intent(&project, &ids), Some(false));
    let op = mute_op(&project, &ids).unwrap();
    ops::apply(&mut project, &op).unwrap();
    let clips = audio_clips_with_solo(&project);
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0], original[0]);
    assert_eq!(clips[1].gain, 0.44);
    project.tracks[0].locked = true;
    assert!(mute_op(&project, &ids).is_none());
    assert!(detach_op(&project, &ids).is_none());
}

#[test]
fn detach_keeps_jumpcut_crossfades_and_refuses_to_split_a_join() {
    use plastic_core::audio_join::{CUT_KEY, RecordedCut};
    let mut project = fixture();
    let ms = Time::from_millis;
    let left = &mut project.tracks[0].items[0];
    let Content::Video { audio, speed, .. } = &mut left.content else { panic!("expected video"); };
    *audio = Some(Gain::UNITY);
    *speed = Speed::default();
    left.unsupported.insert(CUT_KEY.into(), serde_json::json!([RecordedCut {
        media: "voice".into(), from: 2.5, to: 3.5, reason: "retake".into(),
        words: Vec::new(), crossfade: true, handle_limits: Some([0.5, 0.5]),
    }]));
    let mut right = left.clone();
    right.id = "after-cut".into();
    right.start = ms(2000);
    right.end = ms(4000);
    let Content::Video { src_in, .. } = &mut right.content else { panic!("expected video"); };
    *src_in = ms(3500);
    let ids = [left.id.clone(), right.id.clone()];
    project.tracks[0].items.push(right);
    let before = audio_segments_with_solo(&project);
    assert!(before[0].dst_end > before[1].dst_start, "fixture must crossfade");
    let mut detached = project.clone();
    ops::apply(&mut detached, &detach_op(&project, &ids).unwrap()).unwrap();
    assert_eq!(audio_segments_with_solo(&detached), before);
    assert!(detach_op(&project, &ids[..1]).is_none(), "detaching half a join must not change the mix");
}

use super::*;
use plastic_core::model::{Gain, Speed};

#[test]
fn selected_clip_gets_the_processed_mix_without_touching_reuses_of_the_source() -> Result<()> {
    let (project, selected) = fixture();
    for (action, label) in [(AudioAction::Clean, "cleaned-voice"), (AudioAction::RemoveMusic, "no_music")] {
        let next = apply_audio(&project, &selected, action, vec![stem(label)])?;
        let (row, index) = ops::find(&next, &selected).unwrap();
        let clip = &next.tracks[row].items[index];
        assert_eq!(clip.content.media(), Some("media"));
        assert_eq!(clip.content.sound().unwrap().0, label);
        let before = &project.tracks[row].items[index];
        assert_eq!((clip.start, clip.end), (before.start, before.end));
        assert_eq!(clip.content.sound().unwrap().1, before.content.sound().unwrap().1);
        let segments = plastic_core::plan::audio_segments(&next);
        assert_eq!(segments.iter().filter(|segment| segment.media == label).count(), 1);
        assert_eq!(segments.iter().filter(|segment| segment.media == "media").count(), 1);
    }
    Ok(())
}

#[test]
fn stems_share_picture_trim_and_rate_and_original_mix_does_not_play() -> Result<()> {
    let (project, selected) = fixture();
    let next = apply_audio(&project, &selected, AudioAction::SplitVocals, vec![stem("vocals"), stem("no_vocals")])?;
    let (row, index) = ops::find(&next, &selected).unwrap();
    let clip = &next.tracks[row].items[index];
    assert_eq!(clip.content.media(), Some("media"));
    assert!(clip.content.sound().is_none());
    let source = &project.tracks[row].items[index];
    for (lane, label) in next.tracks[1..].iter().zip(["vocals", "no_vocals"]) {
        let stem = &lane.items[0];
        assert_eq!((stem.start, stem.end), (source.start, source.end));
        let (_, trim, gain, speed) = source.content.sound().unwrap();
        assert_eq!(stem.content.sound(), Some((label, trim, gain, speed)));
    }
    let segments = plastic_core::plan::audio_segments(&next);
    assert_eq!(segments.iter().filter(|segment| segment.media == "media").count(), 1);
    assert_eq!(segments.iter().filter(|segment| ["vocals", "no_vocals"].contains(&segment.media.as_str())).count(), 2);
    Ok(())
}

fn stem(label: &str) -> (String, Media) {
    (label.into(), Media {
        name: label.into(), path: format!("{label}.wav").into(),
        kind: MediaKind::Audio { duration: Time::from_millis(4000) },
    })
}

fn fixture() -> (Project, String) {
    let mut project = crate::tests::project();
    project.media.insert("media".into(), Media {
        name: "Mixed source".into(), path: "source.mp4".into(),
        kind: MediaKind::Video { duration: Time::from_millis(4000), width: 320, height: 180, has_audio: true },
    });
    let clip = &mut project.tracks[0].items[0];
    let Content::Video { audio, src_in, speed, .. } = &mut clip.content else { unreachable!() };
    *audio = Some(Gain { volume: 60, fade_in: Some(Time::from_millis(250)), ..Gain::UNITY });
    *src_in = Time::from_millis(1000);
    *speed = Speed { rate: 1.25, ..Speed::default() };
    let mut other = clip.clone();
    let selected = clip.id.clone();
    other.id = "other-clip".into();
    other.start = Time::from_millis(3000);
    other.end = Time::from_millis(5000);
    project.tracks[0].items.push(other);
    (project, selected)
}

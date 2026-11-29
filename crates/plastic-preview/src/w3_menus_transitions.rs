use super::*;
use plastic_core::ops;
use plastic_core::model::{Media, MediaKind};

#[test]
fn near_cut_accepts_less_than_ten_milliseconds_and_preserves_both_edges() {
    let ms = Time::from_millis;
    for distance in [-10, -9, 0, 9, 10] {
        let mut project = crate::tests::project();
        project.media.insert("media".into(), Media {
            name: "Picture".into(), path: "picture.mp4".into(),
            kind: MediaKind::Video { duration: ms(6000), width: 320, height: 180, has_audio: false },
        });
        ops::apply(&mut project, &Op::Split { item: "clip".into(), at: ms(1250) }).unwrap();
        project.tracks[0].items[1].start = ms(1250 + distance);
        let expected = project.tracks[0].items[1].start;
        let result = transition_at_playhead(&project, ms(1250), ms(20), &[]);
        if distance == -10 || distance == 10 {
            assert!(result.is_none());
            continue;
        }
        let (focus, add) = result.unwrap();
        ops::apply(&mut project, &add.unwrap()).unwrap();
        let left = &project.tracks[0].items[0];
        let right = &project.tracks[0].items[1];
        assert_eq!((left.end, right.start), (ms(1250), expected));
        assert_eq!(focus, right.id);
        let outgoing = crate::panels::look_of(left).unwrap().transition_out.as_ref().unwrap();
        let incoming = crate::panels::look_of(right).unwrap().transition_in.as_ref().unwrap();
        assert_eq!(outgoing, incoming);
    }
}

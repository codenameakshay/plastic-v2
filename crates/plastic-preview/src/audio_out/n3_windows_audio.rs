use super::{EditorAudioLease, gate_output};
use crate::project_sleep::n3_windows_sleep::Scratch;

#[test]
fn n3_windows_background_audio_zeros_device_samples() {
    let mix = [0.5, -0.75, 0.25, -0.125];
    let mut active = mix;
    let mut background = mix;
    gate_output(&mut active, true);
    gate_output(&mut background, false);
    assert_eq!(active, mix);
    assert_eq!(background, [0.0; 4]);
}

#[test]
fn only_one_editor_can_send_audio_during_activation_handoff() {
    let scratch = Scratch::new();
    let path = scratch.path().join("audio.lock");
    let mut old = EditorAudioLease::open(&path).unwrap();
    let mut next = EditorAudioLease::open(&path).unwrap();
    let sample = [0.5];
    let mut from_old = sample;
    let mut from_next = sample;
    gate_output(&mut from_old, old.acquire());
    gate_output(&mut from_next, next.acquire());
    assert_eq!((from_old, from_next), (sample, [0.0]));

    old.release();
    let mut from_old = sample;
    let mut from_next = sample;
    gate_output(&mut from_next, next.acquire());
    gate_output(&mut from_old, old.acquire());
    assert_eq!((from_old, from_next), ([0.0], sample));
}

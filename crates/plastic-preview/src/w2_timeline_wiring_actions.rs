use super::*;

#[test]
fn plain_m_t_and_delete_leave_modifiers_for_other_commands() {
    for (key, expected) in [
        ("m", Some(Shortcut::Mute)),
        ("t", Some(Shortcut::Transition)),
        ("delete", Some(Shortcut::Delete)),
        ("backspace", Some(Shortcut::Delete)),
        ("shift-m", None),
        ("shift-t", None),
        ("shift-backspace", None),
        ("cmd-m", None),
        ("ctrl-t", None),
    ] {
        assert_eq!(Shortcut::from_key(&Keystroke::parse(key).unwrap()), expected, "{key}");
    }
}

#[test]
fn selected_gap_is_bound_to_the_same_track_and_edges() {
    let mut project = crate::tests::project();
    let ms = Time::from_millis;
    let mut right = project.tracks[0].items[0].clone();
    right.id = "right".into();
    right.start = ms(4000);
    right.end = ms(5000);
    project.tracks[0].items.push(right);
    let selected = GapSelection::at(&project.tracks[0], ms(3000)).unwrap();
    let mut changed = project.clone();
    changed.tracks[0].items[1].start = ms(3900);
    assert!(selected.close(&changed).is_none());
    let mut locked = project.clone();
    locked.tracks[0].locked = true;
    assert!(selected.close(&locked).is_none());
    let op = selected.close(&project).unwrap();
    ops::apply(&mut project, &op).unwrap();
    assert_eq!(project.tracks[0].items[1].start, ms(2000));
}

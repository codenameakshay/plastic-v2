use super::*;
use crate::project_menus::{ProjectMenu, active_shortcut_matches};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("plastic-x2-{}", crate::u5_projects::unique_suffix()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) { std::fs::remove_dir_all(&self.0).unwrap(); }
}

fn spec(id: &str) -> &'static ShortcutSpec {
    SHORTCUTS.iter().find(|spec| spec.id == id).unwrap()
}

fn press(key: &str) -> Keystroke { Keystroke::parse(key).unwrap() }

fn timeline_action(keymap: &Keymap, key: &str) -> Option<Shortcut> {
    keymap.all_bindings_for_input(&[press(key)]).first()
        .and_then(|binding| binding.action().as_any().downcast_ref::<Shortcut>().copied())
}

fn help_key(bindings: &Bindings, label: &str) -> String {
    active_shortcut_matches(bindings, label).find(|(_, name, _)| *name == label).unwrap().2
}

#[test]
fn speed_shortcuts_keep_the_frame_and_keyframe_bindings() {
    for preset in Preset::ALL {
        let bindings = Bindings::for_preset(preset);
        for key in ["shift-.", ">"] {
            assert_eq!(bindings.command(&press(key)), Some(FasterPlayback));
        }
        for key in ["shift-,", "<"] {
            assert_eq!(bindings.command(&press(key)), Some(SlowerPlayback));
        }
        assert_eq!(bindings.command(&press(".")), Some(FrameForward));
        assert_eq!(bindings.command(&press(",")), Some(FrameBack));
        assert_eq!(bindings.command(&press("alt-k")), Some(Keyframe));
        assert_eq!(help_key(&bindings, "Faster playback"), "⇧.");
        assert_eq!(help_key(&bindings, "Slower playback"), "⇧,");
    }
}

#[test]
fn x2_preset_changes_dispatch_and_help() -> Result<()> {
    let scratch = Scratch::new();
    let file = scratch.0.join("keyboard-shortcuts.json");
    for (preset, split_key, help_label) in [
        (Preset::Plastic, "s", "S"),
        (Preset::Premiere, "cmd-k", "⌘K"),
        (Preset::Resolve, "cmd-\\", "⌘\\"),
        (Preset::FinalCut, "cmd-b", "⌘B"),
        (Preset::CapCut, "cmd-b", "⌘B"),
    ] {
        Bindings::for_preset(preset).save(&file)?;
        let reopened = Bindings::load(&file)?;
        assert_eq!(reopened.preset, preset);
        assert_eq!(reopened.command(&press(split_key)), Some(Split));
        if preset != Preset::Plastic {
            assert_eq!(reopened.command(&press("s")), None);
        }
        assert_eq!(help_key(&reopened, "Split at playhead"), help_label);
    }
    let premiere = Bindings::for_preset(Preset::Premiere);
    let keymap = Keymap::new(premiere.timeline_keys().collect());
    assert_eq!(timeline_action(&keymap, "+"), Some(Shortcut::KeyframeLanes));
    assert_eq!(timeline_action(&keymap, "u"), None);
    assert_eq!(premiere.command(&press("=")), Some(ZoomIn));
    assert_eq!(help_key(&premiere, "Toggle keyframe lanes"), "+");
    let capcut = Bindings::load(&file)?;
    let keymap = Keymap::new(capcut.timeline_keys().collect());
    assert_eq!(timeline_action(&keymap, "shift-m"), Some(Shortcut::Mute));
    assert_eq!(timeline_action(&keymap, "m"), None);
    assert_eq!(capcut.command(&press("alt-m")), Some(Marker));
    Ok(())
}

#[test]
fn x2_saved_rebind_removes_old_keys_and_resets_to_preset() -> Result<()> {
    let scratch = Scratch::new();
    let file = scratch.0.join("keyboard-shortcuts.json");
    let original = Bindings::for_preset(Preset::Premiere);
    let changed = original.rebind(spec("split"), &press("alt-q"))?
        .rebind(spec("delete"), &press("shift-x"))?;
    changed.save(&file)?;
    let reopened = Bindings::load(&file)?;
    assert_eq!(reopened.command(&press("alt-q")), Some(Split));
    assert_eq!(reopened.command(&press("cmd-k")), None);
    assert_eq!(reopened.command(&press("cmd-alt-q")), None);
    assert_eq!(help_key(&reopened, "Split at playhead"), "⌥Q");
    assert_eq!(help_key(&reopened, "Delete selection or gap"), "⇧X");
    assert!(active_shortcut_matches(&reopened, "⌥q").any(|(_, label, _)| label == "Split at playhead"));
    let before = Keymap::new(original.timeline_keys().chain([
        KeyBinding::new("cmd-o", ProjectMenu::Open, None),
    ]).collect());
    let keymap = Keymap::new(reopened.replace_timeline_keys(&before));
    assert_eq!(timeline_action(&keymap, "shift-x"), Some(Shortcut::Delete));
    let open = keymap.all_bindings_for_input(&[press("cmd-o")]);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].action().as_any().downcast_ref::<ProjectMenu>(), Some(&ProjectMenu::Open));
    for old in ["backspace", "delete"] {
        assert_eq!(timeline_action(&keymap, old), None);
    }
    reopened.reset(spec("delete"))?.save(&file)?;
    let reset = Bindings::load(&file)?;
    let keymap = Keymap::new(reset.timeline_keys().collect());
    assert_eq!(timeline_action(&keymap, "backspace"), Some(Shortcut::Delete));
    assert_eq!(timeline_action(&keymap, "delete"), Some(Shortcut::Delete));
    assert_eq!(timeline_action(&keymap, "shift-x"), None);
    assert_eq!(reset.command(&press("alt-q")), Some(Split));
    reset.unbind(spec("delete"))?.save(&file)?;
    let cleared = Bindings::load(&file)?;
    assert_eq!(help_key(&cleared, "Delete selection or gap"), "Unassigned");
    assert_eq!(timeline_action(&Keymap::new(cleared.timeline_keys().collect()), "backspace"), None);
    Bindings::for_preset(reset.preset).save(&file)?;
    let reset_all = Bindings::load(&file)?;
    assert_eq!(reset_all.command(&press("cmd-k")), Some(Split));
    assert_eq!(reset_all.command(&press("alt-q")), None);
    assert_eq!(timeline_action(&Keymap::new(reset_all.timeline_keys().collect()), "backspace"), Some(Shortcut::Delete));
    Ok(())
}

#[test]
fn x2_conflicts_do_not_change_active_keys_or_saved_settings() -> Result<()> {
    let scratch = Scratch::new();
    let file = scratch.0.join("keyboard-shortcuts.json");
    let bindings = Bindings::load(&file)?;
    bindings.save(&file)?;
    for key in ["space", "delete", "cmd-o", "cmd-m", "escape", "unrecognized"] {
        assert!(bindings.rebind(spec("split"), &press(key)).is_err(), "{key}");
    }
    let nonconflicting = bindings.rebind(spec("split"), &press("f8"))?;
    assert_eq!(nonconflicting.command(&press("f8")), Some(Split));
    assert_eq!(Bindings::load(&file)?.command(&press("s")), Some(Split));
    // Renaming another action's key must not silently make reset ambiguous.
    let changed = nonconflicting.rebind(spec("play"), &press("s"))?;
    assert!(changed.reset(spec("split")).is_err());
    assert_eq!(changed.command(&press("s")), Some(Play));
    assert_eq!(changed.command(&press("f8")), Some(Split));
    Ok(())
}

#[test]
fn library_shortcut_keeps_dashboard_key_reserved() {
    let bindings = Bindings::default();
    assert_eq!(bindings.command(&press("[")), Some(ToggleLibrary));
    assert_eq!(help_key(&bindings, "Toggle Library"), "[");
    assert!(bindings.rebind(spec("toggle-library"), &press("cmd-1")).is_err());
}

#[test]
fn every_preset_resolves_without_duplicate_keys() {
    for preset in Preset::ALL {
        let bindings = Bindings::for_preset(preset);
        assert!(bindings.is_bound(Tool(Pick::Select)), "{preset:?}");
        let keys: Vec<_> = bindings.active.iter().map(|(_, key)| key).collect();
        assert!(keys.iter().enumerate().all(|(index, key)| !keys[..index].contains(key)), "{preset:?}");
    }
    assert_eq!(Bindings::for_preset(Preset::Premiere).command(&press("v")), Some(Tool(Pick::Select)));
    assert_eq!(Bindings::default().command(&press("a")), Some(Tool(Pick::Select)));
}

#[test]
fn jog_keys_and_the_keyframe_binding_are_unambiguous() {
    for preset in Preset::ALL {
        let bindings = Bindings::for_preset(preset);
        assert_eq!(bindings.command(&press("j")), Some(JogReverse), "{preset:?}");
        assert_eq!(bindings.command(&press("k")), Some(JogStop), "{preset:?}");
        assert_eq!(bindings.command(&press("l")), Some(JogForward), "{preset:?}");
        assert_eq!(bindings.command(&press("alt-k")), Some(Keyframe), "{preset:?}");
    }
}

#[test]
fn tip_reflects_premiere_preset_custom_trim_bindings_and_unbound_commands() -> Result<()> {
    let scratch = Scratch::new();
    let file = scratch.0.join("keyboard-shortcuts.json");
    let plastic = Bindings::default();
    assert_eq!(plastic.tip("Split at playhead", Split), "Split at playhead (S)");
    assert!(!plastic.is_bound(TrimStart));
    assert!(!plastic.is_bound(TrimEnd));
    assert_eq!(plastic.tip("Trim start to playhead", TrimStart), "Trim start to playhead");
    assert_eq!(plastic.tip("Trim end to playhead", TrimEnd), "Trim end to playhead");

    let premiere = Bindings::for_preset(Preset::Premiere);
    assert_eq!(premiere.tip("Split at playhead", Split), "Split at playhead (⌘K)");
    assert_eq!(premiere.tip("Toggle keyframe lanes", Timeline(Shortcut::KeyframeLanes)), "Toggle keyframe lanes (+)");
    assert_eq!(premiere.tip("Zoom in", ZoomIn), "Zoom in (=)");

    let unbound = premiere.unbind(spec("split"))?;
    assert!(!unbound.is_bound(Split));
    assert_eq!(unbound.tip("Split at playhead", Split), "Split at playhead");

    let bound_trim = plastic
        .rebind(spec("trim-start"), &press("alt-["))?
        .rebind(spec("trim-end"), &press("alt-]"))?;
    bound_trim.save(&file)?;
    let reopened = Bindings::load(&file)?;
    assert_eq!(reopened.command(&press("alt-[")), Some(TrimStart));
    assert_eq!(reopened.command(&press("alt-]")), Some(TrimEnd));
    assert_eq!(reopened.tip("Trim start to playhead", TrimStart), "Trim start to playhead (⌥[)");
    assert_eq!(reopened.tip("Trim end to playhead", TrimEnd), "Trim end to playhead (⌥])");
    let cleared = reopened.unbind(spec("trim-start"))?;
    assert!(!cleared.is_bound(TrimStart));
    assert!(!cleared.customized("trim-start"));
    assert_eq!(cleared.tip("Trim start to playhead", TrimStart), "Trim start to playhead");
    Ok(())
}

#[test]
fn command_palette_cmd_k_yields_to_premiere_split() -> Result<()> {
    for preset in Preset::ALL {
        let bindings = Bindings::for_preset(preset);
        assert_eq!(bindings.command_palette_uses_cmd_k(), preset != Preset::Premiere, "{preset:?}");
    }
    let premiere = Bindings::for_preset(Preset::Premiere);
    assert_eq!(premiere.command(&press("cmd-k")), Some(Split));
    let rebound = premiere.rebind(spec("split"), &press("f8"))?;
    assert!(rebound.command_palette_uses_cmd_k());
    Ok(())
}

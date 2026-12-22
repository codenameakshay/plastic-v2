use super::*;

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

#[test]
fn new_project_creates_then_opens_the_same_bundle() {
    assert_eq!(project_commands(ProjectMenu::New, Path::new("/Old.plastic"), Path::new("/- new cut"), false).unwrap(),
        [args(&["project", "create", "--out", "/- new cut.plastic", "--", "- new cut"]),
         args(&["app", "open", "/- new cut.plastic", "--focus"])]);
}

#[test]
fn open_passes_the_exact_file_and_requests_focus() {
    assert_eq!(project_commands(ProjectMenu::Open, Path::new("/Old.plastic"), Path::new("/Other cut.plasticproj"), false).unwrap(),
        [args(&["project", "open", "/Other cut.plasticproj", "--focus"])]);
    assert!(project_commands(ProjectMenu::Open, Path::new("/Old.plastic"), Path::new("Other.plastic"), false).is_err());
}

#[test]
fn save_as_requests_a_portable_copy_of_the_current_bundle() {
    assert_eq!(project_commands(ProjectMenu::SaveAs, Path::new("/Current cut.plastic"), Path::new("/Copy.mov"), true).unwrap(),
        [args(&["project", "save-as", "/Current cut.plastic", "/Copy.plasticproj"])]);
}

#[test]
fn save_as_request_is_refused_for_dirty_inline_or_draft_state_after_the_picker() {
    let path = Path::new("/Copy.plasticproj");
    let source = Path::new("/Current cut.plastic");
    for (dirty, inline, draft) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        assert!(
            project_commands(ProjectMenu::SaveAs, source, path, !(dirty || inline || draft)).is_err(),
            "unsaved state must block construction of the CLI request"
        );
    }
    assert_eq!(
        project_commands(ProjectMenu::SaveAs, source, path, true).unwrap(),
        [args(&["project", "save-as", "/Current cut.plastic", "/Copy.plasticproj"])],
    );
}

#[test]
fn new_and_save_as_outputs_are_confined_after_their_final_suffix_is_applied() -> Result<()> {
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = std::env::temp_dir().join(format!(
        "plastic-menu-output-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&temp)?;
    let scratch = Scratch(temp);
    let root = scratch.0.join("fixture");
    let outside = scratch.0.join("outside");
    std::fs::create_dir(&root)?;
    std::fs::create_dir(&outside)?;
    let root = root.canonicalize()?;
    let new = root.join("new-cut.anything");
    let copy = root.join("copy.anything");

    assert_eq!(confined_output(&root, &new, "plastic")?, root.join("new-cut.plastic"));
    assert_eq!(confined_output(&root, &copy, "plasticproj")?, root.join("copy.plasticproj"));
    std::fs::write(root.join("copy.plasticproj"), b"existing destination")?;
    assert!(confined_output(&root, &copy, "plasticproj").is_err(),
        "must check the normalized portable-copy suffix before launching the writer");

    #[cfg(unix)]
    {
        let escaped = root.join("escape");
        std::os::unix::fs::symlink(&outside, &escaped)?;
        assert!(confined_output(&root, &escaped.join("project").with_extension("ignored"), "plastic").is_err(),
            "a parent symlink may not redirect the final suffixed output outside the fixture");
    }
    Ok(())
}

#[test]
fn shortcut_search_matches_category_label_and_binding() {
    assert_eq!(shortcut_matches(" MUTE ").collect::<Vec<_>>(), [("Timeline", "Mute selected", "M")]);
    assert_eq!(shortcut_matches("⇧⌘O").collect::<Vec<_>>(), [("Project and panels", "Projects", "⇧⌘O")]);
    assert!(shortcut_matches("playback").all(|(group, _, _)| group == "Playback"));
    assert!(shortcut_matches("not a shortcut").next().is_none());
}

#[test]
fn silence_search_first_match_is_remove_silences() {
    let first = palette_matches(&Bindings::default(), "silence")
        .next()
        .expect("silence search should match Remove silences");
    assert_eq!(first.action, PaletteAction::Command(Command::Timeline(Shortcut::RemoveSilences)));
    assert_eq!(first.label, "Remove silences");
    assert_eq!(first.key, "⇧S");
}

#[test]
fn every_shortcuts_entry_is_listed_and_has_a_route() {
    let bindings = Bindings::default();
    let rows: Vec<_> = palette_matches(&bindings, "").collect();
    for spec in crate::x2_bindings::SHORTCUTS {
        assert!(
            crate::x2_binding_settings::shortcut_handler(spec.command).is_some(),
            "missing execution route for {} ({:?})",
            spec.id,
            spec.command
        );
        let row = rows
            .iter()
            .find(|row| row.action == PaletteAction::Command(spec.command))
            .unwrap_or_else(|| panic!("missing palette row for {} ({:?})", spec.id, spec.command));
        assert_eq!(row.label, spec.name);
        assert!(
            palette_matches(&bindings, spec.name).any(|m| m.action == PaletteAction::Command(spec.command)),
            "searching {:?} should match {}",
            spec.name,
            spec.id
        );
    }
    assert!(rows.iter().any(|row| row.action == PaletteAction::Command(Command::TrimStart)));
    assert!(rows.iter().any(|row| row.action == PaletteAction::Command(Command::TrimEnd)));
}

#[test]
fn palette_commands_row_reflects_cmd_k_availability() {
    let plastic = palette_matches(&Bindings::default(), "Commands")
        .find(|row| row.label == "Commands")
        .expect("Commands row in Plastic preset");
    assert_eq!(plastic.key, "⌘K / ⌘/");
    let premiere = palette_matches(&Bindings::for_preset(crate::x2_bindings::Preset::Premiere), "Commands")
        .find(|row| row.label == "Commands")
        .expect("Commands row in Premiere preset");
    assert_eq!(premiere.key, "⌘/");
}

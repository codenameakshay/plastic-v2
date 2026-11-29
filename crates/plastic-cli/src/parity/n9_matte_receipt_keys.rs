use super::*;

#[test]
fn changing_the_swift_helper_invalidates_matte_verifier_inputs_only() {
    let scratch = GuiScratch::new("matte-receipt-key").unwrap();
    let root = scratch.path.canonicalize().unwrap();
    let helper = root.join("tools/matte/matte.swift");
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(&helper, "first implementation").unwrap();
    let verifiers = [
        ("n1_matte::still_cutout_keeps_source_colors_and_has_a_transparent_background", true),
        ("n6_audio_matte_media::mcp_delivers_real_subject_pngs_and_a_timed_h264_mask", true),
        ("n9_matte_defaults::matte_defaults_deliver_external_files_and_reuse_project_cache_files", true),
        ("r2_inspect::still_cutout_keeps_a_non_person_subject_and_its_soft_edges", true),
        ("r2_inspect::still_matte_and_cutout_use_the_still_helper_and_bundle_media", false),
        ("r2_inspect::doctor_probes_versions_and_the_selected_browser_without_installing", false),
        ("r2_inspect::download_keeps_one_entry_and_reports_site_title_and_duration", false),
        ("x3_still_matte::x3_fast_still_preserves_a_non_person_subject_at_delivery_size", true),
        ("f3_mcp_mattes::f3_mcp_apply_queues_caption_and_code_mattes", true),
        ("agent_surface::mcp_matte_cutout_embeds_the_png", true),
        ("n6_audio_matte_audio::mcp_cleanup_reduces_noise_without_silencing_the_signal", false),
    ];
    let capture = || {
        let mut digests = Digests::new(&root, None);
        verifiers.map(|(spec, _)| {
            let id = format!("cargo:plastic-cli::{spec}");
            let Some(Profile::Cargo(target, uses_matte_helper)) = Profile::for_id(&id) else {
                panic!("missing Cargo profile for {id}");
            };
            cargo_fixtures(target, uses_matte_helper)
                .iter()
                .map(|path| digests.scope(Path::new(path)).unwrap())
                .collect::<Vec<_>>()
        })
    };
    let before = capture();
    fs::write(&helper, "later implementation").unwrap();
    let after = capture();
    for (i, (id, changes)) in verifiers.into_iter().enumerate() {
        assert_eq!(before[i] != after[i], changes, "{id}");
    }
}

#[test]
fn preview_matte_inputs_follow_the_helper_and_the_portrait_fixture() {
    let names = [
        "cargo:plastic-preview::bin/plastic-preview::code_mattes::f3_preview_mattes::f3_preview_reuses_caption_and_code_mattes_after_reload",
        "cargo:plastic-preview::bin/plastic-preview::code_mattes::f3_preview_mattes::f3_preview_stale_mattes_leave_newer_source_and_revision_untouched",
        "cargo:plastic-preview::bin/plastic-preview::code_mattes::f3_preview_mattes::f3_preview_keeps_legacy_words_and_chat_history_intact",
        "cargo:plastic-preview::bin/plastic-preview::code_mattes::f3_preview_mattes::f3_preview_keeps_catalog_only_chat_history_intact",
        "cargo:plastic-preview::bin/plastic-preview::chrome::tests::f1_stage_stays_clear_of_open_panels_and_transport",
    ];
    for (i, id) in names.into_iter().enumerate() {
        let Some(Profile::Cargo(target, uses_matte_helper)) = Profile::for_id(id) else {
            panic!("missing Cargo profile for {id}");
        };
        let fixtures = cargo_fixtures(target, uses_matte_helper);
        for path in ["tools/matte", "crates/plastic-render/tests/fixtures/source-matte-person.png"] {
            assert_eq!(fixtures.contains(&path), i < 4, "{id}: {path}");
        }
    }
}

use plastic_core::{model::*, time::Time, tsx};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn empty_project() -> Project {
    Project {
        id: "color-label-test".into(),
        name: "Color label test".into(),
        canvas: Canvas {
            width: 320,
            height: 180,
            fps: 24,
            sample_rate: 48_000,
        },
        media: BTreeMap::new(),
        tracks: Vec::new(),
        markers: Vec::new(),
        provenance: None,
    }
}

fn project_with_text() -> Project {
    let source = r#"<timeline aspect="16:9"><track id="titles" name="Titles"><text id="title" start={0} end={2} textContent="Title"/><text id="other" start={2} end={4} textContent="Other"/></track></timeline>"#;
    tsx::apply(None, &empty_project(), source, Path::new("."), true)
        .expect("parse fixture timeline")
        .project
}

fn apply(base: &Project, current: &Project, source: &str, prefer_file: bool) -> tsx::Applied {
    tsx::apply(
        Some(base),
        current,
        source,
        Path::new("."),
        prefer_file,
    )
    .expect("apply TSX source")
}

#[test]
fn color_label_print_apply_round_trip_is_inert_for_export() {
    let mut project = project_with_text();
    project.tracks[0].items[0]
        .unsupported
        .insert("colorLabel".into(), json!("red"));

    let source = tsx::print(&project, "revision");
    let applied = apply(&project, &project, &source, true);

    assert_eq!(applied.project, project);
    assert!(applied.ops.is_empty());
    assert_eq!(applied.project.unsupported_count(), 0);

    let item = &mut project.tracks[0].items[0];
    item.unsupported
        .insert("futureRenderAttribute".into(), json!(true));
    assert_eq!(project.unsupported_count(), 1);
}

#[test]
fn explicit_null_color_label_and_missing_label_are_both_cleared() {
    let mut with_null = project_with_text();
    with_null.tracks[0].items[0]
        .unsupported
        .insert("colorLabel".into(), Value::Null);
    let without_attribute = project_with_text();

    let null_source = tsx::print(&with_null, "revision");
    let missing_source = tsx::print(&without_attribute, "revision");
    assert!(!null_source.contains("colorLabel"));
    assert_eq!(null_source, missing_source);

    let applied_null = apply(&with_null, &with_null, &null_source, true);
    let applied_missing = apply(
        &without_attribute,
        &without_attribute,
        &missing_source,
        true,
    );
    assert_eq!(applied_null.project.tracks[0].items[0].color_label(), None);
    assert!(!applied_missing.project.tracks[0].items[0]
        .unsupported
        .contains_key("colorLabel"));

    let clear = r#"<timeline aspect="16:9"><track id="titles" name="Titles"><text id="title" start={0} end={2} textContent="Title" colorLabel={null}/><text id="other" start={2} end={4} textContent="Other"/></track></timeline>"#;
    let from_missing = apply(&without_attribute, &without_attribute, clear, true);
    assert_eq!(
        from_missing.project.tracks[0].items[0].color_label(),
        None
    );
    assert_eq!(from_missing.project.unsupported_count(), 0);
}

#[test]
fn explicit_null_clears_an_existing_color_label_during_three_way_apply() {
    let mut base = project_with_text();
    base.tracks[0].items[0]
        .unsupported
        .insert("colorLabel".into(), json!("red"));
    let clear = r#"<timeline aspect="16:9"><track id="titles" name="Titles"><text id="title" start={0} end={2} textContent="Title" colorLabel={null}/><text id="other" start={2} end={4} textContent="Other"/></track></timeline>"#;

    let cleared = apply(&base, &base, clear, true);

    assert!(cleared.conflicts.is_empty());
    assert_eq!(cleared.project.tracks[0].items[0].color_label(), None);
    assert_eq!(cleared.project.tracks[0].items[0].unsupported.get("colorLabel"), Some(&Value::Null));
}

#[test]
fn color_label_three_way_merge_preserves_unrelated_edit_and_reports_same_field_conflict() {
    let mut base = project_with_text();
    base.tracks[0].items[0]
        .unsupported
        .insert("colorLabel".into(), json!("red"));
    let file_source = tsx::print(&base, "revision").replace("colorLabel=\"red\"", "colorLabel=\"blue\"");
    assert!(file_source.contains("colorLabel=\"blue\""));
    let mut current = base.clone();
    current.tracks[0].items[1].name = "Editor title".into();

    let merged = apply(&base, &current, &file_source, true);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.project.tracks[0].items[1].name, "Editor title");
    assert_eq!(
        merged.project.tracks[0].items[0].unsupported.get("colorLabel"),
        Some(&json!("blue"))
    );

    current.tracks[0].items[0]
        .unsupported
        .insert("colorLabel".into(), json!("green"));
    let keep_editor = apply(&base, &current, &file_source, false);
    assert_eq!(keep_editor.conflicts, ["title"]);
    assert_eq!(
        keep_editor.project.tracks[0].items[0].unsupported.get("colorLabel"),
        Some(&json!("green"))
    );
    let prefer_source = apply(&base, &current, &file_source, true);
    assert_eq!(prefer_source.conflicts, ["title"]);
    assert_eq!(
        prefer_source.project.tracks[0].items[0].unsupported.get("colorLabel"),
        Some(&json!("blue"))
    );
}

#[test]
fn color_label_round_trip_preserves_explicit_null_unknown_attributes() {
    let project = project_with_text();
    let explicit_null = r#"<timeline aspect="16:9"><track id="titles" name="Titles"><text id="title" start={0} end={2} textContent="Title" futureAttribute={null}/><text id="other" start={2} end={4} textContent="Other"/></track></timeline>"#;
    let applied = apply(&project, &project, explicit_null, true);
    assert_eq!(
        applied.project.tracks[0].items[0].unsupported.get("futureAttribute"),
        Some(&Value::Null)
    );
    assert_eq!(applied.project.unsupported_count(), 1);

    let printed = tsx::print(&applied.project, "revision");
    assert!(printed.contains("futureAttribute={null}"));
    let round_trip = apply(&applied.project, &applied.project, &printed, true);
    assert_eq!(round_trip.project, applied.project);
}

#[test]
fn color_label_null_normalization_also_applies_to_code_items() {
    let mut project = project_with_text();
    let look = match &project.tracks[0].items[0].content {
        Content::Text { look, .. } => look.clone(),
        _ => unreachable!(),
    };
    project.media.insert(
        "graphic".into(),
        Media {
            name: "Graphic".into(),
            path: "graphic.tsx".into(),
            kind: MediaKind::Code {
                source: "export default function Graphic(){return null}".into(),
                width: 320,
                height: 180,
                assets: BTreeMap::new(),
            },
        },
    );
    project.tracks[0].items[0].content = Content::Code {
        media: "graphic".into(),
        src_in: Time::ZERO,
        look,
    };
    project.tracks[0].items[0]
        .unsupported
        .insert("colorLabel".into(), Value::Null);

    let printed = tsx::print(&project, "revision");
    assert!(!printed.contains("colorLabel"));
    let applied = apply(&project, &project, &printed, true);
    assert!(applied.ops.is_empty());
    assert_eq!(applied.project.tracks[0].items[0].color_label(), None);
}

use super::{Fixture, commands, doc, frame_pixels, section};
use serde_json::json;
use std::fs;

#[test]
fn n2_skill_checks_and_applies_a_guarded_edit_then_renders_the_review() {
    let f = Fixture::new();
    let body = doc(&f, "skill");
    let [print, check, apply, verify, look] = commands(section(&body, "Edit and check"));
    super::super::prepare(&f, &super::super::command_examples(&body));
    let frame_report = look.json(&f);
    let before_frames = (0..4)
        .map(|i| frame_pixels(&f, &frame_report, i))
        .collect::<Vec<_>>();
    print.redirect(&f);
    let original = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let rev = original
        .lines()
        .find_map(|line| line.strip_prefix("// plastic:rev "))
        .unwrap();
    let edited = original.replacen(
        "textContent=\"Parity title\"",
        "textContent=\"Edited parity title\"",
        1,
    );
    assert_ne!(edited, original);
    f.write("timeline.tsx", &edited);
    let before = f.source();
    let checked = check.json(&f);
    assert_eq!(checked["ops"].as_array().unwrap().len(), 1, "{checked}");
    assert_eq!(f.source(), before);

    let reviewed = |revision: &str| {
        apply.output(&f, |arg| {
            if arg == "0123456789ab" { revision } else { arg }.to_owned()
        })
    };
    let applied = super::parse_json(&super::passed(reviewed(rev)));
    assert_eq!(applied["applied"], true, "{applied}");
    let after = f.source();
    let mut expected = before.clone();
    expected["project"]["tracks"][0]["items"][0]["text"] = json!("Edited parity title");
    assert_eq!(
        after["project"], expected["project"],
        "changed an unrelated item or its ID"
    );
    let saved = fs::read(f.project.join("project.json")).unwrap();
    let stale = reviewed(rev);
    assert_eq!(stale.status.code(), Some(1), "{stale:?}");
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), saved);
    let result = verify.json(&f);
    assert_eq!(result["ok"], true, "{result}");
    let frames = look.json(&f);
    assert_ne!(frame_pixels(&f, &frames, 0), before_frames[0]);
    for (i, before) in before_frames.into_iter().enumerate().skip(1) {
        assert_eq!(frame_pixels(&f, &frames, i), before);
    }

    let [review] = commands(section(&body, "Show the edit without the app"));
    let preview = review.json(&f);
    assert_eq!(preview["out"], "edit-review.mp4", "{preview}");
    super::preview_media(&f.path("edit-review.mp4"), "1.000000");
    // Render the same interval after undo. The published review must contain the actual edit.
    let edited = super::decode_file(f.path("edit-review.mp4"), "0.25", "null", "1", "rgb24");
    f.json(&["undo", "$project"]);
    review.json(&f);
    let original = super::decode_file(f.path("edit-review.mp4"), "0.25", "null", "1", "rgb24");
    assert_ne!(edited, original);
}

#[test]
fn n2_skill_links_a_working_reference_grade_workflow() {
    let f = Fixture::new();
    let body = doc(&f, "skill");
    assert!(
        body.contains("**Fit a reference grade** in [color grading](techniques/color-grading.md)")
    );
    super::assert_reference_grade(&f, &doc(&f, "color-grading"));
}

#[cfg(target_os = "macos")]
#[test]
fn n2_skill_reads_spoken_words_and_measures_source_loudness() {
    let f = Fixture::new();
    f.speech();
    let body = doc(&f, "skill");
    let [_, _, _, transcribe, search, loudness, _] = commands(section(&body, "See and hear"));
    let words = super::passed(transcribe.output(&f, |arg| {
        if arg == "interview" { "speech" } else { arg }.to_owned()
    }));
    let words = super::parse_json(&words);
    let rows = words["words"].as_array().unwrap();
    let spoken = rows
        .iter()
        .map(|word| word["text"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(spoken.to_ascii_lowercase().contains("brown fox"), "{words}");
    assert!(
        rows.iter()
            .all(|word| word["start"].as_f64().unwrap() < word["end"].as_f64().unwrap())
    );
    let found = super::parse_json(&super::passed(search.output(&f, |arg| {
        if arg == "the plan" { "brown fox" } else { arg }.to_owned()
    })));
    assert!(found.to_string().contains("speech"), "{found}");
    let loudness = loudness.json(&f);
    assert!(
        loudness["integrated_lufs"]
            .as_f64()
            .is_some_and(|db| (-50.0..0.0).contains(&db)),
        "{loudness}"
    );
}

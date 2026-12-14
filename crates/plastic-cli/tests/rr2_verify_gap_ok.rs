//! A `gap-ok` timeline marker turns a deliberate one-frame track gap into an info finding.
#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Marker, Project};
use plastic_core::time::Time;
use serde_json::Value;
use support::Fixture;

/// Two clips on one track with a 14 ms hole (0.990 s to 1.004 s) that holds a 60 fps frame.
fn gap_project(f: &Fixture) -> Project {
    let mut p = Project::load(&f.project).unwrap();
    p.canvas.fps = 60;
    p.tracks[0].items.clear();
    let track = &mut p.tracks[1];
    let make = |id: &str, start, end| {
        let mut item = track.items[0].clone();
        item.id = id.into();
        item.start = Time::from_millis(start);
        item.end = Time::from_millis(end);
        let Content::Video { src_in, audio, .. } = &mut item.content else { panic!("expected fixture video") };
        *src_in = item.start;
        *audio = None;
        item
    };
    track.items = vec![make("left", 0, 990), make("right", 1004, 2000)];
    p
}

fn gap_findings(report: &Value) -> Vec<Value> {
    report["findings"].as_array().unwrap().iter()
        .filter(|e| e["message"].as_str().unwrap().starts_with("track gap")).cloned().collect()
}

#[test]
fn a_gap_ok_marker_downgrades_the_gap_to_info_and_repair_leaves_it() {
    let f = Fixture::new();
    let mut p = gap_project(&f);
    p.save(&f.project).unwrap();
    let plain = f.json(&["verify", "$project"]);
    assert_eq!(gap_findings(&plain)[0]["severity"], "warning", "{plain}");

    // A marker elsewhere does not excuse it.
    p.markers = vec![Marker { id: "m1".into(), at: Time::from_millis(500), name: "gap-ok".into() }];
    p.save(&f.project).unwrap();
    assert_eq!(gap_findings(&f.json(&["verify", "$project"]))[0]["severity"], "warning");

    // Prefix lookalikes at the gap do not excuse it either.
    for name in ["gap-ok?", "gap-ok-not", "gap-okay"] {
        p.markers = vec![Marker { id: "m1".into(), at: Time::from_millis(995), name: name.into() }];
        p.save(&f.project).unwrap();
        let report = f.json(&["verify", "$project"]);
        assert_eq!(gap_findings(&report)[0]["severity"], "warning", "marker {name:?} must not downgrade gap warning: {report}");
    }

    p.markers = vec![Marker { id: "m1".into(), at: Time::from_millis(995), name: "gap-ok: strobe frame".into() }];
    p.save(&f.project).unwrap();
    let marked = f.json(&["verify", "$project", "--fix-joins"]);
    let [gap] = gap_findings(&marked).try_into().expect("the gap is still reported");
    assert_eq!(gap["severity"], "info", "{marked}");
    assert_eq!(marked["warnings"], 0, "{marked}");
    assert_eq!(marked["ok"], true, "{marked}");
    assert!(marked["fixed_joins"].as_array().unwrap().is_empty(), "an intended gap is not repaired: {marked}");
    assert_eq!(Project::load(&f.project).unwrap().tracks[1].items[0].end, Time::from_millis(990));
    // The marker survives the TSX round trip.
    let tsx = f.tsx();
    assert!(tsx.contains("gap-ok: strobe frame"), "{tsx}");
}

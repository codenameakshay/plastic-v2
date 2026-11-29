use super::{Fixture, commands, doc, section};
use serde_json::json;
use std::fs;

#[test]
fn doc_verify_reports_only_the_caption_outside_the_canvas() {
    let f = Fixture::new();
    let body = doc(&f, "verify");
    let guide = section(&body, "Check caption placement");
    let [apply, verify] = commands(guide);
    f.write("captions.tsx", &super::super::code_example(guide, "captions.tsx").unwrap());
    assert_eq!(apply.json(&f)["applied"], true);
    let path = f.project.join("project.json");
    let before = fs::read(&path).unwrap();
    let report = verify.json(&f);
    assert_eq!(report["ok"], true);
    let findings: Vec<_> = report["findings"].as_array().unwrap().iter()
        .filter(|row| row["message"].as_str().unwrap().contains("outside the canvas"))
        .collect();
    assert_eq!(findings, [&json!({
        "item":"outside", "severity":"warning", "message":"caption outside is outside the canvas",
        "fix":"move outside back into the canvas"
    })]);
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn doc_verify_keeps_rotated_caption_edges_and_ignores_unplayed_segments() {
    let f = Fixture::new();
    f.write("caption-edges.tsx", r#"<timeline aspect="16:9">
        <track id="captions" kind="caption">
            <caption id="safe" start={0} end={0.5} captionText="Safe" captionPosition="center" transform={{x:70}} />
            <caption id="rotated" start={0.5} end={1} captionText="Caption" captionPosition="center" transform={{x:82,rotation:90,scale:2}} />
            <caption id="scaled-out" start={1} end={1.5} captionText="Caption" captionPosition="center" transform={{x:120,rotation:90,scale:0.1}} />
            <caption id="unplayed" start={1.5} end={2} captionPosition="center" transform={{x:5000}}
                captionSegments={[{text:"Never on screen",startTime:2,endTime:2.5,wordTimings:[]}]} />
            <caption id="trimmed" start={2} end={2.5} captionPosition="center" transform={{x:5000}}
                captionSegments={[{text:"On screen",startTime:0,endTime:2.5,wordTimings:[]}]} />
        </track>
        <track id="picture"><clip id="main" src="source" start={0} end={3} /></track>
    </timeline>"#);
    assert_eq!(f.json(&["source", "apply", "$project", "caption-edges.tsx"])["applied"], true);
    let report = f.json(&["verify", "$project"]);
    let items: Vec<_> = report["findings"].as_array().unwrap().iter()
        .filter(|row| row["message"].as_str().unwrap().contains("outside the canvas"))
        .map(|row| row["item"].as_str().unwrap()).collect();
    assert_eq!(items, ["scaled-out", "trimmed"]);
}

#[test]
fn doc_verify_reports_and_source_apply_purges_only_unused_code() {
    let f = Fixture::new();
    let body = doc(&f, "verify");
    let [verify, apply, after] = commands(section(&body, "Remove an unused code graphic record"));
    let graphic = f.json(&["graphic", "$project", "graphic.tsx", "--at", "1.5", "--duration", "0.5"]);
    let media = graphic["media"].as_str().unwrap();
    let mut saved = f.source();
    let graphic_item = saved["project"]["tracks"].as_array_mut().unwrap().iter_mut()
        .flat_map(|track| track["items"].as_array_mut().unwrap())
        .find(|item| item["media"] == media).unwrap();
    graphic_item["look"]["keyframes"] = json!([
        {"property":"opacity","keyframes":[{"time":"0s","value":0.0},{"time":"0.4s","value":1.0}]}
    ]);
    graphic_item["look"]["transition_in"] = json!({"preset":"fade", "duration":"0.2s"});
    saved["project"]["media"]["abandoned"] = saved["project"]["media"][media].clone();
    f.write("with-unused.json", &saved.to_string());
    f.json(&["source", "apply", "$project", "with-unused.json"]);
    f.write("timeline.tsx", &f.tsx());
    let before = f.source();
    let report = verify.json(&f);
    let findings = report["findings"].as_array().unwrap();
    assert!(findings.iter().any(|row| row["message"] == "code media abandoned is not used by any item"));
    assert!(!findings.iter().any(|row| row["message"] == format!("code media {media} is not used by any item")));
    assert_eq!(f.source(), before);
    let result = apply.json(&f);
    assert_eq!(result["ops"], json!(["removeMedia abandoned"]));
    assert!(!after.json(&f)["findings"].as_array().unwrap().iter()
        .any(|row| row["message"].as_str().unwrap().contains("abandoned")));
    let next = f.source();
    assert!(next["project"]["media"].get("abandoned").is_none());
    assert_eq!(next["project"]["media"][media], before["project"]["media"][media]);
    assert_eq!(next["project"]["tracks"], before["project"]["tracks"]);
}

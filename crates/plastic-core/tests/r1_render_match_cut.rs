use plastic_core::{
    match_cut::{Selection, build_source}, model::{Canvas, Content, Media, MediaKind, Project},
    plan::{audio_segments, plan_at}, time::Time, tsx,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const STRUCTURE: &str = include_str!("../../../recipes/match-cut/structure.json");

fn inputs() -> (Project, Value) {
    let kit: Value = serde_json::from_str(STRUCTURE).unwrap();
    let duration = Time::from_millis(30_000);
    let mut project = Project {
        id: "match-cut".into(), name: "Match cut".into(),
        canvas: Canvas { width: 1440, height: 1080, fps: 24, sample_rate: 48_000 },
        media: BTreeMap::new(), tracks: vec![], markers: vec![], provenance: None,
    };
    for name in ["a", "b", "c", "d"] {
        let media = Media { name: name.into(), path: format!("{name}.mov").into(),
            kind: MediaKind::Video { width: 1920, height: 1080, duration, has_audio: true } };
        project.media.insert(name.into(), media);
    }
    let mut effects = BTreeMap::new();
    for input in kit["fixedSfx"].as_array().unwrap().iter().chain([&kit["subHit"]]) {
        let name = input["media"].as_str().unwrap();
        effects.insert(name, name);
    }
    effects.insert("whoosh-soft.m4a", "whoosh-soft.m4a");
    for name in effects.keys().copied().chain(["music"]) {
        project.media.insert(name.into(), Media { name: name.into(), path: name.into(),
            kind: MediaKind::Audio { duration } });
    }
    let mut picks = serde_json::Map::new();
    for (i, slot) in kit["slots"].as_array().unwrap().iter().enumerate() {
        let id = slot["id"].as_str().unwrap();
        let clip = ["a", "b", "c", "d"][i % 4];
        let mut pick = json!({"clip":clip,"cue":3.0,"focus":[0.65,0.5]});
        if slot["section"] == "open" || slot["section"] == "breath" {
            pick["line"] = json!(format!("Line {id}"));
        }
        picks.insert(id.into(), pick);
    }
    (project, json!({"soundtrack":"music","effects":effects,"slots":picks}))
}

#[test]
fn r1_render_match_cut_places_cues_framing_speech_and_black_tail() {
    let (project, raw) = inputs();
    let selection: Selection = serde_json::from_value(raw).unwrap();
    let source = build_source(&project, &selection).unwrap();
    let dir = std::env::temp_dir();
    let edit = tsx::apply(None, &project, &source, &dir, true).unwrap().project;
    let frame = |ms| plan_at(&edit, Time::from_millis(ms));
    for (ms, id, source_ms) in [(4_950, "a1", 3_000), (17_600, "f8", 3_000)] {
        let layers = frame(ms);
        let shot = layers.iter().find(|l| l.item.id == id).unwrap();
        let plastic_core::plan::Source::Video { at, .. } = shot.source else { panic!("expected the chosen clip") };
        assert_eq!(at, Time::from_millis(source_ms));
        let transform = shot.look.unwrap().transform;
        assert!((transform.scale - 4.0/3.0).abs() < 0.0001 && transform.x == -240.0);
        assert_eq!(layers.last().unwrap().item.id, "film-grade");
    }
    for ms in [17_700, 18_000, 18_399] {
        let layers = frame(ms);
        // The source track keeps its final endpoint at 17.7; the opaque top
        // layer replaces it. After that endpoint there is nothing underneath.
        if ms > 17_700 {
            assert_eq!(layers.len(), 1, "tail must contain no video, caption or film grain");
        }
        let top = layers.last().unwrap().item;
        assert_eq!(top.id, "black-tail");
        let Content::Shader(shader) = &top.content else { panic!("expected a black frame") };
        assert_eq!(shader.amount, 1.0);
        assert!(shader.source.contains("vec4(0.0, 0.0, 0.0, 1.0)"));
    }
    let audio = audio_segments(&edit);
    let music: Vec<_> = audio.iter().filter(|seg| seg.media == "music")
        .map(|seg| (seg.src_start, seg.dst_start, seg.dst_end)).collect();
    assert_eq!(music, [(0, 0, 520_800), (705_600, 705_600, 849_600)]);
    assert!(audio.iter().any(|seg| seg.media == "end-impact.m4a" && seg.dst_start == 849_600 && seg.dst_end == 883_200));
    assert!(audio.iter().any(|seg| seg.media == "sub-hit.m4a" && seg.dst_start == 232_800));
    assert_eq!(audio.iter().filter(|seg| ["a","b","c","d"].contains(&seg.media.as_str())).count(), 2);
    assert_eq!(edit.tracks[0].items.len(), 2);
}

#[test]
fn r1_render_match_cut_refuses_repeat_shots_and_impossible_source_handles() {
    let (project, mut raw) = inputs();
    raw["slots"]["a1"]["clip"] = raw["slots"]["cold"]["clip"].clone();
    let error = build_source(&project, &serde_json::from_value(raw).unwrap()).unwrap_err();
    assert!(error.to_string().contains("adjacent shots") && error.to_string().contains("a1"));
    let (_, mut raw) = inputs();
    raw["slots"]["f8"]["cue"] = json!(0.2);
    let error = build_source(&project, &serde_json::from_value(raw).unwrap()).unwrap_err();
    assert!(error.to_string().contains("trim exceeds") && error.to_string().contains("f8"));
}

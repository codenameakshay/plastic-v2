use super::{Fixture, commands, doc, frame_pixels, section};
use plastic_core::model::{Content, Project};
use serde_json::json;
use std::fs;

#[test]
fn n2_shader_loads_manifest_defaults_and_reprints_the_template() {
    let f = Fixture::new();
    let body = doc(&f, "shader");
    super::assert_file_backed_shader(&f, &body);

    let guide = section(&body, "Share defaults in a shader manifest");
    let snippet = |fence: &str| {
        guide
            .split_once(&format!("```{fence}\n"))
            .unwrap()
            .1
            .split_once("\n```")
            .unwrap()
            .0
    };
    f.write(
        "shaders/review.glsl",
        snippet("text review-with-default.glsl"),
    );
    f.write("shaders/shaders.json", snippet("json shaders.json"));
    let [check, apply, look, print, recheck] = commands(guide);
    let before = f.source();
    assert_eq!(check.json(&f)["ok"], true);
    assert_eq!(f.source(), before);
    assert_eq!(apply.json(&f)["applied"], true);
    let project: Project = serde_json::from_value(f.source()["project"].clone()).unwrap();
    let Content::Shader(effect) = &project.tracks[0].items[0].content else {
        panic!("expected the applied file-backed shader");
    };
    assert_eq!(
        json!(effect.source_and_controls().1),
        json!({
            "tint": {"label": "Tint", "format": "color"},
            "strength": {"label": "Strength", "min": 0.0, "max": 1.0, "step": 0.05},
        })
    );
    let (w, h, rgba) = frame_pixels(&f, &look.json(&f), 0);
    let offset = (4 * (h / 2 * w + w / 2)) as usize;
    let [r, g, b, a]: [u8; 4] = rgba[offset..][..4].try_into().unwrap();
    assert!(
        (62..=66).contains(&g) && [r, b, a] == [0, 0, 255],
        "{r},{g},{b},{a}"
    );
    print.redirect(&f);
    let tsx = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let parsed = plastic_core::tsx::parse(&tsx).unwrap();
    let item = &parsed.root.children[0].children[0];
    assert_eq!(
        item.props["shaderComposition"]["template"],
        "shaders/review.glsl"
    );
    assert!(item.props["shaderComposition"].get("source").is_none());
    let saved = f.source();
    assert_eq!(recheck.json(&f)["ops"], json!([]));
    assert_eq!(f.source(), saved);
}

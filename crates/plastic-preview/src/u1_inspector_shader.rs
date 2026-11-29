use super::*;
use crate::panels::u1_inspector_color::{Scratch, fixture, frame};
use plastic_core::time::Time;

fn effect_fixture(kind: &str, scratch: &Scratch) -> (Project, Project) {
    image::RgbImage::from_fn(96, 54, |x, y| {
        if (40..56).contains(&x) && (20..34).contains(&y) { image::Rgb([255; 3]) }
        else { image::Rgb([128; 3]) }
    }).save(scratch.path().join("effect-plate.png")).unwrap();
    let base = fixture(json!([{
        "id":"images","name":"Images","kind":"video","visible":true,"muted":false,
        "items":[{"id":"plate","name":"Plate","type":"image","media":"plate","start":0,
            "end":Time::from_millis(2000),"look":plastic_core::model::Look::default()}]
    }]), json!({"plate":{"name":"Plate","type":"image","width":96,"height":54,"path":"effect-plate.png"}}));
    let mut applied = base.clone();
    let op = insert_effect(&base, &base.tracks[0].items[0], kind, "Effect").unwrap();
    let selected = ops::apply(&mut applied, &op).unwrap().unwrap();
    assert_eq!(applied.tracks[0].items[0].id, selected);
    assert_eq!(applied.tracks[1], base.tracks[0]);
    (base, applied)
}

fn tune(project: &mut Project, kind: &str, key: &str, value: Value) {
    let op = effect_edit(&project.tracks[0].items[0], kind, key, value).unwrap();
    ops::apply(project, &op).unwrap();
}

#[test]
fn u1_inspector_grain_changes_strength_scale_and_color() {
    let scratch = Scratch::new();
    let (base, mut applied) = effect_fixture("grain", &scratch);
    let plain = frame(&scratch, &base, 15);
    let mono = frame(&scratch, &applied, 15);
    assert_ne!(mono, plain);
    assert!(mono.as_chunks::<4>().0.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
    tune(&mut applied, "grain", "size", json!(4.));
    assert_ne!(frame(&scratch, &applied, 15), mono);
    tune(&mut applied, "grain", "monochrome", json!(false));
    let color = frame(&scratch, &applied, 15);
    assert!(color.as_chunks::<4>().0.iter().any(|p| p[0].abs_diff(p[1]) > 15));
    tune(&mut applied, "grain", "intensity", json!(0.));
    assert_eq!(frame(&scratch, &applied, 15), plain);
}

#[test]
fn u1_inspector_vignette_shapes_edge_darkening() {
    let scratch = Scratch::new();
    let (base, mut applied) = effect_fixture("vignette", &scratch);
    let plain = frame(&scratch, &base, 15);
    let default = frame(&scratch, &applied, 15);
    let near_edge = (27 * 96 + 80) * 4;
    let center = (27 * 96 + 48) * 4;
    assert!(default[0] < plain[0] && default[center] == plain[center]);
    tune(&mut applied, "vignette", "radius", json!(0.2));
    let tighter = frame(&scratch, &applied, 15);
    assert!(tighter[near_edge] + 10 < default[near_edge]);
    tune(&mut applied, "vignette", "softness", json!(1.));
    assert!(frame(&scratch, &applied, 15)[near_edge] > tighter[near_edge]);
    tune(&mut applied, "vignette", "intensity", json!(0.));
    assert_eq!(frame(&scratch, &applied, 15), plain);
}

#[test]
fn u1_inspector_halation_shapes_red_spread_around_highlights() {
    let scratch = Scratch::new();
    let (base, mut applied) = effect_fixture("halation", &scratch);
    let plain = frame(&scratch, &base, 15);
    let broad = frame(&scratch, &applied, 15);
    let outside = (27 * 96 + 60) * 4;
    assert!(broad[outside] > plain[outside] && broad[outside] > broad[outside + 2]);
    tune(&mut applied, "halation", "radius", json!(2.));
    assert_eq!(frame(&scratch, &applied, 15)[outside], plain[outside]);
    tune(&mut applied, "halation", "radius", json!(8.));
    tune(&mut applied, "halation", "threshold", json!(1.));
    assert_eq!(frame(&scratch, &applied, 15), plain);
    tune(&mut applied, "halation", "threshold", json!(0.6));
    tune(&mut applied, "halation", "intensity", json!(0.));
    assert_eq!(frame(&scratch, &applied, 15), plain);
}

#[test]
fn u1_inspector_shader_fades_cap_to_the_clip_and_attenuate_each_edge() {
    let scratch = Scratch::new();
    let make_project = |millis| fixture(json!([{
        "id":"v","name":"Video","kind":"video","visible":true,"muted":false,
        "items":[{"id":"effect","name":"Red","type":"shader","start":0,
            "end":Time::from_millis(millis),
            "source":"void main() { fragColor = vec4(1.,0.,0.,1.); }"}]
    }]), json!({}));
    for (ms, cap) in [(50, 0.1), (936, 0.936), (9000, 5.0)] {
        let project = make_project(ms);
        let item = &project.tracks[0].items[0];
        let field = ShaderField::fade("fade_in", "Fade in", 0., item);
        assert!((field.typed("60").unwrap() - cap).abs() < 1e-8);
    }
    let base = make_project(3000);
    let full = frame(&scratch, &base, 6)[0];
    assert!(full > 230, "shader did not cover the frame");
    let mut edited = base.clone();
    for (key, edge, other) in [("fade_in", 6, 84), ("fade_out", 84, 6)] {
        let item = &base.tracks[0].items[0];
        let field = ShaderField::fade(key, "Fade", 0., item);
        let value = field.typed("0.76").unwrap();
        assert_eq!(value, 0.8);
        let Content::Shader(shader) = &item.content else { unreachable!() };
        let op = Op::Patch { item: item.id.clone(), set: field.set(shader, value).unwrap() };
        ops::apply(&mut edited, &op).unwrap();
        let faded = frame(&scratch, &edited, edge)[0];
        assert!(faded > 0 && faded < full - 20, "edge did not fade: {faded}");
        assert_eq!(frame(&scratch, &edited, other)[0], full);
        edited.clone_from(&base);
    }
}

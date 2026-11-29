use super::*;
use crate::panels::u1_inspector_color::{Scratch, fixture};
use plastic_core::time::Time;

#[test]
fn u6b_tile_shift_edit_reaches_the_standalone_renderer_pass() {
    let mut project = fixture(json!([{
        "id":"v","name":"Video","kind":"video","visible":true,"muted":false,
        "items":[{"id":"plate","name":"Plate","type":"image","media":"plate","start":0,
            "end":Time::from_millis(2000),"look":plastic_core::model::Look::default()}]
    }]), json!({"plate":{"name":"Plate","type":"image","width":96,"height":54,"path":"plate.png"}}));
    let op = insert_effect(&project, &project.tracks[0].items[0], "tile-shift", "Tile Shift")
        .expect("Tile Shift can be inserted");
    ops::apply(&mut project, &op).unwrap();
    for (key, value) in [("tiles", json!(7)), ("shift", json!(0.02))] {
        let op = effect_edit(&project.tracks[0].items[0], "tile-shift", key, value).unwrap();
        ops::apply(&mut project, &op).unwrap();
    }
    let Content::Adjustment { effects, .. } = &project.tracks[0].items[0].content else { panic!("expected adjustment") };
    let pass = plastic_render::pass::Effects::from_json(effects, 0.);
    let shift = pass.tile_shift.expect("standalone pass");
    assert_eq!((shift.tiles, shift.shift), (7., 0.02));
    assert!(pass.paper.is_none());
    assert_eq!(project.tracks[1].items[0].id, "plate");
}

#[test]
fn u6b_shader_reset_restores_imported_and_bundled_defaults() {
    let scratch = Scratch::new();
    let imported = json!({
        "format":plastic_core::format_ids::BUNDLE_FORMAT,"version":1,"media":[],
        "project":{"id":"p","name":"Shader defaults","aspectRatio":"16:9","media":[],
            "tracks":[{"id":"t","name":"FX","type":"video","order":0}],
            "timelineItems":[{"id":"shader","trackId":"t","type":"shader","startTime":0,"endTime":2,
                "shaderComposition":{"source":"void main() { fragColor = vec4(tint * gain, 1.0); }",
                "params":{"gain":0.5,"tint":[1,0,0]},"defaults":{"gain":0.25,"tint":[0,1,0]}}}]}
    });
    std::fs::write(scratch.path().join("project.json"), imported.to_string()).unwrap();
    let mut project = plastic_core::bundle::import_bundle(scratch.path()).unwrap().project;
    let reset = |project: &mut Project| {
        let item = &project.tracks[0].items[0];
        let Content::Shader(shader) = &item.content else { panic!("expected shader") };
        let op = Op::Patch { item: item.id.clone(), set: json!({"params":changed_defaults(item, shader)}) };
        ops::apply(project, &op).unwrap();
    };
    reset(&mut project);
    let Content::Shader(shader) = &project.tracks[0].items[0].content else { panic!("expected shader") };
    assert_eq!(shader.params["gain"], [0.25]);
    assert_eq!(shader.params["tint"], [0., 1., 0.]);

    let preset = plastic_core::shader_presets::get("twirl").unwrap();
    let defaults = preset.shader().params;
    let track = &project.tracks[0];
    let select = bundled_preset_edit(&track.items[0], &track.id, preset);
    ops::apply(&mut project, &select).unwrap();
    let id = project.tracks[0].items[0].id.clone();
    let tune = Op::Patch { item: id, set: json!({"params":{"center":[0.25,0.75]}}) };
    ops::apply(&mut project, &tune).unwrap();
    reset(&mut project);
    let Content::Shader(shader) = &project.tracks[0].items[0].content else { panic!("expected shader") };
    assert_eq!(shader.params, defaults);
    assert_eq!(shader.amount, 1.);
}

use super::{Fixture, assert_fields, commands, doc, frame_pixels, passed, png_pixels, run, section};
use serde_json::json;
use std::fs;
use std::process::Command;

#[test]
fn doc_3d_scene_checks_and_composites_the_orbit_over_footage() {
    let f = Fixture::new();
    passed(run(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=0x331744:s=160x90:r=24:d=3",
        "-c:v", "libx264", "-threads", "1",
    ]).arg(f.path("plate.mp4")), None));
    f.write("footage.tsx", r#"<timeline aspect="16:9"><track id="picture">
        <clip id="plate" src="./plate.mp4" start={0} end={3} />
    </track></timeline>"#);
    assert_eq!(f.json(&["source", "apply", "$project", "footage.tsx"])["applied"], true);
    let body = doc(&f, "3d-scenes");
    let [check, place, look] = commands(section(&body, "Check and place the scene"));
    f.write("orbit.tsx", &super::super::code_example(&body, "orbit.tsx").unwrap());
    let checked = check.json(&f);
    assert_fields(&checked, &json!({"/findings":[],"/frames":{"len":6},"/sheet":"orbit.png"}));
    let first = fs::read(f.path(checked["frames"][0]["frame"].as_str().unwrap())).unwrap();
    let last = fs::read(f.path(checked["frames"][5]["frame"].as_str().unwrap())).unwrap();
    assert!(png_pixels(&first).2 != png_pixels(&last).2, "camera must change the view");
    let times = [0.25, 0.5, 1.5, 2.25, 2.75];
    let samples = |report: &serde_json::Value| {
        assert_eq!(report["frames"].as_array().unwrap().len(), times.len());
        times.into_iter().enumerate().map(|(i, at)| {
            assert_eq!(report["frames"][i]["at"], at);
            frame_pixels(&f, report, i)
        }).collect::<Vec<_>>()
    };
    let baseline = samples(&look.json(&f));
    for (_, _, pixels) in &baseline {
        assert!(pixels == &baseline[0].2, "the footage must be constant across samples");
        assert!(pixels[0] > 30 && pixels[2] > 45, "the colored footage must be visible");
    }
    let placed = place.json(&f);
    let item = placed["item"].as_str().unwrap();
    assert!(f.tsx().contains(item));
    let rendered = samples(&look.json(&f));
    let mut masks = Vec::new();
    for ((at, (w, h, before)), (cw, ch, after)) in times.into_iter().zip(baseline).zip(rendered) {
        assert_eq!((cw, ch), (w, h));
        if !(0.5..2.5).contains(&at) {
            assert!(after == before, "frame outside the graphic changed at {at}s");
            continue;
        }
        let mask: Vec<_> = before.as_chunks::<4>().0.iter().zip(after.as_chunks::<4>().0)
            .map(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(&av, &bv)| av.abs_diff(bv) > 24))
            .collect();
        let changed = mask.iter().filter(|&&pixel| pixel).count();
        assert!(changed > 100 && changed < mask.len() / 2, "expected a visible object over the footage at {at}s: {changed} pixels");
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            let offset = ((y * w + x) * 4) as usize;
            assert_eq!(before[offset..offset + 4], after[offset..offset + 4], "the corner at ({x}, {y}) must keep the footage at {at}s");
        }
        masks.push(mask);
    }
    assert!(masks[0] != masks[2], "the object did not change with the sampled camera view");
}

#[test]
fn doc_3d_scene_draws_two_instances_two_texels_and_a_timed_shader() {
    let f = Fixture::new();
    let body = doc(&f, "3d-scenes");
    let guide = section(&body, "Test instances, textures, and a shader");
    let [check] = commands(guide);
    f.write("detail.tsx", &super::super::code_example(guide, "detail.tsx").unwrap());
    let report = check.json(&f);
    assert_fields(&report, &json!({"/findings":[],"/frames":{"len":6}}));
    for (i, expected_blue) in [51_u8, 84, 119, 155, 191, 227].into_iter().enumerate() {
        let name = report["frames"][i]["frame"].as_str().unwrap();
        let (w, h, bytes) = png_pixels(&fs::read(f.path(name)).unwrap());
        assert_eq!((w, h), (320, 180));
        let pixel = |x: usize, y: usize| &bytes[(y * 320 + x) * 4..][..4];
        for x in [56, 115] {
            assert_eq!(pixel(x, 50), [255, 0, 0, 255], "red instance at x={x}");
        }
        assert_eq!(pixel(86, 50), [0, 0, 0, 255], "gap between instances");
        assert_eq!(pixel(224, 50), [0, 255, 0, 255], "left texel");
        assert_eq!(pixel(259, 50), [0, 0, 255, 255], "right texel");
        let at = pixel(160, 130);
        assert_eq!([at[0], at[1], at[3]], [0, 0, 255]);
        assert!(at[2].abs_diff(expected_blue) <= 4, "shader frame {i}: {at:?}");
    }
}

use super::*;

#[test]
fn doc_source_refits_layout_slots_without_overriding_a_manual_keyframe() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Change aspect with a layout and a manual keyframe");
    let [initial, print, check, apply, look] = commands(guide);
    f.write(
        "layout-frame.tsx",
        &super::super::code_example(guide, "layout-frame.tsx").unwrap(),
    );
    let keys = super::super::code_example(guide, "framing-keys.tsx").unwrap();
    let mut encoder = png::Encoder::new(File::create(f.path("panorama.png")).unwrap(), 320, 90);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let green = [39, 180, 71];
    let line = [
        [180, 35, 46].repeat(96),
        green.repeat(128),
        [32, 35, 190].repeat(96),
    ]
    .concat();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&line.repeat(90))
        .unwrap();
    assert_eq!(initial.json(&f)["applied"], true);
    print.redirect(&f);
    let printed = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let candidate = printed
        .replace("aspect=\"16:9\"", "aspect=\"9:16\"")
        .replace("id=\"manual\"", &format!("id=\"manual\" {}", keys.trim()));
    assert!(candidate.contains("aspect=\"9:16\"") && candidate.contains(keys.trim()));
    f.write("timeline.tsx", &candidate);
    let before = f.source();
    assert_eq!(check.json(&f)["ok"], true);
    assert_eq!(f.source(), before);
    assert_eq!(apply.json(&f)["applied"], true);
    let review = look.json(&f);
    assert_eq!(review["frames"].as_array().unwrap().len(), 5);
    for (i, at) in [0.5, 1.5, 2.5, 3.25, 3.75].into_iter().enumerate() {
        assert_eq!(review["frames"][i]["at"], at);
        let (w, h, rgba) = frame_pixels(&f, &review, i);
        assert_eq!((w, h), (160, 284));
        let pixel = |x, y| rgba[((y * w + x) * 4) as usize..][..3].to_vec();
        let right = if matches!(i, 0 | 2) { green } else { [0; 3] };
        assert_eq!(pixel(120, 10), right, "canvas corner at {at}");
        assert_eq!(pixel(120, h - 10), right, "canvas corner at {at}");
        let x = if i == 1 { 40 } else { 80 };
        assert_eq!(pixel(x, 141), green, "image disappeared at {at}");
        if i == 1 {
            assert_eq!(
                pixel(120, 141),
                [0; 3],
                "layout does not fill the unassigned slot"
            );
        }
        if i >= 3 {
            let expected = if i == 3 { [0; 3] } else { green };
            assert_eq!(pixel(80, 120), expected, "authored zoom at {at}s");
        }
    }
}

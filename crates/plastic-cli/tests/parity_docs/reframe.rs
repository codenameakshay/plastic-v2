use super::{Fixture, commands, doc, frame_pixels, section};
use serde_json::Value;
use std::fs::File;

#[test]
fn doc_source_refills_the_canvas_but_preserves_explicit_framing() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Reframe a source when the aspect changes");
    let [apply_square, look_square, apply_wide, look_wide] = commands(guide);
    for name in ["square.tsx", "wide.tsx"] {
        f.write(name, &super::super::code_example(guide, name).unwrap());
    }
    let mut encoder = png::Encoder::new(File::create(f.path("wide.png")).unwrap(), 160, 90);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let line = [[230, 0, 0].repeat(30), [0, 230, 0].repeat(100), [0, 0, 230].repeat(30)].concat();
    encoder.write_header().unwrap().write_image_data(&line.repeat(90)).unwrap();
    let point = |report: &Value, i, x, y, height| {
        let (w, h, pixels) = frame_pixels(&f, report, i);
        assert_eq!((w, h), (160, height));
        let offset = ((y * w + x) * 4) as usize;
        <[u8; 3]>::try_from(&pixels[offset..offset + 3]).unwrap()
    };
    let red = [230, 0, 0];
    let green = [0, 230, 0];
    let blue = [0, 0, 230];
    let black = [0, 0, 0];
    assert_eq!(apply_square.json(&f)["applied"], true);
    let square = look_square.json(&f);
    for x in [5, 154] {
        for y in [5, 80, 154] {
            assert_eq!(point(&square, 0, x, y, 160), green);
        }
    }
    assert_eq!(apply_wide.json(&f)["applied"], true);
    let wide = look_wide.json(&f);
    assert_eq!(point(&wide, 0, 5, 45, 90), red);
    assert_eq!(point(&wide, 0, 154, 45, 90), blue);
    for (report, height) in [(&square, 160), (&wide, 90)] {
        for (x, color) in [(35, black), (45, red), (80, green), (114, blue), (125, black)] {
            assert_eq!(point(report, 1, x, height / 2, height), color, "explicit framing at x={x}, height={height}");
        }
    }
}

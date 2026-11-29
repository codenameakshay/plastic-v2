#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
use std::io::Cursor;
use std::process::Command;
use support::{Fixture, run};

#[test]
fn x3_fast_still_preserves_a_non_person_subject_at_delivery_size() {
    let f = Fixture::new();
    // A shaded red apple, with a green leaf and brown stem, on a blue background.
    let mut ppm = b"P6\n320 180\n255\n".to_vec();
    for y in 0..180 {
        for x in 0..320 {
            let (x, y) = (f64::from(x), f64::from(y));
            let oval = |cx: f64, cy: f64, rx: f64, ry: f64| ((x - cx) / rx).hypot((y - cy) / ry);
            let body = oval(135., 91., 40., 52.).min(oval(179., 93., 40., 54.));
            let shine = (-oval(133., 61., 15., 21.).powi(2)).exp();
            ppm.extend_from_slice(&if (150. ..156.).contains(&(x - (y - 52.) / 4.))
                && (27. ..52.).contains(&y)
            {
                [72, 37, 13]
            } else if oval(171. + (88. - y) * 0.4, 37., 25., 9.) < 1. {
                [52, 111, 21]
            } else if body < 1. {
                [(132. + 60. * (1. - body) + 56. * shine) as u8,
                    (15. + 50. * shine) as u8, (26. + 45. * shine) as u8]
            } else {
                [57, 123, 176]
            });
        }
    }
    fs::write(f.path("apple.ppm"), ppm).unwrap();
    let upscale = run(Command::new("ffmpeg").current_dir(&f.dir.0).args([
        "-nostdin", "-v", "error", "-i", "apple.ppm", "-vf", "scale=2048:1152",
        "-update", "1", "-threads", "1", "apple.png",
    ]), None);
    assert!(upscale.status.success(), "{}", String::from_utf8_lossy(&upscale.stderr));

    let args = ["media", "matte", "$project", "apple.png", "--fast", "--out", "mask.png"];
    let report = f.json(&args);
    assert_eq!(report["analysisSize"], serde_json::json!({"width": 640, "height": 360}));
    assert_eq!(report["cached"], false);
    let file = f.path("mask.png");
    let bytes = fs::read(&file).unwrap();
    let mut decoder = png::Decoder::new(Cursor::new(&bytes)).read_info().unwrap();
    let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
    let info = decoder.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height, info.color_type), (1920, 1080, png::ColorType::Grayscale));
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert!(pixels[540 * 1920 + 930] >= 240);
    assert!(pixels[120 * 1920 + 120] <= 5);
    assert!(pixels[540 * 1920 + 150] <= 5);
    assert!((360_000..480_000).contains(&pixels.iter().filter(|&&v| v >= 230).count()));
    assert_eq!(f.json(&args)["cached"], true);
    assert_eq!(fs::read(file).unwrap(), bytes);
}

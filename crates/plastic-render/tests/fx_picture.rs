//! Picture effects rendered end to end: a saved project with `look.fx` through `Frames::render`,
//! the path both export and the editor viewer use. Canvases 1080 px tall make one design pixel
//! one canvas pixel.
use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack, Look, Project};
use plastic_core::time::Time;
use plastic_render::export::Frames;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("plastic-fx-picture-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An image layer: size, straight RGBA, look.
struct Img {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    look: Look,
}

fn img(w: u32, h: u32, look: Look, color: impl Fn(u32, u32) -> [u8; 3]) -> Img {
    let rgba = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| {
        let [r, g, b] = color(x, y);
        [r, g, b, 255]
    }).collect();
    Img { w, h, rgba, look }
}

fn fx(value: Value) -> Look {
    Look { fx: serde_json::from_value(value).unwrap(), ..Look::default() }
}

fn scaled(scale: f32, value: Value) -> Look {
    let mut look = fx(value);
    look.transform.scale = scale;
    look
}

fn project(canvas: (u32, u32), media: Vec<(String, Value)>, items: Vec<Value>) -> Project {
    let tracks: Vec<Value> = items.into_iter().enumerate().map(|(n, item)| json!({
        "id": format!("t{n}"), "name": format!("t{n}"), "kind": "video", "visible": true, "muted": false, "items": [item]
    })).collect();
    serde_json::from_value(json!({
        "id": "p", "name": "p", "canvas": {"width": canvas.0, "height": canvas.1, "fps": 30, "sample_rate": 48000},
        "media": media.into_iter().collect::<serde_json::Map<_, _>>(), "tracks": tracks
    })).unwrap()
}

/// Renders frame `k` of image layers listed top first.
fn render(dir: &Path, canvas: (u32, u32), layers: &[Img], k: u64) -> Vec<u8> {
    let mut media = Vec::new();
    let mut items = Vec::new();
    for (n, layer) in layers.iter().enumerate() {
        let id = format!("m{n}");
        let file = std::fs::File::create(dir.join(format!("{id}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, layer.w, layer.h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&layer.rgba).unwrap();
        media.push((id.clone(), json!({"name": id, "path": format!("{id}.png"), "type": "image", "width": layer.w, "height": layer.h})));
        items.push(json!({"id": format!("i{n}"), "name": "i", "start": 0, "end": Time::from_millis(1000), "type": "image", "media": id, "look": layer.look}));
    }
    let p = project(canvas, media, items);
    let mut frames = Frames::new(Arc::new(p), dir, canvas.0, canvas.1).unwrap();
    frames.render(k).unwrap().to_vec()
}

fn px(frame: &[u8], width: u32, x: u32, y: u32) -> [i32; 3] {
    let i = ((y * width + x) * 4) as usize;
    [frame[i], frame[i + 1], frame[i + 2]].map(i32::from)
}

fn near(got: [i32; 3], want: [i32; 3], tol: i32) -> bool {
    got.iter().zip(want).all(|(g, w)| (g - w).abs() <= tol)
}

fn keyframes(property: KeyProp, keys: &[(Time, f32)]) -> KeyframeTrack {
    KeyframeTrack { property, keyframes: keys.iter().map(|&(time, value)| Keyframe { time, value, ease: None }).collect(), ease_in_out: false, repeat: None }
}

const KEYED: [[u8; 3]; 4] = [[0, 255, 0], [200, 100, 50], [100, 180, 90], [26, 26, 26]];

#[test]
fn chroma_key_removes_the_key_colour_and_spill_and_luma_key_cuts_dark_pixels() {
    let dir = Dir::new("key");
    let bands = |look: Look| img(16, 16, look, |x, _| KEYED[(x / 4) as usize]);
    let chroma = |spill: f64| bands(fx(json!({"keyer": {"type": "chroma", "color": "#00ff00", "tolerance": 0.25, "softness": 0.08, "spill": spill}})));
    let frame = render(&dir.0, (16, 16), &[chroma(0.0)], 0);
    assert_eq!(px(&frame, 16, 2, 8), [0, 0, 0]);
    assert!(near(px(&frame, 16, 6, 8), [200, 100, 50], 1), "{:?}", px(&frame, 16, 6, 8));
    assert!(near(px(&frame, 16, 10, 8), [100, 180, 90], 1), "{:?}", px(&frame, 16, 10, 8));
    let frame = render(&dir.0, (16, 16), &[chroma(1.0)], 0);
    assert!(near(px(&frame, 16, 10, 8), [100, 100, 90], 1), "{:?}", px(&frame, 16, 10, 8));

    let frame = render(&dir.0, (16, 16), &[bands(fx(json!({"keyer": {"type": "luma", "low": 0.2, "high": 1.0}})))], 0);
    assert_eq!(px(&frame, 16, 14, 8), [0, 0, 0]);
    assert!(near(px(&frame, 16, 6, 8), [200, 100, 50], 1));
}

#[test]
fn shape_masks_cut_feather_invert_and_follow_keyframed_offsets() {
    let dir = Dir::new("mask");
    let white = |look: Look| img(16, 16, look, |_, _| [255; 3]);
    let rect = |extra: Value| {
        let mut mask = json!({"shape": {"type": "rect", "x": 0.5, "y": 0.5, "w": 0.5, "h": 0.5}});
        mask.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        fx(json!({"mask": mask}))
    };
    let frame = render(&dir.0, (16, 16), &[white(rect(json!({})))], 0);
    assert_eq!((px(&frame, 16, 2, 8)[0], px(&frame, 16, 8, 8)[0]), (0, 255));
    let frame = render(&dir.0, (16, 16), &[white(rect(json!({"invert": true})))], 0);
    assert_eq!((px(&frame, 16, 2, 8)[0], px(&frame, 16, 8, 8)[0]), (255, 0));

    // Left edge through the centre of pixel 4; 540 design px of feather is 8 canvas px here.
    let feathered = fx(json!({"mask": {"shape": {"type": "rect", "x": 0.5, "y": 0.5, "w": 0.4375, "h": 2.0}, "feather": 540}}));
    let frame = render(&dir.0, (16, 16), &[white(feathered)], 0);
    assert!((px(&frame, 16, 4, 8)[0] - 128).abs() <= 2, "{:?}", px(&frame, 16, 4, 8));
    assert!(px(&frame, 16, 6, 8)[0] < 230, "feather has no width: {:?}", px(&frame, 16, 6, 8));

    let mut moved = rect(json!({}));
    moved.keyframes.push(keyframes(KeyProp::MaskX, &[(Time::ZERO, 0.25)]));
    let frame = render(&dir.0, (16, 16), &[white(moved)], 0);
    assert_eq!((px(&frame, 16, 5, 8)[0], px(&frame, 16, 13, 8)[0]), (0, 255));

    let ellipse = fx(json!({"mask": {"shape": {"type": "ellipse", "x": 0.5, "y": 0.5, "w": 0.5, "h": 0.5}}}));
    let frame = render(&dir.0, (16, 16), &[white(ellipse)], 0);
    assert_eq!((px(&frame, 16, 8, 8)[0], px(&frame, 16, 4, 4)[0]), (255, 0));

    let triangle = fx(json!({"mask": {"shape": {"type": "polygon", "points": [[0.5, 0.1], [0.9, 0.9], [0.1, 0.9]]}}}));
    let frame = render(&dir.0, (16, 16), &[white(triangle)], 0);
    assert_eq!([px(&frame, 16, 8, 10)[0], px(&frame, 16, 2, 2)[0], px(&frame, 16, 8, 1)[0]], [255, 0, 0]);
}

#[test]
fn secondary_grade_changes_only_qualified_reds() {
    let dir = Dir::new("secondary");
    let grade = json!({"wheels": {"offset": {"r": 0, "g": 0, "b": 0}, "lift": {"r": 0, "g": 0, "b": 0},
        "gamma": {"r": 0, "g": 0, "b": 0}, "gain": {"r": 0, "g": 0, "b": 0}, "saturation": 0}});
    let look = fx(json!({"secondary": {"qualifier": {"hue": [0, 30], "saturation": [0.2, 1], "luma": [0, 1], "softness": 0.1}, "grade": grade}}));
    let frame = render(&dir.0, (16, 16), &[img(16, 16, look, |x, _| if x < 8 { [200, 30, 30] } else { [30, 30, 200] })], 0);
    // Rec.709 luma of (200, 30, 30) is 66.
    assert!(near(px(&frame, 16, 4, 8), [66, 66, 66], 2), "{:?}", px(&frame, 16, 4, 8));
    assert!(near(px(&frame, 16, 12, 8), [30, 30, 200], 1), "{:?}", px(&frame, 16, 12, 8));
}

#[test]
fn sharpen_overshoots_a_step_edge() {
    let dir = Dir::new("sharpen");
    let step = img(16, 1080, fx(json!({"sharpen": {"amount": 1, "radius": 1}})), |x, _| if x < 8 { [64; 3] } else { [192; 3] });
    let frame = render(&dir.0, (16, 1080), &[step], 0);
    let (dark, light) = (px(&frame, 16, 7, 540)[0], px(&frame, 16, 8, 540)[0]);
    assert!(dark <= 50 && light >= 205, "{dark} {light}");
}

#[test]
fn denoise_flattens_noise_and_keeps_a_hard_edge() {
    let dir = Dir::new("denoise");
    let mut seed = 0x2545_f491_u64;
    let mut uniform = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    let noise: Vec<f64> = (0..64 * 1080).map(|_| (-2.0 * uniform().ln()).sqrt() * (std::f64::consts::TAU * uniform()).cos() * 20.0).collect();
    let layer = |look: Look| img(64, 1080, look, |x, y| {
        let v = (if x < 32 { 64.0 } else { 192.0 } + noise[(y * 64 + x) as usize]).round().clamp(0.0, 255.0) as u8;
        [v; 3]
    });
    let stats = |frame: &[u8]| {
        let flat: Vec<f64> = (400..680).flat_map(|y| (6..26).map(move |x| (x, y))).map(|(x, y)| f64::from(px(frame, 64, x, y)[0])).collect();
        let mean = flat.iter().sum::<f64>() / flat.len() as f64;
        let sigma = (flat.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / flat.len() as f64).sqrt();
        let edge = (400..680).map(|y| f64::from(px(frame, 64, 32, y)[0] - px(frame, 64, 31, y)[0])).sum::<f64>() / 280.0;
        (sigma, edge)
    };
    let (noisy, _) = stats(&render(&dir.0, (64, 1080), &[layer(Look::default())], 0));
    assert!(noisy > 17.0, "source noise {noisy}");
    let (sigma, edge) = stats(&render(&dir.0, (64, 1080), &[layer(fx(json!({"denoise": {"amount": 1}})))], 0));
    assert!(sigma < 8.0 && edge >= 100.0, "sigma {sigma}, edge {edge}");
}

#[test]
fn directional_blur_spreads_a_line_along_its_angle_only() {
    let dir = Dir::new("dirblur");
    let line = img(16, 1080, fx(json!({"directionalBlur": {"amount": 3, "angle": 0}})), |x, y| if x == 8 && y >= 540 { [255; 3] } else { [0; 3] });
    let frame = render(&dir.0, (16, 1080), &[line], 0);
    // Seven equal taps one pixel apart: 255 / 7.
    for x in 5..=11 {
        assert!((px(&frame, 16, x, 700)[0] - 36).abs() <= 2, "x {x}: {:?}", px(&frame, 16, x, 700));
    }
    assert_eq!(px(&frame, 16, 12, 700)[0], 0);
    assert!((4..=12).all(|x| px(&frame, 16, x, 539)[0] == 0));
}

#[test]
fn lens_correction_moves_a_radial_point_to_the_model_position() {
    let dir = Dir::new("lens");
    let (k1, k2) = (-0.18, 0.02);
    let column = img(256, 256, fx(json!({"lensCorrection": {"k1": k1, "k2": k2}})), |x, _| if x == 239 { [255; 3] } else { [0; 3] });
    let frame = render(&dir.0, (256, 256), &[column], 0);
    let row: Vec<i32> = (0..256).map(|x| px(&frame, 256, x, 128)[0]).collect();
    let brightest = (0..256).max_by_key(|&x| row[x]).unwrap() as f64;
    // Output offset u samples the source at u * (1 + k1 r² + k2 r⁴), r normalised by the half-diagonal.
    let source = |u: f64| {
        let r2 = (u * u + 0.25) / (2.0 * 128.0 * 128.0);
        u * (1.0 + k1 * r2 + k2 * r2 * r2)
    };
    let (mut lo, mut hi) = (0.0, 128.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if source(mid) < 239.5 - 128.0 { lo = mid } else { hi = mid }
    }
    let expected = 128.0 + lo - 0.5;
    assert!((brightest - expected).abs() <= 1.0, "brightest {brightest}, expected {expected}");
}

#[test]
fn corner_pin_maps_the_centre_to_the_crossing_of_the_diagonals() {
    let dir = Dir::new("pin");
    // Canvas px from the centre: (-30,-30) (30,-30) (10,30) (-10,30), in design px for a 64 px tall canvas.
    let s = 1080.0 / 64.0;
    let corners = [[-30.0 * s, -30.0 * s], [30.0 * s, -30.0 * s], [10.0 * s, 30.0 * s], [-10.0 * s, 30.0 * s]];
    let quadrants = img(64, 64, fx(json!({"cornerPin": {"corners": corners}})), |x, y| match (x < 32, y < 32) {
        (true, true) => [255, 0, 0],
        (false, true) => [0, 255, 0],
        (true, false) => [0, 0, 255],
        (false, false) => [255, 255, 255],
    });
    let frame = render(&dir.0, (64, 64), &[quadrants], 0);
    // The diagonals cross at y = +15, so the red/blue boundary sits there and not at the corners' mean (y = 0).
    let above = px(&frame, 64, 26, 42);
    let below = px(&frame, 64, 26, 52);
    assert!(above[0] > 200 && above[2] < 50, "{above:?}");
    assert!(below[2] > 200 && below[0] < 50, "{below:?}");
}

#[test]
fn corner_pin_corners_can_be_keyframed() {
    let dir = Dir::new("pin-keys");
    // A white picture pinned to a rectangle whose bottom-right corner slides from x = +30 to x = +10 (canvas px).
    let s = 1080.0 / 64.0;
    let corners = [[-30.0 * s, -30.0 * s], [30.0 * s, -30.0 * s], [30.0 * s, 30.0 * s], [-30.0 * s, 30.0 * s]];
    let mut look = fx(json!({"cornerPin": {"corners": corners}}));
    look.keyframes.push(keyframes(KeyProp::CornerBrX, &[(Time::ZERO, (30.0 * s) as f32), (Time::of_frame(2, 30), (10.0 * s) as f32)]));
    let white = || img(64, 64, look.clone(), |_, _| [255; 3]);
    let first = render(&dir.0, (64, 64), &[white()], 0);
    let last = render(&dir.0, (64, 64), &[white()], 2);
    // Frame 0 still fills the lower right; by frame 2 the corner has moved in and that area is empty.
    assert_eq!(px(&first, 64, 58, 58), [255; 3], "{:?}", px(&first, 64, 58, 58));
    assert_eq!(px(&last, 64, 58, 58), [0; 3], "{:?}", px(&last, 64, 58, 58));
    assert_eq!(px(&last, 64, 12, 12), [255; 3]);
}

#[test]
fn shadow_stroke_and_glow_draw_outside_the_layer_alpha() {
    let dir = Dir::new("style");
    // A white 20 px square centred at (32, 540): x 22..42, y 530..550.
    let square = |look: Value| img(20, 20, scaled(0.3125, look), |_, _| [255; 3]);
    let gray = img(64, 1080, Look::default(), |_, _| [128; 3]);
    let shadow = json!({"dropShadow": {"color": "#000000", "opacity": 1, "distance": 10, "angle": 135, "blur": 0}});
    let frame = render(&dir.0, (64, 1080), &[square(shadow), gray], 0);
    assert_eq!(px(&frame, 64, 46, 540), [0, 0, 0]);
    assert_eq!(px(&frame, 64, 46, 527), [128, 128, 128]);

    let frame = render(&dir.0, (64, 1080), &[square(json!({"stroke": {"color": "#ff0000", "width": 4}}))], 0);
    assert!(near(px(&frame, 64, 44, 540), [255, 0, 0], 1), "{:?}", px(&frame, 64, 44, 540));
    assert_eq!(px(&frame, 64, 47, 540), [0, 0, 0]);

    let frame = render(&dir.0, (64, 1080), &[square(json!({"glow": {"color": "#ffffff", "radius": 6, "intensity": 1}}))], 0);
    assert!(px(&frame, 64, 43, 540)[0] > 0);
    assert_eq!(px(&frame, 64, 49, 540), [0, 0, 0]);

    // The mask hides the square's right half; the stroke follows the masked edge inside the box.
    let masked = json!({"stroke": {"color": "#ff0000", "width": 4}, "mask": {"shape": {"type": "rect", "x": 0.25, "y": 0.5, "w": 0.5, "h": 1}}});
    let frame = render(&dir.0, (64, 1080), &[square(masked)], 0);
    assert!(near(px(&frame, 64, 34, 540), [255, 0, 0], 1), "{:?}", px(&frame, 64, 34, 540));
}

#[test]
fn motion_blur_smears_a_moving_square_and_leaves_a_still_one_untouched() {
    let dir = Dir::new("motion");
    // A white 20 px square crossing the canvas at 60 px per frame.
    let mut moving = scaled(0.15625, json!({"motionBlur": {"shutter": 0.5}}));
    moving.keyframes.push(keyframes(KeyProp::X, &[(Time::ZERO, -60.0), (Time::of_frame(2, 30), 60.0)]));
    let frame = render(&dir.0, (128, 1080), &[img(20, 20, moving, |_, _| [255; 3])], 1);
    let peak = (0..128).map(|x| px(&frame, 128, x, 540)[0]).max().unwrap();
    // A 30 px shutter path over a 20 px square covers the middle 2/3 of the time: 170.
    assert!((peak - 170).abs() <= 3, "peak {peak}");

    let still = |look: Value| img(20, 20, scaled(0.15625, look), |x, _| [255, (x * 12) as u8, 0]);
    assert_eq!(render(&dir.0, (128, 1080), &[still(json!({"motionBlur": {"shutter": 0.5}}))], 1),
        render(&dir.0, (128, 1080), &[still(json!({}))], 1));
}

#[test]
fn log_inputs_put_eighteen_percent_gray_at_rec709_code_104() {
    let dir = Dir::new("log");
    // 18% gray in each encoding, as 8-bit code values.
    for (curve, code) in [("s-log3", 105), ("v-log", 108), ("apple-log", 125)] {
        let frame = render(&dir.0, (16, 16), &[img(16, 16, fx(json!({"logInput": curve})), |_, _| [code; 3])], 0);
        assert!(near(px(&frame, 16, 8, 8), [104; 3], 3), "{curve}: {:?}", px(&frame, 16, 8, 8));
    }
}

#[test]
fn deflicker_evens_out_alternating_frame_brightness() {
    let dir = Dir::new("deflicker");
    let clip = dir.0.join("flicker.mkv");
    // Y 102 and 136 decode to RGB 100 and 140.
    let mut ffmpeg = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "64x36", "-r", "30", "-i", "pipe:0",
            "-c:v", "ffv1", "-y"])
        .arg(&clip)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let frames: Vec<u8> = (0..30).flat_map(|i| {
        std::iter::repeat_n(if i % 2 == 0 { 102 } else { 136 }, 64 * 36).chain(std::iter::repeat_n(128, 32 * 18 * 2))
    }).collect();
    std::io::Write::write_all(ffmpeg.stdin.as_mut().unwrap(), &frames).unwrap();
    let out = ffmpeg.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let render_clip = |look: Look| {
        let p = project((64, 36), vec![("v".into(), json!({"name": "v", "path": "flicker.mkv",
            "type": "video", "width": 64, "height": 36, "duration": Time::from_millis(1000), "has_audio": false}))],
            vec![json!({"id": "c", "name": "c", "start": 0, "end": Time::from_millis(1000), "type": "video", "media": "v",
                "src_in": 0, "audio": null, "look": look})]);
        let mut frames = Frames::new(Arc::new(p), &dir.0, 64, 36).unwrap();
        (0..30).map(|k| px(frames.render(k).unwrap(), 64, 32, 18)[0]).collect::<Vec<_>>()
    };
    let raw = render_clip(Look::default());
    assert!(raw.iter().enumerate().all(|(k, &v)| (v - if k % 2 == 0 { 100 } else { 140 }).abs() <= 2), "{raw:?}");
    let even = render_clip(fx(json!({"deflicker": {"amount": 1}})));
    assert!(even.iter().all(|&v| (v - 120).abs() <= 3), "{even:?}");
}

/// Writes a 1 s H.264 clip from an ffmpeg lavfi graph.
fn lavfi_video(path: &Path, graph: &str) {
    let status = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", graph, "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(path).stdin(Stdio::null()).status().unwrap();
    assert!(status.success());
}

/// A red clip cut out by a person matte (a 32x192 white box on black), over a blue picture.
fn matted_over_blue(dir: &Path, fx_json: Value) -> Vec<u8> {
    let size = (128, 1080);
    lavfi_video(&dir.join("red.mp4"), "color=c=red:s=128x1080:r=30:d=1");
    lavfi_video(&dir.join("matte.mp4"), "color=c=black:s=128x1080:r=30:d=1,drawbox=x=48:y=432:w=32:h=192:color=white:t=fill");
    let mut blue = std::fs::File::create(dir.join("blue.png")).unwrap();
    let mut encoder = png::Encoder::new(&mut blue, size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&[0, 0, 255, 255].repeat((size.0 * size.1) as usize)).unwrap();
    let video = |id: &str| json!({"name": id, "path": format!("{id}.mp4"), "type": "video", "width": size.0, "height": size.1, "duration": Time::from_millis(1000), "has_audio": false});
    let mut look = fx(fx_json);
    look.matte = Some(plastic_core::model::MatteRef { media: "matte".into(), first: Time::ZERO, invert: false });
    let p = project(size, vec![
        ("red".into(), video("red")), ("matte".into(), video("matte")),
        ("blue".into(), json!({"name": "blue", "path": "blue.png", "type": "image", "width": size.0, "height": size.1})),
    ], vec![
        json!({"id": "cut", "name": "cut", "start": 0, "end": Time::from_millis(1000), "type": "video", "media": "red", "src_in": 0, "look": look}),
        json!({"id": "bg", "name": "bg", "start": 0, "end": Time::from_millis(1000), "type": "image", "media": "blue", "look": Look::default()}),
    ]);
    Frames::new(Arc::new(p), dir, size.0, size.1).unwrap().render(0).unwrap().to_vec()
}

#[test]
fn directional_blur_on_a_matted_clip_follows_the_cutout_not_the_source_rectangle() {
    let dir = Dir::new("matte-dirblur");
    let is_blue = |p: [i32; 3]| p[2] > 200 && p[0] < 60;
    // Horizontal blur of 12 px: the red box may spread to about x = 36 and x = 92, never further.
    let blurred = matted_over_blue(&dir.0, json!({"directionalBlur": {"amount": 12, "angle": 0}}));
    assert!(px(&blurred, 128, 64, 528)[0] > 200, "centre of the cutout is red: {:?}", px(&blurred, 128, 64, 528));
    for (x, y) in [(44, 528), (84, 528)] {
        assert!(px(&blurred, 128, x, y)[0] > 50, "({x}, {y}) is inside the horizontal blur and must pick up red: {:?}", px(&blurred, 128, x, y));
    }
    for (x, y) in [(4, 528), (30, 528), (100, 528), (124, 528), (64, 426), (64, 100), (64, 1000), (4, 4), (124, 1076)] {
        assert!(is_blue(px(&blurred, 128, x, y)), "({x}, {y}) is outside the matte's blur and must stay background: {:?}", px(&blurred, 128, x, y));
    }
    // Without the blur the cutout is the same box.
    let sharp = matted_over_blue(&dir.0, json!({}));
    for (x, y) in [(30, 528), (44, 528), (84, 528)] {
        assert!(is_blue(px(&sharp, 128, x, y)), "sharp ({x}, {y}) must stay background: {:?}", px(&sharp, 128, x, y));
    }
    assert!(px(&sharp, 128, 64, 528)[0] > 200);
}

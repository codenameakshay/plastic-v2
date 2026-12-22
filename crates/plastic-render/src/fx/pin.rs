//! Pin, tracked mask, face boxes and the perspective and rolling-shutter stabilize lanes. These read
//! analysis caches, so they resolve on the CPU in `Tracking::layer` and `finish`, not in `pack`.
//! Owns `FX.v[42..43]` and `FX.v[44..48]`: 44..47 the next frame's stabilize homography rows (44.w
//! the rolling-shutter fraction), 47 the face parameters.
use super::{Layer, Prepared};
use anyhow::{Context, Result};
use plastic_core::fx::{PointRef, Shape};
use plastic_core::model::{Content, Look, Project};
use plastic_core::stabilize::Stabilize;
use plastic_core::time::Time;
use plastic_media::stabilize::Sample;
use plastic_media::tracking::{Faces, PointTrack};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const SLOTS: std::ops::Range<usize> = 42..43;
/// Rows of the next frame's stabilize homography; `FX.v[44].w` is the rolling-shutter fraction.
pub const ROLLING: std::ops::Range<usize> = 44..47;

pub const WGSL: &str = "
fn fx_pin(center: vec2<f32>) -> vec2<f32> {
    return center;
}
";

pub fn pack(_layer: &Layer<'_>, _out: &mut Prepared) {}

/// A clip's stabilization sample at a source time; the renderer's cache of prepared paths.
pub type Stabilized<'a> = dyn FnMut(&str, Stabilize, Time) -> Result<Sample> + 'a;

/// Analyses read from a project's caches, kept across frames.
#[derive(Default)]
pub struct Tracking {
    points: HashMap<(PathBuf, String), Arc<PointTrack>>,
    faces: HashMap<PathBuf, Arc<Faces>>,
}

/// One layer's analysis-driven state.
#[derive(Default)]
pub struct Tracked {
    /// The look with its mask moved by the mask's track; None keeps the authored look.
    pub look: Option<Look>,
    position: Option<[f32; 2]>,
    faces: Option<super::faces::Boxes>,
}

impl Tracking {
    fn point(&mut self, dir: &Path, project: &Project, media: &str, seed: &PointRef) -> Result<Arc<PointTrack>> {
        let source = project.media_path(dir, media).with_context(|| format!("unknown media {media}"))?;
        let key = (source.clone(), serde_json::to_string(seed)?);
        if let Some(track) = self.points.get(&key) { return Ok(track.clone()); }
        let track = Arc::new(plastic_media::tracking::load_point(dir, &source, seed)?);
        self.points.insert(key, track.clone());
        Ok(track)
    }

    fn faces(&mut self, dir: &Path, project: &Project, media: &str) -> Result<Arc<Faces>> {
        let source = project.media_path(dir, media).with_context(|| format!("unknown media {media}"))?;
        if let Some(faces) = self.faces.get(&source) { return Ok(faces.clone()); }
        let faces = Arc::new(plastic_media::tracking::load_faces(dir, &source)?);
        self.faces.insert(source, faces.clone());
        Ok(faces)
    }

    /// Resolves the layer's pin, tracked mask and face boxes. `at` is the source time of the frame
    /// a video layer shows.
    pub fn layer(&mut self, dir: &Path, layer: &Layer<'_>, at: Option<Time>, stabilized: &mut Stabilized<'_>) -> Result<Tracked> {
        let Layer { project, item, look, .. } = *layer;
        let t = item.start + layer.local;
        let fx = &look.fx;
        let mut out = Tracked::default();
        let window = fx.secondary.as_ref().and_then(|s| s.window.as_ref());
        let mask_seeds = [fx.mask.as_ref().and_then(|m| m.track), window.and_then(|m| m.track)];
        if fx.pin.is_none() && fx.face_blur.is_none() && mask_seeds == [None, None] {
            return Ok(out);
        }
        // A pin whose clip is gone keeps the authored position; `plastic_core::pin::broken` reports it.
        if let Some(pin) = &fx.pin
            && let Ok(follow) = plastic_core::pin::follow(project, &pin.clip, t)
        {
            let point = self.point(dir, project, follow.media, &pin.point)?.at(follow.source);
            let uv = match &follow.item.content {
                Content::Video { look: Look { stabilize: Some(settings), .. }, .. } => {
                    let sample = stabilized(follow.media, *settings, follow.source)?;
                    let [x, y] = sample.uv.map(|row| row.map(f64::from));
                    Some([x, y, [f64::from(sample.perspective[0]), f64::from(sample.perspective[1]), 1.0]])
                }
                _ => None,
            };
            let [x, y] = plastic_core::pin::place(project, follow.item, follow.local, uv, point)
                .with_context(|| format!("pin on {} cannot place its point on clip {}", item.id, pin.clip))?;
            out.position = Some([(x + pin.offset[0]) as f32, (y + pin.offset[1]) as f32]);
        }
        let media = match &item.content { Content::Video { media, .. } => Some(media.as_str()), _ => None };
        if let (Some(media), Some(at)) = (media, at) {
            for (is_window, seed) in [false, true].into_iter().zip(mask_seeds) {
                let Some(seed) = seed else { continue };
                let track = self.point(dir, project, media, &seed)?;
                let ([x0, y0], [x1, y1]) = (track.at(seed.at), track.at(at));
                let moved = out.look.get_or_insert_with(|| look.clone());
                let mask = if is_window {
                    moved.fx.secondary.as_mut().and_then(|s| s.window.as_mut())
                } else {
                    moved.fx.mask.as_mut()
                };
                if let Some(mask) = mask {
                    shift(&mut mask.shape, [x1 - x0, y1 - y0]);
                }
            }
        }
        if let (Some(blur), Some(media), Some(at)) = (&fx.face_blur, media, at) {
            out.faces = Some(super::faces::boxes(self.faces(dir, project, media)?.at(at), blur));
        }
        Ok(out)
    }
}

fn shift(shape: &mut Shape, [dx, dy]: [f64; 2]) {
    match shape {
        Shape::Rect { x, y, .. } | Shape::Ellipse { x, y, .. } => { *x += dx; *y += dy; }
        Shape::Polygon { points } => points.iter_mut().for_each(|p| { p[0] += dx; p[1] += dy; }),
    }
}

/// Adds the tracked state and the stabilization lanes to a layer's packed effects. Returns `fx`
/// unchanged when there is nothing to add.
pub fn finish(fx: Option<Prepared>, tracked: &Tracked, stabilize: Option<&Sample>) -> Option<Prepared> {
    let perspective = stabilize.map_or([0.0; 2], |s| s.perspective);
    let rolling = stabilize.and_then(|s| s.rolling);
    if perspective == [0.0; 2] && rolling.is_none() && tracked.position.is_none() && tracked.faces.is_none() {
        return fx;
    }
    let mut out = fx.unwrap_or_default();
    out.perspective = perspective;
    if let Some((amount, next)) = rolling {
        for (slot, row) in out.uniform[ROLLING].iter_mut().zip(next) {
            *slot = [row[0], row[1], row[2], 0.0];
        }
        out.uniform[ROLLING.start][3] = amount;
    }
    if let Some(position) = tracked.position {
        out.position = Some(position);
    }
    if let Some(boxes) = &tracked.faces {
        super::faces::apply(&mut out, boxes);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Frames;
    use plastic_core::fx::Pin;
    use plastic_core::model::{Canvas, Item, Media, MediaKind, Track, TrackKind};
    use plastic_core::stabilize::{StabilizeMode, StabilizeModel};
    use plastic_media::cancel::Cancel;
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::process::{Command, Stdio};

    const W: usize = 640;
    const H: usize = 360;

    struct Dir(PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn scratch(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("plastic-{name}-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn encode(path: &Path, frames: impl Iterator<Item = Vec<u8>>) {
        let mut ffmpeg = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pixel_format", "gray",
            "-video_size", &format!("{W}x{H}"), "-framerate", "30", "-i", "-", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "4"])
            .arg(path).stdin(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut input = ffmpeg.stdin.take().unwrap();
        for frame in frames { input.write_all(&frame).unwrap(); }
        drop(input);
        assert!(ffmpeg.wait().unwrap().success());
    }

    fn gray(f: impl Fn(f64, f64) -> f64) -> Vec<u8> {
        (0..W * H).map(|i| f((i % W) as f64 + 0.5, (i / W) as f64 + 0.5).round().clamp(0., 255.) as u8).collect()
    }

    fn item(id: &str, frames: i64, content: Content) -> Item {
        Item { id: id.into(), name: id.into(), start: Time::ZERO, end: Time::of_frame(frames as u64, 30), content,
            hidden: false, z_index: 0.0, unsupported: BTreeMap::new() }
    }

    fn video(id: &str, frames: i64, look: Look) -> Item {
        item(id, frames, Content::Video { media: "cam".into(), src_in: Time::ZERO, audio: None, audio_source: None, look, speed: Default::default() })
    }

    fn project(clip: &Path, frames: i64, items: Vec<Item>) -> Project {
        let mut media = BTreeMap::new();
        media.insert("cam".into(), Media { name: "cam".into(), path: clip.to_path_buf(),
            kind: MediaKind::Video { width: W as u32, height: H as u32, duration: Time::of_frame(frames as u64, 30), has_audio: false } });
        let tracks = items.into_iter().enumerate().map(|(n, item)| Track {
            id: format!("t{n}"), name: format!("t{n}"), kind: TrackKind::Video, visible: true, muted: false,
            locked: false, solo: false, unsupported: BTreeMap::new(), items: vec![item] }).collect();
        Project { id: "p".into(), name: "p".into(), canvas: Canvas { width: W as u32, height: H as u32, fps: 30, sample_rate: 48000 },
            media, tracks, markers: Vec::new(), provenance: None }
    }

    /// Smooth value noise with features about `scale` pixels wide, in 0..1.
    fn noise(x: f64, y: f64, scale: f64) -> f64 {
        let (gx, gy) = (x / scale, y / scale);
        let (ix, iy) = (gx.floor(), gy.floor());
        let (fx, fy) = (gx - ix, gy - iy);
        let hash = |i: f64, j: f64| {
            let n = (i as i64).wrapping_mul(73_856_093) ^ (j as i64).wrapping_mul(19_349_663) ^ (scale as i64).wrapping_mul(83_492_791);
            let n = (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            (n >> 40) as f64 / (1u64 << 24) as f64
        };
        let (sx, sy) = (fx * fx * (3. - 2. * fx), fy * fy * (3. - 2. * fy));
        let top = hash(ix, iy) + (hash(ix + 1., iy) - hash(ix, iy)) * sx;
        let bottom = hash(ix, iy + 1.) + (hash(ix + 1., iy + 1.) - hash(ix, iy + 1.)) * sx;
        top + (bottom - top) * sy
    }

    /// Centroid of the pixels `keep` selects, in canvas pixels.
    fn centroid(rgba: &[u8], keep: impl Fn(&[u8]) -> bool) -> [f64; 2] {
        let (mut x, mut y, mut n) = (0., 0., 0.);
        for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
            if keep(px) { x += (i % W) as f64 + 0.5; y += (i / W) as f64 + 0.5; n += 1.; }
        }
        assert!(n > 0., "no matching pixels");
        [x / n, y / n]
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_pinned_image_follows_a_tracked_dot() {
        let dir = scratch("pin");
        let clip = dir.0.join("dot.mp4");
        encode(&clip, (0..60).map(|k| gray(|x, y| 40. + 195. * (8.5 - (x - 100. - 5. * f64::from(k)).hypot(y - 180.)).clamp(0., 1.))));
        let seed = PointRef { at: Time::ZERO, x: 100. / W as f64, y: 0.5, size: 0.06 };
        let track = plastic_media::tracking::track_point(&dir.0, &clip, seed, false, &Cancel::new(), |_, _| {}).unwrap();
        let badge = dir.0.join("badge.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&badge).unwrap(), 8, 8);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 255].repeat(64)).unwrap();
        let mut look = Look::default();
        look.transform.scale = 12. / H as f32;
        look.transform.x = 300.;
        look.fx.pin = Some(Pin { clip: "cam".into(), point: seed, offset: [0., 0.] });
        let mut p = project(&clip, 60, vec![item("badge", 60, Content::Image { media: "badge".into(), look }), video("cam", 60, Look::default())]);
        p.media.insert("badge".into(), Media { name: "badge".into(), path: badge, kind: MediaKind::Image { width: 8, height: 8 } });
        let mut frames = Frames::new(Arc::new(p), &dir.0, W as u32, H as u32).unwrap();
        for k in [0u32, 30, 59] {
            let expected = [100. + 5. * f64::from(k), 180.];
            let tracked = track.at(Time::of_frame(u64::from(k), 30)).map(|v| v * W as f64);
            assert!((tracked[0] - expected[0]).abs() < 1. && (tracked[1] / W as f64 * H as f64 - expected[1]).abs() < 1., "track {k}: {tracked:?}");
            let [x, y] = centroid(frames.render(u64::from(k)).unwrap(), |px| px[0] > 150 && px[1] < 100 && px[2] < 100);
            assert!((x - expected[0]).abs() < 2. && (y - expected[1]).abs() < 2., "frame {k}: badge at {x:.2},{y:.2}, dot at {expected:?}");
        }
    }

    #[test]
    fn a_pin_whose_clip_was_deleted_draws_at_its_authored_position() {
        let dir = scratch("pin-deleted");
        let badge = dir.0.join("badge.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&badge).unwrap(), 8, 8);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 255].repeat(64)).unwrap();
        let mut look = Look::default();
        look.transform.scale = 12. / H as f32;
        look.transform.x = 300.;
        look.fx.pin = Some(Pin { clip: "cam".into(), point: PointRef { at: Time::ZERO, x: 0.5, y: 0.5, size: 0.06 }, offset: [0., 0.] });
        let mut p = project(&dir.0.join("cam.mp4"), 60, vec![item("badge", 60, Content::Image { media: "badge".into(), look }), video("cam", 60, Look::default())]);
        p.media.insert("badge".into(), Media { name: "badge".into(), path: badge, kind: MediaKind::Image { width: 8, height: 8 } });
        plastic_core::ops::apply(&mut p, &plastic_core::ops::Op::Delete { item: "cam".into() }).unwrap();
        assert_eq!(p.problems(), Vec::<String>::new());
        assert_eq!(plastic_core::pin::broken(&p), [("badge".to_string(), "item badge: pin targets missing clip cam".to_string())]);
        let mut frames = Frames::new(Arc::new(p), &dir.0, W as u32, H as u32).unwrap();
        // 300 design px right of centre on a 360 px canvas is 100 canvas px.
        let [x, y] = centroid(frames.render(30).unwrap(), |px| px[0] > 150 && px[1] < 100 && px[2] < 100);
        assert!((x - 420.).abs() < 1. && (y - 180.).abs() < 1., "badge at {x:.2},{y:.2}");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_tracked_mask_follows_the_dot() {
        let dir = scratch("mask-track");
        let clip = dir.0.join("dot.mp4");
        encode(&clip, (0..60).map(|k| gray(|x, y| 40. + 195. * (8.5 - (x - 100. - 5. * f64::from(k)).hypot(y - 180.)).clamp(0., 1.))));
        let seed = PointRef { at: Time::ZERO, x: 100. / W as f64, y: 0.5, size: 0.06 };
        plastic_media::tracking::track_point(&dir.0, &clip, seed, false, &Cancel::new(), |_, _| {}).unwrap();
        let mut look = Look::default();
        look.fx.mask = Some(plastic_core::fx::Mask {
            shape: Shape::Ellipse { x: seed.x, y: seed.y, w: 0.06, h: 0.1 }, feather: 0., expand: 0., invert: false, track: Some(seed), path: Vec::new()
        });
        let mut frames = Frames::new(Arc::new(project(&clip, 60, vec![video("cam", 60, look)])), &dir.0, W as u32, H as u32).unwrap();
        let mut centre = |k: u64| centroid(frames.render(k).unwrap(), |px| px[0] > 20);
        let start = centre(0);
        for k in [30u32, 59] {
            let [x, y] = centre(u64::from(k));
            let moved = [x - start[0], y - start[1]];
            assert!((moved[0] - 5. * f64::from(k)).abs() < 2. && moved[1].abs() < 2., "frame {k}: mask moved {moved:?}");
        }
        let visible = frames.render(30).unwrap().as_chunks::<4>().0.iter().filter(|px| px[0] > 20).count();
        assert!(visible < W * H / 20, "the mask must hide most of the frame: {visible} visible pixels");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn review_a_tracked_secondary_window_moves_the_grade() {
        let dir = scratch("secondary-track");
        let clip = dir.0.join("dot.mp4");
        encode(&clip, (0..45).map(|k| gray(|x, y| 40. + 195. * (8.5 - (x - 100. - 5. * f64::from(k)).hypot(y - 180.)).clamp(0., 1.))));
        let seed = PointRef { at: Time::ZERO, x: 100. / W as f64, y: 0.5, size: 0.06 };
        plastic_media::tracking::track_point(&dir.0, &clip, seed, false, &Cancel::new(), |_, _| {}).unwrap();
        let mut look = Look::default();
        look.fx.secondary = Some(Box::new(plastic_core::fx::Secondary {
            qualifier: None,
            window: Some(plastic_core::fx::Mask {
                shape: Shape::Ellipse { x: seed.x, y: seed.y, w: 0.06, h: 0.1 }, feather: 0., expand: 0., invert: false, track: Some(seed), path: Vec::new()
            }),
            grade: plastic_core::model::ColorWork {
                sliders: Some(plastic_core::color::Sliders { exposure: -3.0, ..Default::default() }),
                ..Default::default()
            },
        }));
        let mut frames = Frames::new(Arc::new(project(&clip, 45, vec![video("cam", 45, look)])), &dir.0, W as u32, H as u32).unwrap();
        let sample = |rgba: &[u8], x: usize| rgba[(180 * W + x) * 4];
        let first = frames.render(0).unwrap();
        assert!(sample(first, 100) < 40, "the seed dot should be graded");
        let later = frames.render(30).unwrap();
        assert!(sample(later, 250) < 40, "the moved dot should be graded, got {}", sample(later, 250));
        assert!(sample(later, 100) > 20, "the old window position should no longer be graded");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn rolling_shutter_straightens_a_skewed_vertical_line() {
        const PAN: f64 = 15.;
        const READOUT: f64 = 0.8;
        let dir = scratch("rolling");
        let clip = dir.0.join("pan.mp4");
        // Row y is read at k + READOUT * (y/H - 0.5) frames while the camera pans PAN px a frame.
        encode(&clip, (0..30).map(|k| gray(|x, y| {
            let world = x + PAN * (f64::from(k) + READOUT * (y / H as f64 - 0.5));
            let line = (1.5 - (world - 545.).abs()).clamp(0., 1.);
            let texture = 40. + 70. * noise(world, y, 5.) + 50. * noise(world, y, 13.) + 30. * noise(world, y, 31.);
            texture * (1. - line) + 255. * line
        })));
        // The similarity tracker loses a pan this fast; the perspective one follows it.
        plastic_media::stabilize::analyze_model(&dir.0, &clip, StabilizeModel::Perspective, false, &Cancel::new(), |_, _| {}).unwrap();
        let skew = |rolling_shutter: Option<f64>| {
            let settings = Stabilize { mode: StabilizeMode::Smooth, strength: 0., model: StabilizeModel::Perspective, rolling_shutter, ..Default::default() };
            let look = Look { stabilize: Some(settings), ..Default::default() };
            let mut frames = Frames::new(Arc::new(project(&clip, 30, vec![video("cam", 30, look)])), &dir.0, W as u32, H as u32).unwrap();
            let rgba = frames.render(15).unwrap().to_vec();
            let row_x = |row: usize| {
                let (mut sum, mut n) = (0., 0.);
                for x in 0..W {
                    let v = f64::from(rgba[(row * W + x) * 4]);
                    if v > 200. { sum += (x as f64 + 0.5) * (v - 200.); n += v - 200.; }
                }
                sum / n
            };
            (row_x(357) - row_x(2), rgba)
        };
        let (before, plain) = skew(None);
        let (after, _) = skew(Some(READOUT));
        assert!((before.abs() - 11.8).abs() < 1., "uncorrected skew {before:.2}px");
        assert!(after.abs() < 1., "corrected skew {after:.2}px (was {before:.2}px)");
        assert_eq!(skew(Some(0.)).1, plain, "a zero readout must not change the picture");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn rolling_shutter_zoom_keeps_the_mixed_top_and_bottom_rows_inside_the_source() {
        const PAN: f64 = 15.;
        let dir = scratch("rolling-cover");
        let clip = dir.0.join("pan.mp4");
        encode(&clip, (0..30).map(|k| gray(|x, y| {
            let world = x + PAN * (f64::from(k) + (y / H as f64 - 0.5));
            // The sine keeps neighbouring pixels apart, so only clamping makes a run of equal pixels.
            40. + 60. * noise(world, y, 5.) + 40. * noise(world, y, 13.) + 30. * noise(world, y, 31.) + 20. * (0.9 * world).sin() + 20.
        })));
        plastic_media::stabilize::analyze_model(&dir.0, &clip, StabilizeModel::Perspective, false, &Cancel::new(), |_, _| {}).unwrap();
        let settings = Stabilize { mode: StabilizeMode::Smooth, strength: 0., model: StabilizeModel::Perspective, rolling_shutter: Some(1.), ..Default::default() };
        let look = Look { stabilize: Some(settings), ..Default::default() };
        let mut frames = Frames::new(Arc::new(project(&clip, 30, vec![video("cam", 30, look)])), &dir.0, W as u32, H as u32).unwrap();
        // A sample past the source edge repeats the edge texel (ClampToEdge): a run of equal pixels at a row's end.
        let mut clamped = Vec::new();
        for k in [5u64, 15, 25] {
            let rgba = frames.render(k).unwrap().to_vec();
            for y in 0..H {
                let px = |x: usize| rgba[(y * W + x) * 4];
                let run = |xs: &mut dyn Iterator<Item = usize>| { let first = xs.next().unwrap(); 1 + xs.take_while(|&x| px(x) == px(first)).count() };
                if run(&mut (0..W)) >= 5 || run(&mut (0..W).rev()) >= 5 { clamped.push((k, y)); }
            }
        }
        assert!(clamped.is_empty(), "{} rows sample past the source edge, first {:?}", clamped.len(), clamped.first());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn perspective_stabilization_holds_the_corners_on_screen() {
        type M = [[f64; 3]; 3];
        let warp = |k: usize| -> M {
            let t = k as f64;
            [[1. + 0.02 * (t * 0.21).sin(), 0.015 * (t * 0.17).sin(), 7. * (t * 0.23).sin()],
             [-0.012 * (t * 0.19).sin(), 1. + 0.016 * (t * 0.25).sin(), 5. * (t * 0.29).sin()],
             [9e-5 * (t * 0.27).sin(), 8e-5 * (t * 0.31).sin(), 1.]]
        };
        let invert = |m: M| -> M {
            let [[a, b, c], [d, e, f], [g, h, i]] = m;
            let (ca, cb, cc) = (e * i - f * h, f * g - d * i, d * h - e * g);
            let det = a * ca + b * cb + c * cc;
            [[ca / det, (c * h - b * i) / det, (b * f - c * e) / det], [cb / det, (a * i - c * g) / det, (c * d - a * f) / det],
             [cc / det, (b * g - a * h) / det, (a * e - b * d) / det]]
        };
        let dir = scratch("perspective");
        let clip = dir.0.join("warp.mp4");
        encode(&clip, (0..45).map(|k| {
            let m = invert(warp(k));
            gray(|x, y| {
                let (u, v) = (x - W as f64 / 2., y - H as f64 / 2.);
                let d = m[2][0] * u + m[2][1] * v + m[2][2];
                let (x, y) = ((m[0][0] * u + m[0][1] * v + m[0][2]) / d, (m[1][0] * u + m[1][1] * v + m[1][2]) / d);
                128. + 26. * (0.31 * x + 0.11 * y).sin() + 24. * (0.19 * x - 0.29 * y + 1.3).sin()
                    + 20. * (0.071 * x + 0.23 * y + 0.4).sin() * (0.13 * x - 0.053 * y).cos() + 12. * (0.57 * x - 0.09 * y).sin()
            })
        }));
        let worst_shift = |model: StabilizeModel| {
            plastic_media::stabilize::analyze_model(&dir.0, &clip, model, false, &Cancel::new(), |_, _| {}).unwrap();
            let look = Look { stabilize: Some(Stabilize { model, max_zoom: 2., ..Default::default() }), ..Default::default() };
            let mut frames = Frames::new(Arc::new(project(&clip, 45, vec![video("cam", 45, look)])), &dir.0, W as u32, H as u32).unwrap();
            let reference = frames.render(0).unwrap().to_vec();
            let mut worst = 0usize;
            for k in [15, 30, 44] {
                let frame = frames.render(k).unwrap().to_vec();
                for (cx, cy) in [(40, 40), (W - 88, 40), (40, H - 88), (W - 88, H - 88)] {
                    let sad = |dx: i64, dy: i64| -> u64 {
                        (0..48).flat_map(|y| (0..48).map(move |x| (x, y))).map(|(x, y)| {
                            let a = reference[((cy + y) * W + cx + x) * 4];
                            let b = frame[(((cy + y) as i64 + dy) as usize * W + ((cx + x) as i64 + dx) as usize) * 4];
                            u64::from(a.abs_diff(b))
                        }).sum()
                    };
                    let best = (-24..=24).flat_map(|dy| (-24..=24).map(move |dx| (dx, dy))).min_by_key(|&(dx, dy)| sad(dx, dy)).unwrap();
                    worst = worst.max(best.0.unsigned_abs().max(best.1.unsigned_abs()) as usize);
                }
            }
            worst
        };
        assert!(worst_shift(StabilizeModel::Perspective) <= 1);
        assert!(worst_shift(StabilizeModel::Similarity) >= 3);
    }
}

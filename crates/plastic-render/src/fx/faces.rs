//! Face blur and pixelate on the sample (design step 1). Owns `FX.v[38..42]`: up to four face boxes
//! `[x0, y0, x1, y1]` in source UV. Parameters sit in `FX.v[47]`: amount in design pixels, style
//! (0 blur, 1 pixelate) and the box count. The boxes come from the face cache through
//! `pin::Tracking::layer`, so `pack` adds nothing.
use super::{Layer, Prepared};
use plastic_core::fx::{FaceBlur, FaceBlurStyle};

pub const SLOTS: std::ops::Range<usize> = 38..42;
pub const PARAMS: usize = 47;

pub const WGSL: &str = "
fn fx_faces(c: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
    let params = FX.v[47];
    let count = i32(params.z);
    if (count == 0) {
        return c;
    }
    let s = stabilized_uv(fx_lens(uv));
    var inside = false;
    for (var i = 0; i < count; i++) {
        let r = FX.v[38 + i];
        inside = inside || (s.x >= r.x && s.x <= r.z && s.y >= r.y && s.y <= r.w);
    }
    if (!inside) {
        return c;
    }
    let px = max(params.x * L.canvas.y / 1080.0, 1.0);
    if (params.y > 0.5) {
        let cell = vec2<f32>(px) / abs(L.size);
        return source_lod((floor(uv / cell) + vec2<f32>(0.5)) * cell, 0.0);
    }
    // 5x5 Gaussian taps half the amount apart, read from the mip level that matches their spacing.
    let step = vec2<f32>(px * 0.5) / L.size;
    let sigma = vec2<f32>(px * 0.5) * vec2<f32>(textureDimensions(tex_a)) / max(abs(L.size), vec2<f32>(1.0));
    let lod = log2(max(1.0, max(sigma.x, sigma.y)));
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 5; i++) {
        for (var j = 0; j < 5; j++) {
            sum += source_lod(uv + vec2<f32>(f32(i - 2), f32(j - 2)) * step, lod) * BLUR_W[i] * BLUR_W[j];
        }
    }
    return sum;
}
";

pub fn pack(_layer: &Layer<'_>, _out: &mut Prepared) {}

/// Face boxes of one frame, grown by `expand` about their centres, with the blur parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boxes {
    rects: [[f32; 4]; 4],
    count: usize,
    amount: f32,
    pixelate: bool,
}

pub fn boxes(faces: &[[f64; 4]], blur: &FaceBlur) -> Boxes {
    let mut rects = [[0.0; 4]; 4];
    let count = faces.len().min(4);
    for (rect, [x0, y0, x1, y1]) in rects.iter_mut().zip(faces) {
        let (cx, cy, hw, hh) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0 * blur.expand, (y1 - y0) / 2.0 * blur.expand);
        *rect = [(cx - hw) as f32, (cy - hh) as f32, (cx + hw) as f32, (cy + hh) as f32];
    }
    Boxes { rects, count, amount: blur.amount as f32, pixelate: blur.style == FaceBlurStyle::Pixelate }
}

pub fn apply(out: &mut Prepared, boxes: &Boxes) {
    out.uniform[SLOTS].copy_from_slice(&boxes.rects);
    out.uniform[PARAMS] = [boxes.amount, if boxes.pixelate { 1.0 } else { 0.0 }, boxes.count as f32, 0.0];
    out.mips |= !boxes.pixelate;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{Compositor, DrawLayer, LayerFx, Pixels};
    use plastic_core::model::Look;

    const S: usize = 216;

    fn render(style: FaceBlurStyle, faces: Option<&[[f64; 4]]>) -> Vec<u8> {
        let checker: Vec<u8> = (0..S * S).flat_map(|i| {
            let v = if ((i % S) / 4 + (i / S) / 4).is_multiple_of(2) { 0 } else { 255 };
            [v, v, v, 255]
        }).collect();
        let mut prepared = Prepared::default();
        if let Some(faces) = faces {
            apply(&mut prepared, &boxes(faces, &FaceBlur { amount: 60., expand: 1., style }));
        }
        let look = Look::default();
        let mut gpu = Compositor::new(S as u32, S as u32).unwrap();
        let layer = DrawLayer {
            key: "faces", version: 0, pixels: Pixels::Rgba { width: S as u32, height: S as u32, data: &checker },
            look: &look, fit: true, nudge_y: 0.0, alpha: 1.0,
            fx: LayerFx { pro: faces.map(|_| &prepared), ..Default::default() },
        };
        gpu.render(&[layer]).unwrap().to_vec()
    }

    fn variance(rgba: &[u8], range: std::ops::Range<usize>) -> f64 {
        let values: Vec<f64> = range.clone().flat_map(|y| range.clone().map(move |x| (x, y))).map(|(x, y)| f64::from(rgba[(y * S + x) * 4])).collect();
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64
    }

    #[test]
    fn face_boxes_blur_inside_and_leave_outside_untouched() {
        let plain = render(FaceBlurStyle::Blur, None);
        let face = [[0.25, 0.25, 0.75, 0.75]];
        let blurred = render(FaceBlurStyle::Blur, Some(&face));
        let (before, after) = (variance(&plain, 70..146), variance(&blurred, 70..146));
        assert!(before > 15_000., "{before}");
        assert!(after <= before * 0.2, "variance inside the face {before:.0} -> {after:.0}");
        for (i, (a, b)) in plain.as_chunks::<4>().0.iter().zip(blurred.as_chunks::<4>().0).enumerate() {
            let (x, y) = ((i % S) as f64 + 0.5, (i / S) as f64 + 0.5);
            let outside = [x, y].iter().any(|v| *v < 0.25 * S as f64 || *v > 0.75 * S as f64);
            if outside { assert_eq!(a, b, "pixel {x},{y} outside the face changed"); }
        }
        let pixelated = render(FaceBlurStyle::Pixelate, Some(&face));
        let cell: Vec<_> = (72..84).flat_map(|y| (72..84).map(move |x| (x, y))).map(|(x, y)| pixelated[(y * S + x) * 4]).collect();
        assert!(cell.iter().all(|v| *v == cell[0]), "a pixelate cell is one colour: {cell:?}");
        assert_eq!(render(FaceBlurStyle::Blur, Some(&[])), plain, "no faces on the frame leaves it unchanged");
    }
}

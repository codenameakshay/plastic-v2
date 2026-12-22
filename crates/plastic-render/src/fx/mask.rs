//! Shape mask (design step 8). `local` is the position inside the visible box from its centre, in canvas pixels.
//! Owns `FX.v[4..8]`: v4 = header, v5..v8 = shape. `fx_shape` also draws the secondary's window.
//!
//! Header: (kind + 8 if inverted, feather px, expand px, rect roundness or polygon point count);
//! kind 1 rect, 2 ellipse, 3 polygon. Rect and ellipse data: (centre x, centre y, half w, half h) in
//! source UV. Polygon points pack one per f32 lane: x in the low 16 bits, y in the high 16 bits
//! kept inside 128..=32639 so the lane is always a normal float.
use super::{Layer, Prepared};
use plastic_core::fx::{Mask, Shape};
use plastic_core::model::KeyProp;

pub const SLOTS: std::ops::Range<usize> = 4..8;

pub const WGSL: &str = "
fn fx_point(at: i32, i: i32) -> vec2<f32> {
    let e = bitcast<u32>(FX.v[at + i / 4][i % 4]);
    return vec2<f32>(f32(e & 0xffffu) / 65535.0, f32((e >> 16u) - 128u) / 32511.0) * 2.0 - vec2<f32>(0.5);
}

fn fx_polygon(p: vec2<f32>, at: i32, n: i32, size: vec2<f32>) -> f32 {
    var vj = fx_point(at, n - 1) * size;
    var d = 1e20;
    var s = 1.0;
    for (var i = 0; i < n; i++) {
        let vi = fx_point(at, i) * size;
        let e = vj - vi;
        let w = p - vi;
        let b = w - e * clamp(dot(w, e) / max(dot(e, e), 1e-9), 0.0, 1.0);
        d = min(d, dot(b, b));
        let c = vec3<bool>((p.y >= vi.y), (p.y < vj.y), (e.x * w.y > e.y * w.x));
        if (all(c) || !any(c)) {
            s = -s;
        }
        vj = vi;
    }
    return s * sqrt(d);
}

fn fx_shape(uv: vec2<f32>, at: i32) -> f32 {
    let h = FX.v[at];
    if (h.x == 0.0) {
        return 1.0;
    }
    let kind = h.x % 8.0;
    let size = abs(L.size);
    let p = uv * size;
    var d: f32;
    if (kind == 3.0) {
        d = fx_polygon(p, at + 1, i32(h.w), size);
    } else {
        let s = FX.v[at + 1];
        let c = s.xy * size;
        let r = max(s.zw * size, vec2<f32>(1e-3));
        if (kind == 2.0) {
            let k0 = length((p - c) / r);
            let k1 = length((p - c) / (r * r));
            d = select(-min(r.x, r.y), k0 * (k0 - 1.0) / k1, k1 > 1e-6);
        } else {
            let rr = clamp(h.w, 0.0, 1.0) * min(r.x, r.y);
            let q = abs(p - c) - r + vec2<f32>(rr);
            d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rr;
        }
    }
    let f = max(h.y, 1.0);
    var a = 1.0 - smoothstep(-0.5 * f, 0.5 * f, d - h.z);
    if (h.x >= 8.0) {
        a = 1.0 - a;
    }
    return a;
}

fn fx_mask(uv: vec2<f32>, local: vec2<f32>) -> f32 {
    return fx_shape(uv, 4);
}
";

pub fn pack(layer: &Layer<'_>, out: &mut Prepared) {
    let Some(mask) = &layer.look.fx.mask else { return };
    let key = |p| f64::from(plastic_core::fx::keyed(layer.look, p, layer.local));
    let design = layer.canvas.1 as f32 / 1080.0;
    let mut sized = moved(mask, layer.local);
    sized.expand = key(KeyProp::MaskExpand);
    if let Shape::Rect { w, h, .. } | Shape::Ellipse { w, h, .. } = &mut sized.shape {
        (*w, *h) = (key(KeyProp::MaskW).max(1e-4), key(KeyProp::MaskH).max(1e-4));
    }
    pack_shape(&sized, [key(KeyProp::MaskX), key(KeyProp::MaskY)], key(KeyProp::MaskFeather), design, &mut out.uniform[SLOTS]);
}

/// `mask` with the outline its `path` has at item time `local`.
pub(crate) fn moved(mask: &Mask, local: plastic_core::time::Time) -> Mask {
    let mut out = mask.clone();
    if let (Shape::Polygon { points }, Some(now)) = (&mut out.shape, mask.points_at(local)) {
        *points = now;
    }
    out
}

/// Writes `mask` as a header at `out[0]` and its shape after it, moved by `offset` (source UV).
/// Polygons with more points than `out` holds are simplified to fit.
pub(crate) fn pack_shape(mask: &Mask, offset: [f64; 2], feather: f64, design: f32, out: &mut [[f32; 4]]) {
    let header = |kind: f32, extra: f32| [kind + if mask.invert { 8.0 } else { 0.0 }, feather as f32 * design, mask.expand as f32 * design, extra];
    let at = |x: f64, y: f64| [(x + offset[0]) as f32, (y + offset[1]) as f32];
    match &mask.shape {
        Shape::Rect { x, y, w, h, roundness } => {
            out[0] = header(1.0, *roundness as f32);
            let [cx, cy] = at(*x, *y);
            out[1] = [cx, cy, *w as f32 / 2.0, *h as f32 / 2.0];
        }
        Shape::Ellipse { x, y, w, h } => {
            out[0] = header(2.0, 0.0);
            let [cx, cy] = at(*x, *y);
            out[1] = [cx, cy, *w as f32 / 2.0, *h as f32 / 2.0];
        }
        Shape::Polygon { points } => {
            let points = simplify(points, (out.len() - 1) * 4);
            out[0] = header(3.0, points.len() as f32);
            let unit = |v: f64| ((v + 0.5) / 2.0).clamp(0.0, 1.0);
            for (i, p) in points.iter().enumerate() {
                let x = (unit(p[0] + offset[0]) * 65535.0).round() as u32;
                let y = 128 + (unit(p[1] + offset[1]) * 32511.0).round() as u32;
                out[1 + i / 4][i % 4] = f32::from_bits(x | y << 16);
            }
        }
    }
}

// ponytail: the uniform holds 12 mask points (16 for a secondary window); bigger polygons drop
// their least significant corners. Move points to a storage buffer when exact large polygons matter.
fn simplify(points: &[[f64; 2]], cap: usize) -> Vec<[f64; 2]> {
    let mut p = points.to_vec();
    while p.len() > cap {
        let n = p.len();
        let area = |i: usize| {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
        };
        let drop = (0..n).min_by(|&i, &j| area(i).total_cmp(&area(j))).unwrap_or(0);
        p.remove(drop);
    }
    p
}

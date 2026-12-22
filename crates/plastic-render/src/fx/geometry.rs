//! Vertex modes (design step 0): a padded quad for layer styles, a perspective corner pin, and a
//! canvas quad for motion blur. Owns `FX.v[22..30]`: v22 = (mode, pad px, motion samples, 0).
//! Pin: v23 = NDC of top-left and top-right, v24 = bottom-right and bottom-left, v25 = their clip w.
//! Tilt: v26 = (x, y radians, 0, camera distance in canvas heights; 0 = off).
//! Motion blur: v23 and v24 = the transform at shutter open and close relative to now
//! (dx px, dy px, rotation radians, scale ratio).
use super::{Layer, Prepared};
use plastic_core::fx::{CornerPin, keyed};
use plastic_core::model::KeyProp;
use plastic_core::motion::animate;
use plastic_core::time::Time;

pub const SLOTS: std::ops::Range<usize> = 22..30;

const PADDED: f32 = 1.0;
const PINNED: f32 = 2.0;
const MOTION: f32 = 3.0;

pub const WGSL: &str = "
fn fx_pad() -> f32 {
    return select(0.0, FX.v[22].y, FX.v[22].x == 1.0);
}

fn fx_clip(local: vec2<f32>) -> f32 {
    let mode = FX.v[22].x;
    if (mode != 1.0 && mode != 3.0) {
        return 1.0;
    }
    let half = abs(L.size) * (vec2<f32>(1.0) - L.crop.xy - L.crop.zw) * 0.5;
    let d = abs(local) - half;
    return clamp(0.5 - (length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0)), 0.0, 1.0);
}

fn fx_motion_samples() -> i32 {
    return select(0, i32(FX.v[22].z), FX.v[22].x == 3.0);
}

fn fx_place(p: vec2<f32>, k: vec4<f32>) -> vec2<f32> {
    var q = p * k.w;
    if (L.flip_x > 0.5) {
        q.x = -q.x;
    }
    let c = cos(L.rotation + k.z);
    let s = sin(L.rotation + k.z);
    return vec2<f32>(q.x * c - q.y * s, q.x * s + q.y * c) + L.center + k.xy;
}

fn fx_motion_at(v: VOut, tau: f32) -> VOut {
    let k = mix(FX.v[23], FX.v[24], tau);
    var p = v.pos.xy - L.center - k.xy;
    let c = cos(L.rotation + k.z);
    let s = sin(L.rotation + k.z);
    p = vec2<f32>(p.x * c + p.y * s, -p.x * s + p.y * c);
    if (L.flip_x > 0.5) {
        p.x = -p.x;
    }
    p = p / select(k.w, 1e-4, abs(k.w) < 1e-4);
    let mid = mix(L.crop.xy, vec2<f32>(1.0) - L.crop.zw, vec2<f32>(0.5));
    var out = v;
    out.uv = p / L.size + vec2<f32>(0.5);
    out.local = p - (mid - vec2<f32>(0.5)) * L.size;
    return out;
}

fn fx_vertex(pos: vec4<f32>, canvas_px: vec2<f32>, corner: vec2<f32>) -> vec4<f32> {
    let g = FX.v[22];
    if (g.x == 2.0) {
        var i = select(0, 1, corner.x > 0.5);
        if (corner.y > 0.5) {
            i = select(3, 2, corner.x > 0.5);
        }
        var xy = FX.v[24].zw;
        if (i == 0) {
            xy = FX.v[23].xy;
        } else if (i == 1) {
            xy = FX.v[23].zw;
        } else if (i == 2) {
            xy = FX.v[24].xy;
        }
        let w = FX.v[25][i];
        return vec4<f32>(xy * w, 0.0, w);
    }
    let tilt = FX.v[26];
    if (tilt.w > 0.0) {
        // Turn about the layer's centre (Y, then X), then divide by the distance to the camera.
        let d = canvas_px - L.center;
        let sy = sin(tilt.y);
        let z1 = d.x * sy;
        let y = d.y * cos(tilt.x) - z1 * sin(tilt.x);
        let z = d.y * sin(tilt.x) + z1 * cos(tilt.x);
        let w = 1.0 + z / (tilt.w * L.canvas.y);
        let at = L.center / L.canvas * 2.0 - vec2<f32>(1.0);
        let xy = vec2<f32>(d.x * cos(tilt.y), y) / L.canvas * 2.0;
        return vec4<f32>(at.x * w + xy.x, -(at.y * w + xy.y), 0.0, w);
    }
    if (g.x == 3.0) {
        var lo = vec2<f32>(1e9);
        var hi = vec2<f32>(-1e9);
        for (var t = 0; t < 2; t++) {
            let k = select(FX.v[23], FX.v[24], t == 1);
            for (var j = 0u; j < 4u; j++) {
                let uv = mix(L.crop.xy, vec2<f32>(1.0) - L.crop.zw, vec2<f32>(f32(j & 1u), f32(j >> 1u)));
                let q = fx_place((uv - vec2<f32>(0.5)) * L.size, k);
                lo = min(lo, q);
                hi = max(hi, q);
            }
        }
        let q = mix(lo - vec2<f32>(g.y + 2.0), hi + vec2<f32>(g.y + 2.0), corner);
        return vec4<f32>(q.x / L.canvas.x * 2.0 - 1.0, 1.0 - q.y / L.canvas.y * 2.0, 0.0, 1.0);
    }
    return pos;
}
";

pub fn pack(layer: &Layer<'_>, out: &mut Prepared) {
    let fx = &layer.look.fx;
    let design = layer.canvas.1 as f32 / 1080.0;
    let reach = super::style::reach(fx) as f32 * design;
    let pad = if reach > 0.0 { reach + 2.0 } else { 0.0 };
    if let Some(pin) = &fx.corner_pin {
        out.uniform[22] = [PINNED, 0.0, 0.0, 0.0];
        // Each corner can be keyframed (`cornerTlX` ...); `keyed` falls back to the authored value.
        let mut pin = *pin;
        for property in KeyProp::CORNERS {
            if let Some((i, j)) = property.corner() {
                pin.corners[i][j] = f64::from(keyed(layer.look, property, layer.local));
            }
        }
        let ndc = pin_ndc(&pin, layer.canvas, design);
        out.uniform[23] = [ndc[0][0], ndc[0][1], ndc[1][0], ndc[1][1]];
        out.uniform[24] = [ndc[2][0], ndc[2][1], ndc[3][0], ndc[3][1]];
        out.uniform[25] = quad_w(&pin.corners.map(|c| c.map(|v| v as f32)));
        return;
    }
    if let Some(tilt) = fx.tilt {
        let [x, y] = [KeyProp::TiltX, KeyProp::TiltY].map(|p| keyed(layer.look, p, layer.local).clamp(-89.0, 89.0).to_radians());
        out.uniform[26] = [x, y, 0.0, tilt.perspective as f32];
    }
    if let Some((open, close, samples)) = fx.motion_blur.and_then(|m| motion(layer, m.shutter, design)) {
        out.uniform[22] = [MOTION, pad, samples, 0.0];
        out.uniform[23] = open;
        out.uniform[24] = close;
        return;
    }
    if pad > 0.0 {
        out.uniform[22] = [PADDED, pad, 0.0, 0.0];
    }
}

fn pin_ndc(pin: &CornerPin, (cw, ch): (u32, u32), design: f32) -> [[f32; 2]; 4] {
    pin.corners.map(|[x, y]| [x as f32 * design * 2.0 / cw as f32, -(y as f32) * design * 2.0 / ch as f32])
}

/// Clip w of each corner of a convex quad (top-left, top-right, bottom-right, bottom-left), so the
/// rasterizer's perspective-correct interpolation maps the box's centre to the diagonals' crossing:
/// a corner whose diagonal crosses at fraction t from it gets w = 1 - t.
/// A quad whose diagonals do not cross draws affine (w = 1).
fn quad_w(p: &[[f32; 2]; 4]) -> [f32; 4] {
    let sub = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
    let cross = |a: [f32; 2], b: [f32; 2]| a[0] * b[1] - a[1] * b[0];
    let (d0, d1) = (sub(p[2], p[0]), sub(p[3], p[1]));
    let det = cross(d0, d1);
    if det.abs() < 1e-6 {
        return [1.0; 4];
    }
    let w = sub(p[1], p[0]);
    let (t, s) = (cross(w, d1) / det, cross(w, d0) / det);
    if !(t > 0.0 && t < 1.0 && s > 0.0 && s < 1.0) {
        return [1.0; 4];
    }
    [1.0 - t, 1.0 - s, t, s]
}

/// The transforms at shutter open and close relative to now, and the sample count; None when
/// the layer does not move during the shutter.
fn motion(layer: &Layer<'_>, shutter: f64, design: f32) -> Option<([f32; 4], [f32; 4], f32)> {
    let frame = Time::of_frame(1, layer.project.canvas.fps).0 as f64;
    let half = Time((frame * shutter / 2.0).round() as i64);
    let now = animate(layer.look, layer.local);
    let at = |t: Time| {
        let a = animate(layer.look, t);
        let scale = if now.scale != 0.0 { a.scale / now.scale } else { 1.0 };
        [(a.x - now.x) * design, (a.y - now.y) * design, (a.rotation - now.rotation).to_radians(), scale]
    };
    let (open, close) = (at(layer.local - half), at(layer.local + half));
    if open == [0.0, 0.0, 0.0, 1.0] && close == open {
        return None;
    }
    // ponytail: the turn and zoom travel uses half the canvas diagonal as the layer's reach.
    let reach = (layer.canvas.0 as f32).hypot(layer.canvas.1 as f32) / 2.0 * now.scale.abs();
    let travel = (open[0] - close[0]).hypot(open[1] - close[1]) + ((open[2] - close[2]).abs() + (open[3] - close[3]).abs()) * reach;
    Some((open, close, (travel * 2.0).ceil().clamp(2.0, 64.0)))
}

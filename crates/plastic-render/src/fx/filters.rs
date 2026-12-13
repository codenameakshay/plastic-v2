//! Lens correction on the sample UV, then denoise, sharpen and directional blur on the sample (design step 1).
//! Owns `FX.v[16..22]`: v16 = (lens on, k1, k2, 0); v17 = (denoise, sharpen amount, sharpen
//! radius, 0); v18 = (directional blur length, cos angle, sin angle, 0). Distances are design pixels.
use super::{Layer, Prepared};
use plastic_core::fx::keyed;
use plastic_core::model::KeyProp;

pub const SLOTS: std::ops::Range<usize> = 16..22;

// ponytail: each filter reads its neighbours from the unfiltered source, so denoise does not feed
// sharpen; render to an intermediate texture if chained filters must compound.
pub const WGSL: &str = "
fn fx_lens(uv: vec2<f32>) -> vec2<f32> {
    let k = FX.v[16];
    if (k.x == 0.0) {
        return uv;
    }
    let dims = vec2<f32>(textureDimensions(tex_a));
    let p = (uv - vec2<f32>(0.5)) * dims;
    let r2 = dot(p, p) / dot(dims * 0.5, dims * 0.5);
    return vec2<f32>(0.5) + p * (1.0 + k.y * r2 + k.z * r2 * r2) / dims;
}

fn fx_unit() -> vec2<f32> {
    return vec2<f32>(L.canvas.y / 1080.0) / max(abs(L.size), vec2<f32>(1e-3));
}

fn fx_filters(c0: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
    let f = FX.v[17];
    let dir = FX.v[18];
    if (f.x == 0.0 && f.y == 0.0 && dir.x == 0.0) {
        return c0;
    }
    let unit = fx_unit();
    var c = c0;
    if (f.x > 0.0) {
        let sr = 0.2 * f.x;
        var sum = vec4<f32>(0.0);
        var wsum = 0.0;
        for (var i = -2; i <= 2; i++) {
            for (var j = -2; j <= 2; j++) {
                let s = source(uv + vec2<f32>(f32(i), f32(j)) * unit);
                let d = s.rgb - c0.rgb;
                let w = exp(-f32(i * i + j * j) / 4.5 - dot(d, d) / (6.0 * sr * sr));
                sum += s * w;
                wsum += w;
            }
        }
        c = sum / wsum;
    }
    if (f.y != 0.0) {
        let step = unit * f.z;
        var blur = vec4<f32>(0.0);
        for (var i = -1; i <= 1; i++) {
            for (var j = -1; j <= 1; j++) {
                blur += source(uv + vec2<f32>(f32(i), f32(j)) * step) * (2.0 - abs(f32(i))) * (2.0 - abs(f32(j))) / 16.0;
            }
        }
        c = vec4<f32>(clamp(c.rgb + f.y * (c0.rgb - blur.rgb), vec3<f32>(select(0.0, -c.a * HEADROOM, HDR)), vec3<f32>(c.a * HEADROOM)), c.a);
    }
    if (dir.x > 0.0) {
        let m = clamp(ceil(dir.x), 1.0, 32.0);
        let step = dir.yz * (dir.x / m) * unit;
        var sum = c;
        for (var k = 1; k <= i32(m); k++) {
            sum += source(uv + step * f32(k)) + source(uv - step * f32(k));
        }
        c = sum / (2.0 * m + 1.0);
    }
    return c;
}
";

pub fn pack(layer: &Layer<'_>, out: &mut Prepared) {
    let fx = &layer.look.fx;
    if let Some(lens) = fx.lens_correction.filter(|l| l.k1 != 0.0 || l.k2 != 0.0) {
        out.uniform[16] = [1.0, lens.k1 as f32, lens.k2 as f32, 0.0];
    }
    let denoise = fx.denoise.map_or(0.0, |d| d.amount as f32);
    let sharpen = if fx.sharpen.is_some() { keyed(layer.look, KeyProp::Sharpen, layer.local) } else { 0.0 };
    if denoise > 0.0 || sharpen != 0.0 {
        out.uniform[17] = [denoise, sharpen, fx.sharpen.map_or(0.0, |s| s.radius as f32), 0.0];
    }
    if let Some(blur) = fx.directional_blur {
        let amount = keyed(layer.look, KeyProp::DirectionalBlur, layer.local);
        if amount > 0.0 {
            let angle = (blur.angle as f32).to_radians();
            out.uniform[18] = [amount, angle.cos(), angle.sin(), 0.0];
        }
    }
}

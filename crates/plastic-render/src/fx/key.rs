//! Chroma and luma keyer with spill (design step 4). `fx_key` returns the keyed colour and the key alpha.
//! Owns `FX.v[2..4]`. Chroma: v2 = (1, tolerance, softness, spill), v3 = key rgb.
//! Luma: v2 = (2, low, high, softness), v3 = (invert, 0, 0, 0).
use super::{Layer, Prepared};
use plastic_core::fx::Key;

pub const SLOTS: std::ops::Range<usize> = 2..4;

pub const WGSL: &str = "
fn fx_cbcr(c: vec3<f32>) -> vec2<f32> {
    let y = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec2<f32>((c.b - y) / 1.8556, (c.r - y) / 1.5748);
}

fn fx_key(rgb: vec3<f32>) -> vec4<f32> {
    let k = FX.v[2];
    if (k.x == 2.0) {
        let l = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let s = max(k.w, 1e-4);
        var a = clamp((l - k.y) / s + 1.0, 0.0, 1.0) * (1.0 - clamp((l - k.z) / s, 0.0, 1.0));
        if (FX.v[3].x > 0.5) {
            a = 1.0 - a;
        }
        return vec4<f32>(rgb, a);
    }
    if (k.x == 1.0) {
        let key = FX.v[3].rgb;
        let a = clamp((distance(fx_cbcr(rgb), fx_cbcr(key)) - k.y) / max(k.z, 1e-4), 0.0, 1.0);
        var c = rgb;
        if (key.g >= key.r && key.g >= key.b) {
            c.g = c.g - k.w * max(c.g - max(c.r, c.b), 0.0);
        } else if (key.b >= key.r) {
            c.b = c.b - k.w * max(c.b - max(c.r, c.g), 0.0);
        } else {
            c.r = c.r - k.w * max(c.r - max(c.g, c.b), 0.0);
        }
        return vec4<f32>(c, a);
    }
    return vec4<f32>(rgb, 1.0);
}
";

pub fn pack(layer: &Layer<'_>, out: &mut Prepared) {
    match &layer.look.fx.keyer {
        Some(Key::Chroma { color, tolerance, softness, spill }) => {
            let [r, g, b] = super::style::rgb(color);
            out.uniform[2] = [1.0, *tolerance as f32, *softness as f32, *spill as f32];
            out.uniform[3] = [r, g, b, 0.0];
        }
        Some(Key::Luma { low, high, softness, invert }) => {
            out.uniform[2] = [2.0, *low as f32, *high as f32, *softness as f32];
            out.uniform[3] = [if *invert { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0];
        }
        None => {}
    }
}

//! Drop shadow and glow under the layer, stroke around it (design step 9). `c` is premultiplied.
//! Owns `FX.v[30..38]`: v30 = (shadow on, opacity, dx px, dy px); v31 = (shadow rgb, blur px);
//! v32 = (stroke width px, rgb); v33 = (glow radius px, intensity, 0, 0); v34 = glow rgb.
//! Styles read the layer's full alpha (source, key, mask, corners) around each pixel.
use super::{Layer, Prepared};
use plastic_core::fx::{ClipFx, keyed};
use plastic_core::model::KeyProp;

pub const SLOTS: std::ops::Range<usize> = 30..38;

// ponytail: 25 taps for shadow blur and glow, 24 for stroke; thin features can alias at large
// radii. Use a separable blur pass if quality at large radii matters.
pub const WGSL: &str = "
fn fx_layer_alpha(uv: vec2<f32>) -> f32 {
    let mid = mix(L.crop.xy, vec2<f32>(1.0) - L.crop.zw, vec2<f32>(0.5));
    let local = (uv - mid) * L.size;
    let s = source(uv);
    let k = fx_key(fx_input(select(vec3<f32>(0.0), s.rgb / s.a, s.a > 0.0)));
    return layer_alpha(local, s.a) * fx_mask(uv, local) * k.a;
}

fn fx_canvas_to_uv(d: vec2<f32>) -> vec2<f32> {
    let c = cos(L.rotation);
    let s = sin(L.rotation);
    var p = vec2<f32>(d.x * c + d.y * s, -d.x * s + d.y * c);
    if (L.flip_x > 0.5) {
        p.x = -p.x;
    }
    return p / L.size;
}

fn fx_style(c: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
    let shadow = FX.v[30];
    let stroke = FX.v[32];
    let glow = FX.v[33];
    if (shadow.x == 0.0 && stroke.x == 0.0 && glow.x == 0.0) {
        return c;
    }
    var under = vec4<f32>(0.0);
    if (shadow.x > 0.0) {
        let centre = uv - fx_canvas_to_uv(shadow.zw);
        let blur = FX.v[31].w;
        var a = 0.0;
        if (blur > 0.0) {
            var wsum = 0.0;
            for (var i = -2; i <= 2; i++) {
                for (var j = -2; j <= 2; j++) {
                    let w = exp(-f32(i * i + j * j) / 2.0);
                    a += w * fx_layer_alpha(centre + fx_canvas_to_uv(vec2<f32>(f32(i), f32(j)) * blur * 0.5));
                    wsum += w;
                }
            }
            a = a / wsum;
        } else {
            a = fx_layer_alpha(centre);
        }
        a = a * shadow.y;
        under = vec4<f32>(FX.v[31].rgb * a, a);
    }
    if (glow.x > 0.0) {
        var a = fx_layer_alpha(uv);
        var wsum = 1.0;
        for (var r = 1; r <= 3; r++) {
            let w = 1.0 - f32(r) / 4.0;
            for (var k = 0; k < 8; k++) {
                let angle = f32(k) * 0.78539816;
                a += w * fx_layer_alpha(uv + fx_canvas_to_uv(vec2<f32>(cos(angle), sin(angle)) * glow.x * f32(r) / 3.0));
                wsum += w;
            }
        }
        let g = clamp(a / wsum * glow.y, 0.0, 1.0);
        under = vec4<f32>(FX.v[34].rgb * g, g) + under * (1.0 - g);
    }
    if (stroke.x > 0.0) {
        var a = 0.0;
        for (var r = 1; r <= 3; r++) {
            for (var k = 0; k < 8; k++) {
                let angle = f32(k) * 0.78539816;
                a = max(a, fx_layer_alpha(uv + fx_canvas_to_uv(vec2<f32>(cos(angle), sin(angle)) * stroke.x * f32(r) / 3.0)));
            }
        }
        under = vec4<f32>(stroke.yzw * a, a) + under * (1.0 - a);
    }
    return c + under * (1.0 - c.a);
}
";

pub fn pack(layer: &Layer<'_>, out: &mut Prepared) {
    let fx = &layer.look.fx;
    let design = layer.canvas.1 as f32 / 1080.0;
    if let Some(shadow) = &fx.drop_shadow {
        let opacity = keyed(layer.look, KeyProp::ShadowOpacity, layer.local);
        // Photoshop's convention: the angle the light comes from, counter-clockwise from the right.
        let angle = (shadow.angle as f32).to_radians();
        let distance = shadow.distance as f32 * design;
        out.uniform[30] = [1.0, opacity, -angle.cos() * distance, angle.sin() * distance];
        let [r, g, b] = rgb(&shadow.color);
        out.uniform[31] = [r, g, b, shadow.blur as f32 * design];
    }
    if let Some(stroke) = fx.stroke.as_ref().filter(|s| s.width > 0.0) {
        let [r, g, b] = rgb(&stroke.color);
        out.uniform[32] = [stroke.width as f32 * design, r, g, b];
    }
    if let Some(glow) = fx.glow.as_ref().filter(|g| g.radius > 0.0) {
        out.uniform[33] = [glow.radius as f32 * design, keyed(layer.look, KeyProp::GlowIntensity, layer.local), 0.0, 0.0];
        let [r, g, b] = rgb(&glow.color);
        out.uniform[34] = [r, g, b, 0.0];
    }
}

/// How far outside the layer box the styles draw, in design pixels.
pub fn reach(fx: &ClipFx) -> f64 {
    let shadow = fx.drop_shadow.as_ref().map_or(0.0, |s| s.distance.abs() + s.blur.max(0.0));
    let stroke = fx.stroke.as_ref().map_or(0.0, |s| s.width.max(0.0));
    let glow = fx.glow.as_ref().map_or(0.0, |g| g.radius.max(0.0));
    shadow.max(stroke).max(glow)
}

/// A `#rgb` or `#rrggbb` colour as 0..1 channels; anything else is black.
pub(crate) fn rgb(hex: &str) -> [f32; 3] {
    let digits = hex.trim_start_matches('#');
    let channel = |s: &str| u8::from_str_radix(s, 16).map_or(0.0, |v| f32::from(v) / 255.0);
    match digits.len() {
        3 if digits.is_ascii() => [0, 1, 2].map(|i| channel(&digits[i..=i].repeat(2))),
        6 if digits.is_ascii() => [0, 2, 4].map(|i| channel(&digits[i..i + 2])),
        _ => [0.0; 3],
    }
}

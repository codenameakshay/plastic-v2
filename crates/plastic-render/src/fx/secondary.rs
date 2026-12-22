//! HSL qualifier and power window secondary grade (design step 7), with its LUT at binding 7.
//! Owns `FX.v[8..16]`: v8 = (on, qualifier on, window on, 0); v9 = (hue centre deg, hue width deg,
//! saturation low, high); v10 = (luma low, high, softness, invert); v11..v16 = the window shape
//! (see mask.rs). The grade (sliders, wheels, curves, preset) is baked into the second LUT.
use super::{Layer, Prepared};
use plastic_core::color::{GradeChain, Lut, LutSource, LutStage, Step, bake_steps};
use plastic_core::model::ColorWork;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const SLOTS: std::ops::Range<usize> = 8..16;

pub const WGSL: &str = "
fn fx_band(x: f32, lo: f32, hi: f32, s: f32) -> f32 {
    let w = max(s, 1e-4);
    return clamp((x - lo) / w + 1.0, 0.0, 1.0) * (1.0 - clamp((x - hi) / w, 0.0, 1.0));
}

fn fx_qualify(rgb: vec3<f32>) -> f32 {
    let h = FX.v[9];
    let l = FX.v[10];
    let mx = max(rgb.r, max(rgb.g, rgb.b));
    let mn = min(rgb.r, min(rgb.g, rgb.b));
    let d = mx - mn;
    var hue = 0.0;
    if (d > 0.0) {
        if (mx == rgb.r) {
            hue = 60.0 * (rgb.g - rgb.b) / d;
        } else if (mx == rgb.g) {
            hue = 60.0 * ((rgb.b - rgb.r) / d + 2.0);
        } else {
            hue = 60.0 * ((rgb.r - rgb.g) / d + 4.0);
        }
    }
    let dh = abs(fract((hue - h.x) / 360.0 + 0.5) - 0.5) * 360.0;
    let qh = 1.0 - clamp((dh - h.y * 0.5) / max(l.z * 360.0, 1e-4), 0.0, 1.0);
    let sat = select(0.0, d / mx, mx > 0.0);
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let q = qh * fx_band(sat, h.z, h.w, l.z) * fx_band(luma, l.x, l.y, l.z);
    return select(q, 1.0 - q, l.w > 0.5);
}

fn fx_secondary(rgb: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let on = FX.v[8];
    if (on.x == 0.0) {
        return rgb;
    }
    var w = 1.0;
    if (on.y > 0.5) {
        w = w * fx_qualify(rgb);
    }
    if (on.z > 0.5) {
        w = w * fx_shape(uv, 11);
    }
    let n = f32(textureDimensions(lut2).x);
    let coord = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * (n - 1.0) / n + vec3<f32>(0.5 / n);
    return mix(rgb, textureSampleLevel(lut2, samp, coord, 0.0).rgb, w);
}
";

pub fn pack(layer: &Layer<'_>, out: &mut Prepared) {
    let Some(secondary) = &layer.look.fx.secondary else { return };
    let Some(lut) = lut(&secondary.grade) else { return };
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    out.uniform[8] = [1.0, flag(secondary.qualifier.is_some()), flag(secondary.window.is_some()), 0.0];
    if let Some(q) = secondary.qualifier {
        out.uniform[9] = [q.hue[0], q.hue[1], q.saturation[0], q.saturation[1]].map(|v| v as f32);
        out.uniform[10] = [q.luma[0] as f32, q.luma[1] as f32, q.softness as f32, flag(q.invert)];
    }
    if let Some(window) = &secondary.window {
        super::mask::pack_shape(&super::mask::moved(window, layer.local), [0.0; 2], window.feather, layer.canvas.1 as f32 / 1080.0, &mut out.uniform[11..16]);
    }
    out.lut2 = Some(lut);
}

/// The grade baked on the 33³ grid, cached by its content.
fn lut(grade: &ColorWork) -> Option<(u64, Arc<Vec<f32>>)> {
    static CACHE: Mutex<Option<HashMap<u64, Arc<Vec<f32>>>>> = Mutex::new(None);
    if grade.is_empty() {
        return None;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&("secondary", serde_json::to_string(grade).ok()?), &mut hasher);
    let key = std::hash::Hasher::finish(&hasher);
    let mut cache = CACHE.lock().ok()?;
    let cache = cache.get_or_insert_with(HashMap::new);
    if let Some(baked) = cache.get(&key) {
        return Some((key, baked.clone()));
    }
    let preset = grade.preset.as_ref().map(|(name, intensity)| Lut {
        source: LutSource::Preset { name: name.clone() },
        intensity: *intensity,
        stage: LutStage::Look,
    });
    let mut steps = Vec::new();
    if let Some(sliders) = &grade.sliders {
        steps.push(Step::Sliders(sliders));
    }
    steps.push(Step::Chain(GradeChain { wheels: grade.wheels.as_ref(), curves: grade.curves.as_ref(), lut: grade.lut.as_ref() }));
    if let Some(preset) = &preset {
        steps.push(Step::Chain(GradeChain { wheels: None, curves: None, lut: Some(preset) }));
    }
    let baked = Arc::new(bake_steps(&steps, plastic_core::color::LUT_SIZE));
    // ponytail: a whole-cache reset bounds memory; switch to LRU if projects grade more than 32 secondaries.
    if cache.len() >= 32 {
        cache.clear();
    }
    cache.insert(key, baked.clone());
    Some((key, baked))
}

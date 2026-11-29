//! Log input transform (design step 3) and per-frame deflicker gain (step 5).
//! Owns `FX.v[0..2]`: v0 = (log curve, deflicker on, deflicker gain, 0).
use super::{Layer, Prepared};
use plastic_core::fx::LogInput;

pub const SLOTS: std::ops::Range<usize> = 0..2;

// Decodes the camera log curve to scene-linear, converts the camera gamut to Rec.709 primaries,
// then encodes with the Rec.709 OETF so 18% gray lands near code 104. Values above diffuse
// white clip.
// ponytail: no highlight roll-off; add a tone curve when HDR-heavy log footage needs one.
pub const WGSL: &str = "
fn fx_log_decode(x: f32, kind: f32) -> f32 {
    if (kind == 1.0) {
        let cv = x * 1023.0;
        return select((cv - 95.0) * 0.01125 / (171.2102946929 - 95.0), pow(10.0, (cv - 420.0) / 261.5) * 0.19 - 0.01, cv >= 171.2102946929);
    }
    if (kind == 2.0) {
        return select((x - 0.125) / 5.6, pow(10.0, (x - 0.598206) / 0.241514) - 0.00873, x >= 0.181);
    }
    let r0 = -0.05641088;
    let pt = 47.28711236 * (0.01 - r0) * (0.01 - r0);
    return select(select(r0, sqrt(max(x, 0.0) / 47.28711236) + r0, x >= 0.0), exp2((x - 0.69336945) / 0.08550479) - 0.00964052, x >= pt);
}

fn fx_rec709(l: f32) -> f32 {
    let v = clamp(l, 0.0, 1.0);
    return select(4.5 * v, 1.099 * pow(v, 0.45) - 0.099, v >= 0.018);
}

fn fx_input(rgb: vec3<f32>) -> vec3<f32> {
    let kind = FX.v[0].x;
    if (kind == 0.0) {
        return rgb;
    }
    let lin = vec3<f32>(fx_log_decode(rgb.r, kind), fx_log_decode(rgb.g, kind), fx_log_decode(rgb.b, kind));
    var m = mat3x3<f32>(
        vec3<f32>(1.660491, -0.587641, -0.072850),
        vec3<f32>(-0.124550, 1.132900, -0.008349),
        vec3<f32>(-0.018151, -0.100579, 1.118730),
    );
    if (kind == 1.0) {
        m = mat3x3<f32>(
            vec3<f32>(1.6269474, -0.5401385, -0.0868089),
            vec3<f32>(-0.1785155, 1.4179409, -0.2394254),
            vec3<f32>(-0.0444361, -0.1959199, 1.2403560),
        );
    } else if (kind == 2.0) {
        m = mat3x3<f32>(
            vec3<f32>(1.806576, -0.695697, -0.110879),
            vec3<f32>(-0.170090, 1.305955, -0.135865),
            vec3<f32>(-0.025206, -0.154468, 1.179674),
        );
    }
    let out = lin * m;
    return vec3<f32>(fx_rec709(out.r), fx_rec709(out.g), fx_rec709(out.b));
}

fn fx_deflicker(rgb: vec3<f32>) -> vec3<f32> {
    if (FX.v[0].y == 0.0) {
        return rgb;
    }
    return clamp(rgb * FX.v[0].z, vec3<f32>(0.0), vec3<f32>(1.0));
}
";

pub fn pack(layer: &Layer<'_>, out: &mut Prepared) {
    let fx = &layer.look.fx;
    let curve = match fx.log_input {
        None => 0.0,
        Some(LogInput::SLog3) => 1.0,
        Some(LogInput::VLog) => 2.0,
        Some(LogInput::AppleLog) => 3.0,
    };
    if curve != 0.0 || fx.deflicker.is_some() {
        out.uniform[0] = [curve, if fx.deflicker.is_some() { 1.0 } else { 0.0 }, 1.0, 0.0];
    }
}

/// Sets the deflicker gain the renderer read from the source's analysis.
pub fn deflicker(fx: Option<Prepared>, gain: Option<f32>) -> Option<Prepared> {
    match (fx, gain) {
        (Some(mut fx), Some(gain)) => {
            fx.uniform[0][2] = gain;
            Some(fx)
        }
        (fx, _) => fx,
    }
}

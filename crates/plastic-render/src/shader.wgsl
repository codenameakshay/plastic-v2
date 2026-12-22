struct Layer {
    // Canvas pixels: centre of the uncropped fitted image.
    center: vec2<f32>,
    // Fitted, scaled, uncropped size in canvas pixels.
    size: vec2<f32>,
    // Crop as fractions: left, top, right, bottom.
    crop: vec4<f32>,
    canvas: vec2<f32>,
    rotation: f32,
    flip_x: f32,
    radius: f32,
    opacity: f32,
    // 0 RGBA, 1 NV12 BT.709, 2 NV12 BT.2020 HLG (8-bit), 3 P010 BT.2020 HLG.
    nv12: f32,
    // 0 normal, 1 multiply, 2 screen, 3 overlay, 4 darken, 5 lighten, 6 color-dodge, 7 color-burn, 8 add,
    // 9 subtract, 10 difference, 11 exclusion, 12 soft-light, 13 hard-light, 14 linear-light, 15 hue,
    // 16 saturation, 17 color, 18 luminosity.
    blend: f32,
    // exposure, gamma, brightness, contrast
    s0: vec4<f32>,
    // highlights, shadows, temperature, tint
    s1: vec4<f32>,
    // saturation, vibrance, has_sliders, has_lut
    s2: vec4<f32>,
    // blur output px, transition mode, progress, invert
    s3: vec4<f32>,
    // LUT intensity, item `nits` gain (0 = none; HDR compositors only), track matte (1 alpha, 2 luma), inverted
    s4: vec4<f32>,
    uv_transform_x: vec4<f32>,
    uv_transform_y: vec4<f32>,
    uv_transform_enabled: vec4<f32>,
};

@group(0) @binding(0) var<uniform> L: Layer;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var lut: texture_3d<f32>;
@group(0) @binding(5) var backdrop: texture_2d<f32>;

// Pro-effect parameters; each step module in src/fx owns a fixed slice of `v`.
struct Fx {
    v: array<vec4<f32>, 48>,
};

@group(0) @binding(6) var<uniform> FX: Fx;
@group(0) @binding(7) var lut2: texture_3d<f32>;
@group(0) @binding(8) var track_plane: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Position inside the visible (cropped) box, relative to its centre, before flip and rotation.
    @location(1) local: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    var uv = mix(L.crop.xy, vec2<f32>(1.0) - L.crop.zw, corner);
    // Layer styles draw outside the box: grow the quad by the style's reach in canvas pixels.
    let pad = fx_pad();
    if (pad > 0.0) {
        uv = uv + (corner * 2.0 - vec2<f32>(1.0)) * pad / max(abs(L.size), vec2<f32>(1e-3));
    }
    // Point in the uncropped image's own space, origin at its centre, y down.
    var p = (uv - vec2<f32>(0.5)) * L.size;
    let box_center = (mix(L.crop.xy, vec2<f32>(1.0) - L.crop.zw, vec2<f32>(0.5)) - vec2<f32>(0.5)) * L.size;
    var out: VOut;
    out.local = p - box_center;
    if (L.flip_x > 0.5) {
        p.x = -p.x;
    }
    let c = cos(L.rotation);
    let s = sin(L.rotation);
    let q = vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c) + L.center;
    out.pos = fx_vertex(vec4<f32>(q.x / L.canvas.x * 2.0 - 1.0, 1.0 - q.y / L.canvas.y * 2.0, 0.0, 1.0), q, corner);
    out.uv = uv;
    return out;
}

/// Premultiplied RGBA of the layer's source at `uv`.
fn source(uv: vec2<f32>) -> vec4<f32> {
    return source_lod(uv, 0.0);
}

/// Stabilization: layer UV to source UV through the frame's homography. With rolling shutter,
/// each source row mixes toward the next frame's pose by its readout time (FX.v[44..47]).
fn stabilized_uv(lens_uv: vec2<f32>) -> vec2<f32> {
    var sample_uv = lens_uv;
    if (L.uv_transform_enabled.x > 0.5) {
        sample_uv = vec2<f32>(
            dot(L.uv_transform_x.xyz, vec3<f32>(lens_uv, 1.0)),
            dot(L.uv_transform_y.xyz, vec3<f32>(lens_uv, 1.0)),
        );
        // Perspective stabilization: g and h of the homography's third row.
        if (L.uv_transform_enabled.y != 0.0 || L.uv_transform_enabled.z != 0.0) {
            sample_uv = sample_uv / (1.0 + L.uv_transform_enabled.y * lens_uv.x + L.uv_transform_enabled.z * lens_uv.y);
        }
        let rolling = FX.v[44].w;
        if (rolling != 0.0) {
            let p = vec3<f32>(lens_uv, 1.0);
            let next = vec3<f32>(dot(FX.v[44].xyz, p), dot(FX.v[45].xyz, p), dot(FX.v[46].xyz, p));
            sample_uv = mix(sample_uv, next.xy / next.z, rolling * (sample_uv.y - 0.5));
        }
    }
    return sample_uv;
}

// Working space: BT.709 primaries, 2.4 gamma, 1.0 = HDR reference white (203 nits), so graphics and SDR
// media need no conversion. Only HLG video goes above 1.0 (its 1000-nit peak is about 1.94), and only in an
// HDR compositor (`HDR`, prepended by gpu.rs); an SDR compositor tone-maps HLG video into 0..1.
const HLG_A: f32 = 0.17883277;
const HLG_B: f32 = 0.28466892;
const HLG_C: f32 = 0.55991073;
const REF_WHITE: f32 = 0.203;
// SDR compositors place HLG video like Apple's HDR-to-SDR conversion (avconvert, Photos): video at 0.65 in
// working gamma, a smooth shoulder from 0.55, and the 1000-nit peak (1.9427 before the gain) on 1.0.
const SDR_GAIN: f32 = 0.65;
const SDR_KNEE: f32 = 0.55;
const HLG_PEAK: f32 = 1.9427;

fn hlg_scene(e: f32) -> f32 {
    let v = clamp(e, 0.0, 1.0);
    return select((exp((v - HLG_C) / HLG_A) + HLG_B) / 12.0, v * v / 3.0, v <= 0.5);
}

fn spow(v: vec3<f32>, p: f32) -> vec3<f32> {
    return sign(v) * pow(abs(v), vec3<f32>(p));
}

/// BT.2020 HLG R'G'B' to working RGB: inverse OETF, OOTF (gamma 1.2, 1000 nits), BT.2020 to BT.709,
/// reference white to 1.0, 2.4 gamma. SDR compositors then scale by SDR_GAIN and apply a smooth shoulder
/// from SDR_KNEE so the HLG peak lands on 1.0 instead of clipping.
fn hlg_to_working(e: vec3<f32>) -> vec3<f32> {
    let s = vec3<f32>(hlg_scene(e.r), hlg_scene(e.g), hlg_scene(e.b));
    let ys = dot(s, vec3<f32>(0.2627, 0.6780, 0.0593));
    let d = s * pow(max(ys, 1e-7), 0.2);
    let m = mat3x3<f32>(
        vec3<f32>(1.660491, -0.587641, -0.072850),
        vec3<f32>(-0.124550, 1.132900, -0.008349),
        vec3<f32>(-0.018151, -0.100579, 1.118730),
    );
    var w = spow((d * m) / REF_WHITE, 1.0 / 2.4);
    if (!HDR) {
        w = max(w, vec3<f32>(0.0)) * SDR_GAIN;
        let mx = max(w.r, max(w.g, w.b));
        if (mx > SDR_KNEE) {
            let x = mx - SDR_KNEE;
            let f = min(1.0, SDR_KNEE + x / (1.0 + x * (1.0 / (1.0 - SDR_KNEE) - 1.0 / (HLG_PEAK * SDR_GAIN - SDR_KNEE))));
            w = w * (f / mx);
        }
    }
    return w;
}

fn source_lod(uv: vec2<f32>, lod: f32) -> vec4<f32> {
    let sample_uv = stabilized_uv(fx_lens(uv));
    if (L.nv12 > 1.5) {
        // 10-bit codes: an 8-bit sample times 4, or a P010 sample (10 bits in the high bits of 16).
        let k = select(1020.0, 65535.0 / 64.0, L.nv12 > 2.5);
        let y = (textureSampleLevel(tex_a, samp, sample_uv, lod).r * k - 64.0) / 876.0;
        let c = (textureSampleLevel(tex_b, samp, sample_uv, lod).rg * k - vec2<f32>(512.0)) / 896.0;
        return vec4<f32>(hlg_to_working(vec3<f32>(y + 1.4746 * c.y, y - 0.16455 * c.x - 0.57135 * c.y, y + 1.8814 * c.x)), 1.0);
    }
    if (L.nv12 > 0.5) {
        let y = (textureSampleLevel(tex_a, samp, sample_uv, lod).r * 255.0 - 16.0) / 219.0;
        let cbcr = (textureSampleLevel(tex_b, samp, sample_uv, lod).rg * 255.0 - vec2<f32>(128.0)) / 224.0;
        let rgb = clamp(vec3<f32>(
            y + 1.5748 * cbcr.y,
            y - 0.1873 * cbcr.x - 0.4681 * cbcr.y,
            y + 1.8556 * cbcr.x,
        ), vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(rgb, 1.0);
    }
    return textureSampleLevel(tex_a, samp, sample_uv, lod);
}

fn ramp(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

/// the reference editor's colorGrading sliders, per pixel, on gamma-encoded RGB.
fn sliders(c0: vec3<f32>) -> vec3<f32> {
    var c = c0 * exp2(L.s0.x);
    c = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / L.s0.y));
    c = c + vec3<f32>(L.s0.z / 100.0);
    c = (c - vec3<f32>(0.5)) * (L.s0.w / 100.0 + 1.0) + vec3<f32>(0.5);
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    let d = mx - mn;
    let sat = select(0.0, d / mx, mx > 0.0);
    let s1 = clamp(sat * (L.s2.x / 100.0 + 1.0), 0.0, 1.0);
    let s2 = clamp(s1 * (1.0 + (L.s2.y / 100.0) * (1.0 - sat)), 0.0, 1.0);
    if (d > 0.0 && mx > 0.0) {
        let gray = mx * (1.0 - s2);
        c = vec3<f32>(gray) + (c - vec3<f32>(gray)) * (s2 / sat);
    }
    let l = clamp(dot(c, vec3<f32>(0.299, 0.587, 0.114)), 0.0, 1.0);
    let h = L.s1.x / 100.0;
    let sh = L.s1.y / 100.0;
    let hw = ramp(0.3, 1.0, l);
    let sw = 1.0 - ramp(0.0, 0.6, l);
    let hs = select(h * 0.4 * l, h * 0.7 * (1.0 - l), h > 0.0);
    let ss = select(sh * 0.8 * l, sh * 0.35 * (1.0 - l) * ramp(0.0, 0.25, l), sh > 0.0);
    c = c + vec3<f32>(hw * hs + sw * ss);
    let t = L.s1.z / 100.0;
    let k = L.s1.w / 100.0;
    c = c + vec3<f32>(0.1 * t - 0.05 * k, 0.1 * k, -0.1 * t - 0.05 * k);
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn soft_light(b: f32, l: f32) -> f32 {
    let d = select(sqrt(b), ((16.0 * b - 12.0) * b + 4.0) * b, b <= 0.25);
    return select(b + (2.0 * l - 1.0) * (d - b), b - (1.0 - 2.0 * l) * b * (1.0 - b), l <= 0.5);
}

fn blend_lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.3, 0.59, 0.11));
}

fn blend_sat(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
}

/// `c` moved to luminosity `l`, keeping its hue and pulling it back inside `0..top`.
fn with_lum(c: vec3<f32>, l: f32, top: f32) -> vec3<f32> {
    let d = c + vec3<f32>(l - blend_lum(c));
    let lo = min(d.r, min(d.g, d.b));
    let hi = max(d.r, max(d.g, d.b));
    var out = d;
    if (lo < 0.0) {
        out = vec3<f32>(l) + (out - vec3<f32>(l)) * l / max(l - lo, 1e-5);
    }
    if (hi > top) {
        out = vec3<f32>(l) + (out - vec3<f32>(l)) * (top - l) / max(hi - l, 1e-5);
    }
    return out;
}

fn with_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let lo = min(c.r, min(c.g, c.b));
    return (c - vec3<f32>(lo)) * s / max(blend_sat(c), 1e-5);
}

/// The four modes that mix hue, saturation and luminosity (W3C compositing).
fn blend_hsl(mode: i32, b: vec3<f32>, l: vec3<f32>) -> vec3<f32> {
    let top = select(1.0, max(1.0, max(max(b.r, max(b.g, b.b)), max(l.r, max(l.g, l.b)))), HDR);
    switch mode {
        case 15: { return with_lum(with_sat(l, blend_sat(b)), blend_lum(b), top); }
        case 16: { return with_lum(with_sat(b, blend_sat(l)), blend_lum(b), top); }
        case 17: { return with_lum(l, blend_lum(b), top); }
        default: { return with_lum(b, blend_lum(l), top); }
    }
}

fn blend_channel(mode: i32, b: f32, l: f32) -> f32 {
    if (HDR) {
        let s = max(1.0, max(b, l));
        let b0 = max(b, 0.0) / s;
        let l0 = max(l, 0.0) / s;
        switch mode {
            case 1: { return select(b * l, 0.0, b < 0.0 && l < 0.0); }
            case 2: { return s * (1.0 - (1.0 - b0) * (1.0 - l0)); }
            case 3: { return s * select(1.0 - 2.0 * (1.0 - b0) * (1.0 - l0), 2.0 * b0 * l0, b0 < 0.5); }
            case 4: { return min(b, l); }
            case 5: { return max(b, l); }
            case 6: { return s * min(b0 / max(1e-5, 1.0 - l0), 1.0); }
            case 7: { return s * (1.0 - min((1.0 - b0) / max(l0, 1e-5), 1.0)); }
            case 8: { return b + l; }
            case 9: { return max(b - l, 0.0); }
            case 10: { return abs(b - l); }
            case 11: { return s * (b0 + l0 - 2.0 * b0 * l0); }
            case 12: { return s * soft_light(b0, l0); }
            case 13: { return s * select(1.0 - 2.0 * (1.0 - b0) * (1.0 - l0), 2.0 * b0 * l0, l0 < 0.5); }
            case 14: { return max(b + 2.0 * l - 1.0, 0.0); }
            default: { return l; }
        }
    }
    switch mode {
        case 1: { return b * l; }
        case 2: { return 1.0 - (1.0 - b) * (1.0 - l); }
        case 3: { return select(1.0 - 2.0 * (1.0 - b) * (1.0 - l), 2.0 * b * l, b < 0.5); }
        case 4: { return min(b, l); }
        case 5: { return max(b, l); }
        case 6: { return min(b / max(1e-5, 1.0 - l), 1.0); }
        case 7: { return 1.0 - min((1.0 - b) / max(l, 1e-5), 1.0); }
        case 8: { return min(b + l, 1.0); }
        case 9: { return max(b - l, 0.0); }
        case 10: { return abs(b - l); }
        case 11: { return b + l - 2.0 * b * l; }
        case 12: { return soft_light(b, l); }
        case 13: { return select(1.0 - 2.0 * (1.0 - b) * (1.0 - l), 2.0 * b * l, l < 0.5); }
        case 14: { return clamp(b + 2.0 * l - 1.0, 0.0, 1.0); }
        default: { return l; }
    }
}

const BLUR_W = array<f32, 5>(0.06136, 0.24477, 0.38774, 0.24477, 0.06136);

fn hash21(v: vec2<f32>) -> f32 {
    var p = fract(v * vec2<f32>(233.34, 851.73));
    p += vec2<f32>(dot(p, p + vec2<f32>(23.45)));
    return fract(p.x * p.y);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    return mix(mix(hash21(i), hash21(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash21(i + vec2<f32>(0.0, 1.0)), hash21(i + vec2<f32>(1.0)), u.x), u.y);
}

fn fbm(v0: vec2<f32>) -> f32 {
    var p = v0;
    var sum = 0.0;
    var amplitude = 0.5;
    for (var i = 0; i < 3; i++) {
        sum += amplitude * value_noise(p);
        p = mat2x2<f32>(vec2<f32>(0.8, -0.6), vec2<f32>(0.6, 0.8)) * p * 2.05 + vec2<f32>(13.1, 7.9);
        amplitude *= 0.5;
    }
    return sum;
}

fn straight(c: vec4<f32>) -> vec3<f32> {
    return select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0001);
}

fn transition(c: vec4<f32>, coord: vec2<f32>, pos_xy: vec2<f32>) -> vec4<f32> {
    let mode = i32(L.s3.y);
    let p = clamp(L.s3.z, 0.0, 1.0);
    let lo = L.crop.xy;
    let hi = vec2<f32>(1.0) - L.crop.zw;
    let span = max(hi - lo, vec2<f32>(1e-4));
    let half_px = vec2<f32>(0.5) / max(vec2<f32>(textureDimensions(tex_a)), vec2<f32>(1.0));
    let safe_lo = min(lo + half_px, (lo + hi) * 0.5);
    let safe_hi = max(hi - half_px, (lo + hi) * 0.5);
    if (mode == 1) {
        let n = hash21(coord * 340.0 + vec2<f32>(42.0, 9.0));
        let threshold = p * 1.4 - 0.2;
        let mask = smoothstep(n - 0.12, n + 0.05, threshold);
        let glow = exp(-abs(n - threshold) * 14.0) * (1.0 - smoothstep(0.85, 1.0, p));
        let a = c.a * mask;
        return vec4<f32>((straight(c) + vec3<f32>(1.0, 0.68, 0.24) * glow * 1.7) * a, a);
    }
    if (mode == 2) {
        let centered = coord - vec2<f32>(0.5);
        let len = length(centered);
        let direction = select(vec2<f32>(1.0, 0.0), centered / len, len > 0.0001);
        let offset = direction * (0.03 * 4.0 * p * (1.0 - p));
        let r = straight(source(clamp(coord + offset, vec2<f32>(0.0), vec2<f32>(1.0))));
        let g = straight(source(coord));
        let b = straight(source(clamp(coord - offset, vec2<f32>(0.0), vec2<f32>(1.0))));
        return vec4<f32>(vec3<f32>(r.r, g.g, b.b) * c.a, c.a);
    }
    if (mode == 3) {
        let flow = vec2<f32>(fbm(coord * 3.3 + vec2<f32>(p * 2.3, 1.7)), fbm(coord * 3.3 + vec2<f32>(-3.4, p * 2.1))) - vec2<f32>(0.5);
        let uv = coord + flow * 0.16;
        var reveal = 0.0;
        for (var i = 0; i < 7; i++) {
            let fi = f32(i);
            let seed = vec2<f32>(hash21(vec2<f32>(11.7 + fi * 3.1, 93.2 + fi * 5.7)), hash21(vec2<f32>(41.3 + fi * 2.9, 17.4 + fi * 4.1)));
            let axis = vec2<f32>(0.86 + 0.32 * hash21(vec2<f32>(fi, 2.4)), 0.86 + 0.32 * hash21(vec2<f32>(fi, 6.8)));
            let start = 0.012 + 0.02 * hash21(vec2<f32>(fi, 8.3));
            let end = 0.24 + 0.34 * hash21(vec2<f32>(fi, 9.7));
            let radius = mix(start, end, p * 1.22);
            let feather = 0.03 + 0.035 * hash21(vec2<f32>(fi, 12.5));
            reveal = max(reveal, 1.0 - smoothstep(radius - feather, radius + feather, length((uv - seed) / axis)));
        }
        reveal += (fbm(uv * 11.0 + vec2<f32>(p * 3.0, -p * 2.4)) - 0.5) * (0.38 * (1.0 - 0.35 * p));
        reveal -= step(0.96, value_noise(uv * 19.0 + vec2<f32>(3.2, 7.4))) * (1.0 - p) * 0.12;
        var mask = mix(clamp(reveal, 0.0, 1.0), 1.0, smoothstep(0.62, 1.0, p));
        if (L.s3.w > 0.5) { mask = 1.0 - mask; }
        return c * mask;
    }
    if (mode == 4) {
        let r = 1.2 * p - 0.1;
        return c * (1.0 - smoothstep(r, r + 0.08, length(coord - vec2<f32>(0.5)) / 0.70710678));
    }
    if (mode == 5) {
        let early = exp(-pow((p - 0.18) / 0.075, 2.0));
        let mid = exp(-pow((p - 0.5) / 0.16, 2.0));
        let late = exp(-pow((p - 0.82) / 0.075, 2.0));
        let burst = clamp(early * 0.8 + mid + late * 0.8, 0.0, 1.0);
        let t = floor(p * 26.0) / 26.0;
        var uv = coord;
        uv.x += (step(0.5, hash21(vec2<f32>(floor(t * 41.0), 3.7))) * 2.0 - 1.0) * burst * 0.006;
        let row = floor(uv.y * 210.0);
        let tear = step(0.94 - burst * 0.08, hash21(vec2<f32>(row, floor(t * 73.0) + 9.1)));
        uv.x += tear * (hash21(vec2<f32>(row, floor(t * 59.0) + 4.9)) * 2.0 - 1.0) * (0.0015 + 0.016 * burst);
        let split = (0.001 + 0.009 * burst) * (0.7 + 0.3 * step(0.5, hash21(vec2<f32>(floor(t * 29.0), 1.9))));
        let sr = source(clamp(uv + vec2<f32>(split, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)));
        let sg = source(clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)));
        let sb = source(clamp(uv - vec2<f32>(split * 0.9, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)));
        let r = straight(sr);
        let g = straight(sg);
        let b = straight(sb);
        var rgb = vec3<f32>(r.r, g.g, b.b);
        let block = hash21(floor(uv * vec2<f32>(30.0, 18.0)) + vec2<f32>(floor(t * 97.0), 17.3));
        let block_mask = step(0.992 - burst * 0.035, block);
        rgb = mix(rgb, vec3<f32>(g.b, b.r, r.g), block_mask * 0.22) * (1.0 - block_mask * 0.06);
        let scan = 0.9 + 0.1 * sin(uv.y * L.canvas.y * 1.08 + t * 180.0);
        let strobe = step(0.96, hash21(vec2<f32>(floor(t * 131.0), floor(uv.y * 8.0) + 2.1))) * burst;
        rgb *= mix(1.0, scan, 0.28 * burst);
        rgb = mix(rgb, vec3<f32>(dot(rgb, vec3<f32>(0.299, 0.587, 0.114))), strobe * 0.25);
        let a = max(sr.a, max(sg.a, sb.a));
        return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(HEADROOM)) * a, a);
    }
    if (mode == 6) {
        // Blocks and strips of the new shot flicker in, more of them each step.
        let tick = floor(p * 11.0);
        let strip = hash21(vec2<f32>(floor(coord.y * 26.0), tick + 3.1));
        let block = hash21(floor(coord * vec2<f32>(7.0, 9.0)) + vec2<f32>(tick * 5.3, tick));
        let shown = step(min(strip, block), p * p * 1.02) * step(1e-4, p);
        let shift = (strip - 0.5) * 0.08 * (1.0 - p);
        let split = 0.012 * (1.0 - p);
        let at = clamp(coord + vec2<f32>(shift, 0.0), safe_lo, safe_hi);
        let mid = source(at);
        let red = source(clamp(at + vec2<f32>(split, 0.0), safe_lo, safe_hi));
        let blue = source(clamp(at - vec2<f32>(split, 0.0), safe_lo, safe_hi));
        return vec4<f32>(straight(red).r, straight(mid).g, straight(blue).b, 1.0) * mid.a * shown;
    }
    let aspect = vec2<f32>(abs(L.size.x) / max(abs(L.size.y), 1e-3), 1.0);
    if (mode >= 7 && mode <= 9) {
        var mask = 0.0;
        if (mode == 7) {
            let r = p * length(aspect * 0.5) * 1.03;
            mask = 1.0 - smoothstep(r - 0.004, r + 0.004, length((coord - vec2<f32>(0.5)) * aspect));
        } else if (mode == 8) {
            let d = (coord - vec2<f32>(0.5)) * aspect;
            // Clockwise from twelve o'clock, 0 to 1.
            mask = 1.0 - smoothstep(p * 1.01 - 0.004, p * 1.01, fract(atan2(d.x, -d.y) / 6.2831853 + 1.0));
        } else {
            mask = step(fract(coord.y * 8.0), p);
        }
        mask *= step(1e-4, p);
        return c * select(mask, 1.0 - mask, L.s3.w > 0.5);
    }
    if (mode == 10) {
        let cells = mix(10.0, 200.0, p * p);
        let grid = floor(coord * aspect * cells);
        return mix(source_lod((grid + vec2<f32>(0.5)) / cells / aspect, 0.0), c, smoothstep(0.9, 1.0, p));
    }
    if (mode == 11 || mode == 12) {
        // A streak that slides in and stops. Mirrored sampling never shows the picture's edge.
        let axis = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), mode == 11) * select(1.0, -1.0, L.s3.w > 0.5);
        let away = 1.0 - p;
        var sum = vec4<f32>(0.0);
        for (var i = 0; i < 24; i++) {
            let q = coord + axis * away * (0.7 + 0.45 * ((f32(i) + 0.5) / 24.0 - 0.5));
            sum += source_lod(vec2<f32>(1.0) - abs(fract(q * 0.5) * 2.0 - vec2<f32>(1.0)), away * 5.0);
        }
        return sum / 24.0;
    }
    if (mode == 13) {
        // Bright parts of the new shot arrive first.
        let luma = dot(c.rgb / max(c.a, 1e-4), vec3<f32>(0.2126, 0.7152, 0.0722));
        let at = (1.0 - clamp(luma, 0.0, 1.0)) * 0.8;
        return c * smoothstep(at, at + 0.2, p);
    }
    if (mode == 14) {
        let u = (coord - lo) / span;
        let crop_aspect = vec2<f32>(abs(L.size.x) * span.x / max(abs(L.size.y) * span.y, 1e-3), 1.0);
        let d = (u - vec2<f32>(0.5)) * crop_aspect;
        let wave = sin(length(d) * 38.0 - p * 14.0) * 0.035 * (1.0 - p);
        let q = u + d / max(length(d), 1e-3) / crop_aspect * wave;
        let mirrored = vec2<f32>(1.0) - abs(fract(q * 0.5) * 2.0 - vec2<f32>(1.0));
        return source_lod(clamp(lo + mirrored * span, safe_lo, safe_hi), 0.0);
    }
    if (mode == 15) {
        // The page rolls around a cylinder in canvas space so both sides agree across aspect ratios and crops.
        let c_uv = pos_xy / max(L.canvas, vec2<f32>(1.0));
        let c_aspect = vec2<f32>(L.canvas.x / max(L.canvas.y, 1e-3), 1.0);
        let n = normalize(vec2<f32>(1.0, 0.35));
        let radius = 0.16;
        let edge = dot(c_aspect * 0.5, n);
        let fold = mix(edge, -edge - radius, p);
        let d = dot((c_uv - vec2<f32>(0.5)) * c_aspect, n) - fold;
        let turn = asin(clamp(d / radius, 0.0, 1.0));
        let d_back = n * (select(3.14159265 * radius - 2.0 * d, radius * (3.14159265 - turn) - d, d > 0.0)) / c_aspect;
        let d_front = n * (select(0.0, radius * turn - d, d > 0.0)) / c_aspect;
        let c_back = c_uv + d_back;
        let c_front = c_uv + d_front;
        let in_back = d < radius && all(c_back >= vec2<f32>(0.0)) && all(c_back <= vec2<f32>(1.0));
        let in_front = d < radius && all(c_front >= vec2<f32>(0.0)) && all(c_front <= vec2<f32>(1.0));
        if (L.s3.w < 0.5) {
            // The new shot, with the roll's shadow on it.
            let shadow = 1.0 - 0.45 * (1.0 - smoothstep(radius, radius * 2.2, d)) * step(1e-4, p) * step(p, 0.9999);
            return select(vec4<f32>(c.rgb * shadow, c.a), vec4<f32>(0.0), in_back || in_front);
        }
        let rc = cos(L.rotation);
        let rs = sin(L.rotation);
        let safe_size = select(L.size, vec2<f32>(1e-3), abs(L.size) < vec2<f32>(1e-3));
        let qb = d_back * L.canvas;
        var pb = vec2<f32>(qb.x * rc + qb.y * rs, -qb.x * rs + qb.y * rc);
        if (L.flip_x > 0.5) { pb.x = -pb.x; }
        let back = coord + pb / safe_size;
        let qf = d_front * L.canvas;
        var pf = vec2<f32>(qf.x * rc + qf.y * rs, -qf.x * rs + qf.y * rc);
        if (L.flip_x > 0.5) { pf.x = -pf.x; }
        let front = coord + pf / safe_size;
        let has_back = in_back && all(back >= lo) && all(back <= hi);
        let has_front = in_front && all(front >= lo) && all(front <= hi);
        if (has_back) {
            let paper = source_lod(clamp(back, safe_lo, safe_hi), 2.0);
            let light = 0.72 + 0.28 * sin(clamp(0.5 + d / radius * 0.5, 0.0, 1.0) * 3.14159265);
            return vec4<f32>(mix(paper.rgb, vec3<f32>(0.93) * paper.a, 0.8) * light, paper.a);
        }
        if (has_front) {
            return source_lod(clamp(front, safe_lo, safe_hi), 0.0) * vec4<f32>(vec3<f32>(1.0 - 0.35 * clamp(d / radius, 0.0, 1.0)), 1.0);
        }
        return vec4<f32>(0.0);
    }
    return c;
}

fn layer_color(v: VOut) -> vec4<f32> {
    var c: vec4<f32>;
    let blur = L.s3.x;
    if (blur > 0.0) {
        // Separable 5-tap Gaussian with taps `blur` output px apart, as one 5x5 pass.
        let step = vec2<f32>(blur) / L.size;
        let sigma = vec2<f32>(blur) * vec2<f32>(textureDimensions(tex_a)) / max(abs(L.size), vec2<f32>(1.0));
        let lod = log2(max(1.0, max(sigma.x, sigma.y)));
        c = vec4<f32>(0.0);
        for (var i = 0; i < 5; i++) {
            for (var j = 0; j < 5; j++) {
                let o = vec2<f32>(f32(i - 2), f32(j - 2)) * step;
                c += source_lod(v.uv + o, lod) * BLUR_W[i] * BLUR_W[j];
            }
        }
    } else {
        c = source(v.uv);
    }
    c = fx_faces(fx_filters(c, v.uv), v.uv);
    return transition(c, v.uv, v.pos.xy);
}

fn layer_alpha(local: vec2<f32>, alpha: f32) -> f32 {
    var a = alpha;
    let half = abs(L.size) * (vec2<f32>(1.0) - L.crop.xy - L.crop.zw) * 0.5;
    let r = min(L.radius, min(half.x, half.y));
    if (r > 0.0) {
        let d = abs(local) - half + vec2<f32>(r);
        let sd = length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - r;
        a = a * (1.0 - smoothstep(0.0, 1.0, sd));
    }
    return a * fx_clip(local) * L.opacity;
}

fn matte(v: VOut) -> vec4<f32> {
    let c = layer_color(v);
    let keyed = fx_key(fx_input(select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0)));
    return vec4<f32>(layer_alpha(v.local, c.a) * fx_mask(v.uv, v.local) * keyed.a);
}

@fragment
fn matte_fs(v: VOut) -> @location(0) vec4<f32> {
    let n = fx_motion_samples();
    if (n == 0) {
        return matte(v);
    }
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < n; i++) {
        sum += matte(fx_motion_at(v, (f32(i) + 0.5) / f32(n)));
    }
    return sum / f32(n);
}

fn shade(v: VOut) -> vec4<f32> {
    let c = layer_color(v);
    var rgb = select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0);
    rgb = fx_input(rgb);
    let keyed = fx_key(rgb);
    // HDR highlights above reference white get the grade reference white gets, keeping their ratio.
    let head = select(1.0, max(1.0, max(keyed.r, max(keyed.g, keyed.b))), HDR);
    rgb = fx_deflicker(keyed.rgb / head);
    if (L.s2.z > 0.5) {
        rgb = sliders(rgb);
    }
    if (L.s2.w > 0.5) {
        let n = f32(textureDimensions(lut).x);
        let coord = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * (n - 1.0) / n + vec3<f32>(0.5 / n);
        rgb = mix(rgb, textureSampleLevel(lut, samp, coord, 0.0).rgb, L.s4.x);
    }
    rgb = fx_secondary(rgb, v.uv) * head;
    if (L.s4.y > 0.0) {
        rgb = min(rgb * L.s4.y, vec3<f32>(HEADROOM));
    }
    let a = layer_alpha(v.local, c.a) * fx_mask(v.uv, v.local) * keyed.a;
    var styled = fx_style(vec4<f32>(rgb * a, a), v.uv);
    if (styled.a != a) {
        rgb = styled.rgb / max(styled.a, 1e-5);
    }
    if (L.s4.z > 0.5) {
        let m = textureLoad(track_plane, vec2<i32>(v.pos.xy), 0);
        var shape = select(m.a, clamp(dot(m.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0), L.s4.z > 1.5);
        shape = select(shape, 1.0 - shape, L.s4.w > 0.5);
        styled *= shape;
    }
    let mode = i32(L.blend + 0.5);
    if (mode == 0) {
        return styled;
    }
    // the reference editor's blend: f(backdrop, layer) * la + backdrop * (1 - la), with no backdrop-alpha term.
    let bp = textureLoad(backdrop, vec2<i32>(v.pos.xy), 0);
    let bs = select(vec3<f32>(0.0), bp.rgb / bp.a, bp.a > 0.0);
    var f = vec3<f32>(blend_channel(mode, bs.r, rgb.r), blend_channel(mode, bs.g, rgb.g), blend_channel(mode, bs.b, rgb.b));
    if (mode >= 15) {
        f = blend_hsl(mode, bs, rgb);
    }
    if (mode >= 8) {
        // Over nothing, a layer shows as it is. The first seven modes keep the reference editor's black.
        f = mix(rgb, f, bp.a);
    }
    return vec4<f32>(f * styled.a + bp.rgb * (1.0 - styled.a), styled.a + bp.a * (1.0 - styled.a));
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let n = fx_motion_samples();
    if (n == 0) {
        return shade(v);
    }
    // Motion blur: average the layer over sub-frame transforms between shutter open and close.
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < n; i++) {
        sum += shade(fx_motion_at(v, (f32(i) + 0.5) / f32(n)));
    }
    return sum / f32(n);
}

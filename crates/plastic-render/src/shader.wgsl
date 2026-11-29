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
    nv12: f32,
    // 0 normal, 1 multiply, 2 screen, 3 overlay, 4 darken, 5 lighten, 6 color-dodge, 7 color-burn.
    blend: f32,
    // exposure, gamma, brightness, contrast
    s0: vec4<f32>,
    // highlights, shadows, temperature, tint
    s1: vec4<f32>,
    // saturation, vibrance, has_sliders, has_lut
    s2: vec4<f32>,
    // blur output px, transition mode, progress, invert
    s3: vec4<f32>,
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

fn source_lod(uv: vec2<f32>, lod: f32) -> vec4<f32> {
    let sample_uv = stabilized_uv(fx_lens(uv));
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

fn blend_channel(mode: i32, b: f32, l: f32) -> f32 {
    switch mode {
        case 1: { return b * l; }
        case 2: { return 1.0 - (1.0 - b) * (1.0 - l); }
        case 3: { return select(1.0 - 2.0 * (1.0 - b) * (1.0 - l), 2.0 * b * l, b < 0.5); }
        case 4: { return min(b, l); }
        case 5: { return max(b, l); }
        case 6: { return min(b / max(1e-5, 1.0 - l), 1.0); }
        case 7: { return 1.0 - min((1.0 - b) / max(l, 1e-5), 1.0); }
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

fn transition(c: vec4<f32>, coord: vec2<f32>) -> vec4<f32> {
    let mode = i32(L.s3.y);
    let p = clamp(L.s3.z, 0.0, 1.0);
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
        return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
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
    return transition(c, v.uv);
}

fn layer_alpha(local: vec2<f32>, alpha: f32) -> f32 {
    var a = alpha;
    let half = L.size * (vec2<f32>(1.0) - L.crop.xy - L.crop.zw) * 0.5;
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
    rgb = fx_deflicker(keyed.rgb);
    if (L.s2.z > 0.5) {
        rgb = sliders(rgb);
    }
    if (L.s2.w > 0.5) {
        let n = f32(textureDimensions(lut).x);
        let coord = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * (n - 1.0) / n + vec3<f32>(0.5 / n);
        rgb = mix(rgb, textureSampleLevel(lut, samp, coord, 0.0).rgb, L.s4.x);
    }
    rgb = fx_secondary(rgb, v.uv);
    let a = layer_alpha(v.local, c.a) * fx_mask(v.uv, v.local) * keyed.a;
    let styled = fx_style(vec4<f32>(rgb * a, a), v.uv);
    let mode = i32(L.blend + 0.5);
    if (mode == 0) {
        return styled;
    }
    // the reference editor's blend: f(backdrop, layer) * la + backdrop * (1 - la), with no backdrop-alpha term.
    let bp = textureLoad(backdrop, vec2<i32>(v.pos.xy), 0);
    let bs = select(vec3<f32>(0.0), bp.rgb / bp.a, bp.a > 0.0);
    if (styled.a != a) {
        rgb = styled.rgb / styled.a;
    }
    let f = vec3<f32>(blend_channel(mode, bs.r, rgb.r), blend_channel(mode, bs.g, rgb.g), blend_channel(mode, bs.b, rgb.b));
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

// Fast GPU shaders for parallel segmented export:
// 1. `video_hole`: 4x4 Catmull-Rom bicubic NV12 downscaler + SDF rounded-rect clip + exact 17-stop sRGB LUT.
// 2. `atlas_layer`: shelf-packed transparent atlas sub-rect with 2D affine transform, CSS clip-inset & clamped blur.
// 3. `v1_video`: fast NV12 camera layer with flip/scale/crop/radius/color sliders.
// 4. `rgba_overlay`: fast premultiplied RGBA layer (captions, fallback code frames, static images).

// ---------------------------------------------------------------------------
// 1. VideoHole shader (hoisted assets.cam PiP / full-screen video inside code)
// ---------------------------------------------------------------------------
struct VideoHoleUniform {
    // [x, y, w, h] in canvas pixels
    box_rect: vec4<f32>,
    // [x, y, w, h] in canvas pixels
    img_rect: vec4<f32>,
    // [canvas_w, canvas_h, src_w, src_h]
    canvas_and_src: vec4<f32>,
    // [border_radius, flip_x, opacity, has_lut]
    params: vec4<f32>,
    // Exact 17-entry sRGB feComponentTransfer type="table" LUTs (packed 4 floats per vec4; index 16 in [4].x)
    lut_r: array<vec4<f32>, 5>,
    lut_g: array<vec4<f32>, 5>,
    lut_b: array<vec4<f32>, 5>,
    // Optional analytic inset ring: [r, g, b, a]
    ring_rgba: vec4<f32>,
    // [ring_width_px, shadow_pad_px, 0, 0]
    ring_extra: vec4<f32>,
    // Optional analytic outer drop shadow: [ox, oy, blur_px, spread_px]
    shadow_geom: vec4<f32>,
    // Optional analytic outer drop shadow color: [r, g, b, a]
    shadow_rgba: vec4<f32>,
};

@group(0) @binding(0) var<uniform> VH: VideoHoleUniform;
@group(1) @binding(0) var vh_y: texture_2d<f32>;
@group(1) @binding(1) var vh_uv: texture_2d<f32>;
@group(1) @binding(2) var vh_samp: sampler;

struct VhOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) canvas_px: vec2<f32>,
};

@vertex
fn vh_vs(@builtin(vertex_index) vi: u32) -> VhOut {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let pad = VH.ring_extra.y;
    let rect_xy = VH.box_rect.xy - vec2<f32>(pad);
    let rect_wh = VH.box_rect.zw + vec2<f32>(pad * 2.0);
    let px = rect_xy + corner * rect_wh;
    let ndc = vec2<f32>(
        px.x / VH.canvas_and_src.x * 2.0 - 1.0,
        1.0 - px.y / VH.canvas_and_src.y * 2.0,
    );
    var out: VhOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.canvas_px = px;
    return out;
}

// Catmull-Rom cubic kernel weights for fractional offset `f` in [0, 1].
fn catmull_rom_weights(f: f32) -> vec4<f32> {
    let f2 = f * f;
    let f3 = f2 * f;
    return vec4<f32>(
        -0.5 * f3 + f2 - 0.5 * f,
         1.5 * f3 - 2.5 * f2 + 1.0,
        -1.5 * f3 + 2.0 * f2 + 0.5 * f,
         0.5 * f3 - 0.5 * f2,
    );
}

// Scale-adaptive 4x4 Catmull-Rom bicubic sample of a 2D texture at normalized UV.
// When downscaling (src_per_dst > 1), widens tap spacing to match Skia's bicubic filter footprint.
fn sample_bicubic_r(tex: texture_2d<f32>, uv: vec2<f32>, dims: vec2<f32>, scale_step: vec2<f32>) -> f32 {
    let coord = uv * dims - vec2<f32>(0.5);
    let base = floor(coord);
    let f = coord - base;
    let wx = catmull_rom_weights(f.x);
    let wy = catmull_rom_weights(f.y);
    let inv = vec2<f32>(1.0) / dims;
    let mn = vec2<f32>(0.5) * inv;
    let mx = vec2<f32>(1.0) - mn;
    var acc = 0.0;
    for (var j = 0; j < 4; j++) {
        let oy = (f32(j) - 1.0) * scale_step.y;
        var row = 0.0;
        for (var i = 0; i < 4; i++) {
            let ox = (f32(i) - 1.0) * scale_step.x;
            let p = clamp((base + vec2<f32>(ox, oy) + vec2<f32>(0.5)) * inv, mn, mx);
            row += textureSampleLevel(tex, vh_samp, p, 0.0).r * wx[i];
        }
        acc += row * wy[j];
    }
    return clamp(acc, 0.0, 1.0);
}

fn sample_bicubic_rg(tex: texture_2d<f32>, uv: vec2<f32>, dims: vec2<f32>, scale_step: vec2<f32>) -> vec2<f32> {
    let coord = uv * dims - vec2<f32>(0.5);
    let base = floor(coord);
    let f = coord - base;
    let wx = catmull_rom_weights(f.x);
    let wy = catmull_rom_weights(f.y);
    let inv = vec2<f32>(1.0) / dims;
    let mn = vec2<f32>(0.5) * inv;
    let mx = vec2<f32>(1.0) - mn;
    var acc = vec2<f32>(0.0);
    for (var j = 0; j < 4; j++) {
        let oy = (f32(j) - 1.0) * scale_step.y;
        var row = vec2<f32>(0.0);
        for (var i = 0; i < 4; i++) {
            let ox = (f32(i) - 1.0) * scale_step.x;
            let p = clamp((base + vec2<f32>(ox, oy) + vec2<f32>(0.5)) * inv, mn, mx);
            row += textureSampleLevel(tex, vh_samp, p, 0.0).rg * wx[i];
        }
        acc += row * wy[j];
    }
    return clamp(acc, vec2<f32>(0.0), vec2<f32>(1.0));
}

fn lut17_at(tbl: array<vec4<f32>, 5>, idx: i32) -> f32 {
    let v = tbl[idx >> 2];
    let lane = idx & 3;
    if (lane == 0) { return v.x; }
    if (lane == 1) { return v.y; }
    if (lane == 2) { return v.z; }
    return v.w;
}

// W3C SVG Filter Effects 1.0 feComponentTransfer type="table" (N=16 intervals, 17 entries).
fn apply_lut17(tbl: array<vec4<f32>, 5>, c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x >= 1.0) {
        return tbl[4].x;
    }
    let scaled = x * 16.0;
    let k = i32(floor(scaled));
    let t = scaled - f32(k);
    return mix(lut17_at(tbl, k), lut17_at(tbl, k + 1), t);
}

fn fast_erf_v2(x: vec2<f32>) -> vec2<f32> {
    let s = sign(x);
    let a = abs(x);
    let y = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    let y2 = y * y;
    return s - s / (y2 * y2);
}

// Analytic 2D Gaussian-blurred rounded-box shadow coverage (Evan Wallace / Skia-matched).
fn rounded_box_shadow_cov(p: vec2<f32>, half_size: vec2<f32>, corner: f32, blur_px: f32) -> f32 {
    if (half_size.x <= 0.0 || half_size.y <= 0.0) {
        return 0.0;
    }
    let r = clamp(corner, 0.0, min(half_size.x, half_size.y));
    let sigma = blur_px * 0.5;
    if (sigma < 0.25) {
        let d = abs(p) - half_size + vec2<f32>(r);
        let sd = length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - r;
        return 1.0 - smoothstep(-0.5, 0.5, sd);
    }
    let lo = max(-half_size.y, p.y - 3.0 * sigma);
    let hi = min(half_size.y, p.y + 3.0 * sigma);
    if (hi <= lo) {
        return 0.0;
    }
    let inv_s2 = 1.0 / (sigma * 1.41421356);
    let inv_2s2 = 0.5 / (sigma * sigma);
    let norm_y = 0.39894228 / sigma; // 1 / sqrt(2 * pi) / sigma
    let steps = 8;
    let dy_step = (hi - lo) / f32(steps);
    var acc = 0.0;
    for (var i = 0; i < steps; i++) {
        let y = lo + (f32(i) + 0.5) * dy_step;
        let cy = max(abs(y) - (half_size.y - r), 0.0);
        let hx = (half_size.x - r) + sqrt(max(r * r - cy * cy, 0.0));
        let e = fast_erf_v2(vec2<f32>(p.x + hx, p.x - hx) * inv_s2);
        let cov_x = 0.5 * (e.x - e.y);
        let dy = y - p.y;
        let wy = exp(-dy * dy * inv_2s2) * norm_y * dy_step;
        acc += cov_x * wy;
    }
    return clamp(acc, 0.0, 1.0);
}

@fragment
fn vh_fs(v: VhOut) -> @location(0) vec4<f32> {
    let half_box = VH.box_rect.zw * 0.5;
    let local = v.canvas_px - (VH.box_rect.xy + half_box);
    let r = min(VH.params.x, min(half_box.x, half_box.y));
    let d_box = abs(local) - half_box + vec2<f32>(r);
    let sd = length(max(d_box, vec2<f32>(0.0))) + min(max(d_box.x, d_box.y), 0.0) - r;
    let mask = select(
        select(0.0, 1.0, abs(local.x) <= half_box.x && abs(local.y) <= half_box.y),
        1.0 - smoothstep(-0.5, 0.5, sd),
        r > 0.0,
    );

    let has_shadow = VH.shadow_rgba.a > 0.0001;
    let video_opaque = mask * VH.params.z >= 0.999;
    if (mask <= 0.0 && !has_shadow) {
        discard;
    }

    var sh_pm = vec4<f32>(0.0);
    if (has_shadow && !video_opaque) {
        let spread = VH.shadow_geom.w;
        let sh_half = max(half_box + vec2<f32>(spread), vec2<f32>(0.0));
        let sh_r = select(0.0, max(0.0, r + spread), r > 0.0);
        let sh_cov = rounded_box_shadow_cov(local - VH.shadow_geom.xy, sh_half, sh_r, VH.shadow_geom.z);
        let sh_a = sh_cov * VH.shadow_rgba.a;
        sh_pm = vec4<f32>(VH.shadow_rgba.rgb * sh_a, sh_a);
    }

    if (mask <= 0.0) {
        if (sh_pm.a <= 0.0001) {
            discard;
        }
        return sh_pm;
    }

    var video_pm = vec4<f32>(0.0);
    var uv = (v.canvas_px - VH.img_rect.xy) / max(VH.img_rect.zw, vec2<f32>(1e-4));
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        video_pm = vec4<f32>(0.0, 0.0, 0.0, mask * VH.params.z);
    } else {
        if (VH.params.y > 0.5) {
            uv.x = 1.0 - uv.x;
        }

        let y_dims = VH.canvas_and_src.zw;
        let src_per_dst = y_dims / max(VH.img_rect.zw, vec2<f32>(1.0));
        var y_raw: f32;
        var cbcr_raw: vec2<f32>;
        // Fast bilinear when near 1:1 (2 fetches instead of 32); 4x4 Catmull-Rom bicubic when downscaling!
        if (src_per_dst.x <= 1.2 && src_per_dst.y <= 1.2) {
            y_raw = textureSampleLevel(vh_y, vh_samp, uv, 0.0).r;
            cbcr_raw = textureSampleLevel(vh_uv, vh_samp, uv, 0.0).rg;
        } else {
            let uv_dims = max(y_dims * 0.5, vec2<f32>(1.0));
            let y_step = max(vec2<f32>(1.0), src_per_dst * 0.5);
            let uv_step = max(vec2<f32>(1.0), src_per_dst * 0.25);
            y_raw = sample_bicubic_r(vh_y, uv, y_dims, y_step);
            cbcr_raw = sample_bicubic_rg(vh_uv, uv, uv_dims, uv_step);
        }

        // Exact BT.709 limited-range NV12 -> sRGB (matching shader.wgsl & export.rs)
        let y = (y_raw * 255.0 - 16.0) / 219.0;
        let cbcr = (cbcr_raw * 255.0 - vec2<f32>(128.0)) / 224.0;
        var rgb = clamp(vec3<f32>(
            y + 1.5748 * cbcr.y,
            y - 0.1873 * cbcr.x - 0.4681 * cbcr.y,
            y + 1.8556 * cbcr.x,
        ), vec3<f32>(0.0), vec3<f32>(1.0));

        if (VH.params.w > 0.5) {
            rgb = vec3<f32>(
                apply_lut17(VH.lut_r, rgb.r),
                apply_lut17(VH.lut_g, rgb.g),
                apply_lut17(VH.lut_b, rgb.b),
            );
        }
        let a = mask * VH.params.z;
        video_pm = vec4<f32>(rgb * a, a);
    }

    // Optional analytic inset ring (source-over video, clipped inside box_rect)
    let ring_w = VH.ring_extra.x;
    if (ring_w > 0.0 && VH.ring_rgba.a > 0.0001) {
        let ring_cov = mask * smoothstep(-ring_w - 0.5, -ring_w + 0.5, sd);
        let ra = ring_cov * VH.ring_rgba.a;
        let ring_pm = vec4<f32>(VH.ring_rgba.rgb * ra, ra);
        video_pm = ring_pm + video_pm * (1.0 - ring_pm.a);
    }

    return video_pm + sh_pm * (1.0 - video_pm.a);
}

// ---------------------------------------------------------------------------
// 2. AtlasLayerDraw shader (2D affine transform, CSS clip_inset, clamped blur)
// ---------------------------------------------------------------------------
struct AtlasLayerUniform {
    // [sx, sy, sw, sh] in atlas pixels
    src_rect: vec4<f32>,
    // [dx, dy, dw, dh] in canvas pixels (untransformed)
    dst_rect: vec4<f32>,
    // 2D affine [a, b, c, d]: x' = a*x + c*y + tx, y' = b*x + d*y + ty
    xf_abcd: vec4<f32>,
    // [tx, ty, canvas_w, canvas_h]
    xf_txty_canvas: vec4<f32>,
    // [top, right, bottom, left] in element-local pixels (or negative when disabled)
    clip_inset: vec4<f32>,
    // [opacity, blur_px, atlas_w, atlas_h]
    params: vec4<f32>,
    // Optional canvas-space rounded-rect clip [x, y, w, h] (w <= 0 when disabled)
    clip_rect: vec4<f32>,
    // Optional canvas-space radial-gradient mask [cx, cy, rx, ry] (rx <= 0 when disabled)
    mask_radial_geom: vec4<f32>,
    // [mask_stop0, mask_stop1, clip_rect_radius, 0.0]
    mask_radial_stops: vec4<f32>,
};

@group(0) @binding(0) var<uniform> AL: AtlasLayerUniform;
@group(1) @binding(0) var al_tex: texture_2d<f32>;
@group(1) @binding(1) var al_samp: sampler;

struct AlOut {
    @builtin(position) pos: vec4<f32>,
    // Local pixel position inside dst_rect [0..dw, 0..dh] (can extend slightly outside when blurred)
    @location(0) local_px: vec2<f32>,
};

const MAX_SEPARABLE_BLUR_RADIUS: i32 = 75;

fn gaussian_blur_pad(blur_px: f32) -> f32 {
    let sigma = clamp(blur_px, 0.0, 50.0);
    return select(0.0, ceil(sigma * 3.0), sigma > 0.0);
}

@vertex
fn al_vs(@builtin(vertex_index) vi: u32) -> AlOut {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let pad = gaussian_blur_pad(AL.params.y);
    let local = corner * (AL.dst_rect.zw + vec2<f32>(pad * 2.0)) - vec2<f32>(pad);
    let p = AL.dst_rect.xy + local;
    let q = vec2<f32>(
        AL.xf_abcd.x * p.x + AL.xf_abcd.z * p.y + AL.xf_txty_canvas.x,
        AL.xf_abcd.y * p.x + AL.xf_abcd.w * p.y + AL.xf_txty_canvas.y,
    );
    let ndc = vec2<f32>(
        q.x / AL.xf_txty_canvas.z * 2.0 - 1.0,
        1.0 - q.y / AL.xf_txty_canvas.w * 2.0,
    );
    var out: AlOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = local;
    return out;
}

fn sample_atlas_clamped(norm_uv: vec2<f32>) -> vec4<f32> {
    if (norm_uv.x < 0.0 || norm_uv.x > 1.0 || norm_uv.y < 0.0 || norm_uv.y > 1.0) {
        return vec4<f32>(0.0);
    }
    let inv = vec2<f32>(1.0) / max(AL.params.zw, vec2<f32>(1.0));
    let uv_min = (AL.src_rect.xy + vec2<f32>(0.5)) * inv;
    let uv_max = (AL.src_rect.xy + AL.src_rect.zw - vec2<f32>(0.5)) * inv;
    let uv = clamp((AL.src_rect.xy + norm_uv * AL.src_rect.zw) * inv, uv_min, max(uv_min, uv_max));
    return textureSampleLevel(al_tex, al_samp, uv, 0.0);
}

fn canvas_clip_and_mask_alpha(canvas_px: vec2<f32>) -> f32 {
    var a = 1.0;
    if (AL.clip_rect.z > 0.0) {
        let half_c = AL.clip_rect.zw * 0.5;
        let cl = canvas_px - (AL.clip_rect.xy + half_c);
        let cr = min(AL.mask_radial_stops.z, min(half_c.x, half_c.y));
        if (cr > 0.0) {
            let cd = abs(cl) - half_c + vec2<f32>(cr);
            let csd = length(max(cd, vec2<f32>(0.0))) + min(max(cd.x, cd.y), 0.0) - cr;
            a *= (1.0 - smoothstep(-0.5, 0.5, csd));
        } else if (abs(cl.x) > half_c.x || abs(cl.y) > half_c.y) {
            return 0.0;
        }
    }
    if (AL.mask_radial_geom.z > 0.0) {
        let md = (canvas_px - AL.mask_radial_geom.xy) / AL.mask_radial_geom.zw;
        let dist = length(md);
        let s0 = AL.mask_radial_stops.x;
        let s1 = AL.mask_radial_stops.y;
        let t = clamp((dist - s0) / max(s1 - s0, 1e-5), 0.0, 1.0);
        a *= (1.0 - t);
    }
    return a;
}

@fragment
fn al_fs(v: AlOut) -> @location(0) vec4<f32> {
    // CSS clip-path: inset(top, right, bottom, left) in element-local pixels.
    if (AL.clip_inset.x >= 0.0) {
        if (v.local_px.y < AL.clip_inset.x ||
            v.local_px.x > AL.dst_rect.z - AL.clip_inset.y ||
            v.local_px.y > AL.dst_rect.w - AL.clip_inset.z ||
            v.local_px.x < AL.clip_inset.w) {
            discard;
        }
    }
    let extra_a = canvas_clip_and_mask_alpha(v.pos.xy);
    if (extra_a <= 0.0001) {
        discard;
    }
    let inv_dst = vec2<f32>(1.0) / max(AL.dst_rect.zw, vec2<f32>(1e-4));
    let norm_uv = v.local_px * inv_dst;
    let sigma = clamp(AL.params.y, 0.0, 50.0);
    var c: vec4<f32>;
    if (sigma > 0.0) {
        // Small-radius exact Gaussian (blur_px <= 0.5 handled here; larger radii use 2-pass separable).
        let inv_2s2 = 0.5 / max(sigma * sigma, 1e-4);
        var acc = vec4<f32>(0.0);
        var w_sum = 0.0;
        for (var j = -2; j <= 2; j++) {
            let fy = f32(j);
            for (var i = -2; i <= 2; i++) {
                let fx = f32(i);
                let w = exp(-(fx * fx + fy * fy) * inv_2s2);
                acc += sample_atlas_clamped(norm_uv + vec2<f32>(fx, fy) * inv_dst) * w;
                w_sum += w;
            }
        }
        c = acc / max(w_sum, 1e-6);
    } else {
        c = sample_atlas_clamped(norm_uv);
    }
    return c * (AL.params.x * extra_a);
}

// ---------------------------------------------------------------------------
// 2b. Separable 2-Pass True Gaussian Blur for AtlasLayerDraw (blur_px > 0.5)
// ---------------------------------------------------------------------------
// Pass 1 (Horizontal): renders element-local [0..sub_w, 0..sub_h] into `blur_scratch`.
// Uniform packing for Pass 1:
//   src_rect       = atlas [sx, sy, sw, sh]
//   dst_rect       = [0, 0, dw, dh]
//   xf_abcd        = [pad, scratch_sub_w, scratch_sub_h, 0]
//   xf_txty_canvas = [0, 0, scratch_tex_w, scratch_tex_h]
//   params         = [1.0, blur_px, atlas_w, atlas_h]
@vertex
fn al_blur_h_vs(@builtin(vertex_index) vi: u32) -> AlOut {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let sub_size = AL.xf_abcd.yz;
    let tex_size = max(AL.xf_txty_canvas.zw, vec2<f32>(1.0));
    let px = corner * sub_size;
    let ndc = vec2<f32>(
        px.x / tex_size.x * 2.0 - 1.0,
        1.0 - px.y / tex_size.y * 2.0,
    );
    var out: AlOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = px - vec2<f32>(AL.xf_abcd.x);
    return out;
}

@fragment
fn al_blur_h_fs(v: AlOut) -> @location(0) vec4<f32> {
    let inv_dst = vec2<f32>(1.0) / max(AL.dst_rect.zw, vec2<f32>(1e-4));
    let norm_uv = v.local_px * inv_dst;
    if (norm_uv.y < 0.0 || norm_uv.y > 1.0) {
        return vec4<f32>(0.0);
    }
    let sigma = clamp(AL.params.y, 0.05, 50.0);
    let support = ceil(sigma * 3.0);
    let radius = min(i32(support), MAX_SEPARABLE_BLUR_RADIUS);
    let step_px = support / max(f32(radius), 1.0);
    let inv_2s2 = 0.5 / (sigma * sigma);

    var acc = vec4<f32>(0.0);
    var w_sum = 0.0;
    for (var k = -radius; k <= radius; k++) {
        let dx = f32(k) * step_px;
        let w = exp(-(dx * dx) * inv_2s2);
        acc += sample_atlas_clamped(vec2<f32>(norm_uv.x + dx * inv_dst.x, norm_uv.y)) * w;
        w_sum += w;
    }
    return acc / max(w_sum, 1e-6);
}

// Pass 2 (Vertical + Affine Transform + Clip Inset + Opacity -> canvas target).
// Uses `al_vs` for vertex transform. Uniform packing for Pass 2:
//   src_rect       = [0, 0, scratch_sub_w, scratch_sub_h]
//   dst_rect       = layer.dst_rect [dx, dy, dw, dh]
//   xf_abcd        = layer transform [a, b, c, d]
//   xf_txty_canvas = [tx, ty, canvas_w, canvas_h]
//   clip_inset     = layer.clip_inset (or [-1; 4])
//   params         = [opacity, blur_px, scratch_tex_w, scratch_tex_h]
@fragment
fn al_blur_v_fs(v: AlOut) -> @location(0) vec4<f32> {
    if (AL.clip_inset.x >= 0.0) {
        if (v.local_px.y < AL.clip_inset.x ||
            v.local_px.x > AL.dst_rect.z - AL.clip_inset.y ||
            v.local_px.y > AL.dst_rect.w - AL.clip_inset.z ||
            v.local_px.x < AL.clip_inset.w) {
            discard;
        }
    }
    let extra_a = canvas_clip_and_mask_alpha(v.pos.xy);
    if (extra_a <= 0.0001) {
        discard;
    }
    let sigma = clamp(AL.params.y, 0.05, 50.0);
    let support = ceil(sigma * 3.0);
    let radius = min(i32(support), MAX_SEPARABLE_BLUR_RADIUS);
    let step_px = support / max(f32(radius), 1.0);
    let inv_2s2 = 0.5 / (sigma * sigma);

    let sub_size = AL.src_rect.zw;
    let inv_tex = vec2<f32>(1.0) / max(AL.params.zw, vec2<f32>(1.0));
    let scratch_px = v.local_px + vec2<f32>(support);
    if (scratch_px.x < 0.0 || scratch_px.x > sub_size.x) {
        return vec4<f32>(0.0);
    }
    let u_min = 0.5 * inv_tex.x;
    let u_max = max(0.5, sub_size.x - 0.5) * inv_tex.x;
    let v_min = 0.5 * inv_tex.y;
    let v_max = max(0.5, sub_size.y - 0.5) * inv_tex.y;
    let u = clamp(scratch_px.x * inv_tex.x, u_min, max(u_min, u_max));

    var acc = vec4<f32>(0.0);
    var w_sum = 0.0;
    for (var k = -radius; k <= radius; k++) {
        let dy = f32(k) * step_px;
        let w = exp(-(dy * dy) * inv_2s2);
        let sy = scratch_px.y + dy;
        if (sy >= 0.0 && sy <= sub_size.y) {
            let vc = clamp(sy * inv_tex.y, v_min, max(v_min, v_max));
            acc += textureSampleLevel(al_tex, al_samp, vec2<f32>(u, vc), 0.0) * w;
        }
        w_sum += w;
    }
    return (acc / max(w_sum, 1e-6)) * (AL.params.x * extra_a);
}

// ---------------------------------------------------------------------------
// 3. Fast V1 Camera / Simple Overlay Shader (pooled uniform ring, zero churn)
// ---------------------------------------------------------------------------
struct SimpleLayerUniform {
    center_size: vec4<f32>,   // [cx, cy, sx, sy]
    crop: vec4<f32>,          // [left, top, right, bottom] fractions
    canvas_rot_flip: vec4<f32>, // [cw, ch, rot_rad, flip_x]
    rad_op_nv12_sl: vec4<f32>,  // [radius_px, opacity, is_nv12, has_sliders]
    s0: vec4<f32>,            // [exposure, gamma, brightness, contrast]
    s1: vec4<f32>,            // [highlights, shadows, temperature, tint]
    s2: vec4<f32>,            // [saturation, vibrance, 0, 0]
    uv_x: vec4<f32>,          // layer UV to source UV of a stabilized video, first row; w turns it on
    uv_y: vec4<f32>,          // second row
};

@group(0) @binding(0) var<uniform> SL: SimpleLayerUniform;
@group(1) @binding(0) var sl_a: texture_2d<f32>;
@group(1) @binding(1) var sl_b: texture_2d<f32>;
@group(1) @binding(2) var sl_samp: sampler;

struct SlOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
};

@vertex
fn sl_vs(@builtin(vertex_index) vi: u32) -> SlOut {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let uv = mix(SL.crop.xy, vec2<f32>(1.0) - SL.crop.zw, corner);
    let size = SL.center_size.zw;
    var p = (uv - vec2<f32>(0.5)) * size;
    let box_center = (mix(SL.crop.xy, vec2<f32>(1.0) - SL.crop.zw, vec2<f32>(0.5)) - vec2<f32>(0.5)) * size;
    var out: SlOut;
    out.local = p - box_center;
    if (SL.canvas_rot_flip.w > 0.5) {
        p.x = -p.x;
    }
    let c = cos(SL.canvas_rot_flip.z);
    let s = sin(SL.canvas_rot_flip.z);
    let q = vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c) + SL.center_size.xy;
    out.pos = vec4<f32>(q.x / SL.canvas_rot_flip.x * 2.0 - 1.0, 1.0 - q.y / SL.canvas_rot_flip.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

fn sl_ramp(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn sl_sliders(c0: vec3<f32>) -> vec3<f32> {
    var c = c0 * exp2(SL.s0.x);
    c = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / SL.s0.y));
    c = c + vec3<f32>(SL.s0.z / 100.0);
    c = (c - vec3<f32>(0.5)) * (SL.s0.w / 100.0 + 1.0) + vec3<f32>(0.5);
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    let d = mx - mn;
    let sat = select(0.0, d / mx, mx > 0.0);
    let s1 = clamp(sat * (SL.s2.x / 100.0 + 1.0), 0.0, 1.0);
    let s2 = clamp(s1 * (1.0 + (SL.s2.y / 100.0) * (1.0 - sat)), 0.0, 1.0);
    if (d > 0.0 && mx > 0.0) {
        let gray = mx * (1.0 - s2);
        c = vec3<f32>(gray) + (c - vec3<f32>(gray)) * (s2 / sat);
    }
    let l = clamp(dot(c, vec3<f32>(0.299, 0.587, 0.114)), 0.0, 1.0);
    let h = SL.s1.x / 100.0;
    let sh = SL.s1.y / 100.0;
    let hw = sl_ramp(0.3, 1.0, l);
    let sw = 1.0 - sl_ramp(0.0, 0.6, l);
    let hs = select(h * 0.4 * l, h * 0.7 * (1.0 - l), h > 0.0);
    let ss = select(sh * 0.8 * l, sh * 0.35 * (1.0 - l) * sl_ramp(0.0, 0.25, l), sh > 0.0);
    c = c + vec3<f32>(hw * hs + sw * ss);
    let t = SL.s1.z / 100.0;
    let k = SL.s1.w / 100.0;
    c = c + vec3<f32>(0.1 * t - 0.05 * k, 0.1 * k, -0.1 * t - 0.05 * k);
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn sl_fs(v: SlOut) -> @location(0) vec4<f32> {
    var c: vec4<f32>;
    // The similarity case of `stabilized_uv` in shader.wgsl.
    var uv = v.uv;
    if (SL.uv_x.w > 0.5) {
        uv = vec2<f32>(dot(SL.uv_x.xyz, vec3<f32>(v.uv, 1.0)), dot(SL.uv_y.xyz, vec3<f32>(v.uv, 1.0)));
    }
    if (SL.rad_op_nv12_sl.z > 0.5) {
        let y = (textureSampleLevel(sl_a, sl_samp, uv, 0.0).r * 255.0 - 16.0) / 219.0;
        let cbcr = (textureSampleLevel(sl_b, sl_samp, uv, 0.0).rg * 255.0 - vec2<f32>(128.0)) / 224.0;
        let rgb = clamp(vec3<f32>(
            y + 1.5748 * cbcr.y,
            y - 0.1873 * cbcr.x - 0.4681 * cbcr.y,
            y + 1.8556 * cbcr.x,
        ), vec3<f32>(0.0), vec3<f32>(1.0));
        c = vec4<f32>(rgb, 1.0);
    } else {
        c = textureSampleLevel(sl_a, sl_samp, uv, 0.0);
    }
    var rgb = select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0);
    if (SL.rad_op_nv12_sl.w > 0.5) {
        rgb = sl_sliders(rgb);
    }
    var a = c.a;
    let half = SL.center_size.zw * (vec2<f32>(1.0) - SL.crop.xy - SL.crop.zw) * 0.5;
    let r = min(SL.rad_op_nv12_sl.x, min(half.x, half.y));
    if (r > 0.0) {
        let d = abs(v.local) - half + vec2<f32>(r);
        let sd = length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - r;
        a = a * (1.0 - smoothstep(0.0, 1.0, sd));
    }
    a *= SL.rad_op_nv12_sl.y;
    return vec4<f32>(rgb * a, a);
}

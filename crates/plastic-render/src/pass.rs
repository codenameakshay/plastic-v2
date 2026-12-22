//! Full-frame passes over everything drawn beneath them: the reference editor shader items (GLSL ES 3.00)
//! and effect adjustments.

use plastic_core::model::{Content, Project, ShaderItem};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use wgpu::{BindingType, BufferBindingType, SamplerBindingType, TextureSampleType, TextureViewDimension};
use wgpu::naga::{self, ShaderStage, Span, front::glsl, valid::ValidationFlags};
use wgpu::wgc::validation::{BindingLayoutSource, Interface, ShaderStageForValidation, StageError, StageIo};

pub(crate) const SHADER_ENTRY: &str = "main";
pub(crate) const SHADER_TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SHADER_TEXTURE: BindingType = BindingType::Texture {
    sample_type: TextureSampleType::Float { filterable: true },
    view_dimension: TextureViewDimension::D2,
    multisampled: false,
};
const SHADER_UNIFORM: BindingType = BindingType::Buffer {
    ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None,
};
const fn shader_binding(binding: u32, ty: BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None }
}
pub(crate) const SHADER_LAYOUT: [wgpu::BindGroupLayoutEntry; 5] = [
    shader_binding(0, SHADER_TEXTURE),
    shader_binding(1, BindingType::Sampler(SamplerBindingType::Filtering)),
    shader_binding(2, SHADER_TEXTURE),
    shader_binding(3, SHADER_UNIFORM),
    shader_binding(4, SHADER_TEXTURE),
];
pub(crate) const SHADER_HEADER_FLOATS: usize = 8;

/// A reference-editor shader placement, ready to draw.
#[derive(Clone, Copy)]
pub struct ShaderPass<'a> {
    /// The user's GLSL ES 3.00 fragment source (writes `fragColor`).
    pub source: &'a str,
    /// float / vec2 / vec3 / vec4 uniforms by name.
    pub params: &'a BTreeMap<String, Vec<f32>>,
    pub time: f32,
    pub duration: f32,
    /// clamp(amount) × fade ramps; 0 shows only what is beneath.
    pub weight: f32,
    /// 0 all, 1 subject, 2 background, masked by `matte`.
    pub region: u32,
    /// Person matte in GL row order (bottom row first), 0..255, from a cutout of the video beneath; None = no matte yet.
    pub matte: Option<(u32, u32, &'a [u8])>,
}

fn words(source: &str) -> impl Iterator<Item = &str> {
    source.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
}

impl ShaderPass<'_> {
    pub(crate) fn needs_matte(&self) -> bool {
        self.region != 0 || words(self.source).any(|word| matches!(word, "u_matte" | "u_hasMatte"))
    }
}

/// Effect adjustment parameters (the reference editor's fixed-order effect pass).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effects {
    pub grain: Option<(f32, f32, bool)>,
    pub vignette: Option<(f32, f32, f32)>,
    pub scanlines: Option<(f32, f32)>,
    pub halation: Option<(f32, f32, f32)>,
    pub paper: Option<PaperCutout>,
    pub tile_shift: Option<TileShift>,
    /// Timeline seconds (drives the grain seed at 24 steps per second).
    pub time: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileShift {
    pub tiles: f32,
    pub shift: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperCutout {
    pub intensity: f32,
    pub roughness: f32,
    pub tile: TileShift,
    pub progress: f32,
}

impl Effects {
    /// Reads the reference editor `effects[]` entries; unknown types are ignored.
    pub fn from_json(list: &[serde_json::Value], time: f32) -> Effects {
        Self::parse(list, time, None)
    }

    /// Supply clip-relative time for the Paper Cutout entrance and exit ramps.
    pub fn from_placement(list: &[serde_json::Value], time: f32, local: f32, duration: f32) -> Effects {
        Self::parse(list, time, Some((local, duration)))
    }

    fn parse(list: &[serde_json::Value], time: f32, timing: Option<(f32, f32)>) -> Effects {
        let mut e = Effects { time, ..Default::default() };
        let num = |v: &serde_json::Value, k: &str, d: f32| v.get(k).and_then(|x| x.as_f64()).map_or(d, |x| x as f32);
        let tiles = |v: &serde_json::Value| TileShift {
            tiles: num(v, "tiles", 4.0).round().clamp(3.0, 7.0),
            shift: num(v, "shift", 0.07).clamp(0.0, 0.1),
        };
        for v in list {
            match v.get("type").and_then(|t| t.as_str()) {
                Some("grain") => e.grain = Some((num(v, "intensity", 0.0), num(v, "size", 1.0).max(1.0), v.get("monochrome").and_then(|b| b.as_bool()).unwrap_or(true))),
                Some("vignette") => e.vignette = Some((num(v, "intensity", 0.0), num(v, "radius", 0.5), num(v, "softness", 0.4))),
                Some("scanlines") => e.scanlines = Some((num(v, "intensity", 0.0), num(v, "count", 1.0).max(1.0))),
                Some("halation") => e.halation = Some((num(v, "intensity", 0.0), num(v, "threshold", 0.6), num(v, "radius", 8.0))),
                Some("tile-shift") => e.tile_shift = Some(tiles(v)),
                Some("paper-cutout") => {
                    let mut progress = num(v, "animationProgress", 1.0).clamp(0.0, 1.0);
                    if let Some((local, duration)) = timing
                        && v.get("animate").and_then(|b| b.as_bool()).unwrap_or(true)
                    {
                        let duration = duration.max(0.0);
                        if duration > 0.0 {
                            let mut entry = num(v, "entryDuration", 0.8).max(0.0).min(duration);
                            let mut exit = num(v, "exitDuration", 0.6).max(0.0).min(duration);
                            if entry + exit > duration {
                                let scale = duration / (entry + exit);
                                entry *= scale;
                                exit *= scale;
                            }
                            let into = if entry > 0.0 { (local / entry).clamp(0.0, 1.0) } else { 1.0 };
                            let out = if exit > 0.0 { ((duration - local) / exit).clamp(0.0, 1.0) } else { 1.0 };
                            progress *= into.min(out);
                        }
                    }
                    e.paper = Some(PaperCutout {
                        intensity: num(v, "intensity", 1.0).clamp(0.0, 1.0),
                        roughness: num(v, "roughness", 0.82).clamp(0.0, 1.0),
                        tile: tiles(v),
                        progress,
                    });
                }
                _ => {}
            }
        }
        e
    }

    pub fn uniform(&self) -> [f32; 24] {
        let (gi, gs, gm) = self.grain.unwrap_or((0.0, 1.0, true));
        let (vi, vr, vs) = self.vignette.unwrap_or((0.0, 0.5, 0.4));
        let (si, sc) = self.scanlines.unwrap_or((0.0, 1.0));
        let (hi, ht, hr) = self.halation.unwrap_or((0.0, 0.6, 8.0));
        let paper = self.paper.map_or([0.0; 4], |p| [p.intensity, p.roughness, p.tile.tiles, p.tile.shift]);
        let shift = self.tile_shift.map_or([0.0; 2], |t| [t.tiles, t.shift]);
        [
            gi, gs, if gm { 1.0 } else { 0.0 }, (self.time * 24.0).floor(),
            vi, vr, vs, 0.0, si, sc, 0.0, 0.0, hi, ht, hr, 0.0,
            paper[0], paper[1], paper[2], paper[3],
            self.paper.map_or(0.0, |p| p.progress), shift[0], shift[1], 0.0,
        ]
    }
}

#[derive(Clone, Copy)]
pub enum Post<'a> {
    Shader(ShaderPass<'a>),
    Effects(Effects),
}

/// Vertex stage shared by every pass: a fullscreen triangle with GL-style `v_uv` (0,0 bottom-left).
pub const PASS_VS: &str = r#"
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: VOut;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = p;
    return o;
}
"#;

/// Copies the canvas into the backdrop flipped vertically, so GL-style `v_uv` samples it upright.
pub const FLIP_FS: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    return textureLoad(src, vec2<i32>(i32(pos.x), size.y - 1 - i32(pos.y)), 0);
}
"#;

/// Writes the canvas as NV12 bytes into an R8 target of height `h + h / 2`: BT.709 limited-range luma
/// rows, then rows of interleaved U and V, each the mean of its 2x2 block.
pub const NV12_FS: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
fn rgb(p: vec2<i32>) -> vec3<f32> { return textureLoad(src, p, 0).rgb; }
fn luma(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)); }
@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    let x = i32(pos.x);
    let y = i32(pos.y);
    if (y < size.y) {
        return vec4<f32>((16.0 + 219.0 * luma(rgb(vec2<i32>(x, y)))) / 255.0, 0.0, 0.0, 1.0);
    }
    let b = vec2<i32>(x - (x & 1), (y - size.y) * 2);
    let c = (rgb(b) + rgb(b + vec2<i32>(1, 0)) + rgb(b + vec2<i32>(0, 1)) + rgb(b + vec2<i32>(1, 1))) * 0.25;
    let chroma = select((c.b - luma(c)) / 1.8556, (c.r - luma(c)) / 1.5748, (x & 1) == 1);
    return vec4<f32>((128.0 + 224.0 * chroma) / 255.0, 0.0, 0.0, 1.0);
}
"#;

/// Writes the HDR canvas (working space: BT.709 primaries, 2.4 gamma, 1.0 = 203-nit reference white) as
/// P010 into an R16 target of height `h + h / 2`: BT.2020 HLG limited-range 10-bit luma rows, then rows of
/// interleaved Cb and Cr, each the mean of its 2x2 block. Each value is `code * 64 / 65535`, so the R16
/// bytes are exact P010 samples. Reference white lands on HLG 75% (code 721).
pub const P010_FS: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
fn hlg_oetf(s: f32) -> f32 {
    return select(0.17883277 * log(max(12.0 * s - 0.28466892, 1e-6)) + 0.55991073, sqrt(3.0 * max(s, 0.0)), s <= 1.0 / 12.0);
}
fn hlg(p: vec2<i32>) -> vec3<f32> {
    let w = textureLoad(src, p, 0).rgb;
    let lin = sign(w) * pow(abs(w), vec3<f32>(2.4)) * 0.203;
    let m = mat3x3<f32>(
        vec3<f32>(0.627404, 0.329283, 0.043313),
        vec3<f32>(0.069097, 0.919540, 0.011362),
        vec3<f32>(0.016391, 0.088013, 0.895595),
    );
    let d = clamp(lin * m, vec3<f32>(0.0), vec3<f32>(1.0));
    let yd = dot(d, vec3<f32>(0.2627, 0.6780, 0.0593));
    let s0 = d * pow(max(yd, 1e-7), -1.0 / 6.0);
    let s = s0 / max(1.0, max(s0.r, max(s0.g, s0.b)));
    return clamp(vec3<f32>(hlg_oetf(s.r), hlg_oetf(s.g), hlg_oetf(s.b)), vec3<f32>(0.0), vec3<f32>(1.0));
}
fn luma(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.2627, 0.6780, 0.0593)); }
fn code(v: f32, lo: f32, hi: f32) -> vec4<f32> { return vec4<f32>(clamp(round(v), lo, hi) * 64.0 / 65535.0, 0.0, 0.0, 1.0); }
@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    let x = i32(pos.x);
    let y = i32(pos.y);
    if (y < size.y) {
        return code(64.0 + 876.0 * luma(hlg(vec2<i32>(x, y))), 64.0, 940.0);
    }
    let b = vec2<i32>(x - (x & 1), (y - size.y) * 2);
    let c = (hlg(b) + hlg(b + vec2<i32>(1, 0)) + hlg(b + vec2<i32>(0, 1)) + hlg(b + vec2<i32>(1, 1))) * 0.25;
    let chroma = select((c.b - luma(c)) / 1.8814, (c.r - luma(c)) / 1.4746, (x & 1) == 1);
    return code(512.0 + 896.0 * chroma, 64.0, 960.0);
}
"#;

/// Convert a composited subject plane to the opaque grayscale GL matte texture.
pub const MATTE_FLIP_FS: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    let matte = textureLoad(src, vec2<i32>(i32(pos.x), size.y - 1 - i32(pos.y)), 0).a;
    return vec4<f32>(vec3<f32>(matte), 1.0);
}
"#;

/// the reference editor's effect pass on straight RGB: halation, scanlines, vignette, grain, then clamp.
pub const EFFECTS_FS: &str = r#"
struct E { g: vec4<f32>, v: vec4<f32>, s: vec4<f32>, h: vec4<f32>, paper: vec4<f32>, cuts: vec4<f32> };
@group(0) @binding(0) var input: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> e: E;

fn hash(p: vec2<f32>, seed: f32) -> f32 {
    return fract(sin(p.x * 12.9898 + p.y * 78.233 + seed * 37.719) * 43758.5453);
}

fn paper_hash(cell: vec2<i32>, seed: u32) -> f32 {
    var n = (bitcast<u32>(cell.x) * 1597334677u) ^ (bitcast<u32>(cell.y) * 3812015801u) ^ seed;
    n = (n ^ (n >> 16u)) * 73244475u;
    return f32((n ^ (n >> 16u)) & 65535u) / 65535.0;
}

fn tile_offset(cell: vec2<i32>, radius: f32) -> vec2<f32> {
    return (vec2<f32>(paper_hash(cell, 18u), paper_hash(cell, 91u)) * 2.0 - 1.0) * radius;
}

// Select the topmost overlapping paper rectangle, then shade its torn edge.
fn paper_cut(rgb: vec3<f32>, uv: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    let p = uv * size;
    let count = i32(e.paper.z);
    let step = size / e.paper.z;
    let base = vec2<i32>(floor(p / step));
    let roughness = e.paper.y;
    let progress = e.cuts.x;
    let edge = max(1.0, size.y / 650.0);
    var color = rgb;
    var best = -1.0;
    var distance = 10000.0;
    var settled = 0.0;
    var shade = 0.0;
    var shadow_rank = -1.0;
    for (var iy = -1; iy <= 1; iy++) {
        for (var ix = -1; ix <= 1; ix++) {
            let cell = base + vec2<i32>(ix, iy);
            if (any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(count))) { continue; }
            let order = paper_hash(cell, 143u);
            let reveal = smoothstep(order * 0.18, order * 0.18 + 0.65, progress);
            if (reveal <= 0.0) { continue; }
            let center = (vec2<f32>(cell) + 0.5) * step;
            let local = p - center - tile_offset(cell, edge * 2.0) * reveal;
            let half_size = step * 0.5 + edge * 2.0;
            let d = half_size - abs(local);
            let vertical = d.x < d.y;
            let along = select(local.x, local.y, vertical) + max(size.x, size.y);
            let fiber = paper_hash(cell + vec2<i32>(i32(along / edge), 0), select(57u, 103u, vertical));
            let seam = min(d.x, d.y) + (fiber - 0.5) * 4.5 * roughness * edge;
            let outer = select(
                (cell.y == 0 && local.y < 0.0) || (cell.y == count - 1 && local.y > 0.0),
                (cell.x == 0 && local.x < 0.0) || (cell.x == count - 1 && local.x > 0.0),
                vertical);
            if (seam >= 0.0 && order > best) {
                best = order;
                distance = select(seam, 10000.0, outer);
                settled = reveal;
                let source = (p + tile_offset(cell, min(step.x, step.y) * e.paper.w) * reveal) / size;
                let c = textureSampleLevel(input, samp, source, 0.0);
                let straight = c.rgb / max(c.a, 0.00001);
                let luma = dot(straight, vec3<f32>(0.299, 0.587, 0.114));
                color = mix(straight, luma * vec3<f32>(1.07, 1.02, 0.91), 0.14);
            } else if (!outer && seam < 0.0 && seam > -edge * 6.0 && order > shadow_rank) {
                shadow_rank = order;
                shade = (1.0 - smoothstep(0.0, edge * 6.0, -seam)) * roughness * reveal;
            }
        }
    }
    if (best < 0.0) { return rgb; }
    let torn = 1.0 - smoothstep(edge * (0.35 + roughness), edge * (1.05 + roughness * 2.1), distance);
    let paper = mix(color * (1.0 - select(0.0, shade * 0.22, shadow_rank > best)),
                    vec3<f32>(0.97, 0.94, 0.86), torn);
    return mix(rgb, paper, e.paper.x * settled);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(input));
    var src_uv = uv;
    if (e.cuts.z > 0.0) {
        let count = e.cuts.y;
        let radius = min(size.x, size.y) / count * e.cuts.z;
        src_uv += tile_offset(vec2<i32>(floor(uv * count)), radius) / size;
    }
    let c = textureSample(input, samp, src_uv);
    var rgb = select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0);
    if (e.h.x > 0.0) {
        var glow = vec3<f32>(0.0);
        for (var i = 0; i < 17; i++) {
            var o = vec2<f32>(0.0);
            if (i > 0) {
                let k = f32((i - 1) % 8);
                let r = select(e.h.z, e.h.z * 0.55, i > 8);
                o = vec2<f32>(cos(k * 0.7853982), sin(k * 0.7853982)) * r / size;
            }
            let s = textureSample(input, samp, uv + o);
            let sc = select(vec3<f32>(0.0), s.rgb / s.a, s.a > 0.0);
            glow += sc * max(0.0, dot(sc, vec3<f32>(0.299, 0.587, 0.114)) - e.h.y);
        }
        rgb += glow * vec3<f32>(1.0, 0.45, 0.2) * e.h.x * 3.0 / 17.0;
    }
    // Screen-space uv with y down for the scanline and vignette maths.
    let suv = vec2<f32>(uv.x, 1.0 - uv.y);
    if (e.s.x > 0.0) {
        rgb *= 1.0 - e.s.x * (1.0 - (sin(suv.y * e.s.y * 6.2831853) * 0.5 + 0.5));
    }
    if (e.v.x > 0.0) {
        let d = length(suv - vec2<f32>(0.5)) * 1.4142136;
        rgb *= 1.0 - smoothstep(e.v.y, e.v.y + e.v.z, d) * e.v.x;
    }
    if (e.g.x > 0.0) {
        let cell = floor(pos.xy / e.g.y);
        if (e.g.z > 0.5) {
            rgb += vec3<f32>((hash(cell, e.g.w) - 0.5) * 2.0 * e.g.x * 0.2);
        } else {
            rgb += (vec3<f32>(hash(cell, e.g.w), hash(cell, e.g.w + 17.0), hash(cell, e.g.w + 43.0)) * 2.0 - vec3<f32>(1.0)) * e.g.x * 0.2;
        }
    }
    if (e.paper.x > 0.0 && e.cuts.x > 0.0) {
        rgb = paper_cut(rgb, uv, size);
    }
    rgb = clamp(rgb, vec3<f32>(select(0.0, -HEADROOM, HDR)), vec3<f32>(HEADROOM));
    return vec4<f32>(rgb * c.a, c.a);
}
"#;

/// Uniform-block declaration and std140 bytes for a shader's params, sorted by name.
pub fn params_block(params: &BTreeMap<String, Vec<f32>>) -> (String, Vec<f32>) {
    let mut decl = String::new();
    let mut data: Vec<f32> = Vec::new();
    for (name, v) in params {
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let (ty, align) = match v.len() {
            1 => ("float", 1),
            2 => ("vec2", 2),
            3 => ("vec3", 4),
            _ => ("vec4", 4),
        };
        while !data.len().is_multiple_of(align) {
            data.push(0.0);
        }
        decl.push_str(&format!("    {ty} {name};\n"));
        // Empty arrays use the vec4 fallback declaration too; reserve all four lanes.
        let n = if v.is_empty() { 4 } else { v.len().min(4) };
        data.extend((0..n).map(|i| v.get(i).copied().unwrap_or(0.0)));
    }
    while !data.len().is_multiple_of(4) {
        data.push(0.0);
    }
    (decl, data)
}

pub(crate) struct WrappedShader {
    pub text: String,
    uniform_size: usize,
}

fn kept_line(line: &str) -> bool {
    let t = line.trim_start();
    !t.starts_with("#version") && !t.starts_with("precision ")
}

/// Wraps a reference-editor GLSL ES 3.00 fragment shader as Vulkan-style GLSL 450 for wgpu's frontend.
pub(crate) fn wrap_glsl(source: &str, params: &BTreeMap<String, Vec<f32>>) -> WrappedShader {
    let (decl, data) = params_block(params);
    let body: String = source
        .lines()
        .filter(|l| kept_line(l))
        .collect::<Vec<_>>()
        .join("\n");
    // Declared only when used, so a saved program with its own `u_layer` keeps working.
    let layer = if words(source).any(|word| word == "u_layer") && !params.contains_key("u_layer") {
        "layout(set = 0, binding = 4) uniform texture2D pl_layer_tex;\n#define u_layer sampler2D(pl_layer_tex, pl_samp)\n"
    } else {
        ""
    };
    let text = format!(
        r#"#version 450
layout(set = 0, binding = 0) uniform texture2D pl_input_tex;
layout(set = 0, binding = 1) uniform sampler pl_samp;
layout(set = 0, binding = 2) uniform texture2D pl_matte_tex;
layout(set = 0, binding = 3) uniform CB {{
    float u_time;
    float u_duration;
    float u_progress;
    float u_hasMatte;
    vec2 u_resolution;
    float pl_amount;
    float pl_region;
{decl}}};
{layer}#define u_input sampler2D(pl_input_tex, pl_samp)
#define u_matte sampler2D(pl_matte_tex, pl_samp)
layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 pl_frag;
vec4 pl_user;
#define fragColor pl_user
#define main plastic_effect_main
#line 1
{body}
#undef main
#undef fragColor
void main() {{
    pl_user = vec4(0.0);
    plastic_effect_main();
    vec4 under = texture(sampler2D(pl_input_tex, pl_samp), v_uv);
    float w = clamp(pl_amount, 0.0, 1.0);
    float m = texture(sampler2D(pl_matte_tex, pl_samp), v_uv).r * u_hasMatte;
    if (pl_region > 0.5 && pl_region < 1.5) {{ w *= m; }}
    if (pl_region > 1.5) {{ w *= 1.0 - m; }}
    pl_frag = mix(under, pl_user, w);
}}
"#
    );
    WrappedShader { text, uniform_size: (SHADER_HEADER_FLOATS + data.len()) * size_of::<f32>() }
}

fn source_line(source: &str, wrapped: &str, span: Span) -> Option<usize> {
    let offset = span.to_range()?.start;
    let (_, body) = wrapped.split_once("\n#line 1\n")?;
    let local = offset.checked_sub(wrapped.len() - body.len())?;
    let line = body.get(..local)?.matches('\n').count();
    source.lines().enumerate().filter(|(_, l)| kept_line(l)).nth(line).map(|(n, _)| n + 1)
}

pub(crate) fn validate_wrapped_glsl(shader: &WrappedShader, source: &str) -> Result<(), String> {
    let wrapped = shader.text.as_str();
    let diagnostic = |line, error: String| match line {
        Some(line) => format!("source line {line}: {error}"),
        None => error,
    };
    let module = glsl::Frontend::default().parse(&ShaderStage::Fragment.into(), wrapped)
        .map_err(|e| diagnostic(e.errors.iter().find_map(|e| source_line(source, wrapped, e.meta)),
            e.emit_to_string_with_path(wrapped, "wrapped GLSL")))?;
    let entry = module.entry_points.iter().position(|e| e.stage == ShaderStage::Fragment && e.name == SHADER_ENTRY)
        .ok_or_else(|| format!("wrapped GLSL has no fragment entry point `{SHADER_ENTRY}`"))?;
    let mut validator = wgpu::wgc::device::create_validator(wgpu::Features::empty(), wgpu::DownlevelFlags::compliant(), ValidationFlags::all());
    let info = validator.validate(&module).map_err(|e| diagnostic(
        e.spans().find_map(|(span, _)| source_line(source, wrapped, *span)),
        e.emit_to_string_with_path(wrapped, "wrapped GLSL")))?;
    let limits = wgpu::Limits::default();
    let located_error = |span: Span, message: String| {
        let at = span.location(wrapped);
        diagnostic(source_line(source, wrapped, span), format!("wrapped GLSL:{}:{}: {message}", at.line_number, at.line_position))
    };
    let uniform_limit = limits.max_uniform_buffer_binding_size;
    if shader.uniform_size as u64 > uniform_limit {
        return Err(format!("wrapped GLSL:6:1: shader uniform block requires {} bytes; limit is {uniform_limit}", shader.uniform_size));
    }
    for (handle, var) in module.global_variables.iter() {
        if let Some(binding) = var.binding
            && (binding.group >= limits.max_bind_groups
                || (!info.get_entry_point(entry)[handle].is_empty() && (binding.group != 0 || binding.binding as usize >= SHADER_LAYOUT.len())))
        {
            return Err(located_error(module.global_variables.get_span(handle),
                format!("shader pipeline has no group {} binding {}", binding.group, binding.binding)));
        }
    }
    let vertex = naga::front::wgsl::parse_str(PASS_VS).expect("built-in pass vertex shader must parse");
    let vertex_info = validator.validate(&vertex).expect("built-in pass vertex shader must validate");
    let mut layouts = BindingLayoutSource::new_derived(&limits);
    let mut sizes = Default::default();
    let topology = wgpu::PrimitiveTopology::TriangleList;
    let inputs = Interface::new(&vertex, &vertex_info, limits.clone())
        .check_stage(&mut layouts, &mut sizes, "vs", ShaderStageForValidation::Vertex { topology, compare_function: None }, StageIo::default(), Some(topology))
        .expect("built-in pass vertex shader must link");
    let outputs = Interface::new(&module, &info, limits)
        .check_stage(&mut layouts, &mut sizes, SHADER_ENTRY, ShaderStageForValidation::Fragment { dual_source_blending: false, has_depth_attachment: false }, inputs, Some(topology))
        .map_err(|e| {
            let span = match &e {
                StageError::Input { location, .. } | StageError::FragmentInputLocationTooLarge { location, .. } =>
                    input_span(&module, entry, *location),
                _ => None,
            };
            let message = format!("shader pipeline: {:#}", anyhow::Error::new(e));
            if let Some(span) = span { located_error(span, message) } else { message }
        })?;
    let BindingLayoutSource::Derived(layouts) = layouts else { unreachable!() };
    for (handle, var) in module.global_variables.iter() {
        let Some(binding) = var.binding else { continue };
        if info.get_entry_point(entry)[handle].is_empty() { continue }
        let Some(actual) = layouts[0].get(binding.binding).map(|entry| entry.ty) else { continue };
        let expected = SHADER_LAYOUT[binding.binding as usize].ty;
        let compatible = match (actual, expected) {
            (BindingType::Texture { sample_type: TextureSampleType::Float { .. }, view_dimension: TextureViewDimension::D2, multisampled: false }, SHADER_TEXTURE) => true,
            (BindingType::Buffer { ty: BufferBindingType::Uniform, min_binding_size: Some(size), .. }, SHADER_UNIFORM) => size.get() <= shader.uniform_size as u64,
            _ => actual == expected,
        };
        if !compatible {
            return Err(located_error(module.global_variables.get_span(handle),
                format!("shader binding {} uses {actual:?}; renderer provides {expected:?}", binding.binding)));
        }
    }
    if let Some(output) = outputs.varyings.get(&0) {
        wgpu::wgc::validation::check_texture_format(SHADER_TARGET, &output.ty)
            .map_err(|_| format!("shader pipeline: fragment output 0 ({:?}) is incompatible with {SHADER_TARGET:?}", output.ty))?;
    }
    Ok(())
}

fn input_span(module: &naga::Module, entry: usize, location: u32) -> Option<Span> {
    let name = module.entry_points[entry].function.arguments.iter().find(|arg| {
        matches!(arg.binding, Some(naga::Binding::Location { location: n, .. }) if n == location)
    })?.name.as_deref()?;
    module.global_variables.iter().find(|(_, var)| var.name.as_deref() == Some(name))
        .map(|(handle, _)| module.global_variables.get_span(handle))
        .filter(Span::is_defined)
}

pub fn validate_shader(id: &str, shader: &ShaderItem) -> anyhow::Result<()> {
    validate_wrapped_glsl(&wrap_glsl(&shader.source, &shader.params), &shader.source)
        .map_err(|e| anyhow::anyhow!("shader {id}: {e}"))
}

fn shader_items(project: &Project) -> impl Iterator<Item = (&str, &ShaderItem)> {
    project.tracks.iter().flat_map(|track| &track.items).filter_map(|item| match &item.content {
        Content::Shader(shader) if item.unsupported.get("pending").and_then(serde_json::Value::as_bool) != Some(true) =>
            Some((item.id.as_str(), shader.as_ref())),
        _ => None,
    })
}

pub fn changed_shaders<'a>(before: Option<&'a Project>, after: &'a Project) -> impl Iterator<Item = (&'a str, &'a ShaderItem)> {
    let mut old = None;
    shader_items(after).filter(move |&(id, shader)| {
        let previous: &HashMap<_, _> = old.get_or_insert_with(|| before.into_iter().flat_map(shader_items).collect());
        previous.get(id) != Some(&shader)
    })
}

pub fn require_valid_shaders(project: &Project, fps: u32, ranges: &[Range<u64>]) -> anyhow::Result<()> {
    let mut checked = HashSet::new();
    for (id, shader) in plastic_core::plan::shaders_in_frames(project, fps, ranges) {
        let wrapped = wrap_glsl(&shader.source, &shader.params);
        if !checked.contains(&wrapped.text) {
            validate_wrapped_glsl(&wrapped, &shader.source).map_err(|e| anyhow::anyhow!("shader {id}: {e}"))?;
            checked.insert(wrapped.text);
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct LookShaderWarning {
    pub item: String,
    pub error: String,
}

/// Only for `look`'s disposable project snapshot. Skip invalid shaders that
/// would draw in these frames, leaving the backdrop and other shaders intact.
/// Source checks, standard preview and export must keep strict validation.
pub fn look_without_invalid_shaders(
    project: &mut Project, fps: u32, ranges: &[Range<u64>],
) -> Vec<LookShaderWarning> {
    let mut diagnostics = HashMap::new();
    let mut invalid = HashSet::new();
    let mut warnings = Vec::new();
    for (id, shader) in plastic_core::plan::shaders_in_frames(project, fps, ranges) {
        let wrapped = wrap_glsl(&shader.source, &shader.params);
        let error = diagnostics.entry((shader.source.as_str(), wrapped.text.clone()))
            .or_insert_with(|| validate_wrapped_glsl(&wrapped, &shader.source).err());
        if let Some(error) = error
            && invalid.insert(id.to_owned())
        {
            warnings.push(LookShaderWarning { item: id.to_owned(), error: error.clone() });
        }
    }
    for item in project.tracks.iter_mut().flat_map(|track| &mut track.items) {
        if invalid.contains(&item.id) {
            item.hidden = true;
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_preflight_reports_wrapped_glsl_lines_without_a_device() {
        let mut shader: ShaderItem = serde_json::from_value(serde_json::json!({
            "source": "#version 300 es\nprecision highp float;\nvoid main() { fragColor = vec4(tint, 1.); }",
            "params": {"tint": [0.0, 1.0, 0.0]}
        })).unwrap();
        validate_shader("tint-pass", &shader).unwrap();
        shader.params.clear();
        let error = validate_shader("tint-pass", &shader).unwrap_err().to_string();
        assert!(error.starts_with("shader tint-pass:") && error.contains("Unknown variable: tint") && error.contains("source line 3"), "{error}");
        shader.source = "void broken() {}".into();
        let error = validate_shader("tint-pass", &shader).unwrap_err().to_string();
        assert!(error.contains("Unknown function 'plastic_effect_main'") && error.contains("wrapped GLSL:27:"), "{error}");
        shader.source = "precision highp float;\nlayout(location=1) in vec2 extra;\nvoid main() { fragColor = vec4(extra, 0., 1.); }".into();
        let error = validate_shader("tint-pass", &shader).unwrap_err().to_string();
        assert!(error.starts_with("shader tint-pass: source line 2:") && error.contains("Location[1]"), "{error}");
    }

    #[test]
    fn params_pack_std140() {
        let mut p = BTreeMap::new();
        p.insert("a".to_string(), vec![1.0]);
        p.insert("b".to_string(), vec![2.0, 3.0, 4.0]);
        p.insert("c".to_string(), vec![5.0, 6.0]);
        let (decl, data) = params_block(&p);
        assert_eq!(decl, "    float a;\n    vec3 b;\n    vec2 c;\n");
        // a at 0; b (vec3) aligned to 16 bytes at index 4; c (vec2) aligned to 8 bytes, so index 8 after b ends at 7.
        assert_eq!(data, vec![1.0, 0.0, 0.0, 0.0, 2.0, 3.0, 4.0, 0.0, 5.0, 6.0, 0.0, 0.0]);
    }

    #[test]
    fn effects_read_bundle_json() {
        let list: Vec<serde_json::Value> = serde_json::from_str(r#"[{"type":"vignette","intensity":0.5},{"type":"grain","intensity":0.3,"size":2},{"type":"nope"}]"#).unwrap();
        let e = Effects::from_json(&list, 1.0);
        assert_eq!(e.vignette, Some((0.5, 0.5, 0.4)));
        assert_eq!(e.grain, Some((0.3, 2.0, true)));
        assert_eq!(e.uniform()[3], 24.0);
    }

    #[test]
    fn paper_cutout_defaults_and_short_windows_match_bundle_timing() {
        let effect = [serde_json::json!({"type":"paper-cutout"})];
        let default_entry = Effects::from_placement(&effect, 0.4, 0.4, 2.0);
        assert!((default_entry.paper.unwrap().progress - 0.5).abs() < 0.001);
        let default_exit = Effects::from_placement(&effect, 1.7, 1.7, 2.0);
        assert!((default_exit.paper.unwrap().progress - 0.5).abs() < 0.001);

        let short = [serde_json::json!({"type":"paper-cutout","entryDuration":0.8,"exitDuration":0.6})];
        let halfway = Effects::from_placement(&short, 0.25, 0.25, 1.0);
        assert!((halfway.paper.unwrap().progress - 0.4375).abs() < 0.001);
    }
}

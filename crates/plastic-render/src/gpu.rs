use anyhow::{Context, Result, ensure};
use plastic_core::model::{BlendMode, Look};
use std::collections::{HashMap, HashSet};

/// Pixels for one layer. RGBA must be premultiplied.
pub enum Pixels<'a> {
    Nv12 { width: u32, height: u32, data: &'a [u8] },
    Rgba { width: u32, height: u32, data: &'a [u8] },
    /// BT.2020 HLG YCbCr (iPhone HDR video): 8-bit NV12, or P010 (16-bit samples) when `p010`.
    Hlg { width: u32, height: u32, data: &'a [u8], p010: bool },
}

impl<'a> Pixels<'a> {
    /// A decoded 8-bit video frame: BT.2020 HLG when its source is HLG, else BT.709 NV12.
    pub fn video(width: u32, height: u32, data: &'a [u8], hlg: bool) -> Pixels<'a> {
        if hlg { Pixels::Hlg { width, height, data, p010: false } } else { Pixels::Nv12 { width, height, data } }
    }

    fn kind(&self) -> SlotKind {
        match self {
            Pixels::Rgba { .. } => SlotKind::Rgba,
            Pixels::Nv12 { .. } => SlotKind::Nv12,
            Pixels::Hlg { p010: false, .. } => SlotKind::Hlg8,
            Pixels::Hlg { p010: true, .. } => SlotKind::P010,
        }
    }

    fn size(&self) -> (u32, u32) {
        match self {
            Pixels::Nv12 { width, height, .. } | Pixels::Rgba { width, height, .. } | Pixels::Hlg { width, height, .. } => (*width, *height),
        }
    }

    fn validate(&self, limit: u32) -> Result<()> {
        let (w, h) = self.size();
        ensure!(w > 0 && h > 0, "pixel dimensions must be positive");
        ensure!(w <= limit && h <= limit, "pixel dimensions {w}x{h} exceed GPU texture limit {limit}");
        let area = u64::from(w) * u64::from(h);
        let (data, required) = match self {
            Pixels::Rgba { data, .. } => (*data, area * 4),
            Pixels::Nv12 { data, .. } => {
                ensure!(w.is_multiple_of(2) && h.is_multiple_of(2), "NV12 dimensions must be even");
                (*data, area * 3 / 2)
            }
            Pixels::Hlg { data, p010, .. } => {
                ensure!(w.is_multiple_of(2) && h.is_multiple_of(2), "NV12 dimensions must be even");
                (*data, area * 3 / 2 * if *p010 { 2 } else { 1 })
            }
        };
        ensure!(data.len() as u64 >= required, "pixel buffer has {} bytes; requires {required}", data.len());
        Ok(())
    }
}

pub struct DrawLayer<'a> {
    /// Texture slot; the upload is skipped when `key` and `version` match the slot's last upload.
    pub key: &'a str,
    pub version: u64,
    pub pixels: Pixels<'a>,
    pub look: &'a Look,
    /// Contain-fit into the canvas before `look.transform.scale` (media); off for captions.
    pub fit: bool,
    /// Extra offset in canvas pixels and extra opacity, for caption entrances.
    pub nudge_y: f32,
    pub alpha: f32,
    pub fx: LayerFx<'a>,
}

/// Per-layer colour and compositing beyond geometry.
#[derive(Clone, Copy, Default)]
pub struct LayerFx<'a> {
    /// Fit a reduced-resolution preview texture using its original composition dimensions.
    pub logical_size: Option<(u32, u32)>,
    /// The item's own colorGrading sliders, applied per pixel before the LUT.
    pub sliders: Option<&'a plastic_core::color::Sliders>,
    /// A 33³ baked grade or 32³ preset in RGBA f32 (red fastest), keyed by its content.
    pub lut: Option<(u64, &'a [f32])>,
    pub lut_intensity: Option<f32>,
    pub blend: BlendMode,
    /// Gaussian blur in output pixels.
    pub blur: f32,
    /// A full-frame pass over everything beneath instead of a textured quad (pixels are ignored).
    pub post: Option<crate::pass::Post<'a>>,
    pub transition: Option<(u32, f32, bool)>,
    /// Canvas bounds (left, top, right, bottom) after track zoom.
    pub clip_rect: Option<[f64; 4]>,
    /// Output-normalized UV to source-normalized UV transform, applied at source sampling.
    /// `None` keeps the historical source sampling path unchanged.
    pub source_uv: Option<[[f32; 3]; 2]>,
    /// Pro effects (`Fx` uniform, second LUT); `None` keeps the plain path.
    pub pro: Option<&'a crate::fx::Prepared>,
    /// Uploaded for a `track_matte`, not drawn.
    pub matte_only: bool,
    pub track_matte: Option<MatteUse>,
}

/// The layer whose drawing shapes this one. `None` is a matte with nothing on screen at this time.
#[derive(Clone, Copy)]
pub struct MatteUse {
    pub layer: Option<usize>,
    pub luma: bool,
    pub invert: bool,
}

fn set_clip(pass: &mut wgpu::RenderPass<'_>, rect: Option<[f64; 4]>, width: u32, height: u32, clipped: &mut bool) -> bool {
    if let Some([left, top, right, bottom]) = rect {
        let bound = |pos: f64, limit: u32| pos.clamp(0., f64::from(limit)) as u32;
        let x = bound(left.floor(), width);
        let y = bound(top.floor(), height);
        let w = bound(right.ceil(), width).saturating_sub(x);
        let h = bound(bottom.ceil(), height).saturating_sub(y);
        if w == 0 || h == 0 { return false; }
        pass.set_scissor_rect(x, y, w, h);
        *clipped = true;
    } else if *clipped {
        pass.set_scissor_rect(0, 0, width, height);
        *clipped = false;
    }
    true
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    center: [f32; 2],
    size: [f32; 2],
    crop: [f32; 4],
    canvas: [f32; 2],
    rotation: f32,
    flip_x: f32,
    radius: f32,
    opacity: f32,
    nv12: f32,
    blend: f32,
    s0: [f32; 4],
    s1: [f32; 4],
    s2: [f32; 4],
    s3: [f32; 4],
    s4: [f32; 4],
    uv_transform_x: [f32; 4],
    uv_transform_y: [f32; 4],
    uv_transform_enabled: [f32; 4],
}

fn blend_id(b: BlendMode) -> f32 {
    match b {
        BlendMode::Normal => 0.0,
        BlendMode::Multiply => 1.0,
        BlendMode::Screen => 2.0,
        BlendMode::Overlay => 3.0,
        BlendMode::Darken => 4.0,
        BlendMode::Lighten => 5.0,
        BlendMode::ColorDodge => 6.0,
        BlendMode::ColorBurn => 7.0,
        BlendMode::Add => 8.0,
        BlendMode::Subtract => 9.0,
        BlendMode::Difference => 10.0,
        BlendMode::Exclusion => 11.0,
        BlendMode::SoftLight => 12.0,
        BlendMode::HardLight => 13.0,
        BlendMode::LinearLight => 14.0,
        BlendMode::Hue => 15.0,
        BlendMode::Saturation => 16.0,
        BlendMode::Color => 17.0,
        BlendMode::Luminosity => 18.0,
    }
}

/// IEEE half-precision bits of a finite 0..1 LUT value, rounded to nearest even.
fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let man = b & 0x7f_ffff;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let shift = (14 - exp) as u32;
        let m = man | 0x80_0000;
        let value = m >> shift;
        let remainder = m & ((1 << shift) - 1);
        let half = 1 << (shift - 1);
        return sign | (value + u32::from(remainder > half || (remainder == half && value & 1 != 0))) as u16;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    let value = man >> 13;
    let remainder = man & 0x1fff;
    let rounded = value + u32::from(remainder > 0x1000 || (remainder == 0x1000 && value & 1 != 0));
    sign | (((exp as u32) << 10) + rounded) as u16
}

fn texture_bytes(w: u32, h: u32, bpp: u64, levels: u32) -> u64 {
    (0..levels).map(|level| u64::from((w >> level).max(1)) * u64::from((h >> level).max(1)) * bpp).sum()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotKind {
    Rgba,
    Nv12,
    Hlg8,
    P010,
}

struct Slot {
    version: u64,
    size: (u32, u32),
    kind: SlotKind,
    mipped: bool,
    a: wgpu::Texture,
    b: wgpu::Texture,
    used: u64,
}

impl Slot {
    fn bytes(&self) -> u64 {
        let payload = |tex: &wgpu::Texture, bpp: u64| texture_bytes(tex.width(), tex.height(), bpp, tex.mip_level_count());
        match self.kind {
            SlotKind::P010 => payload(&self.a, 2) + payload(&self.b, 4),
            SlotKind::Nv12 | SlotKind::Hlg8 => payload(&self.a, 1) + payload(&self.b, 2),
            SlotKind::Rgba => payload(&self.a, 4) + 2,
        }
    }
}

/// Headless compositor: draws layers bottom to top into an RGBA8 canvas and reads it back.
pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    /// Same shader with blending off, for blend modes that read the backdrop copy.
    replace: wgpu::RenderPipeline,
    mip_layout: wgpu::BindGroupLayout,
    /// R8, Rg8, Rgba8, then R16 and Rg16 in an HDR compositor.
    mip_pipelines: Vec<wgpu::RenderPipeline>,
    layout: wgpu::BindGroupLayout,
    backdrop: wgpu::Texture,
    luts: HashMap<u64, wgpu::Texture>,
    no_lut: wgpu::Texture,
    flip: wgpu::RenderPipeline,
    flip_layout: wgpu::BindGroupLayout,
    matte_layer: wgpu::RenderPipeline,
    matte_flip: wgpu::RenderPipeline,
    matte_planes: Option<[wgpu::Texture; 2]>,
    effects: wgpu::RenderPipeline,
    effects_layout: wgpu::BindGroupLayout,
    shader_layout: wgpu::BindGroupLayout,
    pass_vs: wgpu::ShaderModule,
    shaders: HashMap<u64, Result<wgpu::RenderPipeline, String>>,
    no_matte: wgpu::Texture,
    track_plane: Option<wgpu::Texture>,
    sampler: wgpu::Sampler,
    target: wgpu::Texture,
    readback: wgpu::Buffer,
    slots: HashMap<String, Slot>,
    tick: u64,
    pub width: u32,
    pub height: u32,
    pixels: Vec<u8>,
    nv12: Option<Nv12Out>,
    /// HDR (HLG) compositor: an Rgba16Float canvas whose values may exceed 1.0, and P010 output.
    hdr: bool,
    /// Read back straight (unpremultiplied) alpha instead of flattening onto black.
    pub(crate) straight_alpha: bool,
}

struct Nv12Out {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    view: wgpu::TextureView,
    planes: wgpu::Texture,
    /// Two buffers, so frame N can render while frame N-1 is still being read back.
    readback: [wgpu::Buffer; 2],
    frames: usize,
    pending: Option<(usize, wgpu::SubmissionIndex)>,
    deferred: bool,
}

const MAX_SLOTS: usize = 64;
const MAX_TEXTURE_BYTES: u64 = 128 * 1024 * 1024;

impl Compositor {
    pub(crate) fn invalidate_sources(&mut self) {
        self.slots.clear();
    }

    pub fn new(width: u32, height: u32) -> Result<Compositor> {
        Self::with_range(width, height, false)
    }

    /// An HDR compositor for HLG export: composites in Rgba16Float with headroom above reference white,
    /// decodes `Pixels::Hlg` with P010 precision, and only supports `output_nv12` (which writes P010).
    pub fn new_hdr(width: u32, height: u32) -> Result<Compositor> {
        Self::with_range(width, height, true)
    }

    pub(crate) fn is_hdr(&self) -> bool {
        self.hdr
    }

    fn with_range(width: u32, height: u32, hdr: bool) -> Result<Compositor> {
        ensure!(width > 0 && height > 0, "canvas dimensions must be positive");
        let canvas_format = if hdr { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba8Unorm };
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("no GPU adapter")?;
        let required_features = if hdr {
            ensure!(
                hdr_formats_supported(
                    adapter.features(),
                    adapter.get_texture_format_features(wgpu::TextureFormat::R16Unorm),
                    adapter.get_texture_format_features(wgpu::TextureFormat::Rg16Unorm),
                    adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float),
                ),
                "this GPU cannot render 16-bit video textures, so HDR export is unavailable"
            );
            wgpu::Features::TEXTURE_FORMAT_16BIT_NORM | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features, ..Default::default() })).context("request GPU device")?;
        let limits = device.limits();
        let max_dimension = limits.max_texture_dimension_2d;
        ensure!(width <= max_dimension && height <= max_dimension,
            "canvas dimensions {width}x{height} exceed GPU texture limit {max_dimension}");
        let readback_len = if hdr {
            4
        } else {
            let len = u64::from(padded_row(width)) * u64::from(height);
            ensure!(len <= limits.max_buffer_size,
                "canvas readback requires {len} bytes; GPU buffer limit is {}", limits.max_buffer_size);
            len
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("composite"),
            source: wgpu::ShaderSource::Wgsl(format!("const HDR: bool = {hdr};\nconst HEADROOM: f32 = {};\n{}{}",
                if hdr { "4.0" } else { "1.0" }, include_str!("shader.wgsl"), crate::fx::wgsl()).into()),
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                tex_entry(5),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                tex_entry(8),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make_pipeline = |entry, blend: Option<wgpu::BlendState>, format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("composite"),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline("fs", Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), canvas_format);
        let replace = make_pipeline("fs", None, canvas_format);
        let matte_layer = make_pipeline("matte_fs", Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), wgpu::TextureFormat::Rgba8Unorm);
        let mip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mipmap"),
            entries: &[tex_entry(1), wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }],
        });
        let mip_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mipmap"),
            source: wgpu::ShaderSource::Wgsl("\
                @group(0) @binding(1) var tex: texture_2d<f32>;\n\
                @group(0) @binding(3) var samp: sampler;\n\
                struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };\n\
                @vertex fn vs(@builtin(vertex_index) i:u32)->Out {\n\
                    let p=vec2<f32>(f32(i&1u),f32((i>>1u)&1u));\n\
                    return Out(vec4<f32>(p.x*2.0-1.0,1.0-p.y*2.0,0.0,1.0),p);\n\
                }\n\
                @fragment fn fs(v:Out)->@location(0) vec4<f32> { return textureSampleLevel(tex,samp,v.uv,0.0); }".into()),
        });
        let mip_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&mip_layout)], immediate_size: 0 });
        let mut mip_formats = vec![wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm, wgpu::TextureFormat::Rgba8Unorm];
        if hdr {
            mip_formats.extend([wgpu::TextureFormat::R16Unorm, wgpu::TextureFormat::Rg16Unorm]);
        }
        let mip_pipelines = mip_formats.into_iter().map(|format| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mipmap"), layout: Some(&mip_pl),
            vertex: wgpu::VertexState { module: &mip_shader, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &mip_shader, entry_point: Some("fs"), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })], compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() }, depth_stencil: None, multisample: Default::default(), multiview_mask: None, cache: None,
        })).collect();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: canvas_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let backdrop = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("backdrop"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: canvas_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let no_lut = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("no-lut"),
            size: wgpu::Extent3d { width: 2, height: 2, depth_or_array_layers: 2 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let pass_vs = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("pass-vs"), source: wgpu::ShaderSource::Wgsl(crate::pass::PASS_VS.into()) });
        let tex2d = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let samp_entry = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
        let ubo = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let flip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[tex2d(0, false)] });
        let effects_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[tex2d(0, true), samp_entry(1), ubo(2)] });
        let shader_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &crate::pass::SHADER_LAYOUT });
        let fullscreen = |layout: &wgpu::BindGroupLayout, fs: &wgpu::ShaderModule, format| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(layout)], immediate_size: 0 });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("pass"),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &pass_vs, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: fs,
                    entry_point: None,
                    targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let flip_fs = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("flip"), source: wgpu::ShaderSource::Wgsl(crate::pass::FLIP_FS.into()) });
        let flip = fullscreen(&flip_layout, &flip_fs, canvas_format);
        let matte_fs = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("matte-flip"), source: wgpu::ShaderSource::Wgsl(crate::pass::MATTE_FLIP_FS.into()) });
        let matte_flip = fullscreen(&flip_layout, &matte_fs, wgpu::TextureFormat::Rgba8Unorm);
        let effects_fs = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("effects"),
            source: wgpu::ShaderSource::Wgsl(format!(
                "const HDR: bool = {hdr};\nconst HEADROOM: f32 = {};\n{}",
                if hdr { "4.0" } else { "1.0" },
                crate::pass::EFFECTS_FS,
            ).into()),
        });
        let effects = fullscreen(&effects_layout, &effects_fs, canvas_format);
        let no_matte = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("no-matte"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: readback_len,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Compositor {
            device,
            queue,
            pipeline,
            replace,
            mip_layout,
            mip_pipelines,
            layout,
            backdrop,
            luts: HashMap::new(),
            no_lut,
            flip,
            flip_layout,
            matte_layer,
            matte_flip,
            matte_planes: None,
            effects,
            effects_layout,
            shader_layout,
            pass_vs,
            shaders: HashMap::new(),
            no_matte,
            track_plane: None,
            sampler,
            target,
            readback,
            slots: HashMap::new(),
            tick: 0,
            width,
            height,
            pixels: if hdr { Vec::new() } else { vec![0; (u64::from(width) * u64::from(height) * 4) as usize] },
            nv12: None,
            hdr,
            straight_alpha: false,
        })
    }

    /// From now on `render` returns BT.709 limited-range NV12 (`width * height * 3 / 2` bytes) instead of RGBA.
    /// With `deferred`, each `render` returns the frame before it (empty the first time) and `flush`
    /// returns the last one, so the GPU works on one frame while the caller prepares the next.
    /// An HDR compositor returns BT.2020 HLG limited-range P010 instead (`width * height * 3` bytes).
    pub fn output_nv12(&mut self, deferred: bool) -> Result<()> {
        ensure!(self.width.is_multiple_of(2) && self.height.is_multiple_of(2), "NV12 output needs even canvas dimensions");
        let limits = self.device.limits();
        ensure!(
            self.width <= limits.max_texture_dimension_2d && u64::from(self.height) * 3 / 2 <= u64::from(limits.max_texture_dimension_2d),
            "NV12 output exceeds GPU texture limit"
        );
        ensure!(self.supports_nv12_output(), "NV12 output exceeds GPU buffer limit");
        let size = wgpu::Extent3d { width: self.width, height: self.height * 3 / 2, depth_or_array_layers: 1 };
        let (format, source) = if self.hdr { (wgpu::TextureFormat::R16Unorm, crate::pass::P010_FS) } else { (wgpu::TextureFormat::R8Unorm, crate::pass::NV12_FS) };
        let planes = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("nv12"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
        });
        let fs = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("nv12"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&self.flip_layout)], immediate_size: 0 });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nv12"), layout: Some(&layout),
            vertex: wgpu::VertexState { module: &self.pass_vs, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &fs, entry_point: None,
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(), multiview_mask: None, cache: None,
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: &self.flip_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.target.create_view(&Default::default())) }],
        });
        let readback = [(); 2].map(|()| self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nv12-readback"), size: nv12_readback_bytes(self.width, self.height, self.sample_bytes()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
        }));
        self.pixels = vec![0; (u64::from(self.width) * u64::from(self.sample_bytes()) * u64::from(size.height)) as usize];
        self.nv12 = Some(Nv12Out { pipeline, group, view: planes.create_view(&Default::default()), planes, readback, frames: 0, pending: None, deferred });
        Ok(())
    }

    /// Bytes per YUV output sample: 2 for P010 (HDR), 1 for NV12.
    fn sample_bytes(&self) -> u32 {
        if self.hdr { 2 } else { 1 }
    }

    pub(crate) fn supports_nv12_output(&self) -> bool {
        let limits = self.device.limits();
        nv12_output_fits(self.width, self.height, self.sample_bytes(), limits.max_texture_dimension_2d, limits.max_buffer_size)
    }

    /// The last frame of a deferred NV12 output, or an empty slice when none is waiting.
    pub fn flush(&mut self) -> Result<&[u8]> {
        match self.nv12.as_mut().and_then(|out| out.pending.take()) {
            Some(pending) => self.read_nv12(pending),
            None => Ok(&[]),
        }
    }

    fn read_nv12(&mut self, (buffer, submission): (usize, wgpu::SubmissionIndex)) -> Result<&[u8]> {
        let out = self.nv12.as_ref().context("NV12 output is off")?;
        self.device.poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None }).context("GPU poll")?;
        let slice = out.readback[buffer].slice(..);
        {
            let mapped = slice.get_mapped_range().map_err(|e| anyhow::anyhow!("map readback: {e:?}"))?;
            let tight = (self.width * self.sample_bytes()) as usize;
            let row = nv12_row(tight as u32) as usize;
            for (y, dst) in self.pixels.chunks_exact_mut(tight).enumerate() {
                dst.copy_from_slice(&mapped[y * row..y * row + tight]);
            }
        }
        out.readback[buffer].unmap();
        Ok(&self.pixels)
    }

    fn texture(&self, w: u32, h: u32, format: wgpu::TextureFormat, mipped: bool) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: if mipped { w.max(h).ilog2() + 1 } else { 1 },
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
    }

    fn mipmaps(&self, tex: &wgpu::Texture, pipeline: usize) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for level in 1..tex.mip_level_count() {
            let from = tex.create_view(&wgpu::TextureViewDescriptor { base_mip_level: level - 1, mip_level_count: Some(1), ..Default::default() });
            let to = tex.create_view(&wgpu::TextureViewDescriptor { base_mip_level: level, mip_level_count: Some(1), ..Default::default() });
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.mip_layout, entries: &[
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&from) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ] });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &to, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&self.mip_pipelines[pipeline]);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..4, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }

    fn write(&self, tex: &wgpu::Texture, data: &[u8], w: u32, h: u32, bpp: u32) {
        self.queue.write_texture(
            tex.as_image_copy(),
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bpp), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    fn upload(&mut self, layer: &DrawLayer) {
        self.tick += 1;
        let (w, h) = layer.pixels.size();
        let kind = layer.pixels.kind();
        let mipped = layer.fx.blur > 0.0 || layer.fx.pro.is_some_and(crate::fx::Prepared::needs_mips);
        if let Some(s) = self.slots.get_mut(layer.key) {
            s.used = self.tick;
            if s.version == layer.version && s.size == (w, h) && s.kind == kind && s.mipped == mipped {
                return;
            }
        }
        let fresh = !self.slots.get(layer.key).is_some_and(|s| s.size == (w, h) && s.kind == kind && s.mipped == mipped);
        if fresh {
            self.slots.remove(layer.key);
            let levels = |w: u32, h: u32| if mipped { w.max(h).ilog2() + 1 } else { 1 };
            let bytes = match kind {
                SlotKind::P010 => texture_bytes(w, h, 2, levels(w, h)) + texture_bytes(w / 2, h / 2, 4, levels(w / 2, h / 2)),
                SlotKind::Nv12 | SlotKind::Hlg8 => texture_bytes(w, h, 1, levels(w, h)) + texture_bytes(w / 2, h / 2, 2, levels(w / 2, h / 2)),
                SlotKind::Rgba => texture_bytes(w, h, 4, levels(w, h)) + 2,
            };
            while self.slots.len() >= MAX_SLOTS || self.slots.values().map(Slot::bytes).sum::<u64>() + bytes > MAX_TEXTURE_BYTES {
                let Some(old) = self.slots.iter().min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) else { break; };
                self.slots.remove(&old);
            }
            let (a, b) = match kind {
                SlotKind::P010 => (self.texture(w, h, wgpu::TextureFormat::R16Unorm, mipped), self.texture(w / 2, h / 2, wgpu::TextureFormat::Rg16Unorm, mipped)),
                SlotKind::Nv12 | SlotKind::Hlg8 => (self.texture(w, h, wgpu::TextureFormat::R8Unorm, mipped), self.texture(w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm, mipped)),
                SlotKind::Rgba => (self.texture(w, h, wgpu::TextureFormat::Rgba8Unorm, mipped), self.texture(1, 1, wgpu::TextureFormat::Rg8Unorm, false)),
            };
            self.slots.insert(layer.key.to_string(), Slot { version: layer.version, size: (w, h), kind, mipped, a, b, used: self.tick });
        }
        let slot = &self.slots[layer.key];
        match layer.pixels {
            Pixels::Nv12 { data, .. } => {
                let y = (u64::from(w) * u64::from(h)) as usize;
                self.write(&slot.a, &data[..y], w, h, 1);
                self.write(&slot.b, &data[y..], w / 2, h / 2, 2);
            }
            Pixels::Hlg { data, p010, .. } => {
                let k = if p010 { 2 } else { 1 };
                let y = (u64::from(w) * u64::from(h) * u64::from(k)) as usize;
                self.write(&slot.a, &data[..y], w, h, k);
                self.write(&slot.b, &data[y..], w / 2, h / 2, 2 * k);
            }
            Pixels::Rgba { data, .. } => self.write(&slot.a, data, w, h, 4),
        }
        if mipped {
            match kind {
                SlotKind::P010 => {
                    self.mipmaps(&slot.a, 3);
                    self.mipmaps(&slot.b, 4);
                }
                SlotKind::Nv12 | SlotKind::Hlg8 => {
                    self.mipmaps(&slot.a, 0);
                    self.mipmaps(&slot.b, 1);
                }
                SlotKind::Rgba => self.mipmaps(&slot.a, 2),
            }
        }
        if let Some(s) = self.slots.get_mut(layer.key) {
            s.version = layer.version;
        }
    }

    /// The 3D texture for a baked LUT, uploaded once per key.
    fn lut_texture(&mut self, key: u64, data: &[f32]) -> Result<()> {
        if self.luts.contains_key(&key) {
            return Ok(());
        }
        let n = if data.len() == 32_usize.pow(3) * 4 { 32 } else { plastic_core::color::LUT_SIZE as u32 };
        ensure!(data.len() == (n * n * n * 4) as usize, "LUT must be 32^3 or 33^3 RGBA");
        if self.luts.len() >= 64 {
            self.luts.clear();
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lut"),
            size: wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bytes: Vec<u8> = data.iter().flat_map(|v| f16_bits(*v).to_le_bytes()).collect();
        self.queue.write_texture(
            tex.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n * 8), rows_per_image: Some(n) },
            wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n },
        );
        self.luts.insert(key, tex);
        Ok(())
    }

    fn shader_pipeline(&mut self, sp: &crate::pass::ShaderPass) -> Result<u64, &str> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(sp.source, &mut h);
        for (name, value) in sp.params {
            std::hash::Hash::hash(&(name, value.len()), &mut h);
        }
        let key = std::hash::Hasher::finish(&h);
        if !self.shaders.contains_key(&key) {
            let wrapped = crate::pass::wrap_glsl(sp.source, sp.params);
            let result = crate::pass::validate_wrapped_glsl(&wrapped, sp.source).and_then(|()| self.compile_shader_pipeline(wrapped.text));
            self.shaders.insert(key, result);
        }
        self.shaders[&key].as_ref().map(|_| key).map_err(String::as_str)
    }

    fn compile_shader_pipeline(&self, wrapped: String) -> Result<wgpu::RenderPipeline, String> {
        let guard = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bundle-shader"),
            source: wgpu::ShaderSource::Glsl { shader: wrapped.into(), stage: wgpu::naga::ShaderStage::Fragment, defines: &[] },
        });
        let pl = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&self.shader_layout)], immediate_size: 0 });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bundle-shader"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &self.pass_vs, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(crate::pass::SHADER_ENTRY),
                targets: &[Some(wgpu::ColorTargetState { format: self.target.format(), blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        match pollster::block_on(guard.pop()) {
            Some(e) => Err(e.to_string()),
            None => Ok(pipeline),
        }
    }

    /// An off-screen picture with the canvas size and format.
    fn canvas_texture(&self, label: &str) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: self.target.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    }

    fn uniform(&self, layer: &DrawLayer) -> Uniform {
        let (cw, ch) = (self.width as f32, self.height as f32);
        let (sw, sh) = layer.fx.logical_size.unwrap_or_else(|| layer.pixels.size());
        let mut t = layer.look.transform;
        if let Some([x, y]) = layer.fx.pro.and_then(|p| p.position) {
            (t.x, t.y) = (x, y);
        }
        let k = if layer.fit { (cw / sw as f32).min(ch / sh as f32) } else { 1.0 };
        let [kx, ky] = layer.look.fx.stretch.map_or([k, k], |s| [k * s.x as f32, k * s.y as f32]);
        let design = ch / 1080.0;
        let c = &layer.look.crop;
        let neutral = plastic_core::color::Sliders::default();
        let sl = layer.fx.sliders.unwrap_or(&neutral);
        let rotation = t.rotation.to_radians();
        let mut center = [cw / 2.0 + t.x * design, ch / 2.0 + t.y * design + layer.nudge_y];
        if let Some(anchor) = layer.look.anchor {
            let pivot = [anchor.x * sw as f32 * kx, anchor.y * sh as f32 * ky];
            let ax = pivot[0] * t.scale * if t.flip_x { -1.0 } else { 1.0 };
            let ay = pivot[1] * t.scale;
            let (sin, cos) = rotation.sin_cos();
            center[0] += pivot[0] - (ax * cos - ay * sin);
            center[1] += pivot[1] - (ax * sin + ay * cos);
        }
        Uniform {
            center,
            size: [sw as f32 * kx * t.scale, sh as f32 * ky * t.scale],
            crop: [c.left / 100.0, c.top / 100.0, c.right / 100.0, c.bottom / 100.0],
            canvas: [cw, ch],
            rotation,
            flip_x: if t.flip_x { 1.0 } else { 0.0 },
            radius: layer.look.radius_px,
            opacity: layer.look.opacity * layer.alpha,
            nv12: match layer.pixels {
                Pixels::Rgba { .. } => 0.0,
                Pixels::Nv12 { .. } => 1.0,
                Pixels::Hlg { p010: false, .. } => 2.0,
                Pixels::Hlg { p010: true, .. } => 3.0,
            },
            blend: if layer.fx.matte_only { 0.0 } else { blend_id(layer.fx.blend) },
            s0: [sl.exposure, sl.gamma, sl.brightness, sl.contrast],
            s1: [sl.highlights, sl.shadows, sl.temperature, sl.tint],
            s2: [sl.saturation, sl.vibrance, if layer.fx.sliders.is_some() { 1.0 } else { 0.0 }, if layer.fx.lut.is_some() { 1.0 } else { 0.0 }],
            s3: [layer.fx.blur.clamp(0.0, 50.0), layer.fx.transition.map_or(0.0, |v| v.0 as f32), layer.fx.transition.map_or(0.0, |v| v.1), if layer.fx.transition.is_some_and(|v| v.2) { 1.0 } else { 0.0 }],
            // `nits`: the working-space gain that puts reference white (1.0 = 203 nits) at N nits; HDR only.
            s4: [layer.fx.lut_intensity.unwrap_or(1.0).clamp(0.0, 1.0), layer.look.nits.filter(|_| self.hdr).map_or(0.0, |n| (n / 203.0).powf(1.0 / 2.4)),
                layer.fx.track_matte.map_or(0.0, |m| if m.luma { 2.0 } else { 1.0 }), layer.fx.track_matte.map_or(0.0, |m| if m.invert { 1.0 } else { 0.0 })],
            uv_transform_x: layer.fx.source_uv.map_or([1.0, 0.0, 0.0, 0.0], |m| [m[0][0], m[0][1], m[0][2], 0.0]),
            uv_transform_y: layer.fx.source_uv.map_or([0.0, 1.0, 0.0, 0.0], |m| [m[1][0], m[1][1], m[1][2], 0.0]),
            uv_transform_enabled: {
                let [g, h] = layer.fx.pro.map_or([0.0; 2], |p| p.perspective);
                [if layer.fx.source_uv.is_some() { 1.0 } else { 0.0 }, g, h, 0.0]
            },
        }
    }

    /// Draws `layers` bottom to top over opaque black and returns the RGBA canvas.
    pub fn render(&mut self, layers: &[DrawLayer]) -> Result<&[u8]> {
        self.render_with_subjects(layers, &[])
    }

    /// Subject indices refer to the same transformed layers that draw on the canvas.
    pub(crate) fn render_with_subjects(&mut self, layers: &[DrawLayer], subjects: &[usize]) -> Result<&[u8]> {
        ensure!(!self.hdr || self.nv12.is_some(), "an HDR compositor only renders P010 (output_nv12)");
        for layer in layers {
            ensure!(
                self.hdr || !matches!(layer.pixels, Pixels::Hlg { p010: true, .. }),
                "layer {}: P010 pixels require an HDR compositor",
                layer.key
            );
            layer.pixels.validate(self.device.limits().max_texture_dimension_2d)
                .map_err(|error| anyhow::anyhow!("layer {}: {error}", layer.key))?;
            if let Some(crate::pass::Post::Shader(sp)) = &layer.fx.post
                && let Some((w, h, rows)) = sp.matte
            {
                let limit = self.device.limits().max_texture_dimension_2d;
                ensure!(w > 0 && h > 0 && w <= limit && h <= limit, "layer {}: matte dimensions {w}x{h} must be positive and within GPU texture limit {limit}", layer.key);
                let required = u64::from(w) * u64::from(h);
                ensure!(rows.len() as u64 >= required, "layer {}: matte buffer has {} bytes; requires {required}", layer.key, rows.len());
            }
        }
        let shader_keys = layers
            .iter()
            .map(|l| match &l.fx.post {
                Some(crate::pass::Post::Shader(sp)) => self.shader_pipeline(sp).map(Some)
                    .map_err(|e| anyhow::anyhow!("shader {}: {e}", l.key.strip_prefix("s:").unwrap_or(l.key))),
                _ => Ok(None),
            })
            .collect::<Result<Vec<_>>>()?;
        let view = self.target.create_view(&Default::default());
        let backdrop_view = self.backdrop.create_view(&Default::default());
        let no_lut_view = self.no_lut.create_view(&Default::default());
        let projected_matte = if subjects.first().is_some_and(|&first| layers[first + 1..].iter().any(|layer| {
            matches!(layer.fx.post, Some(crate::pass::Post::Shader(sp)) if sp.matte.is_none() && sp.needs_matte())
        })) {
            let planes = self.matte_planes.get_or_insert_with(|| ["subjects", "subjects-flipped"].map(|label| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: self.target.size(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
            }));
            let plane = planes[0].create_view(&Default::default());
            let flipped = planes[1].create_view(&Default::default());
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shader matte flip"),
                layout: &self.flip_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&plane) }],
            });
            Some((plane, flipped, group))
        } else {
            None
        };
        let track_plane = layers.iter().any(|l| l.fx.track_matte.is_some()).then(|| {
            if self.track_plane.is_none() {
                self.track_plane = Some(self.canvas_texture("track matte"));
            }
            self.track_plane.as_ref().expect("the plane was just made").create_view(&Default::default())
        });
        let mut subjects_drawn = 0;
        let mut enc = self.device.create_command_encoder(&Default::default());
        let mut bound = HashSet::new();
        let groups: Vec<wgpu::BindGroup> = layers
            .iter()
            .map(|l| {
                if let Some((key, data)) = l.fx.lut {
                    self.lut_texture(key, data)?;
                }
                if let Some((key, data)) = l.fx.pro.and_then(|p| p.lut2.as_ref()) {
                    self.lut_texture(*key, data)?;
                    // A full cache clears on insert; put this layer's primary LUT back if that dropped it.
                    if let Some((key, data)) = l.fx.lut {
                        self.lut_texture(key, data)?;
                    }
                }
                let kind = l.pixels.kind();
                if bound.contains(l.key) && self.slots.get(l.key).is_some_and(|s| s.version != l.version || s.kind != kind) {
                    // Earlier bind groups must keep the texture contents for their own version.
                    self.slots.remove(l.key);
                }
                self.upload(l);
                bound.insert(l.key);
                let slot = &self.slots[l.key];
                let buf = wgpu::util::DeviceExt::create_buffer_init(&self.device, &wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytemuck::bytes_of(&self.uniform(l)),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let fx_buf = wgpu::util::DeviceExt::create_buffer_init(&self.device, &wgpu::util::BufferInitDescriptor {
                    label: Some("fx"),
                    contents: bytemuck::cast_slice(l.fx.pro.map_or(&[[0.0; 4]; crate::fx::SLOTS], |p| &p.uniform)),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&slot.a.create_view(&Default::default())) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&slot.b.create_view(&Default::default())) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&match l.fx.lut {
                                Some((key, _)) => self.luts[&key].create_view(&Default::default()),
                                None => no_lut_view.clone(),
                            }),
                        },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&backdrop_view) },
                        wgpu::BindGroupEntry { binding: 6, resource: fx_buf.as_entire_binding() },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(&match l.fx.pro.and_then(|p| p.lut2.as_ref()) {
                                Some((key, _)) => self.luts[key].create_view(&Default::default()),
                                None => no_lut_view.clone(),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::TextureView(&match &track_plane {
                                Some(plane) if l.fx.track_matte.is_some() => plane.clone(),
                                _ => self.no_matte.create_view(&Default::default()),
                            }),
                        },
                    ],
                });
                if slot.bytes() > MAX_TEXTURE_BYTES {
                    self.slots.remove(l.key);
                }
                Ok(group)
            })
            .collect::<Result<_>>()?;
        drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(&view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)))], ..Default::default() }));
        // One pass per run of normal layers. A blend-mode layer reads a straight copy of the canvas;
        // a full-frame pass reads a vertically flipped copy (GL-style v_uv) and replaces the canvas.
        // A track matte draws its shape layer into its own plane first.
        let breaks = |l: &DrawLayer| l.fx.blend != BlendMode::Normal || l.fx.post.is_some() || l.fx.track_matte.is_some() || l.fx.matte_only;
        let mut start = 0;
        while start < groups.len() {
            let layer = &layers[start];
            if layer.fx.matte_only {
                start += 1;
                continue;
            }
            if let (Some(matte), Some(plane)) = (layer.fx.track_matte, &track_plane) {
                let mut mp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("track matte"), color_attachments: &[Some(attach(plane, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)))], ..Default::default() });
                if let Some(i) = matte.layer.filter(|&i| layers[i].fx.track_matte.is_none())
                    && set_clip(&mut mp, layers[i].fx.clip_rect, self.width, self.height, &mut false)
                {
                    mp.set_pipeline(&self.pipeline);
                    mp.set_bind_group(0, &groups[i], &[]);
                    mp.draw(0..4, 0..1);
                }
            }
            if let Some(post) = &layer.fx.post {
                let layer_view = track_plane.as_ref().filter(|_| layer.fx.track_matte.is_some()).map(|plane| {
                    let flipped = self.canvas_texture("shader layer").create_view(&Default::default());
                    let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &self.flip_layout,
                        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(plane) }],
                    });
                    let mut fp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(&flipped, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)))], ..Default::default() });
                    fp.set_pipeline(&self.flip);
                    fp.set_bind_group(0, &group, &[]);
                    fp.draw(0..3, 0..1);
                    drop(fp);
                    flipped
                });
                let flip_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.flip_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
                });
                let mut fp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(&backdrop_view, wgpu::LoadOp::Load))], ..Default::default() });
                fp.set_pipeline(&self.flip);
                fp.set_bind_group(0, &flip_group, &[]);
                fp.draw(0..3, 0..1);
                drop(fp);
                let (pipeline, group) = match post {
                    crate::pass::Post::Effects(e) => {
                        let buf = wgpu::util::DeviceExt::create_buffer_init(&self.device, &wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&e.uniform()), usage: wgpu::BufferUsages::UNIFORM });
                        let g = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.effects_layout,
                            entries: &[
                                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&backdrop_view) },
                                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                                wgpu::BindGroupEntry { binding: 2, resource: buf.as_entire_binding() },
                            ],
                        });
                        (&self.effects, g)
                    }
                    crate::pass::Post::Shader(sp) => {
                        let key = shader_keys[start].expect("shader has a validated pipeline");
                        let (_, params) = crate::pass::params_block(sp.params);
                        let subject_view = if let Some((plane, flipped, flip_group)) = &projected_matte
                            && sp.matte.is_none() && sp.needs_matte()
                        {
                            let end = subjects.partition_point(|&i| i < start);
                            if subjects_drawn < end {
                                let load = if subjects_drawn == 0 { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
                                let mut mp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(plane, load))], ..Default::default() });
                                mp.set_pipeline(&self.matte_layer);
                                let mut clipped = false;
                                for &i in &subjects[subjects_drawn..end] {
                                    if !set_clip(&mut mp, layers[i].fx.clip_rect, self.width, self.height, &mut clipped) { continue; }
                                    mp.set_bind_group(0, &groups[i], &[]);
                                    mp.draw(0..4, 0..1);
                                }
                                drop(mp);
                                let mut mp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(flipped, wgpu::LoadOp::Load))], ..Default::default() });
                                mp.set_pipeline(&self.matte_flip);
                                mp.set_bind_group(0, flip_group, &[]);
                                mp.draw(0..3, 0..1);
                                subjects_drawn = end;
                            }
                            (end > 0).then_some(flipped)
                        } else {
                            None
                        };
                        let has_matte = if sp.matte.is_some() || subject_view.is_some() { 1.0 } else { 0.0 };
                        let header: [f32; crate::pass::SHADER_HEADER_FLOATS] = [sp.time, sp.duration, (sp.time / sp.duration.max(1e-6)).clamp(0.0, 1.0), has_matte, self.width as f32, self.height as f32, sp.weight, sp.region as f32];
                        let mut data = header.to_vec();
                        data.extend(params);
                        let buf = wgpu::util::DeviceExt::create_buffer_init(&self.device, &wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&data), usage: wgpu::BufferUsages::UNIFORM });
                        let matte = match sp.matte {
                            Some((mw, mh, rows)) => {
                                let size = wgpu::Extent3d { width: mw, height: mh, depth_or_array_layers: 1 };
                                let rgba: Vec<_> = rows.iter().take(mw as usize * mh as usize).flat_map(|&v| [v, v, v, 255]).collect();
                                let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                                    label: Some("matte"),
                                    size,
                                    mip_level_count: 1,
                                    sample_count: 1,
                                    dimension: wgpu::TextureDimension::D2,
                                    format: wgpu::TextureFormat::Rgba8Unorm,
                                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                                    view_formats: &[],
                                });
                                self.queue.write_texture(
                                    wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                                    &rgba,
                                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(mw * 4), rows_per_image: Some(mh) },
                                    size,
                                );
                                tex.create_view(&Default::default())
                            }
                            None => subject_view.cloned().unwrap_or_else(|| self.no_matte.create_view(&Default::default())),
                        };
                        let g = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.shader_layout,
                            entries: &[
                                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&backdrop_view) },
                                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&matte) },
                                wgpu::BindGroupEntry { binding: 3, resource: buf.as_entire_binding() },
                                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&layer_view.unwrap_or_else(|| self.no_matte.create_view(&Default::default()))) },
                            ],
                        });
                        (self.shaders[&key].as_ref().expect("shader has a validated pipeline"), g)
                    },
                };
                {
                    let mut pp = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(&view, wgpu::LoadOp::Load))], ..Default::default() });
                    pp.set_pipeline(pipeline);
                    pp.set_bind_group(0, &group, &[]);
                    pp.draw(0..3, 0..1);
                }
                start += 1;
                continue;
            }
            let special = layer.fx.blend != BlendMode::Normal;
            if special {
                enc.copy_texture_to_texture(
                    self.target.as_image_copy(),
                    self.backdrop.as_image_copy(),
                    wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
                );
            }
            let end = if special || layer.fx.track_matte.is_some() { start + 1 } else { (start..groups.len()).find(|&i| breaks(&layers[i])).unwrap_or(groups.len()) };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(&view, wgpu::LoadOp::Load))], ..Default::default() });
            pass.set_pipeline(if special { &self.replace } else { &self.pipeline });
            let mut clipped = false;
            for (g, layer) in groups[start..end].iter().zip(&layers[start..end]) {
                if !set_clip(&mut pass, layer.fx.clip_rect, self.width, self.height, &mut clipped) { continue; }
                pass.set_bind_group(0, g, &[]);
                pass.draw(0..4, 0..1);
            }
            drop(pass);
            start = end;
        }
        let sample_bytes = self.sample_bytes();
        if let Some(out) = &mut self.nv12 {
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(attach(&out.view, wgpu::LoadOp::Clear(wgpu::Color::BLACK)))], ..Default::default() });
                pass.set_pipeline(&out.pipeline);
                pass.set_bind_group(0, &out.group, &[]);
                pass.draw(0..3, 0..1);
            }
            let (row, rows) = (nv12_row(self.width * sample_bytes), self.height * 3 / 2);
            let buffer = out.frames % 2;
            out.frames += 1;
            enc.copy_texture_to_buffer(
                out.planes.as_image_copy(),
                wgpu::TexelCopyBufferInfo { buffer: &out.readback[buffer], layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(rows) } },
                wgpu::Extent3d { width: self.width, height: rows, depth_or_array_layers: 1 },
            );
            let submission = self.queue.submit([enc.finish()]);
            out.readback[buffer].slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let previous = out.pending.replace((buffer, submission));
            return match (out.deferred, previous) {
                (true, Some(previous)) => self.read_nv12(previous),
                (true, None) => Ok(&[]),
                (false, _) => self.flush(),
            };
        }
        let row = padded_row(self.width);
        enc.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(self.height) },
            },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        let slice = self.readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).context("GPU poll")?;
        {
            let mapped = slice.get_mapped_range().map_err(|e| anyhow::anyhow!("map readback: {e:?}"))?;
            let tight = (self.width * 4) as usize;
            for (y, dst) in self.pixels.chunks_exact_mut(tight).enumerate() {
                let start = y * row as usize;
                dst.copy_from_slice(&mapped[start..start + tight]);
                // Keep the accumulation's alpha for shaders; flatten onto black only at readback.
                for pixel in dst.as_chunks_mut::<4>().0 {
                    if !self.straight_alpha {
                        pixel[3] = 255;
                    } else if pixel[3] < 255 {
                        let a = u32::from(pixel[3]);
                        for c in &mut pixel[..3] {
                            *c = (u32::from(*c) * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
                        }
                    }
                }
            }
        }
        self.readback.unmap();
        Ok(&self.pixels)
    }
}

fn hdr_formats_supported(
    features: wgpu::Features,
    r16: wgpu::TextureFormatFeatures,
    rg16: wgpu::TextureFormatFeatures,
    rgba16f: wgpu::TextureFormatFeatures,
) -> bool {
    let required = wgpu::Features::TEXTURE_FORMAT_16BIT_NORM | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
    let base = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let with_src = base | wgpu::TextureUsages::COPY_SRC;
    features.contains(required)
        && r16.allowed_usages.contains(with_src)
        && r16.flags.contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
        && rg16.allowed_usages.contains(base)
        && rg16.flags.contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
        && rgba16f.allowed_usages.contains(with_src)
        && rgba16f.flags.contains(wgpu::TextureFormatFeatureFlags::FILTERABLE | wgpu::TextureFormatFeatureFlags::BLENDABLE)
}

fn attach(view: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment { view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } }
}

fn nv12_row(width: u32) -> u32 {
    width.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

fn nv12_readback_bytes(width: u32, height: u32, sample_bytes: u32) -> u64 {
    let align = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let row_bytes = (u64::from(width) * u64::from(sample_bytes)).div_ceil(align) * align;
    row_bytes.saturating_mul(u64::from(height) * 3 / 2)
}

fn nv12_output_fits(width: u32, height: u32, sample_bytes: u32, max_dimension: u32, max_buffer_size: u64) -> bool {
    width.is_multiple_of(2)
        && height.is_multiple_of(2)
        && width <= max_dimension
        && u64::from(height) * 3 / 2 <= u64::from(max_dimension)
        && nv12_readback_bytes(width, height, sample_bytes) <= max_buffer_size
}

fn padded_row(width: u32) -> u32 {
    (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Crop, Grade, Rgb, Transform};

    fn px(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    fn baked(look: &Look) -> Vec<f32> {
        plastic_core::color::bake(look.grade.as_ref().unwrap(), plastic_core::color::LUT_SIZE)
    }

    fn near(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
        a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= tol)
    }

    fn solid(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
        c.iter().copied().cycle().take((w * h * 4) as usize).collect()
    }

    #[test]
    fn nv12_output_is_bt709_limited_range_with_averaged_chroma() {
        let mut gpu = Compositor::new(4, 2).unwrap();
        gpu.output_nv12(false).unwrap();
        let mut image = solid(4, 2, [255, 255, 255, 255]);
        image[..8].copy_from_slice(&[255, 0, 0, 255, 255, 0, 0, 255]);
        image[16..24].copy_from_slice(&[255, 0, 0, 255, 255, 0, 0, 255]);
        let look = Look::default();
        let layer = DrawLayer { key: "i", version: 0, pixels: Pixels::Rgba { width: 4, height: 2, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        // Left 2x2 block red, right block white: Y 63 and 235; red is U 102, V 240; white is U 128, V 128.
        let red_then_white = [63, 63, 235, 235, 63, 63, 235, 235, 102, 240, 128, 128];
        assert_eq!(gpu.render(std::slice::from_ref(&layer)).unwrap(), red_then_white);

        let mut gpu = Compositor::new(4, 2).unwrap();
        gpu.output_nv12(true).unwrap();
        assert!(gpu.render(std::slice::from_ref(&layer)).unwrap().is_empty());
        let white = solid(4, 2, [255, 255, 255, 255]);
        let second = DrawLayer { key: "w", version: 0, pixels: Pixels::Rgba { width: 4, height: 2, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert_eq!(gpu.render(&[second]).unwrap(), red_then_white);
        assert_eq!(gpu.flush().unwrap(), [235, 235, 235, 235, 235, 235, 235, 235, 128, 128, 128, 128]);
        assert!(gpu.flush().unwrap().is_empty());
    }

    #[test]
    fn nv12_deferred_output_flushes_a_single_frame_exactly_once() {
        let mut gpu = Compositor::new(2, 2).unwrap();
        gpu.output_nv12(true).unwrap();
        let white = solid(2, 2, [255, 255, 255, 255]);
        let look = Look::default();
        let layer = DrawLayer { key: "white", version: 0, pixels: Pixels::Rgba { width: 2, height: 2, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };

        assert!(gpu.render(std::slice::from_ref(&layer)).unwrap().is_empty());
        assert_eq!(gpu.flush().unwrap(), [235, 235, 235, 235, 128, 128]);
        assert!(gpu.flush().unwrap().is_empty());
    }

    #[test]
    fn nv12_chroma_averages_uneven_colors_in_each_2x2_block() {
        let mut gpu = Compositor::new(2, 2).unwrap();
        gpu.output_nv12(false).unwrap();
        let pixels = [
            255, 0, 0, 255, 0, 255, 0, 255,
            0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let look = Look::default();
        let layer = DrawLayer { key: "colors", version: 0, pixels: Pixels::Rgba { width: 2, height: 2, data: &pixels }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };

        assert_eq!(gpu.render(std::slice::from_ref(&layer)).unwrap(), [63, 173, 32, 235, 128, 128]);
    }

    #[test]
    fn nv12_packed_plane_height_stays_within_gpu_texture_limits() {
        let initial = Compositor::new(2, 2).unwrap();
        let max_height = initial.device.limits().max_texture_dimension_2d & !1;
        let mut gpu = Compositor::new(2, max_height).unwrap();
        let err = gpu.output_nv12(true).unwrap_err();
        assert!(err.to_string().contains("NV12 output exceeds GPU texture limit"), "{err}");
        assert!(!gpu.supports_nv12_output());
    }

    #[test]
    fn contain_fit_transform_and_crop() {
        let mut gpu = Compositor::new(192, 108).unwrap();
        let red = solid(16, 9, [255, 0, 0, 255]);
        let look = Look { transform: Transform { scale: 0.5, x: 480.0, ..Default::default() }, ..Default::default() };
        let layer = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 9, data: &red }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let img = gpu.render(&[layer]).unwrap().to_vec();
        // 192x108 canvas, red fitted to 192x108 then halved, centred at x = 96 + 480*0.1 = 144.
        assert_eq!(px(&img, 192, 144, 54), [255, 0, 0, 255]);
        assert_eq!(px(&img, 192, 144 - 46, 54), [255, 0, 0, 255]);
        assert_eq!(px(&img, 192, 144 - 50, 54), [0, 0, 0, 255]);
        assert_eq!(px(&img, 192, 10, 10), [0, 0, 0, 255]);

        let cropped = Look { crop: Crop { left: 50.0, ..Default::default() }, ..Default::default() };
        let layer = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 9, data: &red }, look: &cropped, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let img = gpu.render(&[layer]).unwrap().to_vec();
        assert_eq!(px(&img, 192, 40, 54), [0, 0, 0, 255]);
        assert_eq!(px(&img, 192, 150, 54), [255, 0, 0, 255]);
    }

    #[test]
    fn source_uv_matches_a_prewarped_source_under_the_animated_mirrored_bubble() {
        use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack};
        use plastic_core::time::Time;
        const W: u32 = 64;
        const H: u32 = 48;
        let mut gpu = Compositor::new(W, H).unwrap();
        let color = |x: u32, y: u32| [(x * 3 + 45) as u8, (y * 4 + 45) as u8, 60, 255];
        let pixels: Vec<_> = (0..H).flat_map(|y| (0..W).flat_map(move |x| color(x, y))).collect();
        let prewarped: Vec<_> = (0..H).flat_map(|y| (0..W).flat_map(move |x| {
            color((x + 8).min(W - 1), y.saturating_sub(4))
        })).collect();
        let authored = Look {
            crop: Crop { top: 12., left: 18., right: 16., bottom: 10. },
            radius_px: 9999.,
            transform: Transform { flip_x: true, ..Default::default() },
            keyframes: vec![
                KeyframeTrack { property: KeyProp::X, ease_in_out: false, keyframes: vec![
                    Keyframe { time: Time::ZERO, value: -180., ease: None },
                    Keyframe { time: Time::from_millis(1000), value: 180., ease: None },
                ], repeat: None },
                KeyframeTrack { property: KeyProp::Scale, ease_in_out: false, keyframes: vec![
                    Keyframe { time: Time::ZERO, value: 0.5333, ease: None },
                    Keyframe { time: Time::from_millis(1000), value: 0.65, ease: None },
                ], repeat: None },
            ],
            ..Default::default()
        };
        let uv = [[1., 0., 8. / W as f32], [0., 1., -4. / H as f32]];
        let mut serial = 0;
        let mut draw = |look: &Look, data: &[u8], source_uv| {
            serial += 1;
            gpu.render(&[DrawLayer {
                key: "composition", version: serial, pixels: Pixels::Rgba { width: W, height: H, data },
                look, fit: true, nudge_y: 0., alpha: 1., fx: LayerFx { source_uv, ..Default::default() },
            }]).unwrap().to_vec()
        };
        let occupied = |pixels: &[u8]| pixels.as_chunks::<4>().0.iter().filter(|p| p[0] > 30).count();
        let mut previous = None;
        for at in [0, 750] {
            let anim = plastic_core::motion::animate(&authored, Time::from_millis(at));
            let mut look = authored.clone();
            (look.transform.x, look.transform.scale, look.radius_px) = (anim.x, anim.scale, anim.radius);
            let correct = draw(&look, &prewarped, None);
            let stabilized = draw(&look, &pixels, Some(uv));
            let off = draw(&look, &pixels, None);
            assert!(stabilized.iter().zip(&correct).all(|(a, b)| a.abs_diff(*b) <= 1));
            assert!(stabilized.iter().zip(&off).filter(|(a, b)| a.abs_diff(**b) > 8).count() > 50);
            assert!(occupied(&stabilized) > 100);
            let square = draw(&Look { radius_px: 0., ..look.clone() }, &prewarped, None);
            assert!(occupied(&square) > occupied(&stabilized) + 20);
            if let Some(before) = previous { assert_ne!(before, stabilized); }
            previous = Some(stabilized);
        }
    }

    #[test]
    fn layout_scissor_clips_fractional_edges_and_resets_between_layers() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let red = solid(16, 16, [255, 0, 0, 255]);
        let blue = solid(16, 16, [0, 0, 255, 255]);
        let look = Look::default();
        let corner = Look { transform: Transform { scale: 0.25, x: 405., y: 405., ..Default::default() }, ..Default::default() };
        let red = DrawLayer { key: "red", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look: &look,
            fit: true, nudge_y: 0., alpha: 1., fx: LayerFx { clip_rect: Some([-0.1, 2.1, 7.1, 9.1]), ..Default::default() } };
        let blue = DrawLayer { key: "blue", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &blue }, look: &corner,
            fit: true, nudge_y: 0., alpha: 1., fx: LayerFx::default() };
        let picture = gpu.render(&[red, blue]).unwrap();
        assert_eq!(px(picture, 16, 0, 2), [255, 0, 0, 255]);
        assert_eq!(px(picture, 16, 7, 9), [255, 0, 0, 255]);
        for (x, y) in [(0, 1), (8, 9), (7, 10)] {
            assert_eq!(px(picture, 16, x, y), [0, 0, 0, 255]);
        }
        assert_eq!(px(picture, 16, 14, 14), [0, 0, 255, 255]);
    }

    #[test]
    fn nv12_grade_and_radius() {
        let mut gpu = Compositor::new(64, 64).unwrap();
        // Mid grey in limited range: Y = 126, Cb = Cr = 128.
        let mut nv12 = vec![126u8; 64 * 64];
        nv12.extend(vec![128u8; 64 * 32]);
        let plain = Look::default();
        let layer = DrawLayer { key: "v", version: 1, pixels: Pixels::Nv12 { width: 64, height: 64, data: &nv12 }, look: &plain, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let grey = px(gpu.render(&[layer]).unwrap(), 64, 32, 32);
        assert!((grey[0] as i32 - 128).abs() <= 1 && grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");

        let gained = Look {
            grade: Some(Grade { offset: Rgb::default(), lift: Rgb::default(), gamma: Rgb::default(), gain: Rgb::new(0.5, 0.0, -0.5), saturation: 1.0 }),
            radius_px: 20.0,
            ..Default::default()
        };
        let lut = baked(&gained);
        let layer = DrawLayer { key: "v", version: 1, pixels: Pixels::Nv12 { width: 64, height: 64, data: &nv12 }, look: &gained, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { lut: Some((1, &lut)), ..Default::default() } };
        let img = gpu.render(&[layer]).unwrap();
        let c = px(img, 64, 32, 32);
        assert!((c[0] as i32 - 192).abs() <= 2 && (c[2] as i32 - 64).abs() <= 2, "{c:?}");
        assert_eq!(px(img, 64, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn more_than_cache_capacity_layers_render_in_order() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let red = solid(8, 8, [255, 0, 0, 255]);
        let look = Look::default();
        let keys: Vec<_> = (0..65).map(|i| format!("layer:{i}")).collect();
        let layers: Vec<_> = keys.iter().map(|key| DrawLayer {
            key, version: 0,
            pixels: Pixels::Rgba { width: 8, height: 8, data: &red },
            look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default(),
        }).collect();
        assert_eq!(px(gpu.render(&layers).unwrap(), 8, 4, 4), [255, 0, 0, 255]);
    }

    #[test]
    fn asymmetric_crop_flips_before_rotation_about_uncropped_center() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let mut image = solid(16, 8, [255, 0, 0, 255]);
        for row in image.as_chunks_mut::<64>().0 {
            for p in row[8 * 4..].as_chunks_mut::<4>().0 { p.copy_from_slice(&[0, 0, 255, 255]); }
        }
        let look = Look {
            crop: Crop { left: 25.0, bottom: 50.0, ..Default::default() },
            transform: Transform { flip_x: true, rotation: 90.0, ..Default::default() },
            ..Default::default()
        };
        let layer = DrawLayer { key: "crop", version: 0, pixels: Pixels::Rgba { width: 16, height: 8, data: &image }, look: &look, fit: false, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let rendered = gpu.render(&[layer]).unwrap();
        assert_eq!(px(rendered, 32, 17, 9), [0, 0, 255, 255]);
        assert_eq!(px(rendered, 32, 17, 18), [255, 0, 0, 255]);
        for (x, y) in [(15, 9), (21, 9), (17, 7), (17, 21)] {
            assert_eq!(px(rendered, 32, x, y), [0, 0, 0, 255], "({x},{y})");
        }
    }

    #[test]
    fn radius_uses_output_pixels_and_one_pixel_smoothstep() {
        let white = solid(64, 64, [255, 255, 255, 255]);
        let look = Look { radius_px: 10.0, ..Default::default() };
        for size in [64, 128] {
            let mut gpu = Compositor::new(size, size).unwrap();
            let layer = DrawLayer { key: "rounded", version: 0, pixels: Pixels::Rgba { width: 64, height: 64, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
            let image = gpu.render(&[layer]).unwrap();
            assert_eq!(px(image, size, 0, 0), [0, 0, 0, 255]);
            assert_eq!(px(image, size, 2, 2), [87, 87, 87, 255]);
            assert_eq!(px(image, size, 9, 0), [255, 255, 255, 255]);
        }
    }

    #[test]
    fn premultiplied_grade_and_opacity_are_gamma_encoded() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let image = solid(8, 8, [64, 32, 16, 128]);
        let look = Look {
            grade: Some(Grade {
                offset: Rgb::new(0.5, 0.0, 0.0),
                lift: Rgb::new(0.0, 0.5, 0.0),
                gamma: Rgb::default(),
                gain: Rgb::new(0.0, 0.0, 1.0),
                saturation: 0.0,
            }),
            opacity: 0.5,
            ..Default::default()
        };
        let lut = baked(&look);
        let layer = DrawLayer { key: "grade", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 0.5, fx: LayerFx { lut: Some((2, &lut)), ..Default::default() } };
        let got = px(gpu.render(&[layer]).unwrap(), 8, 4, 4);
        assert!(near(got, [15, 15, 15, 255], 2), "{got:?}");
    }

    #[test]
    fn nv12_non_neutral_chroma_uses_limited_bt709() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let mut image = vec![81; 8 * 8];
        image.extend([90, 240].into_iter().cycle().take(8 * 4));
        let look = Look::default();
        let layer = DrawLayer { key: "bt709", version: 0, pixels: Pixels::Nv12 { width: 8, height: 8, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert_eq!(px(gpu.render(&[layer]).unwrap(), 8, 4, 4), [255, 24, 0, 255]);
    }

    #[test]
    fn all_grade_wheels_precede_saturation_and_clamping() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let image = solid(8, 8, [64, 128, 192, 255]);
        let look = Look {
            grade: Some(Grade {
                offset: Rgb::new(0.4, -0.2, 0.1),
                lift: Rgb::new(0.2, 0.1, -0.3),
                gamma: Rgb::new(0.5, -0.25, 0.75),
                gain: Rgb::new(-0.2, 0.4, 0.1),
                saturation: 1.5,
            }),
            ..Default::default()
        };
        let lut = baked(&look);
        let layer = DrawLayer { key: "wheels", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { lut: Some((3, &lut)), ..Default::default() } };
        let got = px(gpu.render(&[layer]).unwrap(), 8, 4, 4);
        assert!(near(got, [97, 145, 255, 255], 3), "{got:?}");
    }

    #[test]
    fn same_slot_different_versions_preserve_each_layer() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let red = solid(8, 8, [255, 0, 0, 255]);
        let blue = solid(8, 8, [0, 0, 255, 255]);
        let left = Look { crop: Crop { right: 50.0, ..Default::default() }, ..Default::default() };
        let right = Look { crop: Crop { left: 50.0, ..Default::default() }, ..Default::default() };
        let layers = [
            DrawLayer { key: "same", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &red }, look: &left, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() },
            DrawLayer { key: "same", version: 1, pixels: Pixels::Rgba { width: 8, height: 8, data: &blue }, look: &right, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() },
        ];
        let image = gpu.render(&layers).unwrap();
        assert_eq!(px(image, 8, 1, 4), [255, 0, 0, 255]);
        assert_eq!(px(image, 8, 6, 4), [0, 0, 255, 255]);
    }

    #[test]
    fn inactive_texture_cache_is_bounded_by_bytes() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let image = solid(1024, 1024, [17, 34, 51, 255]);
        let look = Look::default();
        for i in 0..40 {
            let key = format!("image:{i}");
            let layer = DrawLayer { key: &key, version: 0, pixels: Pixels::Rgba { width: 1024, height: 1024, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
            assert_eq!(px(gpu.render(&[layer]).unwrap(), 8, 4, 4), [17, 34, 51, 255]);
        }
        let bytes: u64 = gpu.slots.values().map(Slot::bytes).sum();
        println!("retained GPU texture payload bytes: {bytes}");
        assert!(bytes <= 128 * 1024 * 1024, "retained texture bytes: {bytes}");
    }

    #[test]
    fn zero_canvas_dimensions_return_error() {
        let error = Compositor::new(0, 8).err().expect("zero canvas must fail");
        assert_eq!(error.to_string(), "canvas dimensions must be positive");
    }

    #[test]
    fn oversized_canvas_dimensions_return_error() {
        let error = Compositor::new(u32::MAX, 8).err().expect("oversized canvas must fail");
        assert!(error.to_string().contains("exceed GPU texture limit"), "{error}");
    }

    #[test]
    fn truncated_rgba_returns_error_and_next_frame_renders() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let look = Look::default();
        let bad = DrawLayer { key: "short", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &[0; 4] }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert_eq!(gpu.render(&[bad]).unwrap_err().to_string(), "layer short: pixel buffer has 4 bytes; requires 256");
        let image = solid(8, 8, [25, 50, 75, 255]);
        let good = DrawLayer { key: "short", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert_eq!(px(gpu.render(&[good]).unwrap(), 8, 4, 4), [25, 50, 75, 255]);
    }

    #[test]
    fn truncated_nv12_returns_error() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let look = Look::default();
        let bad = DrawLayer { key: "short", version: 0, pixels: Pixels::Nv12 { width: 8, height: 8, data: &[0; 4] }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert_eq!(gpu.render(&[bad]).unwrap_err().to_string(), "layer short: pixel buffer has 4 bytes; requires 96");
    }

    #[test]
    fn odd_nv12_dimensions_return_error() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let look = Look::default();
        let bad = DrawLayer { key: "odd", version: 0, pixels: Pixels::Nv12 { width: 7, height: 8, data: &[128; 96] }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert_eq!(gpu.render(&[bad]).unwrap_err().to_string(), "layer odd: NV12 dimensions must be even");
    }

    #[test]
    fn sliders_and_blend_modes() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let grey = solid(8, 8, [64, 64, 64, 255]);
        let look = Look::default();
        let up = plastic_core::color::Sliders { exposure: 1.0, ..Default::default() };
        let layer = DrawLayer { key: "s", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &grey }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { sliders: Some(&up), ..Default::default() } };
        let got = px(gpu.render(&[layer]).unwrap(), 8, 4, 4);
        assert!(near(got, [128, 128, 128, 255], 1), "exposure +1 doubles: {got:?}");

        let half = solid(8, 8, [128, 128, 128, 255]);
        let base = DrawLayer { key: "b", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &half }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let mul = DrawLayer { key: "m", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &half }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blend: BlendMode::Multiply, ..Default::default() } };
        let got = px(gpu.render(&[base, mul]).unwrap(), 8, 4, 4);
        assert!(near(got, [64, 64, 64, 255], 1), "multiply 0.5*0.5: {got:?}");
        let base = DrawLayer { key: "b", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &half }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let scr = DrawLayer { key: "m", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &half }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blend: BlendMode::Screen, ..Default::default() } };
        let got = px(gpu.render(&[base, scr]).unwrap(), 8, 4, 4);
        assert!(near(got, [192, 192, 192, 255], 1), "screen: {got:?}");
    }

    #[test]
    fn review_shadow_survives_blend_mode_and_mask() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let image = solid(32, 32, [128, 128, 128, 255]);
        let base = solid(32, 32, [64, 64, 64, 255]);
        let plain = Look::default();
        let mut look = Look {
            fx: serde_json::from_value(serde_json::json!({
                "mask": {"shape": {"type":"rect", "x":0.5, "y":0.5, "w":0.25, "h":0.25}},
                "dropShadow": {"color":"#ff0000", "opacity":1, "distance":270, "angle":180, "blur":0}
            })).unwrap(),
            ..Look::default()
        };
        look.transform.scale = 0.5;
        let project: plastic_core::model::Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p", "media": {}, "tracks": [],
            "canvas": {"width":32, "height":32, "fps":30, "sample_rate":48000}
        })).unwrap();
        let item = serde_json::from_value(serde_json::json!({
            "id":"i", "name":"i", "start":0, "end":"1s", "type":"image", "media":"m", "look":plain
        })).unwrap();
        let pro = crate::fx::prepare(&crate::fx::Layer {
            project: &project, item: &item, look: &look, local: plastic_core::time::Time::ZERO, canvas: (32, 32),
        }).unwrap();
        let layers = |blend| [
            DrawLayer { key: "base", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &base }, look: &plain, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() },
            DrawLayer { key: "top", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blend, pro: Some(&pro), ..Default::default() } },
        ];
        let normal = gpu.render(&layers(BlendMode::Normal)).unwrap();
        assert_eq!(px(normal, 32, 24, 16), [255, 0, 0, 255]);
        let multiply = gpu.render(&layers(BlendMode::Multiply)).unwrap();
        assert_eq!(px(multiply, 32, 16, 16), [32, 32, 32, 255]);
        assert_eq!(px(multiply, 32, 24, 16), [64, 0, 0, 255]);
        assert_eq!(px(multiply, 32, 28, 16), [64, 64, 64, 255]);
    }

    #[test]
    fn blur_softens_an_edge() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let mut img = solid(32, 32, [0, 0, 0, 255]);
        for y in 0..32 {
            for x in 16..32 {
                let i = (y * 32 + x) * 4;
                img[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let look = Look::default();
        let sharp = DrawLayer { key: "e", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &img }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert_eq!(px(gpu.render(&[sharp]).unwrap(), 32, 15, 16)[0], 0);
        let soft = DrawLayer { key: "e", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &img }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blur: 2.0, ..Default::default() } };
        let v = px(gpu.render(&[soft]).unwrap(), 32, 15, 16)[0];
        assert!(v > 30 && v < 225, "blurred edge pixel {v}");
    }

    fn post_layer<'a>(dummy: &'a [u8], look: &'a Look, post: crate::pass::Post<'a>) -> DrawLayer<'a> {
        DrawLayer { key: "post", version: 0, pixels: Pixels::Rgba { width: 1, height: 1, data: dummy }, look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { post: Some(post), ..Default::default() } }
    }

    #[test]
    fn glsl_shader_pass_reads_everything_beneath() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let red = solid(16, 16, [255, 0, 0, 255]);
        let look = Look::default();
        let dummy = [0u8; 4];
        let mut params = std::collections::BTreeMap::new();
        params.insert("strength".to_string(), vec![1.0]);
        let src = "#version 300 es\nprecision highp float;\nvoid main() {\n  vec4 c = texture(u_input, v_uv);\n  float l = dot(c.rgb, vec3(0.299, 0.587, 0.114));\n  fragColor = vec4(mix(c.rgb, vec3(l), strength), c.a);\n}\n";
        let base = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let sp = crate::pass::ShaderPass { source: src, params: &params, time: 0.0, duration: 1.0, weight: 1.0, region: 0, matte: None };
        let got = px(gpu.render(&[base, post_layer(&dummy, &look, crate::pass::Post::Shader(sp))]).unwrap(), 16, 8, 8);
        // Rec.601 luma of pure red is 0.299 -> 76.
        assert!(near(got, [76, 76, 76, 255], 2), "{got:?}");

        let half = crate::pass::ShaderPass { weight: 0.5, ..sp };
        let base = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let got = px(gpu.render(&[base, post_layer(&dummy, &look, crate::pass::Post::Shader(half))]).unwrap(), 16, 8, 8);
        assert!(near(got, [166, 38, 38, 255], 2), "half mix: {got:?}");

        let broken = crate::pass::ShaderPass { source: "void main() { fragColor = nope; }", ..sp };
        let base = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let error = gpu.render(&[base, post_layer(&dummy, &look, crate::pass::Post::Shader(broken))]).unwrap_err().to_string();
        assert!(error.starts_with("shader post:") && error.contains("Unknown variable: nope"), "{error}");
    }

    #[test]
    fn shader_preflight_matches_the_graphics_pipeline() {
        let gpu = Compositor::new(16, 16).unwrap();
        let params = Default::default();
        for (source, accepted) in [
            ("void main() { fragColor = vec4(v_uv, 0., 1.); }", true),
            ("void broken() {}", false),
            ("void main() { fragColor = unknown; }", false),
            ("layout(location=1) in vec2 extra;\nvoid main() { fragColor = vec4(extra, 0., 1.); }", false),
            ("layout(set=0,binding=4) uniform texture2D extra;\nvoid main() { fragColor = texture(sampler2D(extra,pl_samp), v_uv); }", false),
            ("void main() { gl_FragDepth = 0.5; fragColor = vec4(1.); }", false),
            ("layout(set=0,binding=0) uniform sampler wrong;\n#define pl_input_tex pl_matte_tex\nvoid main() { fragColor = texture(sampler2D(pl_matte_tex, wrong), v_uv); }", false),
        ] {
            let wrapped = crate::pass::wrap_glsl(source, &params);
            let cpu = crate::pass::validate_wrapped_glsl(&wrapped, source);
            let gpu = gpu.compile_shader_pipeline(wrapped.text);
            assert_eq!(gpu.is_ok(), accepted, "{source}: {gpu:?}");
            assert_eq!(cpu.is_ok(), accepted, "{source}: {cpu:?}; GPU {gpu:?}");
        }
    }

    #[test]
    fn shader_preflight_and_render_support_all_inputs() {
        let source = r#"#version 300 es
precision highp float;
#define COUNT 2
#if COUNT == 2
highp float sample_inputs(vec2 uv) {
    float sum = 0.0;
    for (int i = 0; i < COUNT; ++i) { sum += 0.25; }
    return sum + texture(u_input, uv).r + texture(u_matte, uv).r;
}
#endif
void main() {
    bool ok = sample_inputs(v_uv) == 2.5 &&
        u_time == 0.25 && u_duration == 0.5 && u_progress == 0.5 &&
        u_hasMatte == 1.0 && u_resolution == vec2(16.0) &&
        pl_amount == 1.0 && pl_region == 1.0 &&
        a == 0.125 && b == vec2(0.25, 0.5) && c == vec3(0.25, 0.5, 0.75) &&
        d == 0.5 && e == vec4(0.125, 0.25, 0.5, 1.0);
    fragColor = ok ? vec4(0.0, 1.0, 0.0, 1.0) : vec4(0.0, 0.0, 1.0, 1.0);
}"#;
        let params = [
            ("a".into(), vec![0.125]), ("b".into(), vec![0.25, 0.5]),
            ("c".into(), vec![0.25, 0.5, 0.75]), ("d".into(), vec![0.5]),
            ("e".into(), vec![0.125, 0.25, 0.5, 1.0]),
        ].into();
        let mut gpu = Compositor::new(16, 16).unwrap();
        let red = solid(16, 16, [255, 0, 0, 255]);
        let look = Look::default();
        let base = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let dummy = solid(16, 16, [0; 4]);
        let pass = crate::pass::ShaderPass { source, params: &params, time: 0.25, duration: 0.5, weight: 1.0, region: 1, matte: Some((1, 1, &[255])) };
        let image = gpu.render(&[base, post_layer(&dummy, &look, crate::pass::Post::Shader(pass))]).unwrap();
        assert_eq!(px(image, 16, 8, 8), [0, 255, 0, 255]);
    }

    #[test]
    fn shader_cache_uses_the_current_source_lines_and_uniforms() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let dummy = solid(16, 16, [0; 4]);
        let look = Look::default();
        let mut render = |source, params| {
            let pass = crate::pass::ShaderPass { source, params, time: 0.0, duration: 1.0, weight: 1.0, region: 0, matte: None };
            gpu.render(&[post_layer(&dummy, &look, crate::pass::Post::Shader(pass))]).map(|image| px(image, 16, 8, 8))
        };
        let no_params = Default::default();
        let source = "void main() { fragColor = vec4(tint, 1.0); }";
        let prefixed = format!("#version 300 es\nprecision highp float;\n{source}");
        for (line, source) in [(1, source), (3, prefixed.as_str())] {
            let error = render(source, &no_params).unwrap_err().to_string();
            assert!(error.starts_with(&format!("shader post: source line {line}:")), "{error}");
        }
        let red = [("tint".to_owned(), vec![1.0, 0.0, 0.0])].into();
        let blue = [("tint".to_owned(), vec![0.0, 0.0, 1.0])].into();
        assert_eq!(render(source, &red).unwrap(), [255, 0, 0, 255]);
        assert_eq!(render(source, &blue).unwrap(), [0, 0, 255, 255]);
    }

    #[test]
    fn subject_region_follows_the_person_matte() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let red = solid(16, 16, [255, 0, 0, 255]);
        let look = Look::default();
        let dummy = [0u8; 4];
        let params = std::collections::BTreeMap::new();
        // Matte rows are bottom-first: the first 8 rows (the bottom half of the frame) are the person.
        let matte: Vec<u8> = (0..16).flat_map(|row| [if row < 8 { 255 } else { 0 }; 16]).collect();
        let src = "void main() { fragColor = vec4(0.0, 0.0, 1.0, 1.0); }";
        let sp = crate::pass::ShaderPass { source: src, params: &params, time: 0.0, duration: 1.0, weight: 1.0, region: 1, matte: Some((16, 16, &matte)) };
        let base = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let img = gpu.render(&[base, post_layer(&dummy, &look, crate::pass::Post::Shader(sp))]).unwrap().to_vec();
        assert_eq!(px(&img, 16, 8, 14), [0, 0, 255, 255], "person (bottom) gets the shader");
        assert_eq!(px(&img, 16, 8, 1), [255, 0, 0, 255], "background (top) is left alone");
        let bg = crate::pass::ShaderPass { region: 2, ..sp };
        let base = DrawLayer { key: "r", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let img = gpu.render(&[base, post_layer(&dummy, &look, crate::pass::Post::Shader(bg))]).unwrap().to_vec();
        assert_eq!(px(&img, 16, 8, 14), [255, 0, 0, 255]);
        assert_eq!(px(&img, 16, 8, 1), [0, 0, 255, 255]);
    }

    #[test]
    fn shader_matte_is_grayscale_and_accumulates_only_transformed_subjects_beneath_each_pass() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let red = solid(16, 16, [255, 0, 0, 255]);
        let clear = [0; 4];
        let look = Look::default();
        let mut left = Look::default();
        left.transform.x = -270.;
        left.transform.scale = 0.5;
        let mut right = left.clone();
        right.transform.x = 270.;
        // Use transparent colors to distinguish the source layers' alpha from their RGB.
        let subject = |key, look| DrawLayer { key, version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &red }, look, fit: true, nudge_y: 0.0, alpha: 0.5, fx: LayerFx::default() };
        let params = Default::default();
        let probe = crate::pass::ShaderPass {
            source: "void main() { vec4 m = texture(u_matte, v_uv); fragColor = u_hasMatte > 0.5 ? vec4(m.gb, m.a, 1.) : vec4(0., 0., 0., 1.); }",
            params: &params, time: 0., duration: 1., weight: 1., region: 0, matte: None,
        };
        let paint = |source| post_layer(&clear, &look, crate::pass::Post::Shader(crate::pass::ShaderPass { source, ..probe }));
        let layers = [
            subject("left", &left), paint(probe.source), subject("right", &right),
            paint("void main() { vec4 m = texture(u_matte, v_uv); fragColor = vec4(m.r, texture(u_input, v_uv).g, m.a, 1.); }"),
        ];
        let image = gpu.render_with_subjects(&layers, &[0, 2]).unwrap();
        assert!(near(px(image, 16, 4, 8), [128, 128, 255, 255], 1));
        // At this pixel the first pass had no subject. The second sees a new half-alpha subject.
        assert!(near(px(image, 16, 12, 8), [128, 0, 255, 255], 1));
        assert_eq!(px(image, 16, 4, 1), [0, 0, 255, 255]);
        let image = gpu.render_with_subjects(&layers, &[2]).unwrap();
        assert_eq!(px(image, 16, 4, 8), [0, 0, 255, 255], "no matte leaks from the previous frame");
        assert!(near(px(image, 16, 12, 8), [128, 0, 255, 255], 1));
    }

    #[test]
    fn shader_matte_uses_the_rotated_flipped_and_cropped_layer_alpha() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let mut source = solid(16, 16, [0; 4]);
        for (i, pixel) in source.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if i % 16 < 8 && i / 16 < 8 {
                pixel.copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let look = Look {
            transform: Transform { rotation: 90.0, flip_x: true, ..Default::default() },
            crop: Crop { left: 25.0, bottom: 50.0, ..Default::default() },
            ..Default::default()
        };
        let subject = DrawLayer {
            key: "subject", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &source },
            look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default(),
        };
        let clear = [0; 4];
        let post_look = Look::default();
        let params = Default::default();
        let probe = post_layer(&clear, &post_look, crate::pass::Post::Shader(crate::pass::ShaderPass {
            source: "void main() { fragColor = vec4(texture(u_matte, v_uv).rr, 1. - u_hasMatte, 1.); }",
            params: &params, time: 0., duration: 1., weight: 1., region: 0, matte: None,
        }));
        let layers = [subject, probe];
        let image = gpu.render_with_subjects(&layers, &[0]).unwrap();
        assert_eq!(px(image, 16, 12, 10), [255, 255, 0, 255]);
        for (x, y) in [(5, 10), (12, 6), (12, 14)] {
            assert_eq!(px(image, 16, x, y), [0, 0, 0, 255]);
        }
        let image = gpu.render_with_subjects(&layers, &[]).unwrap();
        assert_eq!(px(image, 16, 12, 10), [0, 0, 255, 255]);
    }

    #[test]
    fn shader_uv_is_gl_oriented() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let look = Look::default();
        let dummy = [0u8; 4];
        let params = std::collections::BTreeMap::new();
        // v_uv.y is 0 at the bottom: paint the bottom half white.
        let src = "void main() { fragColor = v_uv.y < 0.5 ? vec4(1.0) : vec4(0.0, 0.0, 0.0, 1.0); }";
        let sp = crate::pass::ShaderPass { source: src, params: &params, time: 0.0, duration: 1.0, weight: 1.0, region: 0, matte: None };
        let img = gpu.render(&[post_layer(&dummy, &look, crate::pass::Post::Shader(sp))]).unwrap().to_vec();
        assert_eq!(px(&img, 16, 8, 14)[0], 255);
        assert_eq!(px(&img, 16, 8, 1)[0], 0);
    }

    #[test]
    fn shader_input_preserves_uncovered_and_translucent_alpha() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let look = Look::default();
        let dummy = [0u8; 4];
        let params = std::collections::BTreeMap::new();
        let sp = crate::pass::ShaderPass {
            source: "void main() { float a = texture(u_input, v_uv).a; fragColor = vec4(a, 1.0-a, 0.0, 1.0); }",
            params: &params, time: 0.0, duration: 1.0, weight: 1.0, region: 0, matte: None,
        };
        let pass = || post_layer(&dummy, &look, crate::pass::Post::Shader(sp));
        assert_eq!(px(gpu.render(&[pass()]).unwrap(), 16, 8, 8), [0, 255, 0, 255]);
        let pixels = solid(16, 16, [64, 0, 0, 128]);
        let base = DrawLayer { key: "half", version: 0, pixels: Pixels::Rgba { width: 16, height: 16, data: &pixels }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert!(near(px(gpu.render(&[base, pass()]).unwrap(), 16, 8, 8), [128, 127, 0, 255], 1));
    }

    #[test]
    fn malformed_shader_matte_returns_error_and_render_can_retry() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let look = Look::default();
        let dummy = [0u8; 4];
        let params = std::collections::BTreeMap::new();
        let sp = crate::pass::ShaderPass {
            source: "void main() { fragColor = vec4(1.0); }",
            params: &params, time: 0.0, duration: 1.0, weight: 1.0, region: 1,
            matte: Some((16, 16, &[255])),
        };
        let result = gpu.render(&[post_layer(&dummy, &look, crate::pass::Post::Shader(sp))]);
        assert!(result.unwrap_err().to_string().contains("matte buffer"));
        let sp = crate::pass::ShaderPass { matte: Some((0, 16, &[])), ..sp };
        assert!(gpu.render(&[post_layer(&dummy, &look, crate::pass::Post::Shader(sp))]).unwrap_err().to_string().contains("matte dimensions"));
        assert!(gpu.render(&[]).unwrap().as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
    }

    #[test]
    fn empty_shader_param_preserves_following_scalar_alignment() {
        let mut gpu = Compositor::new(16, 16).unwrap();
        let look = Look::default();
        let dummy = [0u8; 4];
        let mut params = std::collections::BTreeMap::new();
        params.insert("a_unused".into(), Vec::new());
        params.insert("b_strength".into(), vec![0.5]);
        let sp = crate::pass::ShaderPass {
            source: "void main() { fragColor = vec4(b_strength, 0.0, 0.0, 1.0); }",
            params: &params, time: 0.0, duration: 1.0, weight: 1.0, region: 0, matte: None,
        };
        let image = gpu.render(&[post_layer(&dummy, &look, crate::pass::Post::Shader(sp))]).unwrap();
        assert!(near(px(image, 16, 8, 8), [128, 0, 0, 255], 1));
    }

    #[test]
    fn vignette_darkens_corners() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let white = solid(32, 32, [255, 255, 255, 255]);
        let look = Look::default();
        let dummy = [0u8; 4];
        let fx = crate::pass::Effects { vignette: Some((1.0, 0.3, 0.3)), ..Default::default() };
        let base = DrawLayer { key: "w", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let img = gpu.render(&[base, post_layer(&dummy, &look, crate::pass::Post::Effects(fx))]).unwrap().to_vec();
        assert!(px(&img, 32, 16, 16)[0] > 240, "centre stays bright");
        assert!(px(&img, 32, 0, 0)[0] < 40, "corner darkened: {:?}", px(&img, 32, 0, 0));
    }

    #[test]
    fn first_blend_layer_uses_this_frames_black_backdrop() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let look = Look::default();
        let red = solid(8, 8, [255, 0, 0, 255]);
        let white = solid(8, 8, [255, 255, 255, 255]);
        let layer = |pixels, blend| DrawLayer { key: "first", version: blend_id(blend) as u64, pixels: Pixels::Rgba { width: 8, height: 8, data: pixels }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blend, ..Default::default() } };
        assert_eq!(px(gpu.render(&[layer(&red, BlendMode::Normal)]).unwrap(), 8, 4, 4), [255, 0, 0, 255]);
        assert_eq!(px(gpu.render(&[layer(&white, BlendMode::Multiply)]).unwrap(), 8, 4, 4), [0, 0, 0, 255]);
    }

    #[test]
    fn more_than_cache_capacity_luts_render_and_remain_bounded() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let look = Look::default();
        let white = solid(8, 8, [255, 255, 255, 255]);
        let keys: Vec<_> = (0..65).map(|i| format!("lut:{i}")).collect();
        let tables: Vec<Vec<f32>> = (0..65).map(|i| [i as f32 / 64.0, 0.0, 0.0, 1.0].repeat(plastic_core::color::LUT_SIZE.pow(3))).collect();
        let layers: Vec<_> = keys.iter().zip(&tables).enumerate().map(|(i, (key, table))| DrawLayer {
            key, version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0,
            fx: LayerFx { lut: Some((i as u64, table)), ..Default::default() },
        }).collect();
        assert_eq!(px(gpu.render(&layers).unwrap(), 8, 4, 4), [255, 0, 0, 255]);
        assert!(gpu.luts.len() <= 64);
    }

    #[test]
    fn a_secondary_lut_that_fills_the_cache_keeps_the_same_layers_primary_lut() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let look = Look::default();
        let white = solid(8, 8, [255, 255, 255, 255]);
        let keys: Vec<_> = (0..64).map(|i| format!("lut:{i}")).collect();
        let tables: Vec<Vec<f32>> = (0..64).map(|i| [i as f32 / 63.0, 0.0, 0.0, 1.0].repeat(plastic_core::color::LUT_SIZE.pow(3))).collect();
        let mut layers: Vec<_> = keys.iter().zip(&tables).enumerate().skip(1).map(|(i, (key, table))| DrawLayer {
            key, version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0,
            fx: LayerFx { lut: Some((i as u64, table)), ..Default::default() },
        }).collect();
        // The 64th distinct LUT: a primary that fits, then a secondary that clears the cache on insert.
        let green = std::sync::Arc::new([0.0, 1.0, 0.0, 1.0].repeat(plastic_core::color::LUT_SIZE.pow(3)));
        let pro = crate::fx::Prepared { uniform: [[0.0; 4]; crate::fx::SLOTS], lut2: Some((1000, green)), ..Default::default() };
        layers.push(DrawLayer {
            key: &keys[0], version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0,
            fx: LayerFx { lut: Some((0, &tables[0])), pro: Some(&pro), ..Default::default() },
        });
        assert_eq!(px(gpu.render(&layers).unwrap(), 8, 4, 4), [0, 0, 0, 255]);
    }

    #[test]
    fn radial_transition_reveals_center_before_corners() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let white = solid(32, 32, [255, 255, 255, 255]);
        let look = Look::default();
        let layer = DrawLayer { key: "radial", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { transition: Some((4, 0.5, false)), ..Default::default() } };
        let image = gpu.render(&[layer]).unwrap();
        assert_eq!(px(image, 32, 16, 16), [255, 255, 255, 255]);
        assert_eq!(px(image, 32, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn chromatic_transition_offsets_red_and_blue_radially() {
        let mut gpu = Compositor::new(100, 100).unwrap();
        let image: Vec<u8> = (0..100).flat_map(|_| (0..100).flat_map(|x| [x * 2, 80, x * 2, 255])).collect();
        let look = Look::default();
        let layer = DrawLayer { key: "chromatic", version: 0, pixels: Pixels::Rgba { width: 100, height: 100, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { transition: Some((2, 0.5, false)), ..Default::default() } };
        let got = px(gpu.render(&[layer]).unwrap(), 100, 74, 50);
        assert!(near(got, [154, 80, 142, 255], 1), "{got:?}");
    }

    #[test]
    fn film_burn_adds_warm_glow() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let black = solid(32, 32, [0, 0, 0, 255]);
        let look = Look::default();
        let layer = |pixels, mode, progress, invert| DrawLayer { key: "procedural", version: mode as u64, pixels: Pixels::Rgba { width: 32, height: 32, data: pixels }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { transition: Some((mode, progress, invert)), ..Default::default() } };
        let image = gpu.render(&[layer(&black, 1, 0.5, false)]).unwrap();
        assert!(image.as_chunks::<4>().0.iter().any(|p| p[0] > 50 && p[0] > p[1] && p[1] > p[2]));
    }

    #[test]
    fn outgoing_ink_bleed_masks_the_layer_at_the_window_end() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let white = solid(32, 32, [255, 255, 255, 255]);
        let look = Look::default();
        let layer = DrawLayer { key: "ink", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { transition: Some((3, 1.0, true)), ..Default::default() } };
        let image = gpu.render(&[layer]).unwrap();
        assert!(image.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
    }

    #[test]
    fn glitch_transition_applies_scanline_modulation() {
        let mut gpu = Compositor::new(32, 32).unwrap();
        let image = solid(32, 32, [128, 128, 128, 255]);
        let look = Look::default();
        let layer = DrawLayer { key: "glitch", version: 0, pixels: Pixels::Rgba { width: 32, height: 32, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { transition: Some((5, 0.5, false)), ..Default::default() } };
        let output = gpu.render(&[layer]).unwrap();
        for y in 0..32 {
            let scan = 0.9 + 0.1 * (((y as f32 + 0.5) * 1.08) + 90.0).sin();
            let value = 128.0 * (1.0 + (scan - 1.0) * 0.28);
            let normal = [value.round() as u8, value.round() as u8, value.round() as u8, 255];
            let block = [(value * 0.94).round() as u8, (value * 0.94).round() as u8, (value * 0.94).round() as u8, 255];
            let got = px(output, 32, 16, y);
            assert!(near(got, normal, 1) || near(got, block, 1), "row {y}: {got:?}, expected {normal:?} or {block:?}");
        }
    }

    #[test]
    fn blur_prefilters_minified_rgba_and_nv12_sources() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let rgba: Vec<u8> = (0..64).flat_map(|_| (0..64).flat_map(|x| if x % 8 < 3 { [0, 0, 0, 255] } else { [255; 4] })).collect();
        let mut nv12: Vec<u8> = (0..64).flat_map(|_| (0..64).map(|x| if x % 8 < 3 { 16 } else { 235 })).collect();
        nv12.extend([128; 64 * 32]);
        let look = Look::default();
        for pixels in [Pixels::Rgba { width: 64, height: 64, data: &rgba }, Pixels::Nv12 { width: 64, height: 64, data: &nv12 }] {
            let layer = DrawLayer { key: "mip", version: 0, pixels, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blur: 1.0, ..Default::default() } };
            let got = px(gpu.render(&[layer]).unwrap(), 8, 4, 4);
            assert!(near(got, [159, 159, 159, 255], 2), "{got:?}");
        }
    }

    #[test]
    fn lut_half_packing_uses_nearest_even_at_midpoints() {
        assert_eq!(f16_bits(0.0), 0);
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(0.5 + 1.0 / 4096.0), 0x3800);
        assert_eq!(f16_bits(0.5 + 3.0 / 4096.0), 0x3802);
        assert_eq!(f16_bits(2.0_f32.powi(-25)), 0);
        assert_eq!(f16_bits(2.0_f32.powi(-24)), 1);
    }

    #[test]
    fn all_slider_fields_match_the_scalar_reference_on_gpu() {
        let mut gpu = Compositor::new(8, 1).unwrap();
        let image = [0, 0, 0, 255, 255, 255, 255, 255, 33, 91, 177, 255, 240, 30, 10, 255, 9, 203, 65, 255, 11, 53, 221, 255, 63, 64, 65, 255, 128, 128, 128, 255];
        let sliders = plastic_core::color::Sliders { exposure: 0.2, gamma: 0.85, brightness: -7.0, contrast: 19.0, saturation: -13.0, vibrance: 43.0, highlights: -21.0, shadows: 34.0, temperature: 16.0, tint: -29.0 };
        let look = Look::default();
        let layer = DrawLayer { key: "all-sliders", version: 0, pixels: Pixels::Rgba { width: 8, height: 1, data: &image }, look: &look, fit: false, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { sliders: Some(&sliders), ..Default::default() } };
        let got = gpu.render(&[layer]).unwrap();
        for (source, rendered) in image.as_chunks::<4>().0.iter().zip(got.as_chunks::<4>().0) {
            let input = [source[0], source[1], source[2]].map(|v| v as f32 / 255.0);
            let rgb = plastic_core::color::sliders(&sliders, input).map(|v| (v * 255.0).round() as u8);
            assert!(near(*rendered, [rgb[0], rgb[1], rgb[2], 255], 1), "{source:?}: {rendered:?} vs {rgb:?}");
        }
    }

    #[test]
    fn lut_coordinates_preserve_endpoints_and_red_fastest_axes() {
        let mut gpu = Compositor::new(4, 1).unwrap();
        let image = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 128, 64, 192, 255];
        let mut lut = Vec::new();
        for b in 0..33 { for g in 0..33 { for r in 0..33 { lut.extend_from_slice(&[b as f32 / 32.0, r as f32 / 32.0, g as f32 / 32.0, 1.0]); } } }
        let look = Look::default();
        let layer = DrawLayer { key: "axes", version: 0, pixels: Pixels::Rgba { width: 4, height: 1, data: &image }, look: &look, fit: false, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { lut: Some((123, &lut)), ..Default::default() } };
        assert_eq!(gpu.render(&[layer]).unwrap(), &[0, 255, 0, 255, 0, 0, 255, 255, 255, 0, 0, 255, 192, 128, 64, 255]);
    }

    #[test]
    fn blend_modes_use_straight_colors_and_each_new_backdrop() {
        let mut gpu = Compositor::new(8, 8).unwrap();
        let base = solid(8, 8, [128, 128, 128, 255]);
        let top = solid(8, 8, [32, 32, 32, 128]);
        let look = Look::default();
        let half = Look { opacity: 0.5, ..Default::default() };
        for (mode, expected) in [(BlendMode::Normal, 112), (BlendMode::Multiply, 104), (BlendMode::Screen, 136), (BlendMode::Overlay, 112), (BlendMode::Darken, 112), (BlendMode::Lighten, 128), (BlendMode::ColorDodge, 139), (BlendMode::ColorBurn, 96)] {
            let layers = [
                DrawLayer { key: "blend-base", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &base }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() },
                DrawLayer { key: "blend-top", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &top }, look: &half, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blend: mode, ..Default::default() } },
            ];
            let got = px(gpu.render(&layers).unwrap(), 8, 4, 4);
            assert!(near(got, [expected, expected, expected, 255], 1), "{mode:?}: {got:?}");
        }
        let screen = || DrawLayer { key: "blend-base", version: 0, pixels: Pixels::Rgba { width: 8, height: 8, data: &base }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { blend: BlendMode::Screen, ..Default::default() } };
        assert!(near(px(gpu.render(&[screen(), screen(), screen()]).unwrap(), 8, 4, 4), [223, 223, 223, 255], 1));
    }

    /// P010 bytes for a frame whose 10-bit luma codes are `y` (row-major) and whose chroma is one (Cb, Cr) per 2x2 block.
    fn p010(y: &[u16], chroma: &[(u16, u16)]) -> Vec<u8> {
        y.iter().copied().chain(chroma.iter().flat_map(|&(cb, cr)| [cb, cr])).flat_map(|c| (c << 6).to_le_bytes()).collect()
    }

    /// 10-bit codes out of P010 bytes.
    fn codes(bytes: &[u8]) -> Vec<u16> {
        bytes.as_chunks::<2>().0.iter().map(|&b| u16::from_le_bytes(b) >> 6).collect()
    }

    fn close(got: &[u16], want: &[u16], tolerance: u16) -> bool {
        got.len() == want.len() && got.iter().zip(want).all(|(g, w)| g.abs_diff(*w) <= tolerance)
    }

    #[test]
    fn hdr_output_puts_graphics_white_on_hlg_reference_white() {
        let mut gpu = Compositor::new_hdr(4, 2).unwrap();
        gpu.output_nv12(false).unwrap();
        let mut image = solid(4, 2, [255, 255, 255, 255]);
        for row in [0, 16] {
            image[row + 8..row + 16].copy_from_slice(&[128, 128, 128, 255, 128, 128, 128, 255]);
        }
        let look = Look::default();
        let layer = DrawLayer { key: "g", version: 0, pixels: Pixels::Rgba { width: 4, height: 2, data: &image }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        // BT.2408: SDR white is HDR reference white (203 nits), HLG 75% = code 721; sRGB 128 lands on 456.
        let got = codes(gpu.render(&[layer]).unwrap());
        assert!(close(&got, &[721, 721, 456, 456, 721, 721, 456, 456, 512, 512, 512, 512], 1), "{got:?}");
    }

    #[test]
    fn item_nits_lift_graphics_white_in_hdr_only() {
        let white = solid(4, 2, [255, 255, 255, 255]);
        let bright = Look { nits: Some(1000.0), ..Look::default() };
        let layer = |look| DrawLayer { key: "n", version: 0, pixels: Pixels::Rgba { width: 4, height: 2, data: &white }, look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let mut gpu = Compositor::new_hdr(4, 2).unwrap();
        gpu.output_nv12(false).unwrap();
        // 1000 nits is the HLG peak (100%, code 940); the default stays on reference white (75%, code 721).
        let got = codes(gpu.render(&[layer(&bright)]).unwrap());
        assert!(close(&got[..8], &[940; 8], 2), "{got:?}");
        let got = codes(gpu.render(&[layer(&Look::default())]).unwrap());
        assert!(close(&got[..8], &[721; 8], 1), "{got:?}");
        let mut grey = solid(4, 2, [128, 128, 128, 255]);
        grey[..4].copy_from_slice(&[255, 255, 255, 255]);
        let mut sdr = Compositor::new(4, 2).unwrap();
        let plain = sdr.render(&[DrawLayer { key: "s", version: 0, pixels: Pixels::Rgba { width: 4, height: 2, data: &grey }, look: &Look::default(), fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() }]).unwrap().to_vec();
        let lifted = sdr.render(&[DrawLayer { key: "s", version: 0, pixels: Pixels::Rgba { width: 4, height: 2, data: &grey }, look: &bright, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() }]).unwrap().to_vec();
        assert_eq!(plain, lifted, "nits must not change an SDR composite");
    }

    #[test]
    fn hdr_output_passes_hlg_video_through_including_highlights() {
        let mut gpu = Compositor::new_hdr(4, 2).unwrap();
        gpu.output_nv12(false).unwrap();
        let look = Look::default();
        let neutral = plastic_core::color::Sliders::default();
        // One chroma for the whole frame, so bilinear chroma upsampling cannot mix blocks. Code 860 is above
        // reference white (721) and survives identity sliders, which run inside the headroom wrapper. The dark
        // saturated orange is legal BT.2020 HLG but outside the BT.709 gamut in the working space; ungraded,
        // it comes back unclipped (a grade clips to BT.709, a known limit).
        let bright = [300, 300, 860, 860, 300, 300, 860, 860];
        for (y, cb, cr, graded) in [(bright, 512, 512, true), (bright, 490, 540, true), ([300; 8], 400, 640, false)] {
            let frame = p010(&y, &[(cb, cr), (cb, cr)]);
            let sliders = graded.then_some(&neutral);
            let layer = DrawLayer { key: "v", version: u64::from(cb) * 1024 + u64::from(y[2]), pixels: Pixels::Hlg { width: 4, height: 2, data: &frame, p010: true }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { sliders, ..Default::default() } };
            let got = codes(gpu.render(&[layer]).unwrap());
            assert!(close(&got[..8], &y, 1), "luma {got:?}");
            assert!(close(&got[8..], &[cb, cr, cb, cr], 2), "chroma {got:?}");
        }
    }

    #[test]
    fn sdr_compositor_tone_maps_hlg_video_instead_of_reading_it_as_bt709() {
        let mut gpu = Compositor::new(6, 2).unwrap();
        // 8-bit HLG: black, reference white (HLG 75%, code 721 / 4), peak (code 940 / 4).
        let mut frame: Vec<u8> = [16, 16, 180, 180, 235, 235].repeat(2);
        frame.extend([128; 6]);
        let look = Look::default();
        let layer = DrawLayer { key: "h", version: 0, pixels: Pixels::Hlg { width: 6, height: 2, data: &frame, p010: false }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        let out = gpu.render(&[layer]).unwrap().to_vec();
        let [black, white, peak] = [0, 2, 4].map(|x| px(&out, 6, x, 0));
        assert_eq!(black, [0, 0, 0, 255]);
        // Apple-like placement: reference white about 164 (read as BT.709 it would be 190), the peak just under 255.
        assert!(near(white, [164, 164, 164, 255], 3), "{white:?}");
        assert!(peak[0] >= 250 && peak[0] == peak[1] && peak[1] == peak[2], "{peak:?}");
    }

    #[test]
    fn hdr_compositor_refuses_rgba_readback() {
        let mut gpu = Compositor::new_hdr(2, 2).unwrap();
        let white = solid(2, 2, [255, 255, 255, 255]);
        let look = Look::default();
        let layer = DrawLayer { key: "w", version: 0, pixels: Pixels::Rgba { width: 2, height: 2, data: &white }, look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default() };
        assert!(gpu.render(&[layer]).is_err());
    }

    #[test]
    fn hdr_format_check_requires_16bit_filter_render_and_rgba16f_blend() {
        let features = wgpu::Features::TEXTURE_FORMAT_16BIT_NORM | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        let full_usage = wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;
        let r16 = wgpu::TextureFormatFeatures { allowed_usages: full_usage, flags: wgpu::TextureFormatFeatureFlags::FILTERABLE };
        let rg16 = wgpu::TextureFormatFeatures {
            allowed_usages: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            flags: wgpu::TextureFormatFeatureFlags::FILTERABLE,
        };
        let rgba16f = wgpu::TextureFormatFeatures {
            allowed_usages: full_usage,
            flags: wgpu::TextureFormatFeatureFlags::FILTERABLE | wgpu::TextureFormatFeatureFlags::BLENDABLE,
        };
        assert!(hdr_formats_supported(features, r16, rg16, rgba16f));
        assert!(!hdr_formats_supported(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM, r16, rg16, rgba16f));
        assert!(!hdr_formats_supported(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES, r16, rg16, rgba16f));

        let no_render = |mut f: wgpu::TextureFormatFeatures| { f.allowed_usages.remove(wgpu::TextureUsages::RENDER_ATTACHMENT); f };
        let no_filter = |mut f: wgpu::TextureFormatFeatures| { f.flags.remove(wgpu::TextureFormatFeatureFlags::FILTERABLE); f };
        let no_blend = |mut f: wgpu::TextureFormatFeatures| { f.flags.remove(wgpu::TextureFormatFeatureFlags::BLENDABLE); f };
        let no_copy_src = |mut f: wgpu::TextureFormatFeatures| { f.allowed_usages.remove(wgpu::TextureUsages::COPY_SRC); f };

        assert!(!hdr_formats_supported(features, no_render(r16), rg16, rgba16f));
        assert!(!hdr_formats_supported(features, no_filter(r16), rg16, rgba16f));
        assert!(!hdr_formats_supported(features, no_copy_src(r16), rg16, rgba16f));
        assert!(!hdr_formats_supported(features, r16, no_render(rg16), rgba16f));
        assert!(!hdr_formats_supported(features, r16, no_filter(rg16), rgba16f));
        assert!(!hdr_formats_supported(features, r16, rg16, no_render(rgba16f)));
        assert!(!hdr_formats_supported(features, r16, rg16, no_filter(rgba16f)));
        assert!(!hdr_formats_supported(features, r16, rg16, no_blend(rgba16f)));
        assert!(!hdr_formats_supported(features, r16, rg16, no_copy_src(rgba16f)));
    }

    #[test]
    fn sdr_compositor_rejects_p010_pixels() {
        let mut gpu = Compositor::new(4, 2).unwrap();
        let frame = p010(&[721; 8], &[(512, 512), (512, 512)]);
        let look = Look::default();
        for blur in [0.0, 1.0] {
            let layer = DrawLayer {
                key: "p010",
                version: 0,
                pixels: Pixels::Hlg { width: 4, height: 2, data: &frame, p010: true },
                look: &look,
                fit: true,
                nudge_y: 0.0,
                alpha: 1.0,
                fx: LayerFx { blur, ..Default::default() },
            };
            let err = gpu.render(&[layer]).unwrap_err().to_string();
            assert!(err.contains("P010 pixels require an HDR compositor"), "{err}");
        }
    }

    #[test]
    fn hdr_compositor_refuses_rgba_readback_without_mutating_cache() {
        let mut gpu = Compositor::new_hdr(4, 2).unwrap();
        let white = solid(4, 2, [255, 255, 255, 255]);
        let look = Look::default();
        let layer = DrawLayer {
            key: "w",
            version: 0,
            pixels: Pixels::Rgba { width: 4, height: 2, data: &white },
            look: &look,
            fit: true,
            nudge_y: 0.0,
            alpha: 1.0,
            fx: LayerFx { blur: 1.0, ..Default::default() },
        };
        assert!(gpu.render(&[layer]).is_err());
        assert!(gpu.slots.is_empty());
        assert_eq!(gpu.tick, 0);
    }

    #[test]
    fn slot_cache_distinguishes_nv12_from_8bit_hlg() {
        let mut gpu = Compositor::new(4, 2).unwrap();
        let mut black = vec![16u8; 8];
        black.extend([128u8; 4]);
        let mut hlg_white = vec![180u8; 8];
        hlg_white.extend([128u8; 4]);
        let look = Look::default();
        let first = DrawLayer {
            key: "v",
            version: 0,
            pixels: Pixels::Nv12 { width: 4, height: 2, data: &black },
            look: &look,
            fit: true,
            nudge_y: 0.0,
            alpha: 1.0,
            fx: LayerFx::default(),
        };
        assert_eq!(px(gpu.render(&[first]).unwrap(), 4, 2, 1), [0, 0, 0, 255]);
        let second = DrawLayer {
            key: "v",
            version: 0,
            pixels: Pixels::Hlg { width: 4, height: 2, data: &hlg_white, p010: false },
            look: &look,
            fit: true,
            nudge_y: 0.0,
            alpha: 1.0,
            fx: LayerFx::default(),
        };
        let got = px(gpu.render(&[second]).unwrap(), 4, 2, 1);
        assert!(near(got, [164, 164, 164, 255], 3), "{got:?}");
    }

    #[test]
    fn nv12_output_fits_enforces_buffer_size_limit() {
        let rgba_narrow = u64::from(padded_row(2)) * 1000;
        let nv12_narrow = nv12_readback_bytes(2, 1000, 1);
        assert!(nv12_narrow > rgba_narrow);
        assert!(!nv12_output_fits(2, 1000, 1, 4096, rgba_narrow));
        assert!(!nv12_output_fits(2, 1000, 1, 4096, nv12_narrow - 1));
        assert!(nv12_output_fits(2, 1000, 1, 4096, nv12_narrow));

        let nv12_512 = nv12_readback_bytes(512, 512, 1);
        let p010_512 = nv12_readback_bytes(512, 512, 2);
        assert!(p010_512 > nv12_512);
        assert!(nv12_output_fits(512, 512, 1, 4096, nv12_512));
        assert!(!nv12_output_fits(512, 512, 2, 4096, nv12_512));
        assert!(!nv12_output_fits(512, 512, 2, 4096, p010_512 - 1));
        assert!(nv12_output_fits(512, 512, 2, 4096, p010_512));
    }

    #[test]
    fn hdr_output_preserves_highlights_through_blur_sharpen_effects_and_deferred_flush() {
        let mut gpu = Compositor::new_hdr(8, 8).unwrap();
        gpu.output_nv12(true).unwrap();
        let frame = p010(&[860; 64], &[(512, 512); 16]);
        let plain = Look::default();
        let mut sharpen_look = Look::default();
        sharpen_look.fx.sharpen = Some(plastic_core::fx::Sharpen { amount: 0.5, radius: 1.0 });
        let project: plastic_core::model::Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p", "media": {}, "tracks": [],
            "canvas": {"width": 8, "height": 8, "fps": 30, "sample_rate": 48000}
        })).unwrap();
        let item = serde_json::from_value(serde_json::json!({
            "id": "i", "name": "i", "start": 0, "end": "1s", "type": "image", "media": "m", "look": plain
        })).unwrap();
        let sharpen = crate::fx::prepare(&crate::fx::Layer {
            project: &project,
            item: &item,
            look: &sharpen_look,
            local: plastic_core::time::Time::ZERO,
            canvas: (8, 8),
        }).unwrap();
        let dummy = [0u8; 4];
        let effects = crate::pass::Effects { vignette: Some((0.01, 0.5, 0.4)), ..Default::default() };
        let layers = [
            DrawLayer {
                key: "hl",
                version: 0,
                pixels: Pixels::Hlg { width: 8, height: 8, data: &frame, p010: true },
                look: &sharpen_look,
                fit: true,
                nudge_y: 0.0,
                alpha: 1.0,
                fx: LayerFx { blur: 1.0, pro: Some(&sharpen), ..Default::default() },
            },
            post_layer(&dummy, &plain, crate::pass::Post::Effects(effects)),
        ];
        assert!(gpu.render(&layers).unwrap().is_empty());
        let got = codes(gpu.flush().unwrap());
        assert_eq!(got.len(), 64 + 32);
        let center_y = got[4 * 8 + 4];
        assert!(center_y.abs_diff(860) <= 2, "center highlight {center_y} (got {got:?})");
        assert!(got[..64].iter().all(|&y| y > 840 && y.abs_diff(860) <= 6), "luma {got:?}");
        assert!(got[64..].iter().all(|&c| c.abs_diff(512) <= 2), "chroma {got:?}");
        assert!(gpu.flush().unwrap().is_empty());
    }

    #[test]
    fn hdr_blend_modes_keep_highlights_finite_and_uninverted() {
        let mut gpu = Compositor::new_hdr(4, 2).unwrap();
        gpu.output_nv12(false).unwrap();
        let highlight = p010(&[860; 8], &[(512, 512); 2]);
        let black = solid(4, 2, [0, 0, 0, 255]);
        let look = Look::default();
        for mode in [BlendMode::Screen, BlendMode::Overlay, BlendMode::ColorDodge, BlendMode::ColorBurn] {
            let base = || DrawLayer {
                key: "base",
                version: 0,
                pixels: Pixels::Hlg { width: 4, height: 2, data: &highlight, p010: true },
                look: &look,
                fit: true,
                nudge_y: 0.0,
                alpha: 1.0,
                fx: LayerFx::default(),
            };
            let over_highlight = DrawLayer {
                key: "top-hl",
                version: 0,
                pixels: Pixels::Hlg { width: 4, height: 2, data: &highlight, p010: true },
                look: &look,
                fit: true,
                nudge_y: 0.0,
                alpha: 1.0,
                fx: LayerFx { blend: mode, ..Default::default() },
            };
            let got = codes(gpu.render(&[base(), over_highlight]).unwrap());
            assert!(close(&got[..8], &[860; 8], 5), "{mode:?} over highlight: {got:?}");
            assert!(close(&got[8..], &[512; 4], 2), "{mode:?} over highlight chroma: {got:?}");

            let over_black = DrawLayer {
                key: "top-black",
                version: 0,
                pixels: Pixels::Rgba { width: 4, height: 2, data: &black },
                look: &look,
                fit: true,
                nudge_y: 0.0,
                alpha: 1.0,
                fx: LayerFx { blend: mode, ..Default::default() },
            };
            let got = codes(gpu.render(&[base(), over_black]).unwrap());
            assert!(close(&got[..8], &[860; 8], 5), "{mode:?} black over highlight: {got:?}");
            assert!(close(&got[8..], &[512; 4], 2), "{mode:?} black over highlight chroma: {got:?}");
        }
    }

    #[test]
    fn p010_output_clamps_out_of_hlg_scene_cube_saturated_colors() {
        let mut gpu = Compositor::new_hdr(4, 2).unwrap();
        gpu.output_nv12(false).unwrap();
        let base_p010 = p010(&[940, 940, 456, 456, 940, 940, 456, 456], &[(512, 512), (512, 512)]);
        let mut tint = solid(4, 2, [255, 255, 255, 255]);
        for row in [0, 16] {
            tint[row..row + 8].copy_from_slice(&[0, 0, 255, 255, 0, 0, 255, 255]);
        }
        let look = Look::default();
        let layers = [
            DrawLayer {
                key: "base",
                version: 0,
                pixels: Pixels::Hlg { width: 4, height: 2, data: &base_p010, p010: true },
                look: &look,
                fit: true,
                nudge_y: 0.0,
                alpha: 1.0,
                fx: LayerFx::default(),
            },
            DrawLayer {
                key: "tint",
                version: 0,
                pixels: Pixels::Rgba { width: 4, height: 2, data: &tint },
                look: &look,
                fit: true,
                nudge_y: 0.0,
                alpha: 1.0,
                fx: LayerFx { blend: BlendMode::Multiply, ..Default::default() },
            },
        ];
        let got = codes(gpu.render(&layers).unwrap());
        let y = (f32::from(got[0]) - 64.0) / 876.0;
        let cb = (f32::from(got[8]) - 512.0) / 896.0;
        let cr = (f32::from(got[9]) - 512.0) / 896.0;
        let e = [y + 1.4746 * cr, y - 0.16455 * cb - 0.57135 * cr, y + 1.8814 * cb];
        assert!(e.iter().all(|&c| (-0.005..=1.005).contains(&c)), "decoded HLG out of [0, 1]: {e:?} from {got:?}");
        assert!(close(&[got[0], got[1], got[4], got[5]], &[319; 4], 2), "clamped blue luma: {got:?}");
        assert!(close(&[got[2], got[3], got[6], got[7]], &[456; 4], 1), "neighbor grey luma: {got:?}");
        assert!(close(&got[10..12], &[512, 512], 1), "neighbor grey chroma: {got:?}");
    }

    #[test]
    fn sdr_hlg_tone_map_caps_saturated_bt2020_highlights_for_color_burn() {
        let mut gpu = Compositor::new(4, 2).unwrap();
        let (er, eg, eb) = (1.0_f32, 0.625_f32, 0.0_f32);
        let y = 0.2627 * er + 0.6780 * eg + 0.0593 * eb;
        let cb = (eb - y) / 1.8814;
        let cr = (er - y) / 1.4746;
        let y8 = ((64.0 + 876.0 * y) / 4.0).round() as u8;
        let cb8 = ((512.0 + 896.0 * cb) / 4.0).round() as u8;
        let cr8 = ((512.0 + 896.0 * cr) / 4.0).round() as u8;
        let mut hlg = vec![y8; 8];
        hlg.extend([cb8, cr8, cb8, cr8]);
        let black = solid(4, 2, [0, 0, 0, 255]);
        let look = Look::default();
        let base = DrawLayer {
            key: "black",
            version: 0,
            pixels: Pixels::Rgba { width: 4, height: 2, data: &black },
            look: &look,
            fit: true,
            nudge_y: 0.0,
            alpha: 1.0,
            fx: LayerFx::default(),
        };
        let burn = DrawLayer {
            key: "hlg-burn",
            version: 0,
            pixels: Pixels::Hlg { width: 4, height: 2, data: &hlg, p010: false },
            look: &look,
            fit: true,
            nudge_y: 0.0,
            alpha: 1.0,
            fx: LayerFx { blend: BlendMode::ColorBurn, ..Default::default() },
        };
        let got = px(gpu.render(&[base, burn]).unwrap(), 4, 2, 1);
        assert_eq!(got[0], 0, "capped SDR HLG ColorBurn over black must stay 0: {got:?}");

        let half = Look { opacity: 0.5, ..Default::default() };
        let capped = DrawLayer {
            key: "hlg-half",
            version: 0,
            pixels: Pixels::Hlg { width: 4, height: 2, data: &hlg, p010: false },
            look: &half,
            fit: true,
            nudge_y: 0.0,
            alpha: 1.0,
            fx: LayerFx::default(),
        };
        let got = px(gpu.render(&[capped]).unwrap(), 4, 2, 1);
        assert!(near(got, [128, 27, 0, 255], 1), "capped SDR HLG at half opacity must not exceed 128: {got:?}");
    }
}

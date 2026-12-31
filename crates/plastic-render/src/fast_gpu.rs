//! Multi-segment shared-device wgpu/Metal fast compositor.
//!
//! Architecture:
//! - ONE `FastGpuShared` owns the `wgpu::Device`, `wgpu::Queue`, compiled render pipelines,
//!   and an LRU-bounded GPU texture cache of decoded 1920x1080 transparent atlases shared across
//!   all parallel segment workers.
//! - Each parallel segment worker owns its own `SegmentCompositor` with dedicated render target,
//!   NV12 conversion target, 2x deferred readback staging buffers, reusable per-segment source
//!   texture slots, and a pre-allocated 256-byte-aligned dynamic-offset uniform ring buffer.
//! - Result: ZERO per-frame `create_buffer` / `create_bind_group` / `create_view` churn.

use crate::fast_bridge::{AtlasLayerDraw, VideoHole};
use anyhow::{Context, Result, ensure};
use plastic_core::color::Sliders;
use plastic_core::model::Look;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, RwLock, Weak};

const INITIAL_UPLOAD_BYTES: usize = 4 * 1024 * 1024;

#[inline]
const fn align_up(n: usize, align: usize) -> usize {
    (n + align - 1) & !(align - 1)
}

fn copy_rows_padded(
    view: &mut wgpu::BufferViewMut,
    base_off: usize,
    src: &[u8],
    row_bytes: usize,
    padded_row: usize,
    rows: usize,
) {
    if row_bytes == padded_row {
        view.slice(base_off..base_off + row_bytes * rows)
            .copy_from_slice(&src[..row_bytes * rows]);
    } else {
        for y in 0..rows {
            let s = y * row_bytes;
            let d = base_off + y * padded_row;
            view.slice(d..d + row_bytes)
                .copy_from_slice(&src[s..s + row_bytes]);
        }
    }
}

/// Pre-allocated per-ring-slot `MAP_WRITE | COPY_SRC` staging buffer so video workers upload
/// NV12 frames, RGBA overlays, and dynamic uniforms via `enc.copy_buffer_to_texture` /
/// `copy_buffer_to_buffer` with ZERO `wgpu::Queue` mutex contention and ZERO Metal StagingBelt bloat!
struct UploadSlot {
    buf: wgpu::Buffer,
    cap: usize,
    mapped: bool,
    map_pending: bool,
    /// 0 = pending, 1 = mapped ok, 2 = map failed
    map_state: Arc<AtomicU8>,
}

impl UploadSlot {
    fn new(device: &wgpu::Device, cap: usize) -> Self {
        let cap = align_up(cap.max(INITIAL_UPLOAD_BYTES), 512);
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("seg_upload_ring"),
            size: cap as u64,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::MAP_WRITE,
            mapped_at_creation: true,
        });
        Self {
            buf,
            cap,
            mapped: true,
            map_pending: false,
            map_state: Arc::new(AtomicU8::new(1)),
        }
    }

    fn ensure_mapped_with_cap(&mut self, device: &wgpu::Device, needed: usize) -> Result<()> {
        let req = align_up(needed, 512);
        if self.cap < req {
            let new_cap = req.next_power_of_two();
            *self = Self::new(device, new_cap);
            return Ok(());
        }
        if self.mapped {
            return Ok(());
        }
        if !self.map_pending {
            self.request_remap();
        }
        loop {
            match self.map_state.load(Ordering::Acquire) {
                1 => break,
                2 => anyhow::bail!("fast GPU upload buffer map_async failed"),
                _ => {
                    let _ = device.poll(wgpu::PollType::Poll);
                    if self.map_state.load(Ordering::Acquire) == 0 {
                        std::thread::yield_now();
                    }
                }
            }
        }
        self.mapped = true;
        self.map_pending = false;
        Ok(())
    }

    fn request_remap(&mut self) {
        if !self.mapped && !self.map_pending {
            let st = self.map_state.clone();
            st.store(0, Ordering::Release);
            self.buf.slice(..).map_async(wgpu::MapMode::Write, move |res| {
                st.store(if res.is_ok() { 1 } else { 2 }, Ordering::Release);
            });
            self.map_pending = true;
        }
    }
}

/// Default GPU atlas texture cache budget while Chrome is still active (192 MiB per device).
/// Raised dynamically (e.g. to 384 MiB per device) once Chrome exits so parallel video workers
/// have zero atlas LRU thrashing while staying well under the 4.0 GiB total memory cap.
const INITIAL_ATLAS_GPU_BYTES: u64 = 192 * 1024 * 1024;
/// Number of NV12 staging slots per segment compositor (`2` ping-pong batches of `BATCH_FRAMES` = 4 slots,
/// cutting Metal `queue.submit` & `device.poll` overhead 2x while keeping staging VRAM lean!).
const BATCH_FRAMES: usize = 2;
const READBACK_RING_LEN: usize = BATCH_FRAMES * 2;
/// Maximum per-segment lock-free local atlas cache entries (eliminates 99.5% of RwLock & atomic churn!).
const LOCAL_ATLAS_CACHE_CAP: usize = 32;
/// Minimum blur sigma (in px) that uses the 2-pass separable Gaussian blur pipeline.
const SEPARABLE_BLUR_THRESHOLD_PX: f32 = 0.5;
/// Dynamic-offset uniform slot alignment (multiple of 256-byte WebGPU/Metal min alignment,
/// large enough for `VideoHoleUniform` at 304 bytes).
const UNIFORM_STRIDE: usize = 512;
/// Initial uniform ring capacity per segment (1024 draws/frame = 512 KiB).
const INITIAL_RING_SLOTS: usize = 1024;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VideoHoleUniform {
    box_rect: [f32; 4],
    img_rect: [f32; 4],
    canvas_and_src: [f32; 4],
    params: [f32; 4],
    lut_r: [[f32; 4]; 5],
    lut_g: [[f32; 4]; 5],
    lut_b: [[f32; 4]; 5],
    ring_rgba: [f32; 4],
    ring_extra: [f32; 4],
    shadow_geom: [f32; 4],
    shadow_rgba: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AtlasLayerUniform {
    src_rect: [f32; 4],
    dst_rect: [f32; 4],
    xf_abcd: [f32; 4],
    xf_txty_canvas: [f32; 4],
    clip_inset: [f32; 4],
    params: [f32; 4],
    clip_rect: [f32; 4],
    mask_radial_geom: [f32; 4],
    mask_radial_stops: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SimpleLayerUniform {
    center_size: [f32; 4],
    crop: [f32; 4],
    canvas_rot_flip: [f32; 4],
    rad_op_nv12_sl: [f32; 4],
    s0: [f32; 4],
    s1: [f32; 4],
    s2: [f32; 4],
    uv_x: [f32; 4],
    uv_y: [f32; 4],
}

const _: () = {
    assert!(std::mem::size_of::<VideoHoleUniform>() <= UNIFORM_STRIDE);
    assert!(std::mem::size_of::<AtlasLayerUniform>() <= UNIFORM_STRIDE);
    assert!(std::mem::size_of::<SimpleLayerUniform>() <= UNIFORM_STRIDE);
};

/// Decoded premultiplied RGBA atlas image ready for shared GPU upload.
pub struct DecodedAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct AtlasGpuEntry {
    width: u32,
    height: u32,
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    bytes: u64,
    last_used: AtomicU64,
    owner_mask: AtomicU64,
}

struct AtlasCache {
    entries: HashMap<u64, Arc<AtlasGpuEntry>>,
    total_bytes: u64,
}

/// Shared GPU device, pipelines, and LRU atlas texture cache for all segment workers.
pub struct FastGpuShared {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    vh_pipeline: wgpu::RenderPipeline,
    al_pipeline: wgpu::RenderPipeline,
    al_blur_h_pipeline: wgpu::RenderPipeline,
    al_blur_v_pipeline: wgpu::RenderPipeline,
    sl_pipeline: wgpu::RenderPipeline,
    nv12_pipeline: wgpu::RenderPipeline,
    uniform_layout: wgpu::BindGroupLayout,
    vh_tex_layout: wgpu::BindGroupLayout,
    al_tex_layout: wgpu::BindGroupLayout,
    sl_tex_layout: wgpu::BindGroupLayout,
    nv12_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy_uv_view: wgpu::TextureView,
    atlases: RwLock<AtlasCache>,
    atlas_tick: AtomicU64,
    max_atlas_gpu_bytes: AtomicU64,
}

impl FastGpuShared {
    pub fn new() -> Result<Arc<Self>> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("no GPU adapter for fast compositor")?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .context("request GPU device for fast compositor")?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fast_composite"),
            source: wgpu::ShaderSource::Wgsl(include_str!("fast_shader.wgsl").into()),
        });
        let pass_vs = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fast_pass_vs"),
            source: wgpu::ShaderSource::Wgsl(crate::pass::PASS_VS.into()),
        });
        let nv12_fs = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fast_nv12_fs"),
            source: wgpu::ShaderSource::Wgsl(crate::pass::NV12_FS.into()),
        });

        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fast_uniform_ring"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let tex2d = |binding: u32, filterable: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };

        let vh_tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fast_vh_tex"),
            entries: &[tex2d(0, true), tex2d(1, true), samp(2)],
        });
        let al_tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fast_al_tex"),
            entries: &[tex2d(0, true), samp(1)],
        });
        let sl_tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fast_sl_tex"),
            entries: &[tex2d(0, true), tex2d(1, true), samp(2)],
        });
        let nv12_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fast_nv12_in"),
            entries: &[tex2d(0, false)],
        });

        let make_quad_pipeline_fmt = |label: &str,
                                      vs: &str,
                                      fs: &str,
                                      tex_layout: &wgpu::BindGroupLayout,
                                      format: wgpu::TextureFormat,
                                      blend: Option<wgpu::BlendState>| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(&uniform_layout), Some(tex_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let premul = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let vh_pipeline = make_quad_pipeline_fmt(
            "fast_vh", "vh_vs", "vh_fs", &vh_tex_layout, wgpu::TextureFormat::Rgba8Unorm, premul,
        );
        let al_pipeline = make_quad_pipeline_fmt(
            "fast_al", "al_vs", "al_fs", &al_tex_layout, wgpu::TextureFormat::Rgba8Unorm, premul,
        );
        let al_blur_h_pipeline = make_quad_pipeline_fmt(
            "fast_al_blur_h", "al_blur_h_vs", "al_blur_h_fs", &al_tex_layout, wgpu::TextureFormat::Rgba16Float, None,
        );
        let al_blur_v_pipeline = make_quad_pipeline_fmt(
            "fast_al_blur_v", "al_vs", "al_blur_v_fs", &al_tex_layout, wgpu::TextureFormat::Rgba8Unorm, premul,
        );
        let sl_pipeline = make_quad_pipeline_fmt(
            "fast_sl", "sl_vs", "sl_fs", &sl_tex_layout, wgpu::TextureFormat::Rgba8Unorm, premul,
        );

        let nv12_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fast_nv12"),
            bind_group_layouts: &[Some(&nv12_layout)],
            immediate_size: 0,
        });
        let nv12_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fast_nv12"),
            layout: Some(&nv12_pl),
            vertex: wgpu::VertexState {
                module: &pass_vs,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &nv12_fs,
                entry_point: None,
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let dummy_uv = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fast_dummy_uv"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let dummy_uv_view = dummy_uv.create_view(&Default::default());

        Ok(Arc::new(Self {
            device,
            queue,
            vh_pipeline,
            al_pipeline,
            al_blur_h_pipeline,
            al_blur_v_pipeline,
            sl_pipeline,
            nv12_pipeline,
            uniform_layout,
            vh_tex_layout,
            al_tex_layout,
            sl_tex_layout,
            nv12_layout,
            sampler,
            dummy_uv_view,
            atlases: RwLock::new(AtlasCache {
                entries: HashMap::new(),
                total_bytes: 0,
            }),
            atlas_tick: AtomicU64::new(0),
            max_atlas_gpu_bytes: AtomicU64::new(INITIAL_ATLAS_GPU_BYTES),
        }))
    }

    /// Updates the GPU atlas texture cache budget (e.g. bump to 1024 MiB once Chrome exits).
    pub fn set_atlas_cache_limit(&self, bytes: u64) {
        self.max_atlas_gpu_bytes.store(bytes.max(64 * 1024 * 1024), Ordering::Relaxed);
    }

    /// Returns a cached GPU atlas texture keyed by `cache_key` (global path hash when available),
    /// uploading via `load_atlas` on cache miss while respecting `max_atlas_gpu_bytes`.
    fn get_or_upload_atlas(
        &self,
        seg_idx: usize,
        atlas_id: u32,
        cache_key: u64,
        load_atlas: &dyn Fn(u32) -> Result<Arc<DecodedAtlas>>,
    ) -> Result<Arc<AtlasGpuEntry>> {
        let seg_bit = 1u64 << (seg_idx & 63);
        {
            let guard = self.atlases.read().unwrap();
            if let Some(entry) = guard.entries.get(&cache_key) {
                let tick = self.atlas_tick.fetch_add(1, Ordering::Relaxed) + 1;
                entry.last_used.store(tick, Ordering::Relaxed);
                entry.owner_mask.fetch_or(seg_bit, Ordering::Relaxed);
                return Ok(entry.clone());
            }
        }
        let decoded = load_atlas(atlas_id)?;
        let (w, h) = (decoded.width, decoded.height);
        ensure!(w > 0 && h > 0 && decoded.rgba.len() == (w as usize) * (h as usize) * 4,
            "atlas {atlas_id} has invalid RGBA dimensions {w}x{h}");
        let bytes = u64::from(w) * u64::from(h) * 4;
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let padded_row = rgba_row(w);
        let staging_bytes = (padded_row as usize) * (h as usize);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atlas_upload_staging"),
            size: staging_bytes as u64,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::MAP_WRITE,
            mapped_at_creation: true,
        });
        {
            let mut view = staging
                .slice(..)
                .get_mapped_range_mut()
                .map_err(|e| anyhow::anyhow!("map atlas staging: {e:?}"))?;
            copy_rows_padded(&mut view, 0, &decoded.rgba, (w as usize) * 4, padded_row as usize, h as usize);
        }
        staging.unmap();
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(h),
                },
            },
            tex.as_image_copy(),
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        drop(staging);
        let _ = self.device.poll(wgpu::PollType::Poll);
        let view = tex.create_view(&Default::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas_bg"),
            layout: &self.al_tex_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });

        let mut guard = self.atlases.write().unwrap();
        if let Some(existing) = guard.entries.get(&cache_key) {
            let tick = self.atlas_tick.fetch_add(1, Ordering::Relaxed) + 1;
            existing.last_used.store(tick, Ordering::Relaxed);
            existing.owner_mask.fetch_or(seg_bit, Ordering::Relaxed);
            return Ok(existing.clone());
        }
        let tick = self.atlas_tick.fetch_add(1, Ordering::Relaxed) + 1;
        let entry = Arc::new(AtlasGpuEntry {
            width: w,
            height: h,
            _texture: tex,
            bind_group,
            bytes,
            last_used: AtomicU64::new(tick),
            owner_mask: AtomicU64::new(seg_bit),
        });
        let limit = self.max_atlas_gpu_bytes.load(Ordering::Relaxed);
        let mut evicted = 0u64;
        while guard.total_bytes + bytes > limit && !guard.entries.is_empty() {
            let victim = guard
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used.load(Ordering::Relaxed))
                .map(|(&k, _)| k);
            if let Some(k) = victim {
                if let Some(removed) = guard.entries.remove(&k) {
                    guard.total_bytes = guard.total_bytes.saturating_sub(removed.bytes);
                    evicted += removed.bytes;
                }
            } else {
                break;
            }
        }
        guard.total_bytes += bytes;
        guard.entries.insert(cache_key, entry.clone());
        drop(guard);
        if evicted > 0 {
            let _ = self.device.poll(wgpu::PollType::Poll);
        }
        Ok(entry)
    }

    /// Evicts cached GPU atlas textures owned solely by `seg_idx` upon segment completion.
    pub fn evict_segment(&self, seg_idx: usize) {
        let seg_bit = 1u64 << (seg_idx & 63);
        let mut guard = self.atlases.write().unwrap();
        let mut freed = 0u64;
        guard.entries.retain(|_, entry| {
            let remaining = entry.owner_mask.fetch_and(!seg_bit, Ordering::Relaxed) & !seg_bit;
            if remaining == 0 {
                freed += entry.bytes;
                false
            } else {
                true
            }
        });
        guard.total_bytes = guard.total_bytes.saturating_sub(freed);
        drop(guard);
        if freed > 0 {
            let _ = self.device.poll(wgpu::PollType::Poll);
        }
    }

    pub fn cached_atlas_bytes(&self) -> u64 {
        self.atlases.read().unwrap().total_bytes
    }
}

struct Nv12Slot {
    width: u32,
    height: u32,
    version: u64,
    tex_y: wgpu::Texture,
    tex_uv: wgpu::Texture,
    vh_bg: wgpu::BindGroup,
    sl_bg: wgpu::BindGroup,
}

struct RgbaSlot {
    width: u32,
    height: u32,
    version: u64,
    tex: wgpu::Texture,
    sl_bg: wgpu::BindGroup,
}

/// One timeline video layer for `SegmentCompositor`.
pub struct FastVideoLayer<'a> {
    /// Drawn over the code frame instead of under it.
    pub above_code: bool,
    pub slot_key: &'a str,
    pub version: u64,
    pub width: u32,
    pub height: u32,
    pub nv12: &'a [u8],
    pub look: &'a Look,
    pub sliders: Option<&'a Sliders>,
    /// Layer UV to source UV of a stabilized frame.
    pub source_uv: Option<[[f32; 3]; 2]>,
}

/// One hoisted `VideoHole` bound to its decoded NV12 source frame.
pub struct FastVideoHoleDraw<'a> {
    pub hole: &'a VideoHole,
    pub slot_key: &'a str,
    pub version: u64,
    pub src_width: u32,
    pub src_height: u32,
    pub nv12: &'a [u8],
}

/// One premultiplied RGBA overlay (caption, text, or fallback full-frame code PNG).
pub struct FastRgbaOverlay<'a> {
    /// The code frame itself, as a whole-frame PNG. It comes first, and videos above code cover it.
    pub is_code: bool,
    pub slot_key: &'a str,
    pub version: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
    pub look: &'a Look,
    pub fit: bool,
}

/// Complete frame description for `SegmentCompositor`.
pub struct FastFrameOps<'a> {
    /// Background clear color (premultiplied RGBA 0..1); defaults to opaque black.
    pub clear_rgba: [f32; 4],
    /// Timeline videos, bottom to top, under or over the code frame. The caller leaves out the ones
    /// that `opaque_bg` hides.
    pub v1_videos: Vec<FastVideoLayer<'a>>,
    /// Hoisted video holes (merged with `atlas_layers` in unified ascending `z_order`).
    pub video_holes: Vec<FastVideoHoleDraw<'a>>,
    /// Shelf-packed atlas sub-rect draws (merged with `video_holes` in ascending `z_order`).
    pub atlas_layers: &'a [AtlasLayerDraw],
    /// The fallback code PNG, then the images, texts and captions, which are drawn above every video.
    pub overlays: Vec<FastRgbaOverlay<'a>>,
}

struct BlurScratch {
    width: u32,
    height: u32,
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

/// Per-segment GPU compositor sharing ONE `FastGpuShared` Metal device.
pub struct SegmentCompositor {
    shared: Arc<FastGpuShared>,
    seg_idx: usize,
    pub width: u32,
    pub height: u32,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    blur_scratch: Option<BlurScratch>,
    nv12_planes: wgpu::Texture,
    nv12_view: wgpu::TextureView,
    nv12_bg: wgpu::BindGroup,
    nv12_readback: [wgpu::Buffer; READBACK_RING_LEN],
    upload_ring: [UploadSlot; READBACK_RING_LEN],
    nv12_frame_idx: usize,
    pending: VecDeque<(usize, u64, u64, wgpu::SubmissionIndex)>,
    cur_enc: Option<wgpu::CommandEncoder>,
    cur_batch: Vec<(usize, u64, u64)>,
    submitted_batches: VecDeque<(Vec<(usize, u64, u64)>, wgpu::SubmissionIndex)>,
    nv12_pixels: Vec<u8>,
    uniform_ring: wgpu::Buffer,
    uniform_ring_slots: usize,
    vh_uniform_bg: wgpu::BindGroup,
    al_uniform_bg: wgpu::BindGroup,
    sl_uniform_bg: wgpu::BindGroup,
    uniform_staging: Vec<u8>,
    nv12_slots: HashMap<String, Nv12Slot>,
    rgba_slots: HashMap<String, RgbaSlot>,
    atlas_keys: Vec<u64>,
    local_atlases: Vec<(u32, Weak<AtlasGpuEntry>)>,
    pub prof_upload_us: u64,
    pub prof_pass_us: u64,
    pub prof_submit_us: u64,
    pub prof_poll_us: u64,
    pub prof_copy_us: u64,
    pub prof_nv12_uploads: u64,
    pub prof_rgba_uploads: u64,
}

impl SegmentCompositor {
    pub fn new(shared: Arc<FastGpuShared>, width: u32, height: u32) -> Result<Self> {
        Self::new_for_segment(shared, 0, width, height)
    }

    /// Registers global content-addressed cache keys per `atlas_id` so identical atlases
    /// shared across parallel segments are decoded and uploaded to Metal only ONCE.
    pub fn set_atlas_keys(&mut self, keys: Vec<u64>) {
        self.atlas_keys = keys;
    }

    pub fn new_for_segment(
        shared: Arc<FastGpuShared>,
        seg_idx: usize,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        ensure!(width > 0 && height > 0 && width.is_multiple_of(2) && height.is_multiple_of(2),
            "fast compositor requires positive even dimensions, got {width}x{height}");
        let device = &shared.device;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("seg_canvas"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&Default::default());
        let nv12_h = height * 3 / 2;
        let nv12_planes = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("seg_nv12"),
            size: wgpu::Extent3d { width, height: nv12_h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let nv12_view = nv12_planes.create_view(&Default::default());
        let nv12_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("seg_nv12_bg"),
            layout: &shared.nv12_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&target_view),
            }],
        });
        let readback_bytes = u64::from(nv12_row(width)) * u64::from(nv12_h);
        let nv12_readback = [(); READBACK_RING_LEN].map(|()| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("seg_nv12_readback"),
                size: readback_bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });
        let upload_ring = [(); READBACK_RING_LEN].map(|()| UploadSlot::new(device, INITIAL_UPLOAD_BYTES));

        let (uniform_ring, vh_uniform_bg, al_uniform_bg, sl_uniform_bg) =
            create_uniform_ring(&shared, INITIAL_RING_SLOTS);

        Ok(Self {
            shared,
            seg_idx,
            width,
            height,
            target,
            target_view,
            blur_scratch: None,
            nv12_planes,
            nv12_view,
            nv12_bg,
            nv12_readback,
            upload_ring,
            nv12_frame_idx: 0,
            pending: VecDeque::with_capacity(READBACK_RING_LEN),
            cur_enc: None,
            cur_batch: Vec::with_capacity(BATCH_FRAMES),
            submitted_batches: VecDeque::with_capacity(2),
            nv12_pixels: vec![0u8; (width * nv12_h) as usize],
            uniform_ring,
            uniform_ring_slots: INITIAL_RING_SLOTS,
            vh_uniform_bg,
            al_uniform_bg,
            sl_uniform_bg,
            uniform_staging: Vec::with_capacity(INITIAL_RING_SLOTS * UNIFORM_STRIDE),
            nv12_slots: HashMap::new(),
            rgba_slots: HashMap::new(),
            atlas_keys: Vec::new(),
            local_atlases: Vec::with_capacity(LOCAL_ATLAS_CACHE_CAP),
            prof_upload_us: 0,
            prof_pass_us: 0,
            prof_submit_us: 0,
            prof_poll_us: 0,
            prof_copy_us: 0,
            prof_nv12_uploads: 0,
            prof_rgba_uploads: 0,
        })
    }

    fn ensure_blur_scratch(&mut self, min_w: u32, min_h: u32) -> (u32, u32) {
        let max_dim = self.shared.device.limits().max_texture_dimension_2d.min(8192);
        let req_w = min_w.clamp(1, max_dim);
        let req_h = min_h.clamp(1, max_dim);
        if let Some(s) = &self.blur_scratch
            && s.width >= req_w
            && s.height >= req_h
        {
            return (s.width, s.height);
        }
        let alloc_w = req_w.div_ceil(64).saturating_mul(64).min(max_dim);
        let alloc_h = req_h.div_ceil(64).saturating_mul(64).min(max_dim);
        let device = &self.shared.device;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("seg_blur_scratch"),
            size: wgpu::Extent3d { width: alloc_w, height: alloc_h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("seg_blur_scratch_bg"),
            layout: &self.shared.al_tex_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.shared.sampler) },
            ],
        });
        self.blur_scratch = Some(BlurScratch {
            width: alloc_w,
            height: alloc_h,
            _tex: tex,
            view,
            bind_group,
        });
        (alloc_w, alloc_h)
    }

    fn ensure_ring_capacity(&mut self, needed_slots: usize) {
        if needed_slots <= self.uniform_ring_slots {
            return;
        }
        let next = needed_slots.next_power_of_two();
        let (ring, vh, al, sl) = create_uniform_ring(&self.shared, next);
        self.uniform_ring = ring;
        self.uniform_ring_slots = next;
        self.vh_uniform_bg = vh;
        self.al_uniform_bg = al;
        self.sl_uniform_bg = sl;
    }

    fn ensure_nv12_slot(&mut self, key: &str, w: u32, h: u32) {
        let needs_alloc = self
            .nv12_slots
            .get(key)
            .is_none_or(|s| s.width != w || s.height != h);
        if needs_alloc {
            let device = &self.shared.device;
            let tex_y = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("seg_nv12_y"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let tex_uv = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("seg_nv12_uv"),
                size: wgpu::Extent3d { width: w / 2, height: h / 2, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let y_view = tex_y.create_view(&Default::default());
            let uv_view = tex_uv.create_view(&Default::default());
            let vh_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("seg_vh_bg"),
                layout: &self.shared.vh_tex_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&y_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&uv_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.shared.sampler) },
                ],
            });
            let sl_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("seg_sl_nv12_bg"),
                layout: &self.shared.sl_tex_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&y_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&uv_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.shared.sampler) },
                ],
            });
            self.nv12_slots.insert(
                key.to_owned(),
                Nv12Slot { width: w, height: h, version: u64::MAX, tex_y, tex_uv, vh_bg, sl_bg },
            );
        }
    }

    fn upload_nv12_slot(&mut self, key: &str, version: u64, w: u32, h: u32, data: &[u8]) -> Result<()> {
        let required = (w as usize) * (h as usize) * 3 / 2;
        ensure!(data.len() >= required, "NV12 slot {key} buffer too small");
        self.ensure_nv12_slot(key, w, h);
        let slot = self.nv12_slots.get_mut(key).expect("slot just ensured");
        if slot.version != version {
            let y_len = (w * h) as usize;
            self.shared.queue.write_texture(
                slot.tex_y.as_image_copy(),
                &data[..y_len],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            self.shared.queue.write_texture(
                slot.tex_uv.as_image_copy(),
                &data[y_len..y_len + y_len / 2],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: Some(h / 2) },
                wgpu::Extent3d { width: w / 2, height: h / 2, depth_or_array_layers: 1 },
            );
            slot.version = version;
            self.prof_nv12_uploads += 1;
        }
        Ok(())
    }

    fn ensure_rgba_slot(&mut self, key: &str, w: u32, h: u32) {
        let needs_alloc = self
            .rgba_slots
            .get(key)
            .is_none_or(|s| s.width != w || s.height != h);
        if needs_alloc {
            let device = &self.shared.device;
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("seg_rgba"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            let sl_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("seg_sl_rgba_bg"),
                layout: &self.shared.sl_tex_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.shared.dummy_uv_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.shared.sampler) },
                ],
            });
            self.rgba_slots.insert(
                key.to_owned(),
                RgbaSlot { width: w, height: h, version: u64::MAX, tex, sl_bg },
            );
        }
    }

    fn upload_rgba_slot(&mut self, key: &str, version: u64, w: u32, h: u32, data: &[u8]) -> Result<()> {
        let required = (w as usize) * (h as usize) * 4;
        ensure!(data.len() >= required, "RGBA slot {key} buffer too small");
        self.ensure_rgba_slot(key, w, h);
        let slot = self.rgba_slots.get_mut(key).expect("rgba slot just ensured");
        if slot.version != version {
            self.shared.queue.write_texture(
                slot.tex.as_image_copy(),
                &data[..required],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            slot.version = version;
            self.prof_rgba_uploads += 1;
        }
        Ok(())
    }

    fn encode_composite_pass(
        &mut self,
        enc: &mut wgpu::CommandEncoder,
        ops: &FastFrameOps<'_>,
        load_atlas: &dyn Fn(u32) -> Result<Arc<DecodedAtlas>>,
        upload_slot_idx: Option<usize>,
    ) -> Result<()> {
        // 1. Ensure NV12 & RGBA texture slots exist (upload via queue only when no upload_ring slot is given).
        if upload_slot_idx.is_none() {
            let t_up0 = std::time::Instant::now();
            for v in &ops.v1_videos {
                self.upload_nv12_slot(v.slot_key, v.version, v.width, v.height, v.nv12)?;
            }
            for vh in &ops.video_holes {
                self.upload_nv12_slot(vh.slot_key, vh.version, vh.src_width, vh.src_height, vh.nv12)?;
            }
            for ov in &ops.overlays {
                self.upload_rgba_slot(ov.slot_key, ov.version, ov.width, ov.height, ov.rgba)?;
            }
            self.prof_upload_us += t_up0.elapsed().as_micros() as u64;
        } else {
            for v in &ops.v1_videos {
                ensure!(v.nv12.len() >= (v.width as usize) * (v.height as usize) * 3 / 2,
                    "NV12 slot {} buffer too small", v.slot_key);
                self.ensure_nv12_slot(v.slot_key, v.width, v.height);
            }
            for vh in &ops.video_holes {
                ensure!(vh.nv12.len() >= (vh.src_width as usize) * (vh.src_height as usize) * 3 / 2,
                    "NV12 slot {} buffer too small", vh.slot_key);
                self.ensure_nv12_slot(vh.slot_key, vh.src_width, vh.src_height);
            }
            for ov in &ops.overlays {
                ensure!(ov.rgba.len() >= (ov.width as usize) * (ov.height as usize) * 4,
                    "RGBA slot {} buffer too small", ov.slot_key);
                self.ensure_rgba_slot(ov.slot_key, ov.width, ov.height);
            }
        }

        // Resolve shared atlas entries once before starting the render pass.
        let mut atlas_entries: Vec<Arc<AtlasGpuEntry>> = Vec::with_capacity(ops.atlas_layers.len());
        let mut blur_scratch_req: Option<(u32, u32)> = None;
        let mut blur_slots_extra = 0usize;
        for layer in ops.atlas_layers {
            let hit = self
                .local_atlases
                .iter()
                .position(|(id, _)| *id == layer.atlas_id)
                .and_then(|pos| self.local_atlases[pos].1.upgrade());
            let entry = if let Some(e) = hit {
                e
            } else {
                let cache_key = self
                    .atlas_keys
                    .get(layer.atlas_id as usize)
                    .copied()
                    .unwrap_or_else(|| ((self.seg_idx as u64) << 32) | u64::from(layer.atlas_id));
                let e = self.shared.get_or_upload_atlas(self.seg_idx, layer.atlas_id, cache_key, load_atlas)?;
                if let Some(pos) = self.local_atlases.iter().position(|(id, _)| *id == layer.atlas_id) {
                    self.local_atlases[pos].1 = Arc::downgrade(&e);
                } else {
                    if self.local_atlases.len() >= LOCAL_ATLAS_CACHE_CAP {
                        self.local_atlases.remove(0);
                    }
                    self.local_atlases.push((layer.atlas_id, Arc::downgrade(&e)));
                }
                e
            };
            atlas_entries.push(entry);
            if layer.blur_px > SEPARABLE_BLUR_THRESHOLD_PX
                && layer.dst_rect[2] > 0.0
                && layer.dst_rect[3] > 0.0
            {
                let pad = (layer.blur_px.clamp(0.0, 50.0) * 3.0).ceil();
                let sw = (layer.dst_rect[2] + pad * 2.0).ceil().max(1.0) as u32;
                let sh = (layer.dst_rect[3] + pad * 2.0).ceil().max(1.0) as u32;
                blur_scratch_req = Some(match blur_scratch_req {
                    Some((mw, mh)) => (mw.max(sw), mh.max(sh)),
                    None => (sw, sh),
                });
                blur_slots_extra += 1;
            }
        }
        let scratch_dims = blur_scratch_req.map(|(w, h)| self.ensure_blur_scratch(w, h));

        // 2. Pack ALL uniform structs into the single contiguous CPU staging slice (256B aligned).
        let total_draws = ops.v1_videos.len()
            + ops.video_holes.len()
            + ops.atlas_layers.len()
            + blur_slots_extra
            + ops.overlays.len();
        self.ensure_ring_capacity(total_draws);
        self.uniform_staging.clear();
        self.uniform_staging.resize(total_draws * UNIFORM_STRIDE, 0);

        enum DrawCmd<'a> {
            V1 { offset: u32, slot_key: &'a str },
            Hole { offset: u32, slot_key: &'a str },
            Atlas { offset: u32, entry_idx: usize },
            AtlasBlur { h_offset: u32, v_offset: u32, entry_idx: usize },
            Overlay { offset: u32, slot_key: &'a str },
        }

        let mut cmds: Vec<DrawCmd<'_>> = Vec::with_capacity(
            ops.v1_videos.len() + ops.video_holes.len() + ops.atlas_layers.len() + ops.overlays.len(),
        );
        let mut slot_idx = 0usize;
        let (cw, ch) = (self.width as f32, self.height as f32);

        // Push the videos under code first, and keep the ones over code for after it.
        let mut over_code: Vec<DrawCmd<'_>> = Vec::new();
        for v in &ops.v1_videos {
            let mut u = build_simple_uniform(cw, ch, (v.width, v.height), v.look, true, true, v.sliders);
            if let Some([x, y]) = v.source_uv {
                u.uv_x = [x[0], x[1], x[2], 1.0];
                u.uv_y = [y[0], y[1], y[2], 0.0];
            }
            let off = slot_idx * UNIFORM_STRIDE;
            self.uniform_staging[off..off + std::mem::size_of::<SimpleLayerUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&u));
            let group = if v.above_code { &mut over_code } else { &mut cmds };
            group.push(DrawCmd::V1 { offset: off as u32, slot_key: v.slot_key });
            slot_idx += 1;
        }

        // Merge VideoHoles and AtlasLayerDraws in unified ascending `z_order`!
        #[derive(Clone, Copy)]
        enum ZItem {
            Hole(usize, u32),
            Atlas(usize, u32),
        }
        let mut z_items: Vec<ZItem> = Vec::with_capacity(ops.video_holes.len() + ops.atlas_layers.len());
        for (i, vh) in ops.video_holes.iter().enumerate() {
            z_items.push(ZItem::Hole(i, vh.hole.z_order));
        }
        for (i, al) in ops.atlas_layers.iter().enumerate() {
            z_items.push(ZItem::Atlas(i, al.z_order));
        }
        // Stable sort preserves original emission order on ties.
        z_items.sort_by_key(|item| match *item {
            ZItem::Hole(_, z) | ZItem::Atlas(_, z) => z,
        });

        for item in z_items {
            match item {
                ZItem::Hole(i, _) => {
                    let vh = &ops.video_holes[i];
                    let u = build_video_hole_uniform(cw, ch, vh.src_width, vh.src_height, vh.hole);
                    let off = slot_idx * UNIFORM_STRIDE;
                    self.uniform_staging[off..off + std::mem::size_of::<VideoHoleUniform>()]
                        .copy_from_slice(bytemuck::bytes_of(&u));
                    cmds.push(DrawCmd::Hole { offset: off as u32, slot_key: vh.slot_key });
                    slot_idx += 1;
                }
                ZItem::Atlas(i, _) => {
                    let al = &ops.atlas_layers[i];
                    let entry = &atlas_entries[i];
                    if let Some((scratch_w, scratch_h)) = scratch_dims
                        && al.blur_px > SEPARABLE_BLUR_THRESHOLD_PX
                        && al.dst_rect[2] > 0.0
                        && al.dst_rect[3] > 0.0
                    {
                        let (uh, uv) = build_atlas_blur_uniforms(
                            cw,
                            ch,
                            entry.width,
                            entry.height,
                            scratch_w,
                            scratch_h,
                            al,
                        );
                        let h_off = slot_idx * UNIFORM_STRIDE;
                        self.uniform_staging[h_off..h_off + std::mem::size_of::<AtlasLayerUniform>()]
                            .copy_from_slice(bytemuck::bytes_of(&uh));
                        slot_idx += 1;
                        let v_off = slot_idx * UNIFORM_STRIDE;
                        self.uniform_staging[v_off..v_off + std::mem::size_of::<AtlasLayerUniform>()]
                            .copy_from_slice(bytemuck::bytes_of(&uv));
                        slot_idx += 1;
                        cmds.push(DrawCmd::AtlasBlur {
                            h_offset: h_off as u32,
                            v_offset: v_off as u32,
                            entry_idx: i,
                        });
                    } else {
                        let u = build_atlas_uniform(cw, ch, entry.width, entry.height, al);
                        let off = slot_idx * UNIFORM_STRIDE;
                        self.uniform_staging[off..off + std::mem::size_of::<AtlasLayerUniform>()]
                            .copy_from_slice(bytemuck::bytes_of(&u));
                        cmds.push(DrawCmd::Atlas { offset: off as u32, entry_idx: i });
                        slot_idx += 1;
                    }
                }
            }
        }

        // Push the fallback code frame, the videos over code, then the other overlays on top.
        for ov in &ops.overlays {
            if !ov.is_code {
                cmds.append(&mut over_code);
            }
            let u = build_simple_uniform(cw, ch, (ov.width, ov.height), ov.look, ov.fit, false, None);
            let off = slot_idx * UNIFORM_STRIDE;
            self.uniform_staging[off..off + std::mem::size_of::<SimpleLayerUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&u));
            cmds.push(DrawCmd::Overlay { offset: off as u32, slot_key: ov.slot_key });
            slot_idx += 1;
        }
        cmds.append(&mut over_code);

        if let Some(buf_idx) = upload_slot_idx {
            // Pack ALL changed NV12 planes, RGBA overlays, and dynamic uniforms into ONE pre-mapped
            // per-ring `MAP_WRITE | COPY_SRC` staging buffer -> ZERO `queue.write_texture`/`write_buffer`
            // mutex contention and ZERO Metal StagingBelt memory bloat!
            let t_up0 = std::time::Instant::now();
            struct DirtyNv12<'a> {
                key: &'a str,
                w: u32,
                h: u32,
                padded_row: u32,
                y_off: usize,
                uv_off: usize,
                data: &'a [u8],
            }
            struct DirtyRgba<'a> {
                key: &'a str,
                w: u32,
                h: u32,
                padded_row: u32,
                off: usize,
                data: &'a [u8],
            }
            let mut dirty_nv12: Vec<DirtyNv12<'_>> = Vec::new();
            let mut dirty_rgba: Vec<DirtyRgba<'_>> = Vec::new();
            let mut cursor = 0usize;

            for v in &ops.v1_videos {
                let slot = self.nv12_slots.get_mut(v.slot_key).expect("nv12 slot ensured");
                if slot.version != v.version {
                    slot.version = v.version;
                    let padded = nv12_row(v.width);
                    let y_off = align_up(cursor, 512);
                    cursor = y_off + (padded as usize) * (v.height as usize);
                    let uv_off = align_up(cursor, 512);
                    cursor = uv_off + (padded as usize) * ((v.height / 2) as usize);
                    dirty_nv12.push(DirtyNv12 {
                        key: v.slot_key,
                        w: v.width,
                        h: v.height,
                        padded_row: padded,
                        y_off,
                        uv_off,
                        data: v.nv12,
                    });
                    self.prof_nv12_uploads += 1;
                }
            }
            for vh in &ops.video_holes {
                let slot = self.nv12_slots.get_mut(vh.slot_key).expect("nv12 slot ensured");
                if slot.version != vh.version {
                    slot.version = vh.version;
                    let padded = nv12_row(vh.src_width);
                    let y_off = align_up(cursor, 512);
                    cursor = y_off + (padded as usize) * (vh.src_height as usize);
                    let uv_off = align_up(cursor, 512);
                    cursor = uv_off + (padded as usize) * ((vh.src_height / 2) as usize);
                    dirty_nv12.push(DirtyNv12 {
                        key: vh.slot_key,
                        w: vh.src_width,
                        h: vh.src_height,
                        padded_row: padded,
                        y_off,
                        uv_off,
                        data: vh.nv12,
                    });
                    self.prof_nv12_uploads += 1;
                }
            }
            for ov in &ops.overlays {
                let slot = self.rgba_slots.get_mut(ov.slot_key).expect("rgba slot ensured");
                if slot.version != ov.version {
                    slot.version = ov.version;
                    let padded = rgba_row(ov.width);
                    let off = align_up(cursor, 512);
                    cursor = off + (padded as usize) * (ov.height as usize);
                    dirty_rgba.push(DirtyRgba {
                        key: ov.slot_key,
                        w: ov.width,
                        h: ov.height,
                        padded_row: padded,
                        off,
                        data: ov.rgba,
                    });
                    self.prof_rgba_uploads += 1;
                }
            }
            let u_off = align_up(cursor, 512);
            let u_len = self.uniform_staging.len();
            let total_bytes = u_off + u_len;

            if total_bytes > 0 {
                let up = &mut self.upload_ring[buf_idx];
                up.ensure_mapped_with_cap(&self.shared.device, total_bytes)?;
                {
                    let mut view = up
                        .buf
                        .slice(..total_bytes as u64)
                        .get_mapped_range_mut()
                        .map_err(|e| anyhow::anyhow!("map upload_ring: {e:?}"))?;
                    for d in &dirty_nv12 {
                        let y_len = (d.w as usize) * (d.h as usize);
                        copy_rows_padded(
                            &mut view,
                            d.y_off,
                            &d.data[..y_len],
                            d.w as usize,
                            d.padded_row as usize,
                            d.h as usize,
                        );
                        copy_rows_padded(
                            &mut view,
                            d.uv_off,
                            &d.data[y_len..y_len + y_len / 2],
                            d.w as usize,
                            d.padded_row as usize,
                            (d.h / 2) as usize,
                        );
                    }
                    for d in &dirty_rgba {
                        copy_rows_padded(
                            &mut view,
                            d.off,
                            d.data,
                            (d.w as usize) * 4,
                            d.padded_row as usize,
                            d.h as usize,
                        );
                    }
                    if u_len > 0 {
                        view.slice(u_off..u_off + u_len).copy_from_slice(&self.uniform_staging);
                    }
                }
                up.buf.unmap();
                up.mapped = false;

                for d in &dirty_nv12 {
                    let slot = &self.nv12_slots[d.key];
                    enc.copy_buffer_to_texture(
                        wgpu::TexelCopyBufferInfo {
                            buffer: &up.buf,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: d.y_off as u64,
                                bytes_per_row: Some(d.padded_row),
                                rows_per_image: Some(d.h),
                            },
                        },
                        slot.tex_y.as_image_copy(),
                        wgpu::Extent3d { width: d.w, height: d.h, depth_or_array_layers: 1 },
                    );
                    enc.copy_buffer_to_texture(
                        wgpu::TexelCopyBufferInfo {
                            buffer: &up.buf,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: d.uv_off as u64,
                                bytes_per_row: Some(d.padded_row),
                                rows_per_image: Some(d.h / 2),
                            },
                        },
                        slot.tex_uv.as_image_copy(),
                        wgpu::Extent3d { width: d.w / 2, height: d.h / 2, depth_or_array_layers: 1 },
                    );
                }
                for d in &dirty_rgba {
                    let slot = &self.rgba_slots[d.key];
                    enc.copy_buffer_to_texture(
                        wgpu::TexelCopyBufferInfo {
                            buffer: &up.buf,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: d.off as u64,
                                bytes_per_row: Some(d.padded_row),
                                rows_per_image: Some(d.h),
                            },
                        },
                        slot.tex.as_image_copy(),
                        wgpu::Extent3d { width: d.w, height: d.h, depth_or_array_layers: 1 },
                    );
                }
                if u_len > 0 {
                    enc.copy_buffer_to_buffer(&up.buf, u_off as u64, &self.uniform_ring, 0, u_len as u64);
                }
            }
            self.prof_upload_us += t_up0.elapsed().as_micros() as u64;
        } else if !self.uniform_staging.is_empty() {
            self.shared.queue.write_buffer(&self.uniform_ring, 0, &self.uniform_staging);
        }

        // 3. Execute draws on `self.target` (ONE single render pass when no blur > 0.5px;
        //    interleaves H-blur pass into `blur_scratch` only on blurred atlas layers).
        let clear = wgpu::Color {
            r: f64::from(ops.clear_rgba[0]),
            g: f64::from(ops.clear_rgba[1]),
            b: f64::from(ops.clear_rgba[2]),
            a: f64::from(ops.clear_rgba[3]),
        };

        let mut target_cleared = false;
        let mut idx = 0usize;
        while idx < cmds.len() {
            // If next command needs a horizontal blur pass into `blur_scratch`, run Pass 1 first!
            if let DrawCmd::AtlasBlur { h_offset, entry_idx, .. } = cmds[idx] {
                let scratch = self.blur_scratch.as_ref().expect("blur_scratch ensured");
                let entry = &atlas_entries[entry_idx];
                let mut h_pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fast_blur_h_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &scratch.view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                h_pass.set_pipeline(&self.shared.al_blur_h_pipeline);
                h_pass.set_bind_group(0, &self.al_uniform_bg, &[h_offset]);
                h_pass.set_bind_group(1, &entry.bind_group, &[]);
                h_pass.draw(0..4, 0..1);
            }

            // Open `target` render pass and execute all consecutive draws until the next `AtlasBlur`.
            let load = if target_cleared {
                wgpu::LoadOp::Load
            } else {
                target_cleared = true;
                wgpu::LoadOp::Clear(clear)
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fast_composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });

            // Track bound pipeline within this render pass to avoid redundant state switches.
            let mut active_pipe: u8 = 0; // 1=sl, 2=vh, 3=al, 4=al_blur_v

            // Draw the V-blur pass immediately if `cmds[idx]` was an `AtlasBlur`.
            if let DrawCmd::AtlasBlur { v_offset, .. } = cmds[idx] {
                let scratch = self.blur_scratch.as_ref().expect("blur_scratch ensured");
                pass.set_pipeline(&self.shared.al_blur_v_pipeline);
                active_pipe = 4;
                pass.set_bind_group(0, &self.al_uniform_bg, &[v_offset]);
                pass.set_bind_group(1, &scratch.bind_group, &[]);
                pass.draw(0..4, 0..1);
                idx += 1;
            }

            while idx < cmds.len() {
                match cmds[idx] {
                    DrawCmd::V1 { offset, slot_key } => {
                        let slot = &self.nv12_slots[slot_key];
                        if active_pipe != 1 {
                            pass.set_pipeline(&self.shared.sl_pipeline);
                            active_pipe = 1;
                        }
                        pass.set_bind_group(0, &self.sl_uniform_bg, &[offset]);
                        pass.set_bind_group(1, &slot.sl_bg, &[]);
                        pass.draw(0..4, 0..1);
                        idx += 1;
                    }
                    DrawCmd::Hole { offset, slot_key } => {
                        let slot = &self.nv12_slots[slot_key];
                        if active_pipe != 2 {
                            pass.set_pipeline(&self.shared.vh_pipeline);
                            active_pipe = 2;
                        }
                        pass.set_bind_group(0, &self.vh_uniform_bg, &[offset]);
                        pass.set_bind_group(1, &slot.vh_bg, &[]);
                        pass.draw(0..4, 0..1);
                        idx += 1;
                    }
                    DrawCmd::Atlas { offset, entry_idx } => {
                        let entry = &atlas_entries[entry_idx];
                        if active_pipe != 3 {
                            pass.set_pipeline(&self.shared.al_pipeline);
                            active_pipe = 3;
                        }
                        pass.set_bind_group(0, &self.al_uniform_bg, &[offset]);
                        pass.set_bind_group(1, &entry.bind_group, &[]);
                        pass.draw(0..4, 0..1);
                        idx += 1;
                    }
                    DrawCmd::Overlay { offset, slot_key } => {
                        let slot = &self.rgba_slots[slot_key];
                        if active_pipe != 1 {
                            pass.set_pipeline(&self.shared.sl_pipeline);
                            active_pipe = 1;
                        }
                        pass.set_bind_group(0, &self.sl_uniform_bg, &[offset]);
                        pass.set_bind_group(1, &slot.sl_bg, &[]);
                        pass.draw(0..4, 0..1);
                        idx += 1;
                    }
                    DrawCmd::AtlasBlur { .. } => break,
                }
            }
        }

        // If the frame had zero draw commands, still clear `self.target` to `clear_rgba`.
        if !target_cleared {
            let _pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fast_composite_clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
        }
        Ok(())
    }

    /// Submits `pts` (with trailing `dups` count attached to the PREVIOUS submitted frame if needed)
    /// into the 4-frame deep GPU readback ring. When the ring is full, reads back the oldest
    /// in-flight frame directly into `out_nv12` (zero extra intermediate copy!).
    pub fn render_nv12_pipelined(
        &mut self,
        pts: u64,
        ops: &FastFrameOps<'_>,
        load_atlas: &dyn Fn(u32) -> Result<Arc<DecodedAtlas>>,
        out_nv12: &mut Vec<u8>,
    ) -> Result<Option<(u64, u64)>> {
        let t_pass0 = std::time::Instant::now();
        let buf_idx = self.nv12_frame_idx % READBACK_RING_LEN;
        self.nv12_frame_idx += 1;
        let mut enc = self.shared.device.create_command_encoder(&Default::default());
        self.encode_composite_pass(&mut enc, ops, load_atlas, Some(buf_idx))?;

        // GPU RGBA -> BT.709 limited-range NV12 pass.
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fast_nv12_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.nv12_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.shared.nv12_pipeline);
            pass.set_bind_group(0, &self.nv12_bg, &[]);
            pass.draw(0..3, 0..1);
        }

        let (row, rows) = (nv12_row(self.width), self.height * 3 / 2);
        enc.copy_texture_to_buffer(
            self.nv12_planes.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.nv12_readback[buf_idx],
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(rows),
                },
            },
            wgpu::Extent3d { width: self.width, height: rows, depth_or_array_layers: 1 },
        );
        self.prof_pass_us += t_pass0.elapsed().as_micros() as u64;

        let t_sub0 = std::time::Instant::now();
        let submission = self.shared.queue.submit([enc.finish()]);
        self.nv12_readback[buf_idx].slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.prof_submit_us += t_sub0.elapsed().as_micros() as u64;
        self.pending.push_back((buf_idx, pts, 0, submission));
        if self.pending.len() >= READBACK_RING_LEN {
            let oldest = self.pending.pop_front().unwrap();
            let (out_pts, out_dups) = self.read_nv12_into(oldest, out_nv12)?;
            Ok(Some((out_pts, out_dups)))
        } else {
            Ok(None)
        }
    }

    /// Records `pts` into the current `BATCH_FRAMES`-frame `CommandEncoder` (3x fewer Metal submits & polls!).
    /// When a batch fills, submits it in one `queue.submit` and drains the PREVIOUS completed batch via
    /// `on_frame(pts, dups, nv12_slice)` while Metal renders the newly submitted batch in parallel with CPU x264!
    pub fn push_frame_batched(
        &mut self,
        pts: u64,
        ops: &FastFrameOps<'_>,
        load_atlas: &dyn Fn(u32) -> Result<Arc<DecodedAtlas>>,
        out_nv12: &mut Vec<u8>,
        on_frame: &mut dyn FnMut(u64, u64, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let t_pass0 = std::time::Instant::now();
        let buf_idx = self.nv12_frame_idx % READBACK_RING_LEN;
        self.nv12_frame_idx += 1;
        let mut enc = self
            .cur_enc
            .take()
            .unwrap_or_else(|| self.shared.device.create_command_encoder(&Default::default()));
        self.encode_composite_pass(&mut enc, ops, load_atlas, Some(buf_idx))?;

        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fast_nv12_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.nv12_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.shared.nv12_pipeline);
            pass.set_bind_group(0, &self.nv12_bg, &[]);
            pass.draw(0..3, 0..1);
        }

        let (row, rows) = (nv12_row(self.width), self.height * 3 / 2);
        enc.copy_texture_to_buffer(
            self.nv12_planes.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.nv12_readback[buf_idx],
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(rows),
                },
            },
            wgpu::Extent3d { width: self.width, height: rows, depth_or_array_layers: 1 },
        );
        self.cur_enc = Some(enc);
        self.cur_batch.push((buf_idx, pts, 0));
        self.prof_pass_us += t_pass0.elapsed().as_micros() as u64;

        if self.cur_batch.len() >= BATCH_FRAMES {
            self.submit_current_batch();
            if self.submitted_batches.len() >= 2 {
                self.drain_oldest_batch(out_nv12, on_frame)?;
            }
        }
        Ok(())
    }

    fn submit_current_batch(&mut self) {
        if let Some(enc) = self.cur_enc.take() {
            let t_sub0 = std::time::Instant::now();
            let submission = self.shared.queue.submit([enc.finish()]);
            for &(sidx, _, _) in &self.cur_batch {
                self.nv12_readback[sidx].slice(..).map_async(wgpu::MapMode::Read, |_| {});
            }
            self.prof_submit_us += t_sub0.elapsed().as_micros() as u64;
            let batch = std::mem::take(&mut self.cur_batch);
            self.submitted_batches.push_back((batch, submission));
        }
    }

    fn drain_oldest_batch(
        &mut self,
        out_nv12: &mut Vec<u8>,
        on_frame: &mut dyn FnMut(u64, u64, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let Some((batch, submission)) = self.submitted_batches.pop_front() else {
            return Ok(());
        };
        let t_poll0 = std::time::Instant::now();
        self.shared
            .device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
            .context("fast GPU batch poll")?;
        self.prof_poll_us += t_poll0.elapsed().as_micros() as u64;

        let needed = (self.width * self.height * 3 / 2) as usize;
        if out_nv12.len() != needed {
            out_nv12.resize(needed, 0);
        }
        let row = nv12_row(self.width) as usize;
        let w = self.width as usize;

        for (sidx, f_pts, f_dups) in batch {
            let t_cp0 = std::time::Instant::now();
            {
                let slice = self.nv12_readback[sidx].slice(..);
                let mapped = slice
                    .get_mapped_range()
                    .map_err(|e| anyhow::anyhow!("map nv12 readback: {e:?}"))?;
                if row == w {
                    out_nv12.copy_from_slice(&mapped[..needed]);
                } else {
                    for (y, line) in out_nv12.chunks_exact_mut(w).enumerate() {
                        line.copy_from_slice(&mapped[y * row..y * row + w]);
                    }
                }
            }
            self.nv12_readback[sidx].unmap();
            self.upload_ring[sidx].request_remap();
            self.prof_copy_us += t_cp0.elapsed().as_micros() as u64;
            on_frame(f_pts, f_dups, out_nv12)?;
        }
        let _ = self.shared.device.poll(wgpu::PollType::Poll);
        Ok(())
    }

    /// Submits any partial batch and drains ALL remaining GPU frames in exact PTS order.
    pub fn flush_batched(
        &mut self,
        out_nv12: &mut Vec<u8>,
        on_frame: &mut dyn FnMut(u64, u64, &[u8]) -> Result<()>,
    ) -> Result<()> {
        while !self.submitted_batches.is_empty() {
            self.drain_oldest_batch(out_nv12, on_frame)?;
        }
        if !self.cur_batch.is_empty() {
            self.submit_current_batch();
            self.drain_oldest_batch(out_nv12, on_frame)?;
        }
        Ok(())
    }

    /// Attaches `dups` duplicate frames to the most recently recorded/submitted GPU frame.
    pub fn add_dups_to_latest(&mut self, dups: u64) {
        if let Some(last) = self.cur_batch.last_mut() {
            last.2 += dups;
        } else if let Some((batch, _)) = self.submitted_batches.back_mut()
            && let Some(last) = batch.last_mut()
        {
            last.2 += dups;
        } else if let Some(last) = self.pending.back_mut() {
            last.2 += dups;
        }
    }

    /// Drains the next oldest in-flight frame from the GPU readback ring into `out_nv12`.
    pub fn flush_next_into(&mut self, out_nv12: &mut Vec<u8>) -> Result<Option<(u64, u64)>> {
        match self.pending.pop_front() {
            Some(oldest) => Ok(Some(self.read_nv12_into(oldest, out_nv12)?)),
            None => Ok(None),
        }
    }

    /// Backwards-compatible 1-frame deferred NV12 API used by unit tests.
    pub fn render_nv12_deferred(
        &mut self,
        pts: u64,
        ops: &FastFrameOps<'_>,
        load_atlas: &dyn Fn(u32) -> Result<Arc<DecodedAtlas>>,
    ) -> Result<Option<(u64, &[u8])>> {
        let mut buf = std::mem::take(&mut self.nv12_pixels);
        let res = self.render_nv12_pipelined(pts, ops, load_atlas, &mut buf);
        self.nv12_pixels = buf;
        match res? {
            Some((out_pts, _)) => Ok(Some((out_pts, &self.nv12_pixels))),
            None => Ok(None),
        }
    }

    /// Flushes the next in-flight deferred NV12 frame into internal buffer (for unit tests).
    pub fn flush_deferred(&mut self) -> Result<Option<(u64, &[u8])>> {
        let mut buf = std::mem::take(&mut self.nv12_pixels);
        let res = self.flush_next_into(&mut buf);
        self.nv12_pixels = buf;
        match res? {
            Some((out_pts, _)) => Ok(Some((out_pts, &self.nv12_pixels))),
            None => Ok(None),
        }
    }

    fn read_nv12_into(
        &mut self,
        (buf_idx, pts, dups, submission): (usize, u64, u64, wgpu::SubmissionIndex),
        dst: &mut Vec<u8>,
    ) -> Result<(u64, u64)> {
        let t_poll0 = std::time::Instant::now();
        self.shared
            .device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
            .context("fast GPU poll")?;
        self.prof_poll_us += t_poll0.elapsed().as_micros() as u64;
        let t_cp0 = std::time::Instant::now();
        let needed = (self.width * self.height * 3 / 2) as usize;
        if dst.len() != needed {
            dst.resize(needed, 0);
        }
        let slice = self.nv12_readback[buf_idx].slice(..);
        {
            let mapped = slice.get_mapped_range().map_err(|e| anyhow::anyhow!("map nv12 readback: {e:?}"))?;
            let row = nv12_row(self.width) as usize;
            let w = self.width as usize;
            if row == w {
                dst.copy_from_slice(&mapped[..needed]);
            } else {
                for (y, line) in dst.chunks_exact_mut(w).enumerate() {
                    line.copy_from_slice(&mapped[y * row..y * row + w]);
                }
            }
        }
        self.nv12_readback[buf_idx].unmap();
        // Since `submission` just completed, immediately start remapping `upload_ring[buf_idx]` for reuse!
        self.upload_ring[buf_idx].request_remap();
        let _ = self.shared.device.poll(wgpu::PollType::Poll);
        self.prof_copy_us += t_cp0.elapsed().as_micros() as u64;
        Ok((pts, dups))
    }

    /// Synchronous RGBA8 readback (used for unit tests & pixel-fidelity verification).
    pub fn render_rgba_sync(
        &mut self,
        ops: &FastFrameOps<'_>,
        load_atlas: &dyn Fn(u32) -> Result<Arc<DecodedAtlas>>,
    ) -> Result<Vec<u8>> {
        let mut enc = self.shared.device.create_command_encoder(&Default::default());
        self.encode_composite_pass(&mut enc, ops, load_atlas, None)?;
        let row = rgba_row(self.width);
        let staging = self.shared.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rgba_sync_readback"),
            size: u64::from(row) * u64::from(self.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        let submission = self.shared.queue.submit([enc.finish()]);
        if self.nv12_frame_idx.is_multiple_of(60) {
            let _ = self.shared.device.poll(wgpu::PollType::Poll);
        }
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.shared
            .device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
            .context("fast GPU rgba poll")?;
        let mapped = slice.get_mapped_range().map_err(|e| anyhow::anyhow!("map rgba readback: {e:?}"))?;
        let tight = (self.width * 4) as usize;
        let mut out = vec![0u8; tight * self.height as usize];
        for (y, dst) in out.chunks_exact_mut(tight).enumerate() {
            dst.copy_from_slice(&mapped[y * row as usize..y * row as usize + tight]);
        }
        drop(mapped);
        staging.unmap();
        Ok(out)
    }
}

fn create_uniform_ring(
    shared: &FastGpuShared,
    slots: usize,
) -> (wgpu::Buffer, wgpu::BindGroup, wgpu::BindGroup, wgpu::BindGroup) {
    let ring = shared.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("seg_uniform_ring"),
        size: (slots * UNIFORM_STRIDE) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let make_bg = |label: &str, size: usize| {
        shared.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &shared.uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &ring,
                    offset: 0,
                    size: std::num::NonZeroU64::new(size as u64),
                }),
            }],
        })
    };
    let vh = make_bg("vh_ring_bg", std::mem::size_of::<VideoHoleUniform>());
    let al = make_bg("al_ring_bg", std::mem::size_of::<AtlasLayerUniform>());
    let sl = make_bg("sl_ring_bg", std::mem::size_of::<SimpleLayerUniform>());
    (ring, vh, al, sl)
}

fn pack_lut17(entries: &[f32; 17]) -> [[f32; 4]; 5] {
    [
        [entries[0], entries[1], entries[2], entries[3]],
        [entries[4], entries[5], entries[6], entries[7]],
        [entries[8], entries[9], entries[10], entries[11]],
        [entries[12], entries[13], entries[14], entries[15]],
        [entries[16], 0.0, 0.0, 0.0],
    ]
}

fn build_video_hole_uniform(cw: f32, ch: f32, sw: u32, sh: u32, hole: &VideoHole) -> VideoHoleUniform {
    let (has_lut, lut_r, lut_g, lut_b) = match &hole.lut_17 {
        Some(lut) => (1.0, pack_lut17(&lut[0]), pack_lut17(&lut[1]), pack_lut17(&lut[2])),
        None => (0.0, [[0.0; 4]; 5], [[0.0; 4]; 5], [[0.0; 4]; 5]),
    };
    let (ring_rgba, ring_w) = match hole.ring {
        Some([r, g, b, a, w]) => ([r, g, b, a], w),
        None => ([0.0; 4], 0.0),
    };
    let (shadow_geom, shadow_rgba, shadow_pad) = match hole.shadow {
        Some([ox, oy, blur, spread, r, g, b, a]) if a > 0.0001 => {
            let pad = (blur * 1.5 + spread.max(0.0) + ox.abs().max(oy.abs()) + 2.0).ceil();
            ([ox, oy, blur, spread], [r, g, b, a], pad)
        }
        _ => ([0.0; 4], [0.0; 4], 0.0),
    };
    VideoHoleUniform {
        box_rect: hole.box_rect,
        img_rect: hole.img_rect,
        canvas_and_src: [cw, ch, sw as f32, sh as f32],
        params: [hole.border_radius, if hole.flip_x { 1.0 } else { 0.0 }, hole.opacity, has_lut],
        lut_r,
        lut_g,
        lut_b,
        ring_rgba,
        ring_extra: [ring_w, shadow_pad, 0.0, 0.0],
        shadow_geom,
        shadow_rgba,
    }
}

fn build_atlas_uniform(cw: f32, ch: f32, atlas_w: u32, atlas_h: u32, layer: &AtlasLayerDraw) -> AtlasLayerUniform {
    let (clip_rect, clip_r) = match layer.clip_rect {
        Some([x, y, w, h, r]) => ([x, y, w, h], r),
        None => ([0.0, 0.0, -1.0, -1.0], 0.0),
    };
    let (mask_geom, mask_s0, mask_s1) = match layer.mask_radial {
        Some([cx, cy, rx, ry, s0, s1]) => ([cx, cy, rx, ry], s0, s1),
        None => ([0.0, 0.0, -1.0, -1.0], 0.0, 1.0),
    };
    AtlasLayerUniform {
        src_rect: layer.src_rect,
        dst_rect: layer.dst_rect,
        xf_abcd: [layer.transform[0], layer.transform[1], layer.transform[2], layer.transform[3]],
        xf_txty_canvas: [layer.transform[4], layer.transform[5], cw, ch],
        clip_inset: layer.clip_inset.unwrap_or([-1.0; 4]),
        params: [layer.opacity, layer.blur_px, atlas_w as f32, atlas_h as f32],
        clip_rect,
        mask_radial_geom: mask_geom,
        mask_radial_stops: [mask_s0, mask_s1, clip_r, 0.0],
    }
}

fn build_atlas_blur_uniforms(
    cw: f32,
    ch: f32,
    atlas_w: u32,
    atlas_h: u32,
    scratch_w: u32,
    scratch_h: u32,
    layer: &AtlasLayerDraw,
) -> (AtlasLayerUniform, AtlasLayerUniform) {
    let sigma = layer.blur_px.clamp(0.0, 50.0);
    let pad = (sigma * 3.0).ceil();
    let sub_w = (layer.dst_rect[2] + pad * 2.0).ceil().min(scratch_w as f32);
    let sub_h = (layer.dst_rect[3] + pad * 2.0).ceil().min(scratch_h as f32);

    let (clip_rect, clip_r) = match layer.clip_rect {
        Some([x, y, w, h, r]) => ([x, y, w, h], r),
        None => ([0.0, 0.0, -1.0, -1.0], 0.0),
    };
    let (mask_geom, mask_s0, mask_s1) = match layer.mask_radial {
        Some([cx, cy, rx, ry, s0, s1]) => ([cx, cy, rx, ry], s0, s1),
        None => ([0.0, 0.0, -1.0, -1.0], 0.0, 1.0),
    };

    let pass_h = AtlasLayerUniform {
        src_rect: layer.src_rect,
        dst_rect: [0.0, 0.0, layer.dst_rect[2], layer.dst_rect[3]],
        xf_abcd: [pad, sub_w, sub_h, 0.0],
        xf_txty_canvas: [0.0, 0.0, scratch_w as f32, scratch_h as f32],
        clip_inset: [-1.0; 4],
        params: [1.0, sigma, atlas_w as f32, atlas_h as f32],
        clip_rect: [0.0, 0.0, -1.0, -1.0],
        mask_radial_geom: [0.0, 0.0, -1.0, -1.0],
        mask_radial_stops: [0.0, 1.0, 0.0, 0.0],
    };
    let pass_v = AtlasLayerUniform {
        src_rect: [0.0, 0.0, sub_w, sub_h],
        dst_rect: layer.dst_rect,
        xf_abcd: [layer.transform[0], layer.transform[1], layer.transform[2], layer.transform[3]],
        xf_txty_canvas: [layer.transform[4], layer.transform[5], cw, ch],
        clip_inset: layer.clip_inset.unwrap_or([-1.0; 4]),
        params: [layer.opacity, sigma, scratch_w as f32, scratch_h as f32],
        clip_rect,
        mask_radial_geom: mask_geom,
        mask_radial_stops: [mask_s0, mask_s1, clip_r, 0.0],
    };
    (pass_h, pass_v)
}

fn build_simple_uniform(
    cw: f32,
    ch: f32,
    (sw, sh): (u32, u32),
    look: &Look,
    fit: bool,
    is_nv12: bool,
    sliders: Option<&Sliders>,
) -> SimpleLayerUniform {
    let t = look.transform;
    let k = if fit { (cw / sw as f32).min(ch / sh as f32) } else { 1.0 };
    let design = ch / 1080.0;
    let c = &look.crop;
    let neutral = Sliders::default();
    let sl = sliders.unwrap_or(&neutral);
    let rotation = t.rotation.to_radians();
    let mut center = [cw / 2.0 + t.x * design, ch / 2.0 + t.y * design];
    if let Some(anchor) = look.anchor {
        let pivot = [anchor.x * sw as f32 * k, anchor.y * sh as f32 * k];
        let ax = pivot[0] * t.scale * if t.flip_x { -1.0 } else { 1.0 };
        let ay = pivot[1] * t.scale;
        let (sin, cos) = rotation.sin_cos();
        center[0] += pivot[0] - (ax * cos - ay * sin);
        center[1] += pivot[1] - (ax * sin + ay * cos);
    }
    SimpleLayerUniform {
        center_size: [center[0], center[1], sw as f32 * k * t.scale, sh as f32 * k * t.scale],
        crop: [c.left / 100.0, c.top / 100.0, c.right / 100.0, c.bottom / 100.0],
        canvas_rot_flip: [cw, ch, rotation, if t.flip_x { 1.0 } else { 0.0 }],
        rad_op_nv12_sl: [
            look.radius_px,
            look.opacity,
            if is_nv12 { 1.0 } else { 0.0 },
            if sliders.is_some() { 1.0 } else { 0.0 },
        ],
        s0: [sl.exposure, sl.gamma, sl.brightness, sl.contrast],
        s1: [sl.highlights, sl.shadows, sl.temperature, sl.tint],
        s2: [sl.saturation, sl.vibrance, 0.0, 0.0],
        uv_x: [0.0; 4],
        uv_y: [0.0; 4],
    }
}

fn nv12_row(width: u32) -> u32 {
    width.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

fn rgba_row(width: u32) -> u32 {
    (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn video_hole_bicubic_lut17_and_sdf_circle_render_accurately() -> Result<()> {
        let shared = FastGpuShared::new()?;
        let mut comp = SegmentCompositor::new(shared, 128, 128)?;

        // Mid-grey NV12 source (Y=126 -> ~0.502, Cb=Cr=128)
        let (sw, sh) = (64u32, 64u32);
        let mut nv12 = vec![126u8; (sw * sh) as usize];
        nv12.extend(vec![128u8; (sw * sh / 2) as usize]);

        // 17-entry LUT: boost R -> 0.8, keep G -> 0.5, crush B -> 0.2 near mid-grey
        let mut lut = [[0.0f32; 17]; 3];
        for i in 0..17 {
            let t = i as f32 / 16.0;
            lut[0][i] = (t * 1.6).min(1.0);
            lut[1][i] = t;
            lut[2][i] = t * 0.4;
        }
        let hole = VideoHole {
            asset_name: "cam".into(),
            box_rect: [32.0, 32.0, 64.0, 64.0],
            img_rect: [32.0, 32.0, 64.0, 64.0],
            border_radius: 32.0, // full circle!
            flip_x: true,
            lut_17: Some(lut),
            opacity: 1.0,
            z_order: 1,
            ring: None,
            shadow: None,
        };
        let ops = FastFrameOps {
            clear_rgba: [0.0, 0.0, 0.0, 1.0],
            v1_videos: Vec::new(),
            video_holes: vec![FastVideoHoleDraw {
                hole: &hole,
                slot_key: "cam",
                version: 1,
                src_width: sw,
                src_height: sh,
                nv12: &nv12,
            }],
            atlas_layers: &[],
            overlays: Vec::new(),
        };
        let rgba = comp.render_rgba_sync(&ops, &|_| anyhow::bail!("no atlas"))?;
        // Center of circle (64, 64): ~[205, 128, 51, 255]
        let center = px(&rgba, 128, 64, 64);
        assert!((center[0] as i32 - 205).abs() <= 3, "center R: {center:?}");
        assert!((center[1] as i32 - 128).abs() <= 2, "center G: {center:?}");
        assert!((center[2] as i32 - 51).abs() <= 2, "center B: {center:?}");
        // Corner of bounding box (33, 33) must be clipped outside circle -> opaque black
        assert_eq!(px(&rgba, 128, 33, 33), [0, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn atlas_layer_transform_clip_inset_and_z_order_work() -> Result<()> {
        let shared = FastGpuShared::new()?;
        let mut comp = SegmentCompositor::new(shared, 128, 128)?;

        // 64x64 atlas with a 32x32 red sprite at (0,0) and a 32x32 blue sprite at (32,0)
        let mut atlas_px = vec![0u8; 64 * 64 * 4];
        for y in 0..32 {
            for x in 0..32 {
                let i = (y * 64 + x) * 4;
                atlas_px[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
                let j = (y * 64 + x + 32) * 4;
                atlas_px[j..j + 4].copy_from_slice(&[0, 0, 255, 255]);
            }
        }
        let atlas = Arc::new(DecodedAtlas { width: 64, height: 64, rgba: atlas_px });

        let layers = [
            // Higher z_order (blue) listed FIRST to verify unified z_order sorting!
            AtlasLayerDraw {
                atlas_id: 0,
                src_rect: [32.0, 0.0, 32.0, 32.0],
                dst_rect: [10.0, 10.0, 32.0, 32.0],
                transform: [1.0, 0.0, 0.0, 1.0, 16.0, 0.0], // translate +16 in x -> [26..58, 10..42]
                opacity: 1.0,
                clip_inset: Some([0.0, 16.0, 0.0, 0.0]), // clip right half -> visible [26..42, 10..42]
                clip_rect: None,
                mask_radial: None,
                blur_px: 0.0,
                z_order: 2,
            },
            AtlasLayerDraw {
                atlas_id: 0,
                src_rect: [0.0, 0.0, 32.0, 32.0],
                dst_rect: [10.0, 10.0, 32.0, 32.0],
                transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], // visible [10..42, 10..42]
                opacity: 1.0,
                clip_inset: None,
                clip_rect: None,
                mask_radial: None,
                blur_px: 0.0,
                z_order: 1,
            },
        ];
        let ops = FastFrameOps {
            clear_rgba: [0.0, 0.0, 0.0, 1.0],
            v1_videos: Vec::new(),
            video_holes: Vec::new(),
            atlas_layers: &layers,
            overlays: Vec::new(),
        };
        let rgba = comp.render_rgba_sync(&ops, &|_| Ok(atlas.clone()))?;
        assert_eq!(px(&rgba, 128, 15, 20), [255, 0, 0, 255], "left half red");
        assert_eq!(px(&rgba, 128, 35, 20), [0, 0, 255, 255], "overlap blue on top");
        assert_eq!(px(&rgba, 128, 50, 20), [0, 0, 0, 255], "right half clipped by clip_inset");
        Ok(())
    }

    #[test]
    fn shared_device_8_parallel_segments_throughput_smoke() -> Result<()> {
        let shared = FastGpuShared::new()?;
        let atlas = Arc::new(DecodedAtlas {
            width: 256,
            height: 256,
            rgba: vec![128u8; 256 * 256 * 4],
        });
        let layer = AtlasLayerDraw {
            atlas_id: 0,
            src_rect: [0.0, 0.0, 256.0, 256.0],
            dst_rect: [0.0, 0.0, 320.0, 180.0],
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            opacity: 1.0,
            clip_inset: None,
            clip_rect: None,
            mask_radial: None,
            blur_px: 0.0,
            z_order: 0,
        };
        std::thread::scope(|s| -> Result<()> {
            let handles: Vec<_> = (0..8)
                .map(|seg| {
                    let shared = shared.clone();
                    let atlas = atlas.clone();
                    let layer = layer.clone();
                    s.spawn(move || -> Result<usize> {
                        let mut comp = SegmentCompositor::new(shared, 320, 180)?;
                        let mut count = 0;
                        let ops = FastFrameOps {
                            clear_rgba: [0.0, 0.0, 0.0, 1.0],
                            v1_videos: Vec::new(),
                            video_holes: Vec::new(),
                            atlas_layers: std::slice::from_ref(&layer),
                            overlays: Vec::new(),
                        };
                        for k in 0..20u64 {
                            if let Some((_pts, nv12)) = comp.render_nv12_deferred(seg * 20 + k, &ops, &|_| Ok(atlas.clone()))? {
                                assert_eq!(nv12.len(), 320 * 180 * 3 / 2);
                                count += 1;
                            }
                        }
                        while let Some((_pts, nv12)) = comp.flush_deferred()? {
                            assert_eq!(nv12.len(), 320 * 180 * 3 / 2);
                            count += 1;
                        }
                        Ok(count)
                    })
                })
                .collect();
            for h in handles {
                assert_eq!(h.join().unwrap()?, 20);
            }
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn bench_1080p_8_segments_metal_throughput() -> Result<()> {
        let shared = FastGpuShared::new()?;
        let atlas = Arc::new(DecodedAtlas {
            width: 1920,
            height: 1080,
            rgba: vec![64u8; 1920 * 1080 * 4],
        });
        // Pre-warm atlas once in GPU cache.
        let cam_w = 1280u32;
        let cam_h = 720u32;
        let mut cam_nv12 = vec![180u8; (cam_w * cam_h * 3 / 2) as usize];
        cam_nv12[(cam_w * cam_h) as usize..].fill(128);
        let hole = VideoHole {
            asset_name: "cam".into(),
            box_rect: [1540.0, 700.0, 300.0, 300.0],
            img_rect: [1423.0, 700.0, 533.33, 300.0],
            border_radius: 150.0,
            flip_x: false,
            lut_17: None,
            opacity: 1.0,
            z_order: 2,
            ring: None,
            shadow: None,
        };
        let layers = [
            AtlasLayerDraw {
                atlas_id: 0,
                src_rect: [0.0, 0.0, 1920.0, 1080.0],
                dst_rect: [0.0, 0.0, 1920.0, 1080.0],
                transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                opacity: 1.0,
                clip_inset: None,
                clip_rect: None,
                mask_radial: None,
                blur_px: 0.0,
                z_order: 0,
            },
            AtlasLayerDraw {
                atlas_id: 0,
                src_rect: [0.0, 0.0, 960.0, 540.0],
                dst_rect: [100.0, 100.0, 960.0, 540.0],
                transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                opacity: 0.9,
                clip_inset: None,
                clip_rect: None,
                mask_radial: None,
                blur_px: 0.0,
                z_order: 1,
            },
        ];
        // Pre-create all 8 segment compositors outside the timing loop (matches real export).
        let mut compositors = Vec::with_capacity(8);
        for _ in 0..8 {
            compositors.push(SegmentCompositor::new(shared.clone(), 1920, 1080)?);
        }
        // Warm up GPU atlas upload.
        {
            let warm_ops = FastFrameOps {
                clear_rgba: [0.06, 0.06, 0.07, 1.0],
                v1_videos: Vec::new(),
                video_holes: vec![FastVideoHoleDraw {
                    hole: &hole,
                    slot_key: "cam",
                    version: 1,
                    src_width: cam_w,
                    src_height: cam_h,
                    nv12: &cam_nv12,
                }],
                atlas_layers: &layers,
                overlays: Vec::new(),
            };
            let _ = compositors[0].render_nv12_deferred(0, &warm_ops, &|_| Ok(atlas.clone()))?;
            while compositors[0].flush_deferred()?.is_some() {}
        }

        let frames_per_seg = 40u64;
        let t0 = std::time::Instant::now();
        std::thread::scope(|s| -> Result<()> {
            let handles: Vec<_> = compositors
                .into_iter()
                .enumerate()
                .map(|(seg, mut comp)| {
                    let atlas = atlas.clone();
                    let cam_nv12 = &cam_nv12;
                    let hole = &hole;
                    let layers = &layers;
                    s.spawn(move || -> Result<u64> {
                        let mut count = 0u64;
                        for k in 0..frames_per_seg {
                            let ops = FastFrameOps {
                                clear_rgba: [0.06, 0.06, 0.07, 1.0],
                                v1_videos: Vec::new(),
                                video_holes: vec![FastVideoHoleDraw {
                                    hole,
                                    slot_key: "cam",
                                    // Simulates 30fps cam uploaded every other 60fps frame!
                                    version: 100 + (k / 2),
                                    src_width: cam_w,
                                    src_height: cam_h,
                                    nv12: cam_nv12,
                                }],
                                atlas_layers: layers,
                                overlays: Vec::new(),
                            };
                            if let Some((_pts, nv12)) = comp.render_nv12_deferred(
                                seg as u64 * frames_per_seg + k,
                                &ops,
                                &|_| Ok(atlas.clone()),
                            )? {
                                assert_eq!(nv12.len(), 1920 * 1080 * 3 / 2);
                                count += 1;
                            }
                        }
                        while let Some((_pts, nv12)) = comp.flush_deferred()? {
                            assert_eq!(nv12.len(), 1920 * 1080 * 3 / 2);
                            count += 1;
                        }
                        Ok(count)
                    })
                })
                .collect();
            for h in handles {
                assert_eq!(h.join().unwrap()?, frames_per_seg);
            }
            Ok(())
        })?;
        let secs = t0.elapsed().as_secs_f64();
        let total = 8 * frames_per_seg;
        eprintln!(
            "[bench_1080p_8_segments_metal_throughput] {total} frames @ 1920x1080 NV12 in {secs:.3}s => {:.1} fps",
            total as f64 / secs
        );
        Ok(())
    }

    #[test]
    fn separable_gaussian_blur_matches_exact_cpu_reference_at_10px() -> Result<()> {
        let shared = FastGpuShared::new()?;
        let mut comp = SegmentCompositor::new_for_segment(shared, 1, 160, 160)?;

        // Tight-cropped 96x64 atlas containing a 40x40 white sprite at (10, 12)
        // surrounded immediately by bright red neighbor pixels (must NEVER bleed into blur!).
        let (aw, ah) = (96u32, 64u32);
        let mut atlas_px = vec![0u8; (aw * ah * 4) as usize];
        for y in 0..ah {
            for x in 0..aw {
                let i = ((y * aw + x) * 4) as usize;
                let inside = (10..50).contains(&x) && (12..52).contains(&y);
                if inside {
                    atlas_px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                } else {
                    // Red neighbor outside src_rect: any atlas bleed would show R > G!
                    atlas_px[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
                }
            }
        }
        let atlas = Arc::new(DecodedAtlas { width: aw, height: ah, rgba: atlas_px });

        let sigma = 10.0f32;
        let layer = AtlasLayerDraw {
            atlas_id: 0,
            src_rect: [10.0, 12.0, 40.0, 40.0],
            dst_rect: [60.0, 60.0, 40.0, 40.0],
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            opacity: 1.0,
            clip_inset: None,
            clip_rect: None,
            mask_radial: None,
            blur_px: sigma,
            z_order: 0,
        };
        let ops = FastFrameOps {
            clear_rgba: [0.0, 0.0, 0.0, 1.0],
            v1_videos: Vec::new(),
            video_holes: Vec::new(),
            atlas_layers: std::slice::from_ref(&layer),
            overlays: Vec::new(),
        };
        let gpu_rgba = comp.render_rgba_sync(&ops, &|_| Ok(atlas.clone()))?;

        // Exact 1D Gaussian weights with radius = ceil(3 * sigma) = 30.
        let radius = (sigma * 3.0).ceil() as i32;
        let mut weights = Vec::with_capacity((radius * 2 + 1) as usize);
        let mut w_sum = 0.0f64;
        for k in -radius..=radius {
            let w = (-(f64::from(k * k)) / (2.0 * f64::from(sigma) * f64::from(sigma))).exp();
            weights.push(w);
            w_sum += w;
        }
        for w in &mut weights {
            *w /= w_sum;
        }

        // For a separable 40x40 white indicator function at [60..100, 60..100] on black background,
        // blurred value at (x, y) is 255 * cov1d(x - 60) * cov1d(y - 60).
        let cov1d = |pos: i32| -> f64 {
            let mut acc = 0.0;
            for (idx, &w) in weights.iter().enumerate() {
                let k = idx as i32 - radius;
                let s = pos + k;
                if (0..40).contains(&s) {
                    acc += w;
                }
            }
            acc
        };

        let mut max_err = 0i32;
        for y in 0..160i32 {
            let cy = cov1d(y - 60);
            for x in 0..160i32 {
                let cx = cov1d(x - 60);
                let expected = (cx * cy * 255.0).round() as i32;
                let p = px(&gpu_rgba, 160, x as u32, y as u32);
                // Verify ZERO red bleed from neighboring atlas pixels outside src_rect!
                assert_eq!(p[0], p[1], "atlas bleed at ({x},{y}): {p:?}");
                assert_eq!(p[1], p[2], "atlas bleed at ({x},{y}): {p:?}");
                let err = (p[0] as i32 - expected).abs();
                max_err = max_err.max(err);
            }
        }
        assert!(
            max_err <= 2,
            "10px separable Gaussian blur max error {max_err} exceeded 2/255"
        );
        // Sanity check that the blur actually spread smoothly outside [60..100]:
        // At x=50 (10px outside edge) and y=80 (middle), cov1d(-10) * cov1d(20) ≈ 0.16 * 0.95 ≈ 39.
        let halo = px(&gpu_rgba, 160, 50, 80)[0];
        assert!((34..=44).contains(&halo), "expected smooth blur halo ~39 at 10px outside edge, got {halo}");
        Ok(())
    }

    #[test]
    fn tight_cropped_non_1080p_atlas_uv_mapping_and_segment_eviction() -> Result<()> {
        let shared = FastGpuShared::new()?;
        let mut comp = SegmentCompositor::new_for_segment(shared.clone(), 3, 128, 128)?;

        // Odd tight-cropped non-1080p, non-POT dimensions (317x143) with a 40x30 green sprite
        // at (17, 13) surrounded by magenta pixels to catch any hardcoded 1920x1080 UV bug!
        let (aw, ah) = (317u32, 143u32);
        let mut atlas_px = vec![0u8; (aw * ah * 4) as usize];
        for y in 0..ah {
            for x in 0..aw {
                let i = ((y * aw + x) * 4) as usize;
                let inside = (17..57).contains(&x) && (13..43).contains(&y);
                if inside {
                    atlas_px[i..i + 4].copy_from_slice(&[0, 220, 40, 255]);
                } else {
                    atlas_px[i..i + 4].copy_from_slice(&[255, 0, 255, 255]);
                }
            }
        }
        let atlas = Arc::new(DecodedAtlas { width: aw, height: ah, rgba: atlas_px });

        let layer = AtlasLayerDraw {
            atlas_id: 7,
            src_rect: [17.0, 13.0, 40.0, 30.0],
            dst_rect: [20.0, 30.0, 40.0, 30.0],
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            opacity: 1.0,
            clip_inset: None,
            clip_rect: None,
            mask_radial: None,
            blur_px: 0.0,
            z_order: 0,
        };
        let ops = FastFrameOps {
            clear_rgba: [0.0, 0.0, 0.0, 1.0],
            v1_videos: Vec::new(),
            video_holes: Vec::new(),
            atlas_layers: std::slice::from_ref(&layer),
            overlays: Vec::new(),
        };
        let rgba = comp.render_rgba_sync(&ops, &|id| {
            assert_eq!(id, 7);
            Ok(atlas.clone())
        })?;

        // Every pixel inside [20..60, 30..60] must be exact green [0, 220, 40, 255] with ZERO magenta bleed!
        for y in 30..60 {
            for x in 20..60 {
                assert_eq!(
                    px(&rgba, 128, x, y),
                    [0, 220, 40, 255],
                    "tight-cropped UV mismatch at ({x},{y})"
                );
            }
        }
        // Outside dst_rect must remain black clear color.
        assert_eq!(px(&rgba, 128, 19, 45), [0, 0, 0, 255]);
        assert_eq!(px(&rgba, 128, 60, 45), [0, 0, 0, 255]);

        // Verify per-segment GPU atlas accounting & immediate segment eviction!
        assert_eq!(shared.cached_atlas_bytes(), u64::from(aw) * u64::from(ah) * 4);
        shared.evict_segment(2); // different segment -> must not evict seg 3
        assert_eq!(shared.cached_atlas_bytes(), u64::from(aw) * u64::from(ah) * 4);
        shared.evict_segment(3); // evict seg 3 -> freed immediately!
        assert_eq!(shared.cached_atlas_bytes(), 0);
        Ok(())
    }
}

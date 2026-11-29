use anyhow::{Result, ensure};
use serde::Serialize;

/// The editor's live plot size.
pub const SCOPE_W: usize = 96;
pub const SCOPE_H: usize = 48;
/// `plastic scopes` plots one row per 8-bit level.
pub const EXPORT_SCOPE: (usize, usize) = (256, 256);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    Waveform,
    Parade,
    Vectorscope,
    Histogram,
}

impl ScopeKind {
    pub fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "waveform" => Self::Waveform,
            "parade" => Self::Parade,
            "vectorscope" => Self::Vectorscope,
            "histogram" => Self::Histogram,
            _ => anyhow::bail!("unknown scope kind {name}; use waveform, parade, vectorscope or histogram"),
        })
    }
}

pub fn scope_luma(r: f32, g: f32, b: f32) -> f32 {
    r * 0.2126 + g * 0.7152 + b * 0.0722
}

pub fn vector_position(r: f32, b: f32, luma: f32) -> (f32, f32) {
    ((b - luma) / 1.8556 + 0.5, 0.5 - (r - luma) / 1.5748)
}

/// Bins for a `size.0 x size.1` plot. `sample` caps the source grid (the editor samples at most 160x90).
pub fn scope_data(
    kind: ScopeKind, rgba: &[u8], width: usize, height: usize, (sw, sh): (usize, usize), sample: Option<(usize, usize)>,
) -> Vec<[u32; 3]> {
    let mut bins = vec![[0; 3]; sw * sh];
    if width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) || width == 0 || height == 0 || sw < 3 || sh == 0 {
        return bins;
    }
    let bin = |v: f32, n: usize| ((v.clamp(0., 1.) * n as f32) as usize).min(n - 1);
    let mut histogram = vec![[0u32; 3]; sw];
    let (dx, dy) = sample.map_or((1, 1), |(cx, cy)| (width.div_ceil(cx).max(1), height.div_ceil(cy).max(1)));
    for y in (0..height).step_by(dy) {
        for x in (0..width).step_by(dx) {
            let i = (y * width + x) * 4;
            let [r, g, b] = [rgba[i], rgba[i + 1], rgba[i + 2]].map(|v| f32::from(v) / 255.);
            let luma = scope_luma(r, g, b);
            match kind {
                ScopeKind::Waveform => {
                    let u = x * sw / width;
                    bins[bin(1. - luma, sh) * sw + u].iter_mut().for_each(|n| *n += 1);
                }
                ScopeKind::Parade => {
                    let span = sw / 3;
                    for (channel, level) in [r, g, b].into_iter().enumerate() {
                        let u = channel * span + x * span / width;
                        bins[bin(1. - level, sh) * sw + u][channel] += 1;
                    }
                }
                ScopeKind::Vectorscope => {
                    let (u, v) = vector_position(r, b, luma);
                    bins[bin(v, sh) * sw + bin(u, sw)].iter_mut().for_each(|n| *n += 1);
                }
                ScopeKind::Histogram => {
                    for (channel, level) in [r, g, b].into_iter().enumerate() {
                        histogram[bin(level, sw)][channel] += 1;
                    }
                }
            }
        }
    }
    if kind == ScopeKind::Histogram {
        let peak = histogram.iter().flatten().copied().max().unwrap_or(0).max(1) as usize;
        for (x, channels) in histogram.into_iter().enumerate() {
            for (channel, count) in channels.into_iter().enumerate() {
                for y in sh - (count as usize * sh).div_ceil(peak)..sh {
                    bins[y * sw + x][channel] = 1;
                }
            }
        }
    }
    bins
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeStats {
    pub width: u32,
    pub height: u32,
    pub mean_luma: f64,
    /// 256 bins of `[r, g, b]` pixel counts.
    pub histogram: Vec<[u64; 3]>,
    /// The lowest and highest 8-bit luma in each of the 256 waveform columns.
    pub waveform: Vec<[u8; 2]>,
}

pub fn stats(rgba: &[u8], width: u32, height: u32) -> Result<ScopeStats> {
    ensure!(width > 0 && height > 0 && rgba.len() == width as usize * height as usize * 4, "invalid RGBA frame");
    let columns = EXPORT_SCOPE.0;
    let mut histogram = vec![[0u64; 3]; 256];
    let mut waveform = vec![[u8::MAX, 0]; columns];
    let mut luma = 0.0;
    for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        for c in 0..3 {
            histogram[usize::from(p[c])][c] += 1;
        }
        let y = f64::from(p[0]) * 0.2126 + f64::from(p[1]) * 0.7152 + f64::from(p[2]) * 0.0722;
        luma += y;
        let column = &mut waveform[i % width as usize * columns / width as usize];
        let level = y.round() as u8;
        *column = [column[0].min(level), column[1].max(level)];
    }
    let waveform = waveform.into_iter().map(|[low, high]| if low > high { [0, 0] } else { [low, high] }).collect();
    Ok(ScopeStats { width, height, mean_luma: luma / (f64::from(width) * f64::from(height)), histogram, waveform })
}

/// The scope plotted at `EXPORT_SCOPE` over black, every source pixel sampled.
pub fn png_rgba(kind: ScopeKind, rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    ensure!(width > 0 && height > 0 && rgba.len() == width as usize * height as usize * 4, "invalid RGBA frame");
    let bins = scope_data(kind, rgba, width as usize, height as usize, EXPORT_SCOPE, None);
    let peak = bins.iter().flatten().copied().max().unwrap_or(0).max(1) as f32;
    Ok(bins.into_iter().flat_map(|counts| {
        let [r, g, b] = counts.map(|n| if n == 0 { 0 } else { (40. + 215. * (n as f32 / peak).sqrt()) as u8 });
        [r, g, b, 255]
    }).collect())
}

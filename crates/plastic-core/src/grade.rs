//! The reference editor's `look --stats` colour measurement and a fit of the `colorGrading` sliders to a reference look.
//! All maths is in gamma space, 0..1, the space `color::sliders` works in.

#![allow(clippy::chunks_exact_to_as_chunks)]

use crate::color::{self, Sliders};
use serde::{Deserialize, Serialize};

#[path = "grade_hues.rs"]
mod hues;

const BINS: usize = 1024;
const HUE_BANDS: [(&str, f32, f32); 9] = [
    ("red", 345.0, 15.0),
    ("orange", 15.0, 45.0),
    ("yellow", 45.0, 70.0),
    ("green", 70.0, 165.0),
    ("cyan", 165.0, 200.0),
    ("sky blue", 200.0, 240.0),
    ("blue", 240.0, 270.0),
    ("purple", 270.0, 315.0),
    ("magenta", 315.0, 345.0),
];
/// A band is listed in `hues` once it covers at least this share of the frame.
const MIN_BAND_SHARE: f64 = 0.01;
const NEUTRAL_REFERENCE_CHROMA: f64 = 0.012;
/// Subsample size cap for `match_sliders`.
const FIT_PIXELS: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Exposure {
    pub median: f64,
    pub mean: f64,
}

/// Share of crushed (luma <= 0.02) and blown (luma >= 0.98) pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clipped {
    pub crushed: f64,
    pub blown: f64,
}

/// `temp` is red minus blue (positive warm); `tint` is green minus the red-blue mean (positive green).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoneCast {
    pub temp: f64,
    pub tint: f64,
}

/// Zones split luma into thirds: shadows < 1/3, mids < 2/3, highlights above. An empty zone reads 0.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cast {
    pub shadows: ZoneCast,
    pub mids: ZoneCast,
    pub highlights: ZoneCast,
}

/// Chroma is max(rgb) - min(rgb).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saturation {
    pub mean: f64,
    pub p90: f64,
}

/// `share` is of the whole frame; `saturation` is the mean HSV saturation inside the band.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HueBand {
    pub name: String,
    pub share: f64,
    pub saturation: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameStats {
    pub exposure: Exposure,
    /// 1st luma percentile.
    pub blacks: f64,
    /// 99th luma percentile.
    pub whites: f64,
    /// 95th minus 5th luma percentile.
    pub contrast: f64,
    pub clipped: Clipped,
    pub cast: Cast,
    pub saturation: Saturation,
    /// Bands covering at least 1% of the frame, largest first. Pixels with HSV saturation < 0.12 or value < 0.1
    /// belong to no band, so a near-grey frame lists none.
    pub hues: Vec<HueBand>,
}

fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// Returns (hue degrees 0..360, HSV saturation, value).
fn hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    let d = mx - mn;
    if d <= 0.0 {
        return (0.0, 0.0, mx);
    }
    let h = if mx == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if mx == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    (h * 60.0, d / mx, mx)
}

fn band_of(h: f32) -> usize {
    HUE_BANDS
        .iter()
        .position(|&(_, lo, hi)| if lo > hi { h >= lo || h < hi } else { h >= lo && h < hi })
        .unwrap_or(0)
}

fn percentile(hist: &[u32; BINS], n: u64, p: f64) -> f64 {
    let target = (p * n as f64).ceil().max(1.0) as u64;
    let mut acc = 0u64;
    for (i, &c) in hist.iter().enumerate() {
        acc += c as u64;
        if acc >= target {
            return i as f64 / (BINS - 1) as f64;
        }
    }
    1.0
}

/// Measures premultiplied RGBA8. Fully transparent pixels are skipped; the rest are un-premultiplied.
pub fn measure(rgba: &[u8], width: u32, height: u32) -> FrameStats {
    let total = (width as usize * height as usize).min(rgba.len() / 4);
    let mut luma_hist = [0u32; BINS];
    let mut chroma_hist = [0u32; BINS];
    let (mut n, mut crushed, mut blown) = (0u64, 0u64, 0u64);
    let (mut luma_sum, mut chroma_sum) = (0f64, 0f64);
    let mut zones = [[0f64; 3]; 3];
    let mut bands = [(0u64, 0f64); 9];
    for px in rgba.chunks_exact(4).take(total) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        let k = 255.0 / a as f32;
        let c = [0, 1, 2].map(|i| (px[i] as f32 * k / 255.0).min(1.0));
        let l = luma(c);
        let (h, s, v) = hsv(c);
        let chroma = c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
        n += 1;
        luma_sum += l as f64;
        chroma_sum += chroma as f64;
        luma_hist[(l * (BINS - 1) as f32).round() as usize] += 1;
        chroma_hist[(chroma * (BINS - 1) as f32).round() as usize] += 1;
        crushed += (l <= 0.02) as u64;
        blown += (l >= 0.98) as u64;
        let z = if l < 1.0 / 3.0 { 0 } else if l < 2.0 / 3.0 { 1 } else { 2 };
        zones[z][0] += (c[0] - c[2]) as f64;
        zones[z][1] += (c[1] - (c[0] + c[2]) / 2.0) as f64;
        zones[z][2] += 1.0;
        if s >= 0.12 && v >= 0.1 {
            let b = &mut bands[band_of(h)];
            b.0 += 1;
            b.1 += s as f64;
        }
    }
    if n == 0 {
        return FrameStats {
            exposure: Exposure { median: 0.0, mean: 0.0 },
            blacks: 0.0,
            whites: 0.0,
            contrast: 0.0,
            clipped: Clipped { crushed: 0.0, blown: 0.0 },
            cast: Cast::default(),
            saturation: Saturation { mean: 0.0, p90: 0.0 },
            hues: vec![],
        };
    }
    let nf = n as f64;
    let zone = |z: [f64; 3]| {
        if z[2] > 0.0 { ZoneCast { temp: z[0] / z[2], tint: z[1] / z[2] } } else { ZoneCast::default() }
    };
    let mut hues: Vec<HueBand> = bands
        .iter()
        .enumerate()
        .filter(|(_, b)| b.0 as f64 / nf >= MIN_BAND_SHARE)
        .map(|(i, b)| HueBand {
            name: HUE_BANDS[i].0.to_string(),
            share: b.0 as f64 / nf,
            saturation: b.1 / b.0 as f64,
        })
        .collect();
    hues.sort_by(|a, b| b.share.total_cmp(&a.share));
    FrameStats {
        exposure: Exposure { median: percentile(&luma_hist, n, 0.5), mean: luma_sum / nf },
        blacks: percentile(&luma_hist, n, 0.01),
        whites: percentile(&luma_hist, n, 0.99),
        contrast: percentile(&luma_hist, n, 0.95) - percentile(&luma_hist, n, 0.05),
        clipped: Clipped { crushed: crushed as f64 / nf, blown: blown as f64 / nf },
        cast: Cast { shadows: zone(zones[0]), mids: zone(zones[1]), highlights: zone(zones[2]) },
        saturation: Saturation { mean: chroma_sum / nf, p90: percentile(&chroma_hist, n, 0.9) },
        hues,
    }
}

/// Euclidean distance over weighted differences; 0 means the same look, lower is closer. Weights:
/// exposure median x3 and mean x1; contrast x2; blacks and whites x1; each zone's cast temp and tint x4;
/// saturation mean x3 and p90 x1; crushed and blown share x1.
pub fn distance(a: &FrameStats, b: &FrameStats) -> f64 {
    let zones = |s: &FrameStats| [&s.cast.shadows, &s.cast.mids, &s.cast.highlights].map(|z| (z.temp, z.tint));
    let mut sum = 0.0;
    let mut add = |w: f64, x: f64, y: f64| sum += (w * (x - y)).powi(2);
    add(3.0, a.exposure.median, b.exposure.median);
    add(1.0, a.exposure.mean, b.exposure.mean);
    add(2.0, a.contrast, b.contrast);
    add(1.0, a.blacks, b.blacks);
    add(1.0, a.whites, b.whites);
    add(3.0, a.saturation.mean, b.saturation.mean);
    add(1.0, a.saturation.p90, b.saturation.p90);
    add(1.0, a.clipped.crushed, b.clipped.crushed);
    add(1.0, a.clipped.blown, b.clipped.blown);
    for (za, zb) in zones(a).into_iter().zip(zones(b)) {
        add(4.0, za.0, zb.0);
        add(4.0, za.1, zb.1);
    }
    sum.sqrt()
}

/// Applies the sliders to premultiplied RGBA8; alpha is kept.
pub fn apply(rgba: &[u8], s: &Sliders) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for px in out.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            continue;
        }
        let k = 255.0 / a as f32;
        let c = [0, 1, 2].map(|i| (px[i] as f32 * k / 255.0).min(1.0));
        let g = color::sliders(s, c);
        for i in 0..3 {
            px[i] = (g[i] * a as f32).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Skin band, on the pixel before grading: hue 5..50 degrees, HSV saturation 0.15..0.75, value >= 0.25.
fn is_skin(c: [f32; 3]) -> Option<f32> {
    let (h, s, v) = hsv(c);
    ((5.0..50.0).contains(&h) && (0.15..0.75).contains(&s) && v >= 0.25).then_some(h)
}

/// (slider getter order) exposure, contrast, temperature, tint, saturation, highlights, shadows.
const LIMITS: [(f64, f64); 7] =
    [(-2.0, 2.0), (-100.0, 100.0), (-100.0, 100.0), (-100.0, 100.0), (-100.0, 100.0), (-100.0, 100.0), (-100.0, 100.0)];
const START_STEP: [f64; 7] = [0.5, 25.0, 25.0, 25.0, 25.0, 25.0, 25.0];

fn to_sliders(x: &[f64; 7]) -> Sliders {
    Sliders {
        exposure: x[0] as f32,
        contrast: x[1] as f32,
        temperature: x[2] as f32,
        tint: x[3] as f32,
        saturation: x[4] as f32,
        highlights: x[5] as f32,
        shadows: x[6] as f32,
        ..Sliders::default()
    }
}

/// Fits exposure, contrast, temperature, tint, saturation, highlights and shadows so that the graded frame's
/// stats approach `reference`, by a deterministic pattern search on at most ~16k pixels. The objective is
/// `distance` plus a skin penalty (mean hue shift in degrees of pixels in the skin band, `(shift / 10)^2`, so a
/// 10 degree drift costs as much as a large look difference) plus a tiny pull toward neutral sliders.
pub fn match_sliders(frame_rgba: &[u8], w: u32, h: u32, reference: &FrameStats) -> Sliders {
    to_sliders(&fit(frame_rgba, w, h, reference, FIT_PIXELS, |px, x| apply(px, &to_sliders(x))))
}

/// Fit editable wheels, a master curve and keyed hue curves against premultiplied RGBA8.
pub fn match_editable(
    frame_rgba: &[u8], w: u32, h: u32, reference_rgba: &[u8], strength: f32,
) -> (crate::model::Grade, color::Curves) {
    use crate::model::{Grade, Rgb};
    let strength = if strength.is_nan() { 0.0 } else { strength.clamp(0.0, 1.0) };
    let reference = measure(reference_rgba, (reference_rgba.len() / 4) as u32, 1);
    let neutral_reference = reference.saturation.mean < NEUTRAL_REFERENCE_CHROMA;
    let grade = |x: &[f64; 7], s: f32| {
        let exposure = x[0] as f32 * s;
        let t = x[2] as f32 * s / 250.0;
        let k = x[3] as f32 * s / 250.0;
        let gain = 2f32.powf(exposure) - 1.0;
        let (offset, rgb_gain, saturation) = if neutral_reference {
            (Rgb::default(), Rgb::default(), 1.0 - s)
        } else {
            (
                Rgb::new(t - k * 0.5, k, -t - k * 0.5),
                Rgb::new(gain, gain, gain),
                1.0 + x[4] as f32 * s / 100.0,
            )
        };
        let wheels = Grade {
            offset,
            gain: rgb_gain,
            saturation,
            lift: Rgb::default(),
            gamma: Rgb::default(),
        };
        let mut master = Vec::with_capacity(9);
        let contrast = 1.0 + x[1] as f32 * s / 100.0;
        let highlight = x[5] as f32 * s / 300.0;
        let shadow = x[6] as f32 * s / 300.0;
        for i in 0..=8 {
            let v = i as f32 / 8.0;
            // Keep the wheels neutral by folding exposure into the master curve.
            let input = if neutral_reference { (v * (1.0 + gain)).min(1.0) } else { v };
            let y = (input - 0.5) * contrast + 0.5
                + highlight * (4.0 * input * (1.0 - input) * input)
                + shadow * (4.0 * input * (1.0 - input) * (1.0 - input));
            master.push([v, y.clamp(0.0, 1.0)]);
        }
        (wheels, color::Curves { master, ..Default::default() })
    };
    let params = fit(frame_rgba, w, h, &reference, 4096, |rgba, x| {
        let (wheels, curves) = grade(x, 1.0);
        let transform = color::editable_transform(wheels, &curves);
        let mut out = rgba.to_vec();
        for px in out.chunks_exact_mut(4) {
            let a = px[3];
            if a != 0 {
                let rgb = [0, 1, 2].map(|i| (f32::from(px[i]) / f32::from(a)).min(1.0));
                for (i, value) in transform(rgb).into_iter().enumerate() {
                    px[i] = (value * f32::from(a)).round() as u8;
                }
            }
        }
        out
    });
    let (wheels, mut curves) = grade(&params, strength);
    if !neutral_reference {
        let (full_wheels, full_curves) = grade(&params, 1.0);
        hues::fit_curves(
            frame_rgba, reference_rgba, full_wheels, &full_curves, wheels, &mut curves, strength,
        );
    }
    (wheels, curves)
}

fn fit(
    frame_rgba: &[u8],
    w: u32,
    h: u32,
    reference: &FrameStats,
    sample_pixels: usize,
    render: impl Fn(&[u8], &[f64; 7]) -> Vec<u8>,
) -> [f64; 7] {
    let total = (w as usize * h as usize).min(frame_rgba.len() / 4);
    if total == 0 {
        return [0.0; 7];
    }
    let step = ((total as f64 / sample_pixels as f64).sqrt().ceil() as usize).max(1);
    let mut sub = Vec::new();
    for y in (step / 2..h as usize).step_by(step) {
        for x in (step / 2..w as usize).step_by(step) {
            let i = (y * w as usize + x) * 4;
            if i + 4 <= frame_rgba.len() {
                sub.extend_from_slice(&frame_rgba[i..i + 4]);
            }
        }
    }
    let n = sub.len() / 4;
    let unpremul = |px: &[u8]| {
        let k = 255.0 / px[3].max(1) as f32;
        [0, 1, 2].map(|i| (px[i] as f32 * k / 255.0).min(1.0))
    };
    let skin: Vec<(usize, f32)> = sub
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, px)| px[3] > 0)
        .filter_map(|(i, px)| is_skin(unpremul(px)).map(|h| (i, h)))
        .collect();
    let objective = |x: &[f64; 7]| {
        let out = render(&sub, x);
        let mut f = distance(&measure(&out, n as u32, 1), reference);
        if !skin.is_empty() {
            let shift: f32 = skin
                .iter()
                .map(|&(i, h0)| {
                    let (h1, s1, _) = hsv(unpremul(&out[i * 4..i * 4 + 4]));
                    if s1 < 0.02 { 30.0 } else { 180.0 - ((h1 - h0).abs() - 180.0).abs() }
                })
                .sum::<f32>()
                / skin.len() as f32;
            f += (shift as f64 / 10.0).powi(2);
        }
        let pull: f64 = x.iter().zip(LIMITS).map(|(v, l)| (v / l.1).powi(2)).sum();
        f + 0.002 * pull
    };

    let mut x = [0.0; 7];
    let mut best = objective(&x);
    let mut steps = START_STEP;
    for _ in 0..80 {
        let mut improved = false;
        for i in 0..7 {
            for dir in [1.0, -1.0] {
                let mut cand = x;
                cand[i] = (x[i] + dir * steps[i]).clamp(LIMITS[i].0, LIMITS[i].1);
                if cand[i] == x[i] {
                    continue;
                }
                let f = objective(&cand);
                if f < best - 1e-9 {
                    best = f;
                    x = cand;
                    improved = true;
                    break;
                }
            }
        }
        if !improved {
            steps.iter_mut().for_each(|s| *s *= 0.5);
            if steps[1] < 0.4 {
                break;
            }
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: [u8; 3]) -> Vec<u8> {
        (0..w * h).flat_map(|_| [c[0], c[1], c[2], 255]).collect()
    }

    fn chart() -> (Vec<u8>, u32, u32) {
        let (w, h) = (96u32, 64u32);
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let r = 0.15 + 0.7 * x as f32 / 95.0;
                let g = 0.1 + 0.8 * y as f32 / 63.0;
                let b = 0.2 + 0.6 * ((x * 7 + y * 3) % 50) as f32 / 49.0;
                v.extend([r, g, b].map(|c| (c * 255.0).round() as u8));
                v.push(255);
            }
        }
        (v, w, h)
    }

    fn gradient(f: impl Fn(u8) -> [u8; 3]) -> Vec<u8> {
        (0..256u32).flat_map(|i| { let c = f(i as u8); [c[0], c[1], c[2], 255] }).collect()
    }

    #[test]
    fn solid_frames() {
        for (c, median, crushed, blown) in [([0, 0, 0], 0.0, 1.0, 0.0), ([255; 3], 1.0, 0.0, 1.0), ([128; 3], 0.502, 0.0, 0.0)] {
            let s = measure(&solid(8, 8, c), 8, 8);
            assert!((s.exposure.median - median).abs() < 0.002, "{c:?} {s:?}");
            assert!((s.exposure.mean - median).abs() < 0.002);
            assert_eq!((s.clipped.crushed, s.clipped.blown), (crushed, blown));
            assert_eq!(s.saturation, Saturation { mean: 0.0, p90: 0.0 });
            assert_eq!(s.cast.shadows, ZoneCast::default());
            assert_eq!(s.cast.mids, ZoneCast::default());
            assert_eq!(s.cast.highlights, ZoneCast::default());
            assert!(s.hues.is_empty());
        }
    }

    #[test]
    fn tint_reads_as_cast() {
        let cool = measure(&gradient(|v| [v, v, v.saturating_add(30)]), 256, 1);
        let warm = measure(&gradient(|v| [v.saturating_add(30), v, v]), 256, 1);
        for (c, w) in [(&cool.cast.shadows, &warm.cast.shadows), (&cool.cast.mids, &warm.cast.mids), (&cool.cast.highlights, &warm.cast.highlights)] {
            assert!(c.temp < -0.09 && c.temp > -0.12, "{c:?}");
            assert!(w.temp > 0.09 && w.temp < 0.12, "{w:?}");
            assert!(c.tint < 0.0 && w.tint < 0.0);
        }
    }

    #[test]
    fn red_green_bands() {
        let mut f = solid(10, 10, [255, 0, 0]);
        f[200..].chunks_exact_mut(4).for_each(|p| p[..3].copy_from_slice(&[0, 255, 0]));
        let s = measure(&f, 10, 10);
        assert_eq!(s.hues.len(), 2);
        for h in &s.hues {
            assert!(["red", "green"].contains(&h.name.as_str()));
            assert!((h.share - 0.5).abs() < 1e-9 && (h.saturation - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn match_closes_distance() {
        let (f, w, h) = chart();
        let known = Sliders { exposure: 0.3, temperature: 20.0, saturation: 15.0, ..Sliders::default() };
        let r = measure(&apply(&f, &known), w, h);
        let before = distance(&measure(&f, w, h), &r);
        assert!(before > 0.05, "{before}");
        let fit = match_sliders(&f, w, h, &r);
        let after = distance(&measure(&apply(&f, &fit), w, h), &r);
        assert!(after <= before * 0.2, "before {before} after {after} fit {fit:?}");
    }

    #[test]
    fn match_to_self_is_neutral() {
        let (f, w, h) = chart();
        let fit = match_sliders(&f, w, h, &measure(&f, w, h));
        assert_eq!(fit, Sliders::default());
    }

    #[test]
    fn skin_hue_is_protected() {
        let (mut f, w, h) = chart();
        let skin = [217u8, 166, 140, 255];
        let patch: Vec<usize> = (0..h).flat_map(|y| (0..w).map(move |x| (y * w + x) as usize)).filter(|i| i % 96 < 24 && i / 96 < 24).collect();
        for &i in &patch {
            f[i * 4..i * 4 + 4].copy_from_slice(&skin);
        }
        let blue = Sliders { temperature: -60.0, tint: -10.0, exposure: -0.2, ..Sliders::default() };
        let reference = measure(&apply(&f, &blue), w, h);
        let fit = match_sliders(&f, w, h, &reference);
        let out = apply(&f, &fit);
        let hue = |p: &[u8]| hsv([p[0], p[1], p[2]].map(|v| v as f32 / 255.0)).0;
        let i = patch[0] * 4;
        let d = (hue(&out[i..i + 4]) - hue(&f[i..i + 4])).abs();
        assert!(d < 10.0, "skin hue moved {d} degrees, fit {fit:?}");
        assert!(fit.temperature < 0.0, "fit should still cool the frame: {fit:?}");
    }

    #[test]
    fn match_is_deterministic() {
        let (f, w, h) = chart();
        let r = measure(&apply(&f, &Sliders { exposure: -0.4, tint: 12.0, ..Sliders::default() }), w, h);
        assert_eq!(match_sliders(&f, w, h, &r), match_sliders(&f, w, h, &r));
    }
}

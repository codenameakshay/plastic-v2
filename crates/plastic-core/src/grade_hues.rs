use crate::{
    color::{self, Curves},
    model::Grade,
};

const BANDS: usize = 12;
const MAX_PIXELS: usize = 40_000;

#[derive(Clone, Copy, Default)]
struct Band {
    coverage: f32,
    saturation: f32,
    hue: f32,
}

fn sample(rgba: &[u8]) -> Vec<[f32; 3]> {
    let stride = (rgba.len() / 4).div_ceil(MAX_PIXELS).max(1);
    rgba.chunks_exact(4)
        .step_by(stride)
        .filter(|px| px[3] > 0)
        .map(|px| [0, 1, 2].map(|i| (f32::from(px[i]) / f32::from(px[3])).min(1.0)))
        .collect()
}

fn bands(pixels: impl Iterator<Item = [f32; 3]>) -> [Band; BANDS] {
    let mut totals = [[0.0f32; 5]; BANDS];
    let mut total = 0;
    for rgb in pixels {
        total += 1;
        let (degrees, sat, value) = super::hsv(rgb);
        let chroma = sat * value;
        if chroma < 0.04 {
            continue;
        }
        let h = degrees / 360.0;
        let angle = h * std::f32::consts::TAU;
        let b = &mut totals[(h * BANDS as f32).round() as usize % BANDS];
        b[0] += 1.0;
        b[1] += chroma;
        b[2] += sat * chroma;
        b[3] += angle.sin() * chroma;
        b[4] += angle.cos() * chroma;
    }
    totals.map(|[n, weight, sat, y, x]| {
        if weight == 0.0 {
            Band::default()
        } else {
            Band {
                coverage: n / total as f32,
                saturation: sat / weight,
                hue: (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0),
            }
        }
    })
}

fn hue_shift(from: f32, to: f32) -> f32 {
    (to - from + 0.5).rem_euclid(1.0) - 0.5
}

pub(super) fn fit_curves(
    source: &[u8],
    reference: &[u8],
    full_wheels: Grade,
    full_curves: &Curves,
    wheels: Grade,
    curves: &mut Curves,
    strength: f32,
) {
    if strength == 0.0 {
        return;
    }
    let source = sample(source);
    let reference = bands(sample(reference).into_iter());
    let full = color::editable_transform(full_wheels, full_curves);
    let baseline = bands(source.iter().copied().map(full));
    let key = |correction: fn(Band, Band) -> f32| -> Vec<[f32; 2]> {
        let points: Vec<_> = baseline
            .iter()
            .zip(reference)
            .enumerate()
            .map(|(i, (&a, b))| {
                let share = a.coverage.min(b.coverage);
                let offset = if share >= 0.02 {
                    correction(a, b) * (share / 0.08).min(1.0) * strength
                } else {
                    0.0
                };
                [i as f32 / BANDS as f32, offset]
            })
            .collect();
        if points.iter().any(|&[_, y]| y.abs() >= 0.02) {
            points
        } else {
            Vec::new()
        }
    };
    let keyed = Curves {
        hue_vs_sat: key(|a, b| (b.saturation / a.saturation - 1.0).clamp(-0.5, 0.5)),
        // The renderer maps a unit offset to half a turn.
        hue_vs_hue: key(|a, b| 2.0 * hue_shift(a.hue, b.hue).clamp(-1.0 / 24.0, 1.0 / 24.0)),
        ..Curves::default()
    };
    if keyed.hue_vs_sat.is_empty() && keyed.hue_vs_hue.is_empty() {
        return;
    }
    let improves = {
        let tone = color::editable_transform(
            Grade {
                saturation: 1.0,
                ..wheels
            },
            curves,
        );
        let score = |cv| {
            let fitted = bands(
                source
                    .iter()
                    .copied()
                    .map(|rgb| color::curves(cv, tone(rgb), wheels.saturation)),
            );
            fitted
                .iter()
                .zip(reference)
                .zip(&baseline)
                .map(|((&a, b), original)| {
                    let share = original.coverage.min(b.coverage);
                    if share < 0.02 {
                        0.0
                    } else if a.coverage < share * 0.5 {
                        // Do not let a fit look better by removing a shared color.
                        share
                    } else {
                        share
                            * ((a.saturation - b.saturation).powi(2)
                                + (2.0 * hue_shift(a.hue, b.hue)).powi(2))
                    }
                })
                .sum::<f32>()
        };
        score(&keyed) < score(&Curves::default())
    };
    if improves {
        curves.hue_vs_sat = keyed.hue_vs_sat;
        curves.hue_vs_hue = keyed.hue_vs_hue;
    }
}

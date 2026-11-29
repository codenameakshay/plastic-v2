use super::{Analysis, Observation, Pose, PtsIndex, Stabilize, StabilizeMode, StabilizeModel, Time};
use plastic_core::stabilize::StabilizeZoom;
use serde::Serialize;
use std::ops::Range;

const SMOOTH_RADIUS: f64 = 0.5;
const UV_IDENTITY: [[f32; 3]; 2] = [[1., 0., 0.], [0., 1., 0.]];
const IDENTITY: Mat = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

/// Row-major homography on centred pixels (or UVs), normalised so `m[2][2] == 1`.
type Mat = [[f64; 3]; 3];

fn mul(a: Mat, b: Mat) -> Mat {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn normalize(m: Mat) -> Option<Mat> {
    (m[2][2].abs() > 1e-12 && m.iter().flatten().all(|v| v.is_finite())).then(|| m.map(|row| row.map(|v| v / m[2][2])))
}

fn invert(m: Mat) -> Option<Mat> {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let (ca, cb, cc) = (e * i - f * h, f * g - d * i, d * h - e * g);
    let det = a * ca + b * cb + c * cc;
    if det.abs() < 1e-15 { return None; }
    normalize([
        [ca / det, (c * h - b * i) / det, (b * f - c * e) / det],
        [cb / det, (a * i - c * g) / det, (c * d - a * f) / det],
        [cc / det, (b * g - a * h) / det, (a * e - b * d) / det],
    ])
}

fn apply(m: Mat, [x, y]: [f64; 2]) -> Option<[f64; 2]> {
    let d = m[2][0] * x + m[2][1] * y + m[2][2];
    (d > 1e-9).then(|| [(m[0][0] * x + m[0][1] * y + m[0][2]) / d, (m[1][0] * x + m[1][1] * y + m[1][2]) / d])
}

/// The homography taking the four `from` points to the four `to` points.
fn from_points(from: [[f64; 2]; 4], to: [[f64; 2]; 4]) -> Option<Mat> {
    let mut a = [[0.; 9]; 8];
    for (k, ([x, y], [u, v])) in from.into_iter().zip(to).enumerate() {
        a[2 * k] = [x, y, 1., 0., 0., 0., -u * x, -u * y, u];
        a[2 * k + 1] = [0., 0., 0., x, y, 1., -v * x, -v * y, v];
    }
    for col in 0..8 {
        let pivot = (col..8).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 { return None; }
        a.swap(col, pivot);
        let top = a[col];
        for (row, values) in a.iter_mut().enumerate() {
            if row != col {
                let f = values[col] / top[col];
                for (v, t) in values.iter_mut().zip(top).skip(col) { *v -= f * t; }
            }
        }
    }
    let h: [f64; 8] = std::array::from_fn(|i| a[i][8] / a[i][i]);
    normalize([[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.]])
}

/// Output UV to source UV for a correction on centred source pixels, after the zoom.
fn uv_matrix(correction: Mat, zoom: f64, [w, h]: [f64; 2]) -> Mat {
    let to_uv = [[0.5 / w, 0., 0.5], [0., 0.5 / h, 0.5], [0., 0., 1.]];
    let from_uv = [[2. * w / zoom, 0., -w / zoom], [0., 2. * h / zoom, -h / zoom], [0., 0., 1.]];
    normalize(mul(mul(to_uv, correction), from_uv)).unwrap_or(IDENTITY)
}

fn affine_rows(m: Mat) -> [[f32; 3]; 2] {
    [m[0].map(|v| v as f32), m[1].map(|v| v as f32)]
}

/// The rolling-shutter fraction and the frame's motion to the next frame.
type Rolling = Option<(f64, Mat)>;

/// Whether every output edge point at `zoom` samples inside the source frame. With `rolling`, the
/// shader moves source row y toward the next frame's pose by `fraction * y / (2 h)` (back half a
/// readout at the top, forward half at the bottom), which bends the edges, so points along them count.
fn covers(correction: Mat, rolling: Rolling, zoom: f64, half: [f64; 2]) -> bool {
    let inside = |p: [f64; 2]| (0..2).all(|axis| p[axis].abs() <= half[axis] * (1. + 1e-9));
    let Some((fraction, motion)) = rolling else {
        return corners(half).iter().all(|&[x, y]| apply(correction, [x / zoom, y / zoom]).is_some_and(inside));
    };
    let next = mul(motion, correction);
    let [w, h] = half;
    // ponytail: nine points an edge; an edge bent between them by a fast rotation can still clip.
    (0..=8).flat_map(|k| {
        let t = f64::from(k) / 4. - 1.;
        [[t * w, -h], [t * w, h], [-w, t * h], [w, t * h]]
    }).all(|[x, y]| {
        let c = [x / zoom, y / zoom];
        apply(correction, c).zip(apply(next, c)).is_some_and(|(p, q)| {
            let mix = fraction * p[1] / (2. * h);
            inside([p[0] + mix * (q[0] - p[0]), p[1] + mix * (q[1] - p[1])])
        })
    })
}

fn zoom_required(correction: Mat, rolling: Rolling, half: [f64; 2]) -> f64 {
    if covers(correction, rolling, 1., half) { return 1.; }
    if !covers(correction, rolling, 4., half) { return f64::INFINITY; }
    let (mut lo, mut hi) = (1., 4.);
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if covers(correction, rolling, mid, half) { hi = mid } else { lo = mid }
    }
    hi
}

/// Gives up part of the correction, as a blend with identity, rather than sample outside the frame.
fn limit(correction: Mat, rolling: Rolling, zoom: f64, half: [f64; 2]) -> (Mat, bool) {
    if covers(correction, rolling, zoom, half) { return (correction, false); }
    let blend = |keep: f64| -> Mat { std::array::from_fn(|i| std::array::from_fn(|j| IDENTITY[i][j] + (correction[i][j] - IDENTITY[i][j]) * keep)) };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if covers(blend(mid), rolling, zoom, half) { lo = mid } else { hi = mid }
    }
    (blend(lo), true)
}

/// Closest similarity to `m` on the frame corners and centre.
fn pose_of(m: Mat, half: [f64; 2]) -> Pose {
    let points = [[0., 0.]].into_iter().chain(corners(half));
    let pairs: Vec<_> = points.filter_map(|p| apply(m, p).map(|q| (p, q))).collect();
    if pairs.len() < 5 { return Pose { x: m[0][2], y: m[1][2], ..Pose::default() }; }
    let n = pairs.len() as f64;
    let (ux, uy) = (pairs.iter().map(|p| p.1[0]).sum::<f64>() / n, pairs.iter().map(|p| p.1[1]).sum::<f64>() / n);
    let (mut denom, mut ar, mut br) = (0., 0., 0.);
    for ([x, y], [u, v]) in pairs {
        let (du, dv) = (u - ux, v - uy);
        denom += x * x + y * y;
        ar += x * du + y * dv;
        br += x * dv - y * du;
    }
    let (a, b) = (ar / denom, br / denom);
    Pose { x: ux, y: uy, angle: b.atan2(a), log_scale: a.hypot(b).ln() }
}

fn observed(frame: &Observation) -> Mat {
    match frame.homography {
        Some(h) => [[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.]],
        None => Similarity::from_pose(frame.pose).mat(),
    }
}

#[derive(Clone, Copy, Debug)]
struct Similarity {
    a: f64,
    b: f64,
    x: f64,
    y: f64,
}

impl Similarity {
    fn from_pose(p: Pose) -> Self {
        let (s, c) = p.angle.sin_cos();
        let z = p.log_scale.exp();
        Self { a: z * c, b: z * s, x: p.x, y: p.y }
    }

    fn pose(self) -> Pose {
        Pose { x: self.x, y: self.y, angle: self.b.atan2(self.a), log_scale: self.a.hypot(self.b).ln() }
    }

    fn apply(self, x: f64, y: f64) -> [f64; 2] {
        [self.a * x - self.b * y + self.x, self.b * x + self.a * y + self.y]
    }

    fn inverse(self) -> Self {
        let d = self.a * self.a + self.b * self.b;
        let (a, b) = (self.a / d, -self.b / d);
        Self { a, b, x: -a * self.x + b * self.y, y: -b * self.x - a * self.y }
    }

    fn compose(self, inner: Self) -> Self {
        let [x, y] = self.apply(inner.x, inner.y);
        Self { a: self.a * inner.a - self.b * inner.b, b: self.b * inner.a + self.a * inner.b, x, y }
    }

    fn limit(self, zoom: f64, half: [f64; 2]) -> (Self, bool) {
        let mut keep = 1f64;
        for corner in corners(half) {
            let base = corner.map(|n| n / zoom);
            let projected = self.apply(base[0], base[1]);
            for axis in 0..2 {
                let delta = projected[axis] - base[axis];
                if projected[axis] > half[axis] {
                    keep = keep.min((half[axis] - base[axis]) / delta);
                } else if projected[axis] < -half[axis] {
                    keep = keep.min((-half[axis] - base[axis]) / delta);
                }
            }
        }
        if keep == 1. { return (self, false); }
        // The coefficients describe a convex blend of source coordinates with identity.
        // At the limit, this gives up some correction rather than sampling outside the frame.
        let keep = keep.clamp(0., 1.);
        let next = Self { a: 1. + (self.a - 1.) * keep, b: self.b * keep, x: self.x * keep, y: self.y * keep };
        (if next.a.hypot(next.b) > 1e-5 { next } else { Self::from_pose(Pose::default()) }, true)
    }

    fn zoom_required(self, half: [f64; 2]) -> f64 {
        let mut need = 1f64;
        for [x, y] in corners(half) {
            let linear = [self.a * x - self.b * y, self.b * x + self.a * y];
            for (axis, translation) in [self.x, self.y].into_iter().enumerate() {
                let room = half[axis] - translation.abs();
                if room <= 0. { return f64::INFINITY; }
                // Centered corners occur in opposite pairs, so the most restrictive
                // edge is the one on the same side as the translation.
                need = need.max(linear[axis].abs() / room);
            }
        }
        need
    }

    fn mat(self) -> Mat {
        [[self.a, -self.b, self.x], [self.b, self.a, self.y], [0., 0., 1.]]
    }

    fn uv(self, zoom: f64, [w, h]: [f64; 2]) -> [[f32; 3]; 2] {
        let a = self.a / zoom;
        let b = self.b / zoom;
        let xy = b * h / w;
        let yx = b * w / h;
        [
            [a as f32, -xy as f32, (0.5 + self.x / (2. * w) - 0.5 * (a - xy)) as f32],
            [yx as f32, a as f32, (0.5 + self.y / (2. * h) - 0.5 * (a + yx)) as f32],
        ]
    }
}

fn corners([w, h]: [f64; 2]) -> [[f64; 2]; 4] {
    [[-w, -h], [-w, h], [w, -h], [w, h]]
}

impl Pose {
    fn mix(self, other: Self, t: f64) -> Self {
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
            angle: self.angle + (other.angle - self.angle) * t,
            log_scale: self.log_scale + (other.log_scale - self.log_scale) * t,
        }
    }

    fn values(&self) -> [f64; 4] { [self.x, self.y, self.angle, self.log_scale] }

    fn from_values([x, y, angle, log_scale]: [f64; 4]) -> Self { Self { x, y, angle, log_scale } }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Jitter {
    pub px_rms: f64,
    pub x_px_rms: f64,
    pub y_px_rms: f64,
    pub degrees_rms: f64,
    pub scale_percent_rms: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BandWarp {
    pub frame_pairs: usize,
    pub before_px_rms: Option<f64>,
    pub after_px_rms: Option<f64>,
    pub method: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionWindow {
    pub from: f64,
    pub to: Option<f64>,
    pub tracked_frames: usize,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    pub mean_px: f64,
    pub max_px: f64,
    pub mean_degrees: f64,
    pub max_degrees: f64,
    pub mean_scale_change: f64,
    pub max_scale_change: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedFrame {
    pub frame: usize,
    pub at: f64,
}

/// Which motion model each frame's own fit used; perspective analyses only.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameModels {
    pub perspective_frames: usize,
    pub similarity_frames: Vec<FailedFrame>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub frames: usize,
    pub tracked_frames: usize,
    pub tracking_failed_frames: Vec<FailedFrame>,
    pub zoom: f64,
    pub required_zoom: Option<f64>,
    pub coverage_limited_frames: usize,
    pub correction: Correction,
    pub before: Jitter,
    pub after: Jitter,
    pub motion_window: MotionWindow,
    pub band_warp: BandWarp,
    pub jitter_method: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<FrameModels>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rolling_shutter: Option<f64>,
}

/// What the compositor needs to sample one stabilized frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Output UV to source UV, first two rows.
    pub uv: [[f32; 3]; 2],
    /// g and h of the third row; zero for a similarity.
    pub perspective: [f32; 2],
    /// Sensor readout fraction and the full UV matrix of the next frame's camera pose under this
    /// frame's correction; rows are mixed by `rolling * (source_v - 0.5)`.
    pub rolling: Option<(f32, [[f32; 3]; 3])>,
}

pub struct Prepared {
    index: PtsIndex,
    matrices: Vec<[[f32; 3]; 2]>,
    perspective: Vec<[f32; 2]>,
    rolling: Option<(f32, Vec<[[f32; 3]; 3]>)>,
    report: Report,
}

impl Prepared {
    pub fn report(&self) -> &Report { &self.report }

    pub fn uv_at(&self, at: Time) -> [[f32; 3]; 2] {
        self.matrices.get(self.index.nearest(at)).copied().unwrap_or(UV_IDENTITY)
    }

    /// The full output-UV to source-UV homography at `at`.
    pub fn homography_at(&self, at: Time) -> [[f32; 3]; 3] {
        let Sample { uv: [x, y], perspective: [g, h], .. } = self.sample_at(at);
        [x, y, [g, h, 1.]]
    }

    pub fn sample_at(&self, at: Time) -> Sample {
        let i = self.index.nearest(at);
        Sample {
            uv: self.matrices.get(i).copied().unwrap_or(UV_IDENTITY),
            perspective: self.perspective.get(i).copied().unwrap_or_default(),
            rolling: self.rolling.as_ref().and_then(|(amount, next)| next.get(i).map(|m| (*amount, *m))),
        }
    }
}

fn to_f32(m: Mat) -> [[f32; 3]; 3] {
    m.map(|row| row.map(|v| v as f32))
}

/// The observed motion `D_i` from frame i to i + 1 (the last frame reuses the motion before it).
fn motions(observed: &[Mat]) -> Vec<Mat> {
    (0..observed.len()).map(|i| {
        let j = i.min(observed.len().saturating_sub(2));
        observed.get(j + 1).and_then(|next| invert(observed[j]).map(|inv| mul(*next, inv))).unwrap_or(IDENTITY)
    }).collect()
}

/// Next frame's camera pose under this frame's applied correction: `D_i ∘ A_i`.
fn rolling_next(motions: &[Mat], applied: &[Mat], zoom: f64, half: [f64; 2]) -> Vec<[[f32; 3]; 3]> {
    motions.iter().zip(applied).map(|(&motion, &applied)| to_f32(uv_matrix(mul(motion, applied), zoom, half))).collect()
}

pub(super) fn prepare(analysis: &Analysis, settings: Stabilize, seconds: Range<f64>) -> anyhow::Result<Prepared> {
    if settings.model == StabilizeModel::Perspective {
        return prepare_perspective(analysis, settings, seconds);
    }
    let half = [f64::from(analysis.width) * 0.5, f64::from(analysis.height) * 0.5];
    let times: Vec<_> = (0..analysis.frames.len()).map(|i| analysis.index.time(i).secs()).collect();
    let found = analysis.frames.iter().filter(|f| f.tracked).count();
    let first = times.partition_point(|&t| t < seconds.start);
    let end = times.partition_point(|&t| t < seconds.end);
    let frames = first..end;
    let motion_frames = analysis.frames[frames.clone()].iter().filter(|f| f.tracked).count();
    anyhow::ensure!(motion_frames > 0, "no tracked frames in the stabilization report range");
    let raw = interpolate(&analysis.frames, &times);
    let smooth = lowpass_poses(&raw, &times);
    let lock = (settings.mode == StabilizeMode::Lock).then(|| median_pose(&raw));
    let corrections: Vec<_> = raw.iter().zip(&smooth).map(|(&observed, &slow)| {
        let target = observed.mix(lock.unwrap_or(slow), f64::from(settings.strength));
        Similarity::from_pose(observed).compose(Similarity::from_pose(target).inverse())
    }).collect();
    let motion = settings.rolling_shutter.map(|_| motions(&raw.iter().map(|&p| Similarity::from_pose(p).mat()).collect::<Vec<_>>()));
    let rolling_at = |i: usize| settings.rolling_shutter.zip(motion.as_ref().map(|m| m[i]));
    let required = corrections.iter().enumerate().map(|(i, s)| match rolling_at(i) {
        None => s.zoom_required(half),
        rolling => zoom_required(s.mat(), rolling, half),
    }).fold(1., f64::max);
    let required = if required <= 1. + 1e-10 { 1. } else { required * 1.000_001 };
    let zoom = match settings.zoom {
        StabilizeZoom::Auto => required.min(f64::from(settings.max_zoom)),
        StabilizeZoom::Manual => f64::from(settings.max_zoom),
    };
    let mut matrices = Vec::with_capacity(raw.len());
    let mut applied_all = Vec::with_capacity(raw.len());
    let mut after = Vec::with_capacity(raw.len());
    let mut coverage_limited_frames = 0;
    let mut correction = Correction::default();
    let identity = settings.strength == 0. && zoom == 1.;
    for (&observed, correction_frame) in raw.iter().zip(corrections) {
        // ponytail: the analytic limit checks corners without the row mix; a zoom capped below
        // what rolling shutter needs can still show the edge on the top and bottom rows.
        let (applied, limited) = correction_frame.limit(zoom, half);
        applied_all.push(if identity { IDENTITY } else { applied.mat() });
        coverage_limited_frames += usize::from(limited);
        let forward = applied.inverse();
        let applied_pose = forward.pose();
        let px = applied_pose.x.hypot(applied_pose.y);
        let degrees = applied_pose.angle.to_degrees().abs();
        let scale = applied_pose.log_scale.exp_m1().abs();
        correction.mean_px += px / raw.len() as f64;
        correction.max_px = correction.max_px.max(px);
        correction.mean_degrees += degrees / raw.len() as f64;
        correction.max_degrees = correction.max_degrees.max(degrees);
        correction.mean_scale_change += scale / raw.len() as f64;
        correction.max_scale_change = correction.max_scale_change.max(scale);
        let mut stabilized = forward.compose(Similarity::from_pose(observed)).pose();
        stabilized.angle = unwrap(stabilized.angle, after.last().map_or(observed.angle, |p: &Pose| p.angle));
        after.push(stabilized);
        // Manual zoom still zooms with no correction, so the picture matches the reported zoom.
        matrices.push(if identity { UV_IDENTITY } else { applied.uv(zoom, half) });
    }
    let rolling = settings.rolling_shutter.zip(motion).map(|(amount, motion)| (amount as f32, rolling_next(&motion, &applied_all, zoom, half)));
    let mask = &analysis.frames;
    let slow_after = lowpass_poses(&after, &times);
    let report = Report {
        frames: raw.len(),
        tracked_frames: found,
        tracking_failed_frames: mask.iter().enumerate().filter(|(_, f)| !f.tracked)
            .map(|(frame, _)| FailedFrame { frame, at: times[frame] }).collect(),
        zoom,
        required_zoom: required.is_finite().then_some(required),
        coverage_limited_frames,
        correction,
        before: jitter(&raw, &smooth, mask, frames.clone()),
        after: jitter(&after, &slow_after, mask, frames.clone()),
        motion_window: MotionWindow {
            from: seconds.start,
            to: seconds.end.is_finite().then_some(seconds.end),
            tracked_frames: motion_frames,
        },
        band_warp: band_warp(&mask[frames.start.saturating_add(1).min(frames.end)..frames.end]),
        jitter_method: JITTER_METHOD,
        models: None,
        rolling_shutter: settings.rolling_shutter,
    };
    Ok(Prepared { index: analysis.index.clone(), matrices, perspective: Vec::new(), rolling, report })
}

const JITTER_METHOD: &str = "Fitted camera path, in source frame coordinates. RMS deviation from a centered one-second mean, excluding failed frames. After is a prediction from the correction, not a pixel remeasurement.";

/// Smooths the four projected frame corners and corrects each frame by the homography that
/// moves its observed corners onto the smoothed ones.
fn prepare_perspective(analysis: &Analysis, settings: Stabilize, seconds: Range<f64>) -> anyhow::Result<Prepared> {
    let half = [f64::from(analysis.width) * 0.5, f64::from(analysis.height) * 0.5];
    let reference = corners(half);
    let times: Vec<_> = (0..analysis.frames.len()).map(|i| analysis.index.time(i).secs()).collect();
    let first = times.partition_point(|&t| t < seconds.start);
    let end = times.partition_point(|&t| t < seconds.end);
    let frames = first..end;
    let quad = |f: &Observation| -> Option<[f64; 8]> {
        let h = observed(f);
        let mut out = [0.; 8];
        for (k, &p) in reference.iter().enumerate() {
            let [x, y] = apply(h, p)?;
            (out[2 * k], out[2 * k + 1]) = (x, y);
        }
        Some(out)
    };
    let quads: Vec<_> = analysis.frames.iter().map(|f| quad(f).filter(|_| f.tracked)).collect();
    let usable = |i: usize| quads[i].is_some();
    let found = (0..quads.len()).filter(|&i| usable(i)).count();
    let motion_frames = frames.clone().filter(|&i| usable(i)).count();
    anyhow::ensure!(motion_frames > 0, "no tracked frames in the stabilization report range");
    let raw = interpolate_values(&quads, &times);
    let smooth = lowpass(&raw, &times);
    let lock = (settings.mode == StabilizeMode::Lock).then(|| median(&raw));
    let points = |q: &[f64; 8]| -> [[f64; 2]; 4] { std::array::from_fn(|k| [q[2 * k], q[2 * k + 1]]) };
    let strength = f64::from(settings.strength);
    let mut homographies = Vec::with_capacity(raw.len());
    let mut corrections = Vec::with_capacity(raw.len());
    for (q, slow) in raw.iter().zip(&smooth) {
        let goal = lock.as_ref().unwrap_or(slow);
        let target: [f64; 8] = std::array::from_fn(|k| q[k] + (goal[k] - q[k]) * strength);
        let h = from_points(reference, points(q)).unwrap_or(IDENTITY);
        let t = from_points(reference, points(&target)).and_then(invert).unwrap_or(IDENTITY);
        homographies.push(h);
        corrections.push(normalize(mul(h, t)).unwrap_or(IDENTITY));
    }
    let motion = settings.rolling_shutter.map(|_| motions(&homographies));
    let rolling_at = |i: usize| settings.rolling_shutter.zip(motion.as_ref().map(|m| m[i]));
    let required = corrections.iter().enumerate().map(|(i, &c)| zoom_required(c, rolling_at(i), half)).fold(1., f64::max);
    let required = if required <= 1. + 1e-10 { 1. } else { required * 1.000_001 };
    let zoom = match settings.zoom {
        StabilizeZoom::Auto => required.min(f64::from(settings.max_zoom)),
        StabilizeZoom::Manual => f64::from(settings.max_zoom),
    };
    let identity = settings.strength == 0. && zoom == 1.;
    let mut applied_all = Vec::with_capacity(raw.len());
    let mut matrices = Vec::with_capacity(raw.len());
    let mut perspective = Vec::with_capacity(raw.len());
    let mut after = Vec::with_capacity(raw.len());
    let mut coverage_limited_frames = 0;
    let mut correction = Correction::default();
    for (i, (&h, &c)) in homographies.iter().zip(&corrections).enumerate() {
        let (applied, limited) = if identity { (IDENTITY, false) } else { limit(c, rolling_at(i), zoom, half) };
        coverage_limited_frames += usize::from(limited);
        let inverse = invert(applied).unwrap_or(IDENTITY);
        let shown = pose_of(inverse, half);
        let px = shown.x.hypot(shown.y);
        let degrees = shown.angle.to_degrees().abs();
        let scale = shown.log_scale.exp_m1().abs();
        let n = raw.len() as f64;
        correction.mean_px += px / n;
        correction.max_px = correction.max_px.max(px);
        correction.mean_degrees += degrees / n;
        correction.max_degrees = correction.max_degrees.max(degrees);
        correction.mean_scale_change += scale / n;
        correction.max_scale_change = correction.max_scale_change.max(scale);
        let mut stabilized = pose_of(mul(inverse, h), half);
        stabilized.angle = unwrap(stabilized.angle, after.last().map_or(stabilized.angle, |p: &Pose| p.angle));
        after.push(stabilized);
        let uv = if identity { IDENTITY } else { uv_matrix(applied, zoom, half) };
        matrices.push(affine_rows(uv));
        perspective.push([uv[2][0] as f32, uv[2][1] as f32]);
        applied_all.push(applied);
    }
    let rolling = settings.rolling_shutter.zip(motion).map(|(amount, motion)| (amount as f32, rolling_next(&motion, &applied_all, zoom, half)));
    let before: Vec<_> = homographies.iter().map(|&h| pose_of(h, half)).collect();
    let mask = &analysis.frames;
    let failed: Vec<_> = (0..quads.len()).filter(|&i| !usable(i)).map(|frame| FailedFrame { frame, at: times[frame] }).collect();
    let tracked_mask: Vec<_> = mask.iter().zip(&quads).map(|(f, q)| Observation { tracked: q.is_some(), ..*f }).collect();
    let report = Report {
        frames: raw.len(),
        tracked_frames: found,
        tracking_failed_frames: failed,
        zoom,
        required_zoom: required.is_finite().then_some(required),
        coverage_limited_frames,
        correction,
        before: jitter(&before, &lowpass_poses(&before, &times), &tracked_mask, frames.clone()),
        after: jitter(&after, &lowpass_poses(&after, &times), &tracked_mask, frames.clone()),
        motion_window: MotionWindow {
            from: seconds.start,
            to: seconds.end.is_finite().then_some(seconds.end),
            tracked_frames: motion_frames,
        },
        band_warp: band_warp(&[]),
        jitter_method: JITTER_METHOD,
        models: Some(FrameModels {
            perspective_frames: (0..quads.len()).filter(|&i| usable(i) && !mask[i].fallback).count(),
            similarity_frames: (0..quads.len()).filter(|&i| usable(i) && mask[i].fallback)
                .map(|frame| FailedFrame { frame, at: times[frame] }).collect(),
        }),
        rolling_shutter: settings.rolling_shutter,
    };
    Ok(Prepared { index: analysis.index.clone(), matrices, perspective, rolling, report })
}

/// Linear in time between usable samples; the ends hold the nearest one.
fn interpolate_values<const N: usize>(samples: &[Option<[f64; N]>], time: &[f64]) -> Vec<[f64; N]> {
    let known: Vec<_> = samples.iter().enumerate().filter_map(|(i, s)| s.map(|v| (i, v))).collect();
    let mut right = 0;
    (0..samples.len()).map(|i| {
        while right + 1 < known.len() && known[right].0 < i { right += 1; }
        let (b, to) = known[right];
        if b <= i || right == 0 { return to; }
        let (a, from) = known[right - 1];
        let ratio = if time[b] > time[a] { (time[i] - time[a]) / (time[b] - time[a]) } else { 0. };
        std::array::from_fn(|k| from[k] + (to[k] - from[k]) * ratio)
    }).collect()
}

fn unwrap(angle: f64, near: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    near + (angle - near + PI).rem_euclid(TAU) - PI
}

fn interpolate(frames: &[Observation], time: &[f64]) -> Vec<Pose> {
    let mut prev_angle = 0.;
    let tracked: Vec<_> = frames.iter().enumerate().filter(|(_, f)| f.tracked).map(|(i, f)| {
        let mut pose = f.pose;
        pose.angle = unwrap(pose.angle, prev_angle);
        prev_angle = pose.angle;
        (i, pose)
    }).collect();
    let mut right = 0;
    (0..frames.len()).map(|i| {
        while right + 1 < tracked.len() && tracked[right].0 < i { right += 1; }
        let (b, to) = tracked[right];
        if b <= i || right == 0 { return to; }
        let (a, from) = tracked[right - 1];
        let ratio = if time[b] > time[a] { (time[i] - time[a]) / (time[b] - time[a]) } else { 0. };
        from.mix(to, ratio)
    }).collect()
}

fn median<const N: usize>(path: &[[f64; N]]) -> [f64; N] {
    std::array::from_fn(|axis| {
        let mut values: Vec<_> = path.iter().map(|p| p[axis]).collect();
        let middle = values.len() / 2;
        *values.select_nth_unstable_by(middle, f64::total_cmp).1
    })
}

fn median_pose(path: &[Pose]) -> Pose {
    Pose::from_values(median(&path.iter().map(Pose::values).collect::<Vec<_>>()))
}

fn lowpass<const N: usize>(path: &[[f64; N]], times: &[f64]) -> Vec<[f64; N]> {
    let mut sum = [0.; N];
    let (mut start, mut end) = (0, 0);
    times.iter().map(|&t| {
        while end < path.len() && times[end] <= t + SMOOTH_RADIUS {
            for (sum, v) in sum.iter_mut().zip(path[end]) { *sum += v; }
            end += 1;
        }
        while times[start] < t - SMOOTH_RADIUS {
            for (sum, v) in sum.iter_mut().zip(path[start]) { *sum -= v; }
            start += 1;
        }
        sum.map(|s| s / (end - start) as f64)
    }).collect()
}

fn lowpass_poses(path: &[Pose], times: &[f64]) -> Vec<Pose> {
    lowpass(&path.iter().map(Pose::values).collect::<Vec<_>>(), times).into_iter().map(Pose::from_values).collect()
}

fn jitter(path: &[Pose], slow: &[Pose], observed: &[Observation], frames: Range<usize>) -> Jitter {
    let (mut x, mut y, mut rotation, mut scale, mut n) = (0., 0., 0., 0., 0.);
    for i in frames {
        let (a, b, sample) = (path[i], slow[i], observed[i]);
        if !sample.tracked { continue; }
        x += (a.x - b.x).powi(2);
        y += (a.y - b.y).powi(2);
        rotation += (a.angle - b.angle).to_degrees().powi(2);
        scale += (100. * (a.log_scale - b.log_scale).exp_m1()).powi(2);
        n += 1.;
    }
    Jitter {
        px_rms: ((x + y) / n).sqrt(),
        x_px_rms: (x / n).sqrt(),
        y_px_rms: (y / n).sqrt(),
        degrees_rms: (rotation / n).sqrt(),
        scale_percent_rms: (scale / n).sqrt(),
    }
}

fn band_warp(frames: &[Observation]) -> BandWarp {
    let mut frame_pairs = 0;
    let mut sum = 0.;
    for [x, y] in frames.iter().filter(|f| f.tracked).filter_map(|f| f.band_delta) {
        frame_pairs += 1;
        sum += x * x + y * y;
    }
    let rms = (frame_pairs > 0).then(|| (sum / f64::from(frame_pairs)).sqrt());
    BandWarp {
        frame_pairs: frame_pairs as usize,
        before_px_rms: rms,
        after_px_rms: rms,
        method: "Frame-to-frame difference between top and bottom thirds after removing whole-frame similarity, in source pixels. Both sides share the same value because a global correction cannot remove non-uniform warp. Not specific to rolling shutter.",
    }
}

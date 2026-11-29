use crate::model::Grade;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Grid size of baked grading LUTs, the same as the reference editor's.
pub const LUT_SIZE: usize = 33;

const PRESET_SIZE: usize = 32;

/// the reference editor's colorGrading sliders. Missing = neutral (0, gamma 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct Sliders {
    pub exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub temperature: f32,
    pub tint: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub gamma: f32,
}

impl Sliders {
    /// `self` moved toward `to` by `t` (0 = self, 1 = to), field by field.
    pub fn lerp_to(&self, to: &Sliders, t: f32) -> Sliders {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Sliders {
            exposure: m(self.exposure, to.exposure),
            brightness: m(self.brightness, to.brightness),
            contrast: m(self.contrast, to.contrast),
            highlights: m(self.highlights, to.highlights),
            shadows: m(self.shadows, to.shadows),
            temperature: m(self.temperature, to.temperature),
            tint: m(self.tint, to.tint),
            saturation: m(self.saturation, to.saturation),
            vibrance: m(self.vibrance, to.vibrance),
            gamma: m(self.gamma, to.gamma),
        }
    }
}

impl Default for Sliders {
    fn default() -> Sliders {
        Sliders {
            exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            temperature: 0.0,
            tint: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            gamma: 1.0,
        }
    }
}

/// Curve control points, `[x, y]`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[serde(deny_unknown_fields)]
pub struct Curves {
    pub master: Vec<[f32; 2]>,
    pub red: Vec<[f32; 2]>,
    pub green: Vec<[f32; 2]>,
    pub blue: Vec<[f32; 2]>,
    pub hue_vs_sat: Vec<[f32; 2]>,
    pub hue_vs_hue: Vec<[f32; 2]>,
    pub hue_vs_lum: Vec<[f32; 2]>,
    pub lum_vs_sat: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LutStage {
    Input,
    Look,
}

/// A LUT: a named preset or a parsed .cube, blended by intensity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lut {
    pub source: LutSource,
    pub intensity: f32,
    pub stage: LutStage,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LutSource {
    Preset { name: String },
    Cube {
        size: usize,
        data: Vec<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<std::path::PathBuf>,
    },
}

/// One colorGrade: the wheels and saturation (model::Grade), plus curves and a LUT.
pub struct GradeChain<'a> {
    pub wheels: Option<&'a Grade>,
    pub curves: Option<&'a Curves>,
    pub lut: Option<&'a Lut>,
}

pub enum Step<'a> {
    Sliders(&'a Sliders),
    Chain(GradeChain<'a>),
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// Applies the colorGrading sliders, steps 1-9 of the reference editor's per-pixel math.
pub fn sliders(s: &Sliders, c: [f32; 3]) -> [f32; 3] {
    sliders_raw(s, c).map(clamp01)
}

/// Steps 1-8 without the final clamp, so a bake clamps only once at the end.
fn sliders_raw(s: &Sliders, c: [f32; 3]) -> [f32; 3] {
    let exposure = 2f32.powf(s.exposure);
    let inv_gamma = 1.0 / s.gamma;
    let mut c = c.map(|v| v * exposure);
    c = c.map(|v| v.max(0.0).powf(inv_gamma));
    let brightness = s.brightness / 100.0;
    c = c.map(|v| v + brightness);
    let contrast = s.contrast / 100.0 + 1.0;
    c = c.map(|v| (v - 0.5) * contrast + 0.5);
    c = saturate_vibrance(c, s.saturation / 100.0, s.vibrance / 100.0);
    c = highlights_shadows(c, s.highlights / 100.0, s.shadows / 100.0);
    let t = s.temperature / 100.0;
    c[0] += 0.1 * t;
    c[2] -= 0.1 * t;
    let k = s.tint / 100.0;
    c[1] += 0.1 * k;
    c[0] -= 0.05 * k;
    c[2] -= 0.05 * k;
    c
}

fn saturate_vibrance(c: [f32; 3], sat: f32, vib: f32) -> [f32; 3] {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    let d = mx - mn;
    let s = if mx > 0.0 { d / mx } else { 0.0 };
    let s1 = clamp01(s * (sat + 1.0));
    let s2 = clamp01(s1 * (1.0 + vib * (1.0 - s)));
    if d > 0.0 && mx > 0.0 {
        let gray = mx * (1.0 - s2);
        c.map(|v| gray + (v - gray) * (s2 / s))
    } else {
        c
    }
}

fn highlights_shadows(c: [f32; 3], h: f32, sh: f32) -> [f32; 3] {
    let l = clamp01(0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]);
    let hw = smoothstep(0.3, 1.0, l);
    let sw = 1.0 - smoothstep(0.0, 0.6, l);
    let hs = if h > 0.0 { h * 0.7 * (1.0 - l) } else { h * 0.4 * l };
    let ss = if sh > 0.0 { sh * 0.35 * (1.0 - l) * smoothstep(0.0, 0.25, l) } else { sh * 0.8 * l };
    c.map(|v| v + hw * hs + sw * ss)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Point cleanup: drop non-finite points, clamp x to 0..1, sort by x, and keep the later point when x repeats.
fn cleanup(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut pts: Vec<[f32; 2]> = points
        .iter()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .map(|p| [p[0].clamp(0.0, 1.0), p[1]])
        .collect();
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<[f32; 2]> = Vec::with_capacity(pts.len());
    for p in pts {
        match out.last_mut() {
            Some(last) if last[0] == p[0] => *last = p,
            _ => out.push(p),
        }
    }
    out
}

/// Monotone cubic Hermite (Fritsch-Carlson) over sorted points with distinct x. Holds the end values outside the range.
fn spline_eval(p: &[[f32; 2]], x: f32) -> f32 {
    let (Some(first), Some(last)) = (p.first(), p.last()) else {
        return 0.0;
    };
    let n = p.len();
    if n == 1 || x <= first[0] {
        return first[1];
    }
    if x >= last[0] {
        return last[1];
    }
    let d: Vec<f32> = p
        .windows(2)
        .map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]).max(1e-6))
        .collect();
    let mut m = vec![0.0f32; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for k in 1..n - 1 {
        m[k] = if d[k - 1] * d[k] <= 0.0 { 0.0 } else { (d[k - 1] + d[k]) / 2.0 };
    }
    for (k, &dk) in d.iter().enumerate() {
        if dk == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
        } else {
            let a = m[k] / dk;
            let b = m[k + 1] / dk;
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                m[k] *= t;
                m[k + 1] *= t;
            }
        }
    }
    let k = (0..n - 1).find(|&k| x <= p[k + 1][0]).unwrap_or(n - 2);
    let h = p[k + 1][0] - p[k][0];
    let t = (x - p[k][0]) / h;
    let (t2, t3) = (t * t, t * t * t);
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    h00 * p[k][1] + h10 * h * m[k] + h01 * p[k + 1][1] + h11 * h * m[k + 1]
}

/// A tone curve. An empty curve is the identity.
pub fn tone_curve(points: &[[f32; 2]], x: f32) -> f32 {
    let mut pts = cleanup(points);
    if pts.is_empty() {
        return x;
    }
    if pts.first().is_some_and(|p| p[0] > 0.0) {
        pts.insert(0, [0.0, 0.0]);
    }
    if pts.last().is_some_and(|p| p[0] < 1.0) {
        pts.push([1.0, 1.0]);
    }
    clamp01(spline_eval(&pts, clamp01(x)))
}

/// A curve keyed by hue (wrap) or by luma (no wrap). Empty or all-zero gives 0.
pub fn keyed_curve(points: &[[f32; 2]], x: f32, wrap: bool) -> f32 {
    let mut pts = cleanup(points);
    for p in &mut pts {
        p[1] = p[1].clamp(-1.0, 1.0);
    }
    if pts.iter().all(|p| p[1] == 0.0) {
        return 0.0;
    }
    if !wrap {
        return spline_eval(&pts, x);
    }
    if pts.last().is_some_and(|p| p[0] == 1.0) {
        let moved = pts.pop().map_or(0.0, |p| p[1]);
        if pts.first().is_none_or(|p| p[0] != 0.0) {
            pts.insert(0, [0.0, moved]);
        }
    }
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else {
        return 0.0;
    };
    let mut ext = Vec::with_capacity(pts.len() + 2);
    ext.push([last[0] - 1.0, last[1]]);
    ext.extend_from_slice(&pts);
    ext.push([first[0] + 1.0, first[1]]);
    spline_eval(&ext, x - x.floor())
}

/// Tone curves (master, then channel), hue curves via HSV, then saturation from lumVsSat.
pub fn curves(cv: &Curves, c: [f32; 3], saturation: f32) -> [f32; 3] {
    let channel_curves = [&cv.red, &cv.green, &cv.blue];
    let mut out: [f32; 3] = std::array::from_fn(|i| tone_curve(channel_curves[i], tone_curve(&cv.master, c[i])));
    let hue_set = !(cv.hue_vs_sat.is_empty() && cv.hue_vs_hue.is_empty() && cv.hue_vs_lum.is_empty());
    if hue_set {
        out = hue_curves(cv, out);
    }
    let l = 0.2126 * out[0] + 0.7152 * out[1] + 0.0722 * out[2];
    let u = saturation * (1.0 + keyed_curve(&cv.lum_vs_sat, l, false));
    if u != 1.0 {
        out = out.map(|v| clamp01(l + (v - l) * u));
    }
    out
}

fn hue_curves(cv: &Curves, c: [f32; 3]) -> [f32; 3] {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    let s = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
    if s <= 0.0 {
        return c;
    }
    let h = rgb_hue(c, mx, mn);
    let h_out = (h + keyed_curve(&cv.hue_vs_hue, h, true) * 0.5).rem_euclid(1.0);
    let s_out = clamp01(s * (1.0 + keyed_curve(&cv.hue_vs_sat, h, true)));
    let mut out = hsv_to_rgb(h_out, s_out, mx);
    if !cv.hue_vs_lum.is_empty() {
        let y = keyed_curve(&cv.hue_vs_lum, h, true) * 0.25 * s;
        out = out.map(|v| clamp01(v + y));
    }
    out
}

fn rgb_hue(c: [f32; 3], mx: f32, mn: f32) -> f32 {
    let [r, g, b] = c;
    let d = mx - mn;
    let h = if mx == r {
        let wrap = if g < b { 6.0 } else { 0.0 };
        (g - b) / d + wrap
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h / 6.0
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = h * 6.0;
    let f = h6 - h6.floor();
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match (h6.floor() as i64).rem_euclid(6) {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

fn luma601(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn mean3(c: [f32; 3]) -> f32 {
    (c[0] + c[1] + c[2]) / 3.0
}

type PresetFn = fn([f32; 3]) -> [f32; 3];

fn preset_fn(name: &str) -> Option<PresetFn> {
    Some(match name {
        "black-and-white" | "bw" => black_and_white,
        "cinematic" => cinematic,
        "cool" => cool,
        "warm" => warm,
        "faded-film" => faded_film,
        "high-contrast" | "contrast" => high_contrast,
        "technicolor" => technicolor,
        "vintage" => vintage,
        "newsreel" => newsreel,
        _ => return None,
    })
}

pub fn is_known_preset(name: &str) -> bool {
    preset_fn(name).is_some()
}

fn preset_at(f: PresetFn, c: [f32; 3]) -> [f32; 3] {
    f(c).map(clamp01)
}

fn grid(i: usize, n: usize) -> f32 {
    i as f32 / (n - 1) as f32
}

fn black_and_white(c: [f32; 3]) -> [f32; 3] {
    let y = luma601(c);
    [y, y, y]
}

fn cinematic(c: [f32; 3]) -> [f32; 3] {
    let mut x = c.map(|v| (v - 0.5) * 1.2 + 0.5);
    x[0] = (x[0] * 1.1).min(1.0);
    x[2] = (x[2] * 0.9).max(0.0);
    let a = mean3(x);
    x = x.map(|v| 0.85 * v + 0.15 * a);
    let y = luma601(x);
    if y < 0.3 {
        x = x.map(|v| (v + (0.3 - y) * 0.2).min(1.0));
    }
    x
}

fn cool(c: [f32; 3]) -> [f32; 3] {
    let mut x = c;
    x[0] = (0.9 * x[0]).max(0.0);
    x[2] = (1.15 * x[2]).min(1.0);
    x[1] *= 1.05;
    let a = mean3(x);
    x[0] = 0.9 * x[0] + 0.1 * a;
    x[1] = 0.95 * x[1] + 0.05 * a;
    x[2] = 0.95 * x[2] + 0.05 * a;
    x
}

fn warm(c: [f32; 3]) -> [f32; 3] {
    let mut x = c;
    x[0] = (1.15 * x[0]).min(1.0);
    x[2] = (0.85 * x[2]).max(0.0);
    x[1] *= 1.05;
    let a = mean3(x);
    x[0] = 0.95 * x[0] + 0.05 * a;
    x[1] = 0.9 * x[1] + 0.1 * a;
    x[2] = 0.9 * x[2] + 0.1 * a;
    x
}

fn faded_film(c: [f32; 3]) -> [f32; 3] {
    let mut x = [0.82 * c[0] + 0.12, 0.82 * c[1] + 0.11, 0.82 * c[2] + 0.10];
    x = x.map(|v| (v - 0.5) * 0.82 + 0.5);
    let y = luma601(x);
    x = x.map(|v| 0.78 * v + 0.22 * y);
    x[0] = (1.06 * x[0]).min(1.0);
    x[2] = (0.9 * x[2]).max(0.0);
    x
}

fn high_contrast(c: [f32; 3]) -> [f32; 3] {
    let mut x = c.map(|v| (v - 0.5) * 1.5 + 0.5);
    let a = mean3(x);
    x = x.map(|v| 1.2 * v - 0.2 * a);
    x.map(|v| {
        if v < 0.1 {
            0.8 * v
        } else if v > 0.9 {
            0.9 + (v - 0.9) * 0.5
        } else {
            v
        }
    })
}

fn technicolor(c: [f32; 3]) -> [f32; 3] {
    let mut x = c.map(|v| (v - 0.5) * 1.22 + 0.5);
    let y = luma601(x);
    x = x.map(|v| y + (v - y) * 1.55);
    x[0] = (1.04 * x[0]).min(1.0);
    x[2] = (1.03 * x[2]).min(1.0);
    x
}

fn vintage(c: [f32; 3]) -> [f32; 3] {
    let y = luma601(c);
    [((1.2 * y).min(1.0) * 1.1).min(1.0), 0.95 * y, (0.8 * y * 0.85).max(0.0)]
}

fn newsreel(c: [f32; 3]) -> [f32; 3] {
    let y = luma601(c);
    let mut x = c.map(|v| 0.25 * v + 0.75 * y);
    x[0] = 0.9 * x[0] + 0.08;
    x[1] = 0.9 * x[1] + 0.08;
    x[2] = 0.9 * x[2] + 0.09;
    x[1] = (1.03 * x[1]).min(1.0);
    x[2] = (1.05 * x[2]).min(1.0);
    x
}

/// The 32³ table of a named preset, red fastest. Aliases `contrast` and `bw` are accepted.
pub fn preset_lut(name: &str) -> Option<Vec<[f32; 3]>> {
    let f = preset_fn(name)?;
    let mut out = Vec::with_capacity(PRESET_SIZE.pow(3));
    for b in 0..PRESET_SIZE {
        for g in 0..PRESET_SIZE {
            for r in 0..PRESET_SIZE {
                out.push(preset_at(f, [r, g, b].map(|i| grid(i, PRESET_SIZE))));
            }
        }
    }
    Some(out)
}

/// Parses a .cube file: 3D or 1D, with optional domain. A 1D LUT is expanded to a 33³ grid.
pub fn parse_cube(text: &str) -> Result<Lut> {
    let mut size_3d: Option<usize> = None;
    let mut size_1d: Option<usize> = None;
    let mut domain_min = [0.0f32; 3];
    let mut domain_max = [1.0f32; 3];
    let mut rows: Vec<[f32; 3]> = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let line_no = idx + 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some(&first) = toks.first() else {
            continue;
        };
        let args = &toks[1..];
        if first.starts_with(|c: char| c == '-' || c == '+' || c == '.' || c.is_ascii_digit()) {
            let v = numbers(&toks, 3, line_no)?;
            rows.push([v[0], v[1], v[2]]);
            continue;
        }
        match first.to_ascii_uppercase().as_str() {
            "LUT_3D_SIZE" => size_3d = Some(size_arg(args, 2, 129, line_no)?),
            "LUT_1D_SIZE" => size_1d = Some(size_arg(args, 2, 65536, line_no)?),
            "DOMAIN_MIN" => domain_min = triple(args, line_no)?,
            "DOMAIN_MAX" => domain_max = triple(args, line_no)?,
            "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => {
                let v = numbers(args, 2, line_no)?;
                domain_min = [v[0]; 3];
                domain_max = [v[1]; 3];
            }
            _ => {}
        }
    }
    if (0..3).any(|c| domain_max[c] <= domain_min[c]) {
        bail!("DOMAIN_MAX must be greater than DOMAIN_MIN on every channel");
    }
    let identity_domain = domain_min == [0.0; 3] && domain_max == [1.0; 3];
    match (size_3d, size_1d) {
        (Some(n), None) => {
            if rows.len() != n * n * n {
                bail!("LUT_3D_SIZE {n} needs {} rows, found {}", n * n * n, rows.len());
            }
            let data = if identity_domain {
                rows
            } else {
                resample_3d(n, &rows, domain_min, domain_max)
            };
            Ok(Lut { source: LutSource::Cube { size: n, data, file: None }, intensity: 1.0, stage: LutStage::Look })
        }
        (None, Some(n)) => {
            if rows.len() != n {
                bail!("LUT_1D_SIZE {n} needs {n} rows, found {}", rows.len());
            }
            let data = expand_1d(&rows, domain_min, domain_max);
            Ok(Lut { source: LutSource::Cube { size: LUT_SIZE, data, file: None }, intensity: 1.0, stage: LutStage::Look })
        }
        (None, None) => bail!("no LUT_3D_SIZE or LUT_1D_SIZE in cube file"),
        (Some(_), Some(_)) => bail!("cube file has both LUT_3D_SIZE and LUT_1D_SIZE"),
    }
}

fn numbers(args: &[&str], want: usize, line_no: usize) -> Result<Vec<f32>> {
    let vals = args
        .iter()
        .map(|t| t.parse::<f32>().with_context(|| format!("line {line_no}: bad number {t:?}")))
        .collect::<Result<Vec<f32>>>()?;
    if vals.len() != want {
        bail!("line {line_no}: expected {want} numbers, found {}", vals.len());
    }
    if vals.iter().any(|v| !v.is_finite()) {
        bail!("line {line_no}: expected finite numbers");
    }
    Ok(vals)
}

fn triple(args: &[&str], line_no: usize) -> Result<[f32; 3]> {
    let v = numbers(args, 3, line_no)?;
    Ok([v[0], v[1], v[2]])
}

fn size_arg(args: &[&str], min: usize, max: usize, line_no: usize) -> Result<usize> {
    let n: usize = match args {
        [s] => s.parse().with_context(|| format!("line {line_no}: bad LUT size {s:?}"))?,
        _ => bail!("line {line_no}: expected one LUT size"),
    };
    if !(min..=max).contains(&n) {
        bail!("line {line_no}: LUT size {n} outside {min}..={max}");
    }
    Ok(n)
}

fn domain_src(g: f32, lo: f32, hi: f32) -> f32 {
    ((g - lo) / (hi - lo)).clamp(0.0, 1.0)
}

fn resample_3d(n: usize, rows: &[[f32; 3]], lo: [f32; 3], hi: [f32; 3]) -> Vec<[f32; 3]> {
    let mut out = Vec::with_capacity(n * n * n);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let idx = [r, g, b];
                let src: [f32; 3] = std::array::from_fn(|c| domain_src(grid(idx[c], n), lo[c], hi[c]));
                out.push(sample_lut(n, rows, src));
            }
        }
    }
    out
}

fn expand_1d(rows: &[[f32; 3]], lo: [f32; 3], hi: [f32; 3]) -> Vec<[f32; 3]> {
    let n = LUT_SIZE;
    let mut out = Vec::with_capacity(n * n * n);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let idx = [r, g, b];
                out.push(std::array::from_fn(|c| {
                    lut1d_at(rows, domain_src(grid(idx[c], n), lo[c], hi[c]), c)
                }));
            }
        }
    }
    out
}

fn lut1d_at(rows: &[[f32; 3]], t: f32, ch: usize) -> f32 {
    let last = rows.len() - 1;
    let pos = clamp01(t) * last as f32;
    let i = (pos.floor() as usize).min(last - 1);
    let f = pos - i as f32;
    rows[i][ch] + (rows[i + 1][ch] - rows[i][ch]) * f
}

/// Trilinear lookup in an `n`³ grid, red fastest. Inputs are clamped; `at(r, g, b)` reads a grid point.
fn trilinear(n: usize, c: [f32; 3], at: impl Fn(usize, usize, usize) -> [f32; 3]) -> [f32; 3] {
    let scale = (n - 1) as f32;
    let x = c.map(|v| clamp01(v) * scale);
    let cell = x.map(|v| (v.floor() as usize).min(n - 2));
    let frac: [f32; 3] = std::array::from_fn(|i| x[i] - cell[i] as f32);
    let [r, g, b] = cell;
    let [fr, fg, fb] = frac;
    let mix = |a: [f32; 3], z: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|i| a[i] + (z[i] - a[i]) * t) };
    let c00 = mix(at(r, g, b), at(r + 1, g, b), fr);
    let c10 = mix(at(r, g + 1, b), at(r + 1, g + 1, b), fr);
    let c01 = mix(at(r, g, b + 1), at(r + 1, g, b + 1), fr);
    let c11 = mix(at(r, g + 1, b + 1), at(r + 1, g + 1, b + 1), fr);
    mix(mix(c00, c10, fg), mix(c01, c11, fg), fb)
}

/// Trilinear sample of an `size`³ table, red fastest.
pub fn sample_lut(size: usize, data: &[[f32; 3]], c: [f32; 3]) -> [f32; 3] {
    trilinear(size, c, |r, g, b| data[(b * size + g) * size + r])
}

/// `c` mixed toward the LUT by the LUT's intensity. An unknown preset returns `c`.
pub fn apply_lut(l: &Lut, c: [f32; 3]) -> [f32; 3] {
    let sample = match &l.source {
        LutSource::Preset { name } => {
            // Samples the formula at the eight corners instead of building the 32³ table per call.
            let Some(f) = preset_fn(name) else {
                return c;
            };
            trilinear(PRESET_SIZE, c, |r, g, b| preset_at(f, [r, g, b].map(|i| grid(i, PRESET_SIZE))))
        }
        LutSource::Cube { size, data, .. } => sample_lut(*size, data, c),
    };
    let t = clamp01(l.intensity);
    std::array::from_fn(|i| c[i] + (sample[i] - c[i]) * t)
}

/// One pass over the grading steps in order, on a grid of `n`³ points, red fastest, as RGBA f32 (alpha 1).
pub fn bake_steps(steps: &[Step<'_>], n: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(n * n * n * 4);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let mut c = [r, g, b].map(|i| grid(i, n));
                for step in steps {
                    c = match step {
                        Step::Sliders(s) => sliders_raw(s, c),
                        Step::Chain(ch) => apply_chain(ch, c),
                    };
                }
                let [x, y, z] = c.map(clamp01);
                out.extend_from_slice(&[x, y, z, 1.0]);
            }
        }
    }
    out
}

fn apply_chain(ch: &GradeChain<'_>, mut c: [f32; 3]) -> [f32; 3] {
    if let Some(l) = ch.lut.filter(|l| l.stage == LutStage::Input) {
        c = apply_lut(l, c);
    }
    if let Some(g) = ch.wheels {
        c = wheels(g, c);
    }
    let none = Curves::default();
    let cv = ch.curves.unwrap_or(&none);
    c = curves(cv, c, ch.wheels.map_or(1.0, |g| g.saturation));
    if let Some(l) = ch.lut.filter(|l| l.stage == LutStage::Look) {
        c = apply_lut(l, c);
    }
    c
}

fn channel(f0: f32, offset: f32, lift: f32, gamma: f32, gain: f32) -> f32 {
    let mut f = f0 + offset * 0.25;
    f += lift * 0.5 * (1.0 - f);
    f = f.clamp(0.0, 1.0).powf((-gamma * 0.8).exp());
    f *= 1.0 + gain;
    f.clamp(0.0, 1.0)
}

/// The wheels step: offset, lift, gamma and gain per channel, without saturation.
fn wheels(g: &Grade, c: [f32; 3]) -> [f32; 3] {
    let [offset, lift, gamma, gain] = [g.offset, g.lift, g.gamma, g.gain].map(|wheel| wheel.channels());
    let mut out = [0.0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        *o = channel(c[i], offset[i], lift[i], gamma[i], gain[i]);
    }
    out
}

/// The fit varies only the master curve. Sample it once per candidate,
/// rather than rebuilding its spline for every pixel.
pub(crate) fn editable_transform(g: Grade, cv: &Curves) -> impl Fn([f32; 3]) -> [f32; 3] {
    let tone: [f32; 256] = std::array::from_fn(|i| tone_curve(&cv.master, i as f32 / 255.0));
    move |rgb| {
        let rgb = wheels(&g, rgb).map(|v| {
            let x = v * 255.0;
            let i = x as usize;
            tone[i] + (tone[(i + 1).min(255)] - tone[i]) * (x - i as f32)
        });
        let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        rgb.map(|v| clamp01(luma + (v - luma) * g.saturation))
    }
}

/// Grades one gamma-encoded sRGB colour (each channel 0..1): wheels, then saturation around Rec.709 luma.
pub fn grade(g: &Grade, c: [f32; 3]) -> [f32; 3] {
    curves(&Curves::default(), wheels(g, c), g.saturation)
}

/// The grade sampled on an `n`³ grid, red fastest, as RGBA f32 (alpha 1).
pub fn bake(g: &Grade, n: usize) -> Vec<f32> {
    bake_steps(&[Step::Chain(GradeChain { wheels: Some(g), curves: None, lut: None })], n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rgb;

    fn neutral() -> Grade {
        Grade { offset: Rgb::default(), lift: Rgb::default(), gamma: Rgb::default(), gain: Rgb::default(), saturation: 1.0 }
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn neutral_grade_is_identity() {
        let lut = bake(&neutral(), LUT_SIZE);
        assert_eq!(lut.len(), 33 * 33 * 33 * 4);
        let at = |r: usize, g: usize, b: usize| {
            let i = ((b * 33 + g) * 33 + r) * 4;
            [lut[i], lut[i + 1], lut[i + 2]]
        };
        assert_eq!(at(32, 0, 0), [1.0, 0.0, 0.0]);
        assert_eq!(at(0, 0, 32), [0.0, 0.0, 1.0]);
        assert!((at(16, 16, 16)[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn wheels_follow_bundle_math() {
        let g = Grade { gain: Rgb::new(0.5, 0.0, -0.5), ..neutral() };
        let [r, gg, b] = grade(&g, [0.5, 0.5, 0.5]);
        assert!((r - 0.75).abs() < 1e-6 && (gg - 0.5).abs() < 1e-6 && (b - 0.25).abs() < 1e-6);
        let lifted = Grade { lift: Rgb::new(0.2, 0.2, 0.2), ..neutral() };
        assert!((grade(&lifted, [0.0; 3])[0] - 0.1).abs() < 1e-6);
        let grey = Grade { saturation: 0.0, ..neutral() };
        let [x, y, z] = grade(&grey, [1.0, 0.0, 0.0]);
        assert!((x - 0.2126).abs() < 1e-6 && x == y && y == z);
    }

    #[test]
    fn sliders_neutral_is_identity() {
        assert!(close(sliders(&Sliders::default(), [0.2, 0.5, 0.9]), [0.2, 0.5, 0.9]));
    }

    #[test]
    fn sliders_exposure_contrast_temperature() {
        // 0.25 * 2^1 = 0.5
        let e = sliders(&Sliders { exposure: 1.0, ..Sliders::default() }, [0.25; 3]);
        assert!(close(e, [0.5; 3]));
        // (0.75 - 0.5) * (100/100 + 1) + 0.5 = 1.0
        let k = sliders(&Sliders { contrast: 100.0, ..Sliders::default() }, [0.75; 3]);
        assert!(close(k, [1.0; 3]));
        // R + 0.1 * 1, B - 0.1 * 1
        let t = sliders(&Sliders { temperature: 100.0, ..Sliders::default() }, [0.5; 3]);
        assert!(close(t, [0.6, 0.5, 0.4]));
    }

    #[test]
    fn tone_curve_identity_and_shape() {
        assert_eq!(tone_curve(&[], 0.3), 0.3);
        let pts = [[0.5, 0.75]];
        // Endpoints (0,0) and (1,1) are added, so 0.5 maps to 0.75.
        assert!((tone_curve(&pts, 0.5) - 0.75).abs() < 1e-6);
        assert_eq!(tone_curve(&pts, 0.0), 0.0);
        assert_eq!(tone_curve(&pts, 1.0), 1.0);
        let samples: Vec<f32> = (0..=100).map(|i| tone_curve(&pts, i as f32 / 100.0)).collect();
        assert!(samples.windows(2).all(|w| w[1] >= w[0]));
    }

    #[test]
    fn keyed_hue_wraps() {
        let pts = [[0.0, 0.5], [0.5, 0.0]];
        assert!((keyed_curve(&pts, 0.0, true) - 0.5).abs() < 1e-6);
        assert!((keyed_curve(&pts, 1.0, true) - 0.5).abs() < 1e-6);
        assert!(keyed_curve(&pts, 0.5, true).abs() < 1e-6);
        // A single point is a constant without wrap.
        assert!((keyed_curve(&[[0.3, 0.4]], 0.9, false) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn presets() {
        // Grid point r = 31/31, g = 0, b = 0 is index 31. Y601 = 0.299.
        let bw = preset_lut("black-and-white").unwrap();
        assert_eq!(bw.len(), 32 * 32 * 32);
        assert!(bw[31].iter().all(|v| (v - 0.299).abs() < 0.02));
        for name in [
            "black-and-white", "bw", "cinematic", "cool", "warm", "faded-film", "high-contrast", "contrast",
            "technicolor", "vintage", "newsreel",
        ] {
            assert!(preset_lut(name).is_some(), "{name}");
        }
        assert!(preset_lut("nope").is_none());
    }

    #[test]
    fn known_presets_accept_aliases_and_reject_unknown_names() {
        assert!(is_known_preset("cinematic"));
        assert!(is_known_preset("bw"));
        assert!(is_known_preset("contrast"));
        assert!(!is_known_preset("nope"));
    }

    #[test]
    fn cube_parse() {
        let identity = "TITLE id\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let lut = parse_cube(identity).unwrap();
        assert!(close(apply_lut(&lut, [0.3, 0.6, 0.9]), [0.3, 0.6, 0.9]));

        let short = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n";
        assert!(parse_cube(short).is_err());

        let one_d = parse_cube("LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();
        match one_d.source {
            LutSource::Cube { size, data, .. } => {
                assert_eq!(size, 33);
                assert_eq!(data.len(), 33 * 33 * 33);
            }
            LutSource::Preset { .. } => panic!("expected a cube"),
        }
    }

    #[test]
    fn cube_rejects_non_finite_numbers() {
        for bad in ["NaN", "inf", "-inf", "1e100"] {
            let row = format!("LUT_1D_SIZE 2\n0 {bad} 0\n1 1 1\n");
            assert!(parse_cube(&row).is_err(), "accepted non-finite row value {bad}");
            let domain = format!("LUT_1D_SIZE 2\nDOMAIN_MIN {bad} 0 0\n0 0 0\n1 1 1\n");
            assert!(parse_cube(&domain).is_err(), "accepted non-finite domain value {bad}");
            let range = format!("LUT_1D_SIZE 2\nLUT_1D_INPUT_RANGE 0 {bad}\n0 0 0\n1 1 1\n");
            assert!(parse_cube(&range).is_err(), "accepted non-finite input range {bad}");
        }
        let valid = parse_cube("LUT_1D_SIZE 2\n-0.25 -0.25 -0.25\n1.25 1.25 1.25\n").unwrap();
        assert!(close(apply_lut(&valid, [0.0, 0.5, 1.0]), [-0.25, 0.5, 1.25]));
    }

    #[test]
    fn bake_matches_grade() {
        let g = Grade { gain: Rgb::new(0.5, 0.0, -0.5), lift: Rgb::new(0.1, 0.0, 0.0), saturation: 0.7, ..neutral() };
        let steps = [Step::Chain(GradeChain { wheels: Some(&g), curves: None, lut: None })];
        assert_eq!(bake(&g, 5), bake_steps(&steps, 5));
    }
}

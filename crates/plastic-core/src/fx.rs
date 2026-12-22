use crate::model::{ColorWork, Content, Gain, Item, KeyProp, Keyframe, Look, Project, Speed};
use crate::time::Time;
use anyhow::{Result, bail};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Pro-effect settings of one visual layer, stored as `look.fx`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ClipFx {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_input: Option<LogInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyer: Option<Key>,
    // ponytail: one mask and one secondary per clip; make these lists when stacking is needed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<Mask>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary: Option<Box<Secondary>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub denoise: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sharpen: Option<Sharpen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lens_correction: Option<Lens>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directional_blur: Option<DirBlur>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_pin: Option<CornerPin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_shadow: Option<Shadow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<Glow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion_blur: Option<MotionBlur>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deflicker: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face_blur: Option<FaceBlur>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<Pin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shake: Option<Shake>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub echo: Option<Echo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub posterize_time: Option<PosterizeTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tilt: Option<Tilt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stretch: Option<Stretch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_matte: Option<TrackMatte>,
}

impl ClipFx {
    pub fn is_empty(&self) -> bool {
        self == &ClipFx::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogInput {
    SLog3,
    VLog,
    AppleLog,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Key {
    Chroma {
        color: String,
        tolerance: f64,
        #[serde(default)]
        softness: f64,
        #[serde(default)]
        spill: f64,
    },
    Luma {
        low: f64,
        high: f64,
        #[serde(default)]
        softness: f64,
        #[serde(default)]
        invert: bool,
    },
}

/// A shape mask. `feather` and `expand` are design pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mask {
    pub shape: Shape,
    #[serde(default)]
    pub feather: f64,
    #[serde(default)]
    pub expand: f64,
    #[serde(default)]
    pub invert: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<PointRef>,
    /// Polygon points at item times. They replace the shape's points and move in straight lines between keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<PathKey>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathKey {
    pub time: Time,
    pub points: Vec<[f64; 2]>,
}

impl Mask {
    /// The polygon at item time `local`, or `None` when the shape does not change.
    pub fn points_at(&self, local: Time) -> Option<Vec<[f64; 2]>> {
        let next = self.path.partition_point(|key| key.time <= local);
        let (a, b) = (self.path.get(next.saturating_sub(1))?, self.path.get(next));
        let Some(b) = b.filter(|_| next > 0) else { return Some(a.points.clone()) };
        let u = (local - a.time).0 as f64 / (b.time - a.time).0 as f64;
        Some(a.points.iter().zip(&b.points).map(|(p, q)| [0, 1].map(|i| p[i] + (q[i] - p[i]) * u)).collect())
    }
}

/// Source-normalised coordinates, y down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Shape {
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default)]
        roundness: f64,
    },
    Ellipse { x: f64, y: f64, w: f64, h: f64 },
    Polygon { points: Vec<[f64; 2]> },
}

/// A second grade, applied where the qualifier and the window select.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Secondary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualifier: Option<Hsl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Mask>,
    #[serde(default, skip_serializing_if = "ColorWork::is_empty")]
    pub grade: ColorWork,
}

/// `hue` is [centre, width] in degrees; `saturation` and `luma` are [low, high] in 0..=1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hsl {
    pub hue: [f64; 2],
    #[serde(default = "full_range")]
    pub saturation: [f64; 2],
    #[serde(default = "full_range")]
    pub luma: [f64; 2],
    #[serde(default)]
    pub softness: f64,
    #[serde(default)]
    pub invert: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Amount {
    pub amount: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sharpen {
    pub amount: f64,
    #[serde(default = "one")]
    pub radius: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lens {
    pub k1: f64,
    #[serde(default)]
    pub k2: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirBlur {
    pub amount: f64,
    #[serde(default)]
    pub angle: f64,
}

/// Corners in design pixels from the canvas centre: top-left, top-right, bottom-right, bottom-left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CornerPin {
    pub corners: [[f64; 2]; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    pub color: String,
    pub opacity: f64,
    pub distance: f64,
    pub angle: f64,
    pub blur: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub color: String,
    pub width: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glow {
    pub color: String,
    pub radius: f64,
    pub intensity: f64,
}

/// `shutter` is the open fraction of a frame: 0.5 is a 180 degree shutter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionBlur {
    pub shutter: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceBlur {
    pub amount: f64,
    #[serde(default = "one")]
    pub expand: f64,
    #[serde(default)]
    pub style: FaceBlurStyle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FaceBlurStyle {
    #[default]
    Blur,
    Pixelate,
}

/// Smooth random movement on top of the keyframes: `amount` design pixels, `rotation` degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shake {
    pub amount: f64,
    /// Direction changes per second.
    #[serde(default = "shake_frequency")]
    pub frequency: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotation: f64,
    /// Seconds from the start to the end of the shake as it dies away; 0 keeps shaking.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub decay: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub seed: f64,
    /// Seconds already played before this piece of a split clip.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
}

/// Earlier moments of the layer drawn behind it. Each copy is `decay` times as opaque as the one before.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Echo {
    pub count: u8,
    /// Seconds between copies.
    pub delay: f64,
    #[serde(default = "echo_decay")]
    pub decay: f64,
    #[serde(default)]
    pub mode: EchoMode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EchoMode {
    /// Copies draw over the layer. Shows on any picture.
    #[default]
    Front,
    /// Copies draw under the layer: trails behind a cut-out subject or text.
    Behind,
    /// Copies draw over the layer and keep only what is brighter: light trails.
    Lighten,
}

/// Picture and motion change only `fps` times a second (8 or 12 looks hand-animated).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PosterizeTime {
    pub fps: f64,
}

/// Turns the layer in 3D about its centre, in degrees. `perspective` is the camera distance in frame heights.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tilt {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default = "tilt_perspective")]
    pub perspective: f64,
}

/// Width and height factors on top of `scale`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stretch {
    #[serde(default = "one")]
    pub x: f64,
    #[serde(default = "one")]
    pub y: f64,
}

/// Shows this layer only where another item draws. That item is not drawn itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackMatte {
    pub item: String,
    #[serde(default)]
    pub mode: MatteMode,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub invert: bool,
}

impl TrackMatte {
    /// Pieces of a split item keep its id as a prefix (`title~2`), so a cut matte still works.
    pub fn uses(&self, id: &str) -> bool {
        id.strip_prefix(self.item.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('~'))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MatteMode {
    #[default]
    Alpha,
    Luma,
}

fn shake_frequency() -> f64 { 8.0 }
fn echo_decay() -> f64 { 0.6 }
fn tilt_perspective() -> f64 { 1.5 }

/// Follows a tracked point of another clip. `offset` is design pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub clip: String,
    pub point: PointRef,
    #[serde(default)]
    pub offset: [f64; 2],
}

/// A point picked on a source frame: `at` is source time, x/y/size are source-normalised.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointRef {
    pub at: Time,
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

/// How a slowed clip makes the frames between source frames.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interpolation {
    #[default]
    Nearest,
    Blend,
    Flow,
}

impl Interpolation {
    pub fn is_nearest(&self) -> bool {
        *self == Interpolation::Nearest
    }
}

/// Audio effects of one item, stored as `gain.fx`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct AudioFx {
    /// -1 is full left, 1 full right.
    #[serde(skip_serializing_if = "is_zero")]
    pub pan: f64,
    // ponytail: four EQ bands; raise the cap when a preset needs more.
    #[serde(skip_serializing_if = "Capped::is_empty")]
    pub eq: Capped<Band, 4>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub de_esser: Option<DeEss>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duck: Option<Duck>,
    // ponytail: 32 volume keys; raise the cap when automation needs more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_keyframes: Option<Keys<32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverb: Option<Reverb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay: Option<Delay>,
    // ponytail: 32 low-pass keys; raise the cap when automation needs more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_pass_keyframes: Option<Keys<32>>,
}

impl AudioFx {
    pub const NONE: AudioFx = AudioFx {
        pan: 0.0,
        eq: Capped { items: [Band::OFF; 4], len: 0 },
        de_esser: None,
        duck: None,
        volume_keyframes: None,
        reverb: None,
        delay: None,
        low_pass_keyframes: None,
    };

    pub fn is_none(&self) -> bool {
        *self == AudioFx::NONE
    }
}

impl Default for AudioFx {
    fn default() -> Self {
        AudioFx::NONE
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Band {
    pub kind: BandKind,
    pub freq: f64,
    #[serde(default)]
    pub gain_db: f64,
    #[serde(default = "default_q")]
    pub q: f64,
}

impl Band {
    const OFF: Band = Band { kind: BandKind::Peak, freq: 0.0, gain_db: 0.0, q: 0.0 };
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BandKind {
    HighPass,
    LowPass,
    #[default]
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeEss {
    pub amount: f64,
    #[serde(default = "default_de_ess_freq")]
    pub freq: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Duck {
    pub amount_db: f64,
    pub threshold_db: f64,
    pub attack: f64,
    pub release: f64,
}

/// Algorithmic stereo reverb; its tail can ring past the item's out-point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reverb {
    pub mix: f64,
    pub decay: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pre_delay: f64,
}

/// Stereo feedback delay; its tail can ring past the item's out-point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Delay {
    pub time: f64,
    pub feedback: f64,
    pub mix: f64,
}

/// A `Copy` list of at most `N` values, stored as a JSON array.
#[derive(Clone, Copy)]
pub struct Capped<T, const N: usize> {
    items: [T; N],
    len: u8,
}

/// Keyframes in local item time, non-decreasing, at most `N`. Two keys at one time make a step.
pub type Keys<const N: usize> = Capped<Keyframe, N>;

impl<T: Copy + Default, const N: usize> Capped<T, N> {
    pub fn new(values: &[T]) -> Result<Self> {
        if values.len() > N {
            bail!("at most {N} entries are allowed, got {}", values.len());
        }
        let mut items = [T::default(); N];
        items[..values.len()].copy_from_slice(values);
        Ok(Capped { items, len: values.len() as u8 })
    }
}

impl<T, const N: usize> Capped<T, N> {
    pub fn as_slice(&self) -> &[T] {
        &self.items[..usize::from(self.len)]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<T: Copy + Default, const N: usize> Default for Capped<T, N> {
    fn default() -> Self {
        Capped { items: [T::default(); N], len: 0 }
    }
}

impl<T: PartialEq, const N: usize> PartialEq for Capped<T, N> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: std::fmt::Debug, const N: usize> std::fmt::Debug for Capped<T, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.as_slice()).finish()
    }
}

impl<T: Serialize, const N: usize> Serialize for Capped<T, N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.as_slice())
    }
}

impl<'de, T: Deserialize<'de> + Copy + Default, const N: usize> Deserialize<'de> for Capped<T, N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = Vec::<T>::deserialize(deserializer)?;
        Capped::new(&values).map_err(serde::de::Error::custom)
    }
}

impl<const N: usize> Keys<N> {
    fn point(&self, index: usize) -> (f64, f64) {
        let key = self.as_slice()[index];
        (key.time.0 as f64, f64::from(key.value))
    }

    /// Source flicks played between local 0 and `t`. Rates are linear between keys and hold
    /// outside them: `S(t) = S_i + r_i*u + (r_(i+1) - r_i)*u^2/(2D)`.
    fn integral(&self, t: f64) -> f64 {
        let n = usize::from(self.len);
        if n == 0 {
            return t;
        }
        let (t0, r0) = self.point(0);
        if t <= t0 {
            return r0 * t;
        }
        let mut sum = r0 * t0;
        for i in 0..n - 1 {
            let ((a, ra), (b, rb)) = (self.point(i), self.point(i + 1));
            if t <= b {
                let u = t - a;
                return sum + ra * u + (rb - ra) * u * u / (2.0 * (b - a));
            }
            sum += (ra + rb) * (b - a) / 2.0;
        }
        let (last, rate) = self.point(n - 1);
        sum + rate * (t - last)
    }

    /// The earliest local flick whose integral is `s`, or None when the curve never reaches it.
    fn inverse(&self, s: f64) -> Option<f64> {
        let n = usize::from(self.len);
        if n == 0 {
            return Some(s);
        }
        let (t0, r0) = self.point(0);
        let mut sum = r0 * t0;
        if s <= sum {
            return if r0 > 0.0 { Some(s / r0) } else { (s == 0.0).then_some(0.0) };
        }
        for i in 0..n - 1 {
            let ((a, ra), (b, rb)) = (self.point(i), self.point(i + 1));
            let end = sum + (ra + rb) * (b - a) / 2.0;
            if s <= end && b > a {
                let delta = s - sum;
                let root = ra + (ra * ra + 2.0 * (rb - ra) * delta / (b - a)).max(0.0).sqrt();
                return Some(a + if root > 0.0 { 2.0 * delta / root } else { 0.0 });
            }
            sum = end;
        }
        let (last, rate) = self.point(n - 1);
        (rate > 0.0).then(|| last + (s - sum) / rate)
    }

    /// The value just after (`right`) or just before local time `t`, interpolated linearly or on a log scale.
    fn value_at(&self, t: Time, right: bool, log: bool) -> f32 {
        let keys = self.as_slice();
        let Some(last) = keys.last() else { return 1.0 };
        let i = if right {
            match keys.iter().rposition(|k| k.time <= t) {
                None => return keys[0].value,
                Some(i) if i + 1 == keys.len() => return last.value,
                Some(i) => i,
            }
        } else {
            match keys.iter().position(|k| k.time >= t) {
                None => return last.value,
                Some(0) => return keys[0].value,
                Some(j) => j - 1,
            }
        };
        let (a, b) = (keys[i], keys[i + 1]);
        let span = (b.time.0 - a.time.0) as f64;
        let u = if span > 0.0 { (t.0 - a.time.0) as f64 / span } else { 1.0 };
        let (va, vb) = (f64::from(a.value), f64::from(b.value));
        if log && va > 0.0 && vb > 0.0 {
            (va.ln() + (vb.ln() - va.ln()) * u).exp() as f32
        } else {
            (va + (vb - va) * u) as f32
        }
    }

    /// The rate just after (`right`) or just before local time `t`.
    fn rate(&self, t: Time, right: bool) -> f32 {
        self.value_at(t, right, false)
    }

    /// Evaluates positive keys at local time `t` on a log scale, holding outside the key range.
    pub fn eval_log(&self, t: Time) -> Option<f64> {
        let keys = self.as_slice();
        let first = keys.first()?;
        if t <= first.time {
            return Some(f64::from(first.value));
        }
        for pair in keys.windows(2) {
            if t <= pair[1].time {
                if pair[1].time == pair[0].time {
                    return Some(f64::from(pair[1].value));
                }
                let u = (t - pair[0].time).0 as f64 / (pair[1].time - pair[0].time).0 as f64;
                let (a, b) = (f64::from(pair[0].value), f64::from(pair[1].value));
                return Some(if a > 0.0 && b > 0.0 {
                    (a.ln() + (b.ln() - a.ln()) * u).exp()
                } else {
                    a + (b - a) * u
                });
            }
        }
        keys.last().map(|k| f64::from(k.value))
    }

    fn before_with(&self, c: Time, log: bool) -> Self {
        let keys = self.as_slice();
        if keys.last().is_none_or(|k| c >= k.time) {
            return *self;
        }
        let mut out: Vec<Keyframe> = keys.iter().copied().filter(|k| k.time < c).collect();
        out.push(Keyframe { time: c, value: self.value_at(c, false, log), ease: None });
        Capped::new(&out).unwrap_or(*self)
    }

    fn after_with(&self, c: Time, log: bool) -> Self {
        let keys = self.as_slice();
        let shift = |k: &Keyframe| Keyframe { time: k.time - c, value: k.value, ease: None };
        let out: Vec<Keyframe> = if keys.first().is_none_or(|k| c <= k.time) {
            keys.iter().map(shift).collect()
        } else {
            std::iter::once(Keyframe { time: Time::ZERO, value: self.value_at(c, true, log), ease: None })
                .chain(keys.iter().filter(|k| k.time > c).map(shift)).collect()
        };
        Capped::new(&out).unwrap_or(*self)
    }

    /// The keys that play local `[0, c]`. The rest of the curve is dropped.
    pub fn before(&self, c: Time) -> Self {
        self.before_with(c, false)
    }

    /// The keys that play local `[c, ..)`, shifted so `c` becomes 0.
    pub fn after(&self, c: Time) -> Self {
        self.after_with(c, false)
    }

    /// The log-interpolated keys that play local `[0, c]`. The rest of the curve is dropped.
    pub fn before_log(&self, c: Time) -> Self {
        self.before_with(c, true)
    }

    /// The log-interpolated keys that play local `[c, ..)`, shifted so `c` becomes 0.
    pub fn after_log(&self, c: Time) -> Self {
        self.after_with(c, true)
    }
}

impl crate::model::Gain {
    /// The gain of the local window `[from, from + len)` as its own item: volume and low-pass keys are cut to it.
    pub fn window(mut self, from: Time, len: Time) -> Self {
        self.fx.volume_keyframes = self.fx.volume_keyframes.map(|keys| keys.after(from).before(len));
        self.fx.low_pass_keyframes = self.fx.low_pass_keyframes.map(|keys| keys.after_log(from).before_log(len));
        self
    }
}

impl Speed {
    /// The playback rate as the clock uses it: invalid rates play at 1.
    fn linear_rate(&self) -> f64 {
        if self.rate.is_finite() && self.rate > 0.0 { f64::from(self.rate) } else { 1.0 }
    }

    /// Unrounded source flicks played from the item start to local time `local`.
    pub fn offset_flicks(&self, local: Time) -> f64 {
        match &self.ramp {
            Some(keys) => keys.integral(local.0 as f64),
            None => local.0 as f64 * self.linear_rate(),
        }
    }

    /// Source time played from the item start to local time `local`, forward from `src_in`.
    pub fn source_offset(&self, local: Time) -> Time {
        Time(self.offset_flicks(local).round() as i64)
    }

    /// The earliest local time at which `source_offset` reaches `offset`; None if it never does.
    pub fn local_at(&self, offset: Time) -> Option<Time> {
        let source = offset.0 as f64;
        let local = match &self.ramp {
            Some(keys) => keys.inverse(source).or_else(|| {
                let last = keys.as_slice().last()?.time;
                let played = keys.integral(last.0 as f64);
                if played.round() == source {
                    keys.inverse(played).or(Some(last.0 as f64))
                } else {
                    None
                }
            })?,
            None => source / self.linear_rate(),
        };
        Some(Time(local.round() as i64))
    }

    /// The rate before the first key, which also plays when a trim extends the start.
    pub fn lead_rate(&self) -> f64 {
        match &self.ramp {
            Some(keys) if !keys.is_empty() => f64::from(keys.as_slice()[0].value),
            _ => self.linear_rate(),
        }
    }

    /// Source played per timeline second over the first `duration` of the item.
    pub fn mean_rate(&self, duration: Time) -> f64 {
        if duration.0 <= 0 {
            return self.lead_rate();
        }
        self.offset_flicks(duration) / duration.0 as f64
    }

    /// The rate, for commands that only handle constant speed.
    pub fn constant(&self, clip: &str) -> Result<f32> {
        if self.ramp.is_some() {
            bail!("clip {clip} has a speed ramp; this command needs constant speed");
        }
        Ok(self.rate)
    }

    /// The speed of the local window `[from, from + len)` as its own item.
    /// A ramp is cut to the window and `rate` becomes its mean; `source_end` is unchanged.
    pub fn window(&self, from: Time, len: Time) -> Speed {
        let Some(keys) = &self.ramp else { return *self };
        let ramp = keys.after(from).before(len);
        let mut out = Speed { ramp: Some(ramp), ..*self };
        out.rate = out.mean_rate(len) as f32;
        out
    }

    /// For a ramp: `rate` holds the mean and `source_end` the last source time played.
    pub fn settle(&mut self, src_in: Time, duration: Time) {
        if self.ramp.is_some() {
            self.rate = self.mean_rate(duration) as f32;
            self.source_end = Some(src_in + self.source_offset(duration));
        }
    }
}

/// Inserts a hold of `hold` at local time `at`. Playback after the hold resumes from the same
/// source time, so the clip keeps its length and drops `hold` of play from its end.
pub fn freeze(speed: &Speed, at: Time, hold: Time, duration: Time) -> Result<Speed> {
    if at <= Time::ZERO || at >= duration || hold <= Time::ZERO {
        bail!("freeze needs a point strictly inside the clip and a positive hold");
    }
    let base = match &speed.ramp {
        Some(keys) => *keys,
        None => Keys::new(&[Keyframe { time: Time::ZERO, value: speed.linear_rate() as f32, ease: None }])?,
    };
    let end = Time(at.0.saturating_add(hold.0));
    let mut keys: Vec<Keyframe> = base.as_slice().iter().copied().filter(|k| k.time < at).collect();
    keys.extend([
        Keyframe { time: at, value: base.rate(at, false), ease: None },
        Keyframe { time: at, value: 0.0, ease: None },
        Keyframe { time: end, value: 0.0, ease: None },
        Keyframe { time: end, value: base.rate(at, true), ease: None },
    ]);
    keys.extend(base.as_slice().iter().filter(|k| k.time > at).map(|k| Keyframe { time: Time(k.time.0.saturating_add(hold.0)), value: k.value, ease: None }));
    let kept = Keys::<20>::new(&keys)?.before(duration);
    let ramp = Keys::new(kept.as_slice()).map_err(|_| anyhow::anyhow!("freeze needs more than 16 speed keys"))?;
    Ok(Speed { ramp: Some(ramp), ..*speed })
}

/// The value of a pro-effect key property at local time `local`: its keyframes, else the
/// authored effect value. Mask X and Y are offsets in source-normalised units.
pub fn keyed(look: &Look, property: KeyProp, local: Time) -> f32 {
    let fx = &look.fx;
    let authored = match property {
        KeyProp::MaskFeather => fx.mask.as_ref().map_or(0.0, |m| m.feather),
        KeyProp::DirectionalBlur => fx.directional_blur.map_or(0.0, |d| d.amount),
        KeyProp::Sharpen => fx.sharpen.map_or(0.0, |s| s.amount),
        KeyProp::GlowIntensity => fx.glow.as_ref().map_or(0.0, |g| g.intensity),
        KeyProp::ShadowOpacity => fx.drop_shadow.as_ref().map_or(0.0, |s| s.opacity),
        KeyProp::MaskW | KeyProp::MaskH => fx.mask.as_ref().map_or(0.0, |m| match m.shape {
            Shape::Rect { w, h, .. } | Shape::Ellipse { w, h, .. } => if property == KeyProp::MaskW { w } else { h },
            Shape::Polygon { .. } => 0.0,
        }),
        KeyProp::MaskExpand => fx.mask.as_ref().map_or(0.0, |m| m.expand),
        KeyProp::TiltX => fx.tilt.map_or(0.0, |t| t.x),
        KeyProp::TiltY => fx.tilt.map_or(0.0, |t| t.y),
        KeyProp::ScaleX => fx.stretch.map_or(1.0, |s| s.x),
        KeyProp::ScaleY => fx.stretch.map_or(1.0, |s| s.y),
        p => p.corner().and_then(|(i, j)| fx.corner_pin.map(|c| c.corners[i][j])).unwrap_or(0.0),
    } as f32;
    look.keyframes.iter().find(|t| t.property == property)
        .and_then(|t| crate::motion::keyframe_value(t, local)).unwrap_or(authored)
}

fn one() -> f64 { 1.0 }
fn full_range() -> [f64; 2] { [0.0, 1.0] }
fn default_q() -> f64 { std::f64::consts::FRAC_1_SQRT_2 }
fn default_de_ess_freq() -> f64 { 6500.0 }
fn is_zero(v: &f64) -> bool { *v == 0.0 }

fn is_pro_prop(property: KeyProp) -> bool {
    matches!(property, KeyProp::MaskX | KeyProp::MaskY | KeyProp::MaskFeather | KeyProp::DirectionalBlur
        | KeyProp::Sharpen | KeyProp::GlowIntensity | KeyProp::ShadowOpacity | KeyProp::MaskW | KeyProp::MaskH
        | KeyProp::MaskExpand | KeyProp::TiltX | KeyProp::TiltY | KeyProp::ScaleX | KeyProp::ScaleY
        | KeyProp::CropLeft | KeyProp::CropTop | KeyProp::CropRight | KeyProp::CropBottom) || property.corner().is_some()
}

fn look_of(content: &Content) -> Option<&Look> {
    match content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

fn speed_of(content: &Content) -> Option<&Speed> {
    match content {
        Content::Video { speed, .. } | Content::Audio { speed, .. } => Some(speed),
        _ => None,
    }
}

fn gain_of(content: &Content) -> Option<&Gain> {
    match content {
        Content::Video { audio, .. } => audio.as_ref(),
        Content::Audio { gain, .. } => Some(gain),
        _ => None,
    }
}

/// True when any item uses a setting that needs the `pro-effects-v1` reader.
pub fn uses_pro_effects(project: &Project) -> bool {
    project.tracks.iter().flat_map(|t| &t.items).any(|item| {
        let look = look_of(&item.content).is_some_and(|look| {
            !look.fx.is_empty()
                || [&look.transition_in, &look.transition_out].into_iter().flatten().any(|t| t.preset == "morph-cut")
                || look.stabilize.is_some_and(|s| s.model != crate::stabilize::StabilizeModel::Similarity || s.rolling_shutter.is_some())
                || look.keyframes.iter().any(|track| is_pro_prop(track.property))
        });
        look || speed_of(&item.content).is_some_and(|s| s.ramp.is_some() || !s.interpolation.is_nearest())
            || gain_of(&item.content).is_some_and(|g| !g.fx.is_none())
    })
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite())
}

fn picture_number(value: f64) -> bool {
    (value as f32).is_finite()
}

fn unit(value: f64) -> bool {
    (0.0..=1.0).contains(&value)
}

fn nonnegative(value: f64) -> bool {
    value >= 0.0 && picture_number(value)
}

fn hex(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|h| [3, 4, 6, 8].contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit()))
}

fn sorted(keys: &[Keyframe]) -> bool {
    keys.first().is_none_or(|k| k.time >= Time::ZERO) && keys.windows(2).all(|w| w[0].time <= w[1].time)
        && keys.iter().all(|k| k.value.is_finite())
}

fn point_problem(point: PointRef) -> Option<&'static str> {
    if point.at < Time::ZERO { Some("at must not be negative") }
    else if !unit(point.x) { Some("x must be in 0..=1") }
    else if !unit(point.y) { Some("y must be in 0..=1") }
    else if !unit(point.size) || point.size == 0.0 { Some("size must be greater than 0 and at most 1") }
    else { None }
}

fn mask_problem(mask: &Mask) -> Option<&'static str> {
    let shape_ok = match &mask.shape {
        Shape::Rect { x, y, w, h, roundness } => [*x, *y, *w, *h].into_iter().all(picture_number) && *w > 0.0 && *h > 0.0 && unit(*roundness),
        Shape::Ellipse { x, y, w, h } => [*x, *y, *w, *h].into_iter().all(picture_number) && *w > 0.0 && *h > 0.0,
        Shape::Polygon { points } => (3..=12).contains(&points.len()) && points.iter().flatten().all(|p| (-0.5..=1.5).contains(p)),
    };
    if !shape_ok {
        return Some("shape needs finite coordinates, positive size, roundness in 0..=1 and 3 to 12 polygon points in -0.5..=1.5");
    }
    if !mask.path.is_empty() {
        let Shape::Polygon { points } = &mask.shape else { return Some("path needs a polygon shape") };
        if mask.path.iter().any(|key| key.points.len() != points.len() || !key.points.iter().flatten().all(|p| (-0.5..=1.5).contains(p))) {
            return Some("path keys need as many points as the shape, each in -0.5..=1.5");
        }
        if !mask.path.windows(2).all(|w| w[0].time < w[1].time) {
            return Some("path keys need increasing times");
        }
    }
    if !nonnegative(mask.feather) {
        return Some("feather must be finite and not negative");
    }
    if !picture_number(mask.expand) {
        return Some("expand must be finite in the render range");
    }
    None
}

fn look_problems(fx: &ClipFx, text: bool, out: &mut Vec<String>) {
    if text && (fx.keyer.is_some() || fx.log_input.is_some()) {
        out.push("keyer and logInput do not apply to text".into());
    }
    if text && (fx.drop_shadow.is_some() || fx.stroke.is_some()) {
        out.push("dropShadow and stroke on text use the text style".into());
    }
    if fx.corner_pin.is_some() && fx.motion_blur.is_some() {
        out.push("cornerPin cannot be combined with motionBlur".into());
    }
    if fx.tilt.is_some() && (fx.corner_pin.is_some() || fx.motion_blur.is_some()) {
        out.push("tilt cannot be combined with cornerPin or motionBlur".into());
    }
    match &fx.keyer {
        Some(Key::Chroma { color, tolerance, softness, spill }) if !hex(color) || !finite(&[*tolerance, *softness, *spill])
            || ![*tolerance, *softness, *spill].iter().all(|v| (0.0..=1.0).contains(v)) =>
            out.push("chroma keyer needs a hex color and tolerance, softness and spill in 0..=1".into()),
        Some(Key::Luma { low, high, softness, .. }) if !finite(&[*low, *high, *softness]) || !(0.0..=1.0).contains(low)
            || !(0.0..=1.0).contains(high) || low > high || !(0.0..=1.0).contains(softness) =>
            out.push("luma keyer needs 0 <= low <= high <= 1 and softness in 0..=1".into()),
        _ => {}
    }
    for (field, mask) in [("mask", fx.mask.as_ref()), ("secondary.window", fx.secondary.as_ref().and_then(|s| s.window.as_ref()))] {
        if let Some(mask) = mask {
            out.extend(mask_problem(mask).map(|p| format!("{field}.{p}")));
            out.extend(mask.track.and_then(point_problem).map(|p| format!("{field}.track.{p}")));
        }
    }
    let mut check = |ok: bool, field: &str, expected: &str| {
        if !ok {
            out.push(format!("{field} {expected}"));
        }
    };
    if let Some(secondary) = &fx.secondary {
        check(secondary.qualifier.is_some() || secondary.window.is_some(), "secondary", "needs a qualifier or a window");
        if let Some(q) = secondary.qualifier {
            check(picture_number(q.hue[0]) && (0.0..=360.0).contains(&q.hue[1]), "secondary.qualifier.hue", "needs a finite centre and width in 0..=360");
            let ordered = |[lo, hi]: [f64; 2]| unit(lo) && unit(hi) && lo <= hi;
            check(ordered(q.saturation), "secondary.qualifier.saturation", "needs 0 <= low <= high <= 1");
            check(ordered(q.luma), "secondary.qualifier.luma", "needs 0 <= low <= high <= 1");
            check(unit(q.softness), "secondary.qualifier.softness", "must be in 0..=1");
        }
    }
    for (field, amount) in [("denoise.amount", fx.denoise), ("deflicker.amount", fx.deflicker)] {
        check(amount.is_none_or(|a| unit(a.amount)), field, "must be in 0..=1");
    }
    if let Some(s) = fx.sharpen {
        check(unit(s.amount), "sharpen.amount", "must be in 0..=1");
        check(nonnegative(s.radius), "sharpen.radius", "must be finite and not negative");
    }
    if let Some(l) = fx.lens_correction {
        check(picture_number(l.k1), "lensCorrection.k1", "must be finite in the render range");
        check(picture_number(l.k2), "lensCorrection.k2", "must be finite in the render range");
    }
    if let Some(d) = fx.directional_blur {
        check(nonnegative(d.amount), "directionalBlur.amount", "must be finite and not negative");
        check(picture_number(d.angle), "directionalBlur.angle", "must be finite in the render range");
    }
    if let Some(c) = fx.corner_pin {
        check(c.corners.into_iter().flatten().all(picture_number), "cornerPin.corners", "must be finite in the render range");
    }
    if let Some(s) = &fx.drop_shadow {
        check(hex(&s.color), "dropShadow.color", "must be hex, such as #ffd27a");
        check(unit(s.opacity), "dropShadow.opacity", "must be in 0..=1");
        check(nonnegative(s.distance), "dropShadow.distance", "must be finite and not negative");
        check(picture_number(s.angle), "dropShadow.angle", "must be finite in the render range");
        check(nonnegative(s.blur), "dropShadow.blur", "must be finite and not negative");
    }
    if let Some(s) = &fx.stroke {
        check(hex(&s.color), "stroke.color", "must be hex, such as #ffd27a");
        check(nonnegative(s.width), "stroke.width", "must be finite and not negative");
    }
    if let Some(g) = &fx.glow {
        check(hex(&g.color), "glow.color", "must be hex, such as #ffd27a");
        check(nonnegative(g.radius), "glow.radius", "must be finite and not negative");
        check(nonnegative(g.intensity), "glow.intensity", "must be finite and not negative");
    }
    if let Some(f) = fx.face_blur {
        check(nonnegative(f.amount), "faceBlur.amount", "must be finite and not negative");
        check(f.expand > 0.0 && picture_number(f.expand), "faceBlur.expand", "must be finite and positive");
    }
    if fx.motion_blur.is_some_and(|m| !(0.0..=1.0).contains(&m.shutter)) {
        check(false, "motionBlur shutter", "must be in 0..=1");
    }
    if let Some(s) = fx.shake {
        check(nonnegative(s.amount), "shake.amount", "must be finite and not negative");
        check((0.0..=60.0).contains(&s.frequency), "shake.frequency", "must be from 0 to 60 changes a second");
        check(picture_number(s.rotation), "shake.rotation", "must be finite in the render range");
        check(nonnegative(s.decay), "shake.decay", "must be finite and not negative");
        check(picture_number(s.seed) && picture_number(s.offset), "shake.seed", "must be finite in the render range");
    }
    if let Some(e) = fx.echo {
        check((1..=8).contains(&e.count), "echo.count", "must be from 1 to 8 copies");
        check(e.delay > 0.0 && e.delay <= 5.0, "echo.delay", "must be more than 0 and at most 5 seconds");
        check(unit(e.decay), "echo.decay", "must be in 0..=1");
    }
    if let Some(p) = fx.posterize_time {
        check((0.5..=120.0).contains(&p.fps), "posterizeTime.fps", "must be from 0.5 to 120");
    }
    if let Some(t) = fx.tilt {
        check([t.x, t.y].iter().all(|v| (-85.0..=85.0).contains(v)), "tilt.x and tilt.y", "must be from -85 to 85 degrees");
        check((0.5..=20.0).contains(&t.perspective), "tilt.perspective", "must be from 0.5 to 20 frame heights");
    }
    if let Some(s) = fx.stretch {
        check([s.x, s.y].iter().all(|v| *v != 0.0 && v.abs() <= 100.0), "stretch.x and stretch.y", "must not be 0 and must be from -100 to 100 (negative flips)");
    }
    if let Some(m) = &fx.track_matte {
        check(!m.item.is_empty(), "trackMatte.item", "needs the id of the item that shapes this one");
    }
    if let Some(p) = &fx.pin {
        check(!p.clip.is_empty(), "pin.clip", "needs the id of the clip it follows");
        check(p.offset.into_iter().all(picture_number), "pin.offset", "must be finite in the render range");
        out.extend(point_problem(p.point).map(|p| format!("pin.point.{p}")));
    }
}

fn speed_problems(speed: &Speed, video: bool, duration: Time, out: &mut Vec<&'static str>) {
    if let Some(keys) = &speed.ramp {
        if keys.is_empty() || !sorted(keys.as_slice()) || keys.as_slice().iter().any(|k| k.value < 0.0) {
            out.push("speed ramp needs 1 to 16 keys at non-decreasing times with rates of 0 or more");
        } else if !speed.mean_rate(duration).is_finite() {
            out.push("speed ramp must play a finite source window");
        }
        if speed.source_end.is_none() {
            out.push("a speed ramp needs a stored source end");
        }
        if keys.as_slice().iter().any(|k| k.ease.is_some()) {
            out.push("speed keys change linearly and take no easing");
        }
    }
    let slowed = speed.rate < 1.0 || speed.ramp.is_some_and(|k| k.as_slice().iter().any(|k| k.value < 1.0));
    if !speed.interpolation.is_nearest() && !(video && slowed) {
        out.push("interpolation only applies to slowed video");
    }
}

fn audio_problems(fx: &AudioFx, out: &mut Vec<&'static str>) {
    if !fx.pan.is_finite() || !(-1.0..=1.0).contains(&fx.pan) {
        out.push("pan must be in -1..=1");
    }
    if fx.eq.as_slice().iter().any(|b| !finite(&[b.freq, b.gain_db, b.q]) || b.freq <= 0.0 || b.q <= 0.0) {
        out.push("eq bands need a positive freq and q and a finite gainDb");
    }
    if fx.de_esser.is_some_and(|d| !finite(&[d.amount, d.freq]) || !(0.0..=1.0).contains(&d.amount) || d.freq <= 0.0) {
        out.push("deEsser needs amount in 0..=1 and a positive freq");
    }
    if fx.duck.is_some_and(|d| !finite(&[d.amount_db, d.threshold_db, d.attack, d.release]) || !(0.0..=2.0).contains(&d.attack) || !(0.0..=5.0).contains(&d.release)) {
        out.push("duck values must be finite, with attack from 0 to 2 seconds and release from 0 to 5");
    }
    if fx.volume_keyframes.is_some_and(|k| !sorted(k.as_slice()) || k.as_slice().iter().any(|k| !(0.0..=200.0).contains(&k.value))) {
        out.push("volumeKeyframes need non-decreasing times and values in 0..=200");
    }
    if fx.volume_keyframes.is_some_and(|k| k.as_slice().iter().any(|k| k.ease.is_some())) {
        out.push("volumeKeyframes change linearly and take no easing");
    }
    if let Some(r) = fx.reverb {
        if !r.mix.is_finite() || !(0.0..=1.0).contains(&r.mix) {
            out.push("reverb.mix must be in 0..=1");
        }
        if !r.decay.is_finite() || !(0.1..=8.0).contains(&r.decay) {
            out.push("reverb.decay must be from 0.1 to 8 seconds");
        }
        if !r.pre_delay.is_finite() || !(0.0..=0.5).contains(&r.pre_delay) {
            out.push("reverb.preDelay must be from 0 to 0.5 seconds");
        }
    }
    if let Some(d) = fx.delay {
        if !d.time.is_finite() || d.time <= 0.0 || d.time > 2.0 {
            out.push("delay.time must be more than 0 and at most 2 seconds");
        }
        if !d.feedback.is_finite() || !(0.0..=0.95).contains(&d.feedback) {
            out.push("delay.feedback must be in 0..=0.95");
        }
        if !d.mix.is_finite() || !(0.0..=1.0).contains(&d.mix) {
            out.push("delay.mix must be in 0..=1");
        }
    }
    if fx.low_pass_keyframes.is_some_and(|k| !sorted(k.as_slice()) || k.as_slice().iter().any(|k| !(20.0..=20_000.0).contains(&k.value))) {
        out.push("lowPassKeyframes need non-decreasing times and frequencies in 20..=20000 Hz");
    }
    if fx.low_pass_keyframes.is_some_and(|k| k.as_slice().iter().any(|k| k.ease.is_some())) {
        out.push("lowPassKeyframes change on a log curve and take no easing");
    }
}

/// Every broken pro-effect invariant of `item`, one line each.
pub fn problems(item: &Item) -> Vec<String> {
    let mut look_errors = Vec::new();
    if let Some(look) = look_of(&item.content) {
        look_problems(&look.fx, matches!(item.content, Content::Text { .. }), &mut look_errors);
    }
    let mut out = Vec::new();
    if let Some(speed) = speed_of(&item.content) {
        speed_problems(speed, matches!(item.content, Content::Video { .. }), item.end - item.start, &mut out);
    }
    if let Some(gain) = gain_of(&item.content) {
        audio_problems(&gain.fx, &mut out);
    }
    look_errors.into_iter().chain(out.into_iter().map(String::from))
        .map(|problem| format!("item {}: {problem}", item.id)).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_duck_slower_than_the_seek_warm_up_is_refused() {
        let problems = |attack, release| {
            let mut out = Vec::new();
            audio_problems(&AudioFx { duck: Some(Duck { amount_db: -12.0, threshold_db: -35.0, attack, release }), ..AudioFx::NONE }, &mut out);
            out
        };
        assert_eq!(problems(2.0, 5.0), Vec::<&str>::new());
        for (attack, release) in [(2.1, 0.4), (0.15, 5.1)] {
            assert_eq!(problems(attack, release), ["duck values must be finite, with attack from 0 to 2 seconds and release from 0 to 5"]);
        }
    }

    use super::*;
    use crate::model::{Canvas, Track, TrackKind};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn secs(s: f64) -> Time {
        Time::try_from_secs(s).unwrap()
    }

    fn key(t: f64, value: f32) -> Keyframe {
        Keyframe { time: secs(t), value, ease: None }
    }

    fn ramp(keys: &[Keyframe]) -> Speed {
        Speed { ramp: Some(Keys::new(keys).unwrap()), ..Speed::default() }
    }

    #[test]
    fn clip_fx_round_trips_and_rejects_unknown_fields() {
        let value = json!({
            "logInput": "apple-log",
            "keyer": {"type": "chroma", "color": "#00b140", "tolerance": 0.25, "softness": 0.08, "spill": 0.6},
            "mask": {"shape": {"type": "polygon", "points": [[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]]}, "feather": 24.0,
                "expand": 0.0, "invert": true, "track": {"at": 2_258_000_000_i64, "x": 0.51, "y": 0.4, "size": 0.08}},
            "secondary": {"qualifier": {"hue": [0.0, 30.0], "saturation": [0.2, 1.0], "luma": [0.0, 1.0], "softness": 0.1, "invert": false},
                "grade": {"sliders": {"exposure": 0.0, "brightness": 0.0, "contrast": 0.0, "highlights": 0.0, "shadows": 0.0,
                    "temperature": 0.0, "tint": 0.0, "saturation": -100.0, "vibrance": 0.0, "gamma": 0.0}}},
            "faceBlur": {"amount": 30.0, "expand": 1.3, "style": "pixelate"},
            "pin": {"clip": "cam-3", "point": {"at": 0, "x": 0.62, "y": 0.33, "size": 0.06}, "offset": [0.0, -80.0]}
        });
        let fx: ClipFx = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(fx.log_input, Some(LogInput::AppleLog));
        assert_eq!(fx.face_blur.unwrap().style, FaceBlurStyle::Pixelate);
        assert_eq!(serde_json::to_value(&fx).unwrap(), value);

        for bad in [
            json!({"keyer": {"type": "chroma", "color": "#000", "tolerance": 0.2, "future": 1}}),
            json!({"keyer": {"type": "garbage", "color": "#000"}}),
            json!({"mask": {"shape": {"type": "ellipse", "x": 0, "y": 0, "w": 1, "h": 1, "future": 1}}}),
            json!({"glow": {"color": "#fff", "radius": 2, "intensity": 1, "future": 1}}),
            json!({"futureEffect": true}),
        ] {
            let error = serde_json::from_value::<ClipFx>(bad.clone()).unwrap_err().to_string();
            assert!(error.starts_with("unknown field") || error.starts_with("unknown variant"), "{bad}: {error}");
        }
        let audio: AudioFx = serde_json::from_value(json!({"pan": -0.3, "eq": [{"kind": "highPass", "freq": 80.0}],
            "deEsser": {"amount": 0.5}, "volumeKeyframes": [{"time": 0, "value": 100.0}]})).unwrap();
        assert_eq!(audio.eq.as_slice()[0].q, std::f64::consts::FRAC_1_SQRT_2);
        assert_eq!(audio.de_esser.unwrap().freq, 6500.0);
        assert!(serde_json::from_value::<AudioFx>(json!({"eq": vec![json!({"kind": "peak", "freq": 1.0}); 5]})).is_err());
        assert_eq!(serde_json::to_value(AudioFx::NONE).unwrap(), json!({}));
    }

    #[test]
    fn an_easing_on_a_speed_or_volume_key_is_refused_and_effect_ranges_are_checked() {
        let eased = [Keyframe { ease: Some(crate::model::Easing::BackOut), ..key(0.0, 1.0) }];
        let (mut speed, mut audio) = (Vec::new(), Vec::new());
        speed_problems(&Speed { source_end: Some(secs(1.0)), ..ramp(&eased) }, true, secs(1.0), &mut speed);
        audio_problems(&AudioFx { volume_keyframes: Some(Keys::new(&eased).unwrap()), ..AudioFx::NONE }, &mut audio);
        assert_eq!((speed, audio), (vec!["speed keys change linearly and take no easing"], vec!["volumeKeyframes change linearly and take no easing"]));
        for bad in [json!({"echo": {"count": 0, "delay": 0.1}}), json!({"echo": {"count": 3, "delay": 0.0}}), json!({"tilt": {"y": 90.0}}),
            json!({"tilt": {"y": 10.0}, "motionBlur": {"shutter": 0.5}}), json!({"stretch": {"x": 0.0}}), json!({"posterizeTime": {"fps": 0.0}}),
            json!({"shake": {"amount": -1.0}}), json!({"mask": {"shape": {"type": "polygon", "points": [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]},
                "path": [{"time": 0, "points": [[0.0, 0.0], [1.0, 0.0]]}]}})] {
            let mut out = Vec::new();
            look_problems(&serde_json::from_value(bad.clone()).unwrap(), false, &mut out);
            assert_eq!(out.len(), 1, "{bad}: {out:?}");
        }
    }

    #[test]
    fn ramp_offsets_match_the_integral_and_constant_speed() {
        let slowing = ramp(&[key(0.0, 1.0), key(1.0, 0.0)]);
        assert_eq!(slowing.source_offset(secs(0.5)), secs(0.375));
        assert_eq!(slowing.source_offset(secs(1.0)), secs(0.5));
        assert_eq!(slowing.source_offset(secs(3.0)), secs(0.5));
        assert_eq!(slowing.mean_rate(secs(1.0)), 0.5);

        let constant = Speed { rate: 2.0, ..Speed::default() };
        for local in [0_i64, 1, 705_600_000, 123_456_789] {
            assert_eq!(constant.source_offset(Time(local)), Time(((local as f64) * 2.0).round() as i64));
        }
        assert_eq!(Speed { rate: 0.62, ..Speed::default() }.source_offset(Time(1000)), Time(620));

        let hold = ramp(&[key(0.5, 2.0), key(1.0, 2.0), key(1.0, 0.0), key(1.5, 0.0), key(1.5, 1.0)]);
        assert_eq!(hold.source_offset(secs(0.25)), secs(0.5));
        assert_eq!(hold.source_offset(secs(1.25)), secs(2.0));
        assert_eq!(hold.source_offset(secs(2.0)), secs(2.5));
    }

    #[test]
    fn ramp_inverse_round_trips_and_finds_the_earliest_time() {
        let speed = ramp(&[key(0.0, 0.5), key(2.0, 1.5), key(3.0, 1.5)]);
        for local in [0.0, 0.5, 1.0, 2.0, 2.5, 4.0] {
            assert_eq!(speed.local_at(speed.source_offset(secs(local))), Some(secs(local)), "{local}");
        }
        let held = ramp(&[key(0.0, 1.0), key(1.0, 0.0)]);
        assert_eq!(held.local_at(secs(0.5)), Some(secs(1.0)));
        assert_eq!(held.local_at(secs(0.6)), None);
        assert_eq!(Speed { rate: 2.0, ..Speed::default() }.local_at(secs(3.0)), Some(secs(1.5)));
    }

    #[test]
    fn review_inverse_finds_a_freeze_whose_source_boundary_rounded_up() {
        let speed = ramp(&[
            Keyframe { time: Time::ZERO, value: 0.35, ease: None },
            Keyframe { time: Time(10), value: 0.0, ease: None },
            Keyframe { time: Time(20), value: 0.0, ease: None },
        ]);
        assert_eq!(speed.source_offset(Time(20)), Time(2));
        assert_eq!(speed.local_at(Time(2)), Some(Time(10)));
        assert_eq!(speed.local_at(Time(3)), None);
    }

    #[test]
    fn split_halves_replay_the_unsplit_source_times() {
        let src_in = secs(10.0);
        let duration = secs(4.0);
        let mut whole = ramp(&[key(0.0, 1.0), key(2.0, 0.5), key(4.0, 1.5)]);
        whole.settle(src_in, duration);
        let c = secs(1.0);
        let left = whole.window(Time::ZERO, c);
        let right = whole.window(c, duration - c);
        assert_eq!(left.ramp.unwrap().as_slice(), &[key(0.0, 1.0), key(1.0, 0.75)]);
        assert_eq!(right.ramp.unwrap().as_slice(), &[key(0.0, 0.75), key(1.0, 0.5), key(3.0, 1.5)]);
        let cut = whole.source_offset(c);
        assert_eq!(cut, secs(0.875));
        assert_eq!(left.source_offset(c), cut);
        let right_in = src_in + cut;
        for t in [0.0, 0.5, 1.0, 2.5, 4.0] {
            let at = secs(t);
            let expected = src_in + whole.source_offset(at);
            let actual = if at <= c { src_in + left.source_offset(at) } else { right_in + right.source_offset(at - c) };
            assert_eq!(actual, expected, "{t}");
        }
        assert_eq!(whole.source_end, Some(src_in + secs(3.5)));
        assert_eq!(whole.rate, 0.875);
    }

    #[test]
    fn freeze_holds_one_source_time() {
        let speed = Speed { rate: 2.0, ..Speed::default() };
        let mut frozen = freeze(&speed, secs(1.0), secs(0.5), secs(4.0)).unwrap();
        frozen.settle(Time::ZERO, secs(4.0));
        for t in [1.0, 1.2, 1.5] {
            assert_eq!(frozen.source_offset(secs(t)), secs(2.0), "{t}");
        }
        assert_eq!(frozen.source_offset(secs(2.0)), secs(3.0));
        assert_eq!(frozen.source_end, Some(secs(7.0)));
        assert!(freeze(&speed, secs(4.0), secs(1.0), secs(4.0)).is_err());
    }

    #[test]
    fn review_freeze_checks_key_limit_after_dropping_discarded_tail() {
        let speed = ramp(&(0..16).map(|t| key(f64::from(t), 1.0)).collect::<Vec<_>>());
        let kept = freeze(&speed, secs(1.5), secs(8.0), secs(16.0)).unwrap();
        assert_eq!(kept.source_offset(secs(8.0)), secs(1.5));
        assert_eq!(kept.source_offset(secs(16.0)), secs(8.0));
        assert!(freeze(&speed, secs(1.5), secs(0.25), secs(16.0)).unwrap_err()
            .to_string().contains("more than 16 speed keys"));
    }

    #[test]
    fn constant_guard_refuses_a_ramp() {
        assert_eq!(Speed::default().constant("cam").unwrap(), 1.0);
        let error = ramp(&[key(0.0, 1.0)]).constant("cam").unwrap_err();
        assert_eq!(error.to_string(), "clip cam has a speed ramp; this command needs constant speed");
    }

    fn project(fx: ClipFx) -> Project {
        let look = Look { fx, ..Look::default() };
        serde_json::from_value(json!({
            "id": "p", "name": "P", "canvas": Canvas { width: 320, height: 180, fps: 30, sample_rate: 48_000 },
            "media": {"v": {"name": "v", "path": "v.mov", "type": "video", "width": 320, "height": 180, "duration": "2s", "has_audio": false}},
            "tracks": [Track { unsupported: BTreeMap::new(), id: "t".into(), name: "T".into(), kind: TrackKind::Video, visible: true,
                muted: false, locked: false, solo: false, items: vec![] }],
        })).map(|mut p: Project| {
            p.tracks[0].items.push(serde_json::from_value(json!({"id": "v", "name": "v", "start": 0, "end": "1s", "type": "video",
                "media": "v", "src_in": 0, "audio": null, "look": look})).unwrap());
            p
        }).unwrap()
    }

    #[test]
    fn untouched_projects_save_the_same_bytes_and_effects_set_the_marker() {
        let plain = project(ClipFx::default());
        let bytes = serde_json::to_vec(&crate::model::ProjectFile::new(plain.clone())).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("\"fx\""));
        assert!(!String::from_utf8_lossy(&bytes).contains("required_features"));
        assert_eq!(serde_json::to_vec(&crate::model::ProjectFile::new(Project::from_bytes(&bytes).unwrap())).unwrap(), bytes);
        assert!(!uses_pro_effects(&plain));

        let blurred = project(ClipFx { denoise: Some(Amount { amount: 0.4 }), ..ClipFx::default() });
        assert!(uses_pro_effects(&blurred));
        assert_eq!(crate::model::ProjectFile::new(blurred).required_features, ["pro-effects-v1"]);
    }

    #[test]
    fn review_invalid_picture_fields_are_rejected_by_name() {
        let bad = |fx| project(serde_json::from_value::<ClipFx>(fx).unwrap()).problems().join("\n");
        for (field, fx) in [
            ("mask.expand", json!({"mask":{"shape":{"type":"ellipse","x":0.5,"y":0.5,"w":1,"h":1},"expand":1e100}})),
            ("secondary.qualifier.saturation", json!({"secondary":{"qualifier":{"hue":[0,30],"saturation":[0.8,0.2]}}})),
            ("dropShadow.opacity", json!({"dropShadow":{"color":"#fff","opacity":2,"distance":12,"angle":0,"blur":0}})),
            ("stroke.width", json!({"stroke":{"color":"#fff","width":-3}})),
            ("pin.point.size", json!({"pin":{"clip":"v","point":{"at":0,"x":0.4,"y":0.5,"size":2}}})),
        ] {
            let errors = bad(fx);
            assert!(errors.contains(field), "{field}: {errors:?}");
        }
        let mut p = project(ClipFx::default());
        let Content::Video { look, .. } = &mut p.tracks[0].items[0].content else { panic!() };
        look.fx.lens_correction = Some(Lens { k1: f64::NAN, k2: 0.0 });
        let errors = p.problems();
        assert!(errors.iter().any(|e| e.contains("lensCorrection.k1")), "{errors:?}");
    }

    #[test]
    fn validation_reports_misplaced_and_out_of_range_effects() {
        let mut p = project(ClipFx { corner_pin: Some(CornerPin { corners: [[0.0; 2]; 4] }), motion_blur: Some(MotionBlur { shutter: 2.0 }), ..ClipFx::default() });
        assert_eq!(problems(&p.tracks[0].items[0]), [
            "item v: cornerPin cannot be combined with motionBlur",
            "item v: motionBlur shutter must be in 0..=1",
        ]);
        let Content::Video { speed, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        *speed = Speed { interpolation: Interpolation::Flow, ..ramp(&[key(0.0, 2.0)]) };
        assert_eq!(problems(&p.tracks[0].items[0])[2..], [
            "item v: a speed ramp needs a stored source end".to_string(),
            "item v: interpolation only applies to slowed video".to_string(),
        ]);
    }

    #[test]
    fn audio_tails_and_sweep_validate_by_field_name_and_rebase_on_log_scale() {
        let fx: AudioFx = serde_json::from_value(json!({
            "reverb": {"mix": 0.35, "decay": 1.8},
            "delay": {"time": 0.25, "feedback": 0.4, "mix": 0.3},
            "lowPassKeyframes": [{"time": 0, "value": 200.0}, {"time": 1_411_200_000_i64, "value": 20_000.0}]
        })).unwrap();
        assert_eq!(fx.reverb, Some(Reverb { mix: 0.35, decay: 1.8, pre_delay: 0.0 }));
        let serialized = serde_json::to_value(fx).unwrap();
        assert!(serialized["reverb"].get("preDelay").is_none());
        let mut ok = Vec::new();
        audio_problems(&fx, &mut ok);
        assert!(ok.is_empty(), "{ok:?}");

        for (field, bad) in [
            ("reverb.mix", json!({"reverb": {"mix": 1.5, "decay": 1.0}})),
            ("reverb.decay", json!({"reverb": {"mix": 0.3, "decay": 0.05}})),
            ("reverb.decay", json!({"reverb": {"mix": 0.3, "decay": 9.0}})),
            ("reverb.preDelay", json!({"reverb": {"mix": 0.3, "decay": 1.0, "preDelay": 0.8}})),
            ("delay.time", json!({"delay": {"time": 0.0, "feedback": 0.4, "mix": 0.3}})),
            ("delay.feedback", json!({"delay": {"time": 0.25, "feedback": 0.99, "mix": 0.3}})),
            ("delay.mix", json!({"delay": {"time": 0.25, "feedback": 0.4, "mix": -0.1}})),
            ("lowPassKeyframes", json!({"lowPassKeyframes": [{"time": 0, "value": 10.0}]})),
            ("lowPassKeyframes", json!({"lowPassKeyframes": [{"time": 0, "value": 25000.0}]})),
            ("lowPassKeyframes", json!({"lowPassKeyframes": [{"time": 0, "value": 400.0, "ease": "linear"}]})),
        ] {
            let mut out = Vec::new();
            audio_problems(&serde_json::from_value(bad.clone()).unwrap(), &mut out);
            assert!(out.iter().any(|e| e.contains(field)), "{field} missing in {out:?} for {bad}");
        }

        // Split and trim rebase lowPassKeyframes on a log scale with no jump at the cut.
        let mut gain = Gain::UNITY;
        gain.fx.low_pass_keyframes = Some(Keys::new(&[key(0.0, 200.0), key(2.0, 20_000.0)]).unwrap());
        let left = gain.window(Time::ZERO, secs(1.0));
        let right = gain.window(secs(1.0), secs(1.0));
        let lk = left.fx.low_pass_keyframes.unwrap();
        let rk = right.fx.low_pass_keyframes.unwrap();
        assert!((lk.as_slice()[1].value - 2000.0).abs() < 0.01, "{:?}", lk.as_slice());
        assert!((rk.as_slice()[0].value - 2000.0).abs() < 0.01, "{:?}", rk.as_slice());
        for t in [0.0, 0.25, 0.75, 1.0, 1.25, 1.75, 2.0] {
            let whole = gain.fx.low_pass_keyframes.unwrap().eval_log(secs(t)).unwrap();
            let part = if t <= 1.0 { lk.eval_log(secs(t)).unwrap() } else { rk.eval_log(secs(t - 1.0)).unwrap() };
            assert!((whole - part).abs() / whole < 1e-5, "at {t}s: {whole} vs {part}");
        }
        // Extending left holds the leading frequency until the shifted first key.
        let extended = gain.window(secs(-0.5), secs(2.5));
        let ek = extended.fx.low_pass_keyframes.unwrap();
        assert_eq!(ek.as_slice()[0].time, secs(0.5));
        assert!((ek.eval_log(secs(0.0)).unwrap() - 200.0).abs() < 1e-4);
    }

    #[test]
    fn audio_tails_tsx_round_trips_and_rejects_bad_values_by_field_name() {
        let mut p = project(ClipFx::default());
        p.media.insert("a".into(), serde_json::from_value(json!({"name": "a.wav", "path": "a.wav", "type": "audio", "duration": "4s"})).unwrap());
        let mut gain = Gain::UNITY;
        gain.fx = AudioFx {
            reverb: Some(Reverb { mix: 0.4, decay: 2.2, pre_delay: 0.03 }),
            delay: Some(Delay { time: 0.3, feedback: 0.45, mix: 0.25 }),
            low_pass_keyframes: Some(Keys::new(&[key(0.0, 350.0), key(1.0, 16_000.0)]).unwrap()),
            ..AudioFx::NONE
        };
        p.tracks[0].kind = TrackKind::Audio;
        p.tracks[0].items = vec![serde_json::from_value(json!({
            "id": "a", "name": "a", "start": 0, "end": "2s", "type": "audio", "media": "a", "src_in": 0, "gain": gain
        })).unwrap()];
        let source = crate::tsx::print(&p, "r");
        for needle in ["reverb={{", "delay={{", "lowPassKeyframes={[", "\"preDelay\":0.03"] {
            assert!(source.contains(needle), "{needle} missing from\n{source}");
        }
        let applied = crate::tsx::apply(Some(&p), &p, &source, std::path::Path::new("."), true).unwrap();
        assert_eq!(applied.project, p);

        for (field, snippet) in [
            ("reverb.decay", r#"reverb={{mix:0.4,decay:12}}"#),
            ("delay.feedback", r#"delay={{time:0.25,feedback:0.99,mix:0.3}}"#),
            ("lowPassKeyframes", r#"lowPassKeyframes={[{time:0,value:5}]}"#),
        ] {
            let bad = format!(r#"<timeline><track name="T" kind="audio"><audio id="a" src="a" start={{0}} end={{2}} {snippet} /></track></timeline>"#);
            let err = format!("{:#}", crate::tsx::apply(Some(&p), &p, &bad, std::path::Path::new("."), true).unwrap_err());
            assert!(err.contains(field), "{field} missing in {err}");
        }
    }
}

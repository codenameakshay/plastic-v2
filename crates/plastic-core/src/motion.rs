use crate::model::{Content, Crop, Easing, Item, KeyProp, KeyframeTrack, Look, Repeat, Speed, TextAnimation, TextStyle, Transition};
use crate::time::Time;

pub fn ease(e: Easing, u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    match e {
        Easing::Linear => u,
        Easing::EqualPower => (u * std::f32::consts::FRAC_PI_2).sin(),
        Easing::EaseIn => u * u,
        Easing::EaseOut => 1.0 - (1.0 - u) * (1.0 - u),
        Easing::EaseInOut if u < 0.5 => 2.0 * u * u,
        Easing::EaseInOut => 1.0 - (-2.0 * u + 2.0).powi(2) / 2.0,
        _ if u <= 0.0 => 0.0,
        _ if u >= 1.0 => 1.0,
        Easing::Hold => 0.0,
        Easing::ExpoIn => 2f32.powf(10.0 * u - 10.0),
        Easing::ExpoOut => 1.0 - 2f32.powf(-10.0 * u),
        Easing::ExpoInOut if u < 0.5 => 2f32.powf(20.0 * u - 10.0) / 2.0,
        Easing::ExpoInOut => 1.0 - 2f32.powf(10.0 - 20.0 * u) / 2.0,
        Easing::BackIn => u * u * (2.70158 * u - 1.70158),
        Easing::BackOut => 1.0 - ease(Easing::BackIn, 1.0 - u),
        Easing::ElasticOut => 1.0 + 2f32.powf(-10.0 * u) * ((10.0 * u - 0.75) * std::f32::consts::TAU / 3.0).sin(),
        Easing::BounceOut => {
            let (n, d) = (7.5625, 2.75);
            let (shift, floor) = match u * d {
                x if x < 1.0 => (0.0, 0.0),
                x if x < 2.0 => (1.5, 0.75),
                x if x < 2.5 => (2.25, 0.9375),
                _ => (2.625, 0.984_375),
            };
            n * (u - shift / d).powi(2) + floor
        }
        Easing::CubicBezier(points) => {
            let [x1, y1, x2, y2] = points.map(|v| f32::from(v) / 1000.0);
            let at = |a: f32, b: f32, s: f32| 3.0 * (1.0 - s) * s * ((1.0 - s) * a + s * b) + s * s * s;
            // x(s) never decreases for control x in 0..=1, so bisection always converges.
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..24 {
                let mid = (lo + hi) / 2.0;
                if at(x1, x2, mid) < u { lo = mid } else { hi = mid }
            }
            at(y1, y2, (lo + hi) / 2.0)
        }
    }
}

/// Where `local` falls in the keys of a looping track.
fn looped(repeat: Repeat, first: Time, last: Time, local: Time) -> Time {
    let span = (last - first).0;
    if span <= 0 || local <= last {
        return local;
    }
    let past = (local - first).0;
    let (turn, at) = (past / span, past % span);
    first + Time(if repeat == Repeat::PingPong && turn % 2 == 1 { span - at } else { at })
}

/// Holds the first and last values outside the keyframe range, unless the track loops.
pub fn keyframe_value(track: &KeyframeTrack, local: Time) -> Option<f32> {
    let mut sorted;
    let keys = if track.keyframes.is_sorted_by_key(|k| k.time) {
        &track.keyframes
    } else {
        sorted = track.keyframes.clone();
        sorted.sort_by_key(|k| k.time);
        &sorted
    };
    let first = keys.first()?;
    let last = keys.last()?;
    let local = track.repeat.map_or(local, |repeat| looped(repeat, first.time, last.time, local));
    if local <= first.time {
        return Some(first.value);
    }
    if local >= last.time {
        return Some(last.value);
    }
    let i = keys.partition_point(|k| k.time <= local).checked_sub(1)?;
    let (a, b) = (*keys.get(i)?, *keys.get(i + 1)?);
    let u = ((local - a.time).0 as f64 / (b.time - a.time).0 as f64) as f32;
    let value = a.value + (b.value - a.value) * ease(track.ease_from(&a), u);
    // Overshoot may pass a limit that both keys respect: no mirrored picture, no negative blur.
    let (min, max) = match track.property {
        KeyProp::X | KeyProp::Y | KeyProp::Rotation | KeyProp::MaskX | KeyProp::MaskY
        | KeyProp::MaskExpand | KeyProp::TiltX | KeyProp::TiltY => return Some(value),
        property if property.corner().is_some() => return Some(value),
        KeyProp::Opacity | KeyProp::ShadowOpacity => (0.0, 1.0),
        _ => (0.0, f32::INFINITY),
    };
    Some(value.clamp(a.value.min(b.value).min(min), a.value.max(b.value).max(max)))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Animated {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub rotation: f32,
    pub opacity: f32,
    pub blur: f32,
    pub radius: f32,
    pub crop: Crop,
    /// Width and height factors on top of `scale`.
    pub stretch: [f32; 2],
}

/// Offset x, y (design pixels) and rotation (degrees) of a shake. It depends only on the clock and the
/// seed, so any frame renders alone and every render matches.
fn shaken(shake: &crate::fx::Shake, local: Time) -> [f32; 3] {
    let t = local.secs() + shake.offset;
    let strength = if shake.decay > 0.0 { (1.0 - t / shake.decay).clamp(0.0, 1.0).powi(2) } else { 1.0 };
    let at = t * shake.frequency;
    let noise = |lane: f64| {
        let (i, u) = (at.floor(), at - at.floor());
        let value = |i: f64| hash(i * 12.9898 + lane * 78.233 + shake.seed * 37.719) * 2.0 - 1.0;
        value(i) + (value(i + 1.0) - value(i)) * u * u * (3.0 - 2.0 * u)
    };
    [shake.amount * noise(1.0), shake.amount * noise(2.0), shake.rotation * noise(3.0)].map(|v| (v * strength) as f32)
}

/// x and y are design pixels; the caller applies canvasH/1080.
pub fn animate(look: &Look, local: Time) -> Animated {
    let resolve = |p: KeyProp, fallback: f32| -> f32 {
        look.keyframes
            .iter()
            .find(|t| t.property == p)
            .and_then(|t| keyframe_value(t, local))
            .unwrap_or(fallback)
    };
    let edge = |p, fixed: f32| match resolve(p, fixed) { v if v == fixed => v, v => v.clamp(0.0, 100.0) };
    let stretch = look.fx.stretch.unwrap_or(crate::fx::Stretch { x: 1.0, y: 1.0 });
    let [shake_x, shake_y, shake_turn] = look.fx.shake.map_or([0.0; 3], |shake| shaken(&shake, local));
    Animated {
        x: resolve(KeyProp::X, look.transform.x) + shake_x,
        y: resolve(KeyProp::Y, look.transform.y) + shake_y,
        scale: resolve(KeyProp::Scale, look.transform.scale),
        rotation: resolve(KeyProp::Rotation, look.transform.rotation) + shake_turn,
        crop: Crop {
            left: edge(KeyProp::CropLeft, look.crop.left),
            top: edge(KeyProp::CropTop, look.crop.top),
            right: edge(KeyProp::CropRight, look.crop.right),
            bottom: edge(KeyProp::CropBottom, look.crop.bottom),
        },
        // Never exactly 0, which has no inverse: a flip passes through it.
        stretch: [(KeyProp::ScaleX, stretch.x), (KeyProp::ScaleY, stretch.y)].map(|(p, value)| {
            let v = resolve(p, value as f32);
            if v.abs() < 0.001 { 0.001 } else { v }
        }),
        opacity: resolve(KeyProp::Opacity, look.opacity),
        blur: resolve(KeyProp::GaussianBlur, look.blur).clamp(0.0, 50.0),
        radius: resolve(KeyProp::BorderRadius, look.radius_px).clamp(0.0, 500.0),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionFx {
    pub opacity: f32,
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    pub crop: Option<Crop>,
    pub rotation: f32,
    pub exposure: Option<f32>,
    pub temperature: Option<f32>,
    pub tint: Option<f32>,
    pub contrast: Option<f32>,
    pub saturation: Option<f32>,
    pub gamma: Option<f32>,
    pub shader: u32,
    pub shader_progress: f32,
    pub shader_invert: bool,
}

impl TransitionFx {
    pub const NONE: TransitionFx = TransitionFx {
        opacity: 1.0,
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        crop: None,
        rotation: 0.0,
        exposure: None,
        temperature: None,
        tint: None,
        contrast: None,
        saturation: None,
        gamma: None,
        shader: 0,
        shader_progress: 0.0,
        shader_invert: false,
    };
}

/// Every transition the renderer draws. `push`, `wipe` and `whip-pan` also take a direction suffix.
pub const TRANSITIONS: [&str; 25] = [
    "fade", "dissolve", "fly", "push", "wipe", "zoom", "cross-zoom", "light-leak", "film-burn", "chromatic-aberration",
    "ink-bleed", "radial-wipe", "glitch", "mask-glitch", "morph-cut", "whip-pan", "spin", "flash", "iris", "clock-wipe",
    "blinds", "pixelate", "luma-wipe", "ripple", "page-curl",
];
pub const TEXT_ANIMATIONS: [&str; 22] = [
    "none", "typewriter", "fade", "blur", "rise", "drop", "slide-left", "slide-right", "settle-up", "settle-down", "zoom-in",
    "zoom-out", "pop", "focus-pop", "rotate-in", "glitch", "bounce", "per-word", "tracking-in",
    "per-letter", "wave", "scramble",
];

fn known_transition(preset: &str) -> bool {
    let base = ["-left", "-right", "-up", "-down"].iter().find_map(|end| preset.strip_suffix(end))
        .filter(|base| matches!(*base, "push" | "wipe" | "whip-pan"));
    preset == "scale" || TRANSITIONS.contains(&base.unwrap_or(preset))
}

impl Item {
    /// Settings that save but draw nothing, with what to write instead.
    pub fn dead_settings(&self, project: &crate::model::Project) -> Vec<String> {
        if let Content::Shader(shader) = &self.content {
            let missing = shader.layer_ref().filter(|layer| !project.tracks.iter().flat_map(|t| &t.items).any(|i| layer.uses(&i.id) && look_of(&i.content).is_some()));
            return missing.map(|layer| format!("item {}: shader layer {:?} is not a video, image, text or code item, so u_layer is empty", self.id, layer.item)).into_iter().collect();
        }
        let Some(look) = look_of(&self.content) else { return Vec::new() };
        let mut out = Vec::new();
        for (side, transition) in [("transitionIn", &look.transition_in), ("transitionOut", &look.transition_out)] {
            if let Some(tr) = transition.as_ref().filter(|tr| !known_transition(&tr.preset)) {
                out.push(format!("item {}: {side} {:?} does not exist, so it draws a hard cut; use one of {}", self.id, tr.preset, TRANSITIONS.join(", ")));
            }
        }
        out.extend(self.reveals_black(look, project));
        if let Content::Text { style, .. } = &self.content {
            for (side, anim) in [("textAnimation", style.animation.as_ref()), ("textAnimationOut", style.animation_out.as_deref())] {
                let Some(anim) = anim else { continue };
                if !TEXT_ANIMATIONS.contains(&anim.preset.as_str()) {
                    out.push(format!("item {}: {side} {:?} does not exist, so the text does not move; use one of {}", self.id, anim.preset, TEXT_ANIMATIONS.join(", ")));
                }
                if let Some(Err(problem)) = anim.extras.get("easing").and_then(|e| e.as_str()).map(str::parse::<Easing>) {
                    out.push(format!("item {}: {side} {problem}", self.id));
                }
            }
        }
        if let Some(matte) = &look.fx.track_matte {
            let source = project.tracks.iter().flat_map(|t| &t.items).find(|i| matte.uses(&i.id));
            let unseen = source.is_some_and(|i| i.hidden || project.tracks.iter().any(|t| !t.visible && t.items.iter().any(|other| other.id == i.id)));
            match source {
                None => out.push(format!("item {}: trackMatte item {:?} does not exist, so the whole layer shows", self.id, matte.item)),
                Some(i) if matte.uses(&self.id) || look_of(&i.content).is_none_or(|l| l.fx.track_matte.is_some()) =>
                    out.push(format!("item {}: trackMatte needs another video, image, text or code item without a trackMatte of its own, so the whole layer shows", self.id)),
                Some(_) if unseen => out.push(format!("item {}: trackMatte item {:?} is hidden, so the whole layer shows", self.id, matte.item)),
                Some(_) => {}
            }
        }
        out
    }
}

impl Item {
    /// A reveal on a clip that touches the one before it shows black, unless that clip leaves with a transition too.
    fn reveals_black(&self, look: &Look, project: &crate::model::Project) -> Option<String> {
        let tr = look.transition_in.as_ref()?;
        let base = tr.preset.split('-').next()?;
        let reveals = matches!(tr.preset.as_str(), "dissolve" | "fly" | "cross-zoom" | "light-leak" | "film-burn" | "chromatic-aberration"
            | "ink-bleed" | "radial-wipe" | "glitch" | "mask-glitch" | "iris" | "clock-wipe" | "blinds" | "luma-wipe" | "ripple" | "page-curl") || matches!(base, "push" | "wipe");
        let track = project.tracks.iter().find(|t| t.items.iter().any(|i| i.id == self.id))?;
        let previous = track.items.iter().find(|i| i.id != self.id && !i.hidden && (i.end - self.start).0.abs() <= Time::from_millis(1).0)?;
        // Anything drawn under the clip shows instead of black, and that can be the intent.
        let covered = project.tracks.iter().skip_while(|t| t.id != track.id).skip(1).filter(|t| t.visible)
            .flat_map(|t| &t.items).any(|i| look_of(&i.content).is_some() && i.start <= self.start && i.end > self.start);
        (reveals && !covered && !has_transition_out(previous)).then(|| {
            let seconds = duration_of(tr).secs();
            format!("item {}: {:?} starts from black here, because the clip before it ({}) has no transitionOut; to blend the two shots add transitionOut={{{{presetId:{:?},duration:{seconds}}}}} to {}",
                self.id, tr.preset, previous.id, tr.preset, previous.id)
        })
    }
}

pub fn default_duration(preset: &str) -> f32 {
    match preset {
        "dissolve" | "light-leak" | "film-burn" => 0.6,
        "chromatic-aberration" => 0.4,
        "ink-bleed" => 0.7,
        "glitch" => 0.35,
        "mask-glitch" => 0.22,
        "flash" | "whip-pan" | "whip-pan-left" | "whip-pan-right" | "whip-pan-up" | "whip-pan-down" => 0.3,
        _ => 0.5,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Dir {
    Left,
    Right,
    Top,
    Bottom,
}

/// The override wins, then the `-left`/`-up` suffix of the preset, then the preset's own default.
fn direction(preset: &str, over: Option<&str>) -> Dir {
    let named = |name: &str| -> Option<Dir> {
        match name {
            "left" => Some(Dir::Left),
            "right" => Some(Dir::Right),
            "top" | "up" => Some(Dir::Top),
            "bottom" | "down" => Some(Dir::Bottom),
            _ => None,
        }
    };
    over.and_then(named)
        .or_else(|| preset.rsplit_once('-').and_then(|(_, d)| named(d)))
        .unwrap_or(if preset == "fly" { Dir::Bottom } else { Dir::Left })
}

/// Output-px offset for a slide: `horizontal` and `vertical` are the amounts along each axis.
fn slide(dir: Dir, horizontal: f32, vertical: f32) -> (f32, f32) {
    match dir {
        Dir::Left => (horizontal, 0.0),
        Dir::Right => (-horizontal, 0.0),
        Dir::Top => (0.0, vertical),
        Dir::Bottom => (0.0, -vertical),
    }
}

fn duration_of(tr: &Transition) -> Time {
    tr.duration.unwrap_or_else(|| Time::from_secs_ms(f64::from(default_duration(&tr.preset))))
}

fn easing_of(tr: &Transition) -> Easing {
    tr.easing.unwrap_or(if matches!(tr.preset.as_str(), "glitch" | "mask-glitch") {
        Easing::Linear
    } else {
        Easing::EaseInOut
    })
}

/// Linear progress through `[from, from + d)`, or None outside that window.
fn progress(t: Time, from: Time, d: Time) -> Option<f32> {
    if d <= Time::ZERO || t < from || t >= from + d {
        return None;
    }
    Some(((t - from).0 as f64 / d.0 as f64) as f32)
}

/// `e` is the eased progress with direction already applied (out: 1 - s); `c` is the linear progress.
fn effect(tr: &Transition, incoming: bool, e: f32, c: f32, w: f32, h: f32) -> TransitionFx {
    let b = 4.0 * c * (1.0 - c);
    let sign = if incoming { 1.0 } else { -1.0 };
    let dir = direction(&tr.preset, tr.direction.as_deref());
    let mut fx = TransitionFx::NONE;
    match tr.preset.as_str() {
        "fade" => fx.opacity = (2.0 * e - 1.0).max(0.0),
        "dissolve" => fx.opacity = if incoming { e } else { 1.0 },
        "fly" => {
            fx.opacity = e;
            let s = sign * 50.0 * (1.0 - e);
            (fx.dx, fx.dy) = slide(dir, s, s);
        }
        "push" | "push-left" | "push-right" | "push-up" | "push-down" => {
            let m = sign * (1.0 - e);
            (fx.dx, fx.dy) = slide(dir, w * m, h * m);
        }
        "wipe" | "wipe-left" | "wipe-right" | "wipe-up" | "wipe-down" => {
            let mut crop = Crop::default();
            let edge: &mut f32 = match (dir, incoming) {
                (Dir::Left, true) | (Dir::Right, false) => &mut crop.left,
                (Dir::Left, false) | (Dir::Right, true) => &mut crop.right,
                (Dir::Top, true) | (Dir::Bottom, false) => &mut crop.top,
                (Dir::Top, false) | (Dir::Bottom, true) => &mut crop.bottom,
            };
            *edge = (1.0 - e) * 100.0;
            fx.crop = Some(crop);
        }
        "zoom" | "scale" => {
            if incoming {
                fx.scale = 1.3 - 0.3 * e;
            }
        }
        "cross-zoom" => {
            fx.opacity = e;
            fx.scale = if incoming { 2.5 - 1.5 * e } else { 1.0 + 1.5 * (1.0 - e) };
            fx.exposure = Some(0.3 * b);
        }
        "light-leak" => {
            let g = 4.0 * e * (1.0 - e);
            fx.opacity = e.max(0.3);
            fx.exposure = Some(1.5 * g);
            fx.temperature = Some(40.0 * g);
        }
        "film-burn" => {
            fx.exposure = Some(0.95 * b);
            fx.temperature = Some(48.0 * b);
            fx.tint = Some(12.0 * b);
            fx.shader = 1;
            fx.shader_progress = e;
        }
        "chromatic-aberration" => {
            fx.opacity = e;
            fx.shader = 2;
            fx.shader_progress = e;
        }
        "ink-bleed" => {
            fx.shader = 3;
            fx.shader_progress = ease(easing_of(tr), c);
            fx.shader_invert = !incoming;
        }
        "radial-wipe" => {
            fx.shader = 4;
            fx.shader_progress = e;
        }
        "glitch" => {
            let s = ease(easing_of(tr), c);
            let pulse = |center: f32, width: f32| (-((s - center) / width).powi(2)).exp();
            let strength = (0.8 * pulse(0.18, 0.075) + pulse(0.5, 0.16) + 0.8 * pulse(0.82, 0.075)).min(1.0);
            let tick = (c * 24.0).floor();
            let x_sign = ((tick + 1.7) * 1.63).sin().signum();
            let y_sign = ((tick + 2.9) * 1.93).sin().signum();
            let flicker = if tick as i64 % 3 == 0 { -1.0 } else { 1.0 };
            fx.dx = x_sign * strength * 1.6;
            fx.dy = y_sign * strength * 0.8;
            fx.scale = 1.0 + strength * 0.004 * x_sign;
            fx.rotation = strength * 0.12 * y_sign;
            fx.opacity = if incoming { (smoothstep(0.58, 1.0, e) + flicker * strength * 0.025).clamp(0.0, 1.0) } else { 1.0 };
            fx.contrast = Some(8.0 + 14.0 * strength);
            fx.saturation = Some(-8.0 - 16.0 * strength);
            fx.exposure = Some(0.03 * flicker * strength);
            fx.tint = Some(6.0 * flicker * strength);
            fx.temperature = Some(4.0 * x_sign * strength);
            fx.gamma = Some(1.0 - 0.025 * strength);
            fx.shader = 5;
            fx.shader_progress = s;
        }
        "spin" => {
            fx.rotation = sign * 100.0 * (1.0 - e);
            fx.scale = 1.0 + 1.4 * (1.0 - e).clamp(0.0, 1.0);
        }
        "flash" => fx.exposure = Some(4.0 * (1.0 - e).clamp(0.0, 1.0).powi(4)),
        "iris" | "clock-wipe" | "blinds" => {
            fx.shader = match tr.preset.as_str() { "iris" => 7, "clock-wipe" => 8, _ => 9 };
            // The outgoing side draws exactly what the incoming side does not cover yet.
            fx.shader_progress = if incoming { e } else { 1.0 - e };
            fx.shader_invert = !incoming;
        }
        "pixelate" => {
            fx.shader = 10;
            fx.shader_progress = e;
        }
        // The new shot fills in from its brightest parts, over the old one.
        "luma-wipe" if incoming => {
            fx.shader = 13;
            fx.shader_progress = e;
        }
        "ripple" => {
            fx.opacity = if incoming { e } else { 1.0 };
            fx.shader = 14;
            fx.shader_progress = e;
        }
        // Both sides work out the same curl: the old shot draws the page, the new one the uncovered part.
        "page-curl" => {
            fx.shader = 15;
            fx.shader_progress = if incoming { e } else { 1.0 - e };
            fx.shader_invert = !incoming;
        }
        "whip-pan" | "whip-pan-left" | "whip-pan-right" | "whip-pan-up" | "whip-pan-down" => {
            fx.shader = match dir { Dir::Left | Dir::Right => 11, Dir::Top | Dir::Bottom => 12 };
            fx.shader_progress = e;
            fx.shader_invert = matches!(dir, Dir::Right | Dir::Bottom) == incoming;
        }
        "mask-glitch" if incoming => {
            // The new shot breaks in block by block over the old one.
            fx.shader = 6;
            fx.shader_progress = c;
        }
        _ => {}
    }
    // An easing that overshoots must not draw more than opaque or crop less than nothing.
    fx.opacity = fx.opacity.clamp(0.0, 1.0);
    if let Some(c) = &mut fx.crop {
        for edge in [&mut c.left, &mut c.top, &mut c.right, &mut c.bottom] {
            *edge = edge.clamp(0.0, 100.0);
        }
    }
    fx
}

fn smoothstep(lo: f32, hi: f32, value: f32) -> f32 {
    let t = ((value - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Transition effect at timeline time `t` for an item spanning `[start, end)`.
/// Where the in and out windows overlap, the out window wins.
pub fn transition(look: &Look, start: Time, end: Time, t: Time, canvas_w: u32, canvas_h: u32) -> TransitionFx {
    if t < start || t >= end {
        return TransitionFx::NONE;
    }
    let (w, h) = (canvas_w as f32, canvas_h as f32);
    if let Some(tr) = &look.transition_out {
        let d = duration_of(tr);
        if let Some(c) = progress(t, end - d, d) {
            let e = 1.0 - ease(easing_of(tr), c);
            return effect(tr, false, e, c, w, h);
        }
    }
    if let Some(tr) = &look.transition_in {
        let d = duration_of(tr);
        if let Some(c) = progress(t, start, d) {
            return effect(tr, true, ease(easing_of(tr), c), c, w, h);
        }
    }
    TransitionFx::NONE
}

/// Cuts an item's motion to the local window `[from, from + len)` that one piece of it plays, so a
/// cut never restarts or jumps an animation. Entrances stay with the first piece and exits with the last.
pub fn window(content: &mut Content, from: Time, len: Time, first: bool, last: bool) {
    if let Content::Text { style, .. } = content {
        if !first { style.animation = None; }
        if !last { style.animation_out = None; }
    }
    if let Content::Shader(shader) = content {
        shader.window(from, len, first, last);
    }
    let (Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. }) = content else {
        return;
    };
    for track in &mut look.keyframes {
        track.window(from, len);
    }
    let secondary = look.fx.secondary.iter_mut().filter_map(|secondary| secondary.window.as_mut());
    for key in look.fx.mask.iter_mut().chain(secondary).flat_map(|mask| &mut mask.path) {
        key.time = key.time - from;
    }
    if let Some(shake) = &mut look.fx.shake {
        shake.offset += from.secs();
    }
    if !first { look.transition_in = None; }
    if !last { look.transition_out = None; }
}

fn look_of(content: &Content) -> Option<&Look> {
    match content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

pub(crate) fn has_transition_out(item: &Item) -> bool {
    look_of(&item.content).is_some_and(|look| look.transition_out.is_some()
        || item.unsupported.get("transitionOut").is_some_and(serde_json::Value::is_object))
}

pub(crate) fn incoming_preroll(item: &Item) -> Option<Time> {
    let look = match &item.content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Text { look, .. } => look,
        _ => return None,
    };
    let duration = match &look.transition_in {
        // These hide the cut inside each clip's own half, so neither side overlaps the other.
        Some(tr) if matches!(tr.preset.as_str(), "glitch" | "spin" | "flash" | "pixelate") || tr.preset.starts_with("whip-pan") => None,
        Some(tr) => tr.duration,
        None => item.unsupported.get("transitionIn")
            .and_then(|value| value.get("duration"))
            .and_then(serde_json::Value::as_f64)
            .and_then(Time::try_from_secs),
    };
    duration.filter(|d| *d > Time::ZERO)
}

/// Pre-roll length for an item that starts right after `prev` ends on the same track.
pub fn preroll(prev: Option<&Item>, item: &Item) -> Option<Time> {
    let duration = incoming_preroll(item)?;
    let prev = prev?;
    if prev.hidden || !has_transition_out(prev) {
        return None;
    }
    if (prev.end - item.start).0.abs() > Time::from_millis(1).0 {
        return None;
    }
    Some(duration)
}

/// 1 µs in flicks (705.6, rounded).
const ONE_MICRO: Time = Time(706);

/// Source time of a media item at timeline time `t`.
pub fn source_time(speed: Speed, src_in: Time, start: Time, end: Time, t: Time) -> Time {
    source_time_with_offset(speed, src_in, start, end, t, ONE_MICRO)
}

pub(crate) fn source_time_with_preroll(speed: Speed, src_in: Time, start: Time, end: Time, t: Time) -> Time {
    if t < start {
        source_clock(speed, src_in, start, end, t, ONE_MICRO).1.max(Time::ZERO)
    } else {
        source_time(speed, src_in, start, end, t)
    }
}

pub fn source_span(speed: Speed, src_in: Time, start: Time, end: Time, span: (Time, Time)) -> (Time, Time) {
    let a = source_time_with_offset(speed, src_in, start, end, span.0, Time::ZERO);
    let b = source_time_with_offset(speed, src_in, start, end, span.1, Time::ZERO);
    if a == b && span.0 < span.1 {
        let at = if !speed.reverse && a > src_in && speed.source_end == Some(a) {
            a - Time(1)
        } else {
            source_time(speed, src_in, start, end, span.0)
        };
        return (at, Time(at.0.saturating_add(1)));
    }
    (a.min(b), a.max(b))
}

fn source_time_with_offset(speed: Speed, src_in: Time, start: Time, end: Time, t: Time, reverse_offset: Time) -> Time {
    let (trim_end, raw) = source_clock(speed, src_in, start, end, t, reverse_offset);
    raw.clamp(src_in.min(trim_end), src_in.max(trim_end))
}

fn source_clock(speed: Speed, src_in: Time, start: Time, end: Time, t: Time, reverse_offset: Time) -> (Time, Time) {
    let trim_end = speed.source_end.unwrap_or_else(|| src_in + speed.source_offset(end - start));
    let raw = if speed.reverse {
        trim_end - speed.source_offset(t - start) - reverse_offset
    } else {
        src_in + speed.source_offset(t - start)
    };
    (trim_end, raw)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextFx {
    pub opacity: f32,
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    pub rotation: f32,
    pub blur: f32,
    pub chars: Option<f32>,
    pub border_progress: Option<f32>,
    /// Extra letter spacing, in font sizes.
    pub tracking: f32,
    pub letters: Option<Letters>,
}

/// Letters that move one after another. `p` is the progress of the whole title.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letters {
    pub wave: bool,
    pub p: f32,
}

impl Letters {
    /// The furthest a letter leaves its line, in font sizes.
    pub const REACH: f32 = 0.45;

    /// Opacity and downward offset (in font sizes) of letter `n` of `total`.
    pub fn at(self, n: usize, total: usize) -> (f32, f32) {
        let place = n as f32 / total.max(1) as f32;
        let p = self.p.clamp(0.0, 1.0);
        if self.wave {
            let shown = ((p - place * 0.3) / 0.15).clamp(0.0, 1.0);
            let swing = (std::f32::consts::TAU * (p * 2.0 - n as f32 * 0.12)).sin();
            return (shown, -0.3 * (1.0 - smoothstep(0.5, 1.0, p)) * swing);
        }
        let left = 1.0 - ((p - place * 0.6) / 0.4).clamp(0.0, 1.0);
        (1.0 - left * left, Self::REACH * left * left * left)
    }
}

impl TextFx {
    /// The style this frame is painted with.
    pub fn style<'a>(&self, style: &'a TextStyle) -> std::borrow::Cow<'a, TextStyle> {
        if self.tracking == 0.0 {
            return std::borrow::Cow::Borrowed(style);
        }
        std::borrow::Cow::Owned(TextStyle { letter_spacing: style.letter_spacing + self.tracking * style.font_size, ..style.clone() })
    }
}

pub fn glitch_text(text: &str, anim: &TextAnimation, local: Time) -> String {
    if !matches!(anim.preset.as_str(), "glitch" | "scramble") || text.is_empty() {
        return text.to_owned();
    }
    let elapsed = local.secs().max(0.0);
    let begin = f64::from((anim.time + anim.delay).max(0.0));
    let span = f64::from(anim.duration.unwrap_or(0.6).max(0.05));
    let progress = ((elapsed - begin) / span).clamp(0.0, 1.0);
    let progress = text_easing(anim).map_or(progress, |e| f64::from(ease(e, progress as f32)));
    let tick = (elapsed * 26.0).floor();
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#@%&*<>/\\=+-?!{}[]";
    if anim.preset == "scramble" {
        let chars: Vec<char> = text.chars().collect();
        return chars.iter().enumerate().map(|(n, &ch)| {
            if matches!(ch, '\n' | ' ') || progress >= 0.4 + n as f64 / chars.len() as f64 * 0.6 {
                ch
            } else {
                let index = (hash(n as f64 * 31.7 + tick * 11.13) * alphabet.len() as f64).floor() as usize;
                char::from(alphabet[index])
            }
        }).collect();
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let out: Vec<u16> = units.iter().enumerate().map(|(n, &unit)| {
        if matches!(unit, 10 | 32) || progress >= 0.4 + n as f64 / units.len() as f64 * 0.6 {
            unit
        } else {
            let index = (hash(n as f64 * 31.7 + tick * 11.13) * alphabet.len() as f64).floor() as usize;
            u16::from(alphabet[index])
        }
    }).collect();
    String::from_utf16_lossy(&out)
}

fn hash(x: f64) -> f64 {
    let v = x.sin() * 43_758.545_3;
    v - v.floor()
}

fn text_easing(anim: &TextAnimation) -> Option<Easing> {
    anim.extras.get("easing")?.as_str()?.parse().ok()
}

/// Entrance animation at item-local time.
pub fn text_fx(anim: &TextAnimation, local: Time) -> TextFx {
    let te = local.secs().max(0.0) as f32;
    let begin = (anim.time + anim.delay).max(0.0);
    let span = anim.duration.unwrap_or(0.6).max(0.05);
    let progress = ((te - begin) / span).clamp(0.0, 1.0);
    let easing = text_easing(anim);
    let p = easing.map_or(progress, |e| ease(e, progress));
    let inv = 1.0 - p;
    let soft = if easing.is_some() { p } else { 1.0 - inv * inv };
    let smooth = if easing.is_some() { p } else { 1.0 - inv * inv * inv };
    let q = p - 1.0;
    let settle = 1.0 + 2.70158 * q * q * q + 1.70158 * q * q;
    let mut fx = TextFx { opacity: 1.0, dx: 0.0, dy: 0.0, scale: 1.0, rotation: 0.0, blur: 0.0, chars: None, border_progress: (anim.preset != "none").then_some(smooth), tracking: 0.0, letters: None };
    match anim.preset.as_str() {
        "typewriter" | "per-word" => fx.chars = Some(p),
        "per-letter" | "wave" => fx.letters = Some(Letters { wave: anim.preset == "wave", p }),
        "bounce" => {
            fx.opacity = (progress * 5.0).min(1.0);
            fx.dy = -160.0 * (1.0 - ease(easing.unwrap_or(Easing::BounceOut), progress));
        }
        "tracking-in" => {
            fx.opacity = soft.clamp(0.0, 1.0);
            fx.tracking = 0.6 * (1.0 - if easing.is_some() { p } else { ease(Easing::ExpoOut, progress) });
        }
        "fade" => fx.opacity = soft,
        "blur" => {
            fx.opacity = soft;
            fx.scale = 0.985 + 0.015 * soft;
            fx.blur = 8.0 * (1.0 - smooth);
        }
        "rise" => {
            fx.opacity = p;
            fx.dy = 48.0 * (1.0 - p);
        }
        "drop" => {
            fx.opacity = p;
            fx.dy = -48.0 * (1.0 - p);
        }
        "slide-left" => {
            fx.opacity = p;
            fx.dx = -48.0 * (1.0 - p);
        }
        "slide-right" => {
            fx.opacity = p;
            fx.dx = 48.0 * (1.0 - p);
        }
        "settle-up" => {
            fx.opacity = soft;
            fx.dy = 28.0 * (1.0 - settle);
            fx.scale = 0.98 + 0.02 * settle;
        }
        "settle-down" => {
            fx.opacity = soft;
            fx.dy = -28.0 * (1.0 - settle);
            fx.scale = 0.98 + 0.02 * settle;
        }
        "zoom-in" => {
            fx.opacity = p;
            fx.scale = 0.75 + 0.25 * smooth;
        }
        "zoom-out" => {
            fx.opacity = p;
            fx.scale = 1.25 - 0.25 * smooth;
        }
        "pop" => {
            fx.opacity = p;
            fx.scale = 0.6 + 0.4 * settle;
        }
        "focus-pop" => {
            fx.opacity = soft;
            fx.scale = 0.88 + 0.12 * settle;
            fx.blur = 8.0 * (1.0 - soft);
        }
        "rotate-in" => {
            fx.opacity = p;
            fx.rotation = -18.0 * (1.0 - smooth);
        }
        "glitch" => {
            let seed = f64::from((te * 30.0).floor()) * 7.13;
            fx.dx = (hash(seed) as f32 - 0.5) * 5.0 * (1.0 - p);
        }
        _ => {}
    }
    fx.opacity = fx.opacity.clamp(0.0, 1.0);
    fx
}

/// The part of `text` shown when its words appear one by one: `p` of them, on whole words.
fn word_chars(text: &str, p: f32) -> f32 {
    let (mut ends, mut at, mut inside) = (Vec::new(), 0, false);
    for c in text.chars() {
        if inside && c.is_whitespace() { ends.push(at); }
        inside = !c.is_whitespace();
        at += 1;
    }
    if inside { ends.push(at); }
    let shown = (ends.len() as f32 * p.clamp(0.0, 1.0)).floor() as usize;
    // Half a character past the word, so the painter's rounding cannot drop its last letter.
    shown.checked_sub(1).map_or(0.0, |last| ((ends[last] as f32 + 0.5) / at as f32).min(1.0))
}

/// Text and its paint/transform effects for one frame. The exit clock is the
/// time remaining to the out-point; a delay leaves the title out at the tail.
pub fn text_frame(text: &str, style: &TextStyle, local: Time, duration: Time) -> (String, Option<TextFx>) {
    let mut shown = text.to_owned();
    let mut fx: Option<TextFx> = None;
    for (anim, clock) in [
        (style.animation.as_ref(), local),
        (style.animation_out.as_deref(), (duration - local).max(Time::ZERO)),
    ] {
        let Some(anim) = anim else { continue };
        shown = glitch_text(&shown, anim, clock);
        let mut next = text_fx(anim, clock);
        if anim.preset == "per-word" { next.chars = next.chars.map(|p| word_chars(&shown, p)); }
        let min = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        fx = Some(match fx {
            None => next,
            Some(current) => TextFx {
                opacity: current.opacity * next.opacity,
                dx: current.dx + next.dx,
                dy: current.dy + next.dy,
                scale: current.scale * next.scale,
                rotation: current.rotation + next.rotation,
                blur: current.blur.max(next.blur),
                chars: min(current.chars, next.chars),
                border_progress: min(current.border_progress, next.border_progress),
                tracking: current.tracking + next.tracking,
                // Entrance and exit share one letter move: the one that is less finished.
                letters: match (current.letters, next.letters) {
                    (Some(a), Some(b)) => Some(if b.p < a.p { b } else { a }),
                    (a, b) => a.or(b),
                },
            },
        });
    }
    (shown, fx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Keyframe, Transform};
    use std::collections::BTreeMap;

    fn kf(ms: i64, value: f32) -> Keyframe {
        Keyframe { time: Time::from_millis(ms), value, ease: None }
    }

    fn track(property: KeyProp, keyframes: Vec<Keyframe>, ease_in_out: bool) -> KeyframeTrack {
        KeyframeTrack { property, keyframes, ease_in_out, repeat: None }
    }

    fn tr(preset: &str, duration_ms: Option<i64>, easing: Option<Easing>) -> Transition {
        Transition { preset: preset.into(), duration: duration_ms.map(Time::from_millis), direction: None, easing }
    }

    fn image(start_ms: i64, end_ms: i64, look: Look) -> Item {
        Item {
            id: "i".into(),
            name: "i".into(),
            start: Time::from_millis(start_ms),
            end: Time::from_millis(end_ms),
            content: Content::Image { media: "m".into(), look },
            hidden: false,
            z_index: 0.0,
            unsupported: BTreeMap::new(),
        }
    }

    #[test]
    fn ease_curves() {
        assert_eq!(ease(Easing::EaseInOut, 0.25), 0.125); // 2 · 0.25²
        assert_eq!(ease(Easing::EaseIn, 0.5), 0.25); // 0.5²
        assert_eq!(ease(Easing::EaseOut, 0.5), 0.75); // 1 − 0.5²
    }

    #[test]
    fn keyframes_hold_and_interpolate() {
        let x = track(KeyProp::X, vec![kf(0, 0.0), kf(2000, 100.0)], false);
        assert_eq!(keyframe_value(&x, Time::from_millis(-1000)), Some(0.0));
        assert_eq!(keyframe_value(&x, Time::from_millis(1000)), Some(50.0)); // 100 · ½
        assert_eq!(keyframe_value(&x, Time::from_millis(3000)), Some(100.0));
        let eased = track(KeyProp::X, vec![kf(0, 0.0), kf(2000, 100.0)], true);
        assert_eq!(keyframe_value(&eased, Time::from_millis(500)), Some(12.5)); // u = ¼, 100 · 2·(¼)²
        assert_eq!(keyframe_value(&track(KeyProp::X, vec![], false), Time::ZERO), None);
    }

    #[test]
    fn keyframes_are_evaluated_in_time_order() {
        let x = track(KeyProp::X, vec![kf(2000, 100.0), kf(0, 0.0), kf(1000, 25.0)], false);
        assert_eq!(keyframe_value(&x, Time::from_millis(-500)), Some(0.0));
        assert_eq!(keyframe_value(&x, Time::from_millis(500)), Some(12.5));
        assert_eq!(keyframe_value(&x, Time::from_millis(1500)), Some(62.5));
        assert_eq!(keyframe_value(&x, Time::from_millis(3000)), Some(100.0));
    }

    #[test]
    fn animate_replaces_static() {
        let look = Look {
            transform: Transform { scale: 2.0, ..Transform::default() },
            keyframes: vec![
                track(KeyProp::Scale, vec![kf(0, 1.0), kf(1000, 3.0)], false),
                track(KeyProp::GaussianBlur, vec![kf(0, 80.0), kf(1000, 80.0)], false),
            ],
            ..Look::default()
        };
        let a = animate(&look, Time::from_millis(500));
        assert_eq!(a.scale, 2.0); // 1 + (3 − 1) · ½, replacing the static 2
        assert_eq!(a.blur, 50.0);
    }

    #[test]
    fn first_keyframe_track_wins_even_when_empty() {
        let look = Look {
            transform: Transform { x: 5.0, ..Transform::default() },
            keyframes: vec![track(KeyProp::X, vec![], false), track(KeyProp::X, vec![kf(0, 99.0)], false)],
            ..Look::default()
        };
        assert_eq!(animate(&look, Time::ZERO).x, 5.0);
    }

    #[test]
    fn fade_dips_through_black() {
        let look = Look { transition_in: Some(tr("fade", Some(500), None)), ..Look::default() };
        let (start, end) = (Time::ZERO, Time::from_millis(4000));
        // u = ½, s = ½, opacity = max(0, 2·½ − 1)
        assert_eq!(transition(&look, start, end, Time::from_millis(250), 1920, 1080).opacity, 0.0);
        assert_eq!(transition(&look, start, end, Time::from_millis(500), 1920, 1080).opacity, 1.0);
    }

    #[test]
    fn push_and_wipe() {
        let (start, end) = (Time::ZERO, Time::from_millis(4000));
        let push = Look { transition_in: Some(tr("push-left", Some(1000), Some(Easing::Linear))), ..Look::default() };
        // e = ½, c = 1 − ½ = ½, dx = 1920 · ½
        assert_eq!(transition(&push, start, end, Time::from_millis(500), 1920, 1080).dx, 960.0);
        let wipe = Look { transition_in: Some(tr("wipe-left", Some(1000), Some(Easing::Linear))), ..Look::default() };
        // crop.left = (1 − ½) · 100
        assert_eq!(transition(&wipe, start, end, Time::from_millis(500), 1920, 1080).crop.map(|c| c.left), Some(50.0));
    }

    #[test]
    fn out_overwrites_in() {
        let look = Look {
            transition_in: Some(tr("fade", Some(500), Some(Easing::Linear))),
            transition_out: Some(tr("fade", Some(500), Some(Easing::Linear))),
            ..Look::default()
        };
        let (start, end) = (Time::ZERO, Time::from_millis(400));
        // Out window [−100 ms, 400 ms): at 100 ms, c = 0.4, e = 0.6, opacity = 2·0.6 − 1 = 0.2.
        // The in window alone would give max(0, 2·0.2 − 1) = 0 here.
        let at_100 = transition(&look, start, end, Time::from_millis(100), 1920, 1080).opacity;
        assert!((at_100 - 0.2).abs() < 1e-5);
        // At 200 ms the result equals the out-only look.
        let out_only = Look { transition_out: look.transition_out.clone(), ..Look::default() };
        assert_eq!(
            transition(&look, start, end, Time::from_millis(200), 1920, 1080),
            transition(&out_only, start, end, Time::from_millis(200), 1920, 1080),
        );
    }

    #[test]
    fn every_easing_starts_at_zero_ends_at_one_and_round_trips_its_name() {
        for easing in Easing::NAMED.map(|(_, e)| e).into_iter().chain([Easing::CubicBezier([800, 0, 100, 1000])]) {
            assert!(ease(easing, 0.0).abs() < 1e-5, "{easing:?}");
            assert!((ease(easing, 1.0) - 1.0).abs() < 1e-5, "{easing:?}");
            assert_eq!(String::from(easing).parse(), Ok(easing));
        }
        assert!(ease(Easing::BackOut, 0.6) > 1.0);
        assert!(ease(Easing::BackIn, 0.3) < 0.0);
        assert_eq!(ease(Easing::Hold, 0.99), 0.0);
        // CSS `ease`: x 0.25 gives y 0.4085.
        assert!((ease("cubic-bezier(0.25,0.1,0.25,1)".parse().unwrap(), 0.25) - 0.4085).abs() < 1e-3);
        assert!("back-outt".parse::<Easing>().unwrap_err().contains("back-out"));
        assert!("cubic-bezier(1.2,0,0,1)".parse::<Easing>().is_err());
    }

    #[test]
    fn a_key_curve_beats_the_track_and_overshoot_never_mirrors_or_overfills() {
        let mut t = track(KeyProp::X, vec![kf(0, 0.0), kf(1000, 100.0), kf(2000, 0.0)], false);
        t.keyframes[0].ease = Some(Easing::Hold);
        assert_eq!(keyframe_value(&t, Time::from_millis(900)), Some(0.0));
        assert_eq!(keyframe_value(&t, Time::from_millis(1500)), Some(50.0));
        let mut scale = track(KeyProp::Scale, vec![kf(0, 0.0), kf(1000, 1.0)], false);
        scale.keyframes[0].ease = Some(Easing::BackIn);
        assert_eq!(keyframe_value(&scale, Time::from_millis(300)), Some(0.0));
        let mut opacity = track(KeyProp::Opacity, vec![kf(0, 0.0), kf(1000, 1.0)], false);
        opacity.keyframes[0].ease = Some(Easing::BackOut);
        assert_eq!(keyframe_value(&opacity, Time::from_millis(600)), Some(1.0));
    }

    #[test]
    fn loops_repeat_or_reverse_the_keys_and_hold_before_the_first() {
        let mut t = track(KeyProp::X, vec![kf(500, 0.0), kf(1500, 100.0)], false);
        t.repeat = Some(Repeat::Repeat);
        let at = |t: &KeyframeTrack, ms| keyframe_value(t, Time::from_millis(ms)).unwrap();
        assert_eq!((at(&t, 0), at(&t, 1000), at(&t, 2000), at(&t, 3000)), (0.0, 50.0, 50.0, 50.0));
        t.repeat = Some(Repeat::PingPong);
        assert_eq!((at(&t, 1750), at(&t, 2250), at(&t, 2750)), (75.0, 25.0, 25.0));
    }

    #[test]
    fn a_cut_in_the_middle_of_any_curve_keeps_the_motion_exact() {
        for (easing, repeat) in [(None, None), (Some(Easing::BackOut), None), (Some(Easing::ElasticOut), None), (Some(Easing::EaseInOut), Some(Repeat::PingPong))] {
            let mut whole = track(KeyProp::X, vec![kf(200, -300.0), kf(1200, 250.0), kf(2600, 40.0)], false);
            for key in &mut whole.keyframes { key.ease = easing; }
            whole.repeat = repeat;
            for cut in [100, 200, 700, 1200, 2000, 2900] {
                let (mut left, mut right) = (whole.clone(), whole.clone());
                left.window(Time::ZERO, Time::from_millis(cut));
                right.window(Time::from_millis(cut), Time::from_millis(4000 - cut));
                for ms in (0..4000).step_by(37) {
                    let got = if ms < cut { keyframe_value(&left, Time::from_millis(ms)) } else { keyframe_value(&right, Time::from_millis(ms - cut)) };
                    let want = keyframe_value(&whole, Time::from_millis(ms)).unwrap();
                    assert!((got.unwrap() - want).abs() < 0.05, "{easing:?} {repeat:?} cut {cut} at {ms}: {got:?} not {want}");
                }
            }
        }
    }

    #[test]
    fn a_fixed_crop_outside_the_picture_keeps_its_old_value() {
        let look = Look { crop: Crop { left: -10.0, ..Crop::default() }, ..Look::default() };
        assert_eq!(animate(&look, Time::ZERO).crop, look.crop);
    }

    #[test]
    fn a_cut_moves_every_mask_path_with_the_item() {
        let path = |ms| crate::fx::PathKey { time: Time::from_millis(ms), points: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]] };
        let mask = crate::fx::Mask { shape: crate::fx::Shape::Polygon { points: path(0).points }, feather: 0.0, expand: 0.0, invert: false, track: None,
            path: vec![path(0), path(1000)] };
        let mut look = Look::default();
        look.fx.secondary = Some(Box::new(crate::fx::Secondary { qualifier: None, window: Some(mask.clone()), grade: Default::default() }));
        look.fx.mask = Some(mask);
        let mut content = Content::Image { media: "m".into(), look };
        window(&mut content, Time::from_millis(400), Time::from_millis(600), false, true);
        let Content::Image { look, .. } = &content else { unreachable!() };
        for mask in [look.fx.mask.as_ref(), look.fx.secondary.as_ref().unwrap().window.as_ref()] {
            assert_eq!(mask.unwrap().path[1].time, Time::from_millis(600));
        }
    }

    #[test]
    fn a_shake_is_repeatable_bounded_and_dies_away() {
        let mut look = Look::default();
        look.fx.shake = Some(crate::fx::Shake { amount: 40.0, frequency: 9.0, rotation: 3.0, decay: 1.0, seed: 0.0, offset: 0.0 });
        let at = |ms| animate(&look, Time::from_millis(ms));
        assert_eq!(at(130), at(130));
        assert_ne!(at(130).x, at(260).x);
        assert!((0..100).all(|n| at(n * 10).x.abs() <= 40.0 && at(n * 10).rotation.abs() <= 3.0));
        assert_eq!((at(1000).x, at(1500).rotation), (0.0, 0.0));
    }

    #[test]
    fn words_appear_whole_and_an_exit_draws() {
        let anim = |preset: &str| TextAnimation { preset: preset.into(), time: 0.0, delay: 0.0, duration: Some(1.0), extras: BTreeMap::new() };
        let style = TextStyle { animation: Some(anim("per-word")), animation_out: Some(Box::new(anim("fade"))), ..TextStyle::default() };
        let shown = |ms| {
            let chars = text_frame("one two  three", &style, Time::from_millis(ms), Time::from_millis(5000)).1.unwrap().chars.unwrap();
            (14.0 * chars).floor() as usize
        };
        assert_eq!((shown(0), shown(340), shown(700), shown(1000)), (0, 3, 7, 14));
        assert!(text_frame("one", &style, Time::from_millis(4900), Time::from_millis(5000)).1.unwrap().opacity < 0.5);
    }

    #[test]
    fn preroll_connects() {
        let prev_out = Look { transition_out: Some(tr("dissolve", None, None)), ..Look::default() };
        let next_in = |ms| Look { transition_in: Some(tr("dissolve", ms, None)), ..Look::default() };
        let prev = image(0, 2000, prev_out);
        assert_eq!(preroll(Some(&prev), &image(2000, 4000, next_in(Some(900)))), Some(Time::from_millis(900)));
        assert_eq!(preroll(Some(&prev), &image(2005, 4005, next_in(Some(900)))), None);
        assert_eq!(preroll(Some(&prev), &image(2000, 4000, next_in(None))), None);
    }

    #[test]
    fn speed_and_reverse() {
        let src_in = Time::from_millis(10_000);
        let forward = Speed { rate: 2.0, reverse: false, source_end: None, ..Default::default() };
        assert_eq!(source_time(forward, src_in, Time::ZERO, Time::from_millis(2000), Time::from_millis(1000)), Time::from_millis(12_000));
        // trim_end = 10 s + 2 s · 2 = 14 s; reverse starts there, minus 1 µs
        let reverse = Speed { rate: 2.0, reverse: true, source_end: None, ..Default::default() };
        assert_eq!(source_time(reverse, src_in, Time::ZERO, Time::from_millis(2000), Time::ZERO), Time::from_millis(14_000) - Time(706));
    }

    #[test]
    fn explicit_source_endpoint_controls_reverse_and_forward_clamp() {
        let speed = Speed { rate: 2.0, reverse: true, source_end: Some(Time::from_millis(18_000)), ..Default::default() };
        assert_eq!(source_time(speed, Time::from_millis(10_000), Time::ZERO, Time::from_millis(2000), Time::ZERO), Time::from_millis(18_000) - Time(706));
        let speed = Speed { reverse: false, source_end: Some(Time::from_millis(11_000)), ..speed };
        assert_eq!(source_time(speed, Time::from_millis(10_000), Time::ZERO, Time::from_millis(2000), Time::from_millis(1500)), Time::from_millis(11_000));
    }

    #[test]
    fn text_presets() {
        let rise = TextAnimation { preset: "rise".into(), time: 0.0, delay: 0.0, duration: Some(0.6), extras: Default::default() };
        let fx = text_fx(&rise, Time::from_millis(300)); // p = 0.3 / 0.6 = ½
        assert_eq!(fx.opacity, 0.5);
        assert_eq!(fx.dy, 24.0); // 48 · (1 − ½)
        let typewriter = TextAnimation { preset: "typewriter".into(), time: 0.0, delay: 0.0, duration: Some(0.6), extras: Default::default() };
        assert_eq!(text_fx(&typewriter, Time::from_millis(300)).chars, Some(0.5));
        let unknown = TextAnimation { preset: "nope".into(), time: 0.0, delay: 0.0, duration: None, extras: Default::default() };
        let fx = text_fx(&unknown, Time::from_millis(300));
        assert_eq!((fx.opacity, fx.chars), (1.0, None));
    }

    #[test]
    fn a_radial_wipe_exposes_its_shader() {
        let look = Look { transition_in: Some(tr("radial-wipe", Some(1000), None)), ..Look::default() };
        let radial = transition(&look, Time::ZERO, Time::from_millis(4000), Time::from_millis(250), 1920, 1080);
        assert_eq!((radial.shader, radial.shader_progress), (4, 0.125));
    }

    #[test]
    fn mask_glitch_shader_uses_linear_time() {
        let look = Look { transition_in: Some(tr("mask-glitch", Some(1000), Some(Easing::EaseIn))), ..Look::default() };
        let fx = transition(&look, Time::ZERO, Time::from_millis(4000), Time::from_millis(250), 1920, 1080);
        assert_eq!(fx.shader_progress, 0.25);
        assert_eq!((fx.shader, fx.opacity), (6, 1.0));
    }

    #[test]
    fn glitch_transition_pulses_transform_and_grading() {
        let look = Look { transition_out: Some(tr("glitch", Some(1000), None)), ..Look::default() };
        let fx = transition(&look, Time::ZERO, Time::from_millis(4000), Time::from_millis(3500), 1920, 1080);
        assert_eq!((fx.dx, fx.dy, fx.scale, fx.rotation), (-1.6, -0.8, 0.996, -0.12));
        assert_eq!((fx.contrast, fx.saturation, fx.exposure, fx.tint, fx.temperature, fx.gamma), (Some(22.0), Some(-24.0), Some(-0.03), Some(-6.0), Some(-4.0), Some(0.975)));
        assert_eq!((fx.shader, fx.shader_progress, fx.opacity), (5, 0.5, 1.0));
    }

    #[test]
    fn shader_transitions_keep_eased_directional_progress() {
        for (preset, shader, expected, invert) in [("film-burn", 1, 0.875, false), ("chromatic-aberration", 2, 0.875, false), ("ink-bleed", 3, 0.125, true)] {
            let look = Look { transition_out: Some(tr(preset, Some(1000), None)), ..Look::default() };
            let fx = transition(&look, Time::ZERO, Time::from_millis(4000), Time::from_millis(3250), 1920, 1080);
            assert_eq!((fx.shader, fx.shader_progress, fx.shader_invert), (shader, expected, invert));
        }
    }

    #[test]
    fn text_animation_progressively_draws_border_for_every_preset() {
        for preset in ["fade", "glitch", "unknown"] {
            let anim = TextAnimation { preset: preset.into(), time: 0.0, delay: 0.0, duration: Some(0.6), extras: Default::default() };
            assert_eq!(text_fx(&anim, Time::from_millis(300)).border_progress, Some(0.875));
        }
        let none = TextAnimation { preset: "none".into(), time: 0.0, delay: 0.0, duration: Some(0.6), extras: Default::default() };
        assert_eq!(text_fx(&none, Time::from_millis(300)).border_progress, None);
    }

    #[test]
    fn glitch_text_scrambles_and_settles_characters() {
        let anim = TextAnimation { preset: "glitch".into(), time: 0.0, delay: 0.0, duration: Some(0.6), extras: Default::default() };
        assert_eq!(glitch_text("Hello world\n123", &anim, Time::ZERO), "AGL[0 SD\\{V\n6IH");
        assert_eq!(glitch_text("Hello world\n123", &anim, Time::from_millis(300)), "Hel}& MB*!8\n20S");
        assert_eq!(glitch_text("Hello world\n123", &anim, Time::from_millis(600)), "Hello world\n123");
    }

    #[test]
    fn glitch_jitter_uses_text_hash() {
        let anim = TextAnimation { preset: "glitch".into(), time: 0.0, delay: 0.0, duration: Some(0.6), extras: Default::default() };
        assert!((text_fx(&anim, Time::from_millis(300)).dx - 0.36310917).abs() < 1e-5);
    }

    #[test]
    fn scramble_preserves_emoji_without_replacement_characters() {
        let anim = TextAnimation { preset: "scramble".into(), time: 0.0, delay: 0.0, duration: Some(1.0), extras: Default::default() };
        for ms in (0..=1000).step_by(25) {
            let out = glitch_text("GO 🔥🎉!", &anim, Time::from_millis(ms));
            assert!(!out.contains('\u{FFFD}'), "corrupted surrogate pair at {ms}ms: {out:?}");
        }
        assert_eq!(glitch_text("GO 🔥🎉!", &anim, Time::from_millis(1000)), "GO 🔥🎉!");
    }
}

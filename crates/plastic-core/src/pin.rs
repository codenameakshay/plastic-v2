//! Where a source point of a video clip is drawn on the canvas. Reproduces the compositor's layer
//! geometry (plastic-render gpu.rs `uniform` and shader.wgsl `vs`): stabilise UV, contain fit,
//! keyframed transform, anchor, flip and rotation.
// ponytail: transitions and layout slots that move the followed clip are not reproduced.
use crate::model::{Content, Item, MediaKind, Project};
use crate::time::Time;
use anyhow::{Context, Result, bail};

/// The clip a pin follows at one timeline time, clamped to the clip's own span.
pub struct Follow<'a> {
    pub item: &'a Item,
    pub media: &'a str,
    pub local: Time,
    /// Source time of the frame the clip shows.
    pub source: Time,
}

pub fn follow<'a>(project: &'a Project, clip: &str, t: Time) -> Result<Follow<'a>> {
    let item = project.tracks.iter().flat_map(|track| &track.items).find(|item| item.id == clip)
        .with_context(|| format!("pin follows clip {clip:?}, which is not in the project"))?;
    let Content::Video { media, src_in, speed, .. } = &item.content else { bail!("pin follows {clip:?}, which is not a video clip") };
    let at = t.clamp(item.start, Time(item.start.0.max(item.end.0 - 1)));
    let source = crate::motion::source_time(*speed, *src_in, item.start, item.end, at);
    Ok(Follow { item, media, local: at - item.start, source })
}

/// The design-pixel offset from the canvas centre where source-normalised point `p` of `clip` is
/// drawn at clip-local time `local`. `uv` maps the clip's layer UV to source UV (its stabilization
/// at that frame); None is the identity.
pub fn place(project: &Project, clip: &Item, local: Time, uv: Option<[[f64; 3]; 3]>, p: [f64; 2]) -> Option<[f64; 2]> {
    let Content::Video { media, look, .. } = &clip.content else { return None };
    let MediaKind::Video { width, height, .. } = project.media.get(media)?.kind else { return None };
    let (cw, ch) = (f64::from(project.canvas.width), f64::from(project.canvas.height));
    let (sw, sh) = (f64::from(width), f64::from(height));
    let design = ch / 1080.0;
    let anim = crate::motion::animate(look, local);
    let (scale, flip) = (f64::from(anim.scale), look.transform.flip_x);
    let (sin, cos) = f64::from(anim.rotation).to_radians().sin_cos();
    let k = (cw / sw).min(ch / sh);
    let mut center = [cw / 2.0 + f64::from(anim.x) * design, ch / 2.0 + f64::from(anim.y) * design];
    if let Some(anchor) = look.anchor {
        let pivot = [f64::from(anchor.x) * sw * k, f64::from(anchor.y) * sh * k];
        let (ax, ay) = (pivot[0] * scale * if flip { -1.0 } else { 1.0 }, pivot[1] * scale);
        center[0] += pivot[0] - (ax * cos - ay * sin);
        center[1] += pivot[1] - (ax * sin + ay * cos);
    }
    let [u, v] = match uv {
        Some(m) => apply(invert(m)?, p)?,
        None => p,
    };
    let mut x = (u - 0.5) * sw * k * scale;
    let y = (v - 0.5) * sh * k * scale;
    if flip { x = -x; }
    let canvas = [x * cos - y * sin + center[0], x * sin + y * cos + center[1]];
    Some([(canvas[0] - cw / 2.0) / design, (canvas[1] - ch / 2.0) / design])
}

fn apply(m: [[f64; 3]; 3], [x, y]: [f64; 2]) -> Option<[f64; 2]> {
    let d = m[2][0] * x + m[2][1] * y + m[2][2];
    (d.abs() > 1e-12).then(|| [(m[0][0] * x + m[0][1] * y + m[0][2]) / d, (m[1][0] * x + m[1][1] * y + m[1][2]) / d])
}

fn invert(m: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let (ca, cb, cc) = (e * i - f * h, f * g - d * i, d * h - e * g);
    let det = a * ca + b * cb + c * cc;
    (det.abs() > 1e-15).then(|| [
        [ca / det, (c * h - b * i) / det, (b * f - c * e) / det],
        [cb / det, (a * i - c * g) / det, (c * d - a * f) / det],
        [cc / det, (b * g - a * h) / det, (a * e - b * d) / det],
    ])
}

fn pin_of(content: &Content) -> Option<&crate::fx::Pin> {
    match content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => look.fx.pin.as_ref(),
        _ => None,
    }
}

/// (item id, message) for each pin whose clip is gone or is not a video clip. The renderer draws such
/// an item at its authored position.
pub fn broken(project: &Project) -> Vec<(String, String)> {
    let items = || project.tracks.iter().flat_map(|track| &track.items);
    items().filter_map(|item| {
        let pin = pin_of(&item.content)?;
        let message = match items().find(|i| i.id == pin.clip).map(|i| &i.content) {
            None => format!("item {}: pin targets missing clip {}", item.id, pin.clip),
            Some(Content::Video { .. }) => return None,
            Some(_) => format!("item {}: pin targets {}, which is not a video clip", item.id, pin.clip),
        };
        Some((item.id.clone(), message))
    }).collect()
}

// ponytail: a pin names one piece; over the other pieces' time it holds that piece's nearest frame.
// Resolve the piece per frame if pinned items routinely span a split.
/// After clips were cut into pieces (`fragments`: the id the first piece kept -> the later pieces' ids),
/// points each pin that followed one of them at the piece whose source range holds the pin's seed time.
pub(crate) fn follow_fragments(p: &mut Project, fragments: &std::collections::HashMap<String, Vec<String>>) {
    let holder = |p: &Project, clip: &str, at: Time| {
        let pieces = fragments.get(clip)?;
        std::iter::once(clip).chain(pieces.iter().map(String::as_str)).find(|id| {
            p.tracks.iter().flat_map(|track| &track.items).find(|i| i.id == *id).is_some_and(|i| match &i.content {
                Content::Video { src_in, speed, .. } => {
                    let end = speed.source_end.unwrap_or(*src_in + speed.source_offset(i.end - i.start));
                    (*src_in..end).contains(&at)
                }
                _ => false,
            })
        }).map(str::to_owned)
    };
    let moves: Vec<_> = p.tracks.iter().enumerate().flat_map(|(ti, track)| track.items.iter().enumerate().map(move |(ii, item)| (ti, ii, item)))
        .filter_map(|(ti, ii, item)| {
            let pin = pin_of(&item.content)?;
            holder(p, &pin.clip, pin.point.at).filter(|id| *id != pin.clip).map(|id| (ti, ii, id))
        }).collect();
    for (ti, ii, id) in moves {
        if let Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } = &mut p.tracks[ti].items[ii].content
            && let Some(pin) = &mut look.fx.pin
        {
            pin.clip = id;
        }
    }
}

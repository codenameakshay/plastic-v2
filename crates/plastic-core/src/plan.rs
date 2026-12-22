use crate::audio_join::{Crossfade, crossfade_track};
use crate::model::{CaptionStyle, ColorWork, Content, Easing, Item, Look, MatteRef, MediaKind, Project, TextStyle, Track, TrackKind, Word};
use crate::time::{FLICKS_PER_SEC, Time};
use std::ops::Range;

/// What one layer of an output frame draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Source<'a> {
    /// `at` is the source time to show (speed, direction and trims applied).
    Video { media: &'a str, at: Time },
    Image { media: &'a str },
    /// `at` is the clip-local time handed to the graphic.
    Code { media: &'a str, at: Time },
    Caption { text: &'a str, style: &'a CaptionStyle, words: &'a [Word], since_start: Time },
    Text { text: &'a str, style: &'a TextStyle },
    /// A full-frame GLSL pass over everything beneath.
    Shader(&'a crate::model::ShaderItem),
    /// The topmost effect adjustment: a full-frame effect pass over everything beneath.
    Effects(&'a [serde_json::Value]),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer<'a> {
    pub item: &'a Item,
    pub track_id: &'a str,
    pub source: Source<'a>,
    pub look: Option<&'a Look>,
    pub matte: Option<&'a MatteRef>,
    /// Index into the renderer's authored masks for this output frame.
    pub source_mask: Option<usize>,
    /// Redraw only the supporting lines of a caption above the subject.
    pub caption_foreground: bool,
    /// Timeline time minus the item start (negative during a transition pre-roll).
    pub local: Time,
    pub transition_start: Time,
    pub transition_in_enabled: bool,
    /// Adjustments grading this layer, nearest track first. Captions get none.
    pub adjustments: Vec<&'a ColorWork>,
    /// Opacity of an echo copy; 1 for the layer itself.
    pub fade: f32,
    /// An earlier moment of the layer, drawn for its `echo`.
    pub echo: bool,
    /// Another item's `trackMatte` uses this one as its shape, so it is not drawn.
    pub matte_only: bool,
    /// The item that shapes this layer, or that a shader reads. `None` when no item can shape it, so all of it shows.
    pub track_matte: Option<crate::fx::TrackMatte>,
}

/// Is `item` drawn at `t`? Active on `[start, end)`, and also at `end` when nothing on the
/// same track starts exactly there and the item has no transition out.
fn shows(track: &Track, item: &Item, t: Time) -> bool {
    if item.hidden {
        return false;
    }
    (item.start <= t && t < item.end) || (t == item.end && shows_at_end(track, item))
}

pub fn shows_at_end(track: &Track, item: &Item) -> bool {
    !matches!(item.content, Content::Caption { .. })
        && !crate::motion::has_transition_out(item)
        && !track.items.iter().any(|o| o.start == item.end && o.bound_matte().is_none())
}

/// Start of the window `item` is drawn in: earlier than `start` when a connected transition pre-rolls it.
fn drawn_from(track: &Track, item: &Item) -> Time {
    item.start - crate::motion::preroll(previous_item(track, item), item).unwrap_or(Time::ZERO)
}

/// The endpoint source timestamps for the part of a clip drawn in this range.
pub fn matte_source_span(track: &Track, item: &Item, from: Time, to: Time) -> Option<(Time, Time)> {
    if !visual_track(track) || item.hidden || item.bound_matte().is_some() {
        return None;
    }
    let from = from.max(drawn_from(track, item));
    let to = to.min(item.end);
    if from > to || !shows_layer(track, item, from) {
        return None;
    }
    match item.content {
        Content::Video { speed, src_in, .. } => {
            let time = |t| crate::motion::source_time_with_preroll(speed, src_in, item.start, item.end, t);
            let (a, b) = (time(from), time(to));
            Some((a.min(b), a.max(b)))
        }
        Content::Image { .. } => Some((Time::ZERO, Time::ZERO)),
        _ => None,
    }
}

fn previous_item<'a>(track: &'a Track, item: &Item) -> Option<&'a Item> {
    track
        .items
        .iter()
        .filter(|o| o.id != item.id && o.bound_matte().is_none() && (o.start, o.end) < (item.start, item.end))
        .max_by_key(|o| (o.start, o.end))
}

pub(crate) fn layer_order((ta, a): (usize, &Item), (tb, b): (usize, &Item)) -> std::cmp::Ordering {
    a.z_index.total_cmp(&b.z_index).then_with(|| {
        (std::cmp::Reverse(ta), a.start, a.end, &a.id).cmp(&(std::cmp::Reverse(tb), b.start, b.end, &b.id))
    })
}

/// `under` sits on a higher track than `over` yet draws beneath it, because `over` has the
/// larger zIndex, during `span`.
#[derive(Debug, Clone, PartialEq)]
pub struct ZInversion<'a> {
    pub under: (&'a Track, &'a Item),
    pub over: (&'a Track, &'a Item),
    pub span: Range<Time>,
}

impl ZInversion<'_> {
    pub fn message(&self) -> String {
        let ((ut, u), (ot, o)) = (self.under, self.over);
        format!(
            "z-order: {} (track {}, zIndex {}) draws over {} (track {}, the higher track, zIndex {}) at {:.3}–{:.3}s; zIndex beats track order",
            o.id, ot.id, o.z_index, u.id, ut.id, u.z_index, self.span.start.secs(), self.span.end.secs(),
        )
    }
}

/// Every pair of overlapping visual items whose zIndex reverses their track order, once per pair.
pub fn z_inversions(p: &Project) -> Vec<ZInversion<'_>> {
    let mut items: Vec<_> = p
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| visual_track(t) || (t.visible && t.kind == TrackKind::Adjustment))
        .flat_map(|(ti, t)| {
            t.items
                .iter()
                .filter(move |i| {
                    !i.hidden
                        && i.bound_matte().is_none()
                        && if t.kind == TrackKind::Adjustment {
                            matches!(&i.content, Content::Adjustment { effects, .. } if !effects.is_empty())
                        } else {
                            !matches!(
                                i.content,
                                Content::Audio { .. }
                                    | Content::LayoutSwitch { .. }
                                    | Content::LayoutZoom { .. }
                            )
                        }
                })
                .map(move |i| (ti, t, i))
        })
        .collect();
    items.sort_by_key(|(_, _, i)| i.start);
    let mut out = Vec::new();
    for (n, &(ta, tra, a)) in items.iter().enumerate() {
        for &(tb, trb, b) in items[n + 1..].iter().take_while(|(_, _, b)| b.start < a.end) {
            let (span, a, b) = (b.start..a.end.min(b.end), (ta, tra, a), (tb, trb, b));
            // `top` is on the higher track (smaller index). Covering footage with zIndex-lifted
            // b-roll is the usual cutaway, so only overlays (graphics, text, shaders...) count.
            let (top, low) = if a.0 < b.0 { (a, b) } else { (b, a) };
            if top.0 != low.0 && span.start < span.end && low.2.z_index > top.2.z_index
                && !matches!(top.2.content, Content::Video { .. })
            {
                out.push(ZInversion { under: (top.1, top.2), over: (low.1, low.2), span });
            }
        }
    }
    out
}

fn shows_layer(track: &Track, item: &Item, t: Time) -> bool {
    shows(track, item, t) || (!item.hidden && t < item.start
        && crate::motion::incoming_preroll(item).is_some_and(|d| item.start - d <= t)
        && drawn_from(track, item) <= t)
}

fn visual_track(track: &Track) -> bool {
    track.visible && matches!(track.kind, TrackKind::Video | TrackKind::Caption | TrackKind::Layout)
}

pub fn shaders_in_frames<'a>(
    p: &'a Project,
    fps: u32,
    ranges: &'a [Range<u64>],
) -> impl Iterator<Item = (&'a str, &'a crate::model::ShaderItem)> {
    p.tracks.iter().filter(|track| visual_track(track)).flat_map(move |track| {
        track.items.iter().filter_map(move |item| {
            let Content::Shader(shader) = &item.content else { return None };
            let first = item.start.frame_ceil(fps);
            ranges.iter().any(|range| {
                let k = range.start.max(first);
                k < range.end && shows(track, item, Time::of_frame(k, fps))
            }).then_some((item.id.as_str(), shader.as_ref()))
        })
    })
}

/// Layers of the frame at `t`, bottom to top: by zIndex, then track (track 0 on top), then
/// a later (start, end, id) above an earlier one.
pub fn plan_at(p: &Project, t: Time) -> Vec<Layer<'_>> {
    plan(p, t, |_| [None, None], false)
}

/// Code warmup needs layers that will become visible once a requested mask is available.
pub fn plan_code_frame(p: &Project, k: u64) -> Vec<Layer<'_>> {
    plan(p, Time::of_frame(k, p.canvas.fps), |_| [None, None], true)
}

pub fn plan_with_source_masks(
    p: &Project, t: Time, masks: impl Fn(&str) -> [Option<usize>; 2],
) -> Vec<Layer<'_>> {
    plan(p, t, masks, false)
}

fn look_of(item: &Item) -> Option<&Look> {
    match &item.content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

/// The items that `user` takes off screen: a shader's `layer`, or a `trackMatte` that can shape it.
/// An item cannot shape itself, and one with its own `trackMatte` cannot shape another.
fn matte_items<'a>(p: &'a Project, user: &Item) -> Option<(crate::fx::TrackMatte, Vec<&'a str>)> {
    let shader = match &user.content { Content::Shader(shader) => Some(shader.layer_ref()?), _ => None };
    let any = shader.is_some();
    let matte = shader.or_else(|| look_of(user)?.fx.track_matte.clone())?;
    let items = p.tracks.iter().filter(|track| visual_track(track)).flat_map(|track| &track.items)
        .filter(|item| !item.hidden && matte.uses(&item.id) && !matte.uses(&user.id)
            && look_of(item).is_some_and(|look| any || look.fx.track_matte.is_none()))
        .map(|item| item.id.as_str()).collect();
    Some((matte, items))
}

/// Every item that is off screen because another one uses it as its matte or shader layer.
pub fn mattes_in_use(p: &Project) -> std::collections::HashSet<&str> {
    p.tracks.iter().filter(|track| track.visible).flat_map(|track| &track.items).filter(|item| !item.hidden)
        .filter_map(|item| matte_items(p, item)).flat_map(|(_, items)| items).collect()
}

fn posterized(item: &Item) -> Option<f64> {
    look_of(item)?.fx.posterize_time.map(|p| p.fps).filter(|fps| *fps > 0.0)
}

/// `local` held at the last of `fps` steps a second. The small bias keeps a frame that lands on a step there.
fn stepped(local: Time, fps: f64) -> Time {
    Time::try_from_secs((local.secs() * fps + 1e-6).floor() / fps).unwrap_or(local)
}

/// The layer with its earlier moments, bottom to top. Copies stay inside the item.
fn echoes<'a>(p: &Project, layer: Layer<'a>) -> Vec<Layer<'a>> {
    let Some(echo) = layer.look.and_then(|look| look.fx.echo).filter(|_| !layer.matte_only) else { return vec![layer] };
    let step = Time::of_frame((echo.delay * f64::from(p.canvas.fps)).round().max(1.0) as u64, p.canvas.fps);
    let mut copies: Vec<_> = (1..=i64::from(echo.count)).rev().filter_map(|n| {
        let local = layer.local - Time(step.0 * n);
        if local < Time::ZERO { return None; }
        let source = match (&layer.source, &layer.item.content) {
            (Source::Video { media, .. }, Content::Video { src_in, speed, .. }) => Source::Video { media,
                at: crate::motion::source_time(*speed, *src_in, layer.item.start, layer.item.end, layer.item.start + local) },
            (Source::Code { media, .. }, Content::Code { src_in, .. }) => Source::Code { media, at: *src_in + local },
            (source, _) => source.clone(),
        };
        Some(Layer { source, local, fade: echo.decay.powi(n as i32) as f32, echo: true, ..layer.clone() })
    }).collect();
    let at = if echo.mode == crate::fx::EchoMode::Behind { copies.len() } else { 0 };
    copies.insert(at, layer);
    copies
}

fn plan(
    p: &Project, t: Time, masks: impl Fn(&str) -> [Option<usize>; 2], warmup: bool,
) -> Vec<Layer<'_>> {
    let mut found: Vec<(usize, &Item)> = Vec::new();
    // Only the topmost effect adjustment runs (highest zIndex, then the track nearest the top).
    let effect = p
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, tr)| tr.visible && tr.kind == TrackKind::Adjustment)
        .flat_map(|(ti, tr)| tr.items.iter().filter(move |i| shows(tr, i, t)).map(move |i| (ti, i)))
        .filter(|(_, i)| matches!(&i.content, Content::Adjustment { effects, .. } if !effects.is_empty()))
        .max_by(|(ta, a), (tb, b)| a.z_index.total_cmp(&b.z_index).then(tb.cmp(ta)));
    if let Some(e) = effect {
        found.push(e);
    }
    for (ti, track) in p.tracks.iter().enumerate().filter(|(_, t)| visual_track(t)) {
        for i in track.items.iter().filter(|i| !i.hidden) {
            if i.bound_matte().is_some() || shows_layer(track, i, t) {
                found.push((ti, i));
            }
        }
    }
    found.sort_by(|&a, &b| layer_order(a, b));
    let titles: Vec<_> = found.iter().copied().filter(|(_, i)| i.behind_subject()).collect();
    let adjustments = |ti: usize, layer: &Item| -> Vec<&ColorWork> {
        let mut v: Vec<(usize, &ColorWork)> = p
            .tracks
            .iter()
            .enumerate()
            .filter(|(tj, tr)| *tj < ti && tr.visible && tr.kind == TrackKind::Adjustment)
            .flat_map(|(tj, tr)| tr.items.iter().filter(move |i| shows(tr, i, t) && i.start < layer.end && layer.start < i.end).map(move |i| (tj, i)))
            .filter_map(|(tj, i)| match &i.content {
                Content::Adjustment { grade, effects } if effects.is_empty()
                    && matches!(i.unsupported.get("adjustmentKind").and_then(serde_json::Value::as_str), None | Some("lut"))
                    && grade.qualifies_adjustment() => Some((tj, grade.as_ref())),
                _ => None,
            })
            .collect();
        v.sort_by_key(|(tj, _)| std::cmp::Reverse(*tj));
        v.into_iter().map(|(_, g)| g).collect()
    };
    let mattes = mattes_in_use(p);
    let mut cutouts = std::collections::HashSet::new();
    let mut layers: Vec<_> = found
        .into_iter()
        .rev()
        .filter_map(|(ti, slot)| {
            let binding = slot.bound_matte();
            let (ti, i) = if let Some((binding, _)) = binding {
                let (source_ti, source_ii) = crate::ops::find(p, &binding.clip)?;
                let track = &p.tracks[source_ti];
                let source = &track.items[source_ii];
                if !track.visible || !shows_layer(track, source, t)
                    || !matches!((&source.content, &slot.content), (Content::Video { media, look, .. }, Content::Video { media: prepared, .. }) if media == prepared && look.matte.is_none())
                    || !titles.iter().any(|&title| layer_order((source_ti, source), title).is_lt() && layer_order(title, (ti, slot)).is_lt())
                {
                    return None;
                }
                (source_ti, source)
            } else {
                (ti, slot)
            };
            let steps = posterized(i);
            let t = steps.map_or(t, |fps| i.start + stepped(t - i.start, fps));
            let local = t - i.start;
            let (source, look) = match &i.content {
                Content::Video { media, src_in, look, speed, .. } => {
                    let at = crate::motion::source_time_with_preroll(*speed, *src_in, i.start, i.end, t);
                    (Source::Video { media, at }, Some(look))
                }
                Content::Image { media, look } => (Source::Image { media }, Some(look)),
                Content::Code { media, src_in, look } => (Source::Code { media, at: *src_in + local.max(Time::ZERO) }, Some(look)),
                Content::Caption { text, style, words } => (Source::Caption { text, style, words, since_start: local }, None),
                Content::Text { text, style, look } => (Source::Text { text, style }, Some(look)),
                Content::Shader(sh) => (Source::Shader(sh), None),
                Content::Adjustment { effects, .. } => (Source::Effects(effects), None),
                Content::Audio { .. } | Content::LayoutSwitch { .. } | Content::LayoutZoom { .. } => return None,
            };
            let source_mask = binding.is_none().then(|| masks(&i.id)[0]).flatten();
            let matte = if let Some((binding, matte)) = binding {
                let Source::Video { at, .. } = source else { return None };
                let at = match &i.content {
                    Content::Video { src_in, speed, .. } if !speed.reverse && at > *src_in
                        && (t == i.end || speed.source_end == Some(at)) => at - Time(1),
                    _ => at,
                };
                if at < binding.from || at >= binding.to || !cutouts.insert(i.id.as_str()) { return None; }
                Some(matte)
            } else if source_mask.is_none() {
                look.and_then(|l| l.matte.as_ref())
            } else {
                None
            };
            let adjustments = if matches!(source, Source::Caption { .. } | Source::Shader(_) | Source::Effects(_)) { Vec::new() } else { adjustments(ti, i) };
            let track = &p.tracks[ti];
            let connected_glitch = matches!(i.content, Content::Video { .. } | Content::Image { .. } | Content::Text { .. })
                && look.is_some_and(|l| l.transition_in.as_ref().is_some_and(|tr| tr.preset == "glitch"))
                && previous_item(track, i).is_some_and(|prev| !prev.hidden
                    && (prev.end - i.start).0.abs() <= Time::from_millis(1).0
                    && crate::motion::has_transition_out(prev));
            Some(Layer { item: i, track_id: &track.id, source, look, matte, source_mask, caption_foreground: false, local, transition_start: drawn_from(track, i), transition_in_enabled: !connected_glitch, adjustments,
                fade: 1.0, echo: false, matte_only: mattes.contains(i.id.as_str()),
                track_matte: matte_items(p, i).filter(|(_, items)| !items.is_empty() && !mattes.contains(i.id.as_str())).map(|(matte, _)| matte) })
        })
        .collect();
    layers.reverse();
    if layers.iter().any(|layer| layer.look.is_some_and(|look| look.fx.echo.is_some())) {
        layers = layers.into_iter().flat_map(|layer| echoes(p, layer)).collect();
    }
    let hides_without_matte = |layer: &Layer<'_>| {
        layer.item.caption_fallback() == Some(crate::model::CaptionFallback::Hide)
    };
    let subject_mask = |layer: &Layer<'_>| matches!(layer.source, Source::Video { .. })
        .then(|| masks(&layer.item.id)[1]).flatten();
    let awaits_subject = |layer: &Layer<'_>| {
        if !warmup { return false; }
        let Source::Video { at, .. } = layer.source else { return false; };
        layer.look.and_then(|look| look.source_mattes.as_ref())
            .and_then(|settings| settings.subject_occlusion.as_ref())
            .and_then(|attr| crate::matte::authored_range(attr).ok().flatten())
            .is_some_and(|(from, to)| from <= at && at <= to)
    };
    if layers.iter().any(hides_without_matte) {
        let track_index = |id: &str| p.tracks.iter().position(|t| t.id == id).unwrap();
        // Bound mattes use their original clip's item and track, even
        // when drawn later as an overlay above a title.
        let subjects: Vec<_> = layers.iter()
            .filter(|layer| matches!(layer.source, Source::Video { .. })
                && (subject_mask(layer).is_some() || awaits_subject(layer) || layer.matte.is_some_and(|matte| !matte.invert)))
            .map(|layer| (track_index(layer.track_id), layer.item))
            .collect();
        layers.retain(|layer| !hides_without_matte(layer) || subjects.iter().any(|&subject| {
            layer_order(subject, (track_index(layer.track_id), layer.item)).is_lt()
        }));
    }
    if layers.iter().any(|layer| subject_mask(layer).is_some()) {
        let mut result = Vec::with_capacity(layers.len());
        for (index, layer) in layers.iter().enumerate() {
            result.push(layer.clone());
            if layer.item.behind_subject() {
                let before = result.len();
                // Repaint every ready video subject below this title, directly above the title.
                result.extend(layers[..index].iter().filter_map(|subject| {
                    let source_mask = subject_mask(subject)?;
                    Some(Layer { matte: None, source_mask: Some(source_mask), ..subject.clone() })
                }));
                if result.len() > before
                    && matches!(layer.source, Source::Caption { style, .. } if style.preset == "hero-world-wall")
                {
                    result.push(Layer { caption_foreground: true, ..layer.clone() });
                }
            }
        }
        return result;
    }
    layers
}

pub fn plan_frame(p: &Project, k: u64) -> Vec<Layer<'_>> {
    plan_at(p, Time::of_frame(k, p.canvas.fps))
}

/// One contiguous run of source audio placed on the output timeline.
/// Sample indices are at the project sample rate, stereo frames.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSeg {
    pub media: String,
    /// First source sample to read.
    pub src_start: u64,
    /// Output sample range `[start, end)`.
    pub dst_start: u64,
    pub dst_end: u64,
    /// Linear gain, volume / 100; 1 when volume keys replace the volume.
    pub gain: f32,
    /// Fade lengths in samples from each end of the segment.
    pub fade_in: u64,
    pub fade_out: u64,
    /// Position within the original segment's fade envelope after a timeline trim.
    pub fade_offset: u64,
    /// Original segment length before timeline trimming.
    pub fade_len: u64,
    pub fade_in_easing: Easing,
    pub fade_out_easing: Easing,
    /// Playback rate (1 = realtime); the reader time-stretches keeping pitch.
    /// With a speed ramp this is the mean rate, and the mixer plays varispeed instead.
    pub rate: f32,
    /// Authored speed clock, including any ramp.
    pub speed: crate::model::Speed,
    /// Per-clip audio processing from the saved gain model.
    pub fx: crate::fx::AudioFx,
    /// Timeline start of the item, the zero of its volume keys and speed ramp.
    pub clip_start: Time,
}

/// Index of the highlighted word `since_start` into a caption, and whether the caption is hidden.
/// The word under the playhead is active; between words the previous one stays active.
/// A pause longer than 1.5 s hides the caption from 0.5 s after the last word to 0.15 s before the next.
pub fn active_word(words: &[Word], since_start: Time) -> (Option<usize>, bool) {
    let i = words.partition_point(|w| w.start <= since_start);
    let Some(prev) = i.checked_sub(1) else { return (None, false) };
    let hidden = words.get(i).is_some_and(|next| {
        let gap = next.start - words[prev].end;
        gap > Time::from_millis(1500)
            && since_start >= words[prev].end + Time::from_millis(500)
            && since_start < next.start - Time::from_millis(150)
    });
    (Some(prev), hidden)
}

/// Every audible segment, sorted by `dst_start`. Muted tracks and muted video items contribute nothing.
pub fn audio_segments(p: &Project) -> Vec<AudioSeg> {
    audio_plan_on(p, p.tracks.iter(), true).0
}

pub fn audio_segments_with_solo(p: &Project) -> Vec<AudioSeg> {
    audio_plan_on(p, audio_tracks_with_solo(p), true).0
}

/// The editable clip clocks, without render-only source handles.
pub fn audio_clips_with_solo(p: &Project) -> Vec<AudioSeg> {
    audio_plan_on(p, audio_tracks_with_solo(p), false).0
}

pub fn audio_crossfades_with_solo(p: &Project) -> Vec<Crossfade<'_>> {
    audio_plan_on(p, audio_tracks_with_solo(p), true).1
}

fn audio_tracks_with_solo(p: &Project) -> impl Iterator<Item = &Track> {
    let solo = p.tracks.iter().any(|t| t.solo);
    p.tracks.iter().filter(move |t| !solo || t.solo)
}

fn audio_plan_on<'a>(
    p: &Project,
    tracks: impl Iterator<Item = &'a Track>,
    render_fades: bool,
) -> (Vec<AudioSeg>, Vec<Crossfade<'a>>) {
    let sr = p.canvas.sample_rate;
    let per = FLICKS_PER_SEC / sr as i64;
    let mut out = Vec::new();
    let mut fades = Vec::new();
    for t in tracks.filter(|t| t.visible && !t.muted) {
        if matches!(t.kind, TrackKind::Caption | TrackKind::Adjustment) {
            continue;
        }
        let start = out.len();
        let mut items = Vec::new();
        for i in t.items.iter().filter(|i| !i.hidden) {
            let Some((media, src_in, gain, mut speed)) = i.content.sound() else { continue };
            if matches!(i.content, Content::Video { .. })
                && !matches!(p.media.get(media).map(|m| &m.kind), Some(MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }))
            {
                continue;
            }
            // the reference editor exports reversed clips without sound.
            if speed.reverse {
                continue;
            }
            if !speed.rate.is_finite() || speed.rate <= 0.0 {
                speed.rate = 1.0;
            }
            if gain.is_silent() {
                continue;
            }
            let dst_start = i.start.sample_ceil(sr);
            let dst_end = i.end.sample_ceil(sr);
            if dst_end <= dst_start {
                continue;
            }
            let elapsed = Time::of_sample(dst_start, sr) - i.start;
            let src = src_in + if speed.ramp.is_some() {
                speed.source_offset(elapsed)
            } else {
                Time((elapsed.0 as f64 * speed.rate as f64).round() as i64)
            };
            let samples = |d: Option<Time>| d.map_or(0, |d| d.sample_ceil(sr).min(dst_end - dst_start));
            if render_fades {
                items.push(i);
            }
            out.push(AudioSeg {
                media: media.to_owned(),
                src_start: (src.0.max(0) / per) as u64,
                dst_start,
                dst_end,
                gain: if gain.fx.volume_keyframes.is_some_and(|keys| !keys.is_empty()) { 1.0 } else { gain.volume as f32 / 100.0 },
                fade_in: samples(gain.fade_in),
                fade_out: samples(gain.fade_out),
                fade_offset: 0,
                fade_len: dst_end - dst_start,
                fade_in_easing: gain.fade_in_easing,
                fade_out_easing: gain.fade_out_easing,
                rate: speed.rate,
                speed,
                fx: gain.fx,
                clip_start: i.start,
            });
        }
        if render_fades {
            fades.extend(crossfade_track(p, &items, &mut out[start..], sr));
        }
    }
    out.sort_by_key(|s| s.dst_start);
    (out, fades)
}

/// Output frame count: every frame whose time is before the project end.
pub fn frame_count(p: &Project) -> u64 {
    frames_before(p.duration(), p.canvas.fps)
}

/// Number of frames that start before `end`. Timeline seconds are kept to the millisecond, so a
/// frame-exact end such as 437/30 s is saved as 14.567 s; allow that rounding instead of adding a frame.
pub fn frames_before(end: Time, fps: u32) -> u64 {
    Time(end.0.saturating_sub(crate::time::FLICKS_PER_SEC / 2000)).frame_ceil(fps)
}

/// Output sample count, exactly the length of `frame_count` frames.
pub fn sample_count(p: &Project) -> u64 {
    Time::of_frame(frame_count(p), p.canvas.fps).sample_ceil(p.canvas.sample_rate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use std::collections::BTreeMap;

    fn item(id: &str, start: i64, end: i64, content: Content) -> Item {
        Item { id: id.into(), name: id.into(), start: Time::from_millis(start), end: Time::from_millis(end), content, unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }
    }

    fn project(tracks: Vec<Track>) -> Project {
        Project {
            id: "p".into(),
            name: "p".into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(),
            tracks,
            provenance: None, markers: Default::default(), }
    }

    fn track(kind: TrackKind, muted: bool, items: Vec<Item>) -> Track {
        Track { unsupported: Default::default(), id: "t".into(), name: "t".into(), kind, visible: true, muted, items, locked: Default::default(), solo: Default::default(), }
    }

    #[test]
    fn a_matte_that_cannot_shape_a_layer_stays_on_screen() {
        let titled = |matte: Option<&str>| {
            let mut content = video("m");
            let Content::Video { look, .. } = &mut content else { unreachable!() };
            look.fx.track_matte = matte.map(|id| crate::fx::TrackMatte { item: id.into(), mode: Default::default(), invert: false });
            content
        };
        let drawn = |fill: Content, shape: Content| {
            let p = project(vec![track(TrackKind::Video, false, vec![item("fill", 0, 1000, fill)]),
                track(TrackKind::Caption, false, vec![item("shape", 0, 1000, shape)])]);
            plan_at(&p, Time::from_millis(500)).iter().filter(|l| !l.matte_only).map(|l| l.item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(drawn(titled(Some("shape")), titled(None)), ["fill"]);
        assert_eq!(drawn(titled(Some("fill")), titled(None)), ["shape", "fill"], "itself");
        assert_eq!(drawn(titled(Some("shape")), caption("hi")), ["shape", "fill"], "a caption");
        assert_eq!(drawn(titled(Some("shape")), titled(Some("fill"))), ["shape", "fill"], "each other");
    }

    #[test]
    fn voice_cuts_map_to_exact_samples() {
        let voice = |src| Content::Audio { media: "w".into(), src_in: Time::from_millis(src), gain: Gain::UNITY, speed: Default::default(), };
        let p = project(vec![track(TrackKind::Audio, false, vec![
            item("b", 1967, 3000, voice(20_000)),
            item("a", 0, 1967, voice(9_300)),
        ])]);
        let segs = audio_segments(&p);
        assert_eq!(segs.len(), 2);
        assert_eq!((segs[0].dst_start, segs[0].dst_end, segs[0].src_start), (0, 94_416, 446_400));
        assert_eq!((segs[1].dst_start, segs[1].dst_end, segs[1].src_start), (94_416, 144_000, 960_000));
        assert_eq!(segs[0].gain, 1.0);
    }

    #[test]
    fn muted_things_are_silent() {
        let cam = Content::Video { audio_source: None, media: "c".into(), src_in: Time::ZERO, audio: None, look: Look::default(), speed: Default::default(), };
        let loud = Content::Audio { media: "w".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default(), };
        let p = project(vec![
            track(TrackKind::Video, false, vec![item("cam", 0, 1000, cam)]),
            track(TrackKind::Audio, true, vec![item("w", 0, 1000, loud)]),
        ]);
        assert!(audio_segments(&p).is_empty());
    }

    fn video(media: &str) -> Content {
        Content::Video { audio_source: None, media: media.into(), src_in: Time::from_millis(9_300), audio: None, look: Look::default(), speed: Default::default(), }
    }

    fn caption(text: &str) -> Content {
        Content::Caption {
            text: text.into(),
            style: CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Bottom), transform: None, opacity: 1.0, segments: vec![], highlight: "#FFD23F".into(), overrides: Default::default() },
            words: vec![],
        }
    }

    fn matte_project() -> Project {
        let t = Time::from_millis;
        let camera = item("camera", 0, 4000, video("video"));
        let mut cutout = item("cutout", 0, 2000, video("video"));
        let Content::Video { look, .. } = &mut cutout.content else { unreachable!() };
        look.matte = Some(MatteRef { media: "matte-camera-1".into(), first: t(9300), invert: false });
        let mut title = item("title", 0, 4000, caption("behind"));
        title.unsupported.insert("captionComposition".into(), serde_json::json!({"mode":"behind-subject"}));
        let mut p = project(vec![
            track(TrackKind::Video, false, vec![cutout]),
            track(TrackKind::Caption, false, vec![title]),
            track(TrackKind::Video, false, vec![camera]),
        ]);
        for (track, id) in p.tracks.iter_mut().zip(["cutouts", "captions", "video"]) {
            track.id = id.into();
        }
        let kind = MediaKind::Video { width: 2, height: 2, duration: t(20000), has_audio: false };
        p.media.insert("video".into(), Media { name: "camera".into(), path: "camera.mp4".into(), kind: kind.clone() });
        p.media.insert("matte-camera-1".into(), Media { name: "matte".into(), path: "mattes/matte-camera-1.mkv".into(), kind });
        p
    }

    fn masked_layer(p: &Project, at: i64) -> Option<(&str, Source<'_>)> {
        plan_at(p, Time::from_millis(at)).into_iter().find(|l| l.matte.is_some()).map(|l| (l.item.id.as_str(), l.source))
    }

    #[test]
    fn zindex_inversions_are_reported_once_per_pair_and_skip_lifted_broll() {
        let t = Time::from_millis;
        let overlay = item("overlay", 0, 6000, caption("halftone"));
        let camera = item("camera", 0, 6000, video("v"));
        let g = |id: &str, s, e, z| Item { z_index: z, ..item(id, s, e, caption(id)) };
        let mut p = project(vec![
            track(TrackKind::Caption, false, vec![overlay]),
            track(TrackKind::Video, false, vec![camera]),
            track(TrackKind::Caption, false, vec![g("g1", 1000, 3000, 1.), g("g2", 2000, 8000, 2.), g("g0", 0, 6000, 0.)]),
        ]);
        for (track, id) in p.tracks.iter_mut().zip(["top", "cam", "gfx"]) {
            track.id = id.into();
        }
        // The compositor agrees: g2 draws above the overlay on the top track.
        let ids: Vec<_> = plan_at(&p, t(2500)).iter().map(|l| l.item.id.as_str()).collect();
        assert_eq!(ids.last(), Some(&"g2"));
        let got: Vec<_> = z_inversions(&p).iter().map(|z| (z.under.1.id.as_str(), z.over.1.id.as_str(), z.span.clone())).collect();
        // The camera (lifted b-roll covering footage) and same-zIndex g0 do not count.
        assert_eq!(got, [("overlay", "g1", t(1000)..t(3000)), ("overlay", "g2", t(2000)..t(6000))]);
        assert!(z_inversions(&p)[0].message().contains("g1 (track gfx, zIndex 1) draws over overlay (track top"));
    }

    #[test]
    fn zindex_inversions_ignore_layout_controls() {
        let switch = item("sw", 0, 3000, Content::LayoutSwitch {
            preset: crate::layout::Preset::SplitHorizontal,
            slots: vec![],
        });
        let zoom = item("zm", 0, 3000, Content::LayoutZoom {
            zoom: crate::layout::Zoom::default(),
        });
        let mut graphic = item("g", 0, 3000, caption("g"));
        graphic.z_index = 1.;
        let mut p = project(vec![
            track(TrackKind::Layout, false, vec![switch, zoom]),
            track(TrackKind::Caption, false, vec![graphic]),
        ]);
        for (track, id) in p.tracks.iter_mut().zip(["layout", "gfx"]) {
            track.id = id.into();
        }
        assert!(z_inversions(&p).is_empty());
    }

    #[test]
    fn zindex_inversions_include_effect_adjustments_and_skip_grade_only_adjustments() {
        let t = Time::from_millis;
        let fx = item("fx", 0, 3000, Content::Adjustment {
            grade: Box::default(),
            effects: vec![serde_json::json!({"type": "halftone"})],
        });
        let grade_only = item("grade", 0, 3000, Content::Adjustment {
            grade: Box::new(ColorWork { preset: Some(("warm".into(), 1.0)), ..Default::default() }),
            effects: vec![],
        });
        let mut graphic = item("g", 500, 2500, caption("g"));
        graphic.z_index = 1.;
        let mut p = project(vec![
            track(TrackKind::Adjustment, false, vec![fx, grade_only]),
            track(TrackKind::Caption, false, vec![graphic]),
        ]);
        for (track, id) in p.tracks.iter_mut().zip(["adj", "gfx"]) {
            track.id = id.into();
        }
        let ids: Vec<_> = plan_at(&p, t(1000)).iter().map(|l| l.item.id.as_str()).collect();
        assert_eq!(ids, ["fx", "g"]);
        let got: Vec<_> = z_inversions(&p)
            .iter()
            .map(|z| (z.under.1.id.as_str(), z.over.1.id.as_str(), z.span.clone()))
            .collect();
        assert_eq!(got, [("fx", "g", t(500)..t(2500))]);
    }

    #[test]
    fn caption_hide_fallback_respects_the_active_matte_range() {
        let t = Time::from_millis;
        let mut p = matte_project();
        let Content::Video { look, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        look.matte_binding = Some(MatteBinding { clip: "camera".into(), from: t(9300), to: t(11300) });
        p.tracks[1].items[0].unsupported.insert(
            "captionComposition".into(),
            serde_json::json!({"mode": "behind-subject", "fallback": "hide"}),
        );
        let layers = |p: &Project, at| {
            plan_at(p, t(at)).into_iter().map(|l| (l.item.id.clone(), l.matte.is_some())).collect::<Vec<_>>()
        };
        assert_eq!(layers(&p, 1000), [("camera".into(), false), ("title".into(), false), ("camera".into(), true)]);
        assert_eq!(layers(&p, 3000), [("camera".into(), false)]);

        let composition = p.tracks[1].items[0].unsupported.get_mut("captionComposition").unwrap();
        composition.as_object_mut().unwrap().remove("fallback");
        assert_eq!(layers(&p, 3000), [("camera".into(), false), ("title".into(), false)]);
    }

    #[test]
    fn legacy_matte_remains_a_standalone_layer_after_save_and_load() {
        let mut p = matte_project();
        p.tracks[2].items[0].start = Time::from_millis(1500);
        let bytes = serde_json::to_vec(&serde_json::json!({"format":"plastic-project","version":1,"project":p})).unwrap();
        let reopened = Project::from_bytes(&bytes).unwrap();
        assert_eq!(masked_layer(&reopened, 1000), Some(("cutout", Source::Video { media: "video", at: Time::from_millis(10300) })));
        assert_eq!(reopened, p);
    }

    #[test]
    fn bound_matte_remaps_to_split_and_ripple_fragments_without_reviving_on_insert() {
        use crate::ops::{apply, Op};
        let t = Time::from_millis;
        let mut p = matte_project();
        let Content::Video { look, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        look.matte_binding = Some(MatteBinding { clip: "camera".into(), from: t(9300), to: t(13300) });
        let original = p.tracks[2].items[0].clone();
        let frame = |at| Source::Video { media: "video", at: t(at) };
        assert_eq!(masked_layer(&p, 1000), Some(("camera", frame(10300))));

        let mut moved = p.clone();
        apply(&mut moved, &Op::AddTrack { id: "other".into(), name: "other".into(), kind: TrackKind::Video, index: 3 }).unwrap();
        apply(&mut moved, &Op::Move { item: "camera".into(), start: t(500), to_track: Some("other".into()) }).unwrap();
        assert_eq!(masked_layer(&moved, 1000), Some(("camera", frame(9800))));
        apply(&mut moved, &Op::SetTrack { track: "other".into(), name: None, visible: None, muted: None, locked: None, solo: None, index: Some(0) }).unwrap();
        assert_eq!(masked_layer(&moved, 1000), None, "the source is now drawn above the title without a second layer");

        let mut ripple = p.clone();
        crate::edit::ripple_delete(&mut ripple, &[(t(1000), t(2500))]);
        assert_eq!(masked_layer(&ripple, 1500), Some(("camera~2", frame(12300))));

        apply(&mut p, &Op::Split { item: "camera".into(), at: t(2000) }).unwrap();
        assert_eq!(masked_layer(&p, 1000), Some(("camera", frame(10300))));
        assert_eq!(masked_layer(&p, 3000), Some(("camera~2", frame(12300))));
        apply(&mut p, &Op::Delete { item: "camera".into() }).unwrap();
        assert_eq!(masked_layer(&p, 1000), None);
        apply(&mut p, &Op::Insert { track: "video".into(), item: Box::new(original) }).unwrap();
        assert_eq!(masked_layer(&p, 1000), None, "a new clip must not inherit the deleted clip's matte");
        assert_eq!(masked_layer(&p, 3000), Some(("camera~2", frame(12300))));
    }

    #[test]
    fn bound_matte_survives_a_three_way_merge_and_tsx_round_trip() {
        let base = matte_project();
        let mut ours = base.clone();
        let Content::Video { look, .. } = &mut ours.tracks[0].items[0].content else { unreachable!() };
        look.matte_binding = Some(MatteBinding { clip: "camera".into(), from: Time::from_millis(9300), to: Time::from_millis(11300) });
        let mut theirs = base.clone();
        theirs.tracks[1].items[0].name = "new title".into();
        let merged = crate::merge::merge(&base, &ours, &theirs);
        assert!(merged.conflicts.is_empty());
        let p = merged.project;
        assert_eq!(p.tracks[1].items[0].name, "new title");
        assert_eq!(masked_layer(&p, 1000), Some(("camera", Source::Video { media: "video", at: Time::from_millis(10300) })));
        let src = crate::tsx::print(&p, "r");
        let mut blank = p.clone();
        blank.tracks.clear();
        let round_trip = crate::tsx::apply(None, &blank, &src, std::path::Path::new("."), true).unwrap();
        assert_eq!(round_trip.project, p);
    }

    #[test]
    fn a_held_source_frame_still_needs_matte_coverage() {
        let t = Time::from_millis;
        for (end, from) in [(t(9300), t(9300)), (t(9400), t(9400) - Time(1))] {
            let mut p = matte_project();
            p.tracks[1].items[0].start = t(3000);
            let Content::Video { speed, .. } = &mut p.tracks[2].items[0].content else { unreachable!() };
            speed.source_end = Some(end);
            let to = from + Time(1);
            assert_eq!(crate::matte::uncovered_cutouts(&p, 1, &p.tracks[1].items[0]), [("camera", from, to)]);
            let Content::Video { look, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
            look.matte_binding = Some(MatteBinding { clip: "camera".into(), from, to });
            assert!(crate::matte::uncovered_cutouts(&p, 1, &p.tracks[1].items[0]).is_empty());
            assert_eq!(masked_layer(&p, 3500), Some(("camera", Source::Video { media: "video", at: end })));
        }
    }

    #[test]
    fn layers_stack_bottom_to_top() {
        let p = project(vec![
            track(TrackKind::Caption, false, vec![item("cap", 0, 1500, caption("hi"))]),
            track(TrackKind::Video, false, vec![item("late", 500, 900, video("b")), item("early", 0, 1000, video("a"))]),
        ]);
        let ids: Vec<_> = plan_at(&p, Time::from_millis(600)).iter().map(|l| l.item.id.as_str()).collect();
        assert_eq!(ids, ["early", "late", "cap"]);
        let early = &plan_at(&p, Time::from_millis(600))[0];
        assert_eq!(early.source, Source::Video { media: "a", at: Time::from_millis(9_900) });
    }

    fn connected_items() -> Vec<Item> {
        let transition = || Transition { preset: "dissolve".into(), duration: Some(Time::from_millis(600)), direction: None, easing: None };
        let mut outgoing = item("a", 0, 1000, video("a"));
        let mut incoming = item("b", 1000, 2000, video("b"));
        let Content::Video { look, .. } = &mut outgoing.content else { panic!() };
        look.transition_out = Some(transition());
        let Content::Video { look, speed, .. } = &mut incoming.content else { panic!() };
        look.transition_in = Some(transition());
        speed.rate = 2.0;
        vec![outgoing, incoming]
    }

    #[test]
    fn connected_preroll_plays_source_handles_before_trim_start() {
        let p = project(vec![track(TrackKind::Video, false, connected_items())]);
        let layers = plan_at(&p, Time::from_millis(700));
        assert_eq!(layers.iter().map(|l| l.item.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(layers[1].local, Time::from_millis(-300));
        assert_eq!(layers[1].source, Source::Video { media: "b", at: Time::from_millis(8_700) });
    }

    #[test]
    fn connected_reverse_preroll_reads_the_handle_after_trim_end() {
        let mut p = project(vec![track(TrackKind::Video, false, connected_items())]);
        let Content::Video { speed, .. } = &mut p.tracks[0].items[1].content else { panic!() };
        speed.reverse = true;
        speed.source_end = Some(Time::from_millis(11_300));
        let at = |ms| {
            plan_at(&p, Time::from_millis(ms)).into_iter()
                .find(|l| l.item.id == "b").unwrap().source
        };
        assert_eq!(at(700), Source::Video { media: "b", at: Time::from_millis(11_900) - Time(706) });
        assert_eq!(at(1000), Source::Video { media: "b", at: Time::from_millis(11_300) - Time(706) });
    }

    #[test]
    fn hidden_incoming_item_does_not_preroll() {
        let mut p = project(vec![track(TrackKind::Video, false, connected_items())]);
        assert_eq!(plan_at(&p, Time::from_millis(700)).len(), 2);
        p.tracks[0].items[1].hidden = true;
        let layers = plan_at(&p, Time::from_millis(700));
        assert_eq!(layers.iter().map(|l| l.item.id.as_str()).collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn preroll_uses_realtime_when_playback_rate_is_invalid() {
        let mut p = project(vec![track(TrackKind::Video, false, connected_items())]);
        let Content::Video { speed, .. } = &mut p.tracks[0].items[1].content else { panic!() };
        speed.rate = 0.0;
        assert_eq!(plan_at(&p, Time::from_millis(700))[1].source, Source::Video { media: "b", at: Time::from_millis(9_000) });
    }

    #[test]
    fn connected_transition_metadata_keeps_shifted_window_and_outgoing_only_glitch() {
        let mut p = project(vec![track(TrackKind::Video, false, connected_items())]);
        let layers = plan_at(&p, Time::from_millis(1100));
        assert_eq!(layers[0].transition_start, Time::from_millis(400));
        assert!(layers[0].transition_in_enabled);
        let Content::Video { look, .. } = &mut p.tracks[0].items[1].content else { panic!() };
        look.transition_in.as_mut().unwrap().preset = "glitch".into();
        let layers = plan_at(&p, Time::from_millis(1100));
        assert_eq!(layers[0].transition_start, Time::from_millis(1000));
        assert!(!layers[0].transition_in_enabled);
    }

    #[test]
    fn adjustments_require_overlapping_spans_and_captions_are_not_graded() {
        let adjustment = |id, start, end| item(id, start, end, Content::Adjustment {
            grade: Box::new(ColorWork { preset: Some((id.into(), 1.0)), ..Default::default() }), effects: vec![],
        });
        let p = project(vec![
            track(TrackKind::Adjustment, false, vec![adjustment("warm", 0, 2000)]),
            track(TrackKind::Adjustment, false, vec![adjustment("cool", 0, 2000)]),
            track(TrackKind::Adjustment, false, vec![adjustment("vintage", 0, 1000)]),
            track(TrackKind::Caption, false, vec![item("caption", 1000, 2000, caption("Hi"))]),
            track(TrackKind::Video, false, vec![item("video", 1000, 2000, video("v"))]),
            track(TrackKind::Adjustment, false, vec![adjustment("cinematic", 0, 2000)]),
        ]);
        let layers = plan_at(&p, Time::from_millis(1000));
        let video = layers.iter().find(|l| l.item.id == "video").unwrap();
        assert_eq!(video.adjustments.iter().map(|g| g.preset.as_ref().unwrap().0.as_str()).collect::<Vec<_>>(), ["cool", "warm"]);
        assert!(layers.iter().find(|l| l.item.id == "caption").unwrap().adjustments.is_empty());
    }

    #[test]
    fn item_holds_its_end_unless_a_neighbour_starts() {
        let p = project(vec![track(TrackKind::Video, false, vec![
            item("a", 0, 1000, video("a")),
            item("b", 1000, 2000, video("b")),
        ])]);
        let at = |ms| plan_at(&p, Time::from_millis(ms)).iter().map(|l| l.item.id.as_str()).collect::<Vec<_>>();
        assert_eq!(at(1000), ["b"]);
        assert_eq!(at(2000), ["b"]);
        assert!(at(2001).is_empty());
    }

    #[test]
    fn active_word_follows_the_playhead() {
        let w = |s, e| Word { text: "w".into(), start: Time::from_millis(s), end: Time::from_millis(e) };
        let words = [w(0, 150), w(200, 500), w(3000, 3400)];
        let at = |ms| active_word(&words, Time::from_millis(ms));
        assert_eq!(at(100), (Some(0), false));
        assert_eq!(at(170), (Some(0), false));
        assert_eq!(at(1200), (Some(1), true));
        assert_eq!(at(2900), (Some(1), false));
        assert_eq!(at(3000), (Some(2), false));
        let late = [w(100, 200)];
        assert_eq!(active_word(&late, Time::ZERO), (None, false));
    }

    #[test]
    fn counts_match_fixture_duration() {
        let p = project(vec![track(TrackKind::Audio, false, vec![item("a", 0, 2_550_818, Content::Audio {
            media: "w".into(),
            src_in: Time::ZERO,
            gain: Gain::UNITY, speed: Default::default(), })])]);
        assert_eq!(frame_count(&p), 153_050);
        assert_eq!(sample_count(&p), 122_440_000);
    }

    #[test]
    fn a_millisecond_rounded_frame_end_adds_no_frame() {
        let audio = |end_ms| project(vec![track(TrackKind::Audio, false, vec![item("a", 0, end_ms, Content::Audio {
            media: "w".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default(), })])]);
        let mut p = audio(14_567);
        p.canvas.fps = 30;
        assert_eq!(frame_count(&p), 437);
        let mut p = audio(14_568);
        p.canvas.fps = 30;
        assert_eq!(frame_count(&p), 438);
        assert_eq!(frames_before(Time::ZERO, 30), 0);
        assert_eq!(frames_before(Time(i64::MIN), 30), 0);
    }

    #[test]
    fn unsorted_items_do_not_hide_active_layers() {
        let p = project(vec![track(TrackKind::Video, false, vec![
            item("future", 2000, 3000, video("b")),
            item("active", 0, 1000, video("a")),
        ])]);
        assert_eq!(plan_at(&p, Time::from_millis(500)).iter().map(|l| l.item.id.as_str()).collect::<Vec<_>>(), ["active"]);
    }

    #[test]
    /// the reference editor's final sort is zIndex, then track order, so a caption on a lower track draws below.
    fn captions_follow_track_order() {
        let p = project(vec![
            track(TrackKind::Video, false, vec![item("video", 0, 1000, video("v"))]),
            track(TrackKind::Caption, false, vec![item("caption", 0, 1000, caption("hi"))]),
        ]);
        assert_eq!(plan_at(&p, Time::from_millis(500)).iter().map(|l| l.item.id.as_str()).collect::<Vec<_>>(), ["caption", "video"]);
    }

    #[test]
    fn hidden_tracks_have_no_audio_segments() {
        let audio = Content::Audio { media: "w".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default(), };
        let mut hidden = track(TrackKind::Audio, false, vec![item("hidden", 0, 1000, audio)]);
        hidden.visible = false;
        let p = project(vec![hidden]);
        assert!(audio_segments(&p).is_empty());
    }

    #[test]
    fn silent_video_has_no_audio_segments() {
        let cam = Content::Video { audio_source: None, media: "cam".into(), src_in: Time::ZERO, audio: Some(Gain::UNITY), look: Look::default(), speed: Default::default(), };
        let mut p = project(vec![track(TrackKind::Video, false, vec![item("cam", 0, 1000, cam)])]);
        p.media.insert("cam".into(), Media { name: "cam".into(), path: "cam.mov".into(), kind: MediaKind::Video { width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false } });
        assert!(audio_segments(&p).is_empty());
    }

    #[test]
    fn sample_boundaries_use_absolute_times_without_span_rounding() {
        let audio = Content::Audio { media: "w".into(), src_in: Time(20_000), gain: Gain::UNITY, speed: Default::default(), };
        let mut clip = item("fractional", 0, 1, audio);
        clip.start = Time(1);
        clip.end = Time(29_401);
        let p = project(vec![track(TrackKind::Audio, false, vec![clip])]);
        let segments = audio_segments(&p);
        assert_eq!((segments[0].dst_start, segments[0].dst_end, segments[0].src_start), (1, 3, 2));
    }

    #[test]
    fn invalid_audio_rates_fall_back_to_realtime_and_reverse_stays_silent() {
        for rate in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let mut content = Content::Audio { media: "w".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Speed { rate, reverse: false, source_end: None, ..Default::default() } };
            let mut p = project(vec![track(TrackKind::Audio, false, vec![item("w", 0, 1000, content.clone())])]);
            let segments = audio_segments(&p);
            assert_eq!(segments.len(), 1);
            assert_eq!((segments[0].src_start, segments[0].dst_end, segments[0].rate), (0, 48_000, 1.0));
            let Content::Audio { speed, .. } = &mut content else { panic!() };
            speed.reverse = true;
            p.tracks[0].items[0].content = content;
            assert!(audio_segments(&p).is_empty());
        }
    }
}

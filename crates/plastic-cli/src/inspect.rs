#![allow(dead_code)]

use crate::visual::{self, DrawWindow};
use anyhow::{Context, Result, bail};
use plastic_core::layout::{self, Frame};
use plastic_core::model::{BlendMode, CaptionStyle, Content, Crop, Item, MediaKind, Project, Track, TrackKind, Transform, Word};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use plastic_core::{motion, plan::active_word};
use plastic_render::caption::{CaptionInput, CaptionPainter};
use plastic_render::text::{TextPaintOptions, TextPainter};
use std::io::BufReader;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// Timeline defects beyond structural problems. `severity` is "error" or "warning".
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finding {
    pub severity: &'static str,
    pub item: Option<String>,
    pub message: String,
    pub fix: String,
}

/// Mean R, G, B (0..255), mean Rec.709 luma, and the % of pixels clipped to black (luma<2) and to white (luma>253), of an RGBA buffer.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Stats {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub luma: f64,
    pub black_pct: f64,
    pub white_pct: f64,
}

// Only the classic preset is measured, at its own size.
const CLASSIC_CAPTION_PX: f64 = 40.0;
const CAPTION_EM_WIDTH: f64 = 0.55;
pub(crate) const LABEL_BAND: u32 = 32;
const MAX_RANGE_TIMES: f64 = 100_000.0;

/// A foreign bundle is recognised by its project.json `format`, not by its folder name.
pub fn is_bundle(path: &Path) -> bool {
    std::fs::read(path.join("project.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|file| file["format"] == plastic_core::format_ids::BUNDLE_FORMAT)
}

pub fn lint_bundle(bundle: &Path) -> Result<serde_json::Value> {
    use serde_json::json;

    let (id, findings) = plastic_core::bundle::lint_bundle_references(bundle)?;
    let errors = findings.iter().filter(|finding| finding.severity == "error").count();
    let warnings = findings.iter().filter(|finding| finding.severity == "warning").count();
    let issues: Vec<_> = findings.into_iter().map(|finding| json!({
        "ruleId": finding.rule, "severity": finding.severity, "description": finding.description,
        "itemIds": finding.item.into_iter().collect::<Vec<_>>(), "suggestion": finding.suggestion,
    })).collect();
    Ok(json!({ "ok": errors == 0, "id": id, "errors": errors, "warnings": warnings, "issues": issues }))
}

/// Timeline defects beyond structural problems.
pub fn lint(p: &Project, dir: &Path) -> Vec<Finding> {
    lint_in(p, dir, None, false, None)
}

pub fn lint_in(p: &Project, dir: &Path, range: Option<&Range<Time>>, no_retakes: bool, export_fps: Option<u32>) -> Vec<Finding> {
    let mut out = Vec::new();
    if range.is_none() {
        if p.item_count() == 0 {
            out.push(finding("warning", None, "timeline is empty".into(), "add items before exporting".into()));
        } else if p.duration() == Time::ZERO {
            out.push(finding("error", None, "project duration is 0s".into(), "add at least one item that ends after 0s".into()));
        }
    }
    for track in &p.tracks {
        overlaps(track, range, &mut out);
        for item in track.items.iter().filter(|item| range.is_none_or(|r| crate::timeline_scope::overlaps(r, item))) {
            check_item(p, dir, track, item, range, &mut out);
        }
    }
    text_findings(p, range, &mut out);
    music_coverage(p, range, &mut out);
    occluded_broll(p, dir, range, &mut out);
    for item in p.tracks.iter().flat_map(|t| &t.items).filter(|item| range.is_none_or(|r| crate::timeline_scope::overlaps(r, item))) {
        for message in item.dead_settings(p) {
            out.push(finding("warning", Some(&item.id), message, "fix the name or remove the setting".to_string()));
        }
    }
    for z in plastic_core::plan::z_inversions(p).iter().filter(|z| intersect(z.span.clone(), range).is_some()) {
        let ((_, under), (_, over)) = (z.under, z.over);
        let fix = if under.z_index < 0.0 && over.z_index <= 0.0 {
            format!("remove {}'s negative zIndex or set it above {} to draw it on top", under.id, over.z_index)
        } else if under.z_index < 0.0 {
            format!("give {} a zIndex above {} to draw it on top", under.id, over.z_index)
        } else {
            format!("give {} a zIndex above {} to draw it on top, or remove {}'s zIndex", under.id, over.z_index, over.id)
        };
        out.push(finding("warning", Some(&under.id), z.message(), fix));
    }
    black_gaps_in(p, range, &mut out);
    out.extend(crate::joins::track_gaps::findings(p, range, export_fps));
    out.extend(crate::joins::fragment_findings(p, dir, range, no_retakes));
    out.extend(crate::joins::ramp_findings(p, range));
    let retakes = if no_retakes { Default::default() } else { crate::joins::retakes_at_joins_in(p, dir, range) };
    out.extend(retakes.matches.into_iter().map(|retake| {
        let earlier = retake.earlier;
        let last = retake.last;
        let label = retake.evidence.finding();
        let words = retake.words.join(" ");
        let mut message = match retake.evidence {
            crate::joins::RetakeEvidence::AcrossJoin => format!(
                "retake/{label} {:.3}s: \"{words}\" in {} at {:.3}–{:.3}s; last take {} at {:.3}–{:.3}s across the join",
                retake.timeline_time, earlier.media, earlier.source_from,
                earlier.source_to, last.media, last.source_from, last.source_to,
            ),
            crate::joins::RetakeEvidence::SkippedSource => format!(
                "{label} at {:.3}s: played take {} at {:.3}–{:.3}s; last take {} at {:.3}–{:.3}s in the skipped source: \"{words}\"",
                retake.timeline_time, earlier.media, earlier.source_from,
                earlier.source_to, last.media, last.source_from, last.source_to,
            ),
        };
        if let Some(concern) = retake.concern {
            message.push_str("; ");
            message.push_str(&concern);
        }
        if let Some(pause) = retake.leading_pause {
            message.push_str(&format!(
                "; {:.3}s pause at source {:.3}–{:.3}s before {:?} (outside the later take)",
                pause.end - pause.start, pause.start, pause.end, retake.words[0],
            ));
        }
        finding("warning", Some(&retake.item), message,
            "Review the two takes with jumpcut --retakes --dry-run.".into())
    }));
    out.extend(retakes.errors.into_iter().map(|(media, error)| finding(
        "warning", None, format!("could not check retakes for {media}: {error}"),
        "Check that the source and local Whisper model are readable.".into(),
    )));
    if range.is_none() {
        for id in orphaned_graphics(p) {
            out.push(finding("warning", None, format!("code media {id} is not used by any item"),
                "apply the timeline TSX to remove the unused graphic record".into()));
        }
    }
    out
}

fn intersect(span: Range<Time>, range: Option<&Range<Time>>) -> Option<Range<Time>> {
    let span = match range {
        Some(range) => span.start.max(range.start)..span.end.min(range.end),
        None => span,
    };
    (span.start < span.end).then_some(span)
}

#[derive(Clone, Copy)]
struct Bounds { left: f32, top: f32, right: f32, bottom: f32 }

impl Bounds {
    fn intersection(self, other: Self) -> Option<Self> {
        let bounds = Self {
            left: self.left.max(other.left), top: self.top.max(other.top),
            right: self.right.min(other.right), bottom: self.bottom.min(other.bottom),
        };
        (bounds.area() > 0.0).then_some(bounds)
    }

    fn area(self) -> f32 {
        (self.right - self.left).max(0.0) * (self.bottom - self.top).max(0.0)
    }

    fn contains(self, other: Self) -> bool {
        self.left <= other.left && self.top <= other.top
            && self.right >= other.right && self.bottom >= other.bottom
    }
}

fn painted_bounds((w, h): (u32, u32), rgba: &[u8], crop: Crop, t: Transform) -> Option<Bounds> {
    if w == 0 || h == 0 || t.scale <= 0.0 {
        return None;
    }
    let (mut l, mut u, mut r, mut b) = (w, h, 0, 0);
    for (i, _) in rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, px)| px[3] > 0) {
        let (x, y) = (i as u32 % w, i as u32 / w);
        l = l.min(x);
        u = u.min(y);
        r = r.max(x + 1);
        b = b.max(y + 1);
    }
    let (w, h) = (w as f32, h as f32);
    let ink = Bounds { left: l as f32, top: u as f32, right: r as f32, bottom: b as f32 };
    let ink = ink.intersection(Bounds {
        left: w * crop.left / 100.0, top: h * crop.top / 100.0,
        right: w * (1.0 - crop.right / 100.0), bottom: h * (1.0 - crop.bottom / 100.0),
    })?;
    let (sin, cos) = t.rotation.to_radians().sin_cos();
    let mut rect = Bounds { left: f32::INFINITY, top: f32::INFINITY, right: f32::NEG_INFINITY, bottom: f32::NEG_INFINITY };
    for x in [ink.left, ink.right] {
        let dx = (x - w / 2.0) * t.scale * if t.flip_x { -1.0 } else { 1.0 };
        for y in [ink.top, ink.bottom] {
            let dy = (y - h / 2.0) * t.scale;
            let (x, y) = (t.x + dx * cos - dy * sin, t.y + dx * sin + dy * cos);
            rect = Bounds { left: rect.left.min(x), top: rect.top.min(y), right: rect.right.max(x), bottom: rect.bottom.max(y) };
        }
    }
    Some(rect)
}

struct TextBlock<'a> {
    item: &'a Item,
    track: &'a str,
    span: Span,
    draw_start: Time,
    transition_in_enabled: bool,
}

#[derive(Default)]
struct TextRender {
    captions: Option<CaptionPainter>,
    titles: Option<TextPainter>,
}

impl TextRender {
    fn sample(&mut self, p: &Project, block: &TextBlock<'_>, t: Time) -> Option<(Bounds, Option<f32>)> {
        let (w, h) = (p.canvas.width, p.canvas.height);
        let local = t - block.item.start;
        let layout = Frame::at(p, t);
        if layout.dim.is_some_and(|dim| dim <= 0.0) {
            return None;
        }
        match &block.item.content {
            Content::Caption { text, style, words } => {
                let input = CaptionInput { text, words, style, since_start: local, project_height: h };
                let frame = self.captions.get_or_insert_with(CaptionPainter::new).paint(&input, w, h)?;
                if frame.opacity <= 0.0 {
                    return None;
                }
                let transform = Transform { x: frame.x, y: frame.y, scale: frame.scale,
                    rotation: style.transform.map_or(0.0, |t| t.rotation), flip_x: false };
                let size = (frame.raster.width, frame.raster.height);
                let bounds = painted_bounds(size, &frame.raster.rgba, style.overrides.crop.unwrap_or_default(), transform)?;
                Some((bounds, frame.raster.font_px.map(|px| px * frame.scale)))
            }
            Content::Text { text, style, look } => {
                let design = h as f32 / 1080.0;
                let anim = motion::animate(look, local);
                let no_in;
                let base = if block.transition_in_enabled {
                    look
                } else {
                    no_in = plastic_core::model::Look { transition_in: None, ..look.clone() };
                    &no_in
                };
                let fx = motion::transition(base, block.draw_start, block.item.end, t, w, h);
                let (shown, tf) = motion::text_frame(text, style, local, block.item.end - block.item.start);
                let style = &*tf.map_or(std::borrow::Cow::Borrowed(style), |f| f.style(style));
                if anim.opacity * fx.opacity * tf.map_or(1.0, |f| f.opacity) <= 0.0 {
                    return None;
                }
                let opts = TextPaintOptions { chars: tf.and_then(|f| f.chars), box_radius: anim.radius,
                    blur: tf.map_or(0.0, |f| f.blur), border_progress: tf.and_then(|f| f.border_progress), letters: tf.and_then(|f| f.letters) };
                let raster = self.titles.get_or_insert_with(TextPainter::new).paint(&shown, style, w, h, opts);
                let mut transform = Transform {
                    x: anim.x + (fx.dx + tf.map_or(0.0, |f| f.dx)) / design,
                    y: anim.y + (fx.dy + tf.map_or(0.0, |f| f.dy)) / design,
                    scale: anim.scale * fx.scale * tf.map_or(1.0, |f| f.scale),
                    rotation: anim.rotation + fx.rotation + tf.map_or(0.0, |f| f.rotation),
                    flip_x: look.transform.flip_x,
                };
                let size = (raster.width, raster.height);
                let slot = layout.slot(block.track);
                if let Some(slot) = slot {
                    layout::cover(&mut transform, slot, (w, h), size, f64::from(design));
                }
                if let Some(zoom) = layout.zoom {
                    layout::zoom(&mut transform, zoom, (w, h), f64::from(design));
                }
                transform.x *= design;
                transform.y *= design;
                let mut bounds = painted_bounds(size, &raster.rgba, fx.crop.unwrap_or(anim.crop), transform)?;
                if let Some(slot) = slot {
                    let [l, u, r, b] = layout::clip_rect(slot, layout.zoom, (w, h));
                    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
                    bounds = bounds.intersection(Bounds { left: l as f32 - hw, top: u as f32 - hh, right: r as f32 - hw, bottom: b as f32 - hh })?;
                }
                Some((bounds, Some(raster.font_px * transform.scale)))
            }
            _ => None,
        }
    }
}

fn caption_spans(item: &Item, style: &CaptionStyle, words: &[Word]) -> Vec<Span> {
    let duration = item.end - item.start;
    let mut spans = Vec::new();
    let mut add = |span: Span, words: &[Word]| {
        let start = span.start.max(Time::ZERO);
        let end = span.end.min(duration);
        if style.preset == "spotlight" {
            for word in words {
                let span = start.max(word.start)..end.min(word.end);
                if span.start < span.end {
                    spans.push(item.start + span.start..item.start + span.end);
                }
            }
        } else if start < end {
            spans.push(item.start + start..item.start + end);
        }
    };
    if style.segments.is_empty() {
        add(Time::ZERO..duration, words);
    } else {
        for segment in &style.segments {
            add(segment.start..segment.end, &segment.words);
        }
    }
    spans
}

fn text_findings(p: &Project, range: Option<&Range<Time>>, out: &mut Vec<Finding>) {
    let (w, h) = (p.canvas.width, p.canvas.height);
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    let canvas = Bounds { left: -hw, top: -hh, right: hw, bottom: hh };
    let mut render = TextRender::default();
    let mut blocks = Vec::new();
    let mattes = plastic_core::plan::mattes_in_use(p);
    for track in p.tracks.iter().filter(|t| t.visible && t.items.iter().any(text_item)) {
        for window in visual::draw_windows(track).filter(|window| text_item(window.item) && !mattes.contains(window.item.id.as_str())) {
            let Some(in_range) = intersect(window.span.clone(), range) else { continue };
            let item = window.item;
            let kind = if matches!(item.content, Content::Caption { .. }) { "caption" } else { "text" };
            let mut outside = None;
            let mut minimum_px: Option<f32> = None;
            let spans = match &item.content {
                Content::Caption { style, words, .. } if style.opacity > 0.0 => caption_spans(item, style, words),
                Content::Text { text, .. } if !text.trim().is_empty() => std::iter::once(window.span.clone()).collect(),
                _ => continue,
            };
            for span in spans.into_iter().filter_map(|span| {
                intersect(span, range.map(|_| &in_range))
            }) {
                let t = midpoint(span.start, span.end);
                let block = TextBlock { item, track: &track.id, span, draw_start: window.span.start, transition_in_enabled: window.transition_in_enabled };
                if let Some((bounds, size)) = render.sample(p, &block, t) {
                    let clipped = canvas.intersection(bounds);
                    if !canvas.contains(bounds) {
                        outside = Some(outside.unwrap_or(false) || clipped.is_none());
                    }
                    if clipped.is_some() && let Some(size) = size {
                        minimum_px = Some(minimum_px.map_or(size, |current| current.min(size)));
                    }
                }
                blocks.push(block);
            }
            if let Some(entirely) = outside {
                let location = if entirely { "is outside" } else { "extends beyond" };
                out.push(finding("warning", Some(&item.id), format!("{kind} {} {location} the canvas", item.id),
                    format!("move {} back into the canvas", item.id)));
            }
            let floor = h as f32 * 0.015;
            if let Some(px) = minimum_px.filter(|px| *px < floor) {
                out.push(finding("warning", Some(&item.id), format!("text {} renders at {px:.1}px, below the {floor:.1}px legibility floor", item.id),
                    format!("increase the font size or scale of {}", item.id)));
            }
        }
    }
    blocks.sort_by_key(|block| block.span.start);
    let mut reported = std::collections::HashSet::new();
    for (i, a) in blocks.iter().enumerate() {
        for b in blocks[i + 1..].iter().take_while(|b| b.span.start < a.span.end) {
            let end = a.span.end.min(b.span.end);
            if a.item.id == b.item.id || end - b.span.start <= Time::from_millis(1) {
                continue;
            }
            let mut pair = [a.item.id.as_str(), b.item.id.as_str()];
            pair.sort_unstable();
            if reported.contains(&pair) {
                continue;
            }
            let t = midpoint(b.span.start, end);
            let Some(a_bounds) = render.sample(p, a, t).and_then(|(bounds, _)| canvas.intersection(bounds)) else { continue };
            let Some(b_bounds) = render.sample(p, b, t).and_then(|(bounds, _)| canvas.intersection(bounds)) else { continue };
            let Some(overlap) = a_bounds.intersection(b_bounds) else { continue };
            let ratio = overlap.area() / a_bounds.area().min(b_bounds.area());
            if ratio <= 0.2 || !reported.insert(pair) {
                continue;
            }
            let (from, to) = (b.span.start.secs(), end.secs());
            out.push(finding("warning", Some(&b.item.id),
                format!("text {} collides with {} in the canvas from {from:.3}s to {to:.3}s ({:.0}% of the smaller block)", b.item.id, a.item.id, ratio * 100.0),
                format!("reposition {} or retime one of the text items", b.item.id)));
        }
    }
}

fn text_item(item: &Item) -> bool {
    if item.hidden || item.start < Time::ZERO || item.start >= item.end {
        return false;
    }
    match &item.content {
        Content::Text { text, .. } => !text.trim().is_empty(),
        Content::Caption { text, style, words } => {
            !text.trim().is_empty() || !words.is_empty()
                || style.segments.iter().any(|segment| !segment.text.trim().is_empty() || !segment.words.is_empty())
        }
        _ => false,
    }
}

fn midpoint(start: Time, end: Time) -> Time {
    start + Time((end - start).0 / 2)
}

type Span = std::ops::Range<Time>;

fn merged_spans(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by_key(|span| span.start);
    let mut merged: Vec<Span> = Vec::new();
    for span in spans {
        if let Some(last) = merged.last_mut().filter(|last| span.start <= last.end) {
            last.end = last.end.max(span.end);
        } else {
            merged.push(span);
        }
    }
    merged
}

fn uncovered(span: Span, coverage: &[Span], tolerance: Time) -> Vec<Span> {
    let mut from = span.start;
    let mut gaps = Vec::new();
    for covered in &coverage[coverage.partition_point(|cover| cover.end <= span.start)..] {
        let next = covered.start.min(span.end);
        if next - from > tolerance {
            gaps.push(from..next);
        }
        from = from.max(covered.end);
        if from >= span.end {
            return gaps;
        }
    }
    if span.end - from > tolerance {
        gaps.push(from..span.end);
    }
    gaps
}

fn picture_item(item: &Item) -> bool {
    !item.hidden && item.start < item.end && matches!(item.content, Content::Video { .. } | Content::Image { .. })
        && visual::look(item).is_some_and(|look| look.opacity > 0.0 || !look.keyframes.is_empty())
}

fn music_coverage(p: &Project, window: Option<&Range<Time>>, out: &mut Vec<Finding>) {
    let picture = merged_spans(p.tracks.iter().filter(|track| {
        track.visible && matches!(track.kind, TrackKind::Video | TrackKind::Layout)
    }).flat_map(|track| &track.items).filter(|item| picture_item(item))
        .map(|item| item.start..item.end).collect());
    if picture.is_empty() {
        return;
    }
    let solo = p.tracks.iter().any(|track| track.solo);
    let mut bed = Vec::new();
    for track in p.tracks.iter().filter(|track| track.kind == TrackKind::Audio && track.visible && !track.muted && (!solo || track.solo)) {
        let track_labels = [track.id.as_str(), track.name.as_str()];
        let named_music = has_role(&track_labels, &["music", "bgm"]);
        let named_non_music = dialogue_or_fx(&track_labels);
        for item in track.items.iter().filter(|item| !item.hidden) {
            let Content::Audio { media, src_in, gain, speed } = &item.content else { continue };
            let Some(record) = p.media.get(media) else { continue };
            let generated = record.name.starts_with("music-") || media.starts_with("music-");
            let voiceover = item.unsupported.get("voiceoverText").and_then(serde_json::Value::as_str)
                .is_some_and(|text| !text.trim().is_empty());
            let background = matches!(record.kind, MediaKind::Audio { .. })
                && !named_non_music && !dialogue_or_fx(&[&item.name, media, &record.name]);
            if voiceover || !(named_music || generated || background) || gain.is_silent() || speed.reverse
                || speed.constant(&item.id).is_err()
            {
                continue;
            }
            let Some(duration) = media_duration(p, media) else { continue };
            let ceiling = speed.source_end.map_or(duration, |end| end.min(duration));
            let available = (ceiling - *src_in).secs().max(0.0) / f64::from(speed.rate);
            let Some(length) = Time::try_from_secs(available.min((item.end - item.start).secs())) else { continue };
            let end = item.start + length;
            if end > item.start {
                bed.push(item.start..end);
            }
        }
    }
    if bed.is_empty() {
        return; // An edit need not use music.
    }
    let bed = merged_spans(bed);
    let picture_end = picture.last().expect("picture is not empty").end;
    let music_end = bed.last().expect("music is not empty").end;
    if music_end - picture_end > Time::of_frame(1, p.canvas.fps)
        && intersect(picture_end..music_end, window).is_some()
    {
        out.push(finding("warning", None, format!("music extends beyond the picture from {:.3}s to {:.3}s",
            picture_end.secs(), music_end.secs()),
            "trim or fade the music at the last picture frame, or leave the tail if intentional".into()));
    }
    for range in picture {
        for gap in uncovered(range, &bed, Time::of_frame(1, p.canvas.fps)) {
            if intersect(gap.clone(), window).is_none() {
                continue;
            }
            // Keep the endpoint tolerance, but don't apply it to a break inside the bed.
            if (gap.start < bed[0].start || gap.end > bed[bed.len() - 1].end)
                && gap.end - gap.start <= Time::from_millis(2000)
            {
                continue;
            }
            let (start, end) = (gap.start.secs(), gap.end.secs());
            out.push(finding("warning", None, format!("music does not cover the picture from {start:.3}s to {end:.3}s"),
                "extend or loop the music bed over this range, or leave it silent if intentional".into()));
        }
    }
}

pub(crate) fn has_role(names: &[&str], roles: &[&str]) -> bool {
    names.iter().flat_map(|name| name.split(|c: char| !c.is_alphanumeric()))
        .any(|word| roles.iter().any(|role| word.eq_ignore_ascii_case(role)))
}

fn dialogue_or_fx(names: &[&str]) -> bool {
    has_role(names, &["dialogue", "dialog", "voice", "voiceover", "narration", "speech", "sfx", "soundfx"])
        || names.iter().any(|name| {
            let mut sound = false;
            for word in name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
                if sound && ["effect", "effects", "fx"].iter().any(|role| word.eq_ignore_ascii_case(role)) {
                    return true;
                }
                sound = word.eq_ignore_ascii_case("sound");
            }
            false
        })
}

fn named_broll(track: &Track) -> bool {
    [&track.id, &track.name].iter().any(|name| {
        let role = name.to_ascii_lowercase().replace(['-', '_', ' '], "");
        role.starts_with("broll") || role.starts_with("cutaway")
    })
}

fn occluded_broll(p: &Project, dir: &Path, range: Option<&Range<Time>>, out: &mut Vec<Finding>) {
    let has_layout = layout::has_controls(p);
    let available: std::collections::HashSet<_> = p.media.keys().filter(|id| {
        p.media_path(dir, id).is_some_and(|path| path.is_file())
    }).map(String::as_str).collect();
    let renders = |item: &Item| picture_item(item) && item.content.media().is_some_and(|id| available.contains(id));
    let tracks: Vec<_> = p.tracks.iter().enumerate().filter(|(_, track)| track.visible && track.kind == TrackKind::Video).collect();
    let score = |track: &Track| track.items.iter().filter(|item| renders(item))
        .map(|item| 10.0 + (item.end - item.start).secs()).sum::<f64>();
    let Some((main_index, main)) = tracks.iter().copied().filter(|(_, track)| !named_broll(track)).max_by(|(ai, a), (bi, b)| {
        score(a).total_cmp(&score(b)).then_with(|| bi.cmp(ai))
    }) else { return };
    let covers: Vec<_> = visual::draw_windows(main).filter(|window| {
        renders(window.item) && opaque_video_size(p, window.item).is_some()
            && (has_layout || cover_bounds(p, window.item, &main.id, None).is_some_and(|bounds| bounds.contains(picture_canvas(p))))
    }).collect();
    if covers.is_empty() {
        return;
    }
    let main_cuts: std::collections::HashSet<_> = main.items.iter().filter(|item| renders(item))
        .map(|item| (item.start, item.end)).collect();
    let mut by_z = std::collections::HashMap::new();
    for (index, track) in tracks.into_iter().filter(|(index, _)| *index != main_index) {
        let items = || track.items.iter().filter(|item| renders(item));
        // An alternate angle with the same edit points is not a series of cutaways.
        if !named_broll(track) && items().nth(1).is_some()
            && items().all(|item| main_cuts.contains(&(item.start, item.end)))
        {
            continue;
        }
        for window in visual::draw_windows(track).filter(|window| renders(window.item)) {
            let Some(span) = intersect(window.span, range) else { continue };
            let item = window.item;
            let above_at_equal_z = main_index < index;
            let above = |clip: &DrawWindow<'_>| {
                let order = clip.item.z_index.total_cmp(&item.z_index);
                order.is_gt() || (above_at_equal_z && order.is_eq())
            };
            let coverage = by_z.entry((item.z_index.to_bits(), above_at_equal_z)).or_insert_with(|| {
                merged_spans(covers.iter().filter(|clip| above(clip)).map(|clip| clip.span.clone()).collect())
            });
            if !uncovered(span.clone(), coverage, Time::ZERO).is_empty() {
                continue;
            }
            if !has_layout || layout_occludes(p, &span, track, main, covers.iter().filter(|clip| above(clip))) {
                out.push(finding("warning", Some(&item.id), format!("b-roll {} is hidden behind main video on track {}", item.id, main.name),
                    format!("move {} above {} or reframe the main video", item.id, main.name)));
            }
        }
    }
}

fn opaque_video_size(p: &Project, item: &Item) -> Option<(u32, u32)> {
    let Content::Video { media, look, .. } = &item.content else { return None };
    let MediaKind::Video { width, height, .. } = p.media.get(media)?.kind else { return None };
    if look.opacity < 1.0 || look.blend != BlendMode::Normal || look.radius_px > 0.0
        || look.matte.is_some() || look.source_mattes.is_some() || look.matte_binding.is_some()
        || !look.keyframes.is_empty() || look.transition_in.is_some() || look.transition_out.is_some()
        || look.transform.rotation != 0.0 || look.crop != Crop::default() || look.blur > 0.0 || !look.fx.is_empty()
        || width == 0 || height == 0
    {
        return None;
    }
    Some((width, height))
}

fn picture_canvas(p: &Project) -> Bounds {
    Bounds { left: 0.0, top: 0.0, right: p.canvas.width as f32, bottom: p.canvas.height as f32 }
}

fn slot_bounds(p: &Project, frame: Option<&Frame<'_>>, track: &str) -> Option<Bounds> {
    let canvas = picture_canvas(p);
    let Some(frame) = frame else { return Some(canvas) };
    let Some(slot) = frame.slot(track) else { return Some(canvas) };
    let [left, top, right, bottom] = layout::clip_rect(slot, frame.zoom, (p.canvas.width, p.canvas.height)).map(|edge| edge as f32);
    canvas.intersection(Bounds { left, top, right, bottom })
}

fn cover_bounds(p: &Project, item: &Item, track: &str, frame: Option<&Frame<'_>>) -> Option<Bounds> {
    let size = opaque_video_size(p, item)?;
    let mut t = visual::look(item)?.transform;
    let canvas = (p.canvas.width, p.canvas.height);
    let (w, h) = (canvas.0 as f32, canvas.1 as f32);
    let design = h / 1080.0;
    if let Some(slot) = frame.and_then(|frame| frame.slot(track)) {
        layout::cover(&mut t, slot, canvas, size, f64::from(design));
    }
    if let Some(zoom) = frame.and_then(|frame| frame.zoom) {
        layout::zoom(&mut t, zoom, canvas, f64::from(design));
    }
    let (sw, sh) = (size.0 as f32, size.1 as f32);
    let scale = (w / sw).min(h / sh) * t.scale;
    let (x, y) = (w / 2.0 + t.x * design, h / 2.0 + t.y * design);
    let (hw, hh) = (sw * scale / 2.0, sh * scale / 2.0);
    slot_bounds(p, frame, track)?.intersection(Bounds { left: x - hw, top: y - hh, right: x + hw, bottom: y + hh })
}

fn layout_occludes<'a>(
    p: &Project, span: &Span, track: &Track, main: &Track,
    covers: impl Iterator<Item = &'a DrawWindow<'a>>,
) -> bool {
    let covers: Vec<_> = covers.filter(|clip| clip.span.start < span.end && clip.span.end > span.start).collect();
    let fps = p.canvas.fps;
    let frames = span.start.frame_ceil(fps)..span.end.frame_ceil(fps);
    let mut had_region = false;
    frames.into_iter().all(|k| {
        let time = Time::of_frame(k, fps);
        let frame = Frame::at(p, time);
        // Treat the whole b-roll slot as potentially visible, even if the
        // actual b-roll is cropped or animated within it.
        let Some(region) = slot_bounds(p, Some(&frame), &track.id) else { return true };
        had_region = true;
        frame.dim.is_none() && covers.iter().any(|clip| {
            clip.span.contains(&time) && cover_bounds(p, clip.item, &main.id, Some(&frame))
                .is_some_and(|cover| cover.contains(region))
        })
    }) && had_region
}

pub(crate) fn orphaned_graphics(p: &Project) -> Vec<String> {
    let used: std::collections::HashSet<_> = p.tracks.iter().flat_map(|t| &t.items)
        .flat_map(|i| i.content.media_sources()).chain(p.media.values().filter_map(|m| {
            match &m.kind {
                MediaKind::Code { assets, .. } => Some(assets.values().map(|a| a.media())),
                _ => None,
            }
        }).flatten()).collect();
    p.media.iter().filter(|(id, m)| matches!(m.kind, MediaKind::Code { .. }) && !used.contains(id.as_str()))
        .map(|(id, _)| id.clone()).collect()
}

/// Mean R, G, B (0..255), mean Rec.709 luma, and the % of pixels clipped to black (luma<2) and to white (luma>253), of an RGBA buffer.
/// Alpha is ignored. An empty buffer gives all zeros.
pub fn stats(rgba: &[u8]) -> Stats {
    let n = rgba.len() / 4;
    if n == 0 {
        return Stats { r: 0.0, g: 0.0, b: 0.0, luma: 0.0, black_pct: 0.0, white_pct: 0.0 };
    }
    let (mut r, mut g, mut b, mut luma) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut black, mut white) = (0usize, 0usize);
    for px in rgba.as_chunks::<4>().0 {
        let (pr, pg, pb) = (f64::from(px[0]), f64::from(px[1]), f64::from(px[2]));
        let y = 0.2126 * pr + 0.7152 * pg + 0.0722 * pb;
        r += pr;
        g += pg;
        b += pb;
        luma += y;
        if y < 2.0 {
            black += 1;
        }
        if y > 253.0 {
            white += 1;
        }
    }
    let n = n as f64;
    Stats {
        r: r / n,
        g: g / n,
        b: b / n,
        luma: luma / n,
        black_pct: 100.0 * black as f64 / n,
        white_pct: 100.0 * white as f64 / n,
    }
}

/// Mean absolute difference per channel (0..255) and PSNR (dB; f64::INFINITY when equal) between two RGBA buffers of equal size.
/// Only R, G and B are compared; alpha is ignored.
pub fn compare(a: &[u8], b: &[u8]) -> Result<(f64, f64)> {
    if !a.len().is_multiple_of(4) || !b.len().is_multiple_of(4) {
        bail!("cannot compare incomplete RGBA pixels ({} and {} bytes)", a.len(), b.len());
    }
    if a.len() != b.len() {
        bail!("cannot compare RGBA buffers of {} and {} bytes", a.len(), b.len());
    }
    let (mut abs_sum, mut sq_sum, mut count) = (0.0f64, 0.0f64, 0usize);
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        for (x, y) in pa[..3].iter().zip(&pb[..3]) {
            let d = f64::from(*x) - f64::from(*y);
            abs_sum += d.abs();
            sq_sum += d * d;
            count += 1;
        }
    }
    if count == 0 {
        return Ok((0.0, f64::INFINITY));
    }
    let mad = abs_sum / count as f64;
    let mse = sq_sum / count as f64;
    let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
    Ok((mad, psnr))
}

/// Tiles image files into one contact sheet (png, jpg, or bmp by extension) with `columns` columns, each tile `tile_width` wide; labels are drawn under tiles with ffmpeg drawtext when available, else burned into the top-left corner of each tile in Rust.
pub fn contact_sheet(frames: &[PathBuf], labels: &[String], columns: usize, tile_width: u32, out: &Path) -> Result<()> {
    sheet(frames, labels, columns, tile_width, out, true)
}

/// Like [`contact_sheet`], but always burns labels into the tile corners, so the sheet's size and layout
/// do not depend on whether this ffmpeg has drawtext.
pub fn burned_contact_sheet(frames: &[PathBuf], labels: &[String], columns: usize, tile_width: u32, out: &Path) -> Result<()> {
    sheet(frames, labels, columns, tile_width, out, false)
}

fn sheet(frames: &[PathBuf], labels: &[String], columns: usize, tile_width: u32, out: &Path, drawtext: bool) -> Result<()> {
    if frames.is_empty() {
        bail!("contact sheet needs at least one frame");
    }
    if columns == 0 || tile_width == 0 {
        bail!("contact sheet needs at least one column and a tile width above 0");
    }
    if !labels.is_empty() && labels.len() != frames.len() {
        bail!("{} labels for {} frames", labels.len(), frames.len());
    }
    let jpeg = match out.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png" | "bmp") => false,
        Some("jpg" | "jpeg") => true,
        _ => bail!("contact sheet must be written as .png, .jpg, or .bmp: {}", out.display()),
    };
    let (w0, h0) = frame_size(&frames[0])?;
    // Round up: ffmpeg's aspect-preserving scale rounds to the nearest pixel, so a floored box can be one
    // pixel shorter than a portrait tile (480 x 853.3 for 9:16) and the pad step then refuses it.
    let tile_height = u32::try_from((u64::from(tile_width) * u64::from(h0)).div_ceil(u64::from(w0.max(1))).max(1)).context("tile height overflows")?;
    let columns = columns.min(frames.len());
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }

    // Without drawtext (or when it fails, for example with no usable font) the labels are burned into
    // copies of the frames in Rust, so a tile always carries its label.
    if !labels.is_empty() {
        if drawtext && drawtext_available()? && run_sheet(frames, Some(labels), columns, tile_width, tile_height, out, jpeg).is_ok() {
            return Ok(());
        }
        return run_burned_sheet(frames, labels, columns, tile_width, tile_height, out, jpeg);
    }
    run_sheet(frames, None, columns, tile_width, tile_height, out, jpeg)
}

fn run_burned_sheet(frames: &[PathBuf], labels: &[String], columns: usize, tile_width: u32, tile_height: u32, out: &Path, jpeg: bool) -> Result<()> {
    let scratch = unique_scratch_dir()?;
    let result = (|| {
        let burned = frames
            .iter()
            .zip(labels)
            .enumerate()
            .map(|(i, (frame, label))| {
                let dst = scratch.join(format!("burned-{i}.png"));
                let decoded = scratch.join(format!("decoded-{i}.png"));
                burn_label(frame, label, tile_width, &dst, &decoded)?;
                Ok(dst)
            })
            .collect::<Result<Vec<_>>>()?;
        run_sheet(&burned, None, columns, tile_width, tile_height, out, jpeg)
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// 5x7 glyph rows (bit 4 is the left column). Letters share one shape for both cases; unknown characters are a box.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        ' ' => [0; 7],
        '.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        ':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0b11111],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '?' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0b00000, 0b00100],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

fn is_png(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let mut magic = [0u8; 8];
    file.read_exact(&mut magic).is_ok() && magic == *b"\x89PNG\r\n\x1a\n"
}

fn read_tile_rgba(src: &Path, decoded: &Path) -> Result<(u32, u32, Vec<u8>)> {
    if is_png(src)
        && let Ok(rgba) = read_rgba(src)
    {
        return Ok(rgba);
    }
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(src)
        .args(["-frames:v", "1", "-update", "1", "-y"])
        .arg(decoded)
        .output()
        .context("run ffmpeg")?;
    if !output.status.success() {
        bail!("ffmpeg could not decode {}: {}", src.display(), String::from_utf8_lossy(&output.stderr).trim());
    }
    read_rgba(decoded)
}

pub(crate) fn read_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut dec = png::Decoder::new(BufReader::new(file));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().with_context(|| format!("read PNG header {}", path.display()))?;
    let mut buf = vec![0; reader.output_buffer_size().context("PNG too large")?];
    let info = reader.next_frame(&mut buf).with_context(|| format!("decode {}", path.display()))?;
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        other => bail!("unsupported PNG colour type {other:?} in {}", path.display()),
    };
    Ok((info.width, info.height, rgba))
}

/// Writes a copy of `src` as a PNG with `label` in white on a semi-opaque black box in the top-left corner.
/// The text is about 1/14 of the tile height (at least 7 px) once the frame is scaled to `tile_width`.
fn burn_label(src: &Path, label: &str, tile_width: u32, dst: &Path, decoded: &Path) -> Result<()> {
    let (w, h, mut px) = read_tile_rgba(src, decoded)?;
    let k = f64::from(w) / f64::from(tile_width);
    let tile_height = (f64::from(tile_width) * f64::from(h) / f64::from(w.max(1))).ceil();
    let text_height = (tile_height / 14.0).max(7.0);
    let s = ((text_height / 7.0 * k).round() as u32).max(1);
    let (w, h) = (w as usize, h as usize);
    let s = s as usize;
    let chars: Vec<char> = label.chars().collect();
    // Only as many characters as fit across the frame (each is 5 cells wide plus 1 gap, with a 1-cell margin each side).
    let fit = (w.saturating_sub(s) / (6 * s)).min(chars.len());
    if fit == 0 {
        return crate::write_temp_png(dst, w as u32, h as u32, &px);
    }
    let box_w = (fit * 6 * s + s).min(w);
    let box_h = (9 * s).min(h);
    for y in 0..box_h {
        for x in 0..box_w {
            let p = &mut px[(y * w + x) * 4..][..4];
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = (u32::from(*c) * a * 3 / (255 * 10)) as u8;
            }
            p[3] = 255;
        }
    }
    for (i, &c) in chars.iter().take(fit).enumerate() {
        for (row, bits) in glyph(c).into_iter().enumerate() {
            for col in 0..5 {
                if bits >> (4 - col) & 1 == 0 {
                    continue;
                }
                for dy in 0..s {
                    for dx in 0..s {
                        let (x, y) = (s + (i * 6 + col) * s + dx, s + row * s + dy);
                        if x < w && y < h {
                            px[(y * w + x) * 4..][..4].copy_from_slice(&[255, 255, 255, 255]);
                        }
                    }
                }
            }
        }
    }
    crate::write_temp_png(dst, w as u32, h as u32, &px)
}

/// Times from a "--range A,B --every S" request: A, A+S, ... < B, plus B itself when it is inside the project. At least one time.
pub fn range_times(a: f64, b: f64, every: f64) -> Result<Vec<f64>> {
    if !a.is_finite() || !b.is_finite() || b < a {
        bail!("range must be two finite times with B >= A, got {a},{b}");
    }
    if !every.is_finite() || every <= 0.0 {
        bail!("--every must be a positive number of seconds, got {every}");
    }
    if (b - a) / every > MAX_RANGE_TIMES {
        bail!("range {a},{b} every {every} s has more than {MAX_RANGE_TIMES} times");
    }
    let mut out = Vec::new();
    let mut k = 0u64;
    loop {
        let t = a + k as f64 * every;
        if t >= b {
            break;
        }
        out.push(t);
        k += 1;
    }
    out.push(b);
    Ok(out)
}

fn finding(severity: &'static str, item: Option<&str>, message: String, fix: String) -> Finding {
    Finding { severity, item: item.map(str::to_owned), message, fix }
}

fn frame_secs(p: &Project) -> f64 {
    1.0 / f64::from(p.canvas.fps.max(1))
}

fn check_item(p: &Project, dir: &Path, track: &Track, item: &Item, range: Option<&Range<Time>>, out: &mut Vec<Finding>) {
    let id = Some(item.id.as_str());
    if item.start < Time::ZERO {
        out.push(finding("error", id, format!("item {} starts at {:.3}s, before 0s", item.id, item.start.secs()), format!("move {} to start at 0s", item.id)));
    }
    if item.end < item.start {
        out.push(finding(
            "error",
            id,
            format!("item {} ends at {:.3}s, not after its start at {:.3}s", item.id, item.end.secs(), item.start.secs()),
            format!("set the end of {} after {:.3}s", item.id, item.start.secs()),
        ));
    }

    for media_id in item.content.media_sources() {
        let is_code = p.media.get(media_id).is_some_and(|m| matches!(m.kind, MediaKind::Code { .. }));
        let is_override = Some(media_id) == item.content.audio_source_override();
        if let Some(path) = p.media_path(dir, media_id).filter(|path| !is_code && (if is_override { !path.is_file() } else { !path.exists() })) {
            out.push(finding(
                "error",
                id,
                format!("item {} uses missing media {media_id}: {}", item.id, path.display()),
                format!("plastic media relink {} {media_id} <file>", dir.display()),
            ));
        }
    }

    if let Some((media_id, src_in, gain, speed)) = item.content.sound()
        && Some(media_id) == item.content.audio_source_override()
        && !gain.is_silent() && !speed.reverse && speed.rate > 0.0
        && speed.constant(&item.id).is_ok()
        && let Some(len) = media_duration(p, media_id)
    {
        let read_end = src_in.secs() + (item.end - item.start).secs() * f64::from(speed.rate);
        if read_end > len.secs() + frame_secs(p)
            && source_overrun_in(item, (len - src_in).secs() / f64::from(speed.rate), false, range)
        {
            out.push(finding(
                "warning", id,
                format!("item {} reads replacement audio {media_id} to {read_end:.3}s, past its {:.3}s end; the rest is silent", item.id, len.secs()),
                format!("use audio that covers the clip's source window, trim {}, or remove audioSrc", item.id),
            ));
        }
    }

    if let Some((media_id, src_in, speed)) = source_read(&item.content)
        && let Ok(rate) = speed.constant(&item.id)
    {
        let rate = f64::from(rate);
        if let Some(len) = media_duration(p, media_id).filter(|_| rate > 0.0) {
            let read_end = src_in.secs() + (item.end - item.start).secs() * rate;
            let picture_hold = matches!(item.content, Content::Video { .. })
                && (track.muted || item.content.sound().is_none_or(|(_, _, gain, _)| gain.is_silent()))
                && speed.source_end.is_some_and(|end| end >= src_in && end <= len);
            let available = (len - src_in).secs() / rate;
            if !picture_hold && read_end > len.secs() + frame_secs(p)
                && source_overrun_in(item, available, speed.reverse, range)
            {
                let new_end = item.start.secs() + available;
                out.push(finding(
                    "error",
                    id,
                    format!("item {} reads {media_id} to {read_end:.3}s, past its {:.3}s end", item.id, len.secs()),
                    format!("trim the end to {new_end:.3}s"),
                ));
            }
        }
    }

    match &item.content {
        Content::Caption { text, .. } if text.trim().is_empty() => {
            out.push(finding("warning", id, format!("caption {} has no text", item.id), format!("type the caption text into {} or delete it", item.id)));
        }
        Content::Caption { text, .. } => {
            let width = text.chars().count() as f64 * CLASSIC_CAPTION_PX * CAPTION_EM_WIDTH;
            if width > 0.9 * f64::from(p.canvas.width) {
                out.push(finding(
                    "warning",
                    id,
                    format!("caption {} is about {width:.0}px wide, over 90% of the {}px canvas", item.id, p.canvas.width),
                    format!("split the caption {} into shorter items", item.id),
                ));
            }
        }
        Content::Text { text, .. } if text.trim().is_empty() => {
            out.push(finding("warning", id, format!("text item {} is empty", item.id), format!("type text into {} or delete it", item.id)));
        }
        _ => {}
    }

    let behind = item.behind_subject();
    if behind {
        let prepared = p.tracks.iter().flat_map(|t| &t.items).any(|c| {
            c.start < item.end && c.end > item.start && matches!(&c.content, Content::Video { look, .. } if look.matte.is_some())
        });
        if !prepared {
            let fallback = if item.caption_fallback() == Some(plastic_core::model::CaptionFallback::Hide) { "is hidden" } else { "draws in front" };
            out.push(finding("warning", id, format!("item {} is behind-subject but no person matte is prepared, so it {fallback}", item.id), "run `plastic mattes <project>`".to_string()));
        }
    }
    let pending = item.unsupported.get("pending").and_then(|v| v.as_bool()) == Some(true);
    if pending {
        out.push(finding("error", id, format!("item {} is a pending placeholder: it renders as nothing and blocks export", item.id), format!("fill {} (keep its id, drop `pending`) or delete it", item.id)));
    }
    let names: Vec<&str> = item.unsupported.keys().map(String::as_str)
        .filter(|k| {
            *k != crate::joins::provenance::KEY
                && !item.inert_source_attribute(k)
                && !(behind && *k == "captionComposition")
                && !(pending && *k == "pending")
        })
        .collect();
    if !names.is_empty() {
        let names = names.join(", ");
        out.push(finding(
            "error",
            id,
            format!("item {} uses unsupported attributes: {names}", item.id),
            format!("remove {names} from {} or recreate it without them", item.id),
        ));
    }

    match &item.content {
        Content::Audio { gain, .. } if gain.volume == 0 && !track.muted => {
            out.push(finding(
                "warning",
                id,
                format!("audio item {} is at volume 0 on an unmuted track, so it is inaudible", item.id),
                format!("raise the volume of {} above 0, or mute track {}", item.id, track.name),
            ));
        }
        _ => {}
    }
}

fn source_overrun_in(item: &Item, available: f64, reverse: bool, range: Option<&Range<Time>>) -> bool {
    range.is_none_or(|range| {
        let Some(available) = Time::try_from_secs(available.max(0.0)) else { return false };
        let overrun = if reverse { item.start..item.end - available } else { item.start + available..item.end };
        intersect(overrun, Some(range)).is_some()
    })
}

/// Source media id, source start and playback rate of a clip that reads a media file's timeline.
fn source_read(content: &Content) -> Option<(&str, Time, &plastic_core::model::Speed)> {
    match content {
        Content::Video { media, src_in, speed, .. } | Content::Audio { media, src_in, speed, .. } => Some((media.as_str(), *src_in, speed)),
        _ => None,
    }
}

fn media_duration(p: &Project, media_id: &str) -> Option<Time> {
    match p.media.get(media_id)?.kind {
        MediaKind::Video { duration, .. } | MediaKind::Audio { duration } => Some(duration),
        _ => None,
    }
}

/// Overlaps on Video and Audio tracks. Hidden items are skipped, as they are not drawn or played.
fn overlaps(track: &Track, range: Option<&Range<Time>>, out: &mut Vec<Finding>) {
    if !matches!(track.kind, TrackKind::Video | TrackKind::Audio) {
        return;
    }
    let mut items: Vec<&Item> = track.items.iter().filter(|i| !i.hidden
        && range.is_none_or(|r| crate::timeline_scope::overlaps(r, i))).collect();
    items.sort_by_key(|i| (i.start, i.end));
    // `reach` is the item that ends last among those seen so far; any later item that starts before
    // it ends overlaps it, and no earlier item can end after it.
    let mut reach: Option<&Item> = None;
    for item in items {
        match reach {
            Some(prev) if item.start < prev.end => {
                let overlap = (prev.end.min(item.end) - item.start).secs();
                if overlap > 0.0 {
                    out.push(finding(
                        "warning",
                        Some(item.id.as_str()),
                        format!("item {} overlaps {} by {overlap:.3}s on track {}", item.id, prev.id, track.name),
                        format!("trim {} so it ends {overlap:.3}s sooner, or move {} {overlap:.3}s later", prev.id, item.id),
                    ));
                }
                if item.end > prev.end {
                    reach = Some(item);
                }
            }
            _ => reach = Some(item),
        }
    }
}

const MAX_BLACK_GAP: Time = Time(FLICKS_PER_SEC / 4);

/// Look for empty composited frames, not gaps on an individual track.
fn black_gaps_in(p: &Project, range: Option<&Range<Time>>, out: &mut Vec<Finding>) {
    let fps = p.canvas.fps;
    if !crate::joins::track_gaps::valid_fps(fps) || !p.tracks.iter().any(|track| {
        track.visible && matches!(track.kind, TrackKind::Video | TrackKind::Layout)
    }) {
        return;
    }
    let end = p.duration();
    let total = plastic_core::plan::frames_before(end, fps);
    let canvas = (p.canvas.width, p.canvas.height);
    // Sweep only the items that can draw on this frame. Rebuilding the full
    // render plan for every frame scans the whole timeline, including audio
    // and color adjustments that cannot provide coverage.
    let mattes = plastic_core::plan::mattes_in_use(p);
    let mut windows: Vec<_> = p.tracks.iter()
        .filter(|track| track.visible && matches!(track.kind, TrackKind::Video | TrackKind::Caption | TrackKind::Layout))
        .flat_map(|track| visual::draw_windows(track).filter(|window| !window.item.hidden && !mattes.contains(window.item.id.as_str())).map(|window| (track.id.as_str(), window)))
        .collect();
    windows.sort_unstable_by_key(|(_, window)| window.span.start);
    let mut upcoming = windows.iter().peekable();
    let mut active: Vec<&(&str, DrawWindow<'_>)> = Vec::new();
    let mut black_from = None;
    let mut inset_over_black = false;
    for k in 0..=total {
        let t = if k == total { end } else { Time::of_frame(k, fps) };
        active.retain(|(_, window)| t < window.span.end);
        while let Some(window) = upcoming.next_if(|(_, window)| window.span.start <= t) {
            if t < window.1.span.end {
                active.push(window);
            }
        }
        let mut frame = None;
        let mut visible = false;
        let mut inset = false;
        let mut background = false;
        if k != total {
            for (track, window) in &active {
                match coverage(p, window, track, t, canvas, &mut frame) {
                    Coverage::None => {}
                    // A matted layer shows only its shape.
                    _ if visual::look(window.item).is_some_and(|look| look.fx.track_matte.is_some()) => visible = true,
                    Coverage::Overlay => visible = true,
                    Coverage::Inset => { visible = true; inset = true; }
                    Coverage::Background | Coverage::Fullscreen => { background = true; break; }
                }
            }
        }
        let covered = k == total || background || (visible && !inset);
        if !covered {
            black_from.get_or_insert(t);
            inset_over_black |= inset;
        } else if let Some(from) = black_from.take() {
            if (t - from > MAX_BLACK_GAP || (inset_over_black && from > Time::ZERO && k != total))
                && intersect(from..t, range).is_some()
            {
                out.push(finding(
                    "warning",
                    None,
                    format!("black from {:.3}s to {:.3}s while the project continues", from.secs(), t.secs()),
                    "extend the background across this range or adjust the layout slots or zoom".into(),
                ));
            }
            inset_over_black = false;
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Coverage { None, Overlay, Inset, Background, Fullscreen }

/// The helpers every bundled preset carries. Only `pixel()` reads the layers below, and generators never call it.
const SHADER_HELPERS: &str = include_str!("../../../assets/shaders/common.glsl");

fn shader_reads_input(source: &str) -> bool {
    let shipped_helpers = source.contains(SHADER_HELPERS);
    let source = source.replacen(SHADER_HELPERS, "", 1);
    let bytes = source.as_bytes();
    let mut stripped = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            stripped.push(b' ');
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < bytes.len() { i + 2 } else { bytes.len() };
            stripped.push(b' ');
        } else {
            stripped.push(bytes[i]);
            i += 1;
        }
    }
    if stripped.windows(2).any(|w| w == b"##") {
        return true;
    }
    let mut j = 0;
    while j < stripped.len() {
        if stripped[j].is_ascii_alphabetic() || stripped[j] == b'_' {
            let start = j;
            j += 1;
            while j < stripped.len() && (stripped[j].is_ascii_alphanumeric() || stripped[j] == b'_') {
                j += 1;
            }
            let ident = &stripped[start..j];
            if ident == b"u_input" || ident == b"pl_input_tex" || (shipped_helpers && ident == b"pixel") {
                return true;
            }
        } else {
            j += 1;
        }
    }
    false
}

pub(crate) fn inset_to_fullscreen_cut(p: &Project, track: &Track, at: Time) -> bool {
    if !track.visible || at <= Time::ZERO {
        return false;
    }
    let canvas = (p.canvas.width, p.canvas.height);
    let mut inset = false;
    let mut background = false;
    for window in visual::draw_windows(track).filter(|window| !window.item.hidden
        && matches!(window.item.content, Content::Video { .. }))
    {
        if window.item.end == at {
            inset |= matches!(coverage(p, &window, &track.id, at - Time(1), canvas, &mut None), Coverage::Inset);
        }
        if window.item.start == at {
            background |= matches!(coverage(p, &window, &track.id, at, canvas, &mut None), Coverage::Fullscreen);
        }
    }
    inset && background
}

/// Potential drawn coverage, without decoding frames or evaluating shader output.
fn coverage<'a>(p: &'a Project, window: &DrawWindow<'_>, track: &str, t: Time, canvas: (u32, u32), frame: &mut Option<Frame<'a>>) -> Coverage {
    let local = t - window.item.start;
    match &window.item.content {
        Content::Caption { text, style, words } => {
            let (text, words) = if style.segments.is_empty() {
                (text, words)
            } else {
                let Some(segment) = style.segments.iter().find(|s| s.start <= local && local < s.end) else { return Coverage::None };
                (&segment.text, &segment.words)
            };
            return if style.opacity > 0. && (!text.trim().is_empty() || !words.is_empty()) && !active_word(words, local).1 {
                Coverage::Overlay
            } else { Coverage::None };
        }
        Content::Shader(shader) => {
            // A full-strength shader that never reads the layers below generates the whole frame,
            // like a solid colour card; one that reads `u_input` only filters what is beneath.
            let dur = (window.item.end - window.item.start).secs().max(1e-6) as f32;
            let time = local.secs() as f32;
            let ramp = |f: f32, x: f32| if f > 0.0 { (x / f).clamp(0.0, 1.0) } else { 1.0 };
            let weight = shader.amount.clamp(0.0, 1.0)
                * ramp(shader.fade_in, time).min(ramp(shader.fade_out, dur - time));
            return if weight <= 0.0 || shader.source.trim().is_empty() {
                Coverage::None
            } else if weight >= 1.0
                && shader.region == plastic_core::model::ShaderRegion::All
                && !shader_reads_input(&shader.source)
            {
                Coverage::Background
            } else {
                Coverage::Overlay
            };
        }
        Content::Text { text, .. } if text.trim().is_empty() => return Coverage::None,
        _ => {}
    }
    let Some(look) = visual::look(window.item) else { return Coverage::None };
    let anim = motion::animate(look, local);
    let without_in;
    let base = if window.transition_in_enabled {
        look
    } else {
        without_in = plastic_core::model::Look { transition_in: None, ..look.clone() };
        &without_in
    };
    let fx = motion::transition(base, window.span.start, window.item.end, t, canvas.0, canvas.1);
    if anim.opacity * fx.opacity <= 0. {
        return Coverage::None;
    }
    let frame = frame.get_or_insert_with(|| Frame::at(p, t));
    let slot = frame.slot(track);
    let [left, top, right, bottom] = slot.map_or(
        [0., 0., f64::from(canvas.0), f64::from(canvas.1)],
        |slot| layout::clip_rect(slot, frame.zoom, canvas),
    );
    let clip = [
        left.floor().max(0.) as f32, top.floor().max(0.) as f32,
        right.ceil().min(f64::from(canvas.0)) as f32, bottom.ceil().min(f64::from(canvas.1)) as f32,
    ];
    if clip[0] >= clip[2] || clip[1] >= clip[3] {
        return Coverage::None;
    }
    let Some(size) = window.item.content.media().and_then(|id| p.media.get(id)).and_then(|media| match media.kind {
        MediaKind::Video { width, height, .. } | MediaKind::Image { width, height } | MediaKind::Code { width, height, .. } => Some((width, height)),
        MediaKind::Audio { .. } => None,
    }) else {
        // Text raster size depends on the font and animation.
        return Coverage::Overlay;
    };
    let (w, h) = (canvas.0 as f32, canvas.1 as f32);
    let design = h / 1080.;
    let mut transform = Transform {
        x: anim.x + fx.dx / design, y: anim.y + fx.dy / design,
        scale: anim.scale * fx.scale, rotation: anim.rotation + fx.rotation, ..look.transform
    };
    if let Some(slot) = slot {
        layout::cover(&mut transform, slot, canvas, size, f64::from(design));
    }
    if let Some(zoom) = frame.zoom {
        layout::zoom(&mut transform, zoom, canvas, f64::from(design));
    }
    let (sw, sh) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let scale = (w / sw).min(h / sh) * transform.scale;
    let crop = fx.crop.unwrap_or(anim.crop);
    let (sin, cos) = transform.rotation.to_radians().sin_cos();
    let (cx, cy) = (w / 2. + transform.x * design, h / 2. + transform.y * design);
    let mut bounds = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for x in [crop.left / 100. - 0.5, 0.5 - crop.right / 100.] {
        let x = x * sw * scale * if transform.flip_x { -1. } else { 1. };
        for y in [crop.top / 100. - 0.5, 0.5 - crop.bottom / 100.] {
            let y = y * sh * scale;
            let (x, y) = (cx + x * cos - y * sin, cy + x * sin + y * cos);
            bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)];
        }
    }
    let x = bounds[2].min(clip[2]) - bounds[0].max(clip[0]);
    let y = bounds[3].min(clip[3]) - bounds[1].max(clip[1]);
    if x <= 0. || y <= 0. {
        Coverage::None
    } else if look.matte.is_some() {
        Coverage::Overlay
    } else if x >= w - 1. && y >= h - 1.
        && sin.abs().min(cos.abs()) <= f32::EPSILON
        && look.anchor.is_none_or(|anchor| anchor.x == 0. && anchor.y == 0.)
        && anim.radius <= 0.
    {
        Coverage::Fullscreen
    } else if x * y >= w * h * 0.5 || x >= w - 1. || y >= h - 1. {
        // A full-width letterbox or full-height pillarbox is still a background.
        Coverage::Background
    } else {
        Coverage::Inset
    }
}

fn frame_size(path: &Path) -> Result<(u32, u32)> {
    if is_png(path) {
        return png_size(path);
    }
    let video = plastic_media::probe::probe(path)
        .with_context(|| format!("probe frame {}", path.display()))?
        .video
        .with_context(|| format!("frame has no picture: {}", path.display()))?;
    if video.width == 0 || video.height == 0 {
        bail!("frame has no dimensions: {}", path.display());
    }
    Ok((video.width, video.height))
}

fn png_size(path: &Path) -> Result<(u32, u32)> {
    if matches!(path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("jpg" | "jpeg")) {
        let video = plastic_media::probe::probe(path)?.video.with_context(|| format!("no picture in {}", path.display()))?;
        return Ok((video.width, video.height));
    }
    let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let reader = png::Decoder::new(BufReader::new(file)).read_info().with_context(|| format!("read PNG header {}", path.display()))?;
    let info = reader.info();
    Ok((info.width, info.height))
}

pub(crate) fn drawtext_available() -> Result<bool> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-v", "error", "-filters"])
        .output()
        .context("run ffmpeg -filters")?;
    Ok(String::from_utf8_lossy(&output.stdout).lines().any(|line| line.split_whitespace().nth(1) == Some("drawtext")))
}

/// Escapes a value inside an ffmpeg filtergraph expression.
fn filter_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '\'' | ':' | ',' | ';' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn unique_scratch_dir() -> Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("plastic-contact-{}-{n}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    Ok(dir)
}

fn run_sheet(frames: &[PathBuf], labels: Option<&[String]>, columns: usize, tile_width: u32, tile_height: u32, out: &Path, jpeg: bool) -> Result<()> {
    let label_band = if labels.is_some() { LABEL_BAND } else { 0 };
    let cell_height = tile_height + label_band;
    let columns_u32 = u32::try_from(columns).context("too many columns")?;
    let rows = u32::try_from(frames.len().div_ceil(columns)).context("too many frames")?;
    let sheet_width = columns_u32.checked_mul(tile_width).context("contact sheet is too wide")?;
    let sheet_height = rows.checked_mul(cell_height).context("contact sheet is too tall")?;

    let scratch = labels.map(|_| unique_scratch_dir()).transpose()?;
    let result = (|| -> Result<()> {
        let mut parts = Vec::new();
        for i in 0..frames.len() {
            let mut tile = format!(
                "[{i}:v]scale={tile_width}:{tile_height}:force_original_aspect_ratio=decrease,crop=min(iw\\,{tile_width}):min(ih\\,{tile_height}),pad={tile_width}:{cell_height}:(ow-iw)/2:({tile_height}-ih)/2:black"
            );
            if let (Some(labels), Some(dir)) = (labels, &scratch) {
                let text = dir.join(format!("label-{i}.txt"));
                std::fs::write(&text, &labels[i]).with_context(|| format!("write {}", text.display()))?;
                tile.push_str(&format!(
                    ",drawtext=textfile={}:fontsize=20:fontcolor=white:x=(w-text_w)/2:y={tile_height}+({LABEL_BAND}-text_h)/2",
                    filter_escape(&text.display().to_string())
                ));
            }
            parts.push(format!("{tile}[t{i}]"));
        }

        let base = frames.len();
        let mut current = format!("[{base}:v]");
        for i in 0..frames.len() {
            let x = (i % columns) as u32 * tile_width;
            let y = (i / columns) as u32 * cell_height;
            let next = format!("[o{i}]");
            // Composite in RGB: the black canvas is 4:2:0, which would smear tile colours.
            parts.push(format!("{current}[t{i}]overlay={x}:{y}:format=rgb{next}"));
            current = next;
        }

        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-nostdin", "-v", "error", "-y"]);
        for frame in frames {
            cmd.arg("-i").arg(frame);
        }
        cmd.args(["-f", "lavfi", "-i"]).arg(format!("color=c=black:s={sheet_width}x{sheet_height}:d=1"));
        cmd.arg("-filter_complex").arg(parts.join(";"));
        cmd.args(["-map", current.as_str(), "-frames:v", "1"]);
        if jpeg {
            cmd.args(["-q:v", "2"]);
        }
        cmd.arg(out);
        let output = cmd.output().context("run ffmpeg")?;
        if !output.status.success() {
            bail!("ffmpeg could not write {}: {}", out.display(), String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(())
    })();
    if let Some(dir) = &scratch {
        let _ = std::fs::remove_dir_all(dir);
    }
    result
}

#[cfg(test)]
mod tests {

    #[test]
    fn portrait_frames_tile_into_a_contact_sheet() {
        let dir = std::env::temp_dir().join(format!("plastic-portrait-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let frames: Vec<_> = (0..2).map(|i| {
            let path = dir.join(format!("frame-{i}.png"));
            crate::write_png(&path, 360, 640, &vec![200; 360 * 640 * 4]).unwrap();
            path
        }).collect();
        let sheet = dir.join("sheet.jpg");
        super::contact_sheet(&frames, &[], 3, 480, &sheet).unwrap();
        assert!(sheet.metadata().unwrap().len() > 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    use super::*;
    use plastic_core::model::{CaptionOverrides, CaptionPosition, CaptionStyle, Canvas, Gain, Look, Media, TextStyle};
    use std::collections::BTreeMap;

    fn test_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-inspect-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn item(id: &str, start_ms: i64, end_ms: i64, content: Content) -> Item {
        Item {
            id: id.into(),
            name: id.into(),
            start: Time::from_millis(start_ms),
            end: Time::from_millis(end_ms),
            content,
            hidden: false,
            z_index: 0.0,
            unsupported: BTreeMap::new(),
        }
    }

    fn video(media: &str, src_in_ms: i64) -> Content {
        Content::Video { audio_source: None, media: media.into(), src_in: Time::from_millis(src_in_ms), audio: None, look: Look::default(), speed: Default::default() }
    }

    fn image(media: &str) -> Content {
        Content::Image { media: media.into(), look: Look::default() }
    }

    fn audio(volume: u16) -> Content {
        Content::Audio { media: "mus".into(), src_in: Time::ZERO, gain: Gain { volume, ..Gain::UNITY }, speed: Default::default() }
    }

    fn text(text: &str) -> Content {
        Content::Text { text: text.into(), style: TextStyle::default(), look: Look::default() }
    }

    fn caption(text: &str) -> Content {
        Content::Caption {
            text: text.into(),
            style: CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Bottom), transform: None, opacity: 1.0, segments: Vec::new(), highlight: "#ffffff".into(), overrides: CaptionOverrides::default() },
            words: Vec::new(),
        }
    }

    fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
        Track { unsupported: Default::default(), id: id.into(), name: id.into(), kind, visible: true, muted: false, items, locked: Default::default(), solo: Default::default(), }
    }

    /// Writes the media files the project points at, except `gone.png`, and returns the project.
    fn project(dir: &Path, tracks: Vec<Track>) -> Project {
        for file in ["cam.mov", "mus.wav", "still.png"] {
            std::fs::write(dir.join(file), b"placeholder").unwrap();
        }
        let mut media = BTreeMap::<String, Media>::new();
        media.insert("cam".into(), Media { name: "cam.mov".into(), path: "cam.mov".into(), kind: MediaKind::Video { width: 1920, height: 1080, duration: Time::from_millis(10_000), has_audio: false } });
        media.insert("mus".into(), Media { name: "mus.wav".into(), path: "mus.wav".into(), kind: MediaKind::Audio { duration: Time::from_millis(20_000) } });
        media.insert("still".into(), Media { name: "still.png".into(), path: "still.png".into(), kind: MediaKind::Image { width: 1920, height: 1080 } });
        media.insert("gone".into(), Media { name: "gone.png".into(), path: "gone.png".into(), kind: MediaKind::Image { width: 1920, height: 1080 } });
        Project {
            id: "p".into(),
            name: "p".into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 60, sample_rate: 48_000 },
            media,
            tracks,
            provenance: None, markers: Default::default(), }
    }

    #[test]
    fn lint_reports_each_defect_once_with_a_fix() {
        let dir = test_dir("lint");
        let mut unsupported = item("u", 6000, 7000, audio(100));
        unsupported.unsupported.insert("speedRamp".into(), serde_json::json!(true));
        let p = project(&dir, vec![
            // Overlaps a by 0.5 s, and reads cam from 9 s + 2.5 s on a 10 s file.
            track("v1", TrackKind::Video, vec![item("a", 0, 5000, video("cam", 0)), item("b", 4500, 7000, video("cam", 9000))]),
            // d is missing media, e is empty, and the upper track covers this gap.
            track("v2", TrackKind::Video, vec![item("d", 0, 1000, image("gone")), item("e", 2000, 3000, text("")), item("f", 3000, 7000, image("still"))]),
            track("aud", TrackKind::Audio, vec![item("m", 0, 5000, audio(100)), item("z", 5000, 6000, audio(0)), unsupported]),
            // c1 is an empty caption, c2 is 80 characters wide, c3 starts before 0 s, c4 ends before it starts.
            track("cap", TrackKind::Caption, vec![item("c1", 0, 1000, caption("")), item("c2", 1000, 3000, caption(&"x".repeat(80))), item("c3", -1000, 500, caption("hi")), item("c4", 3000, 2000, caption("hi"))]),
        ]);
        let findings = lint(&p, &dir);
        std::fs::remove_dir_all(dir).unwrap();
        let mut got: Vec<(Option<&str>, &str)> = findings.iter().map(|f| (f.item.as_deref(), f.severity)).collect();
        got.sort();
        let mut want = vec![
            (Some("b"), "warning"),
            (None, "warning"),
            (Some("b"), "error"),
            (Some("c3"), "error"),
            (Some("c4"), "error"),
            (Some("d"), "error"),
            (Some("c1"), "warning"),
            (Some("c2"), "warning"),
            (Some("e"), "warning"),
            (Some("f"), "warning"),
            (Some("u"), "error"),
            (Some("z"), "warning"),
        ];
        want.sort();
        assert_eq!(got, want, "{findings:?}");
        assert!(findings.iter().all(|f| !f.fix.is_empty()));
        assert!(findings.iter().any(|f| f.fix == "trim a so it ends 0.500s sooner, or move b 0.500s later"));
        assert!(findings.iter().any(|f| f.fix == "trim the end to 5.500s"));
        assert!(!findings.iter().any(|f| f.message.starts_with("black from")));
        assert!(findings.iter().any(|f| f.message == "music does not cover the picture from 5.000s to 6.000s"));
        assert!(findings.iter().any(|f| f.message == "b-roll f is hidden behind main video on track v1"));
    }

    #[test]
    fn lint_does_not_let_invisible_tracks_hide_black_gaps() {
        let dir = test_dir("invisible-track-gap");
        let mut p = project(
            &dir,
            vec![
                track("visible", TrackKind::Video, vec![item("a", 0, 1000, image("still")), item("b", 2000, 3000, image("still"))]),
                track("invisible", TrackKind::Video, vec![item("hidden-cover", 0, 3000, image("still"))]),
            ],
        );
        p.tracks[1].visible = false;
        let findings = lint(&p, &dir);
        std::fs::remove_dir_all(dir).unwrap();
        let black: Vec<_> = findings.iter().filter(|f| f.message.starts_with("black from")).collect();
        assert_eq!(black.len(), 1, "an invisible track cannot fill a visible gap: {findings:?}");
    }

    #[test]
    fn a_solid_shader_card_under_an_inset_is_not_black() {
        let card = |source: &str| Content::Shader(Box::new(plastic_core::model::ShaderItem {
            source: source.into(), params: Default::default(), amount: 1.0, fade_in: 0.0, fade_out: 0.0, region: Default::default(),
            param_keys: Default::default(), layer: None,
        }));
        let inset = Look { transform: plastic_core::model::Transform { scale: 0.4, ..Default::default() }, ..Default::default() };
        let gaps = |source: &str| {
            let dir = test_dir("shader-card");
            let p = project(&dir, vec![
                track("insets", TrackKind::Video, vec![item("inset", 1000, 2000, Content::Image { media: "still".into(), look: inset.clone() })]),
                track("cards", TrackKind::Video, vec![item("card", 1000, 2000, card(source))]),
                track("shots", TrackKind::Video, vec![item("a", 0, 1000, image("still")), item("b", 2000, 3000, image("still"))]),
            ]);
            let black: Vec<_> = lint(&p, &dir).into_iter().filter(|f| f.message.starts_with("black from")).collect();
            std::fs::remove_dir_all(dir).unwrap();
            black.len()
        };
        assert_eq!(gaps("void main() { fragColor = vec4(1.0, 1.0, 0.6, 1.0); }"), 0, "a solid card fills the frame");
        assert_eq!(gaps("void main() { fragColor = texture(u_input, v_uv); }"), 1, "a filter shader covers nothing by itself");
    }

    #[test]
    fn a_matte_shape_does_not_fill_the_frame() {
        let dir = test_dir("matte-coverage");
        std::fs::write(dir.join("still.png"), b"x").unwrap();
        let mut p = project(&dir, vec![
            track("fill", TrackKind::Video, vec![item("fill", 0, 1000, image("still"))]),
            track("shape", TrackKind::Video, vec![item("shape", 0, 1000, image("still"))]),
        ]);
        let gaps = |p: &Project| lint(p, &dir).iter().filter(|f| f.message.contains("black")).count();
        assert_eq!(gaps(&p), 0);
        let Content::Image { look, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        look.fx.track_matte = Some(plastic_core::fx::TrackMatte { item: "shape".into(), mode: Default::default(), invert: false });
        p.tracks[0].items[0].end = Time::from_millis(500);
        assert_eq!(gaps(&p), 1, "the shape alone draws nothing after 0.5 s");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shader_coverage_matches_renderer_weight_and_input_reads() {
        use plastic_core::model::{ShaderItem, ShaderRegion};
        let dir = test_dir("shader-coverage");
        let p = project(&dir, vec![]);
        std::fs::remove_dir_all(dir).unwrap();
        let eval = |shader: ShaderItem, at_ms: i64| {
            let sh = item("sh", 0, 1000, Content::Shader(Box::new(shader)));
            let window = DrawWindow {
                index: 0,
                item: &sh,
                span: sh.start..sh.end,
                transition_in_enabled: true,
            };
            coverage(&p, &window, "cards", Time::from_millis(at_ms), (1920, 1080), &mut None)
        };
        let solid = |source: &str| ShaderItem {
            source: source.into(),
            params: Default::default(),
            amount: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            region: ShaderRegion::All,
            param_keys: Default::default(), layer: None,
        };

        assert_eq!(
            eval(solid("void main() { fragColor = texture(sampler2D(pl_input_tex, pl_samp), v_uv); }"), 500),
            Coverage::Overlay,
        );
        assert_eq!(
            eval(solid("#define P(a, b) a##b\nvoid main() { fragColor = texture(P(u_, input), v_uv); }"), 500),
            Coverage::Overlay,
        );
        assert_eq!(eval(solid(""), 500), Coverage::None);
        assert_eq!(eval(solid("   \n\t "), 500), Coverage::None);

        let fading = ShaderItem {
            fade_in: 0.3,
            ..solid("void main() { fragColor = vec4(1.0); }")
        };
        assert_eq!(eval(fading.clone(), 0), Coverage::None);
        assert_eq!(eval(fading.clone(), 100), Coverage::Overlay);
        assert_eq!(eval(fading, 300), Coverage::Background);

        for region in [ShaderRegion::Subject, ShaderRegion::Background] {
            let masked = ShaderItem {
                region,
                ..solid("void main() { fragColor = vec4(1.0); }")
            };
            assert_eq!(eval(masked, 500), Coverage::Overlay);
        }

        assert_eq!(
            eval(solid("// ignores u_input\nvoid main() { fragColor = vec4(1.0); }"), 500),
            Coverage::Background,
        );
        assert_eq!(
            eval(solid("/* ignores u_input and pl_input_tex and ## */\nvoid main() { fragColor = vec4(1.0); }"), 500),
            Coverage::Background,
        );
    }

    #[test]
    fn bundled_generators_read_no_input_but_filters_do() {
        let source = |id: &str| plastic_core::shader_presets::get(id).unwrap().shader().source;
        // The shared helpers mention u_input inside pixel(); only a call to pixel() reads the layers below.
        assert!(!shader_reads_input(&source("stripes")));
        assert!(!shader_reads_input(&source("aurora")));
        assert!(shader_reads_input(&source("vhs")));
        assert!(shader_reads_input(&source("halftone")));
    }

    #[test]
    fn layout_camera_covers_empty_screen_but_verify_reports_a_real_gap() {
        use plastic_core::layout::{Binding, Preset, Zoom};
        let dir = test_dir("layout-black-gap");
        let mut p = project(&dir, vec![
            track("layout", TrackKind::Layout, vec![item("switch", 0, 3000, Content::LayoutSwitch {
                preset: Preset::PipBottomRight,
                slots: vec![Binding { slot_index: 0, track_id: "Camera".into() }, Binding { slot_index: 1, track_id: "Screen".into() }],
            })]),
            track("Camera", TrackKind::Video, vec![item("camera", 0, 3000, image("still"))]),
            track("Screen", TrackKind::Video, vec![]),
        ]);
        let gaps = |p: &Project| lint(p, &dir).into_iter().filter(|f| f.message.starts_with("black from")).map(|f| f.message).collect::<Vec<_>>();
        let covered = gaps(&p);
        // No camera or screen draws in the middle. Move the end one flick before 1s
        // so the renderer does not hold the opening item on that frame.
        p.tracks[1].items[0].end = Time::from_millis(1000) - Time(1);
        p.tracks[1].items.push(item("return", 2000, 3000, image("still")));
        let cut = gaps(&p);
        p.tracks[1].items[0].end = Time::from_millis(2000);
        // Camera is present throughout, but a hard zoom moves its full-frame slot offscreen.
        p.tracks[0].items.push(item("zoom", 1000, 2000, Content::LayoutZoom {
            zoom: Zoom { center_x: 2., scale: 4., ease_duration: 0., ..Zoom::default() },
        }));
        let clipped = gaps(&p);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(covered, Vec::<String>::new(), "the camera covers the empty Screen track");
        assert_eq!(cut, ["black from 1.000s to 2.000s while the project continues"]);
        assert_eq!(clipped, cut, "an offscreen slot does not provide coverage");
    }

    #[test]
    fn layout_black_gap_when_an_unbound_clip_zooms_offscreen() {
        use plastic_core::layout::Zoom;
        let dir = test_dir("unbound-offscreen");
        let p = project(&dir, vec![
            track("layout", TrackKind::Layout, vec![item("zoom", 1000, 2000, Content::LayoutZoom {
                zoom: Zoom { center_x: 2., scale: 4., ease_duration: 0., ..Zoom::default() },
            })]),
            track("camera", TrackKind::Video, vec![item("still", 0, 3000, image("still"))]),
        ]);
        let findings = lint(&p, &dir);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(findings.iter().map(|f| f.message.as_str()).collect::<Vec<_>>(),
            ["black from 1.000s to 2.000s while the project continues"]);
    }

    #[test]
    fn layout_black_gap_ignores_media_with_zero_animated_opacity() {
        use plastic_core::layout::{Binding, Preset};
        use plastic_core::model::{KeyProp, Keyframe, KeyframeTrack};
        let dir = test_dir("invisible-layout");
        let mut transparent = image("still");
        let Content::Image { look, .. } = &mut transparent else { unreachable!() };
        look.keyframes.push(KeyframeTrack {
            property: KeyProp::Opacity, ease_in_out: false,
            keyframes: vec![Keyframe { time: Time::ZERO, value: 0., ease: None }],
            repeat: None,
        });
        let p = project(&dir, vec![
            track("layout", TrackKind::Layout, vec![item("switch", 0, 3000, Content::LayoutSwitch {
                preset: Preset::SplitHorizontal, slots: vec![Binding { slot_index: 0, track_id: "camera".into() }],
            })]),
            track("camera", TrackKind::Video, vec![
                item("start", 0, 1000, image("still")), item("transparent", 1000, 2000, transparent),
                item("end", 2000, 3000, image("still")),
            ]),
        ]);
        let findings = lint(&p, &dir);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(findings.iter().map(|f| f.message.as_str()).collect::<Vec<_>>(),
            ["black from 1.000s to 2.000s while the project continues"]);
    }

    #[test]
    fn layout_black_gap_ignores_captions_hidden_by_silence() {
        use plastic_core::layout::Zoom;
        use plastic_core::model::Word;
        let dir = test_dir("silent-caption");
        let mut speech = caption("One two");
        let Content::Caption { words, .. } = &mut speech else { unreachable!() };
        *words = vec![
            Word { text: "One".into(), start: Time::ZERO, end: Time::from_millis(500) },
            Word { text: "two".into(), start: Time::from_millis(2200), end: Time::from_millis(3000) },
        ];
        let p = project(&dir, vec![
            track("layout", TrackKind::Layout, vec![item("zoom", 0, 3000, Content::LayoutZoom { zoom: Zoom::default() })]),
            track("captions", TrackKind::Caption, vec![item("speech", 0, 3000, speech)]),
        ]);
        let findings = lint(&p, &dir);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(findings.iter().map(|f| f.message.as_str()).collect::<Vec<_>>(),
            ["black from 1.000s to 2.050s while the project continues"]);
    }

    #[test]
    #[ignore = "performance gate: run alone with cargo test --release"]
    fn layout_gap_scan_handles_a_42_minute_cut() {
        use plastic_core::layout::Zoom;
        let dir = test_dir("long-layout");
        let clips = (0..5110).filter(|&i| i != 2560)
            .map(|i| item(&format!("clip-{i}"), i * 500, (i + 1) * 500, image("still")))
            .collect();
        let p = project(&dir, vec![
            track("layout", TrackKind::Layout, vec![item("zoom", 0, 2_555_000, Content::LayoutZoom { zoom: Zoom::default() })]),
            track("camera", TrackKind::Video, clips),
        ]);
        let start = std::time::Instant::now();
        let mut gaps = Vec::new();
        black_gaps_in(&p, None, &mut gaps);
        let elapsed = start.elapsed();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(gaps.iter().map(|f| f.message.as_str()).collect::<Vec<_>>(),
            ["black from 1280.017s to 1280.500s while the project continues"]);
        assert!(elapsed < std::time::Duration::from_secs(1), "layout gap scan took {elapsed:?}");
    }

    #[test]
    fn lint_warns_when_zindex_hides_a_higher_track_overlay() {
        let dir = test_dir("z-order");
        let _scratch = crate::TempDir(dir.clone());
        let g = |id: &str, s, e, z| Item { z_index: z, ..item(id, s, e, text(id)) };
        let p = project(&dir, vec![
            track("fx", TrackKind::Video, vec![item("halftone", 0, 5000, text("dots"))]),
            track("gfx", TrackKind::Video, vec![g("g1", 0, 2000, 1.0), g("g2", 2000, 5000, 2.0)]),
            track("v1", TrackKind::Video, vec![item("a", 0, 5000, video("cam", 0))]),
        ]);
        let z: Vec<_> = lint(&p, &dir).into_iter().filter(|f| f.message.starts_with("z-order")).collect();
        assert_eq!(z.len(), 2, "one warning per pair: {z:?}");
        assert!(z.iter().all(|f| f.severity == "warning" && f.item.as_deref() == Some("halftone")));
        assert!(z[1].message.contains("g2") && z[1].message.contains("2.000–5.000s"), "{}", z[1].message);
        assert_eq!(z[1].fix, "give halftone a zIndex above 2 to draw it on top, or remove g2's zIndex");
        let range = Time::from_millis(3000)..Time::from_millis(4000);
        assert_eq!(lint_in(&p, &dir, Some(&range), true, None).iter().filter(|f| f.message.starts_with("z-order")).count(), 1);
    }

    #[test]
    fn lint_finds_nothing_in_a_clean_project() {
        let dir = test_dir("clean");
        let still = Item { z_index: 1.0, ..item("s", 0, 5000, image("still")) };
        let p = project(&dir, vec![
            track("v1", TrackKind::Video, vec![item("a", 0, 5000, video("cam", 0))]),
            track("v2", TrackKind::Video, vec![still]),
            track("aud", TrackKind::Audio, vec![item("m", 0, 5000, audio(100))]),
        ]);
        let findings = lint(&p, &dir);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn r7_lib_empty_timeline_warns_without_blocking_verify() {
        let dir = test_dir("empty");
        let _scratch = crate::TempDir(dir.clone());
        let mut p = project(&dir, Vec::new());
        for tracks in [Vec::new(), vec![track("v", TrackKind::Video, Vec::new())]] {
            p.tracks = tracks;
            let findings = lint(&p, &dir);
            assert_eq!(findings.len(), 1, "{findings:?}");
            let f = &findings[0];
            assert_eq!((f.severity, f.item.as_deref(), f.message.as_str()), ("warning", None, "timeline is empty"));
        }
    }

    #[test]
    fn r7_lib_nonempty_zero_duration_timeline_still_errors() {
        let dir = test_dir("zero-duration");
        let _scratch = crate::TempDir(dir.clone());
        let p = project(&dir, vec![track("v", TrackKind::Video, vec![item("a", 0, 0, video("cam", 0))])]);
        let findings = lint(&p, &dir);
        assert!(findings.iter().any(|f| f.severity == "error" && f.item.is_none() && f.message == "project duration is 0s"), "{findings:?}");
        assert!(!findings.iter().any(|f| f.message == "timeline is empty"), "{findings:?}");
    }

    #[test]
    fn stats_of_black_and_white() {
        let s = stats(&[0, 0, 0, 255, 255, 255, 255, 255]);
        assert!((s.r - 127.5).abs() < 1e-9);
        assert!((s.g - 127.5).abs() < 1e-9);
        assert!((s.b - 127.5).abs() < 1e-9);
        assert!((s.luma - 127.5).abs() < 1e-9);
        assert_eq!(s.black_pct, 50.0);
        assert_eq!(s.white_pct, 50.0);
    }

    #[test]
    fn compare_equal_and_opposite_pixels() {
        assert_eq!(compare(&[1, 2, 3, 4], &[1, 2, 3, 4]).unwrap(), (0.0, f64::INFINITY));
        // RGB only: three channels differ by 255, alpha is equal and ignored.
        assert_eq!(compare(&[0, 0, 0, 255], &[255, 255, 255, 255]).unwrap(), (255.0, 0.0));
        assert!(compare(&[0; 4], &[0; 8]).is_err());
        assert!(compare(&[0; 5], &[0; 5]).is_err(), "trailing partial pixels must not be silently ignored");
    }

    #[test]
    fn range_times_steps_and_ends_at_b() {
        assert_eq!(range_times(1.0, 2.0, 0.5).unwrap(), vec![1.0, 1.5, 2.0]);
        assert_eq!(range_times(3.0, 3.0, 1.0).unwrap(), vec![3.0]);
        assert!(range_times(1.0, 2.0, 0.0).is_err());
        assert!(range_times(1.0, 2.0, -0.5).is_err());
    }

    #[test]
    fn contact_sheet_of_three_frames_in_two_columns_is_two_tiles_tall() {
        let dir = test_dir("sheet");
        let mut frames = Vec::new();
        for (i, colour) in ["red", "green", "blue"].iter().enumerate() {
            let frame = dir.join(format!("f{i}.png"));
            let output = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
                .arg(format!("color=c={colour}:s=160x90:d=1"))
                .args(["-frames:v", "1", "-y"])
                .arg(&frame)
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            frames.push(frame);
        }
        let out = dir.join("sheet.png");
        contact_sheet(&frames, &[], 2, 320, &out).unwrap();
        // Tiles are 320 x 180 (the 160x90 frames scaled to the tile width), so 2 columns x 2 rows.
        assert_eq!(png_size(&out).unwrap(), (640, 360));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn contact_sheet_takes_jpeg_frames() {
        let dir = std::env::temp_dir().join(format!("plastic-sheet-jpg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let frame = dir.join("f.jpg");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=red:s=160x90:d=1", "-frames:v", "1", "-y"])
            .arg(&frame)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let out = dir.join("sheet.jpg");
        contact_sheet(&[frame.clone(), frame], &[], 2, 320, &out).unwrap();
        assert_eq!(png_size(&out).unwrap(), (640, 180));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn contact_sheet_burns_labels_into_tile_corners() {
        let dir = std::env::temp_dir().join(format!("plastic-burned-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let frames: Vec<_> = (0..2)
            .map(|i| {
                let path = dir.join(format!("f{i}.png"));
                crate::write_png(&path, 320, 180, &vec![200; 320 * 180 * 4]).unwrap();
                path
            })
            .collect();
        let plain = dir.join("plain.png");
        let labelled = dir.join("labelled.png");
        contact_sheet(&frames, &[], 2, 320, &plain).unwrap();
        contact_sheet(&frames, &["1.00s".into(), "2.50s".into()], 2, 320, &labelled).unwrap();
        let (_, _, a) = read_rgba(&plain).unwrap();
        let (sw, sh, b) = read_rgba(&labelled).unwrap();
        // A drawtext sheet adds a label band under the tiles; a burned one keeps the plain size.
        assert!(sw == 640 && (sh == 180 || sh == 180 + LABEL_BAND));
        for tile in 0..2usize {
            let differs = (0..20usize).any(|y| (0..60usize).any(|x| {
                let (xx, yy) = (tile * 320 + x, y);
                a[(yy * 640 + xx) * 4..][..3] != b[(yy * sw as usize + xx) * 4..][..3]
            }));
            // With drawtext the label sits in the band instead, so only check corners when it is missing.
            assert!(differs || drawtext_available().unwrap(), "tile {tile} has no label in its corner");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn contact_sheet_writes_bmp_and_creates_missing_parent_dirs() {
        let dir = test_dir("sheet-bmp-nested");
        let _scratch = crate::TempDir(dir.clone());
        let frame = dir.join("f0.png");
        crate::write_png(&frame, 160, 90, &vec![180; 160 * 90 * 4]).unwrap();

        let bmp = dir.join("legacy.bmp");
        contact_sheet(std::slice::from_ref(&frame), &["0.00s".into()], 1, 80, &bmp).unwrap();
        let bytes = std::fs::read(&bmp).unwrap();
        assert_eq!(&bytes[..2], b"BM");
        assert_eq!(i32::from_le_bytes(bytes[18..22].try_into().unwrap()), 80);

        let nested = dir.join("work/sub/sheet.png");
        assert!(!dir.join("work").exists());
        contact_sheet(&[frame], &[], 1, 80, &nested).unwrap();
        assert_eq!(png_size(&nested).unwrap(), (80, 45));
    }

    #[test]
    fn contact_sheet_labels_jpeg_input_tiles() {
        let dir = test_dir("sheet-jpg-tile");
        let _scratch = crate::TempDir(dir.clone());
        let jpg = dir.join("tile.jpg");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=gray:s=160x90:d=1", "-frames:v", "1", "-y"])
            .arg(&jpg)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        let sheet = dir.join("sheet.png");
        contact_sheet(std::slice::from_ref(&jpg), &["ref 1.00s ?".into()], 1, 160, &sheet).unwrap();
        let (w, h) = png_size(&sheet).unwrap();
        assert!(w == 160 && (h == 90 || h == 90 + LABEL_BAND), "unexpected size {w}x{h}");

        let burned = dir.join("burned.png");
        run_burned_sheet(&[jpg], &["ref 1.00s ?".into()], 1, 160, 90, &burned, false).unwrap();
        let (bw, bh, px) = read_rgba(&burned).unwrap();
        assert_eq!((bw, bh), (160, 90));
        assert!(px.chunks(4).any(|p| p[0] > 240) && px.chunks(4).any(|p| p[0] < 60), "label was not burned");
        assert_ne!(glyph('?'), glyph('\u{fffd}'), "'?' should have its own glyph");
    }

    #[test]
    fn burn_label_composites_transparent_pixels_over_black() {
        let dir = test_dir("burn-label-alpha");
        let _scratch = crate::TempDir(dir.clone());
        let (w, h) = (64, 36);
        let decoded = dir.join("decoded.png");

        let transparent = dir.join("transparent.png");
        let transparent_out = dir.join("transparent-out.png");
        crate::write_png(&transparent, w, h, &[255, 255, 255, 0].repeat((w * h) as usize)).unwrap();
        burn_label(&transparent, "1.0s", w, &transparent_out, &decoded).unwrap();
        let (_, _, px) = read_rgba(&transparent_out).unwrap();
        assert_eq!(&px[..4], &[0, 0, 0, 255]);
        assert!(px.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));

        let opaque = dir.join("opaque.png");
        let opaque_out = dir.join("opaque-out.png");
        crate::write_png(&opaque, w, h, &[255, 255, 255, 255].repeat((w * h) as usize)).unwrap();
        burn_label(&opaque, "1.0s", w, &opaque_out, &decoded).unwrap();
        let (_, _, px) = read_rgba(&opaque_out).unwrap();
        assert_eq!(&px[..4], &[76, 76, 76, 255]);
    }

    #[test]
    fn lint_z_order_fix_for_negative_under_zindex_does_not_remove_over_zindex() {
        let dir = test_dir("z-order-neg");
        let _scratch = crate::TempDir(dir.clone());
        let g = |id: &str, s, e, z| Item { z_index: z, ..item(id, s, e, text(id)) };
        let p = project(&dir, vec![
            track("fx", TrackKind::Video, vec![g("halftone", 0, 4000, -1.0)]),
            track("gfx", TrackKind::Video, vec![g("g0", 0, 2000, 0.0), g("g2", 2000, 4000, 2.0)]),
        ]);
        let z: Vec<_> = lint(&p, &dir).into_iter().filter(|f| f.message.starts_with("z-order")).collect();
        assert_eq!(z.len(), 2, "{z:?}");
        assert!(z[0].message.contains("g0"), "{}", z[0].message);
        assert_eq!(z[0].fix, "remove halftone's negative zIndex or set it above 0 to draw it on top");
        assert!(!z[0].fix.contains("remove g0's zIndex"));
        assert!(z[1].message.contains("g2"), "{}", z[1].message);
        assert_eq!(z[1].fix, "give halftone a zIndex above 2 to draw it on top");
        assert!(!z[1].fix.contains("remove g2's zIndex"));
    }
}

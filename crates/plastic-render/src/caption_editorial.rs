//! A speech layer is not a title effect. Its shape and contrast stay stable
//! as timing changes the emphasis, and it is composited in front of mattes.

use super::*;
use tiny_skia::{LineCap, Stroke};

const INK: [u8; 3] = hex(0xF7F4EF);
const CANVAS: [u8; 3] = hex(0x191A1D);
const SURFACE: [u8; 3] = hex(0x24292E);
const NEUTRAL: [u8; 3] = hex(0xC4CAD2);
const ACCENT: [u8; 3] = hex(0xEFB268);
const MIN_SIZE: f32 = 58.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mark { None, Tint, Underline, Cascade, Wipe, Pulse, Frame, Margin, Stack, Ring, Spotlight, Border }

#[derive(Clone, Copy, Debug, PartialEq)]
struct Plate {
    radius: f32,
    light: bool,
    paper: bool,
    mark: Mark,
}

pub(super) const IDS: &[&str] = &[
    "classic-v2",
    "butter-serif-v2",
    "landmark-v2",
    "behind-subject-v2",
    "margin-type-v2",
    "poster-stack-v2",
    "soft-script-v2",
    "chrome-italic-v2",
    "scrapbook-cutout-v2",
    "marker-circle-v2",
    "neo-brutal-v2",
    "hero-world-wall-v2",
    "Cascade-v2",
    "rapid-reveal-v2",
    "stacked-emphasis-v2",
    "word-pop-v2",
    "pulse-cut-v2",
    "beast-mode-v2",
    "minimal-modern-v2",
    "spotlight-v2",
    "subtitle-v2",
    "bold-v2",
];

pub(super) fn preset_id(id: &str) -> Option<&'static str> {
    IDS.iter().copied().find(|name| *name == id)
}

pub(super) fn preset_name(id: &str) -> Option<&'static str> {
    preset_id(id)?.strip_suffix("-v2")
}


fn design(id: &str) -> (&'static str, bool, Plate) {
    use Mark::*;
    let (face, italic, radius, light, paper, mark) = match id {
        "butter-serif" => ("Playfair Display", true, 10.0, true, false, None),
        "landmark" => ("Anton", false, 10.0, false, false, Tint),
        "behind-subject" => ("Inter", false, 10.0, false, false, Frame),
        "margin-type" => ("Oswald", false, 10.0, false, false, Margin),
        "poster-stack" => ("Manrope", false, 10.0, false, false, Stack),
        "soft-script" => ("Caveat", false, 20.0, false, false, None),
        "chrome-italic" => ("Rubik", true, 5.0, false, false, Frame),
        "scrapbook-cutout" => ("Rubik", false, 10.0, true, true, Underline),
        "marker-circle" => ("Inter", false, 10.0, false, false, Ring),
        "neo-brutal" => ("Anton", false, 2.0, true, false, Border),
        "hero-world-wall" => ("Anton", false, 10.0, false, false, Margin),
        "Cascade" => ("Inter", false, 24.0, false, false, Cascade),
        "rapid-reveal" => ("Manrope", false, 7.0, false, false, Wipe),
        "stacked-emphasis" => ("Manrope", false, 14.0, false, false, Stack),
        "word-pop" => ("Rubik", false, 10.0, false, false, Underline),
        "pulse-cut" => ("Manrope", false, 28.0, false, false, Pulse),
        "beast-mode" => ("Anton", false, 2.0, false, false, Frame),
        "minimal-modern" => ("Inter", false, 10.0, false, false, None),
        "spotlight" => ("Inter", false, 10.0, false, false, Spotlight),
        "classic" => ("Inter", false, 10.0, false, false, Tint),
        "subtitle" => ("Inter", false, 5.0, false, false, None),
        "bold" => ("Inter", false, 10.0, true, false, Tint),
        _ => unreachable!("protected style for every registered preset"),
    };
    (face, italic, Plate { radius, light, paper, mark })
}

fn selected<'a>(input: &CaptionInput<'a>) -> Option<CaptionInput<'a>> {
    if input.style.segments.is_empty() {
        return Some(CaptionInput { ..*input });
    }
    let segment = input.style.segments.iter().find(|s| input.since_start >= s.start && input.since_start < s.end)?;
    Some(CaptionInput { text: &segment.text, words: &segment.words, ..*input })
}

pub(super) fn appearance_for<'a>(style: &'a CaptionStyle, name: &str, georgia: bool) -> Appearance<'a> {
    let (face, italic, plate) = design(name);
    let ov = &style.overrides;
    let face = ov.font_family.as_deref().unwrap_or(face);
    let (text, bg) = if plate.light { (CANVAS, INK) } else if plate.mark == Mark::None { (INK, SURFACE) } else { (INK, CANVAS) };
    let text_color = ov.text_color.as_deref().and_then(parse_rgba).unwrap_or((text, 1.0));
    let highlight = parse_rgba(&style.highlight).unwrap_or((ACCENT, 1.0));
    // A translucent authored fill must still compose over footage. An explicit plate wins.
    let bg_alpha = ov.background_opacity.unwrap_or(if ov.background_color.is_none() && (text_color.1 < 1.0 || highlight.1 < 1.0) {
        0.0
    } else if plate.light { 1.0 } else { 0.96 });
    Appearance {
        font: Font {
            family: family_for(face, georgia),
            weight: ov.font_weight.unwrap_or(600),
            italic: ov.italic.unwrap_or(italic),
            lh: ov.line_height.unwrap_or(1.15).max(1.04),
            ls: 0.0,
        },
        size: ov.font_size.unwrap_or(if matches!(name, "soft-script" | "chrome-italic") { 67.0 } else { MIN_SIZE }),
        text_color,
        highlight: if plate.mark == Mark::None && style.highlight.is_empty() { text_color } else { highlight },
        box_: (bg_alpha > 0.0).then(|| (ov.background_color.as_deref().and_then(parse_hex).unwrap_or(bg), bg_alpha)),
        shadow: if ov.shadow_color.is_some() || ov.shadow_blur.is_some() || ov.shadow_x.is_some() || ov.shadow_y.is_some() {
            let (rgb, alpha) = ov.shadow_color.as_deref().and_then(parse_rgba).unwrap_or((CANVAS, 0.5));
            Some(Shadow { rgb, alpha, x: ov.shadow_x.unwrap_or(0.0), y: ov.shadow_y.unwrap_or(0.0), blur: ov.shadow_blur.unwrap_or(0.0) })
        } else { None },
        decoration: ov.text_decoration.as_deref().filter(|v| matches!(*v, "underline" | "line-through")),
        poster_second_line_defaults: None,
    }
}

pub(super) fn raster_size(style: &CaptionStyle, size: f32, w: u32, h: u32, project_h: u32) -> f32 {
    let unit = w.min(h) as f32 / 1080.0;
    if style.overrides.font_size.is_some() {
        (size * h as f32 / project_h.max(1) as f32).max(MIN_SIZE * unit)
    } else {
        size * unit
    }
}

pub(super) fn place_for(style: &CaptionStyle, w: u32, h: u32, m: f32) -> Placement {
    let safe = h as f32 * if w < h { 0.18 } else { 0.13 };
    let (x, y, scale, rotation) = style.transform.map_or((0.0, 0.0, 1.0, 0.0), |t| (t.x * m, t.y * m, t.scale, t.rotation));
    let position = style.position.unwrap_or(CaptionPosition::Bottom);
    let offset_y = style.overrides.offset_y.map_or(safe, |y| y * m);
    Placement { x, y, scale, rotation, position, offset_y }
}

type Measure<'a> = dyn FnMut(&str) -> f32 + 'a;

// Split at word edges. A single URL or unbroken identifier can still wrap.
fn wrap(text: &str, limit: f32, measure: &mut Measure<'_>) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut last_boundary = None;
    for (at, ch) in text.char_indices() {
        if at < start { continue; }
        if ch.is_whitespace() {
            if at == start { start += ch.len_utf8(); } else { last_boundary = Some(at); }
            continue;
        }
        let end = at + ch.len_utf8();
        if at > start && measure(&text[start..end]) > limit {
            let cut = last_boundary.filter(|&b| b > start).unwrap_or(at);
            lines.push(start..cut);
            start = if cut == at { at } else {
                text[cut..at].char_indices().find(|&(_, c)| !c.is_whitespace()).map_or(at, |(i, _)| cut + i)
            };
            if start < at && measure(&text[start..end]) > limit {
                lines.push(start..at);
                start = at;
            }
            last_boundary = None;
        }
    }
    if let Some(rest) = text.get(start..) {
        let trimmed = rest.trim_end();
        if !trimmed.is_empty() { lines.push(start..start + trimmed.len()); }
    }
    lines
}

fn split_in_two(text: &str, limit: f32, measure: &mut Measure<'_>) -> Option<Vec<Range<usize>>> {
    let mut best = f32::INFINITY;
    let mut result = None;
    for (at, c) in text.char_indices().filter(|&(_, c)| c.is_whitespace()) {
        let a = text[..at].trim_end();
        let b = text[at + c.len_utf8()..].trim_start();
        if a.is_empty() || b.is_empty() { continue; }
        let (wa, wb) = (measure(a), measure(b));
        if wa.max(wb) <= limit && (wa - wb).abs() < best {
            best = (wa - wb).abs();
            result = Some(vec![0..a.len(), text.len() - b.len()..text.len()]);
        }
    }
    result
}

impl CaptionPainter {
    pub(crate) fn paint_editorial_backdrop(&mut self, input: &CaptionInput, cw: u32, ch: u32) -> Option<CaptionFrame> {
        if input.style.preset != "behind-subject-v2" { return None; }
        let input = selected(input)?;
        let (_, hidden) = active_word(input.words, input.since_start);
        if hidden { return None; }
        // Pick a short word from the phrase. The decorative echo is never the
        // only place that word appears, and it disappears without a matte.
        let word = input.text.split_whitespace().map(|word| word.trim_matches(|c: char| !c.is_alphabetic()))
            .find(|word| (5..=16).contains(&word.chars().count()))?.to_uppercase();
        let key = format!("editorial-backdrop:{cw}x{ch}:{word}");
        let version = crate::caption::key_version(&key);
        let raster = if let Some(hit) = self.cache.get(&key) {
            Arc::clone(hit)
        } else {
            let size = cw.min(ch) as f32 * 0.196;
            let font = Font { family: "Anton", weight: 400, italic: false, lh: 1.15, ls: 0.0 };
            let runs = [Run::new(&word, (INK, 1.0), 1.0, 0.0)];
            let natural = self.shape_runs(&runs, &font, size).1;
            let size = size * (cw as f32 * 0.67 / natural.max(1.0)).min(1.0);
            let (mut shaped, measure) = self.shape_runs(&runs, &font, size);
            let w = (measure + 24.0).ceil() as u32;
            let h = (size * 1.4).ceil() as u32;
            let mut glyphs = Glyphs::new(w as usize, h as usize, false);
            let layout = shaped.first_mut()?;
            let baseline = h as f32 / 2.0 + CAP_HEIGHT * size / 2.0;
            self.draw_run(&mut glyphs, &mut layout.buffer, (INK, 1.0),
                (12, (baseline - layout.line_y).round() as i32), 1.0);
            let mut pixmap = Pixmap::new(w, h)?;
            composite(pixmap.data_mut(), &glyphs.fill);
            let raster = Arc::new(CaptionRaster { width: w, height: h, font_px: Some(size), rgba: pixmap.take() });
            if self.cache.len() >= CACHE_LIMIT { self.cache.clear(); }
            self.cache.insert(key, Arc::clone(&raster));
            raster
        };
        Some(CaptionFrame { raster, version, x: cw as f32 * 0.015, y: ch as f32 * 0.04,
            scale: 1.0, opacity: input.style.opacity * 0.46 })
    }

    pub(super) fn paint_protected(&mut self, input: &CaptionInput, cw: u32, ch: u32) -> Option<CaptionFrame> {
        if cw == 0 || ch == 0 { return None; }
        let input = selected(input)?;
        let (active, hidden) = active_word(input.words, input.since_start);
        let last_started = active;
        let active = active.filter(|_| input.words.last().is_some_and(|last| input.since_start < last.end));
        if hidden || input.text.trim().is_empty() { return None; }
        let name = preset_name(&input.style.preset)?;
        let plate = design(name).2;
        let time_key = if plate.mark == Mark::Cascade {
            let start = input.words.first().map_or(Time::ZERO, |word| word.start);
            let duration = Time::from_millis(90 * input.words.len().min(128) as i64 + 120);
            (input.since_start - start).0.clamp(0, duration.0)
        } else if matches!(plate.mark, Mark::Wipe | Mark::Pulse) {
            active.and_then(|i| input.words.get(i)).map_or(0, |word| {
                (input.since_start - word.start).0.clamp(0, Time::from_millis(180).0)
            })
        } else { 0 };
        let key = format!("speech:{cw}x{ch}:{}:{:?}:{:?}:{:?}:{active:?}:{last_started:?}:{time_key}",
            input.project_height, input.style, input.text, input.words);
        let version = crate::caption::key_version(&key);
        let raster = if let Some(hit) = self.cache.get(&key) {
            Arc::clone(hit)
        } else {
            let raster = Arc::new(self.render_protected(&input, cw, ch, name, plate, active)?);
            if self.cache.len() >= CACHE_LIMIT { self.cache.clear(); }
            self.cache.insert(key, Arc::clone(&raster));
            raster
        };
        if self.swash.image_cache.len() > 1024 || self.swash.outline_command_cache.len() > 1024 {
            self.swash = SwashCache::new();
        }
        let (cw, ch) = (cw as f32, ch as f32);
        let (w, h) = (raster.width as f32, raster.height as f32);
        let p = place_for(input.style, cw as u32, ch as u32, ch / input.project_height.max(1) as f32);
        let inset = cw * 0.055;
        let safe = ch * if cw < ch { 0.18 } else { 0.08 };
        // Fit the automatic layout, but leave an editor's explicit transform
        // intact. Timeline verification uses the resulting bounds to report
        // authored captions that were moved entirely outside the canvas.
        let authored = input.style.transform.is_some();
        let scale = if authored { p.scale } else {
            p.scale.min((cw - 2.0 * inset) / w).min((ch - 2.0 * safe) / h)
        };
        let x_max = (cw / 2.0 - inset - w * scale / 2.0).max(0.0);
        let y_max = (ch / 2.0 - safe - h * scale / 2.0).max(0.0);
        let edge = ch / 2.0 - p.offset_y - h * scale / 2.0;
        let y = match p.position { CaptionPosition::Bottom => edge, CaptionPosition::Top => -edge, CaptionPosition::Center => 0.0 };
        let (x, y) = if authored { (p.x, y + p.y) } else {
            (p.x.clamp(-x_max, x_max), (y + p.y).clamp(-y_max, y_max))
        };
        Some(CaptionFrame { raster, version, x, y, scale, opacity: input.style.opacity })
    }

    fn render_protected(&mut self, input: &CaptionInput, cw: u32, ch: u32, name: &str, plate: Plate, active: Option<usize>) -> Option<CaptionRaster> {
        let a = appearance_for(input.style, name, self.georgia);
        let unit = cw.min(ch) as f32 / 1080.0;
        let authored = ch as f32 / input.project_height.max(1) as f32;
        let mut d = raster_size(input.style, a.size, cw, ch, input.project_height);
        let mut text = cased(input.text, Case::Keep).trim().to_owned();
        if plate.mark == Mark::Ring {
            // Reserve room for the ring before measuring the lines. Word timing
            // can move the ring, but never the letters around it.
            text = text.split_whitespace().collect::<Vec<_>>().join("  ");
        }
        let words = word_ranges(&text, input.words, Case::Keep);
        if let Some(first) = text.get_mut(..1) { first.make_ascii_uppercase(); }
        let max_width = cw as f32 * 0.888;
        let pad = (if plate.mark == Mark::Border { 40.0 } else { 28.0 }) * unit;
        let pad_y = (if plate.mark == Mark::Border { 30.0 } else { 18.0 }) * unit;
        let limit = max_width - 2.0 * pad;
        let width = |p: &mut CaptionPainter, text: &str, size| p.shape_runs(&[Run::new(text, a.text_color, 1.0, 0.0)], &a.font, size).1;
        let mut lines = wrap(&text, limit, &mut |s| width(self, s, d));
        if lines.len() > 2 && d > MIN_SIZE * unit {
            d = MIN_SIZE * unit;
            lines = wrap(&text, limit, &mut |s| width(self, s, d));
        }
        // Authored untimed copy has no clock to page by. Fit the whole phrase.
        while lines.len() > 2 && input.words.is_empty() && d > 1.0 {
            d *= 0.92;
            lines = wrap(&text, limit, &mut |s| width(self, s, d));
        }
        if lines.len() <= 2 && (lines.len() == 2 || plate.paper || name == "stacked-emphasis")
            && let Some(even) = split_in_two(&text, limit, &mut |s| width(self, s, d))
        {
            lines = even;
        }
        let spoken = input.words.iter().zip(&words).rfind(|(w, r)| w.start <= input.since_start && r.is_some())
            .and_then(|(_, r)| r.as_ref()).map_or(0, |r| r.start);
        let page = lines.iter().rposition(|r| r.start <= spoken).unwrap_or(0) / 2;
        let lines = lines.get(page * 2..)?.iter().take(2);
        let mut content_w = 0.0_f32;
        let active_range = active.and_then(|i| words.get(i)).and_then(Option::as_ref);
        let explicit_tint = !input.style.highlight.is_empty();
        let rows: Vec<_> = lines.map(|line| {
            let active = active_range.and_then(|r| {
                let start = r.start.max(line.start);
                let end = r.end.min(line.end);
                (start < end).then(|| start - line.start..end - line.start)
            });
            let painter_tint = explicit_tint || (!plate.light && matches!(plate.mark, Mark::Tint | Mark::Underline | Mark::Margin | Mark::Stack));
            let line_text = &text[line.clone()];
            let tint = if painter_tint { a.highlight } else { a.text_color };
            let runs = if let Some(hl) = &active {
                highlight_runs(line_text, hl.clone(), a.text_color, tint)
            } else { vec![Run::new(line_text, a.text_color, 1.0, 0.0)] };
            // Shape the entire line. Shaping isolated runs can lose inter-word
            // space and move the baseline or line edges as emphasis changes.
            let attrs = a.font.attrs();
            let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(d, d * a.font.lh));
            buffer.set_wrap(Wrap::None);
            buffer.set_rich_text(
                runs.iter().map(|run| {
                    let ([r, g, b], alpha) = run.color;
                    (run.text.as_str(), attrs.clone().color(Color::rgba(r, g, b, (alpha * 255.0).round() as u8)))
                }),
                &attrs, Shaping::Advanced, None,
            );
            buffer.shape_until_scroll(&mut self.font_system, false);
            let n = line_width(&buffer);
            content_w = content_w.max(n);
            (buffer, n, active, line.start)
        }).collect();
        if rows.is_empty() { return None; }
        let row_height = d * a.font.lh;
        let step = row_height + if plate.paper {
            2.0 * pad_y + (content_w * 0.04).max(14.0 * unit)
        } else if plate.mark == Mark::Ring { d * 0.24 } else { 0.0 };
        let (w, h) = ((content_w + 2.0 * pad).ceil() as u32, (step * (rows.len() - 1) as f32 + row_height + 2.0 * pad_y).ceil() as u32);
        let mut pixmap = Pixmap::new(w, h)?;
        let radius = (plate.radius * unit).min(h as f32 / 2.0);
        let path = box_path(w as f32, h as f32, radius)?;
        if let Some((rgb, alpha)) = a.box_ {
            if plate.paper {
                for (i, (_, n, _, _)) in rows.iter().enumerate() {
                    let left = (content_w - n) / 2.0 + 5.0 * unit;
                    let top = i as f32 * step + 8.0 * unit;
                    let right = w as f32 - left;
                    let bottom = top + row_height + 2.0 * pad_y - 16.0 * unit;
                    let strip = torn_strip(left, top, right, bottom, unit)?;
                    let pose = Transform::from_rotate_at(if i == 0 { -2.0 } else { 1.0 },
                        w as f32 / 2.0, (top + bottom) / 2.0);
                    pixmap.fill_path(&strip, &paint(rgb, alpha), FillRule::Winding, pose, None);
                }
            } else if plate.mark == Mark::Border {
                let offset = 16.0 * unit;
                let border = 8.0 * unit;
                let chip = tiny_skia::Rect::from_ltrb(border, border, w as f32 - offset, h as f32 - offset)?;
                let chip = PathBuilder::from_rect(chip);
                pixmap.fill_path(&chip, &paint(ACCENT, alpha), FillRule::Winding,
                    Transform::from_translate(offset, offset), None);
                pixmap.fill_path(&chip, &paint(rgb, alpha), FillRule::Winding, Transform::identity(), None);
                pixmap.stroke_path(&chip, &paint(CANVAS, alpha), &Stroke { width: border, ..Stroke::default() },
                    Transform::identity(), None);
            } else {
                pixmap.fill_path(&path, &paint(rgb, alpha), FillRule::Winding, Transform::identity(), None);
            }
        }
        if plate.mark == Mark::Frame {
            let mut border = PathBuilder::new();
            border.move_to(pad, 6.0 * unit);
            border.line_to(w as f32 - pad, 6.0 * unit);
            rule(&mut pixmap, border, NEUTRAL, 3.0 * unit);
        }
        if matches!(plate.mark, Mark::Margin | Mark::Stack) {
            let mut rail = PathBuilder::new();
            let inset = 7.0 * unit;
            rail.move_to(inset, pad_y);
            rail.line_to(inset, h as f32 - pad_y);
            if plate.mark == Mark::Stack {
                rail.move_to(w as f32 - inset, pad_y);
                rail.line_to(w as f32 - inset, h as f32 - pad_y);
            }
            rule(&mut pixmap, rail, ACCENT, 3.0 * unit);
        }
        let outline_preset = preset_for(name);
        let stroke = outline_preset.stroke.filter(|_| input.style.overrides.text_color.is_some());
        let outline = stroke.is_some() && (a.text_color.1 < 1.0 || a.highlight.1 < 1.0);
        let mut glyphs = Glyphs::new(w as usize, h as usize, outline);
        let cascade_at = input.words.first().map_or(0.0, |word| (input.since_start - word.start).secs() as f32);
        let word_age = active.and_then(|i| input.words.get(i))
            .map_or(0.0, |word| (input.since_start - word.start).secs() as f32);
        for (index, (buffer, n, active_range, line_start)) in rows.into_iter().enumerate() {
            let x = (w as f32 - n) / 2.0;
            let center = pad_y + step * index as f32 + row_height / 2.0;
            let baseline = center + CAP_HEIGHT * d / 2.0;
            if let Some(layout) = buffer.layout_runs().next() {
                let origin = (x.round() as i32, (baseline - layout.line_y).round() as i32);
                let extent = |range: Range<usize>| layout.glyphs.iter().filter(|g| g.start < range.end && g.end > range.start)
                    .fold((n, 0.0_f32), |(lo, hi), g| (lo.min(g.x), hi.max(g.x + g.w)));
                if plate.mark == Mark::Cascade {
                    for (i, range) in words.iter().enumerate().take(128) {
                        let Some(range) = range else { continue };
                        let (lo, hi) = extent(range.start.saturating_sub(line_start)..range.end.saturating_sub(line_start));
                        let fade = ease_out_cubic((cascade_at - 0.09 * i as f32) / 0.12);
                        if hi > lo && fade > 0.0 {
                            let y = baseline + d * 0.24 + (1.0 - fade) * 6.0 * unit;
                            let len = ((hi - lo) * 0.48).max(4.0 * unit);
                            let mut tick = PathBuilder::new();
                            tick.move_to(x + lo, y);
                            tick.line_to(x + lo + len * fade, y);
                            rule(&mut pixmap, tick, if Some(i) == active { ACCENT } else { NEUTRAL }, 4.0 * unit);
                        }
                    }
                }
                if plate.mark == Mark::Pulse {
                    let mut dot = PathBuilder::new();
                    let pulse = if active.is_some() { 1.0 - ease_out_cubic(word_age / 0.18) } else { 0.0 };
                    dot.push_circle(13.0 * unit, center, (4.0 + 3.0 * pulse) * unit);
                    pixmap.fill_path(&dot.finish()?, &paint(ACCENT, 1.0), FillRule::Winding,
                        Transform::identity(), None);
                }
                if let Some(active_range) = active_range
                    && matches!(plate.mark, Mark::Underline | Mark::Wipe | Mark::Ring | Mark::Spotlight)
                {
                    let (lo, hi) = extent(active_range);
                    if hi > lo {
                        let y = baseline + d * 0.21;
                        let mut line = PathBuilder::new();
                        if plate.mark == Mark::Spotlight {
                            let width = hi - lo + 16.0 * unit;
                            let height = row_height + 2.0 * unit;
                            let badge = box_path(width, height, 7.0 * unit)?;
                            pixmap.fill_path(&badge, &paint(ACCENT, 0.18), FillRule::Winding,
                                Transform::from_translate(x + lo - 8.0 * unit, center - height / 2.0), None);
                        } else if plate.mark == Mark::Ring {
                            let half = d * 0.52 + 12.0 * unit;
                            let rect = tiny_skia::Rect::from_ltrb(x + lo - 23.0 * unit, center - half,
                                x + hi + 23.0 * unit, center + half)?;
                            line.push_oval(rect);
                        } else if plate.mark == Mark::Wipe {
                            let u = ease_out_cubic(word_age / 0.18);
                            let width = ((hi - lo + 14.0 * unit) * u).max(unit);
                            let height = d + 5.0 * unit;
                            let badge = box_path(width, height, 5.0 * unit)?;
                            pixmap.fill_path(&badge, &paint(ACCENT, 0.26), FillRule::Winding,
                                Transform::from_translate(x + lo - 7.0 * unit, center - height / 2.0), None);
                            line.move_to(x + lo - 7.0 * unit, y);
                            line.line_to(x + lo - 7.0 * unit + width, y);
                        } else {
                            line.move_to(x + lo, y);
                            line.line_to(x + hi, y);
                        }
                        rule(&mut pixmap, line, if plate.light { CANVAS } else { ACCENT }, 3.0 * unit);
                    }
                }
                self.draw_editorial_run(&mut glyphs, layout, origin);
                decorate(&mut glyphs, a.text_color, (x, center), (n, d), a.decoration, 1.0);
            }
        }
        if let Some(sh) = a.shadow {
            let moved = shift(&glyphs.cov, glyphs.w, glyphs.h, (sh.x * authored).round() as i32, (sh.y * authored).round() as i32);
            let blurred = box_blur(moved, glyphs.w, glyphs.h, (sh.blur * authored / 2.0).round() as usize);
            composite(pixmap.data_mut(), &tint(&blurred, sh.rgb, sh.alpha));
        }
        if let Some((rgb, thickness)) = stroke {
            let grown = glyphs.stroke((thickness * d / outline_preset.size / 2.0).round() as usize);
            composite(pixmap.data_mut(), &tint(&grown, rgb, 1.0));
        }
        composite(pixmap.data_mut(), &glyphs.fill);
        Some(CaptionRaster { width: w, height: h, font_px: Some(d), rgba: pixmap.take() })
    }

    fn draw_editorial_run(&mut self, out: &mut Glyphs, line: cosmic_text::LayoutRun<'_>, (ox, oy): (i32, i32)) {
        for glyph in line.glyphs {
            let p = glyph.physical((0.0, line.line_y), 1.0);
            let base = glyph.color_opt.unwrap_or(Color::rgb(INK[0], INK[1], INK[2]));
            self.swash.with_pixels(&mut self.font_system, p.cache_key, base, |x, y, pixel| {
                let x = ox + p.x + x;
                let y = oy + p.y + y;
                if x < 0 || y < 0 || x as usize >= out.w || y as usize >= out.h { return; }
                let index = y as usize * out.w + x as usize;
                let coverage = f32::from(pixel.a()) / 255.0;
                let alpha = coverage * f32::from(base.a()) / 255.0;
                if let Some(mask) = &mut out.outline {
                    mask[index] = coverage + mask[index] * (1.0 - coverage);
                }
                let dst = &mut out.fill[index];
                for (c, value) in [pixel.r(), pixel.g(), pixel.b()].into_iter().enumerate() {
                    dst[c] = f32::from(value) / 255.0 * alpha + dst[c] * (1.0 - alpha);
                }
                dst[3] = alpha + dst[3] * (1.0 - alpha);
                out.cov[index] = dst[3];
            });
        }
    }
}

fn torn_strip(left: f32, top: f32, right: f32, bottom: f32, unit: f32) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    path.move_to(left, top);
    path.line_to(right, top);
    for i in 1..=7 {
        let x = right - if i % 2 == 0 { 0.0 } else { 5.0 * unit };
        path.line_to(x, top + (bottom - top) * i as f32 / 8.0);
    }
    path.line_to(right, bottom);
    path.line_to(left, bottom);
    for i in (1..=7).rev() {
        let x = left + if i % 2 == 0 { 0.0 } else { 5.0 * unit };
        path.line_to(x, top + (bottom - top) * i as f32 / 8.0);
    }
    path.close();
    path.finish()
}

fn paint(rgb: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    paint
}

fn rule(out: &mut Pixmap, line: PathBuilder, rgb: [u8; 3], width: f32) {
    if let Some(path) = line.finish() {
        out.stroke_path(&path, &paint(rgb, 1.0), &Stroke { width, line_cap: LineCap::Round, ..Stroke::default() }, Transform::identity(), None);
    }
}

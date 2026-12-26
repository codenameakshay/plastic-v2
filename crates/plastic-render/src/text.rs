use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Color, Family, FontSystem, Metrics, Shaping, Stretch, Style, SwashCache, Weight, Wrap, fontdb,
    skrifa::{self, MetadataProvider},
};
use plastic_core::model::{TextAlign, TextDecoration, TextStyle};
use plastic_core::motion::Letters;
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

const BUNDLED: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/Inter-Light.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Inter-ExtraBold.ttf"),
    include_bytes!("../../../assets/fonts/captions/Anton-Regular.ttf"),
    include_bytes!("../../../assets/fonts/captions/Oswald[wght].ttf"),
    include_bytes!("../../../assets/fonts/captions/Caveat[wght].ttf"),
    include_bytes!("../../../assets/fonts/captions/Rubik[wght].ttf"),
    include_bytes!("../../../assets/fonts/captions/Rubik-Italic[wght].ttf"),
    include_bytes!("../../../assets/fonts/captions/Manrope[wght].ttf"),
    include_bytes!("../../../assets/fonts/captions/PlayfairDisplay-Italic[wght].ttf"),
];
const CAP_HEIGHT: f32 = 0.727;
const CORNER_KAPPA: f32 = 0.552_284_8;
const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

pub struct TextRaster {
    pub width: u32,
    pub height: u32,
    /// Glyph size in raster pixels, after fitting the title to the canvas.
    pub font_px: f32,
    /// Premultiplied RGBA8.
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Default)]
pub struct TextPaintOptions {
    pub chars: Option<f32>,
    pub box_radius: f32,
    pub blur: f32,
    pub border_progress: Option<f32>,
    pub letters: Option<Letters>,
}

pub struct TextPainter {
    font_system: FontSystem,
    swash: SwashCache,
}

#[derive(Clone, Copy)]
struct Size {
    f: f32,
    lh: f32,
    ls: f32,
}

struct Face {
    family: String,
    weight: Weight,
    /// The matched face's style (normal, italic or oblique).
    style: Style,
    /// The matched face's width variant.
    stretch: Stretch,
    /// Italic was asked for, but the family only has an upright face, so it is slanted.
    slanted: bool,
    ls_em: f32,
}

struct Laid {
    lines: Vec<Buffer>,
    widths: Vec<f32>,
    content_w: f32,
    content_h: f32,
    pad: f32,
    extra: f32,
    fit_w: f32,
    w: u32,
    h: u32,
}

impl TextPainter {
    pub fn new() -> TextPainter {
        let mut db = fontdb::Database::new();
        for &bytes in BUNDLED {
            db.load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
        }
        db.load_system_fonts();
        TextPainter {
            font_system: FontSystem::new_with_locale_and_db("en-US".into(), db),
            swash: SwashCache::new(),
        }
    }

    /// Rasterizes a text item at canvas_h (k = canvas_h/1080). `chars`: fraction of characters shown (typewriter), None = all.
    /// `box_radius`: the item's static borderRadius in output px, used for the background box.
    pub fn paint(&mut self, text: &str, style: &TextStyle, canvas_w: u32, canvas_h: u32, options: TextPaintOptions) -> TextRaster {
        let TextPaintOptions { chars, box_radius, .. } = options;
        let k = canvas_h as f32 / 1080.0;
        let family = self.resolve_family(&style.font_family);
        let (weight, face_style, stretch, slanted) = self.nearest_face(&family, style.font_weight, style.italic);
        let face = Face {
            family,
            weight,
            style: face_style,
            stretch,
            // ponytail: italic uses a real italic/oblique face when the family has one, else cosmic-text's synthetic oblique (its angle, not 12 degrees).
            slanted,
            ls_em: if style.font_size > 0.0 { style.letter_spacing / style.font_size } else { 0.0 },
        };
        let mut size = Size {
            f: style.font_size * k,
            lh: style.font_size * k * style.line_height,
            ls: style.letter_spacing * k,
        };

        let wrap_width = style.paragraph_width.filter(|w| w.is_finite() && *w > 0.0).map(|w| (w * k).max(size.f));
        let wrapped = self.wrap_lines(text, &face, size, wrap_width);
        let lines: Vec<&str> = wrapped.iter().map(|line| line.0.as_str()).collect();

        let budget = 0.9 * canvas_w as f32;
        let mut laid = self.layout(&lines, &face, style, size, options, (canvas_w, canvas_h));
        for _ in 0..2 {
            if wrap_width.is_some() || laid.fit_w <= budget {
                break;
            }
            let s = budget / laid.fit_w;
            size = Size {
                f: size.f * s,
                lh: size.lh * s,
                ls: size.ls * s,
            };
            laid = self.layout(&lines, &face, style, size, options, (canvas_w, canvas_h));
        }

        let Some(mut pixmap) = Pixmap::new(laid.w, laid.h) else {
            return TextRaster {
                width: 0,
                height: 0,
                font_px: size.f,
                rgba: Vec::new(),
            };
        };
        let (fw, fh) = (laid.w as f32, laid.h as f32);
        let (pad, extra) = (laid.pad, laid.extra);

        if let Some(bg) = style.background_color.as_deref() {
            let [r, g, b, a] = parse_color(bg).unwrap_or(BLACK);
            let bw = laid.content_w + 2.0 * pad;
            let bh = laid.content_h + 2.0 * pad;
            let radius = box_radius.clamp(0.0, (bw.min(bh) / 2.0).max(0.0));
            let alpha = (a as f32 * style.background_opacity).round().clamp(0.0, 255.0) as u8;
            if let Some(path) = rounded_rect((fw - bw) / 2.0, (fh - bh) / 2.0, bw, bh, radius) {
                let mut paint = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                paint.set_color_rgba8(r, g, b, alpha);
                pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }

        if let Some(border) = style.border_color.as_deref().and_then(parse_color).filter(|_| style.border_width > 0.0) {
            let bw = laid.content_w + 2.0 * pad;
            let bh = laid.content_h + 2.0 * pad;
            let progress = options.border_progress.unwrap_or(1.0).clamp(0.0, 1.0);
            if progress > 0.0 {
                let radius = box_radius.clamp(0.0, bw.min(bh) / 2.0);
                if let Some(path) = rounded_rect((fw - bw) / 2.0, (fh - bh) / 2.0, bw, bh, radius) {
                    let mut paint = Paint {
                        anti_alias: true,
                        ..Paint::default()
                    };
                    paint.set_color_rgba8(border[0], border[1], border[2], border[3]);
                    let mut stroke = Stroke { width: style.border_width, line_cap: LineCap::Round, ..Stroke::default() };
                    if progress < 1.0 {
                        let perimeter = 2.0 * (bw + bh);
                        stroke.dash = StrokeDash::new(vec![perimeter * progress, perimeter], 0.0);
                    }
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }

        let (w, h) = (laid.w as usize, laid.h as usize);
        let total = text.chars().count();
        let shown = chars.map_or(total, |c| (total as f32 * c.clamp(0.0, 1.0)).floor() as usize);
        let shown_end = text.char_indices().nth(shown).map_or(text.len(), |(index, _)| index);
        // Logical cluster order across lines: groups combining marks, counts ligatures/emoji as one, and runs RTL right-to-left.
        let mut letter_clusters: Vec<(usize, usize)> = Vec::new();
        if options.letters.is_some() {
            for (line_idx, buffer) in laid.lines.iter().enumerate() {
                for run in buffer.layout_runs() {
                    for glyph in run.glyphs {
                        if run.text.get(glyph.start..glyph.end).is_some_and(|s| !s.trim().is_empty()) {
                            letter_clusters.push((line_idx, glyph.start));
                        }
                    }
                }
            }
            letter_clusters.sort_unstable();
            letter_clusters.dedup();
        }
        let letter_total = letter_clusters.len();
        let mut cov = vec![0f32; w * h];
        let (cw, ch) = (w as i32, h as i32);
        let mut offset = 0usize;
        for (i, (buffer, line)) in laid.lines.iter_mut().zip(&lines).enumerate() {
            let line_chars = line.chars().count();
            let start = offset + text[offset..].find(*line).unwrap_or(0);
            offset = start + line.len();
            let visible_end = shown_end.min(offset).max(start);
            let visible = text[start..visible_end].chars().count();
            if visible == 0 {
                continue;
            }
            let width = laid.widths[i];
            let x0 = match style.align {
                TextAlign::Left | TextAlign::Justify => pad + extra,
                TextAlign::Center => fw / 2.0 - width / 2.0,
                TextAlign::Right => fw - pad - extra - width,
            };
            let y = fh / 2.0 - laid.content_h / 2.0 + size.lh / 2.0 + i as f32 * size.lh;
            let baseline = y + CAP_HEIGHT * size.f / 2.0;

            let mut prefix_buf = (visible < line_chars).then(|| {
                let prefix: String = line.chars().take(visible).collect();
                self.shape_line(&prefix, &face, size)
            });
            let draw_buf = prefix_buf.as_mut().unwrap_or(buffer);
            let line_y = draw_buf.layout_runs().next().map_or(0.0, |run| run.line_y);
            let (ox, oy) = (x0.round() as i32, (baseline - line_y).round() as i32);
            let gap_positions = if style.align == TextAlign::Justify && wrapped[i].1 {
                buffer_gaps(draw_buf)
            } else {
                Vec::new()
            };
            let expansion = if gap_positions.is_empty() { 0.0 } else {
                (laid.content_w - width).max(0.0) / line.matches(' ').count().max(1) as f32
            };
            let draw_width = line_width(draw_buf, size.ls) + gap_positions.len() as f32 * expansion;
            if let Some(letters) = options.letters {
                for run in draw_buf.layout_runs() {
                    for glyph in run.glyphs {
                        if run.text.get(glyph.start..glyph.end).is_none_or(|s| s.trim().is_empty()) {
                            continue;
                        }
                        let cluster = letter_clusters
                            .binary_search(&(i, glyph.start))
                            .unwrap_or_else(|pos| pos.saturating_sub(1));
                        let (alpha, down) = letters.at(cluster, letter_total);
                        let gap = gap_positions.partition_point(|&gap| gap < glyph.x) as f32 * expansion;
                        let placed = glyph.physical((gap, run.line_y + down * size.f), 1.0);
                        self.swash.with_pixels(&mut self.font_system, placed.cache_key, Color::rgba(255, 255, 255, 255), |x, y, color| {
                            let (px, py) = (ox + placed.x + x, oy + placed.y + y);
                            if px >= 0 && py >= 0 && px < cw && py < ch {
                                let a = color.a() as f32 / 255.0 * alpha;
                                let c = &mut cov[(py * cw + px) as usize];
                                *c += a - *c * a;
                            }
                        });
                    }
                }
            } else {
            draw_buf.draw(
                &mut self.font_system,
                &mut self.swash,
                Color::rgba(255, 255, 255, 255),
                |x, y, gw, gh, color| {
                    let x = x + (gap_positions.partition_point(|&gap| gap < x as f32) as f32 * expansion).round() as i32;
                    let a = color.a() as f32 / 255.0;
                    for dy in 0..gh as i32 {
                        for dx in 0..gw as i32 {
                            let (px, py) = (ox + x + dx, oy + y + dy);
                            if px < 0 || py < 0 || px >= cw || py >= ch {
                                continue;
                            }
                            let c = &mut cov[(py * cw + px) as usize];
                            *c += a - *c * a;
                        }
                    }
                },
            );
            }
            let y = match style.decoration {
                TextDecoration::Underline => Some(baseline + size.f * 0.09),
                TextDecoration::LineThrough => Some(baseline - size.f * 0.27),
                TextDecoration::None => None,
            };
            if let Some(y) = y {
                let deco_alpha = options.letters.map_or(1.0, |l| l.p.clamp(0.0, 1.0));
                if deco_alpha > 0.0 {
                    let row = (y.round() as i32).max(0)..((y + (size.f * 0.055).ceil().max(1.0)).round() as i32).min(ch);
                    let left = ox.clamp(0, cw) as usize;
                    let right = (x0 + draw_width).round().clamp(left as f32, cw as f32) as usize;
                    for y in row {
                        let start = y as usize * w;
                        for c in &mut cov[start + left..start + right] {
                            *c = (*c).max(deco_alpha);
                        }
                    }
                }
            }
        }

        let mut text_pixels = vec![0u8; w * h * 4];
        let data = &mut text_pixels;
        if let Some(sc) = style.shadow_color.as_deref()
            && shadow_in_budget(style, (canvas_w, canvas_h))
        {
            let sc = parse_color(sc).unwrap_or(BLACK);
            let mut shadow = shift(&cov, w, h, style.shadow_x.round() as i32, style.shadow_y.round() as i32);
            box_blur(&mut shadow, w, h, (style.shadow_blur / 2.0).round() as usize);
            composite(data, &shadow, sc);
        }
        if style.stroke_width > 0.0 {
            let r = (style.stroke_width / 2.0).round() as usize;
            if r > 0 {
                let outline = max_filter(&cov, w, h, r);
                let sc = style.stroke_color.as_deref().and_then(parse_color).unwrap_or(BLACK);
                composite(data, &outline, sc);
            }
        }
        let fill = parse_color(&style.color).unwrap_or(WHITE);
        composite(data, &cov, fill);
        if options.blur > 0.0 {
            for channel in 0..4 {
                let mut coverage: Vec<f32> = text_pixels.as_chunks::<4>().0.iter().map(|p| p[channel] as f32 / 255.0).collect();
                box_blur(&mut coverage, w, h, (options.blur / 2.0).round() as usize);
                for (pixel, value) in text_pixels.as_chunks_mut::<4>().0.iter_mut().zip(coverage) {
                    pixel[channel] = (value * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        for (dst, src) in pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(text_pixels.as_chunks::<4>().0) {
            let inv = 255 - src[3] as u32;
            for (d, &s) in dst.iter_mut().zip(src) {
                *d = (s as u32 + (*d as u32 * inv + 127) / 255).min(255) as u8;
            }
        }

        if self.swash.image_cache.len() > 1024 || self.swash.outline_command_cache.len() > 1024 {
            self.swash = SwashCache::new();
        }

        TextRaster {
            width: laid.w,
            height: laid.h,
            font_px: size.f,
            rgba: pixmap.take(),
        }
    }

    fn resolve_family(&self, font_family: &str) -> String {
        let first = font_family
            .split(',')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(['"', '\''])
            .trim();
        let mapped = match first.to_ascii_lowercase().as_str() {
            // Bundle import maps the reference editor's Helvetica alias to Inter; a native project gets the installed face.
            "" | "system-ui" | "sans-serif" => "Inter",
            "serif" => "Georgia",
            _ => first,
        };
        self.font_system
            .db()
            .faces()
            .flat_map(|face| &face.families)
            .find_map(|(name, _)| name.eq_ignore_ascii_case(mapped).then(|| name.clone()))
            .unwrap_or_else(|| "Inter".to_string())
    }

    /// The weight, style and stretch that a family has nearest to the wanted ones. cosmic-text uses a family only when
    /// the weight matches (either a static face's weight or along a variable `wght` axis), so a bold title in a static
    /// one-weight font would otherwise come out in another font.
    fn nearest_face(&self, family: &str, weight: u16, italic: bool) -> (Weight, Style, Stretch, bool) {
        let db = self.font_system.db();
        let wanted = if italic { Style::Italic } else { Style::Normal };
        // ponytail: no synthetic bold; add it when a title in a font without a bold face must look bold.
        let Some(id) = db.query(&fontdb::Query { families: &[Family::Name(family)], weight: Weight(weight), style: wanted, ..Default::default() }) else {
            return (Weight(weight), wanted, Stretch::Normal, false);
        };
        let Some(face) = db.face(id) else {
            return (Weight(weight), wanted, Stretch::Normal, false);
        };
        let resolved_weight = db.with_face_data(id, |data, index| {
            let axis = skrifa::FontRef::from_index(data, index).ok()?.axes().get_by_tag(skrifa::Tag::new(b"wght"))?;
            Some(Weight(f32::from(weight).clamp(axis.min_value(), axis.max_value()).round() as u16))
        }).flatten().unwrap_or(face.weight);
        (resolved_weight, face.style, face.stretch, italic && face.style == Style::Normal)
    }

    fn shape_line(&mut self, line: &str, face: &Face, size: Size) -> Buffer {
        let attrs = Attrs::new()
            .cache_key_flags(if face.slanted { CacheKeyFlags::FAKE_ITALIC } else { CacheKeyFlags::empty() })
            .family(Family::Name(face.family.as_str()))
            .weight(face.weight)
            .style(face.style)
            .stretch(face.stretch)
            .letter_spacing(face.ls_em);
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(size.f, size.lh));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        buffer.set_text(line, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        buffer
    }

    /// The flag marks a soft line break, which is eligible for justification.
    fn wrap_lines(&mut self, text: &str, face: &Face, size: Size, width: Option<f32>) -> Vec<(String, bool)> {
        let Some(width) = width else {
            return text.split('\n').map(|s| (s.to_owned(), false)).collect();
        };
        let mut lines = Vec::new();
        for line in text.split('\n') {
            let mut current = String::new();
            for word in line.split(' ') {
                let mut rest = word.to_string();
                while rest.chars().count() > 1 && line_width(&self.shape_line(&rest, face, size), size.ls) > width {
                    if !current.is_empty() {
                        lines.push((std::mem::take(&mut current), true));
                    }
                    let mut end = rest.chars().next().map_or(0, char::len_utf8);
                    for (index, ch) in rest.char_indices().skip(1) {
                        let next = index + ch.len_utf8();
                        if line_width(&self.shape_line(&rest[..next], face, size), size.ls) > width {
                            break;
                        }
                        end = next;
                    }
                    lines.push((rest[..end].to_string(), true));
                    rest = rest[end..].to_string();
                }
                let candidate = if current.is_empty() { rest.clone() } else { format!("{current} {rest}") };
                if current.is_empty() || line_width(&self.shape_line(&candidate, face, size), size.ls) <= width {
                    current = candidate;
                } else {
                    lines.push((std::mem::replace(&mut current, rest), true));
                }
            }
            lines.push((current, false));
        }
        lines
    }

    fn layout(&mut self, lines: &[&str], face: &Face, style: &TextStyle, size: Size, options: TextPaintOptions, canvas: (u32, u32)) -> Laid {
        let buffers: Vec<Buffer> = lines.iter().map(|line| self.shape_line(line, face, size)).collect();
        let widths: Vec<f32> = buffers.iter().map(|b| line_width(b, size.ls)).collect();
        let max_w = widths.iter().copied().fold(0.0, f32::max);
        let content_w = if let Some(width) = style.paragraph_width.filter(|w| w.is_finite() && *w > 0.0) {
            max_w.max(width * size.f / style.font_size).max(size.f).max(1.0)
        } else {
            max_w.max(2.0 * size.f).max(1.0)
        };
        let content_h = (lines.len() as f32 * size.lh).max(size.lh);
        let pad = style.background_padding.unwrap_or(f32::max(8.0, 0.05 * size.f));
        let shadow_extent = if shadow_in_budget(style, canvas) {
            style.shadow_blur + style.shadow_x.abs().max(style.shadow_y.abs())
        } else {
            0.0
        };
        let border_extra = f32::max(0.1 * size.f, style.stroke_width / 2.0)
            .max(2.0 * options.blur).ceil();
        let extra = f32::max(
            0.1 * size.f,
            style.stroke_width / 2.0 + shadow_extent,
        ).max(2.0 * options.blur).max(if options.letters.is_some() { Letters::REACH * size.f } else { 0.0 }).ceil();
        let w = (content_w + 2.0 * pad + 2.0 * extra).ceil() as u32;
        let h = (content_h + 2.0 * pad + 2.0 * extra).ceil() as u32;
        Laid {
            lines: buffers,
            widths,
            content_w,
            content_h,
            pad,
            extra,
            fit_w: (content_w + 2.0 * pad + 2.0 * border_extra).ceil(),
            w,
            h,
        }
    }
}

fn buffer_gaps(buffer: &Buffer) -> Vec<f32> {
    let Some(run) = buffer.layout_runs().next() else { return Vec::new() };
    let mut gaps: Vec<_> = run.glyphs.iter()
        .filter(|glyph| run.text.get(glyph.start..glyph.end) == Some(" "))
        .map(|glyph| glyph.x + glyph.w * 0.5)
        .collect();
    gaps.sort_by(f32::total_cmp);
    gaps
}

fn shadow_in_budget(style: &TextStyle, (w, h): (u32, u32)) -> bool {
    // An off-canvas shadow must not enlarge the texture or shrink the title.
    // Keep the original signed offset when it is in range; never snap it back
    // towards its glyph. The raster budget depends on the canvas, not the input.
    let limit = w.max(h).min(4096) as f32;
    style.shadow_blur.is_finite() && style.shadow_blur >= 0.0
        && style.shadow_x.abs().max(style.shadow_y.abs()) + style.shadow_blur <= limit
        && style.shadow_x.is_finite() && style.shadow_y.is_finite()
}

impl Default for TextPainter {
    fn default() -> Self {
        Self::new()
    }
}

/// Width of the shaped line. cosmic-text adds letter spacing after every glyph, so the trailing one is removed.
fn line_width(buffer: &Buffer, ls: f32) -> f32 {
    buffer
        .layout_runs()
        .next()
        .map_or(0.0, |run| (run.line_w - ls).max(0.0))
}

fn parse_color(s: &str) -> Option<[u8; 4]> {
    let hex = s.strip_prefix('#')?;
    let byte = |i: usize| -> Option<u8> { u8::from_str_radix(hex.get(i..i + 2)?, 16).ok() };
    match hex.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let k = CORNER_KAPPA * r;
    let (x1, y1) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Source-over of `color` through the coverage `cov` onto premultiplied RGBA.
fn composite(data: &mut [u8], cov: &[f32], color: [u8; 4]) {
    let [r, g, b, ca] = color.map(u32::from);
    for (px, &c) in data.as_chunks_mut::<4>().0.iter_mut().zip(cov) {
        let a = (c.clamp(0.0, 1.0) * ca as f32).round() as u32;
        if a == 0 {
            continue;
        }
        let src = [r * a / 255, g * a / 255, b * a / 255, a];
        for (d, s) in px.iter_mut().zip(src) {
            *d = (s + (*d as u32 * (255 - a) + 127) / 255) as u8;
        }
    }
}

fn shift(cov: &[f32], w: usize, h: usize, dx: i32, dy: i32) -> Vec<f32> {
    let mut out = vec![0f32; cov.len()];
    for y in 0..h as i32 {
        let sy = y - dy;
        if !(0..h as i32).contains(&sy) {
            continue;
        }
        for x in 0..w as i32 {
            let sx = x - dx;
            if (0..w as i32).contains(&sx) {
                out[y as usize * w + x as usize] = cov[sy as usize * w + sx as usize];
            }
        }
    }
    out
}

/// Three box-blur passes, each separable, with zero outside the buffer.
fn box_blur(cov: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 {
        return;
    }
    let mut col = vec![0f32; h];
    for _ in 0..3 {
        for row in cov.chunks_exact_mut(w) {
            blur_line(row, r);
        }
        for x in 0..w {
            for (v, c) in col.iter_mut().zip(cov.iter().skip(x).step_by(w)) {
                *v = *c;
            }
            blur_line(&mut col, r);
            for (c, v) in cov.iter_mut().skip(x).step_by(w).zip(&col) {
                *c = *v;
            }
        }
    }
}

fn blur_line(v: &mut [f32], r: usize) {
    let n = v.len();
    let norm = 1.0 / (2 * r + 1) as f32;
    let src = v.to_vec();
    let mut sum: f32 = src[..(r + 1).min(n)].iter().sum();
    for (x, out) in v.iter_mut().enumerate() {
        *out = sum * norm;
        if x + r + 1 < n {
            sum += src[x + r + 1];
        }
        if x >= r {
            sum -= src[x - r];
        }
    }
}

/// Square max filter. ponytail: square window squares the stroke's corners; disk filter if round joins matter.
fn max_filter(cov: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut horiz = vec![0f32; cov.len()];
    for (src, dst) in cov.chunks_exact(w).zip(horiz.chunks_exact_mut(w)) {
        for (x, d) in dst.iter_mut().enumerate() {
            *d = src[x.saturating_sub(r)..=(x + r).min(w - 1)]
                .iter()
                .fold(0.0, |m, &v| f32::max(m, v));
        }
    }
    let mut out = vec![0f32; cov.len()];
    for y in 0..h {
        let (lo, hi) = (y.saturating_sub(r), (y + r).min(h - 1));
        for (x, d) in out[y * w..(y + 1) * w].iter_mut().enumerate() {
            *d = (lo..=hi).map(|yy| horiz[yy * w + x]).fold(0.0, f32::max);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_installed_helvetica_neue_is_used_not_aliased_to_inter() {
        let painter = super::TextPainter::new();
        let installed = painter.font_system.db().faces()
            .any(|face| face.families.iter().any(|(name, _)| name == "Helvetica Neue"));
        let expected = if installed { "Helvetica Neue" } else { "Inter" };
        assert_eq!(painter.resolve_family("\"Helvetica Neue\", Arial, sans-serif"), expected);
        assert_eq!(painter.resolve_family("system-ui"), "Inter");
    }

    use super::*;

    #[test]
    fn case_insensitive_helvetica_neue_resolves_to_canonical_face() {
        let mut painter = TextPainter::new();
        let installed = painter
            .font_system
            .db()
            .faces()
            .any(|face| face.families.iter().any(|(name, _)| name == "Helvetica Neue"));
        let expected = if installed { "Helvetica Neue" } else { "Inter" };
        assert_eq!(painter.resolve_family("helvetica neue"), expected);
        assert_eq!(painter.resolve_family("'HELVETICA NEUE', sans-serif"), expected);

        if installed {
            let face = Face {
                family: painter.resolve_family("helvetica neue"),
                weight: Weight(400),
                style: Style::Normal,
                stretch: Stretch::Normal,
                slanted: false,
                ls_em: 0.0,
            };
            let buffer = painter.shape_line("Hello", &face, Size { f: 48.0, lh: 56.0, ls: 0.0 });
            let run = buffer.layout_runs().next().unwrap();
            assert!(!run.glyphs.is_empty());
            for glyph in run.glyphs {
                let info = painter.font_system.db().face(glyph.font_id).unwrap();
                assert!(
                    info.families.iter().any(|(name, _)| name == "Helvetica Neue"),
                    "expected Helvetica Neue face, got {:?}",
                    info.families,
                );
            }
        }
    }

    /// Anton has one weight and no italic, and a title is bold unless it says otherwise.
    #[test]
    fn a_family_without_the_wanted_weight_or_italic_is_still_used() {
        let mut painter = TextPainter::new();
        for (weight, italic) in [(400, false), (700, false), (700, true)] {
            let (nearest, style, stretch, slanted) = painter.nearest_face("Anton", weight, italic);
            let face = Face { family: "Anton".into(), weight: nearest, style, stretch, slanted, ls_em: 0.0 };
            let buffer = painter.shape_line("Hello", &face, Size { f: 48.0, lh: 56.0, ls: 0.0 });
            for glyph in buffer.layout_runs().next().unwrap().glyphs {
                let info = painter.font_system.db().face(glyph.font_id).unwrap();
                assert!(info.families.iter().any(|(name, _)| name == "Anton"), "{weight} {italic}: {:?}", info.families);
            }
        }
        let mut draw = |italic| painter.paint("Hello", &TextStyle { font_family: "Anton".into(), font_weight: 700, italic, ..TextStyle::default() }, 1920, 1080, TextPaintOptions::default()).rgba;
        assert!(draw(true) != draw(false), "a missing italic is slanted");
        assert_eq!(painter.nearest_face("Inter", 700, false), (Weight(700), Style::Normal, Stretch::Normal, false));
    }

    #[test]
    fn nearest_face_preserves_variable_weights_italic_only_stretch_and_slanted_letters() {
        // Variable fonts must keep their requested weight along the wght axis instead of collapsing to the default instance.
        let mut painter = TextPainter::new();
        assert_eq!(painter.nearest_face("Manrope", 700, false).0, Weight(700));
        assert_eq!(painter.nearest_face("Manrope", 900, false).0, Weight(800), "clamps to axis max so cosmic-text still matches");
        let mut draw_manrope = |weight| painter.paint(
            "Hello",
            &TextStyle { font_family: "Manrope".into(), font_weight: weight, ..TextStyle::default() },
            1920,
            1080,
            TextPaintOptions::default(),
        ).rgba;
        assert_ne!(draw_manrope(400), draw_manrope(700), "bold Manrope must differ from regular");

        // Bundled-only DB: Playfair Display only has an italic variable face.
        let mut bundled_db = fontdb::Database::new();
        for &bytes in BUNDLED {
            bundled_db.load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
        }
        let bundled = TextPainter {
            font_system: FontSystem::new_with_locale_and_db("en-US".into(), bundled_db),
            swash: SwashCache::new(),
        };
        assert_eq!(bundled.nearest_face("Playfair Display", 700, false), (Weight(700), Style::Italic, Stretch::Normal, false));
        assert_eq!(bundled.nearest_face("Inter", 900, false), (Weight(800), Style::Normal, Stretch::Normal, false));
        assert_eq!(bundled.nearest_face("Inter", 700, true), (Weight(700), Style::Normal, Stretch::Normal, true));

        // Condensed-only system font keeps its stretch.
        if painter.font_system.db().faces().any(|f| f.families.iter().any(|(n, _)| n == "DIN Condensed")) {
            let (_, _, stretch, _) = painter.nearest_face("DIN Condensed", 700, false);
            assert_eq!(stretch, Stretch::Condensed);
        }

        // Per-letter animation must still slant a missing italic face.
        let mut draw_letters = |italic| painter.paint(
            "Hello",
            &TextStyle { font_family: "Anton".into(), font_weight: 700, italic, ..TextStyle::default() },
            1920,
            1080,
            TextPaintOptions { letters: Some(Letters { wave: false, p: 1.0 }), ..TextPaintOptions::default() },
        ).rgba;
        assert_ne!(draw_letters(true), draw_letters(false), "per-letter animation did not slant Anton");
    }

    #[test]
    fn bundled_static_inter_faces_register_the_inter_family() {
        let mut db = fontdb::Database::new();
        for (bytes, weight) in BUNDLED.iter().take(6).zip([300, 400, 500, 600, 700, 800]) {
            let ids = db.load_font_source(fontdb::Source::Binary(Arc::new(*bytes)));
            assert_eq!(ids.len(), 1);
            let face = db.face(ids[0]).unwrap();
            assert!(face.families.iter().any(|(name, _)| name == "Inter"), "weight {weight}: {:?}", face.families);
            assert_eq!(face.weight, Weight(weight));
            let matched = db.query(&fontdb::Query { families: &[Family::Name("Inter")], weight: Weight(weight), ..fontdb::Query::default() });
            assert_eq!(matched, Some(ids[0]));
        }
    }

    #[test]
    fn regression_glyph_cache_is_bounded_across_font_sizes() {
        let mut painter = TextPainter::new();
        for size in 20..90 {
            let style = TextStyle { font_size: size as f32, ..TextStyle::default() };
            painter.paint("ABCDEFGHIJKLMNOPQRSTUVWXYZ", &style, 1920, 1080, TextPaintOptions::default());
        }
        assert!(painter.swash.image_cache.len() <= 1024, "{} cached glyphs", painter.swash.image_cache.len());
    }

    #[test]
    fn regression_animation_blurs_text_but_not_the_background() {
        let mut painter = TextPainter::new();
        let s = TextStyle { font_size: 64.0, background_color: Some("#000000".into()), ..TextStyle::default() };
        let sharp = painter.paint("Hi", &s, 1920, 1080, TextPaintOptions::default());
        let blur = painter.paint("Hi", &s, 1920, 1080, TextPaintOptions { blur: 8.0, ..TextPaintOptions::default() });
        assert!(sharp.rgba != blur.rgba, "blur animation kept sharp glyphs");
        assert_eq!(pixel(&blur, 16, blur.height / 2), &[0, 0, 0, 255]);
    }

    #[test]
    fn regression_text_border_draws_progressively_without_a_background() {
        let mut painter = TextPainter::new();
        let s = TextStyle { font_size: 64.0, border_color: Some("#FF0000".into()), border_width: 4.0, ..TextStyle::default() };
        let none = painter.paint("", &s, 1920, 1080, TextPaintOptions { border_progress: Some(0.0), ..TextPaintOptions::default() });
        let half = painter.paint("", &s, 1920, 1080, TextPaintOptions { border_progress: Some(0.5), ..TextPaintOptions::default() });
        let full = painter.paint("", &s, 1920, 1080, TextPaintOptions::default());
        let red = |r: &TextRaster| r.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 200 && p[1] == 0 && p[3] > 200).count();
        assert_eq!(red(&none), 0);
        assert!(red(&half) > 100, "no animated border");
        assert!(red(&full) > red(&half));
    }

    #[test]
    fn regression_paragraph_text_wraps_words_and_long_tokens() {
        let mut painter = TextPainter::new();
        let s = TextStyle { font_size: 64.0, paragraph_width: Some(150.0), ..TextStyle::default() };
        let r = painter.paint("AB CD EFGHIJKLMN", &s, 1920, 1080, TextPaintOptions::default());
        assert!(r.width < 200, "paragraph width {}", r.width);
        assert!(r.height > 250, "paragraph height {}", r.height);
    }

    #[test]
    fn regression_typewriter_counts_newline_characters() {
        let mut painter = TextPainter::new();
        let style = TextStyle::default();
        let frame = painter.paint("A\nB", &style, 1920, 1080, TextPaintOptions { chars: Some(0.34), ..TextPaintOptions::default() });
        assert!(frame.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0), "floor(3 * .34) should reveal the initial A");
    }

    fn pixel(r: &TextRaster, x: u32, y: u32) -> &[u8] {
        let i = ((y * r.width + x) * 4) as usize;
        &r.rgba[i..i + 4]
    }

    #[test]
    fn size_follows_font_and_padding() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 64.0,
            ..TextStyle::default()
        };
        let r = painter.paint("Hello", &style, 1920, 1080, TextPaintOptions::default());
        assert_eq!(r.height, 107);
        assert!(r.width >= 158, "width {}", r.width);
    }

    #[test]
    fn background_box_and_colour() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 64.0,
            background_color: Some("#000000".into()),
            background_opacity: 0.5,
            color: "#ff0000".into(),
            ..TextStyle::default()
        };
        let r = painter.paint("Hello", &style, 1920, 1080, TextPaintOptions::default());
        let alpha = pixel(&r, 8, r.height / 2)[3];
        assert!(alpha == 127 || alpha == 128, "alpha {alpha}");
        let red = r.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 200 && p[1] < 50).count();
        assert!(red > 0, "red pixels: {red}");
    }

    #[test]
    fn two_lines_are_taller() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 64.0,
            ..TextStyle::default()
        };
        let one = painter.paint("a", &style, 1920, 1080, TextPaintOptions::default()).height as f32;
        let two = painter.paint("a\nb", &style, 1920, 1080, TextPaintOptions::default()).height as f32;
        assert!((two - one - 76.8).abs() <= 2.0, "one {one} two {two}");
    }

    #[test]
    fn typewriter_hides_tail() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 64.0,
            ..TextStyle::default()
        };
        let hidden = painter.paint("Hello", &style, 1920, 1080, TextPaintOptions { chars: Some(0.0), ..TextPaintOptions::default() });
        let full = painter.paint("Hello", &style, 1920, 1080, TextPaintOptions::default());
        assert_eq!((hidden.width, hidden.height), (full.width, full.height));
        assert!(hidden.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    }

    #[test]
    fn autofit_caps_width() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 100.0,
            ..TextStyle::default()
        };
        let r = painter.paint(&"W".repeat(200), &style, 1920, 1080, TextPaintOptions::default());
        assert!(r.width as f32 <= 0.9 * 1920.0 + 2.0, "width {}", r.width);
    }

    #[test]
    fn stroke_draws_outline() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 64.0,
            color: "#ffffff".into(),
            stroke_width: 6.0,
            stroke_color: Some("#000000".into()),
            ..TextStyle::default()
        };
        let r = painter.paint("H", &style, 1920, 1080, TextPaintOptions::default());
        let w = r.width as usize;
        let n = w * r.height as usize;
        let at = |i: usize| &r.rgba[i * 4..i * 4 + 4];
        let black = |p: &[u8]| p[3] == 255 && p[0] < 30 && p[1] < 30 && p[2] < 30;
        let white = |p: &[u8]| p[3] == 255 && p[0] > 225 && p[1] > 225 && p[2] > 225;
        let found = (0..n - 1).any(|i| (i + 1) % w != 0 && black(at(i)) && white(at(i + 1)));
        assert!(found, "no black pixel next to a white one");
    }

    #[test]
    fn per_letter_hides_underline_at_zero_and_animates_rtl_and_combining_marks_logically() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 96.0,
            decoration: TextDecoration::Underline,
            ..TextStyle::default()
        };
        let hidden = painter.paint(
            "HELLO",
            &style,
            1920,
            1080,
            TextPaintOptions { letters: Some(Letters { wave: false, p: 0.0 }), ..TextPaintOptions::default() },
        );
        assert!(
            hidden.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0),
            "underline must not appear while all letters are invisible at p=0"
        );

        // RTL text must reveal its first letters (on the right) before its last letters (on the left).
        let rtl_style = TextStyle { font_size: 96.0, ..TextStyle::default() };
        let rtl = painter.paint(
            "שלום עולם",
            &rtl_style,
            1920,
            1080,
            TextPaintOptions { letters: Some(Letters { wave: false, p: 0.25 }), ..TextPaintOptions::default() },
        );
        let w = rtl.width as usize;
        let half = w / 2;
        let rgba = &rtl.rgba;
        let sum_alpha = |from: usize, to: usize| -> u64 {
            (0..rtl.height as usize)
                .flat_map(|y| (from..to).map(move |x| u64::from(rgba[(y * w + x) * 4 + 3])))
                .sum()
        };
        assert!(
            sum_alpha(half, w) > sum_alpha(0, half) + 100,
            "RTL first letters (right half) should appear before last letters (left half): right={} left={}",
            sum_alpha(half, w),
            sum_alpha(0, half),
        );
    }

    #[test]
    fn per_letter_settled_matches_plain_at_fractional_line_height() {
        let mut painter = TextPainter::new();
        let style = TextStyle {
            font_size: 47.0,
            line_height: 1.23,
            ..TextStyle::default()
        };
        let plain = painter.paint("AB\nCD", &style, 640, 360, TextPaintOptions::default());
        let settled = painter.paint(
            "AB\nCD",
            &style,
            640,
            360,
            TextPaintOptions { letters: Some(Letters { wave: false, p: 1.0 }), ..TextPaintOptions::default() },
        );
        // Same center-aligned bounding box of non-zero alpha pixels (no 1px vertical truncation jump).
        let top_offset = |r: &TextRaster| -> f32 {
            let first_y = (0..r.height as usize)
                .find(|&y| (0..r.width as usize).any(|x| r.rgba[(y * r.width as usize + x) * 4 + 3] > 16))
                .unwrap();
            first_y as f32 - r.height as f32 / 2.0
        };
        assert!(
            (top_offset(&plain) - top_offset(&settled)).abs() < 0.6,
            "plain={} settled={}",
            top_offset(&plain),
            top_offset(&settled)
        );
    }
}

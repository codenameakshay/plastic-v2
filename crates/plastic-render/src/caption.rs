use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight, Wrap, fontdb,
};
use plastic_core::model::{CaptionPosition, CaptionStyle, Word};
use plastic_core::plan::active_word;
use plastic_core::time::Time;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

pub use crate::source_mattes::{SubjectDetection, observe_subject_detection};

#[path = "caption_modes.rs"]
mod modes;
#[path = "caption_editorial.rs"]
mod editorial;

const INTER_LIGHT: &[u8] = include_bytes!("../../../assets/fonts/Inter-Light.ttf");
const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");
const INTER_EXTRABOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-ExtraBold.ttf");
const ANTON: &[u8] = include_bytes!("../../../assets/fonts/captions/Anton-Regular.ttf");
const OSWALD: &[u8] = include_bytes!("../../../assets/fonts/captions/Oswald[wght].ttf");
const CAVEAT: &[u8] = include_bytes!("../../../assets/fonts/captions/Caveat[wght].ttf");
const RUBIK: &[u8] = include_bytes!("../../../assets/fonts/captions/Rubik[wght].ttf");
const RUBIK_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/captions/Rubik-Italic[wght].ttf");
const MANROPE: &[u8] = include_bytes!("../../../assets/fonts/captions/Manrope[wght].ttf");
const PLAYFAIR_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/captions/PlayfairDisplay-Italic[wght].ttf");
const GEORGIA_PATH: &str = "/System/Library/Fonts/Supplemental/Georgia.ttf";
const CAP_HEIGHT: f32 = 0.727;
const CORNER_KAPPA: f32 = 0.552_284_8;
const ENTRANCE_SECS: f32 = 0.12;
const CACHE_LIMIT: usize = 64;

pub struct CaptionInput<'a> {
    pub text: &'a str,
    pub words: &'a [Word],
    pub style: &'a CaptionStyle,
    pub since_start: Time,
    pub project_height: u32,
}

pub struct CaptionFrame {
    pub raster: Arc<CaptionRaster>,
    /// Hash of the raster's cache key: equal versions mean identical pixels.
    pub version: u64,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
}

pub(crate) fn key_version(key: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}

pub struct CaptionRaster {
    pub width: u32,
    pub height: u32,
    /// Smallest visible glyph size before the frame's placement scale.
    pub font_px: Option<f32>,
    pub rgba: Vec<u8>,
}

pub struct CaptionPainter {
    font_system: FontSystem,
    swash: SwashCache,
    georgia: bool,
    cache: HashMap<String, Arc<CaptionRaster>>,
}

impl CaptionPainter {
    pub fn new() -> CaptionPainter {
        let mut db = fontdb::Database::new();
        for bytes in [
            INTER_LIGHT,
            INTER_REGULAR,
            INTER_MEDIUM,
            INTER_SEMIBOLD,
            INTER_BOLD,
            INTER_EXTRABOLD,
            ANTON,
            OSWALD,
            CAVEAT,
            RUBIK,
            RUBIK_ITALIC,
            MANROPE,
            PLAYFAIR_ITALIC,
        ] {
            db.load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
        }
        let georgia = match std::fs::read(GEORGIA_PATH) {
            Ok(bytes) => {
                db.load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
                true
            }
            Err(_) => false,
        };
        CaptionPainter {
            font_system: FontSystem::new_with_locale_and_db("en-US".into(), db),
            swash: SwashCache::new(),
            georgia,
            cache: HashMap::new(),
        }
    }

    /// What to draw now, or None (silence hide, spotlight gap, nothing revealed yet).
    pub fn paint(&mut self, input: &CaptionInput, canvas_w: u32, canvas_h: u32) -> Option<CaptionFrame> {
        if is_editorial_preset(&input.style.preset) {
            self.paint_protected(input, canvas_w, canvas_h)
        } else {
            self.paint_depth(input, canvas_w, canvas_h, false)
        }
    }


    pub(crate) fn paint_depth(&mut self, input: &CaptionInput, canvas_w: u32, canvas_h: u32, foreground: bool) -> Option<CaptionFrame> {
        self.paint_with_preset(input, canvas_w, canvas_h, foreground, preset_for(&input.style.preset))
    }

    fn paint_with_preset(&mut self, input: &CaptionInput, canvas_w: u32, canvas_h: u32, foreground: bool, preset: &Preset) -> Option<CaptionFrame> {
        if !input.style.segments.is_empty() {
            let segment = input.style.segments.iter().find(|s| input.since_start >= s.start && input.since_start < s.end)?;
            if !matches!(preset.mode, Mode::Stacked) {
                let selected = CaptionInput { text: &segment.text, words: &segment.words, ..*input };
                return self.paint_selected(&selected, canvas_w, canvas_h, foreground, preset);
            }
        }
        self.paint_selected(input, canvas_w, canvas_h, foreground, preset)
    }

    fn paint_selected(&mut self, input: &CaptionInput, canvas_w: u32, canvas_h: u32, foreground: bool, preset: &Preset) -> Option<CaptionFrame> {
        if canvas_w == 0 || canvas_h == 0 {
            return None;
        }
        let (active, _) = active_word(input.words, input.since_start);
        let silence_words = input.style.segments.iter().find(|s| input.since_start >= s.start && input.since_start < s.end).map_or(input.words, |s| &s.words);
        let (_, hidden) = active_word(silence_words, input.since_start);
        if hidden {
            return None;
        }
        let active = active.filter(|_| {
            !matches!(preset.mode, Mode::Segment) || input.words.last().is_some_and(|word| input.since_start < word.end)
        });
        let setup = self.setup(input, preset, canvas_w, canvas_h, active)?;

        let bucket = match preset.mode {
            Mode::Reveal(_) | Mode::Stacked | Mode::WordPop => input.since_start.0,
            _ => 0,
        };
        let key = format!(
            "{}\u{1}{}\u{1}{:?}\u{1}{canvas_w}x{canvas_h}\u{1}{}\u{1}{:?}\u{1}{}\u{1}{:?}\u{1}{:?}\u{1}{bucket}\u{1}{foreground}",
            input.style.preset, input.text, active, input.project_height, input.style.overrides, input.style.highlight, input.words, input.style.segments,
        );
        let version = key_version(&key);
        let raster = match self.cache.get(&key) {
            Some(hit) => Arc::clone(hit),
            None => {
                let raster = match preset.mode {
                    Mode::Stacked | Mode::WordPop => modes::render(self, input, preset, canvas_w, canvas_h, foreground)?,
                    Mode::Reveal(rv) if rv.animate_first => self.render_rapid(input, &setup, rv, canvas_w)?,
                    _ => self.render(&setup, canvas_w)?,
                };
                let built = Arc::new(raster);
                self.cache.insert(key, Arc::clone(&built));
                if self.cache.len() > CACHE_LIMIT {
                    self.cache.clear();
                }
                built
            }
        };

        if self.swash.image_cache.len() > 1024 || self.swash.outline_command_cache.len() > 1024 {
            self.swash = SwashCache::new();
        }

        let (cw, ch) = (canvas_w as f32, canvas_h as f32);
        let (bw, bh) = (raster.width as f32, raster.height as f32);
        let fit = 1.0_f32.min(0.92 * cw / bw).min(0.92 * ch / bh);
        let place = placement(input.style, preset, canvas_w, canvas_h, setup.m);
        let off = place.offset_y;
        let y = match place.position {
            CaptionPosition::Bottom => ch / 2.0 - off - bh / 2.0,
            CaptionPosition::Center => 0.0,
            CaptionPosition::Top => -ch / 2.0 - off + bh / 2.0,
        };
        Some(CaptionFrame { raster, version, x: place.x, y: y + place.y + setup.y_anim, scale: place.scale * setup.scale * fit, opacity: input.style.opacity * setup.opacity })
    }

    fn setup(
        &self,
        input: &CaptionInput,
        preset: &Preset,
        canvas_w: u32,
        canvas_h: u32,
        active: Option<usize>,
    ) -> Option<Setup> {
        let m = canvas_h as f32 / input.project_height.max(1) as f32;
        let since = input.since_start.secs() as f32;
        let text = cased(input.text, preset.case);
        let ranges = word_ranges(&text, input.words, preset.case);
        let appearance = appearance(input.style, preset, canvas_w, canvas_h, self.georgia);
        let Appearance { font, size, text_color, highlight, box_, shadow, decoration, .. } = appearance;
        let d0 = size * m;

        let (runs, opacity, scale, y_anim, min_pad) = match preset.mode {
            Mode::Stacked | Mode::WordPop => (vec![Run::new(&text, text_color, 1.0, 0.0)], 1.0, 1.0, 0.0, 0.0),
            Mode::Segment => {
                let segment_start = input.style.segments.iter().find(|s| input.since_start >= s.start && input.since_start < s.end).map_or(0.0, |s| s.start.secs() as f32);
                let p = ease_out_cubic((since - segment_start) / ENTRANCE_SECS);
                let hl = active.and_then(|i| ranges.get(i).cloned().flatten());
                let runs = match hl {
                    Some(r) => highlight_runs(&text, r, text_color, highlight),
                    None => vec![Run::new(&text, text_color, 1.0, 0.0)],
                };
                (runs, p, 1.0, -8.0 * m * (1.0 - p), 0.0)
            }
            Mode::Spotlight => {
                let i = active?;
                let word = input.words.get(i)?;
                if input.since_start < word.start || input.since_start >= word.end {
                    return None;
                }
                let r = ranges.get(i).cloned().flatten()?;
                let p = ease_out_cubic((since - word.start.secs() as f32) / ENTRANCE_SECS);
                (vec![Run::new(&text[r], text_color, 1.0, 0.0)], p, 0.8 + 0.2 * p, 0.0, 0.0)
            }
            Mode::Reveal(rv) => {
                let mut runs = Vec::new();
                let mut pos = 0;
                let mut revealed = false;
                for (i, range) in ranges.iter().enumerate() {
                    let Some(r) = range.clone() else { continue };
                    let Some(word) = input.words.get(i) else {
                        continue;
                    };
                    if pos < r.start {
                        runs.push(Run::new(&text[pos..r.start], text_color, 0.0, 0.0));
                    }
                    let (factor, dx) = if input.since_start < word.start {
                        (0.0, 0.0)
                    } else if i == 0 && !rv.animate_first {
                        (1.0, 0.0)
                    } else {
                        let f = ease_out_cubic((since - word.start.secs() as f32) / rv.duration);
                        (f, rv.offset_x * m * (1.0 - f))
                    };
                    revealed |= factor > 0.0;
                    runs.push(Run::new(&text[r.clone()], text_color, factor, dx));
                    pos = r.end;
                }
                if pos < text.len() {
                    runs.push(Run::new(&text[pos..], text_color, 0.0, 0.0));
                }
                if !revealed {
                    return None;
                }
                (runs, 1.0, 1.0, 0.0, rv.offset_x * m)
            }
        };

        Some(Setup { font, d0, m, runs, box_, stroke: preset.stroke, stroke_size: preset.size, shadow, min_pad, opacity, scale, y_anim, decoration: decoration.map(str::to_owned) })
    }

    fn shape_runs(&mut self, runs: &[Run], font: &Font, d: f32) -> (Vec<Shaped>, f32) {
        let attrs = font.attrs();
        let mut total = 0.0;
        let mut shaped: Vec<Shaped> = runs
            .iter()
            .map(|run| {
                let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(d, d * font.lh));
                buffer.set_wrap(Wrap::None);
                buffer.set_size(None, None);
                buffer.set_text(&run.text, &attrs, Shaping::Advanced, None);
                buffer.shape_until_scroll(&mut self.font_system, false);
                let width = line_width(&buffer);
                let line_y = buffer.layout_runs().next().map_or(0.0, |line| line.line_y);
                total += width;
                Shaped { buffer, width, line_y }
            })
            .collect();
        if let Some(last) = shaped.last_mut() {
            let trailing = font.ls * d;
            last.width = (last.width - trailing).max(0.0);
            total = (total - trailing).max(0.0);
        }
        (shaped, total)
    }

    fn render(&mut self, s: &Setup, canvas_w: u32) -> Option<CaptionRaster> {
        let budget = 0.9 * canvas_w as f32;
        let mut d = s.d0;
        let (mut shaped, mut n) = self.shape_runs(&s.runs, &s.font, d);
        if n + 1.2 * d > budget {
            d *= budget / (n + 1.2 * d);
            (shaped, n) = self.shape_runs(&s.runs, &s.font, d);
        }
        let w = (n + 2.0 * (0.6 * d).max(s.min_pad)).ceil() as u32;
        let h = (d * s.font.lh + 0.7 * d).ceil() as u32;
        let stroke_px = s.stroke.map_or(0.0, |(_, width)| width * d / s.stroke_size);
        let (rw, rh) = (w, h);
        if rw == 0 || rh == 0 {
            return None;
        }

        let outline = s.stroke.is_some() && s.runs.iter().any(|run| run.color.1 < 1.0);
        let mut glyphs = Glyphs::new(rw as usize, rh as usize, outline);
        let mut cursor = ((w as f32 - n) / 2.0).round();
        let baseline = h as f32 / 2.0 + CAP_HEIGHT * d / 2.0;
        for (run, sh) in s.runs.iter().zip(shaped.iter_mut()) {
            let origin = ((cursor + run.dx).round() as i32, (baseline - sh.line_y).round() as i32);
            if run.factor > 0.0 {
                self.draw_run(&mut glyphs, &mut sh.buffer, run.color, origin, run.factor);
                decorate(&mut glyphs, run.color, (cursor + run.dx, h as f32 / 2.0), (sh.width, d), s.decoration.as_deref(), run.factor);
            }
            cursor += sh.width;
        }

        let mut pixmap = Pixmap::new(rw, rh)?;
        if let Some((rgb, alpha)) = s.box_ {
            let path = box_path(w as f32, h as f32, 6.0 * s.m)?;
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
        let stroke = s.stroke.map(|(rgb, _)| (rgb, glyphs.stroke((stroke_px / 2.0).round() as usize)));
        if let Some(sh) = s.shadow {
            // ponytail: shadow y points down; the reference editor's inverted canvas shadow is not reproduced.
            let moved = shift(&glyphs.cov, glyphs.w, glyphs.h, (sh.x * s.m).round() as i32, (sh.y * s.m).round() as i32);
            let blurred = box_blur(moved, glyphs.w, glyphs.h, ((sh.blur * s.m) / 2.0).round() as usize);
            composite(pixmap.data_mut(), &tint(&blurred, sh.rgb, sh.alpha));
        }
        if let Some((rgb, grown)) = stroke {
            composite(pixmap.data_mut(), &tint(&grown, rgb, 1.0));
        }
        composite(pixmap.data_mut(), &glyphs.fill);

        Some(CaptionRaster {
            width: rw,
            height: rh,
            font_px: Some(d),
            rgba: pixmap.take(),
        })
    }

    fn render_rapid(&mut self, input: &CaptionInput, s: &Setup, rv: Reveal, canvas_w: u32) -> Option<CaptionRaster> {
        let d = s.d0;
        let max_width = (canvas_w as f32 * 0.56).max(1.0);
        let padding = (0.6 * d).max((rv.offset_x + 160.0 * 0.253) * s.m).min((canvas_w as f32 - max_width) / 2.0);
        let content_limit = (4.5 * d).min(max_width).max(max_width - 2.0 * padding);
        let color = s.runs.first()?.color;
        let texts: Vec<String> = input.words.iter().map(|word| cased(&word.text, Case::Lower)).collect();
        let widths: Vec<f32> = texts.iter().map(|text| self.shape_runs(&[Run::new(text, color, 1.0, 0.0)], &s.font, d).1).collect();
        let space = self.shape_runs(&[Run::new(" ", color, 1.0, 0.0)], &s.font, d).1;
        let mut lines: Vec<Vec<(usize, f32, f32)>> = Vec::new();
        let mut line = Vec::new();
        let mut line_w = 0.0;
        for i in (0..texts.len()).rev() {
            let scale = if widths[i] > 0.0 { (max_width / widths[i]).min(1.0) } else { 1.0 };
            let width = widths[i] * scale;
            if !line.is_empty() && width + space + line_w > content_limit {
                lines.push(std::mem::take(&mut line));
                line_w = 0.0;
            }
            line_w += width + if line.is_empty() { 0.0 } else { space };
            line.push((i, width, scale));
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines.reverse();
        for line in &mut lines {
            line.reverse();
        }
        let line_width = |line: &Vec<(usize, f32, f32)>| line.iter().map(|(_, width, _)| width).sum::<f32>() + space * line.len().saturating_sub(1) as f32;
        let content_w = lines.iter().map(line_width).fold(1.0, f32::max);
        let lh = d * s.font.lh;
        let w = (content_w + 2.0 * padding).ceil() as u32;
        let h = (lh * lines.len().max(1) as f32 + 0.7 * d).ceil() as u32;
        let mut pixmap = Pixmap::new(w, h)?;
        if let Some((rgb, alpha)) = s.box_ {
            let path = box_path(w as f32, h as f32, 6.0 * s.m)?;
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
        let since = input.since_start.secs() as f32;
        let mut font_px = f32::INFINITY;
        for (line_index, line) in lines.iter().enumerate() {
            let mut x = padding + (content_w - line_width(line)) / 2.0;
            let center_y = 0.35 * d + lh / 2.0 + line_index as f32 * lh;
            for &(i, width, scale) in line {
                let mut prefix = String::new();
                for (character_index, ch) in texts[i].chars().enumerate() {
                    let text = ch.to_string();
                    prefix.push(ch);
                    let character_w = self.shape_runs(&[Run::new(&text, color, 1.0, 0.0)], &s.font, d * scale).1;
                    let prefix_w = self.shape_runs(&[Run::new(&prefix, color, 1.0, 0.0)], &s.font, d * scale).1;
                    let start = input.words[i].start.secs() as f32 + character_index as f32 * rv.duration * 0.1;
                    let progress = ((since - start) / (rv.duration * 0.4)).clamp(0.0, 1.0);
                    if progress <= 0.0 {
                        continue;
                    }
                    font_px = font_px.min(d * scale);
                    let smooth = 1.0 - (1.0 - progress).powi(2);
                    let blur = 160.0 * (1.0 - progress) * 0.1125 * s.m;
                    let dx = rv.offset_x * s.m * (1.0 - smooth);
                    let (mut shaped, _) = self.shape_runs(&[Run::new(&text, color, 1.0, 0.0)], &s.font, d * scale);
                    let sh = shaped.first_mut()?;
                    let mut glyphs = Glyphs::new(w as usize, h as usize, s.stroke.is_some() && color.1 < 1.0);
                    let baseline = center_y + CAP_HEIGHT * d * scale / 2.0;
                    self.draw_run(&mut glyphs, &mut sh.buffer, color, ((x + prefix_w - character_w + dx).round() as i32, (baseline - sh.line_y).round() as i32), progress);
                    if blur > 0.0 {
                        blur_anisotropic(&mut glyphs.cov, w as usize, h as usize, (2.25 * blur).round() as usize, (1.1 * blur).round() as usize);
                        composite(pixmap.data_mut(), &tint(&glyphs.cov, color.0, 1.0));
                    } else {
                        decorate(&mut glyphs, color, (x + prefix_w - character_w, center_y), (character_w, d * scale), s.decoration.as_deref(), progress);
                        if let Some(shadow) = s.shadow {
                            let moved = shift(&glyphs.cov, w as usize, h as usize, (shadow.x * s.m).round() as i32, (shadow.y * s.m).round() as i32);
                            let blurred = box_blur(moved, w as usize, h as usize, (shadow.blur * s.m / 2.0).round() as usize);
                            composite(pixmap.data_mut(), &tint(&blurred, shadow.rgb, shadow.alpha));
                        }
                        if let Some((color, stroke)) = s.stroke {
                            let grown = glyphs.stroke((stroke * d * scale / s.stroke_size / 2.0).round() as usize);
                            composite(pixmap.data_mut(), &tint(&grown, color, 1.0));
                        }
                        composite(pixmap.data_mut(), &glyphs.fill);
                    }
                }
                x += width + space;
            }
        }
        Some(CaptionRaster { width: w, height: h, font_px: font_px.is_finite().then_some(font_px), rgba: pixmap.take() })
    }

    fn draw_run(&mut self, g: &mut Glyphs, buffer: &mut Buffer, (rgb, alpha): Rgba, origin: (i32, i32), factor: f32) {
        let (gw, gh) = (g.w as i32, g.h as i32);
        let (ox, oy) = origin;
        let fill_factor = factor * alpha;
        buffer.draw(
            &mut self.font_system,
            &mut self.swash,
            Color::rgb(rgb[0], rgb[1], rgb[2]),
            |x, y, bw, bh, color| {
                let coverage = color.a() as f32 / 255.0;
                let a = (coverage * fill_factor).min(1.0);
                if a <= 0.0 && g.outline.is_none() {
                    return;
                }
                let inv = 1.0 - a;
                let c = [
                    color.r() as f32 / 255.0 * a,
                    color.g() as f32 / 255.0 * a,
                    color.b() as f32 / 255.0 * a,
                ];
                for dy in 0..bh as i32 {
                    for dx in 0..bw as i32 {
                        let px = ox + x + dx;
                        let py = oy + y + dy;
                        if px < 0 || py < 0 || px >= gw || py >= gh {
                            continue;
                        }
                        let i = py as usize * g.w + px as usize;
                        if let Some(shape) = &mut g.outline {
                            let a = (coverage * factor).min(1.0);
                            shape[i] = a + shape[i] * (1.0 - a);
                        }
                        let f = &mut g.fill[i];
                        for (fk, ck) in f.iter_mut().zip(c) {
                            *fk = ck + *fk * inv;
                        }
                        f[3] = a + f[3] * inv;
                        g.cov[i] = a + g.cov[i] * inv;
                    }
                }
            },
        );
    }
}

impl Default for CaptionPainter {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy)]
enum Case {
    Keep,
    Upper,
    Lower,
}

#[derive(Clone, Copy)]
enum Mode {
    Segment,
    Spotlight,
    Reveal(Reveal),
    Stacked,
    WordPop,
}

#[derive(Clone, Copy)]
struct Reveal {
    duration: f32,
    offset_x: f32,
    animate_first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shadow {
    rgb: [u8; 3],
    alpha: f32,
    x: f32,
    y: f32,
    blur: f32,
}

/// Caption preset table values, in design px for a 1080-high canvas.
#[derive(Clone, Copy)]
struct Preset {
    id: &'static str,
    fonts: &'static [&'static str],
    weight: u16,
    italic: bool,
    size: f32,
    fs: Option<[f32; 3]>,
    text: [u8; 3],
    highlight: [u8; 3],
    box_bg: Option<([u8; 3], f32)>,
    stroke: Option<([u8; 3], f32)>,
    shadow: Option<Shadow>,
    case: Case,
    place: Option<[(f32, f32); 3]>,
    offset_y: f32,
    default_y: f32,
    lh: f32,
    ls: f32,
    mode: Mode,
}

const fn hex(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

const fn sh(rgb: u32, alpha: f32, x: f32, y: f32, blur: f32) -> Shadow {
    Shadow { rgb: hex(rgb), alpha, x, y, blur }
}

const fn base(id: &'static str, fonts: &'static [&'static str], weight: u16, size: f32, text: u32, lh: f32) -> Preset {
    Preset {
        id,
        fonts,
        weight,
        italic: false,
        size,
        fs: None,
        text: hex(text),
        highlight: hex(text),
        box_bg: None,
        stroke: None,
        shadow: None,
        case: Case::Keep,
        place: None,
        offset_y: 0.0,
        default_y: 0.0,
        lh,
        ls: 0.0,
        mode: Mode::Segment,
    }
}

// Butter is first so it is the fallback for unknown ids.
const PRESETS: &[Preset] = &[
    Preset {
        default_y: -128.0,
        shadow: Some(sh(0x000000, 0.7, 2.0, 2.0, 4.0)),
        ..base("butter-serif", &["Georgia", "Garamond", "serif"], 400, 52.0, 0xFFEA80, 1.3)
    },
    Preset {
        case: Case::Upper,
        fs: Some([1.08, 1.24, 1.14]),
        place: Some([(0.5, 0.34), (0.5, 0.29), (0.5, 0.32)]),
        shadow: Some(sh(0x000000, 0.34, 0.0, 3.0, 5.0)),
        ls: -0.035,
        mode: Mode::Stacked,
        ..base("landmark", &["Anton", "Impact"], 400, 118.0, 0xF5F04E, 0.94)
    },
    Preset {
        case: Case::Upper,
        fs: Some([1.04, 1.18, 1.1]),
        place: Some([(0.28, 0.37), (0.3, 0.31), (0.3, 0.34)]),
        shadow: Some(sh(0x000000, 0.38, 0.0, 2.0, 5.0)),
        ls: -0.045,
        mode: Mode::Stacked,
        ..base("margin-type", &["Oswald"], 700, 108.0, 0xD7FF67, 0.86)
    },
    Preset {
        highlight: hex(0xFF7058),
        fs: Some([1.06, 1.18, 1.1]),
        place: Some([(0.5, 0.37), (0.5, 0.32), (0.5, 0.35)]),
        shadow: Some(sh(0x000000, 0.56, 4.0, 6.0, 6.0)),
        ls: -0.045,
        mode: Mode::Stacked,
        ..base("poster-stack", &["Manrope"], 800, 104.0, 0xFFF8EC, 0.9)
    },
    Preset {
        case: Case::Lower,
        fs: Some([1.04, 1.16, 1.08]),
        place: Some([(0.54, 0.38), (0.55, 0.33), (0.54, 0.36)]),
        shadow: Some(sh(0x000000, 0.34, 0.0, 2.0, 6.0)),
        ls: -0.025,
        mode: Mode::Stacked,
        ..base("soft-script", &["Caveat"], 700, 112.0, 0xA8FFB8, 0.88)
    },
    Preset {
        italic: true,
        highlight: hex(0x74ECFF),
        case: Case::Upper,
        fs: Some([1.04, 1.2, 1.1]),
        place: Some([(0.5, 0.37), (0.5, 0.31), (0.5, 0.34)]),
        stroke: Some((hex(0x746BFF), 3.0)),
        shadow: Some(sh(0x74ECFF, 0.74, 4.0, -2.0, 1.0)),
        ls: -0.065,
        mode: Mode::Stacked,
        ..base("chrome-italic", &["Rubik"], 900, 116.0, 0xEEF4FF, 0.82)
    },
    Preset {
        case: Case::Upper,
        fs: Some([1.04, 1.18, 1.1]),
        place: Some([(0.5, 0.36), (0.5, 0.3), (0.5, 0.33)]),
        ls: -0.045,
        mode: Mode::Stacked,
        ..base("scrapbook-cutout", &["Rubik"], 900, 106.0, 0x121212, 0.9)
    },
    Preset {
        case: Case::Lower,
        fs: Some([1.02, 1.18, 1.08]),
        place: Some([(0.5, 0.38), (0.5, 0.32), (0.5, 0.35)]),
        shadow: Some(sh(0x000000, 0.42, 0.0, 2.0, 5.0)),
        ls: -0.025,
        mode: Mode::Stacked,
        ..base("marker-circle", &["Caveat"], 700, 118.0, 0xFFF4AD, 0.88)
    },
    Preset {
        case: Case::Upper,
        fs: Some([1.04, 1.2, 1.1]),
        place: Some([(0.47, 0.36), (0.47, 0.3), (0.47, 0.33)]),
        ls: -0.055,
        mode: Mode::Stacked,
        ..base("neo-brutal", &["Anton"], 400, 108.0, 0x111111, 0.88)
    },
    Preset {
        italic: true,
        case: Case::Upper,
        fs: Some([2.0, 1.6, 1.25]),
        place: Some([(0.5, 0.4), (0.5, 0.34), (0.5, 0.37)]),
        shadow: Some(sh(0x231B00, 0.18, 0.0, 2.0, 0.0)),
        ls: -0.025,
        mode: Mode::Stacked,
        ..base("hero-world-wall", &["Anton"], 400, 104.0, 0xFFD600, 1.0)
    },
    Preset {
        shadow: Some(sh(0x000000, 0.75, 1.0, 1.0, 18.0)),
        mode: Mode::Reveal(Reveal { duration: 0.2, offset_x: 8.0, animate_first: false }),
        ..base("Cascade", &["Manrope"], 500, 50.0, 0xFFFFFF, 1.3)
    },
    Preset {
        case: Case::Lower,
        shadow: Some(sh(0x000000, 0.82, 0.0, 3.0, 5.0)),
        mode: Mode::Reveal(Reveal { duration: 0.3, offset_x: 64.0, animate_first: true }),
        ..base("rapid-reveal", &["Manrope"], 800, 96.0, 0xFFE000, 1.0)
    },
    Preset { case: Case::Lower, shadow: Some(sh(0x000000, 0.65, 1.0, 2.0, 14.0)), mode: Mode::Stacked, ..base("stacked-emphasis", &["Manrope"], 700, 56.0, 0xFFFFFF, 1.0) },
    Preset { ls: -0.05, mode: Mode::WordPop, shadow: Some(sh(0x000000, 0.5, 0.0, 3.0, 12.0)), ..base("word-pop", &["Rubik"], 600, 88.0, 0xFFFFFF, 1.0) },
    Preset {
        highlight: hex(0xC8FF2E),
        offset_y: 96.0,
        default_y: -56.0,
        shadow: Some(sh(0x000000, 0.92, 0.0, 3.0, 12.0)),
        ..base("pulse-cut", &["Satoshi", "Manrope"], 850, 62.0, 0xF8FAFC, 1.05)
    },
    Preset {
        highlight: hex(0x536DFE),
        case: Case::Upper,
        stroke: Some((hex(0x000000), 12.0)),
        shadow: Some(sh(0x000000, 0.9, 0.0, 6.0, 2.0)),
        ..base("beast-mode", &["Komika Axis"], 400, 72.0, 0xFFFFFF, 1.0)
    },
    Preset {
        highlight: hex(0xE8E8E8),
        offset_y: 40.0,
        default_y: -140.0,
        shadow: Some(sh(0x000000, 0.5, 1.0, 1.0, 3.0)),
        ..base("minimal-modern", &["Inter"], 300, 46.0, 0xF5F5F5, 1.3)
    },
    Preset {
        mode: Mode::Spotlight,
        ..base("spotlight", &["Inter"], 700, 60.0, 0xFFFFFF, 1.3)
    },
    Preset {
        highlight: hex(0xFACC15),
        offset_y: 24.0,
        box_bg: Some((hex(0x000000), 0.75)),
        ..base("classic", &["Inter"], 500, 40.0, 0xFFFFFF, 1.3)
    },
    Preset {
        offset_y: 24.0,
        ..base("subtitle", &["Inter"], 500, 40.0, 0xFFFFFF, 1.3)
    },
    Preset {
        highlight: hex(0xFF6B6B),
        offset_y: 32.0,
        box_bg: Some((hex(0x000000), 0.9)),
        ..base("bold", &["Inter"], 800, 60.0, 0xFFFFFF, 1.3)
    },
];

/// Default only when creating a caption; loaded and imported IDs are never changed.
pub const NEW_CAPTION_PRESET: &str = "classic-v2";

pub fn is_editorial_preset(id: &str) -> bool {
    editorial::preset_name(id).is_some()
}

/// List the recommended presets first, and preserve every legacy ID.
pub fn preset_ids() -> Vec<&'static str> {
    editorial::IDS.iter().copied()
        .chain(PRESETS.iter().map(|p| p.id))
        .chain(["behind-subject"])
        .collect()
}

fn preset_for(id: &str) -> &'static Preset {
    let id = if id == "behind-subject" { "landmark" } else { id };
    PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[0])
}

fn preset_position(id: &str) -> CaptionPosition {
    match id {
        "butter-serif" | "minimal-modern" | "pulse-cut" | "classic" | "subtitle" | "bold" => CaptionPosition::Bottom,
        _ => CaptionPosition::Center,
    }
}

#[derive(Debug, PartialEq)]
struct Placement {
    x: f32,
    y: f32,
    scale: f32,
    rotation: f32,
    position: CaptionPosition,
    offset_y: f32,
}

fn placement(style: &CaptionStyle, preset: &Preset, w: u32, h: u32, m: f32) -> Placement {
    let (x, y, scale) = if let Some(t) = style.transform {
        (t.x * m, t.y * m, t.scale)
    } else if let Some(places) = preset.place {
        let (nx, ny) = places[orientation(w, h)];
        ((nx - 0.5) * w as f32, (ny - 0.5) * h as f32, 1.0)
    } else {
        (0.0, preset.default_y * m, 1.0)
    };
    let position = style.position.unwrap_or_else(|| preset_position(preset.id));
    let offset_y = if position == CaptionPosition::Center {
        0.0
    } else {
        style.overrides.offset_y.unwrap_or(preset.offset_y) * m
    };
    let rotation = style.transform.map_or(0.0, |t| t.rotation);
    Placement { x, y, scale, rotation, position, offset_y }
}

#[derive(Debug, PartialEq)]
struct Appearance<'a> {
    font: Font,
    size: f32,
    text_color: Rgba,
    highlight: Rgba,
    box_: Option<Rgba>,
    shadow: Option<Shadow>,
    decoration: Option<&'a str>,
    poster_second_line_defaults: Option<[bool; 4]>,
}

fn appearance<'a>(style: &'a CaptionStyle, preset: &Preset, w: u32, h: u32, georgia: bool) -> Appearance<'a> {
    let ov = &style.overrides;
    let text_color = ov.text_color.as_deref().and_then(parse_rgba).unwrap_or((preset.text, 1.0));
    let highlight = parse_rgba(&style.highlight).unwrap_or((preset.highlight, 1.0));
    let font = Font {
        family: family_for(ov.font_family.as_deref().or(preset.fonts.first().copied()).unwrap_or("Inter"), georgia),
        weight: ov.font_weight.unwrap_or(preset.weight),
        italic: ov.italic.unwrap_or(preset.italic),
        lh: ov.line_height.unwrap_or(preset.lh),
        ls: preset.ls,
    };
    let size = ov.font_size.unwrap_or(preset.size * preset.fs.map_or(1.0, |f| f[orientation(w, h)]));
    let (bg_rgb, bg_alpha) = preset.box_bg.unwrap_or(([0, 0, 0], 0.0));
    let bg_alpha = ov.background_opacity.unwrap_or(bg_alpha);
    let box_ = (bg_alpha > 0.0).then(|| (ov.background_color.as_deref().and_then(parse_hex).unwrap_or(bg_rgb), bg_alpha));
    let shadow = if ov.shadow_color.is_some() || ov.shadow_blur.is_some() || ov.shadow_x.is_some() || ov.shadow_y.is_some() {
        let base = preset.shadow.unwrap_or(Shadow { rgb: [0, 0, 0], alpha: 0.5, x: 0.0, y: 0.0, blur: 0.0 });
        let (rgb, alpha) = ov.shadow_color.as_deref().and_then(parse_rgba).unwrap_or((base.rgb, base.alpha));
        Some(Shadow { rgb, alpha, x: ov.shadow_x.unwrap_or(base.x), y: ov.shadow_y.unwrap_or(base.y), blur: ov.shadow_blur.unwrap_or(base.blur) })
    } else {
        preset.shadow
    };
    let poster_second_line_defaults = (preset.id == "poster-stack")
        .then_some([ov.text_color.is_none(), ov.font_family.is_none(), ov.font_weight.is_none(), ov.italic.is_none()]);
    Appearance { font, size, text_color, highlight, box_, shadow, decoration: ov.text_decoration.as_deref(), poster_second_line_defaults }
}

/// Paint settings for comparison before content, timing and destination compositing.
#[derive(Debug, PartialEq)]
pub struct EffectiveStyle<'a> {
    preset: &'static str,
    appearance: Appearance<'a>,
    placement: Placement,
    opacity: f32,
}

pub fn effective_style(style: &CaptionStyle, canvas_w: u32, canvas_h: u32) -> EffectiveStyle<'_> {
    effective_style_at_raster(style, canvas_w, canvas_h, canvas_h)
}

/// Compare placement at the same raster size and project scale as the painter.
pub fn effective_style_at_raster(style: &CaptionStyle, raster_w: u32, raster_h: u32, project_h: u32) -> EffectiveStyle<'_> {
    static GEORGIA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let preset = preset_for(&style.preset);
    let georgia = *GEORGIA.get_or_init(|| std::fs::File::open(GEORGIA_PATH).is_ok());
    if let Some(id) = editorial::preset_id(&style.preset) {
        let name = id.strip_suffix("-v2").expect("editorial preset suffix");
        let mut appearance = editorial::appearance_for(style, name, georgia);
        appearance.size = editorial::raster_size(style, appearance.size, raster_w, raster_h, project_h);
        return EffectiveStyle {
            preset: id,
            appearance,
            placement: editorial::place_for(style, raster_w, raster_h, raster_h as f32 / project_h.max(1) as f32),
            opacity: style.opacity,
        };
    }
    let mut appearance = appearance(style, preset, raster_w, raster_h, georgia);
    if !matches!(preset.mode, Mode::Segment) {
        appearance.highlight = (preset.highlight, 1.0);
    }
    if matches!(preset.mode, Mode::WordPop)
        || !matches!(appearance.decoration, Some("underline" | "line-through"))
    {
        appearance.decoration = None;
    }
    EffectiveStyle {
        preset: preset.id,
        appearance,
        placement: placement(style, preset, raster_w, raster_h, raster_h as f32 / project_h.max(1) as f32),
        opacity: style.opacity,
    }
}

fn family_for(name: &str, georgia: bool) -> &'static str {
    let first = name.split(',').next().unwrap_or("").trim().trim_matches(['\'', '"']).trim();
    match first {
        "Inter" => "Inter",
        "Anton" | "Impact" | "Komika Axis" => "Anton",
        "Oswald" => "Oswald",
        "Caveat" => "Caveat",
        "Rubik" => "Rubik",
        "Manrope" | "Satoshi" => "Manrope",
        "Playfair Display" => "Playfair Display",
        "Georgia" | "Garamond" | "serif" => {
            if georgia {
                "Georgia"
            } else {
                "Playfair Display"
            }
        }
        _ => "Inter",
    }
}

fn orientation(w: u32, h: u32) -> usize {
    let ratio = w as f32 / h as f32;
    if ratio > 1.1 {
        0
    } else if ratio < 0.9 {
        1
    } else {
        2
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let digits = s.strip_prefix('#')?;
    let full: String = match digits.len() {
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 => digits.to_string(),
        _ => return None,
    };
    let v = u32::from_str_radix(&full, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

type Rgba = ([u8; 3], f32);

fn parse_rgba(color: &str) -> Option<Rgba> {
    let color = color.trim();
    if let Some(rgb) = parse_hex(color) {
        return Some((rgb, 1.0));
    }
    if color.eq_ignore_ascii_case("transparent") {
        return Some(([0; 3], 0.0));
    }
    if let Some(hex) = color.strip_prefix('#') {
        let v = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            4 => Some(([(v >> 12) as u8 * 17, ((v >> 8) & 15) as u8 * 17, ((v >> 4) & 15) as u8 * 17], (v & 15) as f32 / 15.0)),
            8 => Some(([(v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8], (v & 255) as f32 / 255.0)),
            _ => None,
        };
    }
    let fields = color.strip_prefix("rgba(")?.strip_suffix(')')?.split(',').map(str::trim).map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().ok()?;
    if fields.len() != 4 || fields.iter().any(|f| !f.is_finite()) {
        return None;
    }
    Some(([fields[0].clamp(0.0, 255.0).round() as u8, fields[1].clamp(0.0, 255.0).round() as u8, fields[2].clamp(0.0, 255.0).round() as u8], fields[3].clamp(0.0, 1.0)))
}

fn cased(text: &str, case: Case) -> String {
    let flat = text.replace(['\r', '\n'], " ");
    match case {
        Case::Keep => flat,
        Case::Upper => flat.to_uppercase(),
        Case::Lower => flat.to_lowercase(),
    }
}

/// Byte range of each word in the cased text, found in order as export.rs does. None when a word is not found.
fn word_ranges(text: &str, words: &[Word], case: Case) -> Vec<Option<Range<usize>>> {
    let mut from = 0;
    words
        .iter()
        .map(|w| {
            let needle = cased(w.text.trim(), case);
            if needle.is_empty() {
                return None;
            }
            let at = from + text[from..].find(needle.as_str())?;
            from = at + needle.len();
            Some(at..from)
        })
        .collect()
}

fn highlight_runs(text: &str, r: Range<usize>, text_color: Rgba, highlight: Rgba) -> Vec<Run> {
    let mut runs = Vec::new();
    if r.start > 0 {
        runs.push(Run::new(&text[..r.start], text_color, 1.0, 0.0));
    }
    runs.push(Run::new(&text[r.clone()], highlight, 1.0, 0.0));
    if r.end < text.len() {
        runs.push(Run::new(&text[r.end..], text_color, 1.0, 0.0));
    }
    runs
}

#[derive(Debug, PartialEq)]
struct Font {
    family: &'static str,
    weight: u16,
    italic: bool,
    lh: f32,
    ls: f32,
}

impl Font {
    fn attrs(&self) -> Attrs<'static> {
        let style = if self.italic { Style::Italic } else { Style::Normal };
        Attrs::new()
            .family(Family::Name(self.family))
            .weight(Weight(self.weight))
            .style(style)
            .letter_spacing(self.ls)
    }
}

struct Run {
    text: String,
    color: Rgba,
    factor: f32,
    dx: f32,
}

impl Run {
    fn new(text: &str, color: Rgba, factor: f32, dx: f32) -> Run {
        Run { text: text.to_string(), color, factor, dx }
    }
}

struct Setup {
    font: Font,
    d0: f32,
    m: f32,
    runs: Vec<Run>,
    box_: Option<([u8; 3], f32)>,
    stroke: Option<([u8; 3], f32)>,
    stroke_size: f32,
    shadow: Option<Shadow>,
    min_pad: f32,
    opacity: f32,
    scale: f32,
    y_anim: f32,
    decoration: Option<String>,
}

fn decorate(g: &mut Glyphs, (rgb, alpha): Rgba, origin: (f32, f32), size: (f32, f32), decoration: Option<&str>, factor: f32) {
    let factor = factor * alpha;
    let (width, d) = size;
    let offset = match decoration {
        Some("underline") => 0.15 * d,
        Some("line-through") => -0.1 * d,
        _ => return,
    };
    let thickness = (d / 20.0).max(1.0);
    let (x0, x1) = (origin.0, origin.0 + width);
    let (y0, y1) = (origin.1 + offset - thickness / 2.0, origin.1 + offset + thickness / 2.0);
    for y in (y0.floor().max(0.0) as usize)..(y1.ceil().min(g.h as f32).max(0.0) as usize) {
        for x in (x0.floor().max(0.0) as usize)..(x1.ceil().min(g.w as f32).max(0.0) as usize) {
            let alpha = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0) * (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0) * factor;
            let index = y * g.w + x;
            for (channel, color) in g.fill[index][..3].iter_mut().zip(rgb) {
                *channel = color as f32 / 255.0 * alpha + *channel * (1.0 - alpha);
            }
            g.fill[index][3] = alpha + g.fill[index][3] * (1.0 - alpha);
            g.cov[index] = alpha + g.cov[index] * (1.0 - alpha);
        }
    }
}

struct Shaped {
    buffer: Buffer,
    width: f32,
    line_y: f32,
}

/// Premultiplied RGBA layer plus glyph coverage, both sized to the raster.
struct Glyphs {
    w: usize,
    h: usize,
    fill: Vec<[f32; 4]>,
    cov: Vec<f32>,
    outline: Option<Vec<f32>>,
}

impl Glyphs {
    fn new(w: usize, h: usize, outline: bool) -> Glyphs {
        Glyphs { w, h, fill: vec![[0.0; 4]; w * h], cov: vec![0.0; w * h], outline: outline.then(|| vec![0.0; w * h]) }
    }

    fn stroke(&self, radius: usize) -> Vec<f32> {
        let Some(shape) = &self.outline else {
            return dilate(&self.cov, self.w, self.h, radius);
        };
        // An opaque fill hides the stroke's interior. A translucent fill must
        // leave that interior clear, even when the stroke itself is opaque.
        let radius = radius.max(1);
        let outside = dilate(shape, self.w, self.h, radius);
        let inverse: Vec<_> = shape.iter().map(|&alpha| 1.0 - alpha).collect();
        let inside_inverse = dilate(&inverse, self.w, self.h, radius);
        outside.into_iter().zip(inside_inverse).map(|(outer, inv)| (outer + inv - 1.0).max(0.0)).collect()
    }
}

fn line_width(buffer: &Buffer) -> f32 {
    buffer.layout_runs().map(|run| run.line_w).fold(0.0, f32::max)
}

fn box_path(w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let k = CORNER_KAPPA * r;
    let mut pb = PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(w - r, 0.0);
    pb.cubic_to(w - r + k, 0.0, w, r - k, w, r);
    pb.line_to(w, h - r);
    pb.cubic_to(w, h - r + k, w - r + k, h, w - r, h);
    pb.line_to(r, h);
    pb.cubic_to(r - k, h, 0.0, h - r + k, 0.0, h - r);
    pb.line_to(0.0, r);
    pb.cubic_to(0.0, r - k, r - k, 0.0, r, 0.0);
    pb.close();
    pb.finish()
}

fn shift(cov: &[f32], w: usize, h: usize, dx: i32, dy: i32) -> Vec<f32> {
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let sx = x as i32 - dx;
            let sy = y as i32 - dy;
            if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                out[y * w + x] = cov[sy as usize * w + sx as usize];
            }
        }
    }
    out
}

fn dilate(cov: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut horizontal = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let lo = x.saturating_sub(r);
            let hi = (x + r).min(w - 1);
            horizontal[y * w + x] = cov[y * w + lo..=y * w + hi].iter().fold(0.0_f32, |a, &b| a.max(b));
        }
    }
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        let lo = y.saturating_sub(r);
        let hi = (y + r).min(h - 1);
        for x in 0..w {
            out[y * w + x] = (lo..=hi).fold(0.0_f32, |a, yy| a.max(horizontal[yy * w + x]));
        }
    }
    out
}

/// Three box-blur passes of radius `r`, each pass horizontal then vertical.
fn box_blur(mut v: Vec<f32>, w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return v;
    }
    let mut column = vec![0.0; h];
    for _ in 0..3 {
        for row in v.chunks_exact_mut(w) {
            blur_line(row, r);
        }
        for x in 0..w {
            for y in 0..h {
                column[y] = v[y * w + x];
            }
            blur_line(&mut column, r);
            for y in 0..h {
                v[y * w + x] = column[y];
            }
        }
    }
    v
}

fn blur_anisotropic(values: &mut [f32], width: usize, height: usize, rx: usize, ry: usize) {
    let mut column = vec![0.0; height];
    for _ in 0..3 {
        if rx > 0 {
            for row in values.chunks_exact_mut(width) {
                blur_line(row, rx);
            }
        }
        if ry > 0 {
            for x in 0..width {
                for (y, value) in column.iter_mut().enumerate() {
                    *value = values[y * width + x];
                }
                blur_line(&mut column, ry);
                for (y, &value) in column.iter().enumerate() {
                    values[y * width + x] = value;
                }
            }
        }
    }
}

fn blur_line(line: &mut [f32], r: usize) {
    let n = line.len();
    if n == 0 {
        return;
    }
    let src = line.to_vec();
    let norm = (2 * r + 1) as f32;
    let mut acc: f32 = src[..=r.min(n - 1)].iter().sum();
    for (i, out) in line.iter_mut().enumerate() {
        *out = acc / norm;
        if i + r + 1 < n {
            acc += src[i + r + 1];
        }
        if i >= r {
            acc -= src[i - r];
        }
    }
}

fn tint(cov: &[f32], rgb: [u8; 3], alpha: f32) -> Vec<[f32; 4]> {
    cov.iter()
        .map(|&c| {
            let a = (c * alpha).clamp(0.0, 1.0);
            [
                rgb[0] as f32 / 255.0 * a,
                rgb[1] as f32 / 255.0 * a,
                rgb[2] as f32 / 255.0 * a,
                a,
            ]
        })
        .collect()
}

/// Premultiplied source-over of `layer` onto 8-bit premultiplied RGBA `pixels`.
fn composite(pixels: &mut [u8], layer: &[[f32; 4]]) {
    for (p, s) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(layer) {
        let inv = 1.0 - s[3];
        for (channel, src) in p.iter_mut().zip(s) {
            let v = src + *channel as f32 / 255.0 * inv;
            *channel = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::CaptionOverrides;

    pub(super) fn word(text: &str, start_ms: i64, end_ms: i64) -> Word {
        Word {
            text: text.into(),
            start: Time::from_millis(start_ms),
            end: Time::from_millis(end_ms),
        }
    }

    pub(super) fn style(preset: &str, position: CaptionPosition, highlight: &str) -> CaptionStyle {
        CaptionStyle { preset: preset.into(), position: Some(position), highlight: highlight.into(), overrides: CaptionOverrides::default(), transform: None, opacity: 1.0, segments: Vec::new() }
    }

    #[test]
    fn transparent_caption_fill_keeps_the_preset_outline() {
        let mut painter = CaptionPainter::new();
        for preset in ["beast-mode", "chrome-italic"] {
            let mut style = style(preset, CaptionPosition::Center, "#fff");
            style.overrides.font_family = Some("Inter".into());
            style.overrides.font_weight = Some(800);
            style.overrides.font_size = Some(140.0);
            style.overrides.shadow_color = Some("transparent".into());
            style.overrides.text_color = Some("#ffffff".into());
            let mut paint = |style: &CaptionStyle| painter.paint(&CaptionInput {
                text: "MMMM", words: &[], style, since_start: Time::from_millis(1000), project_height: 360,
            }, 800, 360).unwrap().raster;
            let opaque = paint(&style);
            style.overrides.text_color = Some("transparent".into());
            let transparent = paint(&style);
            let lifted = transparent.rgba.as_chunks::<4>().0;
            assert!(lifted.iter().filter(|p| p[3] > 200).count() > 50, "{preset}: the outline must remain");
            if preset == "chrome-italic" {
                assert!(opaque.rgba.as_chunks::<4>().0.iter().zip(lifted)
                    .filter(|(before, after)| **before == [255; 4] && after[3] == 0).count() > 50,
                    "{preset}: the narrow outline must not fill the glyph interior");
            }
        }
    }

    pub(super) fn paint_at(
        painter: &mut CaptionPainter,
        text: &str,
        words: &[Word],
        style: &CaptionStyle,
        since_ms: i64,
        canvas: (u32, u32),
    ) -> Option<CaptionFrame> {
        let input = CaptionInput { text, words, style, since_start: Time::from_millis(since_ms), project_height: 1080 };
        painter.paint(&input, canvas.0, canvas.1)
    }

    pub(super) fn pixel(r: &CaptionRaster, x: u32, y: u32) -> &[u8] {
        let i = ((y * r.width + x) * 4) as usize;
        &r.rgba[i..i + 4]
    }

    fn lit_columns(r: &CaptionRaster) -> usize {
        (0..r.width)
            .filter(|&x| (0..r.height).any(|y| pixel(r, x, y)[3] > 0))
            .count()
    }

    #[test]
    fn classic_unchanged() {
        let mut painter = CaptionPainter::new();
        let s = style("classic", CaptionPosition::Bottom, "");
        let f = paint_at(&mut painter, "I don't write any code,", &[], &s, 1000, (1920, 1080)).expect("frame");
        let r = &f.raster;
        assert_eq!(r.height, 80);
        assert!((400..=520).contains(&r.width), "width {}", r.width);
        assert_eq!(f.y, 476.0);
        assert_eq!(f.scale, 1.0);
        assert_eq!(pixel(r, 3, r.height / 2), &[0, 0, 0, 191]);
        assert!(pixel(r, 0, 0)[3] < 191);
        let bright = r.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 200).count();
        assert!(bright >= 200, "bright pixels: {bright}");
    }

    #[test]
    fn every_caption_preset_paints_and_the_gallery_presets_do_not_fall_back_to_classic() {
        let mut painter = CaptionPainter::new();
        let words = [word("PAUSE", 0, 250), word("and", 250, 500), word("read", 500, 800)];
        let text = "PAUSE and read";
        let paint = |painter: &mut CaptionPainter, preset| paint_at(
            painter, text, &words, &style(preset, CaptionPosition::Center, ""), 630, (1080, 1920)
        ).unwrap_or_else(|| panic!("empty caption: {preset}"));
        let classic = paint(&mut painter, "classic").raster;
        for preset in PRESETS.iter().map(|p| p.id).chain(["behind-subject"]) {
            let frame = paint(&mut painter, preset);
            assert!(frame.raster.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 127), "{preset}");
            if preset != "classic" {
                assert!(frame.raster.rgba != classic.rgba, "{preset} unexpectedly rendered as classic");
            }
        }
    }

    #[test]
    fn highlight_colours_only_its_word() {
        let mut painter = CaptionPainter::new();
        let words = [word("aaaa", 0, 1000), word("bbbb", 1000, 2000)];
        let s = style("classic", CaptionPosition::Bottom, "#FFD23F");
        let f = paint_at(&mut painter, "aaaa bbbb", &words, &s, 1500, (1920, 1080)).expect("frame");
        let r = &f.raster;
        let yellow = |x: u32, y: u32| {
            let p = pixel(r, x, y);
            p[0] > 200 && p[1] > 150 && p[2] < 90
        };
        let mut left = 0;
        let mut right = 0;
        for y in 0..r.height {
            for x in 0..r.width {
                if yellow(x, y) {
                    if x < r.width / 2 {
                        left += 1;
                    } else {
                        right += 1;
                    }
                }
            }
        }
        assert_eq!(left, 0);
        assert!(right > 100, "right yellow {right}");
    }

    #[test]
    fn butter_serif_default_style() {
        let mut painter = CaptionPainter::new();
        let s = style("butter-serif", CaptionPosition::Bottom, "");
        let f = paint_at(&mut painter, "Hello there", &[], &s, 1000, (1920, 1080)).expect("frame");
        let r = &f.raster;
        assert_eq!(pixel(r, 0, 0)[3], 0);
        let near_butter = r.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] == 255 && (p[0] as i32 - 255).abs() <= 12 && (p[1] as i32 - 234).abs() <= 12 && (p[2] as i32 - 128).abs() <= 12).count();
        assert!(near_butter > 0);
        let expected = 540.0 - r.height as f32 / 2.0 - 128.0;
        assert!((f.y - expected).abs() <= 1.0, "y {} expected {expected}", f.y);
    }

    #[test]
    fn beast_mode_is_uppercase_with_stroke() {
        let mut painter = CaptionPainter::new();
        let beast_style = CaptionStyle {
            preset: "beast-mode".into(),
            position: Some(CaptionPosition::Center),
            highlight: String::new(),
            overrides: CaptionOverrides {
                font_family: Some("Inter".into()),
                font_size: Some(72.0),
                ..CaptionOverrides::default()
            },
            transform: None,
            opacity: 1.0,
            segments: Vec::new(),
        };
        let beast = paint_at(&mut painter, "hello", &[], &beast_style, 1000, (1920, 1080)).expect("frame");
        let plain_style = CaptionStyle {
            preset: "subtitle".into(),
            position: Some(CaptionPosition::Center),
            highlight: String::new(),
            overrides: CaptionOverrides {
                font_size: Some(72.0),
                ..CaptionOverrides::default()
            },
            transform: None,
            opacity: 1.0,
            segments: Vec::new(),
        };
        let plain = paint_at(&mut painter, "hello", &[], &plain_style, 1000, (1920, 1080)).expect("frame");
        assert!(beast.raster.width > plain.raster.width, "{} vs {}", beast.raster.width, plain.raster.width);

        let r = &beast.raster;
        let opaque_black = |p: &[u8]| p[3] == 255 && p[0] < 16 && p[1] < 16 && p[2] < 16;
        let opaque_white = |p: &[u8]| p[3] == 255 && p[0] > 240 && p[1] > 240 && p[2] > 240;
        let mut edge = false;
        for y in 0..r.height {
            for x in 0..r.width {
                if !opaque_white(pixel(r, x, y)) {
                    continue;
                }
                let end = (x + 9).min(r.width);
                if (x + 1..end).any(|xx| opaque_black(pixel(r, xx, y))) {
                    edge = true;
                }
            }
        }
        assert!(edge, "no black stroke within 8 px of white fill");
    }

    #[test]
    fn spotlight_shows_only_the_active_word() {
        let mut painter = CaptionPainter::new();
        let words = [word("one", 0, 500), word("two", 1000, 1500)];
        let s = style("spotlight", CaptionPosition::Center, "");
        assert!(paint_at(&mut painter, "one two", &words, &s, 750, (1920, 1080)).is_none());
        let during = paint_at(&mut painter, "one two", &words, &s, 250, (1920, 1080)).expect("frame");
        let full_style = CaptionStyle {
            preset: "subtitle".into(),
            position: Some(CaptionPosition::Center),
            highlight: String::new(),
            overrides: CaptionOverrides {
                font_size: Some(60.0),
                ..CaptionOverrides::default()
            },
            transform: None,
            opacity: 1.0,
            segments: Vec::new(),
        };
        let full = paint_at(&mut painter, "one two", &[], &full_style, 250, (1920, 1080)).expect("frame");
        assert!(during.raster.width < full.raster.width);
    }

    #[test]
    fn reveal_hides_unstarted_words() {
        let mut painter = CaptionPainter::new();
        let words = [word("one", 0, 300), word("two", 1000, 1300), word("three", 2000, 2300)];
        let s = style("Cascade", CaptionPosition::Center, "");
        let early = paint_at(&mut painter, "one two three", &words, &s, 500, (1920, 1080)).expect("frame");
        let late = paint_at(&mut painter, "one two three", &words, &s, 2500, (1920, 1080)).expect("frame");
        assert!(lit_columns(&early.raster) < lit_columns(&late.raster));
    }

    #[test]
    fn overrides_change_size_and_colour() {
        let mut painter = CaptionPainter::new();
        let base = style("classic", CaptionPosition::Bottom, "");
        let normal = paint_at(&mut painter, "Hi there", &[], &base, 1000, (1920, 1080)).expect("frame");

        let big_style = CaptionStyle {
            overrides: CaptionOverrides {
                font_size: Some(80.0),
                ..CaptionOverrides::default()
            },
            ..base.clone()
        };
        let big = paint_at(&mut painter, "Hi there", &[], &big_style, 1000, (1920, 1080)).expect("frame");
        let doubled = 2 * normal.raster.height as i32;
        assert!((big.raster.height as i32 - doubled).abs() <= 2, "height {}", big.raster.height);

        let red_style = CaptionStyle {
            overrides: CaptionOverrides {
                text_color: Some("#FF0000".into()),
                ..CaptionOverrides::default()
            },
            ..base
        };
        let red = paint_at(&mut painter, "Hi there", &[], &red_style, 1000, (1920, 1080)).expect("frame");
        let reds = red
            .raster
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] == 255 && p[0] > 200 && p[1] < 80 && p[2] < 80)
            .count();
        assert!(reds > 0);
    }

    #[test]
    fn silence_hides() {
        let mut painter = CaptionPainter::new();
        let words = [word("first", 0, 500), word("second", 3000, 3500)];
        let s = style("classic", CaptionPosition::Bottom, "");
        assert!(paint_at(&mut painter, "first second", &words, &s, 1500, (1920, 1080)).is_none());
    }

    #[test]
    fn entrance() {
        let mut painter = CaptionPainter::new();
        let s = style("classic", CaptionPosition::Bottom, "");
        let start = paint_at(&mut painter, "Hi", &[], &s, 0, (1920, 1080)).expect("frame");
        assert_eq!(start.opacity, 0.0);
        let done = paint_at(&mut painter, "Hi", &[], &s, 120, (1920, 1080)).expect("frame");
        assert_eq!(done.opacity, 1.0);
    }

    #[test]
    fn segment_entrance_subtracts_the_animation_offset() {
        let mut painter = CaptionPainter::new();
        let s = style("classic", CaptionPosition::Bottom, "");
        let start = paint_at(&mut painter, "Hi", &[], &s, 0, (1920, 1080)).unwrap();
        let done = paint_at(&mut painter, "Hi", &[], &s, 120, (1920, 1080)).unwrap();
        assert_eq!(start.y, done.y - 8.0);
    }

    #[test]
    fn regression_responsive_transform_composes_with_position_override() {
        let mut painter = CaptionPainter::new();
        let s = style("landmark", CaptionPosition::Bottom, "");
        let frame = paint_at(&mut painter, "Hi", &[], &s, 1000, (1920, 1080)).unwrap();
        let expected = 540.0 - frame.raster.height as f32 / 2.0 + (0.34 - 0.5) * 1080.0;
        assert!((frame.y - expected).abs() < 0.001, "{} != {expected}", frame.y);
    }

    #[test]
    fn regression_reveal_cache_preserves_subframe_time() {
        let mut painter = CaptionPainter::new();
        let words = [word("one", 0, 300), word("two", 1000, 1300)];
        let s = style("Cascade", CaptionPosition::Center, "");
        let a = paint_at(&mut painter, "one two", &words, &s, 1002, (1920, 1080)).unwrap();
        let b = paint_at(&mut painter, "one two", &words, &s, 1008, (1920, 1080)).unwrap();
        assert!(a.raster.rgba != b.raster.rgba, "distinct subframe times reused identical pixels");
    }

    #[test]
    fn regression_glyph_cache_is_bounded_across_caption_sizes() {
        let mut painter = CaptionPainter::new();
        for size in 20..90 {
            let mut s = style("subtitle", CaptionPosition::Center, "");
            s.overrides.font_size = Some(size as f32);
            paint_at(&mut painter, "ABCDEFGHIJKLMNOPQRSTUVWXYZ", &[], &s, 1000, (1920, 1080)).unwrap();
        }
        assert!(painter.cache.len() <= CACHE_LIMIT);
        assert!(painter.swash.image_cache.len() <= 1024, "{} cached glyphs", painter.swash.image_cache.len());
    }

    #[test]
    fn regression_explicit_caption_transform_replaces_preset_defaults() {
        let mut painter = CaptionPainter::new();
        let mut s = style("butter-serif", CaptionPosition::Center, "");
        s.opacity = 0.4;
        s.transform = Some(plastic_core::model::Transform { x: 20.0, y: 30.0, scale: 0.5, rotation: 17.0, flip_x: true });
        let frame = paint_at(&mut painter, "Hi", &[], &s, 1000, (1920, 1080)).unwrap();
        assert_eq!((frame.x, frame.y), (20.0, 30.0));
        assert_eq!((frame.scale, frame.opacity), (0.5, 0.4));
    }

    #[test]
    fn regression_stacked_lines_wait_for_their_group_start() {
        let mut painter = CaptionPainter::new();
        let words = [word("one", 500, 700), word("two.", 750, 950), word("three", 1500, 1700), word("four", 1750, 1950)];
        let s = style("stacked-emphasis", CaptionPosition::Center, "");
        let early = paint_at(&mut painter, "one two. three four", &words, &s, 100, (1920, 1080)).unwrap();
        assert!(early.raster.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0), "stacked caption appeared before the group start");
        let late = paint_at(&mut painter, "one two. three four", &words, &s, 2000, (1920, 1080)).unwrap();
        assert!(late.raster.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    }

    #[test]
    fn regression_word_pop_waits_for_the_active_chunk() {
        let mut painter = CaptionPainter::new();
        let words = [
            word("Hello", 500, 700),
            word("world!", 750, 950),
            word("Next", 1500, 1700),
            word("four", 1750, 1950),
            word("words", 2000, 2200),
            word("are", 2250, 2450),
            word("over", 2500, 2700),
            word("here", 2750, 2950),
        ];
        let s = style("word-pop", CaptionPosition::Center, "");
        assert!(paint_at(&mut painter, "Hello world! Next four words are over here", &words, &s, 200, (1920, 1080)).is_none());
        let first = paint_at(&mut painter, "Hello world! Next four words are over here", &words, &s, 1000, (1920, 1080)).unwrap();
        let last = paint_at(&mut painter, "Hello world! Next four words are over here", &words, &s, 3000, (1920, 1080)).unwrap();
        assert!(first.raster.rgba != last.raster.rgba, "word-pop rendered the entire segment at both times");
    }

    #[test]
    fn regression_scrapbook_draws_its_line_background() {
        let mut painter = CaptionPainter::new();
        let words = [word("Hello", 0, 300), word("there", 400, 700)];
        let s = style("scrapbook-cutout", CaptionPosition::Center, "");
        let frame = paint_at(&mut painter, "Hello there", &words, &s, 1000, (1920, 1080)).unwrap();
        assert!(frame.raster.rgba.as_chunks::<4>().0.iter().any(|p| p == &[244, 237, 221, 255]), "no scrapbook line background");
    }

    #[test]
    fn regression_caption_shadows_do_not_expand_the_logical_box() {
        let mut painter = CaptionPainter::new();
        let s = style("butter-serif", CaptionPosition::Bottom, "");
        let f = paint_at(&mut painter, "Hello", &[], &s, 1000, (1920, 1080)).unwrap();
        assert_eq!(f.raster.height, 104);
    }

    #[test]
    fn regression_rapid_reveal_wraps_at_its_preset_width() {
        let mut painter = CaptionPainter::new();
        let words = [word("These", 0, 300), word("words", 400, 700), word("must", 800, 1100), word("wrap", 1200, 1500), word("backwards", 1600, 1900)];
        let s = style("rapid-reveal", CaptionPosition::Center, "");
        let f = paint_at(&mut painter, "These words must wrap backwards", &words, &s, 2200, (1920, 1080)).unwrap();
        assert!(f.raster.width <= 1076, "rapid width {}", f.raster.width);
        assert_eq!(f.raster.height, 260);
    }

    #[test]
    fn regression_rapid_reveal_staggers_characters() {
        let mut painter = CaptionPainter::new();
        let words = [word("HELLO", 0, 400)];
        let s = style("rapid-reveal", CaptionPosition::Center, "");
        let early = paint_at(&mut painter, "HELLO", &words, &s, 15, (1920, 1080)).unwrap().raster;
        let split = early.width as usize * 4 / 5;
        let right_ink = early.rgba.as_chunks::<4>().0.iter().enumerate().filter(|(i, p)| i % early.width as usize >= split && p[3] != 0).count();
        assert_eq!(right_ink, 0, "unstarted trailing characters were drawn");
    }

    #[test]
    fn regression_caption_underline_is_drawn() {
        let mut painter = CaptionPainter::new();
        let mut s = style("subtitle", CaptionPosition::Center, "");
        let plain = paint_at(&mut painter, "Underline", &[], &s, 1000, (1920, 1080)).unwrap();
        s.overrides.text_decoration = Some("underline".into());
        let underlined = paint_at(&mut painter, "Underline", &[], &s, 1000, (1920, 1080)).unwrap();
        assert!(plain.raster.rgba != underlined.raster.rgba, "underline override had no effect");
    }

    #[test]
    fn regression_caption_cache_includes_project_height() {
        let mut painter = CaptionPainter::new();
        let s = style("classic", CaptionPosition::Center, "");
        let mut input = CaptionInput { text: "Hi", words: &[], style: &s, since_start: Time::from_millis(1000), project_height: 1080 };
        assert_eq!(painter.paint(&input, 1920, 1080).unwrap().raster.height, 80);
        input.project_height = 540;
        assert_eq!(painter.paint(&input, 1920, 1080).unwrap().raster.height, 160);
    }

    #[test]
    fn regression_caption_modes_render_only_the_active_segment() {
        use plastic_core::model::CaptionSegment;
        let first = CaptionSegment { text: "AAAA AAAA".into(), start: Time::ZERO, end: Time::from_millis(600), words: vec![word("AAAA", 0, 250), word("AAAA", 300, 600)] };
        let second = CaptionSegment { text: "II".into(), start: Time::from_millis(1000), end: Time::from_millis(1800), words: vec![word("II", 1000, 1800)] };
        let mut words = first.words.clone();
        words.extend_from_slice(&second.words);
        for preset in ["subtitle", "Cascade", "rapid-reveal", "word-pop"] {
            let mut painter = CaptionPainter::new();
            let mut s = style(preset, CaptionPosition::Center, "");
            s.segments = vec![first.clone(), second.clone()];
            assert!(paint_at(&mut painter, "AAAA AAAA II", &words, &s, 800, (1920, 1080)).is_none(), "{preset} drew the gap");
            let selected = paint_at(&mut painter, "AAAA AAAA II", &words, &s, 1500, (1920, 1080)).unwrap();
            s.segments.clear();
            let reference = paint_at(&mut painter, "II", &second.words, &s, 1500, (1920, 1080)).unwrap();
            assert_eq!((selected.raster.width, selected.raster.height), (reference.raster.width, reference.raster.height), "{preset} kept an inactive segment");
            assert!(selected.raster.rgba == reference.raster.rgba, "{preset} pixels kept inactive words");
        }
    }

    #[test]
    fn regression_segment_entrance_restarts_at_each_segment() {
        use plastic_core::model::CaptionSegment;
        let mut painter = CaptionPainter::new();
        let mut s = style("subtitle", CaptionPosition::Center, "");
        s.segments = vec![CaptionSegment { text: "Hi".into(), start: Time::from_millis(1000), end: Time::from_millis(2000), words: Vec::new() }];
        assert_eq!(paint_at(&mut painter, "Hi", &[], &s, 1000, (1920, 1080)).unwrap().opacity, 0.0);
    }

    #[test]
    fn regression_caption_shadow_override_resolves_its_own_alpha() {
        let painter = CaptionPainter::new();
        let mut s = style("butter-serif", CaptionPosition::Center, "");
        s.overrides.shadow_color = Some("#FF0000".into());
        let input = CaptionInput { text: "Hi", words: &[], style: &s, since_start: Time::from_millis(1000), project_height: 1080 };
        let setup = painter.setup(&input, preset_for("butter-serif"), 1920, 1080, None).unwrap();
        assert_eq!(setup.shadow.unwrap().alpha, 1.0);
        s.preset = "subtitle".into();
        s.overrides.shadow_color = None;
        s.overrides.shadow_blur = Some(4.0);
        let input = CaptionInput { text: "Hi", words: &[], style: &s, since_start: Time::from_millis(1000), project_height: 1080 };
        let setup = painter.setup(&input, preset_for("subtitle"), 1920, 1080, None).unwrap();
        assert_eq!(setup.shadow.unwrap().alpha, 0.5);
    }

    #[test]
    fn regression_caption_letter_spacing_has_no_trailing_gap() {
        let mut painter = CaptionPainter::new();
        let mut font = Font { family: "Inter", weight: 400, italic: false, lh: 1.0, ls: 0.0 };
        let runs = [Run::new("AA", ([255, 255, 255], 1.0), 1.0, 0.0)];
        let normal = painter.shape_runs(&runs, &font, 100.0).1;
        font.ls = -0.05;
        let spaced = painter.shape_runs(&runs, &font, 100.0).1;
        assert!((normal - spaced - 5.0).abs() < 0.001, "width difference {}", normal - spaced);
    }

    #[test]
    fn regression_segment_highlight_ends_with_the_final_word() {
        let mut painter = CaptionPainter::new();
        let words = [word("aaaa", 200, 400), word("bbbb", 600, 800)];
        let s = style("classic", CaptionPosition::Center, "#FF0000");
        let red_halves = |frame: &CaptionFrame| {
            let mut counts = [0, 0];
            for (i, pixel) in frame.raster.rgba.as_chunks::<4>().0.iter().enumerate() {
                if pixel[0] > 200 && pixel[1] < 50 && pixel[2] < 50 {
                    let x = i % frame.raster.width as usize;
                    counts[usize::from(x >= frame.raster.width as usize / 2)] += 1;
                }
            }
            counts
        };
        let before = paint_at(&mut painter, "aaaa bbbb", &words, &s, 100, (1920, 1080)).unwrap();
        assert_eq!(red_halves(&before), [0, 0]);
        let gap = paint_at(&mut painter, "aaaa bbbb", &words, &s, 500, (1920, 1080)).unwrap();
        assert!(red_halves(&gap)[0] > 20);
        assert_eq!(red_halves(&gap)[1], 0);
        let last = paint_at(&mut painter, "aaaa bbbb", &words, &s, 700, (1920, 1080)).unwrap();
        assert_eq!(red_halves(&last)[0], 0);
        assert!(red_halves(&last)[1] > 20);
        for time in [800, 1000] {
            let after = paint_at(&mut painter, "aaaa bbbb", &words, &s, time, (1920, 1080)).unwrap();
            assert_eq!(red_halves(&after), [0, 0], "highlight survived final word end at {time}ms");
        }
    }

    #[test]
    fn bundled_caption_fonts_are_not_replaced_when_weight_or_italic_differs() {
        let mut painter = CaptionPainter::new();
        for (family, weight, italic) in [
            ("Anton", 600, false),
            ("Anton", 400, true),
            ("Oswald", 700, false),
            ("Manrope", 800, false),
            ("Manrope", 850, false),
            ("Caveat", 700, false),
            ("Rubik", 900, false),
            ("Rubik", 900, true),
            ("Playfair Display", 600, true),
            ("Playfair Display", 600, false),
            ("Inter", 900, false),
            ("Inter", 700, true),
        ] {
            let font = Font { family, weight, italic, lh: 1.0, ls: 0.0 };
            let (shaped, _) = painter.shape_runs(&[Run::new("Hello", ([255, 255, 255], 1.0), 1.0, 0.0)], &font, 60.0);
            for glyph in shaped[0].buffer.layout_runs().next().unwrap().glyphs {
                let info = painter.font_system.db().face(glyph.font_id).unwrap();
                assert!(
                    info.families.iter().any(|(name, _)| name == family),
                    "{family} w={weight} italic={italic} fell back to {:?}",
                    info.families
                );
            }
        }
        let mut s_up = style("hero-world-wall", CaptionPosition::Center, "");
        s_up.overrides.italic = Some(false);
        let mut s_it = style("hero-world-wall", CaptionPosition::Center, "");
        s_it.overrides.italic = Some(true);
        let up = paint_at(&mut painter, "Hello", &[], &s_up, 500, (1920, 1080)).unwrap().raster.rgba.clone();
        let it = paint_at(&mut painter, "Hello", &[], &s_it, 500, (1920, 1080)).unwrap().raster.rgba.clone();
        assert_ne!(up, it, "italic Anton caption must slant");
    }
}

#[cfg(test)]
mod editorial_tests {
    use super::*;
    use super::tests::{paint_at, pixel, style, word};

    #[test]
    fn classic_has_a_readable_plate_in_the_lower_safe_third() {
        let mut painter = CaptionPainter::new();
        let s = style("classic-v2", CaptionPosition::Bottom, "");
        let f = paint_at(&mut painter, "I don't write any code,", &[], &s, 1000, (1920, 1080)).expect("frame");
        let r = &f.raster;
        assert_eq!(r.font_px, Some(58.0));
        assert!((540..=730).contains(&r.width), "width {}", r.width);
        let bottom = 540.0 + f.y + r.height as f32 * f.scale / 2.0;
        assert!((bottom - 1080.0 * 0.87).abs() < 1.0);
        assert_eq!(f.scale, 1.0);
        assert!(pixel(r, 3, r.height / 2)[3] > 240);
        assert!(pixel(r, 0, 0)[3] < 100);
        let bright = r.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 200).count();
        assert!(bright >= 200, "bright pixels: {bright}");
    }

    #[test]
    fn every_caption_preset_keeps_the_whole_phrase_and_its_own_appearance() {
        let mut painter = CaptionPainter::new();
        let words = [word("The", 0, 240), word("night", 240, 850), word("train", 850, 1450),
            word("leaves", 1450, 2340), word("at", 2340, 2750), word("six.", 2750, 3600)];
        let text = "The night train leaves at six.";
        for canvas @ (w, h) in [(1920, 1080), (1080, 1920)] {
            for time in [2067, 3133] {
                let mut distinct = Vec::new();
                for &preset in editorial::IDS {
                    let s = style(preset, CaptionPosition::Bottom, "");
                    let render = |p: &mut CaptionPainter, words| paint_at(p, text, words, &s, time, canvas).unwrap();
                    let frame = render(&mut painter, &words);
                    let full = render(&mut painter, &[]);
                    let r = &frame.raster;
                    assert!(r.font_px.unwrap() * frame.scale * 390.0 / 1080.0 >= 20.0, "{preset}");
                    assert_eq!(frame.x, 0.0, "{preset} is not centered");
                    assert_eq!((r.width, r.height), (full.raster.width, full.raster.height), "{preset} reflowed when timing changed");
                    let lit = |r: &CaptionRaster| r.rgba.as_chunks::<4>().0.iter()
                        .filter(|p| p[3] > 235 && if matches!(preset, "neo-brutal-v2" | "scrapbook-cutout-v2" | "bold-v2" | "butter-serif-v2") { p[0] < 65 } else { p[0] > 180 }).count();
                    assert!(lit(r) >= lit(&full.raster) * 85 / 100 && lit(r) > 300, "{preset} hid glyphs");
                    let bottom = h as f32 / 2.0 + frame.y + r.height as f32 * frame.scale / 2.0;
                    let edge = h as f32 * if w < h { 0.82 } else { 0.87 };
                    assert!((bottom - edge).abs() < 0.001, "{preset} missed the shared caption edge");
                    assert!(!distinct.iter().any(|other: &Arc<CaptionRaster>| other.rgba == r.rgba), "duplicate preset: {preset}");
                    distinct.push(frame.raster);
                }
            }
        }
    }

    #[test]
    fn beast_mode_uses_sentence_case() {
        let mut painter = CaptionPainter::new();
        let style = style("beast-mode-v2", CaptionPosition::Bottom, "");
        let mut raster = |text| paint_at(&mut painter, text, &[], &style, 1000, (1920, 1080)).unwrap().raster;
        assert_eq!(raster("hello").rgba, raster("Hello").rgba);
        assert_ne!(raster("hello").rgba, raster("HELLO").rgba);
    }

    #[test]
    fn spotlight_highlights_without_removing_context() {
        let mut painter = CaptionPainter::new();
        let words = [word("one", 0, 500), word("two", 1000, 1500)];
        let s = style("spotlight-v2", CaptionPosition::Center, "");
        let during = paint_at(&mut painter, "one two", &words, &s, 250, (1920, 1080)).expect("frame");
        let after = paint_at(&mut painter, "one two", &words, &s, 1250, (1920, 1080)).expect("frame");
        assert_eq!((during.x, during.y), (after.x, after.y));
        assert_eq!(during.raster.width, after.raster.width);
        assert_ne!(during.raster.rgba, after.raster.rgba);
    }

    #[test]
    fn cascade_moves_emphasis_without_moving_the_phrase() {
        let mut painter = CaptionPainter::new();
        let words = [word("one", 0, 300), word("two", 1000, 1300), word("three", 2000, 2300)];
        let s = style("Cascade-v2", CaptionPosition::Center, "");
        let early = paint_at(&mut painter, "one two three", &words, &s, 500, (1920, 1080)).expect("frame");
        let late = paint_at(&mut painter, "one two three", &words, &s, 2050, (1920, 1080)).expect("frame");
        assert_eq!((early.x, early.y, early.raster.width), (late.x, late.y, late.raster.width));
        assert_ne!(early.raster.rgba, late.raster.rgba);
    }

    #[test]
    fn speech_is_readable_on_its_first_frame() {
        let mut painter = CaptionPainter::new();
        let s = style("classic-v2", CaptionPosition::Bottom, "");
        let start = paint_at(&mut painter, "Hi", &[], &s, 0, (1920, 1080)).expect("frame");
        assert_eq!(start.opacity, 1.0);
        let done = paint_at(&mut painter, "Hi", &[], &s, 120, (1920, 1080)).expect("frame");
        assert_eq!((start.y, start.opacity), (done.y, done.opacity));
        assert_eq!(start.raster.rgba, done.raster.rgba);
    }

    #[test]
    fn behind_subject_keeps_a_separate_single_word_raster() {
        let mut painter = CaptionPainter::new();
        let behind = style("behind-subject-v2", CaptionPosition::Bottom, "");
        let input = CaptionInput { text: "The night train leaves at six.", words: &[], style: &behind,
            since_start: Time::from_millis(2067), project_height: 1920 };
        let speech = painter.paint(&input, 1080, 1920).unwrap();
        let echo = painter.paint_editorial_backdrop(&input, 1080, 1920).unwrap();
        let later_phrase = CaptionInput { text: "The night service runs on time.", ..input };
        let same_word = painter.paint_editorial_backdrop(&later_phrase, 1080, 1920).unwrap();
        assert_eq!(echo.raster.rgba, same_word.raster.rgba, "only the chosen word should enter the matte layer");
        assert!(echo.y < speech.y && echo.opacity < speech.opacity);
        assert_ne!(speech.raster.rgba, echo.raster.rgba);
        let classic = style("classic-v2", CaptionPosition::Bottom, "");
        assert!(painter.paint_editorial_backdrop(&CaptionInput { style: &classic, ..input }, 1080, 1920).is_none());
    }

    #[test]
    fn stacked_emphasis_speech_does_not_wait_for_word_timing() {
        let mut painter = CaptionPainter::new();
        let words = [word("one", 500, 700), word("two.", 750, 950), word("three", 1500, 1700), word("four", 1750, 1950)];
        let s = style("stacked-emphasis-v2", CaptionPosition::Center, "");
        let input = CaptionInput { text: "one two. three four", words: &words, style: &s,
            since_start: Time::from_millis(100), project_height: 1080 };
        let foreground = painter.paint(&input, 1920, 1080).unwrap();
        assert!(foreground.raster.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 180).count() > 300);
        let late = painter.paint(&CaptionInput { since_start: Time::from_millis(1800), ..input }, 1920, 1080).unwrap();
        assert_eq!((foreground.x, foreground.y), (late.x, late.y));
        assert_ne!(foreground.raster.rgba, late.raster.rgba);
    }

    #[test]
    fn word_pop_keeps_the_same_line_before_and_after_a_word_starts() {
        let mut painter = CaptionPainter::new();
        let words = [
            word("Hello", 500, 700),
            word("world!", 750, 950),
            word("Next", 1500, 1700),
            word("four", 1750, 1950),
            word("words", 2000, 2200),
            word("are", 2250, 2450),
            word("over", 2500, 2700),
            word("here", 2750, 2950),
        ];
        let s = style("word-pop-v2", CaptionPosition::Center, "");
        let text = "Hello world! Next four words are over here";
        let first = paint_at(&mut painter, text, &words, &s, 200, (1920, 1080)).unwrap();
        let spoken = paint_at(&mut painter, text, &words, &s, 850, (1920, 1080)).unwrap();
        assert_eq!((first.raster.width, first.raster.height), (spoken.raster.width, spoken.raster.height));
        assert_ne!(first.raster.rgba, spoken.raster.rgba, "emphasis did not follow the word");
    }

    #[test]
    fn rapid_reveal_wraps_at_portrait_size_without_shrinking() {
        let mut painter = CaptionPainter::new();
        let words = [word("These", 0, 300), word("words", 400, 700), word("must", 800, 1100), word("wrap", 1200, 1500), word("backwards", 1600, 1900)];
        let s = style("rapid-reveal-v2", CaptionPosition::Center, "");
        let f = paint_at(&mut painter, "These words must wrap backwards", &words, &s, 1600, (1080, 1920)).unwrap();
        assert!(f.raster.width <= 960, "rapid width {}", f.raster.width);
        assert_eq!(f.raster.font_px, Some(58.0));
        assert!((160..=178).contains(&f.raster.height), "expected two lines");
    }

    #[test]
    fn rapid_reveal_uses_a_rule_instead_of_hiding_characters() {
        let mut painter = CaptionPainter::new();
        let words = [word("HELLO", 0, 400)];
        let s = style("rapid-reveal-v2", CaptionPosition::Center, "");
        let early = paint_at(&mut painter, "HELLO", &words, &s, 15, (1920, 1080)).unwrap().raster;
        let later = paint_at(&mut painter, "HELLO", &words, &s, 200, (1920, 1080)).unwrap().raster;
        let heights = |r: &CaptionRaster| r.rgba.as_chunks::<4>().0.iter().enumerate()
            .filter(|(_, p)| p[0] > 220 && p[1] < 205).map(|(i, _)| i / r.width as usize).max();
        assert_eq!((early.width, early.height), (later.width, later.height));
        assert!(heights(&early).is_some());
        assert_ne!(early.rgba, later.rgba);
    }

    #[test]
    fn speech_is_visible_at_the_first_frame_of_each_segment() {
        use plastic_core::model::CaptionSegment;
        let mut painter = CaptionPainter::new();
        let mut s = style("subtitle-v2", CaptionPosition::Center, "");
        s.segments = vec![CaptionSegment { text: "Hi".into(), start: Time::from_millis(1000), end: Time::from_millis(2000), words: Vec::new() }];
        assert!(paint_at(&mut painter, "Hi", &[], &s, 999, (1920, 1080)).is_none());
        assert_eq!(paint_at(&mut painter, "Hi", &[], &s, 1000, (1920, 1080)).unwrap().opacity, 1.0);
    }
}

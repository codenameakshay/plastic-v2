use crate::text::{TextPaintOptions, TextPainter};
use anyhow::{Context, Result, bail, ensure};
use plastic_core::model::TextStyle;
use plastic_core::time::{FLICKS_PER_SEC, Time};
use std::ops::Range;
use std::path::PathBuf;

/// Reusable watermark for an RGBA canvas at a fixed size.
pub struct Watermark {
    alpha: Vec<u8>,
    width: usize,
    height: usize,
    frame_width: usize,
    frame_height: usize,
    margin: usize,
    buffer: Vec<u8>,
}

impl Watermark {
    pub fn new(width: u32, height: u32) -> Self {
        let short = width.min(height) as f32;
        let style = TextStyle {
            font_size: (0.03 * short / 0.727).max(3.0) * 1080.0 / height as f32,
            font_weight: 600,
            ..TextStyle::default()
        };
        let r = TextPainter::new().paint(
            "Made with Plastic",
            &style,
            width,
            height,
            TextPaintOptions::default(),
        );
        let stride = r.width as usize;
        let mut x = stride..0;
        let mut y = r.height as usize..0;
        for (i, _) in r
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, px)| px[3] != 0)
        {
            extend(&mut x, i % stride);
            extend(&mut y, i / stride);
        }
        let mut alpha = Vec::new();
        for row in y.clone() {
            alpha.extend(
                r.rgba.as_chunks::<4>().0[row * stride + x.start..row * stride + x.end]
                    .iter()
                    .map(|p| p[3]),
            );
        }
        Self {
            alpha,
            width: x.len(),
            height: y.len(),
            frame_width: width as usize,
            frame_height: height as usize,
            margin: (0.045 * short).round() as usize,
            buffer: Vec::new(),
        }
    }

    /// Composite over a frame using its position on the project clock.
    pub fn apply<'a>(&'a mut self, rgba: &'a [u8], seconds: f64) -> &'a [u8] {
        let spot = (seconds / 8.0).floor() as usize;
        let phase = seconds % 8.0;
        let smooth = |t: f64| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let opacity = 0.82 * smooth(phase / 1.5) * (1.0 - smooth((phase - 6.4) / 1.1));
        if opacity == 0.0 || self.alpha.is_empty() {
            return rgba;
        }
        // Bottom right, top left, top right, bottom left. The project clock
        // keeps the same placement when a user exports only part of the edit.
        let (right, bottom) =
            [(true, true), (false, false), (true, false), (false, true)][spot % 4];
        let x = if right {
            self.frame_width.saturating_sub(self.margin + self.width)
        } else {
            self.margin
        };
        let y = if bottom {
            self.frame_height.saturating_sub(self.margin + self.height)
        } else {
            self.margin
        };
        let w = self.width.min(self.frame_width - x);
        let h = self.height.min(self.frame_height - y);
        let mut tone = 0;
        let mut samples = 0;
        let pixels = rgba.as_chunks::<4>().0;
        for row in (0..h).step_by(2) {
            let offset = (y + row) * self.frame_width + x;
            for px in pixels[offset..offset + w].iter().step_by(2) {
                tone += 54 * u64::from(px[0]) + 183 * u64::from(px[1]) + 19 * u64::from(px[2]);
                samples += 1;
            }
        }
        let ink = if tone > 128 * 256 * samples { 11 } else { 255 };
        self.buffer.clear();
        self.buffer.extend_from_slice(rgba);
        let pixels = self.buffer.as_chunks_mut::<4>().0;
        for row in 0..h {
            let offset = (y + row) * self.frame_width + x;
            for (col, px) in pixels[offset..offset + w].iter_mut().enumerate() {
                let a = (f64::from(self.alpha[row * self.width + col]) * opacity).round() as u32;
                for value in &mut px[..3] {
                    *value = ((u32::from(*value) * (255 - a) + ink * a + 127) / 255) as u8;
                }
            }
        }
        &self.buffer
    }
}

fn extend(range: &mut Range<usize>, value: usize) {
    range.start = range.start.min(value);
    range.end = range.end.max(value + 1);
}

/// A burned-in timecode's first value, `HH:MM:SS:FF`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timecode(pub [u32; 4]);

impl std::str::FromStr for Timecode {
    type Err = anyhow::Error;
    fn from_str(text: &str) -> Result<Self> {
        let fields: Vec<u32> = text.split(':').map(str::parse).collect::<Result<_, _>>()
            .with_context(|| format!("timecode {text:?} must be HH:MM:SS:FF"))?;
        let [h, m, s, f] = fields[..] else { bail!("timecode {text:?} must be HH:MM:SS:FF") };
        ensure!(h < 24 && m < 60 && s < 60 && f < 100, "timecode {text:?} is out of range");
        Ok(Self([h, m, s, f]))
    }
}

impl Timecode {
    fn label(self, frame: u64, fps: u32) -> String {
        let [h, m, s, f] = self.0.map(u64::from);
        let fps = u64::from(fps);
        let total = ((h * 60 + m) * 60 + s) * fps + f + frame;
        let secs = total / fps;
        format!("{:02}:{:02}:{:02}:{:02}", secs / 3600 % 24, secs / 60 % 60, secs % 60, total % fps)
    }
}

/// Where an image watermark goes: a corner at its own size, or `x:y:w:h` output pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Rect([u32; 4]),
}

/// `--watermark-image file[,place][,opacity]`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageMark {
    pub path: PathBuf,
    pub place: Place,
    pub opacity: f32,
}

impl std::str::FromStr for ImageMark {
    type Err = anyhow::Error;
    fn from_str(text: &str) -> Result<Self> {
        let mut parts: Vec<&str> = text.split(',').collect();
        let mut mark = Self { path: PathBuf::new(), place: Place::BottomRight, opacity: 1.0 };
        if parts.len() > 1 && let Ok(opacity) = parts[parts.len() - 1].trim().parse::<f32>() {
            ensure!((0.0..=1.0).contains(&opacity), "watermark opacity must be between 0 and 1");
            mark.opacity = opacity;
            parts.pop();
        }
        if parts.len() > 1 && let Some(place) = place(parts[parts.len() - 1].trim())? {
            mark.place = place;
            parts.pop();
        }
        mark.path = PathBuf::from(parts.join(","));
        ensure!(!mark.path.as_os_str().is_empty(), "--watermark-image needs an image file");
        Ok(mark)
    }
}

fn place(text: &str) -> Result<Option<Place>> {
    Ok(Some(match text {
        "top-left" => Place::TopLeft,
        "top-right" => Place::TopRight,
        "bottom-left" => Place::BottomLeft,
        "bottom-right" => Place::BottomRight,
        _ if text.contains(':') => {
            let fields: Vec<u32> = text.split(':').map(str::parse).collect::<Result<_, _>>()
                .with_context(|| format!("watermark box {text:?} must be x:y:w:h in output pixels"))?;
            let [x, y, w, h] = fields[..] else { bail!("watermark box {text:?} must be x:y:w:h in output pixels") };
            ensure!(w > 0 && h > 0, "watermark box {text:?} needs a nonzero size");
            Place::Rect([x, y, w, h])
        }
        _ => return Ok(None),
    }))
}

/// Straight-alpha `px` under a premultiplied source with coverage `a`.
fn over(px: &mut [u8], src: [u32; 3], a: u32) {
    let below = u32::from(px[3]) * (255 - a) / 255;
    let alpha = a + below;
    if alpha == 0 {
        return;
    }
    for (value, src) in px[..3].iter_mut().zip(src) {
        *value = ((src * 255 + u32::from(*value) * below + alpha / 2) / alpha).min(255) as u8;
    }
    px[3] = alpha as u8;
}

struct Stamp {
    /// Premultiplied RGBA with the opacity applied, `w x h`, drawn at `x, y`.
    rgba: Vec<u8>,
    rect: [usize; 4],
}

impl Stamp {
    fn new(mark: &ImageMark, width: u32, height: u32) -> Result<Self> {
        let (iw, ih, pixels) = super::decode_png_premultiplied(&mark.path)
            .with_context(|| format!("watermark image {} must be an RGB or RGBA PNG", mark.path.display()))?;
        let (fw, fh) = (width as usize, height as usize);
        let margin = (0.045 * width.min(height) as f32).round() as usize;
        let (iw, ih) = (iw as usize, ih as usize);
        let [x, y, w, h] = match mark.place {
            Place::Rect([x, y, w, h]) => [x as usize, y as usize, w as usize, h as usize],
            corner => {
                let right = matches!(corner, Place::TopRight | Place::BottomRight);
                let bottom = matches!(corner, Place::BottomLeft | Place::BottomRight);
                let x = if right { fw.saturating_sub(margin + iw) } else { margin };
                let y = if bottom { fh.saturating_sub(margin + ih) } else { margin };
                [x, y, iw, ih]
            }
        };
        ensure!(x < fw && y < fh, "watermark box starts outside the {width}x{height} frame");
        let (cw, ch) = (w.min(fw - x), h.min(fh - y));
        let mut rgba = if (w, h) == (iw, ih) {
            pixels.chunks_exact(w * 4).take(ch).flat_map(|row| &row[..cw * 4]).copied().collect()
        } else {
            resample(&pixels, (iw, ih), (w, h), (cw, ch))
        };
        rgba.iter_mut().for_each(|v| *v = (f32::from(*v) * mark.opacity).round() as u8);
        Ok(Self { rgba, rect: [x, y, cw, ch] })
    }

    fn draw(&self, frame: &mut [u8], frame_width: usize) {
        let [x, y, w, _] = self.rect;
        for (row, src) in self.rgba.chunks_exact(w * 4).enumerate() {
            let start = ((y + row) * frame_width + x) * 4;
            for (px, s) in frame[start..start + w * 4].as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
                over(px, [s[0], s[1], s[2]].map(u32::from), u32::from(s[3]));
            }
        }
    }
}

// ponytail: bilinear from the nearest four texels; a large downscale aliases, add a box prefilter if logos shimmer.
fn resample(src: &[u8], (sw, sh): (usize, usize), (dw, dh): (usize, usize), (cw, ch): (usize, usize)) -> Vec<u8> {
    let at = |x: usize, y: usize, c: usize| f32::from(src[(y * sw + x) * 4 + c]);
    let mut out = Vec::with_capacity(cw * ch * 4);
    for y in 0..ch {
        let fy = ((y as f32 + 0.5) * sh as f32 / dh as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(sh - 1);
        for x in 0..cw {
            let fx = ((x as f32 + 0.5) * sw as f32 / dw as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(sw - 1);
            for c in 0..4 {
                let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
                let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
                out.push((top * (1.0 - ty) + bottom * ty).round() as u8);
            }
        }
    }
    out
}

const GLYPHS: &str = "0123456789:";

/// White fixed-cell digits on a dark box, bottom centre.
struct TimecodeBurn {
    start: Timecode,
    fps: u32,
    /// Coverage per glyph in `GLYPHS` order, each `cell.0 x cell.1` (the colon is narrower).
    glyphs: Vec<(usize, Vec<u8>)>,
    cell_h: usize,
    rect: [usize; 4],
    pad: usize,
}

impl TimecodeBurn {
    fn new(start: Timecode, fps: u32, width: u32, height: u32) -> Result<Self> {
        let style = TextStyle { font_size: 44.0, font_weight: 600, ..TextStyle::default() };
        let mut painter = TextPainter::new();
        let rasters: Vec<_> = GLYPHS.chars()
            .map(|glyph| painter.paint(&glyph.to_string(), &style, width, height, TextPaintOptions::default()))
            .collect();
        let mut rows = Range { start: usize::MAX, end: 0 };
        let mut cols = Vec::new();
        for r in &rasters {
            let (mut x, stride) = (Range { start: usize::MAX, end: 0 }, r.width as usize);
            for (i, _) in r.rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, px)| px[3] != 0) {
                extend(&mut x, i % stride);
                extend(&mut rows, i / stride);
            }
            cols.push(x);
        }
        ensure!(!rows.is_empty() && cols.iter().all(|x| !x.is_empty()), "the {width}x{height} frame is too small for a timecode");
        let digit_w = cols[..10].iter().map(Range::len).max().unwrap_or(0);
        let gap = (rows.len() / 8).max(1);
        let glyphs = rasters.iter().zip(&cols).enumerate().map(|(n, (r, x))| {
            let cell_w = if n == 10 { x.len() } else { digit_w } + gap;
            let left = (cell_w - x.len()) / 2;
            let mut alpha = vec![0; cell_w * rows.len()];
            for (row, y) in rows.clone().enumerate() {
                for (col, sx) in x.clone().enumerate() {
                    alpha[row * cell_w + left + col] = r.rgba.get((y * r.width as usize + sx) * 4 + 3).copied().unwrap_or(0);
                }
            }
            (cell_w, alpha)
        }).collect::<Vec<(usize, Vec<u8>)>>();
        let pad = (rows.len() / 3).max(1);
        let text_w = 8 * glyphs[0].0 + 3 * glyphs[10].0;
        let (bw, bh) = (text_w + 2 * pad, rows.len() + 2 * pad);
        let (fw, fh) = (width as usize, height as usize);
        let margin = (0.045 * width.min(height) as f32).round() as usize;
        ensure!(bw <= fw && bh + margin <= fh, "the {width}x{height} frame is too small for a timecode");
        Ok(Self { start, fps, glyphs, cell_h: rows.len(), rect: [(fw - bw) / 2, fh - margin - bh, bw, bh], pad })
    }

    fn draw(&self, label: &str, frame: &mut [u8], frame_width: usize) {
        let [bx, by, bw, bh] = self.rect;
        for row in by..by + bh {
            for px in frame[(row * frame_width + bx) * 4..(row * frame_width + bx + bw) * 4].as_chunks_mut::<4>().0 {
                over(px, [0; 3], 160);
            }
        }
        let mut x = bx + self.pad;
        for glyph in label.chars() {
            let Some(index) = GLYPHS.find(glyph) else { continue };
            let (cell_w, alpha) = &self.glyphs[index];
            for row in 0..self.cell_h {
                let start = ((by + self.pad + row) * frame_width + x) * 4;
                for (px, &a) in frame[start..start + cell_w * 4].as_chunks_mut::<4>().0.iter_mut().zip(&alpha[row * cell_w..(row + 1) * cell_w]) {
                    if a != 0 {
                        over(px, [u32::from(a); 3], u32::from(a));
                    }
                }
            }
            x += cell_w;
        }
    }
}

/// Draws `label` the way an export burns its timecode in, and returns the box it covered (`x, y, w, h`).
pub fn burn_timecode(rgba: &mut [u8], width: u32, height: u32, fps: u32, label: &str) -> Result<[u32; 4]> {
    ensure!(rgba.len() == width as usize * height as usize * 4, "invalid RGBA frame");
    let burn = TimecodeBurn::new(Timecode::default(), fps, width, height)?;
    burn.draw(label, rgba, width as usize);
    Ok(burn.rect.map(|v| v as u32))
}

/// Everything export draws over a finished frame: Plastic's watermark, an image watermark and the timecode.
pub(super) struct Overlay {
    text: Option<Watermark>,
    image: Option<Stamp>,
    timecode: Option<TimecodeBurn>,
    width: usize,
    buffer: Vec<u8>,
}

impl Overlay {
    pub(super) fn new(text: bool, image: Option<&ImageMark>, timecode: Option<Timecode>, fps: u32, (width, height): (u32, u32)) -> Result<Option<Self>> {
        if !text && image.is_none() && timecode.is_none() {
            return Ok(None);
        }
        if let Some(Timecode([.., f])) = timecode {
            ensure!(f < fps, "timecode start frame {f} must be below the {fps} fps frame rate");
        }
        Ok(Some(Self {
            text: text.then(|| Watermark::new(width, height)),
            image: image.map(|mark| Stamp::new(mark, width, height)).transpose()?,
            timecode: timecode.map(|start| TimecodeBurn::new(start, fps, width, height)).transpose()?,
            width: width as usize,
            buffer: Vec::new(),
        }))
    }

    pub(super) fn apply<'a>(&'a mut self, rgba: &'a [u8], at: Time) -> &'a [u8] {
        if self.image.is_none() && self.timecode.is_none() {
            return match &mut self.text {
                Some(mark) => mark.apply(rgba, at.secs()),
                None => rgba,
            };
        }
        let base = match &mut self.text {
            Some(mark) => mark.apply(rgba, at.secs()),
            None => rgba,
        };
        self.buffer.clear();
        self.buffer.extend_from_slice(base);
        if let Some(stamp) = &self.image {
            stamp.draw(&mut self.buffer, self.width);
        }
        if let Some(burn) = &self.timecode {
            let frame = (i128::from(at.0.max(0)) * i128::from(burn.fps) / i128::from(FLICKS_PER_SEC)) as u64;
            burn.draw(&burn.start.label(frame, burn.fps), &mut self.buffer, self.width);
        }
        &self.buffer
    }
}

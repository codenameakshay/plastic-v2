use super::*;
use tiny_skia::{FilterQuality, LineCap, PixmapPaint, Stroke};

#[derive(Clone, Copy)]
struct Stack {
    min: usize,
    max: usize,
    target: Option<usize>,
    gap: f32,
    peak: f32,
    floor: f32,
    tail: Option<f32>,
    emphasis: f32,
    stagger: f32,
    slide: f32,
    direction: &'static str,
    reveal: f32,
    ink: bool,
}

fn stack(id: &str) -> Stack {
    let mut s = Stack {
        min: 2,
        max: 3,
        target: None,
        gap: 10.0,
        peak: 1.32,
        floor: 0.72,
        tail: None,
        emphasis: 1.08,
        stagger: 0.02,
        slide: 12.0,
        direction: "up",
        reveal: 0.34,
        ink: false,
    };
    let values = match id {
        "landmark" => (1, 2, None, 20.0, 1.04, 0.92, 1.0, 0.025, 8.0, "up", 0.2),
        "margin-type" => (1, 2, None, 5.0, 1.02, 0.88, 1.0, 0.025, 10.0, "right", 0.22),
        "poster-stack" => (1, 2, None, 7.0, 1.12, 0.74, 1.04, 0.035, 10.0, "up", 0.26),
        "soft-script" => (2, 3, None, 2.0, 1.08, 0.9, 1.0, 0.04, 8.0, "right", 0.28),
        "chrome-italic" => (
            1,
            2,
            Some(2),
            4.0,
            1.1,
            0.92,
            1.0,
            0.025,
            10.0,
            "left",
            0.22,
        ),
        "scrapbook-cutout" => (
            1,
            2,
            Some(3),
            10.0,
            1.04,
            0.9,
            1.0,
            0.04,
            12.0,
            "right",
            0.26,
        ),
        "marker-circle" => (2, 3, None, 2.0, 1.04, 0.94, 1.0, 0.035, 8.0, "up", 0.25),
        "neo-brutal" => (
            1,
            2,
            Some(2),
            26.0,
            1.08,
            0.9,
            1.0,
            0.03,
            8.0,
            "right",
            0.22,
        ),
        "hero-world-wall" => (
            1,
            2,
            Some(3),
            20.0,
            2.1,
            0.48,
            1.0,
            0.06,
            44.0,
            "left",
            0.32,
        ),
        _ => return s,
    };
    (
        s.min,
        s.max,
        s.target,
        s.gap,
        s.peak,
        s.floor,
        s.emphasis,
        s.stagger,
        s.slide,
        s.direction,
        s.reveal,
    ) = values;
    s.ink = matches!(id, "landmark" | "hero-world-wall");
    s.tail = (id == "hero-world-wall").then_some(0.48);
    s
}

fn clean(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

fn strong(word: &str) -> bool {
    word.ends_with(['.', '!', '?', ';', ':'])
}

fn emphasis(words: &[String]) -> bool {
    words.iter().any(|word| {
        let word = clean(word);
        word.encode_utf16().count() >= 7
            || (word.to_uppercase() == word && word.to_lowercase() != word)
            || matches!(
                word.to_lowercase().as_str(),
                "believe" | "whether" | "become" | "better" | "create" | "future" | "moment"
            )
    })
}

fn gap(words: &[Word], i: usize) -> f64 {
    match (words.get(i), words.get(i + 1)) {
        (Some(a), Some(b)) => (b.start.secs() - a.end.secs()).max(0.0),
        _ => 0.0,
    }
}

fn boundaries(words: &[String], timings: &[Word]) -> Vec<usize> {
    let mut candidates = Vec::new();
    for (i, word) in words
        .iter()
        .enumerate()
        .take(words.len().saturating_sub(1))
        .skip(1)
    {
        let gap = gap(timings, i);
        let score = if strong(word) { 3 } else { 0 }
            + if word.ends_with([',', '\u{2014}', '-']) {
                2
            } else {
                0
            }
            + if gap >= 0.18 {
                3
            } else if gap >= 0.12 {
                2
            } else {
                0
            };
        if score > 0 {
            candidates.push((i + 1, score, gap));
        }
    }
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.total_cmp(&a.2)).then(a.0.cmp(&b.0)));
    let center = words.len() as f64 / 2.0;
    let central = |i: usize| (i as f64 - center).abs() <= words.len() as f64 * 0.2;
    let mut out = Vec::new();
    for &(index, _, _) in &candidates {
        if out.len() >= 2 {
            break;
        }
        if out
            .iter()
            .any(|&previous: &usize| previous.abs_diff(index) < 2)
        {
            continue;
        }
        if out.is_empty()
            && candidates.len() > 1
            && !central(index)
            && let Some(&(middle, _, _)) = candidates.iter().find(|c| central(c.0))
        {
            out.push(middle);
            continue;
        }
        out.push(index);
    }
    out.sort_unstable();
    out
}

#[derive(Debug)]
struct Group {
    range: Range<usize>,
    scale: f32,
    start: f32,
}

fn groups(
    words: &[String],
    timings: &[Word],
    s: Stack,
    hero: bool,
    bounds: (f32, Option<f32>),
) -> Vec<Group> {
    let len = words.len();
    if len == 0 {
        return Vec::new();
    }
    let cuts = boundaries(words, timings);
    let count = s
        .target
        .unwrap_or(if len >= 7 && !cuts.is_empty() {
            3
        } else if len >= 4 {
            2
        } else {
            1
        })
        .min(len);
    let mut ranges = Vec::new();
    if hero && count == 3 && len >= 3 {
        let mut longest = 1;
        for (i, word) in words.iter().enumerate().take(len - 1).skip(2) {
            if clean(word).encode_utf16().count() > clean(&words[longest]).encode_utf16().count() {
                longest = i;
            }
        }
        ranges.extend([0..longest, longest..longest + 1, longest + 1..len]);
    } else if count >= 2 && !cuts.is_empty() {
        let first = cuts[0];
        if count == 3 && cuts.len() > 1 {
            ranges.extend([0..first, first..cuts[1], cuts[1]..len]);
        } else {
            ranges.extend([0..first, first..len]);
        }
    } else if len >= 6 {
        let middle = ((len as f32 / 4.0).round() as usize).clamp(2, 4);
        let rest = (len - middle).max(2);
        let first = (rest / 2).max(2).clamp(1, len - middle - 1);
        let last = (first + middle).min(len - 1);
        ranges.extend([0..first, first..last, last..len]);
    } else {
        let mut first = 0;
        for (i, word) in words.iter().enumerate() {
            let size = i - first + 1;
            let short = (1..=3).contains(&clean(word).encode_utf16().count());
            if (strong(word) && size >= s.min && !short) || size >= s.max {
                ranges.push(first..i + 1);
                first = i + 1;
            }
        }
        if first < len {
            ranges.push(first..len);
        }
    }
    ranges.retain(|r| !r.is_empty());
    while ranges.len() < count {
        let Some((index, longest)) = ranges
            .iter()
            .enumerate()
            .max_by_key(|(i, r)| (r.len(), std::cmp::Reverse(*i)))
        else {
            break;
        };
        let threshold = if s.target.is_some() {
            s.min * 2
        } else {
            (s.min * 2).max(3)
        };
        if longest.len() < threshold {
            break;
        }
        let cut = ((longest.len() as f32 / 2.0).round() as usize)
            .clamp(s.min, (longest.len() - s.min).max(s.min));
        let (start, end) = (longest.start, longest.end);
        ranges.splice(index..=index, [start..start + cut, start + cut..end]);
    }
    while ranges.len() > 3 {
        let smallest = ranges
            .iter()
            .enumerate()
            .min_by_key(|(i, r)| (r.len(), *i))
            .map(|(i, _)| i)
            .unwrap();
        let neighbor = if smallest == ranges.len() - 1 {
            smallest - 1
        } else {
            smallest + 1
        };
        let first = smallest.min(neighbor);
        let last = smallest.max(neighbor);
        let range = ranges[first].start..ranges[last].end;
        ranges.splice(first..=last, [range]);
    }
    let total = ranges.len();
    let end = bounds.1;
    ranges
        .into_iter()
        .enumerate()
        .map(|(i, range)| {
            let scale = if total >= 3 {
                match i {
                    0 => s.floor,
                    1 => s.peak,
                    _ => s.tail.unwrap_or(s.floor + (s.peak - s.floor) * 0.55),
                }
            } else if total == 2 && i == 0 {
                s.floor
            } else {
                s.peak
            };
            let scale = scale
                * if emphasis(&words[range.clone()]) {
                    s.emphasis
                } else {
                    1.0
                };
            let start = timings
                .get(range.start)
                .map_or(bounds.0, |w| w.start.secs() as f32);
            let start = (start - (s.stagger * 2.5).min(0.12)).max(bounds.0 - 0.12);
            Group {
                range,
                scale,
                start: end.map_or(start, |end| start.min(end + 0.08)),
            }
        })
        .collect()
}

struct Phrase {
    words: Vec<Word>,
    start: f32,
    end: f32,
}

fn phrase(input: &CaptionInput) -> Option<Phrase> {
    let time = input.since_start;
    let active = input
        .style
        .segments
        .iter()
        .find(|s| time >= s.start && time < s.end)?;
    let mut words = Vec::new();
    for segment in &input.style.segments {
        if segment.words.is_empty() {
            words.extend(segment.text.split_whitespace().map(|text| Word {
                text: text.to_string(),
                start: segment.start,
                end: segment.end,
            }));
        } else {
            words.extend(segment.words.iter().cloned());
        }
    }
    let ranges = phrase_ranges(&words);
    let contains = |range: &&Range<usize>, time: Time| {
        time >= words[range.start].start && time < words[range.end - 1].end
    };
    let selected = ranges
        .iter()
        .find(|range| contains(range, time))
        .or_else(|| ranges.iter().find(|range| contains(range, active.start)))
        .or_else(|| ranges.first())?;
    Some(Phrase {
        start: words[selected.start].start.secs() as f32,
        end: words[selected.end - 1].end.secs() as f32,
        words: words[selected.clone()].to_vec(),
    })
}

fn phrase_ranges(words: &[Word]) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < words.len() {
        let limit = (start + 10).min(words.len());
        let mut end = limit;
        for (i, word) in words.iter().enumerate().take(limit).skip(start + 4) {
            if strong(&word.text) {
                end = i + 1;
                break;
            }
        }
        if end == limit {
            for i in start + 4..limit.saturating_sub(1) {
                if gap(words, i) >= 0.18 {
                    end = i + 1;
                    break;
                }
            }
        }
        ranges.push(start..end);
        start = end;
    }
    ranges
}

const STOP: &str = "the a an and or but so of to in on at for is are was were be been being am i you he she it we they me him her us them my your his hers its our ours their theirs this that these those with as if then too not no do does did has have had having will would shall can could should may might must about into onto over under up down out off from by who whom whose what which when where why how there here all any some many more most other another such own same also still yet";

fn pop_clean(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '\'' | '\u{2019}'))
        .collect()
}

fn pop_hero(word: &str) -> bool {
    let word = pop_clean(word);
    word.encode_utf16().count() >= 3 && !STOP.split(' ').any(|stop| stop == word)
}

fn chunks(words: &[Word]) -> Vec<Vec<usize>> {
    let mut raw = Vec::new();
    let mut current = Vec::new();
    for (i, word) in words.iter().enumerate() {
        current.push(i);
        if word.text.ends_with(['.', '!', '?', ',', ';', ':'])
            || current.len() >= 4
            || gap(words, i) >= 0.32
            || i + 1 == words.len()
        {
            raw.push(std::mem::take(&mut current));
        }
    }
    let mut out = Vec::new();
    let mut carry = Vec::new();
    for chunk in raw {
        carry.extend(chunk);
        let mut chunk = std::mem::take(&mut carry);
        if let Some(hero) = chunk.iter().rposition(|&i| pop_hero(&words[i].text)) {
            carry = chunk.split_off(hero + 1);
        }
        if !chunk.is_empty() {
            out.push(chunk);
        }
    }
    if !carry.is_empty() {
        out.push(carry);
    }
    out
}

fn hash(text: &str) -> u32 {
    text.encode_utf16().fold(2_166_136_261, |h, c| {
        (h ^ u32::from(c)).wrapping_mul(16_777_619)
    })
}

struct Line {
    shaped: Shaped,
    color: Rgba,
    size: f32,
    start: f32,
    ascent: f32,
    descent: f32,
    left: f32,
    ink_width: f32,
}

fn line(
    painter: &mut CaptionPainter,
    text: String,
    font: &Font,
    size: f32,
    color: Rgba,
    start: f32,
) -> Line {
    let (mut shaped, _) = painter.shape_runs(&[Run::new(&text, color, 1.0, 0.0)], font, size);
    let mut shaped = shaped.remove(0);
    let (mut left, mut right, mut top, mut bottom) = (
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
    );
    shaped.buffer.draw(
        &mut painter.font_system,
        &mut painter.swash,
        Color::rgb(255, 255, 255),
        |x, y, w, h, color| {
            if color.a() > 0 {
                left = left.min(x as f32);
                right = right.max((x + w as i32) as f32);
                top = top.min(y as f32);
                bottom = bottom.max((y + h as i32) as f32);
            }
        },
    );
    let (ascent, descent, left, ink_width) = if left.is_finite() {
        (
            shaped.line_y - top,
            bottom - shaped.line_y,
            left,
            right - left,
        )
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };
    Line {
        shaped,
        color,
        size,
        start,
        ascent,
        descent,
        left,
        ink_width,
    }
}

fn color(p: &mut Paint<'_>, rgb: [u8; 3], alpha: f32) {
    p.set_color_rgba8(
        rgb[0],
        rgb[1],
        rgb[2],
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    );
}

fn line_background(
    pixmap: &mut Pixmap,
    preset_id: &str,
    index: usize,
    width: f32,
    size: f32,
    center: (f32, f32),
    m: f32,
) {
    let id = editorial::preset_name(preset_id).unwrap_or(preset_id);
    let cutout = id == "scrapbook-cutout";
    if !cutout && id != "neo-brutal" {
        return;
    }
    let rgb = if is_editorial_preset(preset_id) {
        let base = if cutout { hex(0xF7F4EF) } else { hex(0xC4CAD2) };
        [base, hex(0xEFB268), base][index % 3]
    } else if cutout {
        [hex(0xF4EDDD), hex(0xFF755D), hex(0xF4EDDD)][index % 3]
    } else {
        [hex(0xF3F1E9), hex(0xC9FF55), hex(0xF3F1E9)][index % 3]
    };
    let px = size * if cutout { 0.16 } else { 0.13 };
    let py = size * if cutout { 0.07 } else { 0.13 };
    let (w, h) = (width + 2.0 * px, size + 2.0 * py);
    let Some(path) = box_path(w, h, if cutout { 2.0 * m } else { 0.0 }) else {
        return;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    let tr = Transform::from_translate(center.0 - w / 2.0, center.1 - h / 2.0);
    color(&mut paint, [0x11; 3], if cutout { 0.32 } else { 1.0 });
    if cutout {
        color(&mut paint, [0; 3], 0.32);
    }
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        tr.post_translate(
            if cutout { 5.0 * m } else { 7.0 * m },
            if cutout { 6.0 * m } else { 7.0 * m },
        ),
        None,
    );
    color(&mut paint, rgb, 1.0);
    pixmap.fill_path(&path, &paint, FillRule::Winding, tr, None);
    if !cutout {
        color(&mut paint, [0x11; 3], 1.0);
        pixmap.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: 4.0 * m,
                ..Stroke::default()
            },
            tr,
            None,
        );
    }
}

fn glyph_layer(
    painter: &mut CaptionPainter,
    pixmap: &mut Pixmap,
    line: &mut Line,
    baseline: (f32, f32),
    setup: &Setup,
    decoration_origin: Option<(f32, f32)>,
) {
    let mut glyphs = Glyphs::new(pixmap.width() as usize, pixmap.height() as usize, setup.stroke.is_some() && line.color.1 < 1.0);
    painter.draw_run(
        &mut glyphs,
        &mut line.shaped.buffer,
        line.color,
        (
            baseline.0.round() as i32,
            (baseline.1 - line.shaped.line_y).round() as i32,
        ),
        1.0,
    );
    let stroke = setup.stroke.map(|(rgb, width)| {
        let radius = (width * line.size / setup.stroke_size / 2.0).round() as usize;
        (rgb, glyphs.stroke(radius))
    });
    if let Some(origin) = decoration_origin {
        decorate(
            &mut glyphs,
            line.color,
            origin,
            (line.shaped.width, setup.d0),
            setup.decoration.as_deref(),
            1.0,
        );
    }
    if let Some(shadow) = setup.shadow {
        let moved = shift(
            &glyphs.cov,
            glyphs.w,
            glyphs.h,
            (shadow.x * setup.m).round() as i32,
            (shadow.y * setup.m).round() as i32,
        );
        let blurred = box_blur(
            moved,
            glyphs.w,
            glyphs.h,
            ((shadow.blur * setup.m) / 2.0).round() as usize,
        );
        composite(pixmap.data_mut(), &tint(&blurred, shadow.rgb, shadow.alpha));
    }
    if let Some((rgb, grown)) = stroke {
        composite(pixmap.data_mut(), &tint(&grown, rgb, 1.0));
    }
    composite(pixmap.data_mut(), &glyphs.fill);
}

fn place_line(
    out: &mut Pixmap,
    layer: &Pixmap,
    center: (f32, f32),
    rotation: f32,
    scale: f32,
    opacity: f32,
) {
    let transform = Transform::from_translate(-center.0, -center.1)
        .post_scale(scale, scale)
        .post_rotate(rotation)
        .post_translate(center.0, center.1);
    out.draw_pixmap(
        0,
        0,
        layer.as_ref(),
        &PixmapPaint {
            opacity,
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        },
        transform,
        None,
    );
}

fn frame(out: &mut Pixmap, input: &CaptionInput, d: f32, width: f32, height: f32) {
    let active = input
        .style
        .segments
        .iter()
        .find(|s| input.since_start >= s.start && input.since_start < s.end);
    let start = active.map_or_else(
        || input.words.first().map_or(0.0, |w| w.start.secs() as f32),
        |s| {
            s.words
                .first()
                .map_or(s.start.secs() as f32, |w| w.start.secs() as f32)
        },
    );
    let p = ease_out_cubic((input.since_start.secs() as f32 - start) / 0.48);
    if p <= 0.0 {
        return;
    }
    let (cx, cy) = (out.width() as f32 / 2.0, out.height() as f32 / 2.0);
    let (rx, ry) = (
        (width / 2.0 + 0.12 * d).max(1.0),
        (height / 2.0 + 0.08 * d).max(1.0),
    );
    let begin = if p >= 0.999 {
        0.0
    } else {
        -std::f32::consts::FRAC_PI_2
    };
    let end = if p >= 0.999 {
        std::f32::consts::TAU
    } else {
        begin + std::f32::consts::TAU * p
    };
    let rotation = 5.0_f32.to_radians();
    let mut path = PathBuilder::new();
    let steps = ((end - begin) * rx.max(ry) / 2.0).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let theta = begin + (end - begin) * i as f32 / steps as f32;
        let (x, y) = (rx * theta.cos(), ry * theta.sin());
        let (x, y) = (
            cx + x * rotation.cos() - y * rotation.sin(),
            cy + x * rotation.sin() + y * rotation.cos(),
        );
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    if let Some(path) = path.finish() {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        color(&mut paint, hex(if is_editorial_preset(&input.style.preset) { 0xEFB268 } else { 0xFF5A4A }), 1.0);
        out.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: (7.0 * d / 118.0).max(1.0),
                line_cap: LineCap::Round,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub(super) fn render(
    painter: &mut CaptionPainter,
    input: &CaptionInput,
    preset: &Preset,
    canvas_w: u32,
    canvas_h: u32,
    foreground: bool,
) -> Option<CaptionRaster> {
    let setup = painter.setup(input, preset, canvas_w, canvas_h, None)?;
    let (d, m) = (setup.d0, setup.m);
    let text_color = setup.runs.first()?.color;
    if preset.id == "word-pop" {
        return render_pop(painter, input, preset, &setup, text_color);
    }
    let s = stack(preset.id);
    let phrase = if input.style.segments.is_empty() {
        None
    } else {
        Some(phrase(input)?)
    };
    let timings = phrase.as_ref().map_or(input.words, |p| p.words.as_slice());
    let words: Vec<String> = if timings.is_empty() {
        input.text.split_whitespace().map(str::to_owned).collect()
    } else {
        timings.iter().map(|w| w.text.clone()).collect()
    };
    let bounds = phrase
        .as_ref()
        .map_or((0.0, None), |p| (p.start, Some(p.end)));
    let groups = groups(&words, timings, s, preset.id == "hero-world-wall", bounds);
    if groups.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let mut font = Font {
            family: setup.font.family,
            weight: setup.font.weight,
            italic: setup.font.italic,
            lh: setup.font.lh,
            ls: setup.font.ls,
        };
        let mut text_color = text_color;
        if preset.id == "poster-stack" && index == 1 && groups.len() > 1 {
            let ov = &input.style.overrides;
            if ov.text_color.is_none() {
                text_color = (hex(if is_editorial_preset(&input.style.preset) { 0xEFB268 } else { 0xFF7058 }), 1.0);
            }
            if ov.font_family.is_none() {
                font.family = "Playfair Display";
            }
            if ov.font_weight.is_none() {
                font.weight = 800;
            }
            if ov.italic.is_none() {
                font.italic = true;
            }
        }
        lines.push(line(
            painter,
            cased(&words[group.range.clone()].join(" "), preset.case),
            &font,
            d * group.scale,
            text_color,
            group.start,
        ));
    }
    let width = lines
        .iter()
        .map(|l| if s.ink { l.ink_width } else { l.shaped.width })
        .fold(1.0, f32::max);
    let height = (lines
        .iter()
        .map(|l| {
            if s.ink {
                l.ascent + l.descent
            } else {
                l.size * setup.font.lh
            }
        })
        .sum::<f32>()
        + s.gap * m * (lines.len() - 1) as f32)
        .max(1.0);
    let (w, h) = (
        (width + 1.2 * d).ceil() as u32,
        (height + 0.7 * d).ceil() as u32,
    );
    let mut out = Pixmap::new(w, h)?;
    if !foreground && let Some((rgb, alpha)) = setup.box_ {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        color(&mut paint, rgb, alpha);
        out.fill_path(
            &box_path(w as f32, h as f32, 6.0 * m)?,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if preset.id == "marker-circle" {
        frame(&mut out, input, d, width, height);
    }
    let mut y = 0.35 * d;
    let hero_index = if lines.len() >= 3 { 1 } else { lines.len() - 1 };
    let mut font_px = f32::INFINITY;
    for (i, line) in lines.iter_mut().enumerate() {
        let line_height = if s.ink {
            line.ascent + line.descent
        } else {
            line.size * setup.font.lh
        };
        let mid = if s.ink {
            y + line.ascent
        } else {
            y + line_height / 2.0
        };
        y += line_height + s.gap * m;
        if foreground && i == hero_index {
            continue;
        }
        let start =
            line.start + s.stagger * i as f32 + if i % 2 == 1 { s.stagger * 0.4 } else { 0.0 };
        let p = ease_out_cubic((input.since_start.secs() as f32 - start) / s.reveal);
        if p <= 0.0 {
            continue;
        }
        font_px = font_px.min(line.size);
        let slide = s.slide * m * (1.0 - p);
        let (dx, dy) = match s.direction {
            "up" => (0.0, -slide),
            "left" => (-slide, 0.0),
            _ => (slide, 0.0),
        };
        let ink_width = if s.ink {
            line.ink_width
        } else {
            line.shaped.width
        };
        let alignment = if preset.id == "hero-world-wall" {
            i % 3
        } else {
            0
        };
        let align = match alignment {
            1 => (width - ink_width) / 2.0,
            2 => width - ink_width,
            _ => 0.0,
        };
        let x = 0.6 * d + align + if s.ink { -line.left } else { 0.0 } + dx;
        let center = (x + line.shaped.width / 2.0, mid + dy);
        let mut layer = Pixmap::new(w, h)?;
        line_background(
            &mut layer,
            &input.style.preset,
            i,
            line.shaped.width,
            line.size,
            center,
            m,
        );
        let baseline = if s.ink {
            center.1
        } else {
            center.1 + CAP_HEIGHT * line.size / 2.0
        };
        glyph_layer(
            painter,
            &mut layer,
            line,
            (x, baseline),
            &setup,
            Some((x, center.1)),
        );
        let rotation = if preset.id == "scrapbook-cutout" {
            [-4.0, 3.0, -2.0][i % 3]
        } else {
            0.0
        };
        place_line(&mut out, &layer, center, rotation, 1.0, p);
    }
    Some(CaptionRaster {
        width: w,
        height: h,
        font_px: font_px.is_finite().then_some(font_px),
        rgba: out.take(),
    })
}

fn render_pop(
    painter: &mut CaptionPainter,
    input: &CaptionInput,
    preset: &Preset,
    setup: &Setup,
    text_color: Rgba,
) -> Option<CaptionRaster> {
    let time = input.since_start.secs() as f32;
    let chunks = chunks(input.words);
    let (_, chunk) = chunks.iter().enumerate().find(|(i, chunk)| {
        time >= input.words[chunk[0]].start.secs() as f32 - 0.06
            && chunks
                .get(i + 1)
                .is_none_or(|next| time < input.words[next[0]].start.secs() as f32)
    })?;
    let all_small = chunk.iter().all(|&i| !pop_hero(&input.words[i].text));
    let hero = chunk
        .iter()
        .rposition(|&i| pop_hero(&input.words[i].text))
        .unwrap_or(0);
    let text = chunk
        .iter()
        .map(|&i| cased(&input.words[i].text, preset.case))
        .collect::<Vec<_>>()
        .join(" ");
    let layout = hash(&text) % 6;
    let below = matches!(layout, 0 | 2 | 4);
    let align = match layout {
        0 | 1 => 0,
        2 | 5 => 1,
        _ => 2,
    };
    let mut rows = Vec::new();
    if all_small {
        rows.push((chunk.as_slice(), setup.d0 * 0.5));
    } else {
        let (before, rest) = chunk.split_at(hero);
        let (big, after) = rest.split_at(1);
        if !before.is_empty() && !after.is_empty() {
            rows.extend([
                (before, setup.d0 * 0.5),
                (big, setup.d0),
                (after, setup.d0 * 0.5),
            ]);
        } else {
            let small = if before.is_empty() { after } else { before };
            if small.is_empty() {
                rows.push((big, setup.d0));
            } else if below {
                rows.extend([(small, setup.d0 * 0.5), (big, setup.d0)]);
            } else {
                rows.extend([(big, setup.d0), (small, setup.d0 * 0.5)]);
            }
        }
    }
    let mut lines = Vec::new();
    for &(words, size) in &rows {
        let text = words
            .iter()
            .map(|&i| cased(&input.words[i].text, preset.case))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(line(painter, text, &setup.font, size, text_color, 0.0));
    }
    let width = lines.iter().map(|l| l.shaped.width).fold(1.0, f32::max);
    let mut y = 0.0;
    for line in &lines {
        y += if y == 0.0 {
            line.size * 0.74
        } else {
            12.0 * setup.m + line.size * 0.74
        };
    }
    let height = (y + lines.last()?.size * 0.2).max(1.0);
    let (w, h) = (
        (width + 1.2 * setup.d0).ceil() as u32,
        (height + 0.7 * setup.d0).ceil() as u32,
    );
    let mut out = Pixmap::new(w, h)?;
    if let Some((rgb, alpha)) = setup.box_ {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        color(&mut paint, rgb, alpha);
        out.fill_path(
            &box_path(w as f32, h as f32, 6.0 * setup.m)?,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    y = 0.0;
    let mut font_px = f32::INFINITY;
    for ((words, size), row) in rows.iter().zip(&lines) {
        y += if y == 0.0 {
            size * 0.74
        } else {
            12.0 * setup.m + size * 0.74
        };
        let alignment = if *size < setup.d0 && words.len() == 1 {
            1
        } else {
            align
        };
        let mut x = 0.6 * setup.d0
            + match alignment {
                1 => (width - row.shaped.width) / 2.0,
                2 => width - row.shaped.width,
                _ => 0.0,
            };
        let space = line(painter, " ".to_string(), &setup.font, *size, text_color, 0.0)
            .shaped
            .width;
        for &i in *words {
            let word = &input.words[i];
            let mut glyph = line(
                painter,
                cased(&word.text, preset.case),
                &setup.font,
                *size,
                text_color,
                0.0,
            );
            if time >= word.start.secs() as f32 - 0.04 {
                let p = ease_out_cubic((time - word.start.secs() as f32) / 0.16);
                if p > 0.0 {
                    font_px = font_px.min(size * (0.74 + 0.26 * p));
                }
                let center = (x + glyph.shaped.width / 2.0, 0.35 * setup.d0 + y);
                let mut layer = Pixmap::new(w, h)?;
                glyph_layer(painter, &mut layer, &mut glyph, (x, center.1), setup, None);
                place_line(&mut out, &layer, center, 0.0, 0.74 + 0.26 * p, p);
            }
            x += glyph.shaped.width + space;
        }
    }
    Some(CaptionRaster {
        width: w,
        height: h,
        font_px: font_px.is_finite().then_some(font_px),
        rgba: out.take(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Word> {
        text.split_whitespace()
            .enumerate()
            .map(|(i, text)| Word {
                text: text.into(),
                start: Time::from_secs_ms(i as f64 * 0.2),
                end: Time::from_secs_ms((i + 1) as f64 * 0.2),
            })
            .collect()
    }

    #[test]
    fn stacked_grouping_uses_source_break_scoring_and_hero() {
        let words = words("one two, three four five! six seven eight");
        let text: Vec<_> = words.iter().map(|w| w.text.clone()).collect();
        assert_eq!(boundaries(&text, &words), [2, 5]);
        let grouped = groups(&text, &words, stack("stacked-emphasis"), false, (0.0, None));
        assert_eq!(
            grouped.iter().map(|g| g.range.clone()).collect::<Vec<_>>(),
            [0..2, 2..5, 5..8]
        );
        assert!((grouped[0].scale - 0.72).abs() < 1e-6);
        assert!((grouped[1].scale - 1.32).abs() < 1e-6);
        assert!((grouped[2].scale - 1.05).abs() < 1e-6);
        assert!((grouped[1].start - 0.35).abs() < 1e-6);
        let text = ["first", "tiny", "longestword", "last"].map(str::to_owned);
        let grouped = groups(&text, &[], stack("hero-world-wall"), true, (0.0, None));
        assert_eq!(
            grouped.iter().map(|g| g.range.clone()).collect::<Vec<_>>(),
            [0..2, 2..3, 3..4]
        );
        assert_eq!(
            grouped.iter().map(|g| g.scale).collect::<Vec<_>>(),
            [0.48, 2.1, 0.48]
        );
    }

    #[test]
    fn word_pop_carries_stop_words_and_hashes_utf16() {
        let words = words("build a future in the bright world now");
        assert_eq!(chunks(&words), [vec![0, 1, 2], vec![3, 4, 5, 6, 7]]);
        assert_eq!(hash("hello world"), 3_582_672_807);
        assert!(!pop_hero("THE!"));
        assert!(pop_hero("future!"));
    }

    fn style(preset: &str) -> CaptionStyle {
        CaptionStyle {
            preset: preset.into(),
            position: None,
            transform: None,
            opacity: 1.0,
            highlight: "#FFFFFF".into(),
            overrides: Default::default(),
            segments: Vec::new(),
        }
    }

    #[test]
    fn regression_stacked_segment_selects_the_current_phrase_window() {
        let text = "one two three four five six seven eight nine ten eleven twelve";
        let words = words(text);
        let mut style = style("stacked-emphasis");
        style.segments.push(plastic_core::model::CaptionSegment {
            text: text.into(),
            start: Time::ZERO,
            end: Time::from_millis(2400),
            words: words.clone(),
        });
        let input = CaptionInput {
            text,
            words: &words,
            style: &style,
            since_start: Time::from_millis(2300),
            project_height: 1080,
        };
        assert_eq!(phrase_ranges(&words), [0..10, 10..12]);
        let selected = phrase(&input).unwrap();
        assert_eq!(
            selected
                .words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>(),
            ["eleven", "twelve"]
        );
        let frame = CaptionPainter::new().paint(&input, 1920, 1080).unwrap();
        assert_eq!(
            frame.raster.height, 114,
            "stacked drew the complete transcript instead of its active phrase"
        );
    }

    #[test]
    fn word_pop_layout_matches_source_baseline_spacing() {
        let words = words("the future");
        let style = style("word-pop");
        let input = CaptionInput {
            text: "the future",
            words: &words,
            style: &style,
            since_start: Time::from_millis(1000),
            project_height: 1080,
        };
        let frame = CaptionPainter::new().paint(&input, 1920, 1080).unwrap();
        assert_eq!(frame.raster.height, 181);
    }
}

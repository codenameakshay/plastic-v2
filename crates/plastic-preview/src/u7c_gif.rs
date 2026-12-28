use super::*;
use crate::{chrome::flex_row, panels::button, theme as t};
use plastic_core::model::Content;
use plastic_core::time::{FLICKS_PER_SEC, Time};
use plastic_render::export::{ExportOptions, GIF_PALETTES, GIF_RATES, GifDither, GifOptions};

pub(crate) const MAX_SPAN: Time = Time(30 * FLICKS_PER_SEC);
const PREVIEWS: usize = 8;
pub(crate) const SIZES: [u32; 2] = [480, 720];
pub(crate) const DITHERS: [(&str, GifDither); 3] = [
    ("None", GifDither::None),
    ("Floyd-Steinberg", GifDither::FloydSteinberg),
    ("Atkinson", GifDither::Atkinson),
];

#[derive(Clone, Copy)]
pub(crate) struct GifSettings {
    range: Option<(Time, Time)>,
    size: usize,
    rate: usize,
    palette: usize,
    dither: usize,
    drag: Option<RangeDrag>,
}

#[derive(Clone, Copy)]
enum RangeEdge { Start, Window, End }

#[derive(Clone, Copy)]
struct RangeDrag {
    edge: RangeEdge,
    anchor: f32,
    width: f32,
    range: (Time, Time),
}

fn drag_range(
    (start, end): (Time, Time), edge: RangeEdge, delta: Time, duration: Time, min: Time,
) -> (Time, Time) {
    let shift = |time: Time| Time(time.0.saturating_add(delta.0));
    let min = min.min(end - start);
    match edge {
        RangeEdge::Start => (shift(start).clamp((end - MAX_SPAN).max(Time::ZERO), end - min), end),
        RangeEdge::End => (start, shift(end).clamp(start + min, Time(start.0.saturating_add(MAX_SPAN.0)).min(duration))),
        RangeEdge::Window => {
            let span = end - start;
            let next = shift(start).clamp(Time::ZERO, duration - span);
            (next, next + span)
        }
    }
}

impl Default for GifSettings {
    fn default() -> Self {
        Self {
            range: None,
            size: 0,
            rate: 1,
            palette: 2,
            dither: 1,
            drag: None,
        }
    }
}

impl GifSettings {
    pub(crate) fn summary(&self, canvas: &plastic_core::model::Canvas, duration: Time) -> String {
        let (w, h) = self.size(canvas.width, canvas.height);
        let fps = GIF_RATES[self.rate];
        let (from, to) = self.range(duration);
        let timecode = crate::chrome::timecode_secs;
        format!("GIF · {w} × {h} · {fps} fps · {}–{}", timecode(from.secs()), timecode(to.secs()))
    }

    pub(crate) fn with_choices(range: Option<(Time, Time)>, size: usize, rate: usize, palette: usize, dither: usize) -> Self {
        Self { range, size, rate, palette, dither, drag: None }
    }

    pub(crate) fn range(&self, duration: Time) -> (Time, Time) {
        self.range
            .map_or((Time::ZERO, duration.min(MAX_SPAN)), |(from, to)| {
                if from < duration { (from, to.min(duration)) }
                else { ((duration - (to - from)).max(Time::ZERO), duration) }
            })
    }

    pub(crate) fn set_range(&mut self, text: &str, duration: Time) -> Result<()> {
        let parse = |value: &str| {
            value
                .trim()
                .parse()
                .ok()
                .and_then(Time::try_from_secs)
                .context("Enter start and end in seconds, separated by a comma.")
        };
        let (start, end) = text
            .split_once(',')
            .context("Separate start and end with a comma.")?;
        let (from, to) = (parse(start)?, parse(end)?);
        anyhow::ensure!(
            from >= Time::ZERO && to <= duration && from < to,
            "Enter a nonempty range within 0 to {} seconds.",
            duration.secs()
        );
        anyhow::ensure!(
            to - from <= MAX_SPAN,
            "The GIF range cannot exceed 30 seconds."
        );
        self.range = Some((from, to));
        Ok(())
    }

    pub(crate) fn cycle_size(&mut self) {
        self.size = (self.size + 1) % SIZES.len();
    }

    pub(crate) fn cycle_rate(&mut self) {
        self.rate = (self.rate + 1) % GIF_RATES.len();
    }

    fn cycle_palette(&mut self) {
        self.palette = (self.palette + 1) % GIF_PALETTES.len();
    }

    fn cycle_dither(&mut self) {
        self.dither = (self.dither + 1) % DITHERS.len();
    }

    pub(crate) fn size(&self, width: u32, height: u32) -> (u32, u32) {
        let short = SIZES[self.size];
        let other = |long: u32, old_short: u32| {
            ((f64::from(long) * f64::from(short) / f64::from(old_short) / 2.).round() as u32)
                .saturating_mul(2)
        };
        if width >= height {
            (other(width, height), short)
        } else {
            (short, other(height, width))
        }
    }

    pub(crate) fn configure(
        self,
        project: &Project,
        opts: &mut ExportOptions,
    ) -> Result<GifOptions> {
        let (from, to) = self.range(project.duration());
        anyhow::ensure!(to > from, "Choose a nonempty GIF time range.");
        let fps = GIF_RATES[self.rate];
        let grid = from.frame_ceil(fps);
        let first = grid - u64::from(Time::of_frame(grid, fps) > from);
        opts.frames = Some(first..first + plastic_core::plan::frames_before(to - from, fps));
        opts.fps = Some(fps);
        opts.size = Some(self.size(project.canvas.width, project.canvas.height));
        Ok(GifOptions {
            colors: GIF_PALETTES[self.palette],
            dither: DITHERS[self.dither].1,
            phase: from - Time::of_frame(first, fps),
        })
    }
}

/// The media that a range strip shows at one moment, with the time in its source.
pub(crate) fn strip_sample(project: &Project, at: Time) -> Option<(&str, Option<Time>)> {
    project.tracks.iter().filter(|track| track.visible)
        .flat_map(|track| &track.items).filter(|item| !item.hidden && item.start <= at && at < item.end)
        .find_map(|item| match &item.content {
            Content::Video { media, src_in, speed, .. } => Some((media.as_str(),
                Some(plastic_core::motion::source_time(*speed, *src_in, item.start, item.end, at)))),
            Content::Image { media, .. } => Some((media.as_str(), None)),
            _ => None,
        })
}

impl Preview {
    fn gif_sample(&self, index: usize) -> Option<(&str, Option<Time>)> {
        let duration = self.project.duration();
        let at = Time::try_from_secs(duration.secs() * (index as f64 + 0.5) / PREVIEWS as f64)?;
        self.export_strip_sample(at)
    }

    pub(super) fn export_strip_sample(&self, at: Time) -> Option<(&str, Option<Time>)> {
        strip_sample(&self.project, at)
    }

    pub(super) fn gif_thumbnail_keys(&self) -> impl Iterator<Item = crate::browser::CutThumbKey> + '_ {
        (0..PREVIEWS).filter_map(|index| {
            let (media, time) = self.gif_sample(index)?;
            self.video_thumb_key(media, time?)
        })
    }

    fn gif_range_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui::{ObjectFit, relative, rgba};
        let duration = self.project.duration();
        let (start, end) = self.export_settings.gif.range(duration);
        let fraction = move |time: Time| (time.0 as f64 / duration.0.max(1) as f64) as f32;
        let measure = &self.chrome.measured;
        let thumbs = (0..PREVIEWS).map(|index| {
            let image = self.gif_sample(index).and_then(|(media, time)| {
                time.and_then(|at| self.video_thumb_key(media, at))
                    .and_then(|key| self.video_thumb_image(&key)).or_else(|| self.asset_thumb_image(media))
            });
            div().flex_1().min_w(px(0.)).h_full().overflow_hidden()
                .when_some(image, |slot, image| slot.child(img(image).size_full().object_fit(ObjectFit::Cover)))
        });
        let handle = |name| div().relative().w(px(12.)).h_full()
            .bg(rgba(0x000000b0)).flex().items_center().justify_center()
            .child(measure.mark(name)).child(div().w(px(2.)).h(px(14.)).rounded_full().bg(rgb(t::WHITE)));
        div().id("export-gif-strip").relative().h(px(48.)).w_full().rounded(t::ui(t::XS))
            .overflow_hidden().bg(rgb(t::SUNKEN)).cursor_pointer()
            .child(measure.mark("export_gif_strip"))
            .child(flex_row().absolute().size_full().gap_0().children(thumbs))
            .child(div().absolute().left_0().top_0().h_full().w(relative(fraction(start))).bg(rgba(0x00000099)))
            .child(div().absolute().right_0().top_0().h_full().w(relative(1. - fraction(end))).bg(rgba(0x00000099)))
            .child(div().absolute().top_0().left(relative(fraction(start))).h_full()
                .w(relative(fraction(end - start))).min_w(px(2.)).border_1().border_color(rgb(t::WHITE)))
            .child(div().absolute().top_0().left(relative(fraction(start))).h_full().child(handle("export_gif_start")))
            .child(div().absolute().top_0().right(relative(1. - fraction(end))).h_full().child(handle("export_gif_end")))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                let Some(bounds) = this.chrome.measured.bounds("export_gif_strip") else { return };
                let width = f32::from(bounds.size.width);
                if width <= 0. || duration <= Time::ZERO { return; }
                let x = f32::from(ev.position.x - bounds.origin.x);
                let left = fraction(start) * width;
                let right = fraction(end) * width;
                let a = (x - left).abs();
                let b = (x - right).abs();
                let edge = if x > left && x < right && right - left < 15. { RangeEdge::Window }
                    else if a <= b && a < 12. { RangeEdge::Start }
                    else if b < 12. { RangeEdge::End }
                    else { RangeEdge::Window };
                let range = if matches!(edge, RangeEdge::Window) && (x < left || x > right) {
                    let delta = Time::try_from_secs(duration.secs() * f64::from((x - (right + left) * 0.5) / width));
                    drag_range((start, end), edge, delta.unwrap_or_default(), duration, Time::ZERO)
                } else { (start, end) };
                this.export_settings.gif.range = Some(range);
                this.export_settings.gif.drag = Some(RangeDrag { edge, anchor: f32::from(ev.position.x), width, range });
                cx.notify();
            }))
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                let gif = &mut this.export_settings.gif;
                let Some(drag) = gif.drag else { return };
                if ev.pressed_button != Some(MouseButton::Left) { gif.drag = None; return; }
                let ratio = f64::from((f32::from(ev.position.x) - drag.anchor) / drag.width);
                let delta = Time::try_from_secs(duration.secs() * ratio).unwrap_or_default();
                gif.range = Some(drag_range(drag.range, drag.edge, delta, duration, Time::of_frame(1, GIF_RATES[gif.rate])));
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.export_settings.gif.drag = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.export_settings.gif.drag = None))
    }

    pub(crate) fn gif_export_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let gif = &self.export_settings.gif;
        let (start, end) = gif.range(self.project.duration());
        let (w, h) = gif.size(self.project.canvas.width, self.project.canvas.height);
        let measure = &self.chrome.measured;
        div()
            .flex()
            .flex_col()
            .gap(px(t::SM))
            .child(flex_row().w_full().justify_between().text_size(t::ui(t::META))
                .child("Time range").child(div().text_color(rgb(t::SECONDARY)).child("Max 30s")))
            .child(self.gif_range_strip(cx))
            .child(
                measure
                    .target(
                        t::keyboard_button(button(
                            "export-gif-range",
                            format!("{}–{} ›", crate::chrome::timecode_secs(start.secs()), crate::chrome::timecode_secs(end.secs())),
                        ).font_family(self.chrome.fonts.mono.clone())),
                        "export_gif_range",
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        let (start, end) = this.export_settings.gif.range(this.project.duration());
                        this.ask(
                            "GIF start, end (seconds)",
                            &format!("{}, {}", start.secs(), end.secs()),
                            String::new(),
                            DialogEdit::GifRange,
                        );
                        window.focus(&this.focus);
                        cx.notify();
                    })),
            )
            .child(
                flex_row()
                    .flex_wrap()
                    .child(
                        measure
                            .target(
                                t::keyboard_button(button(
                                    "export-gif-size",
                                    format!("Size: {w}×{h} ›"),
                                )),
                                "export_gif_size",
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.export_settings.gif.cycle_size();
                                cx.notify();
                            })),
                    )
                    .child(
                        measure
                            .target(
                                t::keyboard_button(button(
                                    "export-gif-rate",
                                    format!("{} fps ›", GIF_RATES[gif.rate]),
                                )),
                                "export_gif_rate",
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.export_settings.gif.cycle_rate();
                                cx.notify();
                            })),
                    )
                    .child(
                        measure
                            .target(
                                t::keyboard_button(button(
                                    "export-gif-colors",
                                    format!("{} colors ›", GIF_PALETTES[gif.palette]),
                                )),
                                "export_gif_colors",
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.export_settings.gif.cycle_palette();
                                cx.notify();
                            })),
                    )
                    .child(
                        measure
                            .target(
                                t::keyboard_button(button(
                                    "export-gif-dither",
                                    format!("Dithering: {} ›", DITHERS[gif.dither].0),
                                )),
                                "export_gif_dither",
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.export_settings.gif.cycle_dither();
                                cx.notify();
                            })),
                    ),
            )
    }
}

#[cfg(test)]
#[path = "u7c_gif_tests.rs"]
mod tests;

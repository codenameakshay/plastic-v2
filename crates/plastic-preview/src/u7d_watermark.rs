use super::*;
use crate::{chrome::flex_row, panels::button, theme as t};
use plastic_render::export::Watermark;

#[derive(Default)]
pub(crate) struct Comparison {
    images: Option<[Arc<RenderImage>; 2]>,
}

impl Comparison {
    pub(crate) fn sample(&mut self, source: Option<&RenderImage>) {
        if self.images.is_none() {
            self.images = source.and_then(comparison_images);
        }
    }

    pub(crate) fn clear(&mut self, window: &mut Window) {
        if let Some(images) = self.images.take() {
            for image in images {
                let _ = window.drop_image(image);
            }
        }
    }
}

fn comparison_images(source: &RenderImage) -> Option<[Arc<RenderImage>; 2]> {
    let rgba = to_bgra(source.as_bytes(0)?);
    let size = source.size(0);
    let (w, h) = (size.width.0 as u32, size.height.0 as u32);
    let (crop_w, crop_h) = (w.min(320), h.min(128));
    let corner = |pixels: &[u8]| {
        let pixels = pixels.as_chunks::<4>().0;
        let bgra = image::RgbaImage::from_fn(crop_w, crop_h, |x, y| {
            let offset = (y + h - crop_h) as usize * w as usize + (x + w - crop_w) as usize;
            let [r, g, b, a] = pixels[offset];
            image::Rgba([b, g, r, a])
        });
        Arc::new(RenderImage::new([image::Frame::new(bgra)]))
    };
    // Compare the same picture at the first corner with the watermark fully visible.
    let mut render = Watermark::new(w, h);
    Some([corner(&rgba), corner(render.apply(&rgba, 3.0))])
}

impl panels::ExportSettings {
    fn toggle_watermark(&mut self) {
        self.keep_watermark = !self.keep_watermark;
    }
}

impl Preview {
    pub(crate) fn export_watermark_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let measure = &self.chrome.measured;
        let keep = self.export_settings.keep_watermark;
        let mut controls = div().flex().flex_col().gap(px(t::SM))
            .child(measure.target(t::keyboard_button(button("export-watermark",
                if keep { "Keep watermark: On" } else { "Keep watermark: Off" })), "export_watermark")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.export_settings.toggle_watermark();
                    cx.notify();
                })));
        if let Some([clean, marked]) = &self.watermark_comparison.images {
            let tile = |label, frame: &Arc<RenderImage>| {
                div().flex().flex_col().flex_1().min_w(px(0.)).gap(px(t::XS))
                    .child(img(frame.clone()).w_full().h(px(54.)).rounded(px(t::XS)))
                    .child(label)
            };
            controls = controls.child(flex_row().items_start().text_size(px(t::META))
                .text_color(rgb(t::SECONDARY))
                .child(tile("Clean", clean)).child(tile("With watermark", marked)))
                .child(div().text_size(px(t::META)).text_color(rgb(t::SECONDARY))
                    .child("Corner detail. The watermark fades and moves during export."));
        } else {
            controls = controls.child(div().text_size(px(t::META)).text_color(rgb(t::SECONDARY))
                .child("The comparison needs a rendered preview frame."));
        }
        controls
    }
}

#[cfg(test)]
#[path = "u7d_watermark_tests.rs"]
mod tests;

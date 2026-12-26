use super::*;
use crate::theme as t;
use gpui::{AnyElement, Bounds, Pixels, point, size};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

pub(crate) const ZOOMS: [(&str, Option<f32>); 4] = [("Fit", None), ("50%", Some(0.5)), ("100%", Some(1.)), ("200%", Some(2.))];
const GUIDE: u32 = 0xffffff40;
const DOCK_W: f32 = 264.;

#[derive(Default)]
pub(crate) struct Viewer {
    pub guides: bool,
    pub scopes: bool,
    pub(crate) zoom: Option<f32>,
    pub(crate) pan: (f32, f32),
    zoom_open: bool,
    /// How far the picture may be panned either way, set while the stage is laid out.
    reach: Rc<Cell<(f32, f32)>>,
}

impl Viewer {
    pub(crate) fn proof(&self) -> Value {
        json!({"guides": self.guides, "scopes": self.scopes, "zoom": self.zoom, "pan": self.pan})
    }

    pub(crate) fn reach(&self) -> Rc<Cell<(f32, f32)>> {
        self.reach.clone()
    }

    /// Moves the picture by a scroll delta; true when it moved.
    pub(crate) fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        let (rx, ry) = self.reach.get();
        let next = ((self.pan.0 + dx).clamp(-rx, rx), (self.pan.1 + dy).clamp(-ry, ry));
        self.zoom.is_some() && std::mem::replace(&mut self.pan, next) != next
    }
}

/// The picture's bounds at `zoom` (a fraction of canvas pixels; `None` fits), panned from the centre of
/// `fit` and kept covering `area`, with how far it may pan each way.
pub(crate) fn zoomed_stage(
    fit: Bounds<Pixels>, area: (f32, f32), raster: (u32, u32), zoom: Option<f32>, pan: (f32, f32),
) -> (Bounds<Pixels>, (f32, f32)) {
    let Some(zoom) = zoom else { return (fit, (0., 0.)) };
    let (w, h) = (raster.0 as f32 * zoom, raster.1 as f32 * zoom);
    let reach = (((w - area.0) / 2.).max(0.), ((h - area.1) / 2.).max(0.));
    let (cx, cy) = (f32::from(fit.origin.x + fit.size.width / 2.), f32::from(fit.origin.y + fit.size.height / 2.));
    let center = (cx + pan.0.clamp(-reach.0, reach.0), cy + pan.1.clamp(-reach.1, reach.1));
    (Bounds { origin: point(px(center.0 - w / 2.), px(center.1 - h / 2.)), size: size(px(w), px(h)) }, reach)
}

/// Title-safe (90%) and action-safe (93%) frames, then the vertical and horizontal thirds as 1 px lines.
pub(crate) fn guide_boxes(stage: Bounds<Pixels>) -> [Bounds<Pixels>; 6] {
    let (x, y, w, h) = (f32::from(stage.origin.x), f32::from(stage.origin.y), f32::from(stage.size.width), f32::from(stage.size.height));
    let frame = |permille: f32| {
        let (dx, dy) = (w * permille / 1000., h * permille / 1000.);
        Bounds { origin: point(px(x + dx), px(y + dy)), size: size(px(w - 2. * dx), px(h - 2. * dy)) }
    };
    let across = |n: f32| Bounds { origin: point(px(x + w * n / 3. - 0.5), px(y)), size: size(px(1.), px(h)) };
    let down = |n: f32| Bounds { origin: point(px(x), px(y + h * n / 3. - 0.5)), size: size(px(w), px(1.)) };
    [frame(50.), frame(35.), across(1.), across(2.), down(1.), down(2.)]
}

pub(crate) fn paint_guides(window: &mut Window, stage: Bounds<Pixels>, viewer: Bounds<Pixels>) {
    let color = gpui::rgba(GUIDE);
    window.with_content_mask(Some(gpui::ContentMask { bounds: stage.intersect(&viewer) }), |window| {
        for (n, guide) in guide_boxes(stage).into_iter().enumerate() {
            window.paint_quad(if n < 2 {
                gpui::outline(guide, color, gpui::BorderStyle::default())
            } else {
                gpui::fill(guide, color)
            });
        }
    });
}

impl Preview {
    pub(crate) fn toggle_guides(&mut self) {
        self.viewer.guides = !self.viewer.guides;
    }

    pub(crate) fn toggle_scopes(&mut self) {
        self.viewer.scopes = !self.viewer.scopes;
    }

    pub(crate) fn scope_dock(&self, _window: &Window, _cx: &mut Context<Self>) -> Option<AnyElement> {
        self.viewer.scopes.then(|| {
            div().id("scope-dock").relative().flex_none().w(t::ui(DOCK_W)).h_full().flex().flex_col().gap(px(t::MD))
                .p(px(t::MD)).bg(rgb(t::SURFACE)).border_l_1().border_color(gpui::rgba(t::BORDER_STRONG))
                .child(self.chrome.measured.mark("viewer_scope_dock"))
                .child(div().text_size(t::ui(t::META)).text_color(rgb(t::SECONDARY)).child("Scopes"))
                .child(crate::inspector_control::DockedScopes(crate::inspector_control::ColorScopes {
                    image: self.image.clone(),
                    playing: self.playing.is_some(),
                    measure: self.chrome.measured.clone(),
                }))
                .into_any_element()
        })
    }

    /// The zoom button and its list, for the viewer's top bar.
    pub(crate) fn zoom_menu(&self, cx: &Context<Self>) -> AnyElement {
        use crate::chrome::text_button;
        let label = ZOOMS.iter().find(|(_, zoom)| *zoom == self.viewer.zoom).map_or("Fit", |(label, _)| label);
        let button = t::keyboard_button(text_button("viewer-zoom", format!("{label} ▾"))).tooltip(t::tip("Viewer zoom"));
        let mut menu = div().flex().flex_col().items_end().gap(px(t::XS))
            .child(self.chrome.measured.editor_action(button, "viewer_zoom", cx, |this, _, cx| {
                this.viewer.zoom_open = !this.viewer.zoom_open;
                cx.notify();
            }));
        if self.viewer.zoom_open {
            let mut choices = div().flex().flex_col().p(px(t::XS)).gap(px(t::XS)).rounded(px(t::SM)).bg(rgb(t::SUNKEN));
            for (name, zoom) in ZOOMS {
                let choice = t::keyboard_button(text_button(name, name))
                    .when(self.viewer.zoom == zoom, |b| b.bg(rgb(t::ACCENT)));
                let id = format!("viewer_zoom_{}", name.trim_end_matches('%').to_lowercase());
                choices = choices.child(self.chrome.measured.editor_action(choice, id, cx, move |this, window, cx| {
                    this.viewer.zoom = zoom;
                    this.viewer.pan = (0., 0.);
                    this.viewer.zoom_open = false;
                    window.focus(&this.focus);
                    cx.notify();
                }));
            }
            menu = menu.child(choices);
        }
        menu.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
    }

    #[test]
    fn zoomed_stage_scales_pans_and_stays_over_the_viewer() {
        let fit = bounds(100., 75., 800., 450.);
        let stage = |zoom, pan| zoomed_stage(fit, (1000., 600.), (1920, 1080), zoom, pan);
        assert_eq!(stage(None, (50., 50.)), (fit, (0., 0.)));
        assert_eq!(stage(Some(2.), (0., 0.)), (bounds(-1420., -780., 3840., 2160.), (1420., 780.)));
        assert_eq!(stage(Some(2.), (-5000., 100.)).0, bounds(-2840., -680., 3840., 2160.));
        assert_eq!(stage(Some(1.), (30., 30.)).0, bounds(-430., -210., 1920., 1080.));
        assert_eq!(stage(Some(0.5), (30., 30.)), (bounds(20., 30., 960., 540.), (0., 0.)));
    }

    #[test]
    fn panning_is_clamped_to_the_reach_and_ignored_at_fit() {
        let mut viewer = Viewer::default();
        viewer.reach.set((100., 50.));
        assert!(!viewer.pan_by(10., 10.), "Fit does not pan");
        viewer.zoom = Some(2.);
        assert!(viewer.pan_by(70., -80.));
        assert_eq!(viewer.pan, (70., -50.));
        assert!(viewer.pan_by(70., 0.));
        assert_eq!(viewer.pan, (100., -50.));
        assert!(!viewer.pan_by(5., -5.));
    }

    #[test]
    fn guides_are_the_safe_frames_then_the_thirds() {
        assert_eq!(guide_boxes(bounds(0., 0., 900., 600.)), [
            bounds(45., 30., 810., 540.),
            bounds(31.5, 21., 837., 558.),
            bounds(299.5, 0., 1., 600.),
            bounds(599.5, 0., 1., 600.),
            bounds(0., 199.5, 900., 1.),
            bounds(0., 399.5, 900., 1.),
        ]);
    }
}

//! Cached, non-interactive parts of the timeline. The playhead and edit
//! handles remain in the parent view.
use crate::theme as t;
use crate::timeline::{Density, View};
use gpui::{
    AnyView, App, Bounds, Entity, Pixels, RenderImage, Window, canvas, div, img, point, prelude::*,
    px, rgb, size,
};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    view: View,
    width: f32,
    density: Density,
}

struct ArtCache<T> {
    layout: Option<Layout>,
    entries: HashMap<String, T>,
}

impl<T> Default for ArtCache<T> {
    fn default() -> Self {
        Self {
            layout: None,
            entries: HashMap::new(),
        }
    }
}

impl<T> ArtCache<T> {
    fn layout(&mut self, layout: Layout) {
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            self.entries.clear();
        }
    }

    fn get(&mut self, id: &str, build: impl FnOnce() -> T) -> &T {
        if !self.entries.contains_key(id) {
            self.entries.insert(id.to_owned(), build());
        }
        &self.entries[id]
    }
}

#[derive(Default)]
pub struct TimelineArt {
    coverage: RefCell<ArtCache<Coverage>>,
    clips: RefCell<ArtCache<Option<ClipLayer>>>,
}

struct ClipLayer(Entity<Art>, bool);

impl TimelineArt {
    pub fn layout(&mut self, view: View, width: f32, density: Density) {
        let layout = Layout {
            view,
            width,
            density,
        };
        self.coverage.get_mut().layout(layout);
        self.clips.get_mut().layout(layout);
    }

    pub fn project_changed(&mut self) {
        self.coverage.get_mut().entries.clear();
        self.media_changed();
    }

    pub fn media_changed(&mut self) {
        self.clips.get_mut().entries.clear();
    }

    pub fn coverage(
        &self,
        track: &plastic_core::model::Track,
        view: View,
        width: f32,
        paint_height: f32,
        cx: &mut App,
    ) -> Coverage {
        self.coverage
            .borrow_mut()
            .get(&track.id, || Coverage {
                view: cx.new(|_| Art::Spans {
                    spans: crate::timeline::overview_spans(track, view, width).into(),
                    height: paint_height,
                }),
                items: Arc::new(
                    track
                        .items
                        .iter()
                        .enumerate()
                        .map(|(i, item)| (item.id.clone(), i))
                        .collect(),
                ),
            })
            .clone()
    }

    pub fn clip(
        &self,
        id: &str,
        cx: &mut App,
        build: impl FnOnce() -> ClipArt,
    ) -> Option<(AnyView, bool)> {
        self.clips
            .borrow_mut()
            .get(id, || {
                let art = build();
                let tiles = !art.tiles.is_empty();
                (tiles || !art.wave.is_empty())
                    .then(|| ClipLayer(cx.new(|_| Art::Clip(art)), tiles))
            })
            .as_ref()
            .map(|ClipLayer(entity, tiles)| (layer(entity.clone()), *tiles))
    }
}

#[derive(Clone)]
pub struct Coverage {
    view: Entity<Art>,
    pub items: Arc<HashMap<String, usize>>,
}

impl Coverage {
    pub fn layer(&self) -> AnyView {
        layer(self.view.clone())
    }
}

fn layer(entity: Entity<Art>) -> AnyView {
    AnyView::from(entity).cached(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .style()
            .clone(),
    )
}

#[derive(Default)]
pub struct ClipArt {
    pub tiles: Vec<Arc<RenderImage>>,
    pub tile_width: f32,
    pub wave: Vec<f32>,
    pub wave_band: f32,
}

pub fn wave_band(clip_height: f32, audio_only: bool) -> f32 {
    let reserved = if audio_only { t::AUDIO_LABEL_H + 5. } else { 19. };
    (clip_height - reserved - 2.).clamp(0., if audio_only { 18. } else { 12. })
}

enum Art {
    Spans {
        spans: Arc<[(f32, f32, u32)]>,
        height: f32,
    },
    Clip(ClipArt),
}

impl Render for Art {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let art = div().relative().size_full();
        match self {
            Self::Spans { spans, height } => {
                let spans = spans.clone();
                let height = *height;
                art.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds: Bounds<Pixels>, (), window, _| {
                            for &(left, right, color) in spans.iter() {
                                let origin = bounds.origin + point(px(left), px(2.));
                                window.paint_quad(gpui::fill(
                                    Bounds {
                                        origin,
                                        size: size(px(right - left), px(height)),
                                    },
                                    rgb(color),
                                ));
                            }
                        },
                    )
                    .size_full(),
                )
            }
            Self::Clip(clip) => {
                let tile = clip.tile_width;
                art.children(clip.tiles.iter().enumerate().map(|(n, image)| {
                    img(image.clone())
                        .absolute()
                        .top_0()
                        .left(px(n as f32 * tile))
                        .w(px(tile))
                        .h_full()
                        .object_fit(gpui::ObjectFit::Cover)
                }))
                .when(!clip.tiles.is_empty(), |art| {
                    art.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(2.))
                            .bg(rgb(t::VIDEO)),
                    )
                })
                .when(!clip.wave.is_empty() && clip.wave_band > 0., |art| {
                    let wave = clip.wave.clone();
                    art.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds: Bounds<Pixels>, (), window, _| {
                                for (n, level) in wave
                                    .iter()
                                    .copied()
                                    .enumerate()
                                    .filter(|(_, level)| *level > 0.)
                                {
                                    let h = (bounds.size.height * level.clamp(0., 1.))
                                        .max(px(1.)).min(bounds.size.height);
                                    let origin = bounds.origin
                                        + point(px(n as f32 * 3.), (bounds.size.height - h) / 2.);
                                    window.paint_quad(gpui::fill(
                                        Bounds {
                                            origin,
                                            size: size(px(2.), h),
                                        },
                                        rgb(t::WAVEFORM),
                                    ));
                                }
                            },
                        )
                        .absolute()
                        .left_0()
                        .bottom(px(2.))
                        .h(px(clip.wave_band))
                        .w_full(),
                    )
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_waveform_stays_below_its_label_in_both_densities() {
        for row_height in [t::ROW_H, t::AUDIO_ROW_H] {
            let clip = row_height - 3.;
            let band = wave_band(clip, true);
            assert!(band > 0.);
            assert!(clip - 2. - band >= t::AUDIO_LABEL_H + 3.);
        }
    }

    #[test]
    fn playback_reuses_prepared_art_but_view_changes_rebuild_it() {
        let mut cache = ArtCache::default();
        let fit = Layout {
            view: View::fitted(42. * 60., 600.),
            width: 600.,
            density: Density::Compact,
        };
        cache.layout(fit);
        assert_eq!(cache.get("voice", || vec![0.0, 0.8]), &[0.0, 0.8]);
        for _ in 0..600 {
            cache.layout(fit);
            assert_eq!(
                cache.get("voice", || panic!("playback must not rebuild static art")),
                &[0.0, 0.8]
            );
        }
        cache.layout(Layout {
            width: 900.,
            view: View::fitted(42. * 60., 900.),
            ..fit
        });
        assert_eq!(cache.get("voice", || vec![0.8, 0.0, 0.5]), &[0.8, 0.0, 0.5]);
    }
}

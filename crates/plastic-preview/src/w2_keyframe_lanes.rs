use super::*;
use crate::chrome::{flex_row, text_button};
use crate::icons::Icon;
use crate::theme as t;
use gpui::{AnyElement, Div, PathBuilder, Pixels, canvas, point};
use plastic_core::model::{Item, KeyProp, KeyframeTrack, Track};
use timeline::Density;

const LANE_H: f32 = 24.;

fn lanes(track: &Track) -> impl Iterator<Item = (&Item, &KeyframeTrack)> {
    track.items.iter().filter_map(|item| panels::look_of(item).map(|look| (item, look)))
        .flat_map(|(item, look)| look.keyframes.iter()
            .filter(|lane| !lane.keyframes.is_empty()).map(move |lane| (item, lane)))
}

fn lane_target(item: &Item, lane: &KeyframeTrack, frame: u64, fps: u32, next: bool) -> Option<u64> {
    let candidates = lane.keyframes.iter().filter_map(|key| {
        let at = item.start + key.time;
        (item.start <= at && at < item.end).then(|| at.frame_ceil(fps))
    });
    if next { candidates.filter(|&key| key > frame).min() }
    else { candidates.filter(|&key| key < frame).max() }
}

pub(crate) fn diamond(color: gpui::Rgba) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds: Bounds<Pixels>, (), window, _| {
        let p = bounds.origin;
        let mut path = PathBuilder::fill();
        path.move_to(p + point(px(4.), px(0.)));
        path.line_to(p + point(px(8.), px(4.)));
        path.line_to(p + point(px(4.), px(8.)));
        path.line_to(p + point(px(0.), px(4.)));
        path.close();
        if let Ok(path) = path.build() { window.paint_path(path, color); }
    }).size(px(8.))
}

impl Preview {
    pub(crate) fn keyframe_track_toggle(&self, track: &Track, row: usize, cx: &Context<Self>) -> Option<gpui::Stateful<Div>> {
        lanes(track).next()?;
        let id = track.id.clone();
        let expanded = self.chrome.expanded_keyframes.contains(&id);
        let button = t::icon_button(("track-keyframes", row), Icon::Expand,
            if expanded { "Collapse keyframe lanes" } else { "Expand keyframe lanes" }, expanded)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Some(self.chrome.measured.editor_action(button, format!("timeline_keyframe_track_{row}"), cx,
            move |this, _, cx| {
                if !this.chrome.expanded_keyframes.remove(&id) {
                    this.chrome.expanded_keyframes.insert(id.clone());
                }
                cx.notify();
            }))
    }

    pub(crate) fn has_keyframe_lanes(&self) -> bool {
        self.project.tracks.iter().any(|track| lanes(track).next().is_some())
    }

    pub(crate) fn toggle_keyframe_lanes(&mut self) {
        let expanded: std::collections::HashSet<_> = self.project.tracks.iter()
            .filter(|track| lanes(track).next().is_some()).map(|track| track.id.clone()).collect();
        if expanded.is_subset(&self.chrome.expanded_keyframes) {
            self.chrome.expanded_keyframes.clear();
        } else {
            self.chrome.expanded_keyframes = expanded;
        }
    }

    pub(crate) fn keyframe_lane_height(&self, track: &Track) -> f32 {
        if self.chrome.expanded_keyframes.contains(&track.id) {
            lanes(track).count() as f32 * LANE_H
        } else { 0. }
    }

    pub(crate) fn timeline_rows(&self, density: Density) -> impl Iterator<Item = (f32, f32)> + '_ {
        let mut extra = 0.;
        timeline::rows(&self.project, density).zip(&self.project.tracks).map(move |((top, h), track)| {
            let base = top + extra;
            extra += self.keyframe_lane_height(track);
            (base, h)
        })
    }

    pub(crate) fn timeline_full_height(&self, density: Density) -> f32 {
        timeline::height(&self.project, density)
            + self.project.tracks.iter().map(|track| self.keyframe_lane_height(track)).sum::<f32>()
    }

    pub(crate) fn timeline_row_at(&self, y: f32, density: Density) -> Option<usize> {
        if self.chrome.expanded_keyframes.is_empty() {
            return timeline::row_at(&self.project, y, density);
        }
        let y = y - timeline::RULER_H;
        self.timeline_rows(density).position(|(top, h)| y >= top && y < top + h)
    }

    fn seek_in_keyframe_lane(&mut self, id: &str, property: KeyProp, next: bool, window: &Window) {
        let Some((row, index)) = ops::find(&self.project, id) else { return };
        let track = &self.project.tracks[row];
        if !self.chrome.expanded_keyframes.contains(&track.id) { return; }
        let item = &track.items[index];
        let Some(lane) = panels::look_of(item).and_then(|look|
            look.keyframes.iter().find(|lane| lane.property == property)) else { return };
        if let Some(frame) = lane_target(item, lane, self.target, self.fps, next) {
            self.seek(frame);
            if self.chrome.fit_previous.is_none() {
                self.view.follow(self.playhead(), Self::lane_width(window));
            }
        }
    }

    pub(crate) fn render_keyframe_lanes(
        &self, track: &Track, row: usize, y: f32, width: f32, height: f32, cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !self.chrome.expanded_keyframes.contains(&track.id) { return Vec::new(); }
        lanes(track).enumerate().filter_map(|(n, (item, lane))| {
            let y = y + n as f32 * LANE_H;
            if y + LANE_H <= 0. || y >= height { return None; }
            let property = lane.property;
            let title = workflow::PROPERTIES.iter().find(|(key, _)| *key == property)?.1;
            let prefix = format!("timeline_keyframe_{row}_{n}");
            let mut header = flex_row().absolute().left_0().top_0().w(px(t::LABEL_W)).h_full()
                .px(px(t::SM)).bg(rgb(t::TRACK_HEADER))
                .child(div().flex_1().min_w(px(0.)).truncate().child(format!("{} · {title}", item.name)));
            for (next, direction, glyph) in [(false, "prev", "‹"), (true, "next", "›")] {
                let id = item.id.clone();
                let control = format!("{prefix}_{direction}");
                let button = t::keyboard_button(text_button(gpui::SharedString::from(control.clone()), glyph)).h(px(LANE_H - 2.))
                    .tooltip(t::tip(if next { "Next keyframe in this lane" } else { "Previous keyframe in this lane" }));
                if y >= 0. && y + LANE_H - 1. <= height
                    && lane_target(item, lane, self.target, self.fps, next).is_some()
                {
                    header = header.child(self.chrome.measured.editor_action(button, control, cx, move |this, window, cx| {
                        this.seek_in_keyframe_lane(&id, property, next, window);
                        cx.notify();
                    }));
                } else {
                    header = header.child(div().w(px(23.)));
                }
            }
            let mut markers = div().absolute().left(px(t::LABEL_W)).right_0().top_0().h_full().overflow_hidden();
            for key in &lane.keyframes {
                let at = item.start + key.time;
                if at < item.start || at >= item.end { continue; }
                let x = self.view.x_of(at);
                if (t::LABEL_W..width).contains(&x) {
                    let color = if at.frame_ceil(self.fps) == self.target { t::WHITE } else { t::WARNING };
                    markers = markers.child(div().absolute().left(px(x - t::LABEL_W - 4.))
                        .top(px(7.)).child(diamond(rgb(color))));
                }
            }
            let lane: Div = div().absolute().left_0().right_0().top(px(y)).h(px(LANE_H - 1.))
                .bg(rgb(t::TRACK)).text_size(px(t::META)).child(markers).child(header);
            Some(lane.into_any_element())
        }).collect()
    }
}

#[cfg(test)]
#[path = "w2_timeline_wiring_lanes.rs"]
mod tests;

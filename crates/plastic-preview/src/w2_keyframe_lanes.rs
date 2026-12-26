use super::*;
use crate::chrome::{flex_row, menu_row, menu_separator, menu_surface, text_button};
use crate::icons::Icon;
use crate::theme as t;
use gpui::{AnyElement, Div, FocusHandle, PathBuilder, Pixels, canvas, point};
use plastic_core::model::{Easing, Item, KeyProp, KeyframeTrack, Track};
use plastic_core::time::Time;
use std::collections::HashMap;
use timeline::Density;

const LANE_H: f32 = 24.;

#[derive(Clone)]
struct KeyDrag {
    item: String,
    property: KeyProp,
    original_time: Time,
    frames: i64,
    start_x: f32,
    zoom: f32,
}

#[derive(Clone)]
struct LaneMenu {
    item: String,
    property: KeyProp,
    key_time: Option<Time>,
    left: f32,
}

#[derive(Default)]
struct LaneInteraction {
    drag: Option<KeyDrag>,
    menu: Option<LaneMenu>,
    focus: HashMap<(usize, usize, usize), FocusHandle>,
}

impl gpui::Global for LaneInteraction {}

fn lanes(track: &Track) -> impl Iterator<Item = (&Item, &KeyframeTrack)> {
    track.items.iter().filter_map(|item| panels::look_of(item).map(|look| (item, look)))
        .flat_map(|(item, look)| look.keyframes.iter()
            .filter(|lane| !lane.keyframes.is_empty()).map(move |lane| (item, lane)))
}

pub(crate) fn lane_target(item: &Item, lane: &KeyframeTrack, frame: u64, fps: u32, next: bool) -> Option<u64> {
    let candidates = lane.keyframes.iter().filter_map(|key| {
        let at = item.start + key.time;
        (item.start <= at && at < item.end).then(|| at.frame_ceil(fps))
    });
    if next { candidates.filter(|&key| key > frame).min() }
    else { candidates.filter(|&key| key < frame).max() }
}

/// Computes the target whole-frame delta for a dragged key, clamping to the clip boundaries
/// and rejecting collisions with existing keys on the same property.
pub(crate) fn clamped_drag_frames(
    project: &Project,
    selection: &workflow::KeySelection,
    raw_frames: i64,
    fps: u32,
) -> Option<i64> {
    let (row, index) = ops::find(project, selection.item())?;
    if project.tracks[row].locked || fps == 0 {
        return None;
    }
    let item = &project.tracks[row].items[index];
    let step = Time::of_frame(1, fps).0;
    if step <= 0 {
        return None;
    }
    let len = item.end.0.checked_sub(item.start.0)?;
    let min_frames = -(selection.time().0 / step);
    let max_frames = (len.checked_sub(selection.time().0)?).max(0) / step;
    let candidate = raw_frames.clamp(min_frames, max_frames);
    workflow::move_key_by_frames(project, selection, candidate, fps)
        .ok()
        .map(|_| candidate)
}

/// Puts a diamond at `left` in its lane. `Measured::target` makes its element relative, so the
/// placement has to come after it, or every diamond but the first lands below the lane.
fn placed(measured: &crate::chrome::Measured, marker: gpui::Stateful<Div>, target: String, left: f32) -> gpui::Stateful<Div> {
    measured.target(marker, target).absolute().left(px(left)).top(px(3.5))
}

/// Frame on the timeline that a keyframe at `key_time` inside `item` seeks to.
fn keyframe_seek_frame(item: &Item, key_time: Time, fps: u32) -> u64 {
    (item.start + key_time).frame_ceil(fps)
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

    fn select_lane_keyframe(&mut self, id: &str, property: KeyProp, key_time: Time) {
        let Some((row, index)) = ops::find(&self.project, id) else { return };
        let frame = keyframe_seek_frame(&self.project.tracks[row].items[index], key_time, self.fps);
        self.select_item(id.to_owned(), false, false);
        self.key_cursor = Some(workflow::KeySelection::new(id.to_owned(), property, key_time));
        self.seek(frame);
    }

    fn update_key_drag(&mut self, mouse_x: f32, cx: &mut Context<Self>) {
        let Some(drag) = cx.try_global::<LaneInteraction>().and_then(|s| s.drag.clone()) else { return };
        let raw = workflow::drag_frame_delta(mouse_x - drag.start_x, drag.zoom, self.fps);
        let orig = workflow::KeySelection::new(drag.item.clone(), drag.property, drag.original_time);
        if let Some(frames) = clamped_drag_frames(&self.project, &orig, raw, self.fps) {
            if frames != drag.frames {
                if let Some(active) = cx.default_global::<LaneInteraction>().drag.as_mut() {
                    active.frames = frames;
                }
                if let Some((row, index)) = ops::find(&self.project, &drag.item) {
                    let preview_time = Time(drag.original_time.0 + Time::of_frame(1, self.fps).0 * frames);
                    let frame = keyframe_seek_frame(&self.project.tracks[row].items[index], preview_time, self.fps);
                    self.seek(frame);
                }
            }
        }
    }

    fn finish_key_drag(&mut self, commit: bool, cx: &mut Context<Self>) {
        let drag = cx.default_global::<LaneInteraction>().drag.take();
        let Some(drag) = drag else { return };
        if !commit || drag.frames == 0 {
            return;
        }
        let orig = workflow::KeySelection::new(drag.item.clone(), drag.property, drag.original_time);
        match workflow::move_key_by_frames(&self.project, &orig, drag.frames, self.fps) {
            Ok((op, moved)) => {
                self.edit_with_selection(op, true);
                self.key_cursor = Some(moved.clone());
                if let Some((row, index)) = ops::find(&self.project, moved.item()) {
                    let frame = keyframe_seek_frame(&self.project.tracks[row].items[index], moved.time(), self.fps);
                    self.seek(frame);
                }
            }
            Err(e) => self.note = Some(e.to_string()),
        }
    }

    fn key_drag_events(&self, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let mover = entity.clone();
                window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture && let Some(entity) = mover.upgrade() {
                        entity.update(cx, |this, cx| {
                            if cx.try_global::<LaneInteraction>().is_none_or(|s| s.drag.is_none()) {
                                return;
                            }
                            if ev.pressed_button == Some(MouseButton::Left) {
                                this.update_key_drag(f32::from(ev.position.x), cx);
                            } else {
                                this.finish_key_drag(true, cx);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        });
                    }
                });
                let release = entity.clone();
                window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture && ev.button == MouseButton::Left
                        && let Some(entity) = release.upgrade()
                    {
                        entity.update(cx, |this, cx| {
                            if cx.try_global::<LaneInteraction>().is_some_and(|s| s.drag.is_some()) {
                                this.update_key_drag(f32::from(ev.position.x), cx);
                                this.finish_key_drag(true, cx);
                                cx.stop_propagation();
                                cx.notify();
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .size(px(0.))
    }

    fn lane_context_menu(
        &self,
        item: &Item,
        lane: &KeyframeTrack,
        locked: bool,
        menu: &LaneMenu,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let property = lane.property;
        let all_ease_in_out = !lane.keyframes.is_empty()
            && lane.keyframes.iter().all(|k| lane.ease_from(k) == Easing::EaseInOut);
        let all_linear = !lane.keyframes.is_empty()
            && lane.keyframes.iter().all(|k| lane.ease_from(k) == Easing::Linear);
        let has_clipboard = cx.try_global::<workflow::CopiedKeyframes>().is_some();

        fn clear_menu(cx: &mut Context<Preview>) {
            cx.default_global::<LaneInteraction>().menu = None;
        }

        let easing_item = |id_key: &'static str, target: &'static str, icon: Icon, label: &'static str, active: bool, ease: Easing| {
            let item_id = item.id.clone();
            let row = menu_row(id_key, icon, label, if active { "✓" } else { "" }, false);
            if locked {
                row.opacity(0.45).cursor_default()
            } else {
                self.chrome.measured.editor_action(row, target, cx, move |this, window, cx| {
                    clear_menu(cx);
                    if let Some(op) = workflow::lane_easing_op(&this.project, &item_id, property, ease) {
                        this.edit_with_selection(op, true);
                    }
                    window.focus(&this.focus);
                    cx.notify();
                })
            }
        };

        let copy_id = item.id.clone();
        let copy_btn = self.chrome.measured.editor_action(
            menu_row("lane-menu-copy", Icon::Copy, "Copy keyframes", "", false),
            "keyframe_lane_copy",
            cx,
            move |this, window, cx| {
                clear_menu(cx);
                if let Some((r, i)) = ops::find(&this.project, &copy_id)
                    && let Some(copied) = workflow::copy_keyframes(&this.project.tracks[r].items[i], property)
                {
                    cx.set_global(copied);
                    this.note = Some("Copied keyframes.".into());
                }
                window.focus(&this.focus);
                cx.notify();
            },
        );

        let paste_id = item.id.clone();
        let paste_row = menu_row("lane-menu-paste", Icon::Download, "Paste keyframes at playhead", "", false);
        let paste_btn = if locked || !has_clipboard {
            paste_row.opacity(0.45).cursor_default()
        } else {
            self.chrome.measured.editor_action(paste_row, "keyframe_lane_paste", cx, move |this, window, cx| {
                clear_menu(cx);
                if let Some(copied) = cx.try_global::<workflow::CopiedKeyframes>().cloned()
                    && let Some(op) = workflow::paste_keyframes_op(&this.project, &paste_id, &copied, this.playhead())
                {
                    this.edit_with_selection(op, true);
                }
                window.focus(&this.focus);
                cx.notify();
            })
        };

        let delete_entry = menu.key_time.map(|key_time| {
            let del_id = item.id.clone();
            let row = menu_row("lane-menu-delete", Icon::Delete, "Delete keyframe", "⌫", true);
            if locked {
                row.opacity(0.45).cursor_default()
            } else {
                self.chrome.measured.editor_action(row, "keyframe_lane_delete", cx, move |this, window, cx| {
                    clear_menu(cx);
                    let sel = workflow::KeySelection::new(del_id.clone(), property, key_time);
                    if let Some(op) = workflow::delete_key_op(&this.project, &sel) {
                        this.edit_with_selection(op, true);
                        if this.key_cursor.as_ref() == Some(&sel) {
                            this.key_cursor = None;
                        }
                    }
                    window.focus(&this.focus);
                    cx.notify();
                })
            }
        });

        let popup = menu_surface("keyframe-lane-menu")
            .on_mouse_down_out(cx.listener(|_, _: &MouseDownEvent, _, cx| {
                clear_menu(cx);
                cx.notify();
            }))
            .child(easing_item("lane-menu-ease-in-out", "keyframe_lane_ease_in_out", Icon::Effects, "Ease in and out", all_ease_in_out, Easing::EaseInOut))
            .child(easing_item("lane-menu-linear", "keyframe_lane_linear", Icon::Snap, "Linear", all_linear, Easing::Linear))
            .child(menu_separator())
            .child(copy_btn)
            .child(paste_btn)
            .when_some(delete_entry, |surface, delete| surface.child(menu_separator()).child(delete));

        div()
            .absolute()
            .left(px(menu.left))
            .top_full()
            .size(px(0.))
            .child(
                gpui::deferred(
                    gpui::anchored()
                        .snap_to_window_with_margin(px(t::MD))
                        .child(popup),
                )
                .priority(1),
            )
    }

    pub(crate) fn render_keyframe_lanes(
        &self, track: &Track, row: usize, y: f32, width: f32, height: f32, cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !self.chrome.expanded_keyframes.contains(&track.id) { return Vec::new(); }
        let locked = track.locked;
        let active_drag = cx.try_global::<LaneInteraction>().and_then(|s| s.drag.clone());
        let active_menu = cx.try_global::<LaneInteraction>().and_then(|s| s.menu.clone());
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
            let lane_id = item.id.clone();
            let mut markers = div()
                .id(gpui::SharedString::from(format!("{prefix}_markers")))
                .absolute()
                .left(px(t::LABEL_W))
                .right_0()
                .top_0()
                .h_full()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.chrome.clip_menu = None;
                    this.chrome.gap_menu = None;
                    this.chrome.track_menu = None;
                    this.chrome.marker_menu = None;
                    this.chrome.open_choice = None;
                    let left = (f32::from(ev.position.x) - t::LABEL_W).max(0.);
                    cx.default_global::<LaneInteraction>().menu = Some(LaneMenu {
                        item: lane_id.clone(),
                        property,
                        key_time: None,
                        left,
                    });
                    cx.stop_propagation();
                    cx.notify();
                }));

            for (k, key) in lane.keyframes.iter().enumerate() {
                let dragging_this = active_drag.as_ref().filter(|d| {
                    d.item == item.id && d.property == property && d.original_time == key.time
                });
                let shown_time = match dragging_this {
                    Some(drag) => Time(key.time.0 + Time::of_frame(1, self.fps).0 * drag.frames),
                    None => key.time,
                };
                let at = item.start + shown_time;
                if at < item.start || at > item.end { continue; }
                let x = self.view.x_of(at);
                if !(t::LABEL_W..width).contains(&x) { continue; }

                let selected = self.key_cursor.as_ref().is_some_and(|c| c.matches(&item.id, property, key.time));
                let color = if selected || dragging_this.is_some() {
                    t::SELECTION
                } else if at.frame_ceil(self.fps) == self.target {
                    t::WHITE
                } else {
                    t::WARNING
                };

                let focus_handle = if let Some(handle) = cx
                    .try_global::<LaneInteraction>()
                    .and_then(|state| state.focus.get(&(row, n, k)))
                    .cloned()
                {
                    handle
                } else {
                    let handle = cx.focus_handle().tab_index(0).tab_stop(true);
                    cx.default_global::<LaneInteraction>()
                        .focus
                        .insert((row, n, k), handle.clone());
                    handle
                };
                let key_time = key.time;
                let id_down = item.id.clone();
                let id_right = item.id.clone();
                let id_click = item.id.clone();
                let focus_down = focus_handle.clone();
                let focus_click = focus_handle.clone();
                let target = format!("{prefix}_key_{k}");
                let tip = if locked {
                    format!("{title} {:.2} at {:.3}s (locked)", key.value, shown_time.secs())
                } else {
                    format!("{title} {:.2} at {:.3}s · Drag to move, right-click for options", key.value, shown_time.secs())
                };
                let marker = t::keyboard_button(
                    div()
                        .id(gpui::SharedString::from(target.clone()))
                        .track_focus(&focus_handle)
                        .size(px(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!locked, |el| el.cursor_grab())
                        .tooltip(t::tip(tip))
                        .child(diamond(rgb(color))),
                )
                // The shared focus ring is a filled box behind the button. With no background to cover it,
                // it would hide the diamond, and a background would hide close neighbours.
                .rounded(px(4.))
                .focus(|style| style.border_color(rgb(t::RING)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.default_global::<LaneInteraction>().menu = None;
                    this.chrome.clip_menu = None;
                    this.chrome.gap_menu = None;
                    this.chrome.track_menu = None;
                    this.chrome.marker_menu = None;
                    this.select_lane_keyframe(&id_down, property, key_time);
                    window.focus(&focus_down);
                    if !locked {
                        let zoom = this.view.zoom;
                        cx.default_global::<LaneInteraction>().drag = Some(KeyDrag {
                            item: id_down.clone(),
                            property,
                            original_time: key_time,
                            frames: 0,
                            start_x: f32::from(ev.position.x),
                            zoom,
                        });
                    }
                    cx.stop_propagation();
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, window, cx| {
                    this.chrome.clip_menu = None;
                    this.chrome.gap_menu = None;
                    this.chrome.track_menu = None;
                    this.chrome.marker_menu = None;
                    this.chrome.open_choice = None;
                    this.select_lane_keyframe(&id_right, property, key_time);
                    window.focus(&focus_handle);
                    cx.default_global::<LaneInteraction>().menu = Some(LaneMenu {
                        item: id_right.clone(),
                        property,
                        key_time: Some(key_time),
                        left: (x - t::LABEL_W).max(0.),
                    });
                    cx.stop_propagation();
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_lane_keyframe(&id_click, property, key_time);
                    window.focus(&focus_click);
                    cx.notify();
                }));

                markers = markers.child(placed(&self.chrome.measured, marker, target, x - t::LABEL_W - 8.));
                if dragging_this.is_some() {
                    markers = markers.child(self.key_drag_events(cx));
                }
            }

            let menu_el = active_menu
                .as_ref()
                .filter(|m| m.item == item.id && m.property == property)
                .map(|m| self.lane_context_menu(item, lane, locked, m, cx));

            let lane_div = div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(y))
                .h(px(LANE_H - 1.))
                .bg(rgb(t::TRACK))
                .text_size(px(t::META))
                .on_action(cx.listener(|this, action: &crate::w2_timeline_wiring::Shortcut, window, cx| {
                    if *action == crate::w2_timeline_wiring::Shortcut::Delete
                        && this.delete_selected_keyframe(window)
                    {
                        let state = cx.default_global::<LaneInteraction>();
                        state.drag = None;
                        state.menu = None;
                        cx.notify();
                    } else {
                        cx.propagate();
                    }
                }))
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    let m = &ev.keystroke.modifiers;
                    if m.platform || m.alt || m.control {
                        return;
                    }
                    match ev.keystroke.key.as_str() {
                        "delete" | "backspace" if !m.shift => {
                            if this.delete_selected_keyframe(window) {
                                let state = cx.default_global::<LaneInteraction>();
                                state.drag = None;
                                state.menu = None;
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }
                        "left" | "right" if !m.shift => {
                            if let Some(cursor) = this.key_cursor.clone() {
                                let dir = if ev.keystroke.key == "left" { -1 } else { 1 };
                                match workflow::move_key_by_frames(&this.project, &cursor, dir, this.fps) {
                                    Ok((op, moved)) => {
                                        this.edit_with_selection(op, true);
                                        this.key_cursor = Some(moved.clone());
                                        if let Some((r, i)) = ops::find(&this.project, moved.item()) {
                                            let frame = keyframe_seek_frame(&this.project.tracks[r].items[i], moved.time(), this.fps);
                                            this.seek(frame);
                                        }
                                    }
                                    Err(e) => this.note = Some(e.to_string()),
                                }
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }
                        "escape" => {
                            let state = cx.default_global::<LaneInteraction>();
                            state.drag = None;
                            state.menu = None;
                            this.key_cursor = None;
                            window.focus(&this.focus);
                            cx.stop_propagation();
                            cx.notify();
                        }
                        _ => {}
                    }
                }))
                .child(markers)
                .child(header)
                .children(menu_el);
            Some(lane_div.into_any_element())
        }).collect()
    }
}

#[cfg(test)]
#[path = "w2_timeline_wiring_lanes.rs"]
mod tests;

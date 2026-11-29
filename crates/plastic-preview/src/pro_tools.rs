use super::*;
use crate::chrome::menu_row;
use crate::icons::Icon;
use crate::theme as t;
use crate::timeline::{self, Density, DragMode, View};
use anyhow::{anyhow, bail, ensure};
use gpui::{AnyElement, Div, Modifiers, Pixels, SharedString, Stateful, canvas};
use plastic_core::model::{Content, MediaKind, Project};
use plastic_core::ops::{self, Op};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MARQUEE_SLOP: f32 = 3.;
const ROLL_REACH: f32 = 8.;
const ZOOM_STEP: f32 = 1.5;
const BUTTON: f32 = 24.;
const FRAME_PAD: f32 = 2.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Select,
    Blade,
    Ripple,
    Roll,
    Slip,
    Hand,
    Zoom,
}

impl Tool {
    const ALL: [Tool; 7] = [Tool::Select, Tool::Blade, Tool::Ripple, Tool::Roll, Tool::Slip, Tool::Hand, Tool::Zoom];

    fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Blade => "Blade",
            Tool::Ripple => "Ripple",
            Tool::Roll => "Roll",
            Tool::Slip => "Slip",
            Tool::Hand => "Hand",
            Tool::Zoom => "Zoom",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Tool::Select => "A",
            Tool::Blade => "B",
            Tool::Ripple => "R",
            Tool::Roll => "N",
            Tool::Slip => "Y",
            Tool::Hand => "H",
            Tool::Zoom => "Z",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tool::Select => Icon::Cursor,
            Tool::Blade => Icon::Scissors,
            Tool::Ripple => Icon::Ripple,
            Tool::Roll => Icon::Roll,
            Tool::Slip => Icon::Slip,
            Tool::Hand => Icon::Hand,
            Tool::Zoom => Icon::Search,
        }
    }

    fn target(self) -> &'static str {
        match self {
            Tool::Select => "tool_select",
            Tool::Blade => "split_mode",
            Tool::Ripple => "tool_ripple",
            Tool::Roll => "tool_roll",
            Tool::Slip => "tool_slip",
            Tool::Hand => "tool_hand",
            Tool::Zoom => "tool_zoom",
        }
    }
}

enum ToolDrag {
    Marquee {
        origin: (f32, f32),
        base: BTreeSet<String>,
        platform: bool,
        range: bool,
        density: Density,
        active: bool,
        at: (f32, f32),
    },
    Edge { item: String, start_edge: bool, origin_x: f32, dx: f32 },
    Roll { left: String, right: String, cut: Time, origin_x: f32, dx: f32 },
    Slip { item: String, origin_x: f32, dx: f32 },
    Pan { origin_x: f32, origin_y: Option<f32>, scroll: f64, track_scroll: f32 },
}

impl ToolDrag {
    fn name(&self) -> &'static str {
        match self {
            ToolDrag::Marquee { active: true, .. } => "marquee",
            ToolDrag::Marquee { .. } => "pending",
            ToolDrag::Edge { .. } => "ripple",
            ToolDrag::Roll { .. } => "roll",
            ToolDrag::Slip { .. } => "slip",
            ToolDrag::Pan { .. } => "pan",
        }
    }
}

#[derive(Default)]
pub(crate) struct Tools {
    pub tool: Tool,
    menu: bool,
    mods: Modifiers,
    replay: bool,
    drag: Option<ToolDrag>,
}

impl Tools {
    pub(crate) fn cancel_drag(&mut self) {
        self.drag = None;
        self.replay = false;
    }

    pub(crate) fn proof(&self) -> Value {
        json!({
            "tool": format!("{:?}", self.tool),
            "menu": self.menu,
            "drag": self.drag.as_ref().map(ToolDrag::name),
        })
    }
}

pub(crate) fn palette_width(compact: bool) -> f32 {
    let buttons = if compact { 2. } else { Tool::ALL.len() as f32 };
    buttons * BUTTON + 2. * FRAME_PAD + t::XS
}

fn frame_time(secs: f64, fps: u32) -> Time {
    Time((secs * f64::from(fps)).round() as i64 * (FLICKS_PER_SEC / i64::from(fps)))
}

fn nudge(edge: Time, dx: f32, zoom: f32, fps: u32) -> Time {
    (edge + frame_time(f64::from(dx) / f64::from(zoom), fps)).max(Time::ZERO)
}

fn clip_of<'a>(p: &'a Project, id: &str) -> Result<(usize, &'a plastic_core::model::Item)> {
    let (ti, ii) = ops::find(p, id).ok_or_else(|| anyhow!("no clip {id}"))?;
    let track = &p.tracks[ti];
    ensure!(!track.locked, "track {} is locked", track.name);
    Ok((ti, &track.items[ii]))
}

fn edge_after(p: &Project, op: &Op, id: &str, start_edge: bool) -> Result<Time> {
    let mut probe = p.clone();
    ops::apply(&mut probe, op)?;
    let (ti, ii) = ops::find(&probe, id).ok_or_else(|| anyhow!("no clip {id}"))?;
    let item = &probe.tracks[ti].items[ii];
    Ok(if start_edge { item.start } else { item.end })
}

/// One `Batch`: trim an edge of `id` to `to` and shift every later clip on its track by the length it gained or lost.
pub(crate) fn ripple_op(p: &Project, id: &str, start_edge: bool, to: Time) -> Result<Op> {
    let (ti, item) = clip_of(p, id)?;
    let trim = if start_edge {
        Op::TrimStart { item: id.into(), start: to }
    } else {
        Op::TrimEnd { item: id.into(), end: to }
    };
    let reached = edge_after(p, &trim, id, start_edge)?;
    let delta = if start_edge { item.start - reached } else { reached - item.end };
    let mut moves: Vec<Op> = p.tracks[ti].items.iter()
        .filter(|later| later.id != id && later.start >= item.end)
        .map(|later| Op::Move { item: later.id.clone(), start: later.start + delta, to_track: None })
        .collect();
    let mut trims = vec![trim];
    if start_edge {
        trims.push(Op::Move { item: id.into(), start: item.start, to_track: None });
    }
    let ops = if delta > Time::ZERO {
        moves.reverse();
        moves.extend(trims);
        moves
    } else {
        trims.extend(moves);
        trims
    };
    Ok(Op::Batch { ops })
}

/// One `Batch` moving the cut between `left` and `right` to `to`, held inside what both clips can reach.
pub(crate) fn roll_op(p: &Project, left: &str, right: &str, to: Time) -> Result<Op> {
    let (ti, a) = clip_of(p, left)?;
    let (tj, _) = clip_of(p, right)?;
    ensure!(ti == tj, "roll needs two clips on one track");
    let cut = a.end;
    let a_end = edge_after(p, &Op::TrimEnd { item: left.into(), end: to }, left, false)?;
    let b_start = edge_after(p, &Op::TrimStart { item: right.into(), start: to }, right, true)?;
    let reached = if to >= cut { a_end.min(b_start) } else { a_end.max(b_start) };
    let trim_left = Op::TrimEnd { item: left.into(), end: reached };
    let trim_right = Op::TrimStart { item: right.into(), start: reached };
    let ops = if reached > cut { vec![trim_right, trim_left] } else { vec![trim_left, trim_right] };
    let batch = Op::Batch { ops };
    ops::apply(&mut p.clone(), &batch)?;
    Ok(batch)
}

/// A `Patch` of the source in-point that moves what the clip shows by `shift` on the timeline, without moving the clip.
pub(crate) fn slip_op(p: &Project, id: &str, shift: Time) -> Result<Op> {
    let (_, item) = clip_of(p, id)?;
    let (media, src_in, speed) = match &item.content {
        Content::Video { media, src_in, speed, .. } | Content::Audio { media, src_in, speed, .. } => (media, *src_in, speed),
        _ => bail!("slip works on video and audio clips"),
    };
    speed.constant(id)?;
    let rate = if speed.rate.is_finite() && speed.rate > 0. { f64::from(speed.rate) } else { 1. };
    let scaled = |span: Time| Time((span.0 as f64 * rate).round() as i64);
    let moved = scaled(shift).0 as i128 * if speed.reverse { 1 } else { -1 };
    let endpoint_value = speed.source_end.map_or_else(
        || src_in.0 as i128 + scaled(item.end - item.start).0 as i128,
        |end| end.0 as i128,
    );
    ensure!(endpoint_value <= i64::MAX as i128 && endpoint_value >= i64::MIN as i128,
        "clip source end overflows time range");
    let endpoint = Time(endpoint_value as i64);
    ensure!(src_in >= Time::ZERO && endpoint >= src_in, "clip source range is invalid");
    let mut delta = moved;
    let min_delta = -(src_in.0 as i128);
    let mut max_delta = (i64::MAX as i128 - src_in.0 as i128)
        .min(i64::MAX as i128 - endpoint.0 as i128);
    if let Some(MediaKind::Video { duration, .. } | MediaKind::Audio { duration }) = p.media.get(media).map(|m| &m.kind) {
        max_delta = max_delta.min(duration.0 as i128 - endpoint.0 as i128);
    }
    ensure!(min_delta <= max_delta, "clip source range is outside its media");
    delta = delta.clamp(min_delta, max_delta);
    let next = Time((src_in.0 as i128 + delta) as i64);
    let set = if speed.source_end.is_some() {
        json!({"src_in": next, "speed": {"source_end": Time((endpoint.0 as i128 + delta) as i64)}})
    } else {
        json!({"src_in": next})
    };
    Ok(Op::Patch { item: id.into(), set })
}

/// Ids of clips on unlocked tracks that touch `rect` (x0, y0, x1, y1), with y measured below the ruler.
pub(crate) fn marquee_hits(p: &Project, view: &View, rows: &[(f32, f32)], rect: (f32, f32, f32, f32)) -> Vec<String> {
    let (x0, y0, x1, y1) = rect;
    p.tracks.iter().zip(rows)
        .filter(|(track, (top, height))| !track.locked && *top < y1 && top + height > y0)
        .flat_map(|(track, _)| &track.items)
        .filter(|item| view.x_of(item.start) < x1 && view.x_of(item.end) > x0)
        .map(|item| item.id.clone())
        .collect()
}

/// The cut within reach of `x` on track `row`: (left clip, right clip, cut time).
pub(crate) fn cut_at(p: &Project, view: &View, row: usize, x: f32) -> Option<(String, String, Time)> {
    let frame = Time::of_frame(1, p.canvas.fps);
    p.tracks.get(row)?.items.windows(2).find_map(|pair| {
        let (a, b) = (&pair[0], &pair[1]);
        ((b.start - a.end).0.abs() <= frame.0 && (view.x_of(a.end) - x).abs() <= ROLL_REACH)
            .then(|| (a.id.clone(), b.id.clone(), a.end))
    })
}

impl Preview {
    pub(crate) fn active_tool(&self) -> Tool {
        match (self.chrome.split_mode, self.tools.tool) {
            (true, _) => Tool::Blade,
            (false, Tool::Blade) => Tool::Select,
            (false, tool) => tool,
        }
    }

    pub(crate) fn set_tool(&mut self, tool: Tool) {
        self.tools.tool = tool;
        self.tools.cancel_drag();
        self.tools.menu = false;
        self.chrome.split_mode = tool == Tool::Blade;
        self.chrome.split_hover = None;
    }

    fn pick_tool(&mut self, tool: Tool) {
        let blade_off = tool == Tool::Blade && self.active_tool() == Tool::Blade;
        self.set_tool(if blade_off { Tool::Select } else { tool });
    }

    pub(crate) fn tool_palette(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let active = self.active_tool();
        let shown: Vec<Tool> = if compact { vec![active] } else { Tool::ALL.to_vec() };
        let mut frame = div().flex().flex_none().items_center().p(t::ui(FRAME_PAD)).mr(t::ui(t::XS))
            .rounded(t::ui(t::CONTROL_RADIUS)).bg(rgb(t::SUNKEN));
        for tool in shown {
            frame = frame.child(self.tool_button(tool, tool == active, cx));
        }
        if compact {
            let open = self.tools.menu;
            let menu = t::keyboard_button(self.segment("tool-menu", Icon::Down, open))
                .tooltip(t::tip("More tools"))
                .on_click(cx.listener(|this, _, _, cx| { this.tools.menu = !this.tools.menu; cx.notify(); }));
            frame = frame.child(self.chrome.measured.target(menu, "tool_menu"));
        }
        frame.into_any_element()
    }

    fn segment(&self, id: &'static str, icon: Icon, on: bool) -> Stateful<Div> {
        let ink = if on { t::INTERACTION } else { t::SECONDARY };
        div().id(id).flex_none().size(t::ui(BUTTON)).flex().items_center().justify_center()
            .rounded(t::ui(t::SM)).bg(if on { rgb(t::ACCENT) } else { gpui::rgba(t::CLEAR) })
            .hover(|s| s.bg(rgb(if on { t::ACCENT } else { t::RAISED })))
            .cursor_pointer().child(icon.draw(rgb(ink), 14.))
    }

    fn tool_button(&self, tool: Tool, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = SharedString::from(format!("tool-{}", tool.target()));
        let body = div().id(id).flex_none().size(t::ui(BUTTON)).flex().items_center().justify_center()
            .rounded(t::ui(t::SM)).bg(if on { rgb(t::ACCENT) } else { gpui::rgba(t::CLEAR) })
            .hover(|s| s.bg(rgb(if on { t::ACCENT } else { t::RAISED })))
            .cursor_pointer()
            .child(tool.icon().draw(rgb(if on { t::INTERACTION } else { t::SECONDARY }), 14.));
        let button = t::keyboard_button(body).tooltip(t::tip(format!("{} tool ({})", tool.name(), tool.key())));
        self.chrome.measured.target(button, tool.target())
            .on_click(cx.listener(move |this, _, _, cx| { this.pick_tool(tool); cx.notify(); }))
    }

    fn refuse_locked(&mut self, row: usize) -> bool {
        let track = &self.project.tracks[row];
        if !track.locked {
            return false;
        }
        let note = format!("track {} is locked", track.name);
        self.blocked_edit = Some((track.id.clone(), note.clone()));
        self.note = Some(note);
        true
    }

    /// Returns true when the tool consumed the press.
    pub(crate) fn tool_down(&mut self, x: f32, y: f32, density: Density, extend: bool) -> bool {
        if std::mem::take(&mut self.tools.replay) {
            return false;
        }
        self.tools.menu = false;
        let tool = self.active_tool();
        if tool == Tool::Blade || self.timeline_overview() {
            return false;
        }
        let mods = self.tools.mods;
        let row = self.timeline_row_at(y, density);
        let hit = row.and_then(|row| timeline::hit(&self.project, &self.view, row, x).map(|(index, mode)| (row, index, mode)));
        match tool {
            Tool::Blade => false,
            Tool::Select => {
                if hit.is_some() {
                    return false;
                }
                let extend_selection = mods.shift || extend;
                self.tools.drag = Some(ToolDrag::Marquee {
                    origin: (x, y),
                    base: if extend_selection { self.selection.clone() } else { BTreeSet::new() },
                    platform: extend,
                    range: mods.shift,
                    density,
                    active: false,
                    at: (x, y),
                });
                true
            }
            Tool::Ripple => {
                let Some((row, index, mode)) = hit.filter(|(_, _, mode)| *mode != DragMode::Move) else { return false };
                if self.refuse_locked(row) {
                    return true;
                }
                let item = self.project.tracks[row].items[index].id.clone();
                self.tools.drag = Some(ToolDrag::Edge { item, start_edge: mode == DragMode::TrimStart, origin_x: x, dx: 0. });
                true
            }
            Tool::Roll => {
                let Some((row, (left, right, cut))) = row.and_then(|row| cut_at(&self.project, &self.view, row, x).map(|cut| (row, cut))) else {
                    return false;
                };
                if self.refuse_locked(row) {
                    return true;
                }
                self.tools.drag = Some(ToolDrag::Roll { left, right, cut, origin_x: x, dx: 0. });
                true
            }
            Tool::Slip => {
                let Some((row, index, _)) = hit else { return false };
                if self.refuse_locked(row) {
                    return true;
                }
                let item = &self.project.tracks[row].items[index];
                if !matches!(item.content, Content::Video { .. } | Content::Audio { .. }) {
                    self.note = Some("slip works on video and audio clips".into());
                    return true;
                }
                self.tools.drag = Some(ToolDrag::Slip { item: item.id.clone(), origin_x: x, dx: 0. });
                true
            }
            Tool::Hand => {
                self.tools.drag = Some(ToolDrag::Pan {
                    origin_x: x,
                    origin_y: None,
                    scroll: self.view.scroll,
                    track_scroll: self.chrome.track_scroll,
                });
                true
            }
            Tool::Zoom => {
                self.chrome.fit_previous = None;
                self.view.zoom_at(if mods.alt { 1. / ZOOM_STEP } else { ZOOM_STEP }, x);
                true
            }
        }
    }

    fn tool_move(&mut self, x: f32, window_y: Pixels, window: &Window) -> bool {
        let Some(mut drag) = self.tools.drag.take() else { return false };
        let height = f32::from(window.viewport_size().height);
        let scroll = self.track_scroll(height);
        let y = self.timeline_y(window_y, window).max(t::RULER_H + scroll);
        match &mut drag {
            ToolDrag::Marquee { origin, base, density, active, at, .. } => {
                *at = (x, y);
                if !*active && (x - origin.0).hypot(y - origin.1) >= MARQUEE_SLOP {
                    *active = true;
                    self.chrome.selected_gap = None;
                    self.chrome.gap_menu = None;
                }
                if *active {
                    let rows: Vec<_> = self.timeline_rows(*density).collect();
                    let rect = (origin.0.min(x), origin.1.min(y) - t::RULER_H, origin.0.max(x), origin.1.max(y) - t::RULER_H);
                    let hits = marquee_hits(&self.project, &self.view, &rows, rect);
                    let mut selection = base.clone();
                    selection.extend(hits.iter().cloned());
                    self.selected = hits.last().cloned()
                        .or_else(|| self.selected.take().filter(|id| selection.contains(id)))
                        .or_else(|| selection.iter().next().cloned());
                    self.selection = selection;
                }
            }
            ToolDrag::Edge { origin_x, dx, .. } | ToolDrag::Roll { origin_x, dx, .. } | ToolDrag::Slip { origin_x, dx, .. } => {
                *dx = x - *origin_x;
            }
            ToolDrag::Pan { origin_x, origin_y, scroll, track_scroll } => {
                let window_y = f32::from(window_y);
                let top = *origin_y.get_or_insert(window_y);
                if self.chrome.fit_previous.is_none() {
                    self.view.scroll = (*scroll - f64::from((x - *origin_x) / self.view.zoom)).max(0.);
                }
                self.chrome.track_scroll = *track_scroll - (window_y - top);
                self.chrome.track_scroll = self.track_scroll(height);
            }
        }
        self.tools.drag = Some(drag);
        true
    }

    /// A finished press-and-release on the lanes: the plain click the Select tool defers until release.
    pub(crate) fn timeline_click(&mut self, x: f32, y: f32, density: Density, extend: bool, range: bool) {
        self.tools.replay = true;
        self.timeline_down(x, y, density, extend, range);
        self.tools.replay = false;
    }

    fn tool_release(&mut self) -> bool {
        let Some(drag) = self.tools.drag.take() else { return false };
        let zoom = self.view.zoom;
        let fps = self.project.canvas.fps;
        let op = match drag {
            ToolDrag::Marquee { active: false, origin, platform, range, density, .. } => {
                self.timeline_click(origin.0, origin.1, density, platform, range);
                return true;
            }
            ToolDrag::Marquee { .. } | ToolDrag::Pan { .. } => return true,
            ToolDrag::Edge { item, start_edge, dx, .. } => {
                if dx.abs() < 1. {
                    return true;
                }
                self.edge_of(&item, start_edge).and_then(|edge| ripple_op(&self.project, &item, start_edge, nudge(edge, dx, zoom, fps)))
            }
            ToolDrag::Roll { left, right, cut, dx, .. } => {
                if dx.abs() < 1. {
                    return true;
                }
                roll_op(&self.project, &left, &right, nudge(cut, dx, zoom, fps))
            }
            ToolDrag::Slip { item, dx, .. } => {
                if dx.abs() < 1. {
                    return true;
                }
                slip_op(&self.project, &item, frame_time(f64::from(dx) / f64::from(zoom), fps))
            }
        };
        match op {
            Ok(op) => self.edit(op),
            Err(error) => self.note = Some(format!("{error:#}")),
        }
        true
    }

    fn edge_of(&self, id: &str, start_edge: bool) -> Result<Time> {
        let (_, item) = clip_of(&self.project, id)?;
        Ok(if start_edge { item.start } else { item.end })
    }

    pub(crate) fn tool_overlay(&self, _width: f32, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let entity = cx.entity().downgrade();
        let hooks = canvas(|_, _, _| (), move |_, (), window, _| {
            let pressed = entity.clone();
            window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture { return; }
                if let Some(entity) = pressed.upgrade() {
                    entity.update(cx, |this, _| this.tools.mods = event.modifiers);
                }
            });
            let moved = entity.clone();
            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Capture || event.pressed_button != Some(MouseButton::Left) { return; }
                if let Some(entity) = moved.upgrade() {
                    entity.update(cx, |this, cx| {
                        this.tools.mods = event.modifiers;
                        if this.tool_move(f32::from(event.position.x), event.position.y, window) {
                            cx.notify();
                        }
                    });
                }
            });
            let released = entity.clone();
            window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture || event.button != MouseButton::Left { return; }
                if let Some(entity) = released.upgrade() {
                    entity.update(cx, |this, cx| {
                        this.tools.mods = event.modifiers;
                        if this.tool_release() {
                            cx.notify();
                        }
                    });
                }
            });
        }).absolute().size(px(0.));
        let mut root = div().absolute().top_0().left_0().size(px(0.)).child(hooks);
        if let Some(feedback) = self.tool_feedback(height) {
            root = root.child(feedback);
        }
        if self.tools.menu {
            root = root.child(self.tool_menu(cx));
        }
        Some(root.into_any_element())
    }

    fn tool_feedback(&self, height: f32) -> Option<AnyElement> {
        let line = |at: Time| div().absolute().left(px(self.view.x_of(at) - 1.)).top(px(t::RULER_H)).w(px(2.))
            .h(px((height - t::RULER_H).max(0.))).bg(rgb(t::INTERACTION)).into_any_element();
        let fps = self.project.canvas.fps;
        let zoom = self.view.zoom;
        match self.tools.drag.as_ref()? {
            ToolDrag::Marquee { active: true, origin, at, .. } => {
                let scroll = self.chrome.track_scroll;
                let (left, right) = (origin.0.min(at.0).max(t::LABEL_W), origin.0.max(at.0));
                let top = (origin.1.min(at.1) - scroll).max(t::RULER_H);
                let bottom = (origin.1.max(at.1) - scroll).min(height);
                (right > left && bottom > top).then(|| {
                    div().absolute().left(px(left)).top(px(top)).w(px(right - left)).h(px(bottom - top))
                        .border_1().border_color(rgb(t::INTERACTION)).bg(gpui::rgba(0x85b2f926)).into_any_element()
                })
            }
            ToolDrag::Edge { item, start_edge, dx, .. } => {
                let edge = self.edge_of(item, *start_edge).ok()?;
                Some(line(nudge(edge, *dx, zoom, fps)))
            }
            ToolDrag::Roll { cut, dx, .. } => Some(line(nudge(*cut, *dx, zoom, fps))),
            ToolDrag::Slip { origin_x, dx, .. } => Some(
                div().absolute().left(px(origin_x + dx + 12.)).top(px(t::RULER_H + 6.)).px(t::ui(6.)).py(t::ui(2.))
                    .rounded(t::ui(4.)).bg(gpui::rgba(t::BADGE)).text_color(rgb(t::TEXT)).text_size(t::ui(t::META))
                    .child(format!("Slip {:+.2}s", dx / zoom)).into_any_element(),
            ),
            _ => None,
        }
    }

    fn tool_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.active_tool();
        let rows = Tool::ALL.map(|tool| {
            let id = SharedString::from(format!("tool-menu-{}", tool.target()));
            let row = menu_row(id, tool.icon(), tool.name(), tool.key(), false);
            let row = if tool == active { row.bg(rgb(t::ACCENT)) } else { row };
            row.on_click(cx.listener(move |this, _, _, cx| { this.pick_tool(tool); cx.notify(); }))
        });
        gpui::deferred(
            div().absolute().left(px(8.)).top(px(2.)).w(t::ui(160.)).p(t::ui(t::XS)).rounded(t::ui(t::CONTROL_RADIUS))
                .bg(rgb(t::DIALOG)).border_1().border_color(gpui::rgba(t::BORDER_STRONG)).occlude().children(rows),
        ).with_priority(1).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::Media;

    fn ms(n: i64) -> Time {
        Time::from_millis(n)
    }

    fn clips() -> Project {
        let mut p = crate::tests::project();
        let first = p.tracks[0].items[0].clone();
        let make = |id: &str, start: i64, end: i64, source: i64| {
            let mut item = first.clone();
            item.id = id.into();
            item.name = id.into();
            item.start = ms(start);
            item.end = ms(end);
            if let Content::Video { src_in, .. } = &mut item.content {
                *src_in = ms(source);
            }
            item
        };
        p.tracks[0].items = vec![make("a", 0, 2000, 0), make("b", 2000, 4000, 1000), make("c", 4000, 6000, 0)];
        p.media.insert("media".into(), Media {
            name: "m".into(),
            path: "m.mp4".into(),
            kind: MediaKind::Video { width: 1920, height: 1080, duration: ms(10_000), has_audio: false },
        });
        p
    }

    fn applied(p: &Project, op: &Op) -> Project {
        let mut next = p.clone();
        ops::apply(&mut next, op).unwrap();
        next
    }

    fn span(p: &Project, id: &str) -> (Time, Time) {
        let (ti, ii) = ops::find(p, id).unwrap();
        let item = &p.tracks[ti].items[ii];
        (item.start, item.end)
    }

    fn source_in(p: &Project, id: &str) -> Time {
        let (ti, ii) = ops::find(p, id).unwrap();
        match &p.tracks[ti].items[ii].content {
            Content::Video { src_in, .. } => *src_in,
            _ => unreachable!(),
        }
    }

    #[test]
    fn ripple_shortening_an_end_pulls_later_clips_left() {
        let p = clips();
        let after = applied(&p, &ripple_op(&p, "a", false, ms(1500)).unwrap());
        assert_eq!(span(&after, "a"), (ms(0), ms(1500)));
        assert_eq!(span(&after, "b"), (ms(1500), ms(3500)));
        assert_eq!(span(&after, "c"), (ms(3500), ms(5500)));
    }

    #[test]
    fn ripple_lengthening_an_end_pushes_later_clips_right() {
        let p = clips();
        let after = applied(&p, &ripple_op(&p, "b", false, ms(4500)).unwrap());
        assert_eq!(span(&after, "b"), (ms(2000), ms(4500)));
        assert_eq!(span(&after, "c"), (ms(4500), ms(6500)));
        assert_eq!(span(&after, "a"), (ms(0), ms(2000)));
    }

    #[test]
    fn ripple_a_start_keeps_the_clip_in_place_and_closes_the_gap() {
        let p = clips();
        let after = applied(&p, &ripple_op(&p, "b", true, ms(2500)).unwrap());
        assert_eq!(span(&after, "b"), (ms(2000), ms(3500)));
        assert_eq!(source_in(&after, "b"), ms(1500));
        assert_eq!(span(&after, "c"), (ms(3500), ms(5500)));
    }

    #[test]
    fn ripple_refuses_a_locked_track() {
        let mut p = clips();
        p.tracks[0].locked = true;
        let error = ripple_op(&p, "a", false, ms(1500)).unwrap_err();
        assert_eq!(format!("{error:#}"), "track Video is locked");
    }

    #[test]
    fn roll_moves_both_sides_of_a_cut() {
        let p = clips();
        let after = applied(&p, &roll_op(&p, "a", "b", ms(1500)).unwrap());
        assert_eq!(span(&after, "a"), (ms(0), ms(1500)));
        assert_eq!(span(&after, "b"), (ms(1500), ms(4000)));
        assert_eq!(source_in(&after, "b"), ms(500));
        let after = applied(&p, &roll_op(&p, "a", "b", ms(3000)).unwrap());
        assert_eq!(span(&after, "a"), (ms(0), ms(3000)));
        assert_eq!(span(&after, "b"), (ms(3000), ms(4000)));
        assert_eq!(source_in(&after, "b"), ms(2000));
    }

    #[test]
    fn roll_stops_where_the_right_clip_runs_out_of_source() {
        let p = clips();
        let after = applied(&p, &roll_op(&p, "a", "b", ms(500)).unwrap());
        assert_eq!(span(&after, "a"), (ms(0), ms(1000)));
        assert_eq!(span(&after, "b"), (ms(1000), ms(4000)));
        assert_eq!(source_in(&after, "b"), ms(0));
    }

    #[test]
    fn slip_moves_the_source_window_and_keeps_the_clip() {
        let p = clips();
        let after = applied(&p, &slip_op(&p, "b", ms(500)).unwrap());
        assert_eq!(source_in(&after, "b"), ms(500));
        assert_eq!(span(&after, "b"), (ms(2000), ms(4000)));
        let after = applied(&p, &slip_op(&p, "b", ms(-700)).unwrap());
        assert_eq!(source_in(&after, "b"), ms(1700));
    }

    #[test]
    fn slip_is_clamped_to_the_media() {
        let p = clips();
        assert_eq!(source_in(&applied(&p, &slip_op(&p, "b", ms(5000)).unwrap()), "b"), ms(0));
        assert_eq!(source_in(&applied(&p, &slip_op(&p, "b", ms(-20_000)).unwrap()), "b"), ms(8000));
    }

    #[test]
    fn slip_moves_both_stored_source_endpoints_in_playback_direction() {
        let mut p = clips();
        let (_, original_index) = ops::find(&p, "b").unwrap();
        let Content::Video { speed, .. } = &mut p.tracks[0].items[original_index].content else { panic!("not video") };
        speed.rate = 2.;
        speed.source_end = Some(ms(5000));

        let forward = applied(&p, &slip_op(&p, "b", ms(500)).unwrap());
        let (row, index) = ops::find(&forward, "b").unwrap();
        let Content::Video { src_in, speed, .. } = &forward.tracks[row].items[index].content else { panic!("not video") };
        assert_eq!((*src_in, speed.source_end), (ms(0), Some(ms(4000))));
        assert_eq!(span(&forward, "b"), (ms(2000), ms(4000)));
        let layer = plastic_core::plan::plan_frame(&forward, 120).into_iter()
            .find(|layer| layer.item.id == "b").unwrap();
        assert!(matches!(layer.source, plastic_core::plan::Source::Video { media: "media", at } if at == Time::ZERO));

        let Content::Video { speed, .. } = &mut p.tracks[0].items[original_index].content else { panic!("not video") };
        speed.reverse = true;
        let reverse = applied(&p, &slip_op(&p, "b", ms(500)).unwrap());
        let (row, index) = ops::find(&reverse, "b").unwrap();
        let Content::Video { src_in, speed, .. } = &reverse.tracks[row].items[index].content else { panic!("not video") };
        assert_eq!((*src_in, speed.source_end), (ms(2000), Some(ms(6000))));
        assert_eq!(span(&reverse, "b"), (ms(2000), ms(4000)));
        let layer = plastic_core::plan::plan_frame(&reverse, 120).into_iter()
            .find(|layer| layer.item.id == "b").unwrap();
        assert!(matches!(layer.source, plastic_core::plan::Source::Video { media: "media", at } if at == ms(6000) - Time(706)));
    }

    #[test]
    fn marquee_selects_clips_it_touches_on_unlocked_tracks() {
        let mut p = clips();
        let view = View { zoom: 100., scroll: 0. };
        let rows = [(0., 50.)];
        assert_eq!(marquee_hits(&p, &view, &rows, (400., 10., 500., 20.)), ["a", "b"]);
        assert_eq!(marquee_hits(&p, &view, &rows, (700., 10., 720., 20.)), ["c"]);
        assert!(marquee_hits(&p, &view, &rows, (700., 60., 720., 70.)).is_empty());
        assert!(marquee_hits(&p, &view, &rows, (860., 10., 900., 20.)).is_empty());
        p.tracks[0].locked = true;
        assert!(marquee_hits(&p, &view, &rows, (400., 10., 500., 20.)).is_empty());
    }

    #[test]
    fn a_cut_is_found_within_eight_pixels() {
        let p = clips();
        let view = View { zoom: 100., scroll: 0. };
        assert_eq!(cut_at(&p, &view, 0, 452.), Some(("a".into(), "b".into(), ms(2000))));
        assert_eq!(cut_at(&p, &view, 0, 460.), None);
        assert_eq!(cut_at(&p, &view, 9, 448.), None);
    }

    #[test]
    fn the_palette_is_narrower_when_compact() {
        assert_eq!(palette_width(false), 7. * 24. + 4. + 4.);
        assert_eq!(palette_width(true), 2. * 24. + 4. + 4.);
    }

    #[test]
    fn cancel_drag_clears_pending_tool_interaction() {
        let mut tools = Tools {
            drag: Some(ToolDrag::Pan {
                origin_x: 10., origin_y: None, scroll: 0., track_scroll: 0.,
            }),
            replay: true,
            ..Tools::default()
        };
        tools.cancel_drag();
        assert_eq!(tools.proof()["drag"], Value::Null);
        assert!(!tools.replay);
    }
}

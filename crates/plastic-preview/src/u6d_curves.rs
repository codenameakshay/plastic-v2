use super::*;
use crate::chrome::{flex_row, text_button};
use crate::theme as t;
use gpui::{Pixels, Point, point};
use plastic_core::color::{self, Curves};
use plastic_core::model::{Item, Look};
use serde_json::json;
use std::cell::Cell;
use std::rc::Rc;

/// The closest two points may be.
pub(crate) const GAP: f32 = 0.005;
const HANDLE_SIZE: f32 = 14.;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Channel { #[default] Master, Red, Green, Blue, HueSat, HueHue, HueLum, LumSat }

impl Channel {
    pub(crate) const TONE: [Self; 4] = [Self::Master, Self::Red, Self::Green, Self::Blue];
    pub(crate) const KEYED: [Self; 4] = [Self::HueSat, Self::HueHue, Self::HueLum, Self::LumSat];

    pub(crate) fn field(self) -> (&'static str, &'static str, u32) {
        match self {
            Self::Master => ("master", "Master", 0xeeeeee),
            Self::Red => ("red", "Red", 0xf87171),
            Self::Green => ("green", "Green", 0x4ade80),
            Self::Blue => ("blue", "Blue", 0x60a5fa),
            Self::HueSat => ("hue_vs_sat", "Hue vs Sat", 0xf4bc68),
            Self::HueHue => ("hue_vs_hue", "Hue vs Hue", 0xb783ef),
            Self::HueLum => ("hue_vs_lum", "Hue vs Lum", 0x77d9de),
            Self::LumSat => ("lum_vs_sat", "Lum vs Sat", 0xf48bc7),
        }
    }

    fn points(self, curves: &Curves) -> &[[f32; 2]] {
        match self {
            Self::Master => &curves.master, Self::Red => &curves.red,
            Self::Green => &curves.green, Self::Blue => &curves.blue,
            Self::HueSat => &curves.hue_vs_sat, Self::HueHue => &curves.hue_vs_hue,
            Self::HueLum => &curves.hue_vs_lum, Self::LumSat => &curves.lum_vs_sat,
        }
    }

    pub(crate) fn is_tone(self) -> bool { Self::TONE.contains(&self) }

    pub(crate) fn sample(self, points: &[[f32; 2]], x: f32) -> f32 {
        if self.is_tone() { color::tone_curve(points, x) }
        else { color::keyed_curve(points, x, self != Self::LumSat) }
    }

    pub(crate) fn to_graph(self, value: f32) -> f32 {
        if self.is_tone() { value } else { (value + 1.) / 2. }
    }

    pub(crate) fn to_value(self, y: f32) -> f32 {
        if self.is_tone() { y } else { y * 2. - 1. }
    }

    pub(crate) fn edit(self, item: &Item, points: &[[f32; 2]]) -> Op {
        let key = self.field().0;
        let set = if matches!(item.content, plastic_core::model::Content::Adjustment { .. }) {
            json!({"grade":{"curves":{key:points}}})
        } else { json!({"look":{"color":{"curves":{key:points}}}}) };
        Op::Patch { item: item.id.clone(), set }
    }
}

pub(crate) fn curve_points(look: &Look, channel: Channel) -> Vec<[f32; 2]> {
    let mut points = look.color.curves.as_ref().map_or_else(Vec::new, |curves| channel.points(curves).to_vec());
    points.retain(|[x, y]| (0. ..=1.).contains(x) && y.is_finite());
    points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    points
}

pub(crate) fn point_edit(points: &[[f32; 2]], existing: Option<usize>, at: [f32; 2]) -> Vec<[f32; 2]> {
    let mut result = points.to_vec();
    if let Some(index) = existing {
        let mut min = index.checked_sub(1).map_or(0., |i| points[i][0] + GAP);
        let mut max = points.get(index + 1).map_or(1., |p| p[0] - GAP);
        // Imported points can be closer than the editor's normal spacing.
        min = min.min(points[index][0]);
        max = max.max(points[index][0]);
        result[index] = [at[0].clamp(min, max), at[1]];
    } else if result.iter().all(|p| (p[0] - at[0]).abs() >= GAP) {
        let index = result.partition_point(|p| p[0] < at[0]);
        result.insert(index, at);
    }
    result
}

pub(crate) fn without_point(points: &[[f32; 2]], index: usize) -> Vec<[f32; 2]> {
    let mut remaining = points.to_vec();
    remaining.remove(index);
    remaining
}

pub(crate) fn add_point(points: &[[f32; 2]], channel: Channel) -> Vec<[f32; 2]> {
    let mut edges = Vec::with_capacity(points.len() + 1);
    edges.push((0., 0.));
    edges.extend(points.iter().map(|[x, _]| (*x, *x)));
    edges.push((1., 1.));
    let (left, right) = edges.windows(2).max_by(|a, b| {
        (a[1].0 - a[0].1).total_cmp(&(b[1].0 - b[0].1))
    }).map(|edge| (edge[0].1, edge[1].0)).unwrap_or((0., 1.));
    let x = (left + right) / 2.;
    point_edit(points, None, [x, channel.sample(points, x)])
}

fn selected_curve<'a>(this: &'a Preview, id: &str, channel: Channel) -> Option<(&'a Item, Vec<[f32; 2]>)> {
    let item = this.selected_item().filter(|item| item.id == id
        && !crate::editing::track_locked(&this.project, id))?;
    Some((item, curve_points(crate::panels::color_look(item)?.as_ref(), channel)))
}

fn add_point_to_item(this: &mut Preview, id: &str, channel: Channel, cx: &mut Context<Preview>) {
    if let Some((item, points)) = selected_curve(this, id, channel) {
        let next = add_point(&points, channel);
        if next != points {
            this.edit_with_selection(channel.edit(item, &next), true);
            cx.notify();
        }
    }
}

pub(crate) struct Drag {
    channel: Channel,
    bounds: Bounds<Pixels>,
    points: Vec<[f32; 2]>,
    existing: Option<usize>,
    start: Point<Pixels>,
}

impl Drag {
    pub(crate) fn edit_at(&self, item: &Item, at: Point<Pixels>) -> Option<Op> {
        let delta = at - self.start;
        let (x, y) = if let Some(index) = self.existing {
            let [x, y] = self.points[index];
            (x + delta.x / self.bounds.size.width, self.channel.to_graph(y) - delta.y / self.bounds.size.height)
        } else {
            ((at.x - self.bounds.origin.x) / self.bounds.size.width,
                1. - (at.y - self.bounds.origin.y) / self.bounds.size.height)
        };
        if !x.is_finite() || !y.is_finite() { return None; }
        let points = point_edit(&self.points, self.existing, [x.clamp(0., 1.), self.channel.to_value(y.clamp(0., 1.))]);
        Some(self.channel.edit(item, &points))
    }
}

fn graph_position(bounds: Bounds<Pixels>, x: f32, y: f32) -> Point<Pixels> {
    bounds.origin + point(bounds.size.width * x, bounds.size.height * (1. - y.clamp(0., 1.)))
}

impl Preview {
    pub(crate) fn grade_curves(&self, item: &Item, look: &Look, cx: &mut Context<Self>) -> gpui::Div {
        let channel = self.u6d_curve_channel;
        let (_, label, color) = channel.field();
        let shown = self.draft.as_ref().and_then(|project| ops::find(project, &item.id)
            .and_then(|(t, i)| crate::panels::color_look(&project.tracks[t].items[i]))).unwrap_or(std::borrow::Cow::Borrowed(look));
        let points = curve_points(&shown, channel);
        let locked = crate::editing::track_locked(&self.project, &item.id);
        let mut channel_picker = div().flex().flex_col().gap(px(t::XS));
        for (group, choices) in [("By tone", Channel::TONE), ("By color", Channel::KEYED)] {
            let mut row = flex_row().flex_wrap().gap(px(t::XS));
            for choice in choices {
                let (key, name, _) = choice.field();
                let target = format!("colour_curve_{key}");
                let button = t::keyboard_button(text_button(gpui::SharedString::from(target.clone()), name))
                    .when(channel == choice, |button| button.bg(rgb(t::ACCENT)));
                row = row.child(self.chrome.measured.editor_action(button, target, cx,
                    move |this, _, cx| { this.u6d_curve_channel = choice; cx.notify(); }));
            }
            channel_picker = channel_picker.child(group).child(row);
        }
        let samples: Vec<_> = (0..=64).map(|n| {
            let x = n as f32 / 64.;
            [x, channel.to_graph(channel.sample(&points, x))]
        }).collect();
        let plot_bounds = Rc::new(Cell::new(None));
        let laid_out = plot_bounds.clone();
        let mut graph = self.chrome.measured.target(div().id("colour-curve-plot").relative().h(px(132.))
            .w_full().flex_none().bg(rgb(t::SUNKEN)), "colour_curve_plot")
            .child(div().absolute().h(px(1.)).w_full().top(gpui::relative(0.5)).bg(rgb(t::GUTTER)))
            .child(div().absolute().w(px(1.)).h_full().left(gpui::relative(0.5)).bg(rgb(t::GUTTER)))
            .child(gpui::canvas(move |bounds, _, _| laid_out.set(Some(bounds)), move |bounds, (), window, _| {
                let mut stroke = gpui::PathBuilder::stroke(px(1.5));
                stroke.move_to(graph_position(bounds, samples[0][0], samples[0][1]));
                for &[x, y] in &samples[1..] { stroke.line_to(graph_position(bounds, x, y)); }
                if let Ok(path) = stroke.build() { window.paint_path(path, rgb(color)); }
            }).size_full());
        for (index, [x, y]) in points.iter().enumerate() {
            let point_item = item.id.clone();
            let delete_item = point_item.clone();
            let target = format!("colour_curve_point_{index}");
            let point_label = format!("{} point {} at {:.2}, {:.2}; arrows move, Delete removes", label, index + 1, x, y);
            let point_handle = self.chrome.measured.target(t::keyboard_button(div().id(gpui::SharedString::from(target.clone()))
                .size(px(HANDLE_SIZE)).rounded_full().bg(rgb(color)).tooltip(t::tip(point_label))
                .flex().items_center().justify_center().text_size(px(9.)).text_color(rgb(t::SUNKEN))
                .child((index + 1).to_string())), target)
                .absolute().left(gpui::relative(*x)).top(gpui::relative(1. - channel.to_graph(*y).clamp(0., 1.)))
                .ml(px(-HANDLE_SIZE / 2.)).mt(px(-HANDLE_SIZE / 2.));
            graph = graph.child(point_handle.on_action(cx.listener(move |this, action: &crate::w2_timeline_wiring::Shortcut, _, cx| {
                if *action != crate::w2_timeline_wiring::Shortcut::Delete {
                    cx.propagate();
                } else if let Some((item, points)) = selected_curve(this, &delete_item, channel)
                    && index < points.len()
                {
                    this.edit_with_selection(channel.edit(item, &without_point(&points, index)), true);
                    cx.notify();
                }
            })).on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                let modifiers = &ev.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function { return; }
                let Some((item, points)) = selected_curve(this, &point_item, channel) else { return };
                let Some([x, y]) = points.get(index).copied() else { return };
                let step = if ev.keystroke.modifiers.shift { 0.05 } else { 0.01 };
                let next = match ev.keystroke.key.as_str() {
                    "left" => point_edit(&points, Some(index), [x - step, y]),
                    "right" => point_edit(&points, Some(index), [x + step, y]),
                    "up" => point_edit(&points, Some(index), [x, channel.to_value((channel.to_graph(y) + step).clamp(0., 1.))]),
                    "down" => point_edit(&points, Some(index), [x, channel.to_value((channel.to_graph(y) - step).clamp(0., 1.))]),
                    "delete" | "backspace" => without_point(&points, index),
                    _ => return,
                };
                this.edit_with_selection(channel.edit(item, &next), true);
                cx.stop_propagation();
                cx.notify();
            })));
        }
        if locked { return div().flex().flex_col().gap(px(t::XS)).child(graph).child(channel_picker); }
        let id = item.id.clone();
        graph = graph.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
            if this.draft.is_some() || this.graphic_edit.is_some() || this.selection.len() != 1 { return; }
            let Some(bounds) = plot_bounds.get().filter(|b| b.size.width > px(0.) && b.size.height > px(0.))
                else { return };
            let Some(item) = this.selected_item().filter(|item| item.id == id && !crate::editing::track_locked(&this.project, &id)).cloned() else { return };
            let Some(look) = crate::panels::color_look(&item) else { return };
            let points = curve_points(&look, channel);
            let existing = points.iter().enumerate().filter_map(|(index, &[x, y])| {
                let offset = ev.position - graph_position(bounds, x, channel.to_graph(y));
                let distance = f32::from(offset.x).hypot(f32::from(offset.y));
                (distance <= 8.).then_some((index, distance))
            }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(index, _)| index);
            if ev.click_count >= 2 {
                if let Some(index) = existing {
                    this.edit_with_selection(channel.edit(&item, &without_point(&points, index)), true);
                }
            } else {
                this.begin_curve_drag(item, Drag { channel, bounds, points, existing, start: ev.position }, ev.position);
            }
            cx.stop_propagation();
            cx.notify();
        }));
        let add_id = item.id.clone();
        let add = self.chrome.measured.editor_action(t::keyboard_button(text_button("curve-add-point", "Add point")),
            "colour_curve_add_point", cx, move |this, _, cx| add_point_to_item(this, &add_id, channel, cx));
        let space_item = item.id.clone();
        let add = add.on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
            if !ev.keystroke.modifiers.modified() && ev.keystroke.key == "space" {
                if !ev.is_held { add_point_to_item(this, &space_item, channel, cx); }
                cx.stop_propagation();
            }
        })).capture_key_up(|ev, window, _| {
            if !ev.keystroke.modifiers.modified() && ev.keystroke.key == "space" { window.prevent_default(); }
        });
        let id = item.id.clone();
        let clear = self.chrome.measured.editor_action(t::keyboard_button(text_button("curve-clear", "Clear curve")),
            "colour_curve_clear", cx, move |this, _, cx| {
                if let Some(item) = this.selected_item().filter(|item| item.id == id && !crate::editing::track_locked(&this.project, &id)) {
                    this.edit_with_selection(channel.edit(item, &[]), true);
                    cx.notify();
                }
            });
        div().flex().flex_col().gap(px(t::XS)).child(graph)
            .child(format!("{label}: click to add, drag to move, double-click a point to remove; focus a point and use arrows or Delete."))
            .child(flex_row().gap(px(t::XS)).child(add).child(clear)).child(channel_picker)
    }
}

#[test]
fn u6d_curves_save_add_move_and_remove_on_the_selected_channel() {
    use plastic_core::model::Content;
    let mut project = crate::panels::u1_inspector_color::fixture(json!([{
        "id":"stills", "name":"Stills", "kind":"video", "visible":true,"muted":false,
        "items":[{"id":"plate","name":"Plate","type":"image","media":"plate",
            "start":0,"end":705600000,"look":Look::default()}]
    }]), json!({"plate":{"name":"Plate","path":"plate.png","type":"image","width":96,"height":54}}));
    let channel = Channel::Red;
    let sample = |project: &Project, x: f32| {
        let Content::Image { look, .. } = &project.tracks[0].items[0].content else { panic!("image lost") };
        color::curves(look.color.curves.as_ref().unwrap(), [x; 3], 1.)
    };
    let added = point_edit(&[], None, [0.25, 0.75]);
    let keyboard_added = add_point(&[], channel);
    assert_eq!(keyboard_added, vec![[0.5, 0.5]]);
    let op = channel.edit(&project.tracks[0].items[0], &added);
    ops::apply(&mut project, &op).unwrap();
    assert_eq!(sample(&project, 0.25), [0.75, 0.25, 0.25]);
    let moved = point_edit(&added, Some(0), [0.5, 0.85]);
    let keyboard_moved = point_edit(&keyboard_added, Some(0), [0.51, 0.51]);
    assert_eq!(keyboard_moved, vec![[0.51, 0.51]]);
    assert!(without_point(&keyboard_moved, 0).is_empty());
    let op = channel.edit(&project.tracks[0].items[0], &moved);
    ops::apply(&mut project, &op).unwrap();
    assert_eq!(sample(&project, 0.5), [0.85, 0.5, 0.5]);
    let op = channel.edit(&project.tracks[0].items[0], &without_point(&moved, 0));
    ops::apply(&mut project, &op).unwrap();
    assert_eq!(sample(&project, 0.5), [0.5; 3]);
}

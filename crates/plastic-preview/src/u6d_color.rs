use super::*;
use crate::chrome::flex_row;
use crate::theme as t;
use gpui::{Pixels, Point};
use plastic_core::model::{Content, Grade, Item, Look, Rgb};
use serde_json::json;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Adjust,
    Wheels,
    Curves,
}

impl Tool {
    pub(crate) const ALL: [Self; 3] = [Self::Adjust, Self::Wheels, Self::Curves];

    pub(crate) fn label(self) -> &'static str {
        match self { Self::Adjust => "Adjust", Self::Wheels => "Wheels", Self::Curves => "Curves" }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Wheel { Lift, Gamma, Gain, Offset }

impl Wheel {
    pub(crate) const ALL: [Self; 4] = [Self::Lift, Self::Gamma, Self::Gain, Self::Offset];

    pub(crate) fn field(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Self::Lift => ("lift", "Lift", &["look", "grade", "lift", "y"]),
            Self::Gamma => ("gamma", "Gamma", &["look", "grade", "gamma", "y"]),
            Self::Gain => ("gain", "Gain", &["look", "grade", "gain", "y"]),
            Self::Offset => ("offset", "Offset", &["look", "grade", "offset", "y"]),
        }
    }

    pub(crate) fn balance(self, grade: &mut Grade) -> &mut Rgb {
        match self {
            Self::Lift => &mut grade.lift,
            Self::Gamma => &mut grade.gamma,
            Self::Gain => &mut grade.gain,
            Self::Offset => &mut grade.offset,
        }
    }
}

pub(crate) fn grade(item: &Item, look: &Look) -> Grade {
    match &item.content {
        Content::Adjustment { grade, .. } => grade.wheels.unwrap_or(neutral_grade()),
        _ => look.grade.unwrap_or(Grade { offset: Rgb::default(), lift: Rgb::default(), gamma: Rgb::default(),
            gain: Rgb::default(), saturation: 1. }),
    }
}

fn neutral_grade() -> Grade {
    Grade { offset: Rgb::default(), lift: Rgb::default(), gamma: Rgb::default(),
        gain: Rgb::default(), saturation: 1. }
}

pub(crate) fn grade_edit(item: &Item, grade: Grade) -> Op {
    let set = if matches!(item.content, Content::Adjustment { .. }) {
        json!({"grade":{"wheels":grade}})
    } else { json!({"look":{"grade":grade}}) };
    Op::Patch { item: item.id.clone(), set }
}

fn disc(x: f32, y: f32) -> (f32, f32) {
    let norm = x.hypot(y).max(1.);
    (x / norm, y / norm)
}

pub(crate) fn puck(balance: Rgb) -> (f32, f32) {
    let mean = (balance.r + balance.g + balance.b) / 3.;
    disc((balance.r - mean) * 2., (balance.g - balance.b) * (2. / 3f32.sqrt()))
}

pub(crate) fn set_puck(balance: &mut Rgb, x: f32, y: f32) {
    let (x, y) = disc(x, y);
    let mean = (balance.r + balance.g + balance.b) / 3.;
    let d = y * 3f32.sqrt() / 4.;
    *balance = Rgb { r: mean + x / 2., g: mean - x / 4. + d, b: mean - x / 4. - d, y: balance.y };
}

pub(crate) fn wheel_numeric_edit(item: &Item, path: &[&str], value: f32) -> Option<Op> {
    let look = crate::panels::color_look(item)?;
    let mut grade = grade(item, &look);
    if path == ["look", "grade", "saturation"] {
        grade.saturation = value;
    } else {
        let wheel = Wheel::ALL.into_iter().find(|wheel| wheel.field().2 == path)?;
        wheel.balance(&mut grade).y = Some(value);
    }
    Some(grade_edit(item, grade))
}

const WHEEL_SIZE: f32 = 74.;
const WHEEL_RADIUS: f32 = 28.;

pub(crate) struct GradeDrag {
    item: Item,
    control: GradeControl,
    edit: Option<Op>,
}

enum GradeControl {
    Wheel(Wheel, Point<Pixels>),
    Curve(crate::u6d_curves::Drag),
}

impl Preview {
    pub(crate) fn move_grade_drag(&mut self, position: Point<Pixels>) {
        let Some(drag) = &mut self.u6d_grade_drag else { return };
        let edit = match &drag.control {
            GradeControl::Wheel(wheel, center) => {
                let Some(look) = crate::panels::color_look(&drag.item) else { return };
                let mut grade = grade(&drag.item, &look);
                let x = f32::from(position.x - center.x) / WHEEL_RADIUS;
                let y = f32::from(position.y - center.y) / WHEEL_RADIUS;
                set_puck(wheel.balance(&mut grade), x, y);
                grade_edit(&drag.item, grade)
            }
            GradeControl::Curve(curve) => {
                let Some(edit) = curve.edit_at(&drag.item, position) else { return };
                edit
            }
        };
        if drag.edit.as_ref().is_some_and(|prior| {
            matches!((prior, &edit), (Op::Patch { set: a, .. }, Op::Patch { set: b, .. }) if a == b)
        }) { return; }
        drag.edit = Some(edit.clone());
        self.show_draft_edit(&edit);
    }

    pub(crate) fn begin_curve_drag(&mut self, item: Item, curve: crate::u6d_curves::Drag, position: Point<Pixels>) {
        self.u6d_grade_drag = Some(GradeDrag { item, control: GradeControl::Curve(curve), edit: None });
        self.move_grade_drag(position);
    }

    pub(crate) fn finish_grade_drag(&mut self, apply: bool) {
        let Some(drag) = self.u6d_grade_drag.take() else { return };
        self.drop_draft();
        if apply && self.selected_item() == Some(&drag.item)
            && !crate::editing::track_locked(&self.project, &drag.item.id)
            && let Some(edit) = drag.edit
        {
            self.edit_with_selection(edit, true);
        }
    }

    pub(crate) fn grade_wheels(&self, item: &Item, look: &Look, cx: &mut Context<Self>) -> gpui::Div {
        let shown = self.draft.as_ref().and_then(|project| ops::find(project, &item.id)
            .and_then(|(t, i)| crate::panels::color_look(&project.tracks[t].items[i]))).unwrap_or(std::borrow::Cow::Borrowed(look));
        let locked = crate::editing::track_locked(&self.project, &item.id);
        let mut grade = grade(item, &shown);
        let mut body = div().flex().flex_col().gap(px(t::MD));
        for wheel in Wheel::ALL {
            let (key, label, path) = wheel.field();
            let balance = *wheel.balance(&mut grade);
            let (x, y) = puck(balance);
            let target = format!("grade_wheel_{key}");
            let mut circle = self.chrome.measured.target(t::keyboard_button(div().id(gpui::SharedString::from(target.clone()))
                .relative().size(px(WHEEL_SIZE)).flex_none().rounded_full().bg(rgb(t::SUNKEN))
                .tooltip(t::tip(format!("{label} color balance")))), target.clone());
            for (n, color) in [0xd46767, 0xd4b267, 0x72bf74, 0x65b7ce, 0x7788d7, 0xb66bb2].into_iter().enumerate() {
                let angle = n as f32 * std::f32::consts::TAU / 6.;
                circle = circle.child(div().absolute().size(px(6.)).rounded_full().bg(rgb(color))
                    .left(px(WHEEL_SIZE / 2. + WHEEL_RADIUS * angle.cos() - 3.))
                    .top(px(WHEEL_SIZE / 2. + WHEEL_RADIUS * angle.sin() - 3.)));
            }
            circle = circle.child(div().absolute().size(px(10.)).rounded_full()
                .left(px(WHEEL_SIZE / 2. + x * WHEEL_RADIUS - 5.))
                .top(px(WHEEL_SIZE / 2. + y * WHEEL_RADIUS - 5.)).bg(rgb(t::WHITE)));
            if !locked {
                let id = item.id.clone();
                let keys_item = id.clone();
                circle = circle.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    if this.draft.is_some() || this.graphic_edit.is_some() || this.selection.len() != 1 { return; }
                    if let Some(center) = this.chrome.measured.point(&target)
                        && let Some(item) = this.selected_item().filter(|item| item.id == id && !crate::editing::track_locked(&this.project, &id)).cloned()
                    {
                        this.u6d_grade_drag = Some(GradeDrag { item, control: GradeControl::Wheel(wheel, center), edit: None });
                        this.move_grade_drag(ev.position);
                        cx.stop_propagation();
                        cx.notify();
                    }
                })).on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.modifiers.modified() { return; }
                    let Some(item) = this.selected_item().filter(|item| item.id == keys_item
                        && !crate::editing::track_locked(&this.project, &keys_item)).cloned() else { return };
                    let Some(look) = crate::panels::color_look(&item) else { return };
                    let mut grade = crate::u6d_color::grade(&item, &look);
                    let balance = wheel.balance(&mut grade);
                    let (x, y) = puck(*balance);
                    let (x, y) = match ev.keystroke.key.as_str() {
                        "left" => (x - 0.05, y), "right" => (x + 0.05, y),
                        "up" => (x, y - 0.05), "down" => (x, y + 0.05),
                        "home" | "delete" | "backspace" => (0., 0.), _ => return,
                    };
                    set_puck(balance, x, y);
                    this.edit_with_selection(grade_edit(&item, grade), true);
                    cx.stop_propagation();
                    cx.notify();
                }));
            }
            let luma = Field { label: "Luma", value: f64::from(balance.y.unwrap_or_default()),
                min: -0.5, max: 0.5, step: 0.01, path };
            let controls = div().flex_1().min_w(px(0.)).child(label).child(self.numeric_row(item, luma, key, true, cx));
            body = body.child(flex_row().gap(px(t::SM)).child(circle).child(controls));
        }
        let saturation = Field { label: "Grade saturation", value: grade.saturation.into(), min: 0.,
            max: 2., step: 0.01, path: &["look", "grade", "saturation"] };
        body.child(self.numeric_row(item, saturation, "grade_saturation", true, cx))
    }
}

#[test]
fn u6d_wheels_save_color_balance_and_independent_luma() {
    use plastic_core::color;
    use plastic_core::model::Content;
    let mut project = crate::panels::u1_inspector_color::fixture(json!([{
        "id":"stills", "name":"Stills", "kind":"video", "visible":true, "muted":false,
        "items":[{"id":"plate", "name":"Plate", "type":"image", "media":"plate",
            "start":0, "end":705600000, "look":Look::default()}]
    }]), json!({"plate":{"name":"Plate","path":"plate.png","type":"image","width":320,"height":180}}));
    let edit = wheel_numeric_edit(&project.tracks[0].items[0], &["look", "grade", "gamma", "y"], 0.2).unwrap();
    ops::apply(&mut project, &edit).unwrap();
    let Content::Image { look, .. } = &project.tracks[0].items[0].content else { panic!("image lost") };
    let luma = look.grade.unwrap();
    let mut offset = luma;
    set_puck(Wheel::Offset.balance(&mut offset), 1., 0.);
    let item = project.tracks[0].items[0].clone();
    ops::apply(&mut project, &grade_edit(&item, offset)).unwrap();
    let Content::Image { look, .. } = &project.tracks[0].items[0].content else { panic!("image lost") };
    let stored = look.grade.unwrap();
    assert_eq!(stored.gamma.y, Some(0.2));
    assert_eq!(stored.offset.channels(), [0.5, -0.25, -0.25]);
    assert!(stored.lift.is_neutral() && stored.gain.is_neutral());
    let rgb = color::grade(&stored, [0.5; 3]);
    assert!(rgb[0] > rgb[1] && rgb[1] == rgb[2]);
    assert!(color::grade(&luma, [0.5; 3])[0] != 0.5);
}

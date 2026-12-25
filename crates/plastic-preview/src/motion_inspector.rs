use super::{Preview, button, flex_row, t};
use crate::editing::{FieldKey, TextField, track_locked};
use crate::{Context, Window, graphic_edit, ops};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, ClickEvent, Entity, FocusHandle, KeyDownEvent, RenderOnce, WeakEntity, prelude::*,
};
use gpui::{div, px, rgb, rgba};
use plastic_core::model::{Content, Item, MediaKind, Project, TextAnimation};
use serde_json::{Value, json};

#[path = "../../../tools/code-render/motion/templates/catalog.rs"]
pub(crate) mod templates;

#[cfg(test)]
#[path = "m5_motion_inspector.rs"]
mod tests;

type AnimationGroup = (&'static str, &'static [(&'static str, &'static str)]);
pub(crate) const TITLE_ANIMATIONS: &[AnimationGroup] = &[
    ("Basics", &[("none", "None"), ("fade", "Fade"), ("blur", "Blur In")]),
    ("Reveal", &[("typewriter", "Typewriter"), ("per-word", "Word by Word"), ("per-letter", "Letter by Letter"),
        ("tracking-in", "Tracking In"), ("scramble", "Scramble"), ("glitch", "Glitch")]),
    ("Move", &[("rise", "Rise Up"), ("drop", "Drop In"), ("slide-left", "Slide In Left"),
        ("slide-right", "Slide In Right"), ("settle-up", "Settle Up"), ("settle-down", "Settle Down"), ("wave", "Wave")]),
    ("Scale & Spin", &[("zoom-in", "Zoom In"), ("zoom-out", "Zoom Out"), ("pop", "Pop In"), ("bounce", "Bounce In"),
        ("focus-pop", "Focus Pop"), ("rotate-in", "Rotate In")]),
];

#[derive(Clone, Copy)]
pub(crate) enum TitleEdge { In, Out }

impl TitleEdge {
    pub(crate) fn current(self, item: &Item) -> Option<&TextAnimation> {
        let Content::Text { style, .. } = &item.content else { return None };
        match self { Self::In => style.animation.as_ref(), Self::Out => style.animation_out.as_deref() }
    }

    pub(crate) fn key(self) -> &'static str {
        match self { Self::In => "animation", Self::Out => "animation_out" }
    }

    pub(crate) fn fields(self) -> [&'static [&'static str]; 2] {
        match self {
            Self::In => [&["style", "animation", "duration"], &["style", "animation", "delay"]],
            Self::Out => [&["style", "animation_out", "duration"], &["style", "animation_out", "delay"]],
        }
    }

    pub(crate) fn patch(self, item: &Item, value: Value) -> ops::Op {
        let key = self.key();
        ops::Op::Patch { item: item.id.clone(), set: json!({"style":{key:value}}) }
    }

    pub(crate) fn preset(self, item: &Item, preset: &str) -> ops::Op {
        if preset == "none" { return self.patch(item, Value::Null); }
        let mut next = self.current(item).cloned().unwrap_or_else(|| TextAnimation {
            preset: String::new(), time: 0., delay: 0., duration: Some(0.6), extras: Default::default(),
        });
        next.preset = preset.to_owned();
        self.patch(item, json!(next))
    }
}

pub(super) fn title_animation(view: &Preview, item: &Item, cx: &mut Context<Preview>) -> Option<gpui::Div> {
    if !matches!(item.content, Content::Text { .. }) || view.selection.len() != 1 { return None; }
    let edge = if view.u6d_title_exit { TitleEdge::Out } else { TitleEdge::In };
    let measure = &view.chrome.measured;
    let locked = track_locked(&view.project, &item.id);
    let mut group = crate::panels::section("Animation");
    let mut tabs = flex_row();
    for (out, target, label) in [(false, "title_animate_in", "Entrance"), (true, "title_animate_out", "Exit")] {
        let control = t::keyboard_button(button(target, label)).when(out == view.u6d_title_exit, |b| b.bg(rgb(t::ACCENT)));
        tabs = tabs.child(measure.editor_action(control, target, cx, move |this, _, cx| { this.u6d_title_exit = out; cx.notify(); }));
    }
    group = group.child(tabs);
    for &(category, presets) in TITLE_ANIMATIONS {
        let mut choices = flex_row().flex_wrap().gap(px(t::XS));
        for &(preset, label) in presets {
            let id = item.id.clone();
            let current = edge.current(item).map_or("none", |animation| animation.preset.as_str());
            let control = button(preset, label).when(preset == current, |b| b.bg(rgb(t::ACCENT)));
            choices = choices.child(if locked { control.opacity(0.45) } else {
                measure.editor_action(t::keyboard_button(control), format!("title_{}_{}", edge.key(), preset), cx, move |this, _, cx| {
                    if let Some(item) = this.selected_item().filter(|item| item.id == id && !track_locked(&this.project, &id)) {
                        this.edit_with_selection(edge.preset(item, preset), true);
                        cx.notify();
                    }
                })
            });
        }
        group = group.child(category).child(choices);
    }
    let Some(current) = edge.current(item).filter(|a| a.preset != "none") else { return Some(group) };
    let max = (item.end - item.start).secs().max(0.05);
    for (target, label, value, path, min) in [
        ("title_animation_duration", "Duration", current.duration.unwrap_or(0.6), edge.fields()[0], 0.05),
        ("title_animation_delay", "Delay", current.delay, edge.fields()[1], 0.),
    ] {
        group = group.child(view.numeric_row(item, super::Field { label, value: value.into(), min, max, step: 0.05, path }, target, true, cx));
    }
    let mut easing = flex_row().flex_wrap().gap(px(t::XS)).child("Easing");
    for (value, label) in [("linear", "Linear"), ("ease-in", "Ease In"), ("ease-out", "Ease Out"), ("ease-in-out", "Ease In Out")] {
        let id = item.id.clone();
        let control = button(value, label).when(current.extras.get("easing").and_then(Value::as_str) == Some(value), |b| b.bg(rgb(t::ACCENT)));
        easing = easing.child(if locked { control.opacity(0.45) } else {
            measure.editor_action(t::keyboard_button(control), format!("title_{}_{}", edge.key(), value), cx, move |this, _, cx| {
                if let Some(item) = this.selected_item().filter(|item| item.id == id && !track_locked(&this.project, &id))
                    && edge.current(item).is_some()
                {
                    this.edit_with_selection(edge.patch(item, json!({"easing":value})), true);
                    cx.notify();
                }
            })
        });
    }
    Some(group.child(easing))
}

#[test]
fn every_text_animation_has_a_button() {
    for preset in plastic_core::motion::TEXT_ANIMATIONS {
        assert!(TITLE_ANIMATIONS.iter().any(|(_, choices)| choices.iter().any(|(id, _)| *id == preset)), "{preset} has no button");
    }
}

#[test]
fn u6d_title_animation_saves_independent_entry_and_exit() {
    use plastic_core::{model::Look, motion::text_frame, time::Time};
    let mut project = crate::panels::u1_inspector_color::fixture(json!([{
        "id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,
        "items":[{"id":"title","name":"Title","type":"text","text":"Title",
            "start":0,"end":Time::from_millis(3000),"style":{},"look":Look::default()}]
    }]), json!({}));
    let apply = |project: &mut Project, edit: &dyn Fn(&Item) -> ops::Op| {
        let op = edit(&project.tracks[0].items[0]);
        ops::apply(project, &op).unwrap();
    };
    apply(&mut project, &|item| TitleEdge::In.preset(item, "fade"));
    apply(&mut project, &|item| TitleEdge::Out.preset(item, "slide-right"));
    apply(&mut project, &|item| TitleEdge::Out.patch(item, json!({"duration":1.,"delay":0.25,"easing":"linear"})));
    let Content::Text { style, .. } = &project.tracks[0].items[0].content else { panic!("title lost") };
    let at = |ms| text_frame("Title", style, Time::from_millis(ms), Time::from_millis(3000)).1.unwrap();
    assert_eq!(at(0).opacity, 0.);
    assert_eq!(at(1000).opacity, 1.);
    assert_eq!(at(1000).dx, 0.);
    assert_eq!(at(2500).dx, 36.);
    apply(&mut project, &|item| TitleEdge::Out.preset(item, "none"));
    let title = &project.tracks[0].items[0];
    assert!(TitleEdge::Out.current(title).is_none());
    assert_eq!(TitleEdge::In.current(title).unwrap().preset, "fade");
}

pub(crate) fn composition<'a>(project: &'a Project, item: &Item) -> Option<(&'a str, &'a str)> {
    let Content::Code { media, .. } = &item.content else {
        return None;
    };
    let (id, media) = project.media.get_key_value(media)?;
    let MediaKind::Code { source, .. } = &media.kind else {
        return None;
    };
    Some((id, source))
}

pub(super) fn fields(view: &Preview, item: &Item, cx: &Context<Preview>) -> Option<Fields> {
    let (_, source) = composition(&view.project, item)?;
    let (template, data) = templates::restore(source)?;
    Some(Fields {
        editor: cx.entity().downgrade(),
        item: item.id.clone(),
        locked: track_locked(&view.project, &item.id),
        template,
        data,
    })
}

/// A template value as text to edit, whether that text has lines, and a short form to show.
pub(crate) fn field_text(schema: &Value, value: &Value) -> (String, bool, String) {
    let text = value.as_str().map_or_else(
        || if value.is_array() { serde_json::to_string_pretty(value).expect("JSON list") } else { value.to_string() },
        str::to_owned,
    );
    let multiline = schema["widget"] == "code" || schema["type"] == "array";
    let summary = match value.as_array() {
        Some(list) if list.iter().all(Value::is_number) => value.to_string(),
        Some(list) => format!("{} entries", list.len()),
        None if multiline => format!("{} lines", text.split('\n').count()),
        None if text.is_empty() => "Empty".into(),
        None => text.clone(),
    };
    (text, multiline, summary)
}

pub(crate) fn prepare_change(
    project: &Project,
    item: &str,
    base: &Value,
    key: &str,
    raw: &str,
) -> Result<Project> {
    let (ti, ii) = ops::find(project, item).context("motion graphic no longer exists")?;
    ensure!(
        !project.tracks[ti].locked,
        "the motion graphic's track is locked"
    );
    let (media_id, source) = composition(project, &project.tracks[ti].items[ii])
        .context("motion graphic no longer exists")?;
    let (template, data) =
        templates::restore(source).context("the motion graphic's source changed")?;
    ensure!(
        &data == base,
        "motion parameters changed while you were editing"
    );
    let mut params = data["params"]
        .as_object()
        .context("missing motion params")?
        .clone();
    params.insert(key.into(), template.parse_field(key, raw)?);
    let duration = data["duration"]
        .as_f64()
        .context("missing motion duration")?;
    let rendered = template.build(&params, duration)?.source;
    if rendered == source {
        return Ok(project.clone());
    }
    let mut next = project.clone();
    let shared = project.tracks.iter().flat_map(|t| &t.items).any(|other| {
        other.id != item
            && matches!(&other.content, Content::Code { media, .. } if media == media_id)
    });
    let mut media = project.media[media_id].clone();
    let MediaKind::Code { source, .. } = &mut media.kind else {
        unreachable!("code media")
    };
    *source = rendered;
    if shared {
        // Split, paste and duplicate can share code media. Only edit the selected item.
        let new_id = (1..)
            .map(|n| format!("{media_id}-motion-{n}"))
            .find(|id| !project.media.contains_key(id))
            .expect("free graphic id");
        ops::add_media(&mut next, &new_id, media)?;
        ops::apply(
            &mut next,
            &ops::Op::Patch {
                item: item.into(),
                set: json!({"media": new_id}),
            },
        )?;
    } else {
        next.media.insert(media_id.into(), media);
    }
    Ok(next)
}

impl Preview {
    fn apply_motion_field(&mut self, item: &str, draft: &Draft) -> Result<()> {
        ensure!(
            self.selected.as_deref() == Some(item),
            "select this motion graphic again"
        );
        ensure!(
            self.graphic_edit.is_none(),
            "another source edit is still checking"
        );
        let next = prepare_change(
            &self.project,
            item,
            &draft.base,
            &draft.key,
            &draft.field.text,
        )?;
        let checks = graphic_edit::changed_sources(&self.project, &next);
        self.approve_graphic_edit(checks, move |this| {
            this.commit_snapshot(next);
            this.note = None;
        });
        Ok(())
    }
}

#[derive(Clone)]
struct Draft {
    base: Value,
    key: String,
    field: TextField,
    error: Option<String>,
}

struct Form {
    focus: FocusHandle,
    draft: Option<Draft>,
}

#[derive(Clone)]
struct Target {
    editor: WeakEntity<Preview>,
    item: String,
}

impl Target {
    fn submit(&self, state: &Entity<Form>, cx: &mut App) {
        let Some(draft) = state.read(cx).draft.clone() else {
            return;
        };
        let result = self.editor.update(cx, |editor, cx| {
            let result = editor.apply_motion_field(&self.item, &draft);
            cx.notify();
            result
        });
        state.update(cx, |form, cx| {
            match result {
                Ok(Ok(())) => form.draft = None,
                Ok(Err(error)) => {
                    if let Some(draft) = &mut form.draft {
                        draft.error = Some(format!("{error:#}"));
                    }
                }
                Err(_) => form.draft = None,
            }
            cx.notify();
        });
    }
}

#[derive(gpui::IntoElement)]
pub(super) struct Fields {
    editor: WeakEntity<Preview>,
    item: String,
    locked: bool,
    template: templates::Template,
    data: Value,
}

impl RenderOnce for Fields {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(
            gpui::SharedString::from(format!("motion-params:{}", self.item)),
            cx,
            |_, cx| Form {
                focus: cx.focus_handle(),
                draft: None,
            },
        );
        let active = state.read(cx).draft.clone();
        let target = Target {
            editor: self.editor,
            item: self.item,
        };
        let mut section = div()
            .flex()
            .flex_col()
            .gap(px(t::SM))
            .mb(px(t::LG))
            .pb(px(t::MD))
            .border_b_1()
            .border_color(rgba(t::BORDER))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("Template · {}", self.template.id())),
            );
        for (key, schema) in self.template.fields() {
            let value = &self.data["params"][key];
            let description = schema["description"].as_str().unwrap_or_default();
            let (edit_text, multiline, summary) = field_text(schema, value);
            let title = div().text_color(rgb(t::SECONDARY)).child(key.clone());
            let mut row = div()
                .id(gpui::SharedString::from(format!("motion-field:{key}")))
                .flex()
                .flex_col()
                .gap(px(t::XS))
                .child(title)
                .child(
                    div()
                        .text_size(px(t::META))
                        .text_color(rgb(t::TERTIARY))
                        .child(description),
                );
            if let Some(draft) = active
                .as_ref()
                .filter(|draft| draft.key == *key && !self.locked)
            {
                row = row.child(field_editor(draft, &state, &target, cx));
            } else {
                let summary = div().min_w(px(0.)).truncate().child(summary);
                if self.locked {
                    row = row.child(summary);
                } else {
                    let state = state.clone();
                    let draft = Draft {
                        base: self.data.clone(),
                        key: key.clone(),
                        field: TextField::new(&edit_text, multiline),
                        error: None,
                    };
                    row = row.child(
                        t::keyboard_button(button("edit-motion-field", "Edit"))
                            .w_full()
                            .justify_between()
                            .child(summary)
                            .on_click(move |_: &ClickEvent, window, cx| {
                                state.update(cx, |form, cx| {
                                    form.draft = Some(draft.clone());
                                    window.focus(&form.focus);
                                    cx.notify();
                                });
                            }),
                    );
                }
            }
            section = section.child(row);
        }
        section
    }
}

fn field_editor(
    draft: &Draft,
    state: &Entity<Form>,
    target: &Target,
    cx: &App,
) -> impl IntoElement {
    let focus = state.read(cx).focus.clone();
    let multiline = draft.field.multiline;
    let mut text = draft.field.text.clone();
    let selection = draft.field.selection();
    let content = if selection.is_empty() {
        text.insert(draft.field.cursor, '│');
        gpui::StyledText::new(text)
    } else {
        gpui::StyledText::new(text).with_highlights([(
            selection,
            gpui::HighlightStyle {
                background_color: Some(rgb(t::ACCENT).into()),
                ..Default::default()
            },
        )])
    };
    let keyboard_state = state.clone();
    let keyboard_target = target.clone();
    let apply_state = state.clone();
    let apply_target = target.clone();
    let cancel_state = state.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(t::XS))
        .child(
            div()
                .id("motion-input")
                .track_focus(&focus)
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .min_h(px(if multiline { 68. } else { 26. }))
                .max_h(px(if multiline { 180. } else { 34. }))
                .p(px(t::XS))
                .border_1()
                .border_color(rgb(t::RING))
                .rounded(px(t::XS))
                .bg(rgb(t::PAGE))
                .when(multiline, |el| el.font_family("JetBrains Mono"))
                .child(content)
                .on_click(move |_, window, _| window.focus(&focus))
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    let paste = || crate::text_commands::paste(cx);
                    let pasted = (event.keystroke.modifiers.platform && event.keystroke.key == "v")
                        .then(paste)
                        .flatten();
                    let action = keyboard_state.update(cx, |form, cx| {
                        let action = form.draft.as_mut().map(|draft| {
                            let action = draft.field.key(&event.keystroke, || pasted);
                            if action == FieldKey::Edited {
                                draft.error = None;
                            }
                            action
                        });
                        if action == Some(FieldKey::Cancel) {
                            form.draft = None;
                        }
                        cx.notify();
                        action
                    });
                    match action {
                        Some(FieldKey::Commit) => keyboard_target.submit(&keyboard_state, cx),
                        Some(FieldKey::Copy(value)) => {
                            crate::text_commands::copy(cx, value)
                        }
                        _ => {}
                    }
                }),
        )
        .when(multiline, |el| {
            el.child(
                div()
                    .text_size(px(t::META))
                    .text_color(rgb(t::TERTIARY))
                    .child("Shift–Return adds a line."),
            )
        })
        .children(draft.error.clone().map(|error| {
            div()
                .text_size(px(t::META))
                .text_color(rgb(t::TEXT))
                .child(error)
        }))
        .child(
            flex_row()
                .child(
                    t::keyboard_button(button("apply-motion-field", "Apply"))
                        .on_click(move |_, _, cx| apply_target.submit(&apply_state, cx)),
                )
                .child(
                    t::keyboard_button(button("cancel-motion-field", "Cancel")).on_click(
                        move |_, _, cx| {
                            cancel_state.update(cx, |form, cx| {
                                form.draft = None;
                                cx.notify();
                            });
                        },
                    ),
                ),
        )
}

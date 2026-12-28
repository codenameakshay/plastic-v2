use super::*;
use crate::chrome::{flex_row, text_button};
use crate::editing::{FieldKey, TextField, track_locked};
use crate::theme as t;
use gpui::{Entity, FocusHandle, RenderOnce, WeakEntity};
use plastic_core::model::{Content, Item};
use serde_json::json;

pub(crate) fn shader_source_edit(item: &Item, base: &str, source: &str) -> Result<Op> {
    let Content::Shader(current) = &item.content else { anyhow::bail!("Select a shader clip.") };
    anyhow::ensure!(current.source == base, "The shader changed. Cancel and reopen the code editor.");
    anyhow::ensure!(source.len() <= 128 * 1024, "The shader source exceeds 128 KiB.");
    let mut next = current.as_ref().clone();
    next.source = source.to_owned();
    plastic_render::pass::validate_shader(&item.id, &next)?;
    Ok(Op::Patch { item: item.id.clone(), set: json!({"source":source}) })
}

#[derive(gpui::IntoElement, Clone)]
pub(crate) struct Editor {
    pub editor: WeakEntity<Preview>,
    pub item: String,
    pub source: String,
}

struct Draft { base: String, text: TextField, error: Option<String> }
struct State { focus: FocusHandle, draft: Option<Draft> }

impl Editor {
    fn apply(&self, state: &Entity<State>, cx: &mut App) {
        let Some(draft) = state.read(cx).draft.as_ref() else { return };
        let (base, source) = (draft.base.clone(), draft.text.text.clone());
        let result = self.editor.update(cx, |editor, cx| {
            let item = editor.selected_item().filter(|item| item.id == self.item && !track_locked(&editor.project, &item.id))
                .context("Select the unlocked shader again.")?;
            anyhow::ensure!(editor.draft.is_none() && editor.graphic_edit.is_none(), "Finish the active edit first.");
            let op = shader_source_edit(item, &base, &source)?;
            editor.edit_with_selection(op, true);
            cx.notify();
            Ok::<(), anyhow::Error>(())
        });
        state.update(cx, |state, cx| {
            match result {
                Ok(Ok(())) => state.draft = None,
                Ok(Err(err)) => {
                    if let Some(draft) = &mut state.draft { draft.error = Some(format!("{err:#}")); }
                }
                Err(_) => state.draft = None,
            }
            cx.notify();
        });
    }
}

impl RenderOnce for Editor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(gpui::SharedString::from(format!("shader-code-{}", self.item)), cx, |_, cx| {
            State { focus: cx.focus_handle(), draft: None }
        });
        let view = state.read(cx);
        let Some(draft) = &view.draft else {
            return div().child(t::keyboard_button(text_button("shader-edit-code", "Edit effect code…"))
                .on_click(move |_, window, cx| state.update(cx, |form, cx| {
                    let mut text = TextField::new(&self.source, true);
                    text.anchor = text.cursor;
                    form.draft = Some(Draft { base: self.source.clone(), text, error: None });
                    window.focus(&form.focus);
                    cx.notify();
                })));
        };
        let focus = view.focus.clone();
        let mut text = draft.text.text.clone();
        let selection = draft.text.selection();
        let styled = if selection.is_empty() {
            text.insert(draft.text.cursor, '│');
            gpui::StyledText::new(text)
        } else {
            gpui::StyledText::new(text).with_highlights([(selection, gpui::HighlightStyle {
                background_color: Some(rgb(t::ACCENT).into()), ..Default::default()
            })])
        };
        let keyboard_state = state.clone();
        let keyboard_editor = self.clone();
        let apply_state = state.clone();
        div().flex().flex_col().gap(px(t::XS)).child("Effect code")
            .child(div().id("shader-code-input").track_focus(&focus).tab_index(0).flex().flex_col()
                .min_h(px(96.)).max_h(px(228.)).overflow_y_scroll().p(px(t::SM)).rounded(px(t::XS))
                .bg(rgb(t::PAGE)).font_family("Menlo").text_size(px(t::META)).child(styled)
                .on_click(move |_, window, _| window.focus(&focus))
                .on_key_down(move |ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "tab" { return; }
                    cx.stop_propagation();
                    window.prevent_default();
                    let pasted = (ev.keystroke.key == "v" && ev.keystroke.modifiers.platform)
                        .then(|| crate::text_commands::paste(cx)).flatten();
                    let action = keyboard_state.update(cx, |form, cx| {
                        let action = form.draft.as_mut().map(|draft| {
                            let action = draft.text.code_key(&ev.keystroke, || pasted);
                            if action == FieldKey::Edited { draft.error = None; }
                            action
                        });
                        if action == Some(FieldKey::Cancel) { form.draft = None; }
                        cx.notify();
                        action
                    });
                    match action {
                        Some(FieldKey::Commit) => keyboard_editor.apply(&keyboard_state, cx),
                        Some(FieldKey::Copy(text)) => crate::text_commands::copy(cx, text),
                        _ => {}
                    }
                }))
            .children(draft.error.clone().map(|error| div().text_color(rgb(t::WARNING)).child(error)))
            .child(flex_row().child(t::keyboard_button(text_button("apply-shader-code", "Apply"))
                .tooltip(t::tip("Apply effect code (⌘Return)"))
                .on_click(move |_, _, cx| self.apply(&apply_state, cx)))
                .child(t::keyboard_button(text_button("cancel-shader-code", "Cancel"))
                    .on_click(move |_, _, cx| state.update(cx, |form, cx| { form.draft = None; cx.notify(); }))))
    }
}

#[test]
fn u6d_shader_code_rejects_invalid_source_before_replacing_it() {
    let original = "void main() { fragColor = vec4(0.5); }";
    let mut project = crate::panels::u1_inspector_color::fixture(json!([{
        "id":"effects","name":"Effects","kind":"video","visible":true,"muted":false,
        "items":[{"id":"shader","name":"Shader","type":"shader","source":original,
            "start":0,"end":705600000,"params":{},"amount":0.5}]
    }]), json!({}));
    let item = &project.tracks[0].items[0];
    assert!(shader_source_edit(item, original, "void main() { missing_symbol(); }").is_err());
    let valid = "void main() {\n    fragColor = vec4(0.25);\n}";
    let op = shader_source_edit(item, original, valid).unwrap();
    ops::apply(&mut project, &op).unwrap();
    let item = &project.tracks[0].items[0];
    let Content::Shader(shader) = &item.content else { panic!("shader lost") };
    assert_eq!(shader.source, valid);
    assert_eq!(shader.amount, 0.5);
    assert!(shader_source_edit(item, original, original).is_err(), "stale draft overwrote the shader");
}

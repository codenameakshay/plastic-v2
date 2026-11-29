use super::*;
use f2_questions::Question;

impl Preview {
    fn submit_chat_answer(
        &mut self,
        request: &Arc<Question>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = &mut self.chat else { return };
        let Some(pending) = chat.conversation.pending_question(request) else {
            return;
        };
        let answers = pending.answers();
        match chat.conversation.answer(request, &answers) {
            Ok(()) => {
                chat.answer_field = None;
                window.focus(&chat.focus);
                chat.jump_to_latest();
            }
            Err(error) => {
                if let Some(pending) = chat.conversation.pending_question(request) {
                    pending.error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }

    pub(super) fn chat_answer_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.key == "tab" {
            return false;
        }
        let Some(chat) = &mut self.chat else {
            return false;
        };
        let Some((request, index)) = chat.answer_field.clone() else {
            return true;
        };
        let Some(pending) = chat.conversation.pending_question(&request) else {
            return true;
        };
        let Some(field) = pending.fields[index].custom.as_mut() else {
            return true;
        };
        let result = field.key(key, || {
            crate::text_commands::paste(cx)
        });
        match result {
            editing::FieldKey::Commit => self.submit_chat_answer(&request, window, cx),
            editing::FieldKey::Cancel => window.focus(&chat.focus),
            editing::FieldKey::Copy(text) => {
                crate::text_commands::copy(cx, text)
            }
            _ => {
                pending.error = None;
            }
        }
        true
    }

    pub(super) fn chat_question(
        &self,
        chat: &Chat,
        pending: &PendingQuestion,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(t::SM))
            .p(px(t::MD))
            .rounded(px(t::MD))
            .bg(rgb(t::RAISED))
            .border_l_2()
            .border_color(rgb(t::WARNING))
            .child(
                div()
                    .text_size(px(t::META))
                    .text_color(rgb(t::WARNING))
                    .child("Waiting for your reply"),
            );
        for (index, (prompt, field)) in pending
            .request
            .prompts
            .iter()
            .zip(&pending.fields)
            .enumerate()
        {
            let mut group = div()
                .flex()
                .flex_col()
                .gap(px(t::XS))
                .when(!prompt.header.is_empty(), |group| {
                    group.child(
                        div()
                            .text_size(px(t::META))
                            .text_color(rgb(t::SECONDARY))
                            .child(prompt.header.clone()),
                    )
                })
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(prompt.question.clone()),
                );
            if prompt.multiple && !prompt.options.is_empty() {
                group = group.child(
                    div()
                        .text_size(px(t::META))
                        .text_color(rgb(t::SECONDARY))
                        .child("Choose one or more"),
                );
            }
            for (option, text) in prompt.options.iter().enumerate() {
                let request = pending.request.clone();
                let selected = field.options.contains(&option);
                let label = if selected {
                    format!("✓ {}", text.label)
                } else {
                    text.label.clone()
                };
                let multiple = prompt.multiple;
                group = group.child(
                    t::keyboard_button(button(("chat-answer-option", index * 16 + option), label))
                        .h_auto()
                        .w_full()
                        .min_h(px(28.))
                        .whitespace_normal()
                        .justify_start()
                        .when(selected, |button| button.border_color(rgb(t::RING)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(chat) = &mut this.chat
                                && let Some(pending) = chat.conversation.pending_question(&request)
                            {
                                let field = &mut pending.fields[index];
                                field.custom = None;
                                if !multiple {
                                    field.options.clear();
                                }
                                if !field.options.remove(&option) {
                                    field.options.insert(option);
                                }
                                pending.error = None;
                                cx.notify();
                            }
                        })),
                );
                if !text.description.is_empty() {
                    group = group.child(
                        div()
                            .px(px(t::XS))
                            .text_size(px(t::META))
                            .text_color(rgb(t::SECONDARY))
                            .child(text.description.clone()),
                    );
                }
            }
            if prompt.other {
                let editing = match &chat.answer_field {
                    Some((request, field)) => {
                        Arc::ptr_eq(request, &pending.request) && *field == index
                    }
                    None => false,
                };
                if let Some(custom) = &field.custom
                    && editing
                {
                    group = group.child(
                        div()
                            .id(("chat-answer-input", index))
                            .track_focus(&chat.answer_focus)
                            .px(px(t::SM))
                            .py(px(t::XS))
                            .border_1()
                            .border_color(rgb(t::RING))
                            .child(field_text(
                                custom,
                                chat.answer_focus.is_focused(window),
                                "Type your answer…",
                            ))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(chat) = &this.chat {
                                    window.focus(&chat.answer_focus);
                                    cx.notify();
                                }
                            })),
                    );
                } else {
                    let request = pending.request.clone();
                    let label = field
                        .custom
                        .as_ref()
                        .map(|text| text.text.trim())
                        .filter(|text| !text.is_empty())
                        .map_or_else(
                            || {
                                if prompt.options.is_empty() {
                                    "Enter answer".into()
                                } else {
                                    "Other…".into()
                                }
                            },
                            str::to_owned,
                        );
                    group = group.child(
                        t::keyboard_button(button(("chat-answer-other", index), label))
                            .h_auto()
                            .min_h(px(28.))
                            .justify_start()
                            .whitespace_normal()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(chat) = &mut this.chat
                                    && let Some(pending) =
                                        chat.conversation.pending_question(&request)
                                {
                                    let field = &mut pending.fields[index];
                                    field.options.clear();
                                    field
                                        .custom
                                        .get_or_insert_with(|| editing::TextField::new("", false));
                                    pending.error = None;
                                    chat.answer_field = Some((request.clone(), index));
                                    window.focus(&chat.answer_focus);
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
            card = card.child(group);
        }
        let request = pending.request.clone();
        card.children(
            pending
                .error
                .as_ref()
                .map(|error| div().text_color(rgb(t::WARNING)).child(error.clone())),
        )
        .child(div().child(
            t::keyboard_button(button("chat-answer-send", "Send answer")).on_click(cx.listener(
                move |this, _, window, cx| this.submit_chat_answer(&request, window, cx),
            )),
        ))
    }
}

use super::*;
use gpui::{Entity, RenderOnce, WeakEntity};

#[cfg(test)]
#[path = "gui2_caption_preset_tests.rs"]
mod gui2_tests;

pub(crate) fn subject_preset(id: &str) -> bool {
    matches!(
        id.strip_suffix("-v2").unwrap_or(id),
        "behind-subject"
            | "landmark"
            | "margin-type"
            | "poster-stack"
            | "soft-script"
            | "chrome-italic"
            | "scrapbook-cutout"
            | "marker-circle"
            | "neo-brutal"
            | "hero-world-wall"
    )
}

pub(crate) fn adjacent(item: Option<&Item>, delta: i32) -> Option<String> {
    let item = item?;
    let Content::Caption { style, .. } = &item.content else {
        return None;
    };
    Some(cycle(&plastic_render::caption::preset_ids(), &style.preset, delta).to_owned())
}

pub(crate) fn preset_edit(project: &Project, selected: &str, all: bool, preset: &str) -> (Op, usize) {
    let behind = subject_preset(preset);
    let mut layer_targets = Vec::new();
    let mut styles = Vec::new();
    for item in project.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.items) {
        if (all || item.id == selected)
            && let Content::Caption { style, .. } = &item.content
        {
            // A non-subject style only clears composition tied to the caption's
            // own prior preset. Keep separately authored subject layering.
            if behind || subject_preset(&style.preset) {
                layer_targets.push(item.id.clone());
            }
            styles.push(Op::Patch {
                item: item.id.clone(),
                set: serde_json::json!({"style":{"preset":preset}}),
            });
        }
    }
    let count = styles.len();
    let mut ops = if layer_targets.is_empty() {
        Vec::new()
    } else {
        caption_layer::composition_edits(project, &layer_targets, behind)
    };
    ops.extend(styles);
    (Op::Batch { ops }, count)
}

#[derive(Clone)]
pub(super) struct Receipt {
    version: u64,
    item: String,
    preset: String,
    count: usize,
}

impl Preview {
    pub(super) fn apply_caption_preset(&mut self, preset: String) -> Option<Receipt> {
        if self.graphic_edit.is_some() || self.draft.is_some() {
            return None;
        }
        let item = self.selected_item()?.id.clone();
        if crate::editing::track_locked(&self.project, &item) {
            return None;
        }
        let (op, count) = preset_edit(&self.project, &item, self.caption_preset_all, &preset);
        let before = self.project_edit_version;
        self.edit_with_selection(op, true);
        let version = self.project_edit_version;
        (before != version).then_some(Receipt {
            version,
            item,
            preset,
            count,
        })
    }

    fn preset_is_latest(&self, receipt: &Receipt) -> bool {
        !self.history.is_empty()
            && self.selected.as_deref() == Some(receipt.item.as_str())
            && self.graphic_edit.is_none()
            && self.draft.is_none()
            && self.project_edit_version == receipt.version
    }

    fn narrow_caption_preset(&mut self, receipt: &Receipt) {
        if self.read_only() { return; }
        if !self.preset_is_latest(receipt) {
            return;
        }
        if keep_only_selected(&mut self.project, &mut self.history, receipt) {
            self.after_edit();
        }
    }
}

fn keep_only_selected(project: &mut Project, history: &mut Vec<HistoryState>, receipt: &Receipt) -> bool {
    let Some(base) = history.last().map(|entry| &entry.project) else {
        return false;
    };
    let (op, _) = preset_edit(base, &receipt.item, false, &receipt.preset);
    let Ok(next) = prepare_project_edit(base, &op) else {
        return false;
    };
    if !locked_items_unchanged(project, &next.project) {
        return false;
    }
    // Replace this edit instead of adding a second undo step.
    if next.project == *base {
        history.pop();
    }
    *project = next.project;
    true
}

#[derive(gpui::IntoElement)]
pub(super) struct Controls(pub WeakEntity<Preview>, pub bool);

fn preset_catalog(browse: bool) -> Vec<&'static str> {
    if browse { plastic_render::caption::preset_ids() } else { Vec::new() }
}

#[test]
fn u6d_caption_presets_view_exposes_the_full_catalog() {
    assert!(preset_catalog(false).is_empty());
    let choices = preset_catalog(true);
    assert!(choices.contains(&"classic"));
    assert!(choices.contains(&"hero-world-wall"));
    assert!(choices.contains(&"behind-subject"));
    assert_eq!(choices.len(), plastic_render::caption::preset_ids().len());
}

impl RenderOnce for Controls {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let receipt = window.use_state(cx, |_, _| None::<Receipt>);
        let Some(editor) = self.0.upgrade() else {
            return div();
        };
        let view = editor.read(cx);
        let Some(item) = view.selected_item() else {
            return div();
        };
        let Content::Caption { style, .. } = &item.content else {
            return div();
        };
        let measure = view.chrome.measured.clone();
        let action = |target: &'static str, label, preset: String| {
            let editor = self.0.clone();
            let receipt = receipt.clone();
            let item_id = item.id.clone();
            measure
                .action(t::keyboard_button(button(target, label).h(px(28.))
                    .when(target.starts_with("caption_subject_"), |button| button.px(px(t::XS)))),
                    target, move |_, cx| {
                    if let Ok(result) = editor.update(cx, |view, cx| {
                        if view.selected.as_deref() != Some(item_id.as_str()) {
                            return None;
                        }
                        let result = view.apply_caption_preset(preset.clone());
                        cx.notify();
                        result
                    }) {
                        receipt.update(cx, |slot, cx| {
                            *slot = result;
                            cx.notify();
                        });
                    }
                })
        };
        let mut result = div().flex_none().flex().flex_col().gap(px(t::MD)).child(
            row()
                .child("Caption preset")
                .child(action(
                    "caption_preset_prev",
                    "‹",
                    adjacent(Some(item), -1).unwrap(),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .child(style.preset.clone()),
                )
                .child(action(
                    "caption_preset_next",
                    "›",
                    adjacent(Some(item), 1).unwrap(),
                )),
        );
        if let Some(latest) = receipt
            .read(cx)
            .as_ref()
            .filter(|r| view.preset_is_latest(r))
        {
            let effect = |target, label, narrow| {
                let editor = self.0.clone();
                let receipt: Entity<Option<Receipt>> = receipt.clone();
                let latest = latest.clone();
                measure
                    .action(t::keyboard_button(button(target, label)), target, move |_, cx| {
                        let _ = editor.update(cx, |view, cx| {
                            if view.preset_is_latest(&latest) {
                                if narrow {
                                    view.narrow_caption_preset(&latest);
                                } else {
                                    view.undo();
                                }
                                cx.notify();
                            }
                        });
                        receipt.update(cx, |slot, cx| {
                            *slot = None;
                            cx.notify();
                        });
                    })
            };
            let mut notice = flex_row().flex_none()
                .flex_wrap()
                .child(if latest.count == 1 {
                    "Applied to this caption".into()
                } else {
                    format!("Applied to {} captions", latest.count)
                })
                .child(effect("caption_preset_undo", "Undo", false));
            if latest.count > 1 {
                notice = notice.child(effect("caption_preset_only", "Only this one", true));
            }
            result = result.child(notice);
        }
        let catalog = preset_catalog(self.1);
        if !catalog.is_empty() {
            let mut choices = flex_row().flex_wrap().gap(px(t::XS));
            for preset in catalog {
                let target = gpui::SharedString::from(format!("caption_preset_{preset}"));
                let label = gpui::SharedString::from(preset.replace('-', " "));
                let editor = self.0.clone();
                let receipt = receipt.clone();
                let item_id = item.id.clone();
                let control = t::keyboard_button(crate::chrome::text_button(target.clone(), label))
                    .when(style.preset == preset, |control| control.bg(rgb(t::ACCENT)));
                choices = choices.child(measure.action(control, target.to_string(), move |_, cx| {
                    if let Ok(result) = editor.update(cx, |view, cx| {
                        if view.selected.as_deref() != Some(item_id.as_str()) { return None; }
                        let result = view.apply_caption_preset(preset.into());
                        cx.notify();
                        result
                    }) {
                        receipt.update(cx, |slot, cx| { *slot = result; cx.notify(); });
                    }
                }));
            }
            return result.child(choices);
        }
        let mut subjects = flex_row().gap(px(t::XS)).flex_wrap();
        for (id, label, target) in [
            ("landmark", "Landmark", "caption_subject_landmark"),
            ("margin-type", "Margin Type", "caption_subject_margin_type"),
            (
                "poster-stack",
                "Poster Stack",
                "caption_subject_poster_stack",
            ),
        ] {
            subjects = subjects.child(action(
                target,
                label,
                id.into(),
            ));
        }
        result.child(div().flex().flex_col().gap(px(t::XS))
            .child(crate::chrome::meta_text("Behind subject")).child(subjects))
    }
}

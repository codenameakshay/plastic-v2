use super::*;
use crate::chrome::{flex_row, heading, text_button};
use crate::icons::Icon;
use crate::theme as t;
use gpui::{AnyElement, Div, Stateful};
use plastic_core::model::Media;
use std::collections::BTreeMap;

pub(crate) struct DeleteMedia {
    entries: BTreeMap<String, Media>,
}

pub(crate) fn delete_media_from_project(project: &mut plastic_core::model::Project, id: &str) -> Result<()> {
    let matte_user = project
        .tracks
        .iter()
        .flat_map(|track| &track.items)
        .find(|item| {
            crate::panels::look_of(item)
                .and_then(|look| look.matte.as_ref())
                .is_some_and(|matte| matte.media == id)
        });
    if let Some(item) = matte_user {
        anyhow::bail!("media {id} is used as a matte by item {}", item.id);
    }
    ops::remove_media(project, id)
}

impl Preview {
    pub(crate) fn begin_media_delete(&mut self, ids: impl IntoIterator<Item = String>) {
        let entries: BTreeMap<_, _> = ids.into_iter().filter_map(|id| {
            let entry = self.project.media.get(&id)?.clone();
            Some((id, entry))
        }).collect();
        if entries.is_empty() { return; }
        let mut candidate = self.project.clone();
        for id in entries.keys() {
            if let Err(error) = delete_media_from_project(&mut candidate, id) {
                self.note = Some(format!("Cannot delete media: {error:#}"));
                return;
            }
        }
        self.chrome.library_menu = None;
        self.chrome.media_delete = Some(DeleteMedia { entries });
    }

    pub(crate) fn finish_media_delete(&mut self, confirm: bool, window: &mut Window) {
        let Some(pending) = self.chrome.media_delete.take() else {
            return;
        };
        if !confirm { return; }
        let mut next = self.project.clone();
        for (id, item) in &pending.entries {
            if next.media.get(id) != Some(item) {
                self.note = Some("The media changed. Select it and try again.".into());
                return;
            }
            if let Err(error) = delete_media_from_project(&mut next, id) {
                self.note = Some(format!("Cannot delete media: {error:#}"));
                return;
            }
        }
        if self.browser_selected.as_ref().is_some_and(|id| pending.entries.contains_key(id)) {
            self.close_source_preview(window);
        }
        self.commit_snapshot(next);
        self.note = Some("Removed from Library · Undo to restore".into());
    }

    pub(crate) fn library_choose(&self, id: &str, n: usize, cx: &Context<Self>) -> Stateful<Div> {
        let on = self.chrome.library_selected.contains(id);
        let id = id.to_owned();
        self.chrome.measured.editor_action(
            t::keyboard_button(text_button(
                ("library-choose", n),
                if on { "✓" } else { "○" },
            ))
            .tooltip(t::tip(if on { "Deselect media" } else { "Select media" })).bg(gpui::rgba(t::BADGE)),
            format!("library_choose_{n}"), cx, move |this, _, cx| {
                cx.stop_propagation();
                if !this.chrome.library_selected.remove(&id) {
                    this.chrome.library_selected.insert(id.clone());
                }
                cx.notify();
            },
        )
    }

    pub(crate) fn library_card_menu(
        &self,
        id: &str,
        n: usize,
        missing: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        use crate::chrome::{menu_row, menu_separator, menu_surface};
        let shown = self.chrome.library_menu.as_deref() == Some(id);
        let toggle_id = id.to_owned();
        let trigger = format!("library_menu_{n}");
        let trigger_icon = t::keyboard_button(t::icon_control(("library-menu", n), Icon::More, shown))
            .when(!shown, |icon| icon.tooltip(t::measured_tip("Media actions", &self.chrome.measured)));
        let more = self.chrome.measured.editor_action(
            trigger_icon.bg(gpui::rgba(t::BADGE)),
            trigger.clone(), cx, move |this, _, cx| {
                cx.stop_propagation();
                this.chrome.library_menu = (this.chrome.library_menu.as_deref() != Some(toggle_id.as_str()))
                    .then(|| toggle_id.clone());
                cx.notify();
            },
        );
        if !shown { return more.into_any_element(); }
        let insert_id = id.to_owned();
        let insert = self.chrome.measured.editor_action(
            menu_row(("library-insert", n), Icon::Plus, "Insert at playhead", "", false),
            format!("library_insert_{n}"), cx, move |this, window, cx| {
                cx.stop_propagation();
                this.chrome.library_menu = None;
                this.chrome.search_active = false;
                this.browser_selected = Some(insert_id.clone());
                this.add_browser_media(&insert_id);
                window.focus(&this.focus);
                cx.notify();
            },
        );
        let select_id = id.to_owned();
        let select = self.chrome.measured.editor_action(
            menu_row(("library-choose-menu", n), Icon::Plus,
                if self.chrome.library_selected.contains(id) { "Deselect media" } else { "Select media" }, "", false),
            format!("library_choose_menu_{n}"), cx, move |this, _, cx| {
                cx.stop_propagation();
                this.chrome.library_menu = None;
                if !this.chrome.library_selected.remove(&select_id) {
                    this.chrome.library_selected.insert(select_id.clone());
                }
                cx.notify();
            },
        );
        let ident = id.to_owned();
        let remove = self.chrome.measured.editor_action(
            menu_row("library-delete-card", Icon::Delete, "Delete media…", "", true), "library_delete_card", cx,
            move |this, _, cx| {
                cx.stop_propagation();
                this.begin_media_delete([ident.clone()]);
                cx.notify();
            },
        );
        let download = crate::w2_media_save::MediaSave::asset(&self.project, &self.dir, id).map(|save| {
            self.chrome.measured.editor_action(
                menu_row("library-download", Icon::Download, "Download…", "", false), "library_download", cx,
                move |this, window, cx| {
                    cx.stop_propagation();
                    this.chrome.library_menu = None;
                    save.clone().prompt(this, window, cx);
                    cx.notify();
                },
            )
        });
        let locate = missing.then(|| {
            let id = id.to_owned();
            self.chrome.measured.editor_action(
                menu_row("library-relink", Icon::Library, "Locate file…", "", false), "library_relink", cx,
                move |this, window, cx| {
                    cx.stop_propagation();
                    this.chrome.library_menu = None;
                    this.ask_library_relink(Some(id.clone()));
                    window.focus(&this.focus);
                    cx.notify();
                },
            )
        });
        let insights = (!missing && self.project.media.get(id).is_some_and(crate::w2_library_insights::can_analyze)).then(|| {
            let id = id.to_owned();
            menu_row("library-analysis", Icon::Search, "Insights", "", false)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.show_library_insights(&id);
                    cx.notify();
                }))
        });
        div().relative().child(more).child(
            div().absolute().size(px(0.))
                .when(self.chrome.library_list, |anchor| anchor.left_full().ml(px(t::MD)).top_0())
                .when(!self.chrome.library_list, |anchor| anchor.top_full().right_0())
                .child(gpui::deferred(
                gpui::anchored().anchor(if self.chrome.library_list { gpui::Corner::TopLeft } else { gpui::Corner::TopRight })
                    .snap_to_window_with_margin(px(t::MD)).child(
                    menu_surface(("library-menu-popover", n))
                        .on_mouse_down_out(cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            if !this.chrome.measured.contains(&trigger, &event.position) {
                                this.chrome.library_menu = None;
                                cx.notify();
                            }
                        }))
                        .when(self.chrome.library_list, |menu| menu.child(insert).child(select))
                        .children(locate).children(download).children(insights)
                        .child(menu_separator()).child(remove),
                ),
            ).priority(1)),
        ).into_any_element()
    }

    pub(crate) fn library_batch_actions(
        &self,
        visible: Vec<String>,
        missing: bool,
        cx: &Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let button = |id, label| t::keyboard_button(text_button(id, label));
        let select = self.chrome.measured.editor_action(button("library-select-all", "Select all"), "library_select_all",
            cx, move |this, _, cx| {
                this.chrome.library_selected.extend(visible.iter().cloned());
                cx.notify();
            },
        );
        let clear = self.chrome.measured.editor_action(button("library-clear", "Clear"), "library_clear",
            cx, |this, _, cx| {
                this.chrome.library_selected.clear();
                cx.notify();
            },
        );
        let delete = self.chrome.measured.editor_action(button("library-delete-batch", "Delete…"), "library_delete_batch",
            cx, |this, _, cx| {
                this.begin_media_delete(this.chrome.library_selected.clone());
                cx.notify();
            },
        );
        let folder = self.chrome.measured.editor_action(button("library-locate-folder", "Locate folder…"), "library_locate_folder",
            cx, |this, window, cx| {
                this.ask_library_relink(None);
                window.focus(&this.focus);
                cx.notify();
            },
        );
        let storage = button("library-storage", "Storage…")
            .on_click(cx.listener(|this, _, _, cx| {
                this.chrome.library_more = false;
                this.chrome.storage.open = true;
                cx.notify();
            }));
        let insights = self.chrome.measured.editor_action(
            t::keyboard_button(button("library-insight-search", "Search insights…")), "library_insight_search",
            cx, |this, window, cx| {
                this.chrome.library_more = false;
                this.ask(
                    "Search speech, visual labels, or on-screen text",
                    "",
                    String::new(),
                    DialogEdit::LibraryInsightQuery,
                );
                window.focus(&this.focus);
                cx.notify();
            },
        );
        let reference = button("library-reference", "Reference link…")
            .on_click(cx.listener(|this, _, window, cx| {
                if this.no_activate { return; }
                this.chrome.library_more = false;
                this.ask(
                    "Paste a YouTube, TikTok or Instagram link",
                    "",
                    String::new(),
                    DialogEdit::LibraryReference,
                );
                window.focus(&this.focus);
                cx.notify();
            },
        ));
        let more = self.chrome.measured.editor_action(
            t::icon_button("library-toolbar-more", Icon::More, "Library options", self.chrome.library_more),
            "library_toolbar_more", cx, |this, _, cx| {
                this.chrome.library_more = !this.chrome.library_more;
                this.chrome.library_menu = None;
                cx.notify();
            });
        let toolbar = div().relative().flex_none().child(more).when(self.chrome.library_more, |more| {
            more.child(div().absolute().top_full().right_0().size(px(0.)).child(gpui::deferred(
                gpui::anchored().anchor(gpui::Corner::TopRight).snap_to_window_with_margin(px(t::MD)).child(
                    div().id("library-toolbar-options").w(px(166.)).flex().flex_col().gap(px(t::XS))
                        .p(px(t::XS)).occlude().bg(rgb(t::DIALOG)).rounded(px(t::PANEL_RADIUS)).shadow_lg()
                        .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                            if !this.chrome.measured.contains("library_toolbar_more", &event.position) {
                                this.chrome.library_more = false;
                                cx.notify();
                            }
                        }))
                        .child(storage).child(insights).child(reference)
                        .child(button("library-view-mode", if self.chrome.library_list { "Grid view" } else { "List view" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.chrome.library_list = !this.chrome.library_list;
                                this.chrome.library_more = false;
                                cx.notify();
                            })))
                )).priority(1)))
        });
        let selecting = !self.chrome.library_selected.is_empty();
        let actions = div().px(px(t::LG)).flex_none().when(selecting || missing, |panel|
            panel.child(flex_row().gap(px(t::XS)).flex_wrap()
                .when(selecting, |row| row.child(select).child(clear).child(delete))
                .when(missing, |row| row.child(folder))));
        (toolbar.into_any_element(), actions.into_any_element())
    }

    pub(crate) fn media_delete_confirmation(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pending = self.chrome.media_delete.as_ref()?;
        self.chrome.measured.clear_actions();
        let name = if pending.entries.len() == 1 {
            pending.entries.values().next()?.name.clone()
        } else {
            format!("{} media files", pending.entries.len())
        };
        let ctrl = |id, label, confirm| {
            self.chrome.measured.editor_action(
            t::keyboard_button(text_button(id, label)), id, cx, move |this, window, cx| {
                this.finish_media_delete(confirm, window);
                cx.notify();
                },
            )
        };
        Some(div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099)).flex()
            .items_center().justify_center()
            .child(div().w(px(388.)).p(px(20.)).bg(rgb(t::DIALOG)).rounded(px(t::LG))
                .child(heading("Delete media?"))
                .child(format!("Remove {name} from the Library? The original files are kept."))
                .child(flex_row().justify_end().gap(px(t::SM))
                    .child(ctrl("library_delete_cancel", "Cancel", false))
                                .child(ctrl("library_delete_confirm", "Delete", true)),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Content, Look, MatteRef, MediaKind};
    use plastic_core::time::Time;

    #[test]
    fn catalog_delete_refuses_non_video_matte_references() {
        let mut project = crate::tests::project();
        for (id, kind) in [
            (
                "image",
                MediaKind::Image {
                    width: 32,
                    height: 16,
                },
            ),
            (
                "mask",
                MediaKind::Video {
                    width: 32,
                    height: 16,
                    duration: Time::from_millis(1000),
                    has_audio: false,
                },
            ),
        ] {
            project.media.insert(
                id.into(),
                Media {
                    name: id.into(),
                    path: format!("{id}.mp4").into(),
                    kind,
                },
            );
        }
        let look = Look {
            matte: Some(MatteRef {
                media: "mask".into(),
                first: Time::ZERO,
                invert: false,
            }),
            ..Look::default()
        };
        project.tracks[0].items[0].content = Content::Image {
            media: "image".into(),
            look,
        };

        assert!(delete_media_from_project(&mut project, "mask").is_err());
        assert!(project.media.contains_key("mask"));
    }

    #[test]
    fn catalog_delete_snapshot_can_be_undone_and_redone() {
        let mut project = crate::tests::project();
        project.media.insert(
            "unused".into(),
            Media {
                name: "Unused".into(),
                path: "unused.mp4".into(),
                kind: MediaKind::Video {
                    width: 32,
                    height: 16,
                    duration: Time::from_millis(1000),
                    has_audio: false,
                },
            },
        );
        let mut selected = None;
        let mut history = UndoSteps::default();
        let mut future = UndoSteps::default();
        let mut next = project.clone();
        delete_media_from_project(&mut next, "unused").unwrap();
        assert!(crate::commit_project_edit(
            &mut project,
            &mut selected,
            &mut history,
            &mut future,
            crate::HistoryState {
                project: next,
                selected: None
            }
        ));
        assert!(!project.media.contains_key("unused"));
        assert!(crate::commit_history(
            &mut project,
            &mut selected,
            &mut history,
            &mut future
        ));
        assert!(project.media.contains_key("unused"));
        assert!(crate::commit_history(
            &mut project,
            &mut selected,
            &mut future,
            &mut history
        ));
        assert!(!project.media.contains_key("unused"));
    }
}

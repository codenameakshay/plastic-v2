use super::*;
use crate::app::ProofTimeline;
use crate::chrome::{flex_row, heading, text_button};
use crate::theme as t;
use gpui::{AnyElement, Keystroke, Pixels, Point};
use plastic_core::model::Track;
use plastic_core::time::Time;
use timeline::track_edits;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GapSelection {
    pub track: String,
    pub range: (Time, Time),
}

impl GapSelection {
    pub fn at(track: &Track, at: Time) -> Option<Self> {
        Some(Self { track: track.id.clone(), range: track_edits::gap_at(track, at)? })
    }

    pub fn close(&self, project: &Project) -> Option<Op> {
        let track = project.tracks.iter().find(|track| track.id == self.track)?;
        track_edits::close_gap_op(track, self.range.0, self.range)
    }
}

#[derive(gpui::Action, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[action(namespace = timeline, no_json)]
pub(crate) enum Shortcut {
    #[default]
    Mute,
    Transition,
    Delete,
    KeyframeLanes,
    RemoveSilences,
}

impl Shortcut {
    #[cfg(test)]
    pub fn from_key(key: &Keystroke) -> Option<Self> {
        match crate::x2_bindings::Bindings::default().command(key) {
            Some(crate::x2_bindings::Command::Timeline(action)) => Some(action),
            _ => None,
        }
    }
}

impl Preview {
    pub(crate) fn timeline_shortcuts_ready(&self, window: &Window) -> bool {
        if self.transcript_edit.is_some() || self.transcript_search_focused(window) { return false; }
        let width = f32::from(window.viewport_size().width);
        !self.editor_modal_open() && !self.close_prompt.visible() && self.prompt.is_none()
            && self.inline.is_none() && self.numeric_input.is_none() && !self.export_dialog
            && self.chrome.project_page.is_none() && !self.chrome.help
            && !(self.chrome.search_active && self.chrome.panel_open(chrome::SidePanel::Library, width))
            && !(self.chat.as_ref().is_some_and(|chat| chat.composer_focused(window))
                && self.chrome.panel_open(chrome::SidePanel::Chat, width))
    }

    pub(crate) fn run_timeline_shortcut(&mut self, action: Shortcut, window: &Window) {
        match action {
            Shortcut::Mute => self.clip_audio_action(None, false),
            Shortcut::Transition => self.transition_at_playhead(window),
            Shortcut::KeyframeLanes => self.toggle_keyframe_lanes(),
            Shortcut::RemoveSilences => self.remove_selected_silences(self.selection_ids()),
            Shortcut::Delete if self.selection_ids().is_empty() && self.chrome.selected_gap.is_some() =>
                self.close_selected_gap(),
            Shortcut::Delete => self.delete_selected(),
        }
    }

    pub(crate) fn proof_timeline(&mut self, action: ProofTimeline, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if let ProofTimeline::ReplacementSeek(time) = action {
            anyhow::ensure!(self.seek_replacement_source(time), "no replacement preview at that time");
            return Ok(());
        }
        anyhow::ensure!(
            self.prompt.is_none() && self.inline.is_none() && self.numeric_input.is_none()
                && !self.close_prompt.visible() && !self.export_dialog
                && self.chrome.delete_track_pending.is_none() && self.chrome.replacement.is_none()
                && self.chrome.media_save.is_none() && self.chrome.media_delete.is_none(),
            "finish the current editor dialog before editing the timeline"
        );
        match action {
            ProofTimeline::Shortcut(binding) => {
                let key = Keystroke::parse(binding)?;
                let Some(crate::x2_bindings::Command::Timeline(action)) =
                    cx.global::<crate::x2_bindings::Bindings>().command(&key)
                else { anyhow::bail!("no timeline shortcut for that key") };
                let binding = window.bindings_for_action_in(&action, &self.focus)
                    .into_iter().find(|binding| matches!(binding.keystrokes(), [stroke] if key.should_match(stroke)))
                    .context("the timeline action has no installed key binding")?;
                window.dispatch_action(binding.action().boxed_clone(), cx);
            }
            ProofTimeline::SelectGap { track, at, menu } => {
                anyhow::ensure!(self.chrome.timeline && !self.chrome.split_mode, "the timeline is not selecting gaps");
                let row = self.project.tracks.iter().position(|candidate| candidate.id == track)
                    .context("no such timeline track")?;
                let x = self.view.x_of(at);
                if menu {
                    let point = gpui::point(px(x), window.viewport_size().height - px(48.));
                    anyhow::ensure!(self.select_timeline_gap(row, at, Some(point)), "no gap at that position");
                } else {
                    let density = timeline::Density::for_height(f32::from(window.viewport_size().height));
                    let (top, height) = self.timeline_rows(density).nth(row).context("missing track geometry")?;
                    self.timeline_click(x, top + height / 2. + timeline::RULER_H, density, false, false);
                    anyhow::ensure!(self.chrome.selected_gap.is_some(), "lane hit test did not select a gap");
                }
            }
            ProofTimeline::ClipMenu(item) => {
                anyhow::ensure!(self.chrome.timeline && !self.chrome.split_mode, "the timeline is not selecting clips");
                let (row, index) = ops::find(&self.project, &item).context("no such timeline item")?;
                anyhow::ensure!(!self.project.tracks[row].locked, "unlock the clip's track first");
                let clip = &self.project.tracks[row].items[index];
                self.chrome.clip_menu = Some((item, gpui::point(px(self.view.x_of(clip.start)),
                    window.viewport_size().height - px(48.))));
            }
            ProofTimeline::ReplacementSeek(_) => unreachable!(),
            ProofTimeline::IngestMedia(path) => self.proof_ingest_media(&path)?,
        }
        Ok(())
    }

    pub(crate) fn select_timeline_gap(&mut self, row: usize, at: Time, menu: Option<Point<Pixels>>) -> bool {
        let Some(gap) = self.project.tracks.get(row).and_then(|track| GapSelection::at(track, at)) else {
            return false;
        };
        self.selected = None;
        self.selection.clear();
        self.layout_track = None;
        self.chrome.clip_menu = None;
        self.chrome.selected_gap = Some(gap);
        self.chrome.gap_menu = menu;
        true
    }

    pub(crate) fn close_selected_gap(&mut self) {
        self.chrome.gap_menu = None;
        if let Some(gap) = self.chrome.selected_gap.take() {
            if let Some(op) = gap.close(&self.project) {
                self.edit_with_selection(op, true);
            } else {
                self.note = Some("The gap changed. Select it again.".into());
            }
        }
    }

    pub(crate) fn timeline_action_menu(&self, width: f32, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        const MENU_W: f32 = 157.;
        let (at, track) = if let Some(at) = self.chrome.gap_menu {
            (at, None)
        } else {
            let (track, at) = self.chrome.track_menu.as_ref()?;
            (*at, Some(track.clone()))
        };
        let (label, control) = if track.is_some() {
            ("Delete track…", "timeline_track_menu_delete")
        } else {
            ("Delete gap", "timeline_gap_menu_delete")
        };
        let button = self.chrome.measured.editor_action(
            t::keyboard_button(text_button(control, label)).w_full(), control, cx,
            move |this, window, cx| {
                if let Some(id) = &track {
                    this.chrome.track_menu = None;
                    this.chrome.delete_track_pending = this.project.tracks.iter()
                        .find(|candidate| candidate.id == *id && !candidate.locked).cloned();
                } else {
                    this.close_selected_gap();
                }
                window.focus(&this.focus);
                cx.notify();
            },
        );
        Some(div().id("timeline-action-menu").absolute()
            .left(px(f32::from(at.x).clamp(0., (width - MENU_W).max(0.))))
            .top(px(f32::from(at.y).clamp(0., (height - 42.).max(0.))))
            .w(px(MENU_W)).p(px(t::XS)).bg(rgb(t::DIALOG)).rounded(px(t::XS)).shadow_lg().occlude()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.chrome.gap_menu = None;
                this.chrome.track_menu = None;
                cx.notify();
            }))
            .child(button).into_any_element())
    }

    pub(crate) fn finish_track_delete(&mut self, confirm: bool) {
        let Some(track) = self.chrome.delete_track_pending.take() else { return };
        if !confirm {
            return;
        }
        if !self.project.tracks.contains(&track) {
            self.note = Some("The track changed. Open its menu again.".into());
            return;
        }
        if let Some(project) = track_edits::delete_track(&self.project, &track.id) {
            if self.layout_track.as_deref() == Some(track.id.as_str()) {
                self.layout_track = None;
            }
            self.chrome.empty_tracks_open = false;
            self.commit_snapshot(project);
            self.note = Some("Track deleted · Undo to restore".into());
        } else {
            self.note = Some("Unlock the track and any layout that uses it before deleting".into());
        }
    }

    pub(crate) fn track_delete_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let track = self.chrome.delete_track_pending.as_ref()?;
        self.chrome.measured.clear_actions();
        let button = |this: &Self, id, label, confirm, cx: &mut Context<Self>| {
            this.chrome.measured.editor_action(t::keyboard_button(text_button(id, label)),
                id, cx, move |this, _, cx| {
                    this.finish_track_delete(confirm);
                    cx.notify();
                })
        };
        let cancel = button(self, "timeline_track_delete_cancel", "Cancel", false, cx);
        let confirm = button(self, "timeline_track_delete_confirm", "Delete", true, cx)
            .text_color(rgb(t::WARNING));
        Some(div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099))
            .flex().items_center().justify_center()
            .child(div().w(px(388.)).p(px(20.)).rounded(px(t::LG))
                .border_1().border_color(gpui::rgba(t::BORDER_STRONG)).bg(rgb(t::DIALOG))
                .child(heading("Delete track?"))
                .child(div().pt(px(t::SM)).text_color(rgb(t::SECONDARY))
                    .child(format!("Delete “{}” and its {} clips? You can undo this edit.", track.name, track.items.len())))
                .child(flex_row().justify_end().pt(px(t::XL)).child(cancel).child(confirm)))
            .into_any_element())
    }
}

#[cfg(test)]
#[path = "w2_timeline_wiring_actions.rs"]
mod tests;

use super::*;
use crate::app::EditorAction;

impl Preview {
    /// The proof mailbox exercises the same controls without posting OS input.
    pub(crate) fn mailbox_action(
        &mut self,
        action: EditorAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        use EditorAction::*;
        anyhow::ensure!(self.no_activate && std::env::var("PLASTIC_PROOF_CAPTURE_ONLY").as_deref() == Ok("1"),
            "editor actions require a background proof window");
        anyhow::ensure!(self.prompt.is_none() || matches!(action, SubmitPrompt {..}),
            "resolve the open prompt first");
        let resolves_close = matches!(action, KeepEditing | DiscardChanges);
        anyhow::ensure!(self.close_prompt.visible() == resolves_close,
            "close choices require an open close prompt, and other actions require it to be closed");
        match action {
            AddTitle => self.add_title(),
            Save => self.save(false),
            Undo => self.undo(),
            Redo => self.redo(),
            Close => {
                if self.prepare_close(window) {
                    window.remove_window();
                    return Ok(true);
                }
            }
            KeepEditing => self.close_key("escape", window),
            DiscardChanges => {
                self.close_key("d", window);
                return Ok(true);
            }
            Zoom { factor } => {
                anyhow::ensure!(factor.is_finite() && factor > 0.0, "zoom requires a positive factor");
                self.chrome.fit_previous = None;
                self.view.zoom_at(factor, timeline::LABEL_W + Self::lane_width(window) / 2.0);
            }
            Export { path } => {
                if let Some(path) = path {
                    self.apply_edit(String::new(), DialogEdit::ExportPath(path));
                }
                self.request_export(false, true);
            }
            RetryExport => {
                anyhow::ensure!(self.export_missing.is_some(), "no missing-media export to retry");
                self.request_export(false, true);
            }
            DismissExport => self.close_export_dialog(),
            RelinkMedia { id, path } => self.relink_export_media(&id, &path),
            RelinkFolder { path } => self.relink_export_folder(&path),
            ExportFrame => self.ask_frame_path(),
            ExportFrameMenu => {
                let action = frame_export::registered_menu_action(cx)?;
                window.focus(&self.focus);
                window.dispatch_action(action, cx);
            }
            ExportFrameShortcut => {
                let key = gpui::Keystroke::parse("cmd-shift-e")?;
                let binding = window.bindings_for_action_in(&frame_export::ExportFrame, &self.focus)
                    .into_iter()
                    .find(|binding| matches!(binding.keystrokes(), [stroke] if key.should_match(stroke)))
                    .context("the editor has no Cmd+Shift+E binding for Export Frame")?;
                window.focus(&self.focus);
                window.dispatch_action(binding.action().boxed_clone(), cx);
            }
            ProjectMenu { title, paths, query, key } => {
                self.proof_project_menu(&title, paths, query, key.as_deref(), window, cx)?;
            }
            ActivateControl { control } => {
                if let Some(state) = control.strip_prefix("design:") {
                    self.design_capture_action(state, window, cx)?;
                    return Ok(false);
                }
                if let Some(id) = control.strip_prefix("insights-fixture:") {
                    self.proof_library_insights(id)?;
                    return Ok(false);
                }
                let activate = self.chrome.measured.visible_action(&control)
                    .context("control is not visible or has no registered proof action")?;
                window.defer(cx, move |window, cx| activate(window, cx));
            }
            ScrollInspector { fraction } => {
                anyhow::ensure!(self.chrome.panel_open(crate::chrome::SidePanel::Inspector,
                    f32::from(window.viewport_size().width)) && self.selected_item().is_some()
                    && self.panel != Some(panels::Panel::Transcript), "scroll needs an open clip Inspector");
                let scroll = self.chrome.proof_inspector_scroll.borrow();
                let (_, handle) = scroll.as_ref().context("Inspector has not painted")?;
                handle.set_offset(gpui::point(px(0.), -handle.max_offset().height * fraction));
            }
            SubmitPrompt { text } => {
                anyhow::ensure!(self.prompt.is_some(), "no prompt is open");
                self.submit_prompt(Some(text));
            }
            Transcribe => self.start_transcription(),
            CaptionColor { id, color } => {
                self.apply_edit(id, DialogEdit::StyleColor(&["style", "highlight"], color));
            }
            CaptionWordEnd { id, index, seconds } => {
                anyhow::ensure!(seconds.is_finite() && seconds >= 0.0, "enter a nonnegative word time");
                self.set_word_time(&id, index, true, &seconds.to_string());
            }
        }
        Ok(false)
    }
}

use super::*;
use serde_json::json;

#[cfg(test)]
#[path = "app_chat_tests.rs"]
mod tests;

pub(super) struct Target<'a> {
    pub(super) dir: &'a Path,
    pub(super) playhead: f64,
    pub(super) selection: Vec<String>,
    pub(super) providers: &'a [(Provider, PathBuf)],
    pub(super) catalogs: [Option<&'a models::Catalog>; 2],
    pub(super) skills: Vec<skills::Skill>,
}

impl Conversation {
    pub(super) fn app_status(&self) -> Option<serde_json::Value> {
        let Some(Active::Turn(job, provider)) = &self.active else { return None };
        let question = self.questions.first().filter(|_| !self.stopping);
        let status = if self.stopping { "stopping" } else if question.is_some() { "awaiting_answer" }
            else if job.prompt_accepted() { "running" } else { "starting" };
        let mut report = json!({
            "status": status, "turn_id": self.app_turn.as_ref().map(app_chat::Turn::id),
            "agent": provider.key(), "running_tools": self.activity.report(),
            "conversation": self.model.conversation.map(history::Id::hex),
        });
        if let Some(question) = question {
            report["pending_question"] = question.request.report();
        }
        Some(report)
    }

    fn answer_app_chat(&mut self, input: &app::ChatAnswer) -> Result<()> {
        if let Some(expected_turn) = input.turn_id.as_deref() {
            anyhow::ensure!(
                self.app_turn.as_ref().map(app_chat::Turn::id) == Some(expected_turn),
                "That question is no longer waiting for an answer."
            );
        }
        let request = self.questions.first().filter(|_| !self.stopping)
            .context("Chat is not waiting for an answer.")?.request.clone();
        if let Some(expected_id) = input.question_id.as_deref() {
            anyhow::ensure!(
                request.id.token() == expected_id,
                "That question is no longer waiting for an answer."
            );
        }
        self.answer(&request, &request.text_answers(&input.answers)?)
    }

    fn stop_app_chat(&mut self) -> Result<()> {
        anyhow::ensure!(matches!(self.active, Some(Active::Turn(..))), "No Chat turn is running.");
        self.stop_turn();
        Ok(())
    }

    pub(super) fn submit_app_chat_continuing(
        &mut self,
        continue_latest: bool,
        input: app::ChatRequest,
        files: &app::AppFiles,
        target: Target<'_>,
        start: impl FnOnce(Request) -> Result<Job>,
    ) -> Result<bool> {
        let previous = self.model.selected;
        let resumed = continue_latest && self.continue_latest(target.dir);
        if resumed {
            self.model.selected = f2_provider_settings::reconcile(target.providers, self.model.selected);
        }
        let result = self.submit_app_chat(input, files, target, start);
        if resumed && !matches!(result, Ok(true)) && self.active.is_none() && self.repair.is_none() {
            self.model = Model::new(previous);
            self.history_dirty = false;
        }
        result
    }

    pub(super) fn submit_app_chat(
        &mut self, input: app::ChatRequest, files: &app::AppFiles, target: Target<'_>,
        start: impl FnOnce(Request) -> Result<Job>,
    ) -> Result<bool> {
        anyhow::ensure!(self.active.is_none() && self.queued.is_empty(),
            "Chat is busy. Wait for the current conversation to finish.");
        anyhow::ensure!(self.repair.is_none(), "Resolve the agent setup in Chat first.");
        let turn = app_chat::Turn::new(files, target.dir, input.receipt.as_deref())?;
        let provider = Provider::from_key(input.agent.as_deref()).or(self.model.selected)
            .context("No Chat agent is available.")?;
        let agent = target.providers.iter().find(|(candidate, _)| *candidate == provider)
            .map(|(_, agent)| agent.clone())
            .with_context(|| format!("{} is not available in Chat.", provider.label()))?;
        let overrides = models::Choice::read(&json!({"model": input.model, "effort": input.effort}));
        anyhow::ensure!(input.model.is_none() || overrides.model.is_some(), "Invalid chat model.");
        anyhow::ensure!(input.effort.is_none() || overrides.effort.is_some(), "Invalid chat effort.");
        let base = self.model.choice(provider, &files.chat_models);
        let (choice, resume) = if overrides != models::Choice::default() {
            let model_changed = overrides.model.is_some() && overrides.model != base.model;
            let choice = models::Choice {
                model: overrides.model.or_else(|| base.model.clone()),
                effort: overrides.effort.or_else(|| (!model_changed).then(|| base.effort.clone()).flatten()),
            };
            let resume = choice == base;
            (choice, resume)
        } else {
            let Some(choice) = self.model.turn_choice(provider, &files.chat_models, target.catalogs[provider as usize]) else {
                turn.models_loading();
                return Ok(false);
            };
            (choice, true)
        };
        let request = Request {
            provider, agent, choice, session: None,
            dir: target.dir.into(), playhead: target.playhead, selection: target.selection,
            skills: target.skills, user: input.prompt.trim().into(), attachments: vec![],
        };
        self.claim_turn(&request.dir)?;
        if !self.launch_with_resume(request, resume, start) {
            if let Some(Row::Error(message)) = self.model.rows.last() {
                anyhow::bail!("{message}");
            }
            anyhow::bail!("Could not start Chat.");
        }
        if let Some((_, blocked)) = &self.repair {
            anyhow::bail!("{blocked}");
        }
        self.app_turn = Some(turn);
        Ok(true)
    }

    pub(super) fn finish_app_turn(
        &mut self, stopped: bool, error: Option<&str>, change: Option<&Change>,
        disk: Option<&(Project, String)>,
    ) {
        let Some(turn) = self.app_turn.take() else { return };
        let status = if stopped { "cancelled" } else if error.is_some() { "error" } else { "done" };
        let mut reply = String::new();
        let mut tools = vec![];
        for row in &self.model.rows[self.model.turn_start..] {
            match row {
                Row::Assistant { text, .. } => {
                    if !reply.is_empty() { reply.push('\n'); }
                    reply.push_str(text);
                }
                Row::Tool(tool) => {
                    let arguments = tool.input.as_deref().map(|text| {
                        if text.len() <= 512 { text.to_owned() } else {
                            format!("{}…", &text[..text.floor_char_boundary(512)])
                        }
                    });
                    tools.push(json!({"name": tool.label, "arguments": arguments}));
                }
                _ => {}
            }
        }
        self.app_finished = Some(turn.finish(json!({
            "status": status, "reply": reply, "tool_calls": tools,
            "edit_count": change.map_or(0, |change| change.count), "error": error, "running_tools": [],
        }), disk.map(|(_, revision)| revision.as_str())));
    }
}

impl Preview {
    pub(crate) fn stop_app_chat(&mut self) -> Result<()> {
        let chat = self.chat.as_mut().context("No Chat turn is running.")?;
        let running = chat.background.as_mut().unwrap_or(&mut chat.conversation);
        running.stop_app_chat()?;
        self.app.chat_status = running.app_status();
        Ok(())
    }

    pub(crate) fn answer_app_chat(&mut self, input: &app::ChatAnswer, cx: &mut Context<Self>) -> Result<()> {
        let chat = self.chat.as_mut().context("Chat is not waiting for an answer.")?;
        let running = chat.background.as_mut().unwrap_or(&mut chat.conversation);
        running.answer_app_chat(input)?;
        self.app.chat_status = running.app_status();
        cx.notify();
        Ok(())
    }

    pub(crate) fn submit_app_chat(
        &mut self, input: app::ChatRequest, cx: &mut Context<Self>,
    ) -> Result<()> {
        anyhow::ensure!(self.prompt.is_none() && !self.close_prompt.visible() && !self.export_dialog,
            "Resolve the open editor dialog first.");
        let playhead = self.playhead().secs();
        self.chat_or_latest(cx);
        let chat = self.chat.as_mut().expect("chat_or_latest created the chat");
        anyhow::ensure!(chat.background.is_none() && !chat.close_window,
            "Chat is busy. Reopen the background conversation or wait for it to finish.");
        chat.refresh_providers();
        let previous_selected = chat.conversation.model.selected;
        let continue_latest = chat.can_continue_latest_for_app_chat();
        let catalogs = PROVIDERS.map(|provider| {
            let index = provider as usize;
            chat.discovery[index].is_none().then_some(&chat.catalogs[index])
        });
        let result = chat.conversation.submit_app_chat_continuing(continue_latest, input, &self.app, Target {
            dir: &self.dir, playhead, selection: self.selection.iter().cloned().collect(),
            providers: &chat.providers, catalogs, skills: chat.skills.iter().copied().collect(),
        }, Job::launch);
        if chat.conversation.model.selected != previous_selected {
            chat.picker = None;
        }
        if matches!(result, Ok(true)) {
            chat.history = None;
            chat.picker = None;
            chat.compact_settings = false;
            chat.jump_to_latest();
        }
        cx.notify();
        result.map(|_| ())
    }
}

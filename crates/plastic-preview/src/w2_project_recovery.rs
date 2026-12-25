use super::*;
use crate::chrome::{flex_row, heading, text_button};
use crate::theme as t;
use gpui::AnyElement;
use plastic_core::model::{Content, MediaKind};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub(crate) struct DraftRecovery {
    revision: String,
    project: Project,
    project_dir: Option<PathBuf>,
    pub(crate) fingerprint: String,
}

pub(crate) struct DraftFile {
    path: PathBuf,
    written_fingerprint: Option<String>,
    observed_fingerprint: Option<String>,
}

impl DraftFile {
    pub(crate) fn new(dir: &Path) -> Self {
        Self { path: dir.join(".plastic/editor-recovery.json"), written_fingerprint: None, observed_fingerprint: None }
    }

    fn safe_parent(&self) -> Result<()> {
        let parent = self.path.parent().context("recovery folder")?;
        anyhow::ensure!(parent.symlink_metadata()?.is_dir(), "recovery folder must not be a symlink");
        Ok(())
    }

    pub(crate) fn read(&mut self) -> Result<Option<DraftRecovery>> {
        self.safe_parent()?;
        match self.path.symlink_metadata() {
            Ok(meta) => anyhow::ensure!(meta.is_file(), "recovery draft is not a regular file"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let bytes = std::fs::read(&self.path)?;
        let fingerprint = plastic_core::merge::revision(&bytes);
        let mut value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let revision = value["revision"].as_str().context("draft revision")?.to_owned();
        let project = checked_draft_project(value["project"].take()).context("draft project")?;
        let project_dir = value["project_dir"].as_str().map(PathBuf::from);
        self.observed_fingerprint = Some(fingerprint.clone());
        Ok(Some(DraftRecovery { revision, project, project_dir, fingerprint }))
    }

    fn write(&mut self, project: &Project, revision: &str) -> Result<()> {
        self.safe_parent()?;
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                let current = plastic_core::merge::revision(&bytes);
                anyhow::ensure!(self.written_fingerprint.as_deref() == Some(current.as_str())
                    || self.observed_fingerprint.as_deref() == Some(current.as_str()),
                    "a different recovery draft arrived; it was not overwritten");
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let project = serde_json::to_string(project)?;
        let revision = serde_json::to_string(revision)?;
        let project_dir = serde_json::to_string(&self.path.parent().context("recovery folder")?
            .parent().context("project folder")?.canonicalize()?)?;
        // Serialize the typed project directly, as project.json does. A
        // serde_json::Value would widen its f32 fields before encoding them.
        let bytes = format!(r#"{{"project":{project},"revision":{revision},"project_dir":{project_dir}}}"#).into_bytes();
        app::atomic_bytes(&self.path, &bytes)?;
        let fingerprint = plastic_core::merge::revision(&bytes);
        self.written_fingerprint = Some(fingerprint.clone());
        self.observed_fingerprint = Some(fingerprint);
        Ok(())
    }

    fn clear_owned(&mut self) -> Result<()> {
        self.safe_parent()?;
        let Some(expected) = self.written_fingerprint.clone().or_else(|| self.observed_fingerprint.clone()) else {
            return Ok(())
        };
        match std::fs::read(&self.path) {
            Ok(bytes) if plastic_core::merge::revision(&bytes) == expected => std::fs::remove_file(&self.path)?,
            Ok(_) => { self.written_fingerprint = None; return Ok(()); }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        self.written_fingerprint = None;
        self.observed_fingerprint = None;
        Ok(())
    }

    pub(crate) fn clear_matching(&mut self, fingerprint: &str) -> Result<()> {
        self.safe_parent()?;
        match std::fs::read(&self.path) {
            Ok(bytes) if plastic_core::merge::revision(&bytes) == fingerprint => std::fs::remove_file(&self.path)?,
            Ok(_) => anyhow::bail!("the recovery draft changed; it was not discarded"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if self.written_fingerprint.as_deref() == Some(fingerprint) {
            self.written_fingerprint = None;
        }
        if self.observed_fingerprint.as_deref() == Some(fingerprint) {
            self.observed_fingerprint = None;
        }
        Ok(())
    }
}

fn checked_draft_project(value: serde_json::Value) -> Result<Project> {
    let project = Project::parse_bare(&serde_json::to_vec(&value)?)?;
    plastic_core::compat::check_project(&project).context("check draft compatibility")?;
    Ok(project)
}

impl DraftRecovery {
    fn usable(&self, saved: &Project, revision: &str, project_dir: &Path) -> bool {
        self.revision == revision && saved.id == self.project.id
            && self.project_dir.as_deref() == Some(project_dir)
            && saved != &self.project && self.project.problems().is_empty()
            && locked_items_unchanged(saved, &self.project)
    }

    /// The draft on top of `current`, and the keys of what both sides changed; the draft wins those.
    /// `usable` takes a draft only on the revision it began from. A phone may have edited since, so this
    /// finds that revision in the history and merges, as the window does with an outside edit.
    pub(crate) fn onto(&self, dir: &Path, current: &Project) -> Result<(Project, Vec<String>)> {
        const CHANGED: &str = "The saved project changed too much since this draft.";
        anyhow::ensure!(self.project_dir == dir.canonicalize().ok() && self.project.id == current.id,
            "This draft belongs to another project.");
        let revisions = plastic_core::history::list(dir)?.into_iter().map(|entry| dir.join(format!(".revs/{}.json", entry.rev)));
        let base = std::iter::once(dir.join("project.json")).chain(revisions)
            .filter_map(|path| std::fs::read(path).ok())
            .find(|bytes| plastic_core::merge::revision(bytes) == self.revision).context(CHANGED)?;
        let merged = plastic_core::merge::merge(&Project::from_bytes(&base)?, &self.project, current);
        anyhow::ensure!(!merged.blocked && merged.project.problems().is_empty(), CHANGED);
        anyhow::ensure!(locked_items_unchanged(current, &merged.project), "The draft changes a locked track. Unlock it first.");
        anyhow::ensure!(merged.project != *current, "The draft holds nothing that is not saved.");
        Ok((merged.project, merged.conflicts))
    }
}

pub(crate) fn missing_media(project: &Project, dir: &Path) -> Result<BTreeSet<String>> {
    let mut missing = BTreeSet::new();
    for (id, media) in &project.media {
        if matches!(media.kind, MediaKind::Code { .. }) { continue; }
        let path = project.media_path(dir, id).with_context(|| format!("media {id} has no path"))?;
        match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => match std::fs::File::open(&path) {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => { missing.insert(id.clone()); }
                Err(error) => return Err(error).with_context(|| format!("read media {id}: {}", path.display())),
            },
            Ok(_) => anyhow::bail!("media {id} is not a regular file: {}", path.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => { missing.insert(id.clone()); }
            Err(error) => return Err(error).with_context(|| format!("inspect media {id}: {}", path.display())),
        }
    }
    Ok(missing)
}

pub(crate) fn without_missing(project: &Project, missing: &BTreeSet<String>) -> Result<Project> {
    for (id, media) in &project.media {
        if let MediaKind::Code { assets, .. } = &media.kind
            && assets.values().any(|asset| missing.contains(asset.media()))
        {
            anyhow::bail!("Missing media is used by code asset {id}; relink it before removing media.");
        }
    }
    let mut repaired = project.clone();
    let removed: BTreeSet<_> = project.tracks.iter().flat_map(|track| &track.items)
        .filter(|item| item.content.media().is_some_and(|id| missing.contains(id)))
        .map(|item| item.id.as_str()).collect();
    for track in &mut repaired.tracks {
        track.items.retain(|item| !removed.contains(item.id.as_str())
            && !item.bound_matte().is_some_and(|(binding, matte)|
                removed.contains(binding.clip.as_str()) || missing.contains(&matte.media)));
        for item in &mut track.items {
            if let Content::Video { audio, audio_source, .. } = &mut item.content
                && audio_source.as_deref().is_some_and(|id| missing.contains(id))
            {
                *audio_source = None;
                *audio = None;
            }
            if let Content::Video { look, .. } | Content::Image { look, .. }
                | Content::Text { look, .. } | Content::Code { look, .. } = &mut item.content
                && look.matte.as_ref().is_some_and(|matte| missing.contains(&matte.media))
            {
                look.matte = None;
            }
        }
    }
    repaired.media.retain(|id, _| !missing.contains(id));
    anyhow::ensure!(locked_items_unchanged(project, &repaired), "Missing media is used by a locked track.");
    let problems = repaired.problems();
    anyhow::ensure!(problems.is_empty(), "Missing media repair would invalidate the project: {}", problems.join("; "));
    Ok(repaired)
}

impl Preview {
    pub(crate) fn startup_gated(&self) -> bool {
        self.chrome.recovery.is_some() || self.chrome.open_missing.is_some()
    }

    pub(crate) fn startup_command_allowed(command: &app::Command, discard_pending: bool) -> bool {
        use app::{Command, EditorAction};
        match command {
            Command::Close | Command::EditorAction(EditorAction::Close) => true,
            Command::EditorAction(EditorAction::ActivateControl { control }) =>
                control != "recovery_discard_confirm" || discard_pending,
            _ => false,
        }
    }

    pub(crate) fn close_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.recovery_file.written_fingerprint.is_none() || !self.close_prompt.visible() {
            return self.close_prompt(cx);
        }
        let button = |id, label, key| self.chrome.measured.target(
            t::keyboard_button(text_button(id, label)), id,
        ).on_click(cx.listener(move |this, _, window, cx| {
            this.close_key_with_recovery(key, window);
            cx.notify();
        }));
        div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099))
            .flex().items_center().justify_center()
            .child(div().w(px(388.)).p(px(20.)).rounded(px(t::LG)).bg(rgb(t::DIALOG))
                .child(heading("Save changes before closing?"))
                .child("Discard removes these unsaved edits and their recovery draft.")
                .child(flex_row().justify_end().gap(px(t::SM)).pt(px(t::XL))
                    .child(button("close_keep", "Keep editing", "escape"))
                    .child(button("close_discard", "Discard", "d").text_color(rgb(t::WARNING)))
                    .child(button("close_save", "Save", "return")))).into_any_element()
    }

    pub(crate) fn clear_recovery_draft(&mut self) -> Result<()> {
        if self.read_only() {
            anyhow::bail!("recovery draft writes are disabled for a read-only project");
        }
        self.recovery_file.clear_owned()
    }

    pub(crate) fn record_recovery_draft(&mut self) {
        if self.read_only() || self.startup_gated() { return; }
        let result = if self.dirty && self.external.is_none() && self.conflicts.is_empty() {
            self.recovery_file.write(&self.project, &self.app.revision)
        } else if !self.dirty {
            self.recovery_file.clear_owned()
        } else {
            return;
        };
        if let Err(error) = result {
            self.note = Some(format!("Could not store recovery draft: {error:#}"));
        }
    }

    fn finish_recovery(&mut self, choose: u8) {
        if self.refuse_read_only() { return; }
        let (saved, revision) = match app::read_project(&self.dir) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                if !self.mark_incompatible(&error) {
                    self.note = Some(format!("The saved revision could not be read. The draft was kept: {error:#}"));
                }
                return;
            }
        };
        let Some(draft) = self.chrome.recovery.take() else { return };
        if choose == 0 {
            self.chrome.recovery_discard_pending = false;
            if let Err(error) = self.recovery_file.clear_matching(&draft.fingerprint) {
                self.chrome.recovery = Some(draft);
                self.note = Some(format!("Could not discard recovery draft: {error:#}"));
            }
            return;
        }
        let unchanged = self.dir.canonicalize().ok().is_some_and(|dir| draft.usable(&saved, &revision, &dir));
        if !unchanged || self.external.is_some() {
            self.note = Some("The saved revision changed. The draft was not applied.".into());
            self.chrome.recovery = Some(draft);
            return;
        }
        if self.no_activate && draft.project.media.iter().any(|(id, media)| {
            self.saved.media.get(id) != Some(media)
                && (matches!(media.kind, MediaKind::Code { .. })
                    || !draft.project.media_path(&self.dir, id).and_then(|path| path.canonicalize().ok())
                        .is_some_and(|path| path.starts_with(&self.dir) && path.is_file()))
        }) {
            self.note = Some("Background draft recovery requires project-owned media.".into());
            self.chrome.recovery = Some(draft);
            return;
        }
        let missing = match missing_media(&draft.project, &self.dir) {
            Ok(missing) => missing,
            Err(error) => {
                self.note = Some(format!("Could not inspect recovered project media: {error:#}"));
                self.chrome.recovery = Some(draft);
                return;
            }
        };
        self.chrome.open_missing = (!missing.is_empty()).then_some(missing);
        let expected = draft.revision;
        self.commit_snapshot(draft.project);
        if choose == 2 {
            let checks = graphic_edit::changed_sources(&self.saved, &self.project);
            let candidate = self.project.clone();
            self.approve_graphic_edit(checks, move |this| this.commit_save(candidate, None, expected));
        }
    }

    pub(crate) fn cancel_opening(&mut self, window: &mut Window) {
        if !self.no_activate
            && let Err(error) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn())
        {
            self.note = Some(format!("Could not launch the project picker: {error}"));
            return;
        }
        window.remove_window();
    }

    fn finish_missing_media(&mut self, remove: bool) {
        if self.refuse_read_only() { return; }
        if let Err(error) = app::read_project(&self.dir) {
            if !self.mark_incompatible(&error) {
                self.note = Some(format!("The saved revision could not be read: {error:#}"));
            }
            return;
        }
        let Some(recorded) = self.chrome.open_missing.as_ref() else { return };
        if !remove {
            self.chrome.open_missing = None;
            return;
        }
        let missing = match missing_media(&self.project, &self.dir) {
            Ok(missing) => missing,
            Err(error) => {
                self.note = Some(format!("Could not inspect project media: {error:#}"));
                return;
            }
        };
        if missing != *recorded {
            self.chrome.open_missing = (!missing.is_empty()).then_some(missing);
            self.note = Some("The missing media changed. Review the list again.".into());
            return;
        }
        let result = (|| {
            anyhow::ensure!(!self.dirty && self.external.is_none(), "The project changed; reopen it before removing media.");
            let repaired = without_missing(&self.project, &missing)?;
            save_valid_project_if_revision(&repaired, &self.dir, &self.app.revision)?;
            Ok::<_, anyhow::Error>(repaired)
        })();
        match result {
            Ok(repaired) => {
                self.chrome.open_missing = None;
                self.saved = repaired.clone();
                self.commit_snapshot(repaired);
                if let Err(error) = self.app.saved(&self.project) {
                    self.note = Some(format!("Media removed, but the revision could not be read: {error:#}"));
                } else {
                    self.note = Some("Removed missing media · Undo to restore".into());
                }
            }
            Err(error) => self.note = Some(format!("Could not remove missing media: {error:#}")),
        }
    }

    pub(crate) fn startup_recovery_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.startup_gated() { self.chrome.measured.clear_actions(); }
        let (title, description, buttons) = if self.chrome.recovery.is_none()
            && let Some(missing) = &self.chrome.open_missing
        {
            let choice = |id, label, choice| self.chrome.measured.editor_action(
                t::keyboard_button(text_button(id, label)), id, cx, move |this, window, cx| {
                    match choice {
                        0 => this.cancel_opening(window),
                        1 => this.finish_missing_media(false),
                        _ => this.finish_missing_media(true),
                    }
                    cx.notify();
                });
            let labels: Vec<_> = missing.iter().filter_map(|id| self.project.media.get(id).map(|media| media.name.as_str())).collect();
            let shown = labels.iter().copied().take(5).collect::<Vec<_>>().join(", ");
            ("Missing media", format!("{} missing or dependent assets: {shown}", missing.len()),
                flex_row().gap(px(t::SM))
                    .child(choice("missing_go_back", "Go back", 0))
                    .child(choice("missing_open_anyway", "Open anyway", 1))
                    .child(choice("missing_remove_open", "Remove and open", 2)))
        } else if let Some(draft) = &self.chrome.recovery {
            let choice = |id, label, choice| self.chrome.measured.editor_action(
                t::keyboard_button(text_button(id, label)), id, cx, move |this, _, cx| {
                    if choice == 0 {
                        this.chrome.recovery_discard_pending = true;
                    } else {
                        this.finish_recovery(choice);
                    }
                    cx.notify();
                });
            let valid = self.dir.canonicalize().ok().is_some_and(|dir|
                draft.usable(&self.saved, &self.app.revision, &dir));
            if self.chrome.recovery_discard_pending {
                let cancel = self.chrome.measured.editor_action(
                    t::keyboard_button(text_button("recovery_discard_cancel", "Keep draft")),
                    "recovery_discard_cancel", cx, |this, _, cx| {
                        this.chrome.recovery_discard_pending = false;
                        cx.notify();
                    });
                let confirm = self.chrome.measured.editor_action(
                    t::keyboard_button(text_button("recovery_discard_confirm", "Discard draft")),
                    "recovery_discard_confirm", cx, |this, _, cx| {
                        if this.chrome.recovery_discard_pending { this.finish_recovery(0); }
                        cx.notify();
                    }).text_color(rgb(t::WARNING));
                ("Discard recovery draft?", "This removes only the saved recovery draft; the project file is unchanged.".into(),
                    flex_row().gap(px(t::SM)).child(cancel).child(confirm))
            } else {
                ("Recover unsaved edits", if valid { "An unsaved draft was recovered from the previous session.".into() }
                    else { "The saved project changed since this draft. It cannot safely be applied.".into() },
                    flex_row().gap(px(t::SM)).child(choice("recovery_discard", "Discard draft…", 0))
                        .when(valid, |row| row.child(choice("recovery_review", "Review", 1)).child(choice("recovery_save", "Save", 2))))
            }
        } else { return None };
        // Stale controls underneath a startup gate must not remain actionable.
        Some(div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099)).flex()
            .items_center().justify_center()
            .child(div().w(px(500.)).max_w_full().p(px(20.)).bg(rgb(t::DIALOG)).rounded(px(t::LG))
                .child(heading(title)).child(description)
                .when_some(self.note.clone(), |box_, note| box_.child(div().text_color(rgb(t::WARNING)).child(note)))
                .child(div().pt(px(t::MD)).child(buttons))).into_any_element())
    }
}

struct OpenFailure {
    error: String,
    launch: RecoveryLaunch,
    starting: bool,
}

#[derive(Clone)]
enum RecoveryLaunch {
    Editor { args: Vec<String>, draft: Option<String> },
    Library { project: PathBuf, at: Option<f64> },
}

impl RecoveryLaunch {
    fn run(&self, preview: &Path, retry: bool) -> Result<()> {
        let mut command = Command::new(preview);
        command.stdin(Stdio::null());
        let mut draft = None;
        if retry {
            match self {
                Self::Library { project, at } => {
                    // A repaired external source must still open as a library copy.
                    let mut cli = Command::new(preview.with_file_name("plastic"));
                    cli.args(["project", "open", "--focus"]);
                    if let Some(at) = at { cli.args(["--at", &at.to_string()]); }
                    let output = cli.arg(project).stdin(Stdio::null()).output().context("Reopen the project")?;
                    anyhow::ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
                    return Ok(());
                }
                Self::Editor { args, draft: original } => {
                    command.args(args);
                    draft = original.as_deref();
                    if draft.is_some() {
                        let flag = crate::chat::dashboard::DRAFT_STDIN;
                        if !args.iter().skip(1).any(|arg| arg == flag) {
                            command.arg(flag);
                        }
                        command.stdin(Stdio::piped());
                    }
                }
            }
        }
        let mut child = command.spawn().context(if retry { "Restart the project editor" } else { "Open the project picker" })?;
        let sent = if let Some(draft) = draft {
            child.stdin.take().context("The editor draft input is closed")
                .and_then(|mut stdin| stdin.write_all(draft.as_bytes()).context("Send the dashboard draft to the editor"))
        } else {
            Ok(())
        };
        // A launch that dies at once must keep this window open with its error, or the user is
        // left with no window at all. 3 s covers a slow start on a loaded machine; the button
        // shows "Opening…" meanwhile.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(3000);
        while sent.is_ok() && std::time::Instant::now() < deadline {
            if let Some(status) = child.try_wait().context("Check the launched editor")? {
                anyhow::ensure!(status.success(), "The project editor quit while opening ({status})");
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::thread::spawn(move || { let _ = child.wait(); });
        sent
    }
}

impl OpenFailure {
    fn navigate(&mut self, retry: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.starting { return; }
        self.starting = true;
        let launch = self.launch.clone();
        cx.spawn_in(window, async move |view, cx| {
            let result = cx.background_executor().spawn(async move {
                launch.run(&std::env::current_exe()?, retry)
            }).await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.starting = false;
                match result {
                    Ok(()) => window.remove_window(),
                    Err(error) => this.error = format!("{error:#}"),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}

impl Render for OpenFailure {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let retry = t::keyboard_button(text_button("retry-project-open", if self.starting { "Opening…" } else { "Retry" }))
            .on_click(cx.listener(|this, _, window, cx| this.navigate(true, window, cx)));
        let home = t::keyboard_button(text_button("open-project-launcher", "Return home"))
            .on_click(cx.listener(|this, _, window, cx| this.navigate(false, window, cx)));
        div().size_full().flex().items_center().justify_center()
            .bg(rgb(t::PAGE)).text_color(rgb(t::TEXT))
            .child(div().w(px(480.)).max_w_full().p(px(20.)).flex().flex_col().gap(px(t::MD))
                .child(heading("Couldn't open this project"))
                .child(div().id("open-error-detail").max_h(px(190.)).overflow_y_scroll().child(self.error.clone()))
                .child(flex_row().gap(px(t::SM)).child(home).child(retry)))
    }
}

pub(crate) fn show_open_failure(args: Vec<String>, draft: Option<String>, error: anyhow::Error) -> Result<()> {
    show_failure(RecoveryLaunch::Editor { args, draft }, format!("{error:#}"))
}

pub(crate) fn show_cli_open_failure(project: PathBuf, at: Option<f64>, error: String) -> Result<()> {
    show_failure(RecoveryLaunch::Library { project, at }, error)
}

fn show_failure(launch: RecoveryLaunch, error: String) -> Result<()> {
    Application::new().run(move |cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() { cx.quit(); }
        }).detach();
        let bounds = Bounds::centered(None, size(px(560.), px(380.)), cx);
        if let Err(error) = cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions { title: Some("Plastic · Open project".into()), ..Default::default() }),
            ..Default::default()
        }, |_, cx| cx.new(|_| OpenFailure { error, launch, starting: false })) {
            eprintln!("Could not show the project open error: {error}");
            cx.quit();
        }
    });
    Ok(())
}

#[cfg(test)]
#[path = "w2_timeline_wiring_recovery.rs"]
mod tests;

#[cfg(test)]
#[path = "f2_recovery_launch.rs"]
mod f2_recovery_launch;

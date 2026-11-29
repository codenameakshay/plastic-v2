use crate::{
    chat::{PROVIDERS, Provider, f2_provider_settings as agents},
    chrome::{self, text_button},
    editing::{FieldKey, TextField},
    icons::Icon,
    theme as t,
    u5_projects::{self, ProjectRow, Selection},
};
use anyhow::{Context as _, Result};
use gpui::{
    AnyElement, App, Application, Bounds, Context, FocusHandle, KeyDownEvent, Render, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rgb, size,
};
use std::{collections::BTreeMap, io::Read, path::PathBuf, process::Command, sync::Arc, time::SystemTime};

#[path = "u5_settings.rs"]
mod u5_settings;
#[path = "design_capture_dashboard.rs"]
pub(crate) mod design_capture;

struct Dashboard {
    root: PathBuf,
    rows: Vec<ProjectRow>,
    search: TextField,
    search_focus: FocusHandle,
    selection: Selection,
    pending_delete: Vec<PathBuf>,
    busy: bool,
    storage: Option<u5_projects::Storage>,
    rename: Option<(PathBuf, TextField)>,
    rename_focus: FocusHandle,
    notice: Option<String>,
    library_error: Option<String>,
    notice_details: bool,
    project_menu: Option<PathBuf>,
    library_menu: bool,
    selection_mode: bool,
    thumbnails: BTreeMap<PathBuf, Option<Arc<gpui::RenderImage>>>,
    thumbnail_loading: bool,
    project_scroll: gpui::ScrollHandle,
    show_settings: bool,
    settings_scroll: gpui::ScrollHandle,
    settings_section: usize,
    agent_tools: u5_settings::AgentTools,
    onboarding: u5_settings::Onboarding,
    onboarding_error: Option<String>,
    fonts: t::Fonts,
    agent_panel: Option<AgentPanel>,
}

struct AgentPanel {
    enabled: Result<[bool; 2], String>,
    installed: [bool; 2],
    signed_in: [Option<bool>; 2],
    checking: bool,
    confirm_install: Option<Provider>,
    installing: bool,
    notice: Option<String>,
}

impl AgentPanel {
    fn refresh(&mut self) {
        self.enabled = agents::Settings::current().and_then(|settings| settings.enabled())
            .map_err(|error| format!("{error:#}"));
        self.installed = PROVIDERS.map(|provider| provider.executable().is_some());
    }

    fn open() -> Self {
        let mut panel = Self {
            enabled: Ok([false; 2]), installed: [false; 2], signed_in: [None; 2],
            checking: false, confirm_install: None, installing: false, notice: None,
        };
        panel.refresh();
        panel
    }
}

impl Dashboard {
    pub(super) fn check_providers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.agent_panel.get_or_insert_with(AgentPanel::open);
        if panel.checking || panel.installing { return; }
        panel.refresh();
        panel.checking = true;
        cx.spawn_in(window, async move |view, cx| {
            let status = cx.background_executor().spawn(async {
                PROVIDERS.map(|provider| provider.executable()
                    .and_then(|exe| agents::signed_in(provider, &exe)))
            }).await;
            let _ = view.update_in(cx, |view, _, cx| {
                if let Some(panel) = &mut view.agent_panel {
                    panel.signed_in = status;
                    panel.checking = false;
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }

    fn install_provider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.agent_panel else { return };
        let Some(provider) = panel.confirm_install.take() else { return };
        if panel.installing || provider.executable().is_some() {
            panel.refresh();
            cx.notify();
            return;
        }
        panel.installing = true;
        panel.notice = Some(format!("Installing {}…", provider.label()));
        cx.spawn_in(window, async move |view, cx| {
            let result = cx.background_executor().spawn(async move { agents::install(provider) }).await;
            let _ = view.update_in(cx, |view, window, cx| {
                if let Some(panel) = &mut view.agent_panel {
                    panel.installing = false;
                    panel.notice = result.err().map(|error| format!("{error:#}"));
                    panel.refresh();
                    if panel.notice.is_none() && !panel.installed[provider as usize] {
                        panel.notice = Some(format!("Homebrew finished, but {} was not found on PATH.", provider.label()));
                    }
                    view.check_providers(window, cx);
                }
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn provider_panel(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let panel = self.agent_panel.as_ref()?;
        let brew = agents::brew().is_some();
        let action = |id: &'static str, label: &'static str| {
            t::keyboard_button(text_button(id, label))
        };
        Some(chrome::panel_card().max_w(px(t::SETTINGS_MAX))
            .child(div().flex().items_center().justify_between()
                .child(chrome::heading("Local agents"))
                .when(!panel.installing && !panel.checking, |row| row
                    .child(action("check-agents", "Check again")
                        .on_click(cx.listener(|this, _, window, cx| this.check_providers(window, cx)))))
                .when(panel.checking, |row| row.child("Checking…")))
            .children(PROVIDERS.map(|provider| {
                let installed = panel.installed[provider as usize];
                let enabled = panel.enabled.as_ref().ok().map(|state| state[provider as usize]);
                div().flex().items_center().gap(px(t::LG)).flex_wrap()
                    .pt(px(t::MD)).border_t_1().border_color(gpui::rgba(t::BORDER))
                    .child(div().w(px(130.)).child(provider.label()))
                    .child(div().flex_1().min_w(px(0.)).child(if !installed { "Not installed".to_owned() } else {
                        match (panel.checking, panel.signed_in[provider as usize], provider) {
                            (true, _, _) | (_, None, _) => "Installed".into(),
                            (_, Some(true), _) => "Signed in".into(),
                            (_, Some(false), Provider::Claude) => format!("Run `{}` in Terminal.", agents::login_command(provider)),
                            (_, Some(false), Provider::Codex) => "For OpenAI, run `codex login` in Terminal. Custom providers can still work.".into(),
                        }
                    }))
                    .when_some(enabled.filter(|_| installed), |row, enabled| row.child(
                        t::keyboard_button(text_button(("toggle-agent", provider as usize), if enabled { "Disable" } else { "Enable" }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(panel) = &mut this.agent_panel {
                                    panel.notice = agents::Settings::current()
                                        .and_then(|settings| settings.set(provider, !enabled))
                                        .err().map(|error| format!("{error:#}"));
                                    panel.refresh();
                                    cx.notify();
                                }
                            }))))
                    .when(!installed && brew && !panel.installing && !panel.checking, |row| row.child(
                        t::keyboard_button(text_button(("install-agent", provider as usize), "Install…"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(panel) = &mut this.agent_panel {
                                    panel.confirm_install = Some(provider);
                                    cx.notify();
                                }
                            }))))
                    .when(!installed && !brew, |row| row.child("Install the CLI or Homebrew, then check again."))
            }))
            .when_some(panel.confirm_install, |node, provider| node.child(div().flex().items_center().gap(px(t::SM))
                .child(format!("Install {} with Homebrew?", provider.label()))
                .child(action("cancel-agent-install", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(panel) = &mut this.agent_panel { panel.confirm_install = None; }
                    cx.notify();
                })))
                .child(action("confirm-agent-install", "Install").on_click(cx.listener(|this, _, window, cx| {
                    this.install_provider(window, cx);
                })))))
            .children(panel.enabled.as_ref().err().into_iter().chain(panel.notice.as_ref())
                .map(|message| div().text_color(rgb(t::SECONDARY)).child(message.clone())))
            .into_any_element())
    }

    fn refresh(&mut self) {
        match u5_projects::list(&self.root) {
            Ok(rows) => {
                self.library_error = None;
                self.thumbnails.retain(|path, _| rows.iter().any(|row| row.thumbnail.as_ref() == Some(path)));
                self.rows = rows;
            }
            Err(error) => self.library_error = Some(format!("{error:#}")),
        }
        self.selection.retain_visible(&self.rows, &self.search.text);
    }

    fn refresh_button(&self, primary: bool, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        t::keyboard_button(if primary { chrome::recovery_button("refresh-library", "Refresh projects") }
            else { text_button("refresh-library", "Refresh projects") })
            .on_click(cx.listener(|this, _, _, cx| {
                this.notice = None;
                this.notice_details = false;
                this.library_menu = false;
                this.refresh();
                cx.notify();
            }))
    }

    fn load_thumbnails(&mut self, cx: &mut Context<Self>) {
        if self.thumbnail_loading { return; }
        let first = self.project_scroll.top_item().saturating_sub(1);
        let jobs: Vec<_> = u5_projects::matching(&self.rows, &self.search.text).skip(first).take(24)
            .filter_map(|row| row.thumbnail.as_ref())
            .filter(|source| !self.thumbnails.contains_key(*source))
            .take(4).cloned().collect();
        if jobs.is_empty() { return; }
        self.thumbnail_loading = true;
        cx.spawn(async move |view, cx| {
            let images = cx.background_executor().spawn(async move {
                let decoder = crate::media_details::Decoder::default();
                jobs.into_iter().map(|source| {
                    let (bytes, _) = decoder.run(Command::new("ffmpeg")
                        .args(["-nostdin", "-loglevel", "error", "-threads", "1", "-i"]).arg(&source)
                        .args(["-an", "-frames:v", "1", "-filter_threads", "1", "-vf",
                            "scale=224:126:force_original_aspect_ratio=increase,crop=224:126,setsar=1",
                            "-c:v", "png", "-threads", "1", "-f", "image2pipe", "pipe:1"]), |stdout| {
                                let mut bytes = Vec::new();
                                stdout.take(256 * 1024).read_to_end(&mut bytes)?;
                                Ok(bytes)
                            });
                    (source, bytes.and_then(|bytes| crate::media_details::render_png_with_limit(&bytes, 224, 126)))
                }).collect::<Vec<_>>()
            }).await;
            let _ = view.update(cx, |this, cx| {
                this.thumbnails.extend(images);
                this.thumbnail_loading = false;
                cx.notify();
            });
        }).detach();
    }

    fn run_action(&mut self, action: impl FnOnce() -> Result<()>, cx: &mut Context<Self>) {
        self.notice = action().err().map(|error| format!("{error:#}"));
        cx.notify();
    }

    fn save_name(&mut self, cx: &mut Context<Self>) {
        if let Some((path, field)) = self.rename.as_ref() {
            match u5_projects::rename(&self.root, path, &field.text) {
                Ok(()) => {
                    self.rename = None;
                    self.notice = None;
                    self.refresh();
                }
                Err(error) => self.notice = Some(format!("{error:#}")),
            }
            cx.notify();
        }
    }

    fn rename_editor(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (_, field) = self.rename.as_ref()?;
        Some(div().flex().items_center().gap(px(t::SM))
            .child(div().child("Project name"))
            .child(div().id("project-name-input").track_focus(&self.rename_focus).tab_index(0)
                .flex_1().min_w(px(0.)).p(px(t::SM)).border_1().border_color(gpui::rgba(t::BORDER))
                .focus(t::focus_ring)
                .child(crate::chat::field_text(field, self.rename_focus.is_focused(window), "Project name"))
                .on_click(cx.listener(|this, _, window, _| window.focus(&this.rename_focus)))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    let Some((_, field)) = this.rename.as_mut() else { return; };
                    match field.key(&event.keystroke, || crate::text_commands::paste(cx)) {
                        FieldKey::Commit => this.save_name(cx),
                        FieldKey::Cancel => this.rename = None,
                        FieldKey::Copy(text) => crate::text_commands::copy(cx, text),
                        FieldKey::Ignored => return,
                        _ => {}
                    }
                    cx.stop_propagation();
                    cx.notify();
                })))
            .child(t::keyboard_button(text_button("cancel-project-name", "Cancel"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.rename = None;
                    cx.notify();
                })))
            .child(t::keyboard_button(text_button("suggest-project-name", "Suggest name"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let Some((path, name)) = this.rename.as_mut() else { return; };
                    this.notice = match u5_projects::suggest_name(&this.root, path) {
                        Ok(Some(suggestion)) => {
                            *name = TextField::new(&suggestion, false);
                            None
                        }
                        Ok(None) => Some("No descriptive media names to suggest a title from.".into()),
                        Err(error) => Some(format!("{error:#}")),
                    };
                    cx.notify();
                })))
            .child(t::keyboard_button(text_button("save-project-name", "Save name"))
                .on_click(cx.listener(|this, _, _, cx| this.save_name(cx))))
            .into_any_element())
    }

    fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let pending = std::mem::take(&mut self.pending_delete);
        let mut failures = Vec::new();
        let mut moved = 0;
        for path in pending {
            match u5_projects::move_to_trash(&self.root, &path) {
                Ok(_) => moved += 1,
                Err(error) => failures.push(format!("{}: {error:#}", path.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
        self.notice = Some(if failures.is_empty() {
            format!("Moved {moved} project(s) to .project-trash in the library.")
        } else {
            format!("Moved {moved} project(s). Could not move: {}", failures.join("; "))
        });
        self.refresh();
        cx.notify();
    }

    fn delete_confirmation(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let count = self.pending_delete.len();
        (count != 0).then(|| {
            div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099)).flex().items_center().justify_center()
                .child(div().w(px(490.)).max_w_full().p(px(t::LG)).bg(rgb(t::DIALOG))
                    .flex().flex_col().gap(px(t::MD))
                    .child(div().child(format!("Move {count} project(s) to Deleted Projects?")))
                    .child(div().child("Plastic keeps these bundles in the library’s .project-trash folder. Linked originals are not removed."))
                    .child(div().flex().gap(px(t::SM))
                        .child(t::keyboard_button(text_button("cancel-project-delete", "Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pending_delete.clear();
                                cx.notify();
                            })))
                        .child(t::keyboard_button(text_button("confirm-project-delete", "Move to Deleted Projects"))
                            .on_click(cx.listener(|this, _, _, cx| this.confirm_delete(cx))))))
                .into_any_element()
        })
    }

    fn duplicate(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.pending_delete.is_empty() { return; }
        self.busy = true;
        self.notice = Some("Duplicating project…".into());
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { u5_projects::duplicate(&root, &path) }).await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.busy = false;
                this.notice = Some(match result {
                    Ok(path) => format!("Created {}.", path.file_stem().unwrap_or_default().to_string_lossy()),
                    Err(error) => format!("{error:#}"),
                });
                this.refresh();
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn import_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || std::env::args_os().any(|arg| arg == "--no-activate") { return; }
        self.busy = true;
        self.notice = None;
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true, directories: false, multiple: true, prompt: Some("Import Media".into()),
        });
        let root = self.root.clone();
        cx.spawn_in(window, async move |view, cx| {
            let result = match picked.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => cx.background_executor()
                    .spawn(async move { u5_projects::create_from_media(&root, &paths).map(Some) }).await,
                Ok(Ok(_)) => Ok(None),
                Ok(Err(error)) => Err(error),
                Err(error) => Err(error.into()),
            };
            let _ = view.update_in(cx, |this, _, cx| {
                this.busy = false;
                this.notice = match result {
                    Ok(Some(path)) => launch([path]).err().map(|error| format!("{error:#}")),
                    Ok(None) => None,
                    Err(error) => Some(format!("{error:#}")),
                };
                this.refresh();
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn import_button(&self, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        t::keyboard_button(chrome::primary_button("import-library-media", if self.busy { "Working…" } else { "Import media" }))
            .on_click(cx.listener(|this, _, window, cx| this.import_media(window, cx)))
    }

    fn inspect_storage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy { return; }
        self.busy = true;
        self.storage = None;
        self.notice = Some("Reading library storage…".into());
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { u5_projects::storage(&root) }).await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.busy = false;
                this.notice = None;
                match result {
                    Ok(storage) => this.storage = Some(storage),
                    Err(error) => this.notice = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn storage_panel(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let storage = self.storage.as_ref()?;
        let mut sizes = div().id("project-storage-list").max_h(px(170.)).overflow_y_scroll();
        for (name, bytes) in &storage.projects {
            sizes = sizes.child(div().flex().justify_between()
                .child(div().truncate().child(name.clone()))
                .child(div().flex_none().child(format_bytes(*bytes))));
        }
        Some(chrome::panel_card()
            .child(div().flex().justify_between()
                .child(chrome::heading("Library storage"))
                .child(t::keyboard_button(text_button("close-project-storage", "Close"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.storage = None;
                        cx.notify();
                    }))))
            .child(div().child(format!("Projects {} · Temporary files {} · Deleted projects {} · Free {}",
                format_bytes(storage.project_bytes), format_bytes(storage.temporary_bytes),
                format_bytes(storage.deleted_bytes), format_bytes(storage.free_bytes))))
            .child(div().child("Projects, biggest first"))
            .child(sizes).into_any_element())
    }
}

fn format_bytes(bytes: u64) -> String {
    let exponent = ["B", "KiB", "MiB", "GiB", "TiB"].into_iter().enumerate()
        .rfind(|(index, _)| bytes >= 1024u64.pow(*index as u32));
    let Some((index, unit)) = exponent else { return "0 B".into(); };
    if index == 0 { format!("{bytes} B") } else { format!("{:.1} {unit}", bytes as f64 / 1024f64.powi(index as i32)) }
}

fn spawn(mut command: Command) -> Result<()> {
    let mut child = command.spawn().context("Start the requested process")?;
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

fn launch(args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(args);
    spawn(command)
}

pub(crate) fn open_agent_settings() -> Result<()> {
    launch(["--agent-settings"])
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        if self.show_settings {
            return self.settings_screen(cx);
        }
        self.load_thumbnails(cx);
        let mut projects = div().id("project-library-list").flex_1().min_h(px(0.)).overflow_y_scroll()
            .track_scroll(&self.project_scroll)
            .on_scroll_wheel(cx.listener(|_, _, window, cx| {
                let entity = cx.entity().downgrade();
                window.on_next_frame(move |_, cx| {
                    if let Some(entity) = entity.upgrade() { entity.update(cx, |_, cx| cx.notify()); }
                });
            }))
            .flex().flex_col().gap(px(t::MD)).p(px(t::XS));
        let mut count = 0usize;
        let now = SystemTime::now();
        for row in u5_projects::matching(&self.rows, &self.search.text) {
            let path = row.path.clone();
            let reveal_path = path.clone();
            let rename_path = path.clone();
            let select_path = path.clone();
            let duplicate_path = path.clone();
            let menu_path = path.clone();
            let selected = self.selection.contains(&path);
            let expanded = self.project_menu.as_ref() == Some(&path);
            let name = row.name.clone();
            let thumb = row.thumbnail.as_ref().and_then(|path| self.thumbnails.get(path)).and_then(Option::as_ref);
            let (from, to) = poster_palette(&row.name);
            let initials: String = row.name.split_whitespace().filter_map(|word| word.chars().next())
                .take(2).flat_map(char::to_uppercase).collect();
            let duration = row.duration.map_or("—".into(), |time| chrome::short_time(time.secs()));
            let canvas = row.canvas.map_or("—".into(), |(width, height)| format!("{width} × {height}"));
            let overflow = expanded.then(|| div().flex().items_center().justify_end().gap(px(t::MD))
                    .child(t::keyboard_button(text_button(("rename-library-project", count), "Rename"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.project_menu = None;
                            this.rename = Some((rename_path.clone(), TextField::new(&name, false)));
                            window.focus(&this.rename_focus);
                            cx.notify();
                        })))
                    .child(t::keyboard_button(text_button(("duplicate-library-project", count), "Duplicate"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.project_menu = None;
                            this.duplicate(duplicate_path.clone(), window, cx);
                        })))
                    .child(t::keyboard_button(text_button(("reveal-library-project", count), "Reveal"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.project_menu = None;
                            let root = this.root.clone();
                            this.run_action(|| u5_projects::reveal(&root, &reveal_path, spawn), cx);
                        }))));
            projects = projects.child(chrome::panel_card().px(px(t::LG)).py(px(2.)).gap(px(t::XS)).flex_none()
                .when(selected, |row| row.bg(rgb(t::INTERACTION_TINT)).border_color(rgb(t::SELECTION)))
                .child(chrome::flex_row().gap(px(t::LG)).group("project-row")
                    .child(t::keyboard_button(div().id(("open-library-project", count))
                        .flex_1().min_w(px(0.)).flex().items_center().gap(px(t::LG))
                        .rounded(px(t::CONTROL_RADIUS)).cursor_pointer()
                        .hover(|s| s.bg(rgb(t::RAISED)))
                        .child(div().w(px(112.)).h(px(63.)).flex_none().flex().items_center().justify_center()
                            .relative().rounded(px(t::CONTROL_RADIUS)).overflow_hidden().bg(rgb(t::SUNKEN))
                            .child(if let Some(thumb) = thumb {
                                gpui::img(thumb.clone()).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element()
                            } else { div().size_full().flex().items_center().justify_center().rounded(px(t::CONTROL_RADIUS))
                                .bg(gpui::linear_gradient(130., gpui::linear_color_stop(rgb(from), 0.),
                                    gpui::linear_color_stop(rgb(to), 1.)))
                                .child(chrome::heading(initials).text_size(px(20.))).into_any_element() })
                            .child(div().absolute().inset_0().rounded(px(t::CONTROL_RADIUS))
                                .border_1().border_color(gpui::rgba(t::MEDIA_EDGE))))
                        .child(div().flex().flex_col().flex_1().min_w(px(0.)).gap(px(t::XS))
                            .child(chrome::heading(row.name.clone()).truncate())
                            .child(chrome::meta_text("").flex().gap(px(t::MD))
                                .child(div().flex_1().child(row.modified_label(now)))
                                .child(div().flex_1().font_family(self.fonts.mono.clone()).child(duration))
                                .child(div().flex_1().font_family(self.fonts.mono.clone()).child(canvas)))))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_action(|| launch([&path]), cx);
                        })))
                    .when(self.selection_mode, |row| row.child(t::keyboard_button(text_button(("select-library-project", count),
                        if selected { "Deselect" } else { "Select" }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selection.toggle(&select_path);
                            cx.notify();
                        })))
                    .child(t::icon_button(("library-project-menu", count), Icon::More, "Project actions", expanded)
                        .when(!self.selection_mode && !expanded, |menu| menu.opacity(0.)
                            .group_hover("project-row", |style| style.opacity(1.))
                            .focus(|style| t::focus_ring(style).opacity(1.)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.project_menu = (!expanded).then(|| menu_path.clone());
                            cx.notify();
                        })))))
                .children(overflow));
            count += 1;
        }
        let empty = count == 0;
        let searching = !self.search.text.trim().is_empty();
        let problem = self.library_error.as_ref().or(self.notice.as_ref().filter(|message| !message.starts_with("Created ")
            && !message.starts_with("Moved ") && !message.ends_with('…')));
        let details_button = || t::keyboard_button(chrome::ghost_button("library-notice-details",
            if self.notice_details { "Hide details" } else { "Details" }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.notice_details = !this.notice_details;
                cx.notify();
            }));
        if empty {
            projects = projects.child(chrome::panel_card().flex_none().w_full()
                .child(div().flex().flex_col().items_start().w_full().max_w(px(t::PROSE_MAX)).gap(px(t::MD))
                    .child(if self.busy {
                        chrome::panel_state(Icon::Library, false, "Preparing media", "Your project library will refresh when this finishes.")
                            .child(chrome::skeleton_rows())
                    } else if problem.is_some() {
                        chrome::panel_state(Icon::Library, true, "Couldn’t read projects",
                            "Refresh to reload your project library.")
                    } else if searching {
                        chrome::panel_state(Icon::Search, false, "No matching projects", "Try a different project name.")
                    } else {
                        chrome::panel_state(Icon::Library, false, "Start with your footage",
                            "Import video, audio, or stills to create a project. Your edits and linked originals stay on this Mac.")
                    })
                    .when(!searching && !self.busy && problem.is_none(), |row| row.children(self.welcome_card(cx)))
                    .when(problem.is_some(), |row| row.child(chrome::flex_row()
                        .child(self.refresh_button(true, cx)).child(details_button())))
                    .children(problem.filter(|_| self.notice_details).map(|detail| chrome::meta_text(detail.clone())))));
        }
        chrome::utility_window(&self.fonts.ui)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.modifiers.platform && !key.modifiers.alt && !key.modifiers.shift
                    && !key.modifiers.control && key.key == "f"
                {
                    window.focus(&this.search_focus);
                    cx.stop_propagation();
                }
                if key.key == "escape" && (this.project_menu.take().is_some() || this.library_menu) {
                    this.library_menu = false;
                    cx.notify();
                }
            }))
            .child(chrome::utility_content()
            .child(chrome::flex_row().justify_between().flex_wrap()
                .child(div().flex().flex_col().gap(px(t::XS))
                    .child(chrome::page_heading("Projects"))
                    .child(chrome::meta_text("Your local project library")))
                .child(chrome::flex_row().flex_wrap()
                .child(t::keyboard_button(chrome::ghost_button("open-settings", "Settings"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_settings = true;
                        this.library_menu = false;
                        this.check_providers(window, cx);
                    })))
                .when(problem.is_none(), |row| row.child(self.import_button(cx)))
                .child(div().relative().child(t::icon_button("project-library-more", Icon::More, "Project library options", self.library_menu)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.library_menu = !this.library_menu;
                        cx.notify();
                    })))
                    .when(self.library_menu, |trigger| trigger.child(div().absolute().top_full().right_0().size(px(0.))
                        .child(gpui::deferred(gpui::anchored().anchor(gpui::Corner::TopRight)
                            .snap_to_window_with_margin(px(t::MD)).child(chrome::panel_card().w(px(194.))
                .p(px(t::SM)).gap(px(t::XS)).occlude().shadow_lg()
                .when(problem.is_none(), |menu| menu.child(self.refresh_button(false, cx)))
                .child(t::keyboard_button(text_button("inspect-project-storage", "Storage"))
                    .on_click(cx.listener(|this, _, window, cx| this.inspect_storage(window, cx))))
                .child(t::keyboard_button(text_button("new-sample-project", "Use sample media"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.busy { return; }
                        this.notice = u5_projects::create_sample(&this.root)
                            .and_then(|path| launch([path])).err().map(|error| format!("{error:#}"));
                        this.refresh();
                        cx.notify();
                    })))
                .child(t::keyboard_button(text_button("open-edit-prompt", "Edit prompts and recipes"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.run_action(|| launch(["--edit-prompt"]), cx);
                    })))
                .child(t::keyboard_button(text_button("project-selection-mode", if self.selection_mode { "Done selecting" } else { "Select projects" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selection_mode = !this.selection_mode;
                        this.library_menu = false;
                        this.project_menu = None;
                        this.selection.clear();
                        cx.notify();
                    }))))).priority(1)))))))
            .child(chrome::flex_row().gap(px(t::MD))
            .child(div().id("project-library-search").track_focus(&self.search_focus).tab_index(0)
                .flex_1().min_w(px(0.)).flex().items_center().gap(px(t::MD)).px(px(t::LG)).h(px(36.))
                .bg(rgb(t::SUNKEN)).border_1().border_color(rgb(t::FIELD_EDGE)).rounded(px(t::CONTROL_RADIUS))
                .focus(t::focus_ring).child(Icon::Search.draw(rgb(t::TERTIARY), 14.))
                .child(crate::chat::field_text(&self.search, self.search_focus.is_focused(window), "Search projects"))
                .on_click(cx.listener(|this, _, window, _| window.focus(&this.search_focus)))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    match this.search.key(&event.keystroke, || crate::text_commands::paste(cx)) {
                        FieldKey::Copy(text) => crate::text_commands::copy(cx, text),
                        FieldKey::Cancel => this.search = TextField::new("", false),
                        FieldKey::Ignored => return,
                        _ => {}
                    }
                    this.project_menu = None;
                    this.project_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    this.selection.retain_visible(&this.rows, &this.search.text);
                    cx.stop_propagation();
                    cx.notify();
                })))
            .when(!empty, |row| row
                .child(chrome::meta_text(if self.selection.paths().is_empty() {
                    format!("{count} {}", if count == 1 { "project" } else { "projects" })
                } else { format!("{} selected", self.selection.paths().len()) }))
                .when(self.selection_mode, |row| row.child(t::keyboard_button(text_button("select-visible-projects", "Select all shown"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selection.select_visible(&this.rows, &this.search.text);
                        cx.notify();
                    }))))
                .when(!self.selection.paths().is_empty(), |row| row.child(t::keyboard_button(text_button("clear-project-selection", "Clear selection"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selection.clear();
                        cx.notify();
                    }))))
                .when(!self.selection.paths().is_empty(), |row| row
                    .child(t::keyboard_button(text_button("delete-selected-projects", "Delete selected…"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pending_delete = this.selection.paths().iter().cloned().collect();
                            cx.notify();
                        }))))))
            .when_some(problem.filter(|_| !empty), |page, details| page.child(chrome::panel_card()
                .child(chrome::panel_state(Icon::Library, true,
                    "Couldn’t finish the library action", "Refresh the library or try importing media."))
                .child(chrome::flex_row().child(self.refresh_button(true, cx)).child(details_button()))
                .when(self.notice_details, |notice| notice.child(chrome::meta_text(details.clone())))))
            .children(self.notice.as_ref().filter(|_| problem.is_none()).map(|notice| chrome::meta_text(notice.clone())))
            .children(self.rename_editor(window, cx))
            .children(self.storage_panel(cx))
            .when(!empty, |page| page.child(chrome::flex_row().justify_between().px(px(t::XS))
                .child(chrome::heading(if searching { "Search results" } else { "Recent projects" }))
                .child(chrome::meta_text("Most recently modified first"))))
            .child(projects))
            .children(self.delete_confirmation(cx))
            .into_any_element()
    }
}

fn poster_palette(name: &str) -> (u32, u32) {
    let index = name.bytes().fold(2_166_136_261u32, |seed, byte| (seed ^ u32::from(byte)).wrapping_mul(16_777_619));
    const PALETTES: [(u32, u32); 7] = [(0x252c44, 0x4c6281), (0x263d39, 0x3c6559),
        (0x44303a, 0x754a58), (0x352c48, 0x634f7d), (0x483823, 0x786043),
        (0x263446, 0x426b73), (0x393b32, 0x66694b)];
    PALETTES[index as usize % PALETTES.len()]
}

pub(crate) fn run(show_settings: bool) -> Result<()> {
    let root = u5_projects::library_root()?;
    Application::new().run(move |cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        }).detach();
        let fonts = t::Fonts::load(cx);
        let bounds = Bounds::centered(None, size(px(880.), px(680.)), cx);
        if let Err(error) = cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions { title: Some("Plastic · Projects".into()), ..Default::default() }),
            ..Default::default()
        }, |window, cx| cx.new(|cx| {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let mut onboarding = u5_settings::Onboarding::at(home.as_deref());
            let onboarding_error = onboarding.load().err().map(|error| format!("Read first-run settings: {error:#}"));
            let mut view = Dashboard {
                root, rows: Vec::new(), search: TextField::new("", false), search_focus: cx.focus_handle(),
                rename: None, rename_focus: cx.focus_handle(), selection: Selection::default(),
                pending_delete: Vec::new(), busy: false, storage: None, notice: None, fonts,
                notice_details: false, project_menu: None, library_error: None, library_menu: false,
                selection_mode: false, thumbnails: Default::default(), thumbnail_loading: false,
                project_scroll: Default::default(),
                settings_scroll: Default::default(), settings_section: 0,
                show_settings, agent_tools: Default::default(),
                onboarding, onboarding_error, agent_panel: None,
            };
            view.refresh();
            if show_settings {
                view.check_providers(window, cx);
            }
            view
        })) {
            eprintln!("Open the project browser: {error:#}");
            cx.quit();
        }
    });
    Ok(())
}

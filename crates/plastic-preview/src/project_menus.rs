use super::*;
use gpui::{KeyBinding, MenuItem, PathPromptOptions};
use std::ffi::OsString;
use std::path::Path;
use crate::theme as t;
use crate::chrome::{flex_row, text_button};
use crate::x2_bindings::{Bindings, Command};
use crate::w2_timeline_wiring::Shortcut;

#[derive(gpui::Action, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[action(namespace = menu, no_json)]
pub(crate) enum ProjectMenu {
    #[default]
    New,
    Open,
    SaveAs,
    Import,
    Dashboard,
    NewDashboard,
    Projects,
    Settings,
    Shortcuts,
    Close,
    Next,
    Previous,
    WindowIndex(u8),
}

pub(crate) fn file_items(cx: &mut App) -> Vec<MenuItem> {
    use ProjectMenu::*;
    cx.bind_keys([
        KeyBinding::new("cmd-n", New, None),
        KeyBinding::new("cmd-o", Open, None),
        KeyBinding::new("cmd-i", Import, None),
        KeyBinding::new("cmd-shift-o", Projects, None),
        KeyBinding::new("cmd-t", NewDashboard, None),
        KeyBinding::new("cmd-1", Dashboard, None),
        KeyBinding::new("cmd-,", Settings, None),
        KeyBinding::new("cmd-/", Shortcuts, None),
        KeyBinding::new("cmd-w", Close, None),
        KeyBinding::new("cmd-shift-]", Next, None),
        KeyBinding::new("cmd-shift-[", Previous, None),
        KeyBinding::new("ctrl-tab", Next, None),
        KeyBinding::new("ctrl-shift-tab", Previous, None),
    ]);
    cx.bind_keys((2..=9).map(|index| KeyBinding::new(&format!("cmd-{index}"), WindowIndex(index), None)));
    vec![
        MenuItem::action("New Project", New),
        MenuItem::action("Open Project…", Open),
        MenuItem::action("Save Project As…", SaveAs),
        MenuItem::action("Projects", Projects),
        MenuItem::separator(),
        MenuItem::action("Import Media…", Import),
    ]
}

#[cfg(target_os = "macos")]
pub(crate) fn window_items() -> Vec<MenuItem> {
    use ProjectMenu::*;
    let mut items = vec![
        MenuItem::separator(),
        MenuItem::action("New Project Dashboard", NewDashboard),
        MenuItem::action("Close Project Window", Close),
        MenuItem::separator(),
        MenuItem::action("Next Project Window", Next),
        MenuItem::action("Previous Project Window", Previous),
        MenuItem::action("Show Dashboard", Dashboard),
    ];
    items.extend((2..=9).map(|index| MenuItem::action(format!("Show Project Window {index}"), WindowIndex(index))));
    items
}

/// Commands reuse the same package, project validation and existing-window
/// handshake as the installed CLI. No shell interprets a picked path.
fn project_commands(menu: ProjectMenu, project: &Path, path: &Path, saved: bool) -> Result<Vec<Vec<OsString>>> {
    use ProjectMenu::*;
    anyhow::ensure!(path.is_absolute(), "Choose an absolute project path");
    let words = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
    let open = |kind, path: &Path| {
        let mut args = words(&[kind, "open"]);
        args.push(path.into());
        args.push("--focus".into());
        args
    };
    Ok(match menu {
        New => {
            let path = path.with_extension("plastic");
            let name = path.file_stem().and_then(|name| name.to_str()).context("Enter a project name")?;
            anyhow::ensure!(!name.trim().is_empty(), "Enter a project name");
            let mut create = words(&["project", "create", "--out"]);
            create.push(path.as_os_str().into());
            create.push("--".into());
            create.push(name.into());
            vec![create, open("app", &path)]
        }
        Open => vec![open("project", path)],
        SaveAs => {
            anyhow::ensure!(saved, "Save your changes before making a portable copy.");
            let mut args = words(&["project", "save-as"]);
            args.extend([project.as_os_str().into(), path.with_extension("plasticproj").into()]);
            vec![args]
        }
        _ => anyhow::bail!("not a project file command"),
    })
}

fn confined_output(root: &Path, path: &Path, extension: &str) -> Result<PathBuf> {
    let root = root.canonicalize().context("resolve proof fixture")?;
    let parent = path.parent().context("no output directory")?.canonicalize()?;
    anyhow::ensure!(parent.starts_with(&root), "proof menu output escaped the fixture");
    let output = parent.join(path.file_name().context("no output filename")?).with_extension(extension);
    anyhow::ensure!(matches!(output.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound),
        "proof menu output already exists: {}", output.display());
    Ok(output)
}

pub(crate) fn run_project_commands(cli: &Path, commands: Vec<Vec<OsString>>) -> Result<()> {
    for args in commands {
        let output = std::process::Command::new(cli).args(args)
            .env_remove(plastic_core::history::WRITER_ENV)
            .stdin(std::process::Stdio::null()).output()?;
        anyhow::ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(())
}

impl Preview {
    pub(crate) fn proof_project_menu(&mut self, title: &str, paths: Vec<PathBuf>, query: Option<String>, key: Option<&str>,
        window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let installed = crate::native_menus::registered_project_action(cx, title)
            .with_context(|| format!("no installed menu item: {title}"))?;
        let action = *installed.as_any().downcast_ref::<ProjectMenu>().context("not a project menu item")?;
        let installed = if let Some(key) = key {
            let key = gpui::Keystroke::parse(key)?;
            window.bindings_for_action_in(&action, &self.focus).into_iter()
                .find(|binding| matches!(binding.keystrokes(), [stroke] if key.should_match(stroke)))
                .with_context(|| format!("{title} has no installed binding for {key}"))?
                .action().boxed_clone()
        } else {
            installed
        };
        let fixture_root = if action == ProjectMenu::SaveAs {
            let parent = self.dir.parent().context("no fixture directory")?;
            let library = std::env::var_os("PLASTIC_LIBRARY").map(PathBuf::from)
                .context("proof Save As requires an isolated fixture library")?;
            anyhow::ensure!(library.is_absolute() && library.canonicalize()? == parent,
                "proof Save As requires the fixture library to contain the source project");
            parent
        } else {
            self.dir.as_path()
        };
        let mut confined = Vec::new();
        for path in paths {
            anyhow::ensure!(path.components().all(|part| matches!(part, std::path::Component::Normal(_))),
                "proof menu paths must be relative to the fixture");
            let path = fixture_root.join(path);
            if action == ProjectMenu::New {
                confined.push(confined_output(fixture_root, &path, "plastic")?);
            } else if action == ProjectMenu::SaveAs {
                confined.push(confined_output(fixture_root, &path, "plasticproj")?);
            } else {
                let path = path.canonicalize()?;
                anyhow::ensure!(path.starts_with(fixture_root), "proof menu input escaped the fixture");
                confined.push(path);
            }
        }
        self.chrome.proof_menu = Some((action, confined, query));
        window.dispatch_action(installed, cx);
        Ok(())
    }

    pub(super) fn project_menu(&mut self, action: ProjectMenu, window: &mut Window, cx: &mut Context<Self>) {
        use ProjectMenu::*;
        if self.capturing_binding() { return; }
        let proof = self.chrome.proof_menu.take().filter(|(expected, _, _)| *expected == action);
        if proof.is_some() && std::env::var("PLASTIC_W3_DISCONNECT_MENU").as_deref() == Ok(action.proof_id()) {
            return;
        }
        if action == Close {
            if self.prepare_close(window) {
                window.remove_window();
            }
            cx.notify();
            return;
        }
        if self.editor_modal_open() || self.prompt.is_some() || self.close_prompt.visible() {
            return;
        }
        match action {
            Shortcuts => {
                self.chrome.help = true;
                self.chrome.project_page = None;
                let query = proof.and_then(|(_, _, query)| query).unwrap_or_default();
                self.chrome.help_query = editing::TextField::new(&query, false);
                window.focus(&self.focus);
            }
            Dashboard | NewDashboard | Projects | Settings => {
                self.chrome.help = false;
                self.chrome.binding_capture = None;
                self.chrome.binding_error = None;
                self.chrome.project_page = Some(if action == NewDashboard { Dashboard } else { action });
                window.focus(&self.focus);
            }
            Next | Previous | WindowIndex(_) => {
                let target = crate::menu_windows::selection(action, &self.dir, &crate::menu_windows::ordered(self.windows.registry()));
                if let Some(target) = target {
                    self.switch_project_window(&target, window, cx);
                } else {
                    cx.propagate();
                }
            }
            New | Open | SaveAs | Import if proof.is_some() => {
                let (_, paths, _) = proof.expect("checked proof input");
                self.consume_menu_paths(action, Ok((!paths.is_empty()).then_some(paths)), window, cx);
            }
            Import => self.pick_import_media(window, cx),
            Open => self.pick_menu_paths(action, PathPromptOptions {
                files: true, directories: true, multiple: false, prompt: Some("Open Project".into()),
            }, window, cx),
            New | SaveAs => self.pick_project_destination(action, window, cx),
            Close => unreachable!(),
        }
        cx.notify();
    }

    pub(crate) fn pick_import_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_menu_paths(ProjectMenu::Import, PathPromptOptions {
            files: true, directories: false, multiple: true, prompt: Some("Import Media".into()),
        }, window, cx);
    }

    pub(crate) fn pick_menu_paths(&mut self, action: ProjectMenu, options: PathPromptOptions,
        window: &mut Window, cx: &mut Context<Self>) {
        if self.no_activate || self.chrome.menu_picker_open { return; }
        self.chrome.menu_picker_open = true;
        let picked = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let picked = picked.await.map_err(anyhow::Error::from).and_then(|result| result);
            let _ = this.update_in(cx, |this, window, cx| this.consume_menu_paths(action, picked, window, cx));
        }).detach();
    }

    fn pick_project_destination(&mut self, action: ProjectMenu, window: &mut Window, cx: &mut Context<Self>) {
        if self.no_activate || self.chrome.menu_picker_open { return; }
        if action == ProjectMenu::SaveAs && (self.dirty || self.draft.is_some() || self.inline.is_some()) {
            self.note = Some("Save your changes before making a portable copy.".into());
            return;
        }
        let base = self.dir.parent().unwrap_or(&self.dir);
        let name = if action == ProjectMenu::New {
            "Untitled.plastic".to_owned()
        } else {
            let stem = self.dir.file_stem().unwrap_or_default().to_string_lossy();
            format!("{stem}.plasticproj")
        };
        self.chrome.menu_picker_open = true;
        let picked = cx.prompt_for_new_path(base, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let picked = picked.await.map_err(anyhow::Error::from)
                .and_then(|result| result.map(|path| path.map(|path| vec![path])));
            let _ = this.update_in(cx, |this, window, cx| this.consume_menu_paths(action, picked, window, cx));
        }).detach();
    }

    fn consume_menu_paths(&mut self, action: ProjectMenu, picked: Result<Option<Vec<PathBuf>>>,
        window: &mut Window, cx: &mut Context<Self>) {
        self.chrome.menu_picker_open = false;
        match picked {
            Ok(Some(paths)) if action == ProjectMenu::Import => self.ingest_catalog(&paths),
            Ok(Some(paths)) if paths.len() == 1 => self.run_project_file_action(action, &paths[0], window, cx),
            Ok(_) => {}
            Err(error) => self.note = Some(format!("Could not choose a file: {error:#}")),
        }
        cx.notify();
    }

    pub(crate) fn run_project_file_action(&mut self, action: ProjectMenu, path: &Path,
        window: &mut Window, cx: &mut Context<Self>) {
        let mut launch = None;
        let mut commands = project_commands(
            action,
            &self.dir,
            path,
            !self.dirty && self.draft.is_none() && self.inline.is_none(),
        );
        if self.no_activate && let Ok(commands) = &mut commands {
            // Record the exact production launch request; never launch or
            // focus another window from the background proof.
            if matches!(action, ProjectMenu::New | ProjectMenu::Open) {
                launch = commands.pop();
            }
        }
        cx.spawn_in(window, async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                let commands = commands?;
                let cli = chat::plastic_cli().context("Install the Plastic CLI next to the editor")?;
                run_project_commands(&cli, commands)
            });
            let result = work.await;
            let _ = this.update_in(cx, |this, _, cx| {
                match result {
                    Ok(()) if action == ProjectMenu::SaveAs => this.note = Some("Project copy saved".into()),
                    Ok(()) => {
                        if let Some(launch) = launch {
                            this.note = Some(format!("Project launch request: {}", serde_json::json!(launch)));
                        }
                        this.chrome.project_page = None;
                    }
                    Err(error) => this.note = Some(format!("Project action failed: {error:#}")),
                }
                cx.notify();
            });
        }).detach();
    }
}

#[cfg(test)]
#[path = "w3_menus_project.rs"]
mod w3_menus_project;

impl ProjectMenu {
    fn proof_id(self) -> &'static str {
        match self {
            Self::New => "new", Self::Open => "open", Self::SaveAs => "save-as", Self::Import => "import",
            Self::Dashboard | Self::NewDashboard | Self::Projects => "dashboard", Self::Settings => "settings",
            Self::Shortcuts => "shortcuts", Self::Close => "close",
            Self::Next | Self::Previous | Self::WindowIndex(_) => "switch",
        }
    }
}

use Command::*;

const EDITOR_SHORTCUTS: &[(&str, &str, &[Command])] = &[
    ("Playback", "Play / pause", &[Play]),
    ("Playback", "Faster playback", &[FasterPlayback]),
    ("Playback", "Slower playback", &[SlowerPlayback]),
    ("Playback", "Seek five seconds", &[SeekBack, SeekForward]),
    ("Playback", "Step one frame", &[FrameBack, FrameForward]),
    ("Playback", "First or last frame", &[Beginning, End]),
    ("Playback", "Jump to marker", &[MarkerBack, MarkerForward]),
    ("Playback", "Jog reverse / stop / forward", &[JogReverse, JogStop, JogForward]),
    ("Playback", "Previous or next edit", &[PrevEdit, NextEdit]),
    ("Playback", "Go to timecode", &[GoToTimecode]),
    ("Playback", "Mark In / Out", &[MarkIn, MarkOut]),
    ("Playback", "Clear In and Out", &[ClearRange]),
    ("Playback", "Play In to Out", &[PlayRange]),
    ("Playback", "Toggle loop", &[ToggleLoop]),
    ("Timeline", "Split at playhead", &[Split]),
    ("Timeline", "Blade tool", &[SplitMode]),
    ("Timeline", "Select, ripple, roll, slip, hand and zoom tools", &[
        Tool(crate::pro_tools::Tool::Select), Tool(crate::pro_tools::Tool::Ripple),
        Tool(crate::pro_tools::Tool::Roll), Tool(crate::pro_tools::Tool::Slip),
        Tool(crate::pro_tools::Tool::Hand), Tool(crate::pro_tools::Tool::Zoom)]),
    ("Timeline", "Append, insert, overwrite source", &[Append, InsertEdit, Overwrite]),
    ("Timeline", "Delete selection or gap", &[Timeline(Shortcut::Delete)]),
    ("Timeline", "Ripple delete selection", &[RippleDelete]),
    ("Timeline", "Zoom timeline", &[ZoomIn, ZoomOut]),
    ("Timeline", "Add transition at playhead", &[Timeline(Shortcut::Transition)]),
    ("Timeline", "Mute selected", &[Timeline(Shortcut::Mute)]),
    ("Timeline", "Remove silences", &[Timeline(Shortcut::RemoveSilences)]),
    ("Timeline", "Add marker", &[Marker]),
    ("Timeline", "Add keyframe", &[Keyframe]),
    ("Timeline", "Toggle keyframe lanes", &[Timeline(Shortcut::KeyframeLanes)]),
    ("Timeline", "Select all", &[SelectAll]),
    ("Timeline", "Undo / redo", &[Undo, Redo]),
    ("Timeline", "Cut / copy / paste", &[Cut, Copy, Paste]),
    ("Timeline", "Paste effects", &[PasteEffects]),
    ("Timeline", "Duplicate selection", &[Duplicate]),
    ("Timeline", "Nudge selection", &[NudgeBack, NudgeForward]),
    ("Tools", "Add title", &[Title]),
    ("Tools", "Captions", &[Captions]),
    ("Tools", "Colour", &[Colour]),
    ("Project and panels", "Toggle Library", &[ToggleLibrary]),
    ("Project and panels", "Workspaces", &[
        Workspace(crate::pro_workspace::Workspace::Edit), Workspace(crate::pro_workspace::Workspace::Colour),
        Workspace(crate::pro_workspace::Workspace::Audio), Workspace(crate::pro_workspace::Workspace::Deliver)]),
    ("Project and panels", "Viewer guides", &[Guides]),
    ("Project and panels", "Scopes", &[Scopes]),
    ("Project and panels", "Save", &[Save]),
    ("Project and panels", "Resolve save conflicts", &[KeepLocal, TakeExternal]),
    ("Project and panels", "Export", &[Export]),
];

const FIXED_SHORTCUTS: &[(&str, &str, &str)] = &[
    ("Project and panels", "New project", "⌘N"),
    ("Project and panels", "Open project", "⌘O"),
    ("Project and panels", "Import media", "⌘I"),
    ("Project and panels", "Dashboard", "⌘1 / ⌘T"),
    ("Project and panels", "Projects", "⇧⌘O"),
    ("Project and panels", "Inspector", "⌘2"),
    ("Project and panels", "Chat", "⇧⌘J"),
    ("Project and panels", "Settings", "⌘,"),
    ("Project and panels", "Keyboard shortcuts", "⌘/"),
];

fn help_rows(bindings: &Bindings) -> impl Iterator<Item = (&'static str, &'static str, String)> + '_ {
    EDITOR_SHORTCUTS.iter().map(|&(group, label, commands)| {
        let keys = commands.iter().map(|command| bindings.label(*command)).collect::<Vec<_>>().join(" / ");
        (group, label, keys)
    }).chain(FIXED_SHORTCUTS.iter().map(|&(group, label, key)| (group, label, key.into())))
}

fn row_matches(query: &str, group: &str, label: &str, key: &str) -> bool {
    query.is_empty() || [group, label, key].iter().any(|field| field.to_lowercase().contains(query))
}

pub(crate) fn active_shortcut_matches<'a>(
    bindings: &'a Bindings, query: &str,
) -> impl Iterator<Item = (&'static str, &'static str, String)> + use<'a> {
    let query = query.trim().to_lowercase();
    help_rows(bindings).filter(move |(group, label, key)| row_matches(&query, group, label, key))
}

#[cfg(test)]
fn shortcut_matches(query: &str) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    type Row = (&'static str, &'static str, String);
    static DEFAULT_ROWS: std::sync::OnceLock<Vec<Row>> = std::sync::OnceLock::new();
    let query = query.trim().to_lowercase();
    DEFAULT_ROWS.get_or_init(|| help_rows(&Bindings::default()).collect()).iter()
        .filter(move |(group, label, key)| row_matches(&query, group, label, key))
        .map(|(group, label, key)| (*group, *label, key.as_str()))
}

fn library_projects(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(root) else { return vec![] };
    let mut projects: Vec<_> = entries.filter_map(|entry| {
        let path = entry.ok()?.path();
        (path.extension()?.eq_ignore_ascii_case("plastic") && path.join("project.json").is_file())
            .then(|| (path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path))
    }).collect();
    projects.sort_unstable();
    projects
}

impl Preview {
    pub(crate) fn help_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        use editing::FieldKey;
        if key.modifiers.platform && !matches!(key.key.as_str(), "a" | "c" | "v" | "x" | "z") {
            return false;
        }
        match self.chrome.help_query.key(key, || crate::text_commands::paste(cx)) {
            FieldKey::Cancel => self.chrome.help = false,
            FieldKey::Copy(text) => crate::text_commands::copy(cx, text),
            _ => {}
        }
        true
    }

    pub(crate) fn project_menu_page(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use ProjectMenu::*;
        let page = self.chrome.project_page?;
        let control = |id, title, action, cx: &Context<Self>| {
            self.chrome.measured.editor_action(t::keyboard_button(text_button(id, title)), id, cx,
                move |this, window, cx| this.project_menu(action, window, cx))
        };
        let name = match page { Settings => "Settings", Projects => "Projects", _ => "Dashboard" };
        let mut body = div().id("project-menu-body").relative().max_h(px(330.)).overflow_y_scroll()
            .child(self.chrome.measured.mark(format!("project_page:{name}")));
        if page == Settings {
            body = body.child(control("settings_shortcuts", "Keyboard shortcuts", Shortcuts, cx))
                .child(self.chrome.measured.editor_action(t::keyboard_button(text_button("settings-storage", "Library storage")),
                    "settings_storage", cx, |this, _, cx| {
                        this.chrome.project_page = None;
                        this.chrome.storage.open = true;
                        cx.notify();
                    }))
                .child(self.binding_settings(cx));
        } else {
            let root = std::env::var_os("PLASTIC_LIBRARY").filter(|path| !path.is_empty()).map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|home| crate::w2_library_storage::configured_path(Path::new(&home))));
            if page == Dashboard {
                body = body.child("Open a project or start with a blank timeline.")
                    .child(control("dashboard-projects", "Projects", Projects, cx))
                    .child(self.open_window_list(cx));
            } else {
                let projects = root.as_deref().map(library_projects).unwrap_or_default();
                if projects.is_empty() {
                    body = body.child("No projects in the library.");
                }
                for (label, path) in projects {
                    let id: gpui::SharedString = path.to_string_lossy().into_owned().into();
                    body = body.child(t::keyboard_button(text_button(id, label)).on_click(
                        cx.listener(move |this, _, window, cx| {
                            if !this.no_activate {
                                this.run_project_file_action(Open, &path, window, cx);
                            }
                        })));
                }
            }
            body = body.child(control("dashboard-new", "New Project", New, cx))
                .child(control("dashboard-open", "Open Project…", Open, cx));
        }
        Some(div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000077))
            .flex().justify_center().items_center()
            .child(div().w(px(440.)).p(px(t::XL)).bg(rgb(t::DIALOG)).rounded(px(t::MD))
                .child(flex_row().justify_between()
                    .child(div().text_size(t::ui(t::PANEL_TITLE)).child(name))
                    .child(t::keyboard_button(text_button("project-page-close", "Close")).on_click(
                        cx.listener(|this, _, _, cx| { this.chrome.project_page = None; cx.notify(); }))))
                .child(body)).into_any_element())
    }
}

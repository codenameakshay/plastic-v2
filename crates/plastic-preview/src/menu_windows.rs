use super::*;
use crate::chrome::{flex_row, heading, text_button};
use crate::project_menus::ProjectMenu;
use crate::theme as t;
use std::fs::{self, OpenOptions};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenEditor {
    pub(crate) project: PathBuf,
    name: String,
    pid: u32,
}

fn live(registry: &Path) -> Vec<OpenEditor> {
    let Ok(entries) = fs::read_dir(registry) else { return vec![] };
    let mut windows: Vec<_> = entries.filter_map(|entry| {
        let entry = entry.ok()?;
        let pid = entry.file_name().to_str()?.parse::<u32>().ok()?;
        let project = serde_json::from_slice::<PathBuf>(&fs::read(entry.path()).ok()?).ok()?;
        // The registration isn't enough on its own: a killed editor can leave
        // files behind. Require the universal lease and the matching live PID.
        let state_dir = project.join(".plastic");
        if !project.is_absolute() || !plastic_core::external_writer::has_live_window_lease(&state_dir) {
            return None;
        }
        let state: serde_json::Value = serde_json::from_slice(&fs::read(state_dir.join("app.json")).ok()?).ok()?;
        let alive = std::process::Command::new("/bin/kill").args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null()).status().is_ok_and(|status| status.success());
        (alive && state["pid"].as_u64() == Some(u64::from(pid))
            && state["project"].as_str().map(Path::new) == Some(&project))
            .then(|| OpenEditor { project, name: state["name"].as_str().unwrap_or("Untitled").into(), pid })
    }).collect();
    windows.sort_unstable_by_key(|window| window.pid);
    windows
}

pub(crate) fn ordered(registry: &Path) -> Vec<OpenEditor> {
    let order: Vec<PathBuf> = fs::read(registry.join("menu-order.json")).ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let mut windows = live(registry);
    windows.sort_by_key(|window| order.iter().position(|path| *path == window.project).unwrap_or(usize::MAX));
    windows
}

fn move_window(registry: &Path, project: &Path, earlier: bool) -> Result<()> {
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(registry.join("menu-order.lock"))?;
    lock.try_lock().context("Window order is being updated")?;
    let mut windows = ordered(registry);
    let index = windows.iter().position(|window| window.project == project).context("The project window closed")?;
    let other = if earlier { index.checked_sub(1) } else { (index + 1 < windows.len()).then_some(index + 1) };
    if let Some(other) = other {
        windows.swap(index, other);
        let paths = windows.iter().map(|window| &window.project).collect::<Vec<_>>();
        app::atomic_json(&registry.join("menu-order.json"), &serde_json::json!(paths))?;
    }
    Ok(())
}

pub(crate) fn selection(action: ProjectMenu, current: &Path, ordered: &[OpenEditor]) -> Option<PathBuf> {
    let index = ordered.iter().position(|window| window.project == current)?;
    if ordered.len() <= 1 { return None; }
    let pick = match action {
        ProjectMenu::Next => ordered.get((index + 1) % ordered.len()),
        ProjectMenu::Previous => ordered.get((index + ordered.len() - 1) % ordered.len()),
        ProjectMenu::WindowIndex(index) => ordered.get(usize::from(index).checked_sub(1)?),
        _ => None,
    }?;
    (pick.project != current).then(|| pick.project.clone())
}

fn switch_request(project: &Path) -> Vec<std::ffi::OsString> {
    vec!["app".into(), "switch".into(), project.as_os_str().to_owned()]
}

impl Preview {
    pub(crate) fn switch_project_window(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let request = switch_request(path);
        if self.no_activate {
            if app::proof_build() && std::env::var("PLASTIC_PROOF_CAPTURE_ONLY").as_deref() == Ok("1") {
                self.note = Some(format!("Project switch request: {}", serde_json::json!(request)));
            }
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                let cli = chat::plastic_cli().context("Install the Plastic CLI next to the editor")?;
                crate::project_menus::run_project_commands(&cli, vec![request])
            }).await;
            let _ = this.update_in(cx, |this, _, cx| {
                if let Err(error) = result {
                    this.note = Some(format!("Could not switch project windows: {error:#}"));
                }
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn open_window_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let windows = ordered(self.windows.registry());
        let mut list = div().flex().flex_col().gap(px(t::XS)).child(heading("Open project windows"));
        for (index, entry) in windows.iter().enumerate() {
            let path = entry.project.clone();
            let current = path == self.dir;
            let prefix = format!("project-window:{}", entry.pid);
            let mut row = flex_row().text_size(px(t::UI))
                .child(div().text_color(rgb(t::SECONDARY)).child((index + 1).to_string()));
            if current {
                row = row.child(div().flex_1().child(format!("{} (current)", entry.name)));
            } else {
                row = row.child(self.chrome.measured.editor_action(
                    t::keyboard_button(text_button(gpui::SharedString::from(prefix.clone()), entry.name.clone())).flex_1(),
                    prefix.clone(), cx, move |this, window, cx| {
                        this.switch_project_window(&path, window, cx);
                        cx.notify();
                    }));
            }
            for (earlier, label, suffix) in [(true, "↑", "up"), (false, "↓", "down")] {
                if (earlier && index == 0) || (!earlier && index + 1 == windows.len()) { continue; }
                let path = entry.project.clone();
                let id = format!("{prefix}:{suffix}");
                row = row.child(self.chrome.measured.editor_action(
                    t::keyboard_button(text_button(gpui::SharedString::from(id.clone()), label))
                        .tooltip(t::tip(if earlier { "Move window earlier" } else { "Move window later" })),
                    id, cx, move |this, _, cx| {
                        if app::proof_build() && this.no_activate
                            && std::env::var("PLASTIC_W3_DISCONNECT_WINDOW_ORDER").as_deref() == Ok("1") {
                            return;
                        }
                        if let Err(error) = move_window(this.windows.registry(), &path, earlier) {
                            this.note = Some(format!("Could not reorder windows: {error:#}"));
                        }
                        cx.notify();
                    }));
            }
            list = list.child(row);
        }
        list
    }
}

#[cfg(test)]
#[path = "w3_menus_windows.rs"]
mod w3_menus_windows;

//! Control states for the design atlas, without native input or extra windows.

use super::*;
use gpui::{AnyElement, AnyView};
use std::path::Path;

mod provider;

pub(crate) use provider::chat_fixture;

#[derive(Default)]
pub(crate) struct State {
    overlay: Option<Overlay>,
    export: Option<Sender<ExportReport>>,
    insights: Option<w2_library_insights::design_capture::Loading>,
    previous_view: Option<View>,
}

enum Overlay {
    Dashboard(u5_dashboard::design_capture::View),
    Recipes(gpui::Entity<u4_recipes::Browser>),
}

fn enabled() -> bool {
    app::proof_build()
        && std::env::var("PLASTIC_PROOF_CAPTURE_ONLY").as_deref() == Ok("1")
        && std::env::var("PLASTIC_DESIGN_CAPTURE").as_deref() == Ok("1")
}

pub(crate) fn display(cx: &App, no_activate: bool) -> Result<Option<gpui::DisplayId>> {
    if !enabled() || !no_activate { return Ok(None); }
    let requested: u32 = std::env::var("PLASTIC_DESIGN_CAPTURE_DISPLAY")?
        .parse().context("invalid design capture display ID")?;
    let display = cx.displays().into_iter().find(|display| u32::from(display.id()) == requested)
        .context("the capture display is no longer active")?;
    Ok(Some(display.id()))
}

fn library(project: &Path) -> Result<PathBuf> {
    let root = PathBuf::from(std::env::var_os("PLASTIC_LIBRARY").context("no design capture library")?);
    anyhow::ensure!(root.is_absolute() && project.parent() == Some(&root)
        && root.canonicalize()? == root, "design capture needs a project in its isolated library");
    Ok(root)
}

impl Preview {
    pub(crate) fn design_capture_action(&mut self, state: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        use chrome::SidePanel::{Chat, Inspector, Library};
        anyhow::ensure!(enabled() && self.no_activate, "design capture needs the invisible proof build");
        let root = library(&self.dir)?;
        let width = f32::from(window.viewport_size().width);
        match state {
            "dashboard" | "dashboard-empty" | "dashboard-focus" | "dashboard-error" | "settings" => {
                let root = match state {
                    "dashboard-empty" => root.join("empty"),
                    "dashboard-error" => self.dir.join("project.json"),
                    _ => root,
                };
                let fonts = theme::Fonts {
                    ui: self.chrome.fonts.ui.clone(),
                    mono: self.chrome.fonts.mono.clone(),
                };
                let view = u5_dashboard::design_capture::View::new(root, fonts,
                    state == "settings", state == "dashboard-focus", window, cx);
                self.design_capture.overlay = Some(Overlay::Dashboard(view));
            }
            "recipes" | "recipe-loading" | "recipe-detail" => {
                let fonts = self.chrome.fonts.clone();
                let browser = cx.new(|cx| u4_recipes::Browser::new(fonts, cx));
                cx.observe(&browser, |_, _, cx| cx.notify()).detach();
                if state != "recipes" {
                    browser.update(cx, |browser, cx| {
                        u4_recipes::design_capture::detail(browser, window, cx, state == "recipe-detail");
                    });
                }
                self.design_capture.overlay = Some(Overlay::Recipes(browser));
            }
            "close-overlay" => {
                self.design_capture.overlay = None;
                window.focus(&self.focus);
            }
            "editor" => {
                self.chrome.set_panel(Library, width, true);
                self.chrome.set_panel(Chat, width, false);
                self.chrome.set_panel(Inspector, width, true);
                self.panel = None;
                self.chrome.insights.close_view();
            }
            "media-library" => {
                self.chrome.set_panel(Library, width, true);
                self.chrome.set_panel(Inspector, width, false);
                self.panel = None;
                self.chrome.library_menu = None;
                self.chrome.search_active = false;
                self.chrome.insights.close_view();
            }
            "library-focus" => {
                self.chrome.search_active = true;
                window.focus(&self.focus);
            }
            "library-query" => {
                self.chrome.insights.close_view();
                self.chrome.search = editing::TextField::new("warm horizon", false);
                self.browser_selected = None;
            }
            "library-clear-query" => {
                self.chrome.search = editing::TextField::new("", false);
                self.browser_selected = None;
            }
            "insights-loading" | "insights-empty" | "insights-error" | "insights-results" => {
                self.design_capture.insights = w2_library_insights::design_capture::show(self, state)?;
            }
            "inspector" => {
                self.chrome.set_panel(Inspector, width, true);
                self.panel = None;
            }
            "trim" | "snap-trim" => {
                let id = self.selected.as_deref().context("select a clip to trim")?;
                let (row, index) = ops::find(&self.project, id).context("selected clip was not found")?;
                let density = timeline::Density::for_height(f32::from(window.viewport_size().height));
                let (top, height) = self.timeline_rows(density).nth(row).context("clip row was not found")?;
                let y = top + height / 2. + timeline::RULER_H;
                let item = &self.project.tracks[row].items[index];
                let (left, drawn) = if self.timeline_overview() {
                    let left = self.view.x_of(item.start).max(timeline::LABEL_W);
                    (left, self.view.x_of(item.end).min(width) - left)
                } else {
                    timeline::clip_pixels(&self.view, item, width).context("trim clip is off screen")?
                };
                anyhow::ensure!(drawn > 0., "trim clip has no visible width");
                let x = left + drawn - (drawn / 6.).min(1.);
                self.timeline_down(x, y, density, false, false);
                anyhow::ensure!(self.drag.as_ref().is_some_and(|d| d.mode == DragMode::TrimEnd),
                    "the selected clip's trim handle was not hit");
                let was_snapping = self.chrome.snap;
                self.chrome.snap = state == "snap-trim";
                let near = if self.chrome.snap { 3. } else { 0. };
                self.timeline_move(x - self.view.zoom + near, y, density);
                self.chrome.snap = was_snapping;
                anyhow::ensure!(self.drag.as_ref().and_then(|d| timeline::drag_op(d, &self.view, &self.project)).is_some(),
                    "the trim did not produce a draft");
                if state == "snap-trim" {
                    anyhow::ensure!(self.chrome.snap_edge.is_some(), "the trim did not snap");
                }
            }
            "abort-trim" => self.drag = None,
            "split-hover" | "split-edge" => {
                let id = self.selected.as_deref().context("select a clip to preview a split")?;
                let (row, index) = ops::find(&self.project, id).context("selected clip was not found")?;
                let clip = &self.project.tracks[row].items[index];
                let at = (clip.start.secs() + clip.end.secs()) / 2.;
                let x = if state == "split-edge" {
                    let x = width - 12.;
                    self.design_capture.previous_view = Some(self.view);
                    self.view.zoom = (x - timeline::LABEL_W) / (at as f32 * 0.75);
                    self.view.scroll = at - self.view.span(x - timeline::LABEL_W);
                    x
                } else {
                    (self.view.x_of(clip.start) + self.view.x_of(clip.end)) / 2.
                };
                let (id, at) = timeline::split_preview(&self.project, self.view, row, x,
                    self.timeline_overview()).context("no split at the center of the clip")?;
                self.toggle_split_mode();
                self.chrome.split_hover = Some((row, id, at));
            }
            "clear-split-hover" => {
                self.toggle_split_mode();
                if let Some(previous) = self.design_capture.previous_view.take() { self.view = previous; }
            }
            "close-menu" => self.chrome.clip_menu = None,
            "export-dialog" => {
                self.export_settings.path = Some(root.join("Coastline Deliverables").join("Coastline.mp4"));
                self.run_configured_shortcut(x2_bindings::Command::Export, window);
            }
            "export-progress" => {
                anyhow::ensure!(self.export.is_none(), "export already running");
                self.close_export_dialog();
                let now = Instant::now();
                let started = now.checked_sub(Duration::from_secs(9)).unwrap_or(now);
                let mut progress = export_progress::Progress::new(started);
                progress.update(started, "video", 420, 900);
                let (sender, result) = channel();
                self.export = Some(ExportJob {
                    out: self.export_path(), cancelable: true, cancel: Default::default(),
                    progress: Arc::new(Mutex::new(progress)), result, worker: None, interval: None,
                });
                self.design_capture.export = Some(sender);
            }
            "export-error" => {
                let sender = self.design_capture.export.take().context("no design export is active")?;
                sender.send(ExportReport {
                    result: Err("Could not finish the export. The destination is not writable.".into()),
                    diagnostics: Default::default(),
                }).context("design export receiver was closed")?;
            }
            _ => anyhow::bail!("unknown design capture state"),
        }
        cx.notify();
        Ok(())
    }

    pub(crate) fn design_capture_view(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (view, label): (AnyView, _) = match self.design_capture.overlay.as_ref()? {
            Overlay::Dashboard(view) => (view.element(), view.state(window, cx)),
            Overlay::Recipes(browser) => (browser.clone().into(), u4_recipes::design_capture::state(browser.read(cx))),
        };
        Some(div().absolute().inset_0().occlude().bg(rgb(theme::PAGE))
            .child(view).child(self.chrome.measured.mark(format!("design:{label}"))).into_any_element())
    }
}

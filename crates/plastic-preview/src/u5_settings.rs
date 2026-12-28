use super::Dashboard;
use crate::{chrome::{self, text_button}, icons::Icon, theme as t};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyElement, Context, Div, Window, div, prelude::*, px, rgb};
use std::{path::{Path, PathBuf}, process::Command};

pub(crate) struct Onboarding {
    file: Option<PathBuf>,
    pub(crate) completed: bool,
}

impl Onboarding {
    pub(crate) fn at(home: Option<&Path>) -> Self {
        Self {
            file: home.filter(|path| path.is_absolute())
                .map(|home| home.join("Library/Application Support/plastic/onboarding.json")),
            completed: false,
        }
    }

    pub(crate) fn load(&mut self) -> Result<()> {
        let Some(file) = &self.file else { return Ok(()); };
        self.completed = match std::fs::symlink_metadata(file) {
            Ok(meta) => {
                ensure!(meta.is_file(), "The first-run settings file is not a regular file");
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(file)?)?["completed"]
                    .as_bool().context("The first-run settings do not record completion")?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        Ok(())
    }

    pub(crate) fn set_completed(&mut self, completed: bool) -> Result<()> {
        let file = self.file.as_ref().context("Set HOME to save first-run settings")?;
        crate::app::atomic_json(file, &serde_json::json!({ "completed": completed }))
            .context("Save first-run settings")?;
        self.completed = completed;
        Ok(())
    }
}

const INSTALLERS: [&str; 2] = ["skills", "mcp"];

pub(crate) const PRIVACY_NOTE: &str = "Plastic collects no usage data and sends no crash reports, so there is nothing to turn off. \
    Your projects and media stay on this Mac. Plastic goes online only when you use a feature that needs it, \
    such as a chat provider, the iPhone remote, a download or an update.";

fn run_installer(cli: &Path, installer: &str, dry_run: bool) -> Result<Vec<PathBuf>> {
    let mut command = Command::new(cli);
    command.args([installer, "install", "--agent", "all", "--json"]);
    if dry_run {
        command.arg("--dry-run");
    }
    let output = command.output().with_context(|| format!("Run Plastic {installer} installer"))?;
    ensure!(output.status.success(), "Plastic {installer} installer failed ({}): {}",
        output.status, String::from_utf8_lossy(&output.stderr).trim());
    let response: serde_json::Value = serde_json::from_slice(&output.stdout)
        .with_context(|| format!("Read Plastic {installer} installer result"))?;
    ensure!(response["action"] == "install" && response["dry_run"] == dry_run,
        "Unexpected result from Plastic {installer} installer");
    response["targets"].as_array().filter(|targets| !targets.is_empty())
        .context("Plastic installer has no targets")?.iter().map(|target| {
            target["path"].as_str().or_else(|| target["link"].as_str()).map(PathBuf::from)
                .filter(|path| path.is_absolute()).context("Plastic installer returned an invalid target")
        }).collect()
}

#[derive(Debug)]
pub(crate) struct InstallPlan {
    cli: PathBuf,
    pub(crate) targets: [Vec<PathBuf>; 2],
}

impl InstallPlan {
    pub(crate) fn preview(cli: PathBuf) -> Result<Self> {
        let cli = cli.canonicalize().context("Find the Plastic CLI")?;
        let targets = [run_installer(&cli, INSTALLERS[0], true)?, run_installer(&cli, INSTALLERS[1], true)?];
        Ok(Self { cli, targets })
    }

    pub(crate) fn confirm(self) -> Result<()> {
        let latest = Self::preview(self.cli.clone())?;
        ensure!(latest.cli == self.cli && latest.targets == self.targets,
            "Install destinations changed. Preview them again before installing.");
        run_installer(&self.cli, INSTALLERS[0], false)?;
        run_installer(&self.cli, INSTALLERS[1], false)
            .context("Skills installed, but MCP registration did not complete")?;
        Ok(())
    }
}

#[derive(Default)]
pub(super) enum AgentTools {
    #[default]
    Idle,
    Working(&'static str),
    Review(InstallPlan),
    Result { message: String, failed: bool },
}

impl Dashboard {
    fn set_onboarding(&mut self, completed: bool, cx: &mut Context<Self>) {
        self.onboarding_error = self.onboarding.set_completed(completed)
            .err().map(|error| format!("{error:#}"));
        if self.onboarding_error.is_none() { self.show_settings = false; }
        cx.notify();
    }

    pub(super) fn welcome_card(&self, cx: &Context<Self>) -> Option<Div> {
        (!self.onboarding.completed).then(|| {
            chrome::flex_row().gap(px(t::LG)).flex_wrap()
                .child(chrome::meta_text("You can also use sample media or connect a local agent."))
                .children(self.onboarding_error.as_ref().map(|error| div().text_color(rgb(t::WARNING)).child(error.clone())))
                .child(div().child(t::keyboard_button(text_button("complete-first-run", "Get started"))
                    .on_click(cx.listener(|this, _, _, cx| this.set_onboarding(true, cx)))))
        })
    }

    fn preview_agent_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.agent_tools, AgentTools::Idle | AgentTools::Result { .. }) { return; }
        self.agent_tools = AgentTools::Working("Reading install destinations…");
        cx.spawn_in(window, async move |view, cx| {
            let result = cx.background_executor().spawn(async {
                let cli = crate::chat::plastic_cli().context("Install the Plastic CLI to set up agent tools")?;
                InstallPlan::preview(cli)
            }).await;
            let _ = view.update_in(cx, |view, _, cx| {
                view.agent_tools = match result {
                    Ok(plan) => AgentTools::Review(plan),
                    Err(error) => AgentTools::Result { message: format!("{error:#}"), failed: true },
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn confirm_agent_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.agent_tools, AgentTools::Review(_)) { return; }
        let AgentTools::Review(plan) = std::mem::replace(&mut self.agent_tools, AgentTools::Working("Installing agent tools…")) else {
            unreachable!("Only a reviewed plan can be installed");
        };
        cx.spawn_in(window, async move |view, cx| {
            let result = cx.background_executor().spawn(async move { plan.confirm() }).await;
            let _ = view.update_in(cx, |view, _, cx| {
                view.agent_tools = match result {
                    Ok(()) => AgentTools::Result { message: "Agent skills and MCP tools installed. Restart your agent to load them.".into(), failed: false },
                    Err(error) => AgentTools::Result { message: format!("{error:#}"), failed: true },
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    /// plastic has no telemetry (parity/DECISIONS.md#no-telemetry).
    pub(super) fn settings_screen(&self, cx: &Context<Self>) -> AnyElement {
        let idle = matches!(&self.agent_tools, AgentTools::Idle);
        let preview = || t::keyboard_button(text_button("preview-agent-tools", "Preview install"))
            .on_click(cx.listener(|this, _, window, cx| this.preview_agent_tools(window, cx)));
        let controls = match &self.agent_tools {
            AgentTools::Idle => chrome::flex_row().justify_end().child(preview()),
            AgentTools::Working(message) => chrome::panel_state(Icon::Code, false, *message,
                "The install review will appear here.").child(chrome::skeleton_rows()),
            AgentTools::Review(plan) => {
                let mut destinations = div().id("agent-tool-destinations").max_h(px(240.)).overflow_y_scroll()
                    .flex().flex_col().gap(px(t::MD)).p(px(t::LG)).bg(rgb(t::SUNKEN))
                    .rounded(px(t::CONTROL_RADIUS));
                for (label, paths) in ["Skills and CLI link", "MCP configurations"].into_iter().zip(&plan.targets) {
                    destinations = destinations.child(chrome::section_heading(label));
                    for path in paths {
                        let reveal = path.clone();
                        let parent = path.parent().and_then(|parent| parent.file_name())
                            .unwrap_or_default().to_string_lossy();
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        destinations = destinations.child(chrome::flex_row().justify_between()
                            .child(chrome::meta_text(if self.notice_details { path.display().to_string() }
                                else { format!("{parent}/{name}") }))
                            .child(t::keyboard_button(text_button(gpui::SharedString::from(format!("reveal-install-target:{}", path.display())), "Reveal"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let mut command = Command::new("/usr/bin/open");
                                    if reveal.exists() { command.arg("-R").arg(&reveal); }
                                    else if let Some(parent) = reveal.ancestors().skip(1).find(|dir| dir.is_dir()) {
                                        command.arg(parent);
                                    } else { return; }
                                    this.run_action(|| super::spawn(command), cx);
                                }))));
                    }
                }
                div().flex().flex_col().gap(px(t::SM))
                    .child(div().child(t::keyboard_button(text_button("agent-install-details",
                        if self.notice_details { "Hide details" } else { "Details" }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice_details = !this.notice_details;
                            cx.notify();
                        }))))
                    .when(self.notice_details, |content| content.child(chrome::meta_text(format!("Installer: {}", plan.cli.display()))))
                    .child(destinations)
                    .child(div().flex().justify_end().gap(px(t::SM))
                        .child(t::keyboard_button(text_button("cancel-agent-tools", "Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.agent_tools = AgentTools::Idle;
                                cx.notify();
                            })))
                        .child(t::keyboard_button(chrome::primary_button("confirm-agent-tools", "Install agent tools"))
                            .on_click(cx.listener(|this, _, window, cx| this.confirm_agent_tools(window, cx)))))
            }
            AgentTools::Result { message, failed: true } =>
                chrome::panel_state(Icon::Code, true, "Couldn’t prepare agent tools", "Preview the install to try again.")
                    .child(chrome::flex_row().child(t::keyboard_button(chrome::recovery_button(
                        "preview-agent-tools", "Preview install"))
                        .on_click(cx.listener(|this, _, window, cx| this.preview_agent_tools(window, cx))))
                        .child(t::keyboard_button(text_button("agent-install-error-details",
                            if self.notice_details { "Hide details" } else { "Details" }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.notice_details = !this.notice_details;
                                cx.notify();
                            }))))
                    .when(self.notice_details, |content| content.child(chrome::meta_text(message.clone()))),
            AgentTools::Result { message, failed: false } => div().flex().flex_col().gap(px(t::SM))
                .child(chrome::meta_text(message.clone())).child(chrome::flex_row().child(preview())),
        };
        let card = || chrome::panel_card().flex_none().max_w(px(t::SETTINGS_MAX));
        let sections = ["Local agents", "Agent tools", "iPhone", "Privacy", "First-run"];
        let rail = div().flex_none().w(px(208.)).flex().flex_col().gap(px(t::XS)).p(px(24.))
            .bg(rgb(t::SUNKEN)).border_r_1().border_color(gpui::rgba(t::BORDER))
            .child(chrome::heading("Settings").pb(px(t::LG)))
            .children(sections.into_iter().enumerate().map(|(index, title)| {
                t::keyboard_button(chrome::ghost_button(("settings-anchor", index), title)
                    .h(px(32.)).w_full().justify_start()
                    .when(self.settings_section == index, |b| b.bg(rgb(t::ACCENT)).text_color(rgb(t::TEXT))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_section = index;
                        this.settings_scroll.scroll_to_top_of_item(index);
                        cx.notify();
                    }))
            }))
            .child(div().pt(px(t::LG)).child(t::keyboard_button(chrome::ghost_button("close-settings", "Back to projects"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_settings = false;
                        if matches!(this.agent_tools, AgentTools::Review(_)) {
                            this.agent_tools = AgentTools::Idle;
                        }
                        cx.notify();
                    }))));
        chrome::utility_window(&self.fonts.ui)
            .child(div().w_full().flex().flex_1().min_h(px(0.))
            .child(rail)
            .child(div().id("library-settings").flex_1().min_w(px(0.)).min_h(px(0.)).overflow_y_scroll()
                .track_scroll(&self.settings_scroll).flex().flex_col().gap(px(t::XL)).p(px(46.))
                .child(self.provider_panel(cx).unwrap_or_else(|| card()
                    .child(chrome::heading("Local agents")).into_any_element()))
                .child(card()
                    .child(chrome::heading("Agent tools"))
                    .child(chrome::flex_row().gap(px(t::XL)).justify_between()
                        .pt(px(t::MD)).border_t_1().border_color(gpui::rgba(t::BORDER))
                        .child(chrome::body_text("Install Plastic skills and register Plastic’s MCP tools for supported local agents. Preview the destinations before you install.")
                            .flex_1().min_w(px(0.)).max_w(px(t::PROSE_MAX)))
                        .when(idle, |row| row.child(preview())))
                    .when(!idle, |card| card.child(controls)))
                .child(self.remote_card(card(), cx))
                .child(card()
                    .child(chrome::heading("Privacy"))
                    .child(div().pt(px(t::MD)).border_t_1().border_color(gpui::rgba(t::BORDER))
                        .child(chrome::body_text(PRIVACY_NOTE).id("privacy-note").max_w(px(t::PROSE_MAX)))))
                .child(card()
                    .child(chrome::heading("First-run"))
                    .children(self.onboarding_error.as_ref().map(|_| chrome::meta_text("Couldn’t save first-run settings.").text_color(rgb(t::ERROR))))
                    .child(chrome::flex_row().gap(px(t::XL)).justify_between()
                        .pt(px(t::MD)).border_t_1().border_color(gpui::rgba(t::BORDER))
                        .child(chrome::body_text("Show getting-started tips the next time you open Projects.")
                            .flex_1().min_w(px(0.)))
                        .child(t::keyboard_button(text_button("reset-first-run", "Reset first-run setup"))
                        .on_click(cx.listener(|this, _, _, cx| this.set_onboarding(false, cx)))))))
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "u5b_agent_tools.rs"]
mod u5b_agent_tools;

#[cfg(test)]
#[path = "u5b_onboarding.rs"]
mod u5b_onboarding;

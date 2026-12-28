use anyhow::{Context as _, Result};
use gpui::{
    App, Application, Bounds, Context, FocusHandle, Render, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use std::{io::{Read, Write}, path::Path, process::{Command, Stdio}};

use crate::chrome::text_button;
use crate::editing::{FieldKey, TextField};
use crate::theme as t;

pub(crate) struct Preset {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) prompt: &'static str,
}

pub(crate) const PRESETS: [Preset; 7] = [
    Preset { id: "montage", label: "Montage", prompt: "Make a cinematic montage from my clips and pictures, cut to the beat with the best moments up front and a big finish. It's about " },
    Preset { id: "vlog", label: "Vlog", prompt: "Turn my clips into an engaging vlog with a great opening, add captions and some background music. The day was about " },
    Preset { id: "talking-head", label: "Talking-head", prompt: "Make my talking-head video engaging. Cut the pauses, filler words and repetitions, lead with my strongest point as the hook, and add clean captions. I'm talking about " },
    Preset { id: "explainer", label: "Explainer", prompt: "Make an explainer that breaks the idea into simple steps and uses motion graphics to make it more engaging. Explain " },
    Preset { id: "product-demo", label: "Product demo", prompt: "Make a product demo that shows the problem and how the product solves it. The product is " },
    Preset { id: "promo", label: "Ad / Promo", prompt: "Make a punchy promo with a strong opening or hook, engaging fast visuals, and a compelling reason to care. It's about " },
    Preset { id: "launch", label: "Launch video", prompt: "Make a fast-paced and engaging launch video that builds anticipation, reveals what's new, and ends with a clear call to action. We're launching " },
];

pub(crate) const PRESET_FLAG: &str = "--dashboard-preset";
pub(crate) const DRAFT_STDIN: &str = "--dashboard-draft-stdin";
const MAX_DRAFT: usize = 32 * 1024;

pub(crate) fn draft(id: &str) -> Result<&'static str> {
    PRESETS.iter().find(|preset| preset.id == id).map(|preset| preset.prompt)
        .with_context(|| format!("Unknown dashboard preset: {id}"))
}

pub(crate) fn draft_from_args(args: &[String], input: impl Read) -> Result<Option<String>> {
    if args.iter().skip(1).any(|arg| arg == DRAFT_STDIN) {
        let mut text = String::new();
        input.take(MAX_DRAFT as u64 + 1).read_to_string(&mut text).context("Read dashboard draft")?;
        anyhow::ensure!(text.len() <= MAX_DRAFT, "The dashboard draft exceeds 32 KB");
        return Ok(Some(text));
    }
    args.iter().position(|arg| arg == PRESET_FLAG)
        .map(|i| draft(args.get(i + 1).context("missing dashboard preset id")?).map(str::to_owned))
        .transpose()
}

fn pick_preset(preset: &Preset) -> TextField {
    let mut draft = TextField::new(preset.prompt, true);
    draft.anchor = draft.cursor;
    draft
}

fn add_launch_draft(editor: &mut Command, draft: &str) -> Result<bool> {
    anyhow::ensure!(draft.len() <= MAX_DRAFT, "Shorten the dashboard draft to 32 KB");
    let has_draft = !draft.trim().is_empty();
    if has_draft {
        editor.arg(DRAFT_STDIN).stdin(Stdio::piped());
    }
    Ok(has_draft)
}

struct Dashboard {
    fonts: t::Fonts,
    preset: Option<&'static Preset>,
    draft: TextField,
    draft_focus: FocusHandle,
    choosing: bool,
    error: Option<String>,
}

impl Dashboard {
    fn open_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        self.error = None;
        cx.notify();
        let draft = self.draft.text.clone();
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false, directories: true, multiple: false,
            prompt: Some("Open Plastic project".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = match picked.await {
                Ok(Ok(Some(paths))) => paths.first().map(|path| launch_editor(path, &draft)).transpose(),
                Ok(Ok(None)) => Ok(None),
                Ok(Err(error)) => Err(error),
                Err(error) => Err(error.into()),
            };
            let _ = this.update_in(cx, |this, _, cx| {
                this.choosing = false;
                match result {
                    Ok(Some(())) => cx.quit(),
                    Ok(None) => {}
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        }).detach();
    }
}

pub(crate) fn launch_editor(path: &Path, draft: &str) -> Result<()> {
    anyhow::ensure!(path.join("project.json").is_file(), "Choose a Plastic project folder");
    let mut editor = Command::new(std::env::current_exe()?);
    editor.arg(path);
    let has_draft = add_launch_draft(&mut editor, draft)?;
    let mut child = editor.spawn().context("Open the project editor")?;
    if has_draft {
        child.stdin.take().context("The editor draft input is closed")?
            .write_all(draft.as_bytes()).context("Send the dashboard draft to the editor")?;
    }
    Ok(())
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let mut presets = div().flex().gap(px(t::XS)).flex_wrap();
        for preset in &PRESETS {
            let selected = self.preset.is_some_and(|current| current.id == preset.id);
            presets = presets.child(t::keyboard_button(text_button(preset.id, preset.label))
                .when(selected, |button| button.border_color(rgb(t::RING)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this.choosing {
                        this.preset = Some(preset);
                        this.draft = pick_preset(preset);
                        window.focus(&this.draft_focus);
                        cx.notify();
                    }
                })));
        }
        div().size_full().bg(rgb(t::PAGE)).text_color(rgb(t::TEXT)).font_family(self.fonts.ui.clone())
            .p(px(36.)).flex().flex_col().gap(px(t::MD))
            .child(div().text_size(px(24.)).child("Plastic"))
            .child(div().child("Start with an edit prompt"))
            .child(presets)
            .child(div().id("dashboard-draft").track_focus(&self.draft_focus).tab_index(0)
                .min_h(px(64.)).max_h(px(108.)).overflow_y_scroll().p(px(t::SM))
                .border_1().border_color(gpui::rgba(t::BORDER)).rounded(px(t::SM))
                .focus(|style| style.border_color(rgb(t::RING)))
                .child(super::field_text(&self.draft, self.draft_focus.is_focused(window),
                    "Choose an example or write an edit prompt."))
                .on_click(cx.listener(|this, _, window, _| window.focus(&this.draft_focus)))
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                    if this.choosing { return; }
                    match this.draft.key(&event.keystroke, || crate::text_commands::paste(cx)) {
                        FieldKey::Copy(text) => crate::text_commands::copy(cx, text),
                        FieldKey::Edited => this.preset = None,
                        _ => {}
                    }
                    cx.notify();
                })))
            .child(t::keyboard_button(text_button("open-project", match (self.choosing, self.draft.text.trim().is_empty()) {
                (true, _) => "Choosing project…",
                (false, false) => "Open project with draft",
                (false, true) => "Open project",
            })).on_click(cx.listener(|this, _, window, cx| this.open_project(window, cx))))
            .child(t::keyboard_button(text_button("browse-recipes", "Browse recipes"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let bounds = Bounds::centered(None, size(px(600.), px(520.)), cx);
                    let fonts = this.fonts.clone();
                    if let Err(error) = cx.open_window(WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    }, |_, cx| cx.new(|cx| crate::u4_recipes::Browser::new(fonts, cx))) {
                        this.error = Some(format!("Open recipes: {error:#}"));
                        cx.notify();
                    }
                })))
            .children(self.error.as_ref().map(|error| div().text_color(rgb(t::WARNING)).child(error.clone())))
    }
}

pub(crate) fn run() {
    Application::new().run(|cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        }).detach();
        let fonts = t::Fonts::load(cx);
        let bounds = Bounds::centered(None, size(px(680.), px(420.)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        }, |_, cx| cx.new(|cx| Dashboard {
            fonts, preset: None, draft: TextField::new("", true), draft_focus: cx.focus_handle(),
            choosing: false, error: None,
        }))
            .expect("open dashboard");
    });
}

#[cfg(test)]
#[test]
fn u4_dashboard_preset_preserves_edits_in_the_editor_draft() -> Result<()> {
    let mut draft = pick_preset(&PRESETS[4]);
    draft.key(&gpui::Keystroke {
        modifiers: gpui::Modifiers { platform: true, ..Default::default() },
        key: "v".into(), key_char: None,
    }, || Some("a new camera\n--smoke".into()));
    let mut launch = Command::new("plastic-preview");
    launch.arg("/my project.plastic");
    assert!(add_launch_draft(&mut launch, &draft.text)?);
    let args = launch.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>();
    assert_eq!(args, ["/my project.plastic", "--dashboard-draft-stdin"],
        "the private draft must not appear in the editor's command line");
    assert_eq!(draft_from_args(&args, draft.text.as_bytes())?.as_deref(), Some(
        "Make a product demo that shows the problem and how the product solves it. The product is a new camera\n--smoke",
    ));
    Ok(())
}

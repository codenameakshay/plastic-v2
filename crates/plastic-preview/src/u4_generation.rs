use crate::{Preview, chat, chrome::text_button, editing::{FieldKey, TextField}, theme as t};
use anyhow::{Context as _, Result, ensure};
use gpui::{Bounds, Context, FocusHandle, Render, SharedString, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, rgb, size};
use std::{path::{Path, PathBuf}, process::{Command, Stdio}, sync::{Arc, Mutex}};

pub(crate) const ASPECTS: [&str; 6] = ["Project", "16:9", "9:16", "1:1", "4:3", "3:4"];
pub(crate) const DURATIONS: [u8; 3] = [3, 5, 10];

#[derive(Clone)]
struct ImageRequest {
    prompt: String,
    start: f64,
    aspect: usize,
    duration: u8,
    reference: Option<PathBuf>,
}

impl ImageRequest {
    fn command(&self, cli: &Path, project: &Path) -> Result<Command> {
        let prompt = self.prompt.trim();
        ensure!(!prompt.is_empty(), "Describe the image first.");
        ensure!(prompt.len() <= 32 * 1024, "Shorten the prompt to 32 KB.");
        ensure!(self.start.is_finite() && self.start >= 0., "Invalid timeline position.");
        let mut command = Command::new(cli);
        command.args(["generate", "image"]).arg(project)
            .args(["--start", &self.start.to_string(), "--duration", &self.duration.to_string()])
            .stdin(Stdio::null());
        if self.aspect > 0 {
            command.args(["--aspect", ASPECTS[self.aspect]]);
        }
        if let Some(reference) = &self.reference {
            command.arg("--image").arg(reference);
        }
        command.arg("--").arg(prompt);
        Ok(command)
    }
}

#[derive(Clone)]
enum Status { Running, Saved(String), Failed(String) }

#[derive(Clone)]
struct Job {
    id: u64,
    image: ImageRequest,
    status: Status,
}

#[derive(Default)]
struct State {
    next_id: u64,
    jobs: Vec<Job>,
}

impl State {
    fn begin(&mut self, image: ImageRequest) -> Result<u64> {
        ensure!(!self.jobs.iter().any(|job| matches!(job.status, Status::Running)),
            "An image is already generating in this project.");
        self.next_id += 1;
        if self.jobs.len() >= 20 { self.jobs.remove(0); }
        self.jobs.push(Job { id: self.next_id, image, status: Status::Running });
        Ok(self.next_id)
    }

    fn finish(&mut self, id: u64, result: Result<String>) {
        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
            job.status = match result {
                Ok(path) => Status::Saved(path),
                Err(error) => Status::Failed(format!("{error:#}")),
            };
        }
    }

    fn retry(&self, id: u64) -> Option<ImageRequest> {
        self.jobs.iter().find(|job| job.id == id && matches!(job.status, Status::Failed(_)))
            .map(|job| job.image.clone())
    }

    fn dismiss(&mut self, id: u64) {
        self.jobs.retain(|job| job.id != id || matches!(job.status, Status::Running));
    }
}

#[derive(Clone, Default)]
pub(crate) struct Jobs(Arc<Mutex<State>>);

struct Form {
    project: PathBuf,
    cli: PathBuf,
    font: SharedString,
    focus: FocusHandle,
    prompt: TextField,
    start: f64,
    duration: u8,
    aspect: usize,
    reference: Option<PathBuf>,
    jobs: Jobs,
    error: Option<String>,
}

fn generate(mut command: Command) -> Result<String> {
    let output = command.output().context("Run local Codex image generation")?;
    ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).context("Read generated image result")?;
    Ok(result["path"].as_str().context("The image result has no path")?.to_owned())
}

impl Form {
    fn submit(&mut self) -> Result<()> {
        let image = ImageRequest {
            prompt: self.prompt.text.clone(), start: self.start, aspect: self.aspect,
            duration: self.duration, reference: self.reference.clone(),
        };
        let mut command = image.command(&self.cli, &self.project)?;
        command.env("PATH", chat::tool_path()?);
        let id = self.jobs.0.lock().expect("image jobs").begin(image)?;
        let jobs = self.jobs.clone();
        if let Err(error) = std::thread::Builder::new().name("plastic-image-generation".into()).spawn(move || {
            let result = generate(command);
            jobs.0.lock().expect("image jobs").finish(id, result);
        }) {
            self.jobs.0.lock().expect("image jobs").finish(id, Err(error.into()));
        }
        Ok(())
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let jobs = self.jobs.0.lock().expect("image jobs").jobs.clone();
        let running = jobs.iter().any(|job| matches!(job.status, Status::Running));
        if running {
            window.request_animation_frame();
        }
        let focus = self.focus.is_focused(window);
        div().size_full().bg(rgb(t::PAGE)).text_color(rgb(t::TEXT)).font_family(self.font.clone())
            .flex().flex_col().gap(px(t::SM)).p(px(t::XL))
            .child(div().text_size(px(24.)).child("Generate image"))
            .child(div().child("Image model: Codex (local CLI)"))
            .child(div().id("image-prompt").track_focus(&self.focus).tab_index(0)
                .min_h(px(70.)).max_h(px(110.)).overflow_y_scroll().p(px(t::SM))
                .border_1().border_color(gpui::rgba(t::BORDER)).rounded(px(t::SM))
                .focus(|style| style.border_color(rgb(t::RING)))
                .child(chat::field_text(&self.prompt, focus, "Describe the image…"))
                .on_click(cx.listener(|this, _, window, _| window.focus(&this.focus)))
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                    if let FieldKey::Copy(text) = this.prompt.key(&event.keystroke,
                        || crate::text_commands::paste(cx)) {
                        crate::text_commands::copy(cx, text);
                    }
                    cx.notify();
                })))
            .child(div().flex().gap(px(t::XS)).items_center().child("Frame")
                .children(ASPECTS.into_iter().enumerate().map(|(i, label)| {
                    t::keyboard_button(text_button(label, label))
                        .when(i == self.aspect, |button| button.border_color(rgb(t::RING)))
                        .on_click(cx.listener(move |this, _, _, cx| { this.aspect = i; cx.notify(); }))
                })))
            .child(div().flex().gap(px(t::XS)).items_center().child("Length on timeline")
                .children(DURATIONS.into_iter().map(|seconds| {
                    t::keyboard_button(text_button(("image-length", seconds as usize), format!("{seconds} s")))
                        .when(seconds == self.duration, |button| button.border_color(rgb(t::RING)))
                        .on_click(cx.listener(move |this, _, _, cx| { this.duration = seconds; cx.notify(); }))
                })))
            .child(div().text_color(rgb(t::SECONDARY)).child(format!("Place at {:.2} s", self.start)))
            .child(div().flex().gap(px(t::XS))
                .child(t::keyboard_button(text_button("image-reference", "Choose reference image"))
                    .on_click(cx.listener(|_, _, window, cx| {
                        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                            files: true, directories: false, multiple: false, prompt: Some("Choose a PNG, JPEG or WebP image".into()),
                        });
                        cx.spawn_in(window, async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = paths.await {
                                let _ = this.update_in(cx, |this, _, cx| {
                                    this.reference = paths.into_iter().next();
                                    cx.notify();
                                });
                            }
                        }).detach();
                    })))
                .when_some(self.reference.as_ref(), |row, path| row
                    .child(div().truncate().child(path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()))
                    .child(t::keyboard_button(text_button("image-clear-ref", "Clear"))
                        .on_click(cx.listener(|this, _, _, cx| { this.reference = None; cx.notify(); })))))
            .child(t::keyboard_button(text_button("start-image", if running { "Generating…" } else { "Generate" }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.error = this.submit().err().map(|error| format!("{error:#}"));
                    cx.notify();
                })))
            .when_some(self.error.as_ref(), |view, error| view.child(div().text_color(rgb(t::WARNING)).child(error.clone())))
            .child(div().id("local-image-jobs").flex_1().min_h(px(0.)).overflow_y_scroll()
                .flex().flex_col().gap(px(t::SM))
                .children(jobs.into_iter().rev().map(|job| {
                    let id = job.id;
                    let running = matches!(job.status, Status::Running);
                    let failed = matches!(job.status, Status::Failed(_));
                    let status = match job.status {
                        Status::Running => "Codex is generating the image…".into(),
                        Status::Saved(path) => format!("Placed on timeline: {path}"),
                        Status::Failed(error) => format!("Generation failed: {error}"),
                    };
                    div().rounded(px(t::SM)).bg(rgb(t::RAISED)).p(px(t::SM))
                        .child(div().truncate().child(job.image.prompt))
                        .child(div().text_color(rgb(if failed { t::WARNING } else { t::SECONDARY })).child(status))
                        .when(failed, |item| item.child(t::keyboard_button(text_button(("retry-image", id as usize), "Edit & generate again"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let retry = this.jobs.0.lock().expect("image jobs").retry(id);
                                if let Some(image) = retry {
                                    this.prompt = TextField::new(&image.prompt, true);
                                    this.aspect = image.aspect;
                                    this.duration = image.duration;
                                    this.reference = image.reference;
                                    this.start = image.start;
                                    this.error = None;
                                    window.focus(&this.focus);
                                    cx.notify();
                                }
                            }))))
                        .when(!running, |item| item.child(t::keyboard_button(text_button(("dismiss-image", id as usize), "Dismiss job"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.jobs.0.lock().expect("image jobs").dismiss(id);
                                cx.notify();
                            }))))
                })))
    }
}

impl Preview {
    pub(crate) fn open_u4_generation(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.no_activate || std::env::var_os("PLASTIC_PROOF_CAPTURE_ONLY").is_some() { return; }
        if self.dirty {
            self.note = Some("Save the project before generating an image.".into());
        } else if let Some(cli) = chat::plastic_cli() {
            let bounds = Bounds::centered(None, size(px(560.), px(520.)), cx);
            let project = self.dir.clone();
            let start = self.target as f64 / f64::from(self.fps.max(1));
            let font = self.chrome.fonts.ui.clone();
            let jobs = self.u4_image_jobs.clone();
            if let Err(error) = cx.open_window(WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default()
            }, |_, cx| cx.new(|cx| Form { project, cli, font, focus: cx.focus_handle(),
                prompt: TextField::new("", true), start, duration: 5, aspect: 0, reference: None,
                jobs, error: None })) {
                self.note = Some(format!("Open image generation: {error:#}"));
            }
        } else {
            self.note = Some("The Plastic CLI was not found.".into());
        }
        cx.notify();
    }
}

#[cfg(test)]
#[test]
fn u4_local_image_generation_preserves_form_options() -> Result<()> {
    let input = ImageRequest { prompt: "--literal prompt".into(), start: 2.25, duration: 3,
        aspect: 2, reference: Some("/work/source photo.png".into()) };
    let command = input.command(Path::new("/bin/plastic"), Path::new("/work/demo.plastic"))?;
    assert_eq!(command.get_program(), "/bin/plastic");
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["generate", "image", "/work/demo.plastic",
        "--start", "2.25", "--duration", "3", "--aspect", "9:16", "--image", "/work/source photo.png",
        "--", "--literal prompt"]);
    Ok(())
}

#[cfg(test)]
#[test]
fn u4_local_generation_job_retry_keeps_input_and_never_dismisses_running_job() -> Result<()> {
    let mut state = State::default();
    let input = ImageRequest { prompt: "Show a tree".into(), start: 3., duration: 10,
        aspect: 3, reference: Some("/work/sketch.png".into()) };
    let id = state.begin(input.clone())?;
    state.dismiss(id);
    assert!(state.begin(input).is_err(), "the first generation is still active");
    assert!(state.retry(id).is_none());
    state.finish(id, Err(anyhow::anyhow!("No local Codex session")));
    let retry = state.retry(id).expect("failed job remains retryable");
    assert_eq!((retry.prompt.as_str(), retry.start, retry.duration, retry.aspect), ("Show a tree", 3., 10, 3));
    assert_eq!(retry.reference.as_deref(), Some(Path::new("/work/sketch.png")));
    let retry_id = state.begin(retry)?;
    state.finish(retry_id, Ok("media/result.png".into()));
    assert!(matches!(&state.jobs[1].status, Status::Saved(path) if path == "media/result.png"));
    state.dismiss(id);
    assert_eq!(state.jobs.iter().map(|job| job.id).collect::<Vec<_>>(), [retry_id]);
    Ok(())
}

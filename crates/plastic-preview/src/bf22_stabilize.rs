//! BF22: edit tracked stabilization in the Inspector, timeline and viewer.
//! Everything writes the clip's `look.stabilize`, the same property as
//! `stabilize={{...}}` in TSX and `plastic media stabilize --apply-all`.

use super::*;
use crate::chrome::{flex_row, meta_text, text_button};
use crate::theme as t;
use gpui::Div;
use plastic_core::model::{Content, Item};
use plastic_core::stabilize::{Stabilize, StabilizeMode, StabilizeModel, StabilizeZoom};
use plastic_media::cancel::{Cancel, Cancelled};
use plastic_media::stabilize::{Analysis, Status};
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime};

/// How long a cached analysis status is trusted before the locator is read again.
/// ponytail: polling TTL; watch `.plastic/stabilize` if 1 s staleness ever matters.
const STATUS_TTL: Duration = Duration::from_secs(1);

pub(crate) struct Job {
    source: PathBuf,
    cancel: Cancel,
    progress: Arc<[AtomicUsize; 2]>,
    /// Progress at the last repaint, so polling repaints only when it moves.
    shown: std::cell::Cell<(usize, usize)>,
    result: Receiver<Result<()>>,
}

impl Drop for Job {
    fn drop(&mut self) { self.cancel.cancel(); }
}

impl Job {
    fn progress(&self) -> (usize, usize) {
        (self.progress[0].load(Ordering::Relaxed), self.progress[1].load(Ordering::Relaxed))
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) job: Option<Job>,
    /// Viewer shows the original picture. Preview only: never saved.
    pub(crate) compare: bool,
    cache: RefCell<Cache>,
}

#[derive(Default)]
struct Cache {
    status: HashMap<PathBuf, (Instant, Status)>,
    analysis: Option<(PathBuf, Option<SystemTime>, Rc<Analysis>)>,
    report: Option<(PathBuf, String, Option<Numbers>)>,
}

impl State {
    fn invalidate(&self) {
        *self.cache.borrow_mut() = Cache::default();
    }

    fn status(&self, dir: &Path, source: &Path) -> Status {
        let mut cache = self.cache.borrow_mut();
        if let Some((at, status)) = cache.status.get(source) && at.elapsed() < STATUS_TTL {
            return *status;
        }
        let status = plastic_media::stabilize::status(dir, source);
        cache.status.insert(source.to_owned(), (Instant::now(), status));
        status
    }

    /// The report for `settings`, from the cached analysis. `None` when the source has no current analysis.
    fn numbers(&self, dir: &Path, source: &Path, settings: Stabilize) -> Option<Numbers> {
        if self.status(dir, source) != Status::Current { return None; }
        let key = serde_json::to_string(&settings).ok()?;
        let file = plastic_media::stabilize::cache_file(dir, source).ok()?;
        let modified = file.metadata().and_then(|m| m.modified()).ok();
        let mut cache = self.cache.borrow_mut();
        if let Some((path, cached, numbers)) = &cache.report && path == &file && *cached == key {
            return *numbers;
        }
        let fresh = cache.analysis.as_ref().is_some_and(|(path, at, _)| path == &file && *at == modified);
        if !fresh {
            let analysis = plastic_media::stabilize::load(dir, source).ok()?;
            cache.analysis = Some((file.clone(), modified, Rc::new(analysis)));
        }
        let analysis = cache.analysis.as_ref().map(|(_, _, a)| a.clone())?;
        let numbers = analysis.prepare(settings).ok().map(|prepared| Numbers::of(prepared.report()));
        cache.report = Some((file, key, numbers));
        numbers
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Numbers {
    pub zoom: f64,
    pub required_zoom: Option<f64>,
    /// X px, Y px, rotation degrees, scale percent (RMS).
    pub before: [f64; 4],
    pub after: [f64; 4],
}

impl Numbers {
    pub(crate) fn of(report: &plastic_media::stabilize::Report) -> Self {
        let jitter = |j: &plastic_media::stabilize::Jitter| [j.x_px_rms, j.y_px_rms, j.degrees_rms, j.scale_percent_rms];
        Self { zoom: report.zoom, required_zoom: report.required_zoom, before: jitter(&report.before), after: jitter(&report.after) }
    }

    pub(crate) fn json(self) -> serde_json::Value {
        json!({"zoom": self.zoom, "required_zoom": self.required_zoom, "before": self.before, "after": self.after})
    }
}

pub(crate) fn settings_of(item: &Item) -> Option<Stabilize> {
    match &item.content {
        Content::Video { look, .. } => look.stabilize,
        _ => None,
    }
}

/// A whole-settings value. `maxZoom` is explicit so a merge patch cannot keep another clip's value.
fn settings_json(settings: Stabilize) -> serde_json::Value {
    let mut value = json!(settings);
    value["maxZoom"] = json!(settings.max_zoom);
    value
}

fn patch(item: &Item, value: serde_json::Value) -> Op {
    Op::Patch { item: item.id.clone(), set: json!({"look": {"stabilize": value}}) }
}

/// Selected video clips on unlocked tracks, or just `primary` when it is not part of a multi-selection.
pub(crate) fn targets<'a>(project: &'a Project, selection: &BTreeSet<String>, primary: &str) -> Vec<&'a Item> {
    let many = selection.len() > 1 && selection.contains(primary);
    project.tracks.iter().filter(|track| !track.locked).flat_map(|track| &track.items)
        .filter(|item| if many { selection.contains(&item.id) } else { item.id == primary })
        .filter(|item| matches!(item.content, Content::Video { .. }))
        .collect()
}

/// Turns stabilization on (defaults for clips without settings) or off, as one undo step.
pub(crate) fn toggle_edit(project: &Project, selection: &BTreeSet<String>, primary: &str, on: bool) -> Op {
    let ops = targets(project, selection, primary).into_iter()
        .filter(|item| settings_of(item).is_some() != on)
        .map(|item| patch(item, if on { settings_json(Stabilize::default()) } else { serde_json::Value::Null }))
        .collect();
    Op::Batch { ops }
}

/// One setting changed on every selected clip that is already stabilized, as one undo step.
pub(crate) fn field_edit(project: &Project, selection: &BTreeSet<String>, primary: &str, set: &serde_json::Value) -> Op {
    let mut set = set.clone();
    if set["look"]["stabilize"]["rollingShutter"].as_f64() == Some(0.) {
        // Zero readout is no correction: leave the field out so the project stays readable by older builds.
        set["look"]["stabilize"]["rollingShutter"] = serde_json::Value::Null;
    }
    let ops = targets(project, selection, primary).into_iter()
        .filter(|item| settings_of(item).is_some())
        .map(|item| Op::Patch { item: item.id.clone(), set: set.clone() })
        .collect();
    Op::Batch { ops }
}

pub(crate) fn source_of(project: &Project, dir: &Path, item: &Item) -> Option<PathBuf> {
    let Content::Video { media, .. } = &item.content else { return None };
    project.media_path(dir, media)
}

/// The stabilized source that a preview error says has no current analysis, with the model to analyse.
/// Analysing it again only restamps when the file's bytes are unchanged, so it is the fix to offer.
pub(crate) fn stale_source(project: &Project, dir: &Path, detail: &str) -> Option<(PathBuf, StabilizeModel)> {
    if !detail.contains("No current stabilization analysis for ") { return None; }
    // The message names the model it lacks. Another clip of the same file may use the other model, and
    // analysing that one would change nothing.
    let model = if detail.contains(". Run plastic media stabilize --model perspective first") {
        StabilizeModel::Perspective
    } else {
        StabilizeModel::Similarity
    };
    let named = |path: &Path| detail.contains(&format!("analysis for {}. ", path.display()));
    project.tracks.iter().flat_map(|track| &track.items).find_map(|item| {
        settings_of(item)?;
        let source = source_of(project, dir, item)?;
        // A missing file can't be analysed again: leave it to the usual preview actions.
        (source.is_file() && (named(&source) || source.canonicalize().is_ok_and(|path| named(&path)))).then_some((source, model))
    })
}

/// Video clips on unlocked tracks whose media is the same file as `primary`'s, like `--apply-all`.
pub(crate) fn same_source<'a>(project: &'a Project, dir: &Path, primary: &Item) -> Vec<&'a Item> {
    let Content::Video { media, .. } = &primary.content else { return Vec::new() };
    let canonical = |id: &str| project.media_path(dir, id).and_then(|path| path.canonicalize().ok());
    let source = canonical(media);
    project.tracks.iter().filter(|track| !track.locked).flat_map(|track| &track.items)
        .filter(|item| match &item.content {
            Content::Video { media: other, .. } => other == media || (source.is_some() && canonical(other) == source),
            _ => false,
        })
        .collect()
}

/// `primary`'s settings on every clip of its media, as one undo step. Returns the edit and the clip count.
pub(crate) fn apply_all_edit(project: &Project, dir: &Path, primary: &Item) -> Option<(Op, usize)> {
    let settings = settings_of(primary)?;
    let clips = same_source(project, dir, primary);
    let count = clips.len();
    let ops = clips.into_iter().filter(|item| settings_of(item) != Some(settings))
        .map(|item| patch(item, settings_json(settings))).collect();
    Some((Op::Batch { ops }, count))
}

pub(crate) fn has_stabilized(project: &Project) -> bool {
    project.tracks.iter().flat_map(|track| &track.items).any(|item| settings_of(item).is_some())
}

/// The picture-only "before" project. `None` when nothing is stabilized.
pub(crate) fn without_stabilize(project: &Project) -> Option<Project> {
    strip(project, |_| true)
}

/// Removes stabilization from clips whose media `matches`. `None` when no clip changes.
fn strip(project: &Project, matches: impl Fn(&str) -> bool) -> Option<Project> {
    let hit = |item: &Item| matches!(&item.content, Content::Video { media, look, .. } if look.stabilize.is_some() && matches(media));
    if !project.tracks.iter().flat_map(|track| &track.items).any(hit) { return None; }
    let mut picture = project.clone();
    for item in picture.tracks.iter_mut().flat_map(|track| &mut track.items) {
        if hit(item) && let Content::Video { look, .. } = &mut item.content {
            look.stabilize = None;
        }
    }
    Some(picture)
}

/// What the viewer renders: the original picture while comparing, and the clips of a source
/// under analysis unstabilized until the path is ready, instead of a missing-analysis error.
pub(crate) fn picture(state: &State, project: &Project, dir: &Path) -> Option<Project> {
    if state.compare { return without_stabilize(project); }
    without_source(project, dir, &state.job.as_ref()?.source)
}

/// The project with the clips of `source` unstabilized. `None` when no clip changes.
pub(crate) fn without_source(project: &Project, dir: &Path, source: &Path) -> Option<Project> {
    strip(project, |media| project.media_path(dir, media).as_deref() == Some(source))
}

pub(crate) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Current => "Analysed",
        Status::Stale => "Out of date",
        Status::Missing => "Not analysed",
    }
}

pub(crate) fn status_key(status: Status) -> &'static str {
    match status {
        Status::Current => "analysed",
        Status::Stale => "stale",
        Status::Missing => "not_analysed",
    }
}

pub(crate) const STRENGTH: Field = Field { label: "Strength", value: 1., step: 0.05, min: 0., max: 1., path: &["look", "stabilize", "strength"] };
pub(crate) const MAX_ZOOM: Field = Field { label: "Max zoom", value: 1.25, step: 0.05, min: 1., max: 4., path: &["look", "stabilize", "maxZoom"] };
pub(crate) const ZOOM: Field = Field { label: "Zoom level", ..MAX_ZOOM };
pub(crate) const ROLLING: Field = Field { label: "Rolling shutter", value: 0., step: 0.05, min: 0., max: 1., path: &["look", "stabilize", "rollingShutter"] };

impl Preview {
    fn stabilize_disabled(&self, item: &Item) -> bool {
        self.read_only() || editing::track_locked(&self.project, &item.id)
    }

    pub(crate) fn start_stabilize_analysis(&mut self) {
        if self.refuse_read_only() || self.stabilize.job.is_some() { return; }
        let Some(item) = self.selected_item() else { return };
        let Some(source) = source_of(&self.project, &self.dir, item).filter(|path| path.is_file()) else {
            self.note = Some("This clip's source file is missing.".into());
            return;
        };
        let refresh = self.stabilize.status(&self.dir, &source) == Status::Current;
        self.start_stabilize_analysis_for(source, StabilizeModel::Similarity, refresh);
    }

    /// Analyses `source` in the background. Without `refresh`, an unchanged file reuses its saved
    /// camera path and only gets a new stamp, which takes about a second.
    pub(crate) fn start_stabilize_analysis_for(&mut self, source: PathBuf, model: StabilizeModel, refresh: bool) {
        if self.refuse_read_only() || self.stabilize.job.is_some() { return; }
        let cancel = Cancel::new();
        let progress: Arc<[AtomicUsize; 2]> = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
        let (send, result) = channel();
        let (dir, worker_source, worker_cancel, worker_progress) = (self.dir.clone(), source.clone(), cancel.clone(), progress.clone());
        std::thread::spawn(move || {
            let work = plastic_media::stabilize::analyze_model(&dir, &worker_source, model, refresh, &worker_cancel, |done, total| {
                worker_progress[1].store(total, Ordering::Relaxed);
                worker_progress[0].store(done, Ordering::Relaxed);
            });
            let _ = send.send(work.map(drop));
        });
        self.stabilize.job = Some(Job { source, cancel, progress, shown: Default::default(), result });
        self.error = None;
        self.send_picture_project(Arc::new(self.project.clone()));
        self.note = Some("Analysing camera motion…".into());
    }

    pub(crate) fn cancel_stabilize_analysis(&mut self) {
        if self.stabilize.job.take().is_some() {
            self.stabilize.invalidate();
            self.send_picture_project(Arc::new(self.project.clone()));
            self.note = Some("Stabilization analysis cancelled.".into());
        }
    }

    /// Returns true when the progress bar or the result needs a repaint.
    pub(crate) fn poll_stabilize_analysis(&mut self) -> bool {
        let Some(job) = &self.stabilize.job else { return false };
        let ready = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                let now = job.progress();
                return job.shown.replace(now) != now;
            }
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Stabilization analysis stopped.")),
        };
        self.stabilize.job = None;
        self.stabilize.invalidate();
        // The renderer prepares paths when the project is sent; resend so it reads the new analysis.
        self.error = None;
        self.send_picture_project(Arc::new(self.project.clone()));
        self.note = Some(match ready {
            Ok(()) => "Stabilization analysis ready.".into(),
            Err(error) if error.is::<Cancelled>() => "Stabilization analysis cancelled.".into(),
            Err(error) => format!("{error:#}"),
        });
        true
    }

    fn toggle_stabilize(&mut self) {
        let Some(item) = self.selected_item() else { return };
        let on = settings_of(item).is_none();
        let op = toggle_edit(&self.project, &self.selection, &item.id, on);
        let source = source_of(&self.project, &self.dir, item);
        self.edit_with_selection(op, true);
        if on && self.stabilize.job.is_none() && !self.read_only()
            && source.is_some_and(|source| self.stabilize.status(&self.dir, &source) != Status::Current)
        {
            self.start_stabilize_analysis();
        }
    }

    fn apply_stabilize_to_media(&mut self) {
        let Some(item) = self.selected_item() else { return };
        let Some((op, count)) = apply_all_edit(&self.project, &self.dir, item) else { return };
        self.edit_with_selection(op, true);
        if !self.read_only() {
            self.note = Some(format!("Stabilization applied to {count} clip{} of this media.", if count == 1 { "" } else { "s" }));
        }
    }

    pub(crate) fn set_stabilize_compare(&mut self, original: bool) {
        if self.read_only() || self.stabilize.compare == original { return; }
        self.stabilize.compare = original && has_stabilized(&self.project);
        self.send_picture_project(Arc::new(self.project.clone()));
    }

    /// Proof state for the Inspector section: what it shows for the selected clip.
    pub(crate) fn stabilize_proof_state(&self) -> serde_json::Value {
        let job = self.stabilize.job.as_ref().map(|job| {
            let (done, total) = job.progress();
            json!({"done": done, "total": total, "source": job.source})
        });
        let item = self.selected_item().filter(|item| matches!(item.content, Content::Video { .. }));
        let source = item.and_then(|item| source_of(&self.project, &self.dir, item));
        let settings = item.and_then(settings_of);
        let numbers = source.as_ref().zip(settings).and_then(|(source, settings)| self.stabilize.numbers(&self.dir, source, settings));
        json!({
            "item": item.map(|item| &item.id),
            "settings": settings,
            "status": source.as_ref().map(|source| status_key(self.stabilize.status(&self.dir, source))),
            "report": numbers.map(Numbers::json),
            "job": job,
            "compare": self.stabilize.compare,
        })
    }

    pub(crate) fn stabilize_button(&self, id: &'static str, label: impl Into<gpui::SharedString>, active: bool, disabled: bool,
        cx: &Context<Self>, action: impl Fn(&mut Preview) + 'static) -> gpui::Stateful<Div>
    {
        let button = text_button(id, label).when(active, |b| b.bg(rgb(t::ACCENT)).font_weight(gpui::FontWeight::SEMIBOLD));
        if disabled {
            return button.opacity(0.45).cursor_default();
        }
        self.chrome.measured.editor_action(t::keyboard_button(button), id, cx, move |this, _, cx| {
            action(this);
            cx.notify();
        })
    }

    fn stabilize_choice(&self, label: &'static str, choices: [(&'static str, &'static str, bool, serde_json::Value); 2],
        disabled: bool, cx: &Context<Self>) -> Div
    {
        let mut row = flex_row().h(px(32.)).gap(px(t::MD))
            .child(div().w(px(72.)).flex_none().text_color(rgb(t::SECONDARY)).child(label));
        let mut group = flex_row().gap(px(3.));
        for (id, name, active, set) in choices {
            group = group.child(self.stabilize_button(id, name, active, disabled, cx, move |this| {
                if let Some(primary) = this.selected.clone() {
                    this.edit_inspector_property(&primary, &["look", "stabilize", "choice"], set.clone());
                }
            }));
        }
        row = row.child(group);
        row
    }

    /// The Clip tab's Stabilize section, for video clips.
    pub(crate) fn stabilize_section(&self, item: &Item, cx: &mut Context<Self>) -> Option<Div> {
        if !matches!(item.content, Content::Video { .. }) { return None; }
        let settings = settings_of(item);
        let disabled = self.stabilize_disabled(item);
        let source = source_of(&self.project, &self.dir, item);
        let status = source.as_ref().map_or(Status::Missing, |source| self.stabilize.status(&self.dir, source));
        let mono = self.chrome.fonts.mono.clone();
        let measure = &self.chrome.measured;
        let mut section = crate::panels::section("Stabilize").child(measure.mark(format!(
            "stabilize_state:{}", if settings.is_some() { "on" } else { "off" })));
        let count = targets(&self.project, &self.selection, &item.id).len();
        section = section.child(flex_row().h(px(32.)).gap(px(t::MD))
            .child(div().w(px(72.)).flex_none().text_color(rgb(t::SECONDARY)).child("Stabilize"))
            .child(self.stabilize_button("stabilize_toggle", if settings.is_some() { "On" } else { "Off" },
                settings.is_some(), disabled, cx, Preview::toggle_stabilize)
                .tooltip(t::tip("Track the background and steady the camera")))
            .when(count > 1, |row| row.child(meta_text(format!("{count} clips")))));
        if let Some(settings) = settings {
            section = section.child(self.stabilize_choice("Mode", [
                ("stabilize_mode_lock", "Lock", settings.mode == StabilizeMode::Lock, json!({"look":{"stabilize":{"mode":"lock"}}})),
                ("stabilize_mode_smooth", "Smooth", settings.mode == StabilizeMode::Smooth, json!({"look":{"stabilize":{"mode":"smooth"}}})),
            ], disabled, cx));
            let strength = Field { value: f64::from(settings.strength), ..STRENGTH };
            section = section.child(self.numeric_row(item, strength, "stabilize_strength", true, cx));
            let manual = settings.zoom == StabilizeZoom::Manual;
            section = section.child(self.stabilize_choice("Zoom", [
                ("stabilize_zoom_auto", "Auto", !manual, json!({"look":{"stabilize":{"zoom":"auto"}}})),
                ("stabilize_zoom_manual", "Manual", manual, json!({"look":{"stabilize":{"zoom":"manual"}}})),
            ], disabled, cx));
            let zoom = Field { value: f64::from(settings.max_zoom), ..if manual { ZOOM } else { MAX_ZOOM } };
            section = section.child(self.numeric_row(item, zoom, "stabilize_max_zoom", false, cx));
            let perspective = settings.model == StabilizeModel::Perspective;
            section = section.child(self.stabilize_choice("Model", [
                ("stabilize_model_similarity", "Similarity", !perspective, json!({"look":{"stabilize":{"model":"similarity"}}})),
                ("stabilize_model_perspective", "Perspective", perspective, json!({"look":{"stabilize":{"model":"perspective"}}})),
            ], disabled, cx));
            let rolling = Field { value: settings.rolling_shutter.unwrap_or(0.), ..ROLLING };
            section = section.child(self.numeric_row(item, rolling, "stabilize_rolling_shutter", true, cx));
            let numbers = source.as_ref().and_then(|source| self.stabilize.numbers(&self.dir, source, settings));
            let chosen = numbers.map_or("—".to_owned(), |n| match n.required_zoom {
                Some(need) if !manual && need > n.zoom + 1e-6 => format!("{:.2}× (needs {need:.2}×)", n.zoom),
                _ => format!("{:.2}×", n.zoom),
            });
            section = section.child(flex_row().h(px(24.)).justify_between()
                .child(meta_text("Chosen zoom"))
                .child(div().child(measure.mark("stabilize_chosen_zoom"))
                    .child(crate::chrome::number(&mono, 140., chosen))));
            if let Some(n) = numbers {
                let mut table = div().flex().flex_col().gap(px(2.)).child(measure.mark("stabilize_report"))
                    .child(flex_row().h(px(18.)).child(div().flex_1().child(meta_text("Jitter (RMS)")))
                        .child(crate::chrome::number(&mono, 64., "Before"))
                        .child(crate::chrome::number(&mono, 64., "After")));
                for (i, (label, unit)) in [("X", " px"), ("Y", " px"), ("Rotation", "°"), ("Scale", "%")].into_iter().enumerate() {
                    table = table.child(flex_row().h(px(18.)).child(div().flex_1().child(meta_text(label)))
                        .child(crate::chrome::number(&mono, 64., format!("{:.2}{unit}", n.before[i])))
                        .child(crate::chrome::number(&mono, 64., format!("{:.2}{unit}", n.after[i]))));
                }
                section = section.child(table);
            }
        }
        let job = self.stabilize.job.as_ref();
        let ours = job.filter(|job| source.as_ref() == Some(&job.source));
        let mut analysis = flex_row().h(px(32.)).gap(px(t::MD)).child(measure.mark(format!("stabilize_status:{}", status_key(status))))
            .child(div().w(px(72.)).flex_none().text_color(rgb(t::SECONDARY)).child("Analysis"));
        if let Some(job) = ours {
            let (done, total) = job.progress();
            let fraction = if total == 0 { 0. } else { (done as f32 / total as f32).clamp(0., 1.) };
            analysis = analysis.child(div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(3.))
                .child(meta_text(if total == 0 { "Preparing tracker…".to_owned() } else { format!("Tracking {done}/{total} frames") }))
                .child(div().h(px(3.)).w_full().rounded_full().bg(rgb(t::FIELD_EDGE))
                    .child(div().h_full().w(gpui::relative(fraction)).rounded_full().bg(rgb(t::SELECTION)))))
                .child(self.stabilize_button("stabilize_cancel", "Cancel", false, self.read_only(), cx,
                    Preview::cancel_stabilize_analysis));
        } else {
            let label = if status == Status::Missing { "Analyse" } else { "Refresh" };
            analysis = analysis.child(div().flex_1().text_color(rgb(if status == Status::Current { t::SECONDARY } else { t::WARNING }))
                    .child(if job.is_some() { "Analysing another clip…" } else { status_label(status) }))
                .child(self.stabilize_button("stabilize_analyse", label, false, disabled || job.is_some() || source.is_none(), cx,
                    Preview::start_stabilize_analysis));
        }
        section = section.child(analysis);
        if settings.is_some() {
            let clips = same_source(&self.project, &self.dir, item).len();
            section = section.child(self.stabilize_button("stabilize_apply_all",
                format!("Apply to all {clips} clip{} of this media", if clips == 1 { "" } else { "s" }),
                false, disabled, cx, Preview::apply_stabilize_to_media));
        }
        Some(section)
    }

    /// Viewer chip that flips between the stabilized and original picture.
    pub(crate) fn stabilize_compare_button(&self, cx: &Context<Self>) -> Option<gpui::Stateful<Div>> {
        has_stabilized(&self.project).then(|| {
            let original = self.stabilize.compare;
            self.stabilize_button("viewer_stabilize_compare", if original { "Original" } else { "Stabilized" },
                original, self.read_only(), cx, move |this| this.set_stabilize_compare(!original))
                .h(px(24.)).text_size(t::ui(t::META))
                .tooltip(t::tip("Compare with the unstabilized picture (preview only)"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::ops;

    fn project(locked_second_track: bool) -> Project {
        let clip = |id: &str, media: &str, start: i64, stabilize: serde_json::Value| json!({
            "id": id, "name": id, "type": "video", "media": media, "start": start, "end": start + 705600000,
            "src_in": 0, "look": plastic_core::model::Look {
                stabilize: serde_json::from_value(stabilize).unwrap(), ..Default::default()
            },
        });
        serde_json::from_value(json!({
            "id": "p", "name": "p", "canvas": {"width": 96, "height": 54, "fps": 30, "sample_rate": 48000},
            "media": {
                "cam": {"name": "cam", "path": "cam.mp4", "type": "video", "width": 96, "height": 54, "duration": 705600000_i64 * 4, "has_audio": false},
                "other": {"name": "other", "path": "other.mp4", "type": "video", "width": 96, "height": 54, "duration": 705600000_i64 * 4, "has_audio": false},
            },
            "tracks": [
                {"id": "v1", "name": "V1", "kind": "video", "visible": true, "muted": false, "locked": false, "solo": false, "items": [
                    clip("a", "cam", 0, serde_json::Value::Null),
                    clip("b", "cam", 705600000, json!({"mode": "smooth", "strength": 0.5, "zoom": "auto", "maxZoom": 2.0})),
                    clip("c", "other", 705600000 * 2, serde_json::Value::Null),
                ]},
                {"id": "v2", "name": "V2", "kind": "video", "visible": true, "muted": false, "locked": locked_second_track, "solo": false, "items": [
                    clip("d", "cam", 0, serde_json::Value::Null),
                ]},
            ],
        })).unwrap()
    }

    fn apply(project: &Project, op: &Op) -> Project {
        let mut next = project.clone();
        ops::apply(&mut next, op).unwrap();
        next
    }

    fn get(project: &Project, id: &str) -> Option<Stabilize> {
        let (t, i) = ops::find(project, id).unwrap();
        settings_of(&project.tracks[t].items[i])
    }

    fn select(ids: &[&str]) -> BTreeSet<String> { ids.iter().map(|id| id.to_string()).collect() }

    #[test]
    fn toggle_turns_a_multi_selection_on_and_off_in_one_batch() {
        let base = project(false);
        let op = toggle_edit(&base, &select(&["a", "b", "c"]), "a", true);
        let Op::Batch { ops: list } = &op else { panic!() };
        assert_eq!(list.len(), 2, "b is already stabilized and keeps its settings");
        let on = apply(&base, &op);
        assert_eq!(get(&on, "a"), Some(Stabilize::default()));
        assert_eq!(get(&on, "b").unwrap().mode, StabilizeMode::Smooth);
        assert_eq!(get(&on, "c"), Some(Stabilize::default()));
        assert_eq!(get(&on, "d"), None, "unselected clips stay off");
        let off = apply(&on, &toggle_edit(&on, &select(&["a", "b", "c"]), "a", false));
        assert!(["a", "b", "c", "d"].iter().all(|id| get(&off, id).is_none()));
        // A primary outside the selection edits only itself.
        let single = apply(&base, &toggle_edit(&base, &select(&["b", "c"]), "a", true));
        assert_eq!((get(&single, "a").is_some(), get(&single, "c").is_some()), (true, false));
    }

    #[test]
    fn field_edits_change_one_setting_on_stabilized_selected_clips() {
        let base = apply(&project(false), &toggle_edit(&project(false), &select(&["a"]), "a", true));
        let set = MAX_ZOOM.patch(MAX_ZOOM.offset(1.));
        assert_eq!(set, json!({"look": {"stabilize": {"maxZoom": 1.3}}}));
        let next = apply(&base, &field_edit(&base, &select(&["a", "b", "c"]), "a", &set));
        assert_eq!(get(&next, "a").unwrap().max_zoom, 1.3);
        let b = get(&next, "b").unwrap();
        assert_eq!((b.max_zoom, b.mode, b.strength), (1.3, StabilizeMode::Smooth, 0.5));
        assert_eq!(get(&next, "c"), None, "a clip without stabilization is not switched on by a field edit");
        let strength = STRENGTH.patch(STRENGTH.offset(-2.));
        let next = apply(&next, &field_edit(&next, &select(&["a"]), "a", &strength));
        assert_eq!(get(&next, "a").unwrap().strength, 0.9);
        assert_eq!(serde_json::to_value(get(&next, "a").unwrap()).unwrap(),
            json!({"mode": "lock", "strength": 0.9, "zoom": "auto", "maxZoom": 1.3}));
        let manual = apply(&next, &field_edit(&next, &select(&["a"]), "a", &json!({"look": {"stabilize": {"zoom": "manual"}}})));
        assert_eq!(get(&manual, "a").unwrap().zoom, StabilizeZoom::Manual);
    }

    #[test]
    fn model_and_rolling_shutter_write_the_saved_settings() {
        use crate::fx_inspector::tests::commit;
        let base = apply(&project(false), &toggle_edit(&project(false), &select(&["a"]), "a", true));
        let model = json!({"look": {"stabilize": {"model": "perspective"}}});
        let perspective = commit(&base, &field_edit(&base, &select(&["a", "b"]), "a", &model));
        assert_eq!(get(&perspective, "b").unwrap().model, StabilizeModel::Perspective);
        let rolling = commit(&perspective, &field_edit(&perspective, &select(&["a"]), "a", &ROLLING.patch(ROLLING.offset(16.))));
        assert_eq!(serde_json::to_value(get(&rolling, "a").unwrap()).unwrap(),
            json!({"mode": "lock", "strength": 1.0, "zoom": "auto", "model": "perspective", "rollingShutter": 0.8}));
        let off = commit(&rolling, &field_edit(&rolling, &select(&["a"]), "a", &ROLLING.patch(0.)));
        assert_eq!(get(&off, "a").unwrap().rolling_shutter, None, "zero readout removes the field");
        let similarity = commit(&off, &field_edit(&off, &select(&["a"]), "a", &json!({"look": {"stabilize": {"model": "similarity"}}})));
        assert_eq!(get(&similarity, "a"), Some(Stabilize::default()));
    }

    #[test]
    fn apply_all_copies_whole_settings_to_unlocked_clips_of_the_same_media() {
        let base = project(false);
        let (t, i) = ops::find(&base, "a").unwrap();
        assert!(apply_all_edit(&base, Path::new("/nonexistent"), &base.tracks[t].items[i]).is_none(), "needs settings");
        let enabled = apply(&base, &toggle_edit(&base, &select(&["a"]), "a", true));
        let (t, i) = ops::find(&enabled, "a").unwrap();
        let (op, count) = apply_all_edit(&enabled, Path::new("/nonexistent"), &enabled.tracks[t].items[i]).unwrap();
        assert_eq!(count, 3);
        let next = apply(&enabled, &op);
        for id in ["a", "b", "d"] {
            assert_eq!(get(&next, id), Some(Stabilize::default()), "{id} gets every setting, including maxZoom 1.25");
        }
        assert_eq!(get(&next, "c"), None, "other media is untouched");
        let locked = apply(&project(true), &toggle_edit(&project(true), &select(&["a"]), "a", true));
        let (t, i) = ops::find(&locked, "a").unwrap();
        let (op, count) = apply_all_edit(&locked, Path::new("/nonexistent"), &locked.tracks[t].items[i]).unwrap();
        assert_eq!(count, 2);
        assert_eq!(get(&apply(&locked, &op), "d"), None, "locked tracks are skipped");
    }

    #[test]
    fn compare_strips_stabilization_from_the_picture_copy_only() {
        let base = project(false);
        assert!(has_stabilized(&base));
        let before = without_stabilize(&base).unwrap();
        assert!(!has_stabilized(&before));
        assert!(get(&base, "b").is_some());
        assert!(without_stabilize(&before).is_none());
        let both = apply(&base, &toggle_edit(&base, &select(&["c"]), "c", true));
        let analysing_cam = strip(&both, |media| media == "cam").unwrap();
        assert_eq!((get(&analysing_cam, "b"), get(&analysing_cam, "c")), (None, Some(Stabilize::default())));
        assert!(strip(&base, |media| media == "other").is_none(), "no stabilized clip of that media");
        let idle = State::default();
        assert!(picture(&idle, &base, Path::new("/nonexistent")).is_none(), "no job and no compare: the real project");
    }

    #[test]
    fn a_stale_error_names_the_file_and_the_model_to_analyse_again() {
        let dir = std::env::temp_dir().join(format!("plastic-bf24-stale-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cam = dir.join("cam.mp4");
        std::fs::write(&cam, "camera").unwrap();
        // Clip b uses the similarity model; clip d, later in the project, uses perspective on the same file.
        let base = apply(&project(false), &toggle_edit(&project(false), &select(&["d"]), "d", true));
        let model = json!({"look": {"stabilize": {"model": "perspective"}}});
        let base = apply(&base, &field_edit(&base, &select(&["d"]), "d", &model));
        let error = |model| format!("{:#}", plastic_media::stabilize::load_model(&dir, &cam, model).err().unwrap());
        for model in [StabilizeModel::Perspective, StabilizeModel::Similarity] {
            assert_eq!(stale_source(&base, &dir, &error(model)), Some((cam.clone(), model)), "{}", error(model));
        }
        assert_eq!(stale_source(&base, &dir, "decode failed"), None);
        let missing = error(StabilizeModel::Similarity);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(stale_source(&base, &dir, &missing), None, "a missing file keeps the usual preview actions");
    }

    #[test]
    fn report_numbers_list_axes_in_display_order() {
        assert_eq!(status_key(Status::Stale), "stale");
        assert_eq!(status_label(Status::Missing), "Not analysed");
        assert_eq!(ZOOM.path, MAX_ZOOM.path);
        assert_eq!(STRENGTH.parse("90%"), Some(0.9));
        assert_eq!(MAX_ZOOM.parse("1.4×"), Some(1.4));
    }
}

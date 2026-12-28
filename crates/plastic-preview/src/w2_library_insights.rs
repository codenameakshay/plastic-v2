use super::*;
use crate::chrome::{body_text, flex_row, heading, meta_text, panel_card, panel_state, skeleton_rows, text_button};
use crate::icons::Icon;
use crate::theme as t;
use plastic_core::model::{Media, MediaKind};
use plastic_media::visual_insights::{self, SourceStamp, VisualSegment};
use plastic_media::whisper::{self, SpokenWord};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

#[path = "design_capture_insights.rs"]
pub(crate) mod design_capture;

pub(crate) struct Segment {
    pub(crate) from: f64,
    pub(crate) to: f64,
    pub(crate) text: String,
}

pub(crate) fn segments(words: &[SpokenWord]) -> Vec<Segment> {
    whisper::group_captions(words, 12, 0.65).into_iter().filter_map(|range| {
        let words = words.get(range)?;
        let (from, to) = (words.first()?.start, words.last()?.end);
        (from.is_finite() && to.is_finite() && from >= 0. && to > from).then(|| Segment {
            from, to, text: words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" "),
        })
    }).collect()
}

pub(crate) fn visual_segments(segments: Vec<VisualSegment>) -> Vec<Segment> {
    segments.into_iter().map(|segment| Segment {
        from: segment.from,
        to: segment.to,
        text: segment.labels.into_iter().chain(segment.text).collect::<Vec<_>>().join(" · "),
    }).collect()
}

#[derive(Clone, PartialEq, Eq)]
struct Source {
    path: PathBuf,
    stamp: SourceStamp,
}

fn resolve_source(project: &Project, dir: &Path, id: &str, no_activate: bool) -> Result<Source> {
    let media = project.media.get(id).context("Media is no longer in the Library")?;
    let path = project.media_path(dir, id).context("Media is no longer in the Library")?
        .canonicalize().with_context(|| format!(
            "Source media is missing: {}. Relink it in the Library, then retry analysis.", media.name
        ))?;
    anyhow::ensure!(!no_activate || path.starts_with(dir.canonicalize()?),
        "Background analysis needs project-owned media.");
    let stamp = SourceStamp::read(&path)?;
    Ok(Source { path, stamp })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnalysisKind {
    Visual,
    Speech,
}

impl AnalysisKind {
    fn label(self) -> &'static str {
        match self {
            Self::Visual => "Visual",
            Self::Speech => "Speech",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Visual => "visual",
            Self::Speech => "speech",
        }
    }
}

type Analysis = Option<Result<Vec<Segment>, String>>;

struct ClipInsights {
    media: Media,
    source: Source,
    visual: Analysis,
    speech: Analysis,
}

impl ClipInsights {
    fn new(media: Media, source: Source) -> Self {
        Self { media, source, visual: None, speech: None }
    }

    fn describes(&self, media: &Media) -> bool {
        self.media.path == media.path && self.media.kind == media.kind
    }

    fn matching<'a>(&'a self, id: &'a str, query: &'a str) -> impl Iterator<Item = Hit<'a>> {
        [(AnalysisKind::Visual, &self.visual), (AnalysisKind::Speech, &self.speech)]
            .into_iter().flat_map(move |(kind, result)| {
                result.iter().filter_map(|result| result.as_ref().ok()).flatten()
                    .filter(move |segment| query.is_empty() || segment.text.to_lowercase().contains(query))
                    .map(move |segment| Hit { id, kind, segment })
            })
    }
}

struct Hit<'a> {
    id: &'a str,
    kind: AnalysisKind,
    segment: &'a Segment,
}

impl Hit<'_> {
    fn seek_request(&self) -> SeekRequest {
        SeekRequest { id: self.id.into(), range: self.segment.from..self.segment.to }
    }
}

struct SeekRequest {
    id: String,
    range: Range<f64>,
}

impl SeekRequest {
    fn show(&self, seek: impl FnOnce(&str, f64)) {
        seek(&self.id, self.range.start);
    }
}

struct InsightJob {
    id: String,
    source: Source,
    kinds: Vec<AnalysisKind>,
    result: Receiver<(AnalysisKind, Result<Vec<Segment>>)>,
}

enum View {
    Clip(String),
    Query(String),
}

impl View {
    fn search(query: &str) -> Self {
        Self::Query(query.trim().to_lowercase())
    }

    fn includes(&self, id: &str) -> bool {
        match self {
            Self::Clip(selected) => selected == id,
            Self::Query(_) => true,
        }
    }
}

#[derive(Default)]
pub(crate) struct Insights {
    view: Option<View>,
    media_query: String,
    clips: BTreeMap<String, ClipInsights>,
    pending: Option<InsightJob>,
    status: Option<String>,
}

impl Insights {
    pub(crate) fn close_view(&mut self) {
        self.view = None;
    }

    fn hits<'a>(&'a self, project: &'a Project, view: &'a View, filter: impl Fn(&Media) -> bool + 'a)
        -> impl Iterator<Item = (Hit<'a>, &'a Media)>
    {
        let query = match view { View::Clip(_) => "", View::Query(query) => query };
        self.clips.iter().filter_map(move |(id, clip)| {
            let media = project.media.get(id)?;
            (view.includes(id) && filter(media) && clip.describes(media))
                .then_some((id, clip, media))
        }).flat_map(move |(id, clip, media)| clip.matching(id, query).map(move |hit| (hit, media)))
    }

    fn media_matches(&self, id: &str, media: &Media, query: &str) -> bool {
        !query.is_empty() && self.clips.get(id).is_some_and(|clip| {
            clip.describes(media) && clip.matching(id, query).next().is_some()
        })
    }

    fn loading_message(&self, view: &View) -> Option<&'static str> {
        self.pending.as_ref().is_some_and(|job| view.includes(&job.id)).then_some("Loading insights")
    }

    fn failed_analyses(&self, id: &str) -> Vec<(AnalysisKind, &str)> {
        let Some(clip) = self.clips.get(id) else { return Vec::new() };
        [(AnalysisKind::Visual, &clip.visual), (AnalysisKind::Speech, &clip.speech)]
            .into_iter()
            .filter_map(|(kind, analysis)| match analysis {
                Some(Err(error)) => Some((kind, error.as_str())),
                _ => None,
            })
            .collect()
    }

    fn poll(&mut self, project: &Project, dir: &Path, no_activate: bool) -> bool {
        let Some(job) = &self.pending else { return false };
        match job.result.try_recv() {
            Ok((kind, result)) => {
                let id = &job.id;
                let current = resolve_source(project, dir, id, no_activate).ok();
                if let Some(clip) = self.clips.get_mut(id)
                    && clip.source == job.source && current.as_ref() == Some(&job.source)
                    && project.media.get(id).is_some_and(|media| clip.describes(media))
                {
                    let analysis = match kind {
                        AnalysisKind::Visual => &mut clip.visual,
                        AnalysisKind::Speech => &mut clip.speech,
                    };
                    *analysis = Some(result.map_err(|error| format!("{error:#}")));
                } else {
                    if self.clips.get(id).is_some_and(|clip| clip.source == job.source) {
                        self.clips.remove(id);
                    }
                    if matches!(&self.view, Some(View::Clip(selected)) if selected == id) {
                        self.status = Some("Source changed. Analyze it again.".into());
                    }
                }
            }
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => self.pending = None,
        }
        true
    }
}

impl Preview {
    pub(crate) fn proof_library_insights(&mut self, id: &str) -> Result<()> {
        anyhow::ensure!(self.no_activate
            && crate::app::proof_build()
            && (std::env::var("PLASTIC_PROOF_CAPTURE_ONLY").as_deref() == Ok("1")
                || std::env::var_os("PLASTIC_PROOF_INPUT_FD").is_some()),
            "mixed Insights fixtures require an isolated proof window");
        let media = self.project.media.get(id).context("Insights proof media is missing")?;
        anyhow::ensure!(matches!(media.kind, MediaKind::Video { has_audio: true, .. }),
            "Insights proof media must contain video and audio");
        let source = resolve_source(&self.project, &self.dir, id, true)?;
        let mut clip = ClipInsights::new(media.clone(), source);
        clip.visual = Some(Ok(vec![
            Segment { from: 1., to: 2., text: "Visual proof amber shore".into() },
            Segment { from: 3., to: 4., text: "Visual proof amber gull".into() },
            Segment { from: 5., to: 6., text: "Visual proof cobalt cliffs".into() },
        ]));
        clip.speech = Some(Err("Whisper model not installed".into()));
        let state = &mut self.chrome.insights;
        state.view = Some(View::Clip(id.into()));
        state.clips.insert(id.into(), clip);
        state.pending = None;
        state.status = None;
        Ok(())
    }

    fn analyze_library_clip(&mut self, id: &str) -> Result<()> {
        self.start_library_analysis(id, None)
    }

    fn retry_library_analysis(&mut self, id: &str, kind: AnalysisKind) {
        self.chrome.insights.status = None;
        if self.chrome.insights.pending.as_ref().is_some_and(|job| job.id != id) {
            self.chrome.insights.status = Some("Another clip is being analyzed.".into());
            return;
        }
        if let Err(error) = self.start_library_analysis(id, Some(kind)) {
            let error = format!("{error:#}");
            if let Some(clip) = self.chrome.insights.clips.get_mut(id) {
                let analysis = match kind {
                    AnalysisKind::Speech => &mut clip.speech,
                    AnalysisKind::Visual => &mut clip.visual,
                };
                *analysis = Some(Err(error));
            } else {
                self.chrome.insights.status = Some(error);
            }
        }
    }

    fn start_library_analysis(&mut self, id: &str, only: Option<AnalysisKind>) -> Result<()> {
        let state = &mut self.chrome.insights;
        if state.pending.as_ref().is_some_and(|job| job.id == id) { return Ok(()); }
        anyhow::ensure!(state.pending.is_none(), "Another clip is being analyzed.");
        let media = self.project.media.get(id).context("Media is no longer in the Library")?;
        let source = resolve_source(&self.project, &self.dir, id, self.no_activate)?;
        let path = source.path.clone();
        if !state.clips.get(id).is_some_and(|clip| clip.describes(media) && clip.source == source) {
            state.clips.insert(id.into(), ClipInsights::new(media.clone(), source.clone()));
        }

        let clip = &state.clips[id];
        let needs_analysis = |analysis: &Analysis| analysis.as_ref().is_none_or(Result::is_err);
        let visual = matches!(media.kind, MediaKind::Video { .. }) && needs_analysis(&clip.visual)
            && only.is_none_or(|kind| matches!(kind, AnalysisKind::Visual));
        let speech = matches!(media.kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. })
            && needs_analysis(&clip.speech);
        let speech = speech && only.is_none_or(|kind| matches!(kind, AnalysisKind::Speech));
        if !visual && !speech { return Ok(()); }

        let project = self.dir.clone();
        let (send, result) = channel();
        let kinds = [visual.then_some(AnalysisKind::Visual), speech.then_some(AnalysisKind::Speech)]
            .into_iter().flatten().collect();
        std::thread::spawn(move || {
            if visual {
                let visual = visual_insights::visual_insights(&project, &path).map(visual_segments);
                if send.send((AnalysisKind::Visual, visual)).is_err() { return; }
            }
            if speech {
                let model = whisper::model_path();
                let speech = whisper::transcribe(&path, &model, "auto").map(|words| segments(&words));
                let _ = send.send((AnalysisKind::Speech, speech));
            }
        });
        state.pending = Some(InsightJob { id: id.into(), source, kinds, result });
        Ok(())
    }

    pub(crate) fn poll_library_insights(&mut self) -> bool {
        self.chrome.insights.poll(&self.project, &self.dir, self.no_activate)
    }

    pub(crate) fn show_library_insights(&mut self, id: &str) {
        self.chrome.library_menu = None;
        self.chrome.insights.view = Some(View::Clip(id.into()));
        self.chrome.insights.status = self.analyze_library_clip(id).err().map(|error| format!("{error:#}"));
    }

    pub(crate) fn set_insight_query(&mut self, query: String) {
        self.refresh_library_insight_index();
        self.chrome.insights.view = Some(View::search(&query));
        self.chrome.insights.status = None;
    }

    pub(crate) fn update_media_insight_query(&mut self, query: &str) {
        if self.chrome.insights.media_query == query { return; }
        self.chrome.insights.media_query = query.into();
        if !query.is_empty() { self.refresh_library_insight_index(); }
    }

    fn refresh_library_insight_index(&mut self) {
        let state = &mut self.chrome.insights;
        state.clips.retain(|id, clip| {
            self.project.media.get(id).is_some_and(|media| clip.describes(media))
                && resolve_source(&self.project, &self.dir, id, self.no_activate).ok().as_ref() == Some(&clip.source)
        });
        if !self.dir.join(".plastic/transcripts/visual").is_dir() { return; }
        for (id, media) in &self.project.media {
            if !matches!(media.kind, MediaKind::Video { .. }) || state.clips.contains_key(id) { continue; }
            let Ok(source) = resolve_source(&self.project, &self.dir, id, self.no_activate) else { continue };
            if let Some(visual) = visual_insights::cached_visual_insights(&self.dir, &source.path) {
                let mut clip = ClipInsights::new(media.clone(), source);
                clip.visual = Some(Ok(visual_segments(visual)));
                state.clips.insert(id.clone(), clip);
            }
        }
    }

    pub(crate) fn media_insights_match(&self, id: &str, media: &Media, query: &str) -> bool {
        self.chrome.insights.media_matches(id, media, query)
    }

    pub(crate) fn library_insights(&self, filter: impl Fn(&Media) -> bool, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let state = &self.chrome.insights;
        let view = state.view.as_ref()?;
        let label = match view {
            View::Clip(_) => "Clip insights".into(),
            View::Query(query) if query.is_empty() => "Media insights".into(),
            View::Query(query) => format!("Insights for “{query}”"),
        };
        let close = self.chrome.measured.editor_action(
            t::keyboard_button(crate::chrome::ghost_button("close-insights", "‹ Back to library")),
            "library_insights_back", cx, |this, _, cx| { this.chrome.insights.view = None; cx.notify(); });
        let mut hits = state.hits(&self.project, view, &filter).collect::<Vec<_>>();
        hits.sort_by(|(a, _), (b, _)| a.id.cmp(b.id)
            .then_with(|| a.segment.from.total_cmp(&b.segment.from))
            .then_with(|| a.kind.label().cmp(b.kind.label())));
        let rows = hits.iter().enumerate().map(|(index, (hit, asset))| {
            let seek = hit.seek_request();
            let from = crate::chrome::timecode_secs(seek.range.start);
            let to = crate::chrome::timecode_secs(seek.range.end);
            let stamp = state.clips[&seek.id].source.stamp;
            let show_source = matches!(view, View::Query(_)) && (index == 0 || hits[index - 1].0.id != hit.id);
            let text = if hit.segment.text.is_empty() { "No confident labels".into() }
                else { hit.segment.text.replace(" · ", ", ") };
            let show = self.chrome.measured.editor_action(
                t::keyboard_button(text_button(("insight-segment", index), "Jump")).flex_none(),
                format!("insight-segment_{index}"), cx, move |this, _, cx| {
                    let current = resolve_source(&this.project, &this.dir, &seek.id, this.no_activate).ok();
                    if current.as_ref().is_some_and(|source| source.stamp == stamp) {
                        seek.show(|id, at| this.show_library_source_segment(id, at));
                    } else {
                        this.chrome.insights.clips.remove(&seek.id);
                        this.chrome.insights.status = Some("Source changed. Analyze it again.".into());
                    }
                    cx.notify();
                });
            div().flex().flex_col().gap(px(t::XS)).pt(px(t::MD)).border_t_1().border_color(gpui::rgba(t::BORDER))
                .when(show_source, |row| row.child(heading(asset.name.clone())))
                .child(body_text(text))
                .child(meta_text(format!("{from} – {to}")).font_family(self.chrome.fonts.mono.clone())
                    .text_size(px(t::BADGE_TEXT)).whitespace_nowrap())
                .child(flex_row().justify_end().child(show))
        });
        let status = state.status.clone().into_iter().collect::<Vec<_>>();
        let failed = match view {
            View::Clip(id) => state.failed_analyses(id).into_iter()
                .map(|(kind, error)| (id.clone(), kind, error.to_owned())).collect::<Vec<_>>(),
            View::Query(query) => state.clips.iter().filter_map(|(id, clip)| {
                let media = self.project.media.get(id)?;
                (filter(media) && clip.describes(media) && clip.matching(id, query).next().is_some())
                    .then(|| state.failed_analyses(id).into_iter()
                    .map(|(kind, error)| (id.clone(), kind, error.to_owned())).collect::<Vec<_>>())
            }).flatten().collect(),
        };
        let status_is_global = !status.is_empty();
        let loading = state.loading_message(view);
        let clip_id = match view { View::Clip(id) => Some(id.clone()), _ => None };
        let explanation = match view {
            View::Clip(_) => "There are no visual or speech segments for this clip.",
            View::Query(_) => "Open Insights from a clip’s menu to analyze it.",
        };
        let details = status.join("\n");
        let retries = failed.iter().map(|(id, kind, error)| {
            let id = id.clone();
            let kind = *kind;
            let label = kind.label();
            let missing_model = error.starts_with("Whisper model not installed");
            let missing_media = error.starts_with("Source media is missing");
            let user_facing = missing_model || missing_media;
            let retry_id = gpui::SharedString::from(format!("insight-retry-{id}-{}", kind.key()));
            let retrying = state.pending.as_ref().is_some_and(|job| job.id == id && job.kinds.contains(&kind));
            div().flex().flex_col().flex_none().gap(px(t::XS)).min_w(px(0.))
                .child(heading(format!(
                    "{} — {label} analysis unavailable",
                    self.project.media.get(id.as_str()).map_or("Clip", |media| media.name.as_str())
                )))
                .when(missing_model, |row| row.child(heading("Local speech model isn’t installed")))
                .child(if missing_model {
                    self.chrome.measured.recovery_copy("insights-whisper-setup",
                        crate::caption_jobs::WHISPER_SETUP)
                } else if missing_media {
                    self.chrome.measured.recovery_copy("insights-media-relink", error.clone())
                } else {
                    meta_text("Analysis couldn’t finish. Open Details to inspect the diagnostic.")
                }.w_full().min_w(px(0.)))
                .when(!user_facing, |row| row.child(self.notice_details_button("insights", error, cx)))
                .when(!user_facing && self.details_open("insights", error), |row| {
                    row.child(self.notice_detail(error))
                })
                .when(!retrying, |row| row.child(div().child(self.chrome.measured.editor_action(
                    t::keyboard_button(crate::chrome::recovery_button(
                        retry_id.clone(), format!("Retry {label}"),
                    )),
                    retry_id.to_string(), cx, move |this, _, cx| {
                        this.retry_library_analysis(&id, kind);
                        cx.notify();
                    }))))
        });
        Some(div().flex().flex_col().flex_1().min_h(px(0.))
            .child(div().p(px(t::MD)).flex_none().child(close))
            .child(div().id("library-insights").min_h(px(0.)).overflow_y_scroll().flex_1()
            .px(px(t::LG)).pb(px(t::LG))
            .child(panel_card().p(px(t::MD))
            .child(heading(label))
            .when_some(clip_id.as_ref().and_then(|id| self.project.media.get(id)), |panel, media|
                panel.child(meta_text(media.name.clone())))
            .when_some(loading, |panel, loading| panel
                .child(panel_state(Icon::Search, false, "Analyzing clip", loading).child(skeleton_rows())))
            .when(!failed.is_empty(), |panel| panel.children(retries))
            .when(status_is_global, |panel| panel.child(
                panel_state(Icon::Search, true, "Analysis couldn’t finish", details.clone())
                .child(flex_row().flex_wrap()
                    .when_some(clip_id.clone(), |row, id| row.child(
                        t::keyboard_button(crate::chrome::recovery_button("retry-library-analysis", "Retry analysis"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_library_insights(&id);
                                cx.notify();
                            })))
                    ))))
            .when(loading.is_none() && !status_is_global && failed.is_empty() && hits.is_empty(), |panel| {
                panel.child(panel_state(Icon::Search, false, "No insight segments", explanation)
                    .when_some(clip_id, |panel, id| panel.child(div().child(
                        t::keyboard_button(text_button("analyze-library-clip", "Analyze clip"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_library_insights(&id);
                                cx.notify();
                            }))))))
            })
            .when(!hits.is_empty(), |panel| panel.children(rows))))
            .into_any_element())
    }
}

pub(crate) fn can_analyze(media: &Media) -> bool {
    matches!(media.kind, MediaKind::Audio { .. } | MediaKind::Video { .. })
}

#[cfg(test)]
#[path = "w2_timeline_wiring_insights.rs"]
mod tests;

#[cfg(test)]
#[path = "w2_library_insights_tests.rs"]
mod search_tests;

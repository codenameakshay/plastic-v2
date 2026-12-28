use super::*;
use crate::{chrome::flex_row, theme as t};
use plastic_core::color::{Lut, LutSource, LutStage};
use plastic_core::model::{Canvas, Content};
use plastic_core::time::Time;
use std::path::Path;

#[derive(Clone, Copy)]
pub(crate) struct ColorLook {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub(crate) const NO_LOOK_TARGET: &str = "Select a video or image clip on an unlocked track.";

const LOOKS: &[ColorLook] = &[
    ColorLook { id: "none", label: "None", description: "Remove the look LUT" },
    ColorLook { id: "cinematic", label: "Cinematic", description: "Rich contrast and warm shadows" },
    ColorLook { id: "black-and-white", label: "Black & White", description: "Monochrome luminance" },
    ColorLook { id: "cool", label: "Cool", description: "Cool blue tones" },
    ColorLook { id: "warm", label: "Warm", description: "Golden highlights" },
    ColorLook { id: "faded-film", label: "Faded Film", description: "Soft contrast and muted color" },
    ColorLook { id: "high-contrast", label: "High Contrast", description: "Deep blacks and bright whites" },
    ColorLook { id: "technicolor", label: "Technicolor", description: "Vivid, saturated color" },
    ColorLook { id: "vintage", label: "Vintage", description: "Warm sepia tones" },
    ColorLook { id: "newsreel", label: "Newsreel", description: "Muted documentary color" },
];

pub(crate) fn looks(query: &str) -> impl Iterator<Item = ColorLook> + '_ {
    let query = query.to_lowercase();
    LOOKS.iter().copied().filter(move |look| {
        browser::catalog_matches(&query, &[look.id, look.label, look.description])
    })
}

pub(crate) fn look_edit(project: &Project, id: &str, preset: ColorLook, at: Time) -> Option<(Op, Time)> {
    let (row, column) = ops::find(project, id)?;
    let track = &project.tracks[row];
    let item = &track.items[column];
    if track.locked || !track.visible || item.hidden
        || !matches!(item.content, Content::Video { .. } | Content::Image { .. })
    {
        return None;
    }
    let time = if item.start <= at && at < item.end { at } else { item.start };
    Some((panels::replace_lut(id, preset.lut()), time))
}

/// The look on every selected clip that takes one, as one undo step, with a time that shows it.
pub(crate) fn look_edits(project: &Project, ids: &[String], preset: ColorLook, at: Time) -> Option<(Op, Time, usize)> {
    let edits: Vec<_> = ids.iter().filter_map(|id| look_edit(project, id, preset, at)).collect();
    let time = edits.iter().map(|(_, time)| *time).find(|time| *time == at).or(edits.first().map(|(_, time)| *time))?;
    let clips = edits.len();
    Some((Op::Batch { ops: edits.into_iter().map(|(op, _)| op).collect() }, time, clips))
}

/// A small picture with the shape of the canvas.
pub(crate) fn sample_size(canvas: &Canvas) -> (u32, u32) {
    let fit = (384. / f64::from(canvas.width)).min(216. / f64::from(canvas.height));
    ((f64::from(canvas.width) * fit).round().max(1.) as u32, (f64::from(canvas.height) * fit).round().max(1.) as u32)
}

pub(crate) struct Sample {
    project: Project,
    at: Time,
}

impl Sample {
    pub(crate) fn new(project: &Project, at: Time, edit: &Op) -> Result<Self> {
        let project = prepare_project_edit(project, edit)?.project;
        Ok(Self { project, at })
    }

    pub(crate) fn rgba(self, dir: &Path, width: u32, height: u32) -> Result<Vec<u8>> {
        let frame = self.at.frame_ceil(self.project.canvas.fps);
        let has_graphics = plastic_core::plan::plan_frame(&self.project, frame).iter()
            .any(|layer| matches!(layer.source, plastic_core::plan::Source::Code { .. }));
        let mut renderer = Frames::new(Arc::new(self.project), dir, width, height)?;
        if has_graphics {
            renderer.use_preview_code_renderer(&repo_root(), PreviewCache::new(false)?.path.clone())?;
        }
        Ok(renderer.render(frame)?.to_vec())
    }

    /// The size of a preview card's picture, in the shape of the canvas.
    pub(crate) fn size(&self) -> (u32, u32) { sample_size(&self.project.canvas) }

    fn image(self, dir: &Path) -> Result<Arc<RenderImage>> {
        let (w, h) = sample_size(&self.project.canvas);
        let image = image::RgbaImage::from_raw(w, h, to_bgra(&self.rgba(dir, w, h)?))
            .context("Invalid preset preview pixels")?;
        Ok(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(image)])))
    }
}

#[derive(Default)]
pub(crate) struct PreviewCard {
    entry: Option<Entry>,
    busy: bool,
}

struct Entry {
    filter: browser::LibraryFilter,
    generation: u64,
    playhead: u64,
    selection: Option<String>,
    label: &'static str,
    result: Option<Result<Arc<RenderImage>>>,
}

impl Preview {
    pub(crate) fn preview_preset(
        &mut self, label: &'static str, edit: Option<(Op, Time)>, instruction: &'static str,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.f4_preset_preview.busy { return; }
        let Some((op, time)) = edit else {
            self.note = Some(instruction.into());
            return;
        };
        let sample = match Sample::new(&self.project, time, &op) {
            Ok(sample) => sample,
            Err(error) => {
                self.note = Some(format!("Cannot preview {label}: {error:#}"));
                return;
            }
        };
        self.close_preset_preview(window);
        self.note = None;
        self.f4_preset_preview.entry = Some(Entry {
            filter: self.chrome.library_filter, generation: self.generation,
            playhead: self.target, selection: self.selected.clone(), label, result: None,
        });
        self.f4_preset_preview.busy = true;
        let dir = self.dir.clone();
        let render = cx.background_executor().spawn(async move { sample.image(&dir) });
        cx.spawn(async move |this, cx| {
            let result = render.await;
            let _ = this.update(cx, |this, cx| {
                this.f4_preset_preview.busy = false;
                if let Some(entry) = &mut this.f4_preset_preview.entry {
                    entry.result = Some(result);
                }
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn close_preset_preview(&mut self, window: &mut Window) {
        if let Some(Entry { result: Some(Ok(image)), .. }) = self.f4_preset_preview.entry.take() {
            let _ = window.drop_image(image);
        }
    }

    pub(crate) fn preset_preview_card(&self, cx: &Context<Self>) -> Option<gpui::Div> {
        let entry = self.f4_preset_preview.entry.as_ref().filter(|entry| {
            entry.filter == self.chrome.library_filter && entry.generation == self.generation
                && entry.playhead == self.target && entry.selection == self.selected
        })?;
        let image = match &entry.result {
            Some(Ok(image)) => img(image.clone()).w_full().h(px(106.)).object_fit(gpui::ObjectFit::Contain)
                .into_any_element(),
            Some(Err(error)) => div().text_color(rgb(t::SECONDARY))
                .child(format!("Preview unavailable: {error:#}")).into_any_element(),
            None => div().text_color(rgb(t::SECONDARY)).child("Rendering preview…").into_any_element(),
        };
        let close = t::keyboard_button(crate::panels::button("f4-close-preview", "Close"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_preset_preview(window);
                cx.notify();
            }));
        Some(div().mx(px(t::LG)).mb(px(t::MD)).p(px(t::SM)).rounded(px(t::SM))
            .bg(rgb(t::RAISED)).flex().flex_col().gap(px(t::XS))
            .child(self.chrome.measured.mark("preset_preview"))
            .child(flex_row().justify_between().child(format!("Preview · {}", entry.label)).child(close))
            .child(div().bg(rgb(t::SUNKEN)).overflow_hidden().child(image)))
    }

    pub(crate) fn color_look_target(&self, preset: ColorLook) -> Option<(Op, Time, usize)> {
        look_edits(&self.project, &self.selection_ids(), preset, self.playhead())
    }

    pub(crate) fn apply_color_look(&mut self, preset: ColorLook) {
        let Some((op, _, clips)) = self.color_look_target(preset) else {
            self.note = Some(NO_LOOK_TARGET.into());
            return;
        };
        self.edit_with_selection(op, true);
        if clips > 1 {
            self.note.get_or_insert(if preset.id == "none" { format!("Look removed from {clips} clips") }
                else { format!("{} applied to {clips} clips", preset.label) });
        }
    }
}

impl ColorLook {
    fn lut(self) -> Option<Lut> {
        (self.id != "none").then(|| Lut {
            source: LutSource::Preset { name: self.id.into() },
            intensity: 1.,
            stage: LutStage::Look,
        })
    }

    pub(crate) fn swatch(self) -> gpui::Div {
        let lut = self.lut();
        let samples = [[0.12, 0.18, 0.28], [0.35, 0.5, 0.58], [0.66, 0.49, 0.39],
            [0.84, 0.66, 0.49], [0.94, 0.89, 0.76]];
        div().size_full().flex().children(samples.map(|sample| {
            let [r, g, b] = lut.as_ref().map_or(sample, |lut| plastic_core::color::apply_lut(lut, sample))
                .map(|value| (value * 255.).round() as u32);
            div().h_full().flex_1().bg(rgb((r << 16) | (g << 8) | b))
        }))
    }
}

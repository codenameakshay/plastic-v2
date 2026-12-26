use super::*;
use crate::{chrome::flex_row, panels::button, theme as t};
use plastic_media::encode::Codec;
use plastic_render::export::{AudioExportOptions, ExportOptions, ExportStats, ExtraVideo, RasterFormat, RasterOptions, TimelineFormat, export_timeline_checked};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Destination {
    #[default]
    Video,
    Gif,
    FinalCut,
    Premiere,
}

impl Destination {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Video => "Video File",
            Self::Gif => "GIF",
            Self::FinalCut => "Final Cut / DaVinci",
            Self::Premiere => "Premiere Pro",
        }
    }

    pub(crate) fn extension(self, video: &'static str) -> &'static str {
        match self {
            Self::Video => video,
            Self::Gif => "gif",
            Self::FinalCut => "fcpxml",
            Self::Premiere => "xml",
        }
    }

    pub(crate) fn timeline(self) -> bool {
        matches!(self, Self::FinalCut | Self::Premiere)
    }

    pub(crate) fn import_steps(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::FinalCut => &[
                ("Export Timeline", "Save the FCPXML file."),
                ("Import to Editor", "In Final Cut Pro or DaVinci Resolve, choose File → Import and select the FCPXML."),
                ("Relink Media", "If prompted, select the folder containing the original or copied source files."),
            ],
            Self::Premiere => &[
                ("Export Timeline", "Save the Premiere Pro XML file."),
                ("Import to Editor", "In Premiere Pro, choose File → Import and select the XML."),
                ("Open Sequence", "Double-click the imported sequence in the Project panel. Relink media if prompted."),
            ],
            Self::Video | Self::Gif => &[],
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ExportMode {
    Video { extra: Option<ExtraVideo>, watermark: bool, audio: AudioExportOptions, srt: bool, clean: bool },
    Gif { settings: u7c_gif::GifSettings, watermark: bool },
    Timeline { format: TimelineFormat, include_media: bool },
}

impl Default for ExportMode {
    fn default() -> Self {
        Self::new(Destination::Video, false)
    }
}

impl ExportMode {
    pub(crate) fn new(destination: Destination, include_media: bool) -> Self {
        match destination {
            Destination::Video => Self::Video { extra: None, watermark: false, audio: AudioExportOptions::default(), srt: false, clean: false },
            Destination::Gif => Self::Gif { settings: Default::default(), watermark: false },
            Destination::FinalCut => Self::Timeline { format: TimelineFormat::Fcpxml, include_media },
            Destination::Premiere => Self::Timeline { format: TimelineFormat::Premiere, include_media },
        }
    }

    pub(crate) fn can_cancel(self) -> bool {
        match self {
            Self::Timeline { include_media, .. } => !include_media,
            Self::Video { .. } | Self::Gif { .. } => true,
        }
    }

    pub(crate) fn encoder_label(self, codec: plastic_media::encode::Codec) -> String {
        match self {
            Self::Video { extra: None, .. } => format!("{codec:?}"),
            Self::Video { extra: Some(extra), .. } => extra.encoder().into(),
            Self::Gif { .. } => "gif".into(),
            Self::Timeline { format, .. } => format!("{format:?}"),
        }
    }

    /// Every path this mode may publish, including optional caption sidecars.
    /// The editor uses this list for Replace confirmation before starting work.
    pub(crate) fn outputs(self, out: &Path) -> Vec<PathBuf> {
        let mut paths = vec![out.to_owned()];
        if matches!(self, Self::Video { srt: true, .. }) {
            paths.push(out.with_extension("srt"));
        }
        paths
    }

    pub(crate) fn publish(
        self,
        project: &Project,
        dir: &Path,
        mut opts: ExportOptions,
        replace: bool,
        progress: &Mutex<export_progress::Progress>,
        diary: &export_progress::Diary,
    ) -> (Result<()>, Option<ExportStats>, Vec<String>) {
        let out = opts.out.clone();
        let cancel = opts.cancel.clone();
        let mut stats = None;
        let mut warnings = Vec::new();
        let latest_sources = || -> Result<Vec<PathBuf>> {
            let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is unavailable for export source protection")?;
            let sources = plastic_render::delivery::DeliverySources::discover(&home, dir, project)?;
            Ok(sources.paths().to_vec())
        };
        let result = match self {
            Self::Video { extra, watermark, audio, srt, clean } => (|| -> Result<()> {
                let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is unavailable for export source protection")?;
                let sources = plastic_render::delivery::DeliverySources::discover(&home, dir, project)?;
                let sidecar = srt.then(|| out.with_extension("srt"));
                let render_project = if clean { plastic_render::delivery::without_burned_captions(project) } else { project.clone() };
                let mut report = None;
                let mut render = |staged: &Path, staged_srt: Option<&Path>| -> Result<()> {
                    opts.out = staged.to_owned();
                    let raster = RasterOptions { format: extra.map_or(RasterFormat::Video, RasterFormat::ExtraVideo), watermark };
                    let feature_report = export_progress::encode_raster_with_features(
                        &render_project, dir, &opts, raster, audio, progress, diary,
                    )?;
                    if let Some(staged_srt) = staged_srt {
                        cancel.check()?;
                        let fps = opts.fps.unwrap_or(project.canvas.fps);
                        let mut timeline = project.clone();
                        timeline.canvas.fps = fps;
                        let total = plastic_core::plan::frame_count(&timeline);
                        let range = opts.frames.clone().unwrap_or(0..total);
                        let captions = plastic_render::delivery::caption_srt(
                            project,
                            plastic_core::time::Time::of_frame(range.start, fps)..plastic_core::time::Time::of_frame(range.end, fps),
                        )?;
                        std::fs::write(staged_srt, captions)?;
                    }
                    if let Some(audio) = feature_report.audio {
                        warnings.push(format!("Audio measured: {:.1} LUFS integrated, {:.1} dBTP true peak; gain {:+.1} dB.",
                            audio.loudness.integrated_lufs, audio.loudness.true_peak_dbtp, audio.gain_db));
                        if let (Some(target), Some(false)) = (audio.target_lufs, audio.target_met) {
                            warnings.push(format!("Loudness target miss: requested {target:.1} LUFS, measured {:.1} LUFS.", audio.loudness.integrated_lufs));
                        }
                        if let (Some(ceiling), Some(false)) = (audio.limiter_ceiling_dbtp, audio.limiter_met) {
                            warnings.push(format!("Limiter miss: requested {ceiling:.1} dBTP ceiling, measured {:.1} dBTP.", audio.loudness.true_peak_dbtp));
                        }
                    }
                    report = Some(feature_report.stats);
                    Ok(())
                };
                let latest_sources = || sources.refresh_paths(project);
                let result = if let Some(sidecar) = sidecar.as_ref() {
                    export_progress::run_project_with_sidecar(
                        project, dir, (&out, sidecar), replace, &cancel, latest_sources,
                        |staged, staged_srt| render(staged, Some(staged_srt)),
                    )
                } else {
                    export_progress::run_project_with_sources(project, dir, &out, replace, &cancel,
                        latest_sources, |staged| render(staged, None))
                };
                stats = report;
                result
            })(),
            Self::Gif { settings, watermark } => export_progress::run_project_with_sources(project, dir, &out, replace, &cancel, latest_sources, |staged| {
                opts.out = staged.to_owned();
                let format = RasterFormat::Gif(settings.configure(project, &mut opts)?);
                stats = Some(export_progress::encode_raster(project, dir, &opts, RasterOptions { format, watermark }, progress, diary)?);
                Ok(())
            }),
            Self::Timeline { format, include_media } => {
                let mut write = |path: &Path| -> Result<()> {
                    let report = export_timeline_checked(project, dir, path, format, project.canvas.fps, include_media, || {
                        let latest = latest_sources()?;
                        let mut outputs = vec![path.to_owned()];
                        if include_media { outputs.push(path.with_extension("media")); }
                        for output in outputs {
                            plastic_render::export::ensure_output_does_not_replace_sources(project, dir, &output, &latest)?;
                        }
                        Ok(())
                    })?;
                    warnings = report.warnings;
                    Ok(())
                };
                if include_media {
                    // The XML contains absolute paths to its sibling media directory.
                    // The backend must publish the pair at the selected, unused path.
                    cancel.check().map_err(anyhow::Error::from).and_then(|()| write(&out))
                } else {
                    export_progress::run_project_with_sources(project, dir, &out, replace, &cancel, latest_sources, write)
                }
            }
        };
        (result, stats, warnings)
    }
}

pub(crate) type VideoFormat = (&'static str, &'static [(&'static str, Codec, Option<ExtraVideo>)]);

pub(crate) const VIDEO_FORMATS: [VideoFormat; 4] = [
    ("MP4", &[("H.264", Codec::H264, None), ("HEVC", Codec::Hevc, None),
        ("AV1", Codec::H264, Some(ExtraVideo::Av1Mp4)), ("Auto", Codec::H264, None)]),
    ("MOV", &[("H.264", Codec::H264Mov, None), ("ProRes", Codec::ProRes, None),
        ("HEVC", Codec::H264Mov, Some(ExtraVideo::HevcMov)), ("Auto", Codec::H264Mov, None)]),
    ("MKV", &[("H.264", Codec::H264Mkv, None), ("HEVC", Codec::H264Mkv, Some(ExtraVideo::HevcMkv)),
        ("VP9", Codec::H264Mkv, Some(ExtraVideo::Vp9Mkv)), ("AV1", Codec::H264Mkv, Some(ExtraVideo::Av1Mkv)),
        ("Auto", Codec::H264Mkv, None)]),
    ("WebM", &[("VP9", Codec::Vp9, None), ("AV1", Codec::Vp9, Some(ExtraVideo::Av1Webm)), ("Auto", Codec::Vp9, None)]),
];

impl ExportJob {
    pub(crate) fn can_cancel(&self) -> bool {
        self.cancelable
    }
}

impl Preview {
    pub(crate) fn export_destination_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let s = &self.export_settings;
        let measure = &self.chrome.measured;
        let tab = |id, target, label, destination| {
            let current = s.destination == destination;
            measure.target(t::keyboard_button(button(id, label).when(current, |b| b.bg(rgb(t::SELECTION)))), target)
        };
        div().flex().flex_col().gap(px(t::SM))
            .child(flex_row().flex_wrap().gap(px(t::XS))
                .child(tab("export-destination-type", "export_destination_type", "Video", Destination::Video)
                    .on_click(cx.listener(|this, _, _, cx| { this.export_settings.destination = Destination::Video; cx.notify(); })))
                .child(tab("export-destination-gif", "export_destination_gif", "GIF", Destination::Gif)
                    .on_click(cx.listener(|this, _, _, cx| { this.export_settings.destination = Destination::Gif; cx.notify(); })))
                .child(tab("export-destination-finalcut", "export_destination_finalcut", "Final Cut / DaVinci", Destination::FinalCut)
                    .on_click(cx.listener(|this, _, _, cx| { this.export_settings.destination = Destination::FinalCut; cx.notify(); })))
                .child(tab("export-destination-premiere", "export_destination_premiere", "Premiere Pro", Destination::Premiere)
                    .on_click(cx.listener(|this, _, _, cx| { this.export_settings.destination = Destination::Premiere; cx.notify(); }))))
            .when(s.destination.timeline(), |panel| panel
                .child(flex_row().child(measure.target(t::keyboard_button(button("export-include-media",
                    if s.include_media { "Include media: Yes" } else { "Include media: No" })), "export_include_media")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.export_settings.include_media = !this.export_settings.include_media;
                        cx.notify();
                    }))))
                .child(div().flex().flex_col().gap(px(t::SM)).rounded(t::ui(t::SM)).p(px(t::SM))
                    .bg(rgb(t::SUNKEN)).children(s.destination.import_steps().iter().enumerate().map(|(i, (title, desc))| {
                        flex_row().items_start().gap(px(t::SM))
                            .child(div().rounded_full().bg(rgb(t::SURFACE)).px(px(t::XS)).child((i + 1).to_string()))
                            .child(div().flex().flex_col().child(*title).child(div().text_color(rgb(t::SECONDARY)).child(*desc)))
                    }))))
    }
}

#[cfg(test)]
#[path = "u7b_export_dialog_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dl1_editor_export.rs"]
mod dl1_editor_export;

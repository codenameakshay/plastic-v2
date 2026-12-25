use super::*;
use crate::{chrome::{flex_row, meta_text}, panels::button, theme as t};
use plastic_media::encode::Codec;

/// One-click delivery targets. Indices point into the export dialog's own option tables.
pub(crate) struct Preset {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) format: usize,
    pub(crate) codec: usize,
    pub(crate) size: usize,
    pub(crate) aspect: usize,
    pub(crate) fps: usize,
    /// `None` keeps the current quality (ProRes has no bitrate to set).
    pub(crate) quality: Option<usize>,
}

/// The shared delivery presets (`plastic export --preset`) that the dialog's option tables can show.
pub(crate) static PRESETS: std::sync::LazyLock<[Preset; 3]> = std::sync::LazyLock::new(|| {
    use crate::panels::{EXPORT_ASPECTS, EXPORT_QUALITY, EXPORT_RATES, EXPORT_SIZES, ExportRate};
    use crate::u7b_export_dialog::VIDEO_FORMATS;
    [("export_pro_youtube", "youtube"), ("export_pro_reel", "reel"), ("export_pro_prores", "prores")].map(|(id, shared)| {
        let p = plastic_render::delivery::preset(shared).expect("the editor shows a shared delivery preset");
        let format = VIDEO_FORMATS.iter().position(|(label, _)| label.eq_ignore_ascii_case(p.container)).expect("preset container is a dialog format");
        let codec = VIDEO_FORMATS[format].1.iter().position(|(_, codec, extra)| *codec == p.codec && extra.is_none()).expect("preset codec is a dialog codec");
        let size = EXPORT_SIZES.iter().position(|(_, short)| *short == p.short_side.unwrap_or(0)).expect("preset size is a dialog size");
        let aspect = p.aspect.map_or(Some(0), |(w, h)| EXPORT_ASPECTS.iter().position(|label| label.ends_with(&format!(" {w}:{h}"))))
            .expect("preset aspect is a dialog aspect");
        let rate = p.fps.map_or(ExportRate::SameAsProject, ExportRate::Fixed);
        let fps = EXPORT_RATES.iter().position(|(_, r)| *r == rate).expect("preset rate is a dialog rate");
        let quality = p.bitrate_mbps.map(|mbps| EXPORT_QUALITY.iter().position(|(_, b)| *b == mbps).expect("preset bitrate is a dialog quality"));
        Preset { id, label: p.label, format, codec, size, aspect, fps, quality }
    })
});

const AAC_MBPS: f64 = 0.192;
const OPUS_MBPS: f64 = 0.160;
const PRORES_422_HQ_MBPS_1080P30: f64 = 220.;

/// Video bitrate in Mbps: the chosen quality for bitrate-driven codecs, Apple's ProRes 422 HQ rate scaled by pixels and frame rate otherwise.
pub(crate) fn video_mbps(codec: Codec, quality_mbps: u32, (width, height): (u32, u32), fps: u32) -> f64 {
    if matches!(codec, Codec::ProRes | Codec::ProRes4444) {
        // Apple's rates at 1080p30 are 220 Mbit/s for 422 HQ and 330 for 4444.
        PRORES_422_HQ_MBPS_1080P30 * if codec == Codec::ProRes { 1. } else { 1.5 } * (f64::from(width) * f64::from(height)) / (1920. * 1080.) * f64::from(fps) / 30.
    } else {
        f64::from(quality_mbps)
    }
}

/// Audio bitrate used by the export encoder. ProRes audio is stereo signed 16-bit PCM.
pub(crate) fn audio_mbps(codec: Codec, sample_rate: u32) -> f64 {
    match codec {
        Codec::ProRes | Codec::ProRes4444 => f64::from(sample_rate) * 2. * 16. / 1_000_000.,
        Codec::Vp9 => OPUS_MBPS,
        _ => AAC_MBPS,
    }
}

pub(crate) fn estimate_bytes(video_mbps: f64, audio_mbps: f64, secs: f64) -> u64 {
    ((video_mbps + audio_mbps) * 1_000_000. * secs / 8.).round() as u64
}

pub(crate) fn size_label(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb.round() >= 1000. {
        format!("≈ {:.1} GB", mb / 1000.)
    } else if mb >= 1. {
        format!("≈ {} MB", mb.round() as u64)
    } else {
        format!("≈ {} KB", (bytes as f64 / 1e3).round() as u64)
    }
}

impl Preview {
    pub(crate) fn export_size_estimate(&self) -> Option<String> {
        let s = &self.export_settings;
        let canvas = &self.project.canvas;
        let (secs, fps) = self.export_range_estimate().filter(|(secs, _)| *secs > 0.)?;
        let size = s.resolution(canvas.width, canvas.height).unwrap_or((canvas.width, canvas.height));
        Some(size_label(estimate_bytes(video_mbps(s.codec(), s.bitrate(), size, fps),
            audio_mbps(s.codec(), canvas.sample_rate), secs)))
    }

    fn apply_export_preset(&mut self, index: usize) {
        let read_only = self.read_only();
        self.export_settings.apply_preset(&PRESETS[index]);
        if let Err(error) = self.export_settings.save_for_project(&self.dir, read_only) {
            self.note = Some(format!("Could not remember the export preset: {error:#}"));
        }
    }

    pub(crate) fn export_preset_row(&self, cx: &mut Context<Self>) -> gpui::Div {
        let active = self.export_settings.active_preset();
        let estimate = self.export_size_estimate();
        self.record_export_preset_for_proof(active, estimate.as_deref());
        let measure = &self.chrome.measured;
        let buttons = PRESETS.iter().enumerate().map(|(index, preset)| {
            measure.target(t::keyboard_button(button(preset.id, preset.label)
                .when(active == Some(index), |b| b.bg(rgb(t::SELECTION)))), preset.id)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.apply_export_preset(index);
                    cx.notify();
                }))
        });
        div().flex().flex_col().gap(px(t::SM))
            .child(meta_text("Export preset"))
            .child(flex_row().flex_wrap().children(buttons))
            .when_some(estimate, |column, estimate| column.child(flex_row().gap(px(t::SM))
                .child(meta_text("Estimated size"))
                .child(div().font_family(self.chrome.fonts.mono.clone()).child(estimate))))
    }

    /// Proof builds only: the dialog's highlight and estimate have no other readable channel.
    fn record_export_preset_for_proof(&self, active: Option<usize>, estimate: Option<&str>) {
        if !crate::app::proof_build() {
            return;
        }
        let path = self.dir.join(".plastic/export-ui.json");
        let value = serde_json::json!({"active": active.map(|index| PRESETS[index].id), "estimate": estimate});
        if std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).as_ref() != Some(&value) {
            let _ = crate::app::atomic_json(&path, &value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_adds_audio_to_the_video_bitrate() {
        assert_eq!(estimate_bytes(20., audio_mbps(Codec::H264, 48_000), 33.), 83_292_000);
        assert_eq!(size_label(83_292_000), "≈ 83 MB");
        assert_eq!(size_label(estimate_bytes(1., audio_mbps(Codec::H264, 48_000), 1.)), "≈ 149 KB");
        assert_eq!(size_label(estimate_bytes(40., audio_mbps(Codec::Vp9, 48_000), 3600.)), "≈ 18.1 GB");
        assert_eq!(size_label(999_600_000), "≈ 1.0 GB");
    }

    #[test]
    fn prores_bitrate_scales_with_pixels_and_frame_rate() {
        assert_eq!(video_mbps(Codec::ProRes, 20, (1920, 1080), 30), 220.);
        assert_eq!(video_mbps(Codec::ProRes, 20, (3840, 2160), 60), 1760.);
        assert_eq!(video_mbps(Codec::H264, 10, (3840, 2160), 60), 10.);
        assert_eq!(audio_mbps(Codec::ProRes, 48_000), 1.536);
        assert_eq!((video_mbps(Codec::ProRes4444, 20, (1920, 1080), 30), audio_mbps(Codec::ProRes4444, 48_000)), (330., 1.536));
        assert_eq!(audio_mbps(Codec::Vp9, 48_000), 0.160);
        assert_eq!(size_label(estimate_bytes(video_mbps(Codec::ProRes, 20, (1920, 1080), 30), audio_mbps(Codec::ProRes, 48_000), 33.)), "≈ 914 MB");
    }

    #[test]
    fn presets_set_the_export_settings_and_stop_matching_after_a_manual_change() {
        let mut s = panels::ExportSettings::default();
        assert_eq!(s.active_preset(), None);

        s.apply_preset(&PRESETS[0]);
        assert_eq!(s.active_preset(), Some(0));
        assert_eq!((s.codec(), s.bitrate(), s.resolution(3840, 2160), s.rate()), (Codec::H264, 10, Some((1920, 1080)), panels::ExportRate::SameAsProject));

        s.apply_preset(&PRESETS[1]);
        assert_eq!(s.active_preset(), Some(1));
        assert_eq!((s.codec(), s.resolution(1920, 1080), s.rate()), (Codec::H264, Some((1080, 1920)), panels::ExportRate::Fixed(30)));

        s.apply_preset(&PRESETS[2]);
        assert_eq!(s.active_preset(), Some(2));
        assert_eq!((s.codec(), s.resolution(1920, 1080), s.bitrate()), (Codec::ProRes, None, 10));

        s.apply_shortcut("f");
        assert_eq!(s.active_preset(), None);
        s.apply_preset(&PRESETS[0]);
        s.apply_shortcut("c");
        assert_eq!(s.active_preset(), None);
    }
}

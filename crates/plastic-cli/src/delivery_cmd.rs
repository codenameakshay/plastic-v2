//! Delivery flags shared by `plastic render` and `plastic export`, and the matching `export_video` MCP arguments.
use anyhow::{Context, Result};
use plastic_render::export::{ImageMark, Timecode};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(clap::Args, Clone, Default)]
pub(crate) struct DeliveryArgs {
    /// youtube, reel, prores, alpha or web-1080p30; repeat it to export several files at once.
    #[arg(long = "preset")]
    pub(crate) presets: Vec<String>,
    /// Write a sibling WebVTT file from the edited visible caption track.
    #[arg(long)]
    pub(crate) vtt: bool,
    /// Mux the captions as a soft subtitle track.
    #[arg(long)]
    pub(crate) subtitle_track: bool,
    /// Burn the timeline timecode into the picture, starting at HH:MM:SS:FF (default 00:00:00:00).
    #[arg(long, num_args = 0..=1, default_missing_value = "00:00:00:00")]
    pub(crate) timecode: Option<String>,
    /// Draw a PNG over the picture: file[,top-left|top-right|bottom-left|bottom-right|x:y:w:h][,opacity].
    #[arg(long)]
    pub(crate) watermark_image: Option<PathBuf>,
    /// Keep transparency (ProRes 4444 in a .mov).
    #[arg(long)]
    pub(crate) alpha: bool,
}

impl DeliveryArgs {
    pub(crate) fn from_mcp(args: &Value) -> Result<Self> {
        let flag = |k: &str| args.get(k).and_then(Value::as_bool).unwrap_or(false);
        Ok(DeliveryArgs {
            presets: match args.get("presets") {
                None | Some(Value::Null) => Vec::new(),
                Some(v) => serde_json::from_value(v.clone()).map_err(|_| anyhow::anyhow!("presets must be an array of strings"))?,
            },
            vtt: flag("vtt"),
            subtitle_track: flag("subtitleTrack"),
            timecode: args.get("timecode").and_then(Value::as_str).map(str::to_owned).or_else(|| flag("timecode").then(|| "00:00:00:00".into())),
            watermark_image: args.get("watermarkImage").and_then(Value::as_str).map(PathBuf::from),
            alpha: flag("alpha"),
        })
    }

    /// Parses every value so a bad flag fails before anything renders.
    pub(crate) fn check(&self) -> Result<()> {
        for id in &self.presets {
            plastic_render::delivery::preset(id)?;
        }
        self.timecode()?;
        self.watermark_image()?;
        Ok(())
    }

    /// Anything here that a plain render does not do.
    pub(crate) fn any(&self) -> bool {
        !self.presets.is_empty() || self.vtt || self.subtitle_track || self.timecode.is_some() || self.watermark_image.is_some() || self.alpha
    }

    /// Flags drawn into the picture, which need RGBA frames.
    pub(crate) fn overlays(&self) -> bool {
        self.timecode.is_some() || self.watermark_image.is_some()
    }

    pub(crate) fn timecode(&self) -> Result<Option<Timecode>> {
        self.timecode.as_deref().map(str::parse).transpose()
    }

    pub(crate) fn watermark_image(&self) -> Result<Option<ImageMark>> {
        self.watermark_image.as_ref().map(|spec| spec.to_str().context("--watermark-image must be UTF-8")?.parse()).transpose()
    }
}

pub(crate) fn mcp_props() -> Value {
    json!({
        "presets": { "type": "array", "items": { "type": "string", "enum": ["youtube", "reel", "prores", "alpha", "web-1080p30"] }, "description": "One delivery preset; it sets size, frame rate, codec and bitrate, and out must use its container (.mp4 or .mov). For a batch, call once per preset." },
        "vtt": { "type": "boolean", "description": "Write a sibling WebVTT file from the edited visible caption track." },
        "subtitleTrack": { "type": "boolean", "description": "Mux the captions as a soft subtitle track." },
        "timecode": { "type": "string", "description": "Burn the timeline timecode into the picture, starting at this HH:MM:SS:FF value, such as 00:00:00:00." },
        "watermarkImage": { "type": "string", "description": "PNG drawn over the picture: file[,top-left|top-right|bottom-left|bottom-right|x:y:w:h][,opacity]." },
        "alpha": { "type": "boolean", "description": "Keep transparency (ProRes 4444 in a .mov)." }
    })
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    #[test]
    fn review_render_rejects_codec_and_bitrate_overrides_for_alpha_and_presets() -> anyhow::Result<()> {
        let dir = crate::TempDir::new()?;
        let project = dir.0.join("demo.plastic");
        std::fs::create_dir(&project)?;
        std::fs::write(project.join("project.json"), b"{}")?;
        let project = project.to_str().unwrap();
        for delivery in [&["--alpha"][..], &["--preset", "alpha"][..]] {
            let base = ["plastic", "render", project, "-o", "out.mov"];
            crate::Cli::try_parse_from(base.into_iter().chain(delivery.iter().copied()))?;
            for setting in [["--codec", "h264"], ["--bitrate", "7"]] {
                let args = base.into_iter().chain(delivery.iter().copied()).chain(setting);
                let Err(err) = crate::Cli::try_parse_from(args) else { panic!("accepted {setting:?} with {delivery:?}") };
                assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
            }
        }
        Ok(())
    }
}

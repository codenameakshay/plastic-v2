use anyhow::{Result, bail, ensure};
use plastic_core::history::save_with_history_if_revision;
use plastic_core::model::{Content, Project};
use plastic_core::stabilize::{Stabilize, StabilizeMode, StabilizeModel, StabilizeZoom};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy)]
pub struct Options {
    pub settings: Stabilize,
    pub report: bool,
    pub refresh: bool,
    pub apply_all: bool,
    pub from: Option<f64>,
    pub to: Option<f64>,
}

pub fn parse_strength(value: &str) -> std::result::Result<f32, String> {
    let strength = value.parse::<f32>().map_err(|error| error.to_string())?;
    if strength.is_finite() && (0.0..=1.0).contains(&strength) {
        Ok(strength)
    } else {
        Err("strength must be between 0 and 1".into())
    }
}

pub fn parse_max_zoom(value: &str) -> std::result::Result<f32, String> {
    let zoom = value.parse::<f32>().map_err(|error| error.to_string())?;
    if zoom.is_finite() && (1.0..=4.0).contains(&zoom) {
        Ok(zoom)
    } else {
        Err("max-zoom must be between 1 and 4".into())
    }
}

pub fn run(
    project_dir: &Path, media: &str, options: Options,
) -> Result<Value> {
    let mut last = None;
    run_with_cancel(
        project_dir, media, options,
        &plastic_media::cancel::Cancel::new(),
        |done, total| {
            let percent = done.saturating_mul(100) / total.max(1);
            if last != Some(percent) {
                eprintln!("Tracking camera motion: {done}/{total} frames ({percent}%)");
                last = Some(percent);
            }
        },
    )
}

pub fn settings(mode: &str, strength: f32, max_zoom: f32) -> Result<Stabilize> {
    let mode = match mode {
        "lock" => StabilizeMode::Lock,
        "smooth" => StabilizeMode::Smooth,
        _ => bail!("mode must be lock or smooth"),
    };
    let settings = Stabilize { mode, strength, zoom: StabilizeZoom::Auto, max_zoom, ..Default::default() };
    settings.validate().map_err(anyhow::Error::msg)?;
    Ok(settings)
}

pub fn run_with_cancel(
    project_dir: &Path, media: &str, options: Options,
    cancel: &plastic_media::cancel::Cancel, mut progress: impl FnMut(usize, usize),
) -> Result<Value> {
    let Options { settings, report: report_only, refresh, apply_all, from, to } = options;
    ensure!(!report_only || (!refresh && !apply_all), "report is read-only and cannot refresh or apply settings");
    ensure!(report_only || (from.is_none() && to.is_none()), "a source window requires report mode");
    let start = from.unwrap_or(0.);
    ensure!(start.is_finite() && start >= 0. && to.is_none_or(|end| end.is_finite() && end > start),
        "stabilization report window must be in nonnegative, increasing source seconds");
    let (mut project, revision) = Project::load_revision(project_dir)?;
    let resolved = crate::audio_tools::resolve_source(&project, project_dir, media)?;
    let source = resolved.path.canonicalize()?;
    let media_ids = project
        .media
        .keys()
        .filter_map(|id| {
            let path = project.media_path(project_dir, id)?;
            (path.canonicalize().ok().as_deref() == Some(source.as_path()))
            .then_some(id.clone())
        })
        .collect::<std::collections::BTreeSet<_>>();
    let analysis = if report_only {
        plastic_media::stabilize::load_model(project_dir, &source, settings.model)?
    } else {
        plastic_media::stabilize::analyze_model(project_dir, &source, settings.model, refresh, cancel, &mut progress)?
    };
    let prepared = analysis.prepare_in_range(settings, start..to.unwrap_or(f64::INFINITY))?;
    let report = prepared.report();
    let mut applied = Vec::new();
    if apply_all {
        cancel.check()?;
        let mut matched = false;
        for item in project.tracks.iter_mut().flat_map(|track| &mut track.items) {
            let look = match &mut item.content {
                Content::Video {
                    media: item_media,
                    look,
                    ..
                } if media_ids.contains(item_media) => look,
                _ => continue,
            };
            look.stabilize = Some(settings);
            applied.push(item.id.clone());
            matched = true;
        }
        ensure!(
            matched,
            "media {media:?} has no video timeline uses to stabilize"
        );
        save_with_history_if_revision(&project, project_dir, "stabilize media", Some(&revision))?;
    }
    Ok(json!({
        "media": media,
        "settings": settings,
        "report": report,
        "applied": apply_all,
        "items": applied,
        "revision": if apply_all { Project::load_revision(project_dir)?.1 } else { revision },
    }))
}

/// Perspective and rolling-shutter options of `media stabilize` and `stabilize_media`.
#[derive(clap::Args, Default)]
pub(crate) struct ProArgs {
    /// Motion model: similarity (default) or perspective.
    #[arg(long, value_parser = ["similarity", "perspective"])]
    pub(crate) model: Option<String>,
    /// Sensor readout time as a fraction of a frame, from 0 to 1.
    #[arg(long)]
    pub(crate) rolling_shutter: Option<f64>,
}

impl ProArgs {
    pub(crate) fn from_mcp(args: &Value) -> Result<Self> {
        Ok(ProArgs {
            model: args.get("model").and_then(Value::as_str).map(str::to_owned),
            rolling_shutter: args.get("rollingShutter").map(|v| v.as_f64().ok_or_else(|| anyhow::anyhow!("rollingShutter must be a number"))).transpose()?,
        })
    }

    /// The settings from the shared stabilize options plus these.
    pub(crate) fn settings(&self, mode: &str, strength: f32, max_zoom: f32) -> Result<Stabilize> {
        let mut settings = settings(mode, strength, max_zoom)?;
        settings.model = match self.model.as_deref() {
            None | Some("similarity") => StabilizeModel::Similarity,
            Some("perspective") => StabilizeModel::Perspective,
            Some(other) => bail!("model must be similarity or perspective, not {other:?}"),
        };
        settings.rolling_shutter = self.rolling_shutter;
        settings.validate().map_err(anyhow::Error::msg)?;
        Ok(settings)
    }
}

pub(crate) fn mcp_props() -> Value {
    json!({
        "model": { "type": "string", "enum": ["similarity", "perspective"], "description": "Motion model; defaults to similarity." },
        "rollingShutter": { "type": "number", "minimum": 0, "maximum": 1, "description": "Sensor readout time as a fraction of a frame." }
    })
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    #[test]
    fn cli_options_and_read_only_conflicts_are_enforced() {
        let parsed = crate::Cli::try_parse_from([
            "plastic",
            "media",
            "stabilize",
            "/tmp/demo.plastic",
            "camera",
            "--mode",
            "smooth",
            "--strength",
            "0.6",
            "--max-zoom",
            "1.5",
            "--refresh",
        ])
        .unwrap();
        assert!(
            matches!(parsed.cmd, crate::Cmd::Media { cmd: crate::MediaCmd::Stabilize {
            mode, strength, max_zoom, refresh: true, report: false, apply_all: false, ..
        }} if mode == "smooth" && strength == 0.6 && max_zoom == 1.5)
        );
        assert!(
            crate::Cli::try_parse_from([
                "plastic",
                "media",
                "stabilize",
                "/tmp/demo.plastic",
                "camera",
                "--report",
                "--refresh",
            ])
            .is_err()
        );
        assert!(
            crate::Cli::try_parse_from([
                "plastic",
                "media",
                "stabilize",
                "/tmp/demo.plastic",
                "camera",
                "--report",
                "--apply-all",
            ])
            .is_err()
        );
        assert!(
            crate::Cli::try_parse_from([
                "plastic",
                "media",
                "stabilize",
                "/tmp/demo.plastic",
                "camera",
                "--strength",
                "1.1",
            ])
            .is_err()
        );
    }

    #[test]
    fn perspective_and_rolling_shutter_options_reach_the_settings() {
        let parsed = crate::Cli::try_parse_from(["plastic", "media", "stabilize", "/tmp/demo.plastic", "camera",
            "--model", "perspective", "--rolling-shutter", "0.8"]).unwrap();
        let crate::Cmd::Media { cmd: crate::MediaCmd::Stabilize { pro, mode, strength, max_zoom, .. } } = parsed.cmd else { panic!("not stabilize") };
        let settings = pro.settings(&mode, strength, max_zoom).unwrap();
        assert_eq!(settings.model, super::StabilizeModel::Perspective);
        assert_eq!(settings.rolling_shutter, Some(0.8));
        let out_of_range = super::ProArgs { model: None, rolling_shutter: Some(1.5) };
        assert_eq!(out_of_range.settings("lock", 1., 1.25).unwrap_err().to_string(), "stabilize rollingShutter must be between 0 and 1");
        let mcp = super::ProArgs::from_mcp(&serde_json::json!({"model": "perspective"})).unwrap();
        assert_eq!(mcp.settings("smooth", 1., 1.25).unwrap().model, super::StabilizeModel::Perspective);
    }
}

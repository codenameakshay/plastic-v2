//! One-shot colour fixes written as editable sliders: `plastic color auto`, and the `auto_color` MCP tool.
use crate::library;
use anyhow::{Context, Result, bail, ensure};
use plastic_core::model::{Content, Look};
use plastic_core::time::Time;
use plastic_render::export::auto_color::{AutoMode, solve};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(clap::Subcommand)]
pub(crate) enum ColorCmd {
    /// Measure one item and write white balance (wb) or levels (color) into its colour sliders.
    Auto {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        item: String,
        /// Timeline second to measure (default: the middle of the item).
        #[arg(long)]
        at: Option<f64>,
        /// wb sets temperature and tint; color sets exposure and contrast.
        #[arg(long, value_parser = ["wb", "color"], default_value = "wb")]
        mode: String,
        #[arg(long)]
        dry_run: bool,
    },
}

fn look_mut(content: &mut Content) -> Option<&mut Look> {
    match content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

pub(crate) fn run(cmd: ColorCmd) -> Result<Value> {
    let ColorCmd::Auto { project: dir, item, at, mode, dry_run } = cmd;
    let auto = match mode.as_str() {
        "wb" => AutoMode::WhiteBalance,
        "color" => AutoMode::Color,
        other => bail!("mode must be wb or color, not {other}"),
    };
    let _lease = (!dry_run).then(|| crate::jobs::claim_project(&dir)).transpose()?;
    let (mut project, revision) = plastic_core::model::Project::load_revision(&dir)?;
    let (track, index) = plastic_core::ops::find(&project, &item)
        .with_context(|| format!("item {item} not found"))?;
    ensure!(dry_run || !project.tracks[track].locked, "track {} is locked", project.tracks[track].name);
    let found = &project.tracks[track].items[index];
    let (start, end) = (found.start, found.end);
    let fps = project.canvas.fps;
    let frame = match at {
        Some(at) => Time::try_from_secs(at).filter(|_| at >= 0.0).context("--at must be a finite nonnegative second")?.frame_ceil(fps),
        None => Time(start.0 + (end.0 - start.0) / 2).frame_ceil(fps).min(end.frame_ceil(fps).saturating_sub(1)),
    };
    let at = Time::of_frame(frame, fps);
    ensure!(at >= start && at < end, "--at must fall on a frame inside item {item}");

    let mut isolated = project.clone();
    for track in &mut isolated.tracks {
        track.visible = true;
        for candidate in &mut track.items {
            candidate.hidden = candidate.id != item;
        }
    }
    let target = &mut isolated.tracks[track].items[index];
    let look = look_mut(&mut target.content).with_context(|| format!("item {item} has no colour sliders"))?;
    let base = auto.cleared(&look.color.sliders.clone().unwrap_or_default());
    look.color.sliders = Some(base.clone());
    let (w, h) = (isolated.canvas.width, isolated.canvas.height);
    let mut frames = plastic_render::export::Frames::new(std::sync::Arc::new(isolated), &dir, w, h)?;
    frames.straight_alpha(true);
    let (rgba, warnings) = crate::visual::render_look_frame(&mut frames, frame, &crate::repo_root())?;
    ensure!(warnings.is_empty(), "graphic {} did not render: {}", warnings[0].graphic, warnings[0].error);
    let opaque: Vec<u8> = rgba.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).flatten().copied().collect();
    ensure!(!opaque.is_empty(), "item {item} covers no opaque pixel at {:.3}s", at.secs());
    let sliders = solve(&opaque, auto, &base)?;

    if !dry_run {
        let target = &mut project.tracks[track].items[index];
        look_mut(&mut target.content).context("item has no colour sliders")?.color.sliders = Some(sliders.clone());
        plastic_core::history::save_with_history_if_revision(&project, &dir, &format!("auto {mode} {item}"), Some(&revision))?;
    }
    Ok(json!({"item": item, "at": at.secs(), "mode": mode, "dryRun": dry_run, "sliders": sliders}))
}

pub(crate) fn mcp_spec() -> Value {
    crate::mcp::tool_spec("auto_color", "Auto white balance (wb: temperature and tint) or auto levels (color: exposure and contrast) for one item, written as slider values you can see and edit.", json!({
        "item": { "type": "string", "description": "Item id" },
        "at": { "type": "number", "minimum": 0, "description": "Timeline second to measure (default: the middle of the item)" },
        "mode": { "type": "string", "enum": ["wb", "color"], "description": "wb balances the mean to grey; color maps the robust black and white points to 0 and 255" },
        "dryRun": { "type": "boolean", "description": "Report the sliders without saving" }
    }), &["item"], Some(true))
}

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let project = args.get("project").and_then(Value::as_str).context("project is required")?;
    let item = args.get("item").and_then(Value::as_str).context("item is required")?;
    let value = run(ColorCmd::Auto {
        project: library::resolve_project(project).map_err(anyhow::Error::msg)?,
        item: item.to_owned(),
        at: args.get("at").and_then(Value::as_f64),
        mode: args.get("mode").and_then(Value::as_str).unwrap_or("wb").to_owned(),
        dry_run: args.get("dryRun").and_then(Value::as_bool).unwrap_or(false),
    })?;
    Ok(crate::mcp::text(&value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::color::Sliders;
    use plastic_core::model::{Canvas, Item, Media, MediaKind, Project, Track, TrackKind};

    #[test]
    fn review_auto_white_balance_uses_the_only_frame_and_restores_existing_grade_on_undo() -> Result<()> {
        let dir = crate::TempDir::new()?;
        crate::write_png(&dir.0.join("image.png"), 2, 2, &[160, 128, 96, 255].repeat(4))?;
        let mut look = Look::default();
        look.color.sliders = Some(Sliders { temperature: 20., brightness: 5., ..Default::default() });
        let project = Project {
            id: "demo".into(), name: "Demo".into(),
            canvas: Canvas { width: 16, height: 16, fps: 30, sample_rate: 48000 },
            media: [("image".into(), Media { name: "image".into(), path: "image.png".into(), kind: MediaKind::Image { width: 2, height: 2 } })].into(),
            tracks: vec![Track { id: "picture".into(), name: "Picture".into(), kind: TrackKind::Video, visible: true, muted: false, locked: false, solo: false,
                unsupported: Default::default(), items: vec![Item {
                    id: "clip".into(), name: "Clip".into(), start: Time::ZERO, end: Time::of_frame(1, 30),
                    content: Content::Image { media: "image".into(), look }, hidden: false, z_index: 0., unsupported: Default::default(),
                }],
            }], markers: vec![], provenance: None,
        };
        project.save(&dir.0)?;
        let auto = |dry_run| run(ColorCmd::Auto { project: dir.0.clone(), item: "clip".into(), at: None, mode: "wb".into(), dry_run });
        let result = auto(false)?;
        assert_eq!(result["at"], 0.);
        assert_eq!(result["sliders"]["brightness"], 5.);
        assert_eq!(result["sliders"]["temperature"], -100.);
        let mut restored = plastic_core::history::undo(&dir.0, None)?;
        assert_eq!(restored.tracks[0].items[0], project.tracks[0].items[0]);
        restored.tracks[0].locked = true;
        restored.save(&dir.0)?;
        let manifest = dir.0.join("project.json");
        let original = std::fs::read(&manifest)?;
        assert!(auto(false).is_err());
        assert_eq!(auto(true)?["sliders"]["temperature"], -100.);
        assert_eq!(std::fs::read(manifest)?, original);
        Ok(())
    }
}

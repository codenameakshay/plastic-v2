//! Waveform, vectorscope, parade and histogram: `plastic scopes`, and the `scopes` MCP tool.
use crate::library;
use anyhow::{Context, Result, ensure};
use plastic_core::time::Time;
use plastic_render::export::scopes::{self, EXPORT_SCOPE, ScopeKind};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub(crate) struct Args {
    #[arg(value_parser = library::resolve_project)] project: PathBuf,
    /// Timeline seconds, comma-separated.
    #[arg(long, value_delimiter = ',')]
    at: Vec<f64>,
    /// waveform, vectorscope, parade or histogram (default: all).
    #[arg(long, value_delimiter = ',')]
    kind: Vec<String>,
    /// Scope PNG. With several kinds or times, each file gets a -<kind> or -<time> suffix.
    #[arg(short, long)]
    out: Option<PathBuf>,
}

const ALL: [&str; 4] = ["waveform", "parade", "vectorscope", "histogram"];

pub(crate) fn run(args: Args) -> Result<Value> {
    let project = plastic_core::model::Project::load(&args.project)?;
    let ats = if args.at.is_empty() { vec![0.0] } else { args.at };
    let names = if args.kind.is_empty() { ALL.map(str::to_owned).to_vec() } else { args.kind };
    let kinds = names.iter().map(|name| ScopeKind::parse(name)).collect::<Result<Vec<_>>>()?;
    let total = plastic_core::plan::frame_count(&project);
    let frames = ats.iter().map(|&at| {
        let time = Time::try_from_secs(at).filter(|_| at >= 0.0).context("--at must be a finite nonnegative second")?;
        let frame = time.frame_ceil(project.canvas.fps);
        ensure!(frame < total, "--at {at} is past the end of the project");
        Ok(frame)
    }).collect::<Result<Vec<_>>>()?;
    let plot_path = |at, name: &str| args.out.as_ref().map(|base|
        suffixed(base, (names.len() > 1).then_some(name), (ats.len() > 1).then_some(at)));
    let destinations: Vec<_> = ats.iter().flat_map(|&at| names.iter().filter_map(move |name| plot_path(at, name))).collect();
    let paths: Vec<_> = destinations.iter().map(PathBuf::as_path).collect();
    crate::export_formats::ensure_destinations_are_distinct(&paths)?;
    crate::export_formats::ensure_destinations_do_not_alias_sources(&project, &args.project, &[], &paths)?;
    let (w, h) = (project.canvas.width, project.canvas.height);
    let mut renderer = plastic_render::export::Frames::new(std::sync::Arc::new(project), &args.project, w, h)?;
    let root = crate::repo_root();
    let mut reports = Vec::new();
    for (&at, frame) in ats.iter().zip(frames) {
        let (rgba, warnings) = crate::visual::render_look_frame(&mut renderer, frame, &root)?;
        ensure!(warnings.is_empty(), "graphic {} ({}) did not render: {}", warnings[0].graphic, warnings[0].item, warnings[0].error);
        let mut plots = Vec::new();
        for (name, &kind) in names.iter().zip(&kinds) {
            let Some(path) = plot_path(at, name) else { continue };
            crate::mcp_tools::check_project_output(&args.project, &path)?;
            crate::write_png(&path, EXPORT_SCOPE.0 as u32, EXPORT_SCOPE.1 as u32, &scopes::png_rgba(kind, &rgba, w, h)?)?;
            plots.push(json!({"kind": name, "out": path}));
        }
        reports.push(json!({"at": at, "frame": frame, "stats": scopes::stats(&rgba, w, h)?, "scopes": plots}));
    }
    Ok(json!({"frames": reports}))
}

fn suffixed(base: &Path, kind: Option<&str>, at: Option<f64>) -> PathBuf {
    let mut name = base.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if let Some(kind) = kind { name.push_str(&format!("-{kind}")); }
    if let Some(at) = at { name.push_str(&format!("-{at:.3}")); }
    base.with_file_name(match base.extension() {
        Some(ext) => format!("{name}.{}", ext.to_string_lossy()),
        None => format!("{name}.png"),
    })
}

pub(crate) fn mcp_spec() -> Value {
    crate::mcp::tool_spec("scopes", "Measure a rendered frame: waveform, vectorscope, RGB parade and histogram as PNG and JSON.", json!({
        "at": { "type": "number", "minimum": 0, "description": "Timeline second" },
        "kind": { "type": "array", "items": { "type": "string", "enum": ["waveform", "vectorscope", "parade", "histogram"] } }
    }), &[], Some(true))
}

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let project = args.get("project").and_then(Value::as_str).context("project is required")?;
    let at = args.get("at").and_then(Value::as_f64).unwrap_or(0.0);
    let kind: Vec<String> = match args.get("kind") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => serde_json::from_value(value.clone()).context("kind must be an array of scope names")?,
    };
    let scratch = crate::TempDir::new()?;
    let value = run(Args {
        project: library::resolve_project(project).map_err(anyhow::Error::msg)?,
        at: vec![at], kind, out: Some(scratch.0.join("scope.png")),
    })?;
    let mut result = crate::mcp::text(&value);
    for plot in value["frames"][0]["scopes"].as_array().into_iter().flatten() {
        let path = plot["out"].as_str().context("scope output path")?;
        let bytes = std::fs::read(path).with_context(|| format!("read generated scope {path}"))?;
        result.push(json!({"type": "image", "mimeType": "image/png", "data": crate::mcp::base64(&bytes)}));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_scopes_preserves_the_project_manifest_and_linked_media() -> Result<()> {
        let dir = crate::TempDir::new()?;
        let media = dir.0.join("source.mp4");
        let output = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=16x16:r=30:d=0.1", "-c:v", "libx264"])
            .arg(&media).output()?;
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let project = dir.0.join("demo.plastic");
        crate::new_project(&media, &project)?;
        let manifest = project.join("project.json");
        for path in [manifest, media] {
            let original = std::fs::read(&path)?;
            assert!(run(Args { project: project.clone(), at: vec![0.], kind: vec!["waveform".into()], out: Some(path.clone()) }).is_err());
            assert_eq!(std::fs::read(&path)?, original);
        }
        let scope = dir.0.join("scope.png");
        run(Args { project, at: vec![0.], kind: vec!["waveform".into()], out: Some(scope.clone()) })?;
        assert!(std::fs::read(scope)?.starts_with(b"\x89PNG\r\n\x1a\n"));
        Ok(())
    }
}

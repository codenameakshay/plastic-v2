//! Point and face tracking: `plastic track`, and the `track_media` MCP tool.
use crate::library;
use anyhow::{Context, Result, bail, ensure};
use plastic_core::fx::PointRef;
use plastic_core::model::{Content, Project};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Point size used when `--point` gives only x and y.
const DEFAULT_SIZE: f64 = 0.06;

#[derive(clap::Args)]
pub(crate) struct Args {
    #[arg(value_parser = library::resolve_project)] project: PathBuf,
    /// Video item to track.
    item: String,
    /// Source second of the frame where the point is picked.
    #[arg(long)]
    at: Option<f64>,
    /// x,y[,size] in source-normalised units, y down; size defaults to 0.06.
    #[arg(long, value_delimiter = ',')]
    point: Vec<f64>,
    /// Track faces instead of a point.
    #[arg(long, conflicts_with_all = ["point", "at"])]
    faces: bool,
    /// Recompute instead of reading the cached result.
    #[arg(long)]
    refresh: bool,
}

pub(crate) fn run(args: Args) -> Result<Value> {
    let mut last = None;
    track(&args.project, &args.item, args.at, &args.point, args.faces, args.refresh, |done, total| {
        let percent = done.saturating_mul(100) / total.max(1);
        if last != Some(percent) {
            eprintln!("Tracking: {done}/{total} frames ({percent}%)");
            last = Some(percent);
        }
    })
}

fn track(
    dir: &Path, item: &str, at: Option<f64>, point: &[f64], faces: bool, refresh: bool, progress: impl FnMut(usize, usize),
) -> Result<Value> {
    let project = Project::load(dir)?;
    let clip = project.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == item)
        .with_context(|| format!("no item {item:?} in the project"))?;
    let Content::Video { media, .. } = &clip.content else { bail!("item {item:?} is not a video clip") };
    let source = project.media_path(dir, media).with_context(|| format!("media {media} has no file"))?;
    let cancel = Cancel::new();
    if faces {
        let found = plastic_media::tracking::track_faces(dir, &source, refresh, &cancel, progress)?;
        return Ok(json!({
            "item": item, "media": media,
            "faces": { "frames": found.frames(), "framesWithFaces": found.frames_with_faces(), "mostFaces": found.most_faces() },
            "use": format!("faceBlur={{{{amount:30,expand:1.3,style:\"blur\"}}}} on <clip id=\"{item}\">"),
        }));
    }
    let (Some(at), [x, y, rest @ ..]) = (at, point) else { bail!("pass --at <seconds> and --point x,y[,size], or --faces") };
    ensure!(rest.len() <= 1, "--point takes x,y or x,y,size");
    let at = Time::try_from_secs(at).filter(|t| *t >= Time::ZERO).context("--at must be a source second of 0 or more")?;
    let seed = PointRef { at, x: *x, y: *y, size: rest.first().copied().unwrap_or(DEFAULT_SIZE) };
    let path = plastic_media::tracking::track_point(dir, &source, seed, refresh, &cancel, progress)?;
    let point = json!({ "at": at.secs(), "x": seed.x, "y": seed.y, "size": seed.size });
    Ok(json!({
        "item": item, "media": media, "point": point,
        "frames": path.frames(), "trackedFrames": path.tracked_frames(), "lost": path.lost(),
        "pin": { "clip": item, "point": point, "offset": [0, 0] },
        "maskTrack": point,
    }))
}

pub(crate) fn mcp_spec() -> Value {
    crate::mcp::tool_spec("track_media", "Track a picked point or the faces in a video item and cache the path for pins, tracked masks and face blur. Returns lost ranges and a pin value to paste into a title.", json!({
        "item": { "type": "string", "description": "Video item id" },
        "at": { "type": "number", "minimum": 0, "description": "Source second of the frame where the point is picked" },
        "point": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 3, "description": "x, y[, size] in source-normalised units, y down; size defaults to 0.06" },
        "faces": { "type": "boolean", "description": "Track faces instead of a point" },
        "refresh": { "type": "boolean", "description": "Recompute instead of reading the cached result" }
    }), &["item"], Some(true))
}

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let text = |key: &str| args.get(key).and_then(Value::as_str);
    let flag = |key: &str| -> Result<bool> {
        args.get(key).map_or(Ok(false), |v| v.as_bool().with_context(|| format!("{key} must be true or false")))
    };
    let dir = library::resolve_arg(&crate::shellexpand_home(text("project").context("project is required")?))?;
    let item = text("item").context("item is required")?;
    let at = args.get("at").map(|v| v.as_f64().context("at must be a number")).transpose()?;
    let point = match args.get("point") {
        None => Vec::new(),
        Some(v) => v.as_array().context("point must be an array of numbers")?
            .iter().map(|n| n.as_f64().context("point must be an array of numbers")).collect::<Result<_>>()?,
    };
    let faces = flag("faces")?;
    ensure!(!(faces && (at.is_some() || !point.is_empty())), "faces cannot be combined with at or point");
    let report = track(&dir, item, at, &point, faces, flag("refresh")?, |_, _| {})?;
    Ok(crate::mcp::text(&report))
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    #[test]
    fn point_and_faces_options_parse() {
        let parsed = crate::Cli::try_parse_from(["plastic", "track", "/tmp/demo.plastic", "cam", "--at", "2", "--point", "0.5,0.4"]).unwrap();
        let crate::Cmd::Track(args) = parsed.cmd else { panic!("not track") };
        assert_eq!((args.at, args.point.as_slice(), args.faces), (Some(2.0), &[0.5, 0.4][..], false));
        assert!(crate::Cli::try_parse_from(["plastic", "track", "/tmp/demo.plastic", "cam", "--faces", "--point", "0.5,0.4"]).is_err());
    }
}

use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use plastic_core::model::Project;
use plastic_core::time::Time;
use serde_json::{Map, Value, json};
use std::path::PathBuf;

#[path = "../../../tools/code-render/motion/templates/catalog.rs"]
mod templates;

#[derive(Subcommand)]
pub(crate) enum MotionCmd {
    /// List motion templates with their parameter schemas.
    List,
    /// Place a parameterized code graphic without rendering it.
    New(NewArgs),
}

#[derive(Args)]
pub(crate) struct NewArgs {
    template: String,
    #[arg(value_parser = resolve_project)]
    project: PathBuf,
    /// Override a parameter. Text is literal; other types use JSON.
    #[arg(long = "param", value_name = "KEY=VALUE")]
    param: Vec<String>,
    /// Read parameter overrides from a JSON object.
    #[arg(long, value_name = "FILE")]
    params_json: Option<PathBuf>,
    /// Start on the timeline, in seconds.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    at: f64,
    /// Length in seconds. Uses the template default if omitted.
    #[arg(long, allow_negative_numbers = true)]
    duration: Option<f64>,
    /// Existing video track name or ID. Defaults to the Graphics track.
    #[arg(long)]
    track: Option<String>,
}

pub(crate) fn list() -> Value {
    json!({ "templates": templates::catalog() })
}

fn resolve_project(arg: &str) -> Result<PathBuf, String> {
    crate::library::resolve_project(&crate::shellexpand_home(arg))
}

pub(crate) fn run(cmd: MotionCmd) -> Result<Value> {
    let MotionCmd::New(args) = cmd else {
        return Ok(list());
    };
    let template = templates::Template::find(&args.template)?;
    let mut params: Map<String, Value> = match args.params_json {
        Some(path) => serde_json::from_slice(
            &std::fs::read(&path).with_context(|| format!("read {}", path.display()))?,
        )
        .with_context(|| format!("{} must contain a JSON parameter object", path.display()))?,
        None => Map::new(),
    };
    for pair in args.param {
        let (key, text) = pair.split_once('=').context("--param needs key=value")?;
        params.insert(key.into(), template.parse_field(key, text)?);
    }
    place(
        template,
        Placement {
            project: args.project,
            params,
            at: args.at,
            duration: args.duration,
            track: args.track,
        },
    )
}

pub(crate) fn mcp_create(a: crate::mcp_tools::Input<'_>) -> Result<Value> {
    let template = templates::Template::find(&a.required("template")?)?;
    let placement = Placement {
        project: crate::library::resolve_arg(&crate::shellexpand_home(&a.required("project")?))?,
        params: a
            .0
            .get("params")
            .map(|v| v.as_object().cloned().context("params must be an object"))
            .transpose()?
            .unwrap_or_default(),
        at: a.num("at")?.unwrap_or_default(),
        duration: a.num("duration")?,
        track: a.text("track")?,
    };
    place(template, placement)
}

struct Placement {
    project: PathBuf,
    params: Map<String, Value>,
    at: f64,
    duration: Option<f64>,
    track: Option<String>,
}

fn place(template: templates::Template, args: Placement) -> Result<Value> {
    let start = crate::checked_seconds(args.at).context("at")?;
    let length =
        crate::checked_seconds(args.duration.unwrap_or_else(|| template.default_duration()))
            .context("duration")?;
    ensure!(
        length > Time::ZERO,
        "duration must be positive and span at least one millisecond"
    );
    let end = Time(
        start
            .0
            .checked_add(length.0)
            .context("graphic end is out of range")?,
    );
    let graphic = template.build(&args.params, length.secs())?;
    let (mut project, revision) = Project::load_revision(&args.project)?;
    let name = template.id();
    let (item, media, track) = crate::place_code_graphic(
        &mut project,
        name,
        start..end,
        args.track.as_deref(),
        graphic.source,
        Default::default(),
    )?;
    crate::save(
        &project,
        &args.project,
        &format!("motion {name}"),
        &revision,
    )?;
    Ok(json!({
        "item": item, "media": media, "track": track, "at": start.secs(), "rendered": false,
        "template": name, "duration": length.secs(), "params": graphic.data["params"],
    }))
}

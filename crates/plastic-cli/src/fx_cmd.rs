//! Pro effects on one clip: `plastic fx set|show`, and the `set_effects` MCP tool.
use crate::library;
use anyhow::{Context, Result, bail};
use plastic_core::fx::ClipFx;
use plastic_core::model::{Content, Look, Project};
use plastic_core::ops::Op;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

#[derive(clap::Subcommand)]
pub(crate) enum FxCmd {
    /// Merge effect settings (a JSON object of effect attributes, spelled as in TSX, such as '{"denoise":{"amount":0.4}}') into an item.
    Set {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        item: String,
        effects: String,
    },
    /// Print an item's effect settings as JSON.
    Show {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        item: String,
    },
}

pub(crate) fn run(cmd: FxCmd) -> Result<Value> {
    match cmd {
        FxCmd::Set { project, item, effects } => {
            set(&project, &item, &serde_json::from_str(&effects).context("effects must be JSON")?)
        }
        FxCmd::Show { project, item } => {
            let (p, revision) = Project::load_revision(&project)?;
            Ok(json!({ "item": item, "revision": revision, "fx": effects_of(&p, &item)? }))
        }
    }
}

pub(crate) fn mcp_spec() -> Value {
    crate::mcp::tool_spec("set_effects", "Set or clear pro effects on one item: keyer, mask, secondary grade, filters, corner pin, shadow, stroke, glow, motion blur, face blur, pin, shake, echo, stepped time, 3D tilt, stretch and track matte. See docs topic effects.", json!({
        "item": { "type": "string", "description": "Item id" },
        "effects": { "type": "object", "description": "look.fx fields to merge; null clears one" }
    }), &["item", "effects"], Some(true))
}

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let project = args["project"].as_str().context("project is required")?;
    let item = args["item"].as_str().context("item is required")?;
    let out = set(&library::resolve_arg(&crate::shellexpand_home(project))?, item, &args["effects"])?;
    Ok(crate::mcp::text(&out))
}

/// Replaces each named effect whole (null clears it), validates the result and saves one revision.
fn set(project: &Path, item: &str, effects: &Value) -> Result<Value> {
    let Some(fields) = effects.as_object().filter(|f| !f.is_empty()) else {
        bail!("effects must be a non-empty JSON object of look.fx fields, such as {{\"denoise\":{{\"amount\":0.4}}}}");
    };
    let values: Map<String, Value> = fields.iter().filter(|(_, v)| !v.is_null())
        .map(|(k, v)| Ok((k.clone(), plastic_core::tsx::effect_in(k, v).map_err(|e| anyhow::anyhow!("invalid effects: {e}"))?)))
        .collect::<Result<_>>()?;
    serde_json::from_value::<ClipFx>(Value::Object(values.clone())).map_err(|e| anyhow::anyhow!("invalid effects: {e}"))?;
    let (before, revision) = Project::load_revision(project)?;
    effects_of(&before, item)?;
    let cleared: Map<String, Value> = fields.keys().map(|k| (k.clone(), Value::Null)).collect();
    let mut p = before.clone();
    plastic_core::ops::apply(&mut p, &Op::Batch { ops: vec![
        Op::Patch { item: item.into(), set: json!({ "look": { "fx": cleared } }) },
        Op::Patch { item: item.into(), set: json!({ "look": { "fx": values } }) },
    ] })?;
    crate::graphic_gate::require_clean(Some(&before), &p, project, "effects not set, the project is unchanged")?;
    let written = crate::save_timeline(&p, project, &format!("fx {item}"), &revision)?;
    Ok(json!({ "item": item, "revision": written, "fx": effects_of(&p, item)? }))
}

fn effects_of(p: &Project, item: &str) -> Result<Value> {
    let found = p.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == item).with_context(|| format!("no item {item}"))?;
    let look: &Look = match &found.content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => look,
        _ => bail!("item {item} has no picture to put effects on"),
    };
    let Value::Object(saved) = serde_json::to_value(&look.fx)? else { bail!("effects did not serialise as an object") };
    Ok(Value::Object(saved.iter().map(|(k, v)| (k.clone(), plastic_core::tsx::effect_out(k, v))).collect()))
}

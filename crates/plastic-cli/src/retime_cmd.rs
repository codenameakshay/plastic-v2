//! Speed ramps and frame interpolation: `plastic retime`, and the `retime_media` MCP tool.
use crate::library;
use anyhow::{Context, Result, bail, ensure};
use plastic_core::fx::{Interpolation, Keys};
use plastic_core::model::{Content, Keyframe, MediaKind, Project, Speed};
use plastic_core::ops::Op;
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub(crate) struct Args {
    #[arg(value_parser = library::resolve_project)] project: PathBuf,
    item: String,
    /// Rate keys as SECONDS:RATE pairs in item time, such as 0:1,1.2:0.25,2:1.
    #[arg(long, value_delimiter = ',')]
    ramp: Vec<String>,
    /// Frames between source frames on slowed video: nearest, blend or flow.
    #[arg(long, value_parser = ["nearest", "blend", "flow"])]
    interpolation: Option<String>,
}

pub(crate) fn run(args: Args) -> Result<Value> {
    let ramp = (!args.ramp.is_empty()).then(|| args.ramp.iter().map(|key| parse_key(key)).collect::<Result<Vec<_>>>()).transpose()?;
    let interpolation = args.interpolation.as_deref().map(parse_interpolation).transpose()?;
    edit(&args.project, &args.item, Change { ramp, freeze: None, interpolation })
}

fn parse_key(key: &str) -> Result<Keyframe> {
    let (time, rate) = key.split_once(':').with_context(|| format!("ramp key {key} must be SECONDS:RATE"))?;
    let time = time.trim().parse::<f64>().ok().filter(|t| *t >= 0.0).and_then(Time::try_from_secs)
        .with_context(|| format!("ramp key {key}: time must be a nonnegative number of seconds"))?;
    let value = rate.trim().parse::<f32>().ok().filter(|r| r.is_finite() && *r >= 0.0)
        .with_context(|| format!("ramp key {key}: rate must be a number of 0 or more"))?;
    Ok(Keyframe { time, value, ease: None })
}

fn parse_interpolation(name: &str) -> Result<Interpolation> {
    Ok(match name {
        "nearest" => Interpolation::Nearest,
        "blend" => Interpolation::Blend,
        "flow" => Interpolation::Flow,
        _ => bail!("interpolation must be nearest, blend or flow"),
    })
}

fn seconds(name: &str, value: f64) -> Result<Time> {
    Time::try_from_secs(value).filter(|_| value >= 0.0).with_context(|| format!("{name} must be a nonnegative number of seconds"))
}

pub(crate) struct Change {
    pub(crate) ramp: Option<Vec<Keyframe>>,
    /// Timeline second and hold length.
    pub(crate) freeze: Option<(f64, f64)>,
    pub(crate) interpolation: Option<Interpolation>,
}

/// Builds any optical-flow frames before publishing the edit as one undo step.
pub(crate) fn edit(project: &Path, id: &str, change: Change) -> Result<Value> {
    ensure!(change.ramp.is_some() || change.freeze.is_some() || change.interpolation.is_some(),
        "give a ramp, a freeze or an interpolation");
    let (mut p, rev) = crate::load_at(project, None)?;
    if let Some(keys) = &change.ramp {
        set_ramp(&mut p, id, keys)?;
    }
    if let Some((at, hold)) = change.freeze {
        plastic_core::ops::apply(&mut p, &Op::Freeze { item: id.into(), at: seconds("at", at)?, hold: seconds("hold", hold)? })?;
    }
    let speed = speed_of(&mut p, id)?;
    if let Some(interpolation) = change.interpolation {
        speed.interpolation = interpolation;
    }
    let speed = *speed;
    let (ti, ii) = plastic_core::ops::find(&p, id).with_context(|| format!("no item {id}"))?;
    let problems = plastic_core::fx::problems(&p.tracks[ti].items[ii]);
    ensure!(problems.is_empty(), "not retimed, the project is unchanged: {}", problems.join("; "));
    let flow_built = if speed.interpolation == Interpolation::Flow {
        plastic_render::fx::retime::prerender_item(&p, project, id, &plastic_media::cancel::Cancel::new())?
    } else {
        0
    };
    let revision = crate::save_timeline(&p, project, &format!("retime {id}"), &rev)?;
    Ok(json!({ "item": id, "revision": revision, "speed": speed, "flow_built": flow_built }))
}

fn speed_of<'a>(p: &'a mut Project, id: &str) -> Result<&'a mut Speed> {
    let (ti, ii) = plastic_core::ops::find(p, id).with_context(|| format!("no item {id}"))?;
    match &mut p.tracks[ti].items[ii].content {
        Content::Video { speed, .. } | Content::Audio { speed, .. } => Ok(speed),
        _ => bail!("{id} has no source clock to retime"),
    }
}

/// A ramp keeps the clip's timeline length; the source it plays follows from the keys.
fn set_ramp(p: &mut Project, id: &str, keys: &[Keyframe]) -> Result<()> {
    let (ti, ii) = plastic_core::ops::find(p, id).with_context(|| format!("no item {id}"))?;
    let item = &p.tracks[ti].items[ii];
    let len = item.end - item.start;
    let (Content::Video { media, .. } | Content::Audio { media, .. }) = &item.content else {
        bail!("{id} has no source clock to retime");
    };
    let available = match p.media.get(media).map(|m| &m.kind) {
        Some(MediaKind::Video { duration, .. } | MediaKind::Audio { duration }) => Some(*duration),
        _ => None,
    };
    let (Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. }) = &mut p.tracks[ti].items[ii].content else {
        bail!("{id} has no source clock to retime");
    };
    let mut next = Speed { ramp: Some(Keys::new(keys)?), ..*speed };
    ensure!(next.mean_rate(len) > 0.0, "the ramp must play some source: its mean rate is 0");
    if speed.reverse {
        let end = speed.source_end.unwrap_or(*src_in + speed.source_offset(len));
        next.settle(Time::ZERO, len);
        next.source_end = Some(end);
        let start = end - next.source_offset(len);
        ensure!(start >= Time::ZERO, "the ramp plays {:.3}s of source but the reversed clip has {:.3}s before its end",
            next.source_offset(len).secs(), end.secs());
        *src_in = start;
    } else {
        next.settle(*src_in, len);
        if let (Some(end), Some(available)) = (next.source_end, available) {
            ensure!(end <= available, "the ramp plays to {:.3}s of the source but it is {:.3}s long; slow the ramp or shorten the clip",
                end.secs(), available.secs());
        }
    }
    *speed = next;
    Ok(())
}

/// Morph cuts that cannot render, for `verify`.
pub(crate) fn findings(p: &Project) -> Vec<crate::inspect::Finding> {
    p.tracks.iter().flat_map(|t| &t.items).filter_map(|item| {
        plastic_render::fx::retime::morph_problem(p, item).map(|message| crate::inspect::Finding {
            severity: "error",
            item: Some(item.id.clone()),
            message,
            fix: "Put morph-cut on the second clip of a jump cut from one source, with no transitionOut on the first clip.".into(),
        })
    }).collect()
}

pub(crate) fn mcp_spec() -> Value {
    crate::mcp::tool_spec("retime_media", "Set a speed ramp, a freeze frame or frame interpolation on a video or audio item.", json!({
        "item": { "type": "string", "description": "Item id" },
        "ramp": { "type": "array", "items": { "type": "object", "properties": { "time": { "type": "number" }, "value": { "type": "number" } }, "required": ["time", "value"] }, "description": "Rate keys in item seconds" },
        "freeze": { "type": "object", "properties": { "at": { "type": "number" }, "hold": { "type": "number" } }, "description": "Hold the frame at timeline second `at` for `hold` seconds" },
        "interpolation": { "type": "string", "enum": ["nearest", "blend", "flow"] }
    }), &["item"], Some(true))
}

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let input = crate::mcp_tools::Input(args);
    let project = library::resolve_arg(&crate::shellexpand_home(&input.required("project")?))?;
    let number = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).filter(|n| n.is_finite()).with_context(|| format!("{k} must be a finite number"));
    let ramp = args.get("ramp").map(|keys| {
        keys.as_array().context("ramp must be an array of {time, value}")?.iter().map(|key| {
            let time = seconds("ramp time", number(key, "time")?)?;
            let value = number(key, "value")?;
            ensure!(value >= 0.0, "ramp rates must be 0 or more");
            Ok(Keyframe { time, value: value as f32, ease: None })
        }).collect::<Result<Vec<_>>>()
    }).transpose()?;
    let freeze = args.get("freeze").map(|f| Ok::<_, anyhow::Error>((number(f, "at")?, number(f, "hold")?))).transpose()?;
    let interpolation = input.text("interpolation")?.as_deref().map(parse_interpolation).transpose()?;
    Ok(crate::mcp::text(&edit(&project, &input.required("item")?, Change { ramp, freeze, interpolation })?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::Look;

    #[test]
    fn review_failed_flow_build_leaves_project_and_history_unchanged() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-retime-edit-{}-{nonce}", std::process::id()));
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let dir = Scratch(dir);
        std::fs::create_dir(&dir.0).unwrap();
        let p: Project = serde_json::from_value(json!({
            "id":"p", "name":"p",
            "canvas":{"width":16,"height":16,"fps":30,"sample_rate":48000},
            "media":{"m":{"name":"m","path":"missing.mp4","type":"video","width":16,"height":16,"duration":"1s","has_audio":false}},
            "tracks":[{"id":"v","name":"v","kind":"video","visible":true,"muted":false,"items":[{
                "id":"clip","name":"clip","start":0,"end":"1s","type":"video","media":"m","src_in":0,
                "look":Look::default(),"speed":{"rate":0.5}
            }]}]
        })).unwrap();
        p.save_new(&dir.0).unwrap();
        let before = std::fs::read(dir.0.join("project.json")).unwrap();
        let err = edit(&dir.0, "clip", Change { interpolation: Some(Interpolation::Flow), ramp: None, freeze: None }).unwrap_err();
        assert!(format!("{err:#}").contains("missing.mp4"), "{err:#}");
        assert!(std::fs::read(dir.0.join("project.json")).unwrap() == before, "failed retime changed project.json");
        assert!(plastic_core::history::undo(&dir.0, None).is_err(), "failed retime added an undo step");
    }
}

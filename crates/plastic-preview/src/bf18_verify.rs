use anyhow::{Context as _, Result, ensure};
use plastic_core::{model::{Content, Project}, time::Time};
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Warning {
    pub(crate) message: String,
    pub(crate) item: Option<String>,
    pub(crate) at: Option<Time>,
}

pub(crate) fn auto_delivery_fps(project: &Project, dir: &Path) -> u32 {
    let media: std::collections::BTreeSet<_> = project.tracks.iter().filter(|track| track.visible)
        .flat_map(|track| &track.items).filter(|item| !item.hidden)
        .filter_map(|item| match &item.content {
            Content::Video { media, .. } => Some(media.as_str()),
            _ => None,
        }).collect();
    let highest = media.into_iter().filter_map(|id| project.media_path(dir, id))
        .filter(|path| path.is_file())
        .filter_map(|path| plastic_media::probe::probe(&path).ok()?.video.map(|video| video.avg_fps))
        .filter(|rate| rate.is_finite() && *rate > 0.0)
        .reduce(f64::max);
    card_delivery_fps(highest)
}

fn card_delivery_fps(highest: Option<f64>) -> u32 {
    highest.map_or(30, |rate| [24, 30, 60].into_iter()
        .find(|supported| f64::from(*supported) >= rate - 0.1).unwrap_or(60))
}

pub(crate) fn quick_verify(project: &Project, dir: &Path, fps: Option<u32>, span: Option<crate::video_export_range::Span>) -> Result<Vec<Warning>> {
    let cli = crate::chat::plastic_cli().context("Plastic CLI is unavailable")?;
    let scratch = crate::PreviewCache::new(true)?;
    let mut snapshot = project.clone();
    let dir = std::path::absolute(dir)?;
    for media in snapshot.media.values_mut() {
        if !media.path.as_os_str().is_empty() && media.path.is_relative() {
            media.path = dir.join(&media.path);
        }
    }
    snapshot.save(&scratch.path)?;
    let transcript = dir.join("transcript.json");
    if transcript.is_file() {
        std::fs::copy(&transcript, scratch.path.join("transcript.json")).context("snapshot the saved transcript for verification")?;
    }
    let mut command = Command::new(cli);
    command.args(["verify", "--json", "--no-retakes"]).arg(&scratch.path).stdin(Stdio::null());
    if let Some(fps) = fps {
        command.args(["--fps", &fps.to_string()]);
    }
    if let Some(span) = span {
        let duration = project.duration();
        let fps = fps.unwrap_or(project.canvas.fps);
        let frames = span.frames(duration, fps);
        ensure!(!frames.is_empty(), "Choose an export range with at least one output frame.");
        let from = Time::of_frame(frames.start, fps).secs().to_string();
        let to = Time::of_frame(frames.end, fps).min(duration).secs().to_string();
        command.args(["--from-time", &from, "--to-time", &to]);
    }
    let output = command.output().context("run Plastic verify")?;
    ensure!(output.status.success(), "Plastic verify failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    let report = serde_json::from_slice(&output.stdout).context("read Plastic verify report")?;
    warnings(project, &report)
}

fn warnings(project: &Project, report: &Value) -> Result<Vec<Warning>> {
    let rows = |key| report[key].as_array().with_context(|| format!("verify report omitted {key}"));
    let flash_times: std::collections::HashMap<_, _> = report["picture_flashes"].as_array().into_iter().flatten()
        .filter_map(|row| {
            let reason = row["reason"].as_str()?;
            let from = row["timeline_from"].as_f64()?;
            let to = row["timeline_to"].as_f64()?;
            let duration = row["duration"].as_f64()?;
            Some((format!("{reason} at {from:.3}–{to:.3}s ({duration:.3}s)"), Time::try_from_secs(from)?))
        })
        .collect();
    let mut warnings = Vec::new();
    for problem in rows("problems")?.iter().filter_map(Value::as_str) {
        warnings.push(Warning { message: problem.to_owned(), item: None, at: None });
    }
    for row in rows("findings")?.iter().chain(rows("joins")?) {
        let Some(message) = row["message"].as_str() else { continue };
        let item = row["item"].as_str();
        let start = item.and_then(|id| plastic_core::ops::find(project, id))
            .map(|(track, index)| project.tracks[track].items[index].start);
        let at = row["timeline_time"].as_f64().and_then(Time::try_from_secs)
            .or_else(|| flash_times.get(message).copied()).or(start);
        let warning = Warning { message: message.to_owned(), item: item.map(str::to_owned), at };
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }
    if let Some(errors) = report["join_check_errors"].as_object() {
        for (media, error) in errors {
            warnings.push(Warning {
                message: format!("Could not check joins for {media}: {}", error.as_str().unwrap_or("unreadable audio")),
                item: None,
                at: None,
            });
        }
    }
    warnings.sort_by_key(|warning| warning.at);
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn automatic_delivery_rate_rounds_up_like_bundle() {
        for (source, expected) in [(None, 30), (Some(23.976), 24), (Some(25.0), 30),
            (Some(30.05), 30), (Some(30.2), 60), (Some(120.0), 60)]
        {
            assert_eq!(card_delivery_fps(source), expected);
        }
    }

    #[test]
    fn verify_rows_keep_picture_flash_and_exact_join_jumps() {
        let project = serde_json::from_value(json!({
            "id":"test", "name":"Test", "canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},
            "media":{}, "tracks":[{"id":"picture","name":"Picture","kind":"video","visible":true,"muted":false,"items":[
                {"id":"flash","name":"Flash","type":"image","media":"clip","start":"1s","end":"1.1s",
                 "look":plastic_core::model::Look::default()}
            ]}]
        })).unwrap();
        let report = json!({"problems":[],
            "picture_flashes":[{"item":"flash","reason":"silent picture flash","timeline_from":0.92,"timeline_to":1.0,"duration":0.08}],
            "findings":[{"item":"flash","message":"silent picture flash at 0.920–1.000s (0.080s)"}],
            "joins":[{"item":"flash","message":"speech tail continues past cut-out","timeline_time":1.1}]});
        let verified = warnings(&project, &report).unwrap();
        assert!(verified[0].message.starts_with("silent picture flash"));
        assert_eq!(verified[0].item.as_deref(), Some("flash"));
        assert_eq!(verified[0].at, Some(Time::from_millis(920)));
        assert_eq!(verified[1].at, Some(Time::from_millis(1100)));
        assert!(warnings(&project, &json!({})).is_err());
    }
}

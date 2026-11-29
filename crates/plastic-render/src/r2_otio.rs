use super::{Cut, Edit, file_url, frame};
use anyhow::{Context, Result};
use plastic_core::model::Project;
use serde_json::{Value, json};

fn rational(value: i64, rate: u32) -> Value {
    json!({"OTIO_SCHEMA": "RationalTime.1", "rate": f64::from(rate), "value": value as f64})
}

fn range(start: i64, duration: i64, rate: u32) -> Value {
    json!({"OTIO_SCHEMA": "TimeRange.1", "duration": rational(duration, rate), "start_time": rational(start, rate)})
}

fn gap(duration: i64, rate: u32) -> Value {
    json!({"OTIO_SCHEMA": "Gap.1", "metadata": {}, "name": "", "source_range": range(0, duration, rate),
        "effects": [], "markers": [], "enabled": true})
}

fn clip(edit: &Edit, cut: &Cut) -> Value {
    let asset = &edit.assets[&cut.media];
    let fps = edit.fps;
    let start = frame(asset.clock.timecode_start, fps);
    let rate = f64::from(cut.playback_rate()) * if cut.speed.reverse { -1.0 } else { 1.0 };
    let effects: Vec<Value> = (rate != 1.0).then(|| json!({"OTIO_SCHEMA": "LinearTimeWarp.1", "metadata": {}, "name": "",
        "effect_name": "LinearTimeWarp", "time_scalar": rate})).into_iter().collect();
    let name = asset.path.file_name().map_or_else(|| asset.name.clone(), |name| name.to_string_lossy().into_owned());
    json!({
        "OTIO_SCHEMA": "Clip.2", "metadata": {}, "name": cut.name,
        "source_range": range(start + frame(cut.source_in, fps), cut.end - cut.start, fps),
        "effects": effects, "markers": [], "enabled": true,
        "media_references": {"DEFAULT_MEDIA": {
            "OTIO_SCHEMA": "ExternalReference.1", "metadata": {}, "name": name,
            "available_range": (!asset.still).then(|| range(start, frame(asset.duration, fps), fps)),
            "available_image_bounds": null, "target_url": file_url(&asset.path),
        }},
        "active_media_reference_key": "DEFAULT_MEDIA",
    })
}

/// OpenTimelineIO JSON: one track per lane, gaps between cuts, retimes as `LinearTimeWarp`.
pub(super) fn write(edit: &Edit, project: &Project) -> Result<(String, Vec<String>)> {
    let fps = edit.fps;
    let mut tracks = Vec::new();
    let mut warnings = Vec::new();
    if edit.sound.iter().flatten().any(|cut| cut.gain.is_some_and(|gain| gain != 1.0)) {
        warnings.push("OTIO cannot carry audio levels; clip volume was not exported".into());
    }
    for (kind, lanes, prefix) in [("Video", &edit.picture, "V"), ("Audio", &edit.sound, "A")] {
        for (index, lane) in lanes.iter().enumerate() {
            let mut children = Vec::new();
            let mut cursor = 0;
            for cut in lane {
                if cut.start > cursor {
                    children.push(gap(cut.start - cursor, fps));
                }
                children.push(clip(edit, cut));
                cursor = cut.end;
            }
            tracks.push(json!({"OTIO_SCHEMA": "Track.1", "metadata": {}, "name": format!("{prefix}{}", index + 1),
                "source_range": null, "effects": [], "markers": [], "enabled": true, "children": children, "kind": kind}));
        }
    }
    let markers: Vec<Value> = project.markers.iter().map(|marker| json!({"OTIO_SCHEMA": "Marker.2", "metadata": {},
        "name": marker.name, "color": "RED", "marked_range": range(frame(marker.at, fps), 0, fps), "comment": ""})).collect();
    let timeline = json!({
        "OTIO_SCHEMA": "Timeline.1", "metadata": {"plastic": {"warnings": edit.warnings.iter().chain(&warnings).collect::<Vec<_>>()}}, "name": project.name,
        "global_start_time": rational(0, fps),
        "tracks": {"OTIO_SCHEMA": "Stack.1", "metadata": {}, "name": "tracks", "source_range": null,
            "effects": [], "markers": markers, "enabled": true, "children": tracks},
    });
    Ok((serde_json::to_string_pretty(&timeline).context("serialize OTIO timeline")?, warnings))
}

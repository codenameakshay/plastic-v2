//! The canvas and viewer: item boxes, direct manipulation, crop, inline text, aspect/size/fps,
//! layouts and slots, scopes, frame snapshot, source preview session, and catalog sample pictures.
use super::*;
use axum::{
    extract::{Path as AxumPath, Query, ws::{Message, WebSocket}},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use plastic_core::color::{Lut, LutSource, LutStage};
use plastic_core::layout::{Preset, Slot, Zoom};
use plastic_core::model::{Canvas, Content, Crop, Gain, Item, Look, MediaKind, Speed, TextAlign, TextStyle, Track, TrackKind};
use plastic_core::preview_rate::PreviewRate;
use plastic_core::stabilize::StabilizeModel;
use plastic_core::time::Time;
use plastic_media::video::VideoSource;
use plastic_render::export::scopes::{EXPORT_SCOPE, ScopeKind, png_rgba};
use plastic_render::gpu::{Compositor, DrawLayer, Pixels};
use plastic_render::text::{TextPaintOptions, TextPainter};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use tokio::sync::{Notify, mpsc as async_mpsc};

const FPS_OPTIONS: [u32; 6] = [24, 25, 30, 48, 50, 60];
const SOURCE_SIZE: (u32, u32) = (640, 360);
const SOURCE_FPS: u32 = 24;
const SAMPLE_W: u32 = 384;
const SAMPLE_H: u32 = 216;
const MIN_CANVAS_SIDE: u32 = 64;
const MAX_CANVAS_SIDE: u32 = 7680;

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    if !method.starts_with("viewer.") && !method.starts_with("edit.viewer.") {
        return None;
    }
    Some(dispatch(remote, method, params))
}

fn dispatch(remote: &Arc<Remote>, method: &str, params: &Value) -> Result<Value> {
    let session = || remote.session(control::text(params, "project")?);
    match method {
        "viewer.info" => {
            let s = session()?;
            let (project, _) = s.project();
            let raster = u6d_aspect::raster(&project.canvas);
            read_quality();
            let aspects: Vec<_> = u6d_aspect::ASPECTS.iter()
                .map(|&(label, width, height)| json!({"label": label, "width": width, "height": height}))
                .collect();
            let qualities: Vec<_> = preview_quality::ALL.iter()
                .map(|&(percent, label)| json!({"percent": percent, "label": label}))
                .collect();
            let rates: Vec<_> = PreviewRate::ALL.iter()
                .map(|r| json!({"rate": r.multiplier(), "label": r.label()}))
                .collect();
            let crop_aspects: Vec<_> = u6d_crop::CHOICES.iter()
                .map(|&(label, aspect)| json!({
                    "id": crop_aspect_id(label),
                    "label": label,
                    "ratio": match aspect {
                        u6d_crop::Aspect::Fixed(r) => json!(r),
                        _ => Value::Null,
                    },
                }))
                .collect();
            Ok(json!({
                "canvas": {
                    "width": project.canvas.width,
                    "height": project.canvas.height,
                    "fps": project.canvas.fps,
                    "aspect": u6d_aspect::label(&project.canvas),
                    "raster": [raster.0, raster.1],
                },
                "aspects": aspects,
                "fps_options": FPS_OPTIONS,
                "quality": preview_quality::percent(),
                "qualities": qualities,
                "rates": rates,
                "reverse_most": pro_transport::MAX_REVERSE,
                "source_speeds": source_preview::SPEEDS,
                "scale": canvas::SCALE,
                "snap": canvas::SNAP,
                "zooms": pro_viewer::ZOOMS.iter().filter_map(|&(_, zoom)| zoom).collect::<Vec<f32>>(),
                "meters": {
                    "floor": pro_meters::FLOOR_DB, "fall": pro_meters::DECAY_DB_PER_S, "hold": pro_meters::HOLD_S,
                    "warn": pro_meters::WARN_DB, "hot": pro_meters::HOT_DB, "ticks": pro_meters::TICKS,
                },
                "crop_aspects": crop_aspects,
                "has_stabilized": bf22_stabilize::has_stabilized(&project),
                "frame_count": frame_count(&project),
            }))
        }
        "viewer.boxes" => {
            let s = session()?;
            let (project, _) = s.project();
            let frame = params["frame"].as_u64().unwrap_or(0);
            let project = drafted(&project, &params["draft"], frame).map_or(project, Arc::new);
            let raster = u6d_aspect::raster(&project.canvas);
            let at = Time::of_frame(frame, project.canvas.fps);
            let mut painters = canvas::Painters::new();
            let placed = canvas::placed(&project, frame, &mut painters);
            let items: Vec<Value> = placed.into_iter().filter_map(|p| {
                let (row, col) = ops::find(&project, &p.id)?;
                let track = &project.tracks[row];
                let item = &track.items[col];
                let shown = keyed_edit::shown_item(item, at);
                let look = panels::look_of(&shown);
                let rotation = look.map_or(0.0, |l| l.transform.rotation);
                let flip_x = look.is_some_and(|l| l.transform.flip_x);
                let scale = look.map_or(1.0, |l| l.transform.scale);
                let tx = look.map_or(0.0, |l| l.transform.x);
                let ty = look.map_or(0.0, |l| l.transform.y);
                let opacity = look.map_or(1.0, |l| l.opacity);
                let crop = look.map(|l| l.crop).unwrap_or_default();
                // Scaling and turning leave this point where it is.
                let anchor = look.and_then(|l| l.anchor).unwrap_or_default();
                let pivot = p.axes.to_picture((anchor.x * p.full.w, anchor.y * p.full.h));
                let has_grade = look.is_some_and(|l| l.grade.is_some() || !l.color.is_empty());
                let animated: Vec<String> = look.map(|l| {
                    l.keyframes.iter()
                        .filter(|k| !k.keyframes.is_empty())
                        .filter_map(|k| serde_json::to_value(k.property).ok()?.as_str().map(str::to_owned))
                        .collect()
                }).unwrap_or_default();
                let (kind, value_text) = match &item.content {
                    Content::Video { .. } => ("video", None),
                    Content::Image { .. } => ("image", None),
                    Content::Code { .. } => ("code", None),
                    Content::Text { text, .. } => ("text", Some(text.clone())),
                    Content::Caption { text, .. } => ("caption", Some(text.clone())),
                    _ => ("other", None),
                };
                Some(json!({
                    "id": p.id,
                    "kind": kind,
                    "name": item.name,
                    "track": track.id,
                    "locked": track.locked,
                    "text": p.text,
                    "movable": p.movable && !track.locked,
                    "font": p.font,
                    "full": {"cx": p.full.cx, "cy": p.full.cy, "w": p.full.w, "h": p.full.h},
                    "rect": {"cx": p.rect.cx, "cy": p.rect.cy, "w": p.rect.w, "h": p.rect.h},
                    "pivot": [p.full.cx + pivot.0, p.full.cy + pivot.1],
                    // Where the clip's own right and down point in the picture.
                    "axes": [p.axes.to_picture((1.0, 0.0)), p.axes.to_picture((0.0, 1.0))],
                    "transform": {"x": tx, "y": ty, "scale": scale, "rotation": rotation, "flip_x": flip_x},
                    "opacity": opacity,
                    "crop": crop,
                    "has_grade": has_grade,
                    "animated": animated,
                    "value_text": value_text,
                    "start": item.start.0,
                    "end": item.end.0,
                }))
            }).collect();
            Ok(json!({
                "raster": [raster.0, raster.1],
                "frame": frame,
                "items": items,
                // The clip that the colour workspace picks when none is selected.
                "top_video": pro_workspace::top_video_at(&project, at),
            }))
        }
        "viewer.crop_preview" => {
            let s = session()?;
            let (project, _) = s.project();
            let frame = params["frame"].as_u64().unwrap_or(0);
            let id = control::text(params, "item")?;
            let (row, col) = ops::find(&project, id).context("That clip is no longer on the timeline.")?;
            let item = &project.tracks[row].items[col];
            let at = Time::of_frame(frame, project.canvas.fps);
            let shown = keyed_edit::shown_item(item, at);
            let look = panels::look_of(&shown).context("This clip cannot be cropped.")?;
            let source_ratio = params["source_ratio"].as_f64().filter(|r| r.is_finite() && *r > 0.01 && *r < 100.0)
                .unwrap_or_else(|| f64::from(project.canvas.width) / f64::from(project.canvas.height.max(1))) as f32;
            let baseline: Crop = if !params["baseline"].is_null() {
                serde_json::from_value(params["baseline"].clone()).context("Read crop baseline")?
            } else {
                look.crop
            };
            let aspect = parse_crop_aspect(params["aspect"].as_str().unwrap_or("free"))?;
            let mut crop_session = u6d_crop::Session::new(item.clone(), baseline, source_ratio);
            crop_session.choose(aspect);
            if let (Some(edge), Some(delta)) = (params["edge"].as_u64(), params["delta"].as_f64()) {
                anyhow::ensure!(edge <= 3, "Invalid crop edge.");
                let start = crop_session.crop;
                crop_session.drag(start, edge as usize, delta as f32);
            }
            let op = keyed_edit::keyed_op(&project, crop_session.draft(), at);
            Ok(json!({"crop": crop_session.crop, "op": op}))
        }
        // Retry after a failed frame: the renderer gets the project again and drops what it kept.
        "viewer.redraw" => {
            player::redraw_all();
            Ok(json!({}))
        }
        "viewer.quality_set" => {
            let percent = params["percent"].as_u64().context("percent is missing")? as u32;
            read_quality();
            let changed = preview_quality::set(percent)?;
            if changed { player::redraw_all(); }
            Ok(json!({"percent": preview_quality::percent(), "changed": changed}))
        }
        "viewer.error_info" => {
            let s = session()?;
            let (project, _) = s.project();
            let frame = params["frame"].as_u64().unwrap_or(0);
            let detail = params["detail"].as_str().unwrap_or("");
            let stale = bf22_stabilize::stale_source(&project, &s.dir, detail)
                .map(|(_, model)| json!({"model": match model {
                    StabilizeModel::Perspective => "perspective",
                    StabilizeModel::Similarity => "similarity",
                }}));
            let failed = if stale.is_none() {
                canvas::failed_clip(&project, &s.dir, frame, detail).map(|id| {
                    let name = ops::find(&project, &id).map(|(r, c)| project.tracks[r].items[c].name.clone()).unwrap_or_else(|| id.clone());
                    json!({"id": id, "name": name})
                })
            } else {
                None
            };
            Ok(json!({"failed_clip": failed, "stale_stabilization": stale}))
        }
        "viewer.restabilize" => {
            let s = session()?;
            let (project, _) = s.project();
            let detail = params["detail"].as_str().unwrap_or("");
            let (source, model) = if let Some(pair) = bf22_stabilize::stale_source(&project, &s.dir, detail) {
                pair
            } else {
                let item_id = control::text(params, "item")?;
                let (r, c) = ops::find(&project, item_id).context("That clip is no longer on the timeline.")?;
                let item = &project.tracks[r].items[c];
                let source = bf22_stabilize::source_of(&project, &s.dir, item)
                    .context("This clip has no video source to stabilize.")?;
                let model = bf22_stabilize::settings_of(item)
                    .map_or(StabilizeModel::Similarity, |st| st.model);
                (source, model)
            };
            let dir = s.dir.clone();
            jobs::start(remote, "stabilize", "Re-stabilizing footage", Some(&s), move |handle| {
                player::analyse(&dir, &source, model, false, &handle.cancel, |done, total| {
                    let frac = (total > 0).then(|| done as f64 / total as f64);
                    handle.progress(frac, &format!("Analysing frame {done} of {total}"));
                })?;
                Ok(json!({"stabilized": true}))
            })
        }
        "viewer.layouts" => {
            let s = session()?;
            let (project, _) = s.project();
            let presets: Vec<Value> = Preset::OPTIONS.iter().filter_map(|&(preset, label)| {
                let id = serde_json::to_value(preset).ok()?.as_str()?.to_owned();
                let slots: Vec<Value> = (0..8).map_while(|i| preset.slot(i)).map(|Slot(r)| json!(r)).collect();
                Some(json!({"id": id, "label": label, "slots": slots}))
            }).collect();
            let tracks: Vec<Value> = project.tracks.iter()
                .filter(|t| t.kind == TrackKind::Video)
                .map(|t| json!({"id": t.id, "name": t.name, "generated": f4_layouts::generated_source(t)}))
                .collect();
            let windows: Vec<Value> = project.tracks.iter()
                .filter(|t| t.kind == TrackKind::Layout)
                .flat_map(|t| t.items.iter().filter_map(move |item| match &item.content {
                    Content::LayoutSwitch { preset, slots } => {
                        let preset_id = serde_json::to_value(preset).ok()?.as_str()?.to_owned();
                        Some(json!({
                            "id": item.id, "kind": "switch", "name": item.name, "preset": preset_id,
                            "start": item.start.0, "end": item.end.0, "slots": slots, "locked": t.locked,
                        }))
                    }
                    Content::LayoutZoom { zoom } => Some(json!({
                        "id": item.id, "kind": "zoom", "name": item.name,
                        "start": item.start.0, "end": item.end.0, "zoom": zoom, "locked": t.locked,
                    })),
                    _ => None,
                }))
                .collect();
            let zoom_default = Zoom::default();
            let selected_item = params["item"].as_str().and_then(|id| {
                windows.iter().find(|w| w["id"].as_str() == Some(id)).cloned()
            });
            Ok(json!({
                "presets": presets,
                "tracks": tracks,
                "windows": windows,
                "current": selected_item,
                "zoom_defaults": zoom_default,
            }))
        }
        "viewer.source_info" => {
            let s = session()?;
            let (project, _) = s.project();
            let media_id = control::text(params, "media")?;
            let media = project.media.get(media_id).context("That media item is no longer in the project.")?;
            let (kind, duration, width, height, has_audio) = match &media.kind {
                MediaKind::Video { duration, width, height, has_audio } => ("video", Some(*duration), Some(*width), Some(*height), *has_audio),
                MediaKind::Audio { duration } => ("audio", Some(*duration), None, None, true),
                MediaKind::Image { width, height } => ("image", None, Some(*width), Some(*height), false),
                MediaKind::Code { width, height, .. } => ("code", None, Some(*width), Some(*height), false),
            };
            let exists = project.media_path(&s.dir, media_id).is_some_and(|p| p.is_file());
            Ok(json!({
                "id": media_id,
                "name": media.name,
                "kind": kind,
                "exists": exists,
                "duration": duration.map(|d| d.0),
                "duration_secs": duration.map(Time::secs),
                "width": width,
                "height": height,
                "has_audio": has_audio,
                "speeds": source_preview::SPEEDS,
                "fps": SOURCE_FPS,
                "stream_url": format!("/v1/projects/{}/media/{media_id}/file", s.id),
            }))
        }
        "edit.viewer.canvas" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let aspect = params["aspect"].as_str().map(str::to_owned);
            let width = params["width"].as_u64();
            let height = params["height"].as_u64();
            let fps = params["fps"].as_u64();
            s.change(remote, op_id, "Change canvas (iPhone)", move |current| {
                let mut next = if let Some(ref label) = aspect {
                    u6d_aspect::change(current, label).unwrap_or_else(|| current.clone())
                } else {
                    current.clone()
                };
                if aspect.is_some() {
                    anyhow::ensure!(
                        u6d_aspect::ASPECTS.iter().any(|&(name, _, _)| Some(name) == aspect.as_deref()),
                        "Choose a supported aspect ratio."
                    );
                }
                if let Some(w) = width {
                    let w = validate_canvas_side(w, "width")?;
                    next.canvas.width = w;
                }
                if let Some(h) = height {
                    let h = validate_canvas_side(h, "height")?;
                    next.canvas.height = h;
                }
                if let Some(f) = fps {
                    let f = u32::try_from(f).ok()
                        .filter(|f| FPS_OPTIONS.contains(f))
                        .context("Choose 24, 25, 30, 48, 50 or 60 fps.")?;
                    next.canvas.fps = f;
                }
                let problems = next.problems();
                anyhow::ensure!(problems.is_empty(), "{}", problems.join("; "));
                Ok((next, None))
            })
        }
        "edit.viewer.transform" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let item_id = control::text(params, "item")?.to_owned();
            let frame = params["frame"].as_u64().unwrap_or(0);
            let set = params["set"].clone();
            anyhow::ensure!(set.is_object(), "Transform update must be an object.");
            validate_transform_patch(&set)?;
            s.change(remote, op_id, "Transform (iPhone)", move |current| {
                let (row, col) = ops::find(current, &item_id).context("That clip is no longer on the timeline.")?;
                anyhow::ensure!(!current.tracks[row].locked, "Unlock the track before moving this clip.");
                let item = &current.tracks[row].items[col];
                let at = Time::of_frame(frame, current.canvas.fps);
                ensure_animated_playhead_ok(item, at, &set)?;
                let op = keyed_edit::keyed_op(current, Op::Patch { item: item_id.clone(), set: set.clone() }, at);
                let state = prepare_project_edit(current, &op)?;
                Ok((state.project, Some(item_id.clone())))
            })
        }
        "edit.viewer.crop" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let item_id = control::text(params, "item")?.to_owned();
            let frame = params["frame"].as_u64().unwrap_or(0);
            let crop: Crop = serde_json::from_value(params["crop"].clone()).context("Read crop values")?;
            validate_crop(crop)?;
            let was: Option<Crop> = serde_json::from_value(params["was"].clone()).context("Read the crop from before")?;
            s.change(remote, op_id, "Crop (iPhone)", move |current| {
                let (row, col) = ops::find(current, &item_id).context("That clip is no longer on the timeline.")?;
                anyhow::ensure!(!current.tracks[row].locked, "Unlock the track before cropping this clip.");
                let item = &current.tracks[row].items[col];
                let at = Time::of_frame(frame, current.canvas.fps);
                let shown = keyed_edit::shown_item(item, at);
                let before = panels::look_of(&shown).context("This clip cannot be cropped.")?.crop;
                anyhow::ensure!(was.is_none_or(|was| same_crop(was, before)), "This crop changed while you were editing it. Open Crop again.");
                // On an animated crop, saving the same values would add a keyframe.
                if same_crop(before, crop) { return Ok((current.clone(), Some(item_id.clone()))); }
                let set = json!({"look": {"crop": crop}});
                ensure_animated_playhead_ok(item, at, &set)?;
                let op = keyed_edit::keyed_op(current, Op::Patch { item: item_id.clone(), set }, at);
                let state = prepare_project_edit(current, &op)?;
                Ok((state.project, Some(item_id.clone())))
            })
        }
        "edit.viewer.text" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let item_id = control::text(params, "item")?.to_owned();
            let text = params["text"].as_str().context("text is missing")?.to_owned();
            anyhow::ensure!(!text.trim().is_empty(), "Text cannot be empty.");
            anyhow::ensure!(text.len() <= 10_000, "Shorten the text.");
            let was = params["was"].as_str().map(str::to_owned);
            s.change(remote, op_id, "Edit text (iPhone)", move |current| {
                let (row, col) = ops::find(current, &item_id).context("That item is no longer on the timeline.")?;
                anyhow::ensure!(!current.tracks[row].locked, "Unlock the track before editing this text.");
                let item = &current.tracks[row].items[col];
                let (Content::Text { text: now, .. } | Content::Caption { text: now, .. }) = &item.content else {
                    anyhow::bail!("This item does not hold editable text.");
                };
                anyhow::ensure!(was.as_ref().is_none_or(|was| was == now), "This text changed while you were editing it. Open it again.");
                let set = canvas::text_patch(item, &text).context("This item does not hold editable text.")?;
                let op = Op::Patch { item: item_id.clone(), set };
                let state = prepare_project_edit(current, &op)?;
                Ok((state.project, Some(item_id.clone())))
            })
        }
        "edit.viewer.remove_item" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let item_id = control::text(params, "item")?.to_owned();
            s.change(remote, op_id, "Remove failed clip (iPhone)", move |current| {
                let (row, _) = ops::find(current, &item_id).context("That clip is no longer on the timeline.")?;
                anyhow::ensure!(!current.tracks[row].locked, "Unlock the track before removing this clip.");
                let state = prepare_project_edit(current, &Op::Delete { item: item_id.clone() })?;
                Ok((state.project, None))
            })
        }
        "edit.viewer.layout_slot" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let item_id = control::text(params, "item")?.to_owned();
            let index = params["index"].as_u64().context("index is missing")? as usize;
            let track = params["track"].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
            s.change(remote, op_id, "Update layout slot (iPhone)", move |current| {
                let Some(op) = layout_slots::bind_slot(current, &item_id, index, track.as_deref()) else {
                    return Ok((current.clone(), Some(item_id.clone())));
                };
                let state = prepare_project_edit(current, &op)?;
                Ok((state.project, Some(item_id.clone())))
            })
        }
        "edit.viewer.layout_field" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let item_id = control::text(params, "item")?.to_owned();
            let field_name = control::text(params, "field")?;
            let value_text = match &params["value"] {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => anyhow::bail!("Enter a number for {field_name}."),
            };
            let field = match field_name {
                "start" => panels::LayoutField::Start,
                "end" => panels::LayoutField::End,
                "zoom" | "amount" => panels::LayoutField::Amount,
                "ease" => panels::LayoutField::Ease,
                _ => anyhow::bail!("Unknown layout field \"{field_name}\"."),
            };
            let set = field.patch(&value_text)?;
            s.change(remote, op_id, "Edit layout (iPhone)", move |current| {
                let (row, col) = ops::find(current, &item_id).context("That layout window is no longer on the timeline.")?;
                anyhow::ensure!(!current.tracks[row].locked, "Unlock the Layout track first.");
                let item = &current.tracks[row].items[col];
                if let Some(zoom) = set.get("zoom")
                    && let Some(scale) = zoom.get("scale").and_then(Value::as_f64)
                {
                    anyhow::ensure!(scale > 0.0 && scale <= 1e5, "Zoom must be above 0%.");
                }
                if matches!(field, panels::LayoutField::End) {
                    let end: Time = serde_json::from_value(set["end"].clone())?;
                    anyhow::ensure!(end > item.start, "End must be after start.");
                }
                if matches!(field, panels::LayoutField::Start) {
                    let start: Time = serde_json::from_value(set["start"].clone())?;
                    anyhow::ensure!(start < item.end, "Start must be before end.");
                }
                let op = Op::Patch { item: item_id.clone(), set: set.clone() };
                let state = prepare_project_edit(current, &op)?;
                Ok((state.project, Some(item_id.clone())))
            })
        }
        "edit.viewer.source_edit" => {
            let s = session()?;
            let op_id = control::text(params, "op")?;
            let media_id = control::text(params, "media")?.to_owned();
            let mode = control::text(params, "mode")?.to_owned();
            anyhow::ensure!(matches!(mode.as_str(), "insert" | "overwrite" | "append"), "Choose insert, overwrite or append.");
            let in_mark = params["in_flicks"].as_i64().map(|v| Time(v.max(0)));
            let out_mark = params["out_flicks"].as_i64().map(|v| Time(v.max(0)));
            let at = Time(params["at"].as_i64().unwrap_or(0).max(0));
            let selected_id = params["selected"].as_str().map(str::to_owned);
            s.change(remote, op_id, "Edit from source (iPhone)", move |current| {
                let media = current.media.get(&media_id).context("That media item is no longer in the project.")?;
                let duration = match &media.kind {
                    MediaKind::Video { duration, .. } | MediaKind::Audio { duration } => *duration,
                    _ => anyhow::bail!("Source edits support video and audio clips."),
                };
                let min = Time::of_frame(1, current.canvas.fps);
                let (from, to) = pro_source_edit::source_range((in_mark, out_mark), duration, min)
                    .context("Source range is empty. Set In before Out.")?;
                let item = pro_source_edit::clip_item(&media_id, media, from, to)
                    .context("This media type cannot be edited from the source viewer.")?;
                let kind = item.content.track_kind();
                let selected_row = selected_id.as_deref().and_then(|id| ops::find(current, id)).map(|(r, _)| r);
                let ops = match pro_source_edit::target_track(current, selected_row, kind) {
                    Some(row) => {
                        let track = &current.tracks[row];
                        anyhow::ensure!(!track.locked, "Track {} is locked.", track.name);
                        let place_at = if mode == "append" { pro_source_edit::track_end(current, &track.id) } else { at };
                        if mode == "overwrite" {
                            pro_source_edit::overwrite_ops(current, &track.id, place_at, &item)?
                        } else {
                            pro_source_edit::insert_ops(current, &track.id, place_at, &item)?
                        }
                    }
                    None => {
                        let stem = if kind == TrackKind::Audio { "audio" } else { "video" };
                        let id = (1..).map(|n| format!("{stem}-{n}"))
                            .find(|id| !current.tracks.iter().any(|t| &t.id == id)).expect("free track id");
                        let place_at = if mode == "append" { Time::ZERO } else { at };
                        vec![
                            Op::AddTrack { id: id.clone(), name: stem.into(), kind, index: usize::MAX },
                            Op::Insert { track: id, item: Box::new(pro_source_edit::placed(&item, place_at)) },
                        ]
                    }
                };
                let state = prepare_project_edit(current, &Op::Batch { ops })?;
                Ok((state.project, state.selected))
            })
        }
        _ => anyhow::bail!("This Mac does not know \"{method}\"."),
    }
}

/// The Mac window keeps this setting in a file, so another process may have changed it.
pub(super) fn read_quality() {
    let before = preview_quality::percent();
    preview_quality::load();
    if preview_quality::percent() != before { player::redraw_all(); }
}

fn layout_preset(id: &str) -> Option<Preset> {
    Preset::OPTIONS.iter().map(|&(preset, _)| preset).find(|preset| json!(preset) == id)
}

/// The project with the phone's unfinished edit, as its player shows it. None without one, or when it does not apply.
fn drafted(project: &Project, draft: &Value, frame: u64) -> Option<Project> {
    let op = if let Some(id) = draft["item"].as_str() {
        let (row, column) = ops::find(project, id)?;
        Op::Patch { item: id.to_owned(), set: canvas::text_draft(&project.tracks[row].items[column], draft["text"].as_str()?)? }
    } else {
        let mut ops: Vec<Op> = serde_json::from_value(draft["ops"].clone()).ok()?;
        if ops.len() == 1 { ops.remove(0) } else { Op::Batch { ops } }
    };
    let op = keyed_edit::keyed_op(project, op, Time::of_frame(frame, project.canvas.fps));
    Some(prepare_project_edit(project, &op).ok()?.project)
}

// MARK: Validation helpers

fn same_crop(a: Crop, b: Crop) -> bool {
    [(a.left, b.left), (a.top, b.top), (a.right, b.right), (a.bottom, b.bottom)].iter().all(|(a, b)| (a - b).abs() < 0.001)
}

fn validate_canvas_side(value: u64, label: &str) -> Result<u32> {
    let side = u32::try_from(value).ok()
        .filter(|&v| (MIN_CANVAS_SIDE..=MAX_CANVAS_SIDE).contains(&v) && v % 2 == 0)
        .with_context(|| format!("Canvas {label} must be an even number between {MIN_CANVAS_SIDE} and {MAX_CANVAS_SIDE}."))?;
    Ok(side)
}

fn validate_crop(crop: Crop) -> Result<()> {
    for (name, v) in [("left", crop.left), ("top", crop.top), ("right", crop.right), ("bottom", crop.bottom)] {
        anyhow::ensure!(v.is_finite() && (0.0..=99.0).contains(&v), "Crop {name} must be between 0 and 99.");
    }
    anyhow::ensure!(crop.left + crop.right <= 99.0, "Horizontal crop leaves less than 1% visible.");
    anyhow::ensure!(crop.top + crop.bottom <= 99.0, "Vertical crop leaves less than 1% visible.");
    Ok(())
}

fn validate_transform_patch(set: &Value) -> Result<()> {
    if let Some(t) = set.pointer("/look/transform").and_then(Value::as_object) {
        if let Some(s) = t.get("scale").and_then(Value::as_f64) {
            anyhow::ensure!(s.is_finite() && (f64::from(canvas::SCALE[0]) - 1e-6..=f64::from(canvas::SCALE[1])).contains(&s), "Scale must be between 5% and 1000%.");
        }
        if let Some(r) = t.get("rotation").and_then(Value::as_f64) {
            anyhow::ensure!(r.is_finite() && (-3600.0..=3600.0).contains(&r), "Rotation is out of range.");
        }
        for axis in ["x", "y"] {
            if let Some(v) = t.get(axis).and_then(Value::as_f64) {
                anyhow::ensure!(v.is_finite() && (-20000.0..=20000.0).contains(&v), "Position {axis} is out of range.");
            }
        }
    }
    if let Some(op) = set.pointer("/look/opacity").and_then(Value::as_f64) {
        anyhow::ensure!(op.is_finite() && (0.0..=1.0).contains(&op), "Opacity must be between 0% and 100%.");
    }
    Ok(())
}

fn ensure_animated_playhead_ok(item: &Item, at: Time, set: &Value) -> Result<()> {
    let outside = at < item.start || at >= item.end;
    if !outside { return Ok(()); }
    let Some(look) = panels::look_of(item) else { return Ok(()) };
    let touches_animated = |path: &str| {
        let parts: Vec<&str> = path.split('/').collect();
        set.pointer(&format!("/{path}")).is_some() && keyed_edit::animated_at(item, &parts).is_some()
    };
    let paths = [
        "look/transform/x", "look/transform/y", "look/transform/scale", "look/transform/rotation",
        "look/opacity", "look/crop/left", "look/crop/top", "look/crop/right", "look/crop/bottom",
    ];
    let has_keys = !look.keyframes.is_empty();
    if has_keys && paths.iter().any(|p| touches_animated(p)) {
        anyhow::bail!(keyed_edit::OUTSIDE);
    }
    Ok(())
}

fn crop_aspect_id(label: &str) -> String {
    label.to_lowercase().replace(':', "-")
}

fn parse_crop_aspect(id: &str) -> Result<u6d_crop::Aspect> {
    u6d_crop::CHOICES.iter()
        .find(|&(label, _)| crop_aspect_id(label) == id || label.eq_ignore_ascii_case(id))
        .map(|&(_, aspect)| aspect)
        .context("Choose a supported crop aspect ratio.")
}

// MARK: Frame, scope, and sample rendering routes

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new()
        .route("/v1/projects/{id}/frame", get(get_frame))
        .route("/v1/projects/{id}/scope", get(get_scope))
        .route("/v1/projects/{id}/samples/title/{preset}", get(get_title_sample))
        .route("/v1/fonts/sample/{family}", get(get_font_sample))
        .route("/v1/projects/{id}/samples/transition/{preset}", get(get_transition_sample))
        .route("/v1/projects/{id}/samples/look/{look}", get(get_look_sample))
        .route("/v1/projects/{id}/samples/effect/{kind}", get(get_effect_sample))
        .route("/v1/projects/{id}/samples/layout/{preset}", get(get_layout_sample))
        .route("/v1/source", get(source_upgrade))
}

fn http_err(status: StatusCode, msg: &str) -> axum::response::Response {
    (status, axum::Json(json!({"error": msg}))).into_response()
}

fn render_frame_rgba(
    project: &Project, dir: &std::path::Path, frame: u64, width: u32, height: u32,
    compare: Option<&str>, compare_item: Option<&str>,
) -> Result<Vec<u8>> {
    let total = frame_count(project);
    let clamped = frame.min(total.saturating_sub(1));
    let effective = match compare {
        Some("grade") => compare_item.and_then(|id| u1_inspector_preview::without_grade(project, id))
            .unwrap_or_else(|| project.clone()),
        Some("stabilize") => bf22_stabilize::without_stabilize(project)
            .unwrap_or_else(|| project.clone()),
        _ => project.clone(),
    };
    let has_graphics = plastic_core::plan::plan_frame(&effective, clamped).iter()
        .any(|layer| matches!(layer.source, plastic_core::plan::Source::Code { .. }));
    let mut renderer = Frames::new(Arc::new(effective), dir, width, height)?;
    if has_graphics {
        let _ = renderer.use_preview_code_renderer(&repo_root(), PreviewCache::new(false)?.path.clone());
    }
    Ok(renderer.render(clamped)?.to_vec())
}

/// The picture the phone shows, or a fresh one when it asks for something else. While playing, a picture at
/// most `reach` frames away will do.
fn shown_rgba(
    session: &session::Session, project: &Project, frame: u64, reach: u64, draft: bool, compare: Option<&str>,
    item: Option<&str>,
) -> Result<((u32, u32), Vec<u8>)> {
    if let Some(shown) = session.kept_rgba(frame, reach, draft, compare.map(|mode| (mode, item))) { return Ok(shown); }
    let size = u6d_aspect::raster(&project.canvas);
    Ok((size, render_frame_rgba(project, &session.dir, frame, size.0, size.1, compare, item)?))
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)?;
    Ok(out)
}

#[derive(serde::Deserialize)]
struct FrameQuery {
    #[serde(default)]
    frame: u64,
    compare: Option<String>,
    item: Option<String>,
}

async fn get_frame(
    State(remote): State<Arc<Remote>>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<FrameQuery>,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Ok(session) = remote.session(&project_id) else {
            return http_err(StatusCode::NOT_FOUND, "Project not found.");
        };
        let (project, _) = session.project();
        if frame_count(&project) == 0 {
            return http_err(StatusCode::UNPROCESSABLE_ENTITY, "This project is empty.");
        }
        let ((w, h), rgba) = match shown_rgba(&session, &project, query.frame, 0, false, query.compare.as_deref(), query.item.as_deref()) {
            Ok(shown) => shown,
            Err(e) => return http_err(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")),
        };
        let png = match encode_png(&rgba, w, h) {
            Ok(bytes) => bytes,
            Err(e) => return http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        };
        (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/png".to_owned()),
                (header::CACHE_CONTROL, "no-store".into()),
                (header::CONTENT_DISPOSITION, format!("inline; filename=\"frame-{}.png\"", query.frame)),
            ],
            png,
        ).into_response()
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not render frame."))
}

#[derive(serde::Deserialize)]
struct ScopeQuery {
    /// The phone is showing an unfinished edit.
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    frame: u64,
    #[serde(default = "default_scope")]
    kind: String,
    compare: Option<String>,
    item: Option<String>,
}

fn default_scope() -> String { "waveform".into() }

async fn get_scope(
    State(remote): State<Arc<Remote>>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<ScopeQuery>,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Ok(kind) = ScopeKind::parse(&query.kind) else {
            return http_err(StatusCode::BAD_REQUEST, "Choose waveform, parade, vectorscope or histogram.");
        };
        let Ok(session) = remote.session(&project_id) else {
            return http_err(StatusCode::NOT_FOUND, "Project not found.");
        };
        let (project, _) = session.project();
        if frame_count(&project) == 0 {
            return http_err(StatusCode::UNPROCESSABLE_ENTITY, "This project is empty.");
        }
        // The player keeps three pictures a second.
        let reach = u64::from(project.canvas.fps / 3).max(1);
        let ((w, h), rgba) = match shown_rgba(&session, &project, query.frame, reach, query.draft, query.compare.as_deref(), query.item.as_deref()) {
            Ok(shown) => shown,
            Err(e) => return http_err(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")),
        };
        let plotted = match png_rgba(kind, &rgba, w, h) {
            Ok(px) => with_guides(kind, px),
            Err(e) => return http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        };
        let (sw, sh) = EXPORT_SCOPE;
        let png = match encode_png(&plotted, sw as u32, sh as u32) {
            Ok(bytes) => bytes,
            Err(e) => return http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        };
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")],
            png,
        ).into_response()
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not render scope."))
}

/// The window's lines and hue targets under the plot, so a level can be read off.
fn with_guides(kind: ScopeKind, mut plot: Vec<u8>) -> Vec<u8> {
    let (width, height) = EXPORT_SCOPE;
    let mut mark = |x: usize, y: usize, grey: u8| if x < width && y < height {
        for value in &mut plot[(y * width + x) * 4..][..3] { *value = (*value).max(grey); }
    };
    let (rows, columns) = inspector_control::scope_lines(kind);
    for at in rows { for x in 0..width { mark(x, (at * height as f32) as usize, 0x35); } }
    for at in columns { for y in 0..height { mark((at * width as f32) as usize, y, 0x35); } }
    if kind == ScopeKind::Vectorscope {
        for (_, [r, g, b]) in inspector_control::HUES {
            let (x, y) = plastic_render::export::scopes::vector_position(*r, *b, plastic_render::export::scopes::scope_luma(*r, *g, *b));
            let (x, y) = ((x * width as f32) as usize, (y * height as f32) as usize);
            for step in 0..9 {
                for (dx, dy) in [(step, 0), (step, 8), (0, step), (8, step)] { mark((x + dx).wrapping_sub(4), (y + dy).wrapping_sub(4), 0x90); }
            }
        }
    }
    plot
}

fn png_cached(bytes: Vec<u8>) -> axum::response::Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "private, max-age=86400")],
        bytes,
    ).into_response()
}

async fn get_title_sample(
    AxumPath((_project_id, preset_name)): AxumPath<(String, String)>,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Some(preset) = browser::TITLES.iter().find(|p| p.name == preset_name) else {
            return http_err(StatusCode::NOT_FOUND, "Unknown title preset.");
        };
        let mut canvas_img = image::RgbaImage::from_pixel(SAMPLE_W, SAMPLE_H, image::Rgba([0x17, 0x19, 0x23, 0xff]));
        let style = TextStyle {
            font_family: preset.family.into(),
            font_size: preset.size,
            font_weight: preset.weight,
            align: TextAlign::Center,
            italic: preset.family == "Georgia",
            background_color: preset.background.map(str::to_owned),
            background_padding: preset.background.map(|_| 14.0),
            ..TextStyle::default()
        };
        let mut painter = TextPainter::new();
        let raster = painter.paint(preset.text, &style, SAMPLE_W, SAMPLE_H, TextPaintOptions {
            chars: None, box_radius: 0.0, blur: 0.0, border_progress: None, letters: None,
        });
        let design = SAMPLE_H as f32 / 1080.0;
        let cx = SAMPLE_W as i64 / 2;
        let cy = (SAMPLE_H as f32 / 2.0 + preset.y * design).round() as i64;
        let x0 = cx - raster.width as i64 / 2;
        let y0 = cy - raster.height as i64 / 2;
        for y in 0..raster.height {
            for x in 0..raster.width {
                let dx = x0 + x as i64;
                let dy = y0 + y as i64;
                if dx < 0 || dy < 0 || dx >= SAMPLE_W as i64 || dy >= SAMPLE_H as i64 { continue; }
                let idx = ((y * raster.width + x) * 4) as usize;
                let sa = raster.rgba[idx + 3] as f32 / 255.0;
                if sa <= 0.0 { continue; }
                let dst = canvas_img.get_pixel_mut(dx as u32, dy as u32);
                for c in 0..3 {
                    dst[c] = (raster.rgba[idx + c] as f32 * sa + dst[c] as f32 * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        match encode_png(&canvas_img, SAMPLE_W, SAMPLE_H) {
            Ok(bytes) => png_cached(bytes),
            Err(e) => http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        }
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not render title sample."))
}

/// The name of a font, written in it. The phone does not have the Mac's fonts, so it cannot draw them itself.
fn font_sample(family: &str) -> Result<Vec<u8>> {
    anyhow::ensure!(inspector::list_fonts().iter().any(|font| font == family), "Your Mac does not have that font.");
    let (width, height) = (960, 96);
    let style = TextStyle { font_family: family.into(), font_size: 480., align: TextAlign::Left, ..TextStyle::default() };
    let raster = TextPainter::new().paint(family, &style, width, height, TextPaintOptions {
        chars: None, box_radius: 0.0, blur: 0.0, border_progress: None, letters: None,
    });
    let picture = image::RgbaImage::from_raw(raster.width, raster.height, raster.rgba.to_vec()).context("draw the font")?;
    encode_png(&picture, raster.width, raster.height)
}

async fn get_font_sample(AxumPath(family): AxumPath<String>) -> axum::response::Response {
    match tokio::task::spawn_blocking(move || font_sample(&family)).await {
        Ok(Ok(bytes)) => png_cached(bytes),
        Ok(Err(error)) => http_err(StatusCode::NOT_FOUND, &format!("{error:#}")),
        Err(_) => http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not draw the font."),
    }
}

fn transition_colors(id: &str) -> (u32, u32) {
    match id {
        "dissolve" => (0x404b88, 0x743f85),
        "fade" => (0x202436, 0x56628e),
        "push" => (0x2a4670, 0x2b707f),
        "wipe" => (0x245e68, 0x417483),
        "zoom" => (0x4b3a76, 0x71509a),
        "fly" => (0x234f79, 0x3e6da6),
        "light-leak" => (0x693262, 0xb46d49),
        "film-burn" => (0x7b393e, 0xbb5c3d),
        "glitch" => (0x54377b, 0x2b7c79),
        "chromatic-aberration" => (0x254f85, 0x984572),
        "ink-bleed" => (0x293244, 0x684b87),
        "radial-wipe" => (0x3c4787, 0x865f8c),
        "whip-pan" => (0x24506b, 0x4a86a3),
        "spin" => (0x3a3f7d, 0x6a58a8),
        "cross-zoom" => (0x43407a, 0x7a5aa0),
        "flash" => (0x6b6540, 0xb5a765),
        "pixelate" => (0x2f4f57, 0x5b7f6a),
        "iris" => (0x2d3f66, 0x5f7dae),
        "clock-wipe" => (0x35506a, 0x6a7f9a),
        "blinds" => (0x3b4a55, 0x6d8290),
        "luma-wipe" => (0x4a4a4a, 0xc9c9b8),
        "ripple" => (0x1f5a70, 0x4fa3b5),
        "page-curl" => (0x6a5f4c, 0xd8cdb4),
        _ => (0x33453d, 0x637d52),
    }
}

async fn get_transition_sample(
    AxumPath((_project_id, preset)): AxumPath<(String, String)>,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let valid = panels::transition_groups().iter().any(|(_, list)| list.iter().any(|(id, _)| *id == preset));
        if !valid {
            return http_err(StatusCode::NOT_FOUND, "Unknown transition preset.");
        }
        let (l, r) = transition_colors(&preset);
        let rgb = |hex: u32| [((hex >> 16) & 255) as f32, ((hex >> 8) & 255) as f32, (hex & 255) as f32];
        let (lc, rc) = (rgb(l), rgb(r));
        let mut img = image::RgbaImage::new(SAMPLE_W, SAMPLE_H);
        for y in 0..SAMPLE_H {
            for x in 0..SAMPLE_W {
                let u = x as f32 / SAMPLE_W as f32;
                let t = ((u - 0.32) / 0.36).clamp(0.0, 1.0);
                let pixel = match preset.as_str() {
                    "wipe" | "luma-wipe" => if u < 0.5 { 0.0 } else { 1.0 },
                    "blinds" => if (y / 24) % 2 == 0 { 0.0 } else { 1.0 },
                    "iris" => {
                        let dx = (x as f32 - SAMPLE_W as f32 / 2.0) / (SAMPLE_H as f32 * 0.38);
                        let dy = (y as f32 - SAMPLE_H as f32 / 2.0) / (SAMPLE_H as f32 * 0.38);
                        if dx * dx + dy * dy < 1.0 { 1.0 } else { 0.0 }
                    }
                    _ => t * t * (3.0 - 2.0 * t),
                };
                let color = [
                    (lc[0] * (1.0 - pixel) + rc[0] * pixel).round() as u8,
                    (lc[1] * (1.0 - pixel) + rc[1] * pixel).round() as u8,
                    (lc[2] * (1.0 - pixel) + rc[2] * pixel).round() as u8,
                    255,
                ];
                img.put_pixel(x, y, image::Rgba(color));
            }
        }
        match encode_png(&img, SAMPLE_W, SAMPLE_H) {
            Ok(bytes) => png_cached(bytes),
            Err(e) => http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        }
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not render transition sample."))
}

/// The project's own picture with `edit` on it. Nothing is saved.
fn project_sample(session: &session::Session, project: &Project, at: Time, edit: &Op) -> axum::response::Response {
    let (w, h) = f4_presets::sample_size(&project.canvas);
    let png = f4_presets::Sample::new(project, at, edit)
        .and_then(|sample| sample.rgba(&session.dir, w, h))
        .and_then(|rgba| encode_png(&rgba, w, h));
    match png {
        Ok(bytes) => (StatusCode::OK, [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")], bytes).into_response(),
        Err(e) => http_err(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")),
    }
}

#[derive(serde::Deserialize)]
struct LookSampleQuery {
    frame: Option<u64>,
    items: Option<String>,
    #[serde(default)]
    preview: bool,
}

async fn get_look_sample(
    State(remote): State<Arc<Remote>>,
    AxumPath((project_id, look_id)): AxumPath<(String, String)>,
    Query(query): Query<LookSampleQuery>,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let Some(preset) = f4_presets::looks("").find(|l| l.id == look_id) else {
            return http_err(StatusCode::NOT_FOUND, "Unknown colour look.");
        };
        if query.preview {
            let Ok(session) = remote.session(&project_id) else {
                return http_err(StatusCode::NOT_FOUND, "Project not found.");
            };
            let (project, _) = session.project();
            let ids: Vec<String> = query.items.as_deref().unwrap_or("")
                .split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect();
            let at = Time::of_frame(query.frame.unwrap_or(0), project.canvas.fps);
            return match f4_presets::look_edits(&project, &ids, preset, at) {
                Some((op, time, _)) => project_sample(&session, &project, time, &op),
                None => http_err(StatusCode::UNPROCESSABLE_ENTITY, f4_presets::NO_LOOK_TARGET),
            };
        }
        // Five-band colour swatch via the Mac's exact `apply_lut` function.
        let lut = (look_id != "none").then(|| Lut {
            source: LutSource::Preset { name: look_id.clone() },
            intensity: 1.0,
            stage: LutStage::Look,
        });
        let bands: [[f32; 3]; 5] = [
            [0.12, 0.18, 0.28], [0.35, 0.50, 0.58], [0.66, 0.49, 0.39],
            [0.84, 0.66, 0.49], [0.94, 0.89, 0.76],
        ];
        let mut img = image::RgbaImage::new(SAMPLE_W, SAMPLE_H);
        for x in 0..SAMPLE_W {
            let band = ((x as usize * bands.len()) / SAMPLE_W as usize).min(bands.len() - 1);
            let mapped = lut.as_ref().map_or(bands[band], |l| plastic_core::color::apply_lut(l, bands[band]));
            let rgba = image::Rgba([
                (mapped[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                (mapped[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                (mapped[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                255,
            ]);
            for y in 0..SAMPLE_H { img.put_pixel(x, y, rgba); }
        }
        match encode_png(&img, SAMPLE_W, SAMPLE_H) {
            Ok(bytes) => png_cached(bytes),
            Err(e) => http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        }
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not render look sample."))
}

#[derive(serde::Deserialize)]
struct EffectSampleQuery {
    frame: Option<u64>,
}

async fn get_effect_sample(
    State(remote): State<Arc<Remote>>,
    AxumPath((project_id, kind)): AxumPath<(String, String)>,
    Query(query): Query<EffectSampleQuery>,
    _headers: HeaderMap,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        let is_built_in = crate::shader_ui::BUILT_INS.iter().any(|&(id, _)| id == kind);
        let shader = plastic_core::shader_presets::get(&kind);
        if !is_built_in && shader.is_none() {
            return http_err(StatusCode::NOT_FOUND, "Unknown effect.");
        }
        // Build a synthetic or project-backed sample image.
        let Ok(session) = remote.session(&project_id) else {
            return http_err(StatusCode::NOT_FOUND, "Project not found.");
        };
        let (project, _) = session.project();
        let at = Time::of_frame(query.frame.unwrap_or(0), project.canvas.fps);
        let (w, h) = (256u32, 144u32);
        let op = if let Some(&(_, label)) = crate::shader_ui::BUILT_INS.iter().find(|&&(id, _)| id == kind) {
            crate::shader_ui::effect_layer(&project, at, None, &kind, label).map(|(op, _, _)| op)
        } else {
            shader.and_then(|p| crate::shader_ui::shader_layer(&project, at, None, p).map(|(op, _, _)| op))
        };
        if let Some(op) = op
            && frame_count(&project) > 0
            && let Ok(sample) = f4_presets::Sample::new(&project, at, &op)
            && let Ok(rgba) = sample.rgba(&session.dir, w, h)
            && let Ok(bytes) = encode_png(&rgba, w, h)
        {
            return png_cached(bytes);
        }
        // Fallback: tasteful gradient swatch keyed to the effect group.
        let base_hue = match shader.map(|s| s.group.as_str()).unwrap_or("Film and texture") {
            "Stylize" => (0x32467a_u32, 0x9b5ea8_u32),
            "Overlays" => (0x243f4f_u32, 0x7db3b8_u32),
            "Distort" => (0x4c2f63_u32, 0xc76d53_u32),
            "Backgrounds" => (0x1f364d_u32, 0x3b7a68_u32),
            _ => (0x3d352d_u32, 0xb08a5a_u32),
        };
        let rgb = |hex: u32| [((hex >> 16) & 255) as f32, ((hex >> 8) & 255) as f32, (hex & 255) as f32];
        let (a, b) = (rgb(base_hue.0), rgb(base_hue.1));
        let mut img = image::RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let t = ((x as f32 / w as f32) * 0.7 + (y as f32 / h as f32) * 0.3).clamp(0.0, 1.0);
                img.put_pixel(x, y, image::Rgba([
                    (a[0] * (1.0 - t) + b[0] * t).round() as u8,
                    (a[1] * (1.0 - t) + b[1] * t).round() as u8,
                    (a[2] * (1.0 - t) + b[2] * t).round() as u8,
                    255,
                ]));
            }
        }
        match encode_png(&img, w, h) {
            Ok(bytes) => png_cached(bytes),
            Err(e) => http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        }
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not render effect sample."))
}

#[derive(serde::Deserialize)]
struct LayoutSampleQuery {
    /// Shows the layout on the project's own picture at this frame, instead of a drawing of it.
    frame: Option<u64>,
}

async fn get_layout_sample(
    State(remote): State<Arc<Remote>>,
    AxumPath((project_id, preset_id)): AxumPath<(String, String)>,
    Query(query): Query<LayoutSampleQuery>,
) -> axum::response::Response {
    tokio::task::spawn_blocking(move || {
        if let Some(frame) = query.frame {
            let choice = if preset_id == "dynamic-zoom" { Some(f4_layouts::LayoutChoice::DynamicZoom) }
                else { layout_preset(&preset_id).map(f4_layouts::LayoutChoice::Arrangement) };
            let (Some(choice), Ok(session)) = (choice, remote.session(&project_id)) else {
                return http_err(StatusCode::NOT_FOUND, "Unknown project or layout.");
            };
            let (project, _) = session.project();
            return match choice.edit(&project, Time::of_frame(frame, project.canvas.fps)) {
                Ok((op, at)) => project_sample(&session, &project, at, &op),
                Err(e) => http_err(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")),
            };
        }
        let mut img = image::RgbaImage::from_pixel(SAMPLE_W, SAMPLE_H, image::Rgba([0x1d, 0x26, 0x38, 0xff]));
        if preset_id == "dynamic-zoom" {
            let mut img = image::RgbaImage::from_pixel(SAMPLE_W, SAMPLE_H, image::Rgba([0x53, 0x39, 0x55, 0xff]));
            let (x0, y0, x1, y1) = ((SAMPLE_W as f32 * 0.15) as u32, (SAMPLE_H as f32 * 0.175) as u32, (SAMPLE_W as f32 * 0.85) as u32, (SAMPLE_H as f32 * 0.825) as u32);
            let border = image::Rgba([0xf7, 0xd5, 0xff, 0xaa]);
            for x in x0..=x1 {
                img.put_pixel(x, y0, border);
                img.put_pixel(x, y1, border);
            }
            for y in y0..=y1 {
                img.put_pixel(x0, y, border);
                img.put_pixel(x1, y, border);
            }
            return match encode_png(&img, SAMPLE_W, SAMPLE_H) {
                Ok(bytes) => png_cached(bytes),
                Err(e) => http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
            };
        }
        let Some(preset) = layout_preset(&preset_id) else {
            return http_err(StatusCode::NOT_FOUND, "Unknown layout preset.");
        };
        let pad = 6i64;
        for (idx, Slot([x, y, w, h])) in (0..8).map_while(|i| preset.slot(i)).enumerate() {
            let x0 = (x * SAMPLE_W as f64).round() as i64 + pad;
            let y0 = (y * SAMPLE_H as f64).round() as i64 + pad;
            let x1 = ((x + w) * SAMPLE_W as f64).round() as i64 - pad;
            let y1 = ((y + h) * SAMPLE_H as f64).round() as i64 - pad;
            let fill = if idx == 0 {
                image::Rgba([0x3e, 0x60, 0x8f, 0xff])
            } else {
                image::Rgba([0x59, 0x6f, 0xa3, 0xff])
            };
            let rim = image::Rgba([0x9d, 0xb8, 0xe0, 0xff]);
            for py in y0.max(0)..y1.min(SAMPLE_H as i64) {
                for px in x0.max(0)..x1.min(SAMPLE_W as i64) {
                    let is_edge = px <= x0 + 1 || px >= x1 - 2 || py <= y0 + 1 || py >= y1 - 2;
                    img.put_pixel(px as u32, py as u32, if is_edge { rim } else { fill });
                }
            }
        }
        match encode_png(&img, SAMPLE_W, SAMPLE_H) {
            Ok(bytes) => png_cached(bytes),
            Err(e) => http_err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        }
    }).await.unwrap_or_else(|_| http_err(StatusCode::INTERNAL_SERVER_ERROR, "Could not render layout sample."))
}

// MARK: Source player WebSocket session

#[derive(serde::Deserialize)]
struct SourceTarget {
    project: String,
    media: String,
}

#[derive(serde::Deserialize, Debug)]
#[serde(tag = "t", rename_all = "snake_case")]
enum SourceAsk {
    Seek { #[serde(rename = "gen")] generation: u32, secs: f64, #[serde(default = "default_still_q")] quality: u8 },
    Play {
        #[serde(rename = "gen")] generation: u32,
        from_secs: f64,
        to_secs: Option<f64>,
        #[serde(default = "default_speed")] speed: f64,
        #[serde(default = "default_muted")] muted: bool,
        #[serde(default)] kbps: Option<u32>,
    },
    Stop,
    At { frame: u64 },
}

fn default_still_q() -> u8 { 75 }
fn default_speed() -> f64 { 1.0 }
fn default_muted() -> bool { true }

const MAX_SOURCE_CONNECTIONS: usize = 8;
static SOURCE_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_SOURCE_CONNECTIONS);

fn clamp_source_seek(secs: f64, duration_secs: f64) -> f64 {
    if secs.is_finite() && duration_secs.is_finite() {
        secs.clamp(0.0, duration_secs.max(0.0))
    } else {
        0.0
    }
}

fn clamp_source_play(from_secs: f64, to_secs: Option<f64>, speed: f64, duration_secs: f64) -> (f64, f64, f64) {
    let dur = if duration_secs.is_finite() { duration_secs.max(0.0) } else { 0.0 };
    let speed_in = if speed.is_finite() { speed } else { 1.0 };
    let speed = source_preview::SPEEDS.iter().copied()
        .min_by(|a, b| (a - speed_in).abs().total_cmp(&(b - speed_in).abs()))
        .unwrap_or(1.0);
    let start_secs = if from_secs.is_finite() { from_secs.clamp(0.0, dur) } else { 0.0 };
    let end_secs = match to_secs {
        Some(t) if t.is_finite() => t.clamp(start_secs, dur),
        _ => dur,
    };
    (start_secs, end_secs, speed)
}

async fn source_upgrade(
    State(remote): State<Arc<Remote>>,
    Query(target): Query<SourceTarget>,
    socket: WebSocketUpgrade,
) -> axum::response::Response {
    use axum::{http::StatusCode, response::IntoResponse};
    let Ok(permit) = SOURCE_SLOTS.try_acquire() else {
        return (StatusCode::TOO_MANY_REQUESTS, "Too many source streams are open.").into_response();
    };
    socket.max_message_size(1 << 20).on_upgrade(move |mut socket| async move {
        let _permit = permit;
        let opened = tokio::task::spawn_blocking(move || -> Result<(Arc<session::Session>, String, plastic_core::model::Media, std::path::PathBuf)> {
            let session = remote.session(&target.project)?;
            let (project, _) = session.project();
            let media = project.media.get(&target.media).cloned().context("That media item is no longer in the project.")?;
            let path = project.media_path(&session.dir, &target.media).context("Source file is missing.")?;
            Ok((session, target.media, media, path))
        }).await;
        match opened {
            Ok(Ok((session, media_id, media, path))) => serve_source(session, media_id, media, path, socket).await,
            Ok(Err(error)) => {
                let body = json!({"t": "error", "message": format!("{error:#}")});
                let _ = control::send(&mut socket, Message::Text(body.to_string().into())).await;
            }
            Err(_) => {}
        }
    })
}

async fn serve_source(
    session: Arc<session::Session>,
    media_id: String,
    media: plastic_core::model::Media,
    path: std::path::PathBuf,
    mut socket: WebSocket,
) {
    let (stream, mut queue) = async_mpsc::channel(128);
    let outbox = Arc::new(player::Outbox { generation: AtomicU32::new(0), still: Mutex::new(None), ready: Notify::new(), stream });
    let (asks, inbox) = mpsc::sync_channel(256);
    let thread = std::thread::Builder::new().name("remote-source".into()).spawn({
        let outbox = outbox.clone();
        move || {
            if let Err(error) = run_source(&session.dir, &media_id, &media, &path, &inbox, &outbox) {
                let generation = outbox.generation.load(Ordering::Acquire);
                outbox.say(generation, json!({"t": "error", "message": format!("{error:#}")}));
            }
        }
    });
    if thread.is_err() { return; }
    let mut ping = tokio::time::interval(Duration::from_secs(10));
    let mut silent = 0;
    loop {
        let sent = tokio::select! {
            message = socket.recv() => {
                silent = 0;
                match message {
                    Some(Ok(Message::Text(text))) => {
                        let Ok(ask) = serde_json::from_str::<SourceAsk>(&text) else { break };
                        if let SourceAsk::Seek { generation, .. } | SourceAsk::Play { generation, .. } = &ask {
                            outbox.generation.store(*generation, Ordering::Release);
                        }
                        if asks.try_send(ask).is_err() { break; }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
                Ok(())
            }
            () = outbox.ready.notified() => {
                match player::take_still(&outbox) {
                    Some(still) => control::send(&mut socket, Message::Binary(still)).await,
                    None => Ok(()),
                }
            }
            Some((generation, message)) = queue.recv() => {
                if generation == outbox.generation.load(Ordering::Acquire) { control::send(&mut socket, message).await } else { Ok(()) }
            }
            _ = ping.tick() => {
                silent += 1;
                if silent > 2 { break; }
                control::send(&mut socket, Message::Ping(Default::default())).await
            }
        };
        if sent.is_err() { break; }
    }
}

/// Drops what a later message makes pointless: a seek or play before the next one, and older clock reports.
fn worth_doing(asks: impl Iterator<Item = SourceAsk>) -> Vec<SourceAsk> {
    let mut left: Vec<SourceAsk> = Vec::new();
    for ask in asks {
        match ask {
            SourceAsk::Seek { .. } | SourceAsk::Play { .. } => left.clear(),
            SourceAsk::At { .. } if matches!(left.last(), Some(SourceAsk::At { .. })) => { left.pop(); }
            _ => {}
        }
        left.push(ask);
    }
    left
}

struct SourcePlaying {
    origin_secs: f64,
    next: u64,
    count: u64,
    speed: f64,
    heard: Arc<AtomicU64>,
    video: Option<player::Encoder>,
    _sound: Option<player::Sound>,
}

fn run_source(
    dir: &std::path::Path,
    media_id: &str,
    media: &plastic_core::model::Media,
    path: &std::path::Path,
    inbox: &mpsc::Receiver<SourceAsk>,
    outbox: &Arc<player::Outbox>,
) -> Result<()> {
    anyhow::ensure!(path.is_file(), "Source file is missing.");
    let (duration_secs, is_video, has_audio) = match &media.kind {
        MediaKind::Video { duration, has_audio, .. } => (duration.secs(), true, *has_audio),
        MediaKind::Audio { duration } => (duration.secs(), false, true),
        _ => anyhow::bail!("Source preview supports video and audio files."),
    };
    let mut decoder = if is_video { Some(VideoSource::open(path)?) } else { None };
    let mut compositor = if is_video { Some(Compositor::new(SOURCE_SIZE.0, SOURCE_SIZE.1)?) } else { None };
    let mut playing: Option<SourcePlaying> = None;

    let render_bgra = |dec: &mut VideoSource, comp: &mut Compositor, secs: f64| -> Result<Vec<u8>> {
        let index = dec.index.nearest(Time::from_secs_ms(secs.clamp(0.0, duration_secs)));
        let data = dec.frame(index)?;
        let rgba = comp.render(&[DrawLayer {
            key: "source-preview",
            version: index as u64,
            pixels: Pixels::video(dec.width, dec.height, &data, dec.hlg),
            look: &Look::default(),
            fit: true,
            nudge_y: 0.0,
            alpha: 1.0,
            fx: Default::default(),
        }])?;
        Ok(to_bgra(rgba))
    };

    loop {
        let wait = if playing.is_some() { 8 } else { 30 };
        match inbox.recv_timeout(Duration::from_millis(wait)) {
            Ok(ask) => for ask in worth_doing(std::iter::once(ask).chain(inbox.try_iter())) {
                match ask {
                    SourceAsk::Seek { generation, secs, quality } => {
                        playing = None;
                        let quality = quality.clamp(25, 95);
                        let clamped = clamp_source_seek(secs, duration_secs);
                        let frame = (clamped * f64::from(SOURCE_FPS)).round() as i64;
                        if let (Some(dec), Some(comp)) = (&mut decoder, &mut compositor) {
                            let bgra = render_bgra(dec, comp, clamped)?;
                            let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
                            let mut jpeg = Vec::new();
                            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
                                .encode(&rgb, SOURCE_SIZE.0, SOURCE_SIZE.1, image::ExtendedColorType::Rgb8).is_ok()
                            {
                                *lock(&outbox.still) = Some((generation, player::packet(player::STILL, 0, generation, frame, &jpeg)));
                                outbox.ready.notify_one();
                            }
                        } else {
                            outbox.say(generation, json!({"t": "at", "secs": clamped}));
                        }
                    }
                    SourceAsk::Play { generation, from_secs, to_secs, speed, muted, kbps } => {
                        drop(playing.take());
                        let (start_secs, end_secs, speed) = clamp_source_play(from_secs, to_secs, speed, duration_secs);
                        let span_secs = (end_secs - start_secs) / speed;
                        let count = ((span_secs * f64::from(SOURCE_FPS)).ceil() as u64).max(1);
                        let heard = Arc::new(AtomicU64::new(0));
                        let video = if is_video {
                            Some(player::Encoder::start(SOURCE_SIZE, SOURCE_FPS, kbps.unwrap_or(1800).clamp(300, 6000), generation, outbox.clone())?)
                        } else {
                            None
                        };
                        let sound = if has_audio && !muted && span_secs > 0.01 {
                            let audio_project = Project {
                                id: "source-audio".into(),
                                name: media.name.clone(),
                                canvas: Canvas { width: SOURCE_SIZE.0, height: SOURCE_SIZE.1, fps: SOURCE_FPS, sample_rate: player::SAMPLE_RATE },
                                media: [(media_id.to_owned(), media.clone())].into(),
                                markers: vec![],
                                provenance: None,
                                tracks: vec![Track {
                                    unsupported: Default::default(),
                                    id: "src-audio".into(),
                                    name: "Source".into(),
                                    kind: TrackKind::Audio,
                                    visible: true,
                                    muted: false,
                                    locked: false,
                                    solo: false,
                                    items: vec![Item {
                                        unsupported: Default::default(),
                                        id: "src-audio".into(),
                                        name: media.name.clone(),
                                        hidden: false,
                                        z_index: 0.0,
                                        start: Time::ZERO,
                                        end: Time::from_secs_ms(span_secs),
                                        content: Content::Audio {
                                            media: media_id.to_owned(),
                                            src_in: Time::from_secs_ms(start_secs),
                                            gain: Gain::UNITY,
                                            speed: Speed { rate: speed as f32, ..Speed::default() },
                                        },
                                    }],
                                }],
                            };
                            Some(player::Sound::start(Arc::new(audio_project), dir.to_path_buf(), 0, count, heard.clone(), generation, outbox.clone())?)
                        } else {
                            None
                        };
                        outbox.say(generation, json!({"t": "playing", "from_secs": start_secs, "end_secs": end_secs, "speed": speed, "fps": SOURCE_FPS}));
                        playing = Some(SourcePlaying { origin_secs: start_secs, next: 0, count, speed, heard, video, _sound: sound });
                    }
                    SourceAsk::Stop => playing = None,
                    SourceAsk::At { frame } => { if let Some(p) = &playing { p.heard.fetch_max(frame.min(p.count), Ordering::Relaxed); } }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        if let Some(p) = &mut playing {
            if let (Some(enc), Some(dec), Some(comp)) = (&mut p.video, &mut decoder, &mut compositor) {
                for _ in 0..4 {
                    if p.next >= p.count {
                        enc.finish(p.count.saturating_sub(1));
                        break;
                    }
                    if p.next > p.heard.load(Ordering::Relaxed).saturating_add(2 * u64::from(SOURCE_FPS)) {
                        break;
                    }
                    if !enc.has_room() { break; }
                    let secs = p.origin_secs + (p.next as f64 / f64::from(SOURCE_FPS)) * p.speed;
                    let bgra = render_bgra(dec, comp, secs)?;
                    enc.push(p.next, bgra);
                    p.next += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_sample_is_drawn_in_that_font_and_only_for_fonts_of_this_mac() {
        let (serif, sans) = (font_sample("Playfair Display").unwrap(), font_sample("Inter").unwrap());
        let ink = |png: &[u8]| image::load_from_memory(png).unwrap().to_rgba8().pixels().filter(|pixel| pixel[3] > 128).count();
        assert!(ink(&serif) > 200 && ink(&sans) > 200);
        assert_ne!(serif, sans);
        assert!(font_sample("No such font").is_err() && font_sample("../../etc/passwd").is_err());
    }

    #[test]
    fn validates_canvas_sides_and_crops() {
        assert_eq!(validate_canvas_side(1920, "width").unwrap(), 1920);
        assert!(validate_canvas_side(1921, "width").is_err(), "odd side rejected");
        assert!(validate_canvas_side(32, "width").is_err(), "too small");
        assert!(validate_canvas_side(9000, "width").is_err(), "too large");

        assert!(validate_crop(Crop { left: 10.0, right: 20.0, top: 5.0, bottom: 5.0 }).is_ok());
        assert!(validate_crop(Crop { left: 60.0, right: 45.0, top: 0.0, bottom: 0.0 }).is_err());
        assert!(validate_crop(Crop { left: -1.0, right: 0.0, top: 0.0, bottom: 0.0 }).is_err());
    }

    #[test]
    fn validates_transform_bounds() {
        assert!(validate_transform_patch(&json!({"look": {"transform": {"scale": 1.5, "x": 100, "y": -50, "rotation": 45}, "opacity": 0.8}})).is_ok());
        assert!(validate_transform_patch(&json!({"look": {"transform": {"scale": 0.01}}})).is_err());
        assert!(validate_transform_patch(&json!({"look": {"transform": {"scale": 20.0}}})).is_err());
        assert!(validate_transform_patch(&json!({"look": {"opacity": 1.2}})).is_err());
    }

    #[test]
    fn a_play_is_not_lost_when_a_clock_report_follows() {
        let seek = |generation| SourceAsk::Seek { generation, secs: 1.0, quality: 75 };
        let play = SourceAsk::Play { generation: 3, from_secs: 0.0, to_secs: None, speed: 1.0, muted: true, kbps: None };
        let left = worth_doing([seek(1), seek(2), play, SourceAsk::At { frame: 1 }, SourceAsk::At { frame: 6 }].into_iter());
        assert!(matches!(left[..], [SourceAsk::Play { generation: 3, .. }, SourceAsk::At { frame: 6 }]));
        assert!(matches!(worth_doing([SourceAsk::Stop, seek(4)].into_iter())[..], [SourceAsk::Seek { generation: 4, .. }]));
    }

    #[test]
    fn layout_presets_are_found_by_the_id_that_the_phone_gets() {
        for (preset, _) in Preset::OPTIONS { assert_eq!(layout_preset(json!(preset).as_str().unwrap()), Some(preset)); }
        assert_eq!(layout_preset("nothing"), None);
    }

    #[test]
    fn an_unchanged_crop_is_no_edit() {
        let crop = Crop { left: 10.0, right: 20.5, top: 0.0, bottom: 3.0 };
        assert!(same_crop(crop, Crop { left: 10.0004, ..crop }));
        assert!(!same_crop(crop, Crop { left: 10.1, ..crop }));
    }

    #[test]
    fn a_scope_shows_its_lines_without_hiding_the_plot() {
        let (width, height) = EXPORT_SCOPE;
        let plot = with_guides(ScopeKind::Histogram, vec![0; width * height * 4]);
        assert_eq!(plot[width / 2 * 4], 0x35, "the middle line");
        assert_eq!(plot[(width / 2 + 3) * 4], 0);
        assert!(with_guides(ScopeKind::Vectorscope, vec![255; width * height * 4]).iter().all(|value| *value == 255));
    }

    #[test]
    fn crop_aspect_ids_round_trip() {
        for (label, expected) in u6d_crop::CHOICES {
            let id = crop_aspect_id(label);
            assert_eq!(parse_crop_aspect(&id).unwrap(), expected);
        }
        assert!(parse_crop_aspect("7:3").is_err());
    }

    #[test]
    fn source_seek_and_play_sanitize_non_finite_inputs() {
        assert_eq!(clamp_source_seek(f64::NAN, 10.0), 0.0);
        assert_eq!(clamp_source_seek(f64::INFINITY, 10.0), 0.0);
        let (start, end, speed) = clamp_source_play(f64::NAN, Some(f64::NAN), f64::NAN, 10.0);
        assert!(start.is_finite() && end.is_finite() && speed.is_finite());
        assert_eq!((start, end, speed), (0.0, 10.0, 1.0));
    }
}

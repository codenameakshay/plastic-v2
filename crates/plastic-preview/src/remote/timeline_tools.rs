//! Timeline tools that need more than one plain Op, plus clipboard, navigation, and long audio/clip jobs.
use super::*;
use crate::browser;
use crate::editing;
use crate::fx_sound;
use crate::panels;
use crate::pro_timeline;
use crate::pro_tools;
use crate::pro_transport;
use crate::timeline::clip_edits as u3_clip_edits;
use crate::timeline::track_edits as u3_track_edits;
use crate::w2_keyframe_lanes;
use crate::w2_replace_clip;
use crate::workflow;
use plastic_core::fx::Keys;
use plastic_core::model::{Content, Easing, KeyProp, Keyframe, Media, MediaKind, TrackKind};
use plastic_core::preview_rate::PreviewRate;
use plastic_core::time::Time;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

const MAX_CLIPS_PER_OP: usize = 5000;
const MIN_SPEED_RATE: f64 = 0.05;
const MAX_SPEED_RATE: f64 = 16.0;
const MIN_FREEZE_SECS: f64 = 0.05;
const MAX_FREEZE_SECS: f64 = 30.0;
const MAX_VOLUME_KEYS: usize = 32;
const MAX_VOLUME: f64 = 200.0;
/// Clips beside a ripple that a drag shows moving. The edit itself moves all of them.
const MAX_TRIAL_MOVES: usize = 200;
/// Points that describe a speed ramp for the timeline's pictures and waveform.
const RAMP_POINTS: i64 = 64;

#[derive(Default)]
struct Clipboard {
    /// Copied clips with their original track id, track kind, and source project dir/media for cross-project paste.
    clips: editing::Clip,
    kinds: Vec<TrackKind>,
    source_dir: Option<PathBuf>,
    source_project: Option<String>,
    source_media: BTreeMap<String, Media>,
}

static CLIPBOARD: LazyLock<Mutex<Clipboard>> = LazyLock::new(Default::default);

/// The copied keyframes. The timeline and Adjust share them.
pub(super) fn keyframe_clipboard() -> Option<workflow::CopiedKeyframes> { lock(&inspector::KEYFRAMES).clone() }

pub(super) fn set_keyframe_clipboard(copied: workflow::CopiedKeyframes) { *lock(&inspector::KEYFRAMES) = Some(copied); }

static STAGE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new()
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        "timeline.meta" => Ok(meta()),
        "timeline.clip_info" => clip_info(remote, params),
        "timeline.readouts" => readouts(remote, params),
        "timeline.trial" => trial(remote, params),
        "timeline.copy" => copy(remote, params),
        "timeline.clipboard" => Ok(clipboard_status()),
        "timeline.keyframe_copy" => keyframe_copy(remote, params),
        "timeline.timecode" => timecode(remote, params),
        "timeline.nav" => nav(remote, params),
        "timeline.cut_info" => cut_info(remote, params),
        "timeline.replace_candidates" => replace_candidates(remote, params),
        "edit.timeline.ripple" => ripple(remote, params),
        "edit.timeline.roll" => roll(remote, params),
        "edit.timeline.slip" => slip(remote, params),
        "edit.timeline.split" => split(remote, params),
        "edit.timeline.split_markers" => split_markers(remote, params),
        "edit.timeline.trim_playhead" => trim_playhead(remote, params),
        "edit.timeline.delete" => delete_clips(remote, params),
        "edit.timeline.ripple_delete" => ripple_delete(remote, params),
        "edit.timeline.main_delete" => main_edit(remote, params, "Delete", |project, params| magnet::remove(project, &ids_param(params))),
        "edit.timeline.main_trim" => main_edit(remote, params, "Trim", |project, params| {
            let start = match control::text(params, "edge")? { "start" => true, "end" => false, _ => anyhow::bail!("edge must be \"start\" or \"end\".") };
            magnet::trim(project, control::text(params, "item")?, start, time_param(params, "to")?)
        }),
        "edit.timeline.main_move" => main_edit(remote, params, "Move", |project, params|
            magnet::reorder(project, control::text(params, "item")?, params["before"].as_str().filter(|id| !id.is_empty()))),
        "edit.timeline.lift" => main_edit(remote, params, "Move above the video", |project, params| magnet::lift(project, control::text(params, "item")?)),
        "edit.timeline.close_gap" => close_gap(remote, params),
        "edit.timeline.cut" => cut(remote, params),
        "edit.timeline.paste" => paste(remote, params),
        "edit.timeline.paste_effects" => paste_effects(remote, params),
        "edit.timeline.duplicate" => duplicate(remote, params),
        "edit.timeline.nudge" => nudge(remote, params),
        "edit.timeline.mute_clips" => mute_clips(remote, params),
        "edit.timeline.detach_audio" => detach_audio(remote, params),
        "edit.timeline.label" => label(remote, params),
        "edit.timeline.fade" => fade(remote, params),
        "edit.timeline.clip_hide" => clip_hide(remote, params),
        "edit.timeline.clip_freeze" => clip_freeze(remote, params),
        "edit.timeline.clip_speed" => clip_speed(remote, params),
        "edit.timeline.volume" => volume(remote, params),
        "edit.timeline.replace" => replace(remote, params),
        "edit.timeline.track_add" => track_add(remote, params),
        "edit.timeline.track_set" => track_set(remote, params),
        "edit.timeline.track_delete" => track_delete(remote, params),
        "edit.timeline.marker_add" => marker_add(remote, params),
        "edit.timeline.marker_update" => marker_update(remote, params),
        "edit.timeline.marker_delete" => marker_delete(remote, params),
        "edit.timeline.marker_delete_all" => marker_delete_all(remote, params),
        "edit.timeline.transition" => transition(remote, params),
        "edit.timeline.key_add" => key_add(remote, params),
        "edit.timeline.key_move" => key_move(remote, params),
        "edit.timeline.key_delete" => key_delete(remote, params),
        "edit.timeline.key_ease" => key_ease(remote, params),
        "edit.timeline.key_paste" => key_paste(remote, params),
        "edit.timeline.title_add" => title_add(remote, params),
        _ => return None,
    })
}

// MARK: Helpers

fn session(remote: &Arc<Remote>, params: &Value) -> Result<Arc<session::Session>> {
    remote.session(control::text(params, "project")?)
}

fn ids_param(params: &Value) -> Vec<String> {
    params["items"].as_array()
        .map(|arr| arr.iter().take(MAX_CLIPS_PER_OP).filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)).collect())
        .unwrap_or_default()
}

fn time_param(params: &Value, key: &str) -> Result<Time> {
    let raw = params[key].as_i64().with_context(|| format!("{key} must be an integer time in flicks."))?;
    Ok(Time(raw))
}

fn opt_time_param(params: &Value, key: &str) -> Result<Option<Time>> {
    if params[key].is_null() { return Ok(None); }
    let raw = params[key].as_i64().with_context(|| format!("{key} must be an integer time in flicks."))?;
    Ok(Some(Time(raw)))
}

fn apply_op(
    session: &session::Session,
    remote: &Remote,
    params: &Value,
    default_label: &str,
    build: impl Fn(&Project) -> Result<Op>,
) -> Result<Value> {
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or(default_label);
    session.change(remote, op_id, label, |project| {
        let op = build(project)?;
        let state = prepare_project_edit(project, &op)?;
        Ok((state.project, state.selected))
    })
}

/// For an edit that makes no clip the user would go on with. Otherwise the phone selects whatever moved last,
/// often off screen, and the next Delete takes it.
fn selects_nothing(mut answer: Value) -> Value {
    answer["selected"] = Value::Null;
    answer
}

/// Adds what the edit did in words, as the window's notice does. The phone shows it.
fn noted(mut answer: Value, note: Option<String>) -> Value {
    if let Some(note) = note { answer["note"] = json!(note); }
    answer
}

/// How far from the playhead a cut may be: `reach` points on the phone's screen at its zoom.
fn cut_reach(project: &Project, params: &Value, reach: f64) -> Time {
    let frame = Time::of_frame(1, project.canvas.fps);
    let zoom = params["zoom"].as_f64().filter(|zoom| zoom.is_finite() && *zoom > 0.);
    // Zoomed out, a finger's width is many seconds. A cut that far away is not the one at the playhead.
    zoom.and_then(|zoom| Time::try_from_secs(reach / zoom)).unwrap_or(Time::from_millis(500)).min(Time::from_millis(500)).max(frame)
}

fn parse_key_prop(raw: &str) -> Result<KeyProp> {
    serde_json::from_value(json!(raw)).map_err(|_| anyhow::anyhow!("Unknown keyframe property \"{raw}\"."))
}

fn parse_easing(raw: &str) -> Result<Easing> {
    serde_json::from_value(json!(raw)).map_err(|_| anyhow::anyhow!("Unknown easing \"{raw}\"."))
}

fn known_transition(preset: &str) -> bool {
    panels::transition_groups().iter().any(|(_, items)| items.iter().any(|(id, _)| *id == preset))
}

fn locked_message(project: &Project, op: &Op) -> Result<()> {
    if let Some(track_id) = editing::blocked_lane(project, op) {
        let name = project.tracks.iter().find(|t| t.id == track_id).map_or(track_id, |t| t.name.as_str());
        anyhow::bail!("Track \"{name}\" is locked. Unlock it first.");
    }
    Ok(())
}

// MARK: Metadata, Queries & Clipboard

fn meta() -> Value {
    let labels: Vec<Value> = pro_timeline::LABELS.iter()
        .map(|(name, hex)| json!({"id": name, "hex": format!("#{hex:06x}")}))
        .collect();
    let track_sizes: Vec<Value> = pro_timeline::TrackSize::ALL.iter()
        .map(|(size, short, label)| json!({"id": size.id(), "short": short, "label": label, "scale": match size {
            pro_timeline::TrackSize::Small => 0.75,
            pro_timeline::TrackSize::Medium => 1.0,
            pro_timeline::TrackSize::Large => 1.4,
        }}))
        .collect();
    let transition_groups: Vec<Value> = panels::transition_groups().iter()
        .map(|(title, items)| json!({
            "title": title,
            "items": items.iter().map(|(id, label)| json!({"id": id, "label": label})).collect::<Vec<_>>(),
        }))
        .collect();
    let title_presets: Vec<Value> = browser::TITLES.iter().enumerate()
        .map(|(index, preset)| json!({
            "index": index,
            "name": preset.name,
            "text": preset.text,
            "family": preset.family,
            "size": preset.size,
            "weight": preset.weight,
            "background": preset.background,
        }))
        .collect();
    let speed_ramps: Vec<Value> = fx_sound::RAMPS.iter().enumerate()
        .map(|(index, (id, label, _))| json!({"index": index, "id": id, "label": label}))
        .collect();
    let preview_rates: Vec<f64> = PreviewRate::ALL.iter().map(|r| r.multiplier()).collect();
    json!({
        "labels": labels,
        "track_sizes": track_sizes,
        "transition_groups": transition_groups,
        "title_presets": title_presets,
        "speed_ramps": speed_ramps,
        "preview_rates": preview_rates,
        "key_labels": workflow::PROPERTIES.iter().map(|(property, label)| json!({"id": property, "label": label})).collect::<Vec<_>>(),
        "zoom": {"min": crate::timeline::MIN_ZOOM, "max": crate::timeline::MAX_ZOOM},
        "speed": {"min": MIN_SPEED_RATE, "max": MAX_SPEED_RATE, "presets": fx_sound::SPEEDS.iter().map(|(_, _, rate)| rate).collect::<Vec<_>>()},
        "freeze": {"min": MIN_FREEZE_SECS, "max": MAX_FREEZE_SECS},
        "max_volume": MAX_VOLUME,
        "easings": ["linear", "ease-in", "ease-out", "ease-in-out", "hold"],
        "close_gaps": true,
        "clipboard": clipboard_status(),
    })
}

fn clipboard_status() -> Value {
    let cb = lock(&CLIPBOARD);
    let keyframes = keyframe_clipboard();
    let can_paste_effects = cb.clips.first().is_some_and(|(_, item)| panels::look_of(item).is_some());
    json!({
        "count": cb.clips.len(),
        "source_project": cb.source_project,
        "can_paste_effects": can_paste_effects,
        "has_keyframes": keyframes.is_some(),
        "keyframe_property": keyframes.map(|k| k.property),
    })
}

fn clip_info(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let (project, _) = session.project();
    let (ti, ii) = ops::find(&project, item_id).context("Clip not found.")?;
    let track = &project.tracks[ti];
    let item = &track.items[ii];
    // The clip's menu acts on the whole selection when the clip is part of it.
    let ids = Some(ids_param(params)).filter(|ids| ids.contains(&item.id)).unwrap_or_else(|| vec![item.id.clone()]);
    let has_audio = item.content.sound().is_some();
    let fade_in = pro_timeline::stored_fade(item, true).0;
    let fade_out = pro_timeline::stored_fade(item, false).0;
    let color_label = item.unsupported.get(plastic_core::model::COLOR_LABEL_KEY).and_then(Value::as_str);
    let speed = fx_sound::speed_of(item);
    let can_slip = matches!(item.content, Content::Video { .. } | Content::Audio { .. })
        && speed.is_some_and(|s| s.ramp.is_none());
    let can_replace = !track.locked
        && item.bound_matte().is_none()
        && matches!(&item.content, Content::Video { .. } | Content::Image { .. } | Content::Audio { .. });
    let markers_inside = project.markers.iter().filter(|m| {
        let frame = Time::of_frame(1, project.canvas.fps);
        m.at - item.start > frame && item.end - m.at > frame
    }).count();
    let volume = item.content.sound().map(|(_, _, gain, _)| json!({
        "volume": gain.volume,
        "muted": gain.muted == Some(true),
        "keyframes": gain.fx.volume_keyframes.map(|keys| keys.as_slice().iter().map(|k| {
            json!({"time": k.time.0, "value": k.value})
        }).collect::<Vec<_>>()),
    }));
    let keyframe_lanes: Vec<Value> = panels::look_of(item).map(|look| {
        look.keyframes.iter().filter(|lane| !lane.keyframes.is_empty()).map(|lane| {
            json!({
                "property": lane.property,
                "ease_in_out": lane.ease_in_out,
                "keyframes": lane.keyframes.iter().map(|k| json!({
                    "time": k.time.0,
                    "value": k.value,
                    "ease": k.ease,
                })).collect::<Vec<_>>(),
            })
        }).collect()
    }).unwrap_or_default();
    let can_download = matches!(item.content, Content::Video { .. } | Content::Audio { .. } | Content::Image { .. });
    Ok(json!({
        "id": item.id,
        "track": track.id,
        "track_locked": track.locked,
        "hidden": item.hidden,
        "color_label": color_label,
        "has_audio": has_audio,
        "mute_intent": u3_clip_edits::mute_intent(&project, &ids),
        "can_detach": u3_clip_edits::can_detach(&project, &ids),
        "can_slip": can_slip,
        "can_replace": can_replace,
        "can_download": can_download,
        "effects": crate::fx_inspector::names(item),
        "can_freeze": speed.is_some(),
        "speed_rate": speed.map(|s| s.rate),
        "speed_reverse": speed.map(|s| s.reverse),
        "has_ramp": speed.is_some_and(|s| s.ramp.is_some()),
        "fade_in": fade_in,
        "fade_out": fade_out,
        "markers_inside": markers_inside,
        "volume": volume,
        "keyframe_lanes": keyframe_lanes,
    }))
}

/// What the timeline shows about clips that the project file alone does not say.
fn readouts(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let (project, _) = session.project();
    let missing = crate::w2_project_recovery::missing_media(&project, &session.dir).unwrap_or_default();
    let (mut pending, mut effects, mut ramps) = (Vec::new(), BTreeMap::new(), BTreeMap::new());
    for item in project.tracks.iter().flat_map(|track| &track.items) {
        if crate::graphic_edit::pending(item) { pending.push(&item.id); }
        let names = crate::fx_inspector::names(item);
        if !names.is_empty() { effects.insert(&item.id, names); }
        if let Some(points) = ramp_points(item) { ramps.insert(&item.id, points); }
    }
    Ok(json!({"missing": missing, "pending": pending, "effects": effects, "ramps": ramps}))
}

/// Source seconds at even steps through a clip whose speed changes.
fn ramp_points(item: &plastic_core::model::Item) -> Option<Vec<f64>> {
    let (Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. }) = &item.content else { return None };
    speed.ramp?;
    let length = item.end - item.start;
    Some((0..=RAMP_POINTS).map(|step| {
        let at = item.start + Time((i128::from(length.0) * i128::from(step) / i128::from(RAMP_POINTS)) as i64);
        plastic_core::motion::source_span(*speed, *src_in, item.start, item.end, (at, at)).0.secs()
    }).collect())
}

/// The media a clip needs, with its cutout and the files that a graphic draws.
fn media_needed(project: &Project, item: &plastic_core::model::Item) -> BTreeSet<String> {
    let matte = panels::look_of(item).and_then(|look| look.matte.as_ref()).map(|matte| matte.media.clone());
    let mut needed: BTreeSet<String> = item.content.media_sources().map(str::to_owned).chain(matte).collect();
    for id in needed.clone() {
        if let Some(MediaKind::Code { assets, .. }) = project.media.get(&id).map(|media| &media.kind) {
            needed.extend(assets.values().map(|asset| asset.media().to_owned()));
        }
    }
    needed
}

fn copy_into_clipboard(session: &session::Session, project: &Project, ids: &[String]) -> usize {
    let clips = editing::copy_items(project, ids);
    if clips.is_empty() { return 0; }
    let kinds: Vec<TrackKind> = clips.iter()
        .map(|(track_id, item)| {
            project.tracks.iter().find(|t| &t.id == track_id).map_or_else(|| item.content.track_kind(), |t| t.kind)
        })
        .collect();
    let mut source_media = BTreeMap::new();
    for (_, item) in &clips {
        for media_id in media_needed(project, item) {
            if let Some(media) = project.media.get(&media_id) {
                source_media.entry(media_id).or_insert_with(|| media.clone());
            }
        }
    }
    let count = clips.len();
    let mut cb = lock(&CLIPBOARD);
    cb.clips = clips;
    cb.kinds = kinds;
    cb.source_dir = Some(session.dir.clone());
    cb.source_project = Some(session.id.clone());
    cb.source_media = source_media;
    count
}

fn copy(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip to copy.");
    let (project, _) = session.project();
    let count = copy_into_clipboard(&session, &project, &ids);
    anyhow::ensure!(count > 0, "None of the selected clips exist anymore.");
    Ok(json!({"count": count}))
}

fn keyframe_copy(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let property = parse_key_prop(control::text(params, "property")?)?;
    let (project, _) = session.project();
    let (ti, ii) = ops::find(&project, item_id).context("Clip not found.")?;
    let copied = workflow::copy_keyframes(&project.tracks[ti].items[ii], property)
        .context("This property has no keyframes to copy.")?;
    let count = copied.keyframes.len();
    set_keyframe_clipboard(copied);
    Ok(json!({"property": property, "count": count}))
}

fn timecode(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let text = control::text(params, "text")?;
    let current = params["current"].as_u64().unwrap_or(0);
    let (project, _) = session.project();
    let total = frame_count(&project);
    // The phone's clock shows frames after a dot, so that has to work here too.
    let frame = pro_transport::parse_timecode(&text.replace('.', ":"), current, project.canvas.fps, total)
        .map_err(|message| anyhow::anyhow!("{message}"))?;
    Ok(json!({"frame": frame, "smpte": pro_transport::smpte(frame, project.canvas.fps)}))
}

fn nav(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let kind = control::text(params, "kind")?;
    let frame = params["frame"].as_u64().unwrap_or(0);
    let (project, _) = session.project();
    let fps = project.canvas.fps;
    let total = frame_count(&project);
    let found = match kind {
        "prev_edit" | "next_edit" => {
            let points = pro_transport::edit_points(&project, fps, total);
            pro_transport::neighbor(&points, frame, kind == "next_edit")
        }
        "prev_marker" | "next_marker" => {
            let mut points: Vec<u64> = project.markers.iter()
                .map(|m| m.at.frame_ceil(fps).min(total.saturating_sub(1)))
                .collect();
            points.sort_unstable();
            points.dedup();
            pro_transport::neighbor(&points, frame, kind == "next_marker")
        }
        "prev_key" | "next_key" => {
            let item_id = control::text(params, "item")?;
            let property = parse_key_prop(control::text(params, "property")?)?;
            let (ti, ii) = ops::find(&project, item_id).context("Clip not found.")?;
            let item = &project.tracks[ti].items[ii];
            let lane = panels::look_of(item)
                .and_then(|look| look.keyframes.iter().find(|k| k.property == property))
                .context("This property has no keyframes.")?;
            w2_keyframe_lanes::lane_target(item, lane, frame, fps, kind == "next_key")
        }
        _ => anyhow::bail!("Unknown navigation target \"{kind}\"."),
    };
    let message = match (found, kind) {
        (Some(_), _) => None,
        (None, "prev_marker" | "next_marker") => Some("No more markers in this direction."),
        (None, "prev_key" | "next_key") => Some("No more keyframes in this direction."),
        (None, _) => Some("No more edit points in this direction."),
    };
    Ok(json!({"frame": found, "found": found.is_some(), "message": message}))
}

fn cut_info(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let frame = params["frame"].as_u64().unwrap_or(0);
    let selected = ids_param(params);
    let (project, _) = session.project();
    let at = Time::of_frame(frame, project.canvas.fps);
    let tolerance = cut_reach(&project, params, 8.);
    let found = u3_track_edits::transition_at_playhead(&project, at, tolerance, &selected);
    Ok(match found {
        Some((focus, add)) => json!({"found": true, "focus": focus, "has_transition": add.is_none()}),
        None => json!({"found": false}),
    })
}

fn compatible_replacement_kind(item: &plastic_core::model::Item, kind: &MediaKind) -> bool {
    match (&item.content, kind) {
        (Content::Video { .. }, MediaKind::Video { .. }) => true,
        (Content::Image { .. }, MediaKind::Image { .. }) => true,
        (Content::Audio { .. }, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }) => true,
        _ => false,
    }
}

fn replace_candidates(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let (project, _) = session.project();
    let (ti, ii) = ops::find(&project, item_id).context("Clip not found.")?;
    let item = &project.tracks[ti].items[ii];
    let mut assets: Vec<_> = project.media.iter()
        .filter(|(id, asset)| {
            compatible_replacement_kind(item, &asset.kind)
                && project.media_path(&session.dir, id).is_some_and(|path| path.is_file())
        })
        .collect();
    assets.sort_by(|(a, left), (b, right)| (&left.name, a).cmp(&(&right.name, b)));
    let needed = match fx_sound::speed_of(item) {
        Some(speed) => speed.constant(&item.id).ok().map(|rate| ((item.end - item.start).secs() * f64::from(rate)).max(0.0)),
        None => None,
    };
    let needed_flicks = needed.and_then(Time::try_from_secs);
    let kind_label = match &item.content {
        Content::Video { .. } => "video",
        Content::Image { .. } => "image",
        Content::Audio { .. } => "audio",
        _ => "other",
    };
    let has_audio_override = matches!(&item.content, Content::Video { audio_source: Some(_), .. });
    let list: Vec<Value> = assets.into_iter().map(|(id, asset)| {
        let duration = match &asset.kind {
            MediaKind::Video { duration, .. } | MediaKind::Audio { duration } => Some(duration.0),
            MediaKind::Image { .. } | MediaKind::Code { .. } => None,
        };
        let too_short = match (duration, needed_flicks) {
            (Some(dur), Some(need)) => dur < need.0,
            _ => false,
        };
        json!({
            "id": id,
            "name": asset.name,
            "duration": duration,
            "needed": needed_flicks.map(|t| t.0),
            "too_short": too_short,
        })
    }).collect();
    Ok(json!({
        "candidates": list,
        "needed_secs": needed,
        "needed_flicks": needed_flicks.map(|t| t.0),
        "kind": kind_label,
        "has_audio_override": has_audio_override,
    }))
}

// MARK: Jobs (silence removal, audio cleanup, clip download)

// MARK: Editing tools (`edit.timeline.*`)

/// What a tool that is still being dragged would do, by the same rules as the edit. Nothing is saved.
/// `delta` is the movement the project accepts, which can be less than the finger asked for.
fn trial(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let (project, _) = session.project();
    trial_of(&project, params)
}

fn trial_of(project: &Project, params: &Value) -> Result<Value> {
    let tool = control::text(params, "tool")?;
    let id = control::text(params, "item")?;
    let (ti, ii) = ops::find(project, id).context("Clip not found.")?;
    let item = &project.tracks[ti].items[ii];
    let mut extra = json!({});
    let op = match tool {
        "ripple_start" | "ripple_end" => pro_tools::ripple_op(project, id, tool == "ripple_start", time_param(params, "to")?.max(Time::ZERO))?,
        "roll" => pro_tools::roll_op(project, id, control::text(params, "right")?, time_param(params, "to")?.max(Time::ZERO))?,
        "slip" => pro_tools::slip_op(project, id, time_param(params, "shift")?)?,
        "key" => {
            let property = parse_key_prop(control::text(params, "property")?)?;
            let selection = workflow::KeySelection::new(id.into(), property, time_param(params, "time")?);
            let frames = clamped_key_frames(project, &selection, params)?;
            let (op, moved) = workflow::move_key_by_frames(project, &selection, frames, project.canvas.fps)?;
            extra = json!({"frames": frames, "time": moved.time().0});
            op
        }
        other => anyhow::bail!("Unknown timeline tool \"{other}\"."),
    };
    let mut after = project.clone();
    ops::apply(&mut after, &op)?;
    let (tj, ij) = ops::find(&after, id).context("Clip not found.")?;
    let next = &after.tracks[tj].items[ij];
    extra["delta"] = json!(match tool {
        "ripple_start" => ((item.end - item.start) - (next.end - next.start)).0,
        "ripple_end" | "roll" => (next.end - item.end).0,
        "slip" => slipped(item, next),
        _ => 0,
    });
    extra["ops"] = json!([nearest_moves(op)]);
    Ok(extra)
}

/// How far a slip moved what the clip shows, in timeline time.
fn slipped(before: &plastic_core::model::Item, after: &plastic_core::model::Item) -> i64 {
    let source = |item: &plastic_core::model::Item| match &item.content {
        Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. } => (src_in.0, *speed),
        _ => Default::default(),
    };
    let ((from, speed), (to, _)) = (source(before), source(after));
    let rate = if speed.rate.is_finite() && speed.rate > 0. { f64::from(speed.rate) } else { 1. };
    ((if speed.reverse { to - from } else { from - to }) as f64 / rate).round() as i64
}

/// A ripple moves every later clip. While the finger moves, the phone needs only the ones it can see.
fn nearest_moves(op: Op) -> Op {
    let Op::Batch { mut ops } = op else { return op };
    let most = MAX_TRIAL_MOVES + 2; // The trim is one op, or two at the start of a clip.
    if ops.len() > most {
        // A longer clip moves the others away first, so there the nearest ones come last.
        if matches!(ops[0], Op::Move { .. }) { ops.drain(..ops.len() - most); } else { ops.truncate(most); }
    }
    Op::Batch { ops }
}

fn ripple(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item = control::text(params, "item")?;
    let start_edge = match control::text(params, "edge")? {
        "start" => true,
        "end" => false,
        other => anyhow::bail!("edge must be \"start\" or \"end\", not \"{other}\"."),
    };
    let to = time_param(params, "to")?.max(Time::ZERO);
    let answer = apply_op(&session, remote, params, "Ripple trim", |project| {
        let op = pro_tools::ripple_op(project, item, start_edge, to)?;
        locked_message(project, &op)?;
        Ok(op)
    })?;
    Ok(selects_nothing(answer))
}

fn roll(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let left = control::text(params, "left")?;
    let right = control::text(params, "right")?;
    let to = time_param(params, "to")?.max(Time::ZERO);
    apply_op(&session, remote, params, "Roll cut", |project| {
        let op = pro_tools::roll_op(project, left, right, to)?;
        locked_message(project, &op)?;
        Ok(op)
    })
}

fn slip(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item = control::text(params, "item")?;
    let shift = time_param(params, "shift")?;
    apply_op(&session, remote, params, "Slip clip", |project| {
        let op = pro_tools::slip_op(project, item, shift)?;
        locked_message(project, &op)?;
        Ok(op)
    })
}

fn split(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    let at = time_param(params, "at")?;
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Split");
    session.change_extra(remote, op_id, label, |project| {
        let op = if ids.is_empty() {
            let under = |(_, item): &(&plastic_core::model::Track, &plastic_core::model::Item)| !matches!(item.content, Content::Caption { .. }) && item.start < at && at < item.end;
            let clips = || project.tracks.iter().flat_map(|t| t.items.iter().map(move |item| (t, item)));
            // The video itself, and not a title that happens to lie over it.
            let first = clips().filter(under).filter(|(_, item)| magnet::is_picture(item)).last().or_else(|| clips().find(under))
                .context("Nothing to split. Put the playhead inside a clip.")?;
            anyhow::ensure!(!first.0.locked, "Track \"{}\" is locked. Unlock it first.", first.0.name);
            Op::Split { item: first.1.id.clone(), at }
        } else if ids.len() == 1 {
            let op = Op::Split { item: ids[0].clone(), at };
            locked_message(project, &op)?;
            op
        } else {
            editing::split_selection(project, &ids, at).map_err(|msg| anyhow::anyhow!("{msg}"))?
        };
        let clips = if let Op::Batch { ops } = &op { ops.len() } else { 1 };
        let state = prepare_project_edit(project, &op)?;
        let extra = noted(json!({}), (clips > 1).then(|| format!("Split {}.", editing::count(clips, "clip"))));
        Ok((state.project, state.selected, extra))
    })
}

fn split_markers(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item = control::text(params, "item")?;
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Split at markers");
    session.change_extra(remote, op_id, label, |project| {
        let op = editing::split_at_markers_op(project, item)
            .context("No markers fall inside this clip on an unlocked track.")?;
        let pieces = if let Op::Batch { ops } = &op { ops.len() + 1 } else { 0 };
        let state = prepare_project_edit(project, &op)?;
        let extra = noted(json!({}), (pieces > 0).then(|| format!("Split into {pieces} clips at markers.")));
        // No clip to go on with, so nothing is selected.
        Ok((state.project, None, extra))
    })
}

fn trim_playhead(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let edge = control::text(params, "edge")?;
    let at = time_param(params, "at")?;
    apply_op(&session, remote, params, "Trim to playhead", |project| {
        let (ti, ii) = ops::find(project, item_id).context("Clip not found.")?;
        let track = &project.tracks[ti];
        anyhow::ensure!(!track.locked, "Track \"{}\" is locked. Unlock it first.", track.name);
        let item = &track.items[ii];
        anyhow::ensure!(item.start < at && at < item.end, "Move the playhead inside the clip first.");
        Ok(match edge {
            "start" => Op::TrimStart { item: item_id.into(), start: at },
            "end" => Op::TrimEnd { item: item_id.into(), end: at },
            other => anyhow::bail!("edge must be \"start\" or \"end\", not \"{other}\"."),
        })
    })
}

fn delete_clips(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip to delete.");
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Delete");
    session.change_extra(remote, op_id, label, |project| {
        let (op, kept) = editing::delete_selection(project, &ids).map_err(|msg| anyhow::anyhow!("{msg}"))?;
        let deleted = match &op { Op::Batch { ops } => ops.len(), _ => 1 };
        let state = prepare_project_edit(project, &op)?;
        let extra = noted(
            json!({"locked_skipped": kept}),
            (kept > 0).then(|| format!("Deleted {}. {} {} kept.", editing::count(deleted, "clip"),
                editing::count(kept, "locked clip"), if kept == 1 { "was" } else { "were" })),
        );
        Ok((state.project, state.selected, extra))
    })
}

fn ripple_delete(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip to ripple delete.");
    apply_op(&session, remote, params, "Ripple delete", |project| {
        let ranges: Vec<(Time, Time)> = ids.iter()
            .filter_map(|id| ops::find(project, id))
            .map(|(ti, ii)| {
                let item = &project.tracks[ti].items[ii];
                (item.start, item.end)
            })
            .collect();
        anyhow::ensure!(!ranges.is_empty(), "None of the selected clips exist anymore.");
        let op = Op::RippleDelete { ranges };
        locked_message(project, &op)?;
        Ok(op)
    })
}

/// An edit of the main video with "Close gaps" on. The clip stays selected when it is still there.
fn main_edit(remote: &Arc<Remote>, params: &Value, label: &str, edit: impl Fn(&Project, &Value) -> Result<Project>) -> Result<Value> {
    let session = session(remote, params)?;
    session.change(remote, control::text(params, "op")?, params["label"].as_str().unwrap_or(label), |project| {
        let next = edit(project, params)?;
        let item = params["item"].as_str().filter(|id| ops::find(&next, id).is_some()).map(str::to_owned);
        Ok((next, item))
    })
}

fn close_gap(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let track_id = control::text(params, "track")?;
    let at = time_param(params, "at")?;
    let start = time_param(params, "start")?;
    let end = time_param(params, "end")?;
    let answer = apply_op(&session, remote, params, "Delete gap", |project| {
        let track = project.tracks.iter().find(|t| t.id == track_id).context("Track not found.")?;
        anyhow::ensure!(!track.locked, "Track \"{}\" is locked. Unlock it first.", track.name);
        u3_track_edits::close_gap_op(track, at, (start, end))
            .context("The gap changed. Select it again.")
    })?;
    Ok(selects_nothing(answer))
}

fn cut(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip to cut.");
    apply_op(&session, remote, params, "Cut", |project| {
        let op = editing::cut_op(project, &ids).context("These clips are on a locked track, or gone.")?;
        // In here, because a request that is sent again after a lost answer finds the clips gone already.
        copy_into_clipboard(&session, project, &ids);
        Ok(op)
    })
}

/// True when both paths hold the same file, or copies of it.
fn same_contents(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) && a == b { return true; }
    let (Ok(mut a), Ok(mut b)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let length = |file: &std::fs::File| file.metadata().ok().map(|meta| meta.len());
    if length(&a).is_none() || length(&a) != length(&b) { return false; }
    let (mut left, mut right) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let Ok(count) = std::io::Read::read(&mut a, &mut left) else { return false };
        if count == 0 { return true; }
        if std::io::Read::read_exact(&mut b, &mut right[..count]).is_err() || left[..count] != right[..count] { return false; }
    }
}

/// Makes sure that `target` has each copied media file, and says at which path. IDs come from file names, so
/// the same ID in two projects often means two different files. Only the contents can tell.
fn carry_files_tracking(
    source_dir: &Path, source_media: &BTreeMap<String, Media>, target_dir: &Path, target: &Project,
) -> Result<(BTreeMap<String, PathBuf>, Vec<PathBuf>)> {
    let media_dir = target_dir.join("media");
    if let Ok(meta) = std::fs::symlink_metadata(&media_dir) {
        anyhow::ensure!(meta.file_type().is_dir(), "The project's media folder cannot be a link.");
    }
    let mut paths = BTreeMap::new();
    let mut created = Vec::new();
    let cleanup = |files: &[PathBuf]| {
        for file in files {
            let _ = std::fs::remove_file(file);
        }
    };
    for (id, media) in source_media {
        let source = source_dir.join(&media.path);
        if !source.is_file() {
            // A graphic's source is in the project file, so it needs no file of its own.
            if !matches!(media.kind, MediaKind::Code { .. }) {
                cleanup(&created);
                anyhow::bail!("\"{}\" is missing. Relink it in the project it was copied from, then copy again.", media.name);
            }
            continue;
        }
        if let Some(there) = target.media.get(id)
            && same_contents(&source, &target_dir.join(&there.path))
        {
            paths.insert(id.clone(), there.path.clone());
            continue;
        }
        let name = media.path.file_name().map_or_else(|| "asset".into(), |name| name.to_string_lossy());
        for number in 1.. {
            let prefix = if number == 1 { format!("pasted-{id}") } else { format!("pasted-{id}-{number}") };
            let relative = PathBuf::from("media").join(upload::clean_filename(&format!("{prefix}-{name}")));
            let path = target_dir.join(&relative);
            if path.symlink_metadata().is_ok() && !same_contents(&source, &path) { continue; }
            if path.symlink_metadata().is_err() {
                if let Err(error) = std::fs::create_dir_all(&media_dir) {
                    cleanup(&created);
                    return Err(error.into());
                }
                let size = source.metadata().map(|meta| meta.len()).unwrap_or(0);
                if let Err(error) = upload::ensure_space(&media_dir, size) {
                    cleanup(&created);
                    return Err(error);
                }
                // A half-written copy must never look like the finished file.
                let part = media_dir.join(format!(".paste-{}-{}", std::process::id(), STAGE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
                if let Err(error) = std::fs::copy(&source, &part).and_then(|_| std::fs::rename(&part, &path)) {
                    let _ = std::fs::remove_file(&part);
                    cleanup(&created);
                    return Err(error).with_context(|| format!("Could not copy \"{}\" into this project", media.name));
                }
                created.push(path);
            }
            paths.insert(id.clone(), relative);
            break;
        }
    }
    Ok((paths, created))
}

#[cfg(test)]
fn carry_files(source_dir: &Path, source_media: &BTreeMap<String, Media>, target_dir: &Path, target: &Project) -> Result<BTreeMap<String, PathBuf>> {
    carry_files_tracking(source_dir, source_media, target_dir, target).map(|(paths, _)| paths)
}

/// Adds the copied media to `target` and returns the ID that each has there. An ID that already means another
/// file stays as it is, and the copied media gets a free one.
fn carry_media(source_media: &BTreeMap<String, Media>, paths: &BTreeMap<String, PathBuf>, target: &mut Project) -> Result<BTreeMap<String, String>> {
    let mut ids = BTreeMap::new();
    // Graphics last: they name the other media.
    let (graphics, files): (Vec<_>, Vec<_>) = source_media.iter().partition(|(_, media)| matches!(media.kind, MediaKind::Code { .. }));
    for (id, media) in files.into_iter().chain(graphics) {
        let mut media = media.clone();
        if let Some(path) = paths.get(id) { media.path = path.clone(); }
        if let MediaKind::Code { assets, .. } = &mut media.kind {
            for asset in assets.values_mut() {
                if let Some(next) = ids.get(asset.media()) { *asset = asset.clone().with_media(next); }
            }
        }
        let same = |there: &Media| there.path == media.path && there.kind == media.kind;
        let there = target.media.get(id).filter(|there| same(there)).map(|_| id.clone())
            .or_else(|| target.media.iter().find(|(_, there)| same(there)).map(|(id, _)| id.clone()));
        let next = match there {
            Some(there) => there,
            None => {
                let free = std::iter::once(id.clone()).chain((2..).map(|number| format!("{id}-{number}")))
                    .find(|id| !target.media.contains_key(id)).expect("free media id");
                ops::add_media(target, &free, media)?;
                free
            }
        };
        ids.insert(id.clone(), next);
    }
    Ok(ids)
}

fn use_media_ids(item: &mut plastic_core::model::Item, ids: &BTreeMap<String, String>) {
    let swap = |id: &mut String| if let Some(next) = ids.get(id.as_str()) { next.clone_into(id) };
    match &mut item.content {
        Content::Video { media, audio_source, look, .. } => {
            swap(media);
            if let Some(source) = audio_source { swap(source); }
            if let Some(matte) = &mut look.matte { swap(&mut matte.media); }
        }
        Content::Image { media, look, .. } | Content::Code { media, look, .. } => {
            swap(media);
            if let Some(matte) = &mut look.matte { swap(&mut matte.media); }
        }
        Content::Audio { media, .. } => swap(media),
        _ => {}
    }
}

fn paste(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let at = time_param(params, "at")?.max(Time::ZERO);
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Paste");
    let (clips, kinds, source_dir, source_project, source_media) = {
        let cb = lock(&CLIPBOARD);
        anyhow::ensure!(!cb.clips.is_empty(), "Nothing to paste. Copy a clip first.");
        (cb.clips.clone(), cb.kinds.clone(), cb.source_dir.clone(), cb.source_project.clone(), cb.source_media.clone())
    };
    let cross_project = source_project.as_deref() != Some(session.id.as_str());
    let (paths, created) = match &source_dir {
        Some(source_dir) if cross_project => carry_files_tracking(source_dir, &source_media, &session.dir, &session.project().0)?,
        _ => (BTreeMap::new(), Vec::new()),
    };
    let ran = std::sync::atomic::AtomicBool::new(false);
    let result = session.change_extra(remote, op_id, label, |project| {
        ran.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut next = project.clone();
        let ids = if cross_project { carry_media(&source_media, &paths, &mut next)? } else { BTreeMap::new() };
        // Map clips whose original track id doesn't exist in this project to an unlocked track of the same kind (or add one).
        let mut mapped: editing::Clip = Vec::with_capacity(clips.len());
        let mut track_map: BTreeMap<String, String> = BTreeMap::new();
        for ((orig_track, item), kind) in clips.iter().zip(kinds.iter().copied()) {
            // In another project the same track ID can be a track of another kind, or a locked one.
            let exists = next.tracks.iter().any(|t| &t.id == orig_track && (!cross_project || (t.kind == kind && !t.locked)));
            let target_track = if exists {
                orig_track.clone()
            } else if let Some(existing) = track_map.get(orig_track) {
                existing.clone()
            } else if let Some(found) = next.tracks.iter().find(|t| t.kind == kind && !t.locked) {
                let id = found.id.clone();
                track_map.insert(orig_track.clone(), id.clone());
                id
            } else {
                let id = next_track_id(&next);
                let name = if kind == TrackKind::Audio { "Audio" } else { "Video" };
                ops::apply(&mut next, &Op::AddTrack { id: id.clone(), name: name.into(), kind, index: usize::MAX })?;
                track_map.insert(orig_track.clone(), id.clone());
                id
            };
            let mut item = item.clone();
            use_media_ids(&mut item, &ids);
            mapped.push((target_track, item));
        }
        let op = editing::paste_op(&next, &mapped, at)
            .context("Every destination track is locked. Unlock a track first.")?;
        let before = next.clone();
        let state = prepare_project_edit(&next, &op)?;
        let new = editing::added_items(&before, &state.project, &op).unwrap_or_default();
        let selected = new.first().cloned().or(state.selected);
        let left_out = if new.is_empty() { 0 } else { clips.len().saturating_sub(new.len()) };
        let extra = noted(
            json!({"cross_project": cross_project, "added": new}),
            if left_out > 0 {
                Some(format!("Pasted {}. {} left out, because the track is locked or gone.", editing::count(new.len(), "clip"), editing::count(left_out, "clip")))
            } else {
                cross_project.then(|| format!("Pasted {} from another project.", editing::count(new.len(), "clip")))
            },
        );
        Ok((state.project, selected, extra))
    });
    if result.is_err() || !ran.load(std::sync::atomic::Ordering::Relaxed) {
        for file in created {
            let _ = std::fs::remove_file(file);
        }
    }
    result
}

fn paste_effects(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip to paste effects onto.");
    let source = lock(&CLIPBOARD).clips.first().map(|(_, item)| item.clone())
        .context("Nothing copied. Copy a clip first.")?;
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Paste effects");
    session.change_extra(remote, op_id, label, |project| {
        let (op, clips) = editing::paste_effects_op(project, &source, &ids)
            .context("None of the selected clips on unlocked tracks can take these effects.")?;
        let state = prepare_project_edit(project, &op)?;
        let extra = noted(
            json!({"clips_updated": clips}),
            (clips > 0).then(|| format!("Effects from \"{}\" pasted to {}.", source.name, editing::count(clips, "clip"))),
        );
        Ok((state.project, state.selected, extra))
    })
}

fn duplicate(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip to duplicate.");
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Duplicate");
    session.change_extra(remote, op_id, label, |project| {
        let op = editing::duplicate_op(project, &ids)
            .context("These clips are on a locked track.")?;
        let state = prepare_project_edit(project, &op)?;
        let new = editing::added_items(project, &state.project, &op).unwrap_or_default();
        let selected = new.first().cloned().or(state.selected);
        Ok((state.project, selected, json!({"added": new})))
    })
}

fn nudge(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    let frames = params["frames"].as_i64().context("frames must be an integer.")?;
    anyhow::ensure!(frames != 0 && frames.abs() <= 10_000, "frames must be between -10000 and 10000.");
    apply_op(&session, remote, params, "Nudge", |project| {
        let step = Time::of_frame(1, project.canvas.fps).0;
        let delta = Time(step.checked_mul(frames).context("Nudge distance is too large.")?);
        editing::move_selection(project, &ids, delta)
            .context("Nothing moved. The clips may be locked or already at the start.")
    })
}

fn mute_clips(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip.");
    apply_op(&session, remote, params, "Mute clips", |project| {
        u3_clip_edits::mute_op(project, &ids)
            .context("None of the selected clips on unlocked tracks have sound.")
    })
}

fn detach_audio(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids = ids_param(params);
    anyhow::ensure!(!ids.is_empty(), "Select at least one video clip.");
    let answer = apply_op(&session, remote, params, "Detach audio", |project| {
        u3_clip_edits::detach_op(project, &ids)
            .context("Cannot detach audio. Check that the clip has sound, is unlocked, and is not half of a jump-cut crossfade.")
    })?;
    Ok(selects_nothing(answer))
}

fn label(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item = control::text(params, "item")?;
    let label_name = if params["label_color"].is_null() {
        None
    } else {
        let name = control::text(params, "label_color")?;
        anyhow::ensure!(pro_timeline::label_color(name).is_some(), "Unknown label colour \"{name}\".");
        Some(name)
    };
    apply_op(&session, remote, params, "Clip colour", |project| {
        let op = pro_timeline::label_op(item, label_name);
        locked_message(project, &op)?;
        Ok(op)
    })
}

fn fade(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let incoming = params["incoming"].as_bool().context("incoming must be true or false.")?;
    let raw = params["flicks"].as_i64().context("flicks must be an integer.")?;
    apply_op(&session, remote, params, if incoming { "Fade in" } else { "Fade out" }, |project| {
        let (ti, ii) = ops::find(project, item_id).context("Clip not found.")?;
        let track = &project.tracks[ti];
        anyhow::ensure!(!track.locked, "Track \"{}\" is locked. Unlock it first.", track.name);
        let item = &track.items[ii];
        let other = pro_timeline::stored_fade(item, !incoming);
        let max_len = (item.end.0 - item.start.0 - other.0).max(0);
        let clamped = Time(raw.clamp(0, max_len));
        if pro_timeline::stored_fade(item, incoming) == clamped { return Ok(Op::Batch { ops: vec![] }); }
        pro_timeline::fade_op(item, incoming, clamped).context("This clip has no sound.")
    })
}

fn clip_hide(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item = control::text(params, "item")?;
    let hidden = params["hidden"].as_bool().context("hidden must be true or false.")?;
    apply_op(&session, remote, params, if hidden { "Hide clip" } else { "Show clip" }, |project| {
        let op = Op::Patch { item: item.into(), set: json!({"hidden": hidden}) };
        locked_message(project, &op)?;
        Ok(op)
    })
}

fn clip_freeze(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let ids: BTreeSet<String> = ids_param(params).into_iter().collect();
    let item = control::text(params, "item")?;
    let at = time_param(params, "at")?;
    let hold_secs = params["hold_secs"].as_f64().unwrap_or(1.0);
    anyhow::ensure!(hold_secs.is_finite() && (MIN_FREEZE_SECS..=MAX_FREEZE_SECS).contains(&hold_secs),
        "Hold length must be between {MIN_FREEZE_SECS} and {MAX_FREEZE_SECS} seconds.");
    apply_op(&session, remote, params, "Freeze frame", |project| {
        let hold = fx_sound::hold_time(hold_secs, project.canvas.fps);
        let selection = if ids.is_empty() { BTreeSet::from([item.to_owned()]) } else { ids.clone() };
        let op = fx_sound::freeze_edit(project, &selection, item, at, hold)
            .context("Move the playhead inside a video or audio clip to freeze a frame.")?;
        locked_message(project, &op)?;
        Ok(op)
    })
}

fn clip_speed(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item = control::text(params, "item")?;
    let ids: BTreeSet<String> = ids_param(params).into_iter().collect();
    let selection = if ids.is_empty() { BTreeSet::from([item.to_owned()]) } else { ids };
    let pace = if let Some(ramp) = params["ramp"].as_u64() {
        anyhow::ensure!((ramp as usize) < fx_sound::RAMPS.len(), "Unknown speed ramp.");
        fx_sound::Pace::Ramp(ramp as usize)
    } else {
        let rate = params["rate"].as_f64().context("rate or ramp is required.")?;
        anyhow::ensure!(rate.is_finite() && (MIN_SPEED_RATE..=MAX_SPEED_RATE).contains(&rate),
            "Speed must be between {MIN_SPEED_RATE}× and {MAX_SPEED_RATE}×.");
        fx_sound::Pace::Constant(rate as f32)
    };
    apply_op(&session, remote, params, "Clip speed", |project| {
        let op = fx_sound::speed_edit(project, &selection, item, pace).map_err(|msg| anyhow::anyhow!("{msg}"))?;
        locked_message(project, &op)?;
        Ok(op)
    })
}

fn volume(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    apply_op(&session, remote, params, "Volume", |project| {
        let (ti, ii) = ops::find(project, item_id).context("Clip not found.")?;
        let track = &project.tracks[ti];
        anyhow::ensure!(!track.locked, "Track \"{}\" is locked. Unlock it first.", track.name);
        let item = &track.items[ii];
        anyhow::ensure!(item.content.sound().is_some(), "This clip has no sound.");
        let field = if matches!(item.content, Content::Video { .. }) { "audio" } else { "gain" };
        if let Some(vol) = params["volume"].as_f64() {
            anyhow::ensure!(vol.is_finite() && (0.0..=MAX_VOLUME).contains(&vol), "Volume must be between 0% and 200%.");
            return Ok(Op::Patch { item: item_id.into(), set: json!({(field): {"volume": vol.round() as u16}}) });
        }
        if let Some(keys_val) = params.get("keyframes") {
            if keys_val.is_null() {
                return Ok(Op::Patch { item: item_id.into(), set: json!({(field): {"fx": {"volumeKeyframes": null}}}) });
            }
            let arr = keys_val.as_array().context("keyframes must be an array or null.")?;
            anyhow::ensure!(arr.len() <= MAX_VOLUME_KEYS, "A clip can hold at most {MAX_VOLUME_KEYS} volume keyframes.");
            let len = item.end - item.start;
            let mut keys = Vec::with_capacity(arr.len());
            for entry in arr {
                let t = entry["time"].as_i64().context("Each keyframe needs a time in flicks.")?;
                let v = entry["value"].as_f64().context("Each keyframe needs a value from 0 to 200.")?;
                anyhow::ensure!(v.is_finite() && (0.0..=MAX_VOLUME).contains(&v), "Volume keyframe must be between 0% and 200%.");
                anyhow::ensure!(t >= 0 && t <= len.0, "Volume keyframe must stay inside the clip.");
                keys.push(Keyframe { time: Time(t), value: v as f32, ease: None });
            }
            keys.sort_by_key(|k| k.time);
            let serialized = if keys.is_empty() {
                Value::Null
            } else {
                let packed = Keys::<MAX_VOLUME_KEYS>::new(&keys).context("Invalid volume keyframes.")?;
                serde_json::to_value(packed)?
            };
            return Ok(Op::Patch { item: item_id.into(), set: json!({(field): {"fx": {"volumeKeyframes": serialized}}}) });
        }
        anyhow::bail!("Provide volume or keyframes.");
    })
}

fn apply_replacement(
    project: &Project,
    item_id: &str,
    media_id: &str,
    start: Time,
    allow_shorter: bool,
    use_new_audio: bool,
) -> Result<Project> {
    let (row, index) = ops::find(project, item_id).context("Clip not found.")?;
    let original = &project.tracks[row].items[index];
    anyhow::ensure!(!project.tracks[row].locked, "Unlock the track before replacing this clip.");
    anyhow::ensure!(original.bound_matte().is_none(), "This clip is a cutout of another clip. Replace that clip instead.");
    if !use_new_audio && let Some(refusal) = w2_replace_clip::refusal(project, original) {
        anyhow::bail!(refusal);
    }
    let kind = project.media.get(media_id).map(|m| &m.kind).context("Replacement media not found.")?;
    anyhow::ensure!(compatible_replacement_kind(original, kind), match &original.content {
        Content::Video { .. } => "Choose a video file to replace this video clip.",
        Content::Image { .. } => "Choose a picture to replace this picture clip.",
        Content::Audio { .. } => "Choose an audio file or a video with sound to replace this sound clip.",
        _ => "This clip type cannot be replaced.",
    });
    let mut next = project.clone();
    let names = |id: &str| next.media.get(id).map(|media| media.name.clone());
    let (old, new) = (original.content.media().and_then(names), names(media_id));
    let item = &mut next.tracks[row].items[index];
    // A name that the user gave stays.
    if old.is_some_and(|old| old == item.name) && let Some(new) = new { item.name = new; }
    if let Content::Image { media, .. } = &mut item.content {
        *media = media_id.to_owned();
        return Ok(next);
    }
    let (rate, duration) = match (&item.content, kind) {
        (Content::Video { speed, .. }, MediaKind::Video { duration, .. })
        | (Content::Audio { speed, .. }, MediaKind::Audio { duration })
        | (Content::Audio { speed, .. }, MediaKind::Video { duration, has_audio: true, .. }) => {
            (speed.constant(&item.id).context("Remove the speed ramp before replacing this clip.")?, *duration)
        }
        _ => anyhow::bail!("This media cannot replace the selected clip."),
    };
    let (s, e, new_end) = if let Some((s, e)) = w2_replace_clip::range_for(original, kind, start) {
        (s, e, original.end)
    } else if allow_shorter && start >= Time::ZERO && start < duration {
        let avail = Time(duration.0 - start.0);
        let new_len = Time::try_from_secs(avail.secs() / f64::from(rate))
            .filter(|t| *t >= Time::of_frame(1, project.canvas.fps))
            .context("The replacement file is too short.")?;
        (start, duration, Time(original.start.0 + new_len.0))
    } else {
        anyhow::bail!("Not enough source remains after that start point.");
    };
    match &mut item.content {
        Content::Video { media, src_in, speed, audio, audio_source, .. } => {
            let had_override = audio_source.is_some();
            if use_new_audio && had_override {
                *audio_source = None;
                *audio = matches!(kind, MediaKind::Video { has_audio: true, .. })
                    .then(|| audio.unwrap_or(plastic_core::model::Gain::UNITY));
            }
            if !matches!(kind, MediaKind::Video { has_audio: true, .. }) {
                *audio = None;
            }
            if !use_new_audio && had_override {
                anyhow::bail!("This clip has detached or processed audio; replace it after relinking the source audio.");
            }
            *media = media_id.to_owned();
            *src_in = s;
            speed.source_end = Some(e);
        }
        Content::Audio { media, src_in, speed, .. } => {
            *media = media_id.to_owned();
            *src_in = s;
            speed.source_end = Some(e);
        }
        _ => unreachable!(),
    }
    item.end = new_end;
    Ok(next)
}

/// A replacement that is shorter than the clip of the main video was. What follows comes closer.
fn without_gap(before: &Project, replaced: Project, id: &str) -> Result<Project> {
    let clip = |project: &Project| ops::find(project, id).map(|(row, index)| project.tracks[row].items[index].clone()).context("Clip not found.");
    let (old, new) = (clip(before)?, clip(&replaced)?);
    if new.end >= old.end || !magnet::is_main(before, id) { return Ok(replaced); }
    let mut next = magnet::trim(before, id, false, new.end)?;
    let (row, index) = ops::find(&next, id).context("Clip not found.")?;
    next.tracks[row].items[index] = new;
    Ok(next)
}

fn replace(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let media_id = control::text(params, "media")?;
    let start = time_param(params, "start")?.max(Time::ZERO);
    let allow_shorter = params["allow_shorter"].as_bool().unwrap_or(false);
    let use_new_audio = params["use_new_audio"].as_bool().unwrap_or(false);
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Replace clip");
    session.change(remote, op_id, label, |project| {
        anyhow::ensure!(project.media_path(&session.dir, media_id).is_some_and(|p| p.is_file()),
            "Replacement media file is missing.");
        let next = apply_replacement(project, item_id, media_id, start, allow_shorter, use_new_audio)?;
        let next = if params["close_gaps"] == true { without_gap(project, next, item_id)? } else { next };
        Ok((next, Some(item_id.to_owned())))
    })
}

// MARK: Tracks

fn next_track_id(project: &Project) -> String {
    (1..).map(|n| format!("track-{n}"))
        .find(|id| !project.tracks.iter().any(|t| &t.id == id))
        .expect("free track id")
}

fn track_add(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let (kind, default_name) = match control::text(params, "kind")? {
        "video" => (TrackKind::Video, "Video"),
        "audio" => (TrackKind::Audio, "Audio"),
        other => anyhow::bail!("Track kind must be \"video\" or \"audio\", not \"{other}\"."),
    };
    let name = params["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(default_name).to_owned();
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Add track");
    session.change_extra(remote, op_id, label, |project| {
        let id = next_track_id(project);
        // A new video track is for what goes over the video. At the bottom, nothing on it would show.
        let index = if kind == TrackKind::Video { magnet::overlay_index(project) } else { usize::MAX };
        let op = Op::AddTrack { id: id.clone(), name: name.clone(), kind, index };
        let state = prepare_project_edit(project, &op)?;
        Ok((state.project, state.selected, json!({"track": id})))
    })
}

fn track_set(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let track_id = control::text(params, "track")?;
    let name = if let Some(raw) = params["name"].as_str() {
        let trimmed = raw.trim();
        anyhow::ensure!(!trimmed.is_empty(), "Track name cannot be empty.");
        Some(trimmed.to_owned())
    } else {
        None
    };
    let visible = params["visible"].as_bool();
    let muted = params["muted"].as_bool();
    let locked = params["locked"].as_bool();
    let solo = params["solo"].as_bool();
    let index = params["index"].as_u64().map(|i| i as usize);
    apply_op(&session, remote, params, "Update track", |project| {
        anyhow::ensure!(project.tracks.iter().any(|t| t.id == track_id), "Track not found.");
        let clamped_index = index.map(|i| i.min(project.tracks.len().saturating_sub(1)));
        Ok(Op::SetTrack {
            track: track_id.into(),
            name: name.clone(),
            visible,
            muted,
            locked,
            solo,
            index: clamped_index,
        })
    })
}

fn track_delete(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let track_id = control::text(params, "track")?;
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Delete track");
    session.change(remote, op_id, label, |project| {
        let next = u3_track_edits::delete_track(project, track_id)
            .context("Track cannot be deleted. It may be locked or used by a locked layout track.")?;
        Ok((next, None))
    })
}

// MARK: Markers

fn next_marker_id(project: &Project) -> String {
    (1..).map(|n| format!("marker-{n}"))
        .find(|id| !project.markers.iter().any(|m| &m.id == id))
        .expect("free marker id")
}

fn marker_add(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let at = time_param(params, "at")?.max(Time::ZERO);
    let custom_name = params["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Add marker");
    session.change_extra(remote, op_id, label, |project| {
        let id = next_marker_id(project);
        let name = custom_name.clone().unwrap_or_else(|| format!("Marker {}", project.markers.len() + 1));
        let op = Op::Marker { marker: plastic_core::model::Marker { id: id.clone(), name, at } };
        let state = prepare_project_edit(project, &op)?;
        Ok((state.project, state.selected, json!({"marker": id})))
    })
}

fn marker_update(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let id = control::text(params, "id")?;
    let new_name = if let Some(raw) = params["name"].as_str() {
        let trimmed = raw.trim();
        anyhow::ensure!(!trimmed.is_empty(), "Marker name cannot be empty.");
        Some(trimmed.to_owned())
    } else {
        None
    };
    let new_at = opt_time_param(params, "at")?.map(|t| t.max(Time::ZERO));
    apply_op(&session, remote, params, "Edit marker", |project| {
        let existing = project.markers.iter().find(|m| m.id == id).context("Marker not found.")?;
        Ok(Op::Marker {
            marker: plastic_core::model::Marker {
                id: existing.id.clone(),
                name: new_name.clone().unwrap_or_else(|| existing.name.clone()),
                at: new_at.unwrap_or(existing.at),
            },
        })
    })
}

fn marker_delete(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let id = control::text(params, "id")?;
    apply_op(&session, remote, params, "Delete marker", |_| Ok(Op::RemoveMarker { id: id.into() }))
}

fn marker_delete_all(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    apply_op(&session, remote, params, "Delete all markers", |project| {
        anyhow::ensure!(!project.markers.is_empty(), "There are no markers to delete.");
        Ok(Op::Batch {
            ops: project.markers.iter().map(|m| Op::RemoveMarker { id: m.id.clone() }).collect(),
        })
    })
}

// MARK: Transitions

fn transition(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    if let Some(name) = params["preset"].as_str() {
        anyhow::ensure!(known_transition(name), "Unknown transition preset \"{name}\".");
    }
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Transition");
    session.change_extra(remote, op_id, label, |project| {
        let (focus, op) = transition_op(project, params)?;
        let existing = op.is_none();
        let next = match op {
            Some(op) => prepare_project_edit(project, &op)?.project,
            None => project.clone(),
        };
        Ok((next, Some(focus), json!({"existing": existing})))
    })
}

/// The edit that puts a transition on the cut near the playhead, and the clip that shows its settings. No edit
/// means that the cut has a transition already, and the phone asked for the default one.
fn transition_op(project: &Project, params: &Value) -> Result<(String, Option<Op>)> {
    let at = Time::of_frame(params["frame"].as_u64().unwrap_or(0), project.canvas.fps);
    let selected = ids_param(params);
    // The window looks 8 points around the playhead for its own transition, and 12 for one from the list.
    let tolerance = cut_reach(project, params, if params["preset"].is_null() { 8. } else { 12. });
    let near = u3_track_edits::transition_at_playhead(project, at, tolerance, &selected);
    let Some(name) = params["preset"].as_str() else {
        return near.context("Put the playhead on a cut between two clips.");
    };
    // Without a track, the cut decides: a title above it must not hide it.
    let row = match params["track"].as_str() {
        Some(id) => Some(project.tracks.iter().position(|track| track.id == id).context("Track not found.")?),
        None => near.map(|(focus, _)| focus).as_ref().or(selected.first()).and_then(|id| ops::find(project, id)).map(|(row, _)| row),
    };
    let (op, _) = row.and_then(|row| panels::transition_catalog_edit(project, row, at, tolerance, name))
        .context("Move the playhead onto a cut between two video, image or title clips.")?;
    let Op::Batch { ops } = &op else { anyhow::bail!("This cut cannot take a transition.") };
    let focus = ops.iter().rev().find_map(|op| if let Op::Patch { item, .. } = op { Some(item.clone()) } else { None })
        .context("This cut cannot take a transition.")?;
    Ok((focus, Some(op)))
}

// MARK: Keyframes

fn key_add(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let at = time_param(params, "at")?;
    apply_op(&session, remote, params, "Add keyframe", |project| {
        let (ti, ii) = ops::find(project, item_id).context("Clip not found.")?;
        anyhow::ensure!(!project.tracks[ti].locked, "Track \"{}\" is locked. Unlock it first.", project.tracks[ti].name);
        let set = panels::keyframes(&project.tracks[ti].items[ii], at)
            .context("This clip cannot hold keyframes.")?;
        Ok(Op::Patch { item: item_id.into(), set })
    })
}

/// The movement that the clip has room for. A drag stops at the clip's edge; a nudge past it is refused.
fn clamped_key_frames(project: &Project, selection: &workflow::KeySelection, params: &Value) -> Result<i64> {
    let frames = params["frames"].as_i64().context("frames must be an integer.")?;
    w2_keyframe_lanes::clamped_drag_frames(project, selection, frames, project.canvas.fps)
        .context("The keyframe cannot move there. Another one is in the way, or the track is locked.")
}

fn key_move(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let property = parse_key_prop(control::text(params, "property")?)?;
    let time = time_param(params, "time")?;
    let frames = params["frames"].as_i64().context("frames must be an integer.")?;
    let selection = workflow::KeySelection::new(item_id.into(), property, time);
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Move keyframe");
    session.change_extra(remote, op_id, label, |project| {
        let frames = if params["drag"] == true { clamped_key_frames(project, &selection, params)? } else { frames };
        let (op, next) = workflow::move_key_by_frames(project, &selection, frames, project.canvas.fps)?;
        let state = prepare_project_edit(project, &op)?;
        Ok((state.project, state.selected, json!({"time": next.time().0})))
    })
}

fn key_delete(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let property = parse_key_prop(control::text(params, "property")?)?;
    let time = time_param(params, "time")?;
    let selection = workflow::KeySelection::new(item_id.into(), property, time);
    apply_op(&session, remote, params, "Delete keyframe", |project| {
        workflow::delete_key_op(project, &selection)
            .context("Keyframe could not be deleted. The track may be locked or the key is missing.")
    })
}

fn key_ease(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let property = parse_key_prop(control::text(params, "property")?)?;
    let easing = parse_easing(control::text(params, "easing")?)?;
    apply_op(&session, remote, params, "Keyframe curve", |project| {
        workflow::lane_easing_op(project, item_id, property, easing)
            .context("Could not update easing for this keyframe lane.")
    })
}

fn key_paste(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let item_id = control::text(params, "item")?;
    let at = time_param(params, "at")?;
    let copied = keyframe_clipboard().context("No keyframes copied.")?;
    apply_op(&session, remote, params, "Paste keyframes", |project| {
        workflow::paste_keyframes_op(project, item_id, &copied, at)
            .context("Could not paste keyframes onto this clip.")
    })
}

// MARK: Titles & Source editing

fn title_add(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = session(remote, params)?;
    let at = time_param(params, "at")?.max(Time::ZERO);
    let preset = if let Some(idx) = params["preset_index"].as_u64() {
        *browser::TITLES.get(idx as usize).context("Unknown title preset.")?
    } else if let Some(name) = params["preset"].as_str() {
        *browser::TITLES.iter().find(|p| p.name.eq_ignore_ascii_case(name)).context("Unknown title preset.")?
    } else {
        browser::TITLES[0]
    };
    let op_id = control::text(params, "op")?;
    let label = params["label"].as_str().unwrap_or("Add title");
    session.change(remote, op_id, label, |project| {
        let op = browser::title_insert(project, at, preset);
        let state = prepare_project_edit(project, &op)?;
        let selected = editing::added_items(project, &state.project, &op)
            .and_then(|set| set.into_iter().next())
            .or(state.selected);
        Ok((state.project, selected))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::u1_inspector_color::fixture;

    fn sample_project() -> Project {
        fixture(json!([
            {"id": "v1", "name": "Video 1", "kind": "video", "visible": true, "muted": false, "items": [
                {"id": "a", "name": "A", "type": "video", "media": "m", "src_in": 0, "start": 0, "end": Time::from_millis(4000).0, "audio": {"volume": 100}, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}},
                {"id": "b", "name": "B", "type": "video", "media": "m", "src_in": Time::from_millis(4000).0, "start": Time::from_millis(4000).0, "end": Time::from_millis(8000).0, "audio": {"volume": 100}, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}}
            ]}
        ]), json!({
            "m": {"type": "video", "name": "M", "path": "m.mp4", "duration": "20s", "width": 1280, "height": 720, "has_audio": true}
        }))
    }

    #[test]
    fn meta_lists_mac_rules_and_labels() {
        let m = meta();
        assert_eq!(m["labels"].as_array().unwrap().len(), pro_timeline::LABELS.len());
        assert_eq!(m["title_presets"].as_array().unwrap().len(), browser::TITLES.len());
        assert!(m["transition_groups"].as_array().unwrap().len() >= 4);
        assert_eq!(m["close_gaps"], json!(true));
    }

    #[test]
    fn key_prop_and_easing_validation_rejects_bad_values() {
        assert!(parse_key_prop("x").is_ok());
        assert!(parse_key_prop("opacity").is_ok());
        assert!(parse_key_prop("not_a_prop").is_err());
        assert!(parse_easing("linear").is_ok());
        assert!(parse_easing("ease-in-out").is_ok());
        assert!(parse_easing("teleport").is_err());
    }

    #[test]
    fn ripple_roll_slip_and_label_reuse_window_ops() {
        let project = sample_project();
        let ripple = pro_tools::ripple_op(&project, "a", false, Time::from_millis(3000)).unwrap();
        let mut p2 = project.clone();
        ops::apply(&mut p2, &ripple).unwrap();
        assert_eq!(p2.tracks[0].items[0].end, Time::from_millis(3000));
        assert_eq!(p2.tracks[0].items[1].start, Time::from_millis(3000));

        let roll = pro_tools::roll_op(&project, "a", "b", Time::from_millis(3500)).unwrap();
        let mut p3 = project.clone();
        ops::apply(&mut p3, &roll).unwrap();
        assert_eq!(p3.tracks[0].items[0].end, Time::from_millis(3500));
        assert_eq!(p3.tracks[0].items[1].start, Time::from_millis(3500));

        let slip = pro_tools::slip_op(&project, "a", Time::from_millis(-500)).unwrap();
        assert!(matches!(slip, Op::Patch { .. }));
        assert!(pro_timeline::label_color("red").is_some());
        assert!(pro_timeline::label_color("chartreuse").is_none());
    }

    #[test]
    fn a_cut_sent_twice_keeps_its_clips_and_files_chosen_together_are_one_undo_step() {
        let folder = Folder::new("edits");
        let dir = folder.0.join("edit.plastic");
        std::fs::create_dir_all(&dir).unwrap();
        sample_project().save_new(&dir).unwrap();
        let remote = Arc::new(Remote { state: folder.0.join("state"), port: 0, sessions: Default::default(), events: tokio::sync::broadcast::channel(64).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default() });
        let session = Arc::new(session::Session::open("edit", &dir).unwrap());
        lock(&remote.sessions).insert("edit".into(), session.clone());

        let request = json!({"project": "edit", "op": "cut-retry-1", "items": ["b"]});
        let first = cut(&remote, &request).unwrap();
        assert_eq!(cut(&remote, &request).unwrap(), first, "the phone did not get the first answer");
        assert_eq!(lock(&CLIPBOARD).clips[0].1.id, "b");

        let rename = |op: &str, name: &str| session.change(&remote, op, "Import", |project| {
            let mut next = project.clone();
            next.name.push_str(name);
            Ok((next, None))
        }).unwrap();
        let before = session.project().0.name.clone();
        rename("batch-one-file1", " 1");
        rename("batch-one-file2", " 2");
        session.step(&remote, "undo-batch", true, None).unwrap();
        assert_eq!(session.project().0.name, before, "one undo takes both files back");
        rename("batch-two-file1", " 1");
        rename("another-edit", " x");
        rename("batch-two-file2", " 2");
        session.step(&remote, "undo-late-file", true, None).unwrap();
        assert_eq!(session.project().0.name, format!("{before} 1 x"), "a late file does not swallow the edit before it");

        std::fs::write(dir.join("project.json"), "{}").unwrap();
        session.poll(&remote);
        assert_eq!(session.snapshot()["mac_window"]["read_only"], true, "a project that cannot be read says so for as long as it lasts");
    }

    fn media(name: &str, path: &str) -> Media {
        Media { name: name.into(), path: path.into(), kind: MediaKind::Audio { duration: Time::from_millis(1000) } }
    }

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("plastic-paste-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("media")).unwrap();
            Self(dir)
        }
    }
    impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[test]
    fn a_pasted_clip_keeps_its_own_file_when_the_id_is_taken() {
        let (from, to) = (Folder::new("from"), Folder::new("to"));
        std::fs::write(from.0.join("media/clip.wav"), b"copied").unwrap();
        std::fs::write(to.0.join("media/clip.wav"), b"other!").unwrap();
        let copied = BTreeMap::from([("clip".to_owned(), media("clip", "media/clip.wav"))]);
        let mut target = sample_project();
        target.media.insert("clip".into(), media("clip", "media/clip.wav"));
        for _ in 0..2 {
            // A second paste finds the first copy instead of making another.
            let paths = carry_files(&from.0, &copied, &to.0, &target).unwrap();
            let ids = carry_media(&copied, &paths, &mut target).unwrap();
            assert_eq!(ids["clip"], "clip-2");
            assert_eq!(std::fs::read(to.0.join(&target.media["clip-2"].path)).unwrap(), b"copied");
            assert_eq!(target.media["clip"].path, PathBuf::from("media/clip.wav"));
        }
        assert_eq!(target.media.len(), 3);
        let mut item = sample_project().tracks[0].items[0].clone();
        use_media_ids(&mut item, &BTreeMap::from([("m".to_owned(), "m-2".to_owned())]));
        assert_eq!(item.content.media(), Some("m-2"));
    }

    #[test]
    fn a_pasted_clip_uses_the_same_file_that_is_there_and_refuses_a_lost_one() {
        let (from, to) = (Folder::new("same-from"), Folder::new("same-to"));
        std::fs::write(from.0.join("media/a.wav"), b"same").unwrap();
        std::fs::write(to.0.join("media/b.wav"), b"same").unwrap();
        let copied = BTreeMap::from([("clip".to_owned(), media("clip", "media/a.wav"))]);
        let mut target = sample_project();
        target.media.insert("clip".into(), media("clip", "media/b.wav"));
        let paths = carry_files(&from.0, &copied, &to.0, &target).unwrap();
        assert_eq!(carry_media(&copied, &paths, &mut target).unwrap()["clip"], "clip");
        assert_eq!(target.media.len(), 2);
        std::fs::remove_file(from.0.join("media/a.wav")).unwrap();
        assert!(carry_files(&from.0, &copied, &to.0, &target).unwrap_err().to_string().contains("missing"));
    }

    #[test]
    fn a_trial_gives_the_movement_that_the_edit_accepts() {
        let project = sample_project();
        let ask = |params: Value| trial_of(&project, &params).unwrap();
        // "a" has 20 s of source, so its end can go anywhere up to there.
        let end = ask(json!({"tool": "ripple_end", "item": "a", "to": Time::from_millis(3000).0}));
        assert_eq!(end["delta"], json!(Time::from_millis(-1000).0));
        // "b" starts 4 s into its source, so it can grow by 4 s and no more.
        let start = ask(json!({"tool": "ripple_start", "item": "b", "to": 0}));
        assert_eq!(start["delta"], json!(Time::from_millis(-4000).0));
        let roll = ask(json!({"tool": "roll", "item": "a", "right": "b", "to": Time::from_millis(5000).0}));
        assert_eq!(roll["delta"], json!(Time::from_millis(1000).0));
        // "a" shows the first second of its source, so nothing earlier can slide in.
        let slip = ask(json!({"tool": "slip", "item": "a", "shift": Time::from_millis(500).0}));
        assert_eq!(slip["delta"], json!(0));
        let slip = ask(json!({"tool": "slip", "item": "a", "shift": Time::from_millis(-500).0}));
        assert_eq!(slip["delta"], json!(Time::from_millis(-500).0));
        assert!(trial_of(&project, &json!({"tool": "paint", "item": "a"})).is_err());
    }

    #[test]
    fn a_trial_sends_only_the_nearest_moves() {
        let step = |n: usize| Op::Move { item: format!("{n}"), start: Time::ZERO, to_track: None };
        let trim = || Op::TrimEnd { item: "t".into(), end: Time::ZERO };
        let shorter = std::iter::once(trim()).chain((0..500).map(step)).collect();
        let Op::Batch { ops } = nearest_moves(Op::Batch { ops: shorter }) else { panic!() };
        assert!(matches!(ops[0], Op::TrimEnd { .. }) && ops.len() == MAX_TRIAL_MOVES + 2);
        let longer = (0..500).rev().map(step).chain(std::iter::once(trim())).collect();
        let Op::Batch { ops } = nearest_moves(Op::Batch { ops: longer }) else { panic!() };
        assert!(matches!(ops.last(), Some(Op::TrimEnd { .. })) && ops.len() == MAX_TRIAL_MOVES + 2);
        assert!(matches!(&ops[ops.len() - 2], Op::Move { item, .. } if item == "0"));
    }

    #[test]
    fn a_cut_is_looked_for_as_far_as_the_zoom_allows() {
        let project = sample_project();
        assert_eq!(cut_reach(&project, &json!({}), 8.), Time::from_millis(500));
        assert_eq!(cut_reach(&project, &json!({"zoom": 80.}), 8.), Time::from_millis(100));
        let frame = Time::of_frame(1, project.canvas.fps);
        assert_eq!(cut_reach(&project, &json!({"zoom": 1e9}), 8.), frame);
        assert_eq!(cut_reach(&project, &json!({"zoom": -1.}), 8.), Time::from_millis(500));
    }

    #[test]
    fn volume_keys_use_the_name_that_the_project_has() {
        let mut project = sample_project();
        let set = json!({"audio": {"fx": {"volumeKeyframes": Keys::<MAX_VOLUME_KEYS>::new(&[Keyframe { time: Time::ZERO, value: 50., ease: None }]).unwrap()}}});
        ops::apply(&mut project, &Op::Patch { item: "a".into(), set }).unwrap();
        assert!(project.tracks[0].items[0].content.sound().unwrap().2.fx.volume_keyframes.is_some());
    }

    #[test]
    fn a_title_on_top_does_not_hide_the_cut_below_it() {
        let mut project = sample_project();
        let title = json!([{"id": "titles", "name": "Titles", "kind": "video", "visible": true, "muted": false, "items": [
            {"id": "t", "name": "T", "type": "text", "text": "Hi", "style": {}, "start": 0, "end": Time::from_millis(8000).0, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}}]}]);
        project.tracks.insert(0, serde_json::from_value::<Vec<plastic_core::model::Track>>(title).unwrap().remove(0));
        let frame = Time::from_millis(4000).frame_ceil(project.canvas.fps);
        for selected in [json!([]), json!(["t"])] {
            let (focus, op) = transition_op(&project, &json!({"frame": frame, "preset": "dissolve", "items": selected})).unwrap();
            assert!(focus == "a" || focus == "b", "{focus}");
            ops::apply(&mut project.clone(), &op.unwrap()).unwrap();
        }
        // The default one is added once, and after that only found.
        let (_, op) = transition_op(&project, &json!({"frame": frame})).unwrap();
        ops::apply(&mut project, &op.unwrap()).unwrap();
        assert!(transition_op(&project, &json!({"frame": frame})).unwrap().1.is_none());
        assert!(transition_op(&project, &json!({"frame": 0, "preset": "dissolve"})).is_err());
    }

    #[test]
    fn a_dragged_key_stops_at_the_edge_of_its_clip() {
        let mut project = sample_project();
        let second = Time::from_millis(1000);
        ops::apply(&mut project, &Op::Patch { item: "a".into(), set: json!({"look": {"keyframes": [
            {"property": "opacity", "ease_in_out": false, "keyframes": [{"time": second.0, "value": 0}, {"time": second.0 * 2, "value": 1}]}]}}) }).unwrap();
        let fps = i64::from(project.canvas.fps);
        let ask = |time: Time, frames: i64| trial_of(&project, &json!({"tool": "key", "item": "a", "property": "opacity", "time": time.0, "frames": frames}));
        let end = ask(Time(second.0 * 2), 1000 * fps).unwrap();
        assert_eq!((end["frames"].as_i64(), end["time"].as_i64()), (Some(2 * fps), Some(second.0 * 4)));
        assert_eq!(ask(second, -1000 * fps).unwrap()["time"], json!(0));
        assert!(ask(second, fps).is_err(), "the other key is there");
    }

    #[test]
    fn a_ramp_is_described_from_its_first_to_its_last_source_second() {
        let mut project = sample_project();
        assert!(ramp_points(&project.tracks[0].items[0]).is_none());
        let op = fx_sound::speed_edit(&project, &BTreeSet::from(["a".to_owned()]), "a", fx_sound::Pace::Ramp(0)).unwrap();
        ops::apply(&mut project, &op).unwrap();
        let points = ramp_points(&project.tracks[0].items[0]).unwrap();
        assert_eq!((points.len() as i64, points[0]), (RAMP_POINTS + 1, 0.));
        assert!(points.windows(2).all(|pair| pair[1] >= pair[0]));
    }

    #[test]
    fn retries_keep_track_marker_and_symlink_media_folder_is_rejected() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let dir = scratch.path.join("demo.plastic");
        sample_project().save_new(&dir).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let session = Arc::new(session::Session::open("p", &dir).unwrap());
        lock(&remote.sessions).insert("p".into(), session);

        let track_req = json!({"project": "p", "op": "op-track-retry-1", "kind": "video"});
        let t1 = track_add(&remote, &track_req).unwrap();
        let t2 = track_add(&remote, &track_req).unwrap();
        assert_eq!(t1["track"], t2["track"]);
        assert!(t2["track"].as_str().is_some_and(|s| !s.is_empty()));

        let marker_req = json!({"project": "p", "op": "op-marker-retry-1", "at": Time::from_millis(1000).0});
        let m1 = marker_add(&remote, &marker_req).unwrap();
        let m2 = marker_add(&remote, &marker_req).unwrap();
        assert_eq!(m1["marker"], m2["marker"]);
        assert!(m2["marker"].as_str().is_some_and(|s| !s.is_empty()));

        // Symlinked target media directory must be refused by carry_files.
        let (from, to) = (Folder::new("sym-from"), Folder::new("sym-to"));
        std::fs::write(from.0.join("media/clip.wav"), b"copied").unwrap();
        std::fs::remove_dir(to.0.join("media")).unwrap();
        let outside = scratch.path.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, to.0.join("media")).unwrap();
        let copied = BTreeMap::from([("clip".to_owned(), media("clip", "media/clip.wav"))]);
        assert!(carry_files(&from.0, &copied, &to.0, &sample_project()).is_err());
    }

    #[test]
    fn replace_supports_shorter_media_audio_override_and_pictures_while_keeping_old_media() {
        let mut project = fixture(json!([
            {"id": "v1", "name": "Video 1", "kind": "video", "visible": true, "muted": false, "items": [
                {"id": "vid", "name": "Clip", "type": "video", "media": "long", "src_in": 0,
                 "start": 0, "end": Time::from_millis(5000).0, "audio_source": "cleaned", "audio": {"volume": 80},
                 "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}},
                {"id": "pic", "name": "Photo", "type": "image", "media": "img1",
                 "start": Time::from_millis(6000).0, "end": Time::from_millis(9000).0,
                 "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}}
            ]}
        ]), json!({
            "long": {"type": "video", "name": "Long", "path": "long.mp4", "duration": "10s", "width": 1280, "height": 720, "has_audio": true},
            "short": {"type": "video", "name": "Short", "path": "short.mp4", "duration": "2s", "width": 1280, "height": 720, "has_audio": true},
            "cleaned": {"type": "audio", "name": "Cleaned", "path": "cleaned.wav", "duration": "10s"},
            "img1": {"type": "image", "name": "Img 1", "path": "img1.png", "width": 100, "height": 100},
            "img2": {"type": "image", "name": "Img 2", "path": "img2.png", "width": 200, "height": 200}
        }));

        // Default flags keep strict behaviour for older phones.
        assert!(apply_replacement(&project, "vid", "short", Time::ZERO, false, false).is_err());
        assert!(apply_replacement(&project, "vid", "short", Time::ZERO, true, false).is_err());

        // Less than a frame would leave a clip that nobody can see or tap.
        assert!(apply_replacement(&project, "vid", "short", Time::from_millis(1990), true, true).is_err());

        // Phone flags shorten clip to new media length, use new file's sound, and keep old media in project.
        let replaced = apply_replacement(&project, "vid", "short", Time::ZERO, true, true).unwrap();
        let vid = &replaced.tracks[0].items[0];
        assert_eq!(vid.end, Time::from_millis(2000));
        match &vid.content {
            Content::Video { media, audio_source, audio, speed, .. } => {
                assert_eq!(media, "short");
                assert!(audio_source.is_none());
                assert!(audio.is_some());
                assert_eq!(speed.source_end, Some(Time::from_millis(2000)));
            }
            _ => panic!("expected video"),
        }
        assert!(replaced.media.contains_key("long"));
        assert!(replaced.media.contains_key("cleaned"));

        // Pictures can be replaced with pictures, not videos.
        assert!(apply_replacement(&project, "pic", "short", Time::ZERO, true, true).is_err());
        project = apply_replacement(&replaced, "pic", "img2", Time::ZERO, true, true).unwrap();
        match &project.tracks[0].items[1].content {
            Content::Image { media, .. } => assert_eq!(media, "img2"),
            _ => panic!("expected image"),
        }
        assert!(project.media.contains_key("img1"));
        assert_eq!(project.tracks[0].items[1].name, "Photo", "a name that the user gave stays");
    }

    #[test]
    fn a_shorter_replacement_leaves_no_gap_and_brings_its_name() {
        let mut project = sample_project();
        project.media.insert("short".into(), Media { name: "Short".into(), path: "s.mp4".into(),
            kind: MediaKind::Video { width: 1280, height: 720, duration: Time::from_millis(1500), has_audio: true } });
        project.tracks[0].items[0].name = "M".into();
        let replaced = apply_replacement(&project, "a", "short", Time::ZERO, true, true).unwrap();
        assert_eq!(replaced.tracks[0].items[1].start, Time::from_millis(4000), "without the switch the gap stays");
        let next = without_gap(&project, replaced.clone(), "a").unwrap();
        let clips: Vec<_> = next.tracks[0].items.iter().map(|item| (item.name.as_str(), item.start, item.end)).collect();
        assert_eq!(clips, [("Short", Time::ZERO, Time::from_millis(1500)), ("B", Time::from_millis(1500), Time::from_millis(5500))]);

        // Locked secondary track is surfaced instead of silently leaving a gap.
        let mut locked = project.clone();
        locked.tracks.push(serde_json::from_value(json!({
            "id": "cap", "name": "Captions", "kind": "caption", "visible": true, "muted": false, "locked": true,
            "items": [{"id": "c", "name": "c", "type": "caption", "text": "hi", "style": {"preset": "classic", "highlight": ""}, "words": [],
                "start": Time::from_millis(4000).0, "end": Time::from_millis(5000).0}]
        })).unwrap());
        let replaced_locked = apply_replacement(&locked, "a", "short", Time::ZERO, true, true).unwrap();
        assert!(without_gap(&locked, replaced_locked, "a").unwrap_err().to_string().contains("\"Captions\""));
    }
}

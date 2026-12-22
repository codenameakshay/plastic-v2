use crate::{Project, TempDir, audio_tools, library};
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use plastic_core::fx::AudioFx;
use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Speed};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct SyncArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    pub media_a: String,
    pub media_b: String,
    /// Move and retime media B's items against media A's timeline clock.
    #[arg(long)]
    pub apply: bool,
}

pub fn sync(a: SyncArgs) -> Result<Value> {
    let (mut p, rev) = Project::load_revision(&a.project)?;
    let src_a = audio_tools::resolve_source(&p, &a.project, &a.media_a)?;
    let src_b = audio_tools::resolve_source(&p, &a.project, &a.media_b)?;
    let file_a = src_a.path.canonicalize()?;
    let file_b = src_b.path.canonicalize()?;
    ensure!(file_a != file_b, "choose two different recordings");
    let ids = (src_a.id.map(str::to_owned), src_b.id.map(str::to_owned));
    if a.apply {
        ensure!(
            ids.0.is_some() && ids.1.is_some(),
            "add both sources to the project before applying sync"
        );
    }
    let result = plastic_media::sync::measure(&file_a, &file_b)?;
    let mut items = vec![];
    if a.apply {
        let (Some(id_a), Some(id_b)) = (&ids.0, &ids.1) else {
            unreachable!()
        };
        let stems = plastic_core::transcript::legacy_stem_sources_for(&p, &["dialogue", "deecho", "music", "compressed"])
            .into_iter().map(|(stem, source)| (stem.to_owned(), source.to_owned())).collect();
        items = apply_sync(&mut p, id_a, id_b, &result, &stems)?;
        crate::save_timeline(&p, &a.project, "audio sync", &rev)?;
    }
    let mut report = serde_json::to_value(result)?;
    report["applied"] = json!(a.apply);
    report["items"] = json!(items);
    Ok(report)
}

fn timing(item: &Item, matches: impl Fn(&str) -> bool) -> Option<(Time, Speed)> {
    match &item.content {
        Content::Audio {
            media,
            src_in,
            speed,
            ..
        }
        | Content::Video {
            media,
            src_in,
            speed,
            ..
        } if matches(media) || item.content.sound().is_some_and(|(source, ..)| matches(source)) => {
            Some((*src_in, *speed))
        }
        _ => None,
    }
}

fn precise_time(secs: f64) -> Result<Time> {
    ensure!(secs >= 0.0, "aligned time is out of range");
    signed_time(secs)
}

fn signed_time(secs: f64) -> Result<Time> {
    let flicks = (secs * FLICKS_PER_SEC as f64).round();
    ensure!(
        (i64::MIN as f64..i64::MAX as f64).contains(&flicks),
        "aligned time is out of range"
    );
    Ok(Time(flicks as i64))
}

fn apply_sync(
    p: &mut Project,
    id_a: &str,
    id_b: &str,
    sync: &plastic_media::sync::Sync,
    stems: &BTreeMap<String, String>,
) -> Result<Vec<String>> {
    let is_source = |media: &str, id: &str| media == id || stems.get(media).is_some_and(|source| source == id);
    let mut clock: Option<(f64, f64)> = None;
    for item in p.tracks.iter().flat_map(|t| &t.items) {
        if item.bound_matte().is_some() {
            continue;
        }
        let Some((src_in, speed)) = timing(item, |media| is_source(media, id_a)) else {
            continue;
        };
        speed.constant(&item.id)?;
        ensure!(
            !speed.reverse && speed.rate.is_finite() && speed.rate > 0.0,
            "media A needs forward items with a valid rate"
        );
        let rate = f64::from(speed.rate);
        let origin = item.start.secs() - src_in.secs() / rate;
        ensure!(
            clock.is_none_or(|(o, r)| (origin - o).abs() <= 0.001 && rate == r),
            "media A uses multiple timeline clocks; sync the recordings before editing cuts"
        );
        clock.get_or_insert((origin, rate));
    }
    let (origin, reference_rate) =
        clock.context("place media A on the timeline before applying sync")?;
    let relative_rate = 1.0 + sync.drift_ppm * 1e-6;
    let rate = (reference_rate * relative_rate) as f32;
    ensure!(
        rate.is_finite() && rate > 0.0,
        "aligned playback rate is out of range"
    );
    let timeline_at =
        |b: Time| origin + (b.secs() - sync.offset_seconds) / relative_rate / reference_rate;
    let mut updated = Vec::new();
    for track in &mut p.tracks {
        let mut changed = false;
        for item in &mut track.items {
            if item.bound_matte().is_some() {
                continue;
            }
            let Some((start, old_rate)) = timing(item, |media| is_source(media, id_b))
            else {
                continue;
            };
            ensure!(timing(item, |media| is_source(media, id_a)).is_none(),
                "item {} uses both recordings on one clock; sync them before attaching replacement audio", item.id);
            ensure!(!track.locked, "track {} is locked", track.name);
            old_rate.constant(&item.id)?;
            ensure!(
                !old_rate.reverse && old_rate.rate.is_finite() && old_rate.rate > 0.0,
                "media B needs forward items with a valid rate"
            );
            let (_, end) = plastic_core::motion::source_span(
                old_rate,
                start,
                item.start,
                item.end,
                (item.start, item.end),
            );
            let target_end = timeline_at(end);
            ensure!(
                target_end > 0.0,
                "item {} would end before timeline zero; trim or remove it first",
                item.id
            );
            let target_start = timeline_at(start);
            let start = if target_start < 0.0 {
                precise_time(sync.offset_seconds - origin * reference_rate * relative_rate)?
            } else {
                start
            };
            item.start = precise_time(target_start.max(0.0))?;
            item.end = precise_time(target_end)?;
            ensure!(
                item.start < item.end && start < end,
                "item {} would have no duration",
                item.id
            );
            let scale = f64::from(old_rate.rate) / f64::from(rate);
            let skipped = (-target_start).max(0.0);
            let (src_in, speed) = match &mut item.content {
                Content::Audio { src_in, speed, .. } => (src_in, speed),
                Content::Video { src_in, speed, look, .. } => {
                    for frame in look.keyframes.iter_mut().flat_map(|track| &mut track.keyframes) {
                        frame.time = signed_time(frame.time.secs() * scale - skipped)?;
                    }
                    (src_in, speed)
                }
                _ => unreachable!(),
            };
            *src_in = start;
            *speed = Speed { rate, reverse: false, source_end: Some(end), ..Default::default() };
            changed = true;
            updated.push(item.id.clone());
        }
        if changed {
            track
                .items
                .sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
        }
    }
    ensure!(
        !updated.is_empty(),
        "place media B on the timeline before applying sync"
    );
    Ok(updated)
}

#[derive(Args)]
pub struct CompressArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    pub media: String,
    /// True-peak ceiling of the rendered source WAV, before item gain.
    #[arg(long, default_value_t = -1.0, allow_hyphen_values = true)]
    pub ceiling: f64,
    /// Switch this source's audio items and video sound to the rendered copy.
    #[arg(long)]
    pub replace: bool,
}

pub fn compress(a: CompressArgs) -> Result<Value> {
    let (mut p, rev) = Project::load_revision(&a.project)?;
    let source = audio_tools::resolve_source(&p, &a.project, &a.media)?;
    let id = source.id.map(str::to_owned);
    ensure!(
        !a.replace || id.is_some(),
        "add the source to the project before using --replace"
    );
    if let Some(id) = id.as_deref().filter(|_| a.replace) {
        let mut targets = p.tracks.iter().flat_map(|track| {
            track.items.iter().filter(move |item| uses_source_sound(item, id)).map(move |_| track)
        }).peekable();
        ensure!(targets.peek().is_some(),
            "no timeline items use this source's sound; omit --replace to create a WAV only");
        for track in targets {
            ensure!(!track.locked, "track {} is locked", track.name);
        }
    }
    let stem = format!("{}-compressed", source.output_stem());
    let media_dir = a.project.join("media");
    let work = TempDir::new()?;
    let wav = work.0.join("voice.wav");
    let stats = plastic_media::process::compress_voice(&source.path, &wav, &work.0, a.ceiling)?;
    let duration = precise_time(plastic_media::probe::probe(&wav)?.duration)?;
    let (media_id, relative) = plastic_core::history::with_asset_write(&a.project, || {
        std::fs::create_dir_all(&media_dir)?;
        crate::publish_stem(&p, &a.project, &wav, &stem)
    })?;
    let mut files = crate::PendingFiles::default();
    let published_path = a.project.join(&relative);
    files.0.push(published_path.clone());
    plastic_core::ops::add_media(
        &mut p,
        &media_id,
        Media {
            name: format!("{media_id}.wav"),
            path: relative,
            kind: MediaKind::Audio { duration },
        },
    )?;
    let label = format!("audio compress {}", a.media);
    let switched = match save_replacement(&mut p, &a.project, &label, &rev, id.as_deref().filter(|_| a.replace), &media_id) {
        Ok(switched) => switched,
        Err(error) => {
            if plastic_core::history::is_post_commit_error(&error) {
                files.keep();
                return Err(error);
            }
            // History cleanup can fail after project.json already references
            // the new WAV. Keep it whenever the commit state is uncertain.
            match Project::load(&a.project) {
                Ok(saved) if saved.media.values().any(|asset| a.project.join(&asset.path) == published_path) => {
                    files.keep();
                    return Err(error).context("the compressed WAV was saved, but history cleanup did not finish");
                }
                Err(check) => {
                    files.keep();
                    return Err(error).context(format!("kept the compressed WAV because the saved project could not be checked: {check:#}"));
                }
                _ => return Err(error),
            }
        }
    };
    files.keep();
    Ok(json!({ "media": media_id, "items_switched": switched, "ceiling_dbtp": a.ceiling, "loudness": stats }))
}

pub(crate) fn save_replacement(p: &mut Project, dir: &std::path::Path, label: &str, rev: &str, source: Option<&str>, new_id: &str) -> Result<usize> {
    let switched = match source {
        Some(id) => replace_sound(p, id, new_id)?,
        None => 0,
    };
    if let Some(id) = source.filter(|_| switched > 0)
        && let Some(snapshot) = plastic_core::history::read_sidecar(dir, "transcript.json")?
        && let Ok(mut words) = crate::parse_transcript(&snapshot)
        && plastic_core::transcript::align_transcript(&mut words, id, new_id)
    {
        plastic_core::history::save_with_history_and_sidecar_if_revision(
            p,
            dir,
            label,
            rev,
            "transcript.json",
            &serde_json::to_vec_pretty(&words)?,
            Some(&snapshot),
        )?;
    } else {
        crate::save(p, dir, label, rev)?;
    }
    Ok(switched)
}

fn uses_source_sound(item: &Item, id: &str) -> bool {
    item.content.sound().is_some_and(|(media, ..)| media == id)
}

fn replace_sound(p: &mut Project, id: &str, new_id: &str) -> Result<usize> {
    let mut switched = 0;
    for track in &mut p.tracks {
        for item in &mut track.items {
            if !uses_source_sound(item, id) {
                continue;
            }
            ensure!(!track.locked, "track {} is locked", track.name);
            match &mut item.content {
                Content::Audio { media, .. } => {
                    *media = new_id.to_owned();
                }
                Content::Video { audio_source, .. } => {
                    *audio_source = Some(new_id.to_owned());
                }
                _ => unreachable!(),
            }
            switched += 1;
        }
    }
    Ok(switched)
}

#[derive(Args)]
pub struct FxArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    pub item: String,
    /// Balance from -1 (left) to 1 (right); 0 clears it.
    #[arg(long, allow_hyphen_values = true)]
    pub pan: Option<f64>,
    /// Up to four EQ bands as JSON, such as '[{"kind":"highPass","freq":80}]'; null clears them.
    #[arg(long)]
    pub eq: Option<String>,
    /// De-esser as JSON, such as '{"amount":0.5,"freq":6500}'; null clears it.
    #[arg(long = "de-ess")]
    pub de_ess: Option<String>,
    /// Duck this clip under speech, as JSON with amountDb, thresholdDb, attack and release; null clears it.
    #[arg(long)]
    pub duck: Option<String>,
    /// Volume keys as JSON: seconds from the item start and percent, such as '[{"time":0,"value":100}]'; null clears them.
    #[arg(long = "volume-keys")]
    pub volume_keys: Option<String>,
    /// Reverb as JSON, such as '{"mix":0.35,"decay":1.8}' (optional preDelay); null clears it.
    #[arg(long)]
    pub reverb: Option<String>,
    /// Stereo delay as JSON, such as '{"time":0.25,"feedback":0.4,"mix":0.3}'; null clears it.
    #[arg(long)]
    pub delay: Option<String>,
    /// Low-pass filter sweep keys as JSON: seconds from the item start and cutoff in Hz (20..20000); null clears them.
    #[arg(long = "low-pass-keys")]
    pub low_pass_keys: Option<String>,
}

/// Sets or shows the audio effects of one item.
pub fn fx(a: FxArgs) -> Result<Value> {
    let mut changes = Map::new();
    if let Some(pan) = a.pan {
        changes.insert("pan".into(), json!(pan));
    }
    for (field, flag, text) in [
        ("eq", "eq", &a.eq),
        ("deEsser", "de-ess", &a.de_ess),
        ("duck", "duck", &a.duck),
        ("volumeKeyframes", "volume-keys", &a.volume_keys),
        ("reverb", "reverb", &a.reverb),
        ("delay", "delay", &a.delay),
        ("lowPassKeyframes", "low-pass-keys", &a.low_pass_keys),
    ] {
        if let Some(text) = text {
            changes.insert(field.into(), serde_json::from_str(text).with_context(|| format!("--{flag} must be JSON"))?);
        }
    }
    edit_fx(&a.project, Target::Item(&a.item), &changes)
}

#[derive(Args)]
pub struct DuckArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    /// Music track id or name, or the id of an item on it.
    #[arg(long)]
    pub music: String,
    /// Gain under speech, in dB.
    #[arg(long, default_value_t = -12.0, allow_hyphen_values = true)]
    pub amount: f64,
    /// Speech level that starts ducking, in dBFS RMS.
    #[arg(long, default_value_t = -35.0, allow_hyphen_values = true)]
    pub threshold: f64,
    /// Seconds to reach the ducked gain, from 0 to 2.
    #[arg(long, default_value_t = 0.15)]
    pub attack: f64,
    /// Seconds to return to full gain after speech stops, from 0 to 5.
    #[arg(long, default_value_t = 0.4)]
    pub release: f64,
    /// Remove ducking from the track instead.
    #[arg(long)]
    pub off: bool,
}

/// Ducks every clip with sound on the music track under every other audible clip.
pub fn duck(a: DuckArgs) -> Result<Value> {
    let duck = if a.off {
        Value::Null
    } else {
        json!({"amountDb": a.amount, "thresholdDb": a.threshold, "attack": a.attack, "release": a.release})
    };
    edit_fx(&a.project, Target::Track(&a.music), &Map::from_iter([("duck".to_string(), duck)]))
}

pub(crate) fn mcp_spec() -> Value {
    let number = |description: &str| json!({ "type": "number", "description": description });
    crate::mcp::tool_spec("audio_effects", "Set or clear audio effects on one item, or on every clip with sound on a track in one undo step: pan, EQ, de-esser, ducking under speech, volume keys, reverb, delay and low-pass sweep keys. Values use the TSX shapes; null clears one. Without effect fields, report the current settings.", json!({
        "item": { "type": "string", "description": "Item id" },
        "track": { "type": "string", "description": "Track id or name, or the id of an item on it; applies to every clip with sound on that track" },
        "pan": { "type": ["number", "null"], "minimum": -1, "maximum": 1, "description": "Balance, -1 left to 1 right" },
        "eq": { "type": ["array", "null"], "maxItems": 4, "description": "EQ bands", "items": { "type": "object", "properties": {
            "kind": { "enum": ["highPass", "lowPass", "peak", "lowShelf", "highShelf"] }, "freq": number("Hz"),
            "gainDb": number("Peak and shelf gain"), "q": number("Default 0.707") }, "required": ["kind", "freq"] } },
        "deEsser": { "type": ["object", "null"], "description": "De-esser", "properties": { "amount": number("0 to 1"), "freq": number("Hz, default 6500") }, "required": ["amount"] },
        "duck": { "type": ["object", "null"], "description": "Lower this clip under every un-ducked audible clip", "properties": {
            "amountDb": number("Gain under speech"), "thresholdDb": number("Speech level in dBFS RMS"), "attack": number("Seconds, 0 to 2"), "release": number("Seconds, 0 to 5") },
            "required": ["amountDb", "thresholdDb", "attack", "release"] },
        "volumeKeyframes": { "type": ["array", "null"], "description": "Volume automation", "items": { "type": "object", "properties": {
            "time": number("Seconds from the item start"), "value": number("Percent, 0 to 200") }, "required": ["time", "value"] } },
        "reverb": { "type": ["object", "null"], "description": "Stereo reverb whose tail can ring past the out-point", "properties": {
            "mix": number("Wet share, 0 to 1"), "decay": number("Decay seconds, 0.1 to 8"), "preDelay": number("Optional pre-delay seconds, 0 to 0.5") },
            "required": ["mix", "decay"] },
        "delay": { "type": ["object", "null"], "description": "Stereo feedback delay whose tail can ring past the out-point", "properties": {
            "time": number("Echo time seconds, > 0 to 2"), "feedback": number("0 to 0.95"), "mix": number("Wet share, 0 to 1") },
            "required": ["time", "feedback", "mix"] },
        "lowPassKeyframes": { "type": ["array", "null"], "description": "Log-interpolated low-pass filter sweep", "items": { "type": "object", "properties": {
            "time": number("Seconds from the item start"), "value": number("Cutoff in Hz, 20 to 20000") }, "required": ["time", "value"] } }
    }), &[], Some(true))
}

pub(crate) fn mcp_call(args: &Value) -> Result<Vec<Value>> {
    let dir = library::resolve_arg(&crate::shellexpand_home(args["project"].as_str().context("project is required")?))?;
    let changes = FX_FIELDS.iter().filter_map(|field| args.get(*field).map(|v| (field.to_string(), v.clone()))).collect();
    let target = match (args["item"].as_str(), args["track"].as_str()) {
        (Some(item), None) => Target::Item(item),
        (None, Some(track)) => Target::Track(track),
        _ => bail!("give exactly one of item or track"),
    };
    Ok(crate::mcp::text(&edit_fx(&dir, target, &changes)?))
}

const FX_FIELDS: [&str; 8] = ["pan", "eq", "deEsser", "duck", "volumeKeyframes", "reverb", "delay", "lowPassKeyframes"];

enum Target<'a> {
    Item(&'a str),
    /// A track id or name, or an item on the track.
    Track(&'a str),
}

/// Merges `changes` into `gain.fx` of every target clip and saves them as one undo step.
fn edit_fx(dir: &Path, target: Target, changes: &Map<String, Value>) -> Result<Value> {
    let (mut p, rev) = Project::load_revision(dir)?;
    let track = match target {
        Target::Item(id) => {
            ensure!(p.tracks.iter().flat_map(|t| &t.items).any(|i| i.id == id), "no item {id}");
            None
        }
        Target::Track(spec) => Some(
            p.tracks.iter().position(|t| t.id == spec || t.name == spec || t.items.iter().any(|i| i.id == spec))
                .with_context(|| format!("no track or item {spec}"))?,
        ),
    };
    let mut items = Vec::new();
    for (index, t) in p.tracks.iter_mut().enumerate() {
        for item in &mut t.items {
            let wanted = match target {
                Target::Item(id) => item.id == id,
                Target::Track(_) => track == Some(index) && gain_mut(item).is_some(),
            };
            if !wanted {
                continue;
            }
            ensure!(changes.is_empty() || !t.locked, "track {} is locked", t.name);
            let id = item.id.clone();
            let gain = gain_mut(item).with_context(|| format!("item {id} has no sound"))?;
            if !changes.is_empty() {
                gain.fx = merged_fx(&gain.fx, changes)?;
            }
            items.push(json!({ "item": id, "fx": shown_fx(&gain.fx)? }));
        }
    }
    ensure!(!items.is_empty(), "the track has no clips with sound");
    if !changes.is_empty() {
        crate::save_timeline(&p, dir, "audio effects", &rev)?;
    }
    Ok(json!({ "changed": !changes.is_empty(), "items": items }))
}

fn gain_mut(item: &mut Item) -> Option<&mut Gain> {
    match &mut item.content {
        Content::Audio { gain, .. } => Some(gain),
        Content::Video { audio, .. } => audio.as_mut(),
        _ => None,
    }
}

fn merged_fx(fx: &AudioFx, changes: &Map<String, Value>) -> Result<AudioFx> {
    let mut value = serde_json::to_value(fx)?;
    let fields = value.as_object_mut().context("audio effects are an object")?;
    for (field, change) in changes {
        ensure!(FX_FIELDS.contains(&field.as_str()), "unknown audio effect {field}");
        let change = if matches!(field.as_str(), "volumeKeyframes" | "lowPassKeyframes") {
            keys_to_flicks(field, change)?
        } else {
            change.clone()
        };
        if change.is_null() {
            fields.remove(field);
        } else {
            fields.insert(field.clone(), change);
        }
    }
    serde_json::from_value(value).context("audio effects")
}

fn keys_to_flicks(field: &str, keys: &Value) -> Result<Value> {
    if keys.is_null() {
        return Ok(Value::Null);
    }
    keys.as_array().with_context(|| format!("{field} must be an array"))?.iter().map(|key| {
        let secs = key["time"].as_f64().with_context(|| format!("each {field} key needs a time in seconds"))?;
        let time = Time::try_from_secs(secs).with_context(|| format!("{field} key time is out of range"))?;
        Ok(json!({ "time": time.0, "value": key["value"] }))
    }).collect::<Result<Vec<_>>>().map(Value::Array)
}

fn shown_fx(fx: &AudioFx) -> Result<Value> {
    let mut value = serde_json::to_value(fx)?;
    for field in ["volumeKeyframes", "lowPassKeyframes"] {
        for key in value.get_mut(field).and_then(Value::as_array_mut).into_iter().flatten() {
            key["time"] = json!(Time(key["time"].as_i64().unwrap_or(0)).secs());
        }
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Canvas, Gain, KeyProp, Keyframe, KeyframeTrack, Look, Track, TrackKind};
    use plastic_media::sync::{Anchor, Sync};

    #[test]
    fn sync_keeps_video_keyframes_on_the_same_source_frames_when_trimming() {
        let time = |seconds: i64| Time(seconds * FLICKS_PER_SEC);
        let clip = |id: &str, start, end, rate| Item {
            id: id.into(),
            name: id.into(),
            start: time(start),
            end: time(end),
            content: Content::Video {
                audio_source: None,
                media: id.into(),
                src_in: Time::ZERO,
                audio: Some(Gain::UNITY),
                look: Look::default(),
                speed: Speed { rate, ..Speed::default() },
            },
            hidden: false,
            z_index: 0.0,
            unsupported: Default::default(),
        };
        let mut camera = clip("b", 0, 4, 2.0);
        let Content::Video { look, .. } = &mut camera.content else { unreachable!() };
        look.keyframes.push(KeyframeTrack {
            property: KeyProp::X,
            ease_in_out: true,
            keyframes: vec![
                Keyframe { time: time(0), value: 0.0, ease: None },
                Keyframe { time: time(3), value: 60.0, ease: None },
            ],
            repeat: None,
        });
        let other = clip("other", 5, 9, 1.0);
        let mut p = Project {
            id: "test".into(), name: "test".into(),
            canvas: Canvas { width: 320, height: 180, fps: 30, sample_rate: 48_000 },
            media: Default::default(), markers: Vec::new(), provenance: None,
            tracks: vec![Track {
                unsupported: Default::default(),
                id: "video".into(), name: "Video".into(), kind: TrackKind::Video,
                visible: true, muted: false, locked: false, solo: false,
                items: vec![clip("a", 0, 8, 1.0), camera, other.clone()],
            }],
        };
        let anchor = |a_seconds| Anchor { a_seconds, b_seconds: a_seconds + 2.0, correlation: 1.0 };
        let measured = Sync { offset_seconds: 2.0, drift_ppm: 0.0, confidence: 1.0, anchors: [anchor(0.0), anchor(3.0)] };
        assert_eq!(apply_sync(&mut p, "a", "b", &measured, &BTreeMap::new()).unwrap(), ["b"]);
        let items = &p.tracks[0].items;
        let item = &items[1];
        assert_eq!((item.start, item.end), (time(0), time(6)));
        let Content::Video { src_in, audio, speed, look, .. } = &item.content else { unreachable!() };
        assert_eq!((*src_in, speed.source_end, speed.rate), (time(2), Some(time(8)), 1.0));
        assert_eq!(*audio, Some(Gain::UNITY));
        assert_eq!(look.keyframes[0].keyframes.iter().map(|key| key.time).collect::<Vec<_>>(), [time(-2), time(4)]);
        assert_eq!(items[2], other);
        let aligned = p.clone();
        apply_sync(&mut p, "a", "b", &measured, &BTreeMap::new()).unwrap();
        assert_eq!(p, aligned);

        let Content::Video { speed, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        speed.ramp = Some(plastic_core::fx::Keys::new(&[Keyframe { time: Time::ZERO, value: 0.5, ease: None }, Keyframe { time: time(8), value: 1.5, ease: None }]).unwrap());
        speed.settle(Time::ZERO, time(8));
        let ramped = p.clone();
        let error = apply_sync(&mut p, "a", "b", &measured, &BTreeMap::new()).unwrap_err();
        assert_eq!(error.to_string(), "clip a has a speed ramp; this command needs constant speed");
        assert_eq!(p, ramped);
    }

    #[test]
    fn audio_fx_merges_and_shows_reverb_delay_and_low_pass_keys() {
        let mut changes = Map::new();
        changes.insert("reverb".into(), json!({"mix": 0.35, "decay": 1.8, "preDelay": 0.02}));
        changes.insert("delay".into(), json!({"time": 0.25, "feedback": 0.4, "mix": 0.3}));
        changes.insert("lowPassKeyframes".into(), json!([{"time": 0.0, "value": 300.0}, {"time": 1.5, "value": 16000.0}]));
        let fx = merged_fx(&AudioFx::NONE, &changes).unwrap();
        let shown = shown_fx(&fx).unwrap();
        assert_eq!(shown["reverb"], json!({"mix": 0.35, "decay": 1.8, "preDelay": 0.02}));
        assert_eq!(shown["delay"], json!({"time": 0.25, "feedback": 0.4, "mix": 0.3}));
        assert_eq!(shown["lowPassKeyframes"], json!([{"time": 0.0, "value": 300.0}, {"time": 1.5, "value": 16000.0}]));
        let clear = Map::from_iter([("reverb".into(), Value::Null), ("lowPassKeyframes".into(), Value::Null)]);
        let cleared = merged_fx(&fx, &clear).unwrap();
        assert!(cleared.reverb.is_none());
        assert!(cleared.low_pass_keyframes.is_none());
        assert!(cleared.delay.is_some());
    }
}

//! Sound repair and automation: line up a separate microphone, remove noise, hum and echo, and keys that change
//! the volume or the low-pass filter over a clip.
use super::*;
use plastic_core::model::{Gain, Keyframe};
use std::path::Path;

/// The command separates voices from at most this much sound at once.
const LONGEST: f64 = 600.;
/// `AudioFx` holds this many keys in one lane.
const MOST_KEYS: usize = 32;

/// The recording that a clip plays, and the part of it in seconds.
pub(super) struct Source { pub media: String, pub from: f64, pub to: f64 }

pub(super) fn source_of(project: &Project, item_id: &str) -> Result<Source> {
    let (row, index) = ops::find(project, item_id).context("That clip is no longer on the timeline.")?;
    let item = &project.tracks[row].items[index];
    let (media, src_in, _, speed) = item.content.sound().context("That clip has no sound.")?;
    let (from, to) = plastic_core::motion::source_span(speed, src_in, item.start, item.end, (item.start, item.end));
    Ok(Source { media: media.to_owned(), from: from.secs(), to: to.secs() })
}

fn has_sound(kind: &MediaKind) -> bool {
    matches!(kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. })
}

/// The file of a recording that may go on a command line by its ID.
pub(super) fn recording_file(project: &Project, dir: &Path, media: &str) -> Result<PathBuf> {
    let entry = project.media.get(media).context("That media item is no longer in the project.")?;
    plain_id(media)?;
    anyhow::ensure!(has_sound(&entry.kind), "\"{}\" has no sound.", entry.name);
    project.media_path(dir, media).filter(|path| path.is_file())
        .with_context(|| format!("The file of \"{}\" is missing on your Mac. Relink it first.", entry.name))
}

/// Where a cut in a recording lies on the timeline, in seconds.
pub(super) fn on_timeline(item: &Item, range: (Time, Time), cut: (Time, Time)) -> (f64, f64) {
    let speed = item.content.sound().map(|(.., speed)| speed).unwrap_or_default();
    let rate = f64::from(speed.rate).max(0.001);
    let (from, to) = if speed.reverse { (range.1 - cut.1, range.1 - cut.0) } else { (cut.0 - range.0, cut.1 - range.0) };
    (item.start.secs() + from.secs() / rate, item.start.secs() + to.secs() / rate)
}

// MARK: Repair

struct Repair { id: &'static str, label: &'static str, separation: bool, part: bool }

const REPAIRS: [Repair; 3] = [
    Repair { id: "voice", label: "Clean voice", separation: false, part: true },
    Repair { id: "hum", label: "Remove hum", separation: false, part: false },
    Repair { id: "echo", label: "Remove echo", separation: true, part: true },
];

pub(super) fn repairs() -> Value {
    REPAIRS.iter().map(|repair| json!({
        "id": repair.id, "label": repair.label, "needs_separation": repair.separation, "part": repair.part,
    })).collect()
}

fn repair_args(repair: &Repair, dir: &Path, source: &Source, part: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["audio".into()];
    if repair.id == "hum" || (repair.id == "voice" && !part) {
        args.extend(["clean".into(), dir.into(), (&source.media).into(), "--replace".into()]);
        if repair.id == "hum" { args.push("--hum".into()); }
        return args;
    }
    args.extend(["process".into(), dir.into(), (&source.media).into(), "--workflow".into(), "voice-cleanup".into()]);
    if repair.id == "echo" { args.push("--deecho".into()); }
    if part {
        args.extend(["--from".into(), source.from.to_string().into(), "--to".into(), source.to.to_string().into()]);
    } else {
        args.push("--place".into());
    }
    args
}

/// Repairs a recording in every clip that plays it, or makes a repaired file of the part that one clip plays.
pub(super) fn repair_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let wanted = control::text(params, "repair")?;
    let repair = REPAIRS.iter().find(|repair| repair.id == wanted).context("Choose a repair from the list.")?;
    let part = params["part"].as_bool().unwrap_or(false);
    anyhow::ensure!(repair.part || !part, "{} works on the whole recording only.", repair.label);
    anyhow::ensure!(!repair.separation || separate::is_ready(),
        "Voice separation isn't installed on your Mac yet. Install it first (about 2.2 GB).");
    let (project, _) = session.project();
    let source = source_of(&project, control::text(params, "item")?)?;
    let file = recording_file(&project, &session.dir, &source.media)?;
    if !part && let Some(track) = locked_user(&project, &source.media) {
        anyhow::bail!("Track \"{track}\" is locked and uses this recording. Unlock it first.");
    }
    if part || repair.separation {
        let seconds = if part { source.to - source.from } else { plastic_media::probe::probe(&file)?.duration };
        anyhow::ensure!(seconds <= LONGEST, "That is longer than ten minutes. Split the clip and repair only its part.");
    }
    let args = repair_args(repair, &session.dir, &source, part);
    jobs::start(remote, "sound", repair.label, Some(&session), move |handle| {
        handle.progress(None, &format!("{}…", repair.label));
        let report = handle.plastic(&args)?;
        Ok(json!({"repair": repair.id, "part": part, "clips": report["items_switched"].as_u64().or(report["clips_placed"].as_u64())}))
    })
}

fn locked_user<'a>(project: &'a Project, media: &str) -> Option<&'a str> {
    project.tracks.iter().filter(|track| track.locked)
        .find(|track| track.items.iter().any(|item| item.content.sound().is_some_and(|(id, ..)| id == media)))
        .map(|track| track.name.as_str())
}

// MARK: A separate microphone

/// Clips that move with a recording. The command moves a clip by its picture or by its sound.
fn placed(project: &Project, media: &str) -> usize {
    project.tracks.iter().flat_map(|track| &track.items)
        .filter(|item| item.content.media() == Some(media) || item.content.sound().is_some_and(|(id, ..)| id == media)).count()
}

pub(super) fn sources(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let sources: Vec<_> = project.media.iter().filter(|(_, media)| has_sound(&media.kind)).map(|(id, media)| json!({
        "id": id, "name": media.name, "clips": placed(&project, id),
        "video": matches!(media.kind, MediaKind::Video { .. }),
    })).collect();
    Ok(json!({"sources": sources}))
}

/// Compares two recordings of the same moment. `apply` then moves the microphone's clips onto the camera's clock.
pub(super) fn sync_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let camera = control::text(params, "camera")?.to_owned();
    let microphone = control::text(params, "microphone")?.to_owned();
    let apply = params["apply"].as_bool().unwrap_or(false);
    anyhow::ensure!(camera != microphone, "Choose two different recordings.");
    let (project, _) = session.project();
    for (media, name) in [(&camera, "camera"), (&microphone, "microphone")] {
        recording_file(&project, &session.dir, media)?;
        anyhow::ensure!(!apply || placed(&project, media) > 0, "Add the {name} recording to the timeline first.");
    }
    let dir = session.dir.clone();
    let title = if apply { "Lining up microphone" } else { "Comparing recordings" };
    jobs::start(remote, "sound", title, Some(&session), move |handle| {
        handle.progress(None, "Listening to both recordings…");
        let mut args: Vec<OsString> = vec!["audio".into(), "sync".into(), dir.into(), (&camera).into(), (&microphone).into()];
        if apply { args.push("--apply".into()); }
        let report = handle.plastic(&args)?;
        Ok(json!({"sync": {
            "camera": camera, "microphone": microphone, "applied": apply,
            "offset_seconds": report["offset_seconds"], "drift_ppm": report["drift_ppm"], "confidence": report["confidence"],
            "clips": report["items"].as_array().map_or(0, Vec::len),
        }}))
    })
}

// MARK: Keys

struct Lane { id: &'static str, label: &'static str, field: &'static str, unit: &'static str, min: f32, max: f32, log: bool }

const LANES: [Lane; 2] = [
    Lane { id: "volume", label: "Volume", field: "volumeKeyframes", unit: "%", min: 0., max: 200., log: false },
    Lane { id: "low_pass", label: "Low-pass filter", field: "lowPassKeyframes", unit: "Hz", min: 20., max: 20_000., log: true },
];

impl Lane {
    fn keys(&self, gain: &Gain) -> Vec<Keyframe> {
        let keys = if self.id == "volume" { gain.fx.volume_keyframes } else { gain.fx.low_pass_keyframes };
        keys.map_or(vec![], |keys| keys.as_slice().to_vec())
    }

    fn value(&self, params: &Value) -> Result<f32> {
        let value = params["value"].as_f64().context("The value of the key is missing.")? as f32;
        anyhow::ensure!((self.min..=self.max).contains(&value), "{} must be between {} and {} {}.", self.label, self.min, self.max, self.unit);
        Ok(value)
    }
}

/// Times count from the start of the clip. A key that exists is named by its place and its time, so an edit never
/// reaches another key.
enum KeyEdit {
    Set { at: Time, value: f32 },
    Move { index: usize, from: Time, at: Time, value: f32 },
    Delete { index: usize, from: Time },
    Clear,
}

fn changed_keys(mut keys: Vec<Keyframe>, edit: &KeyEdit, len: Time, frame: Time) -> Result<Vec<Keyframe>> {
    let snap = |at: Time| Time(((at.0.clamp(0, len.0) + frame.0 / 2) / frame.0 * frame.0).min(len.0));
    let known = |keys: &[Keyframe], index: usize, from: Time| {
        anyhow::ensure!(keys.get(index).is_some_and(|key| key.time == from), "That key changed in the meantime. Look at the curve again.");
        Ok(())
    };
    match *edit {
        KeyEdit::Set { at, value } => {
            let at = snap(at);
            // A key less than half a frame away is the same key.
            keys.retain(|key| (key.time.0 - at.0).abs() * 2 >= frame.0);
            let index = keys.partition_point(|key| key.time < at);
            keys.insert(index, Keyframe { time: at, value, ease: None });
            anyhow::ensure!(keys.len() <= MOST_KEYS, "A clip can hold at most {MOST_KEYS} keys.");
        }
        KeyEdit::Move { index, from, at, value } => {
            known(&keys, index, from)?;
            // It stays between its neighbours, so a drag cannot change their order.
            let low = index.checked_sub(1).map_or(0, |before| keys[before].time.0 + frame.0);
            let high = keys.get(index + 1).map_or(len.0, |after| after.time.0 - frame.0);
            keys[index].time = if low <= high { Time(snap(at).0.clamp(low, high)) } else { from };
            keys[index].value = value;
        }
        KeyEdit::Delete { index, from } => {
            known(&keys, index, from)?;
            keys.remove(index);
        }
        KeyEdit::Clear => keys.clear(),
    }
    Ok(keys)
}

fn lanes_json(item: &Item, gain: &Gain, fps: u32) -> Value {
    json!({
        "length": item.end.0 - item.start.0, "frame": Time::of_frame(1, fps).0, "most": MOST_KEYS, "muted": gain.muted == Some(true),
        "lanes": LANES.iter().map(|lane| json!({
            "id": lane.id, "label": lane.label, "unit": lane.unit, "min": lane.min, "max": lane.max, "log": lane.log,
            // What the clip does without keys.
            "rest": if lane.id == "volume" { f32::from(gain.volume) } else { lane.max },
            "keys": lane.keys(gain),
        })).collect::<Vec<_>>(),
    })
}

fn sounding<'a>(project: &'a Project, id: &str) -> Result<(usize, &'a Item, Gain)> {
    let (row, index) = ops::find(project, id).context("That clip is no longer on the timeline.")?;
    let item = &project.tracks[row].items[index];
    let (_, _, gain, _) = item.content.sound().context("That clip has no sound.")?;
    Ok((row, item, gain))
}

pub(super) fn automation(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let (row, item, gain) = sounding(&project, control::text(params, "item")?)?;
    let mut answer = lanes_json(item, &gain, project.canvas.fps);
    answer["locked"] = json!(project.tracks[row].locked);
    Ok(answer)
}

fn keys_op(project: &Project, id: &str, lane: &Lane, edit: &KeyEdit) -> Result<Op> {
    let (row, item, gain) = sounding(project, id)?;
    anyhow::ensure!(!project.tracks[row].locked, "Unlock the clip's track first.");
    let keys = changed_keys(lane.keys(&gain), edit, item.end - item.start, Time::of_frame(1, project.canvas.fps))?;
    let field = if matches!(item.content, Content::Video { .. }) { "audio" } else { "gain" };
    let keys = if keys.is_empty() { Value::Null } else { json!(keys) };
    Ok(Op::Patch { item: id.to_owned(), set: json!({(field): {"fx": {(lane.field): keys}}}) })
}

pub(super) fn edit_automation(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?;
    let wanted = control::text(params, "lane")?;
    let lane = LANES.iter().find(|lane| lane.id == wanted).context("Unknown automation lane.")?;
    let time = |key: &str| params[key].as_i64().map(Time).with_context(|| format!("{key} is missing"));
    let index = || params["index"].as_u64().map(|index| index as usize).context("index is missing");
    let edit = match control::text(params, "action")? {
        "set" => KeyEdit::Set { at: time("at")?, value: lane.value(params)? },
        "move" => KeyEdit::Move { index: index()?, from: time("from")?, at: time("at")?, value: lane.value(params)? },
        "delete" => KeyEdit::Delete { index: index()?, from: time("from")? },
        "clear" => KeyEdit::Clear,
        _ => anyhow::bail!("Unknown key action."),
    };
    let label = format!("{} keys", lane.label);
    let mut answer = session.change(remote, control::text(params, "op")?, &label, |project| {
        let next = prepare_project_edit(project, &keys_op(project, item_id, lane, &edit)?)?;
        Ok((next.project, Some(item_id.to_owned())))
    })?;
    let (project, _) = session.project();
    if let Ok((_, item, gain)) = sounding(&project, item_id) {
        answer["automation"] = lanes_json(item, &gain, project.canvas.fps);
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Time = Time(23_520_000);

    fn project() -> Project {
        serde_json::from_value(json!({
            "id": "sound-test", "name": "Sound",
            "canvas": {"width": 1920, "height": 1080, "fps": 30, "sample_rate": 48000},
            "media": {"mic": {"name": "mic.wav", "path": "media/mic.wav", "type": "audio", "duration": Time::from_millis(20_000).0}},
            "tracks": [{"id": "a", "name": "Voice", "kind": "audio", "visible": true, "muted": false, "items": [{
                "id": "clip", "name": "Mic", "type": "audio", "start": Time::from_millis(1000).0, "end": Time::from_millis(5000).0,
                "media": "mic", "src_in": Time::from_millis(2000).0, "gain": {"volume": 80},
            }]}],
        })).unwrap()
    }

    fn keys(project: &Project, lane: usize) -> Vec<(i64, f32)> {
        let (_, _, gain) = sounding(project, "clip").unwrap();
        LANES[lane].keys(&gain).iter().map(|key| (key.time.0 / FRAME.0, key.value)).collect()
    }

    fn apply(project: &Project, lane: usize, edit: &KeyEdit) -> Result<Project> {
        let next = prepare_project_edit(project, &keys_op(project, "clip", &LANES[lane], edit)?)?.project;
        anyhow::ensure!(next.problems().is_empty(), "{:?}", next.problems());
        Ok(next)
    }

    #[test]
    fn volume_and_low_pass_keys_reach_the_project_and_leave_it_again() {
        let set = |frames: i64, value| KeyEdit::Set { at: Time(FRAME.0 * frames + 5), value };
        let one = apply(&project(), 0, &set(30, 20.)).unwrap();
        let two = apply(&one, 0, &set(0, 100.)).unwrap();
        assert_eq!(keys(&two, 0), [(0, 100.), (30, 20.)], "sorted, and on whole frames");
        let same = apply(&two, 0, &set(30, 50.)).unwrap();
        assert_eq!(keys(&same, 0), [(0, 100.), (30, 50.)], "a key at the same frame is replaced");
        let swept = apply(&same, 1, &set(10, 400.)).unwrap();
        assert_eq!((keys(&swept, 0).len(), keys(&swept, 1)), (2, vec![(10, 400.)]));
        let cleared = apply(&swept, 0, &KeyEdit::Clear).unwrap();
        assert!(keys(&cleared, 0).is_empty() && keys(&cleared, 1).len() == 1);
        assert_eq!(sounding(&cleared, "clip").unwrap().2.volume, 80, "the plain volume was never lost");
    }

    #[test]
    fn a_moved_key_stays_between_its_neighbours_and_must_be_the_one_shown() {
        let key = |frame: i64| Keyframe { time: Time(FRAME.0 * frame), value: 100., ease: None };
        let all = vec![key(0), key(10), key(20)];
        let len = Time(FRAME.0 * 120);
        let edit = |index, from: i64, at: i64| changed_keys(all.clone(),
            &KeyEdit::Move { index, from: Time(FRAME.0 * from), at: Time(FRAME.0 * at), value: 60. }, len, FRAME)
            .map(|keys| keys.iter().map(|key| key.time.0 / FRAME.0).collect::<Vec<_>>());
        assert_eq!(edit(1, 10, 15).unwrap(), [0, 15, 20]);
        assert_eq!(edit(1, 10, 90).unwrap(), [0, 19, 20]);
        assert_eq!(edit(2, 20, 500).unwrap(), [0, 10, 120]);
        assert!(edit(1, 11, 15).is_err(), "another key");
        assert!(changed_keys(all.clone(), &KeyEdit::Delete { index: 3, from: key(20).time }, len, FRAME).is_err());
        let full: Vec<_> = (0..32).map(key).collect();
        assert!(changed_keys(full, &KeyEdit::Set { at: key(40).time, value: 1. }, len, FRAME).is_err());
    }

    #[test]
    fn a_locked_track_and_values_out_of_range_are_refused() {
        let mut locked = project();
        locked.tracks[0].locked = true;
        assert!(apply(&locked, 0, &KeyEdit::Clear).is_err());
        assert_eq!(locked_user(&locked, "mic"), Some("Voice"));
        assert_eq!(locked_user(&project(), "mic"), None);
        assert!(LANES[0].value(&json!({"value": 201})).is_err() && LANES[1].value(&json!({"value": 19})).is_err());
        assert!(LANES[0].value(&json!({"value": 200})).is_ok() && LANES[0].value(&json!({})).is_err());
    }

    #[test]
    fn repairs_become_the_commands_own_options() {
        let source = source_of(&project(), "clip").unwrap();
        assert_eq!((source.media.as_str(), source.from, source.to), ("mic", 2., 6.));
        let args = |id: &str, part| {
            let repair = REPAIRS.iter().find(|repair| repair.id == id).unwrap();
            repair_args(repair, Path::new("/p"), &source, part).iter().map(|arg| arg.to_str().unwrap().to_owned()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(args("hum", false), "audio clean /p mic --replace --hum");
        assert_eq!(args("voice", false), "audio clean /p mic --replace");
        assert_eq!(args("echo", false), "audio process /p mic --workflow voice-cleanup --deecho --place");
        assert_eq!(args("voice", true), "audio process /p mic --workflow voice-cleanup --from 2 --to 6");
    }

    #[test]
    fn a_cut_in_the_recording_is_found_on_the_timeline() {
        let mut project = project();
        let range = (Time::from_millis(2000), Time::from_millis(6000));
        let cut = (Time::from_millis(3000), Time::from_millis(3500));
        assert_eq!(on_timeline(&project.tracks[0].items[0], range, cut), (2., 2.5));
        if let Content::Audio { speed, .. } = &mut project.tracks[0].items[0].content { speed.rate = 2.; }
        assert_eq!(on_timeline(&project.tracks[0].items[0], range, cut), (1.5, 1.75));
        if let Content::Audio { speed, .. } = &mut project.tracks[0].items[0].content { speed.reverse = true; }
        assert_eq!(on_timeline(&project.tracks[0].items[0], range, cut), (2.25, 2.5));
    }
}

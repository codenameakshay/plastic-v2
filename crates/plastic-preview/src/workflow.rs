//! Word timings, animation keys and graphic source edits share the editor's undo boundary.
use super::*;
use crate::chrome::flex_row;
use crate::theme as t;
use panels::{Panel, button, look_of, row};
use plastic_core::model::{
    AssetRef, CaptionSegment, Content, Easing, Item, KeyProp, Keyframe, KeyframeTrack, Look, MediaKind, Repeat, Word,
};
use plastic_core::time::Time;
use std::path::Path;
use std::rc::Rc;

#[path = "x3_timeline_watch.rs"]
mod x3_timeline_watch;
pub(crate) use x3_timeline_watch::TimelineWatch;
use x3_timeline_watch::DIVERGENT_PROJECTION_MESSAGE;

const TIMELINE_NOT_APPLIED_NOTE: &str = "timeline.tsx not applied: ";

fn clear_restored_timeline_note(watch: &TimelineWatch, note: &mut Option<String>) {
    if watch.is_canonical_baseline() {
        note.take_if(|note| note.strip_prefix(TIMELINE_NOT_APPLIED_NOTE) == Some(DIVERGENT_PROJECTION_MESSAGE));
    }
}

/// Rebuild both caption representations. The renderer prefers segments when present.
pub fn word_patch(item: &Item, words: Vec<Word>) -> Result<serde_json::Value> {
    let Content::Caption { style, .. } = &item.content else {
        anyhow::bail!("not a caption")
    };
    let len = Time(
        item.end
            .0
            .checked_sub(item.start.0)
            .context("caption duration overflow")?,
    );
    anyhow::ensure!(
        words.iter().all(|w| !w.text.trim().is_empty()
            && w.start >= Time::ZERO
            // Captions from before can hold a word that was heard without a length.
            && w.end >= w.start
            && w.end <= len),
        "word must have text and a span inside the caption"
    );
    anyhow::ensure!(
        words.windows(2).all(|w| w[0].end <= w[1].start),
        "words must stay ordered without overlaps"
    );
    let count = style
        .segments
        .first()
        .map_or(words.len().max(1), |s| s.words.len().max(1));
    let segments: Vec<_> = if style.segments.is_empty() {
        vec![]
    } else {
        words
            .chunks(count)
            .map(|chunk| CaptionSegment {
                text: chunk
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                start: chunk[0].start,
                end: chunk[chunk.len() - 1].end,
                words: chunk.to_vec(),
            })
            .collect()
    };
    Ok(
        serde_json::json!({"text":words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),"words":words,"style":{"segments":segments}}),
    )
}

pub fn transcript_words_for_text(old: &[Word], len: Time, text: &str) -> Vec<Word> {
    crate::editing::retime_caption_words(old, len, text, true)
}

pub fn retime_word(item: &Item, index: usize, end: bool, delta: Time) -> Result<serde_json::Value> {
    let Content::Caption { words, .. } = &item.content else {
        anyhow::bail!("not a caption")
    };
    let mut words = words.clone();
    let len = Time(
        item.end
            .0
            .checked_sub(item.start.0)
            .context("caption duration overflow")?,
    );
    let w = words.get(index).context("unknown word")?;
    let (lo, hi, value) = if end {
        (
            Time(w.start.0.checked_add(1).context("word time overflow")?),
            words.get(index + 1).map_or(len, |w| w.start),
            w.end,
        )
    } else {
        (
            index.checked_sub(1).map_or(Time::ZERO, |n| words[n].end),
            Time(w.end.0.checked_sub(1).context("word time overflow")?),
            w.start,
        )
    };
    anyhow::ensure!(
        lo <= hi,
        "word has no room to move without crossing a neighbour"
    );
    let value = Time(value.0.saturating_add(delta.0).clamp(lo.0, hi.0));
    if end {
        words[index].end = value;
    } else {
        words[index].start = value;
    }
    word_patch(item, words)
}

pub const PROPERTIES: [(KeyProp, &str); 33] = [
    (KeyProp::X, "x"),
    (KeyProp::Y, "y"),
    (KeyProp::Scale, "scale"),
    (KeyProp::Rotation, "rotation"),
    (KeyProp::Opacity, "opacity"),
    (KeyProp::GaussianBlur, "blur"),
    (KeyProp::BorderRadius, "radius"),
    (KeyProp::MaskX, "mask x"),
    (KeyProp::MaskY, "mask y"),
    (KeyProp::MaskFeather, "feather"),
    (KeyProp::DirectionalBlur, "dir blur"),
    (KeyProp::Sharpen, "sharpen"),
    (KeyProp::GlowIntensity, "glow"),
    (KeyProp::ShadowOpacity, "shadow"),
    (KeyProp::CornerTlX, "TL X"),
    (KeyProp::CornerTlY, "TL Y"),
    (KeyProp::CornerTrX, "TR X"),
    (KeyProp::CornerTrY, "TR Y"),
    (KeyProp::CornerBrX, "BR X"),
    (KeyProp::CornerBrY, "BR Y"),
    (KeyProp::CornerBlX, "BL X"),
    (KeyProp::CornerBlY, "BL Y"),
    (KeyProp::ScaleX, "width"),
    (KeyProp::ScaleY, "height"),
    (KeyProp::CropLeft, "crop left"),
    (KeyProp::CropTop, "crop top"),
    (KeyProp::CropRight, "crop right"),
    (KeyProp::CropBottom, "crop bottom"),
    (KeyProp::MaskW, "mask w"),
    (KeyProp::MaskH, "mask h"),
    (KeyProp::MaskExpand, "mask expand"),
    (KeyProp::TiltX, "tilt x"),
    (KeyProp::TiltY, "tilt y"),
];

pub(crate) fn property_visible_in_keys(look: &Look, property: KeyProp) -> bool {
    look.keyframes.iter().any(|track| track.property == property)
        || match property {
            KeyProp::X
            | KeyProp::Y
            | KeyProp::Scale
            | KeyProp::Rotation
            | KeyProp::Opacity
            | KeyProp::GaussianBlur
            | KeyProp::BorderRadius => true,
            // These rows show once they are in use, so the list stays short.
            KeyProp::CropLeft | KeyProp::CropTop | KeyProp::CropRight | KeyProp::CropBottom => look.crop != plastic_core::model::Crop::default(),
            KeyProp::ScaleX | KeyProp::ScaleY => look.fx.stretch.is_some(),
            KeyProp::TiltX | KeyProp::TiltY => look.fx.tilt.is_some(),
            KeyProp::MaskX | KeyProp::MaskY | KeyProp::MaskFeather | KeyProp::MaskW | KeyProp::MaskH | KeyProp::MaskExpand => look.fx.mask.is_some(),
            KeyProp::DirectionalBlur => look.fx.directional_blur.is_some(),
            KeyProp::Sharpen => look.fx.sharpen.is_some(),
            KeyProp::GlowIntensity => look.fx.glow.is_some(),
            KeyProp::ShadowOpacity => look.fx.drop_shadow.is_some(),
            KeyProp::CornerTlX
            | KeyProp::CornerTlY
            | KeyProp::CornerTrX
            | KeyProp::CornerTrY
            | KeyProp::CornerBrX
            | KeyProp::CornerBrY
            | KeyProp::CornerBlX
            | KeyProp::CornerBlY => look.fx.corner_pin.is_some(),
        }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySelection {
    item: String,
    property: KeyProp,
    time: Time,
}

impl KeySelection {
    pub(crate) fn new(item: String, property: KeyProp, time: Time) -> Self {
        Self { item, property, time }
    }

    pub(crate) fn item(&self) -> &str {
        &self.item
    }

    pub(crate) fn property(&self) -> KeyProp {
        self.property
    }

    pub(crate) fn time(&self) -> Time {
        self.time
    }

    pub(crate) fn matches(&self, item: &str, property: KeyProp, time: Time) -> bool {
        self.item == item && self.property == property && self.time == time
    }

    pub(crate) fn indices(&self, item: &Item) -> Option<(usize, usize)> {
        if self.item != item.id {
            return None;
        }
        let (track, keys) = look_of(item)?.keyframes.iter().enumerate()
            .find(|(_, track)| track.property == self.property)?;
        let key = keys.keyframes.iter().position(|key| key.time == self.time)?;
        Some((track, key))
    }
}

/// Whole-frame drag delta from pixel offset `dx` at timeline `zoom` (px/sec).
pub(crate) fn drag_frame_delta(dx: f32, zoom: f32, fps: u32) -> i64 {
    if !dx.is_finite() || !zoom.is_finite() || zoom <= 0.0 || fps == 0 {
        return 0;
    }
    ((f64::from(dx) / f64::from(zoom)) * f64::from(fps)).round() as i64
}

/// Moves `selection` by `frames` whole frames using `move_key`, refusing locked tracks,
/// collisions, and times outside the clip.
pub(crate) fn move_key_by_frames(
    project: &Project,
    selection: &KeySelection,
    frames: i64,
    fps: u32,
) -> Result<(Op, KeySelection)> {
    let (row, index) = ops::find(project, selection.item()).context("keyframe clip no longer exists")?;
    anyhow::ensure!(!project.tracks[row].locked, "Track is locked.");
    let item = &project.tracks[row].items[index];
    let (track_idx, key_idx) = selection.indices(item).context("keyframe no longer exists")?;
    let step = Time::of_frame(1, fps).0;
    let delta = Time(step.checked_mul(frames).context("key time overflow")?);
    let set = move_key(item, track_idx, key_idx, delta)?;
    let new_time = Time(selection.time().0.checked_add(delta.0).context("key time overflow")?);
    Ok((
        Op::Patch { item: item.id.clone(), set },
        KeySelection::new(selection.item().to_owned(), selection.property(), new_time),
    ))
}

/// Builds one `Op::Patch` that removes `selection` from an unlocked track.
pub(crate) fn delete_key_op(project: &Project, selection: &KeySelection) -> Option<Op> {
    let (row, index) = ops::find(project, selection.item())?;
    if project.tracks[row].locked {
        return None;
    }
    let item = &project.tracks[row].items[index];
    let (track_idx, key_idx) = selection.indices(item)?;
    let mut tracks = look_of(item)?.keyframes.clone();
    tracks.get_mut(track_idx)?.keyframes.remove(key_idx);
    if tracks[track_idx].keyframes.is_empty() {
        tracks.remove(track_idx);
    }
    Some(Op::Patch {
        item: item.id.clone(),
        set: serde_json::json!({"look":{"keyframes":tracks}}),
    })
}

/// Switches a property lane cleanly between Linear and Ease in and out.
pub(crate) fn lane_easing_op(
    project: &Project,
    item_id: &str,
    property: KeyProp,
    ease: Easing,
) -> Option<Op> {
    let (row, index) = ops::find(project, item_id)?;
    if project.tracks[row].locked {
        return None;
    }
    let item = &project.tracks[row].items[index];
    let look = look_of(item)?;
    if !look.keyframes.iter().any(|track| track.property == property && !track.keyframes.is_empty()) {
        return None;
    }
    let mut tracks = look.keyframes.clone();
    for track in tracks.iter_mut().filter(|track| track.property == property) {
        if matches!(ease, Easing::Linear | Easing::EaseInOut) {
            track.ease_in_out = ease == Easing::EaseInOut;
            for key in &mut track.keyframes {
                key.ease = None;
            }
        } else {
            for key in &mut track.keyframes {
                key.ease = Some(ease);
            }
        }
    }
    Some(Op::Patch {
        item: item.id.clone(),
        set: serde_json::json!({"look":{"keyframes":tracks}}),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct CopiedKeyframes {
    pub property: KeyProp,
    pub ease_in_out: bool,
    pub repeat: Option<Repeat>,
    /// Keyframes shifted so the earliest key is at `Time::ZERO`.
    pub keyframes: Vec<Keyframe>,
}

impl gpui::Global for CopiedKeyframes {}

/// Copies every keyframe in `property` on `item`, keeping relative timing from the first key.
pub fn copy_keyframes(item: &Item, property: KeyProp) -> Option<CopiedKeyframes> {
    let track = look_of(item)?.keyframes.iter().find(|t| t.property == property)?;
    if track.keyframes.is_empty() {
        return None;
    }
    let mut keys = track.keyframes.clone();
    keys.sort_by_key(|k| k.time);
    let origin = keys[0].time;
    for key in &mut keys {
        key.time = Time(key.time.0.checked_sub(origin.0)?);
    }
    Some(CopiedKeyframes {
        property,
        ease_in_out: track.ease_in_out,
        repeat: track.repeat,
        keyframes: keys,
    })
}

/// Pastes `copied` onto `item_id` anchored at `playhead` (clamped inside the clip).
/// Keys falling past the clip's end are omitted; keys on an existing timestamp replace it.
pub fn paste_keyframes_op(
    project: &Project,
    item_id: &str,
    copied: &CopiedKeyframes,
    playhead: Time,
) -> Option<Op> {
    let (row, index) = ops::find(project, item_id)?;
    if project.tracks[row].locked || copied.keyframes.is_empty() {
        return None;
    }
    let item = &project.tracks[row].items[index];
    let look = look_of(item)?;
    let len = Time(item.end.0.checked_sub(item.start.0)?);
    if len < Time::ZERO {
        return None;
    }
    let at = crate::keyed_edit::local_time(item, playhead);
    let mut tracks = look.keyframes.clone();
    let track_idx = match tracks.iter().position(|t| t.property == copied.property) {
        Some(i) => i,
        None => {
            tracks.push(plastic_core::model::KeyframeTrack {
                property: copied.property,
                keyframes: Vec::new(),
                ease_in_out: copied.ease_in_out,
                repeat: copied.repeat,
            });
            tracks.len() - 1
        }
    };
    let target = &mut tracks[track_idx];
    let target_default = if target.ease_in_out { Easing::EaseInOut } else { Easing::Linear };
    let source_default = if copied.ease_in_out { Easing::EaseInOut } else { Easing::Linear };
    let mut pasted = 0usize;
    for key in &copied.keyframes {
        let Some(time) = at.0.checked_add(key.time.0).map(Time) else { continue };
        if time < Time::ZERO || time > len {
            continue;
        }
        let ease = key.ease.or_else(|| (source_default != target_default).then_some(source_default));
        let incoming = Keyframe { time, value: key.value, ease };
        if let Some(existing) = target.keyframes.iter_mut().find(|k| k.time == time) {
            *existing = incoming;
        } else {
            target.keyframes.push(incoming);
        }
        pasted += 1;
    }
    if pasted == 0 {
        return None;
    }
    target.keyframes.sort_by_key(|k| k.time);
    Some(Op::Patch {
        item: item.id.clone(),
        set: serde_json::json!({"look":{"keyframes":tracks}}),
    })
}

pub fn move_key(item: &Item, track: usize, key: usize, delta: Time) -> Result<serde_json::Value> {
    let item_len = item
        .end
        .0
        .checked_sub(item.start.0)
        .context("item duration overflow")?;
    let mut tracks = look_of(item)
        .context("item has no motion")?
        .keyframes
        .clone();
    let keys = &mut tracks.get_mut(track).context("unknown property")?.keyframes;
    let old = keys.get(key).context("unknown key")?.time;
    let value = Time(old.0.checked_add(delta.0).context("key time overflow")?);
    anyhow::ensure!(
        value >= Time::ZERO && value.0 <= item_len,
        "Keyframes must stay inside the clip."
    );
    anyhow::ensure!(
        !keys
            .iter()
            .enumerate()
            .any(|(n, k)| n != key && k.time == value),
        "There is already a keyframe on this frame."
    );
    keys[key].time = value;
    keys.sort_by_key(|k| k.time);
    Ok(serde_json::json!({"look":{"keyframes":tracks}}))
}

/// Sets the curve that leaves one key, or every key of the track.
pub(crate) fn curve_edit(look: &Look, property: KeyProp, key: Option<usize>, ease: Easing) -> serde_json::Value {
    let mut tracks = look.keyframes.clone();
    for track in tracks.iter_mut().filter(|track| track.property == property) {
        for (_, k) in track.keyframes.iter_mut().enumerate().filter(|(n, _)| key.is_none_or(|key| key == *n)) {
            k.ease = Some(ease);
        }
    }
    serde_json::json!({"look":{"keyframes":tracks}})
}

pub(crate) fn repeat_edit(look: &Look, property: KeyProp, repeat: Option<Repeat>) -> serde_json::Value {
    let mut tracks = look.keyframes.clone();
    for track in tracks.iter_mut().filter(|track| track.property == property) { track.repeat = repeat; }
    serde_json::json!({"look":{"keyframes":tracks}})
}

/// The frame of the nearest keyframe of any property before or after `from`.
pub(crate) fn neighbour_key(item: &Item, from: u64, fps: u32, total: u64, forward: bool) -> Option<u64> {
    let frames = look_of(item)?.keyframes.iter().flat_map(|track| &track.keyframes)
        .filter_map(|key| item.start.0.checked_add(key.time.0).map(Time))
        .filter(|time| *time >= item.start && *time < item.end)
        .map(|time| time.frame_ceil(fps))
        .filter(|frame| *frame < total);
    if forward { frames.filter(|frame| *frame > from).min() } else { frames.filter(|frame| *frame < from).max() }
}

/// The curve that a whole row has, or that `key` has. None when they differ.
pub(crate) fn row_curve(track: &KeyframeTrack, key: Option<usize>) -> Option<Easing> {
    let mut curves = track.keyframes.iter().enumerate()
        .filter(|(n, _)| key.is_none_or(|key| key == *n)).map(|(_, key)| track.ease_from(key));
    let first = curves.next();
    first.filter(|first| curves.all(|curve| curve == *first))
}

pub(crate) fn curve_label(ease: Easing) -> String {
    let Some((name, _)) = Easing::NAMED.iter().find(|(_, named)| *named == ease) else { return "Custom".into() };
    let name = name.replace('-', " ");
    name[..1].to_uppercase() + &name[1..]
}

fn source_unchanged(project: &Project, id: &str, accepted: &str) -> bool {
    matches!(project.media.get(id).map(|m| &m.kind), Some(MediaKind::Code { source, .. }) if source == accepted)
}

fn source_check_is_current(snapshot: &Project, current: &Project, id: &str, accepted: &str) -> bool {
    source_unchanged(current, id, accepted)
        && [(snapshot, current), (current, snapshot)].into_iter().all(|(old, new)| {
            !plastic_render::code_check::changed_draws(Some(old), new)
                .iter().any(|check| check.media == id)
        })
}

/// One inspector asset button: 0 nudges the in point back a frame, 1 forward, 2 toggles loop.
pub(crate) fn asset_control(asset: &AssetRef, action: usize, fps: f64) -> AssetRef {
    let (offset, looping) = match action {
        2 => (asset.offset(), !asset.looping()),
        _ => ((asset.offset() + if action == 0 { -1. } else { 1. } / fps).max(0.), asset.looping()),
    };
    AssetRef::new(asset.media(), offset, looping).with_matte(asset.matte())
}

pub(crate) fn graphic_on_locked_track(project: &Project, id: &str) -> bool {
    project
        .tracks
        .iter()
        .any(|t| t.locked && t.items.iter().any(|i| i.content.media() == Some(id)))
}

pub(crate) fn word_target_matches(project: &Project, id: &str, index: usize, expected: &Word) -> bool {
    ops::find(project, id).is_some_and(|(t, i)| {
        matches!(&project.tracks[t].items[i].content, Content::Caption { words, .. } if words.get(index) == Some(expected))
    })
}

/// Splits the word at `index`, or joins it with the next one.
pub(crate) fn split_or_merge_words(words: &[Word], index: usize, merge: bool) -> Result<Vec<Word>> {
    let mut words = words.to_vec();
    anyhow::ensure!(index < words.len(), "unknown word");
    if merge {
        anyhow::ensure!(index + 1 < words.len(), "select a word with a following neighbour");
        let right = words.remove(index + 1);
        words[index].text.push(' ');
        words[index].text.push_str(&right.text);
        words[index].end = right.end;
    } else {
        let (left, right) = split_word_parts(&words[index])?;
        words[index] = left;
        words.insert(index + 1, right);
    }
    Ok(words)
}

/// Moves one end of a word to a time in seconds, typed as text and counted from the caption's start.
pub(crate) fn retime_word_to(item: &Item, index: usize, end: bool, text: &str) -> Result<serde_json::Value> {
    let Content::Caption { words, .. } = &item.content else {
        anyhow::bail!("not a caption")
    };
    let word = words.get(index).context("unknown word")?;
    let value = if end { word.end } else { word.start };
    let target = text.trim().parse::<f64>().ok()
        .filter(|n| *n >= 0.).and_then(Time::try_from_secs).context("Enter a valid time in seconds.")?;
    retime_word(item, index, end, Time(target.0.saturating_sub(value.0)))
}

fn split_word_parts(word: &Word) -> Result<(Word, Word)> {
    let boundary = word
        .text
        .char_indices()
        .nth(word.text.chars().count() / 2)
        .map(|(n, _)| n)
        .unwrap_or(0);
    let span = word
        .end
        .0
        .checked_sub(word.start.0)
        .context("word time overflow")?;
    anyhow::ensure!(
        boundary != 0 && span >= 2,
        "word needs two characters and a splittable span"
    );
    let mid = Time(
        word.start
            .0
            .checked_add(span / 2)
            .context("word time overflow")?,
    );
    Ok((
        Word {
            text: word.text[..boundary].trim().into(),
            start: word.start,
            end: mid,
        },
        Word {
            text: word.text[boundary..].trim().into(),
            start: mid,
            end: word.end,
        },
    ))
}

fn key_target_matches(
    project: &Project,
    id: &str,
    track: usize,
    key: usize,
    property: KeyProp,
    expected: Keyframe,
) -> bool {
    ops::find(project, id).is_some_and(|(t, i)| {
        look_of(&project.tracks[t].items[i]).is_some_and(|look| {
            look.keyframes.get(track).is_some_and(|track| {
                track.property == property && track.keyframes.get(key) == Some(&expected)
            })
        })
    })
}

/// Annotation formats: `// @range strength 0 2 0.1` or a uniform's `// min=0 max=2 step=0.1`.
pub fn parameter_range(source: &str, name: &str, value: f64) -> (f64, f64, f64) {
    for line in source.lines().filter(|l| {
        l.split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| w == name)
    }) {
        if let Some((_, range)) = line.split_once("@range") {
            let v: Vec<_> = range
                .split_whitespace()
                .skip(1)
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if v.len() >= 3 && v.iter().all(|n| n.is_finite()) && v[0] < v[1] && v[2] > 0. {
                return (v[0], v[1], v[2]);
            }
        }
        let number = |key: &str| {
            line.split_once(key)
                .and_then(|(_, v)| v.split(|c: char| c.is_whitespace() || c == ',').next())
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|n| n.is_finite())
        };
        if let (Some(min), Some(max)) = (number("min="), number("max="))
            && min < max
        {
            let step = number("step=")
                .filter(|s| *s > 0.)
                .unwrap_or((max - min) / 100.);
            return (min, max, step);
        }
    }
    let span = value.abs().max(1.) * 10.;
    (-span, span, if value.abs() > 10. { 1. } else { 0.1 })
}

pub struct SourceWatch {
    pub media: String,
    pub path: PathBuf,
    accepted: String,
    attempted: Option<(String, std::time::SystemTime)>,
    polled: Instant,
    pending: Option<graphic_edit::Approval<(String, Project)>>,
}

impl SourceWatch {
    fn next_source(&mut self) -> std::io::Result<Option<String>> {
        let metadata = std::fs::metadata(&self.path)?;
        if metadata.len() > 1_048_576 {
            return Err(std::io::Error::other("graphic source exceeds 1 MiB"));
        }
        let modified = metadata.modified()?;
        let source = std::fs::read_to_string(&self.path)?;
        if source == self.accepted
            || self.attempted.as_ref().is_some_and(|(old, at)| *at == modified && *old == source)
        {
            return Ok(None);
        }
        self.attempted = Some((source.clone(), modified));
        Ok(Some(source))
    }
}

impl Drop for SourceWatch {
    fn drop(&mut self) {
        cleanup_source_watch(&self.path, &self.accepted);
    }
}

fn cleanup_source_watch(path: &Path, accepted: &str) {
    if std::fs::read_to_string(path).is_ok_and(|source| source == accepted) {
        let _ = std::fs::remove_file(path);
    }
    let parent = path.parent().unwrap_or(path);
    let _ = std::fs::remove_file(parent.join("lint-candidate.tsx"));
    let _ = std::fs::remove_dir(parent);
}

impl Preview {
    pub(crate) fn poll_timeline_source(&mut self) {
        if self.read_only() { return; }
        if self.graphic_edit.is_some() || self.drag.is_some() || self.draft.is_some()
            || self.external.is_some() || self.editor_modal_open()
        {
            return;
        }
        let edit = match self.timeline_watch.poll(&self.dir, &self.saved, &self.app.revision) {
            Ok(Some(edit)) => edit,
            Ok(None) => {
                clear_restored_timeline_note(&self.timeline_watch, &mut self.note);
                return;
            }
            Err(error) => {
                self.note = Some(format!("{TIMELINE_NOT_APPLIED_NOTE}{error:#}"));
                return;
            }
        };
        let checks = graphic_edit::changed_sources(&self.saved, &edit.project);
        self.approve_graphic_edit(checks, move |this| {
            if this.read_only() { return; }
            match this.app.disk(true) {
                Ok(Some(disk)) => {
                    this.merge_observed_disk(disk);
                    this.note = Some("A newer project revision arrived; timeline.tsx was not applied. Review and retry.".into());
                    return;
                }
                Ok(None) => {}
                Err(error) => {
                    if !this.mark_incompatible(&error) {
                        this.note = Some(format!("timeline.tsx not applied: {error:#}"));
                    }
                    return;
                }
            }
            let live = match edit.merge_live(&this.saved, &this.project) {
                Ok(live) => live,
                Err(error) => {
                    this.note = Some(format!("{error:#}"));
                    return;
                }
            };
            match edit.commit(&this.dir) {
                Ok(true) => {
                    let previous = HistoryState { project: this.project.clone(), selected: this.selected.clone() };
                    let disk = edit.project;
                    let revision = this.app.saved(&disk);
                    this.adopt_merge(live, disk);
                    this.history.push(previous);
                    if this.history.len() > UNDO_DEPTH {
                        this.history.drop_oldest();
                    }
                    this.future.clear();
                    if let Some(chat) = &mut this.chat { chat.editor_saved(); }
                    this.note = Some(match revision {
                        Ok(()) => "Applied timeline.tsx".into(),
                        Err(error) => format!("timeline.tsx applied, but could not record the revision: {error:#}"),
                    });
                }
                Ok(false) => {}
                Err(error) => this.note = Some(format!("timeline.tsx not applied: {error:#}")),
            }
        });
    }

    pub fn word_dialog(&mut self, index: usize) {
        let Some(Item {
            id,
            content: Content::Caption { words, .. },
            ..
        }) = self.selected_item()
        else {
            return;
        };
        let Some(word) = words.get(index) else { return };
        let (id, text) = (id.clone(), word.text.clone());
        let expected = word.clone();
        self.word_cursor = index;
        self.ask_checked(
            "Word text",
            &text,
            id,
            Some(Box::new(move |project, id| {
                word_target_matches(project, id, index, &expected)
            })),
            move |text| DialogEdit::Word(index, text),
        );
    }

    pub fn correct_word(&mut self, id: &str, index: usize, text: &str) {
        let Some((t, i)) = ops::find(&self.project, id) else {
            return;
        };
        let item = &self.project.tracks[t].items[i];
        let Content::Caption { words, .. } = &item.content else {
            return;
        };
        let mut words = words.clone();
        if let Some(word) = words.get_mut(index) {
            word.text = text.trim().to_string();
        }
        match word_patch(item, words) {
            Ok(set) => self.edit(Op::Patch {
                item: id.into(),
                set,
            }),
            Err(e) => self.note = Some(e.to_string()),
        }
    }

    fn word_time(&mut self, index: usize, end: bool, direction: i64) {
        let Some(item) = self.selected_item() else {
            return;
        };
        match retime_word(
            item,
            index,
            end,
            Time(Time::of_frame(1, self.fps).0 * direction),
        ) {
            Ok(set) => self.patch_selected(set),
            Err(e) => self.note = Some(e.to_string()),
        }
    }

    fn ask_word_time(&mut self, index: usize, end: bool) {
        let Some(item) = self.selected_item() else {
            return;
        };
        let Content::Caption { words, .. } = &item.content else {
            return;
        };
        let Some(expected) = words.get(index).cloned() else {
            return;
        };
        let value = if end { expected.end } else { expected.start };
        self.ask_checked(
            if end { "Word end (seconds)" } else { "Word start (seconds)" },
            &format!("{:.3}", value.secs()),
            item.id.clone(),
            Some(Box::new(move |project, id| {
                word_target_matches(project, id, index, &expected)
            })),
            move |text| DialogEdit::WordTime(index, end, text),
        );
    }

    pub(crate) fn set_word_time(&mut self, id: &str, index: usize, end: bool, text: &str) {
        let Some((t, i)) = ops::find(&self.project, id) else {
            return;
        };
        let item = &self.project.tracks[t].items[i];
        if !matches!(&item.content, Content::Caption { words, .. } if index < words.len()) {
            return;
        }
        match retime_word_to(item, index, end, text) {
            Ok(set) => self.edit(Op::Patch { item: id.to_owned(), set }),
            Err(e) => self.note = Some(e.to_string()),
        }
    }

    fn split_word(&mut self, index: usize, merge: bool) {
        let Some(item) = self.selected_item() else {
            return;
        };
        let Content::Caption { words, .. } = &item.content else {
            return;
        };
        if index >= words.len() {
            return;
        }
        match split_or_merge_words(words, index, merge).and_then(|words| word_patch(item, words)) {
            Ok(set) => self.patch_selected(set),
            Err(e) => self.note = Some(e.to_string()),
        }
    }

    fn jump_keyframe(&mut self, forward: bool) {
        let frame = self.selected_item().and_then(|item| neighbour_key(item, self.target, self.fps, self.total, forward));
        if let Some(frame) = frame {
            self.seek(frame);
        }
    }

    fn key_action(&mut self, track: usize, key: usize, action: &str) {
        let Some(item) = self.selected_item() else {
            return;
        };
        let Some(look) = look_of(item) else { return };
        if action == "value" {
            let Some(k) = look.keyframes.get(track).and_then(|t| t.keyframes.get(key)) else {
                return;
            };
            let (id, value, property, expected) = (
                item.id.clone(),
                k.value.to_string(),
                look.keyframes[track].property,
                *k,
            );
            self.ask_checked(
                "Key value",
                &value,
                id,
                Some(Box::new(move |project, id| {
                    key_target_matches(project, id, track, key, property, expected)
                })),
                move |v| DialogEdit::KeyValue(track, key, v),
            );
            return;
        }
        if action == "earlier" || action == "later" {
            let delta = Time(Time::of_frame(1, self.fps).0 * if action == "earlier" { -1 } else { 1 });
            match move_key(item, track, key, delta) {
                Ok(set) => {
                    let next = self.key_cursor.clone().map(|mut cursor| {
                        cursor.time = cursor.time + delta;
                        cursor
                    });
                    self.patch_selected(set);
                    if let Some(next) = next
                        && self.selected_item().is_some_and(|item| next.indices(item).is_some())
                    {
                        self.key_cursor = Some(next);
                    }
                }
                Err(e) => self.note = Some(e.to_string()),
            }
            return;
        }
        let mut tracks = look.keyframes.clone();
        if let Some(t) = tracks.get_mut(track) {
            if action == "delete" && key < t.keyframes.len() {
                t.keyframes.remove(key);
                if t.keyframes.is_empty() {
                    tracks.remove(track);
                }
                self.key_cursor = None;
            }
        }
        self.patch_selected(serde_json::json!({"look":{"keyframes":tracks}}));
    }

    /// Removes the selected keyframe before any clip delete can run. Returns `true` when
    /// a keyframe was selected (handled or refused because its track is locked).
    pub(crate) fn delete_selected_keyframe(&mut self, window: &mut Window) -> bool {
        let Some(cursor) = self.key_cursor.clone() else {
            return false;
        };
        let Some((row, index)) = ops::find(&self.project, cursor.item()) else {
            self.key_cursor = None;
            return false;
        };
        if cursor.indices(&self.project.tracks[row].items[index]).is_none() {
            self.key_cursor = None;
            return false;
        }
        if self.project.tracks[row].locked {
            self.note = Some("Track is locked.".into());
            return true;
        }
        if let Some(op) = delete_key_op(&self.project, &cursor) {
            self.edit_with_selection(op, true);
            self.key_cursor = None;
            window.focus(&self.focus);
            return true;
        }
        false
    }

    pub fn change_key_value(&mut self, id: &str, track: usize, key: usize, value: &str) {
        let Some((t, i)) = ops::find(&self.project, id) else {
            return;
        };
        let Some(look) = look_of(&self.project.tracks[t].items[i]) else {
            return;
        };
        let Ok(value) = value.parse::<f32>() else {
            self.note = Some("key value must be a number".into());
            return;
        };
        if !value.is_finite() {
            self.note = Some("key value must be finite".into());
            return;
        }
        let mut tracks = look.keyframes.clone();
        let Some(k) = tracks.get_mut(track).and_then(|t| t.keyframes.get_mut(key)) else {
            return;
        };
        k.value = value;
        self.edit(Op::Patch {
            item: id.into(),
            set: serde_json::json!({"look":{"keyframes":tracks}}),
        });
    }

    fn key_add(&mut self, property: KeyProp) {
        let Some(item) = self.selected_item() else {
            return;
        };
        let Some(look) = look_of(item) else { return };
        let time = crate::keyed_edit::local_time(item, self.playhead());
        let mut tracks = look.keyframes.clone();
        crate::keyed_edit::set_key(&mut tracks, property, time, crate::keyed_edit::shown_value(look, property, time));
        self.patch_selected(serde_json::json!({"look":{"keyframes":tracks}}));
    }

    fn edit_source(&mut self) {
        let Some(Item {
            content: Content::Code { media, .. },
            ..
        }) = self.selected_item()
        else {
            return;
        };
        let Some(MediaKind::Code { source, .. }) = self.project.media.get(media).map(|m| &m.kind)
        else {
            return;
        };
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("plastic-source-{}-{nonce}", std::process::id()));
        let path = dir.join("graphic.tsx");
        if let Err(e) = std::fs::create_dir(&dir).and_then(|_| std::fs::write(&path, source)) {
            self.note = Some(e.to_string());
            return;
        }
        let watch = SourceWatch {
            media: media.clone(),
            path,
            accepted: source.clone(),
            attempted: None,
            polled: Instant::now(),
            pending: None,
        };
        if self.no_activate {
            self.note = Some(format!(
                "Edit {} · save the file to apply",
                watch.path.display()
            ));
            self.source_watch = Some(watch);
            return;
        }
        match std::process::Command::new("open")
            .arg("-t")
            .arg(&watch.path)
            .status()
        {
            Ok(status) if status.success() => {
                self.note = Some(format!(
                    "Editing {} · save the file to apply",
                    watch.path.display()
                ));
                self.source_watch = Some(watch);
            }
            _ => self.note = Some("cannot open the default text editor".into()),
        }
    }

    pub fn poll_source(&mut self) {
        if self.read_only() { return; }
        let Some(watch) = &mut self.source_watch else {
            return;
        };
        if watch.pending.as_ref().is_some_and(graphic_edit::Approval::is_ready)
            && let Some(pending) = watch.pending.take()
        {
            if !watch.attempted.as_ref().is_some_and(|(attempted, _)| {
                std::fs::read_to_string(&watch.path).is_ok_and(|source| source == *attempted)
            }) {
                self.note = Some("Graphic source changed again; the previous check was discarded".into());
                return;
            }
            match pending.finish() {
                Ok((source, snapshot)) => {
                    let id = watch.media.clone();
                    if !source_check_is_current(&snapshot, &self.project, &id, &watch.accepted) {
                        self.note = Some("source edit refused: this graphic changed in the project while the editor was open".into());
                        return;
                    }
                    if graphic_on_locked_track(&self.project, &id) {
                        self.note = Some("source edit refused: a graphic's track is locked".into());
                        return;
                    }
                    let before = self.project.clone();
                    if let Some(MediaKind::Code {
                        source: current, ..
                    }) = self.project.media.get_mut(&id).map(|m| &mut m.kind)
                    {
                        *current = source.clone();
                    }
                    watch.accepted = source;
                    if before != self.project {
                        self.history.push(HistoryState {
                            project: before,
                            selected: self.selected.clone(),
                        });
                        self.future.clear();
                        self.after_edit();
                        self.note = Some("Applied valid graphic source".into());
                    }
                }
                Err(e) => self.note = Some(format!("Graphic source rejected: {e:#}")),
            }
            return;
        }
        if watch.pending.is_some() || watch.polled.elapsed() < Duration::from_millis(500) {
            return;
        }
        watch.polled = Instant::now();
        let source = match watch.next_source() {
            Ok(Some(source)) => source,
            Ok(None) => return,
            Err(e) => {
                self.note = Some(format!("Cannot check graphic source: {e}"));
                return;
            }
        };
        let mut candidate = self.project.clone();
        let Some(MediaKind::Code { source: current, .. }) = candidate.media.get_mut(&watch.media).map(|m| &mut m.kind) else {
            return;
        };
        current.clone_from(&source);
        let checks = graphic_edit::changed_sources(&self.project, &candidate);
        let dir = self.dir.clone();
        match graphic_edit::Approval::start((source, self.project.clone()), move |cancel| {
            graphic_edit::validate(&repo_root(), &dir, &checks, cancel)
        }) {
            Ok(pending) => {
                watch.pending = Some(pending);
                self.note = Some("Checking source…".into());
            }
            Err(e) => self.note = Some(format!("Graphic source rejected: {e:#}")),
        }
    }

    fn asset_dialog(&mut self) {
        let Some(Item {
            content: Content::Code { media, .. },
            ..
        }) = self.selected_item()
        else {
            return;
        };
        if self.browser_selected.is_none() {
            self.note = Some("⌘-click a media browser item first".into());
            return;
        }
        let id = media.clone();
        self.ask(
            "Asset name (assets.name)",
            "camera",
            id,
            DialogEdit::AssetName,
        );
    }

    pub fn bind_asset(&mut self, id: &str, name: &str) {
        if name.is_empty()
            || !name
                .chars()
                .enumerate()
                .all(|(n, c)| c == '_' || c.is_ascii_alphabetic() || (n > 0 && c.is_ascii_digit()))
        {
            self.note = Some("asset name must be an identifier".into());
            return;
        }
        let Some(media) = self.browser_selected.clone() else {
            return;
        };
        if !matches!(
            self.project.media.get(&media).map(|m| &m.kind),
            Some(MediaKind::Video { .. } | MediaKind::Image { .. })
        ) {
            self.note = Some("assets need video or image media".into());
            return;
        }
        self.update_asset(id, name, Some(AssetRef::new(media, 0., false)));
    }

    fn update_asset(&mut self, id: &str, name: &str, value: Option<AssetRef>) {
        if graphic_on_locked_track(&self.project, id) {
            self.note = Some("graphic track is locked".into());
            return;
        }
        let mut candidate = self.project.clone();
        if let Some(MediaKind::Code { assets, .. }) =
            candidate.media.get_mut(id).map(|m| &mut m.kind)
        {
            if let Some(value) = value {
                assets.insert(name.into(), value);
            } else {
                assets.remove(name);
            }
        }
        if candidate != self.project {
            let checks = graphic_edit::changed_sources(&self.project, &candidate);
            self.approve_graphic_edit(checks, move |this| {
                let before = std::mem::replace(&mut this.project, candidate);
                this.history.push(HistoryState {
                    project: before,
                    selected: this.selected.clone(),
                });
                this.future.clear();
                this.note = None;
                this.after_edit();
            });
        }
    }

    pub fn workflow_panel(&self, panel: Panel, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(item) = self.selected_item() else {
            return div().into_any_element();
        };
        let measure = &self.chrome.measured;
        let mut body = div()
            .flex_none()
            .px_3()
            .py_2()
            .bg(rgb(t::BACKGROUND))
            .text_size(px(t::UI));
        match panel {
            Panel::Words => {
                let Content::Caption { words, .. } = &item.content else {
                    return div().into_any_element();
                };
                body = body.child(row().justify_between().child("Caption words").child(
                    measure.target(button("caption-seek", "Seek to caption"), "caption_seek")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(item) = this.selected_item() {
                                this.seek(item.start.frame_ceil(this.fps));
                            }
                            cx.notify();
                        })),
                ));
                for (n, w) in words.iter().enumerate() {
                    let mut r = div().flex().flex_col().gap(px(t::XS)).py(px(t::SM))
                        .border_b_1().border_color(gpui::rgba(t::BORDER)).child(
                        measure.target(t::keyboard_button(crate::chrome::text_button(("word", n), w.text.clone()))
                            .justify_start(), format!("word_{n}"))
                            .w_full()
                            .text_color(rgb(if self.word_cursor == n {
                                t::SELECTION
                            } else {
                                t::TEXT
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.word_dialog(n);
                                cx.notify();
                            })),
                    );
                    for (end, label, value) in [(false, "Start", w.start), (true, "End", w.end)] {
                        let mut timing = flex_row().h(px(24.)).gap(px(t::XS))
                            .child(div().flex_1().text_color(rgb(t::SECONDARY)).child(label));
                        for direction in [-1i64, 1] {
                            if direction == 1 {
                                timing = timing.child(crate::inspector_control::value_button(
                                    ("word-time-value", n * 2 + usize::from(end)),
                                    div().child(format!("{:.3}s", value.secs())), self.chrome.fonts.mono.clone(),
                                ).tooltip(t::tip(format!("Type the {} time", label.to_lowercase())))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.ask_word_time(n, end);
                                        cx.notify();
                                    })));
                            }
                            timing = timing.child(
                                measure.target(t::icon_button(
                                    ("word-time", n * 4 + usize::from(end) * 2 + usize::from(direction == 1)),
                                    if direction < 0 { crate::icons::Icon::Minus } else { crate::icons::Icon::Plus },
                                    if direction < 0 { "One frame earlier" } else { "One frame later" },
                                    false,
                                ).w(px(17.)).h(px(22.)), format!("word_time_{n}_{end}_{direction}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.word_time(n, end, direction);
                                        cx.notify();
                                    })),
                            );
                        }
                        r = r.child(timing);
                    }
                    r = r.child(flex_row().justify_end()
                        .child(
                            measure.target(t::keyboard_button(crate::chrome::text_button(("word-split", n), "Split")),
                                format!("word_split_{n}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.split_word(n, false);
                                    cx.notify();
                                })),
                        )
                        .child(
                            measure.target(t::keyboard_button(crate::chrome::text_button(("word-merge", n), "Merge next")),
                                format!("word_merge_{n}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.split_word(n, true);
                                    cx.notify();
                                })),
                        ));
                    body = body.child(r);
                }
            }
            Panel::Keys => {
                let Some(look) = look_of(item) else {
                    return div().into_any_element();
                };
                let selected_key = self.key_cursor.as_ref().and_then(|cursor| cursor.indices(item));
                let mut navigation = flex_row().flex_wrap().pb(px(t::XS));
                for (id, label, forward) in [
                    ("key_previous", "Previous keyframe", false),
                    ("key_next", "Next keyframe", true),
                ] {
                    navigation = navigation.child(measure.target(button(id, label), id)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_keyframe(forward);
                            cx.notify();
                        })));
                }
                body = body.child(navigation);
                let mut actions = flex_row().flex_wrap().pb(px(t::MD));
                for (action, label) in [
                    ("earlier", "−1 frame"),
                    ("later", "+1 frame"),
                    ("value", "Value…"),
                    ("delete", "Delete key"),
                ] {
                    actions = actions.child(measure.target(button(action, label), format!("key_{action}"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some((t, k)) = this.selected_item().and_then(|item| this.key_cursor.as_ref()?.indices(item)) {
                                this.key_action(t, k, action);
                            }
                            cx.notify();
                        })));
                }
                body = body.child(actions);
                for (p, (property, label)) in PROPERTIES.into_iter().enumerate() {
                    if !property_visible_in_keys(look, property) {
                        continue;
                    }
                    let track = look
                        .keyframes
                        .iter()
                        .enumerate()
                        .find(|(_, t)| t.property == property);
                    let mut r = flex_row().flex_wrap().py(px(t::XS)).child(div().w(px(52.)).child(label)).child(
                        div()
                            .id(("add-property-key", p))
                            .px_2()
                            .bg(rgb(t::RAISED))
                            .child("+ at playhead")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.key_add(property);
                                cx.notify();
                            })),
                    );
                    if let Some((t, track)) = track {
                        let disabled = self.fx_disabled(item);
                        let selected = selected_key.filter(|(track, _)| *track == t).map(|(_, key)| key);
                        let current = row_curve(track, selected);
                        let patch = move |edit: Rc<dyn Fn(&Look) -> serde_json::Value>| -> crate::fx_inspector::Action {
                            Rc::new(move |this: &mut Preview| {
                                if let Some(set) = this.selected_item().and_then(look_of).map(|look| edit(look)) {
                                    this.patch_selected(set);
                                }
                            })
                        };
                        let choices = Easing::NAMED.into_iter().map(|(_, ease)| {
                            (curve_label(ease), current == Some(ease), patch(Rc::new(move |look| curve_edit(look, property, selected, ease))))
                        }).collect();
                        r = r.child(self.choice_menu(format!("key_easing_{t}"),
                            format!("Curve: {}", current.map_or("Mixed".into(), curve_label)),
                            if selected.is_some() { "Curve from the selected keyframe to the next one" }
                            else { "Curve of every keyframe here. Select a keyframe to change only that one." },
                            choices, disabled, cx));
                        let repeats = [(None, "Loop off"), (Some(Repeat::Repeat), "Repeat"), (Some(Repeat::PingPong), "Ping-pong")];
                        let label = repeats.iter().find(|(repeat, _)| *repeat == track.repeat).map_or("Loop off", |(_, label)| label);
                        r = r.child(self.choice_menu(format!("key_loop_{t}"), label.into(), "What happens after the last keyframe",
                            repeats.into_iter().map(|(repeat, label)| {
                                (label.to_owned(), repeat == track.repeat, patch(Rc::new(move |look| repeat_edit(look, property, repeat))))
                            }).collect(), disabled || track.keyframes.len() < 2, cx));
                        for (k, key) in track.keyframes.iter().enumerate() {
                            let cursor = KeySelection { item: item.id.clone(), property, time: key.time };
                            r = r.child(
                                t::keyboard_button(
                                    div()
                                        .id(("select-key", t * 10000 + k))
                                        .relative()
                                        .child(measure.mark(format!("key_select_{t}_{k}")))
                                        .px_2()
                                        .bg(rgb(if selected_key == Some((t, k)) {
                                            t::ACCENT
                                        } else {
                                            t::RAISED
                                        }))
                                        .child(format!("{:.3}s: {:.2}", key.time.secs(), key.value)),
                                )
                                .on_action(cx.listener(|this, action: &crate::w2_timeline_wiring::Shortcut, window, cx| {
                                    if *action == crate::w2_timeline_wiring::Shortcut::Delete
                                        && this.delete_selected_keyframe(window)
                                    {
                                        cx.notify();
                                    } else {
                                        cx.propagate();
                                    }
                                }))
                                .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                                    let m = &ev.keystroke.modifiers;
                                    if !m.platform && !m.alt && !m.control && !m.shift
                                        && matches!(ev.keystroke.key.as_str(), "delete" | "backspace")
                                        && this.delete_selected_keyframe(window)
                                    {
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.key_cursor = Some(cursor.clone());
                                    cx.notify();
                                })),
                            );
                        }
                    }
                    body = body.child(r);
                }
            }
            Panel::Graphic => {
                match &item.content {
                    Content::Shader(shader) => {
                        body = body.child(self.shader_controls(item, shader, cx));
                        body = body.child(row().child("Region").child(
                            measure.target(button("shader-region", format!("{:?} ›", shader.region)), "shader_region").on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(Item {
                                        content: Content::Shader(s),
                                        ..
                                    }) = this.selected_item()
                                    {
                                        let next = match s.region {
                                            plastic_core::model::ShaderRegion::All => "subject",
                                            plastic_core::model::ShaderRegion::Subject => {
                                                "background"
                                            }
                                            plastic_core::model::ShaderRegion::Background => "all",
                                        };
                                        this.patch_selected(serde_json::json!({"region":next}));
                                    }
                                    cx.notify();
                                }),
                            ),
                        ));
                    }
                    Content::Code { media, .. } => {
                        body = body.child(
                        flex_row().flex_wrap()
                            .child(measure.target(button("edit-source", "Edit source…"), "edit_source").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.edit_source();
                                    cx.notify();
                                },
                            )))
                            .child(measure.target(button("stop-source", "Stop editing"), "stop_source").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.source_watch = None;
                                    cx.notify();
                                },
                            )))
                            .child(div().w_full().text_color(rgb(t::TERTIARY)).child("Save in your editor · source and draw checks run before applying")),
                    );
                        body = body.child(
                            flex_row()
                                .flex_wrap()
                                .py(px(t::SM))
                                .child(
                                    measure
                                        .target(
                                            button("bind-asset", "Bind selected media…"),
                                            "bind_asset",
                                        )
                                        .tooltip(t::tip("Select a media card in the Library first"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.asset_dialog();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div().w_full().truncate().child(
                                        self.browser_selected
                                            .as_ref()
                                            .and_then(|id| self.project.media.get(id))
                                            .map_or("No media selected", |media| {
                                                media.name.as_str()
                                            })
                                            .to_owned(),
                                    ),
                                ),
                        );
                        if let Some(MediaKind::Code { assets, .. }) =
                            self.project.media.get(media).map(|m| &m.kind)
                        {
                            for (n, (name, asset)) in assets.iter().enumerate() {
                                let mut r = flex_row().flex_wrap().py(px(t::XS)).child(
                                    div().w_full().truncate().child(format!(
                                        "assets.{name} ← {} · in {:.3}s",
                                        asset.media(),
                                        asset.offset()
                                    )),
                                );
                                for (action, label) in [
                                    (0, "in −"),
                                    (1, "in +"),
                                    (
                                        2,
                                        if asset.looping() {
                                            "Loop: on"
                                        } else {
                                            "Loop: off"
                                        },
                                    ),
                                ] {
                                    let (id, name, asset) =
                                        (media.clone(), name.clone(), asset.clone());
                                    r = r.child(
                                        div()
                                            .id(("asset-control", n * 3 + action))
                                            .relative()
                                            .child(measure.mark(format!("asset_{n}_{action}")))
                                            .px_2()
                                            .bg(rgb(t::RAISED))
                                            .child(label)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let value =
                                                    asset_control(&asset, action, this.fps as f64);
                                                this.update_asset(&id, &name, Some(value));
                                                cx.notify();
                                            })),
                                    );
                                }
                                body = body.child(r);
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        body.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::KeyframeTrack;
    use serde_json::json;

    #[test]
    fn asset_controls_keep_matte() {
        let asset = AssetRef::new("clip", 1.0, false).with_matte(true);
        for action in 0..3 {
            assert!(asset_control(&asset, action, 30.).matte(), "action {action} dropped matte");
        }
        let looped = asset_control(&asset, 2, 30.);
        assert!(looped.looping() && looped.offset() == 1.0);
        assert!((asset_control(&asset, 1, 30.).offset() - (1.0 + 1. / 30.)).abs() < 1e-9);
    }

    fn caption() -> Item {
        serde_json::from_value(json!({"id":"c","name":"Caption","start":0,"end":"3s","type":"caption","text":"one two three","style":{"preset":"word-pop","position":"center","highlight":"#ff0000","segments":[{"text":"one two three","start":0,"end":"3s","words":[{"text":"one","start":0,"end":"1s"},{"text":"two","start":"1s","end":"2s"},{"text":"three","start":"2s","end":"3s"}]}]},"words":[{"text":"one","start":0,"end":"1s"},{"text":"two","start":"1s","end":"2s"},{"text":"three","start":"2s","end":"3s"}]})).unwrap()
    }
    fn project(item: Item) -> Project {
        serde_json::from_value(json!({"id":"p","name":"Test","canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},"media":{},"tracks":[{"id":"t","name":"Test","kind":if matches!(item.content,Content::Caption {..}){"caption"}else{"video"},"visible":true,"muted":false,"items":[item]}]})).unwrap()
    }

    fn source_watch(path: PathBuf, accepted: &str) -> SourceWatch {
        SourceWatch {
            media: "graphic".into(),
            path,
            accepted: accepted.into(),
            attempted: None,
            polled: Instant::now(),
            pending: None,
        }
    }

    #[test]
    fn source_watch_removes_clean_copy_but_preserves_unaccepted_user_edit() {
        let root = std::env::temp_dir().join(format!(
            "plastic-watch-drop-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let accepted_dir = root.join("accepted");
        std::fs::create_dir(&accepted_dir).unwrap();
        let accepted_path = accepted_dir.join("graphic.tsx");
        std::fs::write(&accepted_path, "accepted").unwrap();
        drop(source_watch(accepted_path.clone(), "accepted"));
        assert!(!accepted_path.exists(), "clean accepted copy is disposable");

        let edited_dir = root.join("edited");
        std::fs::create_dir(&edited_dir).unwrap();
        let edited_path = edited_dir.join("graphic.tsx");
        std::fs::write(&edited_path, "rejected but valuable").unwrap();
        drop(source_watch(edited_path.clone(), "accepted"));
        assert_eq!(
            std::fs::read_to_string(&edited_path).unwrap(),
            "rejected but valuable"
        );
        std::fs::remove_file(edited_path).unwrap();
        std::fs::remove_dir(edited_dir).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn source_cleanup_never_removes_a_missing_or_unreadable_user_file() {
        let root =
            std::env::temp_dir().join(format!("plastic-watch-missing-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let missing = root.join("missing.tsx");
        cleanup_source_watch(&missing, "accepted");
        assert!(!root.exists());
    }

    #[test]
    fn source_edit_refuses_to_overwrite_a_concurrent_project_update() {
        let graphic: Item = serde_json::from_value(json!({"id":"i","name":"Graphic","start":0,"end":"1s","type":"code","media":"g","src_in":0,"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}})).unwrap();
        let mut project = project(graphic);
        project.media.insert(
            "g".into(),
            plastic_core::model::Media {
                name: "G".into(),
                path: "graphic.tsx".into(),
                kind: MediaKind::Code {
                    source: "newer project source".into(),
                    width: 320,
                    height: 180,
                    assets: Default::default(),
                },
            },
        );
        let snapshot = project.clone();
        assert!(!source_check_is_current(&snapshot, &project, "g", "source at editor open"));
        project.name = "Unrelated edit".into();
        assert!(source_check_is_current(&snapshot, &project, "g", "newer project source"));
        project.tracks[0].items.clear();
        assert!(!source_check_is_current(&snapshot, &project, "g", "newer project source"));
    }

    #[test]
    fn source_watch_rechecks_same_bytes_on_a_new_save() -> anyhow::Result<()> {
        let fixture = PreviewCache::new(true)?;
        let watch_dir = fixture.path.join("watch");
        std::fs::create_dir(&watch_dir)?;
        let path = watch_dir.join("graphic.tsx");
        std::fs::write(&path, "retry this source")?;
        let mut watch = source_watch(path.clone(), "previous source");
        let first = watch.next_source()?;
        let duplicate = watch.next_source()?;
        let file = std::fs::File::open(&path)?;
        file.set_modified(file.metadata()?.modified()? - Duration::from_secs(1))?;
        let retry = watch.next_source()?;
        std::fs::remove_file(path)?;
        drop(watch);
        assert!(!watch_dir.exists(), "the watch removes its own empty directory");
        assert!(fixture.path.is_dir(), "the watch must leave its parent intact");
        assert_eq!(first.as_deref(), Some("retry this source"));
        assert_eq!(duplicate, None);
        assert_eq!(retry, first);
        Ok(())
    }

    #[test]
    fn shared_graphic_media_on_any_locked_track_is_detected() {
        let project: Project = serde_json::from_value(json!({
            "id":"p","name":"Test","canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},"media":{},
            "tracks":[
                {"id":"open","name":"Open","kind":"video","visible":true,"muted":false,"locked":false,"items":[{"id":"a","name":"Graphic A","start":0,"end":"1s","type":"code","media":"g","src_in":0,"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}}]},
                {"id":"locked","name":"Locked","kind":"video","visible":true,"muted":false,"locked":true,"items":[{"id":"b","name":"Graphic B","start":0,"end":"1s","type":"code","media":"g","src_in":0,"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}}]}
            ]
        })).unwrap();
        assert!(graphic_on_locked_track(&project, "g"));
        assert!(!graphic_on_locked_track(&project, "other"));
    }

    #[test]
    fn word_and_key_dialog_targets_go_stale_when_the_index_changes() {
        let caption = caption();
        let mut caption_project = project(caption.clone());
        let Content::Caption { words, .. } = &caption.content else {
            unreachable!()
        };
        let expected_word = words[1].clone();
        assert!(word_target_matches(
            &caption_project,
            "c",
            1,
            &expected_word
        ));
        if let Content::Caption { words, .. } = &mut caption_project.tracks[0].items[0].content {
            words[1].text = "different word".into();
        }
        assert!(!word_target_matches(
            &caption_project,
            "c",
            1,
            &expected_word
        ));

        let title: Item = serde_json::from_value(json!({"id":"title","name":"Title","start":0,"end":"2s","type":"text","text":"Hello","style":{},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1,"keyframes":[{"property":"opacity","ease_in_out":false,"keyframes":[{"time":0,"value":1},{"time":"1s","value":0}]}]}})).unwrap();
        let mut project = project(title);
        let expected_key = Keyframe {
            time: Time::ZERO,
            value: 1.,
            ease: None,
        };
        assert!(key_target_matches(
            &project,
            "title",
            0,
            0,
            KeyProp::Opacity,
            expected_key
        ));
        if let Content::Text { look, .. } = &mut project.tracks[0].items[0].content {
            look.keyframes[0].keyframes[0].value = 0.5;
        }
        assert!(!key_target_matches(
            &project,
            "title",
            0,
            0,
            KeyProp::Opacity,
            expected_key
        ));
    }

    #[test]
    fn transcript_caption_text_correction_keeps_every_existing_word_span() {
        let item = caption();
        let Content::Caption { words, .. } = &item.content else { unreachable!() };
        let corrected = transcript_words_for_text(words, item.end - item.start, "one Akshay three");
        assert_eq!(corrected.iter().map(|word| (word.start, word.end)).collect::<Vec<_>>(),
            words.iter().map(|word| (word.start, word.end)).collect::<Vec<_>>());
        assert_eq!(corrected.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(), ["one", "Akshay", "three"]);
    }

    #[test]
    fn transcript_caption_text_edit_keeps_survivors_aligned_after_a_deletion() {
        let old = [
            Word { text: "one".into(), start: Time(0), end: Time(1) },
            Word { text: "two".into(), start: Time(1), end: Time(2) },
            Word { text: "three".into(), start: Time(3), end: Time(4) },
            Word { text: "four".into(), start: Time(5), end: Time(6) },
        ];
        // Same token count, but deleting "two" and adding a trailing word shifts both
        // surviving words to new indices. Positional timing swaps them onto old spans.
        let edited = transcript_words_for_text(&old, Time(7), "one three four five");
        let timings = |words: &[Word]| words.iter().map(|word| (word.start, word.end)).collect::<Vec<_>>();
        assert_eq!(edited.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(), ["one", "three", "four", "five"]);
        assert_eq!(timings(&edited), vec![
            (old[0].start, old[0].end),
            (old[2].start, old[2].end),
            (old[3].start, old[3].end),
            (Time(6), Time(7)),
        ]);
    }

    #[test]
    fn word_edits_rebuild_segments_and_retiming_clamps_at_neighbours() {
        let item = caption();
        let set = retime_word(&item, 1, false, Time::of_frame(1, 30)).unwrap();
        assert_eq!(
            set["words"][1]["start"].as_i64(),
            Some(Time::from_millis(1000).0 + Time::of_frame(1, 30).0)
        );
        assert_eq!(set["style"]["segments"][0]["words"], set["words"]);
        let set = retime_word(&item, 1, false, Time::from_millis(-500)).unwrap();
        assert_eq!(set["words"][1]["start"], json!(Time::from_millis(1000)));
        let set = retime_word(&item, 1, true, Time::from_millis(500)).unwrap();
        assert_eq!(set["words"][1]["end"], json!(Time::from_millis(2000)));
    }

    #[test]
    fn retiming_overlapping_imported_words_returns_error_instead_of_panicking() {
        let mut item = caption();
        if let Content::Caption { words, .. } = &mut item.content {
            words[0].end = Time::from_millis(2500);
        }
        assert!(retime_word(&item, 1, false, Time::ZERO).is_err());
    }

    #[test]
    fn splitting_an_overflowing_imported_word_returns_an_error() {
        let word = Word {
            text: "overflow".into(),
            start: Time(i64::MIN),
            end: Time(i64::MAX),
        };
        assert!(split_word_parts(&word).is_err());
    }

    #[test]
    fn key_controls_follow_the_selected_key_not_another_clips_matching_index() {
        let mut title: Item = serde_json::from_value(json!({"id":"title","name":"Title","start":0,"end":"2s","type":"text","text":"Hello","style":{},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1,"keyframes":[{"property":"opacity","keyframes":[{"time":0,"value":1},{"time":"1s","value":0}]}]}})).unwrap();
        let cursor = KeySelection { item: "title".into(), property: KeyProp::Opacity, time: Time::from_millis(1000) };
        let mut other = title.clone();
        other.id = "other".into();
        assert_eq!(cursor.indices(&title), Some((0, 1)));
        assert_eq!(cursor.indices(&other), None);
        let Content::Text { look, .. } = &mut title.content else { unreachable!() };
        look.keyframes[0].keyframes.remove(0);
        assert_eq!(cursor.indices(&title), Some((0, 0)));
    }

    #[test]
    fn moving_tightly_spaced_or_overflowing_keys_returns_an_error() {
        let mut item: Item = serde_json::from_value(json!({"id":"title","name":"Title","start":0,"end":"2s","type":"text","text":"Hello","style":{},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1,"keyframes":[{"property":"opacity","ease_in_out":false,"keyframes":[{"time":0,"value":1},{"time":"1s","value":0}]}]}})).unwrap();
        assert!(move_key(&item, 0, 1, Time::from_millis(-1000)).is_err());
        if let Content::Text { look, .. } = &mut item.content {
            look.keyframes[0].keyframes[1].time = Time(i64::MAX - 1);
        }
        item.end = Time(i64::MAX);
        assert!(move_key(&item, 0, 1, Time(2)).is_err());
    }

    #[test]
    fn move_key_by_frames_and_delete_key_op_enforce_whole_frames_bounds_and_locks() {
        let title: Item = serde_json::from_value(json!({"id":"title","name":"Title","start":"1s","end":"3s","type":"text","text":"Hello","style":{},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1,"keyframes":[{"property":"opacity","ease_in_out":false,"keyframes":[{"time":0,"value":0},{"time":"1s","value":1}]}]}})).unwrap();
        let mut p = project(title);
        let sel = KeySelection::new("title".into(), KeyProp::Opacity, Time::from_millis(1000));

        // Drag pixel offset rounds to whole frames.
        assert_eq!(drag_frame_delta(10.0, 100.0, 30), 3);
        assert_eq!(drag_frame_delta(-10.0, 100.0, 30), -3);
        assert_eq!(drag_frame_delta(f32::NAN, 100.0, 30), 0);

        // Move forward by 3 frames at 30 fps.
        let (op, moved) = move_key_by_frames(&p, &sel, 3, 30).unwrap();
        assert_eq!(moved.time(), Time::from_millis(1000) + Time(Time::of_frame(1, 30).0 * 3));
        ops::apply(&mut p, &op).unwrap();
        assert_eq!(moved.indices(&p.tracks[0].items[0]), Some((0, 1)));

        // Refuses collision with existing key at 0 and times past clip end.
        assert!(move_key_by_frames(&p, &moved, -33, 30).is_err());
        assert!(move_key_by_frames(&p, &moved, 60, 30).is_err());

        // Refuses locked tracks for both move and delete.
        p.tracks[0].locked = true;
        assert!(move_key_by_frames(&p, &moved, 1, 30).is_err());
        assert!(delete_key_op(&p, &moved).is_none());
        p.tracks[0].locked = false;

        // Deleting the selected key removes only that key; clip remains intact.
        let del = delete_key_op(&p, &moved).unwrap();
        ops::apply(&mut p, &del).unwrap();
        let keys = &look_of(&p.tracks[0].items[0]).unwrap().keyframes[0].keyframes;
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].time, Time::ZERO);

        // Deleting the last remaining key removes the empty track too.
        let first = KeySelection::new("title".into(), KeyProp::Opacity, Time::ZERO);
        let del_last = delete_key_op(&p, &first).unwrap();
        ops::apply(&mut p, &del_last).unwrap();
        assert!(look_of(&p.tracks[0].items[0]).unwrap().keyframes.is_empty());

        // Empty/missing selection never panics.
        assert!(delete_key_op(&p, &KeySelection::new("".into(), KeyProp::Opacity, Time::ZERO)).is_none());
    }

    #[test]
    fn copy_and_paste_keyframes_at_playhead_preserves_spacing_curves_and_locks() {
        let a: Item = serde_json::from_value(json!({"id":"a","name":"A","start":0,"end":"2s","type":"text","text":"A","style":{},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1,"keyframes":[{"property":"scale","ease_in_out":true,"keyframes":[{"time":"0.5s","value":1.0},{"time":"1.0s","value":1.4}]}]}})).unwrap();
        let b: Item = serde_json::from_value(json!({"id":"b","name":"B","start":"2s","end":"4s","type":"text","text":"B","style":{},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}})).unwrap();
        let mut p = project(a);
        p.tracks[0].items.push(b);

        let copied = copy_keyframes(&p.tracks[0].items[0], KeyProp::Scale).unwrap();
        assert_eq!(copied.keyframes.len(), 2);
        assert_eq!(copied.keyframes[0].time, Time::ZERO);
        assert_eq!(copied.keyframes[1].time, Time::from_millis(500));
        assert!(copied.ease_in_out);

        // Paste onto clip B at playhead = 2.25s (local 0.25s) -> keys at 0.25s and 0.75s.
        let paste = paste_keyframes_op(&p, "b", &copied, Time::from_millis(2250)).unwrap();
        ops::apply(&mut p, &paste).unwrap();
        let b_look = look_of(&p.tracks[0].items[1]).unwrap();
        assert_eq!(b_look.keyframes.len(), 1);
        assert!(b_look.keyframes[0].ease_in_out);
        assert_eq!(b_look.keyframes[0].keyframes[0].time, Time::from_millis(250));
        assert_eq!(b_look.keyframes[0].keyframes[1].time, Time::from_millis(750));
        assert!((plastic_core::motion::animate(b_look, Time::from_millis(500)).scale - 1.2).abs() < 1e-4);

        // Lane easing switch changes ease_in_out cleanly and round-trips through TSX.
        let linear = lane_easing_op(&p, "b", KeyProp::Scale, Easing::Linear).unwrap();
        ops::apply(&mut p, &linear).unwrap();
        assert!(!look_of(&p.tracks[0].items[1]).unwrap().keyframes[0].ease_in_out);
        let ease = lane_easing_op(&p, "b", KeyProp::Scale, Easing::EaseInOut).unwrap();
        ops::apply(&mut p, &ease).unwrap();
        assert!(look_of(&p.tracks[0].items[1]).unwrap().keyframes[0].ease_in_out);

        // Locked tracks refuse paste and easing edits.
        p.tracks[0].locked = true;
        assert!(paste_keyframes_op(&p, "b", &copied, Time::from_millis(2500)).is_none());
        assert!(lane_easing_op(&p, "b", KeyProp::Scale, Easing::Linear).is_none());
    }

    #[test]
    fn rendered_caption_highlight_follows_corrected_word_and_retimed_start() {
        let mut p = project(caption());
        let dir = std::env::temp_dir();
        let mut frames = Frames::new(Arc::new(p.clone()), &dir, 320, 180).unwrap();
        let before = frames.render(32).unwrap().to_vec();
        let mut words = match &p.tracks[0].items[0].content {
            Content::Caption { words, .. } => words.clone(),
            _ => unreachable!(),
        };
        words[1].text = "corrected".into();
        words[1].start = Time::from_millis(1100);
        let patch = word_patch(&p.tracks[0].items[0], words).unwrap();
        ops::apply(
            &mut p,
            &Op::Patch {
                item: "c".into(),
                set: patch,
            },
        )
        .unwrap();
        frames.set_project(Arc::new(p.clone()));
        let at_old = frames.render(32).unwrap().to_vec();
        let at_new = frames.render(35).unwrap().to_vec();
        assert!(
            before != at_old,
            "corrected text must reach Frames, not only the inspector"
        );
        assert!(
            at_old != at_new,
            "retimed word highlight must change at its new start"
        );
        let Content::Caption { style, words, .. } = &p.tracks[0].items[0].content else {
            unreachable!()
        };
        assert_eq!(style.segments[0].words, *words);
        assert_eq!(
            plastic_core::plan::active_word(words, Time::from_millis(1000)).0,
            Some(0)
        );
        assert_eq!(
            plastic_core::plan::active_word(words, Time::from_millis(1100)).0,
            Some(1)
        );
    }

    #[test]
    fn moved_key_interpolation_matches_rendered_opacity_then_delete_restores_static_value() {
        let dir = std::env::temp_dir().join(format!("plastic-key-render-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("white.png");
        image::RgbaImage::from_pixel(32, 18, image::Rgba([255, 255, 255, 255]))
            .save(&path)
            .unwrap();
        let item:Item=serde_json::from_value(json!({"id":"i","name":"White","start":0,"end":"3s","type":"image","media":"m","look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1,"keyframes":[{"property":"opacity","ease_in_out":false,"keyframes":[{"time":0,"value":0},{"time":"1s","value":1}]}]}})).unwrap();
        let mut p = project(item);
        p.media.insert(
            "m".into(),
            plastic_core::model::Media {
                name: "White".into(),
                path,
                kind: MediaKind::Image {
                    width: 32,
                    height: 18,
                },
            },
        );
        let patch = move_key(&p.tracks[0].items[0], 0, 1, Time::of_frame(1, 30)).unwrap();
        ops::apply(
            &mut p,
            &Op::Patch {
                item: "i".into(),
                set: patch,
            },
        )
        .unwrap();
        let look = look_of(&p.tracks[0].items[0]).unwrap();
        let expected = plastic_core::motion::animate(look, Time::of_frame(15, 30)).opacity;
        assert!((expected - 15. / 31.).abs() < 1e-6);
        let mut frames = Frames::new(Arc::new(p.clone()), &dir, 32, 18).unwrap();
        let pixel = frames.render(15).unwrap()[0];
        assert!(
            (pixel as f32 - expected * 255.).abs() < 2.,
            "rendered {pixel}, expected {}",
            expected * 255.
        );
        ops::apply(
            &mut p,
            &Op::Patch {
                item: "i".into(),
                set: json!({"look":{"keyframes":[]}}),
            },
        )
        .unwrap();
        frames.set_project(Arc::new(p));
        assert_eq!(frames.render(15).unwrap()[0], 255);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_curve_changes_the_selected_key_or_the_whole_row_and_a_track_can_loop() {
        let item: Item = serde_json::from_value(json!({"id":"title","name":"Title","start":0,"end":"4s","type":"text","text":"Hi",
            "style":{"font_size":96,"font_weight":700,"color":"#ffffff"},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1,
            "keyframes":[{"property":"x","keyframes":[{"time":0,"value":0},{"time":"1s","value":100}]},
                {"property":"y","keyframes":[{"time":0,"value":0},{"time":"1s","value":100}]}]}})).unwrap();
        let apply = |item: &Item, set| {
            let mut p = project(item.clone());
            ops::apply(&mut p, &Op::Patch { item: item.id.clone(), set }).unwrap();
            p.tracks[0].items[0].clone()
        };
        let eases = |item: &Item| look_of(item).unwrap().keyframes.iter()
            .map(|track| track.keyframes.iter().map(|key| key.ease).collect::<Vec<_>>()).collect::<Vec<_>>();
        for (_, ease) in Easing::NAMED {
            let one = apply(&item, curve_edit(look_of(&item).unwrap(), KeyProp::X, Some(0), ease));
            assert_eq!(eases(&one), [vec![Some(ease), None], vec![None, None]]);
        }
        let all = apply(&item, curve_edit(look_of(&item).unwrap(), KeyProp::X, None, Easing::BackOut));
        assert_eq!(eases(&all), [vec![Some(Easing::BackOut); 2], vec![None, None]]);
        let looped = apply(&item, repeat_edit(look_of(&item).unwrap(), KeyProp::X, Some(Repeat::PingPong)));
        let at = |item: &Item, ms| { let a = plastic_core::motion::animate(look_of(item).unwrap(), Time::from_millis(ms)); (a.x, a.y) };
        assert_eq!(at(&looped, 1750), (25., 100.));
        let off = apply(&looped, repeat_edit(look_of(&looped).unwrap(), KeyProp::X, None));
        assert_eq!(off, item);
        assert_eq!((curve_label(Easing::EaseInOut), curve_label(Easing::CubicBezier([0; 4]))), ("Ease in out".into(), "Custom".into()));
    }

    #[test]
    fn annotated_shader_ranges_and_default_steps_are_finite() {
        assert_eq!(
            parameter_range("// @range strength 0 2 0.25", "strength", 1.),
            (0., 2., 0.25)
        );
        assert_eq!(
            parameter_range(
                "uniform float strength; // min=-2 max=2 step=0.5",
                "strength",
                1.
            ),
            (-2., 2., 0.5)
        );
        assert_eq!(parameter_range("", "unannotated", 0.), (-10., 10., 0.1));
    }

    #[test]
    fn key_properties_cover_every_key_prop_and_filter_fx_visibility() {
        let all = [
            KeyProp::X,
            KeyProp::Y,
            KeyProp::Scale,
            KeyProp::Rotation,
            KeyProp::Opacity,
            KeyProp::GaussianBlur,
            KeyProp::BorderRadius,
            KeyProp::MaskX,
            KeyProp::MaskY,
            KeyProp::MaskFeather,
            KeyProp::DirectionalBlur,
            KeyProp::Sharpen,
            KeyProp::GlowIntensity,
            KeyProp::ShadowOpacity,
            KeyProp::CornerTlX,
            KeyProp::CornerTlY,
            KeyProp::CornerTrX,
            KeyProp::CornerTrY,
            KeyProp::CornerBrX,
            KeyProp::CornerBrY,
            KeyProp::CornerBlX,
            KeyProp::CornerBlY,
            KeyProp::ScaleX,
            KeyProp::ScaleY,
            KeyProp::CropLeft,
            KeyProp::CropTop,
            KeyProp::CropRight,
            KeyProp::CropBottom,
            KeyProp::MaskW,
            KeyProp::MaskH,
            KeyProp::MaskExpand,
            KeyProp::TiltX,
            KeyProp::TiltY,
        ];
        let index = |property: KeyProp| match property {
            KeyProp::X => 0,
            KeyProp::Y => 1,
            KeyProp::Scale => 2,
            KeyProp::Rotation => 3,
            KeyProp::Opacity => 4,
            KeyProp::GaussianBlur => 5,
            KeyProp::BorderRadius => 6,
            KeyProp::MaskX => 7,
            KeyProp::MaskY => 8,
            KeyProp::MaskFeather => 9,
            KeyProp::DirectionalBlur => 10,
            KeyProp::Sharpen => 11,
            KeyProp::GlowIntensity => 12,
            KeyProp::ShadowOpacity => 13,
            KeyProp::CornerTlX => 14,
            KeyProp::CornerTlY => 15,
            KeyProp::CornerTrX => 16,
            KeyProp::CornerTrY => 17,
            KeyProp::CornerBrX => 18,
            KeyProp::CornerBrY => 19,
            KeyProp::CornerBlX => 20,
            KeyProp::CornerBlY => 21,
            KeyProp::ScaleX => 22,
            KeyProp::ScaleY => 23,
            KeyProp::CropLeft => 24,
            KeyProp::CropTop => 25,
            KeyProp::CropRight => 26,
            KeyProp::CropBottom => 27,
            KeyProp::MaskW => 28,
            KeyProp::MaskH => 29,
            KeyProp::MaskExpand => 30,
            KeyProp::TiltX => 31,
            KeyProp::TiltY => 32,
        };
        assert_eq!(PROPERTIES.len(), all.len());
        for (expected, property) in all.into_iter().enumerate() {
            assert_eq!(index(property), expected);
            let label = PROPERTIES
                .iter()
                .find(|(key, _)| *key == property)
                .map(|(_, label)| *label);
            assert!(
                label.is_some_and(|label| !label.is_empty()),
                "missing label for {property:?}"
            );
        }

        let default = Look::default();
        for property in [
            KeyProp::X,
            KeyProp::Y,
            KeyProp::Scale,
            KeyProp::Rotation,
            KeyProp::Opacity,
            KeyProp::GaussianBlur,
            KeyProp::BorderRadius,
        ] {
            assert!(property_visible_in_keys(&default, property));
        }
        for corner in KeyProp::CORNERS {
            assert!(!property_visible_in_keys(&default, corner));
        }

        let with_corner_pin = Look {
            fx: plastic_core::fx::ClipFx {
                corner_pin: Some(plastic_core::fx::CornerPin {
                    corners: [[-100., -100.], [100., -100.], [100., 100.], [-100., 100.]],
                }),
                ..Default::default()
            },
            ..Default::default()
        };
        for corner in KeyProp::CORNERS {
            assert!(property_visible_in_keys(&with_corner_pin, corner));
        }

        let keyframed = Look {
            keyframes: vec![KeyframeTrack {
                property: KeyProp::CornerTlX,
                keyframes: vec![Keyframe {
                    time: Time::ZERO,
                    value: -100.,
                    ease: None,
                }],
                ease_in_out: false,
                repeat: None,
            }],
            ..Default::default()
        };
        assert!(property_visible_in_keys(&keyframed, KeyProp::CornerTlX));
        assert!(!property_visible_in_keys(&keyframed, KeyProp::CornerTlY));
    }
}

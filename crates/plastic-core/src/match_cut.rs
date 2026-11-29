//! Build an editable match-cut draft from the user's inspected source cues.

use crate::model::{MediaKind, Project};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet}, fmt::Write};

const STRUCTURE: &str = include_str!("../../../recipes/match-cut/structure.json");
const FILM: &str = include_str!("../../../recipes/match-cut/shaders/film.glsl");
const FILM_FIELDS: &str = include_str!("../../../recipes/match-cut/shaders/shaders.json");

#[derive(Debug, Deserialize)]
pub struct Selection {
    pub soundtrack: String,
    /// Recipe sound file name to a local project media ID.
    pub effects: BTreeMap<String, String>,
    pub slots: BTreeMap<String, Shot>,
}

#[derive(Debug, Deserialize)]
pub struct Shot {
    pub clip: String,
    /// Source contact time for action slots. Source trim start for open, hold and breath.
    pub cue: f64,
    /// Subject position in the source image, normalized from top left.
    pub focus: Option<[f64; 2]>,
    pub effect: Option<String>,
    pub line: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Structure {
    black_at: f64,
    end: f64,
    slots: Vec<Slot>,
    music: Music,
    fixed_sfx: Vec<FixedSfx>,
    action_sfx: Vec<ActionSfx>,
    sub_hit: Sound,
}

#[derive(Deserialize)]
struct Slot {
    id: String,
    section: String,
    start: f64,
    end: f64,
}

#[derive(Deserialize)]
struct Music {
    start: f64,
    end: f64,
    #[serde(rename = "in")]
    source_in: f64,
    volume: u16,
}

#[derive(Deserialize)]
struct Sound {
    media: String,
    volume: u16,
}

#[derive(Deserialize)]
struct FixedSfx {
    #[serde(flatten)]
    sound: Sound,
    start: f64,
    end: f64,
}

#[derive(Deserialize)]
struct ActionSfx {
    #[serde(flatten)]
    sound: Sound,
    length: f64,
    #[serde(default)]
    lead: f64,
}

fn audio_duration(project: &Project, id: &str) -> Result<f64> {
    let media = project.media.get(id).with_context(|| format!("find sound media {id:?}"))?;
    match media.kind {
        MediaKind::Audio { duration } | MediaKind::Video { duration, has_audio: true, .. } => Ok(duration.secs()),
        _ => anyhow::bail!("media {id:?} has no sound"),
    }
}

fn add_audio(items: &mut String, project: &Project, id: &str, start: f64, end: f64, source_in: f64, volume: u16) -> Result<()> {
    let duration = audio_duration(project, id)?;
    ensure!(start >= 0.0 && end > start && source_in >= 0.0 && source_in + end - start <= duration + 1e-6,
        "sound {id:?} has no source span for {start:.2}..{end:.2}s at {source_in:.2}s");
    Ok(writeln!(items, r#"<audio src={{{}}} start={{{start}}} end={{{end}}} in={{{source_in}}} volume={{{volume}}} />"#, json!(id))?)
}

fn framing(focus: [f64; 2], width: u32, height: u32) -> Result<Value> {
    ensure!(width > 0 && height > 0 && focus.into_iter().all(|x| (0.0..=1.0).contains(&x)), "invalid source framing");
    let (w, h) = (f64::from(width), f64::from(height));
    let fit = (1440.0 / w).min(1080.0 / h);
    let cover = (1440.0 / w).max(1080.0 / h);
    let offset = |f: f64, source: f64, frame: f64| {
        let limit = ((source - frame) / 2.0_f64).max(0.0);
        let desired: f64 = (0.5 - f) * source;
        desired.clamp(-limit, limit)
    };
    Ok(json!({"x":offset(focus[0],w*cover,1440.0), "y":offset(focus[1],h*cover,1080.0), "scale":cover/fit}))
}

/// Return literal TSX for an empty or dedicated recipe project. This does not
/// save anything or choose which source actions visually match.
pub fn build_source(project: &Project, selection: &Selection) -> Result<String> {
    let kit: Structure = serde_json::from_str(STRUCTURE)?;
    ensure!(selection.slots.len() == kit.slots.len(), "assign one shot to each recipe slot");
    let mut clips = String::new();
    let mut captions = String::new();
    let mut music = String::new();
    let mut effects = String::new();
    let mut subs = String::new();
    let mut used = BTreeSet::new();
    let mut previous = None;
    let resolve = |sound: &Sound| selection.effects.get(&sound.media)
        .with_context(|| format!("map local effect {:?}", sound.media));
    for slot in &kit.slots {
        let shot = selection.slots.get(&slot.id).with_context(|| format!("assign slot {:?}", slot.id))?;
        ensure!(previous != Some(&shot.clip), "adjacent shots must use different media: {}", slot.id);
        previous = Some(&shot.clip);
        used.insert(&shot.clip);
        let Some(MediaKind::Video { width, height, duration, has_audio }) = project.media.get(&shot.clip).map(|m| &m.kind) else {
            anyhow::bail!("slot {:?} does not name video media", slot.id);
        };
        let action = matches!(slot.section.as_str(), "a" | "b" | "f");
        let speech = matches!(slot.section.as_str(), "open" | "breath") && shot.line.as_ref().is_some_and(|text| !text.trim().is_empty());
        ensure!(shot.line.is_none() || (speech && *has_audio), "subtitles require source speech in the open or breather: {}", slot.id);
        let contact = if slot.end == kit.black_at { 17.6 } else if action { slot.start + 0.1 } else { slot.start };
        let source_in = shot.cue - (contact - slot.start);
        let source_out = source_in + slot.end - slot.start;
        ensure!(source_in.is_finite() && source_in >= 0.0 && source_out <= duration.secs() + 1e-6,
            "source trim exceeds media bounds in slot {:?}", slot.id);
        let transform = framing(shot.focus.unwrap_or([0.5; 2]), *width, *height)?;
        let (start, end) = (slot.start, slot.end);
        writeln!(clips, r#"<clip id={{{}}} src={{{}}} start={{{start}}} end={{{end}}} in={{{source_in}}} out={{{source_out}}} transform={{{transform}}} {} />"#,
            json!(slot.id), json!(shot.clip), if speech { "" } else { "muted" })?;
        if let Some(line) = &shot.line {
            writeln!(captions, r#"<caption start={{{start}}} end={{{end}}} captionText={{{}}} captionPresetId="classic" />"#, json!(line))?;
        }
        if slot.section == "breath" {
            for (from, to) in [(kit.music.start, start), (end, kit.music.end)] {
                add_audio(&mut music, project, &selection.soundtrack, from, to, kit.music.source_in + from - kit.music.start, kit.music.volume)?;
            }
        }
        if action {
            let chosen = shot.effect.as_deref().unwrap_or("whoosh-soft.m4a");
            let effect = kit.action_sfx.iter().find(|entry| entry.sound.media == chosen)
                .with_context(|| format!("unknown action sound {chosen:?} for slot {:?}", slot.id))?;
            let id = resolve(&effect.sound)?;
            let start = (contact - effect.lead).max(0.0);
            let end = (start + effect.length.min(audio_duration(project, id)?)).min(kit.black_at);
            add_audio(&mut effects, project, id, start, end, 0.0, effect.sound.volume)?;
            let sub = resolve(&kit.sub_hit)?;
            add_audio(&mut subs, project, sub, slot.start,
                (slot.start + audio_duration(project, sub)?).min(kit.black_at), 0.0, kit.sub_hit.volume)?;
        }
    }
    ensure!(used.len() >= 4, "the recipe needs at least four different clips");
    for cue in &kit.fixed_sfx {
        let id = resolve(&cue.sound)?;
        add_audio(&mut effects, project, id, cue.start, cue.end, 0.0, cue.sound.volume)?;
    }
    let mut film: Value = serde_json::from_str(FILM_FIELDS)?;
    film["film"]["source"] = json!(FILM);
    let black = kit.black_at;
    let end = kit.end;
    Ok(format!(r#"<timeline aspect="4:3">
  <track id="titles" kind="caption">{captions}</track>
  <track id="film" kind="video">
    <shader id="film-grade" start={{0}} end={{{black}}} shaderComposition={{{}}} />
    <shader id="black-tail" start={{{black}}} end={{{end}}} shaderComposition={{{{source:"void main(){{ fragColor = vec4(0.0, 0.0, 0.0, 1.0); }}"}}}} />
  </track>
  <track id="shots" kind="video">{clips}</track>
  <track id="music" kind="audio">{music}</track>
  <track id="effects" kind="audio">{effects}</track>
  <track id="subs" kind="audio">{subs}</track>
</timeline>"#, film["film"]))
}

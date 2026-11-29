use crate::model::{Content, MediaKind, Project, TrackKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// A word anchored to a source clock, with its original timeline times as a fallback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aligned: Vec<String>,
}

pub fn align_transcript(words: &mut [Heard], source: &str, stem: &str) -> bool {
    let mut changed = false;
    for word in words {
        if word.src.is_some() && (word.media.as_deref() == Some(source) || word.aligned.iter().any(|id| id == source))
            && !word.aligned.iter().any(|id| id == stem)
        {
            word.aligned.push(stem.into());
            changed = true;
        }
    }
    changed
}

pub fn generated_stem(p: &Project, source: &str, stem: &str, label: &str) -> bool {
    let Some(suffix) = stem.strip_prefix(&format!("{source}-{label}")) else { return false };
    let generated = suffix.is_empty() || suffix.strip_prefix('-').and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| n >= 2);
    generated && p.media.get(stem).is_some_and(|entry| matches!(entry.kind, MediaKind::Audio { .. })
        && entry.path == Path::new("media").join(format!("{stem}.wav")))
}

/// Legacy separation placed a silent original and a stem on the same clock. File names alone aren't evidence.
pub fn legacy_stem_sources(p: &Project) -> BTreeMap<&str, &str> {
    legacy_stem_sources_for(p, &["dialogue", "deecho"])
}

pub fn legacy_stem_sources_for<'a>(p: &'a Project, labels: &[&str]) -> BTreeMap<&'a str, &'a str> {
    let sample = |t: crate::time::Time| t.sample_ceil(p.canvas.sample_rate);
    let mut links = BTreeMap::new();
    let mut ambiguous = std::collections::BTreeSet::new();
    for stem in p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.items) {
        let Content::Audio { media, src_in, speed, .. } = &stem.content else { continue };
        let mut id = stem.id.as_str();
        while let Some((base, suffix)) = id.rsplit_once('~') {
            if !suffix.parse::<usize>().is_ok_and(|n| n >= 2) { break; }
            id = base;
        }
        let Some((clip, label)) = id.rsplit_once('-') else { continue };
        if !labels.contains(&label) { continue; }
        let Some((ti, ii)) = crate::ops::find(p, clip) else { continue };
        let original = &p.tracks[ti].items[ii];
        let (source, original_in, original_speed) = match &original.content {
            Content::Audio { media, src_in, speed, gain } if gain.is_silent() => (media.as_str(), src_in, speed),
            Content::Video { media, src_in, speed, audio: None, audio_source, .. } => {
                (audio_source.as_deref().unwrap_or(media), src_in, speed)
            }
            _ => continue,
        };
        if sample(stem.start) != sample(original.start) || stem.end > original.end
            || sample(*src_in) != sample(*original_in) || speed != original_speed
            || stem.name != format!("{} ({label})", original.name)
            || !generated_stem(p, source, media, label)
        {
            continue;
        }
        if links.insert(media.as_str(), source).is_some_and(|other| other != source) {
            ambiguous.insert(media.as_str());
        }
    }
    links.retain(|stem, _| !ambiguous.contains(stem));
    links
}

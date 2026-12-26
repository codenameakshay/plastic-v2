//! Finding, reading and saving what was said, also where there are no captions.
use super::*;
use plastic_core::transcript::Heard;
use plastic_media::whisper::{SpokenWord, group_captions};
use std::path::Path;

const MOST_HITS: usize = 200;
/// Words in one line of a recording's text, and the pause in seconds that ends it early.
const LINE: (usize, f64) = (12, 0.6);

/// Where a phrase is spoken: on the timeline, and in recordings, also in parts that are cut out.
pub(super) fn find(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let phrase = control::text(params, "phrase")?.trim();
    anyhow::ensure!(phrase.len() <= 200 && phrase.chars().any(char::is_alphanumeric), "Enter a few words to find.");
    let report = jobs::ask_plastic(&["audio".into(), "search".into(), (&session.dir).into(), "--".into(), phrase.into()])?;
    let (project, _) = session.project();
    let hits = |key: &str| report[key].as_array().cloned().unwrap_or_default().into_iter().take(MOST_HITS);
    let recordings: Vec<_> = hits("source").map(|mut hit| {
        let name = hit["media"].as_str().and_then(|id| project.media.get(id)).map(|media| media.name.as_str());
        hit["name"] = json!(name);
        hit
    }).collect();
    Ok(json!({"timeline": hits("timeline").collect::<Vec<_>>(), "recordings": recordings}))
}

fn transcript(dir: &Path) -> Vec<Heard> {
    plastic_core::history::read_sidecar(dir, "transcript.json").ok().flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The words of one recording on its own clock.
fn words_of(heard: &[Heard], media: &str) -> Vec<SpokenWord> {
    let mut words: Vec<_> = heard.iter()
        .filter(|word| word.media.as_deref() == Some(media) || word.aligned.iter().any(|id| id == media))
        .filter_map(|word| word.src.map(|(start, end)| SpokenWord { text: word.text.clone(), start, end }))
        .collect();
    words.sort_by(|a, b| a.start.total_cmp(&b.start));
    words.dedup();
    words
}

fn cues(words: &[SpokenWord], most: usize, pause: f64) -> Vec<(f64, f64, String)> {
    group_captions(words, most, pause).into_iter().map(|line| {
        let words = &words[line];
        (words[0].start, words[words.len() - 1].end, words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" "))
    }).collect()
}

pub(super) fn recordings(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let heard = transcript(&session.dir);
    let list: Vec<_> = project.media.iter()
        .filter(|(_, media)| matches!(media.kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }))
        .map(|(id, media)| json!({"id": id, "name": media.name, "words": words_of(&heard, id).len()})).collect();
    Ok(json!({"recordings": list}))
}

pub(super) fn recording(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let words = words_of(&transcript(&session.dir), control::text(params, "media")?);
    let lines: Vec<_> = cues(&words, LINE.0, LINE.1).into_iter().map(|(from, to, text)| json!({"from": from, "to": to, "text": text})).collect();
    Ok(json!({"lines": lines}))
}

/// One recording's speech as subtitles in its own time.
pub(super) fn recording_text(project: &Project, dir: &Path, media: &str, format: &str, words: usize) -> Result<(String, usize)> {
    anyhow::ensure!(project.media.contains_key(media), "That media item is no longer in the project.");
    let cues = cues(&words_of(&transcript(dir), media), words, 0.5);
    anyhow::ensure!(!cues.is_empty(), "Transcribe this recording first.");
    Ok((render_cues(format, &cues)?, cues.len()))
}

/// Everything audible in the edit, from the transcript and not from the captions.
pub(super) fn timeline_text(dir: &Path, format: &str, words: usize) -> Result<(String, usize)> {
    anyhow::ensure!(matches!(format, "srt" | "vtt" | "txt"), "Choose srt, vtt or txt.");
    anyhow::ensure!(!transcript(dir).is_empty(), "Transcribe the project first.");
    let scratch = PreviewCache::new(true)?;
    let out = scratch.path.join("transcript");
    let report = jobs::ask_plastic(&[
        "transcript".into(), "export".into(), dir.into(), "--format".into(), format.into(),
        "--words".into(), words.to_string().into(), "--out".into(), (&out).into(),
    ])?;
    Ok((std::fs::read_to_string(&out)?, report["cues"].as_u64().unwrap_or(0) as usize))
}

#[cfg(test)]
#[test]
fn a_recordings_words_keep_its_own_clock_and_break_at_pauses() {
    let word = |text: &str, media: &str, src: Option<(f64, f64)>| Heard {
        text: text.into(), start: 90., end: 91., media: Some(media.into()), src, aligned: vec!["clean".into()],
    };
    let heard = [word("there", "cam", Some((1.5, 1.9))), word("Hello", "cam", Some((1.0, 1.4))), word("Hello", "cam", Some((1.0, 1.4))),
        word("again", "cam", Some((5.0, 5.4))), word("other", "mic", Some((1.2, 1.3))), word("old", "cam", None)];
    let words = words_of(&heard[..4], "cam");
    assert_eq!(cues(&words, 12, 0.6), [(1.0, 1.9, "Hello there".into()), (5.0, 5.4, "again".into())]);
    assert_eq!(words_of(&heard, "mic").len(), 1);
    assert_eq!(words_of(&heard[..4], "clean").len(), 3, "a repaired copy shares the words");
    assert_eq!(render_cues("srt", &cues(&words, 12, 0.6)).unwrap().lines().nth(1), Some("00:00:01,000 --> 00:00:01,900"));
}

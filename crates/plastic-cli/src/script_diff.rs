//! Report-only comparison between timed caption words and the rendered edit mix.

use anyhow::{Context, Result, ensure};
use plastic_core::model::{Content, Project};
use plastic_core::plan::{audio_segments_with_solo, sample_count};
use plastic_media::{audio::mix_to_wav, cancel::Cancel, whisper::{self, SpokenWord}};
use serde::Serialize;
use std::cmp::Reverse;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const CHUNK_TARGET: f64 = 25.0;
const CHUNK_SEARCH_START: f64 = 20.0;
const CHUNK_SEARCH_END: f64 = 30.0;
const ENERGY_BLOCK_SECS: f64 = 0.1;
const MAX_MATCH_DRIFT_MS: u64 = 2_000;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Report {
    pub script_words: usize,
    pub passes: Vec<PassSummary>,
    pub findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PassSummary {
    pub name: String,
    pub heard_words: usize,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Finding {
    pub kind: &'static str,
    pub passes: Vec<String>,
    pub start: f64,
    pub end: f64,
    pub proposed_cut: TimelineRange,
    pub heard: Vec<TimedWord>,
    pub script_context: String,
    pub heard_context: String,
    pub exact_following_duplicate: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct TimelineRange {
    pub start: f64,
    pub end: f64,
}

impl Finding {
    pub(crate) fn lint(&self) -> crate::inspect::Finding {
        crate::inspect::Finding {
            severity: "warning",
            item: None,
            message: format!(
                "script diff: heard '{}' at {:.2}s (proposed cut {:.2}–{:.2}s; passes: {}){}",
                self.heard.iter().map(|word| word.word.as_str()).collect::<Vec<_>>().join(" "),
                self.start, self.proposed_cut.start, self.proposed_cut.end, self.passes.join(", "),
                if self.exact_following_duplicate { "; exact following duplicate, eligible for review" } else { "" },
            ),
            fix: "Review the rendered audio and caption script; this is report-only and does not authorize a cut.".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct TimedWord {
    pub word: String,
    pub start: f64,
    pub end: f64,
}

/// Compare the full rendered audio mix to the project's timed caption words.
/// `range` filters the resulting timeline proposals only; it never crops the
/// audio or caption context used for recognition and alignment.
pub(crate) fn scan(project: &Project, dir: &Path, range: Option<Range<f64>>) -> Result<Report> {
    let mut script = Vec::new();
    for item in project.tracks.iter().filter(|track| track.visible).flat_map(|track| &track.items).filter(|item| !item.hidden) {
        let Content::Caption { words, style, .. } = &item.content else { continue };
        let segment_words = style.segments.iter().flat_map(|segment| &segment.words);
        let words = words.iter().chain(segment_words.filter(|_| words.is_empty()));
        script.extend(words.filter_map(|word| {
            let start = (item.start + word.start).max(item.start);
            let end = (item.start + word.end).min(item.end);
            (start < end && !normalize(&word.text).is_empty()).then(|| TimedWord {
                word: word.text.clone(),
                start: start.secs(),
                end: end.secs(),
            })
        }));
    }
    script.sort_by(|a, b| a.start.total_cmp(&b.start));
    if script.is_empty() {
        return Ok(Report {
            script_words: 0,
            passes: Vec::new(),
            findings: Vec::new(),
            skipped: Some("no timed caption words are available as a script".into()),
        });
    }

    let model = whisper::model_path();
    ensure!(model.is_file(), "Whisper model is missing at {}", model.display());
    let scratch = ScratchAudio::new()?;
    let wav = scratch.path.join("edit-mix.wav");
    let media_path = |id: &str| project.media_path(dir, id);
    mix_to_wav(
        &audio_segments_with_solo(project), &media_path, sample_count(project),
        project.canvas.sample_rate, &wav, &mut |_| {}, &Cancel::new(),
    ).context("render project audio for script diff")?;

    let (whole, language) = whisper::transcribe_raw(&wav, &model, "auto")
        .context("transcribe whole edit for script diff")?;
    let chunks = chunk_windows(&wav)?;
    let chunked = whisper::transcribe_raw_windows(&wav, &model, &language, &chunks)
        .context("transcribe quiet-boundary chunks for script diff")?
        .into_iter().flatten().collect::<Vec<_>>();
    let passes = [("whole", whole), ("chunked", chunked)];
    let summaries = passes.iter().map(|(name, words)| PassSummary { name: (*name).into(), heard_words: words.len() }).collect();

    let mut findings = Vec::new();
    for (name, heard) in &passes {
        findings.extend(diff_insertions(&script, heard, name));
    }
    let findings = union_findings(findings).into_iter().filter(|finding| {
        range.as_ref().is_none_or(|r| finding.start < r.end && finding.end > r.start)
    }).collect();
    Ok(Report { script_words: script.len(), passes: summaries, findings, skipped: None })
}

fn chunk_windows(path: &Path) -> Result<Vec<Range<f64>>> {
    let mut reader = hound::WavReader::open(path).context("read rendered audio mix")?;
    let spec = reader.spec();
    let samples_per_frame = usize::from(spec.channels);
    let frames = reader.duration() as usize;
    let rate = f64::from(spec.sample_rate);
    ensure!(rate > 0.0 && samples_per_frame > 0, "invalid rendered WAV");
    let duration = frames as f64 / rate;
    let block_frames = ((rate * ENERGY_BLOCK_SECS / 2.0).round() as usize).max(1);
    let block_secs = block_frames as f64 / rate;
    let mut block_energy = Vec::with_capacity(frames.div_ceil(block_frames));
    let mut samples = reader.samples::<f32>();
    for at in (0..frames).step_by(block_frames) {
        let count = (frames - at).min(block_frames) * samples_per_frame;
        let mut sum = 0.0;
        for _ in 0..count {
            sum += f64::from(samples.next().context("short rendered WAV")??).powi(2);
        }
        block_energy.push(sum / count as f64);
    }

    let mut windows = Vec::new();
    let mut start = 0.0;
    while duration - start > 32.0 {
        let lo = start + CHUNK_SEARCH_START;
        let hi = (start + CHUNK_SEARCH_END).min(duration);
        let span = ((ENERGY_BLOCK_SECS / block_secs).round() as usize).max(1);
        let lo_block = (lo / block_secs).ceil() as usize;
        let hi_block = (hi / block_secs).floor() as usize;
        let target = start + CHUNK_TARGET;
        let mut best = None::<(f64, f64)>;
        for block in lo_block..=hi_block.min(block_energy.len()).saturating_sub(span) {
            let energy = block_energy[block..block + span].iter().sum::<f64>() / span as f64;
            let midpoint = (block as f64 + span as f64 * 0.5) * block_secs;
            if best.is_none_or(|(score, at)| {
                energy < score || (energy == score && (midpoint - target).abs() < (at - target).abs())
            }) {
                best = Some((energy, midpoint));
            }
        }
        let boundary = best.map_or(target, |(_, at)| at);
        windows.push(start..boundary);
        start = boundary;
    }
    if start < duration { windows.push(start..duration); }
    Ok(windows)
}

fn diff_insertions(script: &[TimedWord], heard: &[SpokenWord], pass: &str) -> Vec<Finding> {
    let a = script.iter().map(|word| MatchWord::new(&word.word, word.start, word.end)).collect::<Vec<_>>();
    let b = heard.iter().map(|word| MatchWord::new(&word.text, word.start, word.end)).collect::<Vec<_>>();
    let anchors = lcs_matches(&a, &b);
    // A largely unrelated transcript cannot support a useful word insertion
    // diagnosis. Avoid turning an entire recognition failure into a cut span.
    if anchors.len() < a.len().min(2) || anchors.len() * 5 < a.len().min(b.len()) { return Vec::new(); }
    let mut out = Vec::new();
    let (mut script_at, mut heard_at) = (0, 0);
    for anchor in anchors.iter().copied().chain(std::iter::once((a.len(), b.len()))) {
        if heard_at < anchor.1 && script_at == anchor.0 {
            let from = heard_at;
            let to = anchor.1;
            let duplicate = exact_repeat(&b, heard, from, to);
            out.push(make_finding(script, heard, script_at, from..to, pass, duplicate));
        }
        if anchor.0 < a.len() { script_at = anchor.0 + 1; }
        if anchor.1 < b.len() { heard_at = anchor.1 + 1; }
    }
    out
}

fn make_finding(
    script: &[TimedWord], heard: &[SpokenWord], script_at: usize,
    span: Range<usize>, pass: &str, duplicate: bool,
) -> Finding {
    let Range { start: from, end: to } = span;
    let words = heard[from..to].iter().map(|word| TimedWord { word: word.text.clone(), start: word.start, end: word.end }).collect::<Vec<_>>();
    let context_start = from.saturating_sub(5);
    let context_end = (to + 5).min(heard.len());
    Finding {
        kind: "inserted_words",
        passes: vec![pass.into()],
        start: words[0].start,
        end: words.last().unwrap().end,
        proposed_cut: TimelineRange { start: words[0].start, end: words.last().unwrap().end },
        heard: words,
        script_context: script[script_at.saturating_sub(5)..(script_at + 5).min(script.len())].iter().map(|word| word.word.as_str()).collect::<Vec<_>>().join(" "),
        heard_context: heard[context_start..context_end].iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" "),
        exact_following_duplicate: duplicate,
    }
}

fn exact_repeat(tokens: &[MatchWord], words: &[SpokenWord], from: usize, to: usize) -> bool {
    let len = to - from;
    let following = to + len;
    following <= tokens.len()
        && tokens[from..to].iter().map(|word| &word.token)
            .eq(tokens[to..following].iter().map(|word| &word.token))
        && (words[to].start - words[to - 1].end).abs() <= 0.25
}

struct MatchWord {
    token: String,
    midpoint_ms: i64,
}

impl MatchWord {
    fn new(text: &str, start: f64, end: f64) -> Self {
        Self { token: normalize(text), midpoint_ms: ((start + end) * 500.0).round() as i64 }
    }

    fn distance(&self, other: &Self) -> Option<u64> {
        let drift = self.midpoint_ms.abs_diff(other.midpoint_ms);
        (!self.token.is_empty() && self.token == other.token && drift <= MAX_MATCH_DRIFT_MS).then_some(drift)
    }
}

/// Reconstruct the longest word match in linear space. For a tied match count,
/// prefer the caption timestamps so a shared prefix stays with its retake.
fn lcs_matches(a: &[MatchWord], b: &[MatchWord]) -> Vec<(usize, usize)> {
    #[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
    struct Score {
        matches: usize,
        drift_ms: Reverse<u64>,
    }

    impl Score {
        fn add(self, other: Self) -> Self {
            Self { matches: self.matches + other.matches, drift_ms: Reverse(self.drift_ms.0.saturating_add(other.drift_ms.0)) }
        }
    }

    fn row(a: &[MatchWord], b: &[MatchWord], backwards: bool) -> Vec<Score> {
        let mut previous = vec![Score::default(); b.len() + 1];
        let mut current = previous.clone();
        for i in 0..a.len() {
            let word = &a[if backwards { a.len() - 1 - i } else { i }];
            for j in 0..b.len() {
                let other = &b[if backwards { b.len() - 1 - j } else { j }];
                let skip = current[j].max(previous[j + 1]);
                current[j + 1] = word.distance(other).map_or(skip, |distance| {
                    skip.max(previous[j].add(Score { matches: 1, drift_ms: Reverse(distance) }))
                });
            }
            std::mem::swap(&mut previous, &mut current);
        }
        previous
    }
    fn recurse(a: &[MatchWord], b: &[MatchWord], a_offset: usize, b_offset: usize, out: &mut Vec<(usize, usize)>) {
        if a.is_empty() || b.is_empty() { return; }
        if a.len() == 1 {
            if let Some((j, _)) = b.iter().enumerate().filter_map(|(j, word)| {
                a[0].distance(word).map(|distance| (j, distance))
            }).min_by_key(|&(_, distance)| distance) {
                out.push((a_offset, b_offset + j));
            }
            return;
        }
        let mid = a.len() / 2;
        let split = {
            let left = row(&a[..mid], b, false);
            let right = row(&a[mid..], b, true);
            (0..=b.len()).max_by_key(|&j| left[j].add(right[b.len() - j])).unwrap_or(0)
        };
        recurse(&a[..mid], &b[..split], a_offset, b_offset, out);
        recurse(&a[mid..], &b[split..], a_offset + mid, b_offset + split, out);
    }
    let mut matches = Vec::new();
    recurse(a, b, 0, 0, &mut matches);
    matches
}

fn union_findings(findings: Vec<Finding>) -> Vec<Finding> {
    let mut union: Vec<Finding> = Vec::new();
    for finding in findings {
        let tokens = finding.heard.iter().map(|word| normalize(&word.word)).collect::<Vec<_>>();
        if let Some(existing) = union.iter_mut().find(|item| {
            item.heard.iter().map(|word| normalize(&word.word)).collect::<Vec<_>>() == tokens
                && finding.passes.iter().all(|pass| !item.passes.contains(pass))
                && (item.end.min(finding.end) > item.start.max(finding.start)
                    || ((item.start - finding.start).abs() <= 0.15 && (item.end - finding.end).abs() <= 0.25))
        }) {
            for pass in finding.passes {
                if !existing.passes.contains(&pass) { existing.passes.push(pass); }
            }
            // Keep the first pass's observed span. The second pass is evidence
            // for the same finding, not authority to widen its proposed cut.
            existing.exact_following_duplicate |= finding.exact_following_duplicate;
        } else { union.push(finding); }
    }
    union.sort_by(|a, b| a.start.total_cmp(&b.start));
    union
}

fn normalize(text: &str) -> String {
    let lower = text.to_lowercase().replace('’', "'");
    let cleaned = lower.chars().filter(|c| c.is_alphanumeric() || *c == '\'' || *c == '.' || *c == '%').collect::<String>();
    let cleaned = cleaned.trim_matches(['.', '\'']).to_owned();
    match cleaned.as_str() {
        "zero" => "0".into(), "one" => "1".into(), "two" => "2".into(), "three" => "3".into(),
        "four" => "4".into(), "five" => "5".into(), "six" => "6".into(), "seven" => "7".into(),
        "eight" => "8".into(), "nine" => "9".into(), "ten" => "10".into(), _ => cleaned,
    }
}

struct ScratchAudio { path: PathBuf }

impl ScratchAudio {
    fn new() -> Result<Self> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = std::env::temp_dir().join(format!("plastic-script-diff-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&path).with_context(|| format!("create temporary script-diff directory {}", path.display()))?;
        Ok(Self { path })
    }
}

impl Drop for ScratchAudio {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.path); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f64, end: f64) -> SpokenWord { SpokenWord { text: text.into(), start, end } }
    fn s(text: &str, start: f64, end: f64) -> TimedWord { TimedWord { word: text.into(), start, end } }

    #[test]
    fn chunking_advances_when_one_sample_is_longer_than_an_energy_block() {
        let scratch = ScratchAudio::new().unwrap();
        let wav = scratch.path.join("low-rate.wav");
        let mut writer = hound::WavWriter::create(&wav, hound::WavSpec {
            channels: 1, sample_rate: 1, bits_per_sample: 32, sample_format: hound::SampleFormat::Float,
        }).unwrap();
        for frame in 0..36 {
            writer.write_sample(if frame == 25 { 0.0_f32 } else { 0.4 }).unwrap();
        }
        writer.finalize().unwrap();
        assert_eq!(chunk_windows(&wav).unwrap(), [0.0..25.5, 25.5..36.0]);
    }

    #[test]
    fn diff_unions_whole_and_chunked_insertions_and_flags_exact_repeats() {
        let script = vec![s("we", 0.35, 0.45), s("ship", 0.45, 0.7), s("today", 0.8, 1.0)];
        let mut whole = diff_insertions(&script, &[w("we", 0.35, 0.45), w("ship", 0.45, 0.7), w("today", 0.8, 1.0)], "whole");
        let chunked = diff_insertions(&script, &[w("we", 0.0, 0.1), w("ship", 0.1, 0.3), w("we", 0.35, 0.45), w("ship", 0.45, 0.7), w("today", 0.8, 1.0)], "chunked");
        whole.extend(chunked);
        let union = union_findings(whole);
        assert_eq!(union.len(), 1);
        assert_eq!(union[0].passes, ["chunked"]);
        assert!(union[0].exact_following_duplicate);
        assert_eq!(union[0].proposed_cut.start, 0.0);
    }

    #[test]
    fn a_shared_prefix_aligns_to_the_timed_retake() {
        let script = [
            s("Split", 2.0, 2.2), s("work", 2.2, 2.4), s("by", 2.4, 2.5), s("feature", 2.5, 2.8),
        ];
        let heard = [
            w("Split", 0.0, 0.2), w("work", 0.2, 0.4), w("by", 0.4, 0.5), w("three", 0.5, 0.8),
            w("Split", 2.0, 2.2), w("work", 2.2, 2.4), w("by", 2.4, 2.5), w("feature", 2.5, 2.8),
        ];
        let findings = diff_insertions(&script, &heard, "whole");
        assert_eq!(findings.len(), 1);
        let finding = &findings[0];
        assert_eq!(finding.heard.iter().map(|word| word.word.as_str()).collect::<Vec<_>>(),
            ["Split", "work", "by", "three"]);
        assert_eq!((finding.proposed_cut.start, finding.proposed_cut.end), (0.0, 0.8));
        assert!(!finding.exact_following_duplicate);
    }

    #[test]
    fn a_late_lexical_match_does_not_turn_a_substitution_into_a_cut() {
        let script = [s("we", 0.0, 0.2), s("ship", 1.0, 1.2), s("today", 2.0, 2.2)];
        let heard = [
            w("we", 0.0, 0.2), w("ship", 1.0, 1.2), w("tomorrow", 2.0, 2.2), w("today", 60.0, 60.2),
        ];
        assert!(diff_insertions(&script, &heard, "whole").is_empty());
    }

    #[test]
    fn a_single_caption_word_can_anchor_its_duplicate() {
        let script = [s("go", 0.3, 0.5)];
        let heard = [w("go", 0.0, 0.2), w("go", 0.3, 0.5)];
        let findings = diff_insertions(&script, &heard, "whole");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].proposed_cut.start, 0.0);
        assert!(findings[0].exact_following_duplicate);
    }

    #[test]
    fn normalization_strips_punctuation_and_maps_small_numbers() {
        assert_eq!(normalize("Three,"), "3");
        assert_eq!(normalize("It's!"), "it's");
    }

    #[test]
    fn union_does_not_merge_same_pass_events_or_widen_a_cross_pass_cut() {
        let script = vec![s("we", 0.0, 0.1), s("ship", 0.1, 0.3), s("today", 0.8, 1.0)];
        let one = diff_insertions(&script, &[w("we", 0.0, 0.1), w("ship", 0.1, 0.3), w("we", 0.35, 0.45), w("ship", 0.45, 0.7), w("today", 0.8, 1.0)], "whole").remove(0);
        let mut nearby = one.clone();
        nearby.start += 0.05;
        nearby.end += 0.05;
        nearby.proposed_cut.start += 0.05;
        nearby.proposed_cut.end += 0.05;
        assert_eq!(union_findings(vec![one.clone(), nearby.clone()]).len(), 2, "two findings from one pass stay distinct");
        nearby.passes = vec!["chunked".into()];
        let merged = union_findings(vec![one.clone(), nearby]);
        assert_eq!(merged.len(), 1);
        assert_eq!((merged[0].start, merged[0].end), (one.start, one.end), "do not expand cut bounds when unioning evidence");
        assert_eq!(merged[0].passes, ["whole", "chunked"]);
    }
}

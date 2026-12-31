use anyhow::{Context, Result, bail};
use plastic_core::model::{Content, Gain, Item, MediaKind, Project, TrackKind};
use plastic_core::ops;
use plastic_core::plan::{
    AudioSeg, audio_clips_with_solo, audio_crossfades_with_solo, audio_segments_with_solo,
};
use plastic_core::time::Time;
use plastic_media::joins::{
    BoundaryReader, MAX_JOIN_EXTENSION, MAX_WORD_EXTENSION, MIN_GAP, SNAP_RADIUS, WORD_PAD,
};
use plastic_media::silence::DEFAULT_SILENCE_DB;
use plastic_media::whisper::{self, SpokenWord};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use crate::transcription::{self, SourceWindow};

#[path = "join_ripple.rs"]
mod ripple;
#[path = "cut_provenance.rs"]
pub(crate) mod provenance;
#[path = "join_signal.rs"]
mod signal;
#[path = "track_gaps.rs"]
pub(crate) mod track_gaps;
#[path = "picture_flashes.rs"]
pub(crate) mod picture_flashes;

pub(crate) use ripple::{cut_speech, delete_ranges};
pub(crate) use signal::IntoCut;

struct Clip<'a> {
    item: &'a Item,
    track: usize,
    media: &'a str,
    source_in: f64,
    rate: f64,
    gain: Gain,
    locked: bool,
}

impl Clip<'_> {
    fn source_at(&self, timeline: f64) -> f64 {
        self.source_in + (timeline - self.item.start.secs()) * self.rate
    }

    fn timeline_at(&self, source: f64) -> f64 {
        self.item.start.secs() + (source - self.source_in) / self.rate
    }

    fn source_window(&self, end: f64) -> Option<SourceWindow> {
        let (_, from, _, speed) = self.item.content.sound()?;
        let to = Time::try_from_secs(self.source_at(self.item.end.secs()).min(end))?;
        let to = speed.source_end.map_or(to, |limit| limit.min(to));
        (from < to).then_some((from, to))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RetakeEvidence {
    AcrossJoin,
    SkippedSource,
}

impl RetakeEvidence {
    pub(crate) fn finding(self) -> &'static str {
        match self {
            Self::AcrossJoin => "duplicate at join",
            Self::SkippedSource => "later take available",
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Take {
    pub media: String,
    pub source_from: f64,
    pub source_to: f64,
}

#[derive(Serialize)]
pub(crate) struct JoinRetake {
    pub item: String,
    pub right_item: String,
    pub timeline_time: f64,
    pub earlier: Take,
    pub last: Take,
    pub words: Vec<String>,
    pub evidence: RetakeEvidence,
    #[serde(skip)]
    pub concern: Option<String>,
    #[serde(skip)]
    pub leading_pause: Option<Range<f64>>,
    #[serde(skip)]
    left_rate: f64,
    #[serde(skip)]
    track: usize,
    #[serde(skip)]
    pub cut_from_hint: f64,
    #[serde(skip)]
    pub cut_to: f64,
    #[serde(skip)]
    pub first_bounds: (f64, f64),
    #[serde(skip)]
    pub last_bounds: (f64, f64),
    #[serde(skip)]
    pub(crate) last_timeline: Option<Range<f64>>,
}

#[derive(Default)]
pub(crate) struct RetakeScan {
    pub matches: Vec<JoinRetake>,
    pub errors: BTreeMap<String, String>,
}

struct JoinWindows<'a> {
    left: &'a Clip<'a>,
    right: &'a Clip<'a>,
    left_window: SourceWindow,
    left_context: SourceWindow,
    right_window: SourceWindow,
    skipped: Option<SourceWindow>,
}

/// Whisper hears words in clicks, hits and drums. `plastic sfx` and `plastic music` put those on
/// tracks with these names, so the checks that compare words leave them out unless the clip itself
/// is marked as speech or carries video audio.
pub(crate) fn item_may_hold_speech(project: &Project, track: usize, item: &Item, media: &str) -> bool {
    let track = &project.tracks[track];
    if track.kind != TrackKind::Audio || !matches!(item.content, Content::Audio { .. }) {
        return true;
    }
    let voiceover = item.unsupported.get("voiceoverText")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|text| !text.trim().is_empty());
    let media_name = project.media.get(media).map_or("", |m| m.name.as_str());
    if voiceover
        || crate::agent_audio::is_generated_voice_id(media)
        || crate::inspect::has_role(
            &[item.name.as_str(), media, media_name],
            &["dialogue", "dialog", "voice", "voiceover", "narration", "speech"],
        )
    {
        return true;
    }
    !["SFX", "Music"].iter().any(|name| track.name.trim().eq_ignore_ascii_case(name))
}

fn may_hold_speech(project: &Project, clip: &Clip<'_>) -> bool {
    item_may_hold_speech(project, clip.track, clip.item, clip.media)
}

fn plan_retake_windows<'a>(project: &Project, sorted: &'a [Clip<'a>]) -> Vec<JoinWindows<'a>> {
    let span = Time::from_millis(2000);
    let slop = Time::of_frame(1, project.canvas.fps.max(1));
    sorted.windows(2).filter_map(|pair| {
        let (left, right) = (&pair[0], &pair[1]);
        let gap = right.item.start - left.item.end;
        if left.track != right.track || gap < Time::ZERO || gap > slop
            || !may_hold_speech(project, left) || !may_hold_speech(project, right)
        {
            return None;
        }
        let (left_in, left_out) = left.source_window(media_end(project, left.media))?;
        let (right_in, right_out) = right.source_window(media_end(project, right.media))?;
        let same = left.media == right.media;
        if same && (left_out - right_in).0.abs() <= 1 {
            return None;
        }
        let skipped = (same && left_out < right_in
                && !provenance::known(left.item, right.item)).then_some((left_out, right_in));
        let left_window = (left_in.max(left_out - span), left_out);
        Some(JoinWindows {
            left, right,
            left_window,
            left_context: if skipped.is_some() {
                (left_in.max(left_out - Time::from_millis(6000)), left_out)
            } else {
                left_window
            },
            right_window: (right_in, right_out.min(right_in + span)),
            skipped,
        })
    }).collect()
}

type Token<'a> = (&'a SpokenWord, String);

fn phrase_words(words: &[SpokenWord]) -> Vec<Token<'_>> {
    words.iter().filter_map(|word| {
        let token = word_token(&word.text);
        (word.start < word.end && !token.is_empty()).then_some((word, token))
    }).collect()
}

fn is_long((_, token): &Token<'_>) -> bool {
    token.chars().count() >= 4
}

/// `JoinWindows::repeated` matches at least three words in a row, one of them long.
fn can_repeat(words: &[SpokenWord]) -> bool {
    phrase_words(words).windows(3).any(|words| words.iter().any(is_long))
}

fn word_token(text: &str) -> String {
    text.chars().filter(|ch| ch.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn take_from(clip: &Clip<'_>, first: &SpokenWord, last: &SpokenWord) -> Take {
    Take {
        media: clip.media.to_owned(),
        source_from: first.start,
        source_to: last.end,
    }
}

fn ends_sentence(word: &SpokenWord) -> bool {
    word.text.trim_end_matches(['"', '”', ')', ']']).ends_with(['.', '?', '!'])
}

fn pause(after: &SpokenWord, before: &SpokenWord) -> Option<Time> {
    let duration = Time::try_from_secs(before.start)? - Time::try_from_secs(after.end)?;
    (duration > Time::from_millis(1000)).then_some(duration)
}

fn phrase_start(words: &[Token<'_>], at: usize) -> usize {
    (1..=at).rev().find(|&i| {
        ends_sentence(words[i - 1].0) || pause(words[i - 1].0, words[i].0).is_some()
    }).unwrap_or(0)
}

fn text(words: &[Token<'_>]) -> String {
    words.iter().map(|(word, _)| word.text.as_str()).collect::<Vec<_>>().join(" ")
}

fn take_concern(played: &[Token<'_>], later: &[Token<'_>]) -> Option<String> {
    let prefix = played.iter().zip(later).take_while(|(a, b)| a.1 == b.1).count();
    let suffix = played[prefix..].iter().rev().zip(later[prefix..].iter().rev())
        .take_while(|(a, b)| a.1 == b.1).count();
    let difference = |words: &[Token<'_>]| {
        let changed = &words[prefix..words.len() - suffix];
        if changed.is_empty() { "(no words)".into() } else { format!("{:?}", text(changed)) }
    };
    let mut reasons = Vec::new();
    if played.len() != prefix || later.len() != prefix {
        reasons.push(format!("different wording: played {}; later {}", difference(played), difference(later)));
    }
    reasons.extend(later.windows(2).filter_map(|pair| {
        let (after, before) = (pair[0].0, pair[1].0);
        Some(format!("{:.3}s internal pause at source {:.3}–{:.3}s between {:?} and {:?}",
            pause(after, before)?.secs(), after.end, before.start, after.text, before.text))
    }));
    (!reasons.is_empty()).then(|| reasons.join("; "))
}

struct RetakeAudio<'a> {
    dir: &'a Path,
    path: PathBuf,
    model: &'a Path,
    language: String,
}

struct PauseRead {
    start: f64,
    end: f64,
    before: Vec<SpokenWord>,
}

struct RetakeAlignment {
    words: Vec<SpokenWord>,
    leading_pause: Option<Range<f64>>,
}

impl RetakeAudio<'_> {
    fn words(&self, from: Time, to: Time) -> Result<Vec<SpokenWord>> {
        Ok(transcription::window_words(self.dir, &self.path, self.model, &self.language, [(from, to)])?
            .remove(&(from, to)).unwrap_or_default())
    }

    fn before_pause(&self, gap: SourceWindow, after: f64, before: f64) -> Result<Option<PauseRead>> {
        if Time::from_secs_ms(before) - Time::from_secs_ms(after) <= Time::from_millis(1000) {
            return Ok(None);
        }
        let from = (after - 0.75).max(gap.0.secs());
        let to = (before + 0.75).min(gap.1.secs());
        let Some((start, end)) = signal::retake_silences(&self.path, from, to)?.into_iter()
            .find(|&(start, end)| start > from + 0.020 && end.min(before) - start.max(after) > 0.75)
        else {
            return Ok(None);
        };
        // Whisper packs long silences before decoding. Re-read the voiced side on its own
        // so a word cannot be assigned to the wrong side of the packed boundary.
        let rounded_up = ((start * 1000.0).round() as i64 + 99).div_euclid(100) * 100;
        let to = Time::from_millis(rounded_up + 250);
        // Do not let speech from the played take bias this skipped-source read.
        let from = (to - Time::from_millis(2500)).max(gap.0);
        Ok(Some(PauseRead { start, end, before: self.words(from, to)? }))
    }

    fn align_edges(&self, later: &[Token<'_>], gap: SourceWindow, before: Option<f64>) -> Result<Option<RetakeAlignment>> {
        let mut aligned: Vec<_> = later.iter().map(|(word, _)| (*word).clone()).collect();
        let mut changed = false;
        let mut leading_pause = None;
        if let Some(before) = before
            && let Some(read) = self.before_pause(gap, before, aligned[0].start)?
        {
            let before = phrase_words(&read.before).pop().filter(|(first, token)| {
                *token == later[0].1 && first.start < read.start
                    && first.end >= read.start - 0.5 && read.end < aligned[1].end
            });
            let from = Time::from_secs_ms(read.end);
            let to = (from + Time::from_millis(1750)).min(gap.1);
            let starts_in_pause = (read.start..from.secs()).contains(&aligned[0].start);
            if from < to && (before.is_some() || starts_in_pause) {
                let resumed = self.words(from, to)?;
                let resumed = phrase_words(&resumed);
                // The first word can also end the preceding line. Move it across the
                // pause only if speech resumes with the second word.
                if let Some((first, _)) = before
                    && resumed.first().is_some_and(|word| word.1 == later[1].1)
                {
                    aligned[0].start = first.start;
                    aligned[0].end = read.start;
                    aligned[1].start = read.end;
                    changed = true;
                } else if starts_in_pause
                    && let Some(prefix) = resumed.get(..3)
                    && prefix.iter().zip(later).all(|(a, b)| a.1 == b.1)
                    && prefix[0].0.start < aligned[0].end.min(aligned[1].start)
                {
                    aligned[0].start = prefix[0].0.start;
                    leading_pause = Some(read.start..read.end);
                    changed = true;
                }
            }
        }
        let n = aligned.len();
        if let Some(read) = self.before_pause(gap, aligned[n - 2].end, aligned[n - 1].start)? {
            let words = phrase_words(&read.before);
            if let [.., (penultimate, penultimate_token), (last, last_token)] = words.as_slice()
                && *penultimate_token == later[n - 2].1 && *last_token == later[n - 1].1
                && read.start - last.end <= 0.5 && last.start < read.start
                && penultimate.start >= aligned[n - 3].start && penultimate.start < last.start
            {
                aligned[n - 2].start = penultimate.start;
                aligned[n - 2].end = penultimate.end.min(last.start);
                aligned[n - 1].start = last.start;
                aligned[n - 1].end = last.end.min(read.start);
                changed = true;
            }
        }
        Ok(changed.then_some(RetakeAlignment { words: aligned, leading_pause }))
    }
}

impl JoinWindows<'_> {
    fn repeated(
        &self, left: &[SpokenWord], right: &[SpokenWord], context: &[SpokenWord], skipped: &[SpokenWord],
        align: impl FnOnce(&[Token<'_>], SourceWindow, Option<f64>) -> Option<RetakeAlignment>,
    ) -> Option<JoinRetake> {
        let left = phrase_words(left);
        let right = phrase_words(right);
        let same_text = |a: &[Token<'_>], b: &[Token<'_>]| {
            a.iter().zip(b).all(|(a, b)| a.1 == b.1) && a.iter().any(is_long)
        };
        let make = |played: &[Token<'_>], later: &[Token<'_>], before: f64, bounds, evidence| {
            let first = played[0].0;
            let earlier = take_from(self.left, first, played[played.len() - 1].0);
            let last = take_from(self.right, later[0].0, later[later.len() - 1].0);
            JoinRetake {
                item: self.left.item.id.clone(),
                right_item: self.right.item.id.clone(),
                timeline_time: self.right.item.start.secs(),
                words: later.iter().map(|w| w.0.text.clone()).collect(),
                evidence,
                concern: take_concern(played, later),
                leading_pause: None,
                left_rate: self.left.rate,
                track: self.left.track,
                cut_from_hint: self.left.timeline_at(first.start),
                cut_to: self.left.item.end.secs(),
                first_bounds: (self.left.timeline_at(before),
                    self.left.timeline_at((first.start + first.end) * 0.5)),
                last_bounds: bounds,
                last_timeline: (evidence == RetakeEvidence::AcrossJoin)
                    .then(|| self.right.timeline_at(last.source_from)..self.right.timeline_at(last.source_to)),
                earlier, last,
            }
        };
        // Prefer a later take that already plays, even if the source gap contains
        // another copy. Overlapping reads of the same recording are replays, not takes.
        for n in (3..=left.len().min(right.len())).rev() {
            let i = left.len() - n;
            let suffix = &left[i..];
            if same_text(suffix, &right[..n]) && (self.left.media != self.right.media
                || suffix[0].0.start >= right[n - 1].0.end
                || right[0].0.start >= suffix[n - 1].0.end)
            {
                let before = i.checked_sub(1).map_or(self.left_window.0.secs(), |p| left[p].0.end);
                return Some(make(suffix, &right[..n], before,
                    (right[0].0.start, self.right_window.1.secs()), RetakeEvidence::AcrossJoin));
            }
        }
        let (gap_start, gap_end) = self.skipped?;
        let context = phrase_words(context);
        let skipped = phrase_words(skipped);
        let played_start = phrase_start(&context, context.len().checked_sub(1)?);
        let played = &context[played_start..];
        // A shared phrase identifies a possible retake, but only the whole line can
        // authorize a swap. Start with the newest occurrence and compare its context.
        for (i, anchor) in skipped.windows(3).enumerate().rev() {
            let Some(j) = played.windows(3).position(|words| same_text(words, anchor)) else {
                continue;
            };
            let mut start = i;
            let mut end = i + anchor.len();
            // Carry matching words across pauses or punctuation added by the decoder.
            for word in played[..j].iter().rev() {
                if start == 0 || skipped[start - 1].1 != word.1 {
                    break;
                }
                start -= 1;
            }
            for word in &played[j + anchor.len()..] {
                if skipped.get(end).is_none_or(|next| next.1 != word.1) {
                    break;
                }
                end += 1;
            }
            let shares_start = i - start == j;
            let shares_end = end - i == played.len() - j;
            if !shares_start && !shares_end {
                continue;
            }
            start = phrase_start(&skipped, start);
            while end < skipped.len() && !ends_sentence(skipped[end - 1].0) {
                end += 1;
            }
            let before = start.checked_sub(1).map_or(gap_start.secs(), |p| skipped[p].0.end);
            let after = skipped.get(end).map_or(gap_end.secs(), |w| w.0.start);
            let before_played = played_start.checked_sub(1)
                .map_or(self.left_context.0.secs(), |p| context[p].0.end);
            let later = &skipped[start..end];
            // A preceding complete copy already accounts for the speech before the gap.
            let follows_complete_take = start.checked_sub(later.len())
                .is_some_and(|previous| same_text(&skipped[previous..start], later));
            let aligned = align(later, (gap_start, gap_end), (!follows_complete_take).then_some(before));
            let aligned_words = aligned.as_ref().map(|aligned| phrase_words(&aligned.words));
            let later = aligned_words.as_deref().unwrap_or(later);
            let mut take = make(played, later, before_played,
                (before.min(later[0].0.start), after), RetakeEvidence::SkippedSource);
            take.leading_pause = aligned.and_then(|aligned| aligned.leading_pause);
            return Some(take);
        }
        None
    }
}

pub(crate) fn retakes_at_joins(project: &Project, dir: &Path) -> RetakeScan {
    retakes_at_joins_in(project, dir, None)
}

fn source_language(dir: &Path, media: &str, path: &Path) -> String {
    crate::agent_audio::content_language(dir, media, path).ok().flatten().unwrap_or_else(|| "auto".into())
}

fn stage_retake_windows<'a>(
    joins: &[JoinWindows<'a>],
    words: &BTreeMap<&'a str, BTreeMap<SourceWindow, Vec<SpokenWord>>>,
    follow_up: bool,
) -> BTreeMap<&'a str, BTreeSet<SourceWindow>> {
    let mut needed: BTreeMap<&'a str, BTreeSet<SourceWindow>> = BTreeMap::new();
    let get = |media: &'a str, window| {
        words.get(media).and_then(|decoded| decoded.get(&window)).map(Vec::as_slice).unwrap_or_default()
    };
    let need = |needed: &mut BTreeMap<&'a str, BTreeSet<SourceWindow>>, media: &'a str, window| {
        if !words.get(media).is_some_and(|decoded| decoded.contains_key(&window)) {
            needed.entry(media).or_default().insert(window);
        }
    };
    for join in joins {
        let left = join.left.media;
        if !follow_up {
            // The ending of a short clip is its whole context, so it decides on the skipped source too.
            let skipped = join.skipped.filter(|_| join.left_window != join.left_context);
            for window in [join.left_window].into_iter().chain(skipped) {
                need(&mut needed, left, window);
            }
            // Report an unreadable source even when none of its windows is needed.
            needed.entry(join.right.media).or_default();
            continue;
        }
        if can_repeat(get(left, join.left_window)) {
            need(&mut needed, join.right.media, join.right_window);
            if let Some(window) = join.skipped {
                need(&mut needed, left, window);
            }
        }
        if join.skipped.is_some_and(|window| can_repeat(get(left, window))) {
            need(&mut needed, left, join.left_context);
        }
    }
    needed
}

pub(crate) fn retakes_at_joins_in(project: &Project, dir: &Path, range: Option<&Range<Time>>) -> RetakeScan {
    let mut report = RetakeScan::default();
    let model = whisper::model_path();
    if !model.is_file() {
        return report;
    }
    let mut audible = clips(project);
    audible.sort_unstable_by_key(|c| (c.track, c.item.start, c.item.id.as_str()));
    let joins = plan_retake_windows(project, &audible).into_iter()
        .filter(|join| range.is_none_or(|range| range.contains(&join.right.item.start)))
        .collect::<Vec<_>>();
    let mut words = BTreeMap::<&str, BTreeMap<SourceWindow, Vec<SpokenWord>>>::new();
    let mut audio = BTreeMap::<&str, RetakeAudio<'_>>::new();
    // Each window costs a recognizer pass, whatever its length. Read the played ending and the
    // skipped source first, then only the windows that can still complete a match.
    for follow_up in [false, true] {
        for (media, windows) in stage_retake_windows(&joins, &words, follow_up) {
            if report.errors.contains_key(media) {
                continue;
            }
            let decoded = (|| -> Result<_> {
                let (path, language) = match audio.get(media) {
                    Some(saved) => (saved.path.clone(), saved.language.clone()),
                    None => {
                        let path = project.media_path(dir, media).context("source file is missing")?;
                        let language = if windows.is_empty() {
                            String::new()
                        } else {
                            source_language(dir, media, &path)
                        };
                        (path, language)
                    }
                };
                let has_windows = !windows.is_empty();
                let decoded = transcription::window_words(dir, &path, &model, &language, windows)?;
                Ok((decoded, has_windows.then_some(RetakeAudio { dir, path, model: &model, language })))
            })();
            match decoded {
                Ok((decoded, timing)) => {
                    words.entry(media).or_default().extend(decoded);
                    if let Some(timing) = timing {
                        audio.entry(media).or_insert(timing);
                    }
                }
                Err(error) => {
                    words.remove(media);
                    audio.remove(media);
                    report.errors.insert(media.to_owned(), format!("{error:#}"));
                }
            }
        }
    }
    let get = |media, window| {
        words.get(media).and_then(|decoded| decoded.get(&window)).map(Vec::as_slice).unwrap_or_default()
    };
    report.matches = joins.iter().filter_map(|join| join.repeated(
        get(join.left.media, join.left_window),
        get(join.right.media, join.right_window),
        get(join.left.media, join.left_context),
        join.skipped.map_or(&[][..], |window| get(join.left.media, window)),
        |later, gap, before| match audio.get(join.left.media)?.align_edges(later, gap, before) {
            Ok(aligned) => aligned,
            Err(error) => {
                report.errors.insert(join.left.media.to_owned(), format!("refine retake timing: {error:#}"));
                None
            }
        },
    )).collect();
    report.matches.sort_by(|a, b| a.timeline_time.total_cmp(&b.timeline_time).then(a.item.cmp(&b.item)));
    report
}

fn clips(project: &Project) -> Vec<Clip<'_>> {
    sound_clips(project).0
}

/// A warning that `check` skipped clip `id` because it has a speed ramp.
pub(crate) fn ramp_skipped(id: &str, check: &str) -> crate::inspect::Finding {
    crate::inspect::Finding {
        severity: "warning",
        item: Some(id.to_owned()),
        message: format!("clip {id} has a speed ramp; {check} skipped it"),
        fix: "Check this clip by eye and ear, or remove its speed ramp so the check covers it.".into(),
    }
}

/// One warning per audible clip in `range` that the audio join check skips for its speed ramp.
pub(crate) fn ramp_findings(project: &Project, range: Option<&Range<Time>>) -> Vec<crate::inspect::Finding> {
    sound_clips(project).1.into_iter()
        .filter(|item| range.is_none_or(|range| crate::timeline_scope::overlaps(range, item)))
        .map(|item| ramp_skipped(&item.id, "the audio join check")).collect()
}

/// The audible clips the join checks read, and the clips they skip for a speed ramp.
fn sound_clips(project: &Project) -> (Vec<Clip<'_>>, Vec<&Item>) {
    // Match audio_segments_with_solo, retaining item IDs and unrounded trim positions.
    let solo = project.tracks.iter().any(|track| track.solo);
    let mut clips = Vec::new();
    let mut ramped = Vec::new();
    for (ti, track) in project.tracks.iter().enumerate().filter(|(_, t)| {
        (!solo || t.solo)
            && t.visible
            && !t.muted
            && !matches!(t.kind, TrackKind::Caption | TrackKind::Adjustment)
    }) {
        for item in track.items.iter().filter(|item| !item.hidden) {
            let Some((media, src_in, gain, speed)) = item.content.sound() else {
                continue;
            };
            let sr = project.canvas.sample_rate;
            if speed.reverse
                || gain.is_silent()
                || item.end.sample_ceil(sr) <= item.start.sample_ceil(sr)
            {
                continue;
            }
            if matches!(item.content, plastic_core::model::Content::Video { .. })
                && !matches!(
                    project.media.get(media).map(|m| &m.kind),
                    Some(
                        MediaKind::Audio { .. }
                            | MediaKind::Video {
                                has_audio: true,
                                ..
                            }
                    )
                )
            {
                continue;
            }
            let Ok(rate) = speed.constant(&item.id) else {
                ramped.push(item);
                continue;
            };
            let rate = if rate.is_finite() && rate > 0.0 {
                f64::from(rate)
            } else {
                1.0
            };
            clips.push(Clip {
                item,
                track: ti,
                media,
                source_in: src_in.secs(),
                rate,
                gain,
                locked: track.locked,
            });
        }
    }
    (clips, ramped)
}

fn continuous_edges<'a>(clips: &[Clip<'a>]) -> HashSet<(&'a str, Side)> {
    let mut starts = BTreeMap::<_, Vec<_>>::new();
    for clip in clips {
        starts
            .entry((clip.track, clip.item.start))
            .or_default()
            .push(clip);
    }
    let mut edges = HashSet::new();
    for left in clips {
        let Some(right) = starts.get(&(left.track, left.item.end)) else {
            continue;
        };
        for right in right {
            if left.media == right.media
                && left.rate == right.rate
                && left.gain.volume == right.gain.volume
                && left.gain.fade_out.unwrap_or(Time::ZERO) == Time::ZERO
                && right.gain.fade_in.unwrap_or(Time::ZERO) == Time::ZERO
                && (left.source_at(left.item.end.secs()) - right.source_in).abs() <= Time(1).secs()
            {
                edges.extend([
                    (left.item.id.as_str(), Side::Out),
                    (right.item.id.as_str(), Side::In),
                ]);
            }
        }
    }
    edges
}

const WORD_TIMING_SLOP: f64 = 0.04;

fn lexical_words(words: &[SpokenWord]) -> Vec<Token<'_>> {
    phrase_words(words).into_iter().filter(|(word, _)| {
        !(word.text.starts_with('(') && word.text.ends_with(')'))
    }).collect()
}

fn fragment_is_contiguous(clip: &Clip<'_>, from: Time, to: Time, clips: &[Clip<'_>], sample_rate: u32) -> bool {
    let sample = 1.0 / f64::from(sample_rate);
    // A millisecond-authored out point can differ from the adjoining precise
    // in point by a fraction of a millisecond without skipping any speech.
    let source_slop = Time::from_millis(1).secs() / 2.0;
    clips.iter().any(|neighbor| {
        if neighbor.item.id == clip.item.id || neighbor.track != clip.track || neighbor.media != clip.media {
            return false;
        }
        let Some((lo, hi)) = neighbor.source_window(f64::INFINITY) else { return false };
        let near = |a: Time, b: Time, slop: f64| (a - b).secs().abs() <= slop;
        (near(neighbor.item.end, clip.item.start, sample) && near(hi, from, source_slop))
            || (near(clip.item.end, neighbor.item.start, sample) && near(to, lo, source_slop))
    })
}

fn fragment_source_candidate(words: &[SpokenWord], from: f64, to: f64, peak: f64) -> Option<Token<'_>> {
    let words = lexical_words(words);
    if words.iter().any(|(word, _)| word.start >= from - WORD_TIMING_SLOP && word.end <= to + WORD_TIMING_SLOP) {
        return None;
    }
    words.into_iter().find(|(word, _)| word.start <= peak && peak < word.end
        && (word.start < from - WORD_TIMING_SLOP || word.end > to + WORD_TIMING_SLOP))
}

fn fragment_changes_edit(with: &[SpokenWord], without: &[SpokenWord], span: &Range<f64>, offset: f64, source_word: &str) -> bool {
    let with = lexical_words(with);
    let without = lexical_words(without);
    let reads_source = |tokens: &[Token<'_>]| tokens.iter().any(|(_, word)| word == source_word);
    if with.is_empty() || (reads_source(&with) && !reads_source(&without)) {
        return false;
    }

    // Match unchanged words even when other words were inserted on both sides
    // of them. A shifted timestamp for a matched word is not an insertion.
    let mut common = vec![vec![0; without.len() + 1]; with.len() + 1];
    for i in (0..with.len()).rev() {
        for j in (0..without.len()).rev() {
            common[i][j] = if with[i].1 == without[j].1 { 1 + common[i+1][j+1] }
                else { common[i+1][j].max(common[i][j+1]) };
        }
    }
    let covers = |word: &SpokenWord, offset: f64| word.start - offset < span.end && word.end - offset > span.start;
    let mut i = 0;
    let mut j = 0;
    while i < with.len() || j < without.len() {
        if let (Some((a, a_text)), Some((b, b_text))) = (with.get(i), without.get(j))
            && a_text == b_text
        {
            // A stitched onset can decode as the same word. It must move to
            // the far edge of the omitted clip, not just jitter within it.
            if span.contains(&a.start) && a.end > span.end
                && b.start - offset >= span.end - 2.0 * WORD_TIMING_SLOP
                && b.start - offset - a.start >= 2.0 * WORD_TIMING_SLOP - 1e-8
                && (b.end - offset - a.end).abs() <= 2.0 * WORD_TIMING_SLOP
            {
                return true;
            }
            i += 1;
            j += 1;
        } else if i < with.len() && (j == without.len() || common[i+1][j] >= common[i][j+1]) {
            if covers(with[i].0, 0.0) { return true; }
            i += 1;
        } else {
            if covers(without[j].0, offset) { return true; }
            j += 1;
        }
    }
    false
}

fn fragment_masked_by_context(with: &[SpokenWord], without: &[SpokenWord], span: &Range<f64>, offset: f64, source_word: &str) -> bool {
    let with = lexical_words(with);
    let without = lexical_words(without);
    with.iter().map(|(_, text)| text).eq(without.iter().map(|(_, text)| text))
        && !with.iter().any(|(_, text)| text == source_word)
        && with.iter().zip(&without).any(|((a, _), (b, _))| {
            a.start < span.start - WORD_TIMING_SLOP && a.end > span.end + WORD_TIMING_SLOP
                && (a.start - (b.start - offset)).abs() <= WORD_TIMING_SLOP
                && (a.end - (b.end - offset)).abs() <= WORD_TIMING_SLOP
    })
}

pub(crate) fn fragment_findings(project: &Project, dir: &Path, range: Option<&Range<Time>>, no_retakes: bool) -> Vec<crate::inspect::Finding> {
    let model = whisper::model_path();
    let quick = no_retakes || !model.is_file();
    let cached = if quick { source_transcript(dir, project) } else { Vec::new() };
    if quick && cached.is_empty() {
        return Vec::new();
    }
    let clips = clips(project);
    let legacy = crate::legacy_stem_sources_for(project, &["dialogue", "deecho", "compressed"]);
    let mut signals = BTreeMap::new();
    let mut comparison = None;
    let mut findings = Vec::new();
    let context = Time::from_millis(1500);
    for clip in clips.iter().filter(|clip| clip.item.end - clip.item.start < Time::from_millis(450)
        && may_hold_speech(project, clip)
        && range.is_none_or(|range| crate::timeline_scope::overlaps(range, clip.item))) {
        let mut check = || -> Result<bool> {
            let Some(path) = project.media_path(dir, clip.media) else { return Ok(false) };
            let Some((from, to)) = clip.source_window(f64::INFINITY) else { return Ok(false) };
            if fragment_is_contiguous(clip, from, to, &clips, project.canvas.sample_rate) {
                return Ok(false);
            }
            let cached_words = if quick {
                let ids = word_sources(project, &legacy, clip);
                anchored_words(&cached, &ids).filter(|&(_, start, end)| start < to.secs() && end > from.secs())
                    .map(|(word, start, end)| SpokenWord { text: word.text.clone(), start, end }).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if quick && cached_words.is_empty() {
                return Ok(false);
            }
            let signal = signals.entry(path.clone()).or_insert_with(|| {
                signal::SourceSignal::open(path.clone()).map_err(|error| format!("{error:#}"))
            }).as_ref().map_err(|error| anyhow::anyhow!("{error}"))?;
            let Some(peak) = signal.speech_peak(from.secs(), to.secs())? else { return Ok(false) };
            if quick {
                return Ok(fragment_source_candidate(&cached_words, from.secs(), to.secs(), peak).is_some());
            }
            let language = source_language(dir, clip.media, &path);
            let window = ((from - context).max(Time::ZERO), to + context);
            let source = transcription::window_words(dir, &path, &model, &language, [window])?;
            let Some(words) = source.get(&window) else { return Ok(false) };
            let Some((source_word, token)) = fragment_source_candidate(words, from.secs(), to.secs(), peak) else { return Ok(false) };
            let interior = source_word.start < from.secs() - 2.0 * WORD_TIMING_SLOP
                && source_word.end > to.secs() + 2.0 * WORD_TIMING_SLOP;
            let (with_clip, without_clip) = comparison.get_or_insert_with(|| {
                (audio_segments_with_solo(project), project.clone())
            });
            let Some((track, item)) = ops::find(without_clip, &clip.item.id) else { return Ok(false) };
            without_clip.tracks[track].items[item].hidden = true;
            let omitted = audio_segments_with_solo(without_clip);
            without_clip.tracks[track].items[item].hidden = false;

            let sr = project.canvas.sample_rate;
            let first = (clip.item.start - context).max(Time::ZERO).sample_ceil(sr);
            let last = (clip.item.end + context).min(project.duration()).sample_ceil(sr);
            let seconds = (last - first) as f64 / f64::from(sr);
            let (_scratch, audio) = signal::mix_comparison(project, dir, [with_clip, &omitted], first..last)?;
            let half = Time::of_sample(last - first, sr);
            let pair = [(Time::ZERO, half), (half, half + half)];
            let decoded = transcription::window_words(dir, &audio, &model, &language, pair)?;
            let decoded = pair.map(|window| decoded.get(&window).map(Vec::as_slice).unwrap_or_default());
            let offset = first as f64 / f64::from(sr);
            let span = (clip.item.start.secs() - offset)..(clip.item.end.secs() - offset);
            if fragment_changes_edit(decoded[0], decoded[1], &span, seconds, &token) {
                return Ok(true);
            }
            // Whisper can extend a different word across this clip, even when
            // it is absent. Require an independent acoustic cut into the body
            // of the source word before treating that case as a fragment.
            Ok(interior && fragment_masked_by_context(decoded[0], decoded[1], &span, seconds, &token)
                && signal.speech_rises_at(from.secs())?)
        };
        match check() {
            Ok(true) => {
                let (message, fix) = if quick {
                    ("fragment candidate needs full verify; may play part of a word", "Run full verify with a Whisper model to confirm before editing.")
                } else {
                    ("fragment plays part of a word", "Remove it and fill from the neighbours' silence, or use the full word from one take.")
                };
                findings.push(crate::inspect::Finding {
                    severity: "warning",
                    item: Some(clip.item.id.clone()),
                    message: format!("{message} at {:.3}–{:.3}s", clip.item.start.secs(), clip.item.end.secs()),
                    fix: fix.into(),
                });
            }
            Ok(false) => {},
            Err(error) => eprintln!("warning: could not check fragment {}: {error:#}", clip.item.id),
        }
    }
    findings
}

pub struct Scan<'a> {
    project: &'a Project,
    dir: &'a Path,
    clips: Vec<Clip<'a>>,
    readers: BTreeMap<PathBuf, Result<BoundaryReader, String>>,
    signals: BTreeMap<PathBuf, Result<signal::SourceSignal, String>>,
    audio: Option<Vec<AudioSeg>>,
    restoration_check: RestorationCheck,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RestorationCheck { Acoustic, SkipDecode, Decode }

fn reader<'a>(
    project: &Project,
    dir: &Path,
    readers: &'a mut BTreeMap<PathBuf, Result<BoundaryReader, String>>,
    media: &str,
) -> Result<&'a mut BoundaryReader> {
    let path = project
        .media_path(dir, media)
        .with_context(|| format!("no path for {media}"))?;
    readers
        .entry(path.clone())
        .or_insert_with(|| {
            BoundaryReader::open(&path).map_err(|err| format!("{}: {err:#}", path.display()))
        })
        .as_mut()
        .map_err(|err| anyhow::anyhow!("{err}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    In,
    Out,
}

impl Side {
    fn edge(self, item: &Item) -> Time {
        match self {
            Self::In => item.start,
            Self::Out => item.end,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::In => "in",
            Self::Out => "out",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
struct Extension {
    source_time: f64,
    added_seconds: f64,
    #[serde(skip)]
    kind: ExtensionKind,
    #[serde(skip)]
    beyond_cached_word_limit: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    fade: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtensionKind {
    Gap,
    Tail,
    Word,
}

#[derive(Debug, Serialize)]
pub struct Join {
    pub severity: &'static str,
    pub message: &'static str,
    pub item: String,
    pub media: String,
    pub timeline_time: f64,
    pub source_time: f64,
    side: Side,
    fix: Option<Extension>,
    kept_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mid_cut_repair: Option<MidCutRepair>,
    #[serde(skip)]
    advisory: bool,
}

#[derive(Debug, Serialize)]
struct MidCutRepair {
    action: MidCutAction,
    reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_from: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_to: Option<f64>,
    #[serde(skip)]
    neighbor: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum MidCutAction { Keep, TrimHead, RestoreHead, TrimTail }

#[derive(Serialize)]
pub struct Applied {
    item: String,
    side: Side,
    timeline_time: f64,
    source_time: f64,
    added_seconds: f64,
    restored_seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    trimmed_head: Option<TrimmedHead>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mid_cut_action: Option<MidCutAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_from: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_to: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ripple_seconds: Option<f64>,
}

#[derive(Serialize)]
struct TrimmedHead {
    item: String,
    source_from: f64,
    source_to: f64,
    seconds: f64,
    peak_block_dbfs: f64,
    silence_limit_dbfs: f64,
}

#[derive(Serialize)]
pub struct Healed {
    item: String,
    joined_item: String,
    timeline_time: f64,
    #[serde(flatten)]
    restored: ripple::Restored,
    words: Vec<crate::Heard>,
    edges: Vec<String>,
}

#[derive(Serialize)]
pub struct Faded {
    #[serde(flatten)]
    edge: Applied,
    fade_seconds: f64,
}

#[derive(Serialize)]
pub struct Report {
    pub joins: Vec<Join>,
    pub join_check_errors: BTreeMap<String, String>,
}

impl Report {
    pub fn warn(&self) {
        for join in &self.joins {
            eprintln!(
                "warning: {} at {:.3}s ({} {:?})",
                join.message, join.timeline_time, join.item, join.side
            );
        }
        for (media, error) in &self.join_check_errors {
            eprintln!("warning: could not check audio joins for {media}: {error}");
        }
    }
}

impl<'a> Scan<'a> {
    pub fn new(project: &'a Project, dir: &'a Path) -> Self {
        Self {
            project,
            dir,
            clips: clips(project),
            readers: BTreeMap::new(),
            signals: BTreeMap::new(),
            audio: None,
            restoration_check: RestorationCheck::Acoustic,
        }
    }

    pub fn confirm_restorations(mut self, enabled: bool) -> Self {
        self.restoration_check = if enabled { RestorationCheck::Decode } else { RestorationCheck::SkipDecode };
        self
    }

    pub fn report_in(&mut self, range: Option<Range<f64>>) -> Report {
        let words = source_transcript(self.dir, self.project);
        let guard = RestoreGuard::new(self.project, &self.clips, &words);
        let mut joins = Vec::new();
        let mut errors = BTreeMap::new();
        let model = whisper::model_path();
        let use_evidence = self.restoration_check != RestorationCheck::Acoustic && !words.is_empty() && model.is_file();
        let mut proposals: BTreeMap<&str, Vec<RestorationProbe>> = BTreeMap::new();
        let mut mid_cuts = Vec::new();
        let continuous = continuous_edges(&self.clips);
        let crossfades = self.check_crossfades(range.as_ref(), &mut errors);
        for clip in &self.clips {
            if errors.contains_key(clip.media) {
                continue;
            }
            let check = (|| -> Result<()> {
                for (side, time) in [(Side::In, clip.item.start), (Side::Out, clip.item.end)] {
                    let timeline_time = time.secs();
                    if range.as_ref().is_some_and(|range| !range.contains(&timeline_time))
                        || continuous.contains(&(clip.item.id.as_str(), side))
                    {
                        continue;
                    }
                    let source = clip.source_at(timeline_time);
                    let (edge, silence_db, measured) = match crossfades.get(&(clip.item.id.as_str(), side)) {
                        Some(&artifact) => (signal::EdgeSignal { mid_speech: artifact, ..Default::default() }, DEFAULT_SILENCE_DB, false),
                        None => {
                            let path = self.project.media_path(self.dir, clip.media).context("source file is missing")?;
                            let signal = self.signals.entry(path.clone()).or_insert_with(|| {
                                signal::SourceSignal::open(path).map_err(|error| format!("{error:#}"))
                            }).as_ref().map_err(|error| anyhow::anyhow!("{error}"))?;
                            let edge = signal.edge(source, side == Side::Out)?;
                            (edge, signal.silence_db(), signal.has_measured_floor())
                        }
                    };
                    let signal::EdgeSignal { mid_speech, continuation, continuation_dip, mid_cut: mid_cut_bounds, bounded_valley } = edge;
                    let speech = may_hold_speech(self.project, clip);
                    if speech && side == Side::In && self.restoration_check != RestorationCheck::Acoustic
                        && let Some(bounds) = mid_cut_bounds
                        && (bounded_valley || (!mid_speech && continuation.is_none())
                            || (model.is_file() && (bounds.before.is_some() || bounds.after.is_some())))
                    {
                        let reason = if bounded_valley {
                            "the in-point sits in a quiet gap between discarded audio and this clip's speech"
                        } else if self.restoration_check == RestorationCheck::SkipDecode {
                            "run verify without --no-retakes to compare the short transcripts"
                        } else if !model.is_file() {
                            "the local Whisper model is unavailable"
                        } else if bounds.before.is_none() && bounds.after.is_none() {
                            "no quiet point was found within 0.5 seconds of the in-point"
                        } else {
                            "the short transcripts did not confirm a repeated or clipped first word"
                        };
                        if self.restoration_check == RestorationCheck::Decode && model.is_file()
                            && let Some(probe) = MidCutProbe::new(self.project, joins.len(), clip, &self.clips, side, source, bounds, bounded_valley)
                        {
                            mid_cuts.push(probe);
                        }
                        joins.push(Join {
                            severity: "warning", message: "mid-speech in-point (IN_MID)",
                            item: clip.item.id.clone(), media: clip.media.to_owned(), timeline_time,
                            source_time: source, side, fix: None, kept_reason: Some(reason.into()),
                            mid_cut_repair: Some(MidCutRepair { action: MidCutAction::Keep, reason: reason.into(),
                                source_from: None, source_to: None, neighbor: None }),
                            advisory: true,
                        });
                        continue;
                    }
                    let tail_probe = if speech && side == Side::Out && self.restoration_check == RestorationCheck::Decode
                        && model.is_file()
                    {
                        mid_cut_bounds.and_then(|bounds| MidCutProbe::new(self.project, joins.len(), clip, &self.clips, side, source, bounds, false))
                            .filter(|probe| probe.trimmed.is_some() && probe.neighbor.is_some())
                    } else { None };
                    let legacy_detected = mid_speech || continuation.is_some();
                    if !legacy_detected && tail_probe.is_none() {
                        continue;
                    }
                    let ids = word_sources(self.project, &guard.legacy, clip);
                    let needs_evidence = speech && use_evidence && measured && anchored_words(&words, &ids).next().is_some();
                    let stop = word_limit(&words, &ids, side, source);
                    let edge = word_edge(&words, &ids, side, source);
                    let word = stop_at_word(side, edge, stop);
                    let near_word = edge != source || anchored_words(&words, &ids).any(|(_, start, end)| match side {
                        Side::Out => (0.0..=WORD_TIMING_SLOP).contains(&(source - end)),
                        Side::In => (0.0..=WORD_TIMING_SLOP).contains(&(start - source)),
                    });
                    let dip = continuation_dip.filter(|_| side == Side::Out);
                    let verify_dip = dip.is_some();
                    if !legacy_detected || (needs_evidence && !near_word && !mid_speech && !verify_dip) {
                        if let Some(probe) = tail_probe {
                            mid_cuts.push(probe);
                            joins.push(Join {
                                severity: "warning", message: "mid-speech cut-out", item: clip.item.id.clone(),
                                media: clip.media.to_owned(), timeline_time, source_time: source, side,
                                fix: None, kept_reason: Some("the short transcripts did not confirm a repeated last word".into()),
                                mid_cut_repair: None, advisory: true,
                            });
                        }
                        continue;
                    }
                    let bounded_tail = continuation.filter(|&to| needs_evidence || match side {
                        Side::In => to <= word,
                        Side::Out => to >= word,
                    });
                    let suggested = if let Some(to) = bounded_tail {
                        suggest_tail(self.project, clip, side, source, stop_at_word(side, to, stop))
                    } else {
                        let read = reader(self.project, self.dir, &mut self.readers, clip.media)?;
                        suggest(self.project, &self.clips, clip, side, source, (read, silence_db), (word, stop))?
                    };
                    let same_take = if needs_evidence && side == Side::Out
                        && suggested.as_ref().is_err_and(|reason| reason.contains("retake boundary"))
                    {
                        bounded_tail.and_then(|to| same_take_tail(
                            self.project, &self.clips, clip, source, to, word,
                        ))
                    } else { None };
                    let suggested = match &same_take {
                        Some((fix, _)) => Ok(*fix),
                        None => suggested,
                    };
                    let suggested = suggested.and_then(|fix| {
                        guard.block_extension(clip, side, source, fix.source_time, false).map_or(Ok(fix), Err)
                    });
                    // A word that stops the gap search is only worth reporting when restoring it
                    // would be safe; a restoration that repeats words is the stronger reason.
                    let suggested = suggested.map_err(|reason| if reason == ADJACENT_WORD {
                        adjacent_word_far_edge(&words, &ids, side, stop)
                            .and_then(|far| guard.block_extension(clip, side, source, far, false))
                            .unwrap_or(reason)
                    } else { reason });
                    let (mut fix, mut kept_reason) = match suggested {
                        Ok(fix) => (Some(fix), None),
                        Err(reason) => (None, Some(reason.to_owned())),
                    };
                    let advisory = needs_evidence || verify_dip;
                    if verify_dip && fix.is_some() && (!speech || self.restoration_check != RestorationCheck::Decode || !model.is_file()) {
                        fix = None;
                        kept_reason = Some("a quiet dip separates the suspected tail; no word was confirmed beyond it".into());
                    }
                    if needs_evidence && !near_word && fix.take().is_some() {
                        kept_reason = Some("no source word crosses this cut; review the speech by ear".into());
                    }
                    if needs_evidence && let Some(candidate) = &fix {
                        if self.restoration_check == RestorationCheck::SkipDecode {
                            fix = None;
                            kept_reason = Some("run verify without --no-retakes to confirm a clipped word".into());
                        } else {
                            let normal = if same_take.is_some() { None } else {
                                restoration_windows(clip, side, source, candidate.source_time)
                            };
                            let tail = side == Side::Out && candidate.kind == ExtensionKind::Tail;
                            let expected = if tail {
                                anchored_words(&words, &ids)
                                    .find(|(_, start, end)| *start < source && source < *end)
                                    .map(|(word, _, _)| word_token(&word.text))
                            } else { None };
                            let padded = if tail && same_take.is_none() {
                                padded_tail_windows(source, candidate.source_time)
                            } else { None };
                            // A short clip can borrow context from material the edit
                            // removed. Do not let it identify a different edge word.
                            let borrowed = padded.is_some_and(|pair| pair[0].0.secs() + Time(1).secs() < clip.source_in);
                            let padded = padded.filter(|_| !borrowed || expected.is_some());
                            let padded_word = if borrowed { expected.clone() } else { None };
                            let anchored = if tail {
                                let alternative = same_take.or_else(|| {
                                    // A stale next-word timestamp can fall inside this
                                    // acoustic tail. Cross it only if the longer padded
                                    // audio confirms the cached edge word without adding
                                    // speech after it.
                                    let to = bounded_tail.filter(|to| *to > candidate.source_time + Time(1).secs())?;
                                    let mut fix = suggest_tail(self.project, clip, side, source, to).ok()?;
                                    if guard.block_extension(clip, side, source, to, false).is_some() {
                                        return None;
                                    }
                                    fix.beyond_cached_word_limit = true;
                                    Some((fix, to))
                                });
                                expected.zip(alternative).and_then(|(word, (fix, to))| {
                                    Some(AnchoredTailProbe {
                                        words: padded_tail_windows(source, to)?, fix, word, same_take: same_take.is_some(),
                                    })
                                })
                            } else { None };
                            proposals.entry(clip.media).or_default().push(RestorationProbe {
                                index: joins.len(), normal, padded, padded_word, anchored, dip,
                            });
                        }
                    }
                    if speech && verify_dip && self.restoration_check == RestorationCheck::Decode
                        && !needs_evidence && model.is_file()
                        && let Some(candidate) = &fix
                    {
                        if let Some(padded) = restoration_windows(clip, side, source, candidate.source_time) {
                            proposals.entry(clip.media).or_default().push(RestorationProbe {
                                index: joins.len(), normal: None, padded: Some(padded), padded_word: None,
                                anchored: None, dip,
                            });
                        } else {
                            fix = None;
                            kept_reason = Some(NO_WORD_EVIDENCE.into());
                        }
                    }
                    joins.push(Join {
                        severity: "warning",
                        message: match (continuation, side) {
                            (Some(_), Side::Out) => "speech tail continues past cut-out",
                            (Some(_), Side::In) => "speech onset begins before cut-in",
                            (None, _) => "mid-speech join",
                        },
                        item: clip.item.id.clone(),
                        media: clip.media.to_owned(),
                        timeline_time,
                        source_time: source,
                        side,
                        fix,
                        kept_reason,
                        mid_cut_repair: None,
                        advisory,
                    });
                    mid_cuts.extend(tail_probe);
                }
                Ok(())
            })();
            if let Err(err) = check {
                errors.insert(clip.media.to_owned(), format!("{err:#}"));
            }
        }
        for (media, checks) in proposals {
            let decode = |windows: BTreeSet<SourceWindow>, padded| -> Result<_> {
                if windows.is_empty() {
                    return Ok(BTreeMap::new());
                }
                let path = self.project.media_path(self.dir, media).context("source file is missing")?;
                let language = source_language(self.dir, media, &path);
                if padded {
                    transcription::padded_window_words(self.dir, &path, &model, &language, windows)
                } else {
                    transcription::window_words(self.dir, &path, &model, &language, windows)
                }
            };
            let decoded = decode(checks.iter().filter_map(|probe| probe.normal).flatten().collect(), false);
            let first: Vec<_> = checks.iter().map(|probe| {
                decoded_pair(&decoded, probe.normal).map_or(Err(NO_WORD_EVIDENCE), |(before, after)| {
                    restoration_evidence(&joins[probe.index], before, after, probe.dip)
                })
            }).collect();
            let padded = decode(checks.iter().zip(&first)
                .filter(|(_, proof)| proof.is_err_and(|reason| reason != REPEATED_RESTORATION))
                .flat_map(|(probe, _)| probe.padded.into_iter().chain(probe.anchored.as_ref().map(|p| p.words)))
                .flatten().collect(), true);
            for (probe, mut evidence) in checks.into_iter().zip(first) {
                let join = &mut joins[probe.index];
                if evidence.is_err_and(|reason| reason != REPEATED_RESTORATION)
                    && let Some((before, after)) = decoded_pair(&padded, probe.padded)
                {
                    evidence = padded_tail_evidence(join.source_time, before, after, probe.padded_word.as_deref(), false, probe.dip);
                }
                if evidence.is_err_and(|reason| reason != REPEATED_RESTORATION)
                    && let Some(anchor) = probe.anchored
                    && let Some((before, after)) = decoded_pair(&padded, Some(anchor.words))
                {
                    evidence = padded_tail_evidence(join.source_time, before, after, Some(&anchor.word), anchor.same_take, probe.dip);
                    if evidence.is_ok() {
                        join.fix = Some(anchor.fix);
                    }
                }
                match evidence {
                    Ok(()) => join.advisory = false,
                    Err(reason) => {
                        join.fix = None;
                        join.kept_reason = Some(reason.to_owned());
                    }
                }
            }
            if let Err(error) = decoded {
                errors.insert(media.to_owned(), format!("confirm speech restorations: {error:#}"));
            }
            if let Err(error) = padded {
                errors.insert(media.to_owned(), format!("confirm padded speech restorations: {error:#}"));
            }
        }
        confirm_mid_cut_actions(self.dir, &guard, &model, mid_cuts, &mut joins, &mut errors);
        joins.sort_by(|a, b| {
            a.timeline_time
                .total_cmp(&b.timeline_time)
                .then(a.item.cmp(&b.item))
        });
        Report {
            joins,
            join_check_errors: errors,
        }
    }

    fn check_crossfades(
        &self,
        range: Option<&Range<f64>>,
        errors: &mut BTreeMap<String, String>,
    ) -> HashMap<(&'a str, Side), bool> {
        let mut checks = HashMap::new();
        let margin = Time::from_millis(20).sample_ceil(self.project.canvas.sample_rate);
        let blends = audio_crossfades_with_solo(self.project);
        if blends.is_empty() {
            return checks;
        }
        let audio = audio_segments_with_solo(self.project);
        let mut mix_overloads = BTreeMap::new();
        for blend in blends {
            if range.is_some_and(|r| !r.contains(&blend.at.secs())) {
                continue;
            }
            let media = blend.segments[0].media.clone();
            let first = blend.samples.start.saturating_sub(margin);
            let last = blend.samples.end + margin;
            let check = (|| -> Result<bool> {
                let fade = (blend.samples.start - first) as usize..(blend.samples.end - first) as usize;
                let pcm = signal::mix(self.project, self.dir, Vec::from(blend.segments), first..last)?;
                if signal::splice_artifact(&pcm, fade.clone()) {
                    return Ok(true);
                }
                let sr = self.project.canvas.sample_rate;
                let tail_end = |seg: &AudioSeg| seg.dst_end.saturating_add(plastic_media::audio::tail_samples(&seg.fx, sr));
                if audio.iter().filter(|seg| seg.dst_start < blend.samples.end
                    && tail_end(seg) > blend.samples.start).take(3).count() < 3
                {
                    return Ok(false);
                }
                let key = (blend.samples.start, blend.samples.end);
                if let Some(&overload) = mix_overloads.get(&key) {
                    return Ok(overload);
                }
                let segments = audio.iter().filter(|seg| seg.dst_start < last && tail_end(seg) > first)
                    .cloned().collect();
                let pcm = signal::mix(self.project, self.dir, segments, first..last)?;
                let overload = signal::splice_overload(&pcm, fade);
                mix_overloads.insert(key, overload);
                Ok(overload)
            })();
            match check {
                Ok(artifact) => {
                    checks.insert((blend.left, Side::Out), artifact);
                    checks.insert((blend.right, Side::In), artifact);
                }
                Err(error) => {
                    errors.insert(media, format!("could not measure the rendered crossfade: {error:#}"));
                }
            }
        }
        checks
    }

    pub fn snap_energy(
        &mut self,
        at: f64,
        bounds: (f64, f64),
        into_cut: IntoCut,
    ) -> Result<Option<(f64, f64)>> {
        const RADIUS: f64 = 0.040;
        let lo = bounds.0.max(at - RADIUS).max(0.0);
        let hi = bounds.1.min(at + RADIUS).min(self.project.duration().secs());
        let audio = self.audio.get_or_insert_with(|| audio_clips_with_solo(self.project));
        let sr_u32 = self.project.canvas.sample_rate;
        let sr = f64::from(sr_u32);
        let segments = audio.iter().filter(|seg|
            seg.dst_start as f64 / sr <= hi
                && seg.dst_end.saturating_add(plastic_media::audio::tail_samples(&seg.fx, sr_u32)) as f64 / sr >= lo)
            .cloned().collect();
        signal::energy_dip(self.project, self.dir, segments, at, lo, hi, into_cut)
    }

    /// A quiet snap guarantees half a gap in source time for each clip at the edge.
    pub fn quiet_handle(&self, at: f64) -> f64 {
        self.clips.iter()
            .filter(|clip| clip.item.start.secs() <= at && at <= clip.item.end.secs())
            .map(|clip| MIN_GAP / (2.0 * clip.rate))
            .fold(MIN_GAP / 2.0, f64::min)
    }

    /// Find a shared quiet position for every audible recording the ripple will split.
    /// A clip outside the search position imposes no constraint.
    pub fn snap(&mut self, at: f64, lo: f64, hi: f64, silence_db: f32) -> Result<Option<f64>> {
        let half_gap = MIN_GAP / 2.0;
        let lo = lo.max(at - SNAP_RADIUS).max(half_gap);
        let hi = hi
            .min(at + SNAP_RADIUS)
            .min(self.project.duration().secs() - half_gap);
        if lo > hi {
            return Ok(None);
        }
        let mut possible = vec![(lo, hi)];
        for clip in &self.clips {
            let start = clip.item.start.secs();
            let end = clip.item.end.secs();
            if start - half_gap > hi || end + half_gap < lo {
                continue;
            }
            let mut allowed = vec![(lo, start - half_gap)];
            if lo.max(start) <= hi.min(end) {
                let from = clip.source_at(lo.max(start));
                let to = clip.source_at(hi.min(end));
                let read = reader(self.project, self.dir, &mut self.readers, clip.media)?;
                allowed.extend(
                    read.between(from, to)?
                        .clean_positions(from, to, silence_db)
                        .into_iter()
                        .map(|(a, b)| {
                            (clip.timeline_at(a).max(start), clip.timeline_at(b).min(end))
                        }),
                );
            }
            allowed.push((end + half_gap, hi));
            possible = possible
                .into_iter()
                .flat_map(|(a, b)| {
                    allowed
                        .iter()
                        .map(move |&(c, d)| (a.max(c), b.min(d)))
                        .filter(|(a, b)| a <= b)
                })
                .collect();
            if possible.is_empty() {
                return Ok(None);
            }
        }
        Ok(nearest(at, &possible))
    }

    pub(crate) fn retake_start(&mut self, take: &JoinRetake, silence_db: f32) -> Result<Option<Time>> {
        let start = self.clips.iter().find(|clip| clip.item.id == take.item)
            .context("earlier take has no audible clip")?.item.start;
        if take.first_bounds.0 <= start.secs() && take.cut_from_hint <= start.secs() + 0.1 {
            // The whole clip is the earlier take. Keep the previous edit point.
            return Ok(Some(start));
        }
        self.snap(take.cut_from_hint, take.first_bounds.0.max(start.secs()), take.first_bounds.1, silence_db)
            .map(|at| at.and_then(Time::try_from_secs))
    }

    pub(crate) fn retake_overlaps_other_audio(&self, take: &JoinRetake, from: Time, to: Time) -> bool {
        let earlier = self.clips.iter().find(|clip| clip.item.id == take.item);
        self.clips.iter().any(|clip| {
            clip.item.start < to && from < clip.item.end && !earlier.is_some_and(|earlier| {
                // A linked or duplicate copy of the same recording shares the same source clock.
                clip.media == earlier.media && clip.rate == earlier.rate
                    && (clip.source_at(from.secs()) - earlier.source_at(from.secs())).abs() <= Time(1).secs()
            })
        })
    }

    pub(crate) fn skipped_take(&mut self, take: &JoinRetake, silence_db: f32) -> Result<Option<SourceWindow>> {
        let read = reader(self.project, self.dir, &mut self.readers, &take.last.media)?;
        let find = |read: &mut BoundaryReader, at: f64, lo: f64, hi: f64| -> Result<Option<Time>> {
            let lo = lo.max(at - SNAP_RADIUS);
            let hi = hi.min(at + SNAP_RADIUS);
            if lo > hi {
                return Ok(None);
            }
            Ok(nearest(at, &read.between(lo, hi)?.clean_positions(lo, hi, silence_db))
                .and_then(Time::try_from_secs))
        };
        let (lo, hi) = take.last_bounds;
        let Some(from) = find(read, take.last.source_from, lo, take.last.source_from)? else {
            return Ok(None);
        };
        let Some(to) = find(read, take.last.source_to, take.last.source_to, hi)? else {
            return Ok(None);
        };
        Ok((from < to).then_some((from, to)))
    }
}

/// Replace only the matched suffix of the earlier clip with its later source
/// take. Use ordinary ripple edits for duration changes, at the existing join.
pub(crate) fn replace_retake(
    project: &mut Project, take: &JoinRetake, from: Time, to: Time, (src_in, src_out): SourceWindow,
) -> Result<()> {
    use anyhow::ensure;
    use plastic_core::model::Content;
    use plastic_core::ops::Op;

    let track = &project.tracks[take.track];
    let old = track.items.iter().find(|item| {
        item.start <= from && item.end == to &&
            item.content.sound().is_some_and(|(id, _, _, _)| id == take.earlier.media)
    }).context("a different cut changed the earlier take")?;
    ensure!(!track.locked, "the take's track is locked");
    let id = old.id.clone();
    let video = matches!(&old.content, Content::Video { .. });
    if let Content::Video { look, .. } = &old.content {
        ensure!(look.matte.is_none() && (from == old.start
            || (look.keyframes.is_empty() && look.transition_in.is_none() && look.transition_out.is_none())),
            "the replacement would split an animated clip or change a matte");
    }
    let parallel = project.tracks.iter().flat_map(|t| &t.items).any(|item| {
        item.id != id && item.start < to && from < item.end && !item.hidden
            && ((!video && matches!(item.content, Content::Video { .. }))
                || item.content.sound().is_some_and(|(_, _, gain, _)| !gain.is_silent()))
    });
    ensure!(!parallel, "the replacement would change the sync of overlapping media");
    ensure!(!project.tracks.iter().flat_map(|t| &t.items).any(|item| {
        item.bound_matte().is_some_and(|(binding, _)| binding.clip == id)
    }), "the replacement would change a bound matte");
    ensure!(old.content.media_sources().all(|media| src_out.secs() <= media_end(project, media)),
        "the replacement exceeds a linked source's duration");

    let span = Time::try_from_secs((src_out - src_in).secs() / take.left_rate)
        .context("invalid replacement duration")?;
    ensure!(span >= Time::of_frame(1, project.canvas.fps), "the replacement is shorter than one frame");
    let end = from + span;
    let mut next = project.clone();
    if end > to {
        let extra = end - to;
        let old_out = ripple::source_out(old).context("the earlier take has no source range")?;
        ripple::insert(&mut next, &id, Side::Out, old_out + extra.secs() * take.left_rate, extra)?;
    } else if end < to {
        delete_ranges(&mut next, vec![(end, to)])?;
    }
    let (ti, ii) = ops::find(&next, &id).context("earlier take disappeared")?;
    let id = if next.tracks[ti].items[ii].start == from {
        id
    } else {
        ops::apply(&mut next, &Op::Split { item: id.clone(), at: from })?
            .context("could not split before the earlier take")?
    };
    let (ti, ii) = ops::find(&next, &id).context("replacement clip disappeared")?;
    let item = &mut next.tracks[ti].items[ii];
    let (new_in, speed) = match &mut item.content {
        Content::Audio { src_in, speed, .. } | Content::Video { src_in, speed, .. } => (src_in, speed),
        _ => bail!("replacement clip has no source"),
    };
    *new_in = src_in;
    speed.source_end = Some(src_out);
    provenance::record_replacement(&mut next.tracks[ti].items, &id, &take.words);
    *project = next;
    Ok(())
}

fn nearest(at: f64, ranges: &[(f64, f64)]) -> Option<f64> {
    ranges
        .iter()
        .filter(|(a, b)| a <= b)
        .map(|&(a, b)| at.clamp(a, b))
        .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
}

fn media_end(project: &Project, id: &str) -> f64 {
    match project.media.get(id).map(|m| &m.kind) {
        Some(MediaKind::Audio { duration } | MediaKind::Video { duration, .. }) => duration.secs(),
        _ => f64::INFINITY,
    }
}

fn source_transcript(dir: &Path, project: &Project) -> Vec<crate::Heard> {
    let mut words = crate::read_transcript(dir).unwrap_or_default();
    if !words.is_empty() {
        plastic_core::history::recover_legacy_stem_links(dir, project, &mut words);
    }
    words
}

fn word_sources<'a>(
    project: &'a Project,
    legacy: &BTreeMap<&'a str, &'a str>,
    clip: &Clip<'a>,
) -> Vec<&'a str> {
    // Only source-anchored words are usable past a trim. Use the same stem/override
    // links as caption projection, including a picture cut on the same source clock.
    let mut ids = vec![clip.media];
    ids.extend(legacy.get(clip.media).copied());
    ids.extend(clip.item.content.media());
    ids.extend(
        project
            .tracks
            .iter()
            .flat_map(|t| &t.items)
            .filter_map(|item| {
                let plastic_core::model::Content::Video {
                    media,
                    src_in,
                    speed,
                    ..
                } = &item.content
                else {
                    return None;
                };
                ((item.start == clip.item.start || item.end == clip.item.end)
                    && !speed.reverse
                    && speed.constant(&item.id).is_ok_and(|rate| f64::from(rate) == clip.rate)
                    && (src_in.secs() - clip.source_at(item.start.secs())).abs() < 1e-8)
                    .then_some(media.as_str())
            }),
    );
    ids
}

fn anchored_words<'a>(
    words: &'a [crate::Heard],
    ids: &[&str],
) -> impl Iterator<Item = (&'a crate::Heard, f64, f64)> {
    words.iter().filter_map(|word| {
        let (start, end) = word.src?;
        (word.media.as_deref().is_some_and(|id| ids.contains(&id))
            || word.aligned.iter().any(|id| ids.contains(&id.as_str())))
        .then_some((word, start, end))
    })
}

fn word_edge(words: &[crate::Heard], ids: &[&str], side: Side, at: f64) -> f64 {
    anchored_words(words, ids)
        .filter(|&(_, start, end)| start < at && at < end)
        .map(|(_, start, end)| if side == Side::In { start } else { end })
        .max_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
        .unwrap_or(at)
}

fn word_limit(words: &[crate::Heard], ids: &[&str], side: Side, at: f64) -> f64 {
    let tick = Time(1).secs();
    match side {
        Side::Out => anchored_words(words, ids).map(|(_, start, _)| start)
            .filter(|&start| start >= at - tick).fold(f64::INFINITY, f64::min).max(at),
        Side::In => anchored_words(words, ids).map(|(_, _, end)| end)
            .filter(|&end| end <= at + tick).fold(f64::NEG_INFINITY, f64::max).min(at),
    }
}

struct MidCutProbe<'a, 'p> {
    index: usize,
    clip: &'a Clip<'p>,
    current: SourceWindow,
    trimmed: Option<SourceWindow>,
    restored: Option<SourceWindow>,
    gap_context: Option<SourceWindow>,
    neighbor: Option<(&'p Item, &'p str, SourceWindow)>,
}

impl<'a, 'p> MidCutProbe<'a, 'p> {
    #[allow(clippy::too_many_arguments)]
    fn new(project: &Project, index: usize, clip: &'a Clip<'p>, clips: &[Clip<'p>], side: Side, at: f64, bounds: signal::MidCutBounds, bounded_valley: bool) -> Option<Self> {
        let at = Time::try_from_secs(at)?;
        let context = Time::from_millis(1600);
        let (start, end) = clip.source_window(f64::INFINITY)?;
        let before = bounds.before.and_then(Time::try_from_secs);
        let after = bounds.after.and_then(Time::try_from_secs);
        let (current, trimmed, restored) = match side {
            Side::In => {
                let end = end.min(at + context);
                ((at, end), after.filter(|&to| at < to && to < end).map(|to| (to, end)),
                    before.filter(|&from| from < at).map(|from| (from, end)))
            }
            Side::Out => {
                let start = start.max(at - context);
                ((start, at), before.filter(|&to| start < to && to < at).map(|to| (start, to)),
                    after.filter(|&end| at < end).map(|end| (start, end)))
            }
        };
        let neighbor_edge = if side == Side::In { Side::Out } else { Side::In };
        let mut adjacent = clips.iter().filter(|other| other.track == clip.track
            && neighbor_edge.edge(other.item) == side.edge(clip.item)
            && may_hold_speech(project, other));
        let neighbor = adjacent.next().filter(|_| adjacent.next().is_none()).and_then(|other| {
            let (start, end) = other.source_window(f64::INFINITY)?;
            let window = match side {
                Side::In => (start.max(end - context), end),
                Side::Out => (start, end.min(start + context)),
            };
            Some((other.item, other.media, window))
        });
        let gap_context = (bounded_valley && at > Time::ZERO)
            .then_some(((at - context).max(Time::ZERO), end.min(at + Time::from_millis(2000))));
        (current.0 < current.1 && (trimmed.is_some() || restored.is_some() || gap_context.is_some()))
            .then_some(Self { index, clip, current, trimmed, restored, gap_context, neighbor })
    }
}

fn confirm_mid_cut_actions(
    dir: &Path, guard: &RestoreGuard<'_, '_>, model: &Path, probes: Vec<MidCutProbe<'_, '_>>,
    joins: &mut [Join], errors: &mut BTreeMap<String, String>,
) {
    let mut requested = BTreeMap::<&str, BTreeSet<SourceWindow>>::new();
    for probe in &probes {
        requested.entry(probe.clip.media).or_default()
            .extend([Some(probe.current), probe.trimmed, probe.restored, probe.gap_context].into_iter().flatten());
        if let Some((_, media, window)) = probe.neighbor {
            requested.entry(media).or_default().insert(window);
        }
    }
    let mut decoded = BTreeMap::new();
    for (media, windows) in requested {
        let read = guard.project.media_path(dir, media).context("source file is missing").and_then(|path| {
            let language = source_language(dir, media, &path);
            transcription::padded_window_words(dir, &path, model, &language, windows)
        });
        match read {
            Ok(words) => { decoded.insert(media, words); }
            Err(error) => { errors.insert(media.to_owned(), format!("confirm mid-speech edge: {error:#}")); }
        }
    }
    let read = |media, window| decoded.get(media)?.get(&window).map(Vec::as_slice);
    for probe in probes {
        let join = &mut joins[probe.index];
        let media = probe.clip.media;
        let Some(current) = read(media, probe.current) else {
            if join.side == Side::In && probe.gap_context.is_none() {
                join.keep_mid_cut("the short source windows could not be decoded");
            }
            continue;
        };
        let neighbor = probe.neighbor.and_then(|(_, id, window)| {
            let words = lexical_words(read(id, window)?);
            match join.side {
                Side::In => words.last().filter(|(word, _)| word.end >= window.1.secs() - 0.35),
                Side::Out => words.first().filter(|(word, _)| word.start <= window.0.secs() + 0.35),
            }
                .map(|(_, token)| token.clone())
        });
        let restored = probe.restored.and_then(|window| read(media, window).map(|words| (window.0.secs(), words)));
        let trimmed = probe.trimmed.and_then(|window| read(media, window).map(|words| {
            (if join.side == Side::In { window.0.secs() } else { window.1.secs() }, words)
        }));
        let at = join.source_time;
        if let (Some(neighbor), Some((to, trimmed))) = (neighbor.as_deref(), trimmed)
            && repeated_edge(join.side, current, trimmed, restored.map(|(_, words)| words), neighbor, at, to)
        {
            let action = if join.side == Side::In { MidCutAction::TrimHead } else { MidCutAction::TrimTail };
            join.fix = None;
            join.advisory = true;
            join.plan_mid_cut(action, at, to, "trimming to quiet removes a fragment that repeats a neighboring word",
                probe.neighbor.map(|(item, _, _)| item.id.as_str()));
            continue;
        }
        if join.side == Side::In && let Some((from, restored)) = restored
            && restoration_evidence(join, current, restored, None).is_ok()
        {
            let old = lexical_words(current);
            let new = lexical_words(restored);
            if old.len() >= 2 && new[0].1.len() > old[0].1.len()
                && neighbor.as_deref() != Some(new[0].1.as_str())
            {
                let suggested = suggest_tail(guard.project, probe.clip, Side::In, at, from)
                    .and_then(|fix| guard.block_extension(probe.clip, Side::In, at, from, true).map_or(Ok(fix), Err));
                match suggested {
                    Ok(mut fix) => {
                        fix.beyond_cached_word_limit = true;
                        join.fix = Some(fix);
                        join.plan_mid_cut(MidCutAction::RestoreHead, from, at,
                            "restoring to the sound onset completes the first word without changing the rest", None);
                    }
                    Err(reason) => join.keep_mid_cut(reason),
                }
                continue;
            }
        }
        if let Some(context) = probe.gap_context.and_then(|window| read(media, window))
            && word_gap(at, current, context)
        {
            join.keep_mid_cut("the in-point sits in the gap between a discarded word and this clip's first word");
        }
    }
}

fn word_gap(at: f64, current: &[SpokenWord], context: &[SpokenWord]) -> bool {
    let current = lexical_words(current);
    let context = lexical_words(context);
    let count = current.len().min(2);
    count > 0 && current[0].0.start <= at + 0.35 && context.windows(count + 1).any(|pair| {
        let (previous, token) = &pair[0];
        previous.start < at && previous.start >= at - 0.65 && *token != current[0].1
            && pair[1..].iter().zip(&current).all(|(a, b)| a.1 == b.1)
    })
}

fn repeated_edge(
    side: Side, current: &[SpokenWord], trimmed: &[SpokenWord], restored: Option<&[SpokenWord]>,
    neighbor: &str, at: f64, to: f64,
) -> bool {
    fn edge_first(side: Side, words: &[SpokenWord]) -> Vec<Token<'_>> {
        let mut tokens = lexical_words(words);
        if side == Side::Out { tokens.reverse(); }
        tokens
    }
    let current = edge_first(side, current);
    let trimmed = edge_first(side, trimmed);
    if trimmed.is_empty() || neighbor.chars().count() < 3 {
        return false;
    }
    let same = |a: &[Token<'_>], b: &[Token<'_>]| a.iter().map(|(_, token)| token).eq(b.iter().map(|(_, token)| token));
    let matches_neighbor = |(word, token): &Token<'_>| {
        token == neighbor && match side {
            Side::In => word.start < to && word.end <= to + WORD_TIMING_SLOP,
            Side::Out => to < word.end && to - WORD_TIMING_SLOP <= word.start,
        }
    };
    if current.first().is_some_and(matches_neighbor) && same(&current[1..], &trimmed) {
        return true;
    }
    // Whisper can omit the played fragment even in the short untrimmed window.
    let restored = edge_first(side, restored.unwrap_or_default());
    same(&current, &trimmed) && restored.first().is_some_and(|first| {
        matches_neighbor(first) && first.0.start < at && at < first.0.end
    }) && same(&restored[1..], &trimmed)
}

/// The far edge of the word that `word_limit` stopped at.
fn adjacent_word_far_edge(words: &[crate::Heard], ids: &[&str], side: Side, stop: f64) -> Option<f64> {
    anchored_words(words, ids).find_map(|(_, start, end)| match side {
        Side::In => (end == stop).then_some(start),
        Side::Out => (start == stop).then_some(end),
    })
}

fn stop_at_word(side: Side, to: f64, limit: f64) -> f64 {
    match side {
        Side::Out => to.min(limit),
        Side::In => to.max(limit),
    }
}

fn repeats_at_boundary<T: AsRef<str> + PartialEq>(left: &[T], right: &[T]) -> bool {
    (1..=left.len().min(right.len())).any(|n| {
        let suffix = &left[left.len() - n..];
        suffix == &right[..n] && (n > 1 || suffix[0].as_ref().chars().count() >= 4)
    })
}

fn restoration_windows(clip: &Clip<'_>, side: Side, at: f64, to: f64) -> Option<[SourceWindow; 2]> {
    let (in_point, out_point) = clip.source_window(f64::INFINITY)?;
    let (at, to) = (Time::try_from_secs(at)?, Time::try_from_secs(to)?);
    let context = Time::from_millis(3500);
    let pair = match side {
        Side::Out => {
            let from = in_point.max(at - context);
            [(from, at), (from, to)]
        }
        Side::In => {
            let end = out_point.min(at + context);
            [(at, end), (to, end)]
        }
    };
    pair.iter().all(|&(from, to)| from >= Time::ZERO && from < to).then_some(pair)
}

const NO_WORD_EVIDENCE: &str = "could not confirm a clipped word";
const UNCHANGED_RESTORATION: &str = "the local transcript did not change; review the cut by ear";
const UNCONFIRMED_RESTORATION: &str = "the local transcript does not confirm a clipped word; review the cut by ear";
const ADJACENT_WORD: &str = "the adjacent word starts before a clean gap";
const REPEATED_RESTORATION: &str = "extension would repeat words in the local transcript";

struct RestorationProbe {
    index: usize,
    normal: Option<[SourceWindow; 2]>,
    padded: Option<[SourceWindow; 2]>,
    padded_word: Option<String>,
    anchored: Option<AnchoredTailProbe>,
    dip: Option<f64>,
}

struct AnchoredTailProbe {
    words: [SourceWindow; 2],
    fix: Extension,
    word: String,
    same_take: bool,
}

fn decoded_pair(
    words: &Result<BTreeMap<SourceWindow, Vec<SpokenWord>>>,
    pair: Option<[SourceWindow; 2]>,
) -> Option<(&[SpokenWord], &[SpokenWord])> {
    let [before, after] = pair?;
    let words = words.as_ref().ok()?;
    Some((words.get(&before)?, words.get(&after)?))
}

fn padded_tail_windows(at: f64, to: f64) -> Option<[SourceWindow; 2]> {
    let (at, to) = (Time::try_from_secs(at)?, Time::try_from_secs(to)?);
    let from = (at - Time::from_millis(1600)).max(Time::ZERO);
    (from < at && at < to).then_some([(from, at), (from, to)])
}

fn padded_tail_evidence(
    cut: f64, before: &[SpokenWord], after: &[SpokenWord], expected: Option<&str>, same_take: bool, dip: Option<f64>,
) -> Result<(), &'static str> {
    let before = lexical_words(before);
    let after = lexical_words(after);
    let old: Vec<_> = before.iter().map(|(_, token)| token.as_str()).collect();
    let new: Vec<_> = after.iter().map(|(_, token)| token.as_str()).collect();
    let split = after.partition_point(|(word, _)| (word.start + word.end) * 0.5 < cut);
    if repeats_at_boundary(&new[..split], &new[split..]) {
        return Err(REPEATED_RESTORATION);
    }
    let (Some((old_last, old_prefix)), Some((last, new_prefix)), Some((edge, _))) =
        (old.split_last(), new.split_last(), after.last()) else {
        return Err(NO_WORD_EVIDENCE);
    };
    if old_last == last {
        return Err(if dip.is_some() { "breath/noise after the last word" }
            else { "the padded transcript did not change the last word; review the cut by ear" });
    }
    // The start of the window can bisect a word. Allow one unstable lead-in
    // word if at least two unchanged words anchor the phrase before the tail.
    let same_suffix = old_prefix.iter().rev().zip(new_prefix.iter().rev()).take_while(|(a, b)| a == b).count();
    let same_phrase = old_prefix == new_prefix
        || (same_suffix >= 2 && old_prefix.len() - same_suffix <= 1 && new_prefix.len() - same_suffix <= 1);
    let expected_word = expected.is_none_or(|word| *last == word);
    let completes_word = dip.is_none() || tail_completes(old_last, last);
    // At a same-take seam the cached word crosses both source boundaries.
    // The padded context includes audio already played by the next clip, so
    // Whisper's coarse word timestamp need not identify the short seam.
    let crosses_cut = if let Some(resume) = dip { edge.start < cut && edge.end > resume }
        else { same_take || (edge.start < cut && edge.end >= cut - WORD_TIMING_SLOP) };
    if same_phrase && expected_word && crosses_cut && completes_word {
        Ok(())
    } else {
        Err(UNCONFIRMED_RESTORATION)
    }
}

fn tail_completes(clipped: &str, restored: &str) -> bool {
    clipped.chars().count() >= 2 && clipped.len() < restored.len() && restored.starts_with(clipped)
}

fn restoration_evidence(join: &Join, before: &[SpokenWord], after: &[SpokenWord], dip: Option<f64>) -> Result<(), &'static str> {
    let before = lexical_words(before);
    let after = lexical_words(after);
    let cut = join.source_time;
    let old = before.iter().map(|(_, token)| token.as_str()).collect::<Vec<_>>();
    let new = after.iter().map(|(_, token)| token.as_str()).collect::<Vec<_>>();
    let split = after.partition_point(|(word, _)| (word.start + word.end) * 0.5 < cut);
    if repeats_at_boundary(&new[..split], &new[split..]) {
        return Err(REPEATED_RESTORATION);
    }
    if old == new {
        return Err(UNCHANGED_RESTORATION);
    }
    // A changed word at the edge can justify repairing it. A new complete
    // word or a different reading of the rest of the clip cannot.
    let (Some((_, old)), Some((edge, restored))) = (match join.side {
        Side::In => (before.first(), after.first()),
        Side::Out => (before.last(), after.last()),
    }) else {
        return Err(NO_WORD_EVIDENCE);
    };
    let interior_unchanged = before.len() == after.len() && match join.side {
        Side::In => before[1..].iter().zip(&after[1..]).all(|(a, b)| a.1 == b.1),
        Side::Out => before.iter().rev().skip(1).zip(after.iter().rev().skip(1)).all(|(a, b)| a.1 == b.1),
    };
    let (small, large) = if old.len() < restored.len() { (old, restored) } else { (restored, old) };
    let related = old != restored && small.chars().count() >= 2 && match join.side {
        Side::In => large.ends_with(small),
        Side::Out => large.starts_with(small),
    };
    let recovered = dip.is_none_or(|resume| edge.end > resume && tail_completes(old, restored));
    if interior_unchanged && related && recovered && edge.start < cut && cut < edge.end {
        Ok(())
    } else {
        Err(UNCONFIRMED_RESTORATION)
    }
}

struct RestoreGuard<'a, 'p> {
    project: &'p Project,
    clips: &'a [Clip<'p>],
    words: &'a [crate::Heard],
    legacy: BTreeMap<&'p str, &'p str>,
}

impl<'a, 'p> RestoreGuard<'a, 'p> {
    fn new(project: &'p Project, clips: &'a [Clip<'p>], words: &'a [crate::Heard]) -> Self {
        Self {
            project,
            clips,
            words,
            legacy: crate::legacy_stem_sources_for(project, &["dialogue", "deecho", "compressed"]),
        }
    }

    fn tokens(&self, ids: &[&str], from: f64, to: f64) -> Vec<String> {
        let mut words: Vec<_> = anchored_words(self.words, ids)
            .filter(|&(_, start, end)| (from..to).contains(&((start + end) * 0.5)))
            .collect();
        words.sort_by(|a, b| a.1.total_cmp(&b.1));
        words.dedup_by(|a, b| a.1 == b.1 && a.2 == b.2 && a.0.text == b.0.text);
        words.into_iter().flat_map(|(word, _, _)| {
            word.text.split_whitespace().map(|token|
                token.trim_matches(|ch: char| !ch.is_alphanumeric()).to_lowercase()
            ).filter(|token| !token.is_empty())
        }).collect()
    }

    fn block_extension(&self, clip: &Clip<'p>, side: Side, at: f64, to: f64, confirmed_head: bool) -> Option<&'static str> {
        let (lo, hi) = (at.min(to), at.max(to));
        let ids = word_sources(self.project, &self.legacy, clip);
        if provenance::protects(clip.item, &ids, lo, hi, false) {
            return Some("extension would restore a recorded retake or filler");
        }
        let edge = side.edge(clip.item);
        let restored = self.tokens(&ids, lo, hi);
        let repeats_played = match side {
            Side::Out => repeats_at_boundary(
                &self.tokens(&ids, clip.source_in.max(at - MAX_WORD_EXTENSION), at), &restored),
            Side::In => repeats_at_boundary(&restored,
                &self.tokens(&ids, at, clip.source_at(clip.item.end.secs()).min(at + MAX_WORD_EXTENSION))),
        };
        if repeats_played {
            return Some("extension would repeat words from the same clip");
        }
        let opposite = if side == Side::In { Side::Out } else { Side::In };
        for neighbor in self.clips.iter().filter(|other| {
            other.item.id != clip.item.id && opposite.edge(other.item) == edge
        }) {
            let neighbor_ids = word_sources(self.project, &self.legacy, neighbor);
            let same_clock = neighbor_ids.iter().any(|id| ids.contains(id));
            if same_clock && provenance::protects(neighbor.item, &ids, lo, hi, false) {
                return Some("extension would restore a recorded retake or filler");
            }
            let neighbor_in = neighbor.source_in;
            let neighbor_out = neighbor.source_at(neighbor.item.end.secs());
            let repeats_neighbor = match side {
                Side::In => repeats_at_boundary(
                    &self.tokens(&neighbor_ids, neighbor_in.max(neighbor_out - MAX_WORD_EXTENSION), neighbor_out), &restored),
                Side::Out => repeats_at_boundary(&restored,
                    &self.tokens(&neighbor_ids, neighbor_in, neighbor_out.min(neighbor_in + MAX_WORD_EXTENSION))),
            };
            if repeats_neighbor {
                return Some("extension would repeat words from the neighboring clip");
            }
            // A skip beyond the normal gap search is already a substantial
            // edit. A quiet point behind that cut-in is not enough evidence
            // to restore a previous take or its lead-in.
            if !confirmed_head && side == Side::In && neighbor.track == clip.track && same_clock
                && at - neighbor_out > MAX_JOIN_EXTENSION
            {
                return Some("cut-in follows a long source skip; leave the removed audio out");
            }
        }
        None
    }
}

fn suggest_tail(project: &Project, clip: &Clip<'_>, side: Side, at: f64, to: f64) -> Result<Extension, &'static str> {
    if clip.locked {
        return Err("track is locked");
    }
    let distance = (to - at).abs();
    if distance < Time(1).secs() {
        return Err("the adjacent word starts at the cut");
    }
    for media in clip.item.content.media_sources() {
        if to < 0.0 || to > media_end(project, media) {
            return Err("source media boundary before speech reaches the floor");
        }
        if distance > ripple::adjacent_source_room(project, clip.track, clip.item, side, media) + Time(1).secs() {
            return Err("adjacent clip already uses the source before a clean gap (retake boundary)");
        }
    }
    Ok(Extension {
        source_time: to, added_seconds: distance / clip.rate, kind: ExtensionKind::Tail,
        beyond_cached_word_limit: false, fade: false,
    })
}

/// The word can continue through a short skipped seam into an adjacent clip
/// from the same take. Read that context for evidence, but only insert the
/// source interval that is not already played by the next clip.
fn same_take_tail(
    project: &Project, clips: &[Clip<'_>], clip: &Clip<'_>, at: f64, to: f64, word_end: f64,
) -> Option<(Extension, f64)> {
    let next = clips.iter().find(|next| next.track == clip.track && next.item.start == clip.item.end
        && next.media == clip.media && next.rate == clip.rate)?;
    let gap = next.source_in - at;
    let edge = clip.item.end;
    if gap <= Time(1).secs() || gap > Time::from_millis(17).secs()
        || word_end <= next.source_in || to <= next.source_in || to > next.source_at(next.item.end.secs())
        || ripple::crosses_audio(project, clips, edge) || ripple::changes_locked_track(project, edge)
    {
        return None;
    }
    suggest_tail(project, clip, Side::Out, at, next.source_in).ok().map(|fix| (fix, to))
}

fn suggest(
    project: &Project,
    audible: &[Clip<'_>],
    clip: &Clip<'_>,
    side: Side,
    at: f64,
    (read, silence_db): (&mut BoundaryReader, f32),
    (word_edge, word_limit): (f64, f64),
) -> Result<Result<Extension, &'static str>> {
    if clip.locked {
        return Ok(Err("track is locked"));
    }
    if ripple::crosses_audio(project, audible, side.edge(clip.item)) {
        return Ok(Err("another audible clip crosses the ripple point"));
    }
    if ripple::changes_locked_track(project, side.edge(clip.item)) {
        return Ok(Err("ripple would change a locked track"));
    }
    let forward = side == Side::Out;
    let media_limit = if forward {
        clip.item
            .content
            .media_sources()
            .map(|id| media_end(project, id))
            .fold(media_end(project, clip.media), f64::min)
    } else {
        0.0
    };
    let retake = clip
        .item
        .content
        .media_sources()
        .map(|id| ripple::adjacent_source_room(project, clip.track, clip.item, side, id))
        .fold(f64::INFINITY, f64::min);
    let limits = |seconds: f64| {
        if forward {
            let cap = at + seconds;
            let bound = cap.min(media_limit);
            (cap, bound, bound.min(at + retake))
        } else {
            let cap = at - seconds;
            let bound = cap.max(media_limit);
            (cap, bound, bound.max(at - retake))
        }
    };
    let extension = |src: f64, kind, fade| Extension {
        source_time: src,
        added_seconds: (src - at).abs() / clip.rate,
        kind,
        beyond_cached_word_limit: false,
        fade,
    };
    let (cap, bound, source_limit) = limits(MAX_JOIN_EXTENSION);
    let limit = stop_at_word(side, source_limit, word_limit);
    let reason = if limit != source_limit {
        ADJACENT_WORD
    } else if limit != bound {
        "adjacent clip already uses the source before a clean gap (retake boundary)"
    } else if bound != cap {
        "source media boundary before a clean gap"
    } else {
        "no clean gap within 1.5 s"
    };
    if (forward && limit <= at) || (!forward && limit >= at) {
        return Ok(Err(reason));
    }
    let window = read.between(at.min(limit) - MIN_GAP, at.max(limit) + MIN_GAP)?;
    if let Some(src) = window.extension(at, limit, word_edge, silence_db) {
        return Ok(Ok(extension(src, ExtensionKind::Gap, false)));
    }
    if word_edge == at {
        return Ok(Err(if limit == cap {
            "no clean gap within 1.5 s and no source-anchored word crosses the cut"
        } else {
            reason
        }));
    }
    let (cap, bound, source_limit) = limits(MAX_WORD_EXTENSION);
    let limit = stop_at_word(side, source_limit, word_limit);
    let padded = stop_at_word(side, if forward {
        word_edge + WORD_PAD
    } else {
        word_edge - WORD_PAD
    }, word_limit);
    if (forward && padded > limit) || (!forward && padded < limit) {
        return Ok(Err(if limit != bound {
            "the adjacent clip already uses source needed to restore the whole word"
        } else if bound != cap {
            "the source ends before the whole word and its pad fit"
        } else {
            "the whole word and its pad exceed the 2.5 s source extension limit"
        }));
    }
    let window = read.between(padded.min(limit), padded.max(limit))?;
    if let Some(src) = window.word_boundary(padded, limit, forward) {
        return Ok(Ok(extension(src, ExtensionKind::Word, false)));
    }
    Ok(Ok(extension(
        padded,
        ExtensionKind::Word,
        window.mid_speech(padded),
    )))
}

#[derive(Default)]
pub struct Repairs {
    pub fixed: Vec<Applied>,
    pub healed: Vec<Healed>,
    pub faded: Vec<Faded>,
    pub skipped: BTreeMap<String, String>,
    pub fixed_picture_flashes: Vec<picture_flashes::FixedPictureFlash>,
    ripples: Vec<(Time, Time)>,
}

impl Repairs {
    pub fn changed(&self) -> bool {
        !self.fixed.is_empty() || !self.healed.is_empty() || !self.faded.is_empty()
            || !self.fixed_picture_flashes.is_empty()
    }

    pub fn shifted_scope(&self, range: Option<&Range<Time>>) -> Option<Range<Time>> {
        let mut range = range?.clone();
        for &(at, delta) in &self.ripples {
            let shift = |t: Time| {
                if t <= at { return t; }
                Time(t.0.saturating_add(delta.0)).max(at)
            };
            range = shift(range.start)..shift(range.end);
        }
        Some(range)
    }
}

fn surviving_id<'a>(mut id: &'a str, merged: &'a BTreeMap<String, String>) -> &'a str {
    while let Some(left) = merged.get(id) {
        id = left;
    }
    id
}

/// Stage every safe repair; the caller saves all of them in one history entry.
pub fn repair(project: &mut Project, dir: &Path, original: &Report, flashes: &[picture_flashes::PictureFlash], allow_heal: bool, export_fps: Option<u32>, range: Option<&Range<Time>>) -> Repairs {
    let mut repairs = Repairs::default();
    repairs.fixed_picture_flashes = picture_flashes::repair(project, flashes, export_fps, &mut repairs.ripples);
    let after_flashes = repairs.shifted_scope(range);
    repairs.fixed.extend(track_gaps::repair(project, export_fps, after_flashes.as_ref()).into_iter().map(|gap| Applied {
        item: gap.item, side: Side::Out, timeline_time: gap.from.secs(),
        source_time: gap.source_time, added_seconds: 0.0,
        restored_seconds: (gap.to - gap.from).secs(), trimmed_head: None,
        mid_cut_action: None, source_from: None, source_to: None, ripple_seconds: None,
    }));
    let refresh = |p: &Project, repairs: &Repairs| remaining_flags(p, dir, original, repairs, range);
    let mut refreshed = repairs.changed().then(|| refresh(project, &repairs));
    let words = source_transcript(dir, project);

    let current = refreshed.as_ref().unwrap_or(original);
    heal_joins(project, dir, &current.joins, &current.joins, &mut repairs, false);
    if !repairs.healed.is_empty() {
        refreshed = Some(refresh(project, &repairs));
    }
    let before_gap = repairs.fixed.len();
    extend_joins(project, dir, refreshed.as_ref().unwrap_or(original), &mut repairs, ExtensionKind::Gap, &words);
    if repairs.fixed.len() > before_gap {
        refreshed = Some(refresh(project, &repairs));
    }

    let before_tail = repairs.fixed.len();
    extend_joins(project, dir, refreshed.as_ref().unwrap_or(original), &mut repairs, ExtensionKind::Tail, &words);
    if repairs.fixed.len() > before_tail {
        refreshed = Some(refresh(project, &repairs));
    }

    let before_mid_cut = repairs.fixed.len();
    trim_repeated_edges(project, refreshed.as_ref().unwrap_or(original), &mut repairs);
    if repairs.fixed.len() > before_mid_cut {
        refreshed = Some(refresh(project, &repairs));
    }

    // The geometry of a cut does not identify why the editor removed material.
    // Only an explicit opt-in authorizes a merge that restores the source gap.
    if allow_heal {
        heal_joins(
            project,
            dir,
            &refreshed.as_ref().unwrap_or(original).joins,
            &refreshed.as_ref().unwrap_or(original).joins,
            &mut repairs,
            true,
        );
        if !repairs.healed.is_empty() {
            refreshed = Some(refresh(project, &repairs));
        }
    }

    let before_word = repairs.fixed.len() + repairs.faded.len();
    extend_joins(
        project,
        dir,
        refreshed.as_ref().unwrap_or(original),
        &mut repairs,
        ExtensionKind::Word,
        &words,
    );
    if repairs.fixed.len() + repairs.faded.len() > before_word {
        refreshed = Some(refresh(project, &repairs));
    }
    fade_joins(
        project,
        refreshed.as_ref().unwrap_or(original),
        &mut repairs,
    );
    repairs
}

fn remaining_flags(project: &Project, dir: &Path, original: &Report, repairs: &Repairs, range: Option<&Range<Time>>) -> Report {
    let mut merged = BTreeMap::new();
    let mut removed = HashSet::new();
    for heal in &repairs.healed {
        for (right, left) in &heal.restored.pairs {
            for flag in &original.joins {
                let item = surviving_id(&flag.item, &merged);
                if (flag.side == Side::Out && item == left) || (flag.side == Side::In && item == right) {
                    removed.insert(flag.key());
                }
            }
        }
        merged.extend(heal.restored.pairs.iter().cloned());
    }
    let range = repairs.shifted_scope(range).map(|range| range.start.secs()..range.end.secs());
    let mut report = Scan::new(project, dir).confirm_restorations(true).report_in(range);
    report.joins.retain(|join| original.joins.iter().any(|flag|
        join.side == flag.side && join.media == flag.media
            && join.item == surviving_id(&flag.item, &merged)
            && (join.source_time - flag.source_time).abs() <= 1e-6
            && !removed.contains(&flag.key())));
    report
}

fn heal_joins(project: &mut Project, dir: &Path, candidates: &[Join], observed: &[Join], repairs: &mut Repairs, allow_heal: bool) {
    if candidates.is_empty() {
        return;
    }
    let words = source_transcript(dir, project);
    let mut merged = BTreeMap::new();
    let mut removed_edges = std::collections::HashSet::new();
    for join in candidates {
        if join.advisory {
            continue;
        }
        if removed_edges.contains(&join.key()) {
            continue;
        }
        let id = surviving_id(&join.item, &merged);
        let Some((ti, ii)) = ops::find(project, id) else {
            continue;
        };
        let item = &project.tracks[ti].items[ii];
        let Some((left, right)) = ripple::pair(&project.tracks[ti].items, item, join.side) else {
            continue;
        };
        if !ripple::healable(&project.tracks[ti].items, left, right) {
            continue;
        }
        let pair = |id| project.tracks[ti].items.iter().find(|item| item.id == id).unwrap();
        let left_item = pair(left);
        let right_item = pair(right);
        if let (Some(from), Some((media, to, _, _))) =
            (ripple::source_out(left_item), right_item.content.sound())
            && [left_item, right_item].into_iter().any(|item|
                provenance::protects(item, &[media], from, to.secs(), true)
            )
        {
            continue;
        }
        if !allow_heal && !provenance::known(pair(left), pair(right)) {
            continue;
        }
        let mut next = project.clone();
        let restored = match ripple::heal(&mut next, left, right, allow_heal) {
            Ok(restored) => restored,
            Err(err) => {
                repairs
                    .skipped
                    .insert(format!("{id}:{}", join.side.name()), format!("{err:#}"));
                continue;
            }
        };
        let legacy = crate::legacy_stem_sources_for(project, &["dialogue", "deecho", "compressed"]);
        let restored_words = clips(project)
            .into_iter()
            .find(|clip| clip.item.id == id)
            .map(|clip| {
                let ids = word_sources(project, &legacy, &clip);
                let mut words: Vec<_> = anchored_words(&words, &ids)
                    .filter(|&(_, start, end)| {
                        start < restored.source_end && end > restored.source_start
                    })
                    .map(|(word, _, _)| word.clone())
                    .collect();
                words.sort_by(|a, b| a.src.unwrap().0.total_cmp(&b.src.unwrap().0));
                words
            })
            .unwrap_or_default();
        let edges: Vec<_> = observed
            .iter()
            .filter(|edge| {
                !removed_edges.contains(&edge.key())
                    && restored.pairs.iter().any(|(r, l)| {
                        let id = surviving_id(&edge.item, &merged);
                        (edge.side == Side::Out && id == l) || (edge.side == Side::In && id == r)
                    })
            })
            .map(Join::key)
            .collect();
        removed_edges.extend(edges.iter().cloned());
        repairs.ripples.push((left_item.end, next.duration() - project.duration()));
        repairs.healed.push(Healed {
            item: left.to_owned(),
            joined_item: right.to_owned(),
            timeline_time: join.side.edge(item).secs(),
            restored,
            words: restored_words,
            edges,
        });
        merged.extend(
            repairs
                .healed
                .last()
                .unwrap()
                .restored
                .pairs
                .iter()
                .cloned(),
        );
        *project = next;
    }
}

fn absorb_silent_head(
    project: &mut Project, dir: &Path, id: &str, delta: Time, words: &[crate::Heard],
) -> Result<Option<(Time, TrimmedHead)>> {
    let (ti, ii) = ops::find(project, id).context("clip disappeared")?;
    let track = &project.tracks[ti];
    let left = &track.items[ii];
    let at = left.end;
    let audible = clips(project);
    let mut neighbors = audible.iter().filter(|clip| clip.track == ti && clip.item.start == at);
    let Some(right) = neighbors.next() else { return Ok(None); };
    if neighbors.next().is_some()
        || right.gain.fade_in.is_some_and(|fade| fade > Time::ZERO)
        || track.items.iter().any(|item| item.id != right.item.id && !item.hidden && item.start < at + delta && item.end > at)
        || matches!(&right.item.content, Content::Video { look, .. }
            if !look.keyframes.is_empty() || look.transition_in.is_some())
        // Absorbing time moves the effective insertion point. Do not do that
        // if any other layer spans the cut or starts inside the insertion.
        || project.tracks.iter().enumerate().any(|(index, track)| index != ti
            && track.items.iter().any(|item| item.start < at + delta && item.end > at))
    {
        return Ok(None);
    }
    let keep = Time::of_frame(1, project.canvas.fps).max(right.gain.fade_out.unwrap_or(Time::ZERO));
    let maximum = delta.min(right.item.end - at - keep);
    if maximum <= Time::ZERO {
        return Ok(None);
    }
    let Some(path) = project.media_path(dir, right.media) else { return Ok(None); };
    let Some(quiet) = signal::SourceSignal::open(path)?.silent_head(right.source_in, maximum.secs() * right.rate)? else {
        return Ok(None);
    };
    let amount = Time::try_from_secs(quiet.seconds / right.rate).context("invalid silent head duration")?.min(maximum);
    if amount <= Time::ZERO {
        return Ok(None);
    }
    let from = right.source_in;
    let legacy = crate::legacy_stem_sources_for(project, &["dialogue", "deecho", "compressed"]);
    let sources = word_sources(project, &legacy, right);
    if anchored_words(words, &sources).any(|(_, start, end)| start < from + quiet.seconds && end > from) {
        return Ok(None);
    }
    let edge = at + amount;
    let right = right.item.id.clone();
    ops::apply(project, &ops::Op::TrimStart { item: right.clone(), start: edge })?;
    ops::apply(project, &ops::Op::TrimEnd { item: id.to_owned(), end: edge })?;
    let item = |id| ops::find(project, id).map(|(ti, ii)| &project.tracks[ti].items[ii]);
    if item(id).is_none_or(|item| item.end != edge) || item(&right).is_none_or(|item| item.start != edge) {
        bail!("the clips cannot share the repaired edge");
    }
    let to = item(&right).and_then(|item| item.content.sound()).context("missing trimmed sound")?.1.secs();
    Ok(Some((amount, TrimmedHead {
        item: right, source_from: from, source_to: to, seconds: amount.secs(),
        peak_block_dbfs: quiet.peak_block_dbfs, silence_limit_dbfs: quiet.limit_dbfs,
    })))
}

fn extend_joins(
    project: &mut Project,
    dir: &Path,
    report: &Report,
    repairs: &mut Repairs,
    kind: ExtensionKind,
    words: &[crate::Heard],
) {
    for join in &report.joins {
        let Some(fix) = join.fix.as_ref().filter(|fix| fix.kind == kind) else {
            continue;
        };
        let result: Result<(Applied, Option<Time>)> = (|| {
            let (ti, ii) = ops::find(project, &join.item).context("clip disappeared")?;
            let clip = &project.tracks[ti].items[ii];
            let at = join.side.edge(clip);
            let audible = clips(project);
            if let Some(clip) = audible.iter().find(|clip| clip.item.id == join.item) {
                let source = clip.source_at(at.secs());
                let guard = RestoreGuard::new(project, &audible, words);
                let ids = word_sources(project, &guard.legacy, clip);
                let stop = word_limit(words, &ids, join.side, source);
                anyhow::ensure!(fix.beyond_cached_word_limit
                    || (stop_at_word(join.side, fix.source_time, stop) - fix.source_time).abs() <= Time(1).secs(),
                    "the adjacent word starts before the proposed extension");
                let confirmed_head = join.mid_cut_repair.as_ref().is_some_and(|repair| repair.action == MidCutAction::RestoreHead);
                if let Some(reason) = guard.block_extension(clip, join.side, source, fix.source_time, confirmed_head) {
                    bail!("{reason}");
                }
            }
            let delta =
                Time::try_from_secs(fix.added_seconds).context("invalid extension duration")?;
            let mut next = project.clone();
            let absorbed = if kind == ExtensionKind::Tail && join.side == Side::Out {
                absorb_silent_head(&mut next, dir, &join.item, delta, words)?
            } else {
                None
            };
            let (absorbed, trimmed_head) = absorbed.map_or((Time::ZERO, None), |(time, report)| (time, Some(report)));
            if absorbed < delta {
                ripple::insert(&mut next, &join.item, join.side, fix.source_time, delta - absorbed)?;
            }
            let fade = if fix.fade {
                Some(ripple::fade(&mut next, &join.item, join.side)?.0)
            } else {
                None
            };
            let ripple = next.duration() - project.duration();
            repairs.ripples.push((at, ripple));
            *project = next;
            Ok((
                Applied {
                    item: join.item.clone(),
                    side: join.side,
                    timeline_time: at.secs(),
                    source_time: fix.source_time,
                    added_seconds: ripple.secs(),
                    restored_seconds: delta.secs(),
                    trimmed_head,
                    mid_cut_action: join.mid_cut_repair.as_ref().map(|repair| repair.action),
                    source_from: join.mid_cut_repair.as_ref().and_then(|repair| repair.source_from),
                    source_to: join.mid_cut_repair.as_ref().and_then(|repair| repair.source_to),
                    ripple_seconds: join.mid_cut_repair.as_ref().map(|_| ripple.secs()),
                },
                fade,
            ))
        })();
        match result {
            Ok((edge, Some(fade))) => {
                repairs.skipped.insert(
                    join.key(),
                    "the whole word was restored and faded, but the source still measures mid-speech".into(),
                );
                repairs.faded.push(Faded {
                    edge,
                    fade_seconds: fade.secs(),
                });
            }
            Ok((fix, None)) => {
                repairs.skipped.remove(&join.key());
                repairs.fixed.push(fix);
            }
            Err(err) => {
                repairs.skipped.insert(join.key(), format!("{err:#}"));
            }
        }
    }
}

fn trim_repeated_edges(project: &mut Project, report: &Report, repairs: &mut Repairs) {
    let mut trimmed_heads = HashSet::new();
    let joins = [Side::In, Side::Out].into_iter()
        .flat_map(|side| report.joins.iter().filter(move |join| join.side == side));
    for join in joins {
        let Some(candidate) = join.mid_cut_repair.as_ref().filter(|repair| {
            matches!(repair.action, MidCutAction::TrimHead | MidCutAction::TrimTail)
        }) else { continue };
        if join.side == Side::Out && candidate.neighbor.as_deref().is_some_and(|id| trimmed_heads.contains(id)) {
            repairs.skipped.insert(join.key(), "the following clip's head trim already removed the repeat".into());
            continue;
        }
        let result: Result<(Applied, Time, Time)> = (|| {
            let (ti, ii) = ops::find(project, &join.item).context("clip disappeared")?;
            let item = &project.tracks[ti].items[ii];
            let (media, source_in, gain, speed) = item.content.sound().context("clip has no source audio")?;
            let (from, to) = candidate.source_from.zip(candidate.source_to).context("missing source trim span")?;
            let rate = if speed.rate.is_finite() && speed.rate > 0.0 { f64::from(speed.rate) } else { 1.0 };
            let edge = join.side.edge(item);
            let source_at = |item: &Item, source_in: Time| {
                if join.side == Side::In { source_in.secs() } else { source_in.secs() + (item.end - item.start).secs() * rate }
            };
            anyhow::ensure!(media == join.media && !speed.reverse
                && (source_at(item, source_in) - from).abs() <= Time(1).secs(),
                "the clip edge changed after it was measured");
            let fade = if join.side == Side::In { gain.fade_in } else { gain.fade_out };
            anyhow::ensure!(fade.unwrap_or(Time::ZERO) == Time::ZERO
                && !matches!(&item.content, Content::Video { look, .. } if
                    if join.side == Side::In { look.transition_in.is_some() } else { look.transition_out.is_some() }),
                "trimming the edge would change its fade or transition");
            let delta = Time::try_from_secs((to - from).abs() / rate).context("invalid trim duration")?;
            anyhow::ensure!(delta > Time::ZERO && delta < item.end - item.start, "the trim would consume the clip");
            let cut = if join.side == Side::In { edge..edge + delta } else { edge - delta..edge };
            if let Some(reason) = picture_flashes::blocked_ripple(project, |id| id == item.id, &cut) {
                bail!("{reason}");
            }
            let mut next = project.clone();
            let cuts = [(cut.start, cut.end)];
            ripple::delete_ranges(&mut next, cuts.to_vec())?;
            anyhow::ensure!(ripple::preserve_uncut_items(project, &mut next, &cuts, |_| false),
                "the ripple would remove another item");
            let (ti, ii) = ops::find(&next, &join.item).context("trimmed clip disappeared")?;
            let trimmed = &next.tracks[ti].items[ii];
            let (_, trimmed_source, _, _) = trimmed.content.sound().context("trimmed clip has no source audio")?;
            let actual = source_at(trimmed, trimmed_source);
            let ripple = next.duration() - project.duration();
            anyhow::ensure!(join.side.edge(trimmed) == cut.start && ripple == Time::ZERO - delta
                && (actual - to).abs() <= Time(4).secs(), "the edit could not apply the measured trim");
            *project = next;
            Ok((Applied {
                item: join.item.clone(), side: join.side, timeline_time: edge.secs(),
                source_time: actual, added_seconds: ripple.secs(), restored_seconds: 0.0,
                trimmed_head: None, mid_cut_action: Some(candidate.action), source_from: Some(from),
                source_to: Some(actual), ripple_seconds: Some(ripple.secs()),
            }, cut.start, ripple))
        })();
        match result {
            Ok((fix, at, ripple)) => {
                if join.side == Side::In { trimmed_heads.insert(join.item.as_str()); }
                repairs.skipped.remove(&join.key());
                repairs.fixed.push(fix);
                repairs.ripples.push((at, ripple));
            }
            Err(error) => { repairs.skipped.insert(join.key(), format!("{error:#}")); }
        }
    }
}

fn fade_joins(project: &mut Project, report: &Report, repairs: &mut Repairs) {
    for join in &report.joins {
        if join.advisory {
            continue;
        }
        match ripple::fade(project, &join.item, join.side) {
            Ok((duration, true)) => {
                repairs.skipped.entry(join.key()).or_insert_with(|| {
                    join.kept_reason.clone().unwrap_or_else(|| {
                        "the cut was faded without moving it, but the source still measures mid-speech".into()
                    })
                });
                repairs.faded.push(Faded {
                    edge: Applied {
                        item: join.item.clone(),
                        side: join.side,
                        timeline_time: join.timeline_time,
                        source_time: join.source_time,
                        added_seconds: 0.0,
                        restored_seconds: 0.0,
                        trimmed_head: None,
                        mid_cut_action: None, source_from: None, source_to: None, ripple_seconds: None,
                    },
                    fade_seconds: duration.secs(),
                });
            }
            Ok((_, false)) => (),
            Err(err) => {
                repairs
                    .skipped
                    .entry(join.key())
                    .or_insert_with(|| format!("{err:#}"));
            }
        }
    }
}

impl Join {
    fn key(&self) -> String {
        format!("{}:{}", self.item, self.side.name())
    }

    fn keep_mid_cut(&mut self, reason: &str) {
        self.kept_reason = Some(reason.into());
        self.mid_cut_repair = Some(MidCutRepair { action: MidCutAction::Keep, reason: reason.into(),
            source_from: None, source_to: None, neighbor: None });
    }

    fn plan_mid_cut(&mut self, action: MidCutAction, from: f64, to: f64, reason: &str, neighbor: Option<&str>) {
        self.kept_reason = None;
        self.mid_cut_repair = Some(MidCutRepair { action, reason: reason.into(),
            source_from: Some(from), source_to: Some(to), neighbor: neighbor.map(str::to_owned) });
    }
}

impl Report {
    pub fn mark_skipped(&mut self, skipped: &mut BTreeMap<String, String>) {
        skipped.retain(|key, _| self.joins.iter().any(|join| join.key() == *key));
        for join in &mut self.joins {
            if let Some(reason) = skipped.get(&join.key()) {
                join.fix = None;
                if join.mid_cut_repair.is_some() {
                    join.keep_mid_cut(reason);
                } else {
                    join.kept_reason = Some(reason.clone());
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn sound_effects_and_music_are_not_searched_for_repeated_words() {
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id": "p", "name": "p", "canvas": {"width": 64, "height": 64, "fps": 24, "sample_rate": 48000},
        "media": {
            "a": {"name": "a", "type": "audio", "path": "a.wav", "duration": Time::from_millis(1000)},
            "b": {"name": "b", "type": "audio", "path": "b.wav", "duration": Time::from_millis(1000)},
        },
        "tracks": [{"id": "t", "name": "Voice", "kind": "audio", "visible": true, "muted": false, "items": [
            {"id": "one", "name": "one", "type": "audio", "media": "a", "src_in": 0, "gain": Gain::UNITY, "start": 0, "end": Time::from_millis(1000)},
            {"id": "two", "name": "two", "type": "audio", "media": "b", "src_in": 0, "gain": Gain::UNITY, "start": Time::from_millis(1000), "end": Time::from_millis(2000)},
        ]}],
    })).unwrap();
    let windows = |project: &Project| plan_retake_windows(project, &clips(project)).len();
    assert_eq!(windows(&project), 1, "speech joins are compared");
    for name in ["SFX", "Music", "sfx "] {
        project.tracks[0].name = name.into();
        assert_eq!(windows(&project), 0, "{name}");
    }
    // Voice clips placed on a track named Music or SFX are still checked, and mixed voice/SFX joins are skipped.
    project.tracks[0].name = "Music".into();
    project.tracks[0].items[0].unsupported.insert("voiceoverText".into(), serde_json::json!("hello"));
    assert_eq!(windows(&project), 0, "voice next to non-speech clip must not pair");
    project.tracks[0].items[1].name = "Voice take 2".into();
    assert_eq!(windows(&project), 1, "two voice clips on a Music track are still compared");
    // Generated narration media IDs on an SFX track are still checked.
    project.tracks[0].name = "SFX".into();
    project.tracks[0].items[0].unsupported.clear();
    project.tracks[0].items[1].name = "two".into();
    let media_a = project.media.remove("a").unwrap();
    let media_b = project.media.remove("b").unwrap();
    project.media.insert("voice-1".into(), media_a);
    project.media.insert("voice-2".into(), media_b);
    if let Content::Audio { media, .. } = &mut project.tracks[0].items[0].content { *media = "voice-1".into(); }
    if let Content::Audio { media, .. } = &mut project.tracks[0].items[1].content { *media = "voice-2".into(); }
    assert_eq!(windows(&project), 1, "generated voice clips on an SFX track are still compared");
    // A video track named Music still checks camera speech.
    project.tracks[0].name = "Music".into();
    project.tracks[0].kind = TrackKind::Video;
    project.tracks[0].items[0].name = "a".into();
    project.tracks[0].items[1].name = "b".into();
    let video_m = project.media.remove("voice-1").unwrap();
    let video_m2 = project.media.remove("voice-2").unwrap();
    project.media.insert("a".into(), video_m);
    project.media.insert("b".into(), video_m2);
    if let Content::Audio { media, .. } = &mut project.tracks[0].items[0].content { *media = "a".into(); }
    if let Content::Audio { media, .. } = &mut project.tracks[0].items[1].content { *media = "b".into(); }
    assert_eq!(windows(&project), 1, "video track named Music is not skipped");
}

#[cfg(test)]
#[test]
fn jumpcut_and_verify_agree_on_sfx_and_music_tracks() {
    let dir = crate::TempDir::new().unwrap();
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id": "p", "name": "p", "canvas": {"width": 64, "height": 64, "fps": 24, "sample_rate": 48000},
        "media": {
            "sfx-hit-1": {"name": "sfx-hit-1.wav", "type": "audio", "path": "sfx.wav", "duration": Time::from_millis(2000)},
            "voice-1": {"name": "voice-1.wav", "type": "audio", "path": "voice.wav", "duration": Time::from_millis(2000)},
        },
        "tracks": [
            {"id": "sfx", "name": "SFX", "kind": "audio", "visible": true, "muted": false, "items": [
                {"id": "hit", "name": "hit", "type": "audio", "media": "sfx-hit-1", "src_in": 0, "gain": Gain::UNITY, "start": 0, "end": Time::from_millis(2000)},
                {"id": "vo", "name": "line", "type": "audio", "media": "voice-1", "src_in": 0, "gain": Gain::UNITY, "start": Time::from_millis(2000), "end": Time::from_millis(4000)},
            ]},
        ],
    })).unwrap();
    let heard = vec![
        crate::Heard { text: "boom".into(), start: 0.1, end: 0.3, media: Some("sfx-hit-1".into()), src: Some((0.1, 0.3)), aligned: vec![] },
        crate::Heard { text: "hello".into(), start: 2.1, end: 2.4, media: Some("voice-1".into()), src: Some((0.1, 0.4)), aligned: vec![] },
    ];
    let projected = crate::resolve_speech_transcript(&project, &dir.0, heard.clone());
    let words: Vec<_> = projected.iter().map(|w| w.word.text.as_str()).collect();
    assert_eq!(words, ["hello"], "jumpcut skips SFX clip words and keeps voice clip words");

    // Verify's IN_MID scan also skips SFX/Music non-speech tracks without invoking Whisper or flagging IN_MID.
    let sfx_wav = dir.0.join("sfx.wav");
    let mut samples = vec![0.0_f32; 48_000 * 2 * 2];
    for frame in (48_000 * 4 / 10)..(48_000 * 14 / 10) {
        let v = 0.025 * (frame as f32 * 0.05).sin();
        samples[frame * 2] = v;
        samples[frame * 2 + 1] = v;
    }
    plastic_media::sfx::write_wav(&sfx_wav, &samples).unwrap();
    project.tracks[0].items.pop();
    if let Content::Audio { src_in, .. } = &mut project.tracks[0].items[0].content {
        *src_in = Time::from_millis(600);
    }
    project.tracks[0].items[0].end = Time::from_millis(800);
    project.tracks[0].name = "Voice".into();
    let voice_report = Scan::new(&project, &dir.0).confirm_restorations(false).report_in(None);
    assert!(voice_report.joins.iter().any(|j| j.message.contains("IN_MID")), "Voice track fixture should trigger IN_MID: {:?}", voice_report.joins);
    project.tracks[0].name = "SFX".into();
    let sfx_report = Scan::new(&project, &dir.0).confirm_restorations(false).report_in(None);
    assert!(!sfx_report.joins.iter().any(|j| j.message.contains("IN_MID")), "SFX track must not trigger IN_MID: {:?}", sfx_report.joins);
}

#[cfg(test)]
#[test]
fn staged_retake_windows_match_full_reading_on_random_word_lists() {
    let mut seed = 0x51a9_ed17_c0de_f00du64;
    let next = |seed: &mut u64, limit: usize| -> usize {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed as usize) % limit
    };
    let vocab = [
        "a", "to", "the", "of", "in", "it", "is", "no", "hi.", "...", "!",
        "plan", "goal", "goal.", "take?", "word!", "camera", "sound", "focus", "frame",
    ];
    let random_words = |seed: &mut u64, window: SourceWindow, base: Option<&[SpokenWord]>| -> Vec<SpokenWord> {
        let len = next(seed, 9);
        let mut out = Vec::with_capacity(len);
        let mut cursor = window.0.secs();
        let span = (window.1 - window.0).secs().max(0.2);
        let step = span / (len.max(1) as f64 + 1.0);
        for _ in 0..len {
            let text = if let Some(src) = base.filter(|s| !s.is_empty() && next(seed, 2) == 0) {
                src[next(seed, src.len())].text.clone()
            } else {
                vocab[next(seed, vocab.len())].to_owned()
            };
            let pause = if next(seed, 5) == 0 { 1.1 } else { 0.02 };
            cursor += pause;
            let end = if next(seed, 12) == 0 { cursor } else { cursor + step * 0.5 };
            out.push(SpokenWord { text, start: cursor, end });
            cursor = end;
        }
        // Frequently inject a matching 3-word suffix/prefix so both AcrossJoin and SkippedSource fire often.
        if let Some(src) = base.filter(|s| s.len() >= 3 && next(seed, 3) == 0) {
            let at = if next(seed, 2) == 0 { src.len() - 3 } else { next(seed, src.len() - 2) };
            let mut cursor = window.0.secs() + 0.05;
            out.clear();
            for word in &src[at..at + 3] {
                out.push(SpokenWord { text: word.text.clone(), start: cursor, end: cursor + 0.2 });
                cursor += 0.22;
            }
        }
        out
    };
    let mut across_hits = 0usize;
    let mut skipped_hits = 0usize;
    for case in 0..3000 {
        let same_media = next(&mut seed, 3) != 0;
        let long_left = next(&mut seed, 2) == 0;
        let has_skipped = same_media && next(&mut seed, 3) != 0;
        let left_len = if long_left { 2500 + next(&mut seed, 4500) as i64 } else { 400 + next(&mut seed, 1600) as i64 };
        let gap_len = if has_skipped { 500 + next(&mut seed, 3000) as i64 } else { 0 };
        let right_len = 500 + next(&mut seed, 3000) as i64;
        let left_in = next(&mut seed, 2000) as i64;
        let left_out = left_in + left_len;
        let right_in = if same_media {
            if has_skipped { left_out + gap_len } else { next(&mut seed, left_out as usize + 1) as i64 }
        } else {
            next(&mut seed, 2000) as i64
        };
        let dur = Time::from_millis((left_out + gap_len + right_len + 5000).max(right_in + right_len + 1000));
        let make_item = |id: &str, media: &str, start, end, src_in| Item {
            id: id.into(), name: id.into(),
            start: Time::from_millis(start), end: Time::from_millis(end),
            content: Content::Audio {
                media: media.into(), src_in: Time::from_millis(src_in),
                gain: Gain::UNITY, speed: Default::default(),
            },
            hidden: false, z_index: 0.0, unsupported: Default::default(),
        };
        let right_media = if same_media { "a" } else { "b" };
        let project = Project {
            id: "p".into(), name: "p".into(),
            canvas: plastic_core::model::Canvas { width: 32, height: 32, fps: 30, sample_rate: 48_000 },
            media: ["a", "b"].into_iter().map(|id| (id.into(), plastic_core::model::Media {
                name: id.into(), path: format!("{id}.wav").into(),
                kind: MediaKind::Audio { duration: dur },
            })).collect(),
            tracks: vec![plastic_core::model::Track {
                id: "t".into(), name: "Dialogue".into(), kind: TrackKind::Audio,
                items: vec![
                    make_item("left", "a", 0, left_len, left_in),
                    make_item("right", right_media, left_len, left_len + right_len, right_in),
                ],
                visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
            }],
            provenance: None, markers: Vec::new(),
        };
        let mut audible = clips(&project);
        audible.sort_unstable_by_key(|c| (c.track, c.item.start, c.item.id.as_str()));
        let joins = plan_retake_windows(&project, &audible);
        let Some(join) = joins.first() else { continue };
        let mut full: BTreeMap<&str, BTreeMap<SourceWindow, Vec<SpokenWord>>> = BTreeMap::new();
        let left_words = random_words(&mut seed, join.left_window, None);
        let context_words = if join.left_context == join.left_window {
            left_words.clone()
        } else {
            let mut ctx = random_words(&mut seed, join.left_context, Some(&left_words));
            // Occasionally keep the same tail words in the longer context window.
            if next(&mut seed, 2) == 0 {
                ctx.extend(left_words.iter().cloned());
            }
            ctx
        };
        let right_words = random_words(&mut seed, join.right_window, Some(&left_words));
        full.entry(join.left.media).or_default().insert(join.left_window, left_words);
        full.entry(join.left.media).or_default().insert(join.left_context, context_words.clone());
        full.entry(join.right.media).or_default().insert(join.right_window, right_words);
        if let Some(skipped) = join.skipped {
            let skipped_words = random_words(&mut seed, skipped, Some(&context_words));
            full.entry(join.left.media).or_default().insert(skipped, skipped_words);
        }

        let mut staged: BTreeMap<&str, BTreeMap<SourceWindow, Vec<SpokenWord>>> = BTreeMap::new();
        for follow_up in [false, true] {
            for (media, windows) in stage_retake_windows(&joins, &staged, follow_up) {
                for window in windows {
                    assert!(
                        !staged.get(media).is_some_and(|m| m.contains_key(&window)),
                        "case {case}: window {window:?} requested twice",
                    );
                    let decoded = full[media][&window].clone();
                    staged.entry(media).or_default().insert(window, decoded);
                }
            }
        }
        let eval = |source: &BTreeMap<&str, BTreeMap<SourceWindow, Vec<SpokenWord>>>| {
            let get = |m, w| source.get(m).and_then(|d| d.get(&w)).map(Vec::as_slice).unwrap_or_default();
            join.repeated(
                get(join.left.media, join.left_window),
                get(join.right.media, join.right_window),
                get(join.left.media, join.left_context),
                join.skipped.map_or(&[][..], |w| get(join.left.media, w)),
                |_, _, _| None,
            ).map(|take| (
                serde_json::to_value(&take).unwrap(),
                take.concern,
                take.first_bounds,
                take.last_bounds,
                take.last_timeline,
            ))
        };
        let expected = eval(&full);
        let actual = eval(&staged);
        assert_eq!(actual, expected, "case {case} diverged between full and staged reading");
        match expected.as_ref().and_then(|item| item.0["evidence"].as_str()) {
            Some("across_join") => across_hits += 1,
            Some("skipped_source") => skipped_hits += 1,
            _ => {}
        }
    }
    assert!(across_hits > 25 && skipped_hits > 25, "property test hit too few matches: across={across_hits}, skipped={skipped_hits}");
}

use crate::model::{Content, Project};
use crate::transcript::{Heard, align_transcript, generated_stem, legacy_stem_sources, legacy_stem_sources_for};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_REVISIONS: usize = 20;
const TRANSACTION_FILE: &str = ".project-transaction.json";
const SOURCE_FILE: &str = "timeline.tsx";
const SOURCE_SLOT_PREFIX: &str = ".timeline.tsx.txn-";
pub const WRITER_ENV: &str = "PLASTIC_WRITER";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectTransaction {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    project_before: Option<Vec<u8>>,
    sidecar_before: Option<Vec<u8>>,
    history_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_before: Option<Vec<u8>>,
    #[serde(default, rename = "source_changed", skip_serializing)]
    _legacy_source_changed: bool,
    #[serde(default, rename = "source_after", skip_serializing)]
    _legacy_source_after: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_slot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_restore_after: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legacy_source_phase: Option<LegacySourcePhase>,
}

/// A project transaction may have committed even though its follow-up cleanup failed.
/// Callers publishing referenced assets must preserve them for this error class.
#[derive(Debug)]
pub struct PostCommitError {
    cause: anyhow::Error,
    rollback_error: Option<anyhow::Error>,
}

impl std::fmt::Display for PostCommitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "project update may have committed; post-commit cleanup failed: {:#}", self.cause)?;
        if let Some(error) = &self.rollback_error {
            write!(f, "; rollback also failed: {error:#}")?;
        }
        Ok(())
    }
}

impl std::error::Error for PostCommitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.cause.as_ref())
    }
}

fn post_commit_error(cause: anyhow::Error, rollback_error: Option<anyhow::Error>) -> anyhow::Error {
    anyhow::Error::new(PostCommitError { cause, rollback_error })
}

/// Whether a failed history write may already have published its project manifest.
pub fn is_post_commit_error(error: &anyhow::Error) -> bool {
    error.downcast_ref::<PostCommitError>().is_some()
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum LegacySourcePhase { Claiming, RestoreBefore, PreserveClaimed }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub rev: u64,
    pub label: String,
    pub at_unix_ms: u64,
    pub items: usize,
    pub duration_secs: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateId {
    project: String,
    transcript: Option<String>,
}

impl StateId {
    fn new(project: &[u8], transcript: Option<&[u8]>) -> Self {
        let digest = |bytes: &[u8]| hex::encode(Sha256::digest(bytes));
        Self { project: digest(project), transcript: transcript.map(digest) }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Transition {
    pub before: StateId,
    pub after: StateId,
}

#[derive(Serialize, Deserialize)]
pub struct HistoryEntry {
    #[serde(flatten)]
    pub revision: Revision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    catalog_only: bool,
}

pub struct HistorySnapshot {
    pub project: Project,
    pub revision: String,
    pub state: StateId,
    pub history: Vec<HistoryEntry>,
}

/// Saves `p` to `dir` AND records the PREVIOUS project.json (if any) as a revision first.
/// Returns the new revision number recorded (None if there was no previous file).
pub fn save_with_history(p: &Project, dir: &Path, label: &str) -> Result<Option<u64>> {
    save_with_history_if_revision(p, dir, label, None)
}

/// `save_with_history` that first checks project.json is still at `expected` (a revision from
/// `Project::load_revision`). The check, the history record and the write happen under one writer lock,
/// so no other save can land in between. A stale revision changes nothing.
pub fn save_with_history_if_revision(p: &Project, dir: &Path, label: &str, expected: Option<&str>) -> Result<Option<u64>> {
    save_with_history_and_file(p, dir, label, expected, None)
}

/// Save with explicit attribution instead of inheriting the caller's environment.
pub fn save_with_history_if_revision_as(p: &Project, dir: &Path, label: &str, expected: Option<&str>, writer: Option<&str>) -> Result<Option<u64>> {
    save_with_history_and_file_as(p, dir, label, expected, None, writer)
}

/// `save_with_history_if_revision` that also publishes `file` (a name in `dir` and its bytes, e.g. transcript.json)
/// under the same lock: the bytes go to a temp file first and are renamed into place only after the project saved,
/// so a save that loses the revision check leaves both the project and that file unchanged.
pub fn save_with_history_and_file(p: &Project, dir: &Path, label: &str, expected: Option<&str>, file: Option<(&str, &[u8])>) -> Result<Option<u64>> {
    save_with_history_and_file_as(p, dir, label, expected, file, environment_writer().as_deref())
}

fn save_with_history_and_file_as(p: &Project, dir: &Path, label: &str, expected: Option<&str>, file: Option<(&str, &[u8])>, writer: Option<&str>) -> Result<Option<u64>> {
    // Validate and serialize before recording history so rejected models cannot prune or mutate it.
    let project_after = project_bytes(p)?;
    if let Some((name, _)) = file {
        validate_transcript_sidecar(name)?;
    }
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    let current = read_if_exists(&dir.join("project.json"))?;
    if let Some(want) = expected {
        let now = current.as_deref().map(crate::merge::revision).context("project no longer exists; re-read it and retry")?;
        if now != want {
            bail!("project changed since revision {want} (now {now}); re-read it and retry");
        }
    }
    ensure_compatible_update(current.as_deref(), p)?;
    let source = read_source_file(&dir.join(SOURCE_FILE))?;
    let rev = match current {
        Some(bytes) => Some(record(dir, &bytes, label, writer, &project_after, file.map(|(_, bytes)| Some(bytes)))?),
        None => None,
    };
    transact_locked(dir, &project_after, file.map(|(_, bytes)| Some(bytes.to_vec())), rev, source.as_ref())?;
    prune_history(dir)?;
    Ok(rev)
}

/// Atomically replaces `transcript.json` only if its project still has `expected` revision.
pub fn write_sidecar_if_revision(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    expected: &str,
    expected_sidecar: Option<&[u8]>,
) -> Result<()> {
    validate_transcript_sidecar(name)?;
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    let path = dir.join("project.json");
    let current = read_if_exists(&path)?.context("project no longer exists; re-read it and retry")?;
    ensure_compatible_existing(&current)?;
    let now = crate::merge::revision(&current);
    if now != expected {
        bail!("project changed since revision {expected} (now {now}); re-read it and retry");
    }
    let current_sidecar = read_sidecar_locked(dir)?;
    if current_sidecar.as_deref() != expected_sidecar {
        bail!("transcript changed while the operation was running; re-read it and retry");
    }
    let corrected = transcript_with_spelling(current_sidecar.as_deref(), bytes)?;
    write_atomic(dir, name, corrected.as_deref().unwrap_or(bytes))
}

const ORIGINAL_SPELLING: &str = "plastic_original_spelling";

/// Keep the recognizer's spelling with the corrected row, so history restores both.
pub fn remember_transcript_spelling(rows: &mut [Value], span: Range<usize>) {
    if rows[span.start]["src"].is_null() || rows[span.start]["media"].is_null() {
        return;
    }
    let original = rows[span.clone()].iter()
        .filter_map(|row| row[ORIGINAL_SPELLING].as_str().or_else(|| row["text"].as_str()))
        .collect::<Vec<_>>().join(" ");
    rows[span.start][ORIGINAL_SPELLING] = Value::String(original);
}

/// Reapply explicit spelling edits only to a unique match on the same source clock.
pub fn transcript_with_spelling(previous: Option<&[u8]>, fresh: &[u8]) -> Result<Option<Vec<u8>>> {
    let Some(previous) = previous else { return Ok(None) };
    let Ok(previous) = serde_json::from_slice::<Vec<Value>>(previous) else { return Ok(None) };
    let corrections: Vec<_> = previous.iter().filter_map(|row| {
        Some((row["media"].as_str()?, bounds(row)?, row["text"].as_str()?, row[ORIGINAL_SPELLING].as_str()?))
    }).collect();
    if corrections.is_empty() { return Ok(None); }
    let mut rows: Vec<Value> = serde_json::from_slice(fresh)?;
    let key = |text: &str| text.chars().filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase).collect::<String>();
    let keys: Vec<_> = rows.iter().map(|row| key(row["text"].as_str().unwrap_or_default())).collect();
    let clocks: Vec<_> = rows.iter().map(bounds).collect();
    let mut matches = Vec::new();
    // Recognition can shift a word boundary slightly on a new decode.
    const SLOP: f64 = 0.080;
    for (media, (start, end), text, original) in corrections {
        let (raw, corrected) = (key(original), key(text));
        if raw.is_empty() || corrected.is_empty() { continue; }
        let mut spans = (0..rows.len()).filter(|&i| {
            rows[i]["media"].as_str() == Some(media)
                && clocks[i].is_some_and(|(a, _)| (a - start).abs() <= SLOP)
        }).flat_map(|i| {
            let (raw, corrected) = (&raw, &corrected);
            let (rows, keys, clocks) = (&rows, &keys, &clocks);
            let mut spelling = String::new();
            (i..rows.len()).map_while(move |j| {
                let (_, b) = clocks[j]?;
                if rows[j]["media"].as_str() != Some(media) || b > end + SLOP {
                    return None;
                }
                spelling.push_str(&keys[j]);
                if !raw.starts_with(&spelling) && !corrected.starts_with(&spelling) {
                    return None;
                }
                Some(((spelling == *raw || spelling == *corrected) && (b - end).abs() <= SLOP)
                    .then_some((i, j + 1)))
            }).flatten()
        });
        if let Some((a, b)) = spans.next()
            && spans.next().is_none() {
            matches.push((a, b, text, original));
        }
    }
    matches.sort_by_key(|&(a, b, _, _)| (a, b));
    let mut changed = false;
    for (i, &(a, b, text, original)) in matches.iter().enumerate().rev() {
        if matches[..i].iter().any(|&(_, stop, _, _)| stop > a)
            || matches.get(i + 1).is_some_and(|&(start, _, _, _)| start < b) {
            continue;
        }
        rows[a]["text"] = Value::String(text.into());
        rows[a][ORIGINAL_SPELLING] = Value::String(original.into());
        if b > a + 1 {
            rows[a]["end"] = rows[b - 1]["end"].clone();
            rows[a]["src"][1] = rows[b - 1]["src"][1].clone();
            rows.drain(a + 1..b);
        }
        changed = true;
    }
    if changed { Ok(Some(serde_json::to_vec_pretty(&rows)?)) } else { Ok(None) }
}

fn bounds(row: &Value) -> Option<(f64, f64)> {
    Some((row["src"][0].as_f64()?, row["src"][1].as_f64()?))
}

pub fn read_sidecar(dir: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    validate_transcript_sidecar(name)?;
    read_snapshot_file(dir, name)
}

/// Saves a project and its derived sidecar under the same writer lock after checking the snapshot revision.
pub fn save_with_history_and_sidecar_if_revision(
    p: &Project,
    dir: &Path,
    label: &str,
    expected: &str,
    name: &str,
    bytes: &[u8],
    expected_sidecar: Option<&[u8]>,
) -> Result<Option<u64>> {
    validate_transcript_sidecar(name)?;
    let project_after = project_bytes(p)?;
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    let current = read_if_exists(&dir.join("project.json"))?
        .context("project no longer exists; re-read it and retry")?;
    let now = crate::merge::revision(&current);
    if now != expected {
        bail!("project changed since revision {expected} (now {now}); re-read it and retry");
    }
    ensure_compatible_update(Some(&current), p)?;
    let current_sidecar = read_sidecar_locked(dir)?;
    if current_sidecar.as_deref() != expected_sidecar {
        bail!("transcript changed while the operation was running; re-read it and retry");
    }
    let source = read_source_file(&dir.join(SOURCE_FILE))?;
    let rev = record(dir, &current, label, environment_writer().as_deref(), &project_after, Some(Some(bytes)))?;
    transact_locked(dir, &project_after, Some(Some(bytes.to_vec())), Some(rev), source.as_ref())?;
    prune_history(dir)?;
    Ok(Some(rev))
}

/// Saves a timeline edit and decides whether its transcript remains valid from the locked old snapshot.
pub fn save_timeline_if_revision(p: &Project, dir: &Path, label: &str, expected: &str) -> Result<bool> {
    save_timeline_if_revision_as(p, dir, label, expected, environment_writer().as_deref())
}

/// Save a timeline edit with explicit attribution instead of inheriting the environment.
pub fn save_timeline_if_revision_as(p: &Project, dir: &Path, label: &str, expected: &str, writer: Option<&str>) -> Result<bool> {
    save_guarded_timeline(p, dir, label, expected, writer, None)
}

/// Apply a watched source only if both the project and the captured edit are still current.
pub fn save_timeline_if_source(
    p: &Project, dir: &Path, label: &str, expected: &str, source: &[u8],
) -> Result<bool> {
    save_guarded_timeline(p, dir, label, expected, None, Some(source))
}

fn save_guarded_timeline(
    p: &Project, dir: &Path, label: &str, expected: &str, writer: Option<&str>, source: Option<&[u8]>,
) -> Result<bool> {
    let project_after = project_bytes(p)?;
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    let current_bytes = read_if_exists(&dir.join("project.json"))?
        .context("project no longer exists; re-read it and retry")?;
    let now = crate::merge::revision(&current_bytes);
    if now != expected {
        bail!("project changed since revision {expected} (now {now}); re-read it and retry");
    }
    let source_before = read_source_file(&dir.join(SOURCE_FILE))?;
    if let Some(expected) = source
        && source_before.as_ref().is_none_or(|saved| saved.bytes != expected)
    {
        bail!("timeline.tsx changed while applying; re-read it and retry");
    }
    let current = Project::from_bytes(&current_bytes).context("parse current project")?;
    crate::compat::check_project(&current)?;
    crate::compat::check_project(p)?;
    if current == *p { return Ok(false); }
    let transcript = read_sidecar_locked(dir)?;
    let sidecar_after = transcript_after_edit(dir, transcript.as_deref(), &current, p)?;
    let rev = record(dir, &current_bytes, label, writer, &project_after, sidecar_after.as_ref().map(|after| after.as_deref()))?;
    transact_locked(dir, &project_after, sidecar_after, Some(rev), source_before.as_ref())?;
    prune_history(dir)?;
    Ok(true)
}

fn transcript_after_edit(dir: &Path, bytes: Option<&[u8]>, before: &Project, after: &Project) -> Result<Option<Option<Vec<u8>>>> {
    let Some(bytes) = bytes else { return Ok(None) };
    let Ok(mut words) = serde_json::from_slice::<Vec<Heard>>(bytes) else { return Ok(Some(None)) };
    let corrected = correct_transcript_words(before, after, &mut words);
    if words.is_empty() || !words.iter().all(|word| {
        word.media.as_ref().is_some_and(|id| word.src.is_some() && before.media.get(id) == after.media.get(id))
    }) {
        if corrected && crate::plan::audio_segments_with_solo(before) == crate::plan::audio_segments_with_solo(after) {
            return Ok(Some(Some(update_transcript_json(bytes, &words)?)));
        }
        return Ok(Some(None));
    }
    let mut changed = corrected;
    for word in &mut words {
        let count = word.aligned.len();
        word.aligned.retain(|id| before.media.get(id) == after.media.get(id));
        changed |= word.aligned.len() != count;
    }
    for (stem, source) in legacy_stem_sources(before) {
        if before.media.get(stem) == after.media.get(stem) {
            changed |= align_transcript(&mut words, source, stem);
        }
    }
    changed |= recover_legacy_stem_links_from(dir, after, &mut words, || list_all_unlocked(dir));
    Ok(if changed { Some(Some(update_transcript_json(bytes, &words)?)) } else { None })
}

fn update_transcript_json(bytes: &[u8], words: &[Heard]) -> Result<Vec<u8>> {
    let mut original: Vec<serde_json::Value> = serde_json::from_slice(bytes)?;
    for (entry, word) in original.iter_mut().zip(words) {
        if let Some(fields) = entry.as_object_mut() {
            fields.insert("text".into(), serde_json::Value::String(word.text.clone()));
            if word.aligned.is_empty() {
                fields.remove("aligned");
            } else {
                fields.insert("aligned".into(), serde_json::to_value(&word.aligned)?);
            }
        } else {
            *entry = serde_json::to_value(word)?;
        }
    }
    Ok(serde_json::to_vec_pretty(&original)?)
}

fn correct_transcript_words(before: &Project, after: &Project, transcript: &mut [Heard]) -> bool {
    if before.tracks.iter().flat_map(|track| &track.items)
        .any(|item| item.content.sound().is_some_and(|(_, _, _, speed)| speed.constant(&item.id).is_err()))
    {
        return false;
    }
    let captions: BTreeMap<_, _> = after.tracks.iter().flat_map(|track| &track.items)
        .filter_map(|item| match &item.content {
            Content::Caption { words, .. } => Some((item.id.as_str(), (item.start, words))),
            _ => None,
        }).collect();
    let corrections: Vec<_> = before.tracks.iter().flat_map(|track| &track.items).filter_map(|item| {
        let Content::Caption { words, .. } = &item.content else { return None };
        let &(start, new) = captions.get(item.id.as_str())?;
        (item.start == start && words.len() == new.len()).then_some((start, words, new))
    }).flat_map(|(start, before, after)| before.iter().zip(after).enumerate().filter_map(move |(i, (old, new))| {
        // The editor can retime a replacement word. Match its old source
        // timing, but do not interpret a moved existing word as a correction.
        let unambiguous_replacement = || {
            !before.iter().enumerate().any(|(j, w)| j != i && w.text == new.text)
                && !after.iter().enumerate().any(|(j, w)| j != i && w.text == old.text)
        };
        (old.text != new.text && ((old.start == new.start && old.end == new.end) || unambiguous_replacement())).then_some((
            old.text.as_str(), new.text.as_str(), (start + old.start).secs(), (start + old.end).secs(),
        ))
    })).collect();
    if corrections.is_empty() { return false; }
    let sr = f64::from(before.canvas.sample_rate);
    let segments = crate::plan::audio_clips_with_solo(before);
    let same = |a: f64, b: f64| (a - b).abs() <= 0.003;
    let mut changes = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for (old, new, start, end) in corrections {
        let mut matches = transcript.iter().enumerate().filter(|(_, word)| {
            if word.text != old { return false; }
            match (word.media.as_deref(), word.src) {
                (None, None) => same(word.start, start) && same(word.end, end),
                (Some(media), Some((from, to))) =>
                    before.media.get(media) == after.media.get(media) && segments.iter().any(|seg| {
                        if seg.media != media && !word.aligned.contains(&seg.media) { return false; }
                        let left = seg.dst_start as f64 / sr;
                        let right = seg.dst_end as f64 / sr;
                        if start < left - 0.003 || start >= right { return false; }
                        let source = |t: f64| seg.src_start as f64 / sr + (t - left) * f64::from(seg.rate);
                        same(from, source(start)) && same(to, source(end))
                    }),
                _ => false,
            }
        }).map(|(i, _)| i);
        if let Some(i) = matches.next() && matches.next().is_none()
            && changes.insert(i, new).is_some_and(|previous| previous != new) {
            conflicts.insert(i);
        }
    }
    let mut changed = false;
    for (i, text) in changes {
        if !conflicts.contains(&i) {
            transcript[i].text = text.to_owned();
            changed = true;
        }
    }
    changed
}

/// Recover old links for projects edited before saves started persisting them.
pub fn recover_legacy_stem_links(dir: &Path, p: &Project, words: &mut [Heard]) {
    recover_legacy_stem_links_from(dir, p, words, || with_project_snapshot(dir, || list_all_unlocked(dir)));
}

fn recover_legacy_stem_links_from(
    dir: &Path, p: &Project, words: &mut [Heard], revisions: impl FnOnce() -> Result<Vec<Revision>>,
) -> bool {
    let labels = ["dialogue", "deecho"];
    let known = legacy_stem_sources(p);
    let mut by_source: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for word in words.iter().filter(|w| w.src.is_some()) {
        if let Some(source) = word.media.as_deref() { by_source.entry(source).or_default().push(word); }
    }
    let missing = possible_stem_sources(p, &known, &labels).into_iter().filter(|&(stem, source)| {
        by_source.get(source).is_some_and(|words| words.iter().any(|w| !w.aligned.iter().any(|id| id == stem)))
    }).collect();
    historical_stem_sources(dir, p, missing, &labels, revisions, |old, source| p.media.get(source) == old.media.get(source)).into_iter()
        .fold(false, |changed, (stem, source)| align_transcript(words, source, stem) || changed)
}

pub fn verified_stem_sources<'a>(dir: &Path, p: &'a Project, labels: &[&str]) -> BTreeMap<&'a str, &'a str> {
    let mut links = legacy_stem_sources_for(p, labels);
    let missing = possible_stem_sources(p, &links, labels);
    let mut comparisons = BTreeMap::new();
    links.extend(historical_stem_sources(dir, p, missing, labels, || with_project_snapshot(dir, || list_all_unlocked(dir)), |old, source| {
        let Some(current) = p.media.get(source) else { return false };
        let Some(previous) = old.media.get(source) else { return false };
        if current == previous { return true; }
        if current.kind != previous.kind { return false; }
        let Some(paths) = p.media_path(dir, source).zip(old.media_path(dir, source)) else { return false };
        *comparisons.entry(paths).or_insert_with_key(|(a, b)| same_file_contents(a, b).unwrap_or(false))
    }));
    links
}

fn same_file_contents(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::{BufRead, BufReader};
    let (am, bm) = (std::fs::metadata(a)?, std::fs::metadata(b)?);
    if !am.is_file() || !bm.is_file() || am.len() != bm.len() { return Ok(false); }
    let (mut a, mut b) = (BufReader::new(std::fs::File::open(a)?), BufReader::new(std::fs::File::open(b)?));
    loop {
        let (left, right) = (a.fill_buf()?, b.fill_buf()?);
        let count = left.len().min(right.len());
        if count == 0 { return Ok(left.is_empty() && right.is_empty()); }
        if left[..count] != right[..count] { return Ok(false); }
        a.consume(count);
        b.consume(count);
    }
}

fn possible_stem_sources<'a>(p: &'a Project, known: &BTreeMap<&str, &str>, labels: &[&str]) -> BTreeSet<(&'a str, &'a str)> {
    p.media.keys().map(String::as_str).filter(|stem| !known.contains_key(stem)).flat_map(|stem| {
        labels.iter().filter_map(move |label| {
            let (source, _) = stem.rsplit_once(&format!("-{label}"))?;
            let (source, _) = p.media.get_key_value(source)?;
            generated_stem(p, source, stem, label).then_some((stem, source.as_str()))
        })
    }).collect()
}

fn historical_stem_sources<'a>(
    dir: &Path, p: &'a Project, mut missing: BTreeSet<(&'a str, &'a str)>, labels: &[&str],
    revisions: impl FnOnce() -> Result<Vec<Revision>>, mut same_source: impl FnMut(&Project, &str) -> bool,
) -> BTreeMap<&'a str, &'a str> {
    let mut recovered = BTreeMap::new();
    if missing.is_empty() { return recovered; }
    let Ok(history) = revisions() else { return recovered };
    for rev in history {
        let Ok(bytes) = std::fs::read(revs_dir(dir).join(format!("{}.json", rev.rev))) else { continue };
        let Ok(old) = Project::from_bytes(&bytes) else { continue };
        let links = legacy_stem_sources_for(&old, labels);
        missing.retain(|&(stem, source)| {
            if links.get(stem) == Some(&source) && p.media.get(stem) == old.media.get(stem)
                && same_source(&old, source)
            {
                recovered.insert(stem, source);
                false
            } else {
                true
            }
        });
        if missing.is_empty() { break; }
    }
    recovered
}

/// Exclusive lock on `dir/.project.lock`, held by every project.json writer. The lock file is never
/// replaced, unlike project.json, so all writers lock the same inode.
pub(crate) fn lock_project(dir: &Path) -> Result<std::fs::File> {
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    lock_existing_project(dir)
}

pub(crate) fn lock_existing_project(dir: &Path) -> Result<std::fs::File> {
    let path = dir.join(".project.lock");
    let file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&path).with_context(|| format!("open {}", path.display()))?;
    file.lock().with_context(|| format!("lock {}", path.display()))?;
    Ok(file)
}

pub(crate) fn lock_writer(dir: &Path) -> Result<(std::fs::File, std::fs::File)> {
    let project = lock_project(dir)?;
    let editor = crate::external_writer::acquire(dir)?;
    // Tuple fields drop in order: release editor admission before allowing a
    // newly queued writer/registrar to acquire the project lock.
    Ok((editor, project))
}

/// Serialize publication of project-owned assets with project writers and
/// editor admission. The closure must only publish staged files: do not read a
/// stable project snapshot or start a history transaction while this lock is held.
pub fn with_asset_write<T>(dir: &Path, publish: impl FnOnce() -> Result<T>) -> Result<T> {
    let _locks = lock_writer(dir)?;
    recover_project_locked(dir)?;
    let current = read_if_exists(&dir.join("project.json"))?
        .context("project no longer exists; re-read it and retry")?;
    ensure_compatible_existing(&current)?;
    publish()
}

/// Existing envelopes are checked only when they decode as a project or carry
/// a typed compatibility error. Preserve repair/undo behavior for unrelated
/// corrupt project bytes that older code could still replace.
pub(crate) fn ensure_compatible_existing(bytes: &[u8]) -> Result<()> {
    match Project::from_bytes(bytes) {
        Ok(project) => crate::compat::check_project(&project),
        Err(error) if error.is::<crate::compat::IncompatibleProject>() => Err(error),
        Err(_) => Ok(()),
    }
}

fn ensure_compatible_update(current: Option<&[u8]>, candidate: &Project) -> Result<()> {
    if let Some(current) = current {
        ensure_compatible_existing(current)?;
    }
    crate::compat::check_project(candidate)?;
    Ok(())
}

/// Reads project bytes from a stable project snapshot.
pub(crate) fn read_project_snapshot(dir: &Path) -> Result<Vec<u8>> {
    let path = dir.join("project.json");
    read_snapshot_file(dir, "project.json")?.with_context(|| format!("read {}", path.display()))
}

/// Read the editable bundle source after any interrupted save has been recovered.
pub fn read_timeline_source(dir: &Path) -> Result<String> {
    let bytes = read_snapshot_file(dir, SOURCE_FILE)?
        .with_context(|| format!("read {}: file does not exist", dir.join(SOURCE_FILE).display()))?;
    String::from_utf8(bytes).with_context(|| format!("read {} as UTF-8", dir.join(SOURCE_FILE).display()))
}

/// Reads a regular project file or sidecar under the shared project lock. Older read-only project
/// directories without a lock file use a marker/lock double-check without creating files.
fn read_snapshot_file(dir: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    let path = dir.join(name);
    with_project_snapshot(dir, || read_snapshot_regular_file(&path))
}

fn with_project_snapshot<T>(dir: &Path, read: impl Fn() -> Result<T>) -> Result<T> {
    let lock_path = dir.join(".project.lock");
    let journal_path = dir.join(TRANSACTION_FILE);
    loop {
        match std::fs::symlink_metadata(&lock_path) {
            Ok(meta) => {
                if !meta.is_file() {
                    bail!("project lock is not a regular file: {}", lock_path.display());
                }
                let lock = std::fs::OpenOptions::new()
                    .read(true)
                    .open(&lock_path)
                    .with_context(|| format!("open {}", lock_path.display()))?;
                lock.lock_shared().with_context(|| format!("read-lock {}", lock_path.display()))?;
                if journal_path.exists() {
                    drop(lock);
                    let _locks = lock_writer(dir)?;
                    recover_project_locked(dir)?;
                    continue;
                }
                return read();
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                // Legacy read-only projects have no lock file. If a writer creates one while
                // this read is in flight, or a transaction marker appears, retry under its lock.
                if journal_path.exists() {
                    let _locks = lock_writer(dir)?;
                    recover_project_locked(dir)?;
                    continue;
                }
                let snapshot = read();
                if lock_path.exists() || journal_path.exists() {
                    continue;
                }
                return snapshot;
            }
            Err(error) => return Err(error).with_context(|| format!("check {}", lock_path.display())),
        }
    }
}

fn read_snapshot_regular_file(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => bail!("snapshot is not a regular file: {}", path.display()),
        Ok(_) => std::fs::read(path).map(Some).with_context(|| format!("read {}", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("check {}", path.display())),
    }
}

pub(crate) fn recover_project_locked(dir: &Path) -> Result<()> {
    recover_transaction(dir).map(|_| ())
}

fn recover_transaction(dir: &Path) -> Result<Option<PathBuf>> {
    let journal = dir.join(TRANSACTION_FILE);
    let Some(bytes) = read_if_exists(&journal)? else { return Ok(None) };
    let mut txn: ProjectTransaction = serde_json::from_slice(&bytes).context("parse project transaction journal")?;
    if txn.source_slot.is_none()
        && txn.source_restore_after.is_none()
        && let (Some(before), Some(project_bytes)) = (&txn.source_before, &read_if_exists(&dir.join("project.json"))?)
        && let Ok(project) = Project::from_bytes(project_bytes)
    {
        let revision = crate::merge::revision(project_bytes);
        let expected = project_source(dir, &project, &revision, &[])?;
        let matches_projection = match read_source_file(&dir.join(SOURCE_FILE)) {
            Ok(Some(saved)) => saved.bytes == expected.as_bytes(),
            Ok(None) | Err(_) => false,
        };
        if matches_projection {
            let (name, slot) = create_source_slot(dir)?;
            write_atomic(&slot, "displaced.tsx", before)?;
            sync_directory(&slot)?;
            sync_directory(dir)?;
            txn.source_slot = Some(name);
            txn.source_restore_after = Some(Sha256::digest(expected.as_bytes()).to_vec());
            txn.legacy_source_phase = Some(LegacySourcePhase::Claiming);
            write_atomic(dir, TRANSACTION_FILE, &serde_json::to_vec(&txn).context("upgrade legacy source journal")?)?;
        }
    }
    let slot = txn.source_slot.as_deref().map(|name| open_source_slot(dir, name)).transpose()?;
    if let Some(expected_after) = txn.source_restore_after.as_deref() {
        let slot = slot.as_deref().context("legacy source recovery slot is missing")?;
        let phase = txn.legacy_source_phase.context("legacy source recovery phase is missing")?;
        let retained = restore_legacy_source(dir, slot, expected_after, phase, &journal)?;
        restore_file(dir, "project.json", txn.project_before.as_deref())?;
        restore_file(dir, "transcript.json", txn.sidecar_before.as_deref())?;
        if let Some(rev) = txn.history_revision { remove_revision(dir, rev)?; }
        remove_if_exists(&journal)?;
        if retained {
            return Ok(Some(if path_entry_exists(&slot.join("staged.tsx"))? { slot.join("staged.tsx") } else { slot.join("displaced.tsx") }));
        }
        std::fs::remove_dir(slot).with_context(|| format!("remove empty journal slot {}", slot.display()))?;
        return Ok(None);
    }
    if let Some(slot) = &slot
        && !slot.join("staged.tsx").try_exists()?
    {
        // The consuming rename was the last data write. The live path may
        // already contain another editor save; recovery never touches it here.
        finish_source_transaction(dir, slot, "displaced.tsx", false)?;
        return Ok(None);
    }
    restore_file(dir, "project.json", txn.project_before.as_deref())?;
    restore_file(dir, "transcript.json", txn.sidecar_before.as_deref())?;
    if let Some(rev) = txn.history_revision { remove_revision(dir, rev)?; }
    let Some(slot) = slot else {
        // Old journals cannot prove ownership of the public source path.
        remove_if_exists(&journal)?;
        return Ok(None);
    };
    let displaced = slot.join("displaced.tsx");
    let retained = match displaced.symlink_metadata() {
        Ok(_) => !rename_source_exclusive(&displaced, &dir.join(SOURCE_FILE))
            .context("restore displaced timeline.tsx")?,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(error).with_context(|| format!("check {}", displaced.display())),
    };
    finish_source_transaction(dir, &slot, "staged.tsx", retained)?;
    Ok(retained.then_some(displaced))
}

fn restore_legacy_source(
    dir: &Path, slot: &Path, expected_after: &[u8], mut phase: LegacySourcePhase, journal: &Path,
) -> Result<bool> {
    let live = dir.join(SOURCE_FILE);
    let displaced = slot.join("displaced.tsx");
    let staged = slot.join("staged.tsx");
    match phase {
        LegacySourcePhase::Claiming => {
            if !path_entry_exists(&staged)? {
                #[cfg(test)]
                tests::before_source_publish();
                match rename_source_exclusive(&live, &staged) {
                    Ok(true) => { sync_directory(slot)?; sync_directory(dir)?; }
                    Ok(false) => bail!("legacy source recovery slot is already occupied"),
                    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
                    Err(error) => return Err(error).context("claim legacy timeline.tsx"),
                }
            }
            let Some(bytes) = read_regular_no_follow(&staged)? else {
                phase = LegacySourcePhase::PreserveClaimed;
                persist_legacy_phase(journal, slot, phase)?;
                return restore_legacy_source(dir, slot, expected_after, phase, journal);
            };
            if Sha256::digest(bytes).to_vec() == expected_after {
                phase = LegacySourcePhase::RestoreBefore;
            } else {
                phase = LegacySourcePhase::PreserveClaimed;
            }
            persist_legacy_phase(journal, slot, phase)?;
            restore_legacy_source(dir, slot, expected_after, phase, journal)
        }
        LegacySourcePhase::RestoreBefore => {
            if path_entry_exists(&staged)? {
                let Some(bytes) = read_regular_no_follow(&staged)? else {
                    let preserve = LegacySourcePhase::PreserveClaimed;
                    persist_legacy_phase(journal, slot, preserve)?;
                    return restore_legacy_source(dir, slot, expected_after, preserve, journal);
                };
                if Sha256::digest(bytes).to_vec() != expected_after {
                    let preserve = LegacySourcePhase::PreserveClaimed;
                    persist_legacy_phase(journal, slot, preserve)?;
                    return restore_legacy_source(dir, slot, expected_after, preserve, journal);
                }
                remove_if_exists(&staged)?;
            }
            match rename_source_exclusive(&displaced, &live) {
                Ok(true) => { sync_directory(slot)?; sync_directory(dir)?; Ok(false) },
                Ok(false) => Ok(true),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error).context("restore legacy timeline.tsx"),
            }
        }
        LegacySourcePhase::PreserveClaimed => {
            if !path_entry_exists(&staged)? { return Ok(true); }
            match rename_source_exclusive(&staged, &live) {
                Ok(true) => { sync_directory(slot)?; sync_directory(dir)?; Ok(true) },
                Ok(false) => Ok(true),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
                Err(error) => Err(error).context("preserve edited timeline.tsx"),
            }
        }
    }
}

fn persist_legacy_phase(journal: &Path, slot: &Path, phase: LegacySourcePhase) -> Result<()> {
    let bytes = read_if_exists(journal)?.context("legacy transaction journal disappeared")?;
    let mut txn: ProjectTransaction = serde_json::from_slice(&bytes).context("parse project transaction journal")?;
    txn.legacy_source_phase = Some(phase);
    write_atomic(journal.parent().context("journal has no parent")?, TRANSACTION_FILE,
        &serde_json::to_vec(&txn).context("serialize legacy recovery phase")?)?;
    sync_directory(slot)?;
    Ok(())
}

fn read_regular_no_follow(path: &Path) -> Result<Option<Vec<u8>>> {
    match read_source_file(path) {
        Ok(Some(snapshot)) => Ok(Some(snapshot.bytes)),
        Ok(None) | Err(_) => Ok(None),
    }
}

fn path_entry_exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("check {}", path.display())),
    }
}

struct SourceSnapshot {
    file: std::fs::File,
    bytes: Vec<u8>,
}

impl SourceSnapshot {
    fn matches(&self, claimed: &Self) -> Result<bool> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            // Holding the old descriptor also prevents inode reuse before the claim.
            let before = self.file.metadata()?;
            let after = claimed.file.metadata()?;
            if (before.dev(), before.ino()) != (after.dev(), after.ino()) { return Ok(false); }
        }
        Ok(self.bytes == claimed.bytes)
    }
}

fn read_source_file(path: &Path) -> Result<Option<SourceSnapshot>> {
    match path.symlink_metadata() {
        Ok(meta) if !meta.is_file() => bail!("source is not a regular file: {}", path.display()),
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("check {}", path.display())),
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // Do not follow a link (or block on a FIFO) substituted between stat and open.
    #[cfg(target_os = "macos")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, 0x0100 | 0x0004); // O_NOFOLLOW | O_NONBLOCK
    #[cfg(target_os = "linux")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, 0x20000 | 0x800); // O_NOFOLLOW | O_NONBLOCK
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("open {}", path.display())),
    };
    if !file.metadata()?.is_file() { bail!("source is not a regular file: {}", path.display()); }
    use std::io::Read as _;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).with_context(|| format!("read {}", path.display()))?;
    Ok(Some(SourceSnapshot { file, bytes }))
}

pub(crate) fn sync_directory(dir: &Path) -> Result<()> {
    std::fs::File::open(dir).with_context(|| format!("open directory {} for sync", dir.display()))?
        .sync_all().with_context(|| format!("sync directory {}", dir.display()))
}

fn validate_transcript_sidecar(name: &str) -> Result<()> {
    if name != "transcript.json" {
        bail!("only transcript.json can participate in a project sidecar transaction");
    }
    Ok(())
}

fn read_sidecar_locked(dir: &Path) -> Result<Option<Vec<u8>>> {
    read_regular_file(&dir.join("transcript.json"))
}

fn read_regular_file(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => bail!("cannot invalidate stale transcript: sidecar is not a regular file: {}", path.display()),
        Ok(_) => std::fs::read(path).map(Some).with_context(|| format!("read {}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("check {}", path.display())),
    }
}

fn restore_file(dir: &Path, name: &str, bytes: Option<&[u8]>) -> Result<()> {
    match bytes {
        Some(bytes) => write_atomic(dir, name, bytes),
        None => remove_if_exists(&dir.join(name)),
    }
}

fn project_bytes(p: &Project) -> Result<Vec<u8>> {
    let problems = p.problems();
    if !problems.is_empty() {
        bail!("invalid project:\n{}", problems.join("\n"));
    }
    let file = crate::model::ProjectFile::new(p.clone());
    serde_json::to_vec_pretty(&file).context("serialize project")
}

pub(crate) fn save_project_locked(p: &Project, dir: &Path) -> Result<()> {
    let current = read_if_exists(&dir.join("project.json"))?;
    ensure_compatible_update(current.as_deref(), p)?;
    let source = read_source_file(&dir.join(SOURCE_FILE))?;
    transact_locked(dir, &project_bytes(p)?, None, None, source.as_ref())
}

fn source_notes(source: &str, revision: &str) -> Vec<String> {
    let header = source.split_once("\n\nexport default (\n").map_or("", |(header, _)| header);
    if !header.lines().any(|line| line.strip_prefix("// plastic:rev ") == Some(revision)) {
        return vec![];
    }
    header.lines().filter_map(|line| line.strip_prefix("// ! ").map(str::to_owned)).collect()
}

/// Print canonical source, retaining the diagnostic notes for this saved revision.
pub fn print_source(dir: &Path, p: &Project, revision: &str) -> Result<String> {
    let stored = read_snapshot_file(dir, SOURCE_FILE)?;
    let notes = stored.as_deref().and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(|source| source_notes(source, revision)).unwrap_or_default();
    project_source(dir, p, revision, &notes)
}

/// Publish diagnostics if the project revision and the source observed here stay current.
pub fn refresh_source_if_revision(dir: &Path, expected: &str, notes: &[String]) -> Result<()> {
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    let bytes = std::fs::read(dir.join("project.json"))?;
    if crate::merge::revision(&bytes) == expected {
        ensure_compatible_existing(&bytes)?;
        let source = read_source_file(&dir.join(SOURCE_FILE))?;
        transact_source_locked(dir, None, None, None, source.as_ref(), Some(notes))?;
    }
    Ok(())
}

fn project_source(dir: &Path, p: &Project, revision: &str, notes: &[String]) -> Result<String> {
    let mut source = crate::tsx::print(p, revision);
    let mut luts = Vec::new();
    let lut_dir = dir.join("luts");
    match lut_dir.symlink_metadata() {
        Ok(meta) if meta.is_dir() => {
            for entry in std::fs::read_dir(lut_dir)? {
                let entry = entry?;
                if entry.file_type()?.is_file()
                    && entry.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cube"))
                    && let Ok(name) = entry.file_name().into_string()
                {
                    luts.push(name);
                }
            }
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("read project LUT directory"),
    }
    let mut header = String::new();
    use std::fmt::Write as _;
    if !luts.is_empty() {
        luts.sort_unstable();
        header.push_str("//\n// luts (use a path below as colorGrade.lut.file):\n");
        for name in luts {
            writeln!(header, "//   {}", serde_json::json!(format!("luts/{name}")))?;
        }
    }
    if notes.is_empty() {
        header.push_str("//\n// diagnostics: none\n");
    } else {
        header.push_str("//\n// diagnostics:\n");
        for note in notes {
            writeln!(header, "// ! {}", note.replace(['\r', '\n'], " "))?;
        }
    }
    let start = source.find("//\n// diagnostics: none\n").context("TSX diagnostics header is missing")?;
    source.replace_range(start..start + "//\n// diagnostics: none\n".len(), &header);
    Ok(source)
}

fn transact_locked(
    dir: &Path,
    project_after: &[u8],
    sidecar_after: Option<Option<Vec<u8>>>,
    history_revision: Option<u64>,
    source_before: Option<&SourceSnapshot>,
) -> Result<()> {
    transact_source_locked(dir, Some(project_after), sidecar_after, history_revision, source_before, None)
}

fn transact_source_locked(
    dir: &Path,
    project_after: Option<&[u8]>,
    sidecar_after: Option<Option<Vec<u8>>>,
    history_revision: Option<u64>,
    source_before: Option<&SourceSnapshot>,
    diagnostics: Option<&[String]>,
) -> Result<()> {
    let preparation = (|| {
        let project_before = read_if_exists(&dir.join("project.json"))?;
        let project_bytes = project_after.or(project_before.as_deref()).context("project does not exist")?;
        let project = Project::from_bytes(project_bytes).context("validate project transaction")?;
        let revision = crate::merge::revision(project_bytes);
        let notes = source_before.and_then(|saved| std::str::from_utf8(&saved.bytes).ok())
            .map(|source| source_notes(source, &revision)).unwrap_or_default();
        let source = project_source(dir, &project, &revision, diagnostics.unwrap_or(&notes))?;
        let sidecar_before = read_sidecar_locked(dir)?;
        let (name, slot) = create_source_slot(dir)?;
        let txn = ProjectTransaction {
            project_before, sidecar_before, history_revision, source_before: None,
            _legacy_source_changed: false, _legacy_source_after: None,
            source_slot: Some(name), source_restore_after: None, legacy_source_phase: None,
        };
        write_atomic(&slot, "staged.tsx", source.as_bytes())?;
        sync_directory(dir)?;
        write_atomic(dir, TRANSACTION_FILE, &serde_json::to_vec(&txn).context("serialize project transaction")?)?;
        Ok(slot)
    })();
    let slot = match preparation {
        Ok(prepared) => prepared,
        Err(error) => {
            if let Some(rev) = history_revision { remove_revision(dir, rev)?; }
            return Err(error);
        }
    };
    let result = (|| {
        if let Some(after) = project_after {
            write_atomic(dir, "project.json", after)?;
        }
        if let Some(after) = sidecar_after {
            restore_file(dir, "transcript.json", after.as_deref())?;
        }
        publish_source(dir, &slot, source_before)
    })();
    if let Err(error) = result {
        return match recover_transaction(dir) {
            Ok(Some(retained)) => Err(error.context(format!("displaced timeline.tsx retained at {}", retained.display()))),
            Ok(None) => Err(error),
            Err(rollback_error) => Err(post_commit_error(error, Some(rollback_error))),
        };
    }
    // After publication, an I/O error in cleanup must not discard the revision.
    finish_source_transaction(dir, &slot, "displaced.tsx", false)
        .map_err(|error| post_commit_error(error, None))
}

fn create_source_slot(dir: &Path) -> Result<(String, PathBuf)> {
    static NEXT_SLOT: AtomicU64 = AtomicU64::new(0);
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    loop {
        let n = NEXT_SLOT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{SOURCE_SLOT_PREFIX}{}-{n}", std::process::id());
        let path = dir.join(&name);
        match builder.create(&path) {
            Ok(()) => return Ok((name, path)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).with_context(|| format!("create {}", path.display())),
        }
    }
}

fn open_source_slot(dir: &Path, name: &str) -> Result<PathBuf> {
    let valid = name.strip_prefix(SOURCE_SLOT_PREFIX).and_then(|suffix| suffix.split_once('-'))
        .is_some_and(|(pid, n)| [pid, n].iter().all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())));
    if !valid { bail!("invalid timeline.tsx journal slot: {name}"); }
    let path = dir.join(name);
    if !path.symlink_metadata()?.is_dir() { bail!("invalid timeline.tsx journal slot: {}", path.display()); }
    Ok(path)
}

fn publish_source(dir: &Path, slot: &Path, expected: Option<&SourceSnapshot>) -> Result<()> {
    let live = dir.join(SOURCE_FILE);
    if let Some(expected) = expected {
        // Claim the actual directory entry, then validate it in private. A
        // public-path check followed by a replacing rename cannot do this.
        let displaced = slot.join("displaced.tsx");
        match rename_source_exclusive(&live, &displaced) {
            Ok(true) => {}
            Ok(false) => bail!("timeline.tsx journal slot already has a displaced file"),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                bail!("timeline.tsx changed while applying; re-read it and retry");
            }
            Err(error) => return Err(error).context("claim timeline.tsx"),
        }
        let claimed = read_source_file(&displaced)?.context("read claimed timeline.tsx")?;
        if !expected.matches(&claimed)? {
            bail!("timeline.tsx changed while applying; re-read it and retry");
        }
    }
    // This consuming rename is the commit point. An editor replacing the
    // public file after this point owns the path, even after recovery.
    #[cfg(test)]
    tests::before_source_publish();
    if !rename_source_exclusive(&slot.join("staged.tsx"), &live).context("publish timeline.tsx")? {
        bail!("timeline.tsx changed while applying; re-read it and retry");
    }
    Ok(())
}

fn finish_source_transaction(dir: &Path, slot: &Path, discard: &str, retained: bool) -> Result<()> {
    // Durably resolve both sides of the rename before clearing the journal.
    // In rollback, keep the staged file until the marker is gone: its absence
    // would otherwise be indistinguishable from successful publication.
    sync_directory(slot)?;
    sync_directory(dir)?;
    remove_if_exists(&dir.join(TRANSACTION_FILE))?;
    remove_if_exists(&slot.join(discard))?;
    if !retained {
        std::fs::remove_dir(slot).with_context(|| format!("remove empty journal slot {}", slot.display()))?;
    }
    Ok(())
}

fn rename_source_exclusive(from: &Path, to: &Path) -> std::io::Result<bool> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use std::ffi::{CString, c_char, c_int, c_uint};
        use std::os::unix::ffi::OsStrExt as _;
        #[cfg(target_os = "macos")]
        unsafe extern "C" {
            fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
        }
        #[cfg(target_os = "linux")]
        unsafe extern "C" {
            fn renameat2(from_fd: c_int, from: *const c_char, to_fd: c_int, to: *const c_char, flags: c_uint) -> c_int;
        }
        let from = CString::new(from.as_os_str().as_bytes())?;
        let to = CString::new(to.as_os_str().as_bytes())?;
        // SAFETY: both paths are live, NUL-terminated C strings for the duration of the call.
        #[cfg(target_os = "macos")]
        let rc = unsafe { renamex_np(from.as_ptr(), to.as_ptr(), 0x0000_0004) }; // RENAME_EXCL
        #[cfg(target_os = "linux")]
        let rc = unsafe { renameat2(-100, from.as_ptr(), -100, to.as_ptr(), 1) }; // AT_FDCWD, RENAME_NOREPLACE
        if rc == 0 { return Ok(true); }
        let error = std::io::Error::last_os_error();
        if error.kind() == ErrorKind::AlreadyExists { Ok(false) } else { Err(error) }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (from, to);
        Err(std::io::Error::new(ErrorKind::Unsupported, "exclusive rename is unavailable"))
    }
}

/// Newest first.
pub fn list(dir: &Path) -> Result<Vec<Revision>> {
    with_project_snapshot(dir, || list_unlocked(dir))
}

/// Read the project, transcript identity and history under the same lock.
pub fn load_with_history(dir: &Path) -> Result<HistorySnapshot> {
    let path = dir.join("project.json");
    let (bytes, state, history) = with_project_snapshot(dir, || {
        let bytes = read_snapshot_regular_file(&path)?.with_context(|| format!("read {}", path.display()))?;
        let state = StateId::new(&bytes, read_sidecar_locked(dir)?.as_deref());
        Ok((bytes, state, read_revisions(dir)?))
    })?;
    let project = Project::from_bytes(&bytes).with_context(|| path.display().to_string())?;
    Ok(HistorySnapshot { project, revision: crate::merge::revision(&bytes), state, history })
}

/// Caller holds the project lock, or has verified that no writer lock or transaction exists.
fn list_unlocked(dir: &Path) -> Result<Vec<Revision>> {
    Ok(read_revisions(dir)?.into_iter()
        .filter(|entry| !entry.catalog_only)
        .map(|entry| entry.revision)
        .collect())
}

fn list_all_unlocked(dir: &Path) -> Result<Vec<Revision>> {
    Ok(read_revisions(dir)?.into_iter().map(|entry| entry.revision).collect())
}

fn read_revisions(dir: &Path) -> Result<Vec<HistoryEntry>> {
    let rd = revs_dir(dir);
    rev_numbers(&rd, ".meta.json")?
        .into_iter()
        .rev()
        .map(|n| read_revision(&rd, n)?.with_context(|| format!("missing revision metadata for {n}")))
        .collect()
}

fn read_revision(rd: &Path, rev: u64) -> Result<Option<HistoryEntry>> {
    let path = rd.join(format!("{rev}.meta.json"));
    read_if_exists(&path)?.map(|bytes| {
        serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))
    }).transpose()
}

/// Restores revision `rev` (or the newest when None) as the current project, after recording the current one
/// as a revision labelled "before undo". Returns the restored project.
pub fn undo(dir: &Path, rev: Option<u64>) -> Result<Project> {
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    undo_locked(dir, rev)
}

/// Undo and classify the transcript against both media snapshots under the same writer lock.
pub fn undo_with_transcript_policy(
    dir: &Path,
    rev: Option<u64>,
    validate: impl FnOnce(Option<&Project>, &Project) -> Result<()>,
) -> Result<Project> {
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    undo_with_transcript_policy_locked(dir, rev, environment_writer().as_deref(), false, |_, _, before, restored| validate(before, restored))
}

/// Restore a saved timeline while keeping current source records and project settings.
/// With no `rev`, use the latest save, even if it only changed the media catalog.
pub fn undo_timeline(
    dir: &Path,
    rev: Option<u64>,
    validate: impl FnOnce(Option<&Project>, &Project) -> Result<()>,
) -> Result<Project> {
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    undo_with_transcript_policy_locked(dir, rev, environment_writer().as_deref(), true, |_, _, before, restored| validate(before, restored))
}

/// Restore a revision only if the caller accepts the current history, state and target.
/// The check and restore run under the same writer lock.
pub fn undo_with_history_check(
    dir: &Path,
    rev: u64,
    check: impl FnOnce(&[HistoryEntry], Option<&StateId>, &Project) -> Result<()>,
) -> Result<Project> {
    let _lock = lock_writer(dir)?;
    recover_project_locked(dir)?;
    let history = read_revisions(dir)?;
    undo_with_transcript_policy_locked(dir, Some(rev), None, false, |bytes, transcript, _, restored| {
        let current = bytes.map(|bytes| StateId::new(bytes, transcript));
        check(&history, current.as_ref(), restored)
    })
}

fn undo_with_transcript_policy_locked(
    dir: &Path,
    rev: Option<u64>,
    writer: Option<&str>,
    timeline_only: bool,
    validate: impl FnOnce(Option<&[u8]>, Option<&[u8]>, Option<&Project>, &Project) -> Result<()>,
) -> Result<Project> {
    let source = read_source_file(&dir.join(SOURCE_FILE))?;
    let target = match rev {
        Some(r) => r,
        None => read_revisions(dir)?.first().map(|r| r.revision.rev).context("no history to undo")?,
    };
    let bytes = std::fs::read(revs_dir(dir).join(format!("{target}.json"))).with_context(|| format!("read revision {target}"))?;
    let snapshot = Project::from_bytes(&bytes).with_context(|| format!("revision {target}"))?;
    let current_bytes = read_if_exists(&dir.join("project.json"))?;
    let current = current_bytes.as_deref().map(Project::from_bytes).transpose().context("parse current project")?;
    if let Some(current_bytes) = current_bytes.as_deref() { ensure_compatible_existing(current_bytes)?; }
    crate::compat::check_project(&snapshot)?;
    let mut compatible_media = true;
    let (restored, bytes) = if timeline_only {
        let mut restored = current.clone().context("no current project to restore a timeline into")?;
        // Undoing a removal brings the record back; records the project still has stay as they are now.
        for (id, record) in &snapshot.media {
            restored.media.entry(id.clone()).or_insert_with(|| record.clone());
        }
        compatible_media = snapshot.media.iter().all(|(id, old)| {
            matches!(old.kind, crate::model::MediaKind::Code { .. }) || restored.media.get(id) == Some(old)
        });
        restored.canvas.width = snapshot.canvas.width;
        restored.canvas.height = snapshot.canvas.height;
        restored.canvas.fps = snapshot.canvas.fps;
        restored.tracks = snapshot.tracks;
        restored.markers = snapshot.markers;
        for item in restored.tracks.iter().flat_map(|track| &track.items) {
            if let Content::Code { media, .. } = &item.content && let Some(record) = snapshot.media.get(media) {
                // The code composition belongs to the timeline, not the source library.
                if restored.media.get(media).is_some_and(|current| !matches!(current.kind, crate::model::MediaKind::Code { .. })) {
                    bail!("cannot restore timeline: graphic {media} conflicts with current media");
                }
                restored.media.insert(media.clone(), record.clone());
            }
        }
        let bytes = project_bytes(&restored).context("cannot restore timeline with the current media")?;
        (restored, bytes)
    } else {
        (snapshot, bytes)
    };
    crate::compat::check_project(&restored)?;
    let transcript = read_sidecar_locked(dir)?;
    validate(current_bytes.as_deref(), transcript.as_deref(), current.as_ref(), &restored)?;
    let rd = revs_dir(dir);
    let saved_transcript = if compatible_media { read_snapshot_regular_file(&rd.join(format!("{target}.transcript")))? } else { None };
    let saved_absence = compatible_media && read_snapshot_regular_file(&rd.join(format!("{target}.no-transcript")))?.is_some();
    let sidecar_after = match (&current, saved_transcript, saved_absence) {
        (_, Some(bytes), _) => Some(Some(bytes)),
        (_, None, true) => Some(None),
        (Some(current), None, false) if transcript.as_deref().is_some_and(is_legacy_transcript)
            && crate::plan::audio_segments_with_solo(current) == crate::plan::audio_segments_with_solo(&restored) => None,
        (Some(current), None, false) => transcript_after_edit(dir, transcript.as_deref(), current, &restored)?,
        (None, None, false) => transcript.map(|_| None),
    };
    let history_rev = current_bytes.as_deref().map(|current| {
        record(dir, current, "before undo", writer, &bytes, sidecar_after.as_ref().map(|after| after.as_deref()))
    }).transpose()?;
    transact_locked(dir, &bytes, sidecar_after, history_rev, source.as_ref())?;
    prune_history(dir)?;
    Ok(restored)
}

fn undo_locked(dir: &Path, rev: Option<u64>) -> Result<Project> {
    let source = read_source_file(&dir.join(SOURCE_FILE))?;
    let target = match rev {
        Some(r) => r,
        None => read_revisions(dir)?.first().map(|r| r.revision.rev).context("no history to undo")?,
    };
    let path = revs_dir(dir).join(format!("{target}.json"));
    let bytes = std::fs::read(&path).with_context(|| format!("read revision {target}"))?;
    let restored = Project::from_bytes(&bytes).with_context(|| format!("revision {target}"))?;
    let current_bytes = read_if_exists(&dir.join("project.json"))?;
    if let Some(current) = current_bytes.as_deref() { ensure_compatible_existing(current)?; }
    crate::compat::check_project(&restored)?;
    let history_rev = current_bytes.as_deref().map(|current| {
        record(dir, current, "before undo", environment_writer().as_deref(), &bytes, None)
    }).transpose()?;
    transact_locked(dir, &bytes, None, history_rev, source.as_ref())?;
    prune_history(dir)?;
    Ok(restored)
}

fn revs_dir(dir: &Path) -> PathBuf {
    dir.join(".revs")
}

fn environment_writer() -> Option<String> {
    std::env::var_os(WRITER_ENV).map(|value| value.to_string_lossy().into_owned())
}

fn is_legacy_transcript(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Vec<Heard>>(bytes).is_ok_and(|words| !words.is_empty()
        && words.iter().all(|word| word.media.is_none() && word.src.is_none()))
}

/// Records `bytes` as the next revision. The caller holds the writer lock.
fn record(dir: &Path, bytes: &[u8], label: &str, writer: Option<&str>, after: &[u8], transcript_after: Option<Option<&[u8]>>) -> Result<u64> {
    let rd = revs_dir(dir);
    let rev = rev_numbers(&rd, ".json")?.last().map_or(1, |n| n + 1);
    let (items, duration_secs, catalog_only) = match Project::from_bytes(bytes) {
        Ok(p) => (p.item_count(), p.duration().secs(), Project::from_bytes(after)
            .is_ok_and(|next| is_catalog_only(&p, &next))),
        Err(_) => (0, 0.0, false),
    };
    let writer = writer
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(64).collect());
    let chat = writer.as_deref().is_some_and(|value: &str| value.starts_with("chat:"));
    let transcript = if chat || transcript_after.is_some() { read_sidecar_locked(dir)? } else { None };
    // Only chat undo needs the endpoints to detect writes that bypass history.
    let transition = if chat {
        Some(Transition {
            before: StateId::new(bytes, transcript.as_deref()),
            after: StateId::new(after, transcript_after.unwrap_or(transcript.as_deref())),
        })
    } else {
        None
    };
    let meta = HistoryEntry {
        revision: Revision { rev, label: label.into(), at_unix_ms: now_unix_ms()?, items, duration_secs, writer },
        transition,
        catalog_only,
    };
    write_atomic(&rd, &format!("{rev}.json"), bytes)?;
    let written = (|| {
        if transcript_after.is_some_and(|after| after != transcript.as_deref()) {
            match transcript.as_deref() {
                Some(bytes) => write_atomic(&rd, &format!("{rev}.transcript"), bytes)?,
                None => write_atomic(&rd, &format!("{rev}.no-transcript"), b"")?,
            }
        }
        write_atomic(&rd, &format!("{rev}.meta.json"), &serde_json::to_vec_pretty(&meta).context("serialize revision")?)
    })();
    if let Err(error) = written {
        remove_revision(dir, rev)?;
        return Err(error);
    }
    Ok(rev)
}

fn is_catalog_only(before: &Project, after: &Project) -> bool {
    before.id == after.id && before.name == after.name && before.canvas == after.canvas
        && before.markers == after.markers && before.provenance == after.provenance
        && before.tracks == after.tracks && before.media != after.media
        // The source of a placed graphic belongs to the timeline.
        && before.tracks.iter().flat_map(|track| &track.items).all(|item| match &item.content {
            Content::Code { media, .. } => before.media.get(media) == after.media.get(media),
            _ => true,
        })
}

fn prune_history(dir: &Path) -> Result<()> {
    prune(&revs_dir(dir)).map_err(|error| post_commit_error(error, None))
}

fn remove_revision(dir: &Path, rev: u64) -> Result<()> {
    let rd = revs_dir(dir);
    remove_if_exists(&rd.join(format!("{rev}.json")))?;
    remove_if_exists(&rd.join(format!("{rev}.transcript")))?;
    remove_if_exists(&rd.join(format!("{rev}.no-transcript")))?;
    remove_if_exists(&rd.join(format!("{rev}.meta.json")))
}

fn prune(rd: &Path) -> Result<()> {
    let revisions = rev_numbers(rd, ".json")?.into_iter().rev().map(|rev| {
        Ok((rev, read_revision(rd, rev)?.is_some_and(|entry| entry.catalog_only)))
    }).collect::<Result<Vec<_>>>()?;
    // Keep recent catalog bases and the first base in each retained timeline
    // state's run of catalog edits. A long run must not discard the revision
    // printed immediately after the timeline edit.
    let mut retained = [0; 2];
    for (index, &(n, catalog_only)) in revisions.iter().enumerate() {
        let class = usize::from(catalog_only);
        let keep_anchor = catalog_only && retained[0] <= MAX_REVISIONS
            && revisions.get(index + 1).is_none_or(|&(_, older_is_catalog)| !older_is_catalog);
        if retained[class] >= MAX_REVISIONS && !keep_anchor {
            remove_if_exists(&rd.join(format!("{n}.json")))?;
            remove_if_exists(&rd.join(format!("{n}.transcript")))?;
            remove_if_exists(&rd.join(format!("{n}.no-transcript")))?;
            remove_if_exists(&rd.join(format!("{n}.meta.json")))?;
        }
        retained[class] += 1;
    }
    Ok(())
}

/// Revision numbers of the files in `rd` ending in `suffix`, ascending.
fn rev_numbers(rd: &Path, suffix: &str) -> Result<Vec<u64>> {
    let entries = match std::fs::read_dir(rd) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("read {}", rd.display())),
    };
    let mut revs = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("read {}", rd.display()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(n) = name.strip_suffix(suffix).and_then(|stem| stem.parse::<u64>().ok()) {
            revs.push(n);
        }
    }
    revs.sort_unstable();
    Ok(revs)
}

fn read_if_exists(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {
            if let Some(parent) = path.parent() { sync_directory(parent)?; }
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("remove {}", path.display())),
    }
}

fn now_unix_ms() -> Result<u64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).context("system clock is before 1970")?;
    u64::try_from(elapsed.as_millis()).context("system clock out of range")
}

/// Writes `dir/name` atomically through a unique temp file, as `Project::save` does.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let (tmp, mut writer) = loop {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{name}.{}.{n}.tmp", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(writer) => break (tmp, writer),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("create {}", tmp.display())),
        }
    };
    let result = (|| {
        writer.write_all(bytes).with_context(|| format!("write {}", tmp.display()))?;
        writer.sync_all().with_context(|| format!("sync {}", tmp.display()))?;
        std::fs::rename(&tmp, dir.join(name)).with_context(|| format!("replace {name} in {}", dir.display()))?;
        sync_directory(dir)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Canvas;
    use std::collections::BTreeMap;

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("plastic-history-{name}-{}-{nanos}", std::process::id()))
    }

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).expect("remove history scratch");
        }
    }

    thread_local! {
        static BEFORE_SOURCE_PUBLISH: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
            const { std::cell::RefCell::new(None) };
    }

    pub(super) fn before_source_publish() {
        let action = BEFORE_SOURCE_PUBLISH.with(|hook| hook.borrow_mut().take());
        if let Some(action) = action { action(); }
    }

    #[test]
    fn watched_save_does_not_replace_atomic_editor_save_at_publication() -> Result<()> {
        let dir = Scratch(scratch("watch-publication-race"));
        let original = named("Original");
        original.save(&dir.0)?;
        let (_, revision) = Project::load_revision(&dir.0)?;
        let source = std::fs::read(dir.0.join(SOURCE_FILE))?;
        let first = [source.as_slice(), b"\n// First editor save\n"].concat();
        let newer = [source.as_slice(), b"\n// Newer editor save\n"].concat();
        write_atomic(&dir.0, SOURCE_FILE, &first)?;
        let output = dir.0.clone();
        let newer_save = newer.clone();
        BEFORE_SOURCE_PUBLISH.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
            write_atomic(&output, SOURCE_FILE, &newer_save).unwrap();
        })));

        let result = save_timeline_if_source(&named("First"), &dir.0, "watch", &revision, &first);

        assert!(std::fs::read(dir.0.join(SOURCE_FILE))? == newer, "newer atomic save was overwritten");
        let error = format!("{:#}", result.unwrap_err());
        assert!(error.contains("timeline.tsx changed"), "{error}");
        assert!(error.contains("displaced timeline.tsx retained at"), "{error}");
        assert_eq!(Project::load_revision(&dir.0)?, (original.clone(), revision.clone()));
        assert!(list(&dir.0)?.is_empty());
        assert!(save_timeline_if_source(&named("Newer"), &dir.0, "watch", &revision, &newer)?);
        let (saved, next_revision) = Project::load_revision(&dir.0)?;
        assert_eq!(saved, named("Newer"));
        assert_ne!(next_revision, revision);
        assert_eq!(read_timeline_source(&dir.0)?, print_source(&dir.0, &saved, &next_revision)?);
        assert_eq!(list(&dir.0)?.len(), 1);
        assert_eq!(undo(&dir.0, None)?, original);
        assert_eq!(Project::load_revision(&dir.0)?, (original, revision));
        Ok(())
    }

    #[test]
    fn undo_refuses_atomic_editor_save_at_publication_without_changing_history() -> Result<()> {
        let dir = Scratch(scratch("undo-publication-race"));
        named("Original").save(&dir.0)?;
        let saved = named("Saved");
        save_with_history(&saved, &dir.0, "edit")?;
        let revisions = list(&dir.0)?;
        let output = dir.0.clone();
        BEFORE_SOURCE_PUBLISH.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
            write_atomic(&output, SOURCE_FILE, b"// newer save during undo").unwrap();
        })));
        assert!(undo(&dir.0, None).is_err());
        assert_eq!(read_timeline_source(&dir.0)?, "// newer save during undo");
        assert_eq!(Project::load(&dir.0)?, saved);
        assert_eq!(list(&dir.0)?, revisions);
        Ok(())
    }

    fn named(name: &str) -> Project {
        Project {
            id: "p".into(),
            name: name.into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(),
            tracks: Vec::new(),
            provenance: None, markers: Default::default(), }
    }

    fn revision_name(dir: &Path, rev: u64) -> String {
        let bytes = std::fs::read(dir.join(".revs").join(format!("{rev}.json"))).unwrap();
        serde_json::from_slice::<crate::model::ProjectFile>(&bytes).unwrap().project.name
    }

    #[test]
    fn old_history_loads_and_stays_writerless_in_json() {
        let dir = scratch("legacy-writer");
        let history = dir.join(".revs");
        std::fs::create_dir_all(&history).unwrap();
        let old = serde_json::json!({
            "rev": 1, "label": "old edit", "at_unix_ms": 42, "items": 0, "duration_secs": 0.0
        });
        std::fs::write(history.join("1.meta.json"), old.to_string()).unwrap();
        let revisions = list(&dir).unwrap();
        assert_eq!(revisions.len(), 1);
        assert_eq!(revisions[0].writer, None);
        assert_eq!(serde_json::to_value(&revisions[0]).unwrap(), old);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shared_writer_refuses_legacy_editor_without_mutating_project_then_accepts_live_build_lease() -> Result<()> {
        let dir = Scratch(scratch("external-writer-build-lease"));
        named("Original").save(&dir.0)?;
        let (original, revision) = Project::load_revision(&dir.0)?;
        let source_before = std::fs::read(dir.0.join(SOURCE_FILE))?;
        let project_before = std::fs::read(dir.0.join("project.json"))?;
        let state_dir = dir.0.join(".plastic");
        std::fs::create_dir_all(&state_dir)?;
        let editor_lock = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true)
            .open(state_dir.join("editor.lock"))?;
        editor_lock.lock()?;
        // A stale matching-looking snapshot cannot prove which build owns this lease.
        std::fs::write(state_dir.join("app.json"), serde_json::json!({
            "pid": u32::MAX,
            "project": dir.0.canonicalize()?.to_string_lossy(),
            "writer_build_id": crate::external_writer::BUILD_ID,
            "read_only": false,
        }).to_string())?;

        let error = save_with_history(&named("Blocked"), &dir.0, "edit").unwrap_err().to_string();
        assert!(error.contains("older, different, or unverified") && error.contains("close the editor"), "{error}");
        let direct_error = named("Blocked direct save").save(&dir.0).unwrap_err().to_string();
        assert!(direct_error.contains("older, different, or unverified"), "{direct_error}");
        assert_eq!(std::fs::read(dir.0.join("project.json"))?, project_before);
        assert_eq!(std::fs::read(dir.0.join(SOURCE_FILE))?, source_before);
        assert_eq!(Project::load_revision(&dir.0)?, (original.clone(), revision.clone()));
        assert!(list(&dir.0)?.is_empty(), "refused save must not append history");
        assert!(!dir.0.join("transcript.json").exists());

        let transcript_error = write_sidecar_if_revision(&dir.0, "transcript.json", b"[]", &revision, None).unwrap_err().to_string();
        assert!(transcript_error.contains("older, different, or unverified"), "{transcript_error}");
        assert!(!dir.0.join("transcript.json").exists(), "transcript-only writes use the same guard");

        editor_lock.unlock()?;
        let _window = crate::external_writer::register_window(&dir.0)?;
        std::fs::write(state_dir.join("app.json"), serde_json::json!({
            "pid": std::process::id(),
            "project": dir.0.canonicalize()?.to_string_lossy(),
            "writer_build_id": crate::external_writer::BUILD_ID,
            "read_only": false,
        }).to_string())?;
        save_with_history(&named("Allowed"), &dir.0, "edit")?;
        assert_eq!(Project::load(&dir.0)?.name, "Allowed");
        assert_eq!(list(&dir.0)?.len(), 1);
        Ok(())
    }

    #[test]
    fn save_captures_only_nonempty_writer_and_bounds_its_length() {
        const CHILD_DIR: &str = "PLASTIC_TEST_HISTORY_WRITER_DIR";
        if let Some(dir) = std::env::var_os(CHILD_DIR) {
            save_with_history(&named("Edited"), Path::new(&dir), "edit").unwrap();
            return;
        }

        // Keep environment changes local to the process that performs each save.
        for (value, expected) in [
            (None, None),
            (Some(String::new()), None),
            (Some("chat:test-turn".into()), Some("chat:test-turn".into())),
            (Some("é".repeat(70)), Some("é".repeat(64))),
        ] {
            let dir = scratch("env-writer");
            named("Start").save(&dir).unwrap();
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.args([
                "--exact",
                "history::tests::save_captures_only_nonempty_writer_and_bounds_its_length",
            ]).env(CHILD_DIR, &dir);
            match value {
                Some(value) => cmd.env("PLASTIC_WRITER", value),
                None => cmd.env_remove("PLASTIC_WRITER"),
            };
            let output = cmd.output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
            let revisions = list(&dir).unwrap();
            assert_eq!(revisions.len(), 1);
            assert_eq!(revisions[0].writer, expected);
            assert_eq!(Project::load(&dir).unwrap().name, "Edited");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn guarded_save_rejects_stale_snapshot_without_writing_history() {
        let dir = scratch("stale");
        named("A").save(&dir).unwrap();
        let (mut stale, revision) = Project::load_revision(&dir).unwrap();
        named("B").save(&dir).unwrap();
        stale.name = "stale edit".into();
        let err = save_with_history_if_revision(&stale, &dir, "edit", Some(&revision)).unwrap_err();
        assert!(err.to_string().contains("project changed since revision"), "{err}");
        assert_eq!(Project::load(&dir).unwrap().name, "B");
        assert!(list(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stale_sidecar_write_leaves_the_newer_sidecar_untouched() {
        let dir = scratch("stale-sidecar");
        named("A").save(&dir).unwrap();
        let (_, revision) = Project::load_revision(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), b"new transcript").unwrap();
        named("B").save(&dir).unwrap();

        let error = write_sidecar_if_revision(&dir, "transcript.json", b"stale transcript", &revision, None).unwrap_err();

        assert!(error.to_string().contains("project changed since revision"), "{error}");
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"new transcript");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sidecar_compare_and_swap_rejects_a_concurrent_transcript_update() {
        let dir = scratch("sidecar-cas");
        named("A").save(&dir).unwrap();
        let (_, revision) = Project::load_revision(&dir).unwrap();
        let snapshot = read_sidecar(&dir, "transcript.json").unwrap();
        std::fs::write(dir.join("transcript.json"), b"concurrent words").unwrap();

        let error = write_sidecar_if_revision(&dir, "transcript.json", b"stale append", &revision, snapshot.as_deref()).unwrap_err();

        assert!(error.to_string().contains("transcript changed"), "{error}");
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"concurrent words");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stale_project_and_sidecar_save_changes_neither() {
        let dir = scratch("stale-project-sidecar");
        named("A").save(&dir).unwrap();
        let (stale, revision) = Project::load_revision(&dir).unwrap();
        named("B").save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), b"new transcript").unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();

        let error = save_with_history_and_sidecar_if_revision(
            &stale, &dir, "voice", &revision, "transcript.json", b"stale transcript", None,
        ).unwrap_err();

        assert!(error.to_string().contains("project changed since revision"), "{error}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"new transcript");
        assert!(list(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn interrupted_project_sidecar_publish_recovers_both_old_files_on_next_read() {
        let dir = scratch("transaction-recovery");
        named("A").save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), b"old transcript").unwrap();
        let new_project = named("B");
        let project_before = std::fs::read(dir.join("project.json")).unwrap();
        let txn = ProjectTransaction {
            project_before: Some(project_before),
            sidecar_before: Some(b"old transcript".to_vec()),
            history_revision: None,
            source_before: None,
            _legacy_source_changed: false,
            _legacy_source_after: None,
            source_slot: None,
            source_restore_after: None,
            legacy_source_phase: None,
        };
        {
            let _lock = lock_project(&dir).unwrap();
            write_atomic(&dir, TRANSACTION_FILE, &serde_json::to_vec(&txn).unwrap()).unwrap();
            // Simulate a crash after the project rename but before publishing the sidecar.
            write_atomic(&dir, "project.json", &project_bytes(&new_project).unwrap()).unwrap();
        }
        assert!(dir.join(TRANSACTION_FILE).exists());

        let recovered = Project::load(&dir).unwrap();

        assert_eq!(recovered.name, "A");
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"old transcript");
        assert!(!dir.join(TRANSACTION_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn opaque_future_transaction_journal_cannot_recover_over_the_manifest_on_read() {
        let dir = scratch("opaque-transaction-journal");
        named("A").save(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        save_with_history(&named("Committed"), &dir, "committed").unwrap();
        let committed = std::fs::read(dir.join("project.json")).unwrap();
        let txn = ProjectTransaction {
            project_before: Some(before),
            sidecar_before: None,
            history_revision: None,
            source_before: None,
            _legacy_source_changed: false,
            _legacy_source_after: None,
            source_slot: None,
            source_restore_after: None,
            legacy_source_phase: None,
        };
        let mut future_txn = serde_json::to_value(txn).unwrap();
        future_txn["futureRecoveryMode"] = serde_json::json!("rollback-and-prune");
        let journal = serde_json::to_vec(&future_txn).unwrap();
        std::fs::write(dir.join(TRANSACTION_FILE), &journal).unwrap();

        assert!(read_project_snapshot(&dir).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), committed);
        assert_eq!(std::fs::read(dir.join(TRANSACTION_FILE)).unwrap(), journal);
        std::fs::write(dir.join(TRANSACTION_FILE), b"{}").unwrap();
        assert!(read_project_snapshot(&dir).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), committed);
        assert_eq!(std::fs::read(dir.join(TRANSACTION_FILE)).unwrap(), b"{}");
        let duplicate = br#"{"project_before":null,"project_before":null}"#;
        std::fs::write(dir.join(TRANSACTION_FILE), duplicate).unwrap();
        assert!(read_project_snapshot(&dir).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), committed);
        assert_eq!(std::fs::read(dir.join(TRANSACTION_FILE)).unwrap(), duplicate);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn no_op_timeline_save_keeps_transcript_and_does_not_record_history() {
        let dir = scratch("no-op-timeline");
        let project = named("A");
        project.save(&dir).unwrap();
        let (_, revision) = Project::load_revision(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), b"[]").unwrap();

        assert!(!save_timeline_if_revision(&project, &dir, "edit", &revision).unwrap());

        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"[]");
        assert!(list(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn undo_relink_invalidates_words_anchored_to_the_replaced_media() {
        use crate::model::{Media, MediaKind};
        let dir = scratch("undo-relink-transcript");
        let mut before = named("A");
        before.media.insert("audio".into(), Media {
            name: "old.wav".into(), path: "old.wav".into(), kind: MediaKind::Audio { duration: crate::time::Time::from_millis(1000) },
        });
        before.save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), br#"[{"text":"hi","start":0.1,"end":0.2,"media":"audio","src":[0.1,0.2]}]"#).unwrap();
        let mut after = before.clone();
        after.media.get_mut("audio").unwrap().path = "new.wav".into();
        save_with_history(&after, &dir, "relink").unwrap();

        let restored = undo_with_transcript_policy(&dir, None, |_, _| Ok(())).unwrap();

        assert_eq!(restored.media["audio"].path, PathBuf::from("old.wav"));
        assert!(!dir.join("transcript.json").exists(), "undo kept words from the replacement media");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn relink_with_transcript_invalidation_keeps_timeline_history() -> Result<()> {
        use crate::model::{Media, MediaKind};
        let dir = Scratch(scratch("catalog-with-transcript"));
        let mut p = named("A");
        p.media.insert("audio".into(), Media {
            name: "old.wav".into(), path: "old.wav".into(),
            kind: MediaKind::Audio { duration: crate::time::Time::from_millis(1000) },
        });
        p.save(&dir.0)?;
        p.markers.push(crate::model::Marker {
            id: "mark".into(), at: crate::time::Time::ZERO, name: "Mark".into(),
        });
        save_with_history(&p, &dir.0, "mark")?;
        let timeline = list(&dir.0)?;
        let transcript = br#"[{"text":"hi","start":0.1,"end":0.2,"media":"audio","src":[0.1,0.2]}]"#;
        std::fs::write(dir.0.join("transcript.json"), transcript)?;
        let (_, rev) = Project::load_revision(&dir.0)?;
        p.media.get_mut("audio").unwrap().path = "new.wav".into();
        save_timeline_if_revision(&p, &dir.0, "relink", &rev)?;
        assert_eq!(read_sidecar(&dir.0, "transcript.json")?, None);
        assert_eq!(list(&dir.0)?, timeline, "relink does not change the timeline");

        let before = undo_with_transcript_policy(&dir.0, None, |_, _| Ok(()))?;
        assert_eq!(before.media["audio"].path, PathBuf::from("old.wav"));
        assert_eq!(read_sidecar(&dir.0, "transcript.json")?.as_deref(), Some(transcript.as_slice()));
        assert_eq!(undo_with_transcript_policy(&dir.0, None, |_, _| Ok(()))?, p);
        assert_eq!(read_sidecar(&dir.0, "transcript.json")?, None);
        assert_eq!(list(&dir.0)?, timeline);
        Ok(())
    }

    #[test]
    fn undo_of_transcript_creation_restores_absence_and_can_be_reversed() {
        let dir = scratch("undo-transcript-creation");
        let legacy = b"[ { \"text\": \"hello\", \"start\": 0.1, \"end\": 0.2 } ]\n";
        named("Before").save(&dir).unwrap();
        let original = save_with_history_and_file(
            &named("With words"), &dir, "transcribe", None, Some(("transcript.json", legacy)),
        ).unwrap().unwrap();
        assert_eq!(read_sidecar(&dir, "transcript.json").unwrap().as_deref(), Some(legacy.as_slice()));

        let restored = undo_with_transcript_policy(&dir, Some(original), |_, _| Ok(())).unwrap();
        assert_eq!(restored.name, "Before");
        assert_eq!(read_sidecar(&dir, "transcript.json").unwrap(), None);

        let restored = undo_with_transcript_policy(&dir, None, |_, _| Ok(())).unwrap();
        assert_eq!(restored.name, "With words");
        assert_eq!(read_sidecar(&dir, "transcript.json").unwrap().as_deref(), Some(legacy.as_slice()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_transcript_destination_is_rejected_before_project_publish() {
        let dir = scratch("transaction-directory-sidecar");
        named("A").save(&dir).unwrap();
        let (_, revision) = Project::load_revision(&dir).unwrap();
        std::fs::create_dir(dir.join("transcript.json")).unwrap();
        let error = save_with_history_and_sidecar_if_revision(
            &named("B"), &dir, "voice", &revision, "transcript.json", b"words", None,
        ).unwrap_err();

        assert!(format!("{error:#}").contains("sidecar is not a regular file"), "{error:#}");
        assert_eq!(Project::load(&dir).unwrap().name, "A");
        assert!(list(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_project_and_file_save_rolls_back_project_and_history() {
        let dir = scratch("failed-project-file-save");
        named("A").save(&dir).unwrap();
        let (_, revision) = Project::load_revision(&dir).unwrap();
        std::fs::create_dir(dir.join("transcript.json")).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();

        let error = save_with_history_and_file(
            &named("B"), &dir, "voice", Some(&revision), Some(("transcript.json", b"words")),
        ).unwrap_err();

        assert!(format!("{error:#}").contains("sidecar is not a regular file"), "{error:#}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert!(list(&dir).unwrap().is_empty());
        assert!(dir.join("transcript.json").is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reading_a_legacy_project_does_not_create_a_lock_file() {
        let dir = scratch("legacy-read-only");
        std::fs::create_dir_all(&dir).unwrap();
        let expected = project_bytes(&named("legacy")).unwrap();
        std::fs::write(dir.join("project.json"), &expected).unwrap();

        assert_eq!(read_project_snapshot(&dir).unwrap(), expected);
        assert!(list(&dir).unwrap().is_empty());

        assert!(!dir.join(".project.lock").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn project_snapshot_waits_for_an_existing_writer_lock() {
        let dir = scratch("snapshot-shared-lock");
        named("A").save(&dir).unwrap();
        let writer_lock = lock_project(&dir).unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (snapshot_tx, snapshot_rx) = std::sync::mpsc::channel();
        let output = dir.clone();
        let reader = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            snapshot_tx.send(read_project_snapshot(&output).unwrap()).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(snapshot_rx.recv_timeout(std::time::Duration::from_millis(100)).is_err());
        write_atomic(&dir, "project.json", &project_bytes(&named("B")).unwrap()).unwrap();
        drop(writer_lock);

        let bytes = snapshot_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(Project::from_bytes(&bytes).unwrap().name, "B");
        reader.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sidecar_snapshot_waits_for_an_existing_writer_lock() {
        let dir = scratch("sidecar-snapshot-shared-lock");
        named("A").save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), b"old transcript").unwrap();
        let writer_lock = lock_project(&dir).unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (snapshot_tx, snapshot_rx) = std::sync::mpsc::channel();
        let output = dir.clone();
        let reader = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            snapshot_tx.send(read_sidecar(&output, "transcript.json").unwrap()).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(snapshot_rx.recv_timeout(std::time::Duration::from_millis(100)).is_err());
        write_atomic(&dir, "transcript.json", b"new transcript").unwrap();
        drop(writer_lock);

        assert_eq!(snapshot_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(), Some(b"new transcript".to_vec()));
        reader.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sidecar_snapshot_recovers_a_partial_transaction_before_returning() {
        let dir = scratch("sidecar-snapshot-recovery");
        named("A").save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), b"old transcript").unwrap();
        let project_before = std::fs::read(dir.join("project.json")).unwrap();
        let writer_lock = lock_project(&dir).unwrap();
        let txn = ProjectTransaction {
            project_before: Some(project_before),
            sidecar_before: Some(b"old transcript".to_vec()),
            history_revision: None,
            source_before: None,
            _legacy_source_changed: false,
            _legacy_source_after: None,
            source_slot: None,
            source_restore_after: None,
            legacy_source_phase: None,
        };
        write_atomic(&dir, TRANSACTION_FILE, &serde_json::to_vec(&txn).unwrap()).unwrap();
        write_atomic(&dir, "project.json", &project_bytes(&named("B")).unwrap()).unwrap();
        write_atomic(&dir, "transcript.json", b"partial transcript").unwrap();

        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (snapshot_tx, snapshot_rx) = std::sync::mpsc::channel();
        let output = dir.clone();
        let reader = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            snapshot_tx.send(read_sidecar(&output, "transcript.json").unwrap()).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(snapshot_rx.recv_timeout(std::time::Duration::from_millis(100)).is_err());
        drop(writer_lock);

        assert_eq!(snapshot_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(), Some(b"old transcript".to_vec()));
        assert_eq!(Project::load(&dir).unwrap().name, "A");
        assert!(!dir.join(TRANSACTION_FILE).exists());
        reader.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const SOURCE_BEFORE: &[u8] = b"// saved source";
    const SOURCE_AFTER: &[u8] = b"// transaction output";

    fn interrupted_source_save(dir: &Path, source_slot: Option<String>) -> Result<()> {
        named("Before").save(dir)?;
        let project_before = std::fs::read(dir.join("project.json"))?;
        let partial = project_bytes(&named("Partial"))?;
        let transcript = b"before transcript".to_vec();
        write_atomic(dir, "transcript.json", &transcript)?;
        let rev = record(dir, &project_before, "edit", None, &partial, Some(Some(b"partial transcript")))?;
        let txn = ProjectTransaction {
            project_before: Some(project_before), sidecar_before: Some(transcript),
            history_revision: Some(rev), source_before: None,
            _legacy_source_changed: false, _legacy_source_after: None,
            source_slot, source_restore_after: None, legacy_source_phase: None,
        };
        write_atomic(dir, TRANSACTION_FILE, &serde_json::to_vec(&txn)?)?;
        write_atomic(dir, "project.json", &partial)?;
        write_atomic(dir, "transcript.json", b"partial transcript")?;
        write_atomic(dir, SOURCE_FILE, SOURCE_BEFORE)
    }

    fn interrupted_source_slot(name: &str) -> Result<(Scratch, PathBuf)> {
        let dir = Scratch(scratch(name));
        std::fs::create_dir(&dir.0)?;
        let (name, slot) = create_source_slot(&dir.0)?;
        write_atomic(&slot, "staged.tsx", SOURCE_AFTER)?;
        interrupted_source_save(&dir.0, Some(name))?;
        Ok((dir, slot))
    }

    fn assert_interrupted_save_rolled_back(dir: &Path) {
        assert_eq!(Project::load(dir).unwrap().name, "Before");
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"before transcript");
        assert!(!dir.join(TRANSACTION_FILE).exists());
        assert!(list(dir).unwrap().is_empty());
    }

    #[test]
    fn rollback_restores_the_atomic_edit_claimed_before_validation() -> Result<()> {
        let (dir, slot) = interrupted_source_slot("source-recovery-claimed")?;
        let path = dir.0.join(SOURCE_FILE);
        let old = read_source_file(&path)?.unwrap();
        let newer = b"// a newer edit";
        write_atomic(&dir.0, SOURCE_FILE, newer)?;
        assert!(publish_source(&dir.0, &slot, Some(&old)).is_err());
        assert!(!path.exists());
        assert_interrupted_save_rolled_back(&dir.0);
        assert_eq!(std::fs::read(path)?, newer);
        assert!(!slot.exists());
        Ok(())
    }

    #[test]
    fn recovery_retains_claimed_edit_if_another_editor_save_occupies_the_path() -> Result<()> {
        let (dir, slot) = interrupted_source_slot("source-recovery-collision")?;
        let live = dir.0.join(SOURCE_FILE);
        let claimed = b"// editor save just before claim";
        write_atomic(&dir.0, SOURCE_FILE, claimed)?;
        assert!(rename_source_exclusive(&live, &slot.join("displaced.tsx"))?);
        let newer = b"// editor save following claim";
        write_atomic(&dir.0, SOURCE_FILE, newer)?;
        assert_interrupted_save_rolled_back(&dir.0);
        assert_eq!(std::fs::read(live)?, newer);
        assert_eq!(std::fs::read(slot.join("displaced.tsx"))?, claimed);
        assert!(!slot.join("staged.tsx").exists());
        Ok(())
    }

    #[test]
    fn recovery_after_publication_commits_history_without_replacing_or_recreating_source() -> Result<()> {
        for newer in [Some(b"// later editor save".as_slice()), None] {
            let (dir, slot) = interrupted_source_slot("source-recovery-published")?;
            let live = dir.0.join(SOURCE_FILE);
            let snapshot = read_source_file(&live)?.unwrap();
            publish_source(&dir.0, &slot, Some(&snapshot))?;
            restore_file(&dir.0, SOURCE_FILE, newer)?;
            assert_eq!(Project::load(&dir.0)?.name, "Partial");
            assert_eq!(std::fs::read(dir.0.join("transcript.json"))?, b"partial transcript");
            assert_eq!(list(&dir.0)?.len(), 1);
            assert!(!dir.0.join(TRANSACTION_FILE).exists());
            assert!(!slot.exists());
            assert_eq!(read_if_exists(&live)?.as_deref(), newer);
        }
        Ok(())
    }

    #[test]
    fn recovery_reads_legacy_journals_without_discarding_unidentified_source() -> Result<()> {
        for with_after in [false, true] {
            let dir = Scratch(scratch("source-recovery-legacy"));
            interrupted_source_save(&dir.0, None)?;
            let mut journal: Value = serde_json::from_slice(&std::fs::read(dir.0.join(TRANSACTION_FILE))?)?;
            journal["source_changed"] = Value::Bool(true);
            journal["source_before"] = serde_json::to_value(SOURCE_BEFORE)?;
            if with_after { journal["source_after"] = serde_json::to_value(SOURCE_AFTER)?; }
            write_atomic(&dir.0, TRANSACTION_FILE, &serde_json::to_vec(&journal)?)?;
            write_atomic(&dir.0, SOURCE_FILE, SOURCE_AFTER)?;
            assert_interrupted_save_rolled_back(&dir.0);
            assert_eq!(std::fs::read(dir.0.join(SOURCE_FILE))?, SOURCE_AFTER);
        }
        Ok(())
    }

    fn interrupted_legacy_project_save(name: &str, edit_source: bool) -> Result<(Scratch, Vec<u8>, Vec<u8>)> {
        let dir = Scratch(scratch(name));
        named("Before").save(&dir.0)?;
        let project_before = std::fs::read(dir.0.join("project.json"))?;
        let source_before = std::fs::read(dir.0.join(SOURCE_FILE))?;
        named("After").save(&dir.0)?;
        let current_project = std::fs::read(dir.0.join("project.json"))?;
        let mut current_source = std::fs::read(dir.0.join(SOURCE_FILE))?;
        if edit_source {
            current_source.extend_from_slice(b"\n// independent editor change\n");
            write_atomic(&dir.0, SOURCE_FILE, &current_source)?;
        }
        let txn = serde_json::json!({
            "project_before": project_before,
            "sidecar_before": null,
            "history_revision": null,
            "source_changed": true,
            "source_before": source_before.clone(),
        });
        write_atomic(&dir.0, TRANSACTION_FILE, &serde_json::to_vec(&txn)?)?;
        assert_eq!(std::fs::read(dir.0.join("project.json"))?, current_project);
        Ok((dir, source_before, current_source))
    }

    #[test]
    fn legacy_recovery_restores_the_previous_generated_source() -> Result<()> {
        let (dir, source_before, _) = interrupted_legacy_project_save("legacy-source-save", false)?;
        assert_eq!(Project::load(&dir.0)?.name, "Before");
        assert_eq!(std::fs::read(dir.0.join(SOURCE_FILE))?, source_before);
        assert!(!dir.0.join(TRANSACTION_FILE).exists());
        Ok(())
    }

    #[test]
    fn legacy_recovery_preserves_an_edit_with_the_same_revision_header() -> Result<()> {
        let (dir, _, edited) = interrupted_legacy_project_save("legacy-source-edit", true)?;
        assert_eq!(Project::load(&dir.0)?.name, "Before");
        assert_eq!(std::fs::read(dir.0.join(SOURCE_FILE))?, edited);
        assert!(!dir.0.join(TRANSACTION_FILE).exists());
        Ok(())
    }

    #[test]
    fn legacy_recovery_does_not_recreate_a_deleted_source() -> Result<()> {
        let (dir, _, _) = interrupted_legacy_project_save("legacy-source-deleted", false)?;
        std::fs::remove_file(dir.0.join(SOURCE_FILE))?;
        assert_eq!(Project::load(&dir.0)?.name, "Before");
        assert!(!dir.0.join(SOURCE_FILE).exists());
        assert!(!dir.0.join(TRANSACTION_FILE).exists());
        Ok(())
    }

    #[test]
    fn legacy_recovery_keeps_a_newer_atomic_save_that_wins_the_claim_race() -> Result<()> {
        let (dir, _, _) = interrupted_legacy_project_save("legacy-source-atomic-race", false)?;
        let live = dir.0.join(SOURCE_FILE);
        let newer = b"// editor saved after the canonical check";
        let hook_live = live.clone();
        BEFORE_SOURCE_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                write_atomic(hook_live.parent().unwrap(), SOURCE_FILE, newer).unwrap();
            }));
        });
        assert_eq!(Project::load(&dir.0)?.name, "Before");
        assert_eq!(std::fs::read(live)?, newer);
        assert!(!dir.0.join(TRANSACTION_FILE).exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn legacy_recovery_leaves_a_preexisting_dangling_source_symlink_alone() -> Result<()> {
        let (dir, _, _) = interrupted_legacy_project_save("legacy-source-dangling", false)?;
        let live = dir.0.join(SOURCE_FILE);
        std::fs::remove_file(&live)?;
        let target = dir.0.join("missing-editor-target.tsx");
        std::os::unix::fs::symlink(&target, &live)?;
        assert_eq!(Project::load(&dir.0)?.name, "Before");
        assert_eq!(std::fs::read_link(&live)?, target);
        assert!(!dir.0.join(TRANSACTION_FILE).exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn legacy_recovery_restores_a_symlink_replaced_after_the_canonical_check() -> Result<()> {
        let (dir, _, _) = interrupted_legacy_project_save("legacy-source-symlink-race", false)?;
        let live = dir.0.join(SOURCE_FILE);
        let target = dir.0.join("editor-target.tsx");
        std::fs::write(&target, b"editor source")?;
        let hook_live = live.clone();
        let hook_target = target.clone();
        BEFORE_SOURCE_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                std::fs::remove_file(&hook_live).unwrap();
                std::os::unix::fs::symlink(&hook_target, &hook_live).unwrap();
            }));
        });
        assert_eq!(Project::load(&dir.0)?.name, "Before");
        assert_eq!(std::fs::read_link(&live)?, target);
        assert_eq!(std::fs::read(&target)?, b"editor source");
        assert!(!dir.0.join(TRANSACTION_FILE).exists());
        Ok(())
    }

    #[test]
    fn legacy_recovery_restart_does_not_claim_a_later_editor_save() -> Result<()> {
        let (dir, source_before, source_after) = interrupted_legacy_project_save("legacy-source-restart", false)?;
        let (name, slot) = create_source_slot(&dir.0)?;
        write_atomic(&dir.0, SOURCE_FILE, &source_before)?;
        let newer = b"// saved after recovery published the prior projection";
        write_atomic(&dir.0, SOURCE_FILE, newer)?;
        let journal = dir.0.join(TRANSACTION_FILE);
        let mut txn: serde_json::Value = serde_json::from_slice(&std::fs::read(&journal)?)?;
        txn["source_slot"] = serde_json::Value::String(name);
        txn["source_restore_after"] = serde_json::to_value(Sha256::digest(source_after).to_vec())?;
        txn["legacy_source_phase"] = serde_json::Value::String("restore_before".into());
        write_atomic(&dir.0, TRANSACTION_FILE, &serde_json::to_vec(&txn)?)?;

        assert_eq!(Project::load(&dir.0)?.name, "Before");
        assert_eq!(std::fs::read(dir.0.join(SOURCE_FILE))?, newer);
        assert!(!journal.exists());
        assert!(!slot.exists());
        Ok(())
    }

    #[test]
    fn paired_save_validates_the_project_before_recording_or_publishing() {
        let dir = scratch("invalid-paired-save");
        named("A").save(&dir).unwrap();
        let (_, revision) = Project::load_revision(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        let mut invalid = named("B");
        invalid.canvas.width = 0;

        let error = save_with_history_and_sidecar_if_revision(
            &invalid, &dir, "voice", &revision, "transcript.json", b"words", None,
        ).unwrap_err();

        assert!(format!("{error:#}").contains("invalid project"), "{error:#}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert!(!dir.join("transcript.json").exists());
        assert!(list(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stale_timeline_save_does_not_remove_or_restore_over_a_newer_sidecar() {
        let dir = scratch("stale-invalidated-sidecar");
        named("A").save(&dir).unwrap();
        let (stale, revision) = Project::load_revision(&dir).unwrap();
        named("B").save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), b"new transcript").unwrap();

        let error = save_timeline_if_revision(&stale, &dir, "edit", &revision).unwrap_err();

        assert!(error.to_string().contains("project changed since revision"), "{error}");
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"new transcript");
        assert_eq!(Project::load(&dir).unwrap().name, "B");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn concurrent_guarded_saves_publish_exactly_one_edit() {
        let dir = scratch("compare-and-save");
        named("A").save(&dir).unwrap();
        let (_, revision) = Project::load_revision(&dir).unwrap();
        let gate = std::sync::Arc::new(std::sync::Barrier::new(8));
        let writers: Vec<_> = (0..8)
            .map(|n| {
                let (dir, revision, gate) = (dir.clone(), revision.clone(), gate.clone());
                std::thread::spawn(move || {
                    gate.wait();
                    save_with_history_if_revision(&named(&format!("edit-{n}")), &dir, "edit", Some(&revision)).is_ok()
                })
            })
            .collect();
        let winners = writers.into_iter().map(|w| w.join().unwrap()).filter(|won| *won).count();
        let revisions = list(&dir).unwrap();
        let name = Project::load(&dir).unwrap().name;
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(winners, 1);
        assert_eq!(revisions.len(), 1);
        assert!(name.starts_with("edit-"));
    }

    #[test]
    fn concurrent_saves_keep_every_previous_revision() {
        let dir = scratch("concurrent-history");
        named("initial").save(&dir).unwrap();
        let gate = std::sync::Arc::new(std::sync::Barrier::new(8));
        let writers: Vec<_> = (0..8)
            .map(|n| {
                let (dir, gate) = (dir.clone(), gate.clone());
                std::thread::spawn(move || {
                    gate.wait();
                    save_with_history(&named(&format!("writer-{n}")), &dir, "save").unwrap();
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let revs = list(&dir).unwrap();
        let mut names: Vec<_> = revs.iter().map(|r| revision_name(&dir, r.rev)).collect();
        names.push(Project::load(&dir).unwrap().name);
        names.sort();
        names.dedup();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(revs.len(), 8, "concurrent saves overwrote revisions");
        assert_eq!(names.len(), 9, "an intermediate project was lost from history");
    }

    #[test]
    fn direct_project_save_waits_for_the_writer_lock() {
        let dir = scratch("direct-writer-lock");
        named("A").save(&dir).unwrap();
        let lock = lock_project(&dir).unwrap();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let output = dir.clone();
        let writer = std::thread::spawn(move || {
            named("B").save(&output).unwrap();
            done_tx.send(()).unwrap();
        });
        let blocked = done_rx.recv_timeout(std::time::Duration::from_millis(200));
        drop(lock);
        writer.join().unwrap();
        let name = Project::load(&dir).unwrap().name;
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(blocked.is_err(), "Project::save bypassed the writer lock");
        assert_eq!(name, "B");
    }

    #[test]
    fn asset_publication_serializes_writers_and_releases_before_history_save() {
        let dir = scratch("asset-publication-lock");
        named("A").save(&dir).unwrap();
        let asset = dir.join("media/staged.wav");
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let publishing_dir = dir.clone();
        let publishing_asset = asset.clone();
        let publication = std::thread::spawn(move || {
            with_asset_write(&publishing_dir, || {
                std::fs::create_dir_all(publishing_dir.join("media"))?;
                std::fs::write(&publishing_asset, b"published")?;
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                Ok(())
            }).unwrap();
        });
        entered_rx.recv().unwrap();

        let (saved_tx, saved_rx) = std::sync::mpsc::channel();
        let saving_dir = dir.clone();
        let saver = std::thread::spawn(move || {
            save_with_history(&named("B"), &saving_dir, "save").unwrap();
            saved_tx.send(()).unwrap();
        });
        assert!(saved_rx.recv_timeout(std::time::Duration::from_millis(100)).is_err(),
            "normal project writers must wait for asset publication");
        release_tx.send(()).unwrap();
        publication.join().unwrap();
        saver.join().unwrap();
        saved_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(std::fs::read(asset).unwrap(), b"published");

        // The publication mutex is no longer held; an ordinary save succeeds.
        save_with_history(&named("C"), &dir, "save after asset publication").unwrap();
        assert_eq!(Project::load(&dir).unwrap().name, "C");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn asset_publication_rejects_unknown_native_look_before_creating_assets() {
        use crate::model::{Content, Item, Look, ProjectFile, TextStyle, Track, TrackKind};

        let dir = scratch("asset-publication-incompatible-project");
        named("A").save(&dir).unwrap();
        let mut future = named("Future project");
        let mut look = Look::default();
        look.extensions.insert("futureNativeLook".into(), serde_json::json!({"mode":"cinematic"}));
        future.tracks.push(Track {
            id: "titles".into(),
            name: "Titles".into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            unsupported: BTreeMap::new(),
            items: vec![Item {
                id: "title".into(),
                name: "Title".into(),
                start: crate::time::Time::ZERO,
                end: crate::time::Time::from_millis(1000),
                content: Content::Text { text: "future edit".into(), style: TextStyle::default(), look },
                hidden: false,
                z_index: 0.0,
                unsupported: BTreeMap::new(),
            }],
        });
        let bytes = serde_json::to_vec(&ProjectFile::new(future)).unwrap();
        std::fs::write(dir.join("project.json"), bytes).unwrap();

        let asset = dir.join("media/sfx-hit-1.wav");
        let publishing_asset = asset.clone();
        let error = with_asset_write(&dir, || {
            std::fs::create_dir_all(publishing_asset.parent().unwrap())?;
            std::fs::write(&publishing_asset, b"must not publish")?;
            Ok(())
        }).unwrap_err();

        assert!(format!("{error:#}").contains("futureNativeLook"), "{error:#}");
        assert!(!asset.exists(), "incompatible project left a published asset");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn all_fresh_save_paths_reject_incompatible_native_look_without_manifest_or_history() {
        use crate::model::{Content, Item, Look, TextStyle, Track, TrackKind};

        let future_project = || {
            let mut project = named("Future project");
            let mut look = Look::default();
            look.extensions.insert("futureNativeLook".into(), serde_json::json!({"mode":"cinematic"}));
            project.tracks.push(Track {
                id: "titles".into(), name: "Titles".into(), kind: TrackKind::Video,
                visible: true, muted: false, locked: false, solo: false,
                unsupported: BTreeMap::new(),
                items: vec![Item {
                    id: "title".into(), name: "Title".into(),
                    start: crate::time::Time::ZERO,
                    end: crate::time::Time::from_millis(1000),
                    content: Content::Text { text: "future edit".into(), style: TextStyle::default(), look },
                    hidden: false, z_index: 0.0, unsupported: BTreeMap::new(),
                }],
            });
            project
        };
        let assert_clean_refusal = |dir: &Path, result: Result<()>| {
            let error = result.unwrap_err();
            assert!(format!("{error:#}").contains("futureNativeLook"), "{error:#}");
            assert!(!dir.join("project.json").exists(), "fresh refusal left a manifest");
            assert!(!dir.join(".revs").exists(), "fresh refusal left history");
            std::fs::remove_dir_all(dir).unwrap();
        };

        let save_new = scratch("fresh-incompatible-save-new");
        assert_clean_refusal(&save_new, future_project().save_new(&save_new));
        let save = scratch("fresh-incompatible-save");
        assert_clean_refusal(&save, future_project().save(&save));
        let save_history_dir = scratch("fresh-incompatible-save-history");
        assert_clean_refusal(
            &save_history_dir,
            save_with_history(&future_project(), &save_history_dir, "new project").map(|_| ()),
        );
    }

    #[test]
    fn history_listing_waits_for_the_writer_lock() {
        let dir = scratch("history-list-lock");
        named("A").save(&dir).unwrap();
        let writer_lock = lock_project(&dir).unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (list_tx, list_rx) = std::sync::mpsc::channel();
        let output = dir.clone();
        let reader = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            list_tx.send(list(&output).unwrap()).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(list_rx.recv_timeout(std::time::Duration::from_millis(100)).is_err());
        let bytes = project_bytes(&named("A")).unwrap();
        record(&dir, &bytes, "save", None, &bytes, None).unwrap();
        drop(writer_lock);

        let revisions = list_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(revisions.len(), 1);
        assert_eq!(revisions[0].rev, 1);
        reader.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn first_save_has_no_revision() {
        let dir = scratch("first");
        assert_eq!(save_with_history(&named("A"), &dir, "save").unwrap(), None);
        assert!(list(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_save_does_not_prune_existing_history() {
        let dir = scratch("failed-save-history-prune");
        save_with_history(&named("initial"), &dir, "save").unwrap();
        for n in 0..MAX_REVISIONS {
            save_with_history(&named(&format!("edit-{n}")), &dir, "save").unwrap();
        }
        let before = list(&dir).unwrap();
        assert_eq!(before.len(), MAX_REVISIONS);
        let oldest = before.last().unwrap().rev;
        let mut invalid = named("invalid");
        invalid.canvas.width = 0;

        assert!(save_with_history(&invalid, &dir, "failed").is_err());

        let after = list(&dir).unwrap();
        assert_eq!(after.len(), MAX_REVISIONS);
        assert_eq!(after.last().unwrap().rev, oldest, "failed save evicted old history");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saves_record_previous() {
        let dir = scratch("record");
        save_with_history(&named("A"), &dir, "a").unwrap();
        save_with_history(&named("B"), &dir, "b").unwrap();
        save_with_history(&named("C"), &dir, "c").unwrap();
        let revs: Vec<u64> = list(&dir).unwrap().iter().map(|r| r.rev).collect();
        assert_eq!(revs, vec![2, 1]);
        assert_eq!(revision_name(&dir, 1), "A");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn undo_restores_and_records() {
        let dir = scratch("undo");
        save_with_history(&named("A"), &dir, "a").unwrap();
        save_with_history(&named("B"), &dir, "b").unwrap();
        save_with_history(&named("C"), &dir, "c").unwrap();
        assert_eq!(undo(&dir, None).unwrap().name, "B");
        assert_eq!(Project::load(&dir).unwrap().name, "B");
        let revs = list(&dir).unwrap();
        assert_eq!(revs.len(), 3);
        assert_eq!(revs[0].rev, 3);
        assert_eq!(revs[0].label, "before undo");
        assert_eq!(revision_name(&dir, 3), "C");
        assert_eq!(undo(&dir, Some(1)).unwrap().name, "A");
        assert_eq!(Project::load(&dir).unwrap().name, "A");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn timeline_undo_restores_removed_media_without_reverting_the_marker_edit() -> Result<()> {
        use crate::model::{Marker, Media, MediaKind};
        let dir = Scratch(scratch("undo-media-removal"));
        let mut project = named("A");
        let unused = Media {
            name: "unused.png".into(),
            path: "unused.png".into(),
            kind: MediaKind::Image { width: 16, height: 16 },
        };
        project.media.insert("unused".into(), unused.clone());
        project.save(&dir.0)?;

        let marker = Marker {
            id: "review".into(), at: crate::time::Time::ZERO, name: "Review".into(),
        };
        project.markers.push(marker.clone());
        save_with_history(&project, &dir.0, "add marker")?;
        project.media.remove("unused");
        save_with_history(&project, &dir.0, "remove unused media")?;

        undo_timeline(&dir.0, None, |_, _| Ok(()))?;

        let saved = Project::load(&dir.0)?;
        assert_eq!(saved.markers, [marker], "undo reverted the older timeline edit");
        assert_eq!(saved.media.get("unused"), Some(&unused));
        Ok(())
    }

    #[test]
    fn prunes_to_twenty() {
        let dir = scratch("prune");
        for i in 0..55 {
            save_with_history(&named(&format!("v{i}")), &dir, "save").unwrap();
        }
        let revs = list(&dir).unwrap();
        assert_eq!(revs.len(), 20);
        assert_eq!(revs[0].rev, 54);
        assert_eq!(revs.last().unwrap().rev, 35);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn undo_without_history_errors() {
        let dir = scratch("undo-empty");
        save_with_history(&named("A"), &dir, "a").unwrap();
        assert!(undo(&dir, None).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

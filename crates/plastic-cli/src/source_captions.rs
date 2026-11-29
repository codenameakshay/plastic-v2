use anyhow::Result;
use plastic_core::history;
use plastic_core::model::{Content, Project, Word};
use plastic_core::time::Time;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

const TRANSCRIPT: &str = "transcript.json";

pub(super) fn save(
    before: &Project,
    after: &mut Project,
    dir: &Path,
    label: &str,
    rev: &str,
) -> Result<String> {
    let mut replacements = Vec::new();
    for (old, new) in caption_pairs(before, after) {
        let Content::Caption {
            text: old_text,
            words: old_words,
            ..
        } = &old.content
        else {
            continue;
        };
        let Content::Caption { text, words, style } = &mut new.content else {
            continue;
        };
        if old.start != new.start
            || old_words.is_empty()
            || *old_words == *words && old_text == text
        {
            continue;
        }
        if *old_words == *words && style.segments.is_empty() {
            if let Some(corrected) = words_for_text(old_words, text) {
                *words = corrected;
            }
        } else if old_text == text && style.segments.is_empty() && word_line(old_words) == *old_text
        {
            *text = word_line(words);
        }
        for word in words {
            if let Some(run) = old_span(old_words, word)
                && word_line(run) != word.text
            {
                replacements.push((old.start, run, word.text.clone()));
            }
        }
    }
    if !replacements.is_empty()
        && let Some(bytes) = history::read_sidecar(dir, TRANSCRIPT)?
        && let Ok(heard) = serde_json::from_slice::<Vec<crate::Heard>>(&bytes)
    {
        let clock_stable = heard.iter().all(|w| {
            w.media.as_ref().is_some_and(|m| {
                w.src.is_some()
                    && before.media.get(m) == after.media.get(m)
                    && w.aligned
                        .iter()
                        .all(|id| before.media.get(id) == after.media.get(id))
            })
        }) || plastic_core::plan::audio_segments_with_solo(before)
            == plastic_core::plan::audio_segments_with_solo(after);
        if clock_stable {
            let projected = crate::resolve_transcript(before, dir, heard.clone());
            let mut edits = BTreeMap::new();
            let mut conflicts = BTreeSet::new();
            for (start, words, text) in replacements {
                let Some(range) = transcript_range(&heard, &projected, start, words) else {
                    continue;
                };
                if edits
                    .insert((range.start, range.end), text.clone())
                    .is_some_and(|old| old != text)
                {
                    conflicts.insert((range.start, range.end));
                }
            }
            let edits: Vec<_> = edits
                .iter()
                .filter(|&(&(start, end), _)| {
                    !conflicts.contains(&(start, end))
                        && !edits
                            .keys()
                            .any(|&(a, b)| (a, b) != (start, end) && start < b && a < end)
                })
                .collect();
            if !edits.is_empty() {
                let mut rows: Vec<Value> = serde_json::from_slice(&bytes)?;
                for (&(start, end), text) in edits.into_iter().rev() {
                    history::remember_transcript_spelling(&mut rows, start..end);
                    rows[start]["text"] = Value::String(text.clone());
                    if end > start + 1 {
                        rows[start]["end"] = rows[end - 1]["end"].clone();
                        if heard[start].src.is_some() {
                            rows[start]["src"][1] = rows[end - 1]["src"][1].clone();
                        }
                        rows.drain(start + 1..end);
                    }
                }
                let updated = serde_json::to_vec_pretty(&rows)?;
                history::save_with_history_and_sidecar_if_revision(
                    after,
                    dir,
                    label,
                    rev,
                    TRANSCRIPT,
                    &updated,
                    Some(&bytes),
                )?;
                return crate::revision_for_project(after);
            }
        }
    }
    crate::save_timeline(after, dir, label, rev)
}

fn caption_pairs<'a, 'b>(
    before: &'a Project,
    after: &'b mut Project,
) -> impl Iterator<
    Item = (
        &'a plastic_core::model::Item,
        &'b mut plastic_core::model::Item,
    ),
> {
    let by_id: BTreeMap<_, _> = before
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .filter(|i| matches!(i.content, Content::Caption { .. }))
        .map(|i| (i.id.as_str(), i))
        .collect();
    after
        .tracks
        .iter_mut()
        .flat_map(|t| &mut t.items)
        .filter_map(move |item| Some((*by_id.get(item.id.as_str())?, item)))
}

fn word_line(words: &[Word]) -> String {
    words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn words_for_text(old: &[Word], text: &str) -> Option<Vec<Word>> {
    let tokens: Vec<_> = text.split_whitespace().collect();
    let width = tokens.len() + 1;
    let cells = (old.len() + 1).checked_mul(width)?;
    if cells > 65_536 {
        return None;
    }
    let old_keys: Vec<_> = old.iter().map(|word| normalized(&word.text)).collect();
    let new_keys: Vec<_> = tokens.iter().map(|token| normalized(token)).collect();
    // Keep matching words as anchors, even if earlier corrections split or merge words.
    let mut suffix = vec![0; cells];
    for a in (0..old.len()).rev() {
        for b in (0..tokens.len()).rev() {
            let i = a * width + b;
            suffix[i] = if old_keys[a] == new_keys[b] {
                1 + suffix[i + width + 1]
            } else {
                suffix[i + width].max(suffix[i + 1])
            };
        }
    }
    let mut anchors = Vec::new();
    let (mut a, mut b) = (0, 0);
    while a < old.len() && b < tokens.len() {
        if old_keys[a] == new_keys[b] {
            anchors.push((a, b));
            a += 1;
            b += 1;
        } else if suffix[(a + 1) * width + b + 1] == suffix[a * width + b] {
            // On a tie, keep a substitution in place instead of shifting repeated words.
            a += 1;
            b += 1;
        } else if suffix[(a + 1) * width + b] >= suffix[a * width + b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    let mut result = Vec::new();
    (a, b) = (0, 0);
    for (end_a, end_b) in anchors.into_iter().chain([(old.len(), tokens.len())]) {
        if end_a - a == end_b - b {
            result.extend(old[a..end_a].iter().zip(&tokens[b..end_b]).map(|(word, text)| Word {
                text: (*text).into(),
                ..word.clone()
            }));
        } else if a < end_a && b < end_b {
            // A count-changing spelling shares the corrected span; there is no
            // measured timing boundary for the new tokens inside that span.
            result.push(Word { text: tokens[b..end_b].join(" "), start: old[a].start, end: old[end_a - 1].end });
        } else {
            return None;
        }
        if end_a < old.len() {
            result.push(Word { text: tokens[end_b].into(), ..old[end_a].clone() });
        }
        (a, b) = (end_a + 1, end_b + 1);
    }
    Some(result)
}

fn old_span<'a>(words: &'a [Word], new: &Word) -> Option<&'a [Word]> {
    let first = words.iter().position(|w| w.start == new.start)?;
    let last = words[first..].iter().position(|w| w.end == new.end)?;
    Some(&words[first..=first + last])
}

fn transcript_range(
    heard: &[crate::Heard],
    projected: &[crate::ProjectedWord],
    start: Time,
    words: &[Word],
) -> Option<Range<usize>> {
    let mut matches = Vec::with_capacity(words.len());
    let near = |a: f64, b: f64| (a - b).abs() <= 0.003;
    for old in words {
        let at = (start + old.start).secs();
        let end = (start + old.end).secs();
        let from = projected.partition_point(|w| w.word.start < at - 0.003);
        let mut matching = projected[from..]
            .iter()
            .take_while(|w| w.word.start <= at + 0.003)
            .filter(|w| w.word.text == old.text && near(w.word.end, end));
        let first = matching.next()?;
        if matching.any(|m| m.recorded != first.recorded || m.clock != first.clock) {
            return None;
        }
        matches.push(first);
    }
    let first = matches.first()?.recorded;
    let last = matches.last()?.recorded;
    matches.windows(2)
        .all(|w| {
            let (a, b) = (w[0].recorded, w[1].recorded);
            a + 1 == b
                && w[0].clock == w[1].clock
                && heard[a].media == heard[b].media
                && heard[a].aligned == heard[b].aligned
                && match (heard[a].src, heard[b].src) {
                    (Some(a), Some(b)) => a.0 <= b.0 && a.1 <= b.1,
                    (None, None) => true,
                    _ => false,
                }
        })
        .then_some(first..last + 1)
}

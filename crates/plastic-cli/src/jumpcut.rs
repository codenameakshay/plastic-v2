use anyhow::{Context, Result, ensure};
use clap::Args;
use plastic_core::model::Project;
use plastic_core::time::Time;
use plastic_media::silence::{DEFAULT_SILENCE_DB, cuts_from_silence, detect_silence};
use plastic_media::whisper::{SpokenWord, find_retakes};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;

use crate::joins::{IntoCut, RetakeEvidence};

pub const FILLERS: &str = "uh,um,basically,actually,okay,yeah,you know,I would say,like,right";

#[derive(Args)]
pub struct Options {
    #[arg(value_parser = crate::library::resolve_project)]
    pub project: PathBuf,
    #[arg(long, default_value_t = DEFAULT_SILENCE_DB, allow_hyphen_values = true)]
    pub silence_db: f32,
    #[arg(long, default_value_t = 0.35)]
    pub min_silence: f32,
    #[arg(long, default_value_t = 0.1)]
    pub pad: f64,
    /// Remove earlier repeated takes, including repeats found at existing cuts.
    #[arg(long)]
    pub retakes: bool,
    /// Cut filler words at quiet gaps or energy dips, with short audio crossfades (needs transcribe).
    #[arg(long)]
    pub fillers: bool,
    /// Replace the filler list with comma-separated words or phrases. "Like" and "right" still need a filler cue.
    #[arg(long, requires = "fillers")]
    pub words: Option<String>,
    /// Restore whole words at existing joins instead of removing timeline ranges.
    #[arg(long, conflicts_with_all = ["retakes", "fillers", "words", "dry_run", "silence_db", "min_silence", "pad"])]
    pub snap_joins: bool,
    /// Allow repair to rejoin clips and restore source removed by earlier edits.
    #[arg(long, requires = "snap_joins")]
    pub allow_heal: bool,
    /// Report the cuts without changing the project.
    #[arg(long)]
    pub dry_run: bool,
}

fn tokens(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn patterns(list: &str) -> Result<Vec<Vec<String>>> {
    let mut patterns: Vec<_> = list.split(',').map(tokens).collect();
    ensure!(
        patterns.iter().all(|p| !p.is_empty()),
        "--words needs comma-separated words or phrases"
    );
    patterns.sort_by_key(|p| std::cmp::Reverse(p.len()));
    Ok(patterns)
}

fn midpoint(word: &SpokenWord) -> f64 {
    (word.start + word.end) / 2.0
}

struct Candidate {
    kind: &'static str,
    text: String,
    from: f64,
    to: f64,
    from_bounds: (f64, f64),
    to_bounds: (f64, f64),
    fillers: Vec<(String, f64, f64)>,
}

fn contextual_filler(words: &[crate::ProjectedWord], tokens: &[Vec<String>], i: usize) -> bool {
    let same_clock = |j: usize| words.get(j).filter(|w| w.clock == words[i].clock);
    let get = |j: usize| same_clock(j).and_then(|_| tokens[j].first()).map_or("", String::as_str);
    let previous = i.checked_sub(1).map_or("", get);
    let next = get(i + 1);
    let before = i.checked_sub(1).and_then(same_clock).map_or("", |w| w.word.text.as_str());
    let isolated = before.ends_with([',', '.', '?', '!']) && words[i].word.text.ends_with(',');
    match get(i) {
        "right" => {
            let meaning = matches!(previous, "the" | "was" | "is" | "it" | "this" | "not" | "thats"
                | "turn" | "look" | "go" | "move" | "stay" | "keep")
                || matches!(next, "now" | "away" | "here" | "there" | "after" | "before" | "side" | "direction");
            !meaning && (isolated || (next == "so" && get(i + 2) != "that"))
        }
        "like" => {
            let hesitation = matches!(next, "uh" | "um");
            let article = i.checked_sub(1).and_then(|j| {
                if matches!(previous, "uh" | "um")
                    && words[i].clock == words[j].clock
                    && words[i].word.start - words[j].word.end <= 0.040
                    && !before.ends_with(['.', '?', '!'])
                {
                    j.checked_sub(1).filter(|&k| words[k].clock == words[j].clock
                        && words[j].word.start - words[k].word.end <= 0.040)
                } else {
                    Some(j)
                }
            });
            let inside_noun = matches!(article.map_or("", get), "the" | "a" | "your" | "our")
                && !matches!(article.and_then(|j| j.checked_sub(1)).map_or("", get), "and" | "or")
                && !matches!(next, "" | "is" | "are" | "can" | "would" | "should" | "will"
                    | "button" | "icon" | "count" | "reaction")
                && !words[i].word.text.ends_with(['.', ',', '?', '!']);
            let before_verb = matches!(previous, "to" | "just" | "can" | "could" | "should" | "will" | "ill" | "definitely")
                && matches!(next, "give" | "get" | "use" | "recommend" | "prove" | "go" | "do");
            isolated || inside_noun || before_verb
                || (hesitation && matches!(previous, "is" | "was" | "have" | "had" | "and"))
        }
        "actually" => words[i].word.text.ends_with(',') && matches!(next, "uh" | "um"),
        "okay" => {
            let clause_start = previous.is_empty() || before.ends_with(['.', '?', '!']);
            (clause_start && words[i].word.text.ends_with(',') || matches!(previous, "that" | "say"))
                && matches!(next, "so" | "lets" | "uh" | "um")
        }
        _ => true,
    }
}

fn filler_candidates(
    words: &[crate::ProjectedWord],
    patterns: &[Vec<String>],
    default_list: bool,
    kept_context: &mut Vec<Value>,
) -> Vec<Candidate> {
    let tokens: Vec<_> = words.iter().map(|w| tokens(&w.word.text)).collect();
    let mut runs: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let matched = patterns.iter().find_map(|pattern| {
            let mut rest = pattern.as_slice();
            for j in i..words.len() {
                if tokens[j].is_empty() || !rest.starts_with(&tokens[j]) {
                    break;
                }
                if j > i
                    && (words[j].word.start - words[j - 1].word.end > 0.25
                        || words[j - 1].word.text.ends_with(['.', '?', '!'])
                        || words[j].clock != words[i].clock)
                {
                    break;
                }
                rest = &rest[tokens[j].len()..];
                if rest.is_empty() {
                    return Some(j);
                }
            }
            None
        });
        let Some(j) = matched else {
            i += 1;
            continue;
        };
        let first = &words[i].word;
        if i == j
            && tokens[i].len() == 1
            && (default_list || matches!(tokens[i][0].as_str(), "like" | "right"))
            && !contextual_filler(words, &tokens, i)
        {
            kept_context.push(json!({
                "text": first.text, "from": first.start, "to": first.end,
                "context": words[i.saturating_sub(3)..(i+4).min(words.len())].iter()
                    .map(|w| w.word.text.as_str()).collect::<Vec<_>>().join(" "),
                "reason": "no clear filler cue; may carry meaning",
            }));
            i += 1;
            continue;
        }
        if let Some(run) = runs.last_mut().filter(|run| {
            let (_, end) = run[run.len() - 1];
            end + 1 == i && words[end].clock == words[i].clock
                && first.start - words[end].word.end <= 0.040
                && !words[end].word.text.ends_with(['.', '?', '!'])
        }) {
            run.push((i, j));
        } else {
            runs.push(vec![(i, j)]);
        }
        i = j + 1;
    }
    let text = |i: usize, j: usize| words[i..=j].iter()
        .map(|w| w.word.text.as_str()).collect::<Vec<_>>().join(" ");
    runs.into_iter().map(|run| {
        let i = run[0].0;
        let j = run[run.len() - 1].1;
        let first = &words[i].word;
        let last = &words[j].word;
        let prev = i.checked_sub(1).map(|p| &words[p].word);
        let next = words.get(j + 1).map(|p| &p.word);
        Candidate {
            kind: "filler",
            text: text(i, j),
            from: first.start,
            to: last.end,
            from_bounds: (
                prev.map_or(0.0, |w| w.end).max(words[i].clip.map_or(0.0, |(a, _)| a)),
                midpoint(first),
            ),
            to_bounds: (
                midpoint(last),
                next.map_or(f64::INFINITY, |w| w.start)
                    .min(words[j].clip.map_or(f64::INFINITY, |(_, b)| b)),
            ),
            fillers: run.into_iter().map(|(a, b)| (text(a, b), words[a].word.start, words[b].word.end)).collect(),
        }
    }).collect()
}

pub fn run(options: Options, include_dead_air: bool) -> Result<Value> {
    let Options {
        project,
        silence_db,
        min_silence,
        pad,
        retakes,
        fillers,
        words,
        snap_joins,
        allow_heal,
        dry_run,
    } = options;
    if snap_joins {
        return crate::run(crate::Cmd::Verify {
            project,
            fix_joins: true,
            allow_heal,
            options: Default::default(),
        });
    }
    crate::validate_jumpcut_options(silence_db, min_silence, pad)?;
    let patterns = fillers
        .then(|| patterns(words.as_deref().unwrap_or(FILLERS)))
        .transpose()?;
    let (mut p, rev) = Project::load_revision(&project).context("load project for jumpcut")?;
    crate::ensure_audio(&p)?;
    // Music fills every pause and lies under every take, so it would hide both.
    let speech = crate::speech_or_all(&p);
    let mut cuts = Vec::new();
    let mut removals = Vec::new();
    let mut kept = Vec::new();
    let mut kept_context = Vec::new();
    let mut filler_removed = Vec::new();
    let mut retake_choices = Vec::new();
    let mut replacements = Vec::new();
    let retake_scan = if retakes { crate::joins::retakes_at_joins(&speech, &project) } else { Default::default() };
    if include_dead_air && !fillers {
        let (_temp, wav) = crate::mix_project(&speech, &project)?;
        let silences = detect_silence(&wav, silence_db, min_silence)?;
        cuts.extend(
            cuts_from_silence(&silences, pad)
                .into_iter()
                .map(|(a, b)| (a, b, "silence")),
        );
    }
    if fillers || retakes {
        let projected = crate::resolve_speech_transcript(
            &p,
            &project,
            crate::read_transcript(&project).context("parse transcript for word removal")?,
        );
        let mut candidates = Vec::new();
        if retakes {
            let mut seen = HashSet::new();
            let words: Vec<_> = projected
                .iter()
                .filter(|w| seen.insert(w.recorded))
                .map(|w| w.word.clone())
                .collect();
            for (from, to) in find_retakes(&words, 15.0, 3) {
                // The independently decoded join takes take precedence over
                // overlapping or misaligned words in the long transcript.
                if retake_scan.matches.iter().any(|take| {
                    (from < take.cut_to && take.cut_from_hint < to)
                        || take.last_timeline.as_ref().is_some_and(|kept| from < kept.end && kept.start < to)
                }) {
                    continue;
                }
                // The end of a retake is the start of the take that must remain.
                let bounds = |at| {
                    let i = words.partition_point(|w| w.start < at);
                    (
                        i.checked_sub(1).map_or(0.0, |i| midpoint(&words[i])),
                        words.get(i).map_or(f64::INFINITY, midpoint),
                    )
                };
                candidates.push(Candidate {
                    kind: "retake",
                    text: words.iter().filter(|w| w.start >= from && w.start < to)
                        .map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                    from,
                    to,
                    from_bounds: bounds(from),
                    to_bounds: bounds(to),
                    fillers: Vec::new(),
                });
            }
        }
        if let Some(patterns) = patterns {
            candidates.extend(filler_candidates(&projected, &patterns, words.is_none(), &mut kept_context));
        }
        let mut scan = crate::joins::Scan::new(&speech, &project).confirm_restorations(true);
        for take in &retake_scan.matches {
            let finding = take.evidence.finding();
            if let Some(concern) = &take.concern {
                retake_choices.push(json!({ "take": take, "finding": finding, "status": "kept",
                    "reason": concern }));
                continue;
            }
            let Some(from) = scan.retake_start(take, silence_db)? else {
                retake_choices.push(json!({ "take": take, "finding": finding, "status": "kept",
                    "reason": "no clean gap before the earlier take" }));
                continue;
            };
            let to = crate::secs_to_time(take.cut_to);
            if from >= to {
                continue;
            }
            if take.evidence == RetakeEvidence::SkippedSource {
                if let Some(source) = scan.skipped_take(take, silence_db)? {
                    replacements.push((take, from, to, source));
                } else {
                    retake_choices.push(json!({ "take": take, "finding": finding, "status": "kept",
                        "reason": "no clean boundaries around the later take in the skipped source" }));
                }
                continue;
            }
            if scan.retake_overlaps_other_audio(take, from, to) {
                retake_choices.push(json!({ "take": take, "finding": finding, "status": "kept",
                    "reason": "the cut would remove other overlapping audio" }));
                continue;
            }
            cuts.push((from.secs(), to.secs(), "retake"));
            removals.push(crate::joins::provenance::Removal {
                from, to, reason: "retake", words: take.words.clone(), handle_limits: None, across_join: true,
            });
            retake_choices.push(json!({ "take": take, "finding": finding, "status": "cut",
                "cut_from": from.secs(), "cut_to": to.secs() }));
        }
        for c in candidates {
            let mut start = scan.snap(c.from, c.from_bounds.0, c.from_bounds.1, silence_db)?
                .map(|at| (at, scan.quiet_handle(at)));
            let mut end = scan.snap(c.to, c.to_bounds.0, c.to_bounds.1, silence_db)?
                .map(|at| (at, scan.quiet_handle(at)));
            let use_dip = c.kind == "filler" && (start.is_none() || end.is_none());
            if use_dip {
                if start.is_none() {
                    start = scan.snap_energy(c.from, c.from_bounds, IntoCut::Forward)?;
                }
                if end.is_none() {
                    end = scan.snap_energy(c.to, c.to_bounds, IntoCut::Backward)?;
                }
            }
            let reason = match (start, end) {
                (Some((a, left_handle)), Some((b, right_handle))) if a < b => {
                    cuts.push((a, b, c.kind));
                    for (text, from, to) in c.fillers {
                        filler_removed.push(json!({"text": text, "from": from, "to": to,
                            "cut_from": a, "cut_to": b, "energy_dip": use_dip}));
                    }
                    if let (Some(from), Some(to)) = (Time::try_from_secs(a), Time::try_from_secs(b)) {
                        removals.push(crate::joins::provenance::Removal {
                            from, to, reason: c.kind, words: c.text.split_whitespace().map(str::to_owned).collect(),
                            handle_limits: (c.kind == "filler").then_some([left_handle, right_handle]),
                            across_join: false,
                        });
                    }
                    continue;
                }
                (None, _) | (_, None) if c.kind == "filler" => "no safe quiet point or shared zero crossing within the word bounds",
                (None, None) => "no clean gap within 250 ms of either boundary",
                (None, _) => "no clean gap within 250 ms of the start",
                (_, None) => "no clean gap within 250 ms of the end",
                _ => "clean positions do not leave a cut range",
            };
            if c.fillers.is_empty() {
                kept.push(json!({ "kind": c.kind, "text": c.text, "from": c.from, "to": c.to, "reason": reason }));
            } else {
                kept.extend(c.fillers.into_iter().map(|(text, from, to)|
                    json!({ "kind": c.kind, "text": text, "from": from, "to": to, "reason": reason })));
            }
        }
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ranges: Vec<(Time, Time)> = Vec::new();
    for (from, to) in cuts
        .iter()
        .filter_map(|&(a, b, kind)| {
            if kind == "silence" {
                return Some((crate::secs_to_time(a), crate::secs_to_time(b)));
            }
            let time = |t| Time::try_from_secs(t);
            Some((time(a)?, time(b)?))
        })
    {
        if let Some((_, end)) = ranges.last_mut().filter(|(_, end)| from <= *end) {
            *end = (*end).max(to);
        } else if from < to {
            ranges.push((from, to));
        }
    }
    let before = p.duration();
    let mut after = plastic_core::edit::map_time(&ranges, before);
    if (!dry_run && after < before) || !replacements.is_empty() {
        let original = p.clone();
        if !ranges.is_empty() {
            crate::joins::cut_speech(&mut p, &ranges)?;
            crate::joins::provenance::record(&original, &mut p, &ranges, &removals);
        }
        for (take, from, to, source) in replacements.into_iter().rev() {
            let finding = take.evidence.finding();
            if ranges.iter().any(|&(a, b)| a < to && from < b) {
                retake_choices.push(json!({ "take": take, "finding": finding, "status": "kept",
                    "reason": "another cut overlaps the earlier take" }));
                continue;
            }
            let mapped = |at| plastic_core::edit::map_time(&ranges, at);
            match crate::joins::replace_retake(&mut p, take, mapped(from), mapped(to), source) {
                Ok(()) => retake_choices.push(json!({ "take": take, "finding": finding, "status": "replace",
                    "cut_from": from.secs(), "cut_to": to.secs(),
                    "kept_source_from": source.0.secs(), "kept_source_to": source.1.secs() })),
                Err(error) => retake_choices.push(json!({ "take": take, "finding": finding, "status": "kept",
                    "reason": format!("{error:#}") })),
            }
        }
        after = p.duration();
        if !dry_run && p != original {
            crate::graphic_gate::require_clean(
                Some(&original),
                &p,
                &project,
                "not cut, the project is unchanged",
            )?;
            crate::save_timeline(&p, &project, "jumpcut", &rev)?;
        }
    }
    retake_choices.sort_by(|a, b| a["take"]["timeline_time"].as_f64().unwrap_or_default()
        .total_cmp(&b["take"]["timeline_time"].as_f64().unwrap_or_default()));
    Ok(json!({
        "applied": !dry_run,
        "cuts": cuts.iter().map(|c| json!({ "from": c.0, "to": c.1, "reason": c.2 })).collect::<Vec<_>>(),
        "kept": kept,
        "kept_context": kept_context,
        "filler_removed": filler_removed,
        "retake_choices": retake_choices,
        "retake_check_errors": retake_scan.errors,
        "removed_seconds": (before - after).secs().max(0.0),
        "duration": if dry_run { before } else { p.duration() }.secs(),
    }))
}

use anyhow::{Context, Result, bail};
use plastic_core::model::{Content, Item, MediaKind, Project};
use plastic_core::time::Time;
use plastic_render::code_check::{
    DrawCheck, DrawOrder, changed_draws, check_draws, check_env, has_passed, lint_key, remember_passes,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use crate::inspect::Finding;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Usage { PendingOnly, Placed }

fn pending(item: &Item) -> bool {
    item.hidden && item.unsupported.get("pending").and_then(serde_json::Value::as_bool) == Some(true)
}

fn usage(p: &Project) -> HashMap<&str, Usage> {
    let mut usage = HashMap::new();
    for item in p.tracks.iter().flat_map(|track| &track.items) {
        let Content::Code { media, .. } = &item.content else { continue };
        if pending(item) {
            usage.entry(media.as_str()).or_insert(Usage::PendingOnly);
        } else {
            usage.insert(media.as_str(), Usage::Placed);
        }
    }
    usage
}

pub(crate) fn problems(before: Option<&Project>, after: &Project, dir: &Path) -> Result<Vec<String>> {
    let mut problems = changed_graphics(before, after, dir, &HashSet::new())?;
    problems.extend(shader_findings(before, after).map(|f| f.message));
    Ok(problems)
}

fn code_source<'a>(p: &'a Project, id: &str) -> Option<&'a str> {
    match &p.media.get(id)?.kind {
        MediaKind::Code { source, .. } => Some(source),
        _ => None,
    }
}

pub(crate) struct TimelineProblems {
    pub graphics: Vec<String>,
    pub shaders: Vec<String>,
}

pub(crate) fn timeline_problems(before: &Project, after: &Project, dir: &Path) -> Result<TimelineProblems> {
    Ok(TimelineProblems {
        graphics: timeline_graphics(before, after, dir)?,
        shaders: shader_findings(Some(before), after).map(|f| f.message).collect(),
    })
}

fn timeline_graphics(before: &Project, after: &Project, dir: &Path) -> Result<Vec<String>> {
    // TSX forks media when an item's asset bindings change to avoid changing other users.
    let forked: HashMap<_, _> = after.media.keys().filter(|id| !before.media.contains_key(*id))
        .filter_map(|id| code_source(after, id).map(|source| (id.as_str(), source))).collect();
    if forked.is_empty() {
        return changed_graphics(Some(before), after, dir, &HashSet::new());
    }
    let old_sources: HashMap<_, _> = before.tracks.iter().flat_map(|t| &t.items).filter(|i| !pending(i))
        .filter_map(|i| Some((i.id.as_str(), code_source(before, i.content.media()?)?))).collect();
    let mut same_source = HashMap::new();
    for item in after.tracks.iter().flat_map(|t| &t.items).filter(|i| !pending(i)) {
        let Content::Code { media, .. } = &item.content else { continue };
        let Some(new) = forked.get(media.as_str()) else { continue };
        let unchanged = old_sources.get(item.id.as_str()) == Some(new);
        same_source.entry(media.as_str()).and_modify(|all| *all &= unchanged).or_insert(unchanged);
    }
    let inherited = same_source.into_iter().filter_map(|(id, unchanged)| unchanged.then_some(id)).collect();
    changed_graphics(Some(before), after, dir, &inherited)
}

fn changed_graphics(before: Option<&Project>, after: &Project, dir: &Path, inherited: &HashSet<&str>) -> Result<Vec<String>> {
    let old_usage = before.map(usage).unwrap_or_default();
    let new_usage = usage(after);
    let candidates = after.media.keys().map(String::as_str).filter(|&id| {
        let new = new_usage.get(id);
        if new == Some(&Usage::PendingOnly) || inherited.contains(id) {
            return false;
        }
        let old = old_usage.get(id);
        if old == Some(&Usage::PendingOnly) || (old.is_none() && new == Some(&Usage::Placed)) {
            return true;
        }
        before.and_then(|p| code_source(p, id)) != code_source(after, id)
    });
    Ok(checked_findings(after, dir, candidates, changed_draws(before, after), DrawOrder::ForwardAndReverse)?
        .into_iter().map(|f| f.message).collect())
}

fn selected_items<'a>(p: &'a Project, range: &Range<Time>) -> HashSet<&'a str> {
    p.tracks.iter().flat_map(|track| &track.items)
        .filter(|item| crate::timeline_scope::overlaps(range, item))
        .map(|item| item.id.as_str()).collect()
}

pub(crate) fn verify_in(p: &Project, dir: &Path, range: Option<&Range<Time>>, media: Option<&BTreeSet<&str>>) -> Result<Vec<Finding>> {
    let items = range.map(|range| selected_items(p, range));
    let checks = changed_draws(None, p).into_iter().filter(|check| check.item.as_deref()
        .is_some_and(|id| items.as_ref().is_none_or(|items| items.contains(id)))).collect();
    let lint_ids = p.media.keys().map(String::as_str)
        .filter(|id| media.is_none_or(|media| media.contains(id)));
    checked_findings(p, dir, lint_ids, checks, DrawOrder::Forward)
}

fn checked_findings<'a>(
    p: &Project, dir: &Path, lint_ids: impl IntoIterator<Item = &'a str>, mut checks: Vec<DrawCheck>, order: DrawOrder,
) -> Result<Vec<Finding>> {
    let root = crate::repo_root();
    let lint_ids: Vec<_> = lint_ids.into_iter().filter(|id| code_source(p, id).is_some()).collect();
    // Saving checks changed graphics only, and compares pixels. That always runs in full.
    let env = (order == DrawOrder::Forward && !(lint_ids.is_empty() && checks.is_empty())).then(|| check_env(&root)).flatten();
    let env = env.as_deref();
    let mut passed = Vec::new();
    let mut out = Vec::new();
    for id in lint_ids {
        let key = env.zip(code_source(p, id)).map(|(env, source)| lint_key(env, source));
        if key.as_deref().is_some_and(has_passed) {
            continue;
        }
        let found = findings(p, [id])?;
        if found.is_empty() {
            passed.extend(key);
        } else {
            checks.retain(|check| check.media != id);
            out.extend(found);
        }
    }
    let key = |check: &DrawCheck| check.key(env?, p, dir);
    // Items that show the same graphic at the same times share one draw.
    let mut draws: Vec<(Option<String>, Vec<&DrawCheck>)> = Vec::new();
    for check in &checks {
        let key = key(check);
        if key.as_deref().is_some_and(has_passed) {
            continue;
        }
        match draws.iter_mut().find(|(other, _)| key.is_some() && *other == key) {
            Some((_, same)) => same.push(check),
            None => draws.push((key, vec![check])),
        }
    }
    let first: Vec<_> = draws.iter().map(|(_, same)| same[0].clone()).collect();
    let errors: HashMap<_, _> = check_draws(p, dir, &root, &first, order, &plastic_media::cancel::Cancel::new())?.into_iter().collect();
    let mut failed = Vec::new();
    for (index, (before, same)) in draws.into_iter().enumerate() {
        if let Some(error) = errors.get(&index) {
            // The outer context names the item that was drawn.
            let reason = error.chain().skip(1).map(ToString::to_string).collect::<Vec<_>>().join(": ");
            failed.extend(same.into_iter().map(|check| (check, reason.clone())));
        } else if before.is_some() && key(same[0]) == before {
            passed.extend(before);
        }
    }
    if !passed.is_empty() && check_env(&root).as_deref() == env {
        remember_passes(&passed);
    }
    for check in &checks {
        let Some((_, reason)) = failed.iter().find(|(other, _)| std::ptr::eq(*other, check)) else { continue };
        out.push(Finding {
            severity: "error",
            item: check.item.clone(),
            message: format!("{}: {reason}", check.label()),
            fix: format!("fix the draw of {}", check.media),
        });
    }
    Ok(out)
}

pub(crate) fn shader_findings<'a>(before: Option<&'a Project>, after: &'a Project) -> impl Iterator<Item = Finding> + 'a {
    shader_findings_in(before, after, None)
}

pub(crate) fn shader_findings_in<'a>(before: Option<&'a Project>, after: &'a Project, range: Option<&Range<Time>>) -> impl Iterator<Item = Finding> + 'a {
    let items = range.map(|range| selected_items(after, range));
    plastic_render::pass::changed_shaders(before, after).filter_map(move |(id, shader)| {
        if items.as_ref().is_some_and(|items| !items.contains(id)) {
            return None;
        }
        let error = plastic_render::pass::validate_shader(id, shader).err()?;
        Some(Finding {
            severity: "error",
            item: Some(id.to_owned()),
            message: error.to_string(),
            fix: format!("fix the GLSL source or parameter declarations of {id}"),
        })
    })
}

pub(crate) fn require_clean(before: Option<&Project>, after: &Project, dir: &Path, refusal: &str) -> Result<()> {
    let problems = problems(before, after, dir)?;
    if !problems.is_empty() {
        bail!("{refusal}:\n{}", problems.join("\n"));
    }
    Ok(())
}

pub(crate) fn findings<'a>(p: &Project, ids: impl IntoIterator<Item = &'a str>) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    for id in ids {
        let media = &p.media[id];
        let MediaKind::Code { source, .. } = &media.kind else { continue };
        let label = if media.name.is_empty() || media.name == id { id.to_owned() } else { format!("{id} ({})", media.name) };
        let lines = plastic_media::code::lint_source_findings(&crate::repo_root(), source)
            .with_context(|| format!("graphic {label}: lint unavailable"))?;
        if lines.is_empty() { continue; }
        let users: Vec<_> = p.tracks.iter().flat_map(|t| &t.items).filter(|i| i.content.media() == Some(id)).map(|i| i.id.as_str()).collect();
        let used_by = if users.is_empty() { "no item".into() } else { users.join(", ") };
        out.extend(lines.into_iter().map(|line| Finding {
            severity: "error",
            item: users.first().map(|id| (*id).to_owned()),
            message: format!("graphic {label}: {line}"),
            fix: format!("fix the source of {id} (used by {used_by})"),
        }));
    }
    Ok(out)
}

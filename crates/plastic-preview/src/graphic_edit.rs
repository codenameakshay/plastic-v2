use anyhow::{Context, Result, anyhow};
use plastic_core::model::{Content, Item, MediaKind, Project, ShaderItem};
use plastic_media::cancel::Cancel;
use plastic_render::code_check::{DrawCheck, DrawOrder, changed_draws, check_draws};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::thread::{self, JoinHandle};

pub(crate) fn pending(item: &Item) -> bool {
    item.hidden
        && item
            .unsupported
            .get("pending")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
}

fn source<'a>(project: &'a Project, id: &str) -> Option<&'a str> {
    match &project.media.get(id)?.kind {
        MediaKind::Code { source, .. } => Some(source),
        _ => None,
    }
}

fn placements(project: &Project) -> impl Iterator<Item = (&Item, &str, bool)> {
    project.tracks.iter().flat_map(|track| {
        track.items.iter().filter_map(|item| match &item.content {
            Content::Code { media, .. } => {
                Some((item, media.as_str(), track.visible && !item.hidden))
            }
            _ => None,
        })
    })
}

enum Source {
    Graphic(String, String),
    Shader(String, Box<ShaderItem>),
}

pub struct Checks {
    sources: Vec<Source>,
    draws: Vec<DrawCheck>,
    project: Option<Project>,
}

impl Checks {
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.draws.is_empty()
    }
}

pub fn changed_sources(before: &Project, after: &Project) -> Checks {
    let old: BTreeMap<_, _> = placements(before)
        .filter(|(item, _, _)| !pending(item))
        .map(|(item, media, visible)| (item.id.as_str(), (media, visible)))
        .collect();
    let mut used = BTreeSet::new();
    let mut placed = BTreeSet::new();
    let mut lint = BTreeSet::new();
    for (item, media, visible) in placements(after) {
        used.insert(media);
        if !pending(item) {
            placed.insert(media);
            if old
                .get(item.id.as_str())
                .is_none_or(|&(old_media, was_visible)| {
                    old_media != media || (visible && !was_visible)
                })
            {
                lint.insert(media);
            }
        }
    }
    let sources = after
        .media
        .keys()
        .filter_map(|id| {
            let candidate = source(after, id)?;
            let changed = source(before, id) != Some(candidate)
                && (!used.contains(id.as_str()) || placed.contains(id.as_str()));
            (changed || lint.contains(id.as_str())).then(|| Source::Graphic(id.clone(), candidate.to_owned()))
        })
        .chain(plastic_render::pass::changed_shaders(Some(before), after)
            .map(|(id, shader)| Source::Shader(id.to_owned(), Box::new(shader.clone()))))
        .collect();
    let draws = changed_draws(Some(before), after);
    let project = (!draws.is_empty()).then(|| after.clone());
    Checks { sources, draws, project }
}

pub fn validate(root: &Path, dir: &Path, checks: &Checks, cancel: &Cancel) -> Result<()> {
    for source in &checks.sources {
        cancel.check()?;
        match source {
            Source::Graphic(id, source) => plastic_media::code::lint_source_with_cancel(root, source, cancel)
                .map_err(|report| anyhow!("graphic {id} does not pass the lint:\n{report}"))?,
            Source::Shader(id, shader) => plastic_render::pass::validate_shader(id, shader)?,
        }
    }
    if let Some(project) = &checks.project
        && let Some((_, error)) = check_draws(project, dir, root, &checks.draws, DrawOrder::ForwardAndReverse, cancel)?.into_iter().next()
    {
        return Err(error);
    }
    Ok(())
}

pub struct Approval<T> {
    apply: Option<T>,
    worker: Option<JoinHandle<Result<()>>>,
    cancel: Cancel,
}

impl<T> Approval<T> {
    pub fn start(apply: T, check: impl FnOnce(&Cancel) -> Result<()> + Send + 'static) -> Result<Self> {
        let cancel = Cancel::new();
        let worker_cancel = cancel.clone();
        let worker = thread::Builder::new()
            .spawn(move || check(&worker_cancel))
            .context("start source check worker")?;
        Ok(Self {
            apply: Some(apply),
            worker: Some(worker),
            cancel,
        })
    }

    pub fn invalidate(&mut self) {
        self.apply = None;
        self.cancel.cancel();
    }

    pub fn is_ready(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }

    pub fn finish(mut self) -> Result<T> {
        let apply = self
            .apply
            .take()
            .context("source edit discarded: the project changed while checking")?;
        self.join()?;
        Ok(apply)
    }

    fn join(&mut self) -> Result<()> {
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| anyhow!("source check worker stopped"))??;
        }
        Ok(())
    }
}

impl<T> Drop for Approval<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
        let _ = self.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn pending_graphic_lint_does_not_wait_or_publish_a_stale_edit() -> Result<()> {
        let (release, waiting) = channel();
        let (observed, cancelled) = channel();
        let mut approval = Approval::start("place at original playhead", move |cancel| {
            waiting.recv()?;
            observed.send(cancel.is_cancelled())?;
            Ok(())
        })?;
        let ready_before_release = approval.is_ready();
        approval.invalidate();
        release.send(())?;
        assert!(!ready_before_release);
        assert_eq!(
            approval.finish().unwrap_err().to_string(),
            "source edit discarded: the project changed while checking"
        );
        assert!(cancelled.recv()?, "stale validation kept running");
        assert_eq!(
            Approval::start("place at original playhead", |_| Ok(()))?.finish()?,
            "place at original playhead"
        );
        Ok(())
    }
}

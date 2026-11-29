use anyhow::{Context, Result, ensure};
use plastic_core::history;
use plastic_core::model::{MediaKind, Project};
use plastic_core::time::Time;
use plastic_media::probe::{ProbeKind, probe};
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) const DIVERGENT_PROJECTION_MESSAGE: &str =
    "timeline.tsx differs from the current project projection; automatic apply is paused until canonical source is restored. Use `plastic source apply` to import it explicitly";

#[derive(PartialEq)]
struct Stamp {
    inode: u64,
    changed: (i64, i64),
    len: u64,
}

impl From<Metadata> for Stamp {
    fn from(meta: Metadata) -> Self {
        Self { inode: meta.ino(), changed: (meta.ctime(), meta.ctime_nsec()), len: meta.len() }
    }
}

#[derive(Default)]
pub(crate) struct TimelineWatch {
    last_poll: Option<Instant>,
    observed_revision: Option<String>,
    canonical_baseline: bool,
    canonical_roundtrip: Option<bool>,
    attempted: Option<(Stamp, String)>,
}

pub(super) struct TimelineEdit {
    source: String,
    revision: String,
    pub project: Project,
}

impl TimelineWatch {
    pub(super) fn is_canonical_baseline(&self) -> bool {
        self.canonical_baseline
    }

    pub(super) fn poll(&mut self, dir: &Path, saved: &Project, revision: &str) -> Result<Option<TimelineEdit>> {
        self.poll_with_projection(dir, saved, revision, || history::print_source(dir, saved, revision))
    }

    fn poll_with_projection(
        &mut self,
        dir: &Path,
        saved: &Project,
        revision: &str,
        canonical_source: impl FnOnce() -> Result<String>,
    ) -> Result<Option<TimelineEdit>> {
        if self.last_poll.is_some_and(|at| at.elapsed() < Duration::from_millis(200)) {
            return Ok(None);
        }
        self.last_poll = Some(Instant::now());
        // A project save publishes project.json before its derived timeline.tsx.
        // Never treat either half of that transaction as user edit authority.
        match dir.join(".project-transaction.json").symlink_metadata() {
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("check project publication state"),
        }
        let path = dir.join("timeline.tsx");
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("read timeline.tsx metadata"),
        };
        let stamp = Stamp::from(meta);
        if self.attempted.as_ref().is_some_and(|(seen, rev)| *seen == stamp && rev == revision) {
            return Ok(None);
        }
        let source = fs::read_to_string(&path).context("read timeline.tsx")?;
        // Wait for a later poll if the file was still being written or atomically replaced.
        match fs::symlink_metadata(&path) {
            Ok(current) => {
                if Stamp::from(current) != stamp {
                    return Ok(None);
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("recheck timeline.tsx metadata"),
        }
        let revision_changed = self.observed_revision.as_deref() != Some(revision);
        let canonical = canonical_source()?;
        if revision_changed {
            self.observed_revision = Some(revision.to_owned());
            self.canonical_baseline = source == canonical;
            self.canonical_roundtrip = None;
            self.attempted = Some((stamp, revision.to_owned()));
            // A divergent projection at the start of a revision is not an
            // import. Keep refusing its descendants until canonical output
            // returns; explicit source/apply remains the import path.
            if !self.canonical_baseline {
                anyhow::bail!("{DIVERGENT_PROJECTION_MESSAGE}");
            }
            return Ok(None);
        }
        if !self.canonical_baseline {
            if source == canonical {
                self.canonical_baseline = true;
                self.attempted = Some((stamp, revision.to_owned()));
                return Ok(None);
            }
            self.attempted = Some((stamp, revision.to_owned()));
            anyhow::bail!("{DIVERGENT_PROJECTION_MESSAGE}");
        }
        if source == canonical {
            self.attempted = Some((stamp, revision.to_owned()));
            return Ok(None);
        }
        self.attempted = Some((stamp, revision.to_owned()));
        // A generated source file is a valid edit base only if parsing it
        // preserves the exact saved model. Verify this once per revision,
        // before applying any independently observed change.
        if self.canonical_roundtrip.is_none() {
            let roundtrip = match plastic_core::tsx::apply(None, saved, &canonical, dir, false) {
                Ok(applied) => applied.conflicts.is_empty()
                    && applied.ingest.is_empty()
                    && applied.project == *saved,
                Err(error) => {
                    self.canonical_roundtrip = Some(false);
                    anyhow::bail!("canonical timeline projection cannot be verified for automatic apply: {error:#}");
                }
            };
            self.canonical_roundtrip = Some(roundtrip);
        }
        if self.canonical_roundtrip == Some(false) {
            anyhow::bail!("canonical timeline projection does not preserve the saved project; automatic apply is paused until an update or explicit source apply");
        }
        // Unchanged invalid edits are not reparsed on each polling tick; a
        // new file stamp or revision is still eligible for another attempt.
        TimelineEdit::prepare(dir, source, saved, revision)
    }
}

impl TimelineEdit {
    fn prepare(dir: &Path, source: String, saved: &Project, revision: &str) -> Result<Option<Self>> {
        let mut headers = source.lines().map(str::trim)
            .filter_map(|line| line.strip_prefix("// plastic:rev")
                .filter(|rest| rest.is_empty() || rest.starts_with([' ', '\t', ':'])));
        ensure!(headers.next().is_some_and(|header| header.trim() == revision) && headers.next().is_none(),
            "the file needs the current plastic:rev {revision}; print the timeline again and reapply the edit");
        let mut applied = plastic_core::tsx::apply(None, saved, &source, dir, false)?;
        ensure!(applied.conflicts.is_empty(), "{}", applied.conflicts.join("; "));
        for path in &applied.ingest {
            let canonical = path.canonicalize().with_context(|| format!("resolve media {}", path.display()))?;
            let info = probe(&canonical)?;
            let duration = || Time::try_from_secs(info.duration).context("invalid media duration");
            let kind = match (info.kind, &info.video) {
                (ProbeKind::Image, Some(v)) => MediaKind::Image { width: v.width, height: v.height },
                (ProbeKind::Video, Some(v)) => MediaKind::Video {
                    width: v.width, height: v.height, duration: duration()?, has_audio: info.audio.is_some(),
                },
                (ProbeKind::Audio, _) => MediaKind::Audio { duration: duration()? },
                _ => anyhow::bail!("{} has no usable media", canonical.display()),
            };
            for media in applied.project.media.values_mut().filter(|m| m.path == *path) {
                media.path = canonical.clone();
                media.kind = kind.clone();
            }
        }
        applied.finish_ingested_framing();
        let project = applied.project;
        ensure!(crate::locked_items_unchanged(saved, &project), "timeline.tsx would change a locked track");
        let problems = project.problems();
        ensure!(problems.is_empty(), "{}", problems.join("; "));
        Ok((project != *saved).then(|| Self { source, revision: revision.to_owned(), project }))
    }

    pub(super) fn commit(&self, dir: &Path) -> Result<bool> {
        history::save_timeline_if_source(&self.project, dir, "edit timeline.tsx", &self.revision, self.source.as_bytes())
    }

    pub(super) fn merge_live(&self, saved: &Project, live: &Project) -> Result<Project> {
        let merged = plastic_core::merge::merge(saved, live, &self.project);
        ensure!(!merged.blocked && merged.conflicts.is_empty(),
            "timeline.tsx conflicts with unsaved editor changes; resolve them and save the file again");
        Ok(merged.project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Result<(crate::PreviewCache, Project, String, String)> {
        let root = crate::PreviewCache::new(true)?;
        let project: Project = serde_json::from_value(json!({
            "id": "fixture", "name": "Fixture",
            "canvas": {"width": 320, "height": 180, "fps": 30, "sample_rate": 48000},
            "media": {},
            "tracks": [{"id": "titles", "name": "Titles", "kind": "video", "visible": true, "muted": false,
                "items": [{"id": "title", "name": "Title", "start": 0, "end": "2s", "type": "text",
                    "text": "Original title", "style": plastic_core::model::TextStyle::default(),
                    "look": plastic_core::model::Look::default()}]}]
        }))?;
        project.save(&root.path)?;
        let (_, revision) = Project::load_revision(&root.path)?;
        let source = fs::read_to_string(root.path.join("timeline.tsx"))?;
        Ok((root, project, revision, source))
    }

    #[test]
    fn x3_watched_save_applies_once_and_undo_restores_original() -> Result<()> {
        let (root, saved, revision, source) = fixture()?;
        let dir = &root.path;
        let path = dir.join("timeline.tsx");
        let mut watch = TimelineWatch::default();
        assert!(watch.poll(dir, &saved, &revision)?.is_none());
        let newer = source.replace("Original title", "New title");
        assert_ne!(newer, source);
        fs::write(&path, newer)?;
        watch.last_poll = None;
        let edit = watch.poll(dir, &saved, &revision)?.context("watch missed save")?;
        assert!(edit.commit(dir)?);
        let (project, new_revision) = Project::load_revision(dir)?;
        assert_ne!(new_revision, revision);
        assert!(fs::read_to_string(&path)?.contains("New title"));
        assert!(TimelineWatch::default().poll(dir, &project, &new_revision)?.is_none());
        assert_eq!(history::list(dir)?.len(), 1);
        assert_eq!(history::undo(dir, None)?, saved);
        assert_eq!(Project::load(dir)?, saved);
        Ok(())
    }

    #[test]
    fn x3_watch_refuses_edits_when_prior_projection_is_lossy() -> Result<()> {
        let (root, saved, revision, source) = fixture()?;
        let dir = &root.path;
        let lossy_projection = source.replace("Original title", "Stale projected title");
        fs::write(dir.join("timeline.tsx"), &lossy_projection)?;

        let mut watch = TimelineWatch::default();
        assert!(watch.poll_with_projection(dir, &saved, &revision, || Ok(lossy_projection.clone()))?.is_none());
        let edited = lossy_projection.replace("Stale projected title", "Independent edit");
        assert_ne!(edited, lossy_projection);
        fs::write(dir.join("timeline.tsx"), &edited)?;
        watch.last_poll = None;

        assert!(watch.poll_with_projection(dir, &saved, &revision, || Ok(lossy_projection.clone())).is_err());
        assert_eq!(Project::load(dir)?, saved);
        assert_eq!(fs::read_to_string(dir.join("timeline.tsx"))?, edited);
        Ok(())
    }

    #[test]
    fn x3_watched_edit_preserves_import_provenance() -> Result<()> {
        let (root, mut saved, _, _) = fixture()?;
        let dir = &root.path;
        saved.provenance = Some(plastic_core::model::Provenance {
            source: dir.join("source.bundle"),
            hashes: std::collections::BTreeMap::from([("asset.mov".into(), "abc123".into())]),
        });
        history::save_with_history(&saved, dir, "import source provenance")?;
        let (_, revision) = Project::load_revision(dir)?;
        let path = dir.join("timeline.tsx");
        let canonical = fs::read_to_string(&path)?;
        let mut watch = TimelineWatch::default();
        assert!(watch.poll(dir, &saved, &revision)?.is_none());

        fs::write(&path, canonical.replace("Original title", "Edited with provenance"))?;
        watch.last_poll = None;
        let edit = watch.poll(dir, &saved, &revision)?.context("watch missed imported-project edit")?;
        assert!(edit.commit(dir)?);
        assert_eq!(Project::load(dir)?.provenance, saved.provenance);
        Ok(())
    }

    #[test]
    fn x3_new_revision_projection_is_not_treated_as_an_independent_source_edit() -> Result<()> {
        let (root, saved, revision, _) = fixture()?;
        let dir = &root.path;
        let mut watch = TimelineWatch::default();
        assert!(watch.poll(dir, &saved, &revision)?.is_none());

        let mut external = saved.clone();
        external.name = "External project revision".into();
        history::save_with_history(&external, dir, "external editor")?;
        let (_, next_revision) = Project::load_revision(dir)?;
        let path = dir.join("timeline.tsx");
        let projection = fs::read_to_string(&path)?.replace("Original title", "Other editor projection");
        fs::write(&path, &projection)?;

        watch.last_poll = None;
        let error = match watch.poll(dir, &external, &next_revision) {
            Err(error) => error,
            Ok(_) => anyhow::bail!("watch accepted a divergent new-revision projection"),
        };
        let mut stale_note = Some(format!("{}{error:#}", super::super::TIMELINE_NOT_APPLIED_NOTE));
        watch.last_poll = None;
        assert!(watch.poll(dir, &external, &next_revision)?.is_none());
        super::super::clear_restored_timeline_note(&watch, &mut stale_note);
        let expected_stale_note = format!("{}{DIVERGENT_PROJECTION_MESSAGE}", super::super::TIMELINE_NOT_APPLIED_NOTE);
        assert_eq!(stale_note.as_deref(), Some(expected_stale_note.as_str()), "a divergent projection must keep its warning");
        assert_eq!(Project::load(dir)?, external);
        assert_eq!(fs::read_to_string(&path)?, projection);

        let live_edit = projection
            .replace("Other editor projection", "Independent live edit")
            .replace("visible={true}", "visible={false}");
        assert_ne!(live_edit, projection, "fixture must include a disjoint timeline field edit");
        fs::write(&path, &live_edit)?;
        watch.last_poll = None;
        if let Ok(Some(edit)) = watch.poll(dir, &external, &next_revision) {
            edit.commit(dir)?;
        }
        assert_eq!(Project::load(dir)?, external, "watching must not commit a divergent projection");
        assert_eq!(fs::read_to_string(&path)?, live_edit);

        let canonical = history::print_source(dir, &external, &next_revision)?;
        fs::write(&path, &canonical)?;
        watch.last_poll = None;
        assert!(watch.poll(dir, &external, &next_revision)?.is_none(), "canonical resync must restore the baseline");
        super::super::clear_restored_timeline_note(&watch, &mut stale_note);
        assert_eq!(stale_note, None, "restoring canonical source clears its stale warning");
        let mut unrelated = Some("another editor status".into());
        super::super::clear_restored_timeline_note(&watch, &mut unrelated);
        assert_eq!(unrelated.as_deref(), Some("another editor status"), "restoration must not hide unrelated status");
        let accepted = canonical.replace("Original title", "After canonical resync");
        fs::write(&path, &accepted)?;
        watch.last_poll = None;
        assert!(watch.poll(dir, &external, &next_revision)?.is_some(), "valid edits after resync must work");
        Ok(())
    }

    #[test]
    fn x3_watched_save_preserves_newer_file_and_project_edits() -> Result<()> {
        let (root, saved, revision, source) = fixture()?;
        let dir = &root.path;
        let path = dir.join("timeline.tsx");
        let mut watch = TimelineWatch::default();
        assert!(watch.poll(dir, &saved, &revision)?.is_none());
        let first = source.replace("Original title", "First title");
        fs::write(&path, &first)?;
        watch.last_poll = None;
        let edit = watch.poll(dir, &saved, &revision)?.context("watch missed save")?;
        let second = source.replace("Original title", "Second title");
        fs::write(&path, &second)?;
        assert!(edit.commit(dir).is_err());
        assert_eq!(fs::read_to_string(&path)?, second);
        assert_eq!(Project::load(dir)?, saved);
        assert!(history::list(dir)?.is_empty());

        let mut newer_project = saved.clone();
        newer_project.name = "Newer editor save".into();
        history::save_with_history(&newer_project, dir, "another editor")?;
        fs::write(&path, &first)?;
        assert!(edit.commit(dir).is_err());
        assert_eq!(fs::read_to_string(&path)?, first);
        let (project, new_revision) = Project::load_revision(dir)?;
        assert_eq!(project, newer_project);
        assert_eq!(history::list(dir)?.len(), 1);
        assert!(TimelineWatch::default().poll(dir, &project, &new_revision).is_err());
        Ok(())
    }

    #[test]
    fn x3_watched_save_merges_disjoint_live_edits_but_refuses_overlap() -> Result<()> {
        let (root, saved, revision, source) = fixture()?;
        let dir = &root.path;
        let mut watch = TimelineWatch::default();
        assert!(watch.poll(dir, &saved, &revision)?.is_none());
        let edited = source.replace("Original title", "From file");
        fs::write(dir.join("timeline.tsx"), &edited)?;
        watch.last_poll = None;
        let edit = watch.poll(dir, &saved, &revision)?.context("watch missed save")?;
        let mut live = saved.clone();
        live.name = "From editor".into();
        let merged = edit.merge_live(&saved, &live)?;
        assert_eq!(merged.name, "From editor");
        assert_eq!(merged.tracks, edit.project.tracks);
        let plastic_core::model::Content::Text { text, .. } = &mut live.tracks[0].items[0].content else {
            anyhow::bail!("test fixture does not contain text")
        };
        *text = "Conflicting live title".into();
        assert!(edit.merge_live(&saved, &live).is_err());
        assert_eq!(Project::load(dir)?, saved);
        assert_eq!(fs::read_to_string(dir.join("timeline.tsx"))?, edited);
        Ok(())
    }
}

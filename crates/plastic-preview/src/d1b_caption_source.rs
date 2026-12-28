use anyhow::Result;
use plastic_core::history;
use plastic_core::model::Project;
use plastic_core::transcript::Heard;
use std::ffi::OsString;
use std::path::Path;

pub(super) fn stage(project: &Project, dir: &Path, staged: &Path) -> Result<Vec<OsString>> {
    let dir = dir.canonicalize()?;
    let words = source_words(project, &dir)?;
    let mut snapshot = project.clone();
    for media in snapshot.media.values_mut() {
        if !media.path.is_absolute() {
            media.path = dir.join(&media.path);
        }
    }
    snapshot.save_new(staged)?;
    if !words.is_empty() {
        let (_, revision) = Project::load_revision(staged)?;
        history::write_sidecar_if_revision(
            staged, "transcript.json", &serde_json::to_vec(&words)?, &revision, None,
        )?;
        // The CLI already projects source words onto the audible edit. It
        // recognizes only uncached sources when this sidecar is present.
        return Ok(vec![
            "audio".into(), "captions".into(), staged.into(),
            "--apply".into(), "--language".into(), "auto".into(),
        ]);
    }
    Ok(vec![
        "--transcribe-supervised".into(), "transcribe".into(), staged.into(),
        "--captions".into(), "--language".into(), "auto".into(),
    ])
}

pub(crate) fn source_words(project: &Project, dir: &Path) -> Result<Vec<Heard>> {
    let (saved, revision) = Project::load_revision(dir)?;
    let Some(bytes) = history::read_sidecar(dir, "transcript.json")? else { return Ok(Vec::new()) };
    if Project::load_revision(dir)?.1 != revision {
        return Ok(Vec::new());
    }
    let Ok(mut words) = serde_json::from_slice::<Vec<Heard>>(&bytes) else { return Ok(Vec::new()) };
    let same_source = |id: &str| saved.media.get(id).zip(project.media.get(id))
        .is_some_and(|(before, now)| before.path == now.path && before.kind == now.kind);
    words.retain(|word| {
        !word.text.trim().is_empty()
            && word.media.as_deref().is_some_and(same_source)
            && word.src.is_some_and(|(start, end)| start.is_finite() && end.is_finite()
                && start >= 0.0 && end > start)
    });
    history::recover_legacy_stem_links(dir, &saved, &mut words);
    for word in &mut words {
        word.aligned.retain(|id| same_source(id));
    }
    Ok(words)
}

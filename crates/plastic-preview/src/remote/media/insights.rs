//! What is said and shown in the footage. Pictures are cached by the window's own code; speech is kept beside them.
use super::*;
use plastic_media::visual_insights::SourceStamp;

const MOST_HITS: usize = 300;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct SpeechSeg { from: f64, to: f64, pub(super) text: String }

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved { stamp: SourceStamp, segments: Vec<SpeechSeg> }

fn speech_file(dir: &Path, media: &str) -> PathBuf {
    dir.join(".plastic/transcripts/speech").join(format!("{}.json", hex::encode(&Sha256::digest(media)[..12])))
}

/// Saved speech of a file, if the file is still the one that was heard.
pub(super) fn speech(dir: &Path, media: &str, source: &Path) -> Option<Vec<SpeechSeg>> {
    let saved: Saved = serde_json::from_slice(&std::fs::read(speech_file(dir, media)).ok()?).ok()?;
    (SourceStamp::read(source).ok()? == saved.stamp).then_some(saved.segments)
}

fn save_speech(dir: &Path, media: &str, saved: &Saved) -> Result<()> {
    app::atomic_json(&speech_file(dir, media), &serde_json::to_value(saved)?)
}

/// Every moment of a file, in order.
pub(super) fn moments(dir: &Path, id: &str, media: &Media, source: &Path) -> Vec<Value> {
    let mut all = Vec::new();
    if matches!(media.kind, MediaKind::Video { .. }) && let Some(seen) = visual_insights::cached_visual_insights(dir, source) {
        all.extend(w2_library_insights::visual_segments(seen).into_iter().map(|s| json!({"kind": "visual", "from": s.from, "to": s.to, "text": s.text})));
    }
    all.extend(speech(dir, id, source).unwrap_or_default().into_iter().map(|s| json!({"kind": "speech", "from": s.from, "to": s.to, "text": s.text})));
    all.sort_by(|a, b| a["from"].as_f64().unwrap_or(0.).total_cmp(&b["from"].as_f64().unwrap_or(0.)));
    all
}

fn says(moment: &Value, query: &str) -> bool {
    moment["text"].as_str().is_some_and(|text| text.to_lowercase().contains(query))
}

pub(super) fn matches(dir: &Path, id: &str, media: &Media, source: &Path, query: &str) -> bool {
    moments(dir, id, media, source).iter().any(|moment| says(moment, query))
}

pub(super) fn get(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let (session, id) = (remote.session(control::text(params, "project")?)?, control::text(params, "media")?);
    let (project, _) = session.project();
    let media = project.media.get(id).context("Media is no longer in the project.")?;
    let source = project.media_path(&session.dir, id).filter(|path| path.is_file())
        .context("The file of this media is missing. Find it first, then analyze it.")?;
    let (visual, speech_wanted) = kinds(&media.kind);
    Ok(json!({
        "media": id,
        "segments": moments(&session.dir, id, media, &source),
        // What an analysis would still add on this Mac.
        "waiting": (visual && visual_insights::cached_visual_insights(&session.dir, &source).is_none())
            || (speech_wanted && whisper::model_path().is_file() && speech(&session.dir, id, &source).is_none()),
        "speech_wanted": speech_wanted,
        "whisper_installed": whisper::model_path().is_file(),
        "whisper_setup": caption_jobs::WHISPER_SETUP,
        "whisper_model_size": caption_jobs::WHISPER_MODEL_SIZE,
    }))
}

pub(super) fn search(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let query = params["query"].as_str().unwrap_or("").trim().to_lowercase();
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let mut entries: Vec<_> = project.media.iter().collect();
    entries.sort_by_key(|(id, media)| (media.name.to_lowercase(), (*id).clone()));
    let mut hits = Vec::new();
    let mut analyzed = 0;
    for (id, media) in entries {
        let Some(source) = project.media_path(&session.dir, id).filter(|path| path.is_file()) else { continue };
        let moments = moments(&session.dir, id, media, &source);
        analyzed += usize::from(!moments.is_empty());
        for mut moment in moments.into_iter().filter(|moment| says(moment, &query)) {
            moment["media"] = json!(id);
            moment["media_name"] = json!(media.name);
            hits.push(moment);
        }
    }
    let total = hits.len();
    hits.truncate(MOST_HITS);
    Ok(json!({"hits": hits, "total": total, "analyzed": analyzed}))
}

fn kinds(kind: &MediaKind) -> (bool, bool) {
    (matches!(kind, MediaKind::Video { .. }), matches!(kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }))
}

/// Analyzes what is not known yet, or only `only`. `again` listens once more to speech that is already saved.
pub(super) fn analyze(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let id = control::text(params, "media")?.to_owned();
    let (project, _) = session.project();
    let media = project.media.get(&id).context("Media is no longer in the project.")?;
    let path = project.media_path(&session.dir, &id).filter(|path| path.is_file())
        .context("The file of this media is missing. Find it first, then analyze it.")?;
    let (visual, speech_wanted) = kinds(&media.kind);
    anyhow::ensure!(visual || speech_wanted, "Insights are only available for video and audio.");
    let only = params["only"].as_str();
    anyhow::ensure!(only.is_none_or(|kind| matches!(kind, "visual" | "speech")), "Choose visual or speech.");
    let visual = visual && only != Some("speech");
    let listen = speech_wanted && only != Some("visual") && (params["again"] == true || speech(&session.dir, &id, &path).is_none());
    // The window analyzes one file at a time too: both models want the whole Mac.
    let busy = Busy::take("insights".into(), "Another clip is being analyzed. Wait for it to finish.")?;
    let dir = session.dir.clone();
    jobs::start(remote, "media", &format!("Analyze {}", media.name), Some(&session), move |handle| {
        let _busy = busy;
        let mut problems = Vec::new();
        let mut done = 0;
        if visual {
            handle.progress(Some(0.2), "Analyzing picture…");
            match visual_insights::visual_insights(&dir, &path) {
                Ok(_) => done += 1,
                Err(error) => problems.push(json!({"kind": "visual", "text": format!("{error:#}")})),
            }
        }
        handle.cancel.check()?;
        if listen {
            handle.progress(Some(0.6), "Transcribing speech…");
            let heard = (|| {
                let stamp = SourceStamp::read(&path)?;
                let words = whisper::transcribe(&path, &whisper::model_path(), "auto")?;
                anyhow::ensure!(SourceStamp::read(&path)? == stamp, "Source changed. Analyze it again.");
                let segments = w2_library_insights::segments(&words).into_iter().map(|s| SpeechSeg { from: s.from, to: s.to, text: s.text }).collect();
                save_speech(&dir, &id, &Saved { stamp, segments })
            })();
            match heard {
                Ok(()) => done += 1,
                Err(error) => problems.push(json!({"kind": "speech", "text": format!("{error:#}")})),
            }
        }
        // One half that worked is worth showing, with the reason why the other did not.
        anyhow::ensure!(done > 0 || problems.is_empty(), "{}",
            problems.iter().filter_map(|problem| problem["text"].as_str()).collect::<Vec<_>>().join(" · "));
        Ok(json!({"media": id, "problems": problems}))
    })
}

#[cfg(test)]
#[test]
fn speech_is_kept_on_disk_until_its_file_changes() {
    let dir = std::env::temp_dir().join(format!("plastic-speech-{}", u5_projects::unique_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("talk.wav");
    std::fs::write(&source, b"first").unwrap();
    let segments = vec![SpeechSeg { from: 1., to: 2., text: "Hello there".into() }];
    save_speech(&dir, "talk", &Saved { stamp: SourceStamp::read(&source).unwrap(), segments }).unwrap();
    let media = Media { name: "talk".into(), path: "talk.wav".into(), kind: MediaKind::Audio { duration: Time::from_millis(3000) } };
    assert!(matches(&dir, "talk", &media, &source, "hello"));
    assert!(!matches(&dir, "talk", &media, &source, "goodbye"));
    std::fs::write(&source, b"another file").unwrap();
    assert!(speech(&dir, "talk", &source).is_none(), "a relinked file has other words");
    std::fs::remove_dir_all(dir).unwrap();
}

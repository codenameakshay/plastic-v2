use crate::{
    AudioCmd, Cmd, Project, TempDir, audio_tools, export_text, library, run, transcription,
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use plastic_core::{history, model::{Media, MediaKind, TrackKind}, time::Time, transcript::Heard};
use plastic_media::{cancel::Cancel, probe, process::Cleanup, separate::{self, Mode}};
use plastic_media::whisper::{self, SpokenWord};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct TranscribeArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    pub media: String,
    #[arg(long, value_parser = ["text", "words", "json", "srt", "vtt"], default_value = "text")]
    pub format: String,
    #[arg(long, default_value = "auto")]
    pub language: String,
    /// Ignore a cached result and run Whisper again.
    #[arg(long)]
    pub force: bool,
    /// Report the words in timeline seconds rather than source seconds.
    #[arg(long)]
    pub timeline: bool,
    /// First second to report, in the selected clock.
    #[arg(long)]
    pub from: Option<f64>,
    /// Stop before this second, in the selected clock.
    #[arg(long)]
    pub to: Option<f64>,
}

pub fn transcribe(a: TranscribeArgs) -> Result<Value> {
    let model = whisper::model_path();
    transcribe_with(a, &model, |path, lang| {
        whisper::transcribe_detect(path, &model, lang)
    })
}

fn invalidate_transcript_cache(cache: &Path) -> Result<()> {
    match fs::remove_file(cache) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("invalidate transcript cache"),
    }
}

fn save_transcript_cache(project: &Path, cache: &Path, bytes: &[u8]) -> Result<()> {
    plastic_core::history::with_asset_write(project, || {
        crate::agent_install::atomic_write(cache, bytes)
    })
}

fn transcript_slot(id: &str) -> String {
    hex::encode(Sha256::digest(id.as_bytes()))
}

fn transcript_cache(project: &Path, id: &str) -> PathBuf {
    project.join(".plastic/transcripts").join(format!("media-{}.json", transcript_slot(id)))
}

fn transcript_job(project: &Path, id: &str) -> PathBuf {
    project.join(".plastic").join(format!("transcribe-{}.lock", transcript_slot(id)))
}

pub(crate) fn transcript_active(project: &Path, id: &str) -> bool {
    File::open(transcript_job(project, id))
        .is_ok_and(|lock| matches!(lock.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Recognition(String, Vec<SpokenWord>, String, #[serde(default)] Option<String>);

pub(crate) enum CachedLanguage {
    Stale,
    Ready(String),
}

fn recognition_ready(entry: &Recognition, source: &Path, model: &Path) -> bool {
    if entry.1.is_empty() || entry.2.is_empty() {
        return false;
    }
    let matches = |requested| transcript_identity(source, model, requested).is_ok_and(|(_, key)| key == entry.0);
    entry.3.as_deref().map_or_else(|| matches("auto") || matches(&entry.2), matches)
}

pub(crate) fn cached_language(project: &Path, id: &str, source: &Path) -> Result<CachedLanguage> {
    let cache = transcript_cache(project, id);
    let bytes = match fs::read(cache) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(CachedLanguage::Stale),
        Err(error) => return Err(error.into()),
    };
    let entry: Recognition = serde_json::from_slice(&bytes)?;
    let model = whisper::model_path();
    Ok(if recognition_ready(&entry, source, &model) {
        CachedLanguage::Ready(entry.2)
    } else {
        CachedLanguage::Stale
    })
}

/// `cached_language`, but it also accepts a source that was copied or touched since. It can read
/// the whole source, so a status query must not use it.
pub(crate) fn content_language(project: &Path, id: &str, source: &Path) -> Result<Option<String>> {
    let Ok(bytes) = fs::read(transcript_cache(project, id)) else { return Ok(None) };
    let entry: Recognition = serde_json::from_slice(&bytes)?;
    if entry.1.is_empty() || entry.2.is_empty() {
        return Ok(None);
    }
    let model = whisper::model_path();
    let ready = recognition_ready(&entry, source, &model);
    let saved = project.join(".plastic/transcripts").join(format!("language-{}.txt", entry.0));
    if !ready && !saved.is_file() {
        return Ok(None);
    }
    let digest = |path: &Path| transcription::content_digest(project, path);
    let content = format!("{}\n{}", digest(source)?, digest(&model)?);
    let known = fs::read_to_string(&saved).is_ok_and(|saved| saved == content);
    // Confirm the source and model did not change while hashing before binding this content.
    let ready = ready && recognition_ready(&entry, source, &model);
    if ready && !known {
        let _ = crate::agent_install::atomic_write(&saved, content.as_bytes());
    }
    Ok((ready || known).then_some(entry.2))
}

fn transcript_identity(path: &Path, model: &Path, requested: &str) -> Result<(PathBuf, String)> {
    let stamp = |meta: fs::Metadata| {
        // No device number: macOS can renumber an APFS volume across a reboot.
        (meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec(), meta.ctime(), meta.ctime_nsec())
    };
    let file = path.canonicalize()?;
    let media_stamp = stamp(fs::metadata(&file)?);
    let model_stamp = match fs::metadata(model) {
        Ok(meta) => Some(stamp(meta)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let decoder = whisper::DECODER_REVISION;
    let identity = format!("{decoder}\0{file:?}\0{media_stamp:?}\0{model:?}\0{model_stamp:?}\0{requested}");
    Ok((file, hex::encode(Sha256::digest(identity.as_bytes()))))
}

pub(crate) fn is_generated_voice_id(id: &str) -> bool {
    id.strip_prefix("voice-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn transcribe_with(
    a: TranscribeArgs,
    model: &Path,
    recognizer: impl Fn(&Path, &str) -> Result<(Vec<SpokenWord>, String)>,
) -> Result<Value> {
    let from = a.from.unwrap_or(0.0);
    ensure!(from.is_finite() && from >= 0.0, "--from must be finite and nonnegative");
    ensure!(a.to.is_none_or(|to| to.is_finite() && to > from), "--to must be finite and after --from");
    let (p, rev) = Project::load_revision(&a.project)?;
    let source = audio_tools::resolve_source(&p, &a.project, &a.media)?;
    let id = source.id;
    ensure!(
        !a.timeline || id.is_some(),
        "--timeline requires media added to the project"
    );
    let cache = id.map(|id| transcript_cache(&a.project, id));
    let cache_exists = cache.as_ref().is_some_and(|path| path.is_file());
    // Narration made by `plastic voice` already carries its words on the source clock, exactly
    // aligned for ElevenLabs takes; recognizing it again would only blur those times.
    let narrated = if let Some(media_id) = id.filter(|id| !a.force && !cache_exists && is_generated_voice_id(id)) {
        history::read_sidecar(&a.project, "transcript.json").ok().flatten()
            .and_then(|heard| crate::parse_transcript(&heard).ok())
            .map(|heard| {
                heard.into_iter()
                    .filter(|w| w.media.as_deref() == Some(media_id) && w.src.is_some())
                    .collect::<Vec<_>>()
            })
            .filter(|anchored| !anchored.is_empty())
            .map(|anchored| {
                let language = if a.language == "auto" { "en".to_owned() } else { a.language.clone() };
                (anchored, language)
            })
    } else {
        None
    };
    let (words, language, hit) = if let Some((anchored, language)) = narrated {
        let _ = transcript_identity(&source.path, model, &a.language)?;
        let words = if a.timeline {
            crate::current_words(&p, &anchored)
        } else {
            anchored.into_iter()
                .filter_map(|w| w.src.map(|(start, end)| SpokenWord { text: w.text, start, end }))
                .collect()
        };
        (words, language, true)
    } else {
        // Serialize by media ID while recognizing. Different sources can run
        // together; they only need to serialize the shared sidecar update.
        let state = a.project.join(".plastic");
        let _active = if let Some(id) = id {
            let lock = plastic_core::history::with_asset_write(&a.project, || {
                fs::create_dir_all(&state)?;
                File::options().create(true).truncate(false).write(true)
                    .open(transcript_job(&a.project, id)).map_err(Into::into)
            })?;
            lock.lock().context("lock media transcription")?;
            Some(lock)
        } else {
            None
        };
        let identity = |path: &Path| transcript_identity(path, model, &a.language);
        let (file, fingerprint) = identity(&source.path)?;
        let cached = if a.force {
            if let Some(cache) = &cache {
                plastic_core::history::with_asset_write(&a.project, || invalidate_transcript_cache(cache))?;
            }
            None
        } else {
            cache.as_ref()
                .and_then(|cache| fs::read(cache).ok())
                .and_then(|bytes| serde_json::from_slice::<Recognition>(&bytes).ok())
                .filter(|entry| entry.0 == fingerprint && !entry.1.is_empty())
                .map(|entry| (entry.1, entry.2))
        };
        let hit = cached.is_some();
        let (words, language) = match cached {
            Some(result) => result,
            None => recognizer(&file, &a.language)?,
        };
        let _publish = if id.is_some() {
            let lock = plastic_core::history::with_asset_write(&a.project, || {
                File::options().create(true).truncate(false).write(true)
                    .open(state.join("transcribe.lock")).map_err(Into::into)
            })?;
            lock.lock().context("lock transcript publication")?;
            Some(lock)
        } else {
            None
        };
        let changed = "media or Whisper model changed while transcribing; retry";
        ensure!(identity(&source.path).context(changed)?.1 == fingerprint, "{changed}");
        let words = if let Some((id, cache)) = id.zip(cache.as_deref()) {
            let before = history::read_sidecar(&a.project, "transcript.json")?;
            let mut heard: Vec<Heard> = before
                .as_deref()
                .map(crate::parse_transcript)
                .transpose()?
                .unwrap_or_default();
            let aligned: std::collections::BTreeSet<_> = heard
                .iter()
                .filter(|word| word.media.as_deref() == Some(id))
                .flat_map(|word| word.aligned.iter().cloned())
                .collect();
            let timing = |(start, end): (f64, f64)| (start.to_bits(), end.to_bits());
            let mut existing = BTreeMap::<_, std::collections::VecDeque<_>>::new();
            if hit {
                for word in heard.iter().filter(|word| word.media.as_deref() == Some(id)) {
                    if let Some(src) = word.src {
                        existing.entry(timing(src)).or_default().push_back(word.text.as_str());
                    }
                }
            }
            let anchored: Vec<_> = words
                .iter()
                .map(|w| Heard {
                    text: existing.get_mut(&timing((w.start, w.end)))
                        .and_then(std::collections::VecDeque::pop_front).unwrap_or(&w.text).to_owned(),
                    start: w.start,
                    end: w.end,
                    media: Some(id.to_owned()),
                    src: Some((w.start, w.end)),
                    aligned: aligned.iter().cloned().collect(),
                })
                .collect();
            heard.retain(|word| word.media.as_deref() != Some(id));
            heard.extend(anchored.iter().cloned());
            let output = if a.timeline {
                crate::current_words(&p, &anchored)
            } else {
                anchored.iter().map(|word| SpokenWord {
                    text: word.text.clone(), start: word.start, end: word.end
                }).collect()
            };
            if !hit && !a.force {
                // A crash between the sidecar write and the cache write must
                // leave a miss, not a previous recognition for this media.
                plastic_core::history::with_asset_write(&a.project, || invalidate_transcript_cache(cache))?;
            }
            history::write_sidecar_if_revision(
                &a.project,
                "transcript.json",
                &serde_json::to_vec_pretty(&heard)?,
                &rev,
                before.as_deref(),
            )?;
            if !hit && !words.is_empty() {
                // This is a disposable cache. The guarded transcript above is authoritative.
                let recognition = Recognition(fingerprint, words, language.clone(), Some(a.language));
                let bytes = serde_json::to_vec(&recognition)?;
                let _ = save_transcript_cache(&a.project, cache, &bytes);
            }
            output
        } else {
            words
        };
        (words, language, hit)
    };
    let words: Vec<_> = words.into_iter()
        .filter(|word| word.start >= from && a.to.is_none_or(|to| word.start < to)).collect();
    let text = match a.format.as_str() {
        "words" => words
            .iter()
            .map(|w| format!("[{}] {}\n", export_text::timestamp(w.start, '.'), w.text))
            .collect(),
        "srt" | "vtt" => export_text::render(&a.format, &export_text::cues(&words, 6)?)?,
        "text" => {
            words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
                + "\n"
        }
        _ => String::new(),
    };
    Ok(
        json!({ "media": id, "language": language, "cached": hit, "timeline": a.timeline, "words": words, "text": text }),
    )
}

pub fn search(project: &Path, phrase: &str) -> Result<Value> {
    let p = Project::load(project)?;
    let heard = history::read_sidecar(project, "transcript.json")?
        .as_deref()
        .map(crate::parse_transcript)
        .transpose()?;
    let mut sources = BTreeMap::<&str, Vec<crate::ProjectedWord>>::new();
    if let Some(words) = &heard {
        for (recorded, w) in words.iter().enumerate() {
            let (Some(id), Some((start, end))) = (w.media.as_deref(), w.src) else {
                continue;
            };
            if !p.media.contains_key(id) {
                continue;
            }
            sources.entry(id).or_default().push(crate::ProjectedWord {
                word: SpokenWord {
                    text: w.text.clone(),
                    start,
                    end,
                },
                recorded,
                clock: None,
                clip: None,
            });
        }
    }
    let mut source = Vec::new();
    for (id, mut words) in sources {
        words.sort_by(|a, b| a.word.start.total_cmp(&b.word.start));
        words.dedup_by(|a, b| a.word == b.word);
        for mut hit in crate::phrase_hits(&words, phrase)? {
            hit["media"] = json!(id);
            source.push(hit);
        }
    }
    let timeline = match heard {
        Some(heard) => crate::resolve_transcript(&p, project, heard),
        None => crate::caption_words(&p).into_iter().enumerate()
            .map(|(recorded, word)| crate::ProjectedWord { word, recorded, clock: None, clip: None })
            .collect(),
    };
    Ok(json!({ "source": source, "timeline": crate::phrase_hits(&timeline, phrase)? }))
}

#[derive(Args)]
pub struct CaptionArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    #[arg(long, default_value_t = 6)]
    pub words: usize,
    #[arg(long, default_value = plastic_render::caption::NEW_CAPTION_PRESET)]
    pub preset: String,
    #[arg(long, default_value = "auto")]
    pub language: String,
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub apply: bool,
}

pub fn captions(a: CaptionArgs) -> Result<Value> {
    let (mut p, rev) = Project::load_revision(&a.project)?;
    let before = history::read_sidecar(&a.project, "transcript.json")?;
    let (words, generated) = if let Some(bytes) = &before {
        let mut heard = crate::parse_transcript(bytes)?;
        let generated = if transcription::fill_missing_sources(&p, &a.project, &a.language, &mut heard, |wav, lang| {
            whisper::transcribe_detect(wav, &whisper::model_path(), lang)
        })? {
            Some(serde_json::to_vec_pretty(&heard)?)
        } else {
            None
        };
        // An older transcript can hold words that were heard in the music.
        let words = crate::resolve_transcript(&crate::speech_or_all(&p), &a.project, heard);
        (crate::flatten_words(words), generated)
    } else {
        let imported = crate::caption_words(&p);
        if imported.is_empty() {
            let (heard, _) =
                transcription::transcribe_project(&p, &a.project, &a.language, |wav, lang| {
                    whisper::transcribe_detect(wav, &whisper::model_path(), lang)
                })?;
            (
                crate::current_words(&p, &heard),
                Some(serde_json::to_vec_pretty(&heard)?),
            )
        } else {
            (imported, None)
        }
    };
    ensure!(!words.is_empty(), "no timed speech for captions; transcribe the audible edit first");
    let lines = crate::set_captions(&mut p, &words, a.words, &a.preset)?;
    let track = p
        .tracks
        .iter_mut()
        .find(|track| track.kind == TrackKind::Caption)
        .context("caption track was not built")?;
    if let Some(name) = a.name {
        track.name = name;
    }
    if a.apply {
        let (mattes, files) = crate::prepare_caption_mattes(&mut p, &a.project, &a.preset)?;
        let saved = if let Some(bytes) = generated.as_deref().or(before.as_deref()) {
            history::save_with_history_and_sidecar_if_revision(
                &p,
                &a.project,
                "audio captions",
                &rev,
                "transcript.json",
                bytes,
                before.as_deref(),
            ).map(|_| ())
        } else {
            crate::save(&p, &a.project, "audio captions", &rev)
        };
        if let Err(error) = saved {
            if history::is_post_commit_error(&error) {
                files.keep();
            }
            return Err(error);
        }
        files.keep();
        return Ok(json!({ "applied": true, "caption_lines": lines, "preset": a.preset, "mattes": mattes }));
    }
    let caption = track.clone();
    p.tracks = vec![caption];
    let printed = plastic_core::tsx::print(&p, &rev);
    let (_, start) = printed
        .split_once("\n    <track ")
        .context("printed caption track")?;
    let (body, _) = start
        .split_once("\n    </track>")
        .context("printed caption track close")?;
    Ok(
        json!({ "applied": false, "caption_lines": lines, "revision": rev, "source": format!("<track {body}\n    </track>\n") }),
    )
}

#[derive(Args)]
pub struct ProcessArgs {
    #[arg(value_parser = library::resolve_project)]
    pub project: PathBuf,
    pub media: String,
    #[arg(long, value_parser = ["voice-cleanup", "remove-music", "split-vocals"])]
    pub workflow: String,
    #[arg(long)]
    pub deecho: bool,
    #[arg(long, conflicts_with_all = ["place", "replace"])]
    pub from: Option<f64>,
    #[arg(long, conflicts_with_all = ["place", "replace"])]
    pub to: Option<f64>,
    #[arg(long, conflicts_with = "replace")]
    pub place: bool,
    #[arg(long)]
    pub replace: bool,
}

pub fn process(a: ProcessArgs) -> Result<Value> {
    let voice_cleanup = a.workflow == "voice-cleanup";
    ensure!(!a.place || !voice_cleanup || a.deecho, "use --replace for voice-cleanup");
    ensure!(!a.replace || (voice_cleanup && !a.deecho), "use --place for separation or deecho");
    ensure!(
        !(a.place || a.replace) || (a.from.is_none() && a.to.is_none()),
        "ranged outputs are media only; place or replace requires the full source"
    );
    let (mut p, rev) = Project::load_revision(&a.project)?;
    let source = audio_tools::resolve_source(&p, &a.project, &a.media)?;
    ensure!(!(a.place || a.replace) || source.id.is_some(),
        "add the source to the project before using --place or --replace");
    let probe = probe::probe(&source.path)?;
    ensure!(probe.audio.is_some(), "source has no audio: 0:a:0 matches no streams");
    let range = crate::range_of(&source.path, a.from, a.to)?;
    ensure!(range.map_or(probe.duration, |(from, to)| to.min(probe.duration) - from) <= 600.0,
        "audio process accepts up to ten minutes; select a range with --from and --to");
    let labels = match a.workflow.as_str() {
        "voice-cleanup" => ["voice", "no_voice"],
        "remove-music" => ["no_music", "music"],
        "split-vocals" => ["vocals", "no_vocals"],
        other => anyhow::bail!("unknown audio workflow {other}"),
    };
    if a.place {
        ensure!(!a.deecho || voice_cleanup,
            "to deecho separated vocals, omit --place and place the returned stems from TSX");
        let mut result = run(Cmd::Audio { cmd: AudioCmd::Separate {
            project: Some(a.project), media: Some(a.media),
            mode: if a.deecho { "deecho" } else { "dialogue" }.into(), place: true, setup: false,
        } })?;
        if !a.deecho {
            let media = result["media"].as_array().context("separated media")?;
            let [voice, music] = media.as_slice() else { anyhow::bail!("expected two placed stems") };
            result["stems"] = json!([{"id": voice["id"], "label": labels[0]},
                {"id": music["id"], "label": labels[1]}]);
        }
        return Ok(result);
    }
    let tmp = TempDir::new()?;
    let mut input = source.path.clone();
    let stem = if range.is_some() { "excerpt".to_owned() } else { source.output_stem() };
    let source_id = source.id.map(str::to_owned);
    if let Some((from, to)) = range {
        ensure!(from < probe.duration, "audio range starts after the source ends");
        input = tmp.0.join("excerpt.wav");
        crate::media_tools::ffmpeg([
            Path::new("-v"), Path::new("error"), Path::new("-ss"), Path::new(&from.to_string()),
            Path::new("-i"), &source.path, Path::new("-t"), Path::new(&(to - from).to_string()),
            Path::new("-map"), Path::new("0:a:0"), Path::new("-c:a"), Path::new("pcm_f32le"), &input,
        ])?;
        ensure!(probe::probe(&input)?.duration > 0.0, "selected audio range contains no samples");
    }
    let separate = |file: &Path, mode: Mode, name: &str| {
        separate::separate(file, &tmp.0.join(name), mode, &Cancel::new())
    };
    let (voice, bed, suffixes) = if voice_cleanup {
        let voice = if a.deecho {
            separate(&input, Mode::Deecho, "deecho")?.cleaned.context("missing deecho output")?
        } else {
            let voice = tmp.0.join("clean.wav");
            plastic_media::process::clean(&input, &voice, Cleanup::Voice)?;
            voice
        };
        let residual = tmp.0.join("removed.wav");
        audio_tools::cleanup_residual(&input, &voice, &residual)?;
        (voice, residual, [if a.deecho { "deecho" } else { "clean" }, "no-voice"])
    } else {
        let split = separate(&input, Mode::Dialogue, "split")?;
        let mut voice = split.dialogue.context("missing vocal stem")?;
        if a.deecho {
            voice = separate(&voice, Mode::Deecho, "deecho")?.cleaned.context("missing deecho output")?;
        }
        (voice, split.music.context("missing accompaniment stem")?, ["dialogue", "music"])
    };
    let stem_duration = |file: &Path| {
        let output = probe::probe(file)?;
        Time::try_from_secs(output.duration)
            .filter(|duration| *duration > Time::ZERO && output.audio.is_some())
            .context("audio process produced an empty stem")
    };
    let duration = stem_duration(&voice)?;
    ensure!(stem_duration(&bed)? == duration, "audio process produced stems of different lengths");
    let mut staged = crate::PendingFiles::default();
    let mut ids = Vec::with_capacity(2);
    plastic_core::history::with_asset_write(&a.project, || {
        fs::create_dir_all(a.project.join("media"))?;
        for (file, suffix) in [voice, bed].into_iter().zip(suffixes) {
            let (id, path) = crate::publish_stem(&p, &a.project, &file, &format!("{stem}-{suffix}"))?;
            staged.0.push(a.project.join(&path));
            plastic_core::ops::add_media(&mut p, &id, Media {
                name: format!("{id}.wav"), path, kind: MediaKind::Audio { duration },
            })?;
            ids.push(id);
        }
        Ok(())
    })?;
    let moved = match crate::audio_edit::save_replacement(
        &mut p,
        &a.project,
        &format!("audio process {}", a.media),
        &rev,
        source_id.as_deref().filter(|_| a.replace),
        &ids[0],
    ) {
        Ok(moved) => moved,
        Err(error) => {
            if history::is_post_commit_error(&error) {
                staged.keep();
                return Err(error).context("the project update may have committed; kept the generated stems");
            }
            // A save can report an error after replacing project.json, for
            // example when it cannot prune an old history entry.
            match Project::load(&a.project) {
                Ok(saved) => {
                    if saved.media.values().any(|asset| staged.0.contains(&a.project.join(&asset.path))) {
                        staged.keep();
                        return Err(error).context("the stems were saved, but the project save did not finish");
                    }
                }
                Err(check) => {
                    staged.keep();
                    return Err(error).context(format!("kept the stem files because the saved project could not be checked: {check:#}"));
                }
            }
            return Err(error);
        }
    };
    staged.keep();
    let stems = labels.into_iter().zip(&ids).map(|(label, id)| json!({"id": id, "label": label})).collect::<Vec<_>>();
    if voice_cleanup && !a.deecho {
        Ok(json!({ "media": ids[0], "items_switched": moved, "stems": stems }))
    } else {
        let media = suffixes.into_iter().zip(&ids).map(|(label, id)| json!({"id": id, "label": label})).collect::<Vec<_>>();
        Ok(json!({ "media": media, "clips_placed": 0, "stems": stems }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Track, TrackKind};
    use plastic_core::time::Time;

    fn sample() -> TempDir {
        let dir = TempDir::new().unwrap();
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Edit".into(),
            out: Some(dir.0.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        })
        .unwrap();
        let audio = dir.0.join("source.wav");
        fs::write(&audio, b"recognizer fixture").unwrap();
        let duration = Time::from_secs_ms(20.0);
        let mut p = Project::load(&dir.0).unwrap();
        p.media.insert(
            "interview".into(),
            Media {
                name: "source.wav".into(),
                path: audio,
                kind: MediaKind::Audio { duration },
            },
        );
        p.tracks.push(Track {
            unsupported: Default::default(),
            id: "audio".into(),
            name: "Audio".into(),
            kind: TrackKind::Audio,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            items: vec![Item {
                id: "interview-clip".into(),
                name: "Interview".into(),
                start: Time::from_secs_ms(5.0),
                end: Time::from_secs_ms(9.0),
                content: Content::Audio {
                    media: "interview".into(),
                    src_in: Time::from_secs_ms(2.0),
                    gain: Gain::UNITY,
                    speed: Default::default(),
                },
                unsupported: Default::default(),
                hidden: false,
                z_index: 0.0,
            }],
        });
        p.save(&dir.0).unwrap();
        dir
    }

    fn args(dir: &TempDir, timeline: bool, force: bool) -> TranscribeArgs {
        TranscribeArgs {
            project: dir.0.clone(),
            media: "interview".into(),
            format: "words".into(),
            language: "en".into(),
            force,
            timeline,
            from: None,
            to: None,
        }
    }

    #[test]
    fn forced_transcription_preserves_cache_when_editor_admission_is_refused() {
        let dir = sample();
        let cache = transcript_cache(&dir.0, "interview");
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        let old_cache = b"prior cached recognition";
        fs::write(&cache, old_cache).unwrap();
        let state = dir.0.join(".plastic");
        let editor = File::options().read(true).write(true).open(state.join("editor.lock")).unwrap();
        editor.lock().unwrap();

        let error = transcribe_with(args(&dir, false, true), &dir.0.join("model.bin"), |_, _| {
            panic!("recognition must not start after writer admission is refused")
        }).unwrap_err();

        assert!(format!("{error:#}").contains("older, different, or unverified"), "{error:#}");
        assert_eq!(fs::read(&cache).unwrap(), old_cache, "--force must not delete cache without admission");
        assert!(!transcript_job(&dir.0, "interview").exists(), "refused job must not leave a lock file");
        assert!(!dir.0.join(".plastic/transcribe.lock").exists(), "refused job must not leave a publish lock");
        drop(editor);
    }

    #[test]
    fn transcript_cache_publication_refuses_unverified_editor() {
        let dir = sample();
        let cache = transcript_cache(&dir.0, "interview");
        let editor = File::options().read(true).write(true)
            .open(dir.0.join(".plastic/editor.lock")).unwrap();
        editor.lock().unwrap();

        let error = save_transcript_cache(&dir.0, &cache, b"new cache").unwrap_err();

        assert!(format!("{error:#}").contains("older, different, or unverified"), "{error:#}");
        assert!(!cache.exists());
        drop(editor);
    }

    #[test]
    fn narration_returns_the_words_voice_stored_without_recognizing_again() {
        let dir = sample();
        let mut p = Project::load(&dir.0).unwrap();
        let media = p.media.remove("interview").unwrap();
        p.media.insert("voice-1".into(), media);
        if let Content::Audio { media, .. } = &mut p.tracks.iter_mut().find(|t| t.id == "audio").unwrap().items[0].content { *media = "voice-1".into(); }
        p.save(&dir.0).unwrap();
        let stored = r#"[{"text":"Ark","start":5.1,"end":5.3,"media":"voice-1","src":[2.1,2.3]}]"#;
        let (p, rev) = Project::load_revision(&dir.0).unwrap();
        history::save_with_history_and_sidecar_if_revision(&p, &dir.0, "seed", &rev, "transcript.json", stored.as_bytes(), None).unwrap();
        let mut narration = args(&dir, false, false);
        narration.media = "voice-1".into();
        let result = transcribe_with(narration, &dir.0.join("model.bin"), |_, _| panic!("narration must not be recognized again")).unwrap();
        assert_eq!(result["words"], json!([{"text": "Ark", "start": 2.1, "end": 2.3}]));
        assert_eq!(result["cached"], true);
        let sidecar = crate::parse_transcript(&history::read_sidecar(&dir.0, "transcript.json").unwrap().unwrap()).unwrap();
        assert_eq!((sidecar[0].start, sidecar[0].end), (5.1, 5.3));
    }

    #[test]
    fn narration_shortcut_supports_timeline_range_and_editor_lock() {
        let dir = sample();
        let mut p = Project::load(&dir.0).unwrap();
        let media = p.media.remove("interview").unwrap();
        p.media.insert("voice-1".into(), media);
        if let Content::Audio { media, .. } = &mut p.tracks.iter_mut().find(|t| t.id == "audio").unwrap().items[0].content { *media = "voice-1".into(); }
        p.save(&dir.0).unwrap();
        let stored = r#"[{"text":"Ark","start":5.1,"end":5.3,"media":"voice-1","src":[2.1,2.3]},{"text":"Live","start":5.5,"end":5.8,"media":"voice-1","src":[2.5,2.8]}]"#;
        let (p, rev) = Project::load_revision(&dir.0).unwrap();
        history::save_with_history_and_sidecar_if_revision(&p, &dir.0, "seed", &rev, "transcript.json", stored.as_bytes(), None).unwrap();
        let editor = File::options().read(true).write(true).open(dir.0.join(".plastic/editor.lock")).unwrap();
        editor.lock().unwrap();

        let mut narration = args(&dir, true, false);
        narration.media = "voice-1".into();
        narration.from = Some(5.4);
        narration.to = Some(5.9);
        let result = transcribe_with(narration, &dir.0.join("model.bin"), |_, _| panic!("narration must not be recognized again")).unwrap();
        assert_eq!(result["cached"], true);
        assert_eq!(result["timeline"], true);
        assert_eq!(result["words"], json!([{"text": "Live", "start": 5.5, "end": 5.8}]));
        assert!(!dir.0.join(".plastic/transcribe.lock").exists());
        assert!(!transcript_job(&dir.0, "voice-1").exists());
        let sidecar = crate::parse_transcript(&history::read_sidecar(&dir.0, "transcript.json").unwrap().unwrap()).unwrap();
        assert_eq!((sidecar[0].start, sidecar[0].end), (5.1, 5.3));
        assert_eq!((sidecar[1].start, sidecar[1].end), (5.5, 5.8));
        drop(editor);
    }

    #[test]
    fn narration_shortcut_ignores_user_media_with_voice_prefix() {
        assert!(is_generated_voice_id("voice-1"));
        assert!(is_generated_voice_id("voice-42"));
        assert!(!is_generated_voice_id("voice-"));
        assert!(!is_generated_voice_id("voice-memo"));
        assert!(!is_generated_voice_id("voice-over"));
        assert!(!is_generated_voice_id("voice-clean"));

        let dir = sample();
        let mut p = Project::load(&dir.0).unwrap();
        let media = p.media.remove("interview").unwrap();
        p.media.insert("voice-memo".into(), media);
        if let Content::Audio { media, .. } = &mut p.tracks.iter_mut().find(|t| t.id == "audio").unwrap().items[0].content { *media = "voice-memo".into(); }
        p.save(&dir.0).unwrap();
        let stored = r#"[{"text":"Stale","start":5.1,"end":5.3,"media":"voice-memo","src":[2.1,2.3]}]"#;
        let (p, rev) = Project::load_revision(&dir.0).unwrap();
        history::save_with_history_and_sidecar_if_revision(&p, &dir.0, "seed", &rev, "transcript.json", stored.as_bytes(), None).unwrap();

        let calls = std::cell::Cell::new(0usize);
        let mut req = args(&dir, false, false);
        req.media = "voice-memo".into();
        let result = transcribe_with(req, &dir.0.join("model.bin"), |_, _| {
            calls.set(calls.get() + 1);
            Ok((vec![SpokenWord { text: "Fresh".into(), start: 2.1, end: 2.4 }], "en".into()))
        }).unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(result["cached"], false);
        assert_eq!(result["words"], json!([{"text": "Fresh", "start": 2.1, "end": 2.4}]));
    }

    #[test]
    fn narration_shortcut_does_not_mask_stale_cache_on_language_or_file_change() {
        let dir = sample();
        let mut p = Project::load(&dir.0).unwrap();
        let media = p.media.remove("interview").unwrap();
        p.media.insert("voice-1".into(), media);
        if let Content::Audio { media, .. } = &mut p.tracks.iter_mut().find(|t| t.id == "audio").unwrap().items[0].content { *media = "voice-1".into(); }
        p.save(&dir.0).unwrap();
        let stored = r#"[{"text":"Ark","start":5.1,"end":5.3,"media":"voice-1","src":[2.1,2.3]}]"#;
        let (p, rev) = Project::load_revision(&dir.0).unwrap();
        history::save_with_history_and_sidecar_if_revision(&p, &dir.0, "seed", &rev, "transcript.json", stored.as_bytes(), None).unwrap();

        let model = dir.0.join("model.bin");
        let mut forced = args(&dir, false, true);
        forced.media = "voice-1".into();
        let result = transcribe_with(forced, &model, |_, lang| {
            assert_eq!(lang, "en");
            Ok((vec![SpokenWord { text: "Forced".into(), start: 2.1, end: 2.3 }], "en".into()))
        }).unwrap();
        assert_eq!(result["cached"], false);
        assert_eq!(result["words"], json!([{"text": "Forced", "start": 2.1, "end": 2.3}]));

        let mut cached_en = args(&dir, false, false);
        cached_en.media = "voice-1".into();
        let result = transcribe_with(cached_en, &model, |_, _| panic!("Whisper cache should hit for matching language")).unwrap();
        assert_eq!(result["cached"], true);
        assert_eq!(result["words"], json!([{"text": "Forced", "start": 2.1, "end": 2.3}]));

        let calls = std::cell::Cell::new(0usize);
        let mut hindi = args(&dir, false, false);
        hindi.media = "voice-1".into();
        hindi.language = "hi".into();
        let result = transcribe_with(hindi, &model, |_, lang| {
            calls.set(calls.get() + 1);
            assert_eq!(lang, "hi");
            Ok((vec![SpokenWord { text: "Hindi".into(), start: 2.1, end: 2.3 }], "hi".into()))
        }).unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(result["cached"], false);
        assert_eq!(result["language"], "hi");
        assert_eq!(result["words"], json!([{"text": "Hindi", "start": 2.1, "end": 2.3}]));

        fs::write(dir.0.join("source.wav"), b"updated audio bytes with different length").unwrap();
        let mut changed = args(&dir, false, false);
        changed.media = "voice-1".into();
        changed.language = "hi".into();
        let result = transcribe_with(changed, &model, |_, _| {
            calls.set(calls.get() + 1);
            Ok((vec![SpokenWord { text: "Relinked".into(), start: 2.1, end: 2.3 }], "hi".into()))
        }).unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(result["cached"], false);
        assert_eq!(result["words"], json!([{"text": "Relinked", "start": 2.1, "end": 2.3}]));
    }

    #[test]
    fn captions_leave_out_words_that_an_older_transcript_heard_in_the_music() {
        let dir = crate::TempDir::new().unwrap();
        let end = plastic_core::time::Time::from_millis(2000);
        let track = |id: &str, name: &str| json!({"id": id, "name": name, "kind": "audio", "visible": true, "muted": false,
            "items": [{"id": id, "name": id, "type": "audio", "media": id, "src_in": 0, "gain": plastic_core::model::Gain::UNITY, "start": 0, "end": end}]});
        let p: Project = serde_json::from_value(json!({
            "id": "p", "name": "p", "canvas": {"width": 64, "height": 64, "fps": 24, "sample_rate": 48000},
            "media": {
                "talk": {"name": "talk.wav", "type": "audio", "path": "talk.wav", "duration": end},
                "song": {"name": "song.wav", "type": "audio", "path": "song.wav", "duration": end},
            },
            "tracks": [track("talk", "Audio"), track("song", "Music")],
        })).unwrap();
        p.save(&dir.0).unwrap();
        let word = |text: &str, media: &str, start: f64| plastic_core::transcript::Heard {
            text: text.into(), start, end: start + 0.3, media: Some(media.into()), src: Some((start, start + 0.3)), aligned: vec![] };
        let heard = [word("Hello", "talk", 0.2), word("Translation", "song", 0.4), word("there.", "talk", 0.55)];
        fs::write(dir.0.join("transcript.json"), serde_json::to_vec(&heard).unwrap()).unwrap();
        let args = CaptionArgs { project: dir.0.clone(), words: 6, preset: "classic".into(), language: "en".into(), name: None, apply: false };
        let source = captions(args).unwrap()["source"].as_str().unwrap().to_owned();
        assert!(source.contains("Hello there.") && !source.contains("Translation"), "{source}");

        // When speech is already transcribed (e.g. words cut outside the clip's range) and only music words remain,
        // audible speech must not fall back to the words heard in the music.
        let only_song = [word("Cut", "talk", 10.0), word("Translation", "song", 0.4)];
        fs::write(dir.0.join("transcript.json"), serde_json::to_vec(&only_song).unwrap()).unwrap();
        let err = captions(CaptionArgs { project: dir.0.clone(), words: 6, preset: "classic".into(), language: "en".into(), name: None, apply: false }).unwrap_err();
        assert!(err.to_string().contains("no timed speech"), "{err:#}");
    }

    #[test]
    fn source_transcripts_are_cached_projected_searched_and_captioned() {
        let dir = sample();
        let model = dir.0.join("model.bin");
        let words = || {
            vec![
                SpokenWord {
                    text: "Launch".into(),
                    start: 3.0,
                    end: 3.25,
                },
                SpokenWord {
                    text: "today!".into(),
                    start: 3.3,
                    end: 3.6,
                },
            ]
        };
        let result = transcribe_with(args(&dir, false, false), &model, |path, language| {
            assert_eq!(path.file_name().unwrap(), "source.wav");
            assert_eq!(language, "en");
            Ok((words(), "en".into()))
        })
        .unwrap();
        assert_eq!(
            result["text"],
            "[00:00:03.000] Launch\n[00:00:03.300] today!\n"
        );
        assert_eq!(result["cached"], false);
        let result = transcribe_with(args(&dir, true, false), &model, |_, _| {
            panic!("cached words should be reused")
        })
        .unwrap();
        assert_eq!(result["cached"], true);
        assert_eq!(
            result["words"][0],
            json!({ "text": "Launch", "start": 6.0, "end": 6.25 })
        );
        let mut range = args(&dir, true, false);
        range.from = Some(6.1);
        range.to = Some(6.4);
        let result = transcribe_with(range, &model, |_, _| panic!("cached words should be reused")).unwrap();
        assert_eq!(result["words"], json!([{"text":"today!", "start":6.3, "end":6.6}]));
        let matches = search(&dir.0, "LAUNCH today").unwrap();
        assert_eq!(
            matches["source"][0],
            json!({ "media": "interview", "text": "Launch today!", "start": 3.0, "end": 3.6 })
        );
        assert_eq!(matches["timeline"][0]["start"], 6.0);
        let before = fs::read(dir.0.join("project.json")).unwrap();
        let captions_args = |apply| CaptionArgs {
            project: dir.0.clone(),
            words: 4,
            preset: "classic".into(),
            language: "en".into(),
            name: Some("Speech".into()),
            apply,
        };
        let result = captions(captions_args(false)).unwrap();
        assert_eq!(result["caption_lines"], 1);
        let source = result["source"].as_str().unwrap();
        assert!(
            source.contains("name=\"Speech\"") && source.contains("captionText=\"Launch today!\"")
        );
        assert_eq!(fs::read(dir.0.join("project.json")).unwrap(), before);
        assert_eq!(captions(captions_args(true)).unwrap()["caption_lines"], 1);
        let p = Project::load(&dir.0).unwrap();
        let track = p
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Caption)
            .unwrap();
        assert_eq!(track.name, "Speech");
        assert_eq!(track.items[0].start.secs(), 6.0);
        let Content::Caption { words, .. } = &track.items[0].content else {
            panic!("expected a caption")
        };
        assert_eq!(words[0].text, "Launch");
        assert_eq!(words[0].end.secs(), 0.25);
    }

    #[test]
    fn race_with_relink_does_not_publish_transcript_anchored_to_old_media() {
        let dir = sample();
        let err = transcribe_with(args(&dir, false, true), &dir.0.join("model.bin"), |_, _| {
            let mut changed = Project::load(&dir.0)?;
            changed.media.get_mut("interview").unwrap().path = dir.0.join("replacement.wav");
            changed.save(&dir.0)?;
            Ok((
                vec![SpokenWord {
                    text: "Old".into(),
                    start: 3.0,
                    end: 4.0,
                }],
                "en".into(),
            ))
        })
        .unwrap_err();
        assert!(
            err.to_string().contains("project changed since revision"),
            "{err:#}"
        );
        assert!(!dir.0.join("transcript.json").exists());
        assert!(!dir.0.join(".plastic/transcripts").exists());
        assert_eq!(
            Project::load(&dir.0).unwrap().media["interview"].path,
            dir.0.join("replacement.wav")
        );
    }
}

use crate::media_tools::{source_content, valid_digest};
use crate::{AudioOccurrence, anchor_word, mix_segments};
use anyhow::{Context, Result, ensure};
use plastic_core::model::{MediaKind, Project};
use plastic_core::plan::{AudioSeg, audio_clips_with_solo};
use plastic_core::time::Time;
use plastic_core::transcript::{Heard, generated_stem};
use plastic_media::whisper::{self, SpokenWord};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::MetadataExt;

/// Adjacent forward cuts can each retain a fragment of the same recorded word.
/// Keep its largest source fragment, but keep a later replay as another word.
pub(super) fn prefer_largest_word_fragments(
    mut pieces: Vec<super::WordPiece>,
    epsilon: f64,
) -> Vec<super::WordPiece> {
    pieces.sort_by(|a, b| a.start.total_cmp(&b.start).then_with(|| a.end.total_cmp(&b.end)));
    let source_start = |p: &super::WordPiece| (p.start - p.origin) * p.rate;
    let source_end = |p: &super::WordPiece| (p.end - p.origin) * p.rate;
    let duration = |p: &super::WordPiece| (p.end - p.start) * p.rate;
    let mut keep = Vec::new();
    let mut first = 0;
    while first < pieces.len() {
        let mut best = first;
        let mut next = first + 1;
        while let (Some(a), Some(b)) = (pieces.get(next - 1), pieces.get(next)) {
            if (a.end - a.clip.1).abs() > epsilon
                || (b.start - b.clip.0).abs() > epsilon
                || (a.clip.1 - b.clip.0).abs() > epsilon
                || source_start(b) <= source_start(a) + epsilon
                || source_start(b) < source_end(a) - epsilon
                || source_end(b) <= source_end(a) + epsilon
            {
                break;
            }
            if duration(b) > duration(&pieces[best]) + epsilon {
                best = next;
            }
            next += 1;
        }
        keep.push(best);
        first = next;
    }
    let mut keep = keep.into_iter().peekable();
    pieces.into_iter().enumerate().filter_map(|(i, piece)| {
        if keep.peek() == Some(&i) {
            keep.next();
            Some(piece)
        } else {
            None
        }
    }).collect()
}
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

pub(super) type SourceWindow = (Time, Time);

const TRANSCRIPTS: &str = ".plastic/transcripts";
const SMALL: u64 = 16 << 20;

/// Inode, length, mtime and ctime. No device number: macOS can renumber an APFS volume across a reboot.
pub(super) fn file_stamp(path: &Path) -> Result<(u64, u64, i64, i64, i64, i64)> {
    let meta = fs::metadata(path)?;
    Ok((meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec(), meta.ctime(), meta.ctime_nsec()))
}

/// The SHA-256 of a file, which a copied project or a touched file keeps. Saved under the file's
/// stamp, so that each version of the file is read once. A small one is as quick to read again, and
/// a mix made for one comparison would only leave its stamp behind.
pub(super) fn content_digest(dir: &Path, path: &Path) -> Result<String> {
    // For a project that cannot be written to.
    static READ: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
    let stamp = file_stamp(path)?;
    if stamp.1 < SMALL {
        return Ok(source_content(path)?.1);
    }
    let slot = hex::encode(Sha256::digest(format!("{stamp:?}")));
    if let Some(digest) = READ.lock().unwrap_or_else(PoisonError::into_inner).get(&slot) {
        return Ok(digest.clone());
    }
    let saved = dir.join(TRANSCRIPTS).join(format!("content-{slot}.txt"));
    let digest = match fs::read_to_string(&saved) {
        Ok(digest) if valid_digest(&digest) => digest,
        _ => {
            let (_, digest) = source_content(path)?;
            ensure!(file_stamp(path)? == stamp, "source or model changed during join transcription; retry");
            let _ = crate::agent_install::atomic_write(&saved, digest.as_bytes());
            digest
        }
    };
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if read.len() >= 1024 {
        read.clear();
    }
    read.insert(slot, digest.clone());
    Ok(digest)
}

/// Use the bundle's transcription cache, in a separate namespace from whole
/// source recognitions. A time-filtered full transcript cannot answer these reads.
pub(super) fn window_words(
    dir: &Path, source: &Path, model: &Path, language: &str, windows: impl IntoIterator<Item = SourceWindow>,
) -> Result<BTreeMap<SourceWindow, Vec<SpokenWord>>> {
    decode_window_words(dir, source, model, language, windows, false)
}

pub(super) fn padded_window_words(
    dir: &Path, source: &Path, model: &Path, language: &str, windows: impl IntoIterator<Item = SourceWindow>,
) -> Result<BTreeMap<SourceWindow, Vec<SpokenWord>>> {
    decode_window_words(dir, source, model, language, windows, true)
}

fn decode_window_words(
    dir: &Path, source: &Path, model: &Path, language: &str, windows: impl IntoIterator<Item = SourceWindow>,
    padded: bool,
) -> Result<BTreeMap<SourceWindow, Vec<SpokenWord>>> {
    let identity = || Ok::<_, anyhow::Error>((file_stamp(source)?, file_stamp(model)?));
    let stamp = identity()?;
    ensure!(fs::metadata(source)?.is_file(), "source is not a regular file");
    fs::File::open(source)?;
    let windows = windows.into_iter().collect::<Vec<_>>();
    if windows.is_empty() {
        return Ok(BTreeMap::new());
    }
    let decoder = if padded { whisper::PADDED_WINDOW_DECODER_REVISION } else { whisper::WINDOW_DECODER_REVISION };
    let key = format!("{decoder}\0{}\0{}\0{language}", content_digest(dir, source)?, content_digest(dir, model)?);
    ensure!(identity()? == stamp, "source or model changed during join transcription; retry");
    // Results saved before the key followed the content.
    let stamped = format!("{decoder}\0{stamp:?}\0{language}");
    let mut words = BTreeMap::new();
    let mut misses = Vec::new();
    for window in windows {
        let (from, to) = window;
        let file = |key: &str| {
            let hash = Sha256::digest(format!("{key}\0{}\0{}", from.0, to.0));
            dir.join(TRANSCRIPTS).join(format!("window-{}.json", hex::encode(hash)))
        };
        let read = |path: &Path| serde_json::from_slice(&fs::read(path).ok()?).ok();
        let cache = file(&key);
        let cached = read(&cache).or_else(|| {
            let old = file(&stamped);
            let bytes = fs::read(&old).ok()?;
            let cached = serde_json::from_slice(&bytes).ok()?;
            // Keep the old path for concurrent runs and older Plastic builds.
            if let Err(error) = fs::hard_link(&old, &cache)
                && error.kind() != std::io::ErrorKind::AlreadyExists
            {
                let _ = crate::agent_install::atomic_write(&cache, &bytes);
            }
            Some(cached)
        });
        if let Some(cached) = cached {
            words.insert(window, cached);
        } else {
            misses.push((window, cache));
        }
    }
    // Keep argv and temporary audio bounded, and amortize model startup.
    for batch in misses.chunks(24) {
        let ranges = batch.iter().map(|&((from, to), _)| from.secs()..to.secs()).collect::<Vec<_>>();
        let decoded = if padded {
            whisper::transcribe_padded_windows(source, model, language, &ranges)?
        } else {
            whisper::transcribe_windows(source, model, language, &ranges)?
        };
        ensure!(identity().context("source changed during join transcription")? == stamp,
            "source or model changed during join transcription; retry");
        for ((window, cache), decoded) in batch.iter().zip(decoded) {
            // Empty recognition is also a valid answer. Never publish into transcript.json.
            let _ = crate::agent_install::atomic_write(cache, &serde_json::to_vec(&decoded)?);
            words.insert(*window, decoded);
        }
    }
    ensure!(identity()? == stamp, "source or model changed during join transcription; retry");
    Ok(words)
}

struct SourceSpan<'a> {
    audio: &'a AudioSeg,
    end: u64,
}

fn source_spans<'a>(segments: &'a [AudioSeg], ids: &BTreeMap<&str, &'a str>, stems: &BTreeMap<&str, &str>) -> BTreeMap<&'a str, Vec<SourceSpan<'a>>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for audio in segments {
        let source = ids.get(audio.media.as_str()).copied().unwrap_or(&audio.media);
        let len = ((audio.dst_end - audio.dst_start) as f64 * f64::from(audio.rate)).round() as u64;
        groups.entry(source).or_default().push(SourceSpan { audio, end: audio.src_start.saturating_add(len.max(1)) });
    }
    for spans in groups.values_mut() {
        spans.sort_by_key(|s| (s.audio.src_start, Reverse(s.end), !stems.contains_key(s.audio.media.as_str())));
    }
    groups
}

fn source_ids<'a>(p: &'a Project, dir: &Path, stems: &BTreeMap<&str, &'a str>) -> BTreeMap<&'a str, &'a str> {
    let mut paths = BTreeMap::new();
    p.media.iter().filter(|(_, media)| matches!(media.kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. })).map(|(id, _)| {
        let source = stems.get(id.as_str()).copied().unwrap_or(id);
        let key = p.media_path(dir, source).map(|path| path.canonicalize().unwrap_or(path));
        let canonical = key.map_or(source, |path| *paths.entry(path).or_insert(source));
        (id.as_str(), canonical)
    }).collect()
}

fn attach_aligned_sources(heard: &mut [Heard], ids: &BTreeMap<&str, &str>) {
    let mut aligned = BTreeMap::<_, Vec<_>>::new();
    for (&id, &source) in ids {
        if id != source {
            aligned.entry(source).or_default().push(id.to_owned());
        }
    }
    for word in heard {
        if let Some(id) = &mut word.media {
            let source = ids.get(id.as_str()).copied().unwrap_or(id);
            word.aligned = aligned.get(source).cloned().unwrap_or_default();
            *id = source.to_owned();
        }
    }
}

fn has_repeated_source(groups: &BTreeMap<&str, Vec<SourceSpan<'_>>>) -> bool {
    groups.values().any(|spans| spans.windows(2).any(|p| p[1].audio.src_start < p[0].end))
}

fn covered_music<'a>(p: &'a Project, segments: &'a [AudioSeg], sources: &'a BTreeMap<&str, &str>) -> impl Fn(&AudioSeg) -> bool + 'a {
    let mut dialogue = BTreeMap::<_, Vec<_>>::new();
    for audio in segments {
        if let Some(&source) = sources.get(audio.media.as_str())
            && generated_stem(p, source, &audio.media, "dialogue")
        {
            dialogue.entry(source).or_default().push(audio);
        }
    }
    // Separation can leave recognizable speech in the music stem. Prefer its aligned dialogue.
    move |music| sources.get(music.media.as_str())
        .filter(|source| generated_stem(p, source, &music.media, "music"))
        .and_then(|source| dialogue.get(source)).is_some_and(|items| {
        items.iter().any(|speech| {
            speech.dst_start <= music.dst_start && speech.dst_end >= music.dst_end && speech.rate == music.rate
                && speech.src_start.saturating_add(((music.dst_start - speech.dst_start) as f64 * f64::from(speech.rate)).round() as u64) == music.src_start
        })
    })
}

struct PackedSpan {
    audio: AudioSeg,
    source_end: u64,
    timeline_start: u64,
}

impl PackedSpan {
    fn source_at(&self, sample: f64) -> f64 {
        let at = self.audio.src_start as f64 + (sample - self.audio.dst_start as f64) * f64::from(self.audio.rate);
        at.min(self.source_end as f64)
    }
}

fn pack(spans: &[SourceSpan<'_>], skip: &impl Fn(&AudioSeg) -> bool) -> Vec<PackedSpan> {
    let mut packed = Vec::new();
    let mut covered_until = 0;
    let mut dst = 0;
    for span in spans {
        if span.end <= covered_until || skip(span.audio) {
            continue;
        }
        let mut audio = span.audio.clone();
        let source_start = audio.src_start.max(covered_until);
        let original_len = audio.dst_end - audio.dst_start;
        let cut = (((source_start - audio.src_start) as f64 / f64::from(audio.rate)).round() as u64).min(original_len - 1);
        let len = if source_start == audio.src_start { original_len } else {
            (((span.end - source_start) as f64 / f64::from(audio.rate)).ceil() as u64).clamp(1, original_len)
        };
        let timeline_start = audio.dst_start + cut;
        audio.src_start = source_start;
        audio.dst_start = dst;
        audio.dst_end = dst + len;
        audio.fade_offset += cut;
        covered_until = span.end;
        dst = audio.dst_end;
        packed.push(PackedSpan { audio, source_end: span.end, timeline_start });
    }
    packed
}

fn anchor_packed_word(spans: &[PackedSpan], source: &str, sr: f64, word: SpokenWord) -> Option<Heard> {
    let start = word.start * sr;
    let end = word.end * sr;
    let i = spans.partition_point(|span| span.audio.dst_end as f64 <= start);
    let first = spans.get(i)?;
    let mut last = first;
    for next in &spans[i + 1..] {
        if end <= last.audio.dst_end as f64 || last.source_end != next.audio.src_start {
            break;
        }
        last = next;
    }
    let src_start = first.source_at(start);
    let src_end = last.source_at(end.min(last.audio.dst_end as f64)).max(src_start);
    let timeline_start = first.timeline_start as f64 + start - first.audio.dst_start as f64;
    let timeline_end = timeline_start + (src_end - src_start) / f64::from(first.audio.rate);
    Some(Heard {
        text: word.text, start: timeline_start / sr, end: timeline_end / sr,
        media: Some(source.into()), src: Some((src_start / sr, src_end / sr)),
        aligned: Vec::new(),
    })
}

/// The sound that can hold speech, or all of it when a project has nothing else, for example only a song.
fn speech_segments(p: &Project) -> Vec<AudioSeg> {
    audio_clips_with_solo(&crate::speech_or_all(p))
}

pub(super) fn transcribe_project(
    p: &Project, dir: &Path, language: &str,
    decode: impl FnMut(&Path, &str) -> Result<(Vec<SpokenWord>, String)>,
) -> Result<(Vec<Heard>, String)> {
    transcribe_segments(p, dir, language, speech_segments(p), decode)
}

pub(super) fn fill_missing_sources(
    p: &Project, dir: &Path, language: &str, heard: &mut Vec<Heard>,
    decode: impl FnMut(&Path, &str) -> Result<(Vec<SpokenWord>, String)>,
) -> Result<bool> {
    // A legacy timeline-clock transcript does not identify individual sources.
    if heard.is_empty() || heard.iter().any(|w| w.src.is_none() || w.media.is_none()) {
        return Ok(false);
    }
    let stems = plastic_core::history::verified_stem_sources(dir, p, &["dialogue", "deecho", "music", "compressed"]);
    let ids = source_ids(p, dir, &stems);
    let canonical = |id: &str| ids.get(id).copied();
    let known: std::collections::BTreeSet<_> = heard.iter()
        .flat_map(|w| w.media.iter().chain(&w.aligned))
        .filter_map(|id| canonical(id))
        .collect();
    let missing = speech_segments(p).into_iter()
        .filter(|seg| canonical(&seg.media).is_none_or(|id| !known.contains(id)))
        .collect::<Vec<_>>();
    if missing.is_empty() {
        return Ok(false);
    }
    let (words, _) = transcribe_segments(p, dir, language, missing, decode)?;
    let changed = !words.is_empty();
    heard.extend(words);
    Ok(changed)
}

fn transcribe_segments(
    p: &Project, dir: &Path, language: &str, segments: Vec<AudioSeg>,
    mut decode: impl FnMut(&Path, &str) -> Result<(Vec<SpokenWord>, String)>,
) -> Result<(Vec<Heard>, String)> {
    ensure!(!segments.is_empty(), "project has no audible audio segments");
    for item in p.tracks.iter().flat_map(|track| &track.items) {
        item.content.sound().map(|(_, _, _, speed)| speed.constant(&item.id)).transpose()?;
    }
    for id in segments.iter().map(|segment| segment.media.as_str()).collect::<std::collections::BTreeSet<_>>() {
        ensure!(p.media_path(dir, id).is_some_and(|path| path.is_file()),
            "Source media is missing: {}", p.media.get(id).map_or(id, |media| &media.name));
    }
    let verified = plastic_core::history::verified_stem_sources(dir, p, &["dialogue", "deecho", "music", "compressed"]);
    let stems = verified.iter().filter(|(stem, source)| !generated_stem(p, source, stem, "music"))
        .map(|(&stem, &source)| (stem, source)).collect();
    let ids = source_ids(p, dir, &stems);
    let groups = source_spans(&segments, &ids, &stems);
    if !has_repeated_source(&groups) {
        // Whisper can assign a word to leading silence. Start the recognition
        // mix at the first audible segment, then restore the timeline clock.
        let leading = segments[0].dst_start;
        let mut recognition_mix = segments.clone();
        for seg in &mut recognition_mix {
            seg.dst_start -= leading;
            seg.dst_end -= leading;
        }
        let end = recognition_mix.iter().map(|seg| seg.dst_end).max().unwrap_or(0);
        let (_temp, wav) = mix_segments(p, dir, &recognition_mix, end)?;
        let (mut words, language) = decode(&wav, language)?;
        let offset = leading as f64 / f64::from(p.canvas.sample_rate);
        for word in &mut words {
            word.start += offset;
            word.end += offset;
        }
        let items: Vec<_> = segments.iter().map(|seg| AudioOccurrence::from_segment(seg, p.canvas.sample_rate)).collect();
        let mut heard: Vec<_> = words.iter().map(|w| anchor_word(&items, &stems, &ids, p.canvas.sample_rate, w)).collect();
        attach_aligned_sources(&mut heard, &ids);
        return Ok((heard, language));
    }

    let skip = covered_music(p, &segments, &verified);
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(_, spans)| spans.iter().map(|s| s.audio.dst_start).min());
    let mut heard = Vec::new();
    let mut detected = language.to_owned();
    for (source, spans) in groups {
        let packed = pack(&spans, &skip);
        let Some(last) = packed.last() else { continue };
        let audio: Vec<_> = packed.iter().map(|span| span.audio.clone()).collect();
        let (_temp, wav) = mix_segments(p, dir, &audio, last.audio.dst_end)?;
        let (words, used) = decode(&wav, if heard.is_empty() { language } else { &detected })?;
        if heard.is_empty() {
            detected = used;
        }
        heard.extend(words.into_iter().filter_map(|w| anchor_packed_word(&packed, source, f64::from(p.canvas.sample_rate), w)));
    }
    heard.sort_by(|a, b| a.start.total_cmp(&b.start));
    attach_aligned_sources(&mut heard, &ids);
    Ok((heard, detected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_windows_follow_the_sound_and_not_the_file() {
        let dir = crate::TempDir::new().unwrap();
        let (source, model) = (dir.0.join("voice.wav"), dir.0.join("model.bin"));
        fs::write(&source, "sound").unwrap();
        fs::write(&model, "weights").unwrap();
        fs::File::options().write(true).open(&model).unwrap().set_len(SMALL).unwrap();
        let saved = dir.0.join(TRANSCRIPTS);
        fs::create_dir_all(&saved).unwrap();
        let window = (Time::ZERO, Time::from_millis(2000));
        let words = vec![SpokenWord { text: "hello".into(), start: 0.5, end: 1.0 }];
        // A result from before the key followed the content.
        let stamp = (file_stamp(&source).unwrap(), file_stamp(&model).unwrap());
        let key = format!("{}\0{stamp:?}\0en\0{}\0{}", whisper::WINDOW_DECODER_REVISION, window.0.0, window.1.0);
        let old = saved.join(format!("window-{}.json", hex::encode(Sha256::digest(key))));
        fs::write(&old, serde_json::to_vec(&words).unwrap()).unwrap();
        // Not a real sound: a window that is not saved fails to decode.
        let read = |language| window_words(&dir.0, &source, &model, language, [window]);
        assert_eq!(read("en").unwrap()[&window], words);
        assert!(old.is_file(), "old stamped window must remain for older Plastic builds");
        assert!(read("fr").is_err());

        for file in [&source, &model] {
            let before = file_stamp(file).unwrap();
            let copy = dir.0.join("copy");
            fs::write(&copy, fs::read(file).unwrap()).unwrap();
            fs::rename(&copy, file).unwrap();
            assert_ne!(file_stamp(file).unwrap(), before);
            assert_eq!(read("en").unwrap()[&window], words);
        }
        for file in [&source, &model] {
            let modified = fs::metadata(file).unwrap().modified().unwrap();
            let original = fs::read(file).unwrap();
            fs::write(file, original.to_ascii_uppercase()).unwrap();
            fs::File::options().write(true).open(file).unwrap().set_modified(modified).unwrap();
            assert!(read("en").is_err(), "other content must not reuse the words");
            fs::write(file, original).unwrap();
            assert_eq!(read("en").unwrap()[&window], words);
        }
        // A fresh stamp whose saved digest file is damaged must still recompute from disk.
        let fresh = dir.0.join("fresh-model.bin");
        fs::write(&fresh, fs::read(&model).unwrap()).unwrap();
        let fresh_slot = hex::encode(Sha256::digest(format!("{:?}", file_stamp(&fresh).unwrap())));
        fs::write(saved.join(format!("content-{fresh_slot}.txt")), "damaged").unwrap();
        assert_eq!(window_words(&dir.0, &source, &fresh, "en", [window]).unwrap()[&window], words);

        // Even an empty window request must still reject a directory or unreadable source.
        assert!(window_words(&dir.0, &saved, &model, "en", []).is_err());
        let locked = dir.0.join("locked.wav");
        fs::write(&locked, "sound").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let locked_err = window_words(&dir.0, &locked, &model, "en", []);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(locked_err.is_err(), "unreadable source must be rejected even with no windows");
    }

    fn segment(src_start: u64, dst_start: u64, len: u64, rate: f32) -> AudioSeg {
        AudioSeg {
            media: "voice".into(), src_start, dst_start, dst_end: dst_start + len, rate, gain: 1.0,
            fade_in: 0, fade_out: 0, fade_offset: 0, fade_len: len,
            fade_in_easing: Default::default(), fade_out_easing: Default::default(),
            speed: plastic_core::model::Speed { rate, ..Default::default() },
            fx: Default::default(), clip_start: plastic_core::time::Time::ZERO,
        }
    }

    #[test]
    fn long_cut_sequence_adds_no_whisper_passes_or_audio_for_repeated_ranges() {
        let stems = BTreeMap::new();
        let mut segments: Vec<_> = (0..995).map(|i| segment(i * 144_000, i * 123_055, 123_055, 1.0)).collect();
        assert!(!has_repeated_source(&source_spans(&segments, &stems, &stems)));

        segments.push(segment(48_000, 995 * 123_055, 36_000, 2.0));
        let groups = source_spans(&segments, &stems, &stems);
        assert!(has_repeated_source(&groups));
        assert_eq!(groups.len(), 1);
        let packed = pack(&groups["voice"], &|_| false);
        assert_eq!(packed.len(), 995);
        assert_eq!(packed.last().unwrap().audio.dst_end, 122_439_725);
    }

    #[test]
    fn packing_keeps_unheard_tails_and_stops_words_at_source_cuts() {
        let segments = [segment(0, 0, 1_000, 1.0), segment(500, 2_000, 500, 2.0), segment(2_000, 3_000, 1_000, 1.0)];
        let groups = source_spans(&segments, &BTreeMap::new(), &BTreeMap::new());
        let packed = pack(&groups["voice"], &|_| false);
        let spans: Vec<_> = packed.iter().map(|s| (s.audio.src_start, s.source_end, s.audio.dst_start, s.audio.dst_end)).collect();
        assert_eq!(spans, [(0, 1_000, 0, 1_000), (1_000, 1_500, 1_000, 1_250), (2_000, 3_000, 1_250, 2_250)]);

        let source = |start, end| anchor_packed_word(&packed, "voice", 1_000.0, SpokenWord { text: "word".into(), start, end }).unwrap().src;
        assert_eq!(source(0.95, 1.05), Some((0.95, 1.1)));
        assert_eq!(source(1.2, 1.3), Some((1.4, 1.5)));
        assert_eq!(source(1.3, 1.4), Some((2.05, 2.15)));
    }

    #[test]
    fn music_is_not_transcribed_beside_speech() {
        let end = Time::from_millis(1000);
        let track = |id: &str, name: &str| serde_json::json!({"id": id, "name": name, "kind": "audio", "visible": true, "muted": false,
            "items": [{"id": id, "name": id, "type": "audio", "media": id, "src_in": 0, "gain": plastic_core::model::Gain::UNITY, "start": 0, "end": end}]});
        let mut p: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p", "canvas": {"width": 64, "height": 64, "fps": 24, "sample_rate": 48000},
            "media": {
                "talk": {"name": "talk.wav", "type": "audio", "path": "talk.wav", "duration": end},
                "song": {"name": "song.wav", "type": "audio", "path": "song.wav", "duration": end},
            },
            "tracks": [track("talk", "Audio"), track("song", "Music")],
        })).unwrap();
        let heard = |p: &Project| speech_segments(p).into_iter().map(|seg| seg.media).collect::<Vec<_>>();
        assert_eq!(heard(&p), ["talk"]);

        // A song that comes later does not make the recognizer listen again.
        let word = Heard { text: "hi".into(), start: 0.1, end: 0.3, media: Some("talk".into()), src: Some((0.1, 0.3)), aligned: vec![] };
        let changed = fill_missing_sources(&p, Path::new("/nonexistent"), "en", &mut vec![word], |_, _| panic!("nothing new was said"));
        assert!(!changed.unwrap());

        p.tracks.remove(0);
        assert_eq!(heard(&p), ["song"], "a song on its own is still heard");
    }

    #[test]
    fn speech_segments_keep_voiceover_on_music_track_and_respect_mute_and_solo() {
        let end = Time::from_millis(1000);
        let item = |id: &str, name: &str| serde_json::json!({
            "id": id, "name": name, "type": "audio", "media": id, "src_in": 0,
            "gain": plastic_core::model::Gain::UNITY, "start": 0, "end": end
        });
        let mut p: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p", "canvas": {"width": 64, "height": 64, "fps": 24, "sample_rate": 48000},
            "media": {
                "talk": {"name": "talk.wav", "type": "audio", "path": "talk.wav", "duration": end},
                "song": {"name": "song.wav", "type": "audio", "path": "song.wav", "duration": end},
                "vo": {"name": "voiceover.wav", "type": "audio", "path": "voiceover.wav", "duration": end},
            },
            "tracks": [
                {"id": "t1", "name": "Audio", "kind": "audio", "visible": true, "muted": false, "items": [item("talk", "talk")]},
                {"id": "t2", "name": "Music", "kind": "audio", "visible": true, "muted": false, "items": [item("song", "song"), item("vo", "Voiceover")]},
            ],
        })).unwrap();
        let heard = |p: &Project| speech_segments(p).into_iter().map(|seg| seg.media).collect::<Vec<_>>();
        // Voiceover on the Music track is kept while the song on the same track is hidden.
        assert_eq!(heard(&p), ["talk", "vo"]);

        // Soloing Music keeps only the voiceover on it, not the song.
        p.tracks[1].solo = true;
        assert_eq!(heard(&p), ["vo"]);

        // Without voiceover on the soloed Music track, the soloed song is heard.
        p.tracks[1].items.retain(|i| i.id != "vo");
        assert_eq!(heard(&p), ["song"]);

        // Soloing Audio hears only Audio.
        p.tracks[1].solo = false;
        p.tracks[0].solo = true;
        assert_eq!(heard(&p), ["talk"]);

        // Muting Audio leaves only the audible song; muting both leaves nothing.
        p.tracks[0].solo = false;
        p.tracks[0].muted = true;
        assert_eq!(heard(&p), ["song"]);
        p.tracks[1].muted = true;
        assert!(heard(&p).is_empty());
    }

    #[test]
    fn transcribe_project_does_not_mix_trailing_silence_from_longer_hidden_music() {
        let dir = crate::TempDir::new().unwrap();
        let sr = 48_000u32;
        let wav_path = dir.0.join("talk.wav");
        let spec = hound::WavSpec { channels: 1, sample_rate: sr, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&wav_path, spec).unwrap();
        for _ in 0..sr / 2 { w.write_sample(1000_i16).unwrap(); }
        w.finalize().unwrap();
        let song_end = Time::from_millis(10_000);
        let talk_end = Time::from_millis(500);
        let p: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p", "canvas": {"width": 64, "height": 64, "fps": 24, "sample_rate": sr},
            "media": {
                "talk": {"name": "talk.wav", "type": "audio", "path": "talk.wav", "duration": talk_end},
                "song": {"name": "song.wav", "type": "audio", "path": "song.wav", "duration": song_end},
            },
            "tracks": [
                {"id": "t1", "name": "Audio", "kind": "audio", "visible": true, "muted": false,
                 "items": [{"id": "talk", "name": "talk", "type": "audio", "media": "talk", "src_in": 0, "gain": plastic_core::model::Gain::UNITY, "start": 0, "end": talk_end}]},
                {"id": "t2", "name": "Music", "kind": "audio", "visible": true, "muted": false,
                 "items": [{"id": "song", "name": "song", "type": "audio", "media": "song", "src_in": 0, "gain": plastic_core::model::Gain::UNITY, "start": 0, "end": song_end}]},
            ],
        })).unwrap();
        let mut mixed_samples = 0u32;
        transcribe_project(&p, &dir.0, "en", |wav, _| {
            mixed_samples = hound::WavReader::open(wav).unwrap().duration();
            Ok((vec![], "en".into()))
        }).unwrap();
        assert_eq!(mixed_samples, sr / 2, "must not pad recognition mix to the 10s hidden music track");
    }

    #[test]
    fn matching_file_names_do_not_hide_user_audio_from_transcription() {
        use plastic_core::model::{Canvas, Content, Gain, Media, MediaKind, Track, TrackKind};
        use plastic_core::time::Time;
        let mut p = Project { id: "stems".into(), name: "Stems".into(),
            canvas: Canvas { width: 320, height: 180, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::new(), tracks: Vec::new(), markers: Vec::new(), provenance: None };
        let end = Time::from_millis(1_000);
        for id in ["voice", "voice-dialogue", "voice-music"] {
            p.media.insert(id.into(), Media { name: format!("{id}.wav"), path: format!("media/{id}.wav").into(),
                kind: MediaKind::Audio { duration: end } });
        }
        let item = |id: &str, media: &str, gain| plastic_core::model::Item {
            id: id.into(), name: id.into(), start: Time::ZERO, end, hidden: false, z_index: 0.0,
            content: Content::Audio { media: media.into(), src_in: Time::ZERO, gain, speed: Default::default() },
            unsupported: Default::default(),
        };
        p.tracks.push(Track { unsupported: Default::default(), id: "audio".into(), name: "audio".into(), kind: TrackKind::Audio,
            visible: true, muted: false, solo: false, locked: false,
            items: vec![item("voice", "voice", Gain { volume: 0, ..Gain::UNITY }),
                item("user-dialogue", "voice-dialogue", Gain::UNITY), item("user-music", "voice-music", Gain::UNITY)] });
        let dir = crate::TempDir::new().unwrap();
        let kept = |p: &Project| {
            let segments = audio_clips_with_solo(p);
            let verified = plastic_core::history::verified_stem_sources(&dir.0, p, &["dialogue", "deecho", "music"]);
            let skip = covered_music(p, &segments, &verified);
            segments.iter().filter(|seg| !skip(seg)).map(|seg| seg.media.clone()).collect::<Vec<_>>()
        };
        assert_eq!(kept(&p), ["voice-dialogue", "voice-music"]);

        for item in &mut p.tracks[0].items[1..] {
            let label = item.id.strip_prefix("user-").unwrap();
            item.name = format!("voice ({label})");
            item.id = format!("voice-{label}");
        }
        assert_eq!(kept(&p), ["voice-dialogue"]);
        p.save(&dir.0).unwrap();
        p.tracks[0].items.remove(0);
        plastic_core::history::save_with_history(&p, &dir.0, "delete original").unwrap();
        assert_eq!(kept(&p), ["voice-dialogue"], "verified music must not reintroduce the same speech");

        std::fs::create_dir(dir.0.join("media")).unwrap();
        std::fs::write(dir.0.join("media/voice.wav"), b"source audio").unwrap();
        std::fs::write(dir.0.join("media/moved.wav"), b"source audio").unwrap();
        p.media.get_mut("voice").unwrap().path = "media/moved.wav".into();
        assert_eq!(kept(&p), ["voice-dialogue"], "moving identical source bytes keeps the stem provenance");
        std::fs::write(dir.0.join("media/moved.wav"), b"source video").unwrap();
        assert_eq!(kept(&p), ["voice-dialogue", "voice-music"], "a different source needs new evidence");
    }
}

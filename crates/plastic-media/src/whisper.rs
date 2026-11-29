use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpokenWord {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

pub const DECODER_REVISION: &str = "whisper-speech-gated-v1";
pub const WINDOW_DECODER_REVISION: &str = "whisper-independent-window-v2";
pub const PADDED_WINDOW_DECODER_REVISION: &str = "whisper-padded-edge-v1";
const SAMPLE_RATE: usize = 16_000;
const EDGE_PAD: usize = SAMPLE_RATE * 3 / 10;
const SILENCE_FLOOR: f64 = 0.005; // -46 dBFS RMS
const QUIET_BLOCK: usize = SAMPLE_RATE / 50;
const MIN_PAUSE: usize = SAMPLE_RATE * 6 / 5;
const SPEECH_PAD: usize = SAMPLE_RATE / 4;

/// `$HOME/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin`
pub fn model_path() -> PathBuf {
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join("Library/Application Support/plastic/models")
        .join("ggml-large-v3-turbo-q5_0.bin")
}

/// Word-level transcript of the first audio stream of `audio`.
pub fn transcribe(audio: &Path, model: &Path, language: &str) -> Result<Vec<SpokenWord>> {
    transcribe_detect(audio, model, language).map(|(words, _)| words)
}

/// Transcribe an audio file without removing quiet spans or remapping its clock.
/// This is intended for whole-edit comparisons where pauses and timeline time
/// are part of the evidence, not noise to pack away.
pub fn transcribe_raw(audio: &Path, model: &Path, language: &str) -> Result<(Vec<SpokenWord>, String)> {
    with_scratch(|dir| {
        let wav = dir.join("raw.wav");
        convert(audio, &wav, None)?;
        let input = hound::WavReader::open(&wav)?;
        let end = f64::from(input.duration()) / f64::from(input.spec().sample_rate);
        let (mut words, language) = decode(&wav, model, &dir.join("raw"), language, "0.0")?;
        fit_raw_window(&mut words, &(0.0..end));
        Ok((words, language))
    })
}

/// Independently transcribe raw audio windows. Unlike `transcribe_windows`,
/// this keeps silence and never speech-packs an interval, preserving each
/// window's original timeline clock when its words are returned.
pub fn transcribe_raw_windows(
    audio: &Path, model: &Path, language: &str, windows: &[Range<f64>],
) -> Result<Vec<Vec<SpokenWord>>> {
    if windows.is_empty() {
        return Ok(Vec::new());
    }
    with_scratch(|dir| {
        let mut inputs = Vec::with_capacity(windows.len());
        for (i, range) in windows.iter().enumerate() {
            ensure!(range.start.is_finite() && range.end.is_finite()
                && range.start >= 0.0 && range.end > range.start, "invalid transcription window");
            let wav = dir.join(format!("raw-{i}.wav"));
            convert(audio, &wav, Some(range))?;
            inputs.push(wav);
        }
        let mut cmd = whisper_command(model, language, "0.0");
        for input in &inputs { cmd.arg(input); }
        let run = cmd.output().context("spawn whisper-cli")?;
        let mut results = Vec::with_capacity(windows.len());
        for (i, (range, wav)) in windows.iter().zip(inputs).enumerate() {
            let mut words = if wav.with_extension("wav.json").is_file() {
                decoder_words(&wav.with_extension("wav.json"), language, &run)?.0
            } else {
                // Some whisper-cli builds stop after a bad member of a multi-file
                // request. Retry the missing window alone without discarding peers.
                decode(&wav, model, &dir.join(format!("raw-{i}-single")), language, "0.0")?.0
            };
            fit_raw_window(&mut words, range);
            results.push(words);
        }
        Ok(results)
    })
}

fn fit_raw_window(words: &mut Vec<SpokenWord>, range: &Range<f64>) {
    words.retain_mut(|word| {
        word.start = (word.start + range.start).max(range.start);
        word.end = (word.end + range.start).min(range.end);
        word.start < word.end
    });
}

/// Like `transcribe`, plus the language whisper used: with `language` "auto" it is the detected one.
pub fn transcribe_detect(audio: &Path, model: &Path, language: &str) -> Result<(Vec<SpokenWord>, String)> {
    with_scratch(|dir| transcribe_in(dir, audio, model, language))
}

/// Decode each requested source interval independently. The model is loaded once
/// per batch, but no interval inherits speech or timestamps from another.
pub fn transcribe_windows(
    audio: &Path, model: &Path, language: &str, windows: &[Range<f64>],
) -> Result<Vec<Vec<SpokenWord>>> {
    decode_windows(audio, model, language, windows, false)
}

/// Decode the raw cut edge with 300 ms of silence on both sides. Leave
/// low-energy phonemes in place instead of using the normal speech gate.
pub fn transcribe_padded_windows(
    audio: &Path, model: &Path, language: &str, windows: &[Range<f64>],
) -> Result<Vec<Vec<SpokenWord>>> {
    decode_windows(audio, model, language, windows, true)
}

fn decode_windows(
    audio: &Path, model: &Path, language: &str, windows: &[Range<f64>], padded: bool,
) -> Result<Vec<Vec<SpokenWord>>> {
    if windows.is_empty() {
        return Ok(Vec::new());
    }
    with_scratch(|dir| {
        let mut inputs = Vec::new();
        let mut results = vec![Vec::new(); windows.len()];
        for (i, range) in windows.iter().enumerate() {
            ensure!(range.start.is_finite() && range.end.is_finite()
                && range.start >= 0.0 && range.end > range.start, "invalid transcription window");
            let wav = dir.join(format!("{i}.wav"));
            convert(audio, &wav, Some(range))?;
            let packed = dir.join(format!("{i}-speech.wav"));
            if padded {
                let input = dir.join(format!("{i}-edge.wav"));
                let mut read = hound::WavReader::open(&wav)?;
                let mut write = hound::WavWriter::create(&input, read.spec())?;
                for _ in 0..EDGE_PAD {
                    write.write_sample(0i16)?;
                }
                for sample in read.samples::<i16>() {
                    write.write_sample(sample?)?;
                }
                for _ in 0..EDGE_PAD {
                    write.write_sample(0i16)?;
                }
                write.finalize()?;
                inputs.push((i, input, Vec::new()));
            } else if let Some((input, spans)) = prepare_input(&wav, &packed)? {
                // whisper-cli rejects very short audio, including sub-frame
                // fragments adjacent to a jump. Pad the decoder input only.
                let input = pad_short_window(input, &dir.join(format!("{i}-padded.wav")))?;
                inputs.push((i, input, spans));
            }
        }
        if inputs.is_empty() {
            return Ok(results);
        }
        let mut cmd = whisper_command(model, language, "0.0");
        for (_, input, _) in &inputs {
            cmd.arg(input);
        }
        let run = cmd.output().context("spawn whisper-cli")?;
        for (i, input, spans) in inputs {
            // With no explicit output name, whisper-cli appends .json to each input.
            let output = input.with_extension("wav.json");
            let (words, used) = if output.is_file() {
                decoder_words(&output, language, &run)?
            } else {
                // A single input can stop a multi-file invocation. Retry any
                // inputs without output in isolation; retain completed results.
                decode(&input, model, &dir.join(format!("{i}-single")), language, "0.0")?
            };
            let words = retry_loops(dir, &input, model, &used, words)?;
            let range = &windows[i];
            let offset = range.start - if padded { EDGE_PAD as f64 / SAMPLE_RATE as f64 } else { 0.0 };
            results[i] = unpack_words(words, spans).into_iter().filter_map(|mut word| {
                word.start = (word.start + offset).clamp(range.start, range.end);
                word.end = (word.end + offset).clamp(word.start, range.end);
                (word.start < range.end && (!padded || word.start < word.end)).then_some(word)
            }).collect();
        }
        Ok(results)
    })
}

fn pad_short_window(input: &Path, padded: &Path) -> Result<PathBuf> {
    let mut read = hound::WavReader::open(input)?;
    let len = read.duration() as usize;
    if len >= SAMPLE_RATE / 4 {
        return Ok(input.to_owned());
    }
    let mut write = hound::WavWriter::create(padded, read.spec())?;
    for sample in read.samples::<i16>() {
        write.write_sample(sample?)?;
    }
    for _ in len..SAMPLE_RATE / 4 {
        write.write_sample(0i16)?;
    }
    write.finalize()?;
    Ok(padded.to_owned())
}

fn with_scratch<T>(run: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock before epoch")?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "plastic-whisper-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("create temp dir {}", dir.display()))?;
    let result = run(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn transcribe_in(dir: &Path, audio: &Path, model: &Path, language: &str) -> Result<(Vec<SpokenWord>, String)> {
    let wav = dir.join("in.wav");
    convert(audio, &wav, None)?;
    let packed = dir.join("speech.wav");
    let Some((input, spans)) = prepare_input(&wav, &packed)? else {
        return Ok((Vec::new(), language.to_owned()));
    };
    // Name a missing model only when the recognizer actually fails, so callers that supply their own
    // recognizer are not blocked by a file it never reads.
    let (words, used) = decode(input, model, &dir.join("out"), language, "0.0").map_err(|error| {
        if model.is_file() { error } else { anyhow::anyhow!("Whisper model not installed: {}", model.display()) }
    })?;
    let words = retry_loops(dir, input, model, &used, words)?;
    Ok((unpack_words(words, spans), used))
}

fn convert(audio: &Path, wav: &Path, window: Option<&Range<f64>>) -> Result<()> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error"]);
    if let Some(range) = window {
        cmd.arg("-ss").arg(format!("{:.9}", range.start));
    }
    cmd.arg("-i").arg(audio)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"]);
    if let Some(range) = window {
        cmd.arg("-t").arg(format!("{:.9}", range.end - range.start));
    }
    let convert = cmd.arg(wav)
        .output()
        .with_context(|| format!("spawn ffmpeg for {}", audio.display()))?;
    if !convert.status.success() {
        bail!(
            "ffmpeg conversion failed for {}: {}",
            audio.display(),
            String::from_utf8_lossy(&convert.stderr).trim()
        );
    }

    Ok(())
}

// No map is needed when the recognizer reads the unmodified interval.
fn prepare_input<'a>(wav: &'a Path, packed: &'a Path) -> Result<Option<(&'a Path, Vec<SpeechSpan>)>> {
    let spans = speech_spans(wav)?;
    if spans.is_empty() {
        return Ok(None);
    }
    if spans.len() > 1 || spans[0].source != spans[0].packed
        || spans[0].source.end != hound::WavReader::open(wav)?.duration() as usize
    {
        write_spans(wav, packed, spans.iter().map(|span| span.source.clone()))?;
        Ok(Some((packed, spans)))
    } else {
        Ok(Some((wav, Vec::new())))
    }
}

fn unpack_words(words: Vec<SpokenWord>, spans: Vec<SpeechSpan>) -> Vec<SpokenWord> {
    if spans.is_empty() {
        words
    } else {
        words.into_iter().filter_map(|word| unpack_word(word, &spans)).collect()
    }
}

fn whisper_command(model: &Path, language: &str, temperature: &str) -> Command {
    let mut cmd = Command::new("whisper-cli");
    cmd.arg("-m")
        .arg(model)
        .args([
            "-l", language, "-ml", "1", "-sow", "-ojf", "-np", "--max-context", "0",
            "--entropy-thold", "2.4", "--logprob-thold", "-1.0", "--no-speech-thold", "0.6",
            "--temperature", temperature, "--temperature-inc", "0.2", "--suppress-nst",
        ]);
    cmd
}

fn decode(audio: &Path, model: &Path, out_prefix: &Path, language: &str, temperature: &str) -> Result<(Vec<SpokenWord>, String)> {
    let mut cmd = whisper_command(model, language, temperature);
    cmd.arg("-f").arg(audio).arg("-of").arg(out_prefix);
    decode_with_command(&mut cmd, out_prefix, language)
}

fn decode_with_command(
    cmd: &mut Command, out_prefix: &Path, language: &str,
) -> Result<(Vec<SpokenWord>, String)> {
    let output = out_prefix.with_extension("json");
    match std::fs::remove_file(&output) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| format!("remove stale transcript {}", output.display())),
    }
    let run = run_decoder(cmd)?;
    decoder_words(&output, language, &run)
}

fn run_decoder(cmd: &mut Command) -> Result<std::process::Output> {
    let run = cmd.output().context("spawn whisper-cli")?;
    if !run.status.success() {
        bail!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&run.stderr).trim()
        );
    }
    Ok(run)
}

fn decoder_words(json_path: &Path, language: &str, run: &std::process::Output) -> Result<(Vec<SpokenWord>, String)> {
    let raw = std::fs::read(json_path)
        .with_context(|| {
            // Whisper can exit successfully after rejecting a language, without
            // writing the transcript. Keep its diagnostic in the CLI error.
            let stderr = String::from_utf8_lossy(&run.stderr);
            if stderr.trim().is_empty() {
                format!("read {}", json_path.display())
            } else {
                format!("whisper-cli did not write a readable transcript: {}", stderr.trim())
            }
        })?;
    let json: Value = serde_json::from_slice(&raw).context("parsing whisper-cli JSON")?;
    let entries = json["transcription"]
        .as_array()
        .context("whisper-cli JSON has no transcription array")?;

    let mut words = Vec::new();
    for entry in entries {
        let text = entry["text"].as_str().unwrap_or_default().trim();
        if text.is_empty() || (text.starts_with('[') && text.ends_with(']')) {
            continue;
        }
        let from = entry["offsets"]["from"]
            .as_f64()
            .context("whisper-cli entry has no offsets.from")?;
        let to = entry["offsets"]["to"]
            .as_f64()
            .context("whisper-cli entry has no offsets.to")?;
        words.push(SpokenWord {
            text: text.to_string(),
            start: from / 1000.0,
            end: to / 1000.0,
        });
    }
    Ok((words, used_language(&json, language)))
}

struct SpeechSpan {
    source: Range<usize>,
    packed: Range<usize>,
}

/// Drop sustained low-energy pauses, retaining a lead-in and tail for soft
/// syllables. Keep a sample map so that words never inherit the packed clock.
fn speech_spans(path: &Path) -> Result<Vec<SpeechSpan>> {
    let mut wav = hound::WavReader::open(path)?;
    let len = wav.duration() as usize;
    let mut samples = wav.samples::<i16>();
    let mut last_loud = None;
    let mut start = 0;
    let mut source = Vec::new();
    for at in (0..len).step_by(QUIET_BLOCK) {
        let size = (len - at).min(QUIET_BLOCK);
        let mut squared = 0.0;
        for sample in samples.by_ref().take(size) {
            squared += (f64::from(sample?) / 32768.0).powi(2);
        }
        if squared <= (size as f64) * SILENCE_FLOOR.powi(2) {
            continue;
        }
        if let Some(previous) = last_loud {
            if at - previous >= MIN_PAUSE {
                source.push(start..previous + SPEECH_PAD);
                start = at - SPEECH_PAD;
            }
        } else if at >= MIN_PAUSE {
            start = at - SPEECH_PAD;
        }
        last_loud = Some(at + size);
    }
    if let Some(last) = last_loud {
        source.push(start..if len - last >= MIN_PAUSE { last + SPEECH_PAD } else { len });
    }
    let mut offset = 0;
    Ok(source.into_iter().map(|source| {
        let packed = offset..offset + source.len();
        offset = packed.end;
        SpeechSpan { source, packed }
    }).collect())
}

fn write_spans(input: &Path, out: &Path, spans: impl IntoIterator<Item = Range<usize>>) -> Result<()> {
    let mut read = hound::WavReader::open(input)?;
    let mut write = hound::WavWriter::create(out, read.spec())?;
    for span in spans {
        read.seek(span.start.try_into()?)?;
        for sample in read.samples::<i16>().take(span.len()) {
            write.write_sample(sample?)?;
        }
    }
    write.finalize()?;
    Ok(())
}

fn unpack_word(mut word: SpokenWord, spans: &[SpeechSpan]) -> Option<SpokenWord> {
    let at = |secs: f64| (secs * SAMPLE_RATE as f64).round() as usize;
    let (start, end) = (at(word.start), at(word.end));
    let i = spans.partition_point(|span| span.packed.end <= start);
    let (span, from, to) = spans[i..].iter().take_while(|span| span.packed.start < end.max(start + 1))
        .map(|span| (span, start.max(span.packed.start), end.min(span.packed.end)))
        .max_by_key(|&(_, from, to)| to.saturating_sub(from))?;
    let src = |pos| (span.source.start + pos - span.packed.start) as f64 / SAMPLE_RATE as f64;
    word.start = src(from);
    word.end = src(to.max(from));
    Some(word)
}

fn decoder_loop(words: &[SpokenWord]) -> bool {
    let tokens: Vec<_> = words.iter().flat_map(|word| word.text.split_whitespace())
        .map(|token| token.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .filter(|token| !token.is_empty()).collect();
    for n in 1..=12 {
        if tokens.windows(n * 5).any(|sequence| sequence.chunks_exact(n).all(|cycle| cycle == &sequence[..n])) {
            return true;
        }
    }
    let text = words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ");
    // OpenAI Whisper compares the UTF-8 byte count to zlib's compressed size.
    compression_ratio(text.as_bytes()) > 2.4
}

fn compression_ratio(bytes: &[u8]) -> f64 {
    use std::ffi::{c_int, c_ulong};
    #[link(name = "z")]
    unsafe extern "C" {
        fn compressBound(source_len: c_ulong) -> c_ulong;
        fn compress(dest: *mut u8, dest_len: *mut c_ulong, src: *const u8, src_len: c_ulong) -> c_int;
    }
    let len = bytes.len() as c_ulong;
    // zlib sets the output length. The destination has compressBound bytes,
    // and the source slice stays valid for the entire synchronous call.
    unsafe {
        let mut size = compressBound(len);
        let mut dest = vec![0; size as usize];
        if compress(dest.as_mut_ptr(), &mut size, bytes.as_ptr(), len) == 0 {
            len as f64 / size as f64
        } else {
            0.0
        }
    }
}

fn retry_loops(
    dir: &Path, input: &Path, model: &Path, language: &str, mut words: Vec<SpokenWord>,
) -> Result<Vec<SpokenWord>> {
    words.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut clean = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let from = (words[i].start / 30.0).floor() * 30.0;
        let to = from + 30.0;
        let count = words[i..].partition_point(|word| word.start < to);
        ensure!(count > 0, "invalid Whisper word timestamp");
        let group = &words[i..i + count];
        if !decoder_loop(group) {
            clean.extend_from_slice(group);
        } else {
            let len = hound::WavReader::open(input)?.duration() as usize;
            let start = (from * SAMPLE_RATE as f64) as usize;
            let end = ((to * SAMPLE_RATE as f64) as usize).min(len);
            if start < end {
                let wav = dir.join("retry.wav");
                write_spans(input, &wav, std::iter::once(start..end))?;
                for temperature in ["0.2", "0.4", "0.6"] {
                    let prefix = dir.join(format!("retry-{i}-{}", &temperature[2..]));
                    let (retry, _) = decode(&wav, model, &prefix, language, temperature)?;
                    if !decoder_loop(&retry) {
                        clean.extend(retry.into_iter().filter_map(|mut word| {
                            word.start += from;
                            word.end = (word.end + from).min(to);
                            (word.start < to).then_some(word)
                        }));
                        break;
                    }
                }
            }
        }
        i += count;
    }
    Ok(clean)
}

/// whisper-cli reports the language it decoded in `result.language`; fall back to the requested one.
fn used_language(json: &Value, requested: &str) -> String {
    json["result"]["language"].as_str().unwrap_or(requested).to_string()
}

/// Groups word indices into caption lines: break after a word ending in . , ? ! or :,
/// when the next word starts `pause` seconds or more after this one ends, or at `max_words`.
pub fn group_captions(words: &[SpokenWord], max_words: usize, pause: f64) -> Vec<Range<usize>> {
    let mut groups = Vec::new();
    let mut start = 0;
    for i in 0..words.len() {
        let len = i + 1 - start;
        let ends_phrase = words[i].text.ends_with(['.', ',', '?', '!', ':']);
        let long_pause = words
            .get(i + 1)
            .is_some_and(|next| next.start - words[i].end >= pause);
        if ends_phrase || long_pause || len >= max_words || i + 1 == words.len() {
            groups.push(start..i + 1);
            start = i + 1;
        }
    }
    groups
}

/// Retakes: (cut_start, cut_end) seconds where a sentence is said again soon after.
pub fn find_retakes(words: &[SpokenWord], window: f64, min_match: usize) -> Vec<(f64, f64)> {
    let sentences = split_sentences(words);
    let mut cuts: Vec<(f64, f64)> = Vec::new();
    for (i, first) in sentences.iter().enumerate() {
        let first_start = words[first.start].start;
        for (skipped, second) in sentences[i + 1..].iter().enumerate() {
            let second_start = words[second.start].start;
            if second_start - first_start > window {
                break;
            }
            if first.len() >= min_match
                && second.len() >= min_match
                && (0..min_match).all(|k| {
                    normalise(&words[first.start + k].text)
                        == normalise(&words[second.start + k].text)
                })
            {
                let end = if skipped == 0 {
                    second_start
                } else {
                    // A matching later take does not authorize deleting
                    // any intervening, unrelated sentence.
                    words[first.end - 1].end
                };
                cuts.push((first_start, end));
                break;
            }
        }
    }
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (start, end) in cuts {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

fn split_sentences(words: &[SpokenWord]) -> Vec<Range<usize>> {
    let mut sentences = Vec::new();
    let mut start = 0;
    for i in 0..words.len() {
        let ends_sentence = words[i].text.ends_with(['.', '?', '!'])
            || words
                .get(i + 1)
                .is_some_and(|next| next.start - words[i].end >= 0.7);
        if ends_sentence || i + 1 == words.len() {
            sentences.push(start..i + 1);
            start = i + 1;
        }
    }
    sentences
}

fn normalise(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start: f64, end: f64) -> SpokenWord {
        SpokenWord {
            text: text.to_string(),
            start,
            end,
        }
    }

    #[test]
    fn raw_words_stay_inside_their_original_window() {
        let mut words = vec![word("first", -0.1, 0.2), word("last", 0.8, 1.1), word("outside", 1.0, 1.3)];
        fit_raw_window(&mut words, &(25.0..26.0));
        assert_eq!(words.len(), 2);
        assert_eq!((words[0].start, words[0].end), (25.0, 25.2));
        assert_eq!((words[1].start, words[1].end), (25.8, 26.0));
    }

    #[test]
    fn captions_break_on_punctuation_pause_and_max_words() {
        let words = vec![
            word("Hello there.", 0.0, 0.5),
            word("How", 1.4, 1.6),
            word("are", 1.6, 1.7),
            word("you", 1.7, 1.9),
            word("doing", 1.9, 2.2),
            word("today", 2.2, 2.5),
            word("my", 2.5, 2.6),
            word("friend", 2.6, 2.9),
        ];
        assert_eq!(group_captions(&words, 6, 0.5), vec![0..1, 1..7, 7..8]);
    }

    #[test]
    fn language_comes_from_the_result_block_when_present() {
        let detected = serde_json::json!({ "result": { "language": "de" } });
        assert_eq!(used_language(&detected, "auto"), "de");
        assert_eq!(used_language(&serde_json::json!({}), "en"), "en");
    }

    #[cfg(unix)]
    #[test]
    fn successful_decode_without_json_cannot_reuse_a_previous_retry_result() {
        use std::os::unix::fs::PermissionsExt;

        with_scratch(|dir| {
            let script = dir.join("whisper-stub");
            let count = dir.join("calls");
            let prefix = dir.join("retry-0-2");
            let output = prefix.with_extension("json");
            std::fs::write(&script,
                "#!/bin/bash\nset -euo pipefail\nif [ -e \"$1\" ]; then exit 0; fi\n: > \"$1\"\nprintf '%s' '{\"transcription\":[{\"text\":\"stale\",\"offsets\":{\"from\":0,\"to\":100}}]}' > \"$2.json\"\n",
            )?;
            let mut permissions = std::fs::metadata(&script)?.permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&script, permissions)?;

            let mut first = Command::new(&script);
            first.arg(&count).arg(&prefix);
            let first_words = decode_with_command(&mut first, &prefix, "en")?.0;
            ensure!(first_words.first().is_some_and(|word| word.text == "stale"), "stub did not write its first result");
            let mut second = Command::new(&script);
            second.arg(&count).arg(&prefix);
            ensure!(decode_with_command(&mut second, &prefix, "en").is_err(), "missing second result reused stale JSON");
            ensure!(!output.exists(), "stale transcript JSON remained after missing output");
            Ok(())
        }).unwrap();
    }

    #[test]
    fn empty_transcript_has_no_caption_groups() {
        assert!(group_captions(&[], 6, 0.5).is_empty());
        assert!(find_retakes(&[], 15.0, 3).is_empty());
    }

    #[test]
    fn retakes_follow_the_prefix_contract_even_for_different_sentences() {
        let words = vec![
            word("This", 0.0, 0.2),
            word("is", 0.2, 0.4),
            word("a", 0.4, 0.6),
            word("red", 0.6, 0.8),
            word("car.", 0.8, 1.0),
            word("This", 2.0, 2.2),
            word("is", 2.2, 2.4),
            word("a", 2.4, 2.6),
            word("blue", 2.6, 2.8),
            word("sky.", 2.8, 3.0),
        ];
        assert_eq!(find_retakes(&words, 15.0, 3), vec![(0.0, 2.0)]);
    }

    #[test]
    fn repeated_sentence_yields_retake_cut() {
        let words = vec![
            word("So", 0.0, 0.2),
            word("the", 0.2, 0.4),
            word("plan", 0.4, 0.6),
            word("is.", 0.6, 1.0),
            word("So", 2.0, 2.2),
            word("the", 2.2, 2.4),
            word("plan", 2.4, 2.6),
            word("is", 2.6, 2.8),
            word("simple.", 2.8, 3.5),
            word("Next.", 4.0, 4.3),
        ];
        assert_eq!(find_retakes(&words, 15.0, 3), vec![(0.0, 2.0)]);
    }

    #[test]
    #[ignore]
    fn transcribes_speech() {
        let dir = std::env::temp_dir().join(format!(
            "plastic-whisper-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let aiff = dir.join("s.aiff");
        let status = Command::new("say")
            .arg("-o")
            .arg(&aiff)
            .arg("Hello world. This is a plastic test.")
            .status()
            .unwrap();
        assert!(status.success());

        let (_, detected) = transcribe_detect(&aiff, &model_path(), "auto").unwrap();
        assert_eq!(detected, "en");
        let words = transcribe(&aiff, &model_path(), "en").unwrap();
        let lowered: Vec<String> = words.iter().map(|w| w.text.to_lowercase()).collect();
        assert!(lowered.iter().any(|w| w.contains("hello")));
        assert!(lowered.iter().any(|w| w.contains("plastic")));
        assert!(words.windows(2).all(|p| p[0].start <= p[1].start));
        assert!(words.last().unwrap().end < 6.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

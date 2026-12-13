//! ElevenLabs narration for `plastic voice --engine elevenlabs` and its voice search.
//! The key comes from ELEVENLABS_API_KEY or the login Keychain item `elevenlabs-api-key`.
//! curl reads the key header from stdin so it never shows up in a process listing.

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const API: &str = "https://api.elevenlabs.io";
pub const DEFAULT_MODEL: &str = "eleven_multilingual_v2";
const KEYCHAIN_SERVICE: &str = "elevenlabs-api-key";
const RATES: [u32; 6] = [8000, 16000, 22050, 24000, 44100, 48000];

#[derive(Default, Clone)]
pub struct Options {
    pub model: Option<String>,
    pub speed: Option<f64>,
    pub stability: Option<f64>,
    pub style: Option<f64>,
}

pub fn key() -> Result<String> {
    if let Some(key) = std::env::var("ELEVENLABS_API_KEY").ok().filter(|k| !k.trim().is_empty()) {
        return Ok(key.trim().to_owned());
    }
    let out = Command::new("security")
        .args(["find-generic-password", "-s", KEYCHAIN_SERVICE, "-w"])
        .stdin(Stdio::null())
        .output()
        .context("run security")?;
    let key = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    ensure!(
        out.status.success() && !key.is_empty(),
        "No ElevenLabs key. Set ELEVENLABS_API_KEY or add a Keychain item: \
         security add-generic-password -s {KEYCHAIN_SERVICE} -a $USER -w <key>"
    );
    Ok(key)
}

enum RequestError {
    Transient(anyhow::Error),
    Fatal(anyhow::Error),
}

impl RequestError {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::Transient(error) | Self::Fatal(error) => error,
        }
    }
}

fn is_transient_http(code: u16) -> bool {
    code == 429 || (500..600).contains(&code)
}

fn is_transient_curl(code: Option<i32>, stderr: &str) -> bool {
    matches!(code, Some(16 | 18 | 28 | 52 | 55 | 56 | 92)) || stderr.contains("HTTP/2")
}

/// One retry for transient failures (HTTP 429 or 5xx, or a dropped transport/HTTP/2 stream).
fn request(path: &str, body: Option<&Value>) -> Result<Vec<u8>> {
    match request_once(path, body) {
        Err(RequestError::Transient(_)) => {
            std::thread::sleep(std::time::Duration::from_secs(2));
            request_once(path, body).map_err(RequestError::into_error)
        }
        result => result.map_err(RequestError::into_error),
    }
}

fn run_curl(path: &str, body: Option<&Value>) -> Result<std::process::Output> {
    let key = key()?;
    ensure!(!key.contains(['\r', '\n']), "ElevenLabs key must be one line");
    let mut cmd = Command::new("curl");
    cmd.args(["-q", "-sS", "--globoff", "--proto", "=https", "--max-time", "180", "-H", "@-",
        "-w", "\n%{http_code}"]);
    let body_file = match body {
        Some(body) => {
            let dir = crate::TempDir::new()?;
            let file = dir.0.join("body.json");
            std::fs::write(&file, serde_json::to_vec(body)?)?;
            cmd.args(["-H", "Content-Type: application/json", "--data-binary"]).arg(format!("@{}", file.display()));
            Some(dir)
        }
        None => None,
    };
    let mut child = cmd.arg("--").arg(format!("{API}{path}"))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().context("run curl")?;
    child.stdin.take().context("curl stdin")?.write_all(format!("xi-api-key: {key}\n").as_bytes())?;
    let out = child.wait_with_output()?;
    drop(body_file);
    Ok(out)
}

fn request_once(path: &str, body: Option<&Value>) -> std::result::Result<Vec<u8>, RequestError> {
    let out = run_curl(path, body).map_err(RequestError::Fatal)?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let err = anyhow!("ElevenLabs request failed: {}", stderr.trim());
        return Err(if is_transient_curl(out.status.code(), &stderr) {
            RequestError::Transient(err)
        } else {
            RequestError::Fatal(err)
        });
    }
    let split = out.stdout.iter().rposition(|b| *b == b'\n')
        .ok_or_else(|| RequestError::Fatal(anyhow!("ElevenLabs reply had no status")))?;
    let code_str = String::from_utf8_lossy(&out.stdout[split + 1..]).trim().to_owned();
    let code = code_str.parse::<u16>().ok();
    let bytes = out.stdout[..split].to_vec();
    if !code.is_some_and(|c| (200..300).contains(&c)) {
        let detail = serde_json::from_slice::<Value>(&bytes).ok()
            .and_then(|v| v["detail"]["message"].as_str().or(v["detail"].as_str()).map(str::to_owned))
            .unwrap_or_else(|| String::from_utf8_lossy(&bytes).chars().take(300).collect());
        let err = anyhow!("ElevenLabs returned HTTP {code_str}: {detail}");
        return Err(if code.is_some_and(is_transient_http) {
            RequestError::Transient(err)
        } else {
            RequestError::Fatal(err)
        });
    }
    Ok(bytes)
}

fn is_voice_id(voice: &str) -> bool {
    voice.len() == 20 && voice.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn pick_voice(found: &[Value], voice: &str) -> Option<String> {
    let voice = voice.trim();
    if voice.is_empty() {
        return None;
    }
    let wanted = voice.to_lowercase();
    let find_id = |matches: fn(&str, &str) -> bool| {
        found.iter().find_map(|v| {
            let name = v["name"].as_str()?;
            if matches(name, &wanted) {
                v["voice_id"].as_str().map(str::to_owned)
            } else {
                None
            }
        })
    };
    find_id(|name, wanted| name.trim().to_lowercase() == wanted)
        .or_else(|| find_id(|name, wanted| name.to_lowercase().contains(wanted)))
}

/// A voice id, or the first of your voices, then the shared library, whose name matches `voice`.
fn resolve(voice: &str) -> Result<String> {
    let voice = voice.trim();
    ensure!(!voice.is_empty(), "ElevenLabs voice must not be empty");
    if is_voice_id(voice) {
        return Ok(voice.to_owned());
    }
    let found = voices(Some(voice), None, 50)?;
    pick_voice(&found, voice)
        .with_context(|| format!("No ElevenLabs voice matches {voice:?}; list them with `plastic voices --engine elevenlabs`"))
}

/// Write `text` spoken by `voice` to a mono 16-bit WAV at the closest supported rate, and
/// return each word with the start and end seconds ElevenLabs aligned it to.
pub fn speak(text: &str, voice: Option<&str>, options: &Options, sample_rate: u32, out: &Path) -> Result<Vec<plastic_media::whisper::SpokenWord>> {
    let mut settings = json!({});
    for (name, value, range) in [("speed", options.speed, 0.7..=1.2), ("stability", options.stability, 0.0..=1.0), ("style", options.style, 0.0..=1.0)] {
        if let Some(value) = value {
            ensure!(range.contains(&value), "{name} must be between {} and {}", range.start(), range.end());
            settings[name] = json!(value);
        }
    }
    // George, an ElevenLabs default voice every account has.
    let voice = resolve(voice.unwrap_or("JBFqnCBsd6RMkjVDRZzb"))?;
    let rate = RATES.iter().copied().min_by_key(|r| r.abs_diff(sample_rate)).unwrap_or(48000);
    let mut body = json!({"text": text, "model_id": options.model.as_deref().unwrap_or(DEFAULT_MODEL)});
    if settings.as_object().is_some_and(|s| !s.is_empty()) {
        body["voice_settings"] = settings;
    }
    let reply: Value = serde_json::from_slice(&request(&format!("/v1/text-to-speech/{voice}/with-timestamps?output_format=pcm_{rate}"), Some(&body))?)
        .context("ElevenLabs reply")?;
    let pcm = decode_base64(reply["audio_base64"].as_str().context("ElevenLabs returned no audio")?)?;
    ensure!(pcm.len() >= 2 && pcm.len().is_multiple_of(2), "ElevenLabs returned incomplete PCM audio");
    let spec = hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let samples: Vec<i16> = pcm.as_chunks::<2>().0.iter().map(|&pair| i16::from_le_bytes(pair)).collect();
    let mut wav = hound::WavWriter::create(out, spec)?;
    for &sample in &samples {
        wav.write_sample(sample)?;
    }
    wav.finalize()?;
    let mut words = words(&reply["alignment"]);
    align_to_onset(&mut words, &samples, rate);
    Ok(words)
}

/// ElevenLabs puts the first word at 0 s even when the take opens with silence; shift every word
/// so the first one starts where the audio first rises above -40 dBFS.
fn align_to_onset(words: &mut [plastic_media::whisper::SpokenWord], samples: &[i16], rate: u32) {
    if rate == 0 || samples.is_empty() || words.is_empty() {
        return;
    }
    let window = (rate / 100).max(1) as usize;
    let Some(onset) = samples.chunks(window).position(|chunk| {
        let power = chunk.iter().map(|&s| (f64::from(s) / 32768.0).powi(2)).sum::<f64>() / chunk.len() as f64;
        power.sqrt() > 0.01
    }) else { return };
    let onset = onset as f64 * window as f64 / f64::from(rate);
    let raw_shift = onset - words[0].start;
    if raw_shift > 0.02 {
        let length = samples.len() as f64 / f64::from(rate);
        let margin = (length * 0.5).min(0.01);
        let last_start = words.iter().map(|w| w.start).fold(0.0_f64, f64::max);
        let max_shift = (length - margin - last_start).max(0.0);
        let shift = raw_shift.min(max_shift);
        if shift > 1e-9 {
            for word in words {
                word.start = (word.start + shift).min(length - margin);
                word.end = (word.end + shift).min(length).max(word.start);
            }
        }
    }
}

/// Group ElevenLabs' character alignment into whitespace-separated words.
fn words(alignment: &Value) -> Vec<plastic_media::whisper::SpokenWord> {
    let (Some(chars), Some(starts), Some(ends)) = (
        alignment["characters"].as_array(),
        alignment["character_start_times_seconds"].as_array(),
        alignment["character_end_times_seconds"].as_array(),
    ) else {
        return Vec::new();
    };
    let mut out: Vec<plastic_media::whisper::SpokenWord> = Vec::new();
    let mut open = false;
    for ((ch, st), en) in chars.iter().zip(starts).zip(ends) {
        let (Some(c), Some(start), Some(end)) = (ch.as_str(), st.as_f64(), en.as_f64()) else {
            open = false;
            continue;
        };
        if !start.is_finite() || !end.is_finite() {
            open = false;
            continue;
        }
        let start = start.max(0.0);
        let end = end.max(start);
        if c.trim().is_empty() {
            open = false;
        } else if open && let Some(word) = out.last_mut() {
            word.text.push_str(c);
            word.end = word.end.max(end);
        } else {
            out.push(plastic_media::whisper::SpokenWord { text: c.to_owned(), start, end });
            open = true;
        }
    }
    out
}

fn decode_base64(text: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut pad = 0usize;
    for b in text.bytes().filter(|b| !b.is_ascii_whitespace()) {
        if b == b'=' {
            pad += 1;
            ensure!(pad <= 2, "ElevenLabs audio is not base64");
            continue;
        }
        ensure!(pad == 0, "ElevenLabs audio is not base64");
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => bail!("ElevenLabs audio is not base64"),
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    ensure!(bits != 6, "ElevenLabs audio is not base64");
    if pad > 0 {
        let expected = match bits {
            4 => 2,
            2 => 1,
            _ => bail!("ElevenLabs audio is not base64"),
        };
        ensure!(pad == expected, "ElevenLabs audio is not base64");
    }
    Ok(out)
}

fn query(pairs: &[(&str, Option<&str>)]) -> String {
    pairs.iter()
        .filter_map(|(k, v)| v.filter(|v| !v.trim().is_empty()).map(|v| format!("{k}={}", encode(v.trim()))))
        .collect::<Vec<_>>()
        .join("&")
}

fn encode(value: &str) -> String {
    value.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

fn base_language(lang: &str) -> Option<String> {
    let base = lang.trim().split(['_', '-']).next()?.trim();
    (!base.is_empty()).then(|| base.to_ascii_lowercase())
}

fn mine_voices(mine: &Value, language: Option<&str>) -> Vec<Value> {
    let lang = language.and_then(base_language);
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for v in mine["voices"].as_array().into_iter().flatten() {
        if let Some(lang) = lang.as_deref()
            && v["labels"]["language"].as_str().is_some_and(|have| !have.to_ascii_lowercase().starts_with(lang))
        {
            continue;
        }
        if let Some(id) = v["voice_id"].as_str()
            && !seen.insert(id.to_owned())
        {
            continue;
        }
        found.push(json!({
            "voice_id": v["voice_id"], "name": v["name"], "source": "yours",
            "labels": v["labels"], "description": v["description"], "preview_url": v["preview_url"],
        }));
    }
    found
}

fn merge_voices(mine: &Value, library: &Value, language: Option<&str>, limit: usize) -> Vec<Value> {
    if limit == 0 {
        return Vec::new();
    }
    let mut found = mine_voices(mine, language);
    let mut seen: HashSet<String> = found.iter()
        .filter_map(|v| v["voice_id"].as_str().map(str::to_owned))
        .collect();
    for v in library["voices"].as_array().into_iter().flatten() {
        if found.len() >= limit {
            break;
        }
        if let Some(id) = v["voice_id"].as_str()
            && !seen.insert(id.to_owned())
        {
            continue;
        }
        found.push(json!({
            "voice_id": v["voice_id"], "name": v["name"], "source": "library",
            "labels": {"gender": v["gender"], "age": v["age"], "accent": v["accent"], "language": v["language"], "use_case": v["use_case"], "descriptive": v["descriptive"]},
            "description": v["description"], "preview_url": v["preview_url"],
        }));
    }
    found.truncate(limit);
    found
}

/// Your voices first, then the shared library. Every returned voice_id works with `speak`.
pub fn voices(search: Option<&str>, language: Option<&str>, limit: usize) -> Result<Vec<Value>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let size = limit.clamp(1, 100).to_string();
    let lang = language.and_then(base_language);
    let mine: Value = serde_json::from_slice(&request(&format!("/v2/voices?{}", query(&[("search", search), ("page_size", Some(&size))])), None)?)?;
    let yours = mine_voices(&mine, lang.as_deref());
    if yours.len() >= limit {
        return Ok(yours.into_iter().take(limit).collect());
    }
    let library: Value = serde_json::from_slice(&request(&format!("/v1/shared-voices?{}",
        query(&[("search", search), ("language", lang.as_deref()), ("page_size", Some(&size))])), None)?)?;
    Ok(merge_voices(&mine, &library, lang.as_deref(), limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_ids_and_queries() {
        assert!(is_voice_id("JBFqnCBsd6RMkjVDRZzb"));
        assert!(!is_voice_id("Ayush - Clear"));
        assert_eq!(query(&[("search", Some("indian male")), ("language", None), ("page_size", Some("5"))]), "search=indian%20male&page_size=5");
    }

    #[test]
    fn groups_character_alignment_into_words_and_decodes_audio() {
        let alignment = json!({
            "characters": ["H", "i", ",", " ", "y", "o", "u"],
            "character_start_times_seconds": [0.0, 0.1, 0.2, 0.25, 0.3, 0.4, 0.5],
            "character_end_times_seconds": [0.1, 0.2, 0.25, 0.3, 0.4, 0.5, 0.62],
        });
        let got: Vec<_> = words(&alignment).into_iter().map(|w| (w.text, w.start, w.end)).collect();
        assert_eq!(got, [("Hi,".to_owned(), 0.0, 0.25), ("you".to_owned(), 0.3, 0.62)]);
        assert_eq!(decode_base64("AAEC/w==").unwrap(), [0, 1, 2, 255]);
        assert_eq!(crate::mcp::base64(&decode_base64("aGVsbG8gd29ybGQ=").unwrap()), "aGVsbG8gd29ybGQ=");
    }

    #[test]
    fn decode_base64_rejects_malformed_padding_and_accepts_variants() {
        assert!(decode_base64("A").is_err());
        assert!(decode_base64("AA=A").is_err());
        assert!(decode_base64("A===").is_err());
        assert!(decode_base64("==").is_err());
        assert!(decode_base64("AAAA=").is_err());
        assert_eq!(decode_base64("AAEC_w==").unwrap(), [0, 1, 2, 255]);
        assert_eq!(decode_base64("AAEC_w").unwrap(), [0, 1, 2, 255]);
        assert_eq!(decode_base64("AA\nEC\t/w==").unwrap(), [0, 1, 2, 255]);
    }

    #[test]
    fn words_handles_nulls_without_index_drift_and_clamps_non_monotonic_ends() {
        let with_null_char = json!({
            "characters": ["H", null, "y", "o"],
            "character_start_times_seconds": [0.0, 0.1, 0.3, 0.4],
            "character_end_times_seconds": [0.1, 0.2, 0.4, 0.5],
        });
        let got: Vec<_> = words(&with_null_char).into_iter().map(|w| (w.text, w.start, w.end)).collect();
        assert_eq!(got, [("H".to_owned(), 0.0, 0.1), ("yo".to_owned(), 0.3, 0.5)]);

        let with_null_time = json!({
            "characters": ["H", "i", " ", "y", "o"],
            "character_start_times_seconds": [0.0, null, 0.2, 0.3, 0.4],
            "character_end_times_seconds": [0.1, 0.2, 0.3, 0.4, 0.5],
        });
        let got: Vec<_> = words(&with_null_time).into_iter().map(|w| (w.text, w.start, w.end)).collect();
        assert_eq!(got, [("H".to_owned(), 0.0, 0.1), ("yo".to_owned(), 0.3, 0.5)]);

        let non_monotonic = json!({
            "characters": ["a", "b", " ", "c"],
            "character_start_times_seconds": [0.5, 0.6, 0.7, 0.9],
            "character_end_times_seconds": [0.7, 0.4, 0.8, 0.85],
        });
        let got: Vec<_> = words(&non_monotonic).into_iter().map(|w| (w.text, w.start, w.end)).collect();
        assert_eq!(got, [("ab".to_owned(), 0.5, 0.7), ("c".to_owned(), 0.9, 0.9)]);
    }

    #[test]
    fn retries_only_transient_failures() {
        assert!(is_transient_http(429));
        assert!(is_transient_http(503));
        assert!(!is_transient_http(401));
        assert!(!is_transient_http(422));
        assert!(is_transient_curl(Some(92), "curl: (92) HTTP/2 stream 1 was not closed cleanly"));
        assert!(is_transient_curl(Some(56), "recv failure"));
        assert!(!is_transient_curl(Some(60), "SSL certificate problem"));
        assert!(!is_transient_curl(Some(6), "Could not resolve host"));
    }

    #[test]
    fn shifts_words_to_the_first_audible_sound() {
        let rate = 1000;
        let mut samples = vec![0i16; 80];
        samples.extend(std::iter::repeat_n(8000i16, 200));
        let mut words = vec![
            plastic_media::whisper::SpokenWord { text: "Hi".into(), start: 0.0, end: 0.1 },
            plastic_media::whisper::SpokenWord { text: "there".into(), start: 0.12, end: 0.25 },
        ];
        align_to_onset(&mut words, &samples, rate);
        assert!((words[0].start - 0.08).abs() < 1e-9 && (words[1].end - 0.28).abs() < 1e-9, "{words:?}");
        let before = words.clone();
        align_to_onset(&mut words, &samples, rate);
        assert_eq!(words, before);
    }

    #[test]
    fn align_to_onset_preserves_trailing_words_and_handles_empty_audio() {
        let rate = 1000;
        let mut samples = vec![0i16; 80];
        samples.extend(std::iter::repeat_n(8000i16, 200));
        let length = samples.len() as f64 / f64::from(rate);
        let mut words = vec![
            plastic_media::whisper::SpokenWord { text: "Hi".into(), start: 0.0, end: 0.1 },
            plastic_media::whisper::SpokenWord { text: "end".into(), start: 0.25, end: 0.28 },
        ];
        align_to_onset(&mut words, &samples, rate);
        for word in &words {
            assert!(word.start < length, "word collapsed at end: {word:?}");
            assert!(word.start <= word.end && word.end <= length, "{word:?}");
        }
        assert!((words[1].start - 0.27).abs() < 1e-9, "{words:?}");
        let before = words.clone();
        align_to_onset(&mut words, &samples, rate);
        assert_eq!(words, before);

        align_to_onset(&mut words, &samples, 0);
        align_to_onset(&mut words, &[], rate);
        assert_eq!(words, before);
    }

    #[test]
    fn rejects_out_of_range_settings_before_any_request() {
        let dir = crate::TempDir::new().unwrap();
        let options = Options { speed: Some(2.0), ..Default::default() };
        let error = speak("hi", Some("JBFqnCBsd6RMkjVDRZzb"), &options, 48000, &dir.0.join("x.wav")).unwrap_err();
        assert!(error.to_string().contains("speed must be between"), "{error}");
        let error = speak("hi", Some("George"), &options, 48000, &dir.0.join("y.wav")).unwrap_err();
        assert!(error.to_string().contains("speed must be between"), "{error}");
    }

    #[test]
    fn pick_voice_and_resolve_validate_and_match_precisely() {
        let found = vec![
            json!({"voice_id": "sub1", "name": "George Smooth"}),
            json!({"voice_id": "exact1", "name": "George"}),
            json!({"voice_id": "other1", "name": "Rachel"}),
        ];
        assert_eq!(pick_voice(&found, "  george  ").as_deref(), Some("exact1"));
        assert_eq!(pick_voice(&found, "Smooth").as_deref(), Some("sub1"));
        assert_eq!(pick_voice(&found, "Unrelated"), None);
        assert!(resolve("").unwrap_err().to_string().contains("must not be empty"));
        assert!(resolve("   ").unwrap_err().to_string().contains("must not be empty"));
        assert_eq!(resolve("  JBFqnCBsd6RMkjVDRZzb  ").unwrap(), "JBFqnCBsd6RMkjVDRZzb");
    }

    #[test]
    fn base_language_and_merge_voices_normalize_and_deduplicate() {
        assert_eq!(base_language("en_GB").as_deref(), Some("en"));
        assert_eq!(base_language("EN-us").as_deref(), Some("en"));
        assert_eq!(base_language("  "), None);
        assert!(voices(None, None, 0).unwrap().is_empty());

        let mine = json!({
            "voices": [
                {"voice_id": "v1", "name": "Mine EN", "labels": {"language": "EN-gb"}},
                {"voice_id": "v2", "name": "Mine FR", "labels": {"language": "fr"}},
            ]
        });
        let library = json!({
            "voices": [
                {"voice_id": "v1", "name": "Mine EN Dup", "language": "en"},
                {"voice_id": "v3", "name": "Lib EN", "language": "en"},
            ]
        });
        let merged = merge_voices(&mine, &library, Some("en_GB"), 10);
        let ids: Vec<_> = merged.iter().map(|v| (v["voice_id"].as_str().unwrap(), v["source"].as_str().unwrap())).collect();
        assert_eq!(ids, [("v1", "yours"), ("v3", "library")]);
    }
}

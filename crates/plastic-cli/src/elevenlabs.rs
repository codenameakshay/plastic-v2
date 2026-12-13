//! ElevenLabs narration for `plastic voice --engine elevenlabs` and its voice search.
//! The key comes from ELEVENLABS_API_KEY or the login Keychain item `elevenlabs-api-key`.
//! curl reads the key header from stdin so it never shows up in a process listing.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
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

fn request(path: &str, body: Option<&Value>) -> Result<Vec<u8>> {
    let key = key()?;
    ensure!(!key.contains(['\r', '\n']), "ElevenLabs key must be one line");
    let mut cmd = Command::new("curl");
    cmd.args(["-q", "-sS", "--globoff", "--proto", "=https", "--max-time", "180", "--retry", "2", "-H", "@-",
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
    ensure!(out.status.success(), "ElevenLabs request failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    let split = out.stdout.iter().rposition(|b| *b == b'\n').context("ElevenLabs reply had no status")?;
    let code = String::from_utf8_lossy(&out.stdout[split + 1..]).trim().to_owned();
    let bytes = out.stdout[..split].to_vec();
    if !code.starts_with('2') {
        let detail = serde_json::from_slice::<Value>(&bytes).ok()
            .and_then(|v| v["detail"]["message"].as_str().or(v["detail"].as_str()).map(str::to_owned))
            .unwrap_or_else(|| String::from_utf8_lossy(&bytes).chars().take(300).collect());
        bail!("ElevenLabs returned HTTP {code}: {detail}");
    }
    Ok(bytes)
}

fn is_voice_id(voice: &str) -> bool {
    voice.len() == 20 && voice.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A voice id, or the first of your voices, then the shared library, whose name contains `voice`.
fn resolve(voice: &str) -> Result<String> {
    if is_voice_id(voice) {
        return Ok(voice.to_owned());
    }
    let found = voices(Some(voice), None, 50)?;
    let wanted = voice.to_lowercase();
    found.iter()
        .find(|v| v["name"].as_str().is_some_and(|n| n.to_lowercase().contains(&wanted)))
        .or(found.first())
        .and_then(|v| v["voice_id"].as_str())
        .map(str::to_owned)
        .with_context(|| format!("No ElevenLabs voice matches {voice:?}; list them with `plastic voices --engine elevenlabs`"))
}

/// Write `text` spoken by `voice` to a mono 16-bit WAV at the closest supported rate.
pub fn speak(text: &str, voice: Option<&str>, options: &Options, sample_rate: u32, out: &Path) -> Result<()> {
    // George, an ElevenLabs default voice every account has.
    let voice = resolve(voice.unwrap_or("JBFqnCBsd6RMkjVDRZzb"))?;
    let rate = RATES.iter().copied().min_by_key(|r| r.abs_diff(sample_rate)).unwrap_or(48000);
    let mut settings = json!({});
    for (name, value, range) in [("speed", options.speed, 0.7..=1.2), ("stability", options.stability, 0.0..=1.0), ("style", options.style, 0.0..=1.0)] {
        if let Some(value) = value {
            ensure!(range.contains(&value), "{name} must be between {} and {}", range.start(), range.end());
            settings[name] = json!(value);
        }
    }
    let mut body = json!({"text": text, "model_id": options.model.as_deref().unwrap_or(DEFAULT_MODEL)});
    if settings.as_object().is_some_and(|s| !s.is_empty()) {
        body["voice_settings"] = settings;
    }
    let pcm = request(&format!("/v1/text-to-speech/{voice}?output_format=pcm_{rate}"), Some(&body))?;
    ensure!(pcm.len() >= 2, "ElevenLabs returned no audio");
    let spec = hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut wav = hound::WavWriter::create(out, spec)?;
    for pair in pcm.chunks_exact(2) {
        wav.write_sample(i16::from_le_bytes([pair[0], pair[1]]))?;
    }
    wav.finalize()?;
    Ok(())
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

/// Your voices first, then the shared library. Every returned voice_id works with `speak`.
pub fn voices(search: Option<&str>, language: Option<&str>, limit: usize) -> Result<Vec<Value>> {
    let size = limit.clamp(1, 100).to_string();
    let mine: Value = serde_json::from_slice(&request(&format!("/v2/voices?{}", query(&[("search", search), ("page_size", Some(&size))])), None)?)?;
    let library: Value = serde_json::from_slice(&request(&format!("/v1/shared-voices?{}",
        query(&[("search", search), ("language", language), ("page_size", Some(&size))])), None)?)?;
    let mut found: Vec<Value> = mine["voices"].as_array().into_iter().flatten()
        .filter(|v| language.is_none_or(|l| v["labels"]["language"].as_str().is_none_or(|have| have.starts_with(l))))
        .map(|v| json!({
            "voice_id": v["voice_id"], "name": v["name"], "source": "yours",
            "labels": v["labels"], "description": v["description"], "preview_url": v["preview_url"],
        }))
        .collect();
    found.extend(library["voices"].as_array().into_iter().flatten().map(|v| json!({
        "voice_id": v["voice_id"], "name": v["name"], "source": "library",
        "labels": {"gender": v["gender"], "age": v["age"], "accent": v["accent"], "language": v["language"], "use_case": v["use_case"], "descriptive": v["descriptive"]},
        "description": v["description"], "preview_url": v["preview_url"],
    })));
    found.truncate(limit);
    Ok(found)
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
    fn rejects_out_of_range_settings_before_any_request() {
        let dir = crate::TempDir::new().unwrap();
        let options = Options { speed: Some(2.0), ..Default::default() };
        let error = speak("hi", Some("JBFqnCBsd6RMkjVDRZzb"), &options, 48000, &dir.0.join("x.wav")).unwrap_err();
        assert!(error.to_string().contains("speed must be between"), "{error}");
    }
}

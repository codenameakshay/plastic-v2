//! Transcription, captions, the transcript and clean-up of sound.
use super::*;
use axum::{
    extract::Path as AxumPath,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use plastic_core::model::{
    CaptionPosition, CaptionSegment, CaptionStyle, Content, Item, MediaKind, TrackKind, Word,
};
use plastic_core::time::Time;
use plastic_media::{separate, whisper};
use plastic_render::caption::{CaptionInput, CaptionPainter, NEW_CAPTION_PRESET, preset_ids};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Cursor;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "sound.rs"]
mod sound;
#[path = "speech.rs"]
mod speech;

/// What each open project's renderer said about the people behind its captions. The player fills it.
pub(super) static SUBJECTS: Mutex<BTreeMap<String, caption_layer::SubjectReports>> = Mutex::new(BTreeMap::new());

const CAPTION_CHANGED: &str = "This caption changed in the meantime. Look at it again, then repeat your edit.";
/// What Whisper can be told to listen for. The phone names them in its own language.
const LANGUAGES: &[&str] = &[
    "en", "zh", "de", "es", "ru", "ko", "fr", "ja", "pt", "tr", "pl", "ca", "nl", "ar", "sv", "it", "id", "hi", "fi", "vi",
    "he", "uk", "el", "ms", "cs", "ro", "da", "hu", "ta", "no", "th", "ur", "hr", "bg", "lt", "la", "mi", "ml", "cy", "sk",
    "te", "fa", "lv", "bn", "sr", "az", "sl", "kn", "et", "mk", "br", "eu", "is", "hy", "ne", "mn", "bs", "kk", "sq", "sw",
    "gl", "mr", "pa", "si", "km", "sn", "yo", "so", "af", "oc", "ka", "be", "tg", "sd", "gu", "am", "yi", "lo", "uz", "fo",
    "ht", "ps", "tk", "nn", "mt", "sa", "lb", "my", "bo", "tl", "mg", "as", "tt", "haw", "ln", "ha", "ba", "jw", "su", "yue",
];
const MOST_WORDS: i64 = 20;

/// A number the phone may set. It draws its slider from this, so both sides keep one range and one default.
struct Limit {
    id: &'static str,
    label: &'static str,
    unit: &'static str,
    min: f64,
    max: f64,
    default: f64,
    step: f64,
}

const fn limit(id: &'static str, label: &'static str, unit: &'static str, min: f64, max: f64, default: f64, step: f64) -> Limit {
    Limit { id, label, unit, min, max, default, step }
}

const LIMITS: &[Limit] = &[
    limit("silence_db", "Silence threshold", "dB", -70., 0., -38., 1.),
    limit("min_silence", "Minimum silence", "s", 0.05, 10., 0.35, 0.05),
    limit("pad", "Padding around speech", "s", 0., 2., 0.1, 0.02),
    limit("clip_min_silence", "Minimum silence", "s", 0.05, 10., 0.4, 0.05),
    limit("clip_pad_ms", "Padding", "ms", 0., 1000., 100., 10.),
    limit("ceiling", "Peak ceiling", "dBTP", -20., 0., -1., 0.5),
    limit("target", "Target loudness", "LUFS", -36., -6., -14., 0.5),
    limit("duck_amount", "Duck by", "dB", -40., 0., -12., 1.),
    limit("duck_threshold", "Speech threshold", "dB", -70., 0., -35., 1.),
    limit("duck_attack", "Attack", "s", 0., 2., 0.15, 0.05),
    limit("duck_release", "Release", "s", 0., 5., 0.4, 0.05),
    limit("pulse", "Pulse amount", "%", 0.01, 2., 0.1, 0.01),
    limit("beat_every", "Every how many beats", "", 1., 64., 1., 1.),
    limit("volume", "Volume", "%", 0., 200., 100., 1.),
];

struct CleanupPreset {
    id: &'static str,
    label: &'static str,
    description: &'static str,
    silence_db: f64,
    min_silence: f64,
    pad: f64,
}

/// Plain clean-up strengths; Normal matches today's `LIMITS` defaults.
const CLEANUP_PRESETS: &[CleanupPreset] = &[
    CleanupPreset {
        id: "gentle",
        label: "Gentle",
        description: "Keeps natural breaths and only trims long pauses.",
        silence_db: -44.,
        min_silence: 0.6,
        pad: 0.16,
    },
    CleanupPreset {
        id: "normal",
        label: "Normal",
        description: "Balanced pacing for most talking videos.",
        silence_db: -38.,
        min_silence: 0.35,
        pad: 0.1,
    },
    CleanupPreset {
        id: "tight",
        label: "Tight",
        description: "Cuts shorter pauses closer to each word.",
        silence_db: -32.,
        min_silence: 0.2,
        pad: 0.06,
    },
];

/// A number from the phone, or its default, inside its range.
fn number(params: &Value, key: &str, id: &str) -> Result<f64> {
    let limit = LIMITS.iter().find(|limit| limit.id == id).context("unknown limit")?;
    let label = if limit.unit.is_empty() { limit.label.to_owned() } else { format!("{} ({})", limit.label, limit.unit) };
    validate_range(params[key].as_f64().unwrap_or(limit.default), limit.min, limit.max, &label)
}

const DEFAULT_FILLERS: &[&str] = &[
    "uh", "um", "basically", "actually", "okay", "yeah", "you know", "I would say", "like", "right",
];
const SAMPLE_W: u32 = 360;
const SAMPLE_H: u32 = 140;
const SAMPLE_TEXT: &str = "Every word pops";

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new().route("/v1/captions/presets/{preset}", get(preset_sample))
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        // Captions & transcription
        "captions.status" => captions_status(remote, params),
        "captions.list" => captions_list(remote, params),
        "captions.find_preview" => find_preview(remote, params),
        "captions.text_draft" => caption_text_draft(remote, params),
        "captions.matte" => matte_status(remote, params),
        "captions.failure" => failure_kind(params),
        "captions.transcribe" => transcribe(remote, params),
        "captions.download_model" => download_model(remote, params),
        "edit.captions.preset" => edit_preset(remote, params),
        "edit.captions.preset_step" => edit_preset_step(remote, params),
        "edit.captions.preset_undo" => edit_preset_undo(remote, params),
        "edit.captions.preset_only" => edit_preset_only(remote, params),
        "edit.captions.position" => edit_position(remote, params),
        "edit.captions.words_per_line" => edit_words_per_line(remote, params),
        "edit.captions.style_all" => edit_style_all(remote, params),
        "edit.captions.reset" => edit_reset(remote, params),
        "edit.captions.layer" => edit_layer(remote, params),
        "edit.captions.color" => edit_caption_color(remote, params),
        "edit.captions.text" => edit_caption_text(remote, params),
        "edit.captions.word" => edit_word(remote, params),
        "edit.captions.split" => edit_caption_split(remote, params),
        "edit.captions.merge" => edit_caption_merge(remote, params),
        "edit.captions.find_replace" => edit_find_replace(remote, params),

        // Transcript
        "transcript.find" => speech::find(remote, params),
        "transcript.recordings" => speech::recordings(remote, params),
        "transcript.recording" => speech::recording(remote, params),
        "transcript.export" => transcript_export(remote, params),
        "edit.transcript.remove_range" => edit_remove_range(remote, params),
        "edit.transcript.cut_pauses" => edit_cut_pauses(remote, params),
        "transcript.cleanup_preview" => cleanup_job(remote, params, true),
        "transcript.cleanup_apply" => cleanup_job(remote, params, false),
        "transcript.snap_joins" => snap_joins_job(remote, params),

        // Sound
        "edit.sound.mute" => edit_sound_mute(remote, params),
        "edit.sound.detach" => edit_sound_detach(remote, params),
        "edit.sound.mute_track" => edit_track_flag(remote, params, false),
        "edit.sound.solo_track" => edit_track_flag(remote, params, true),
        "sound.clean_voice" => audio_process_job(remote, params, w2_audio_menu::AudioAction::Clean),
        "sound.remove_music" => audio_process_job(remote, params, w2_audio_menu::AudioAction::RemoveMusic),
        "sound.split_vocals" => audio_process_job(remote, params, w2_audio_menu::AudioAction::SplitVocals),
        "sound.separation_setup" => separation_setup_job(remote),
        "sound.compress" => compress_job(remote, params),
        "sound.remove_silences" => remove_silences_job(remote, params),
        "sound.loudness" => loudness_job(remote, params),
        "sound.normalize" => normalize_job(remote, params),
        "sound.duck_track" => duck_track_job(remote, params),
        "sound.beats" => beats_job(remote, params),
        "sound.sources" => sound::sources(remote, params),
        "sound.sync" => sound::sync_job(remote, params),
        "sound.repair" => sound::repair_job(remote, params),
        "sound.automation" => sound::automation(remote, params),
        "edit.sound.automation" => sound::edit_automation(remote, params),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Preset sample images
// ---------------------------------------------------------------------------

fn sample_cache() -> &'static Mutex<HashMap<String, Vec<u8>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

async fn preset_sample(AxumPath(preset): AxumPath<String>) -> Response {
    if !preset_ids().contains(&preset.as_str()) {
        return (StatusCode::NOT_FOUND, "Unknown caption preset").into_response();
    }
    if let Some(bytes) = lock(sample_cache()).get(&preset).cloned() {
        return (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            bytes,
        )
            .into_response();
    }
    let key = preset.clone();
    let rendered = tokio::task::spawn_blocking(move || render_preset_sample(&key)).await;
    match rendered {
        Ok(Ok(bytes)) => {
            lock(sample_cache()).insert(preset, bytes.clone());
            (
                [
                    (header::CONTENT_TYPE, "image/jpeg"),
                    (header::CACHE_CONTROL, "public, max-age=86400"),
                ],
                bytes,
            )
                .into_response()
        }
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "Could not render preset sample").into_response(),
    }
}

fn render_preset_sample(preset_id: &str) -> Result<Vec<u8>> {
    // Dark subtle studio backdrop so light, dark, outlined and boxed presets all read clearly.
    let mut canvas = vec![0u8; (SAMPLE_W * SAMPLE_H * 4) as usize];
    for y in 0..SAMPLE_H {
        let fy = y as f32 / SAMPLE_H as f32;
        for x in 0..SAMPLE_W {
            let fx = x as f32 / SAMPLE_W as f32;
            let glow = (1.0 - ((fx - 0.5).powi(2) * 3.2 + (fy - 0.52).powi(2) * 4.0)).clamp(0.0, 1.0);
            let r = (20.0 + 18.0 * fy + 16.0 * glow).round() as u8;
            let g = (22.0 + 18.0 * fy + 20.0 * glow).round() as u8;
            let b = (28.0 + 22.0 * fy + 28.0 * glow).round() as u8;
            let i = ((y * SAMPLE_W + x) * 4) as usize;
            canvas[i] = r;
            canvas[i + 1] = g;
            canvas[i + 2] = b;
            canvas[i + 3] = 255;
        }
    }

    let words = vec![
        Word { text: "Every".into(), start: Time::from_millis(0), end: Time::from_millis(380) },
        Word { text: "word".into(), start: Time::from_millis(380), end: Time::from_millis(760) },
        Word { text: "pops".into(), start: Time::from_millis(760), end: Time::from_millis(1200) },
    ];
    let style = CaptionStyle {
        preset: preset_id.to_owned(),
        position: Some(CaptionPosition::Center),
        transform: None,
        opacity: 1.0,
        segments: Vec::new(),
        highlight: "#FFD54F".into(),
        overrides: Default::default(),
    };
    let input = CaptionInput {
        text: SAMPLE_TEXT,
        words: &words,
        style: &style,
        since_start: Time::from_millis(560),
        project_height: 720,
    };
    let mut painter = CaptionPainter::new();
    let (rw, rh) = (960u32, 540u32);
    if let Some(frame) = painter.paint(&input, rw, rh) {
        let src = &frame.raster;
        if src.width > 0 && src.height > 0 {
            let max_w = SAMPLE_W as f32 * 0.88;
            let max_h = SAMPLE_H as f32 * 0.72;
            let fit = (max_w / src.width as f32).min(max_h / src.height as f32).min(1.0);
            let dst_w = ((src.width as f32 * fit).round() as u32).max(1);
            let dst_h = ((src.height as f32 * fit).round() as u32).max(1);
            let ox = (SAMPLE_W.saturating_sub(dst_w)) / 2;
            let oy = (SAMPLE_H.saturating_sub(dst_h)) / 2;
            let opacity = frame.opacity.clamp(0.0, 1.0);
            for dy in 0..dst_h {
                let sy = ((dy as f32 / dst_h as f32) * src.height as f32).min((src.height - 1) as f32) as u32;
                for dx in 0..dst_w {
                    let sx = ((dx as f32 / dst_w as f32) * src.width as f32).min((src.width - 1) as f32) as u32;
                    let si = ((sy * src.width + sx) * 4) as usize;
                    let sa = (src.rgba[si + 3] as f32 / 255.0) * opacity;
                    if sa <= 0.001 { continue; }
                    let di = (((oy + dy) * SAMPLE_W + (ox + dx)) * 4) as usize;
                    for c in 0..3 {
                        let out = src.rgba[si + c] as f32 * sa + canvas[di + c] as f32 * (1.0 - sa);
                        canvas[di + c] = out.clamp(0.0, 255.0).round() as u8;
                    }
                }
            }
        }
    }

    let img = image::RgbaImage::from_raw(SAMPLE_W, SAMPLE_H, canvas)
        .context("build preset preview image")?;
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let mut out = Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&rgb)
        .context("encode preset preview JPEG")?;
    Ok(out.into_inner())
}

// ---------------------------------------------------------------------------
// Validation & pure helpers
// ---------------------------------------------------------------------------

fn preset_label(id: &str) -> String {
    let base = id.strip_suffix("-v2").unwrap_or(id);
    let mut chars = base.replace('-', " ");
    if let Some(first) = chars.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    if id.ends_with("-v2") {
        format!("{chars} v2")
    } else {
        chars
    }
}

fn validate_preset(id: &str) -> Result<&str> {
    preset_ids()
        .into_iter()
        .find(|candidate| *candidate == id)
        .with_context(|| format!("Unknown caption preset \"{id}\"."))
}

fn validate_language(raw: &str) -> Result<String> {
    let lang = raw.trim();
    if lang.is_empty() || lang.eq_ignore_ascii_case("auto") {
        return Ok("auto".into());
    }
    let lang = lang.to_ascii_lowercase();
    anyhow::ensure!(LANGUAGES.contains(&lang.as_str()), "Choose a language from the list.");
    Ok(lang)
}

fn validate_words_per_line(n: i64) -> Result<usize> {
    anyhow::ensure!((1..=MOST_WORDS).contains(&n), "Words per line must be between 1 and {MOST_WORDS}.");
    Ok(n as usize)
}

fn validate_range(value: f64, min: f64, max: f64, label: &str) -> Result<f64> {
    anyhow::ensure!(
        value.is_finite() && (min..=max).contains(&value),
        "{label} must be between {min} and {max}."
    );
    Ok(value)
}

/// An ID that goes on a command line as it is.
fn plain_id(id: &str) -> Result<()> {
    anyhow::ensure!(!id.starts_with('-'), "Invalid ID.");
    Ok(())
}

fn string_list(params: &Value, key: &str) -> Result<Vec<String>> {
    let arr = params[key]
        .as_array()
        .with_context(|| format!("{key} must be a list of IDs."))?;
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let id = entry.as_str().filter(|s| !s.is_empty()).context("Each ID must be a non-empty string.")?;
        out.push(id.to_owned());
    }
    Ok(out)
}

fn has_video_below(project: &Project, track_index: usize, item: &Item) -> bool {
    caption_layer::underlays(project, track_index, item).next().is_some()
}

fn caption_entry(project: &Project, track_index: usize, item: &Item) -> Option<Value> {
    let Content::Caption { text, words, style } = &item.content else {
        return None;
    };
    let track = &project.tracks[track_index];
    let fps = project.canvas.fps;
    let position = match style.position {
        None => "auto",
        Some(CaptionPosition::Top) => "top",
        Some(CaptionPosition::Center) => "center",
        Some(CaptionPosition::Bottom) => "bottom",
    };
    let words_per_line = style.segments.first().map_or(words.len().max(1), |s| s.words.len().max(1));
    let background_color = style.overrides.background_color.as_ref().map(|color| {
        if color.len() == 7 && let Some(opacity) = style.overrides.background_opacity.filter(|a| *a < 1.0) {
            format!("{color}{:02X}", (opacity.clamp(0.0, 1.0) * 255.0).round() as u8)
        } else {
            color.clone()
        }
    });
    Some(json!({
        "id": item.id,
        "track": track.id,
        "track_name": track.name,
        "locked": track.locked,
        "start": item.start.0,
        "end": item.end.0,
        "start_frame": item.start.frame_ceil(fps),
        "end_frame": item.end.frame_ceil(fps),
        "text": text,
        "words": words,
        "style": {
            "preset": style.preset,
            "position": position,
            "highlight": style.highlight,
            "text_color": style.overrides.text_color,
            "background_color": background_color,
            "opacity": style.opacity,
        },
        "words_per_line": words_per_line,
        "behind_subject": item.behind_subject(),
        "has_video_below": has_video_below(project, track_index, item),
    }))
}

fn sorted_captions(project: &Project) -> Vec<(usize, &Item)> {
    let mut out: Vec<_> = project
        .tracks
        .iter()
        .enumerate()
        .flat_map(|(ti, track)| {
            track.items.iter().filter_map(move |item| {
                matches!(item.content, Content::Caption { .. }).then_some((ti, item))
            })
        })
        .collect();
    out.sort_by_key(|(_, item)| (item.start, item.id.as_str()));
    out
}

fn parse_position(raw: &str, current: Option<CaptionPosition>) -> Result<Option<CaptionPosition>> {
    Ok(match raw {
        "auto" => None,
        "top" => Some(CaptionPosition::Top),
        "center" => Some(CaptionPosition::Center),
        "bottom" => Some(CaptionPosition::Bottom),
        "cycle" => Some(match current {
            Some(CaptionPosition::Top) => CaptionPosition::Center,
            Some(CaptionPosition::Center) => CaptionPosition::Bottom,
            _ => CaptionPosition::Top,
        }),
        other => anyhow::bail!("Unknown caption position \"{other}\". Choose auto, top, center or bottom."),
    })
}

fn unused_item_id(project: &Project, base: &str) -> String {
    let existing: BTreeSet<&str> = project
        .tracks
        .iter()
        .flat_map(|t| t.items.iter().map(|i| i.id.as_str()))
        .collect();
    if !existing.contains(base) {
        return base.to_owned();
    }
    for n in 2.. {
        let candidate = format!("{base}-{n}");
        if !existing.contains(candidate.as_str()) {
            return candidate;
        }
    }
    unreachable!()
}

fn segments_for(words: &[Word], per_line: usize) -> Vec<CaptionSegment> {
    if words.is_empty() {
        return Vec::new();
    }
    let count = per_line.clamp(1, 20);
    // Speech recognition can give a word no length. A line of only such words would never show, so it joins the next
    // line, and the last one joins the line before it.
    let lasts = |line: &[Word]| line[line.len() - 1].end > line[0].start;
    let mut lines: Vec<Vec<Word>> = Vec::new();
    for chunk in words.chunks(count) {
        match lines.last_mut() {
            Some(line) if !lasts(line) => line.extend_from_slice(chunk),
            _ => lines.push(chunk.to_vec()),
        }
    }
    if lines.len() > 1 && let Some(line) = lines.pop_if(|line| !lasts(line)) {
        lines.last_mut().expect("the line before").extend(line);
    }
    lines
        .into_iter()
        .map(|line| CaptionSegment {
            text: line.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
            start: line[0].start,
            end: line[line.len() - 1].end,
            words: line,
        })
        .collect()
}

fn split_caption_item(project: &Project, item_id: &str, word_index: Option<usize>, at: Option<i64>) -> Result<(Project, String)> {
    let (row, idx) = ops::find(project, item_id).context("That caption is no longer on the timeline.")?;
    anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
    let original = &project.tracks[row].items[idx];
    let Content::Caption { text, words, style } = &original.content else {
        anyhow::bail!("Select a caption to split.");
    };
    let len = Time(original.end.0.checked_sub(original.start.0).context("Caption timing overflow.")?);
    let working_words = if words.is_empty() {
        panels::evenly_spaced_words(text, len)?
    } else {
        words.clone()
    };
    anyhow::ensure!(working_words.len() >= 2, "This caption needs at least two words to split.");

    let split_idx = if let Some(wi) = word_index {
        anyhow::ensure!(wi > 0 && wi < working_words.len(), "Choose a word after the first word to split there.");
        wi
    } else if let Some(at_flicks) = at {
        let local = at_flicks - original.start.0;
        anyhow::ensure!(local > 0 && local < len.0, "Move the playhead inside the caption to split it.");
        let found = working_words.iter().position(|w| w.start.0 >= local);
        found.unwrap_or(working_words.len() / 2).clamp(1, working_words.len() - 1)
    } else {
        working_words.len() / 2
    };

    let cut_local = working_words[split_idx].start;
    let cut_time = Time(original.start.0 + cut_local.0);
    anyhow::ensure!(cut_time > original.start && cut_time < original.end, "Cannot split at the very edge of the caption.");

    let per_line = style.segments.first().map_or(working_words.len().max(1), |s| s.words.len().max(1));
    let left_words: Vec<Word> = working_words[..split_idx]
        .iter()
        .map(|w| Word {
            text: w.text.clone(),
            start: w.start.min(cut_local),
            end: w.end.min(cut_local),
        })
        .collect();
    let right_len = Time(original.end.0 - cut_time.0);
    let right_words: Vec<Word> = working_words[split_idx..]
        .iter()
        .map(|w| Word {
            text: w.text.clone(),
            start: Time((w.start.0 - cut_local.0).max(0)),
            end: Time((w.end.0 - cut_local.0).clamp(1, right_len.0)),
        })
        .collect();

    let mut left = original.clone();
    left.end = cut_time;
    left.content = Content::Caption {
        text: left_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
        words: left_words.clone(),
        style: CaptionStyle {
            segments: if style.segments.is_empty() { Vec::new() } else { segments_for(&left_words, per_line) },
            ..style.clone()
        },
    };

    let right_id = unused_item_id(project, &format!("{}-b", original.id));
    let mut right = original.clone();
    right.id = right_id.clone();
    right.start = cut_time;
    right.content = Content::Caption {
        text: right_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
        words: right_words.clone(),
        style: CaptionStyle {
            segments: if style.segments.is_empty() { Vec::new() } else { segments_for(&right_words, per_line) },
            ..style.clone()
        },
    };

    let mut next = project.clone();
    let track_id = next.tracks[row].id.clone();
    ops::apply(&mut next, &Op::Delete { item: item_id.to_owned() })?;
    ops::apply(&mut next, &Op::Insert { track: track_id.clone(), item: Box::new(left) })?;
    ops::apply(&mut next, &Op::Insert { track: track_id, item: Box::new(right) })?;
    Ok((next, right_id))
}

fn merge_caption_items(project: &Project, ids: &[String]) -> Result<(Project, String)> {
    anyhow::ensure!(ids.len() >= 2, "Select at least two captions to merge.");
    let mut unique = BTreeSet::new();
    let mut found = Vec::new();
    for id in ids {
        if !unique.insert(id.as_str()) { continue; }
        let (row, idx) = ops::find(project, id).with_context(|| format!("Caption \"{id}\" is no longer on the timeline."))?;
        anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
        let item = &project.tracks[row].items[idx];
        anyhow::ensure!(matches!(item.content, Content::Caption { .. }), "Only captions can be merged together.");
        found.push((row, item));
    }
    anyhow::ensure!(found.len() >= 2, "Select at least two captions to merge.");
    let row = found[0].0;
    anyhow::ensure!(found.iter().all(|(r, _)| *r == row), "Choose captions on the same track to merge.");
    found.sort_by_key(|(_, item)| (item.start, item.id.as_str()));

    let first = found[0].1;
    let start = found.iter().map(|(_, i)| i.start).min().unwrap();
    let end = found.iter().map(|(_, i)| i.end).max().unwrap();
    let Content::Caption { style: first_style, .. } = &first.content else { unreachable!() };
    let mut combined_words = Vec::new();
    let mut texts = Vec::new();
    let per_line = first_style.segments.first().map_or(6, |s| s.words.len().max(1));
    let mut any_segments = false;

    for (_, item) in &found {
        let Content::Caption { text, words, style } = &item.content else { unreachable!() };
        if !style.segments.is_empty() { any_segments = true; }
        let item_len = Time((item.end.0 - item.start.0).max(0));
        let item_words = if words.is_empty() {
            panels::evenly_spaced_words(text, item_len).unwrap_or_default()
        } else {
            words.clone()
        };
        let offset = item.start.0 - start.0;
        for w in item_words {
            combined_words.push(Word {
                text: w.text,
                start: Time(w.start.0 + offset),
                end: Time(w.end.0 + offset),
            });
        }
        if !text.trim().is_empty() {
            texts.push(text.trim());
        }
    }

    let mut merged = first.clone();
    let kept_id = merged.id.clone();
    merged.start = start;
    merged.end = end;
    merged.content = Content::Caption {
        text: if !combined_words.is_empty() {
            combined_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
        } else {
            texts.join(" ")
        },
        words: combined_words.clone(),
        style: CaptionStyle {
            segments: if any_segments { segments_for(&combined_words, per_line) } else { Vec::new() },
            ..first_style.clone()
        },
    };

    let mut next = project.clone();
    let track_id = next.tracks[row].id.clone();
    for (_, item) in &found {
        ops::apply(&mut next, &Op::Delete { item: item.id.clone() })?;
    }
    ops::apply(&mut next, &Op::Insert { track: track_id, item: Box::new(merged) })?;
    Ok((next, kept_id))
}

fn replace_in_text(text: &str, needle: &str, replacement: &str, case_sensitive: bool, whole_word: bool) -> (String, usize) {
    if needle.is_empty() {
        return (text.to_owned(), 0);
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let pat = if case_sensitive { needle.to_owned() } else { needle.to_lowercase() };
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let chars: Vec<char> = text.chars().collect();
    let pat_chars: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let mut matched_len = 0;
        if i + pat_chars.len() <= chars.len() {
            let slice: String = chars[i..i + pat_chars.len()].iter().collect();
            let folded = if case_sensitive { slice } else { slice.to_lowercase() };
            if folded == pat {
                matched_len = pat_chars.len();
            }
        }
        if matched_len > 0 {
            let before_ok = !whole_word || i == 0 || !is_word(chars[i - 1]);
            let after_ok = !whole_word || i + matched_len >= chars.len() || !is_word(chars[i + matched_len]);
            if before_ok && after_ok {
                out.push_str(replacement);
                count += 1;
                i += matched_len;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, count)
}

fn format_timestamp(secs: f64, sep: char) -> String {
    let ms = (secs.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}{sep}{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

fn export_captions_text(project: &Project, format: &str, max_words: usize) -> Result<(String, usize)> {
    anyhow::ensure!(matches!(format, "srt" | "vtt" | "txt"), "Choose srt, vtt or txt.");
    anyhow::ensure!((1..=20).contains(&max_words), "Words per line must be between 1 and 20.");
    let captions = sorted_captions(project);
    let mut cues: Vec<(f64, f64, String)> = Vec::new();
    for (_, item) in captions {
        let Content::Caption { text, words, .. } = &item.content else { continue };
        if text.trim().is_empty() { continue; }
        let start = item.start.secs();
        let end = item.end.secs().max(start + 0.01);
        if words.is_empty() || words.len() <= max_words {
            cues.push((start, end, text.trim().to_owned()));
        } else {
            for chunk in words.chunks(max_words) {
                let cs = start + chunk[0].start.secs();
                let ce = start + chunk[chunk.len() - 1].end.secs();
                let line = chunk.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
                if !line.trim().is_empty() {
                    cues.push((cs, ce.max(cs + 0.01), line));
                }
            }
        }
    }
    Ok((render_cues(format, &cues)?, cues.len()))
}

/// Start, end and text of each cue, as a subtitle file or plain lines.
fn render_cues(format: &str, cues: &[(f64, f64, String)]) -> Result<String> {
    Ok(match format {
        "srt" => cues
            .iter()
            .enumerate()
            .map(|(n, (s, e, t))| format!("{}\n{} --> {}\n{}\n\n", n + 1, format_timestamp(*s, ','), format_timestamp(*e, ','), t))
            .collect(),
        "vtt" => format!(
            "WEBVTT\n\n{}",
            cues.iter()
                .map(|(s, e, t)| format!("{} --> {}\n{}\n\n", format_timestamp(*s, '.'), format_timestamp(*e, '.'), t))
                .collect::<String>()
        ),
        "txt" => cues.iter().map(|(_, _, t)| format!("{t}\n")).collect(),
        _ => anyhow::bail!("Choose srt, vtt or txt."),
    })
}

// ---------------------------------------------------------------------------
// Captions handlers
// ---------------------------------------------------------------------------

fn captions_status(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let has_media = !project.media.is_empty();
    let has_audio_media = project.media.values().any(|m| {
        matches!(m.kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. })
    });
    let has_captions = project.tracks.iter().any(|t| {
        t.items.iter().any(|i| matches!(i.content, Content::Caption { .. }))
    });
    let caption_track_locked = project
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Caption)
        .is_some_and(|t| t.locked);
    let missing_media: Vec<Value> = project
        .media
        .iter()
        .filter(|(id, _)| project.media_path(&session.dir, id).is_none_or(|p| !p.is_file()))
        .map(|(id, m)| json!({"id": id, "name": m.name}))
        .collect();
    let presets: Vec<Value> = preset_ids()
        .into_iter()
        .map(|id| {
            json!({
                "id": id,
                "label": preset_label(id),
                "is_subject": panels::caption_presets::subject_preset(id),
                "preview_url": format!("/v1/captions/presets/{id}"),
            })
        })
        .collect();
    Ok(json!({
        "whisper_ready": whisper::model_path().is_file(),
        "whisper_model_size": caption_jobs::WHISPER_MODEL_SIZE,
        "separation_ready": separate::is_ready(),
        "has_media": has_media,
        "has_audio_media": has_audio_media,
        "has_captions": has_captions,
        "caption_track_locked": caption_track_locked,
        "presets": presets,
        "positions": [
            {"id": "auto", "label": "Auto"},
            {"id": "top", "label": "Top"},
            {"id": "center", "label": "Center"},
            {"id": "bottom", "label": "Bottom"},
        ],
        "default_preset": NEW_CAPTION_PRESET,
        "default_words_per_line": 6,
        "max_words_per_line": MOST_WORDS,
        "languages": LANGUAGES,
        "has_transcript": has_source_words(&project, &session.dir),
        "limits": LIMITS.iter().map(|limit| (limit.id.to_owned(), json!({
            "label": limit.label, "unit": limit.unit, "min": limit.min, "max": limit.max, "default": limit.default, "step": limit.step,
        }))).collect::<serde_json::Map<_, _>>(),
        "cleanup_presets": CLEANUP_PRESETS.iter().map(|p| json!({
            "id": p.id, "label": p.label, "description": p.description,
            "silence_db": p.silence_db, "min_silence": p.min_silence, "pad": p.pad,
        })).collect::<Vec<_>>(),
        "repairs": sound::repairs(),
        "default_fillers": DEFAULT_FILLERS,
        "missing_media": missing_media,
    }))
}

/// The window's own test: a transcript without times in the recordings cannot be used again.
fn has_source_words(project: &Project, dir: &std::path::Path) -> bool {
    caption_jobs::d1b_caption_source::source_words(project, dir).is_ok_and(|words| !words.is_empty())
}

fn captions_list(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let query = params["query"].as_str().unwrap_or("");
    let captions: Vec<Value> = sorted_captions(&project)
        .into_iter()
        .filter_map(|(ti, item)| {
            let Content::Caption { text, .. } = &item.content else { return None };
            if !panels::transcript_matches_phrase(text, query) {
                return None;
            }
            caption_entry(&project, ti, item)
        })
        .collect();
    Ok(json!({"captions": captions, "fps": project.canvas.fps}))
}

fn find_preview(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let find = params["find"].as_str().unwrap_or("");
    let case_sensitive = params["case_sensitive"].as_bool().unwrap_or(false);
    let whole_word = params["whole_word"].as_bool().unwrap_or(false);
    if find.is_empty() {
        return Ok(json!({"matches": 0, "captions": 0, "items": []}));
    }
    let mut total = 0usize;
    let mut items = Vec::new();
    for (ti, item) in sorted_captions(&project) {
        let Content::Caption { text, .. } = &item.content else { continue };
        let (_, count) = replace_in_text(text, find, "", case_sensitive, whole_word);
        if count > 0 {
            total += count;
            items.push(json!({
                "id": item.id,
                "count": count,
                "start_frame": item.start.frame_ceil(project.canvas.fps),
                "text": text,
                "locked": project.tracks[ti].locked,
            }));
        }
    }
    Ok(json!({"matches": total, "captions": items.len(), "items": items}))
}

fn transcribe(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let language = validate_language(params["language"].as_str().unwrap_or("auto"))?;
    let words = validate_words_per_line(params["words"].as_i64().unwrap_or(6))?;
    let preset = validate_preset(params["preset"].as_str().unwrap_or(NEW_CAPTION_PRESET))?.to_owned();
    let preserve_existing = params["preserve_existing"].as_bool().unwrap_or(false);
    let force = params["force"].as_bool().unwrap_or(false);
    let media_id = params["media"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let (project, _) = session.project();

    // Words that were heard before need no model.
    let hears = media_id.is_some() || force || language != "auto" || !has_source_words(&project, &session.dir);
    if hears && !whisper::model_path().is_file() {
        anyhow::bail!(
            "Transcription failed: Whisper model not installed. Download the local speech model ({} MB) on your Mac to transcribe.",
            caption_jobs::WHISPER_MODEL_SIZE / 1_000_000
        );
    }

    if let Some(mid) = media_id {
        sound::recording_file(&project, &session.dir, &mid)?;
        let dir = session.dir.clone();
        return jobs::start(remote, "captions", "Transcribing recording", Some(&session), move |handle| {
            handle.progress(None, "Transcribing speech…");
            let mut args: Vec<OsString> = vec![
                "audio".into(), "transcribe".into(), dir.into(), (&mid).into(),
                "--format".into(), "json".into(),
                "--language".into(), language.into(),
            ];
            if force { args.push("--force".into()); }
            let heard = handle.plastic(&args)?;
            Ok(json!({"media": mid, "language": heard["language"], "words": heard["words"].as_array().map_or(0, Vec::len)}))
        });
    }

    let captions = params["captions"].as_bool().unwrap_or(true);
    let caption_track = project.tracks.iter().find(|t| t.kind == TrackKind::Caption);
    // Only captions need to be kept. A new project has an empty track for them.
    let add_track = captions && preserve_existing && caption_track.is_some_and(|t| !t.items.is_empty());
    if captions && !add_track {
        anyhow::ensure!(!caption_track.is_some_and(|t| t.locked), "Unlock the caption track before transcribing.");
    }
    // The saved words were heard in whatever language came first, so a chosen language always listens again.
    let listen = force || language != "auto";

    let dir = session.dir.clone();
    let editing = session.clone();
    let title = if add_track { "Transcribing to new track" } else { "Transcribing speech" };
    jobs::start(remote, "captions", title, Some(&session), move |handle| {
        handle.progress(None, "Preparing audio…");
        let style: Vec<OsString> = if captions {
            vec!["--captions".into(), "--words".into(), words.to_string().into(), "--preset".into(), preset.into()]
        } else { vec![] };
        if add_track {
            let scratch = PreviewCache::new(true)?;
            let staged = scratch.path.join("transcription.plastic");
            let mut snapshot = (*project).clone();
            for media in snapshot.media.values_mut() {
                if !media.path.is_absolute() {
                    media.path = dir.join(&media.path);
                }
            }
            snapshot.save_new(&staged)?;
            let mut args: Vec<OsString> = vec!["transcribe".into(), staged.clone().into(), "--language".into(), language.into()];
            args.extend(style);
            let report = handle.plastic(&args)?;
            let finished = Project::load(&staged)?;
            handle.edit(&editing, "Transcribe captions", |project| {
                Ok((caption_jobs::take_captions(project, finished.clone(), true)?, None))
            })?;
            return Ok(report);
        }
        let mut args: Vec<OsString> = if captions && !listen && has_source_words(&project, &dir) {
            handle.progress(None, "Creating captions…");
            vec!["audio".into(), "captions".into(), dir.into(), "--apply".into()]
        } else {
            vec!["transcribe".into(), dir.into()]
        };
        args.extend(["--language".into(), language.into()]);
        // `audio captions` always makes captions, so it has no option for that.
        let skip = usize::from(captions && args[0] == "audio");
        args.extend(style.into_iter().skip(skip));
        handle.plastic(&args)
    })
}

/// Sorts a failed transcription with the window's own rule, so the phone can offer the right way out.
fn failure_kind(params: &Value) -> Result<Value> {
    use caption_jobs::TranscriptionFailure as Failure;
    let detail = control::text(params, "detail")?;
    let note = if detail.starts_with("Transcription failed:") { detail.to_owned() } else { format!("Transcription failed: {detail}") };
    Ok(json!({"kind": match caption_jobs::transcription_failure_kind(&note) {
        Some(Failure::WhisperModelMissing) => "model",
        Some(Failure::WhisperDownload) => "download",
        Some(Failure::SourceMediaMissing) => "media",
        _ => "other",
    }}))
}

fn download_model(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = params["project"]
        .as_str()
        .filter(|s| !s.is_empty())
        .and_then(|id| remote.session(id).ok());
    // The phone may be locked when the download ends, so the Mac goes on by itself.
    let next = params["then_transcribe"].is_object().then(|| params["then_transcribe"].clone());
    let shared = remote.clone();
    jobs::start(remote, "captions", "Downloading speech model", session.as_deref(), move |handle| {
        let bytes = Arc::new(AtomicU64::new(0));
        let total = caption_jobs::WHISPER_MODEL_SIZE.max(1);
        let cancel = handle.cancel.clone();
        let worker_bytes = bytes.clone();
        let worker = std::thread::spawn(move || {
            caption_jobs::download_whisper_model(&cancel, &worker_bytes, None)
        });
        let mut last_pct = u64::MAX;
        handle.progress(Some(0.0), "Downloading local speech model… 0%");
        while !worker.is_finished() {
            let current = bytes.load(Ordering::Relaxed).min(total);
            let pct = current.saturating_mul(100) / total;
            if pct != last_pct {
                last_pct = pct;
                let detail = if pct >= 100 {
                    "Verifying speech model checksum…".to_owned()
                } else {
                    format!("Downloading local speech model… {pct}%")
                };
                handle.progress(Some(current as f64 / total as f64), &detail);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        worker.join().map_err(|_| anyhow::anyhow!("Speech model download stopped unexpectedly."))?
            .context("Whisper model download failed")?;
        let final_mb = total / 1_000_000;
        handle.progress(Some(1.0), &format!("Speech model ready ({final_mb} MB)."));
        if let Some(next) = next { transcribe(&shared, &next)?; }
        Ok(json!({"whisper_ready": true, "bytes": total}))
    })
}

fn edit_preset(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let preset = validate_preset(control::text(params, "preset")?)?.to_owned();
    let all = params["all"].as_bool().unwrap_or(true);
    let item = params["item"].as_str().unwrap_or("").to_owned();
    anyhow::ensure!(all || !item.is_empty(), "Select a caption or apply to all.");
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Change caption preset", |project| {
        if !all {
            anyhow::ensure!(!crate::editing::track_locked(project, &item), "Unlock the caption track first.");
        }
        let (op, changed) = panels::caption_presets::preset_edit(project, &item, all, &preset);
        anyhow::ensure!(changed > 0, "No unlocked captions to update.");
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, Some(item.clone()).filter(|id| !id.is_empty()), json!({"count": changed})))
    })
}

fn edit_preset_step(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?.to_owned();
    let delta = params["delta"].as_i64().unwrap_or(1).signum() as i32;
    anyhow::ensure!(delta != 0, "Choose previous (-1) or next (1).");
    let all = params["all"].as_bool().unwrap_or(true);
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Step caption preset", |project| {
        let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
        let item = &project.tracks[row].items[idx];
        let preset = panels::caption_presets::adjacent(Some(item), delta)
            .context("Select a caption to step presets.")?;
        let (op, changed) = panels::caption_presets::preset_edit(project, &item_id, all, &preset);
        anyhow::ensure!(changed > 0, "No unlocked captions to update.");
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, Some(item_id.clone()), json!({"preset": preset, "count": changed})))
    })
}

fn edit_preset_undo(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    session.undo_if_revision(remote, control::text(params, "op")?, control::text(params, "revision")?)
}

/// Keeps a preset on one caption after it went to all of them. Like in the window, one undo step remains.
fn edit_preset_only(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item = control::text(params, "item")?;
    let preset = validate_preset(control::text(params, "preset")?)?;
    let op = control::text(params, "op")?;
    let revision = control::text(params, "revision")?;
    session.replace_last_if_revision(remote, op, revision, "Change caption preset", |previous| {
        anyhow::ensure!(ops::find(previous, item).is_some(), "That caption is no longer on the timeline.");
        anyhow::ensure!(!crate::editing::track_locked(previous, item), "Unlock the caption track first.");
        let (edit, _) = panels::caption_presets::preset_edit(previous, item, false, preset);
        Ok((prepare_project_edit(previous, &edit)?.project, Some(item.to_owned())))
    })
}

fn unlocked_caption_ids(project: &Project) -> Vec<(usize, String)> {
    project
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| !track.locked)
        .flat_map(|(ti, track)| {
            track.items.iter().filter_map(move |item| {
                matches!(item.content, Content::Caption { .. }).then(|| (ti, item.id.clone()))
            })
        })
        .collect()
}

fn edit_position(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let all = params["all"].as_bool().unwrap_or(false);
    let item_id = params["item"].as_str().unwrap_or("").to_owned();
    anyhow::ensure!(all || !item_id.is_empty(), "Select a caption or apply to all.");
    let raw = control::text(params, "position")?.to_owned();
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Change caption position", |project| {
        let current_pos = if !item_id.is_empty() {
            let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
            if !all {
                anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
            }
            let Content::Caption { style, .. } = &project.tracks[row].items[idx].content else {
                anyhow::bail!("Select a caption to change its position.");
            };
            style.position
        } else {
            None
        };
        let pos = parse_position(&raw, current_pos)?;
        let value = match pos {
            None => Value::Null,
            Some(CaptionPosition::Top) => json!("top"),
            Some(CaptionPosition::Center) => json!("center"),
            Some(CaptionPosition::Bottom) => json!("bottom"),
        };
        let set = json!({"style": {"position": value}});
        let (op, count) = if all {
            let targets = unlocked_caption_ids(project);
            anyhow::ensure!(!targets.is_empty(), "No unlocked captions to update.");
            let ops = targets.into_iter().map(|(_, id)| Op::Patch { item: id, set: set.clone() }).collect::<Vec<_>>();
            let count = ops.len();
            (Op::Batch { ops }, count)
        } else {
            (Op::Patch { item: item_id.clone(), set }, 1)
        };
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, Some(item_id.clone()).filter(|id| !id.is_empty()), json!({"count": count})))
    })
}

fn words_per_line_op(item: &Item, count: usize) -> Result<Op> {
    let Content::Caption { text, words, .. } = &item.content else {
        anyhow::bail!("Select a caption first.");
    };
    let mut working = words.clone();
    if working.is_empty() {
        let duration = Time(item.end.0.checked_sub(item.start.0).context("Caption timing overflow.")?);
        working = panels::evenly_spaced_words(text, duration)?;
    }
    let segments = segments_for(&working, count);
    Ok(Op::Patch {
        item: item.id.clone(),
        set: json!({"words": working, "style": {"segments": segments}}),
    })
}

fn edit_words_per_line(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let all = params["all"].as_bool().unwrap_or(false);
    let item_id = params["item"].as_str().unwrap_or("").to_owned();
    anyhow::ensure!(all || !item_id.is_empty(), "Select a caption or apply to all.");
    let explicit = params["count"].as_i64();
    let delta = params["delta"].as_i64();
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Change words per line", |project| {
        let current = if !item_id.is_empty() {
            let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
            if !all {
                anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
            }
            let Content::Caption { words, style, .. } = &project.tracks[row].items[idx].content else {
                anyhow::bail!("Select a caption first.");
            };
            style.segments.first().map_or(words.len().max(1), |s| s.words.len().max(1))
        } else {
            6
        };
        let count = if let Some(n) = explicit {
            validate_words_per_line(n)?
        } else if let Some(d) = delta {
            (current as i64 + d).clamp(1, MOST_WORDS) as usize
        } else {
            anyhow::bail!("Give count or delta.");
        };
        let (op, changed) = if all {
            let mut ops = Vec::new();
            for track in project.tracks.iter().filter(|t| !t.locked) {
                for item in &track.items {
                    if matches!(item.content, Content::Caption { .. }) {
                        ops.push(words_per_line_op(item, count)?);
                    }
                }
            }
            anyhow::ensure!(!ops.is_empty(), "No unlocked captions to update.");
            let changed = ops.len();
            (Op::Batch { ops }, changed)
        } else {
            let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
            (words_per_line_op(&project.tracks[row].items[idx], count)?, 1)
        };
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, Some(item_id.clone()).filter(|id| !id.is_empty()), json!({"count": changed, "words_per_line": count})))
    })
}

fn edit_style_all(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?.to_owned();
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Apply caption style to all", |project| {
        use plastic_render::caption::effective_style_at_raster;
        let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
        let source = &project.tracks[row].items[idx];
        let Content::Caption { style, .. } = &source.content else {
            anyhow::bail!("Select a caption first.");
        };
        let h = project.canvas.height;
        let (width, height) = u6d_aspect::raster(&project.canvas);
        let effective = effective_style_at_raster(style, width, height, h);
        let behind = source.behind_subject();
        let mut overrides = style.overrides.clone();
        overrides.source_segment_ids = None;
        overrides.crop = None;
        overrides.blend = None;
        let set = json!({"style": {
            "preset": style.preset,
            "position": style.position,
            "transform": style.transform,
            "opacity": style.opacity,
            "highlight": style.highlight,
            "overrides": overrides,
        }});
        let targets: Vec<String> = project
            .tracks
            .iter()
            .filter(|track| !track.locked)
            .flat_map(|track| &track.items)
            .filter(|item| {
                if item.id == item_id { return false; }
                let Content::Caption { style: target, .. } = &item.content else { return false };
                behind != item.behind_subject() || effective != effective_style_at_raster(target, width, height, h)
            })
            .map(|item| item.id.clone())
            .collect();
        let changed = targets.len();
        if targets.is_empty() {
            return Ok((project.clone(), Some(item_id.clone()), json!({"count": 0})));
        }
        let mut ops = caption_layer::composition_edits(project, &targets, behind);
        ops.extend(targets.into_iter().map(|item| Op::Patch { item, set: set.clone() }));
        let next = prepare_project_edit(project, &Op::Batch { ops })?;
        Ok((next.project, Some(item_id.clone()), json!({"count": changed})))
    })
}

fn edit_reset(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let all = params["all"].as_bool().unwrap_or(false);
    let item_id = params["item"].as_str().unwrap_or("").to_owned();
    anyhow::ensure!(all || !item_id.is_empty(), "Select a caption or apply to all.");
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Reset caption style", |project| {
        if all {
            // All at once: one by one, each would see the others still behind the subject and leave the cutout of the video on.
            let (mut behind, mut front, mut resets) = (Vec::new(), Vec::new(), Vec::new());
            for item in project.tracks.iter().filter(|track| !track.locked).flat_map(|track| &track.items) {
                let Content::Caption { style, .. } = &item.content else { continue };
                if panels::caption_presets::subject_preset(&style.preset) { &mut behind } else { &mut front }.push(item.id.clone());
                resets.extend(panels::caption_reset(item));
            }
            let count = resets.len();
            anyhow::ensure!(count > 0, "No unlocked captions to reset.");
            let layered = prepare_project_edit(project, &Op::Batch { ops: caption_layer::composition_edits(project, &behind, true) })?.project;
            let mut ops = caption_layer::composition_edits(&layered, &front, false);
            ops.extend(resets);
            let next = prepare_project_edit(&layered, &Op::Batch { ops })?;
            return Ok((next.project, Some(item_id.clone()).filter(|id| !id.is_empty()), json!({"count": count})));
        }
        let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
        let item = &project.tracks[row].items[idx];
        let op = panels::caption_reset_with_composition(project, item)
            .context("Unlock the caption track first.")?;
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, Some(item_id.clone()), json!({"count": 1})))
    })
}

fn edit_layer(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let all = params["all"].as_bool().unwrap_or(false);
    let item_id = params["item"].as_str().unwrap_or("").to_owned();
    anyhow::ensure!(all || !item_id.is_empty(), "Select a caption or apply to all.");
    let explicit_behind = params["behind"].as_bool();
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Change caption depth", |project| {
        let behind = if let Some(b) = explicit_behind {
            b
        } else {
            let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
            !project.tracks[row].items[idx].behind_subject()
        };
        if all {
            let targets: Vec<String> = project
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.locked)
                .flat_map(|(row, t)| {
                    t.items.iter().filter_map(move |item| {
                        matches!(item.content, Content::Caption { .. })
                            .then_some(())
                            .filter(|_| !behind || has_video_below(project, row, item))
                            .map(|_| item.id.clone())
                    })
                })
                .collect();
            anyhow::ensure!(!targets.is_empty(), if behind { "No video under any caption." } else { "No unlocked captions to update." });
            let count = targets.len();
            let ops = caption_layer::composition_edits(project, &targets, behind);
            let next = prepare_project_edit(project, &Op::Batch { ops })?;
            return Ok((next.project, Some(item_id.clone()).filter(|id| !id.is_empty()), json!({"count": count})));
        }
        let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
        anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
        let item = &project.tracks[row].items[idx];
        anyhow::ensure!(matches!(item.content, Content::Caption { .. }), "Select a caption first.");
        if behind && !has_video_below(project, row, item) {
            anyhow::bail!("No video under this caption.");
        }
        let ops = caption_layer::composition_edits(project, std::slice::from_ref(&item_id), behind);
        let next = prepare_project_edit(project, &Op::Batch { ops })?;
        Ok((next.project, Some(item_id.clone()), json!({"count": 1})))
    })
}

fn edit_caption_color(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let all = params["all"].as_bool().unwrap_or(false);
    let item_id = params["item"].as_str().unwrap_or("").to_owned();
    anyhow::ensure!(all || !item_id.is_empty(), "Select a caption or apply to all.");
    let target = control::text(params, "target")?.to_owned();
    let path: &[&str] = match target.as_str() {
        "text" => &["style", "overrides", "text_color"],
        "spoken" => &["style", "highlight"],
        "background" => &["style", "overrides", "background_color"],
        _ => anyhow::bail!("Choose text, spoken or background colour."),
    };
    let raw = params["color"].as_str().unwrap_or("").trim().to_owned();
    let set = u6d_picker::style_color_patch(path, &raw)
        .context("Choose a valid hex colour (such as #FFFFFF or #00000080).")?;
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Change caption colour", |project| {
        if all {
            let targets = unlocked_caption_ids(project);
            anyhow::ensure!(!targets.is_empty(), "No unlocked captions to update.");
            let count = targets.len();
            let ops = targets.into_iter().map(|(_, id)| Op::Patch { item: id, set: set.clone() }).collect();
            let next = prepare_project_edit(project, &Op::Batch { ops })?;
            return Ok((next.project, Some(item_id.clone()).filter(|id| !id.is_empty()), json!({"count": count})));
        }
        let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
        anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
        anyhow::ensure!(matches!(project.tracks[row].items[idx].content, Content::Caption { .. }), "Select a caption first.");
        let next = prepare_project_edit(project, &Op::Patch { item: item_id.clone(), set: set.clone() })?;
        Ok((next.project, Some(item_id.clone()), json!({"count": 1})))
    })
}

/// The caption with new text, as the window builds it. The phone shows it while the user types.
fn caption_text_draft(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?;
    let text = control::text(params, "text")?;
    anyhow::ensure!(text.len() <= 2000, "Shorten the caption text.");
    let (project, _) = session.project();
    let (row, idx) = ops::find(&project, item_id).context("That caption is no longer on the timeline.")?;
    let set = text_patch(&project.tracks[row].items[idx], text)?;
    Ok(json!({"ops": [Op::Patch { item: item_id.to_owned(), set }]}))
}

fn text_patch(item: &Item, text: &str) -> Result<Value> {
    let Content::Caption { words, .. } = &item.content else { anyhow::bail!("Select a caption first.") };
    let len = Time(item.end.0.checked_sub(item.start.0).context("Caption timing overflow.")?);
    workflow::word_patch(item, workflow::transcript_words_for_text(words, len, text))
}

fn matte_status(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?;
    let frame = params["frame"].as_u64().context("frame is missing")?;
    let (project, _) = session.project();
    let (row, idx) = ops::find(&project, item_id).context("That caption is no longer on the timeline.")?;
    let item = &project.tracks[row].items[idx];
    if params["error"].as_str().is_some_and(|error| caption_layer::matte_failed(&project, item, frame, error)) {
        return Ok(json!({"state": "failed", "label": "Couldn't prepare the subject matte"}));
    }
    let found = lock(&SUBJECTS).get(&session.id).and_then(|reports| caption_layer::detection_label(reports, &project, item, frame));
    Ok(found.map_or(Value::Null, |(label, id)| json!({"state": id.trim_start_matches("caption_subject_"), "label": label})))
}

fn edit_caption_text(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?.to_owned();
    let text = params["text"].as_str().context("Enter caption text.")?.trim().to_owned();
    anyhow::ensure!(!text.is_empty(), "Caption text cannot be empty.");
    anyhow::ensure!(text.len() <= 2000, "Shorten the caption text.");
    let old = params["old"].as_str().context("The caption's old text is missing.")?.to_owned();
    let op_id = control::text(params, "op")?;
    session.change(remote, op_id, "Edit caption text", |project| {
        let (row, idx) = ops::find(project, &item_id).context("That caption is no longer on the timeline.")?;
        anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
        let item = &project.tracks[row].items[idx];
        let Content::Caption { text: now, .. } = &item.content else {
            anyhow::bail!("Select a caption first.");
        };
        if now == &text {
            return Ok((project.clone(), Some(item_id.clone())));
        }
        anyhow::ensure!(now == &old, CAPTION_CHANGED);
        let set = text_patch(item, &text)?;
        let next = prepare_project_edit(project, &Op::Patch { item: item_id.clone(), set })?;
        Ok((next.project, Some(item_id.clone())))
    })
}

/// What to do with one word of a caption.
enum WordEdit {
    Text(String),
    /// Moves the start, or the end, by whole frames.
    Nudge { end: bool, frames: i64 },
    /// Puts the start, or the end, at a typed time in seconds from the caption's start.
    Time { end: bool, seconds: String },
    Split,
    /// Joins the word with this next one.
    Merge(Word),
}

fn word_param(value: &Value) -> Result<Word> {
    serde_json::from_value(value.clone()).context("read the word")
}

fn word_edit(params: &Value) -> Result<WordEdit> {
    let action = control::text(params, "action")?;
    let end = action == "end";
    Ok(match action {
        "text" => {
            let text = control::text(params, "text")?.trim().to_owned();
            anyhow::ensure!(text.len() <= 2000, "Shorten the caption word.");
            WordEdit::Text(text)
        }
        "start" | "end" => if let Some(seconds) = params["seconds"].as_str() {
            WordEdit::Time { end, seconds: seconds.to_owned() }
        } else {
            let frames = params["frames"].as_i64().context("Give frames or seconds.")?;
            anyhow::ensure!((-3600..=3600).contains(&frames), "Type a time to move a word that far.");
            WordEdit::Nudge { end, frames }
        },
        "split" => WordEdit::Split,
        "merge" => WordEdit::Merge(word_param(&params["next"])?),
        _ => anyhow::bail!("Unknown word action."),
    })
}

/// The patch for one word, or a refusal when the word is no longer the one that the phone showed.
fn word_change(project: &Project, id: &str, index: usize, shown: &Word, edit: &WordEdit) -> Result<Value> {
    let (row, at) = ops::find(project, id).context("That caption is no longer on the timeline.")?;
    anyhow::ensure!(!project.tracks[row].locked, "Unlock the caption track first.");
    let item = &project.tracks[row].items[at];
    anyhow::ensure!(workflow::word_target_matches(project, id, index, shown), CAPTION_CHANGED);
    let Content::Caption { words, .. } = &item.content else { anyhow::bail!("Select a caption first.") };
    match edit {
        WordEdit::Text(text) => {
            let mut words = words.clone();
            words[index].text.clone_from(text);
            workflow::word_patch(item, words)
        }
        WordEdit::Nudge { end, frames } =>
            workflow::retime_word(item, index, *end, Time(Time::of_frame(1, project.canvas.fps).0 * frames)),
        WordEdit::Time { end, seconds } => workflow::retime_word_to(item, index, *end, seconds),
        WordEdit::Split => workflow::word_patch(item, workflow::split_or_merge_words(words, index, false)
            .context("This word is too short to split.")?),
        WordEdit::Merge(next) => {
            anyhow::ensure!(workflow::word_target_matches(project, id, index + 1, next), CAPTION_CHANGED);
            workflow::word_patch(item, workflow::split_or_merge_words(words, index, true)?)
        }
    }
}

fn edit_word(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?;
    let index = params["index"].as_u64().context("Word index is missing.")? as usize;
    let shown = word_param(&params["word"])?;
    let edit = word_edit(params)?;
    let label = match edit {
        WordEdit::Text(_) => "Edit caption word",
        WordEdit::Nudge { .. } | WordEdit::Time { .. } => "Retime caption word",
        WordEdit::Split => "Split caption word",
        WordEdit::Merge(_) => "Merge caption words",
    };
    let mut answer = session.change(remote, control::text(params, "op")?, label, |project| {
        let set = word_change(project, item_id, index, &shown, &edit)?;
        let next = prepare_project_edit(project, &Op::Patch { item: item_id.to_owned(), set })?;
        Ok((next.project, Some(item_id.to_owned())))
    })?;
    // The next tap builds on these, so it does not wait for the caption list.
    let (project, _) = session.project();
    if let Some((row, at)) = ops::find(&project, item_id)
        && let Content::Caption { words, .. } = &project.tracks[row].items[at].content
    {
        answer["words"] = json!(words);
    }
    Ok(answer)
}

fn edit_caption_split(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?.to_owned();
    let word_index = params["word_index"].as_u64().map(|v| v as usize);
    let shown = word_index.map(|_| word_param(&params["word"])).transpose()?;
    let at = params["at"].as_i64();
    let op_id = control::text(params, "op")?;
    session.change(remote, op_id, "Split caption", |project| {
        if let Some((index, shown)) = word_index.zip(shown.as_ref()) {
            anyhow::ensure!(workflow::word_target_matches(project, &item_id, index, shown), CAPTION_CHANGED);
        }
        let (next, right_id) = split_caption_item(project, &item_id, word_index, at)?;
        Ok((next, Some(right_id)))
    })
}

fn edit_caption_merge(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let items = string_list(params, "items")?;
    let op_id = control::text(params, "op")?;
    session.change(remote, op_id, "Merge captions", |project| {
        let (next, merged_id) = merge_caption_items(project, &items)?;
        Ok((next, Some(merged_id)))
    })
}

fn edit_find_replace(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let find = params["find"].as_str().filter(|s| !s.is_empty()).context("Enter text to find.")?.to_owned();
    let replace = params["replace"].as_str().unwrap_or("").to_owned();
    anyhow::ensure!(find.len() <= 2000 && replace.len() <= 2000, "Shorten the search or replacement text.");
    let case_sensitive = params["case_sensitive"].as_bool().unwrap_or(false);
    let whole_word = params["whole_word"].as_bool().unwrap_or(false);
    let scope: Option<BTreeSet<String>> = params["items"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect());
    let op_id = control::text(params, "op")?;
    session.change_extra(remote, op_id, "Replace in captions", |project| {
        let mut ops = Vec::new();
        let mut total = 0usize;
        let mut items_touched = 0usize;
        for track in project.tracks.iter().filter(|t| !t.locked) {
            for item in &track.items {
                if let Some(ref set) = scope && !set.contains(&item.id) { continue; }
                let Content::Caption { text, words, .. } = &item.content else { continue };
                let (updated, count) = replace_in_text(text, &find, &replace, case_sensitive, whole_word);
                if count == 0 || updated == *text { continue; }
                let trimmed = updated.trim();
                anyhow::ensure!(!trimmed.is_empty(), "Replacement would leave a caption empty.");
                anyhow::ensure!(trimmed.len() <= 2000, "Replacement would make a caption too long.");
                let len = Time(item.end.0.checked_sub(item.start.0).context("Caption timing overflow.")?);
                let next_words = workflow::transcript_words_for_text(words, len, trimmed);
                let set = workflow::word_patch(item, next_words)?;
                ops.push(Op::Patch { item: item.id.clone(), set });
                total += count;
                items_touched += 1;
            }
        }
        let extra = json!({"replacements": total, "captions": items_touched});
        if ops.is_empty() {
            return Ok((project.clone(), None, extra));
        }
        let next = prepare_project_edit(project, &Op::Batch { ops })?;
        Ok((next.project, None, extra))
    })
}

// ---------------------------------------------------------------------------
// Transcript handlers
// ---------------------------------------------------------------------------

fn transcript_export(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let format = params["format"].as_str().unwrap_or("srt").to_ascii_lowercase();
    let words = validate_words_per_line(params["words"].as_i64().unwrap_or(6))?;
    let (text, cues) = if let Some(media) = params["media"].as_str() {
        speech::recording_text(&project, &session.dir, media, &format, words)?
    } else if params["source"] == "speech" {
        speech::timeline_text(&session.dir, &format, words)?
    } else {
        export_captions_text(&project, &format, words)?
    };
    let (content_type, ext) = match format.as_str() {
        "srt" => ("application/x-subrip", "srt"),
        "vtt" => ("text/vtt", "vtt"),
        "txt" => ("text/plain", "txt"),
        _ => unreachable!(),
    };
    let named = params["media"].as_str().and_then(|id| project.media.get(id)).map_or(&project.name, |media| &media.name);
    let stem = upload::clean_filename(named);
    let filename = format!("{stem}.{ext}");
    Ok(json!({
        "format": format,
        "filename": filename,
        "content_type": content_type,
        "cues": cues,
        "text": text,
    }))
}

fn edit_remove_range(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let start = params["start"].as_i64().context("Start time is missing.")?;
    let end = params["end"].as_i64().context("End time is missing.")?;
    anyhow::ensure!(start >= 0 && end > start, "Choose a valid range to remove.");
    let (first, last) = (control::text(params, "first")?, control::text(params, "last")?);
    let op_id = control::text(params, "op")?;
    session.change(remote, op_id, "Remove transcript range", |project| {
        let caption = |id: &str| ops::find(project, id).map(|(row, index)| &project.tracks[row].items[index]);
        // A cut starts and ends with a caption or with one of its words.
        let has_edge = |id: &str, time: i64, at_end: bool| caption(id).is_some_and(|item| {
            let words = if let Content::Caption { words, .. } = &item.content { words.as_slice() } else { &[] };
            let edge = if at_end { item.end.0 } else { item.start.0 };
            time == edge || words.iter().any(|word| time == item.start.0 + if at_end { word.end.0 } else { word.start.0 })
        });
        anyhow::ensure!(has_edge(first, start, false) && has_edge(last, end, true),
            "The captions moved in the meantime. Select the range again.");
        let mut next = project.clone();
        plastic_core::edit::cut_speech(&mut next, &[(Time(start), Time(end))]);
        anyhow::ensure!(
            locked_items_unchanged(project, &next),
            "That cut would change a locked track. Unlock it first."
        );
        Ok((next, None))
    })
}

fn parse_pause_ranges(project: &Project, raw: &Value) -> Result<Vec<(Time, Time)>> {
    let arr = raw.as_array().context("Choose at least one pause to cut.")?;
    anyhow::ensure!(!arr.is_empty(), "Choose at least one pause to cut.");
    anyhow::ensure!(arr.len() <= 5000, "Too many cuts at once. Run Clean-up again with fewer cuts.");
    let duration = project.duration();
    let dur_secs = duration.secs();
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let from = entry["from"].as_f64().context("Each cut needs a start time.")?;
        let to = entry["to"].as_f64().context("Each cut needs an end time.")?;
        anyhow::ensure!(from.is_finite() && to.is_finite(), "Cut times must be valid numbers.");
        anyhow::ensure!(to > from, "Each cut must end after it starts.");
        // The preview listens to a mix of the sound. A pause at its beginning can start just before zero, and one at its
        // end can stop just after the last clip.
        const SLACK: f64 = 0.1;
        anyhow::ensure!(from >= -SLACK && to <= dur_secs + SLACK, "A cut lies outside the project. Preview again.");
        // Rounded as the command rounds them, so all pauses selected cut the same as "Cut now".
        let start = Time::from_secs_ms(from.max(0.0));
        let end = Time::from_secs_ms(to).min(duration);
        anyhow::ensure!(end > start, "Each cut must end after it starts.");
        out.push((start, end));
    }
    Ok(out)
}

fn edit_cut_pauses(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let expected = control::text(params, "revision")?;
    let op_id = control::text(params, "op")?;
    let raw_ranges = params["ranges"].clone();
    session.change_if_revision(remote, op_id, expected, "Cut pauses", |project| {
        let cuts = parse_pause_ranges(project, &raw_ranges)?;
        let mut next = project.clone();
        plastic_core::edit::cut_speech(&mut next, &cuts);
        anyhow::ensure!(
            locked_items_unchanged(project, &next),
            "That cut would change a locked track. Unlock it first."
        );
        Ok((next, None))
    })
}

/// The filler words, unless they are the usual ones. The command checks what its own words mean before it cuts
/// them, and does not do that for most words of a list that it is given.
fn custom_fillers(words: &str) -> Option<String> {
    let list: Vec<&str> = words.split(',').map(str::trim).filter(|word| !word.is_empty()).collect();
    let set = |words: &[&str]| words.iter().map(|word| word.to_lowercase()).collect::<BTreeSet<_>>();
    (!list.is_empty() && set(&list) != set(DEFAULT_FILLERS)).then(|| list.join(","))
}

fn cleanup_job(remote: &Arc<Remote>, params: &Value, dry_run: bool) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let mode = control::text(params, "mode")?.to_owned();
    anyhow::ensure!(
        matches!(mode.as_str(), "silences" | "fillers" | "retakes"),
        "Choose silences, fillers or retakes."
    );
    let silence_db = number(params, "silence_db", "silence_db")?;
    let min_silence = number(params, "min_silence", "min_silence")?;
    let pad = number(params, "pad", "pad")?;
    let words_list = params["words"].as_str().and_then(custom_fillers);
    if let Some(ref w) = words_list {
        anyhow::ensure!(w.len() <= 500 && !w.starts_with('-'), "Shorten the filler words list.");
    }
    let dir = session.dir.clone();
    let preview_revision = dry_run.then(|| session.summary()["revision"].as_str().map(str::to_owned)).flatten();
    let title = match (mode.as_str(), dry_run) {
        ("silences", true) => "Finding silences",
        ("silences", false) => "Removing silences",
        ("fillers", true) => "Finding filler words",
        ("fillers", false) => "Removing filler words",
        ("retakes", true) => "Finding repeated takes",
        ("retakes", false) => "Removing repeated takes",
        _ => unreachable!(),
    };
    jobs::start(remote, "captions", title, Some(&session), move |handle| {
        let mut args: Vec<OsString> = vec!["jumpcut".into(), dir.into()];
        match mode.as_str() {
            "silences" => {
                args.push("--silence-db".into());
                args.push(silence_db.to_string().into());
                args.push("--min-silence".into());
                args.push(min_silence.to_string().into());
                args.push("--pad".into());
                args.push(pad.to_string().into());
            }
            "fillers" => {
                args.push("--fillers".into());
                if let Some(w) = words_list {
                    args.push("--words".into());
                    args.push(w.into());
                }
            }
            "retakes" => {
                args.push("--retakes".into());
                args.push("--silence-db".into());
                args.push(silence_db.to_string().into());
                args.push("--min-silence".into());
                args.push(min_silence.to_string().into());
                args.push("--pad".into());
                args.push(pad.to_string().into());
            }
            _ => unreachable!(),
        }
        if dry_run {
            args.push("--dry-run".into());
        }
        let mut report = handle.plastic(&args)?;
        report["mode"] = json!(mode);
        if let Some(rev) = preview_revision {
            report["revision"] = json!(rev);
        }
        Ok(report)
    })
}

fn snap_joins_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let allow_heal = params["allow_heal"].as_bool().unwrap_or(false);
    let dir = session.dir.clone();
    jobs::start(remote, "captions", "Checking joins", Some(&session), move |handle| {
        let mut args: Vec<OsString> = vec!["jumpcut".into(), dir.into(), "--snap-joins".into()];
        if allow_heal {
            args.push("--allow-heal".into());
        }
        // It ends with a check of the whole project, which may find errors that have nothing to do with joins.
        let report = handle.plastic_report(&args)?;
        let count = |key: &str| report[key].as_array().map_or(0, Vec::len);
        Ok(json!({
            "joins": {
                "fixed": count("fixed_joins"), "healed": count("healed_joins"), "faded": count("faded_joins"), "skipped": count("skipped_joins"),
            },
            "errors": report["errors"],
        }))
    })
}

// ---------------------------------------------------------------------------
// Sound handlers
// ---------------------------------------------------------------------------

fn edit_sound_mute(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let items = string_list(params, "items")?;
    anyhow::ensure!(!items.is_empty(), "Select at least one clip with sound.");
    let op_id = control::text(params, "op")?;
    let mut answer = session.change(remote, op_id, "Mute or unmute clips", |project| {
        let op = timeline::clip_edits::mute_op(project, &items).context("Select an unlocked clip with sound.")?;
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, next.selected))
    })?;
    let (project, _) = session.project();
    answer["muted"] = json!(timeline::clip_edits::mute_intent(&project, &items).map(|m| !m));
    Ok(answer)
}

fn edit_sound_detach(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let items = string_list(params, "items")?;
    anyhow::ensure!(!items.is_empty(), "Select a video clip with audio to detach.");
    let op_id = control::text(params, "op")?;
    session.change(remote, op_id, "Detach audio", |project| {
        anyhow::ensure!(
            timeline::clip_edits::can_detach(project, &items),
            "Select an unlocked video clip with audio."
        );
        let op = timeline::clip_edits::detach_op(project, &items)
            .context("Select both sides of an audio crossfade before detaching.")?;
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, next.selected))
    })
}

fn edit_track_flag(remote: &Arc<Remote>, params: &Value, is_solo: bool) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let track_id = control::text(params, "track")?.to_owned();
    let value = params[if is_solo { "solo" } else { "muted" }].as_bool().context("Missing boolean value.")?;
    let op_id = control::text(params, "op")?;
    let label = if is_solo { "Solo track" } else { "Mute track" };
    session.change(remote, op_id, label, |project| {
        anyhow::ensure!(project.tracks.iter().any(|t| t.id == track_id), "That track is no longer in the project.");
        let op = Op::SetTrack {
            track: track_id.clone(),
            name: None,
            visible: None,
            muted: if is_solo { None } else { Some(value) },
            locked: None,
            solo: if is_solo { Some(value) } else { None },
            index: None,
        };
        let next = prepare_project_edit(project, &op)?;
        Ok((next.project, next.selected))
    })
}

fn audio_process_job(remote: &Arc<Remote>, params: &Value, action: w2_audio_menu::AudioAction) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item_id = control::text(params, "item")?.to_owned();
    if action != w2_audio_menu::AudioAction::Clean && !separate::is_ready() {
        anyhow::bail!("Voice separation isn't installed on your Mac yet. Install it first (about 2.2 GB).");
    }
    let (project, _) = session.project();
    let (row, idx) = ops::find(&project, &item_id).context("That clip is no longer on the timeline.")?;
    let track = &project.tracks[row];
    anyhow::ensure!(!track.locked, "Unlock the clip's track first.");
    let (media, ..) = track.items[idx].content.sound().context("That clip has no sound to process.")?;
    let media = media.to_owned();
    let path = project.media_path(&session.dir, &media).context("Source audio file is missing.")?;
    anyhow::ensure!(path.is_file(), "Source audio file is missing on your Mac.");
    let label = action.label();
    let editing = session.clone();
    jobs::start(remote, "sound", label, Some(&session), move |handle| {
        handle.progress(None, &format!("{label}…"));
        let mut output = w2_audio_menu::process_audio(&editing.dir, &path, action, &handle.cancel)?;
        handle.edit(&editing, label, |project| {
            let same = ops::find(project, &item_id)
                .is_some_and(|(row, index)| project.tracks[row].items[index].content.sound().is_some_and(|(now, ..)| now == media));
            anyhow::ensure!(same, "The clip changed while its sound was processed. Run it again.");
            Ok((w2_audio_menu::apply_audio(project, &item_id, action, output.stems.clone())?, None))
        })?;
        output.files.keep = true;
        Ok(json!({"action": label, "stems": output.stems.len()}))
    })
}

fn separation_setup_job(remote: &Arc<Remote>) -> Result<Value> {
    jobs::start(remote, "sound", "Installing voice separation", None, move |handle| {
        handle.progress(None, "Installing voice separation engine (about 2.2 GB)…");
        let args: Vec<OsString> = vec!["audio".into(), "separate".into(), "--setup".into()];
        handle.plastic(&args)
    })
}

fn compress_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let ceiling = number(params, "ceiling", "ceiling")?;
    let replace = params["replace"].as_bool().unwrap_or(false);
    let (project, _) = session.project();
    let source = sound::source_of(&project, control::text(params, "item")?)?;
    sound::recording_file(&project, &session.dir, &source.media)?;
    let dir = session.dir.clone();
    jobs::start(remote, "sound", "Compressing voice", Some(&session), move |handle| {
        let mut args: Vec<OsString> = vec![
            "audio".into(), "compress".into(), dir.into(), source.media.into(),
            "--ceiling".into(), ceiling.to_string().into(),
        ];
        if replace { args.push("--replace".into()); }
        handle.plastic(&args)
    })
}

fn remove_silences_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let ids = string_list(params, "items")?;
    anyhow::ensure!(!ids.is_empty(), "Select at least one clip with audio.");
    let threshold_db = number(params, "threshold_db", "silence_db")?;
    let min_secs = number(params, "min_duration", "clip_min_silence")?;
    let pad_ms = number(params, "pad_ms", "clip_pad_ms")?.round() as i64;
    let preview = params["preview"].as_bool().unwrap_or(false);

    let (project, _) = session.project();
    let mut inputs = Vec::new();
    for id in &ids {
        let Some((row, idx)) = ops::find(&project, id) else { continue };
        let item = &project.tracks[row].items[idx];
        let Some((media, src_in, _, speed)) = item.content.sound() else { continue };
        if project.tracks[row].locked
            || !project.media.get(media).is_some_and(|asset| {
                matches!(asset.kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. })
            })
        {
            continue;
        }
        let Some(path) = project.media_path(&session.dir, media) else { continue };
        if !path.is_file() { continue; }
        let range = plastic_core::motion::source_span(speed, src_in, item.start, item.end, (item.start, item.end));
        inputs.push((row, item.start, item.clone(), path, range));
    }
    anyhow::ensure!(!inputs.is_empty(), "Select an unlocked clip with audio.");
    inputs.sort_by_key(|(row, start, ..)| (*row, *start));
    let editing = session.clone();
    let title = if preview { "Scanning silences" } else { "Removing silences" };
    jobs::start(remote, "sound", title, Some(&session), move |handle| {
        let mut plans = Vec::new();
        let mut found = Vec::new();
        let mut total_removed = 0.0f64;
        for (_, _, item, path, range) in inputs {
            let cuts = w2_remove_silences::analyze_with(&path, range, threshold_db, min_secs, pad_ms, &handle.cancel)?;
            for &cut in &cuts {
                let (from, to) = sound::on_timeline(&item, range, cut);
                total_removed += to - from;
                found.push(json!({"item": item.id, "from": from, "to": to, "duration": to - from}));
            }
            if !cuts.is_empty() { plans.push((item, cuts)); }
        }
        handle.cancel.check()?;
        if preview {
            return Ok(json!({
                "preview": true,
                "cuts": found,
                "count": found.len(),
                "removed_seconds": total_removed,
            }));
        }
        if !plans.is_empty() {
            handle.edit(&editing, "Remove silences", |project| {
                let mut next = project.clone();
                for (item, cuts) in &plans {
                    // The cuts are times in the recording, so the clip must still play the same part of it.
                    let same = ops::find(project, &item.id).is_some_and(|(row, index)| {
                        let now = &project.tracks[row].items[index];
                        let source = |item: &Item| item.content.sound().map(|(media, from, _, speed)| (media.to_owned(), from, speed));
                        source(now) == source(item) && now.end - now.start == item.end - item.start
                    });
                    anyhow::ensure!(same, "\"{}\" changed during the scan. Run it again.", item.name);
                    w2_remove_silences::replace_silences(&mut next, &item.id, cuts)?;
                }
                anyhow::ensure!(locked_items_unchanged(project, &next), "That would change a locked track. Unlock it first.");
                let problems = next.problems();
                anyhow::ensure!(problems.is_empty(), "Silence removal: {}", problems.join("; "));
                Ok((next, None))
            })?;
        }
        Ok(json!({
            "preview": false,
            "count": found.len(),
            "removed_seconds": total_removed,
        }))
    })
}

/// Measures one clip's recording, or the mix, whole or between two times on the timeline.
fn loudness_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let (media, range) = if let Some(item) = params["item"].as_str() {
        let source = sound::source_of(&project, item)?;
        sound::recording_file(&project, &session.dir, &source.media)?;
        (Some(source.media), Some((source.from, source.to)))
    } else if params["from"].is_null() {
        (None, None)
    } else {
        let from = validate_range(params["from"].as_f64().context("Start time is missing.")?, 0.0, 86_400.0, "Start time")?;
        let to = validate_range(params["to"].as_f64().context("End time is missing.")?, 0.0, 86_400.0, "End time")?;
        anyhow::ensure!(to > from, "End time must be after the start time.");
        (None, Some((from, to)))
    };
    let dir = session.dir.clone();
    jobs::start(remote, "sound", "Measuring loudness", Some(&session), move |handle| {
        let mut args: Vec<OsString> = vec!["audio".into(), "loudness".into(), dir.into()];
        if let Some(media) = media { args.extend(["--media".into(), media.into()]); }
        if let Some((from, to)) = range {
            args.extend(["--from".into(), from.to_string().into(), "--to".into(), to.to_string().into()]);
        }
        handle.plastic(&args)
    })
}

fn normalize_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let target = number(params, "target", "target")?;
    let ceiling = number(params, "ceiling", "ceiling")?;
    let dir = session.dir.clone();
    jobs::start(remote, "sound", "Normalizing mix", Some(&session), move |handle| {
        let args: Vec<OsString> = vec![
            "audio".into(), "normalize".into(), dir.into(),
            "--target".into(), target.to_string().into(),
            "--ceiling".into(), ceiling.to_string().into(),
        ];
        handle.plastic(&args)
    })
}

fn duck_track_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let track_id = control::text(params, "track")?.to_owned();
    let (project, _) = session.project();
    anyhow::ensure!(project.tracks.iter().any(|t| t.id == track_id), "That track is no longer in the project.");
    plain_id(&track_id)?;
    let off = params["off"].as_bool().unwrap_or(false);
    let amount = number(params, "amount", "duck_amount")?;
    let threshold = number(params, "threshold", "duck_threshold")?;
    let attack = number(params, "attack", "duck_attack")?;
    let release = number(params, "release", "duck_release")?;
    let dir = session.dir.clone();
    let title = if off { "Removing ducking" } else { "Ducking music track" };
    jobs::start(remote, "sound", title, Some(&session), move |handle| {
        let mut args: Vec<OsString> = vec![
            "audio".into(), "duck".into(), dir.into(),
            "--music".into(), track_id.into(),
        ];
        if off {
            args.push("--off".into());
        } else {
            args.push("--amount".into()); args.push(amount.to_string().into());
            args.push("--threshold".into()); args.push(threshold.to_string().into());
            args.push("--attack".into()); args.push(attack.to_string().into());
            args.push("--release".into()); args.push(release.to_string().into());
        }
        handle.plastic(&args)
    })
}

fn beats_job(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    // One clip listens only to its own part of the recording.
    let (media_id, range) = if let Some(item) = params["item"].as_str() {
        let source = sound::source_of(&project, item)?;
        (source.media, Some((source.from, source.to)))
    } else {
        (control::text(params, "media")?.to_owned(), None)
    };
    sound::recording_file(&project, &session.dir, &media_id)?;
    let every = number(params, "every", "beat_every")? as u64;
    let markers = params["markers"].as_bool().unwrap_or(false);
    let pulse = params["pulse"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    if let Some(ref item_id) = pulse {
        anyhow::ensure!(ops::find(&project, item_id).is_some(), "That clip is no longer on the timeline.");
        plain_id(item_id)?;
    }
    let amount = number(params, "amount", "pulse")?;
    let dir = session.dir.clone();
    jobs::start(remote, "sound", "Detecting beats", Some(&session), move |handle| {
        let mut args: Vec<OsString> = vec![
            "audio".into(), "beats".into(), dir.into(), media_id.into(),
            "--every".into(), every.to_string().into(),
        ];
        if let Some((from, to)) = range {
            args.extend(["--from".into(), from.to_string().into(), "--to".into(), to.to_string().into()]);
        }
        if markers { args.push("--markers".into()); }
        if let Some(item_id) = pulse {
            args.push("--pulse".into()); args.push(item_id.into());
            args.push("--amount".into()); args.push(amount.to_string().into());
        }
        handle.plastic(&args)
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_project() -> Project {
        serde_json::from_value(json!({
            "id": "captions-test",
            "name": "Captions Test",
            "canvas": {"width": 1920, "height": 1080, "fps": 30, "sample_rate": 48000},
            "media": {},
            "tracks": [{
                "id": "caps",
                "name": "Captions",
                "kind": "caption",
                "visible": true,
                "muted": false,
                "items": [{
                    "id": "c1",
                    "name": "Caption 1",
                    "type": "caption",
                    "start": 0,
                    "end": Time::from_millis(2000).0,
                    "text": "Hello world today",
                    "words": [
                        {"text": "Hello", "start": 0, "end": Time::from_millis(600).0},
                        {"text": "world", "start": Time::from_millis(600).0, "end": Time::from_millis(1200).0},
                        {"text": "today", "start": Time::from_millis(1200).0, "end": Time::from_millis(2000).0},
                    ],
                    "style": {"preset": "classic-v2", "highlight": "#FFFFFF"}
                }]
            }]
        })).unwrap()
    }

    #[test]
    fn validators_enforce_mac_ranges() {
        assert!(validate_preset("classic-v2").is_ok());
        assert!(validate_preset("not-a-preset").is_err());
        assert_eq!(validate_language("auto").unwrap(), "auto");
        assert_eq!(validate_language("EN").unwrap(), "en");
        assert!(validate_language("--bad").is_err() && validate_language("klingon").is_err());
        assert!(validate_words_per_line(1).is_ok());
        assert!(validate_words_per_line(20).is_ok());
        assert!(validate_words_per_line(0).is_err());
        assert!(validate_words_per_line(21).is_err());
        assert!(validate_range(-14.0, -36.0, -6.0, "Target").is_ok());
        assert!(validate_range(-50.0, -36.0, -6.0, "Target").is_err());
        assert!(validate_range(f64::NAN, 0.0, 2.0, "Attack").is_err());
    }

    #[test]
    fn split_and_merge_preserve_words_and_bounds() {
        let project = sample_project();
        let (split, right_id) = split_caption_item(&project, "c1", Some(1), None).unwrap();
        assert_eq!(split.tracks[0].items.len(), 2);
        let left = &split.tracks[0].items[0];
        let right = &split.tracks[0].items[1];
        assert_eq!(right.id, right_id);
        assert_eq!(left.end, right.start);
        assert_eq!(left.end, Time::from_millis(600));
        match (&left.content, &right.content) {
            (Content::Caption { text: lt, words: lw, .. }, Content::Caption { text: rt, words: rw, .. }) => {
                assert_eq!(lt, "Hello");
                assert_eq!(lw.len(), 1);
                assert_eq!(rt, "world today");
                assert_eq!(rw[0].start, Time::ZERO);
                assert_eq!(rw[1].end, Time::from_millis(1400));
            }
            _ => panic!("expected captions"),
        }

        // Cannot split at index 0
        assert!(split_caption_item(&project, "c1", Some(0), None).is_err());

        // Merge back
        let (merged, kept_id) = merge_caption_items(&split, &["c1".into(), right_id]).unwrap();
        assert_eq!(kept_id, "c1");
        assert_eq!(merged.tracks[0].items.len(), 1);
        match &merged.tracks[0].items[0].content {
            Content::Caption { text, words, .. } => {
                assert_eq!(text, "Hello world today");
                assert_eq!(words.len(), 3);
                assert_eq!(words[2].end, Time::from_millis(2000));
            }
            _ => panic!("expected caption"),
        }
    }

    #[test]
    fn a_number_stays_in_the_range_that_the_phone_is_told() {
        for limit in LIMITS {
            assert!(limit.min < limit.max && (limit.min..=limit.max).contains(&limit.default) && limit.step > 0., "{}", limit.id);
            assert_eq!(number(&json!({}), "value", limit.id).unwrap(), limit.default);
            assert!(number(&json!({"value": limit.max + limit.step}), "value", limit.id).is_err());
        }
    }

    #[test]
    fn the_usual_filler_words_are_not_a_custom_list() {
        assert_eq!(custom_fillers(&DEFAULT_FILLERS.join(", ")), None, "the command then still checks what a word means");
        assert_eq!(custom_fillers("Right, like,um , uh,basically,actually,okay,yeah,You Know,i would say,"), None);
        assert_eq!(custom_fillers(" , "), None);
        assert_eq!(custom_fillers("um, so to say").as_deref(), Some("um,so to say"));
    }

    fn words(project: &Project) -> Vec<Word> {
        match &project.tracks[0].items[0].content { Content::Caption { words, .. } => words.clone(), _ => panic!("expected a caption") }
    }

    fn change(project: &Project, index: usize, shown: &Word, edit: &WordEdit) -> Result<Vec<Word>> {
        let set = word_change(project, "c1", index, shown, edit)?;
        Ok(words(&prepare_project_edit(project, &Op::Patch { item: "c1".into(), set })?.project))
    }

    #[test]
    fn word_edits_change_only_the_word_that_was_shown() {
        let project = sample_project();
        let shown = words(&project);
        let texts = |words: &[Word]| words.iter().map(|word| word.text.clone()).collect::<Vec<_>>().join("|");
        assert_eq!(texts(&change(&project, 1, &shown[1], &WordEdit::Text("there".into())).unwrap()), "Hello|there|today");
        assert_eq!(texts(&change(&project, 0, &shown[0], &WordEdit::Merge(shown[1].clone())).unwrap()), "Hello world|today");
        let split = change(&project, 2, &shown[2], &WordEdit::Split).unwrap();
        assert_eq!(texts(&split), "Hello|world|to|day");
        assert_eq!(split[2].end, split[3].start);

        // Meanwhile another word came first, or the caption got shorter.
        for (index, word) in [(0, &shown[1]), (3, &shown[2])] {
            assert!(change(&project, index, word, &WordEdit::Text("wrong".into())).is_err());
        }
        let mut stale = shown[1].clone();
        stale.end = Time(stale.end.0 - 1);
        assert!(change(&project, 1, &stale, &WordEdit::Split).is_err());
        assert!(change(&project, 0, &shown[0], &WordEdit::Merge(shown[2].clone())).is_err(), "the neighbour changed");
        assert!(change(&project, 2, &shown[2], &WordEdit::Merge(shown[2].clone())).is_err(), "no neighbour");
        assert!(change(&project, 0, &shown[0], &WordEdit::Text("  ".into())).is_err());
    }

    #[test]
    fn word_times_move_by_one_frame_or_to_a_typed_time() {
        let project = sample_project();
        let shown = words(&project);
        let frame = Time::of_frame(1, 30);
        let later = change(&project, 2, &shown[2], &WordEdit::Nudge { end: false, frames: 1 }).unwrap();
        assert_eq!(later[2].start, shown[2].start + frame);
        let touching = change(&project, 1, &shown[1], &WordEdit::Nudge { end: true, frames: 5 }).unwrap();
        assert_eq!(touching[1].end, shown[2].start, "a word stops at its neighbour");
        let typed = change(&project, 1, &shown[1], &WordEdit::Time { end: true, seconds: "0.925".into() }).unwrap();
        assert_eq!(typed[1].end, Time::from_millis(925));
        for bad in ["-1", "soon", "NaN"] {
            assert!(change(&project, 1, &shown[1], &WordEdit::Time { end: true, seconds: bad.into() }).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_word_from_the_phone_is_read_like_the_macs_own() {
        let word = word_param(&json!({"text": "Hello", "start": 0, "end": 423_360_000})).unwrap();
        assert_eq!(word, words(&sample_project())[0]);
        assert!(word_edit(&json!({"action": "start", "frames": -1})).is_ok());
        assert!(word_edit(&json!({"action": "start"})).is_err() && word_edit(&json!({"action": "merge"})).is_err());
    }

    #[test]
    fn failed_transcriptions_are_sorted_by_what_helps() {
        let kind = |detail: &str| failure_kind(&json!({"detail": detail})).unwrap()["kind"].clone();
        assert_eq!(kind("Whisper model not installed: /models/x"), "model");
        assert_eq!(kind("Whisper model download failed: Whisper model checksum mismatch. Nothing was installed."), "download");
        assert_eq!(kind("Source media is missing: a.mp4"), "media");
        assert_eq!(kind("Transcription failed: something else"), "other");
    }

    /// A service with one saved project of two captions, as a phone would open it.
    fn two_captions() -> Project {
        let mut project = sample_project();
        let mut second = project.tracks[0].items[0].clone();
        second.id = "c2".into();
        (second.start, second.end) = (Time::from_millis(3000), Time::from_millis(5000));
        project.tracks[0].items.push(second);
        project
    }

    fn open_project() -> (Arc<Remote>, PreviewCache) { open(two_captions()) }

    fn open(project: Project) -> (Arc<Remote>, PreviewCache) {
        let scratch = PreviewCache::new(true).unwrap();
        let dir = scratch.path.join("test.plastic");
        project.save_new(&dir).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let session = Arc::new(session::Session::open("p", &dir).unwrap());
        lock(&remote.sessions).insert("p".into(), session);
        (remote, scratch)
    }

    fn ask(remote: &Arc<Remote>, method: &str, op: &str, mut params: Value) -> Result<Value> {
        params["project"] = json!("p");
        params["op"] = json!(op);
        call(remote, method, &params).expect("a known method")
    }

    fn presets(remote: &Arc<Remote>) -> Vec<String> {
        let (project, _) = remote.session("p").unwrap().project();
        project.tracks[0].items.iter().map(|item| match &item.content {
            Content::Caption { style, .. } => style.preset.clone(), _ => panic!("expected a caption"),
        }).collect()
    }

    #[test]
    fn the_preset_notice_takes_back_the_preset_and_nothing_else() {
        let (remote, _scratch) = open_project();
        let all = json!({"item": "c1", "all": true, "preset": "classic"});
        let applied = ask(&remote, "edit.captions.preset", "op-preset-1", all.clone()).unwrap();
        assert_eq!((presets(&remote), &applied["selected"]), (vec!["classic".to_owned(); 2], &json!("c1")));

        // A later edit is never the one that goes.
        let text = |op: &str, old: &str, new: &str| ask(&remote, "edit.captions.text", op, json!({"item": "c1", "old": old, "text": new}));
        text("op-text-01", "Hello world today", "Hello there today").unwrap();
        let named = json!({"revision": applied["revision"]});
        assert!(ask(&remote, "edit.captions.preset_undo", "op-undo-01", named).is_err());
        assert!(text("op-text-02", "Hello world today", "Lost").is_err(), "the caption changed since it was shown");
        remote.session("p").unwrap().step(&remote, "op-undo-02", true, None).unwrap();

        // Sent again after a lost answer, it still undoes once.
        let applied = ask(&remote, "edit.captions.preset", "op-preset-2", json!({"item": "c1", "all": true, "preset": "classic-v2"})).unwrap();
        assert_eq!(presets(&remote), ["classic-v2"; 2]);
        let named = json!({"revision": applied["revision"]});
        for _ in 0..2 { ask(&remote, "edit.captions.preset_undo", "op-undo-03", named.clone()).unwrap(); }
        assert_eq!(presets(&remote), ["classic"; 2]);
    }

    #[test]
    fn a_preset_kept_on_one_caption_is_one_undo_step() {
        let (remote, _scratch) = open_project();
        let applied = ask(&remote, "edit.captions.preset", "op-preset-1", json!({"item": "c2", "all": true, "preset": "classic"})).unwrap();
        let only = json!({"item": "c2", "preset": "classic", "revision": applied["revision"]});
        for _ in 0..2 { ask(&remote, "edit.captions.preset_only", "op-only-01", only.clone()).unwrap(); }
        assert_eq!(presets(&remote), ["classic-v2", "classic"]);
        remote.session("p").unwrap().step(&remote, "op-undo-01", true, None).unwrap();
        assert_eq!(presets(&remote), ["classic-v2"; 2]);
        assert!(remote.session("p").unwrap().step(&remote, "op-undo-02", true, None).is_err(), "nothing else was done");
    }

    #[test]
    fn word_edits_answer_with_the_words_for_the_next_tap() {
        let (remote, _scratch) = open_project();
        let nudge = |op: &str, word: &Value| ask(&remote, "edit.captions.word", op, json!({"item": "c1", "index": 2, "word": word, "action": "start", "frames": 1}));
        let first = nudge("op-word-01", &json!({"text": "today", "start": Time::from_millis(1200).0, "end": Time::from_millis(2000).0})).unwrap();
        let second = nudge("op-word-02", &first["words"][2]).unwrap();
        assert_eq!(second["words"][2]["start"], json!(Time::from_millis(1200).0 + 2 * Time::of_frame(1, 30).0));
        assert!(nudge("op-word-03", &first["words"][2]).is_err(), "an old word is refused");
        let draft = ask(&remote, "captions.text_draft", "op-unused", json!({"item": "c1", "text": "Hello you"})).unwrap();
        assert_eq!(draft["ops"][0]["set"]["text"], "Hello you");
    }

    #[test]
    fn a_range_is_cut_only_while_its_captions_are_where_they_were() {
        let (remote, _scratch) = open_project();
        let range = |start: i64, end: i64| json!({"first": "c1", "last": "c1", "start": start, "end": Time::from_millis(end).0});
        assert!(ask(&remote, "edit.transcript.remove_range", "op-range-1", range(0, 1900)).is_err());
        ask(&remote, "edit.transcript.remove_range", "op-range-2", range(0, 2000)).unwrap();
        let (project, _) = remote.session("p").unwrap().project();
        assert_eq!(project.tracks[0].items.iter().map(|item| (item.id.as_str(), item.start)).collect::<Vec<_>>(), [("c2", Time::from_millis(1000))]);
    }

    #[test]
    fn a_cut_can_start_and_end_with_a_word() {
        let (remote, _scratch) = open_project();
        let words = |remote: &Arc<Remote>| remote.session("p").unwrap().project().0.tracks[0].items.iter().map(|item| match &item.content {
            Content::Caption { words, .. } => words.iter().map(|word| word.text.clone()).collect::<Vec<_>>().join(" "), _ => String::new(),
        }).collect::<Vec<_>>();
        let (project, _) = remote.session("p").unwrap().project();
        let Content::Caption { words: before, .. } = &project.tracks[0].items[0].content else { panic!("expected a caption") };
        let (word, start) = (before[1].clone(), project.tracks[0].items[0].start);
        let range = json!({"first": "c1", "last": "c1", "start": (start + word.start).0, "end": (start + word.end).0});
        let mut inside = range.clone();
        inside["start"] = json!((start + word.start).0 + 1);
        assert!(ask(&remote, "edit.transcript.remove_range", "op-word-cut-0", inside).is_err(), "not where a word starts");
        ask(&remote, "edit.transcript.remove_range", "op-word-cut-1", range).unwrap();
        let after = words(&remote).join(" ");
        assert!(!after.starts_with(&words_of(before)), "{after}");
        let left: usize = after.split(' ').filter(|text| *text == word.text).count();
        assert_eq!(left, 1, "only the second caption still says it: {after}");
    }

    #[test]
    fn remove_range_refuses_when_a_locked_music_track_would_be_shortened() {
        let (remote, _scratch) = open_project();
        let session = remote.session("p").unwrap();
        let end = Time::from_millis(10_000);
        session.change(&remote, "op-add-locked-music", "Add locked music", |p| {
            let mut next = p.clone();
            next.media.insert("song".into(), plastic_core::model::Media {
                name: "song.m4a".into(), path: "song.m4a".into(), kind: plastic_core::model::MediaKind::Audio { duration: end },
            });
            next.tracks.push(plastic_core::model::Track {
                id: "music".into(), name: "Music".into(), kind: plastic_core::model::TrackKind::Audio,
                visible: true, muted: false, locked: true, solo: false, unsupported: Default::default(),
                items: vec![plastic_core::model::Item {
                    id: "s1".into(), name: "song.m4a".into(), start: Time::ZERO, end, hidden: false, z_index: 0.0,
                    unsupported: Default::default(),
                    content: plastic_core::model::Content::Audio {
                        media: "song".into(), src_in: Time::ZERO, gain: plastic_core::model::Gain::UNITY, speed: Default::default(),
                    },
                }],
            });
            Ok((next, None))
        }).unwrap();
        let range = json!({"first": "c1", "last": "c1", "start": 0, "end": Time::from_millis(2000).0});
        let err = ask(&remote, "edit.transcript.remove_range", "op-locked-cut", range).unwrap_err();
        assert!(format!("{err:#}").contains("locked track"), "{err:#}");
    }

    fn words_of(words: &[plastic_core::model::Word]) -> String { words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ") }

    #[test]
    fn find_replace_respects_case_and_whole_word() {
        assert_eq!(
            replace_in_text("Cat and scatter and cat", "cat", "dog", false, true),
            ("dog and scatter and dog".into(), 2)
        );
        assert_eq!(
            replace_in_text("Cat and cat", "cat", "dog", true, true),
            ("Cat and dog".into(), 1)
        );
        // Lowercasing İ grows by a byte and ẞ shrinks by one, so byte positions of the two texts differ.
        assert_eq!(replace_in_text("İẞ cat", "CAT", "dog", false, true), ("İẞ dog".into(), 1));
        assert_eq!(
            replace_in_text("scatter", "cat", "dog", false, false),
            ("sdogter".into(), 1)
        );
    }

    #[test]
    fn exports_srt_vtt_and_txt_matching_cli_format() {
        let project = sample_project();
        let (srt, count) = export_captions_text(&project, "srt", 2).unwrap();
        assert_eq!(count, 2);
        assert!(srt.starts_with("1\n00:00:00,000 --> 00:00:01,200\nHello world\n\n"));
        assert!(srt.contains("2\n00:00:01,200 --> 00:00:02,000\ntoday\n\n"));

        let (vtt, _) = export_captions_text(&project, "vtt", 6).unwrap();
        assert_eq!(vtt, "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nHello world today\n\n");

        let (txt, _) = export_captions_text(&project, "txt", 6).unwrap();
        assert_eq!(txt, "Hello world today\n");

        assert!(export_captions_text(&project, "ass", 6).is_err());
    }

    #[test]
    fn preset_sample_renders_nonempty_jpeg() {
        let bytes = render_preset_sample("classic-v2").unwrap();
        assert!(bytes.len() > 500);
        assert_eq!(&bytes[0..2], &[0xFF, 0xD8]);
    }

    #[test]
    fn preset_only_handles_max_op_id_and_retries_preserve_extra_fields() {
        let (remote, _scratch) = open_project();
        let step_params = json!({"item": "c1", "delta": 1, "all": true});
        let first = ask(&remote, "edit.captions.preset_step", "op-step-retry-01", step_params.clone()).unwrap();
        let retry = ask(&remote, "edit.captions.preset_step", "op-step-retry-01", step_params).unwrap();
        assert_eq!(first["preset"], retry["preset"]);
        assert_eq!(first["count"], json!(2));
        assert_eq!(retry["count"], json!(2));

        // 64-char op ID works on preset_only (previously overflowed via "{op}-u").
        let max_op = "x".repeat(64);
        let only = json!({"item": "c2", "preset": first["preset"], "revision": first["revision"]});
        ask(&remote, "edit.captions.preset_only", &max_op, only.clone()).unwrap();
        ask(&remote, "edit.captions.preset_only", &max_op, only).unwrap();
        assert_eq!(presets(&remote)[0], "classic-v2");
        assert_eq!(presets(&remote)[1], first["preset"].as_str().unwrap());

        // Oversized replacement text is rejected.
        let huge = "a".repeat(2500);
        assert!(ask(&remote, "edit.captions.find_replace", "op-huge-0001", json!({"find": "Hello", "replace": huge})).is_err());
        assert!(word_edit(&json!({"action": "text", "text": "b".repeat(2500)})).is_err());
    }

    #[test]
    fn all_captions_flag_updates_position_words_per_line_colors_and_reset_in_one_undo_step() {
        let (remote, _scratch) = open_project();
        // Default (no `all`) touches only the named caption.
        ask(&remote, "edit.captions.position", "op-pos-one", json!({"item": "c1", "position": "top"})).unwrap();
        let positions = || remote.session("p").unwrap().project().0.tracks[0].items.iter().map(|i| match &i.content {
            Content::Caption { style, .. } => style.position, _ => panic!(),
        }).collect::<Vec<_>>();
        assert_eq!(positions(), [Some(CaptionPosition::Top), None]);

        // With `all: true`, every unlocked caption changes in one undo step.
        ask(&remote, "edit.captions.position", "op-pos-all", json!({"item": "c1", "position": "center", "all": true})).unwrap();
        assert_eq!(positions(), [Some(CaptionPosition::Center), Some(CaptionPosition::Center)]);
        remote.session("p").unwrap().step(&remote, "op-pos-undo", true, None).unwrap();
        assert_eq!(positions(), [Some(CaptionPosition::Top), None]);

        // Words per line with `all: true` re-segments every caption and preserves word times.
        ask(&remote, "edit.captions.words_per_line", "op-wpl-all", json!({"item": "c1", "count": 1, "all": true})).unwrap();
        {
            let (project, _) = remote.session("p").unwrap().project();
            for item in &project.tracks[0].items {
                let Content::Caption { words, style, .. } = &item.content else { panic!() };
                assert_eq!(style.segments.len(), 3);
                assert_eq!(style.segments[1].start, Time::from_millis(600));
                assert_eq!(style.segments[1].end, Time::from_millis(1200));
                assert_eq!(words[2].end, Time::from_millis(2000));
            }
        }
        remote.session("p").unwrap().step(&remote, "op-wpl-undo", true, None).unwrap();
        {
            let (project, _) = remote.session("p").unwrap().project();
            for item in &project.tracks[0].items {
                let Content::Caption { style, .. } = &item.content else { panic!() };
                assert!(style.segments.is_empty());
            }
        }

        // Colours with `all: true` and single-caption default.
        ask(&remote, "edit.captions.color", "op-col-all", json!({"item": "c1", "target": "text", "color": "#112233", "all": true})).unwrap();
        ask(&remote, "edit.captions.color", "op-col-bg", json!({"item": "c1", "target": "background", "color": "#00000080", "all": true})).unwrap();
        ask(&remote, "edit.captions.color", "op-col-spoken", json!({"item": "c1", "target": "spoken", "color": "#FF0000"})).unwrap();
        {
            let (project, _) = remote.session("p").unwrap().project();
            let c1 = match &project.tracks[0].items[0].content { Content::Caption { style, .. } => style, _ => panic!() };
            let c2 = match &project.tracks[0].items[1].content { Content::Caption { style, .. } => style, _ => panic!() };
            assert_eq!(c1.overrides.text_color.as_deref(), Some("#112233"));
            assert_eq!(c2.overrides.text_color.as_deref(), Some("#112233"));
            assert_eq!(c1.overrides.background_color.as_deref(), Some("#000000"));
            assert!(c1.overrides.background_opacity.is_some_and(|a| (a - 128. / 255.).abs() < 0.01));
            assert_eq!(c1.highlight, "#FF0000");
            assert_eq!(c2.highlight, "#FFFFFF");
        }
        assert!(ask(&remote, "edit.captions.color", "op-col-bad", json!({"item": "c1", "target": "text", "color": "not-hex"})).is_err());

        // Reset with `all: true` clears overrides on all unlocked captions in one undo step.
        ask(&remote, "edit.captions.reset", "op-reset-all", json!({"item": "c1", "all": true})).unwrap();
        {
            let (project, _) = remote.session("p").unwrap().project();
            for item in &project.tracks[0].items {
                let Content::Caption { style, .. } = &item.content else { panic!() };
                assert!(style.overrides.text_color.is_none());
            }
        }
        remote.session("p").unwrap().step(&remote, "op-reset-undo", true, None).unwrap();
        {
            let (project, _) = remote.session("p").unwrap().project();
            let c1 = match &project.tracks[0].items[0].content { Content::Caption { style, .. } => style, _ => panic!() };
            assert_eq!(c1.overrides.text_color.as_deref(), Some("#112233"));
        }
    }

    #[test]
    fn resetting_all_captions_also_turns_off_the_cutout_that_they_shared() {
        let mut project = two_captions();
        project.media = serde_json::from_value(json!({"m": {"type": "video", "name": "M", "path": "m.mp4", "duration": "10s",
            "width": 64, "height": 64, "has_audio": false}})).unwrap();
        project.tracks.push(serde_json::from_value(json!({"id": "v", "name": "Video", "kind": "video", "visible": true, "muted": false,
            "items": [{"id": "clip", "name": "clip", "type": "video", "media": "m", "src_in": 0, "start": 0, "end": Time::from_millis(5000).0,
                "audio": null, "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}}]})).unwrap());
        // A locked track keeps what it has.
        let mut locked = project.tracks[0].clone();
        (locked.id, locked.locked) = ("locked".into(), true);
        for item in &mut locked.items { item.id = format!("{}-locked", item.id); }
        project.tracks.insert(0, locked.clone());
        let (remote, _scratch) = open(project);
        let cutout = || match &remote.session("p").unwrap().project().0.tracks[2].items[0].content {
            Content::Video { look, .. } => look.source_mattes.as_ref().is_some_and(|mattes| mattes.subject_occlusion.is_some()),
            _ => panic!("expected the video"),
        };
        ask(&remote, "edit.captions.layer", "op-layer-all", json!({"behind": true, "all": true})).unwrap();
        assert!(cutout());
        ask(&remote, "edit.captions.reset", "op-reset-cut", json!({"all": true})).unwrap();
        assert!(!cutout(), "no caption is behind the subject now");
        assert_eq!(remote.session("p").unwrap().project().0.tracks[0], locked);
        remote.session("p").unwrap().step(&remote, "op-reset-back", true, None).unwrap();
        assert!(cutout());
    }

    #[test]
    fn a_word_without_a_length_still_shows() {
        let word = |text: &str, start, end| Word { text: text.into(), start: Time::from_millis(start), end: Time::from_millis(end) };
        let lines = |words: &[Word]| segments_for(words, 1).into_iter().map(|line| (line.text, line.start < line.end)).collect::<Vec<_>>();
        assert_eq!(lines(&[word("a", 0, 500), word("b", 500, 500), word("c", 500, 900)]), [("a".to_owned(), true), ("b c".to_owned(), true)]);
        assert_eq!(lines(&[word("a", 0, 500), word("b", 500, 500)]), [("a b".to_owned(), true)]);
    }

    #[test]
    fn cleanup_presets_match_normal_defaults_and_cut_pauses_checks_revision_and_bounds() {
        let normal = CLEANUP_PRESETS.iter().find(|p| p.id == "normal").unwrap();
        assert_eq!(normal.silence_db, LIMITS.iter().find(|l| l.id == "silence_db").unwrap().default);
        assert_eq!(normal.min_silence, LIMITS.iter().find(|l| l.id == "min_silence").unwrap().default);
        assert_eq!(normal.pad, LIMITS.iter().find(|l| l.id == "pad").unwrap().default);

        let (remote, _scratch) = open_project();
        let rev = remote.session("p").unwrap().summary()["revision"].as_str().unwrap().to_owned();
        // Wrong revision refused.
        assert!(ask(&remote, "edit.transcript.cut_pauses", "op-cut-badrev", json!({
            "revision": "stale-rev", "ranges": [{"from": 0.0, "to": 1.0}],
        })).is_err());
        // Out-of-bounds range refused.
        assert!(ask(&remote, "edit.transcript.cut_pauses", "op-cut-oob", json!({
            "revision": rev, "ranges": [{"from": 0.0, "to": 99.0}],
        })).is_err());
        // A pause at either end of the mix can reach a little past the project.
        let edges = parse_pause_ranges(&remote.session("p").unwrap().project().0, &json!([{"from": -0.0013, "to": 0.5}, {"from": 4.5, "to": 5.02}])).unwrap();
        assert_eq!(edges, [(Time::ZERO, Time::from_millis(500)), (Time::from_millis(4500), Time::from_millis(5000))]);
        // Valid selected pauses cut in one undo step, retry is idempotent even after revision moved on.
        let req = json!({"revision": rev, "ranges": [{"from": 0.0, "to": 1.0}, {"from": 2.0, "to": 3.0}]});
        ask(&remote, "edit.transcript.cut_pauses", "op-cut-ok", req.clone()).unwrap();
        ask(&remote, "edit.transcript.cut_pauses", "op-cut-ok", req).unwrap();
        assert_eq!(remote.session("p").unwrap().project().0.duration(), Time::from_millis(3000));
        remote.session("p").unwrap().step(&remote, "op-cut-undo", true, None).unwrap();
        assert_eq!(remote.session("p").unwrap().project().0.duration(), Time::from_millis(5000));
    }
}

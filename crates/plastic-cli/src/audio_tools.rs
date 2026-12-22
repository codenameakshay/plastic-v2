//! `plastic audio silence` and `plastic audio waveform`: look at one media file's sound without touching the project.

use anyhow::{Context, Result, bail};
use plastic_core::model::Project;
use plastic_core::time::Time;
use serde_json::json;
use std::path::{Path, PathBuf};

pub struct SourceFile<'a> {
    pub id: Option<&'a str>,
    pub path: PathBuf,
}

impl SourceFile<'_> {
    pub fn output_stem(&self) -> String {
        if let Some(id) = self.id { return id.into(); }
        let stem: String = self.path.file_stem().unwrap_or_default().to_string_lossy().chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let stem = stem.trim_matches('-');
        if stem.is_empty() { "audio".into() } else { stem.into() }
    }
}

pub fn resolve_source<'a>(p: &'a Project, dir: &Path, arg: &str) -> Result<SourceFile<'a>> {
    if let Some((id, _)) = p.media.get_key_value(arg).or_else(|| p.media.iter().find(|(_, m)| m.name == arg)) {
        let path = p.media_path(dir, id).with_context(|| format!("media {id} has no file"))?;
        return Ok(SourceFile { id: Some(id), path });
    }
    let mut path = PathBuf::from(crate::shellexpand_home(arg));
    if path.is_relative() && !path.is_file() { path = dir.join(path); }
    if !path.is_file() {
        bail!("{arg} is neither a media id or name in this project nor a file");
    }
    let canonical = path.canonicalize()?;
    let id = p.media.keys().find(|id| {
        p.media_path(dir, id).and_then(|file| file.canonicalize().ok()).as_ref() == Some(&canonical)
    }).map(String::as_str);
    Ok(SourceFile { id, path })
}

pub fn source_file(p: &Project, dir: &Path, arg: &str) -> Result<PathBuf> {
    Ok(resolve_source(p, dir, arg)?.path)
}

/// Store the component removed by voice cleanup on the same sample clock.
pub fn cleanup_residual(input: &Path, voice: &Path, out: &Path) -> Result<()> {
    use std::ffi::OsStr;
    crate::media_tools::ffmpeg([
        OsStr::new("-v"), "error".as_ref(), "-i".as_ref(), input.as_os_str(),
        "-i".as_ref(), voice.as_os_str(), "-filter_complex".as_ref(),
        "[0:a:0]aresample=48000,aformat=channel_layouts=stereo[ref];[1:a:0]volume=-1[neg];[ref][neg]amix=inputs=2:normalize=0:duration=first".as_ref(),
        "-c:a".as_ref(), "pcm_f32le".as_ref(), out.as_os_str(),
    ])?;
    Ok(())
}

/// Dead air in source seconds: the detector's ranges, and the padded `cuts` that `jumpcut` would make from them.
pub fn silence(file: &Path, threshold_db: f32, min_secs: f32, pad: f64) -> Result<serde_json::Value> {
    crate::validate_jumpcut_options(threshold_db, min_secs, pad)?;
    let silences = plastic_media::silence::detect_silence(file, threshold_db, min_secs)?;
    let pairs = |v: &[(f64, f64)]| v.iter().map(|&(from, to)| json!({ "from": from, "to": to })).collect::<Vec<_>>();
    Ok(json!({
        "file": file,
        "threshold_db": threshold_db,
        "min_seconds": min_secs,
        "silences": pairs(&silences),
        "pad": pad,
        "cuts": pairs(&plastic_media::silence::cuts_from_silence(&silences, pad)),
    }))
}

const BACKGROUND: [u8; 4] = [24, 24, 28, 255];
const INK: [u8; 4] = [120, 200, 255, 255];

/// RGBA pixels: one column per peak pair, drawn from its max down to its min around the middle row.
/// Every column keeps at least the middle pixel, so silence is a flat line.
pub fn draw_waveform(peaks: &[(f32, f32)], height: u32) -> Vec<u8> {
    let (w, h) = (peaks.len(), height as usize);
    let mut rgba = BACKGROUND.repeat(w * h);
    let mid = (h - 1) as f32 / 2.0;
    for (x, &(lo, hi)) in peaks.iter().enumerate() {
        let top = (mid - hi.max(0.0) * mid).round() as usize;
        let bottom = (mid - lo.min(0.0) * mid).round() as usize;
        let (centre, top, bottom) = (mid.round() as usize, top.min(h - 1), bottom.min(h - 1));
        for y in top.min(centre)..=bottom.max(centre) {
            rgba[(y * w + x) * 4..][..4].copy_from_slice(&INK);
        }
    }
    rgba
}

pub fn waveform(file: &Path, out: &Path, width: u32, height: u32, range: Option<(f64, f64)>) -> Result<serde_json::Value> {
    if !(1..=16_384).contains(&width) || !(1..=8_192).contains(&height) {
        bail!("--width must be 1..16384 and --height 1..8192");
    }
    let peaks = plastic_media::loudness::waveform_peaks(file, range, width as usize)?;
    crate::write_png(out, width, height, &draw_waveform(&peaks, height))?;
    Ok(json!({ "out": out, "width": width, "height": height, "from": range.map(|r| r.0), "to": range.map(|r| r.1) }))
}

/// Puts a marker on each beat that the clips of `file` play, in place of their earlier beat markers.
/// Returns the timeline seconds. Reversed clips are skipped: their beats do not land where they sound.
pub fn mark_beats(p: &mut Project, dir: &Path, file: &Path, beats: &[plastic_media::beats::Beat]) -> Result<Vec<f64>> {
    use plastic_core::model::{Content, Marker};
    let media: Vec<String> = p.media.keys().filter(|id| p.media_path(dir, id).is_some_and(|path| path == file)).cloned().collect();
    let mut times = Vec::new();
    for item in p.tracks.iter().flat_map(|t| &t.items) {
        let (Content::Audio { media: id, src_in, speed, .. } | Content::Video { media: id, src_in, speed, .. }) = &item.content else { continue };
        if !media.contains(id) || speed.reverse { continue; }
        for beat in beats {
            let at = Time::try_from_secs(beat.time).context("beat time")?;
            if at < *src_in { continue; }
            if let Some(at) = speed.local_at(at - *src_in).map(|local| item.start + local).filter(|at| *at < item.end) {
                times.push(at);
            }
        }
    }
    anyhow::ensure!(!times.is_empty(), "no beat of this media plays on the timeline; place it first, or drop --markers to list its beats");
    times.sort();
    times.dedup_by(|a, b| (*a - *b).0 < Time::from_millis(20).0);
    p.markers.retain(|marker| !marker.id.starts_with("beat-"));
    for (n, at) in times.iter().enumerate() {
        p.markers.push(Marker { id: format!("beat-{}", n + 1), at: *at, name: format!("Beat {}", n + 1) });
    }
    p.markers.sort_by_key(|marker| marker.at);
    Ok(times.iter().map(|at| at.secs()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink_rows(rgba: &[u8], w: usize, x: usize, h: usize) -> usize {
        (0..h).filter(|y| rgba[(y * w + x) * 4..][..4] == INK).count()
    }

    #[test]
    fn silence_is_one_flat_pixel_and_a_loud_column_spans_its_peaks() {
        let rgba = draw_waveform(&[(0.0, 0.0), (-0.5, 0.5), (-1.0, 1.0)], 21);
        assert_eq!(ink_rows(&rgba, 3, 0, 21), 1);
        assert!(rgba[(10 * 3) * 4..][..4] == INK, "the flat line sits on the middle row");
        assert_eq!(ink_rows(&rgba, 3, 1, 21), 11);
        assert_eq!(ink_rows(&rgba, 3, 2, 21), 21);
    }
}

//! Resolve TSX color matches against actual media without saving the candidate.
#[cfg(test)]
mod r3_color_reference;

use std::{
    collections::{BTreeMap, btree_map::Entry},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use anyhow::{Context, Result, bail};
use plastic_core::{
    color::LutStage,
    grade::{distance, match_editable, measure},
    model::{Content, Crop, Item, MediaKind, Project, Transform},
    plan::{Source, plan_frame},
    time::Time,
    tsx::{GradeMatch, GradeReference, MatchedGrade},
};

use crate::export::{Frames, premultiply};

const SAMPLE_EDGE: u32 = 160;

/// This performs no project I/O other than reading source media. Call it
/// from both source check and source apply before the caller publishes.
pub fn resolve(
    project: &mut Project,
    dir: &Path,
    id: &str,
    request: &GradeMatch,
) -> Result<MatchedGrade> {
    let (track, item) = plastic_core::ops::find(project, id).context("match target disappeared")?;
    let target = &project.tracks[track].items[item];
    if target.hidden || !project.tracks[track].visible {
        bail!("match target {id} is hidden");
    }
    let adjustment = matches!(target.content, Content::Adjustment { .. });
    let fps = project.canvas.fps;
    let start = target.start.frame_ceil(fps);
    let end = target.end.frame_ceil(fps);
    if start >= end {
        bail!("match target {id} has no output frames");
    }
    let mut samples = Vec::new();
    for i in 0..5 {
        let k = start + ((end - start) * (2 * i + 1) / 10).min(end - start - 1);
        let picture = if adjustment {
            top_picture(project, k, track + 1)
        } else {
            Some((track, item))
        };
        if let Some((ti, ii)) = picture
            && !samples.contains(&(k, ti, ii))
        {
            samples.push((k, ti, ii));
        }
    }
    if samples.is_empty() {
        bail!("no visible video or image under adjustment {id} at the sample times");
    }

    let reference = match &request.reference {
        GradeReference::Media { reference, at } => media_reference(project, dir, reference, *at)?,
        GradeReference::Timeline { frame } => {
            if !(0.0..project.duration().secs()).contains(frame) {
                bail!("reference frame {frame} is outside the timeline");
            }
            let at = Time::try_from_secs(*frame).context("reference time is out of range")?;
            // Use the frame already on screen at this time, not the next
            // frame, which can be a different shot or past the timeline.
            let k = (at.0 / Time::of_frame(1, fps).0) as u64;
            let (ti, ii) = top_picture(project, k, 0)
                .with_context(|| format!("no visible video or image at reference frame {frame}"))?;
            sample_renderer(
                project,
                dir,
                ti,
                ii,
                SampleGrades::Reference {
                    track,
                    target,
                    at: Time::of_frame(k, fps),
                },
            )?
            .render(k)?
            .to_vec()
        }
    };
    let reference_stats = measure(&reference, (reference.len() / 4) as u32, 1);
    let render = |p: &Project, pre_fit: bool| -> Result<Vec<u8>> {
        let mut rgba = Vec::new();
        let mut renderers = BTreeMap::new();
        for &(k, ti, ii) in &samples {
            let e = match renderers.entry((ti, ii)) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => e.insert(sample_renderer(
                    p,
                    dir,
                    ti,
                    ii,
                    SampleGrades::Target {
                        track,
                        omit_fit: pre_fit.then_some(id),
                    },
                )?),
            };
            rgba.extend_from_slice(e.render(k)?);
        }
        Ok(rgba)
    };
    let score = |pixels: &[u8]| {
        distance(
            &measure(pixels, (pixels.len() / 4) as u32, 1),
            &reference_stats,
        )
    };
    let before = score(&render(project, false)?);
    if request.strength == 0.0 {
        return Ok(MatchedGrade {
            item: id.into(),
            distance_before: before,
            distance_after: before,
        });
    }
    let bare = render(project, true)?;
    // Preserve the two-dimensional stride of the optimizer's sample, even
    // when consecutive frames have different media sizes.
    let (w, h) = (SAMPLE_EDGE, (bare.len() / 4) as u32 / SAMPLE_EDGE);
    let (wheels, curves) = match_editable(&bare, w, h, &reference, request.strength);
    let mut candidate = project.clone();
    match &mut candidate.tracks[track].items[item].content {
        Content::Video { look, .. } | Content::Image { look, .. } => {
            look.grade = Some(wheels);
            look.color.curves = Some(curves);
        }
        Content::Adjustment { grade, .. } => {
            grade.wheels = Some(wheels);
            grade.curves = Some(curves);
        }
        _ => bail!("match target {id} is not a clip, image or color adjustment"),
    }
    let after = score(&render(&candidate, false)?);
    *project = candidate;
    Ok(MatchedGrade {
        item: id.into(),
        distance_before: before,
        distance_after: after,
    })
}

fn top_picture(project: &Project, k: u64, first_track: usize) -> Option<(usize, usize)> {
    plan_frame(project, k)
        .iter()
        .rev()
        .filter(|layer| matches!(layer.source, Source::Video { .. } | Source::Image { .. }))
        .filter_map(|layer| plastic_core::ops::find(project, &layer.item.id))
        .find(|(ti, _)| *ti >= first_track)
}

enum SampleGrades<'a> {
    Target {
        track: usize,
        omit_fit: Option<&'a str>,
    },
    Reference {
        track: usize,
        target: &'a Item,
        at: Time,
    },
}

impl<'a> SampleGrades<'a> {
    fn omit_fit(&self) -> Option<&'a str> {
        match self {
            Self::Target { omit_fit, .. } => *omit_fit,
            Self::Reference { .. } => None,
        }
    }

    fn includes_adjustment(&self, index: usize, item: &Item) -> bool {
        match self {
            Self::Target { track, .. } => index >= *track,
            Self::Reference { track, target, at } => {
                // The timeline reference sampler uses a half-open grade range even
                // when the normal frame planner holds the adjustment's end frame.
                (item.start <= *at && *at < item.end)
                    && item.id != target.id
                    && !(index < *track && item.start < target.end && target.start < item.end)
            }
        }
    }
}

fn sample_renderer(
    project: &Project,
    dir: &Path,
    ti: usize,
    ii: usize,
    grades: SampleGrades<'_>,
) -> Result<Frames> {
    let omit_fit = grades.omit_fit();
    let mut isolated = project.clone();
    let selected = &mut isolated.tracks[ti].items[ii];
    let selected_id = selected.id.clone();
    let (media, look) = match &mut selected.content {
        Content::Video { media, look, .. } | Content::Image { media, look } => {
            (media.clone(), look)
        }
        _ => bail!("sample is not a video or image"),
    };
    look.transform = Transform::default();
    look.crop = Crop::default();
    look.keyframes.clear();
    look.transition_in = None;
    look.transition_out = None;
    look.matte = None;
    look.opacity = 1.0;
    look.blur = 0.0;
    look.radius_px = 0.0;
    let strip_lut = |color: &mut plastic_core::model::ColorWork| {
        color.curves = None;
        color.preset = None;
        if color
            .lut
            .as_ref()
            .is_some_and(|l| l.stage != LutStage::Input)
        {
            color.lut = None;
        }
    };
    if omit_fit == Some(selected_id.as_str()) {
        look.grade = None;
        strip_lut(&mut look.color);
    }
    // New path references can still have provisional canvas dimensions until
    // the source adapter finishes ingest. Probe the actual sampling geometry.
    let path = isolated
        .media_path(dir, &media)
        .context("sample has no media")?;
    let picture = plastic_media::probe::probe(&path)?
        .video
        .context("sample has no picture")?;
    let (width, height) = (picture.width, picture.height);
    match isolated.media.get_mut(&media).map(|m| &mut m.kind) {
        Some(MediaKind::Video { width, height, .. } | MediaKind::Image { width, height }) => {
            (*width, *height) = (picture.width, picture.height);
        }
        _ => bail!("sample has no picture"),
    }
    isolated.canvas.width = width;
    isolated.canvas.height = height;
    let dims = scale_to_fit(width, height);
    for (index, track) in isolated.tracks.iter_mut().enumerate() {
        track.items.retain_mut(|i| {
            if i.id == selected_id {
                return true;
            }
            if index < ti
                && grades.includes_adjustment(index, i)
                && let Content::Adjustment { grade, effects } = &mut i.content
            {
                effects.clear();
                if omit_fit == Some(i.id.as_str()) {
                    grade.wheels = None;
                    strip_lut(grade);
                }
                return true;
            }
            false
        });
    }
    Frames::new(Arc::new(isolated), dir, dims.0, dims.1)
}

fn scale_to_fit(w: u32, h: u32) -> (u32, u32) {
    let edge = u64::from(w.max(h).max(1));
    let fit = |v| (u64::from(v) * u64::from(SAMPLE_EDGE) / edge).max(1) as u32;
    (fit(w), fit(h))
}

fn media_reference(
    project: &Project,
    dir: &Path,
    reference: &str,
    at: Option<f64>,
) -> Result<Vec<u8>> {
    let path = if Path::new(reference).is_absolute() {
        PathBuf::from(reference)
    } else {
        let id = if project.media.contains_key(reference) {
            reference
        } else {
            let ids = |stem| {
                project
                    .media
                    .iter()
                    .filter(move |(_, m)| {
                        if stem {
                            Path::new(&m.name).file_stem().and_then(|s| s.to_str())
                                == Some(reference)
                        } else {
                            m.name == reference
                        }
                    })
                    .map(|(id, _)| id.as_str())
                    .collect::<Vec<_>>()
            };
            let mut found = ids(false);
            if found.is_empty() {
                found = ids(true);
            }
            match found.as_slice() {
                [id] => *id,
                [] => bail!("unknown reference media {reference:?}"),
                _ => bail!("ambiguous reference media {reference:?}; use its id"),
            }
        };
        project
            .media_path(dir, id)
            .context("reference has no file")?
    };
    let info = plastic_media::probe::probe(&path)
        .with_context(|| format!("probe reference {}", path.display()))?;
    let video = info.video.context("reference has no picture")?;
    if at.is_some_and(|t| t > 0.0 && t >= info.duration) {
        bail!("reference time is outside {}", path.display());
    }
    let hlg = video.is_hlg();
    let (w, h) = scale_to_fit(video.width, video.height);
    let (w, h) = if hlg {
        ((w & !1).max(2), (h & !1).max(2))
    } else {
        (w, h)
    };
    let times = if let Some(at) = at {
        vec![at]
    } else if info.duration > 0.1 {
        (0..8)
            .map(|i| info.duration * (f64::from(i) + 0.5) / 8.0)
            .collect()
    } else {
        vec![0.0]
    };
    let mut rgba = Vec::new();
    for time in times {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-nostdin", "-v", "error"]);
        if time > 0.0 {
            cmd.args(["-ss", &time.to_string()]);
        }
        let pix_fmt = if hlg { "nv12" } else { "rgba" };
        let expected_len = if hlg {
            w as usize * h as usize * 3 / 2
        } else {
            (w * h * 4) as usize
        };
        let output = cmd
            .arg("-i")
            .arg(&path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                &format!("scale={w}:{h}"),
                "-pix_fmt",
                pix_fmt,
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output()
            .context("decode color match reference")?;
        if !output.status.success() || output.stdout.len() != expected_len {
            bail!(
                "could not decode reference {} at {time}: {}",
                path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let frame = if hlg {
            plastic_media::matte::hlg_nv12_with_matte(&output.stdout, w, h, &[235], 1, 1, false)
        } else {
            let mut frame = output.stdout;
            premultiply(&mut frame);
            frame
        };
        rgba.extend(frame);
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{TemporaryPath, unique_sibling};
    use plastic_core::model::{Canvas, Media};
    use plastic_media::encode::{Codec, Encoder, EncoderConfig};

    #[test]
    fn media_reference_tone_maps_hlg_video() -> Result<()> {
        let dir = unique_sibling(&std::env::temp_dir().join("plastic-color-match-hlg"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };
        let out = dir.join("hlg.mp4");
        let cfg = EncoderConfig {
            width: 16,
            height: 16,
            fps: 30,
            audio: None,
            bitrate_mbps: 4,
            codec: Codec::Hevc,
            out: out.clone(),
            nv12: true,
            hlg: true,
        };
        let mut enc = Encoder::spawn(&cfg)?;
        let frame: Vec<u8> = std::iter::repeat_n(721u16, 16 * 16)
            .chain(std::iter::repeat_n(512u16, 16 * 8))
            .flat_map(|c| (c << 6).to_le_bytes())
            .collect();
        for _ in 0..5 {
            enc.write_frame(&frame)?;
        }
        enc.finish()?;
        let project = Project {
            id: "p".into(),
            name: "p".into(),
            canvas: Canvas { width: 16, height: 16, fps: 30, sample_rate: 48000 },
            media: BTreeMap::from([(
                "hlg".into(),
                Media {
                    name: "hlg".into(),
                    path: "hlg.mp4".into(),
                    kind: MediaKind::Video {
                        width: 16,
                        height: 16,
                        duration: Time::of_frame(5, 30),
                        has_audio: false,
                    },
                },
            )]),
            tracks: vec![],
            provenance: None,
            markers: Default::default(),
        };
        let rgba = media_reference(&project, &dir, "hlg", Some(0.0))?;
        assert_eq!(rgba.len(), (SAMPLE_EDGE * SAMPLE_EDGE * 4) as usize);
        let center = ((SAMPLE_EDGE / 2 * SAMPLE_EDGE + SAMPLE_EDGE / 2) * 4) as usize;
        let px = &rgba[center..center + 4];
        assert!(
            px[0].abs_diff(164) <= 4
                && px[1].abs_diff(164) <= 4
                && px[2].abs_diff(164) <= 4
                && px[3] == 255,
            "expected tone-mapped HLG ref white near 164, got {px:?}"
        );
        Ok(())
    }
}

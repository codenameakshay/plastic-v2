//! `plastic code check`: lint a graphic, then render frames across its duration, with no project involved.

use anyhow::{Context, Result, bail};
use plastic_core::model::{Content, Item, Look, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use plastic_render::export::{Frames, prerender_code};
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// A one-graphic project in memory; each `--asset name=file` becomes project media the graphic reads as `assets.<name>`.
fn scratch_project(source: String, (width, height): (u32, u32), fps: u32, duration: Time, asset_args: &[String]) -> Result<Project> {
    let mut media = BTreeMap::new();
    let mut assets = BTreeMap::new();
    for arg in asset_args {
        let (name, target, asset) = crate::parse_asset_arg(arg)?;
        let file = std::fs::canonicalize(crate::shellexpand_home(target)).with_context(|| format!("--asset {name}: no file {target}"))?;
        let kind = crate::probe_media_kind(&file)?;
        if !matches!(kind, MediaKind::Image { .. } | MediaKind::Video { .. }) {
            bail!("--asset {name}: {target} is not an image or video");
        }
        let id = format!("asset-{name}");
        media.insert(id.clone(), Media { name: file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), path: file, kind });
        assets.insert(name, asset.with_media(id));
    }
    media.insert("graphic".to_string(), Media { name: "graphic".into(), path: PathBuf::new(), kind: MediaKind::Code { source, width, height, assets } });
    let item = Item { id: "graphic".into(), name: "graphic".into(), start: plastic_core::time::Time::ZERO, end: duration, content: Content::Code { media: "graphic".into(), src_in: plastic_core::time::Time::ZERO, look: Look::default() }, hidden: false, z_index: 0.0, unsupported: Default::default() };
    Ok(Project {
        id: "code-check".into(),
        name: "code-check".into(),
        canvas: plastic_core::model::Canvas { width, height, fps, sample_rate: 48_000 },
        media,
        tracks: vec![Track { unsupported: Default::default(), id: "graphics".into(), name: "Graphics".into(), kind: TrackKind::Video, visible: true, muted: false, items: vec![item], locked: Default::default(), solo: Default::default() }],
        provenance: None,
        markers: Default::default(),
    })
}

/// Sample count, exact times (overriding the count when set), contact sheet and frame folder.
pub type Samples<'a> = (usize, &'a [f64], Option<&'a Path>, Option<&'a Path>);

pub fn check(file: &Path, duration: f64, size: (u32, u32), fps: u32, samples: Option<Samples<'_>>, asset_args: &[String]) -> Result<serde_json::Value> {
    if !duration.is_finite() || duration <= 0.0 {
        bail!("--duration must be a positive number of seconds");
    }
    let length = crate::checked_seconds(duration)?;
    if length <= Time::ZERO {
        bail!("--duration must be a positive number of seconds");
    }
    if samples.is_some_and(|(frames, at, _, _)| at.is_empty() && frames < 6) {
        bail!("--frames must be at least 6");
    }
    if let Some(t) = samples.iter().flat_map(|s| s.1).find(|t| !t.is_finite() || **t < 0.0 || **t > duration) {
        bail!("--at {t} is outside the {duration}s duration");
    }
    if size.0 == 0 || size.1 == 0 {
        bail!("--width and --height must be positive");
    }
    if fps == 0 || plastic_core::time::FLICKS_PER_SEC % i64::from(fps) != 0 {
        bail!("--fps must be positive and divide flicks per second (e.g. 24, 25, 30, 50, 60)");
    }
    let source = crate::read_source_arg(file)?;
    let findings = plastic_media::code::lint_source_findings(&crate::repo_root(), &source)
        .with_context(|| format!("graphic {}: lint unavailable", file.display()))?;
    if !findings.is_empty() {
        return Ok(json!({ "ok": false, "file": file, "findings": findings }));
    }

    let mut p = scratch_project(source, size, fps, length, asset_args)?;
    let dir = crate::TempDir::new()?;
    let cancel = plastic_media::cancel::Cancel::new();
    let Some((frames, at, sheet, out)) = samples else {
        let renderer = Frames::new(std::sync::Arc::new(p), &dir.0, size.0, size.1)?;
        let mut checker = plastic_media::code::CodeRenderer::spawn_for_check(&crate::repo_root(), &cancel, &dir.0)?;
        let retries = checker.open_for_check(&renderer.code_clip("graphic")?)?;
        return Ok(json!({ "ok": true, "file": file, "findings": findings, "compiled": true, "retries": retries }));
    };
    let frames_dir = out.map_or_else(|| dir.0.join("frames"), Path::to_path_buf);
    std::fs::create_dir_all(&frames_dir).with_context(|| format!("create {}", frames_dir.display()))?;
    let total = length.frame_ceil(fps).max(1);
    let mut blank_project = p.clone();
    blank_project.tracks.clear();
    let mut blank = Frames::new(std::sync::Arc::new(blank_project), &dir.0, size.0, size.1)?;
    blank.straight_alpha(true);
    let blank = blank.render(0)?.to_vec();

    // Pack the sparse source samples into one batch to keep a warm renderer.
    // Each one-frame item still reads the graphic at its original source time.
    let samples: Vec<u64> = if at.is_empty() {
        (0..frames as u64).map(|i| i * (total - 1) / (frames as u64 - 1)).collect()
    } else {
        at.iter().map(|t| ((t * f64::from(fps)).round() as u64).min(total - 1)).collect()
    };
    let count = samples.len() as u64;
    let graphic = p.tracks[0].items.pop().context("missing check graphic")?;
    p.tracks[0].items = samples.iter().enumerate().map(|(i, &source)| {
        let mut item = graphic.clone();
        item.id = format!("check-{i}");
        item.start = Time::of_frame(i as u64, fps);
        item.end = Time::of_frame(i as u64 + 1, fps);
        if let Content::Code { src_in, .. } = &mut item.content {
            *src_in = Time::of_frame(source, fps);
        }
        item
    }).collect();
    let mut renderer = Frames::new(std::sync::Arc::new(p), &dir.0, size.0, size.1)?;
    // Keep the graphic's own alpha: flattened onto black, a dark overlay looks like it drew nothing.
    renderer.straight_alpha(true);
    prerender_code(&mut renderer, 0..count, &crate::repo_root(), 1, &cancel)
        .context("render graphic check samples")?;
    let (mut report, mut tiles, mut labels) = (Vec::new(), Vec::new(), Vec::new());
    let mut names = HashSet::new();
    for (i, k) in samples.into_iter().enumerate() {
        let at = k as f64 / f64::from(fps);
        let rgba = renderer.render(i as u64).with_context(|| format!("graphic fails at {at:.2}s"))?.to_vec();
        let mut name = format!("frame-{at:.3}.png");
        if !names.insert(name.clone()) {
            let mut ordinal = i;
            loop {
                name = format!("frame-{at:.3}-{ordinal}.png");
                if names.insert(name.clone()) {
                    break;
                }
                ordinal += 1;
            }
        }
        let path = frames_dir.join(name);
        // Saved frames stay flattened over opaque black, as before; only the sheet shows a checkerboard.
        crate::write_png(&path, size.0, size.1, &flatten(&rgba, size.0, |_, _| 0))?;
        report.push(json!({ "at": at, "painted": rgba != blank, "frame": path }));
        if let Some((tile, label)) = sheet_tile(sheet, &dir.0, i, at, size, &rgba)? {
            tiles.push(tile);
            labels.push(label);
        }
    }
    if let Some(sheet) = sheet {
        crate::inspect::contact_sheet(&tiles, &labels, 3, 480, sheet)?;
    }
    let painted = report.iter().filter(|r| r["painted"] == true).count();
    Ok(json!({ "ok": painted > 0, "file": file, "findings": findings, "frames": report, "painted": painted, "sheet": sheet }))
}

/// Straight-alpha RGBA composited over a 32 px light/mid grey checkerboard, opaque.
fn over_checkerboard(rgba: &[u8], width: u32) -> Vec<u8> {
    flatten(rgba, width, |x, y| if (x / 32 + y / 32) % 2 == 0 { 204 } else { 153 })
}

/// Straight-alpha RGBA composited over an opaque grey level picked per pixel by `back(x, y)`.
fn flatten(rgba: &[u8], width: u32, back: impl Fn(usize, usize) -> u32) -> Vec<u8> {
    let width = width.max(1) as usize;
    rgba.as_chunks::<4>().0.iter().enumerate().flat_map(|(i, p)| {
        let back = back(i % width, i / width);
        let a = u32::from(p[3]);
        let mix = |c: u8| ((u32::from(c) * a + back * (255 - a) + 127) / 255) as u8;
        [mix(p[0]), mix(p[1]), mix(p[2]), 255]
    }).collect()
}

fn sheet_tile(sheet: Option<&Path>, dir: &Path, index: usize, at: f64, size: (u32, u32), rgba: &[u8]) -> Result<Option<(PathBuf, String)>> {
    if sheet.is_none() {
        return Ok(None);
    }
    // The sheet shows transparent areas as a grey checkerboard.
    let tile = dir.join(format!("tile-{index}.png"));
    crate::write_temp_png(&tile, size.0, size.1, &over_checkerboard(rgba, size.0))?;
    Ok(Some((tile, format!("{at:.2}s"))))
}

#[cfg(test)]
#[test]
fn transparent_pixels_show_the_checkerboard_and_opaque_ones_stay() {
    // Two pixels: clear, and half-transparent black; then one opaque red pixel on the next row.
    let rgba = [0, 0, 0, 0, 0, 0, 0, 128, 255, 0, 0, 255, 0, 0, 0, 0];
    let out = over_checkerboard(&rgba, 2);
    assert_eq!(&out[..4], &[204, 204, 204, 255]);
    assert_eq!(&out[4..8], &[102, 102, 102, 255], "a dark overlay stays visible over the light squares");
    assert_eq!(&out[8..12], &[255, 0, 0, 255]);
}

#[cfg(test)]
#[test]
fn sheet_tile_skips_compositing_and_writing_when_no_sheet_requested() {
    let dir = crate::TempDir::new().unwrap();
    let rgba = [0u8; 4 * 4 * 4];
    assert!(sheet_tile(None, &dir.0, 0, 0.5, (4, 4), &rgba).unwrap().is_none());
    assert!(!dir.0.join("tile-0.png").exists());

    let sheet = dir.0.join("sheet.png");
    let (tile, label) = sheet_tile(Some(sheet.as_path()), &dir.0, 0, 0.5, (4, 4), &rgba).unwrap().unwrap();
    assert_eq!(tile, dir.0.join("tile-0.png"));
    assert_eq!(label, "0.50s");
    assert!(tile.is_file());
}

#[cfg(test)]
#[test]
fn scratch_project_keeps_exact_frame_duration() {
    let length = crate::checked_seconds(1.0 / 60.0).unwrap();
    let p = scratch_project("export default () => null;".into(), (64, 64), 60, length, &[]).unwrap();
    assert_eq!(p.tracks[0].items[0].end, Time::of_frame(1, 60));
    assert_eq!(length.frame_ceil(60), 1);
}

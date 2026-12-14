use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use plastic_core::model::{Content, Item, MediaKind, Project, Track};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use plastic_media::cancel::Cancel;
use plastic_media::code::{CodeClip, CodeRenderer};

use crate::export::{
    AssetSources, TemporaryPath, interactive_code_workers, clip_for, decode_png_premultiplied,
    open_clip, unique_sibling, video_asset_frames,
};

pub struct DrawCheck {
    pub item: Option<String>,
    pub media: String,
    samples: Vec<Time>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DrawOrder {
    Forward,
    ForwardAndReverse,
}

fn pending(item: &Item) -> bool {
    item.hidden
        && item
            .unsupported
            .get("pending")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
}

fn placements(project: &Project) -> impl Iterator<Item = (&Track, &Item, &str, Time)> {
    project.tracks.iter().flat_map(|track| {
        track.items.iter().filter_map(move |item| match &item.content {
            Content::Code { media, src_in, .. } => {
                Some((track, item, media.as_str(), *src_in))
            }
            _ => None,
        })
    })
}

fn samples(track: &Track, item: &Item, src_in: Time, fps: u32) -> Vec<Time> {
    let step = FLICKS_PER_SEC.checked_div(i64::from(fps)).unwrap_or(0);
    if step == 0 || item.end <= item.start {
        return vec![src_in];
    }
    let first = item.start.frame_ceil(fps);
    let end = item.end.frame_ceil(fps) + u64::from(
        item.end.0 % step == 0 && plastic_core::plan::shows_at_end(track, item),
    );
    let count = end.saturating_sub(first);
    if count == 0 {
        return vec![src_in];
    }
    let span = count - 1;
    let mut samples: Vec<_> = [span / 8, span.div_ceil(2), span - span / 8]
        .into_iter()
        .map(|offset| {
            let local = ((first + offset) as i64)
                .saturating_mul(step)
                .saturating_sub(item.start.0);
            Time(src_in.0.saturating_add(local))
        })
        .collect();
    samples.dedup();
    samples
}

fn same_asset(before: &Project, after: &Project, id: &str) -> bool {
    match (before.media.get(id), after.media.get(id)) {
        (Some(old), Some(new)) => old.path == new.path && old.kind == new.kind,
        (None, None) => true,
        _ => false,
    }
}

pub fn changed_draws(before: Option<&Project>, after: &Project) -> Vec<DrawCheck> {
    let old: HashMap<_, _> = before
        .into_iter()
        .flat_map(placements)
        .filter(|(_, item, _, _)| !pending(item))
        .map(|(track, item, media, src_in)| (item.id.as_str(), (track, item, media, src_in)))
        .collect();
    let unchanged_media: HashSet<_> = before
        .into_iter()
        .flat_map(|before| {
            after.media.iter().filter_map(move |(id, media)| {
                let MediaKind::Code { assets, .. } = &media.kind else {
                    return None;
                };
                (before
                    .media
                    .get(id)
                    .is_some_and(|old| old.kind == media.kind)
                    && assets
                        .values()
                        .all(|asset| same_asset(before, after, asset.media())))
                .then_some(id.as_str())
            })
        })
        .collect();
    let mut checks = Vec::new();
    let mut used = HashSet::new();
    for (track, item, media, src_in) in placements(after) {
        used.insert(media);
        if pending(item) {
            continue;
        }
        let at = samples(track, item, src_in, after.canvas.fps);
        let visible = track.visible && !item.hidden;
        if unchanged_media.contains(media)
            && old.get(item.id.as_str()).is_some_and(
                |&(old_track, old_item, old_media, old_in)| {
                    old_media == media
                        && (!visible || (old_track.visible && !old_item.hidden))
                        && at == samples(old_track, old_item, old_in, before.unwrap().canvas.fps)
                },
            )
        {
            continue;
        }
        checks.push(DrawCheck {
            item: Some(item.id.clone()),
            media: media.into(),
            samples: at,
        });
    }
    for (id, media) in &after.media {
        if used.contains(id.as_str()) {
            continue;
        }
        if !matches!(media.kind, MediaKind::Code { .. }) || unchanged_media.contains(id.as_str()) {
            continue;
        }
        checks.push(DrawCheck {
            item: None,
            media: id.clone(),
            samples: vec![Time::ZERO],
        });
    }
    checks
}

pub fn check_draws(
    project: &Project,
    dir: &Path,
    root: &Path,
    checks: &[DrawCheck],
    order: DrawOrder,
    cancel: &Cancel,
) -> Result<Vec<(usize, anyhow::Error)>> {
    cancel.check()?;
    if checks.is_empty() {
        return Ok(Vec::new());
    }
    let workers = interactive_code_workers().min(checks.len());
    let scratch = unique_sibling(&std::env::temp_dir().join("plastic-code-check"), "frames");
    std::fs::create_dir(&scratch)?;
    let _cleanup = TemporaryPath {
        path: scratch.clone(),
        directory: true,
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|lane| {
                let out = scratch.join(format!("{lane}.png"));
                scope.spawn(move || {
                    let mut renderer = None;
                    checks
                        .iter()
                        .enumerate()
                        .skip(lane)
                        .step_by(workers)
                        .take_while(|_| !cancel.is_cancelled())
                        .filter_map(|(index, check)| {
                            let result = (|| {
                                let at = check.samples[0];
                                let clip = clip_for(project, dir, &check.media)
                                    .with_context(|| sample_label(at))?;
                                if renderer.is_none() {
                                    renderer = Some(
                                        CodeRenderer::spawn_for_check(root, cancel, out.parent().unwrap())
                                            .with_context(|| sample_label(at))?,
                                    );
                                }
                                probe(
                                    renderer.as_mut().context("code renderer")?,
                                    &clip,
                                    check,
                                    &out,
                                    order,
                                    root,
                                    cancel,
                                )
                            })();
                            result.err().map(|err| {
                                renderer = None;
                                (index, err.context(check.label()))
                            })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut errors = Vec::new();
        for handle in handles {
            errors.extend(
                handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("code draw worker panicked"))?,
            );
        }
        cancel.check()?;
        errors.sort_unstable_by_key(|(index, _)| *index);
        Ok(errors)
    })
}

impl DrawCheck {
    fn label(&self) -> String {
        self.item.as_ref().map_or_else(
            || format!("graphic {}", self.media),
            |item| format!("graphic {} (item {item})", self.media),
        )
    }
}

fn probe(
    renderer: &mut CodeRenderer,
    clip: &CodeClip<'_>,
    check: &DrawCheck,
    out: &Path,
    order: DrawOrder,
    root: &Path,
    cancel: &Cancel,
) -> Result<()> {
    // Shared by both passes so a matted asset is cut out once per source window.
    let mut sources = AssetSources::default();
    let clip = open_clip(clip, &mut sources, out, root, cancel)
        .with_context(|| sample_label(check.samples[0]))?;
    let mut run = |renderer: &mut CodeRenderer,
               order: &mut dyn Iterator<Item = usize>,
               compare: &mut dyn FnMut(usize, Vec<u8>) -> Result<()>|
     -> Result<()> {
        renderer
            .open_for_check(&clip)
            .with_context(|| sample_label(check.samples[0]))?;
        for index in order {
            let at = check.samples[index];
            (|| {
                cancel.check()?;
                let _discard_frame = TemporaryPath {
                    path: out.into(),
                    directory: false,
                };
                let (assets, _guards) = video_asset_frames(&clip, at, &mut sources, out, true, root, cancel)?;
                renderer.frame_for_check(at.secs(), out, &assets)?;
                let (w, h, pixels) = decode_png_premultiplied(out)?;
                ensure!(
                    (w, h) == (clip.width, clip.height),
                    "invalid code frame size {w}x{h}"
                );
                compare(index, pixels)
            })()
            .with_context(|| sample_label(at))?;
        }
        // A graphic that is transparent at every sample is not an error: a short flash can fall between samples.
        Ok(())
    };
    let n = check.samples.len();
    let mut first = Vec::with_capacity(n);
    run(renderer, &mut (0..n), &mut |_, pixels| {
        if order == DrawOrder::ForwardAndReverse {
            first.push(pixels);
        }
        Ok(())
    })?;
    if order == DrawOrder::Forward {
        return Ok(());
    }
    let mut reverse = (0..n).rev().chain((n == 1).then_some(0));
    run(renderer, &mut reverse, &mut |index, pixels| {
        ensure!(
            same_draw(&first[index], &pixels),
            "nondeterministic-render: pixels changed when sampled out of order"
        );
        Ok(())
    })
}

fn same_draw(a: &[u8], b: &[u8]) -> bool {
    if a == b {
        return true;
    }
    let (a, _) = a.as_chunks::<4>();
    let (b, _) = b.as_chunks::<4>();
    // Chromium can round a few antialiased pixels differently after a layer transform.
    let mut budget = a.len() / 1000;
    for (a, b) in a.iter().zip(b).filter(|(a, b)| a != b) {
        if budget == 0 || a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 1) {
            return false;
        }
        budget -= 1;
    }
    true
}

fn sample_label(at: Time) -> String {
    format!("draw failed at {:.6}s (graphic time)", at.secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_raster_rounding_is_not_render_history() {
        let a = [120; 4000];
        let mut b = a;
        b[0] += 1;
        assert!(same_draw(&a, &b));
        b[0] += 1;
        assert!(!same_draw(&a, &b));
        b[0] -= 1;
        b[4] += 1;
        assert!(!same_draw(&a, &b));
    }

    #[test]
    fn scaled_matted_still_passes_forward_and_reverse_draw_check() -> Result<()> {
        use std::collections::BTreeMap;
        use std::path::PathBuf;
        use plastic_core::model::{AssetRef, Canvas, Look, Media, TrackKind};

        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let person = repo.join("crates/plastic-render/tests/fixtures/source-matte-person.png");
        let source = r#"export default function Graphic({ time, assets }) {
  if ("matte" in assets.person) throw new Error("matte metadata leaked onto asset");
  const w = Math.round(48 + 200 * Math.min(1, Math.max(0, time)));
  const h = Math.round(w * 9 / 16);
  return <img src={assets.person.url} style={{ position: "absolute", left: 0, top: 0, width: w, height: h }} />;
}"#;
        let project = Project {
            id: "matted-still-check".into(),
            name: "matted-still-check".into(),
            canvas: Canvas { width: 320, height: 180, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::from([
                ("person".into(), Media {
                    name: "person".into(),
                    path: person,
                    kind: MediaKind::Image { width: 320, height: 180 },
                }),
                ("graphic".into(), Media {
                    name: "graphic".into(),
                    path: PathBuf::new(),
                    kind: MediaKind::Code {
                        source: source.into(),
                        width: 320,
                        height: 180,
                        assets: BTreeMap::from([("person".into(), AssetRef::from("person").with_matte(true))]),
                    },
                }),
            ]),
            tracks: vec![Track {
                unsupported: BTreeMap::new(),
                id: "gfx".into(),
                name: "gfx".into(),
                kind: TrackKind::Video,
                visible: true,
                muted: false,
                items: vec![Item {
                    id: "g1".into(),
                    name: "g1".into(),
                    start: Time::ZERO,
                    end: Time::from_millis(1000),
                    content: Content::Code { media: "graphic".into(), src_in: Time::ZERO, look: Look::default() },
                    unsupported: BTreeMap::new(),
                    hidden: false,
                    z_index: 0.0,
                }],
                locked: false,
                solo: false,
            }],
            markers: Vec::new(),
            provenance: None,
        };
        let checks = changed_draws(None, &project);
        assert_eq!(checks.len(), 1);
        let errors = check_draws(&project, &repo, &repo, &checks, DrawOrder::ForwardAndReverse, &Cancel::new())?;
        assert!(errors.is_empty(), "{errors:?}");
        Ok(())
    }
}

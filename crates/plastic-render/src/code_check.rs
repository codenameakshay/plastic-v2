use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use plastic_core::external_writer::BUILD_ID;
use plastic_core::model::{Content, Item, MediaKind, Project, Track};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use plastic_media::cancel::Cancel;
use plastic_media::code::{CodeClip, CodeRenderer, cache_dir, clip_key};

use crate::export::{
    AssetSources, TemporaryPath, interactive_code_workers, clip_for, decode_png_premultiplied,
    open_clip, unique_sibling, video_asset_frames,
};

#[derive(Clone)]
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
        .filter(|b| b.canvas.fps == after.canvas.fps)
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
    pub fn label(&self) -> String {
        self.item.as_ref().map_or_else(
            || format!("graphic {}", self.media),
            |item| format!("graphic {} (item {item})", self.media),
        )
    }

    /// Names a `Forward` draw of this graphic, or `None` when one pass says nothing about the next.
    pub fn key(&self, env: &str, project: &Project, dir: &Path) -> Option<String> {
        let clip = clip_for(project, dir, &self.media).ok()?;
        // ffmpeg and the system's person detection can change without a trace here.
        if !known_imports(clip.source) || clip.assets.values().any(|asset| asset.video.is_some() || asset.matte) {
            return None;
        }
        let stamps: Option<Vec<_>> = clip.assets.values().map(|asset| stamp(&asset.path)).collect();
        let samples: Vec<_> = self.samples.iter().map(|at| at.0).collect();
        Some(key_of(&["draw", env, &clip_key(&clip).ok()?, &format!("{:?} {samples:?}", stamps?)]))
    }
}

/// Whether every import is of a module without unseeded randomness or a clock. The lint, which runs before
/// each draw, refuses other ways to load a module. This text test may refuse a harmless graphic, never miss an import.
fn known_imports(source: &str) -> bool {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    !source.contains("@jsx") && source.split("import").skip(1).all(|rest| {
        let module = rest.trim_start_matches(|c| in_name(c) || " \t\r\n{},*".contains(c));
        // `!important` and the like.
        rest.starts_with(in_name)
            // Without `from`, the quoted name can be an export: import { "react" as x } from "three".
            || (rest[..rest.len() - module.len()].trim_end().ends_with("from")
                && ["\"react\"", "'react'", "\"plastic/motion\"", "'plastic/motion'"].iter().any(|known| module.starts_with(known)))
    })
}

pub fn lint_key(env: &str, source: &str) -> String {
    key_of(&["lint", env, source])
}

fn key_of(parts: &[&str]) -> String {
    let mut hasher = blake3::Hasher::new();
    for part in parts {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

/// Everything besides a graphic that can change its lint or draw result, or `None` when that cannot be known.
pub fn check_env(root: &Path) -> Option<String> {
    // External module hooks, search paths or esbuild binaries are not stamped here.
    if ["NODE_OPTIONS", "NODE_PATH", "ESBUILD_BINARY_PATH"]
        .into_iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
    {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute())?;
    let exe = fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let tools = fs::canonicalize(root.join("tools/code-render")).ok()?;
    // esbuild obeys the nearest one, and the files that one extends.
    if tools.ancestors().any(|dir| dir.join("tsconfig.json").exists() || dir.join("jsconfig.json").exists()) {
        return None;
    }
    // Version managers put a launcher on PATH, so ask Node which file really runs. Unlike `--resolve`, this never installs a browser.
    let node = Command::new("node").args(["--input-type=module", "-e",
        "const { browserSelection } = await import(process.argv[1]); const { present, path } = browserSelection(); \
         if (present) console.log(process.execPath + '\\n' + path);"])
        .arg(tools.join("capture.mjs")).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut env = format!("{BUILD_ID}\n");
    for name in ["HOME", "PLASTIC_CHROME", "PLAYWRIGHT_BROWSERS_PATH", "PLASTIC_DRAW_CHECK_MAX_SECS",
        "TZ", "LANG", "LC_ALL"] {
        env += &format!("{name}={:?}\n", std::env::var_os(name));
    }
    // The renderer with its npm packages, and the fonts a graphic can name.
    let fonts = [home.join("Library/Fonts"), "/Library/Fonts".into()].into_iter().filter(|dir| dir.exists());
    for dir in fonts.chain([tools]) {
        let dir = fs::canonicalize(dir).ok()?;
        stamp_tree(&mut env, &dir, &dir)?;
    }
    let node = node.wait_with_output().ok().filter(|output| output.status.success())?;
    let (node, browser) = std::str::from_utf8(&node.stdout).ok()?.trim_end().split_once('\n')?;
    for file in [&exe, Path::new(node), &root.join("tools/format-ids.mjs"), &root.join("assets/fonts/InterVariable.woff2")] {
        env += &stamp(file)?;
    }
    // The files a browser loads are next to its program, or anywhere in a macOS app.
    let browser = fs::canonicalize(browser).ok()?;
    let browser = browser.ancestors().find(|dir| dir.extension().is_some_and(|ext| ext == "app")).or(browser.parent())?;
    stamp_tree(&mut env, browser, browser)?;
    Some(key_of(&[&env]))
}

/// The path, size and times of a file. The change time moves on every write.
fn stamp(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path).ok()?;
    Some(format!("{path:?} {} {} {} {}.{} {}.{}\n", meta.dev(), meta.ino(), meta.len(),
        meta.mtime(), meta.mtime_nsec(), meta.ctime(), meta.ctime_nsec()))
}

/// Stamps everything under `dir`, without reading contents: npm alone installs about 9,000 files.
fn stamp_tree(out: &mut String, dir: &Path, root: &Path) -> Option<()> {
    let mut entries = fs::read_dir(dir).ok()?.collect::<std::io::Result<Vec<_>>>().ok()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let (path, kind) = (entry.path(), entry.file_type().ok()?);
        // The walk does not follow links, so it cannot vouch for a folder outside.
        if kind.is_symlink() && path.is_dir() && !fs::canonicalize(&path).ok()?.starts_with(root) {
            return None;
        }
        *out += &stamp(&path).unwrap_or_else(|| format!("{path:?} broken link\n"));
        if kind.is_dir() {
            stamp_tree(out, &path, root)?;
        }
    }
    Some(())
}

const MAX_PASSES: usize = 4096;
const KEPT_PASSES: usize = 3072;

fn passes_dir() -> PathBuf {
    cache_dir().join("check-passes")
}

/// Whether the check with this key passed before. Failures are never stored.
pub fn has_passed(key: &str) -> bool {
    // The file repeats its name, so a damaged or half-written one is a miss.
    fs::read(passes_dir().join(key)).is_ok_and(|bytes| bytes == key.as_bytes())
}

pub fn remember_passes(keys: &[String]) {
    let dir = passes_dir();
    let _ = fs::create_dir_all(&dir);
    for key in keys {
        let _ = fs::write(dir.join(key), key);
    }
    let Ok(entries) = fs::read_dir(&dir) else { return };
    let mut entries: Vec<_> = entries.flatten()
        .map(|entry| (entry.metadata().and_then(|meta| meta.modified()).ok(), entry.path()))
        .collect();
    if entries.len() > MAX_PASSES {
        entries.sort_unstable();
        for (_, path) in &entries[..entries.len() - KEPT_PASSES] {
            let _ = fs::remove_file(path);
        }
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
               compare: &mut dyn FnMut(usize, Vec<u8>) -> Result<bool>|
     -> Result<bool> {
        renderer
            .open_for_check(&clip)
            .with_context(|| sample_label(check.samples[0]))?;
        for index in order {
            let at = check.samples[index];
            let keep_going = (|| {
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
            if !keep_going {
                return Ok(false);
            }
        }
        // A graphic that is transparent at every sample is not an error: a short flash can fall between samples.
        Ok(true)
    };
    let n = check.samples.len();
    if order == DrawOrder::Forward {
        run(renderer, &mut (0..n), &mut |_, _| Ok(true))?;
        return Ok(());
    }
    let mut forward_and_reverse = |renderer: &mut CodeRenderer, retry_on_mismatch: bool| -> Result<bool> {
        let mut first = Vec::with_capacity(n);
        run(renderer, &mut (0..n), &mut |_, pixels| {
            first.push(pixels);
            Ok(true)
        })?;
        let mut reverse = (0..n).rev().chain((n == 1).then_some(0));
        run(renderer, &mut reverse, &mut |index, pixels| {
            if same_draw(&first[index], &pixels) {
                return Ok(true);
            }
            ensure!(
                retry_on_mismatch,
                "nondeterministic-render: pixels changed when sampled out of order"
            );
            Ok(false)
        })
    };
    if !forward_and_reverse(renderer, !clip.assets.is_empty())? {
        // Chromium's image decode cache can occasionally evict a mip level on asset-heavy clips;
        // retry the full forward-and-reverse check once on fresh pages before failing.
        forward_and_reverse(renderer, false)?;
    }
    Ok(())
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
    fn fps_change_rechecks_unused_and_single_frame_graphics() {
        use plastic_core::model::{Canvas, Look, Media, TrackKind};
        use std::collections::BTreeMap;

        let code = || Media {
            name: "G".into(),
            path: Default::default(),
            kind: MediaKind::Code {
                source: "export default ({ fps }) => <div>{fps}</div>".into(),
                width: 64,
                height: 64,
                assets: BTreeMap::new(),
            },
        };
        let p30 = Project {
            id: "p".into(),
            name: "P".into(),
            canvas: Canvas { width: 64, height: 64, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::from([("used".into(), code()), ("unused".into(), code())]),
            tracks: vec![Track {
                id: "t".into(),
                name: "T".into(),
                kind: TrackKind::Video,
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                unsupported: BTreeMap::new(),
                items: vec![Item {
                    id: "one-frame".into(),
                    name: "One Frame".into(),
                    start: Time::ZERO,
                    end: Time::from_millis(10),
                    content: Content::Code { media: "used".into(), src_in: Time::ZERO, look: Look::default() },
                    hidden: false,
                    z_index: 0.0,
                    unsupported: BTreeMap::new(),
                }],
            }],
            markers: Vec::new(),
            provenance: None,
        };
        let mut p24 = p30.clone();
        p24.canvas.fps = 24;

        assert_eq!(samples(&p30.tracks[0], &p30.tracks[0].items[0], Time::ZERO, 30), vec![Time::ZERO]);
        assert_eq!(samples(&p24.tracks[0], &p24.tracks[0].items[0], Time::ZERO, 24), vec![Time::ZERO]);
        assert!(changed_draws(Some(&p30), &p30).is_empty());

        let checks = changed_draws(Some(&p30), &p24);
        let ids: Vec<_> = checks.iter().map(|c| (c.item.as_deref(), c.media.as_str())).collect();
        assert_eq!(ids, vec![(Some("one-frame"), "used"), (None, "unused")]);
    }

    #[test]
    fn probe_rejects_stateful_draws_and_retries_transient_asset_flakes() -> Result<()> {
        use plastic_media::code::AssetImage;
        use std::collections::BTreeMap;

        let dir = unique_sibling(&std::env::temp_dir().join("plastic-code-check-probe"), "test");
        std::fs::create_dir(&dir)?;
        let _cleanup = TemporaryPath { path: dir.clone(), directory: true };

        let write_png = |path: &Path, rgba: [u8; 4]| -> Result<()> {
            let file = std::fs::File::create(path)?;
            let mut enc = png::Encoder::new(file, 1, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()?.write_image_data(&rgba)?;
            Ok(())
        };
        let red = dir.join("red.png");
        let blue = dir.join("blue.png");
        let opens = dir.join("opens.txt");
        write_png(&red, [255, 0, 0, 255])?;
        write_png(&blue, [0, 0, 255, 255])?;

        let scripts = dir.join("tools/code-render");
        std::fs::create_dir_all(&scripts)?;
        std::fs::write(
            scripts.join("render.mjs"),
            format!(
                r#"
import {{ copyFileSync, writeFileSync }} from "node:fs";
import {{ createInterface }} from "node:readline";
const red = {};
const blue = {};
const opensFile = {};
console.log('{{"ok":true,"ready":true}}');
let prev = "", opens = 0, draws = 0;
for await (const line of createInterface({{ input: process.stdin }})) {{
  const req = JSON.parse(line);
  if (req.op === "open") {{
    if (req.source !== prev) {{ prev = req.source; opens = 0; }}
    opens += 1;
    draws = 0;
    writeFileSync(opensFile, String(opens));
  }} else if (req.op === "frame") {{
    const alt = prev.startsWith("stateful") ? draws > 0 : opens === 2 && draws === 0;
    copyFileSync(alt ? blue : red, req.out);
    draws += 1;
  }}
  console.log('{{"ok":true}}');
}}
"#,
                serde_json::json!(red),
                serde_json::json!(blue),
                serde_json::json!(opens),
            ),
        )?;

        let cancel = Cancel::new();
        let mut renderer = CodeRenderer::spawn_for_check(&dir, &cancel, &dir)?;
        let out = dir.join("frame.png");
        let check = DrawCheck {
            item: Some("item".into()),
            media: "g".into(),
            samples: vec![Time::ZERO, Time::from_millis(1000)],
        };
        let asset = || BTreeMap::from([(
            "img".into(),
            AssetImage { path: red.clone(), width: 1, height: 1, video: None, matte: false },
        )]);

        for (source, assets, want_ok, want_opens) in [
            ("stateful-plain", BTreeMap::new(), false, "2"),
            ("stateful-asset", asset(), false, "4"),
            ("flake-asset", asset(), true, "4"),
            ("flake-plain", BTreeMap::new(), false, "2"),
        ] {
            let clip = CodeClip { source, width: 1, height: 1, fps: 30, assets };
            let result = probe(&mut renderer, &clip, &check, &out, DrawOrder::ForwardAndReverse, &dir, &cancel);
            assert_eq!(std::fs::read_to_string(&opens)?, want_opens, "{source}");
            if want_ok {
                result?;
            } else {
                let err = format!("{:#}", result.unwrap_err());
                assert!(err.contains("draw failed at 1.000000s (graphic time)"), "{source}: {err}");
                assert!(err.contains("nondeterministic-render: pixels changed when sampled out of order"), "{source}: {err}");
            }
        }
        Ok(())
    }

    #[test]
    fn only_graphics_with_known_imports_are_remembered() {
        for known in [
            "",
            "import { Fragment } from 'react';",
            "import {\n  Text as T,\n  $x\n} from \"plastic/motion\";\nimport{Fragment}from\"react\";",
            "const css = 'color: red !important'; const importance = 1;",
        ] {
            assert!(known_imports(known), "{known}");
        }
        for other in [
            "import { Object3D } from 'three';",
            "import\"three\";",
            "import\n*\tas T\nfrom\n'three'",
            "import { Fragment } from 'react'; import x from 'three';",
            "import /* 'react' */ * as T from 'three';",
            "import * as T from '\\u0074hree';",
            "import { 'react' as x } from 'three';",
            "import { Fragment } from 'react/../three';",
            "import { Sketch } from '@plastic/p5';",
            "import('three');",
            "/** @jsxImportSource three */",
        ] {
            assert!(!known_imports(other), "{other}");
        }
    }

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

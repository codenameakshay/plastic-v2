use super::*;
use crate::recipes::{catalog, find};
use plastic_core::model::{Content, Project};
use plastic_media::cancel::Cancel;
use plastic_media::code::{AssetImage, CodeClip, CodeRenderer};
use std::collections::BTreeMap;
use std::ops::Range;
use std::os::unix::fs::MetadataExt as _;
use std::process::{Command, Stdio};

// Keep the renderer's HOME, support directories and browser subprocesses away
// from the real library, even when parity runs these tests by exact name.
fn in_scratch(test: &str, run: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    const ENV: &str = "PLASTIC_RECIPE_TEST_ROOT";
    if let Some(root) = std::env::var_os(ENV) {
        return run(Path::new(&root));
    }
    let root = crate::TempDir::new()?;
    for name in ["home", "library", "tmp"] { fs::create_dir(root.0.join(name))?; }
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", &format!("recipes::preview::tests::{test}"), "--nocapture"])
        .env(ENV, &root.0)
        .env("HOME", root.0.join("home"))
        .env("PLASTIC_LIBRARY", root.0.join("library"))
        .env("TMPDIR", root.0.join("tmp"))
        .env("PLASTIC_CODE_CACHE", root.0.join("code"))
        .env("PLASTIC_CHROME", plastic_media::code::chrome_path())
        .stdin(Stdio::null()).output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    ensure!(output.status.success() && stdout.contains("test result: ok. 1 passed;"),
        "{test} failed in scratch: {stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    Ok(())
}

fn frame(path: &Path, at: &str) -> Result<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", at, "-i"]).arg(path)
        .args(["-frames:v", "1", "-vf", "scale=64:36", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .stdin(Stdio::null()).output()?;
    ensure!(output.status.success(), "Decode {}: {}", path.display(), String::from_utf8_lossy(&output.stderr));
    ensure!(output.stdout.len() == 64 * 36 * 3, "No decoded frame in {}", path.display());
    Ok(output.stdout)
}

fn mean_difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a.iter().zip(b).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    sum as f64 / a.len() as f64
}

fn colorfulness(pixels: &[u8]) -> f64 {
    let sum: u64 = pixels.as_chunks::<3>().0.iter().map(|p| {
        u64::from(p[0].abs_diff(p[1])) + u64::from(p[1].abs_diff(p[2]))
    }).sum();
    sum as f64 / (pixels.len() / 3) as f64
}

fn render_group(root: &Path, group: fn(&str) -> bool) -> Result<std::collections::BTreeMap<&'static str, Vec<u8>>> {
    let mut results = std::collections::BTreeMap::new();
    let cache = cache_root()?;
    let repo = crate::repo_root();
    for recipe in catalog().iter().filter(|r| group(&r.id)) {
        let grade = grade_definition(&recipe.id);
        let dir = root.join(format!("{}.plastic", recipe.id));
        let range = starter::build(recipe, grade, &dir).with_context(|| format!("Build {}", recipe.id))?;
        let project = Project::load(&dir)?;
        assert_eq!((project.canvas.width, project.canvas.height), (640, 360));
        assert_eq!((range.end - range.start) as f64 / f64::from(project.canvas.fps), 5.0, "{}", recipe.id);
        let sample = project.media_path(&dir, "sample").context("No generated sample in the starter")?;
        let sample_pixels = frame(&sample, "0.25")?;
        if recipe.id.starts_with("scene.") {
            assert!(project.tracks.iter().flat_map(|t| &t.items).any(|i| matches!(i.content, Content::Code { .. })),
                "{} must place the recipe scene", recipe.id);
        } else if recipe.id == "match-cut-sfx-edit" {
            let cuts: Vec<_> = project.tracks.iter().flat_map(|t| &t.items)
                .filter(|i| matches!(i.content, Content::Video { .. })).collect();
            assert_eq!(cuts.len(), 30, "match-cut starter must use the bundled cut list");
            assert_eq!(cuts[1].start.secs(), 4.85);
            assert!(project.tracks.iter().flat_map(|t| &t.items).any(|i| matches!(i.content, Content::Shader(_))));
        }
        let rendered = cached_preview(recipe, grade, "test-revision", &cache, &repo)
            .with_context(|| format!("Export {}", recipe.id))?;
        assert!(!rendered.hit);
        let probe = plastic_media::probe::probe(&rendered.path)?;
        let video = probe.video.context("Preview has no video stream")?;
        assert_eq!((video.width, video.height, video.codec.as_str()), (640, 360, "h264"), "{}", recipe.id);
        assert_eq!(video.avg_fps, f64::from(project.canvas.fps), "{}", recipe.id);
        assert!((probe.duration - 5.0).abs() <= 1. / video.avg_fps, "{} duration: {}", recipe.id, probe.duration);
        let pixels = frame(&rendered.path, "0.25")?;
        if recipe.id.starts_with("scene.") {
            assert!(mean_difference(&sample_pixels, &pixels) > 18., "{} only shows the unmodified sample", recipe.id);
            let (lo, hi) = (pixels.iter().min().unwrap(), pixels.iter().max().unwrap());
            assert!(hi - lo > 30, "{} preview is blank", recipe.id);
        }
        if recipe.id == "match-cut-sfx-edit" {
            assert!(probe.audio.is_some());
            let after_drop = frame(&rendered.path, "0.75")?;
            assert!(mean_difference(&pixels, &after_drop) > 20., "match cut must change the shot at the drop");
        }
        if recipe.id == "reel.lyric-collage" {
            let active = frame(&rendered.path, "1.50")?;
            assert!(
                mean_difference(&pixels, &active) > 0.5,
                "reel.lyric-collage must paint lyrics over the background by 1.50 s"
            );
        }
        if recipe.id == "reel.founder-story" {
            let hero_sample = frame(&sample, "2.0")?;
            let hero = frame(&rendered.path, "2.0")?;
            assert!(
                mean_difference(&hero_sample, &hero) > 3.0,
                "reel.founder-story must paint captions over the sample at 2.0 s"
            );
            let late_sample = frame(&sample, "4.0")?;
            let late = frame(&rendered.path, "4.0")?;
            assert!(
                mean_difference(&late_sample, &late) > 1.5,
                "reel.founder-story must keep captions visible through the 5 s preview"
            );
        }
        if recipe.id == "reel.retro-explainer" {
            let titled = frame(&rendered.path, "3.0")?;
            assert!(
                mean_difference(&pixels, &titled) > 0.5,
                "reel.retro-explainer must slide the title words in by 3.0 s"
            );
        }
        let own_look = ["reel.app-journey", "reel.motion-design", "reel.visual-essay", "reel.story-trailer",
            "reel.field-notes", "reel.big-type", "reel.lyric-stage", "reel.typed-story", "reel.nature-documentary",
            "reel.fair-share", "reel.endless-zoom", "reel.paper-hands"];
        if recipe.id.starts_with("launch.") || own_look.contains(&recipe.id.as_str()) {
            let (at, limit) = ("1.0", 18.);
            let difference = mean_difference(&frame(&sample, at)?, &frame(&rendered.path, at)?);
            assert!(difference > limit, "{} must cover the sample, differs by {difference}", recipe.id);
        }
        if recipe.id == "reel.two-lives" {
            let typed = frame(&rendered.path, "1.0")?;
            assert!(
                mean_difference(&frame(&sample, "1.0")?, &typed) > 1.5,
                "reel.two-lives must type its messages over the sample by 1.0 s"
            );
        }
        if recipe.id == "reel.recreate-reference" {
            assert!(
                mean_difference(&sample_pixels, &pixels) > 0.3,
                "reel.recreate-reference must draw its guide over the sample"
            );
        }
        results.insert(recipe.id.as_str(), pixels);
    }
    Ok(results)
}

#[test]
fn all_non_scene_starters_export_h264_with_distinct_recipe_frames() -> Result<()> {
    in_scratch("all_non_scene_starters_export_h264_with_distinct_recipe_frames", |root| {
        let frames = render_group(root, |id| !id.starts_with("scene."))?;
        assert_eq!(frames.len(), catalog().len() - SCENE_IDS.len());
        let scene_ids: Vec<_> = catalog().iter().map(|r| r.id.as_str())
            .filter(|id| id.starts_with("scene.")).collect();
        assert_eq!(scene_ids, SCENE_IDS, "every scene must have a preview verifier");
        for id in ["reel.lyric-collage", "reel.founder-story", "reel.retro-explainer", "reel.app-journey",
            "reel.motion-design", "reel.visual-essay", "launch.story-film", "launch.centered-mark",
            "launch.dark-orbit", "launch.shape-cuts", "reel.story-trailer", "reel.field-notes",
            "launch.product-orbit", "launch.archive-film", "reel.big-type", "reel.lyric-stage", "launch.name-parade",
            "launch.chat-story", "launch.living-catalogue", "launch.status-morph", "reel.typed-story",
            "launch.lock-screen", "launch.floating-screens", "reel.nature-documentary", "reel.fair-share",
            "reel.two-lives", "reel.endless-zoom", "launch.noise-to-calm", "reel.paper-hands"] {
            let (lo, hi) = (frames[id].iter().min().unwrap(), frames[id].iter().max().unwrap());
            assert!(hi - lo > 30, "{id} preview is blank");
        }
        let mono = &frames["grade.black-and-white"];
        let color = &frames["grade.golden-hour"];
        assert!(colorfulness(mono) < 2., "black and white must remove sample chroma");
        assert!(colorfulness(color) > 35., "golden hour must preserve color");
        assert!(mean_difference(mono, color) > 20., "grades must be visibly different");
        Ok(())
    })
}

macro_rules! scene_previews {
    ($($name:ident => $id:literal),+ $(,)?) => {
        const SCENE_IDS: &[&str] = &[$($id),+];
        $(
            #[test]
            fn $name() -> Result<()> {
                in_scratch(stringify!($name), |root| {
                    let frames = render_group(root, |id| id == $id)?;
                    assert_eq!(frames.len(), 1, "missing {} preview", $id);
                    Ok(())
                })
            }
        )+
    };
}

scene_previews! {
    scene_interior_exports_preview => "scene.interior",
    scene_night_city_exports_preview => "scene.night-city",
    scene_outdoor_golden_hour_exports_preview => "scene.outdoor-golden-hour",
    scene_space_exports_preview => "scene.space",
    scene_studio_product_exports_preview => "scene.studio-product",
}

#[test]
fn preview_cache_reuses_the_clip_and_invalidates_on_content_or_revision_change() -> Result<()> {
    in_scratch("preview_cache_reuses_the_clip_and_invalidates_on_content_or_revision_change", |root| {
        let recipe = find("grade.black-and-white")?;
        let cache = cache_root()?;
        let repo = crate::repo_root();
        let grade = grade_definition(&recipe.id);
        let cold = cached_preview(recipe, grade, "test-revision", &cache, &repo)?;
        let inode = fs::metadata(&cold.path)?.ino();
        let warm = cached_preview(recipe, grade, "test-revision", &cache, &repo)?;
        assert!(!cold.hit && warm.hit);
        assert_eq!(warm.path, cold.path);
        assert_eq!(fs::metadata(&warm.path)?.ino(), inode, "warm preview must not replace the file");
        let changed = json!({"saturation": 1.0});
        let new = cached_preview(recipe, Some(&changed), "test-revision", &cache, &repo)?;
        assert!(!new.hit);
        assert_ne!(new.path, cold.path);
        assert!(mean_difference(&frame(&new.path, "0.25")?, &frame(&cold.path, "0.25")?) > 20.);
        let rebuilt = cached_preview(recipe, grade, "next-test-revision", &cache, &repo)?;
        assert!(!rebuilt.hit);
        assert_ne!(rebuilt.path, cold.path);
        let out = root.join("requested.mp4");
        let result = super::run(recipe, Some(&out))?;
        assert_eq!(result["path"], out.to_str().unwrap());
        assert!(colorfulness(&frame(&out, "0.25")?) < 2.);
        assert!(super::run(recipe, Some(&out)).is_err(), "--out must not replace an existing file");
        assert!(colorfulness(&frame(&out, "0.25")?) < 2.);
        Ok(())
    })
}

fn solid_asset(path: &Path, width: u32, height: u32, rgba: [u8; 4]) -> Result<AssetImage> {
    let pixels = rgba.as_slice().repeat((width * height) as usize);
    crate::write_png(path, width, height, &pixels)?;
    Ok(AssetImage { path: path.to_owned(), width, height, video: None, matte: false })
}

fn region_rgb_diff(a: &[u8], b: &[u8], width: usize, xs: Range<usize>, ys: Range<usize>) -> (f64, u8) {
    let (mut sum, mut count, mut max) = (0u64, 0u64, 0u8);
    for y in ys {
        for x in xs.clone() {
            let i = (y * width + x) * 4;
            for (&p, &q) in a[i..i + 3].iter().zip(&b[i..i + 3]) {
                let d = p.abs_diff(q);
                sum += u64::from(d);
                max = max.max(d);
                count += 1;
            }
        }
    }
    (sum as f64 / count as f64, max)
}

fn region_color_diff(rgba: &[u8], color: [u8; 3], width: usize, xs: Range<usize>, ys: Range<usize>) -> f64 {
    let (mut sum, mut count) = (0u64, 0u64);
    for y in ys {
        for x in xs.clone() {
            let i = (y * width + x) * 4;
            for (&p, &target) in rgba[i..i + 3].iter().zip(&color) {
                sum += u64::from(p.abs_diff(target));
                count += 1;
            }
        }
    }
    sum as f64 / count as f64
}

fn kit_source(recipe_id: &str, file: &str) -> Result<&'static str> {
    kit(recipe_id)
        .iter()
        .find_map(|(name, content)| (*name == file).then_some(*content))
        .with_context(|| format!("missing {file} in {recipe_id}"))
}

#[test]
fn reel_templates_render_fixed_behaviors() -> Result<()> {
    in_scratch("reel_templates_render_fixed_behaviors", |root| {
        const W: u32 = 270;
        const H: u32 = 480;
        let w = W as usize;
        let repo = crate::repo_root();
        let cancel = Cancel::new();
        let mut renderer = CodeRenderer::spawn(&repo, &cancel)?;
        let out = root.join("frame.png");
        let mut render = |source: &str, assets: BTreeMap<String, AssetImage>, times: &[f64]| -> Result<Vec<Vec<u8>>> {
            renderer.open(&CodeClip { source, width: W, height: H, fps: 30, assets })?;
            let mut frames = Vec::with_capacity(times.len());
            for &t in times {
                renderer.frame(t, &out)?;
                let (fw, fh, rgba) = crate::inspect::read_rgba(&out)?;
                ensure!((fw, fh) == (W, H), "unexpected frame size {fw}x{fh}");
                frames.push(rgba);
            }
            Ok(frames)
        };

        let red = solid_asset(&root.join("red.png"), 32, 32, [255, 0, 0, 255])?;
        let onion = kit_source("reel.recreate-reference", "templates/onion-skin.tsx")?;
        let onion_frame = render(onion, BTreeMap::from([("ref".into(), red)]), &[0.5])?
            .pop()
            .context("onion-skin frame")?;
        let sample_at = (80 * w + 45) * 4;
        let sample = &onion_frame[sample_at..sample_at + 4];
        assert!(
            sample[0] > 200 && (100..=155).contains(&sample[3]),
            "onion-skin must draw the reference semi-transparently, got RGBA {sample:?}"
        );

        let green = solid_asset(&root.join("green.png"), 32, 32, [0, 255, 0, 255])?;
        let newspaper = kit_source("reel.retro-explainer", "templates/newspaper.tsx")?;
        let with_cloth = render(newspaper, BTreeMap::from([("cloth".into(), green)]), &[0.0])?
            .pop()
            .context("newspaper cloth frame")?;
        let without_cloth = render(newspaper, BTreeMap::new(), &[0.0])?
            .pop()
            .context("newspaper plain frame")?;
        let (cloth_diff, _) = region_rgb_diff(&with_cloth, &without_cloth, w, 40..230, 250..375);
        assert!(
            cloth_diff > 50.0,
            "newspaper cloth must cover the lower half at t=0 (mean RGB diff {cloth_diff:.1})"
        );

        let iris = kit_source("reel.retro-explainer", "templates/iris-wipe.tsx")?
            .replace("start: 0.0,", "start: 0.5,")
            .replace("glow: null,", "glow: { from: 160, to: 4000, at: 0.12 },");
        assert!(iris.contains("start: 0.5,") && iris.contains("glow: { from: 160,"));
        let iris_frame = render(&iris, BTreeMap::new(), &[0.1])?
            .pop()
            .context("iris-wipe frame")?;
        let max_alpha = iris_frame.as_chunks::<4>().0.iter().map(|p| p[3]).max().unwrap_or(0);
        assert_eq!(max_alpha, 0, "iris-wipe glow must not paint before C.start");

        let typewriter = kit_source("reel.retro-explainer", "templates/typewriter-chart.tsx")?;
        let tw_frames = render(typewriter, BTreeMap::new(), &[0.20, 0.27])?;
        let (tw_mean, tw_max) = region_rgb_diff(&tw_frames[0], &tw_frames[1], w, 110..160, 75..95);
        assert!(
            tw_mean > 2.0 && tw_max > 60,
            "typewriter-chart must reveal letter 1 on onset (mean {tw_mean:.2}, max {tw_max})"
        );

        let word_card = kit_source("reel.retro-explainer", "templates/word-reveal-card.tsx")?
            .replace("exit: [2.05, 2.75],", "exit: [2.05, 2.25],");
        assert!(word_card.contains("exit: [2.05, 2.25],"));
        let exit_frame = render(&word_card, BTreeMap::new(), &[2.24])?
            .pop()
            .context("word-reveal-card frame")?;
        let bg_diff = region_color_diff(&exit_frame, [0x2a, 0x14, 0x08], w, 40..230, 0..420);
        assert!(
            bg_diff < 5.0,
            "word-reveal-card short exit must clear the frame by t=2.24 (diff from #2a1408: {bg_diff:.1})"
        );

        let white = solid_asset(&root.join("white.png"), 100, 100, [240, 240, 240, 255])?;
        let name_card = kit_source("reel.retro-explainer", "templates/name-card.tsx")?
            .replace(
                "portraitFilter: 'brightness(0.98) contrast(1.12) sepia(0.12)',",
                "portraitFilter: 'none',",
            )
            .replace(
                "roomFilter: 'blur(5px) brightness(0.72) saturate(1.7) sepia(0.55) contrast(1.15) hue-rotate(-10deg)',",
                "roomFilter: 'none',",
            );
        assert!(name_card.contains("portraitFilter: 'none',") && name_card.contains("roomFilter: 'none',"));
        let nc_frame = render(
            &name_card,
            BTreeMap::from([("portrait".into(), white.clone()), ("room".into(), white)]),
            &[1.5],
        )?
        .pop()
        .context("name-card frame")?;
        let shadow_diff = region_color_diff(&nc_frame, [240, 240, 240], w, 60..240, 334..348);
        assert!(
            shadow_diff > 20.0,
            "name-card must keep the portrait drop-shadow when portraitFilter is 'none' (diff {shadow_diff:.1})"
        );

        Ok(())
    })
}

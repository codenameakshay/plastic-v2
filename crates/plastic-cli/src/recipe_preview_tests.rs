use super::*;
use crate::recipes::{catalog, find};
use plastic_core::model::{Content, Project};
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
        assert_eq!(frames.len(), 18);
        let scene_ids: Vec<_> = catalog().iter().map(|r| r.id.as_str())
            .filter(|id| id.starts_with("scene.")).collect();
        assert_eq!(scene_ids, SCENE_IDS, "every scene must have a preview verifier");
        for id in ["reel.lyric-collage", "reel.founder-story", "reel.retro-explainer"] {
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

use super::{Recipe, kit};
use anyhow::{Context as _, Result, ensure};
use plastic_render::export::{ExportOptions, export};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::fs::{self, DirBuilder};
use std::io::Read as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[path = "recipe_preview_starter.rs"]
mod starter;

const BUILD_REVISION: Option<(&str, &str)> =
    include!(concat!(env!("OUT_DIR"), "/build_revision.rs"));
const GRADES: &str = include_str!("../../../recipes/preview-grades.json");

fn grade_definition(id: &str) -> Option<&'static Value> {
    static GRADES_BY_ID: OnceLock<Value> = OnceLock::new();
    GRADES_BY_ID.get_or_init(|| serde_json::from_str(GRADES).expect("bundled preview grades")).get(id)
}

fn cache_key(recipe: &Recipe, grade: Option<&Value>, revision: &str) -> Result<String> {
    let contents = serde_json::to_vec(&(revision, recipe, grade, kit(&recipe.id)))?;
    Ok(hex::encode(Sha256::digest(contents)))
}

fn revision() -> Result<String> {
    if let Some((rev, _)) = BUILD_REVISION {
        return Ok(rev.to_owned());
    }
    let mut digest = Sha256::new();
    let mut executable = fs::File::open(std::env::current_exe()?)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = executable.read(&mut buffer)?;
        if n == 0 { break; }
        digest.update(&buffer[..n]);
    }
    Ok(hex::encode(digest.finalize()))
}

fn cache_root() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is not set")?;
    ensure!(home.is_absolute(), "HOME must be an absolute path");
    Ok(home.join("Library/Caches/plastic/recipe-previews"))
}

struct Cached {
    path: PathBuf,
    hit: bool,
}

fn cached_preview(
    recipe: &Recipe, grade: Option<&Value>, revision: &str, root: &Path, repo: &Path,
) -> Result<Cached> {
    DirBuilder::new().recursive(true).mode(0o700).create(root)
        .with_context(|| format!("Create recipe preview cache at {}", root.display()))?;
    let key = cache_key(recipe, grade, revision)?;
    let path = root.join(format!("{}-{key}.mp4", recipe.id));
    // Serialize cold renders across CLI calls. A cache hit never waits for an unrelated render.
    let exists = || path.symlink_metadata().is_ok_and(|meta| meta.is_file() && meta.len() > 0);
    if exists() {
        return Ok(Cached { path, hit: true });
    }
    let lock = fs::OpenOptions::new().create(true).write(true).truncate(false)
        .open(root.join("render.lock"))?;
    lock.lock().context("Lock recipe preview cache")?;
    if exists() {
        return Ok(Cached { path, hit: true });
    }

    let stage = crate::TempDir::new_in(root)?;
    let project_path = stage.0.join("Starter.plastic");
    let frames = starter::build(recipe, grade, &project_path)?;
    let project = plastic_core::model::Project::load(&project_path)?;
    let out = stage.0.join("preview.mp4");
    export(&project, &project_path, &ExportOptions {
        out: out.clone(),
        frames: Some(frames),
        bitrate_mbps: 2,
        repo_root: repo.to_owned(),
        code_workers: 1,
        cancel: Default::default(),
        codec: plastic_media::encode::Codec::H264,
        size: None,
        fps: None,
    }, &mut |_, _, _| {})?;
    fs::rename(out, &path).context("Publish recipe preview to the local cache")?;
    Ok(Cached { path, hit: false })
}

pub(super) fn run(recipe: &Recipe, out: Option<&Path>) -> Result<Value> {
    let preview = cached_preview(
        recipe, grade_definition(&recipe.id), &revision()?, &cache_root()?, &crate::repo_root(),
    ).with_context(|| format!("Render the {} preview", recipe.name))?;
    let path = if let Some(out) = out {
        let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let stage = crate::TempDir::new_in(parent)?;
        let copy = stage.0.join("preview.mp4");
        fs::copy(&preview.path, &copy).context("Copy the recipe preview")?;
        fs::hard_link(copy, out).with_context(|| format!("Write a new preview file at {}", out.display()))?;
        out.to_owned()
    } else {
        preview.path
    };
    Ok(json!({ "recipe": recipe.id, "path": path, "cached": preview.hit }))
}

#[cfg(test)]
#[path = "recipe_preview_tests.rs"]
mod tests;

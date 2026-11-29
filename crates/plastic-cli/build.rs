use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() -> std::io::Result<()> {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let skill = manifest.join("../../skills/plastic");
    println!("cargo:rerun-if-changed={}", skill.display());
    let mut paths = vec!["SKILL.md".to_owned()];
    for dir in ["commands", "techniques"] {
        paths.extend(
            fs::read_dir(skill.join(dir))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .filter_map(|file| file.into_string().ok())
                .filter(|name| name.ends_with(".md"))
                .map(|name| format!("{dir}/{name}")),
        );
    }
    paths.sort();
    let entries = paths
        .iter()
        .map(|relative| {
            format!(
                "    ({relative:?}, include_str!({:?})),\n",
                skill.join(relative).canonicalize().unwrap()
            )
        })
        .collect::<String>();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(
        out.join("build_revision.rs"),
        format!("{:?}", git_revision(&manifest)),
    )?;
    fs::write(
        out.join("skill_docs.rs"),
        format!("const FILES: &[(&str, &str)] = &[\n{entries}];\n"),
    )
}

fn git_revision(manifest: &Path) -> Option<(String, String)> {
    let root = manifest.join("../..").canonicalize().ok()?;
    if !root.join(".git").exists() {
        return None;
    }
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(&root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_OBJECT_DIRECTORY")
            .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
            .env("GIT_NO_LAZY_FETCH", "1")
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8(out.stdout).ok()?;
        Some(text.strip_suffix('\n')?.to_owned())
    };
    let source = git(&["rev-parse", "--show-toplevel"])?;
    if Path::new(&source) != root {
        return None;
    }
    let git_path = |name: &str| {
        git(&["rev-parse", "--path-format=absolute", "--git-path", name]).map(PathBuf::from)
    };
    let watch = |path: &Path| {
        println!("cargo:rerun-if-changed={}", path.display());
    };
    watch(&git_path("HEAD").filter(|path| path.is_file())?);
    if let Some(tables) = git_path("reftable/tables.list").filter(|path| path.is_file()) {
        watch(&tables);
        if let Some(common) = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .map(|dir| PathBuf::from(dir).join("reftable/tables.list"))
            .filter(|path| *path != tables && path.is_file())
        {
            watch(&common);
        }
    } else if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(loose) = git_path(&branch)
    {
        if loose.is_file() {
            watch(&loose);
        } else {
            // Cargo reruns on every build if a watched path is missing. Watch the existing
            // parent so we notice a new loose ref overriding a packed one.
            if let Some(parent) = loose.ancestors().skip(1).find(|path| path.is_dir()) {
                watch(parent);
            }
            if let Some(packed) = git_path("packed-refs").filter(|path| path.is_file()) {
                watch(&packed);
            }
        }
    }
    let revision = git(&["rev-parse", "--verify", "HEAD^{commit}"])?;
    Some((revision, source))
}

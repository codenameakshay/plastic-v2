use super::*;

#[derive(Deserialize)]
pub(super) struct Workspace {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    targets: Vec<Target>,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
    src_path: PathBuf,
}

fn rust_sources(directory: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    match fs::read_dir(directory) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                let path = entry.path();
                if entry.file_type()?.is_dir() {
                    rust_sources(&path, files)?;
                } else if path.extension() == Some(OsStr::new("rs")) {
                    files.push(path);
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn generated_inputs(
    root: &Path,
    package: &Package,
    directory: &Path,
    parts: &mut Vec<String>,
    digest: &mut impl FnMut(&Path) -> Result<String>,
) -> Result<()> {
    if !package
        .targets
        .iter()
        .any(|target| target.kind.iter().any(|kind| kind == "custom-build"))
    {
        return Ok(());
    }
    let build = root.join("target/parity/release/build");
    let entries = match fs::read_dir(&build) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if !name
            .to_str()
            .and_then(|name| name.strip_prefix(&package.name))
            .and_then(|name| name.strip_prefix('-'))
            .is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let out = entry.path().join("out");
        if !out.exists() {
            continue;
        }
        parts.push(digest(out.strip_prefix(root)?)?);
        let output = entry.path().join("output");
        if !output.exists() {
            continue;
        }
        parts.push(digest(output.strip_prefix(root)?)?);
        for line in fs::read_to_string(output)?.lines() {
            let Some(path) = line
                .strip_prefix("cargo:rerun-if-changed=")
                .or_else(|| line.strip_prefix("cargo::rerun-if-changed="))
            else {
                continue;
            };
            let path = directory.join(path);
            let path = path.canonicalize().unwrap_or(path);
            parts.push(digest(path.strip_prefix(root)?)?);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Dependency {
    path: Option<PathBuf>,
    kind: Option<String>,
}

impl Workspace {
    pub(super) fn load(root: &Path) -> Result<Self> {
        let mut cmd = cargo_process(root);
        cmd.args([
            "metadata",
            "--offline",
            "--locked",
            "--no-deps",
            "--format-version=1",
        ])
        .stderr(Stdio::null());
        let output = capture_with_limit(&mut cmd, Duration::from_secs(10), 8 * 1024 * 1024)
            .map_err(|error| anyhow::anyhow!("{}", error.receipt().detail))?;
        ensure!(output.status.success(), "Cargo metadata failed");
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    pub(super) fn scope(
        &self,
        root: &Path,
        target: CargoTarget<'_>,
        digest: &mut impl FnMut(&Path) -> Result<String>,
    ) -> Result<Vec<String>> {
        let package = self
            .packages
            .iter()
            .find(|p| p.name == target.package)
            .context("Cargo verifier package unavailable")?;
        let (kind, name) = match target.target {
            "lib" => ("lib", None),
            target => target
                .strip_prefix("bin/")
                .map_or(("test", Some(target)), |bin| ("bin", Some(bin))),
        };
        let selected = package
            .targets
            .iter()
            .find(|t| t.kind.iter().any(|k| k == kind) && name.is_none_or(|name| t.name == name))
            .context("Cargo verifier target unavailable")?;
        let mut parts = vec![digest(selected.src_path.strip_prefix(root)?)?];
        // Integration tests can include shared modules anywhere under tests/.
        // Cargo metadata distinguishes nested suites and actual test entry
        // points from support files (including top-level #[path] modules).
        if kind == "test" {
            let tests = package.manifest_path.with_file_name("tests");
            let parent = selected.src_path.parent().context("test directory")?;
            if parent.starts_with(&tests) && parent != tests {
                parts.push(digest(parent.strip_prefix(root)?)?);
            }
            let siblings: Vec<_> = package
                .targets
                .iter()
                .filter(|target| {
                    target.src_path != selected.src_path && target.kind.iter().any(|k| k == "test")
                })
                .map(|target| &target.src_path)
                .collect();
            let mut sources = Vec::new();
            rust_sources(&tests, &mut sources)?;
            let entry_source = fs::read_to_string(&selected.src_path)?;
            for path in sources {
                // Cargo also auto-discovers a top-level #[path] module as a
                // sibling target. Keep it when this target names it.
                let used_here = path
                    .strip_prefix(parent)
                    .ok()
                    .and_then(Path::to_str)
                    .is_some_and(|relative| entry_source.contains(&format!("\"{relative}\"")));
                if used_here
                    || !siblings.iter().any(|sibling| {
                        **sibling == path
                            || sibling
                                .parent()
                                .is_some_and(|dir| dir != tests && path.starts_with(dir))
                            || sibling.file_stem().is_some_and(|stem| {
                                sibling.parent() == Some(tests.as_path())
                                    && path.starts_with(tests.join(stem))
                            })
                    })
                {
                    parts.push(digest(path.strip_prefix(root)?)?);
                }
            }
            let tests = tests.strip_prefix(root)?;
            for directory in ["common", "fixtures", selected.name.as_str()] {
                parts.push(digest(&tests.join(directory))?);
            }
        }
        let mut visited = BTreeSet::new();
        let mut pending = vec![(package, true)];
        while let Some((package, primary)) = pending.pop() {
            if !visited.insert(&package.manifest_path) {
                continue;
            }
            let directory = package
                .manifest_path
                .parent()
                .context("Cargo package directory")?;
            let relative = directory.strip_prefix(root)?;
            parts.push(digest(&relative.join("Cargo.toml"))?);
            parts.push(digest(&relative.join("src"))?);
            for name in ["assets", "fixtures"] {
                parts.push(digest(&relative.join(name))?);
            }
            for target in &package.targets {
                if target.kind.iter().any(|k| {
                    matches!(k.as_str(), "lib" | "proc-macro" | "custom-build")
                        || (primary && k == "bin")
                }) {
                    let source = target.src_path.strip_prefix(root)?;
                    if !source.starts_with(relative.join("src")) {
                        parts.push(digest(source)?);
                    }
                }
            }
            // These generated files are inputs to later builds, and some
            // tests read them at runtime. A change to OUT_DIR must not leave
            // the previous pass current just because build.rs stayed put.
            generated_inputs(root, package, directory, &mut parts, digest)?;
            for input in match package.name.as_str() {
                "plastic-cli" => &[
                    "skills/plastic",
                    "skills/plastic-chat",
                    "recipes",
                    "parity/tools/editor-build-inputs.rs",
                    "parity/tools/node-inputs.mjs",
                ][..],
                "plastic-preview" => {
                    &["skills/plastic-chat", "parity/tools/editor-build-inputs.rs"][..]
                }
                "plastic-media" => &[
                    "tools/separate/separate.py",
                    "tools/separate/requirements.txt",
                ][..],
                "plastic-render" => &["assets/fonts"][..],
                _ => &[][..],
            } {
                parts.push(digest(Path::new(input))?);
            }
            for path in package
                .dependencies
                .iter()
                .filter(|dep| primary || dep.kind.as_deref() != Some("dev"))
                .filter_map(|dep| dep.path.as_deref())
            {
                let dependency = self
                    .packages
                    .iter()
                    .find(|p| p.manifest_path.parent() == Some(path))
                    .context("Cargo path dependency is outside the workspace")?;
                pending.push((dependency, false));
            }
        }
        parts.sort_unstable();
        Ok(parts)
    }
}

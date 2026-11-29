//! Source and runtime keys for a single verifier.
use super::*;

const NODE_HELPER: &str = "parity/tools/node-verifier.mjs";

pub(super) fn uses_node_cli(id: &str) -> bool {
    matches!(
        Profile::for_id(id),
        Some(Profile::Library(..) | Profile::CodeRender("tools/code-render/docs.test.mjs"))
    )
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Profile<'a> {
    Cargo(CargoTarget<'a>, bool),
    Node(&'a str),
    CodeRender(&'a str),
    Library(&'a str, &'a str),
}

impl<'a> Profile<'a> {
    pub(super) fn for_id(id: &'a str) -> Option<Self> {
        let (runner, spec) = id.split_once(':')?;
        match runner {
            "cargo" => {
                let (target, test) = CargoTarget::parse(spec, None).ok()?;
                let uses_matte_helper = match (target.package, target.target, test) {
                    ("plastic-cli", "r2_inspect", "still_cutout_keeps_a_non_person_subject_and_its_soft_edges") => true,
                    ("plastic-preview", "bin/plastic-preview", test) => {
                        test.starts_with("code_mattes::f3_preview_mattes::")
                    }
                    _ => false,
                };
                Some(Self::Cargo(target, uses_matte_helper))
            }
            "node" => {
                let (file, test) = spec.split_once("::")?;
                match file {
                    "tools/code-render/docs.test.mjs"
                    | "tools/code-render/determinism.test.mjs"
                    | "parity/tools/draw-order.test.mjs" => Some(Self::CodeRender(file)),
                    "tools/library-proof/workflows.test.mjs"
                    | "tools/library-proof/crop.test.mjs"
                    | "tools/library-proof/empty-import.test.mjs" => Some(Self::Library(file, test)),
                    _ => Some(Self::Node(file)),
                }
            }
            _ => None,
        }
    }

    pub(super) fn command(self, id: &str, declared: Option<&str>) -> Result<String> {
        let (_, spec) = id.split_once(':').context("missing verifier kind")?;
        match self {
            Self::Cargo(target, _) => {
                let (_, name) = CargoTarget::parse(spec, declared)?;
                let mut args = target.args("6");
                args.extend(CARGO_TEST_ARGS);
                args.push(name);
                Ok(format!("cargo {}", args.join(" ")))
            }
            Self::Node(file) | Self::CodeRender(file) | Self::Library(file, _) => {
                let (_, name) = spec.split_once("::").context("missing Node test name")?;
                check_cmd(declared, "node", &[NODE_HELPER, file, name])?;
                Ok(format!("node {NODE_HELPER} {file} {name}"))
            }
        }
    }
}

pub(super) struct Inputs {
    by_id: BTreeMap<String, String>,
}

pub(super) fn gui_runtime_fingerprint(root: &Path) -> Result<String> {
    let mut digests = Digests::new(root, None);
    for name in ["NODE_OPTIONS", "NODE_PATH", "PYTHONPATH", "PYTHONHOME"] {
        ensure!(
            digests
                .environment
                .get(name)
                .is_none_or(|value| value.is_empty()),
            "{name} cannot be fingerprinted safely"
        );
    }
    let mut programs = Vec::new();
    for name in ["python3", "swiftc", "ffmpeg", "ffprobe", "node", "chromium"] {
        let value = digests.program(name)?;
        programs.push((name, value));
    }
    let esbuild = Digests::executable_override(digests.esbuild_override.as_deref().map(Path::new))?;
    fingerprint(root, [], |sink| {
        serde_json::to_writer(sink, &(digests.environment_hash, programs, esbuild))?;
        Ok(())
    })
}

fn private_directory(root: &Path, relative: &Path) -> Result<PathBuf> {
    ensure!(
        relative
            .components()
            .all(|component| matches!(component, Component::Normal(_))),
        "private directory path is not relative"
    );
    let mut path = root.to_owned();
    for component in relative.components() {
        path.push(component);
        let metadata = path.symlink_metadata()?;
        ensure!(
            metadata.is_dir() && !metadata.file_type().is_symlink(),
            "private directory is not a real directory: {}",
            path.display()
        );
    }
    Ok(path)
}

fn reject_unfingerprinted_node_overrides(
    environment: &BTreeMap<String, std::ffi::OsString>,
) -> Result<()> {
    for name in ["NODE_OPTIONS", "NODE_PATH"] {
        ensure!(
            environment.get(name).is_none_or(|value| value.is_empty()),
            "{name} cannot be fingerprinted safely"
        );
    }
    Ok(())
}

impl Inputs {
    pub(super) fn capture(root: &Path, specs: &Specs<'_>, frozen: Option<&Path>) -> Self {
        let mut groups = BTreeMap::new();
        let mut by_id = BTreeMap::new();
        let mut inputs = Digests::new(root, frozen);
        let cargo = specs
            .keys()
            .any(|id| id.starts_with("cargo:"))
            .then(|| cargo_inputs::Workspace::load(root).ok())
            .flatten();
        for &id in specs.keys() {
            let Some(profile) = Profile::for_id(id) else {
                continue;
            };
            let hash = groups
                .entry(profile)
                .or_insert_with(|| inputs.capture(profile, cargo.as_ref()).ok());
            if let Some(hash) = hash {
                by_id.insert(id.to_owned(), hash.clone());
            }
        }
        Self { by_id }
    }

    pub(super) fn get(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).map(String::as_str)
    }
}

struct Digests<'a> {
    root: &'a Path,
    frozen: Option<&'a Path>,
    scopes: BTreeMap<PathBuf, Option<String>>,
    environment_hash: [u8; 32],
    environment: BTreeMap<String, std::ffi::OsString>,
    programs: BTreeMap<&'static str, Option<String>>,
    esbuild_override: Option<std::ffi::OsString>,
    cargo_context: Option<String>,
}

impl<'a> Digests<'a> {
    fn new(root: &'a Path, frozen: Option<&'a Path>) -> Self {
        let env: BTreeMap<_, _> = std::env::vars_os()
            .filter(|(name, _)| {
                !matches!(
                    name.to_str(),
                    Some(VERIFIER_TIMEOUT_ENV | "PLASTIC_PARITY_DEBUG_INPUTS" | "_" | "SHLVL")
                )
            })
            .map(|(name, value)| (name.to_string_lossy().into_owned(), value))
            .collect();
        let mut environment = Sha256::new();
        for (name, value) in &env {
            for part in [name.as_bytes(), value.as_os_str().as_bytes()] {
                environment.update((part.len() as u64).to_le_bytes());
                environment.update(part);
            }
        }
        let esbuild_override = env.get("ESBUILD_BINARY_PATH").cloned();
        Self {
            root,
            frozen,
            scopes: BTreeMap::new(),
            environment_hash: environment.finalize().into(),
            environment: env,
            programs: BTreeMap::new(),
            esbuild_override,
            cargo_context: None,
        }
    }

    fn cargo_context(&mut self) -> Result<String> {
        if let Some(key) = &self.cargo_context {
            return Ok(key.clone());
        }
        for name in [
            "CARGO_BUILD_BUILD_DIR",
            "CARGO_BUILD_TARGET",
            "CARGO_BUILD_RUSTC",
            "CARGO_BUILD_RUSTC_WRAPPER",
            "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
            "RUSTC",
            "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER",
        ] {
            ensure!(
                self.environment
                    .get(name)
                    .is_none_or(|value| value.is_empty()),
                "Cargo override {name} has undeclared build inputs"
            );
        }
        let home = self
            .environment
            .get("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                self.environment
                    .get("HOME")
                    .map(|home| Path::new(home).join(".cargo"))
            });
        let dirs: BTreeSet<_> = self
            .root
            .ancestors()
            .map(|dir| dir.join(".cargo"))
            .chain(home.map(|path| self.root.join(path)))
            .collect();
        let mut parts = Vec::new();
        for dir in dirs {
            for name in ["config", "config.toml"] {
                let path = dir.join(name);
                match fs::read_to_string(&path) {
                    // Cargo configuration can redirect compilation or include
                    // other files. A fresh proof is safer than guessing.
                    Ok(_) => bail!("undeclared Cargo configuration: {}", path.display()),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                    Err(error) => return Err(error.into()),
                }
            }
        }
        for dir in self.root.ancestors() {
            for name in ["rust-toolchain", "rust-toolchain.toml"] {
                let path = dir.join(name);
                if path.is_file() {
                    parts.push(Self::file(&path)?);
                }
            }
        }
        let cargo = cargo_process(self.root);
        let cargo_path = Path::new(cargo.get_program());
        let rustc = if cargo_path.is_absolute() {
            cargo_path.with_file_name("rustc")
        } else {
            PathBuf::from("rustc")
        };
        for mut cmd in [cargo, Command::new(rustc)] {
            cmd.current_dir(self.root).arg("-vV").stderr(Stdio::null());
            let witness = capture(&mut cmd, Duration::from_secs(10))
                .map_err(|error| anyhow::anyhow!("{}", error.receipt().detail))?;
            ensure!(
                witness.status.success(),
                "could not identify Cargo toolchain"
            );
            parts.push(String::from_utf8(witness.stdout)?);
        }
        let key = fingerprint(self.root, [], |sink| {
            serde_json::to_writer(sink, &parts)?;
            Ok(())
        })?;
        self.cargo_context = Some(key.clone());
        Ok(key)
    }

    fn override_fixture(&self, name: &str) -> Result<Option<String>> {
        let Some(value) = self.environment.get(name).filter(|value| !value.is_empty()) else {
            return Ok(None);
        };
        let path = self.root.join(value).canonicalize()?;
        if path.is_file() {
            return Self::file(&path).map(Some);
        }
        let mut files = BTreeSet::new();
        gui_receipts::collect_tree(&path, &path, &mut files, false)?;
        fingerprint(&path, files.iter().map(PathBuf::as_path), |_| Ok(())).map(Some)
    }

    fn scope(&mut self, path: &Path) -> Result<String> {
        self.scopes
            .entry(path.to_owned())
            .or_insert_with(|| {
                let resolved = self.root.join(path).canonicalize();
                if let Ok(resolved) = &resolved
                    && !resolved.starts_with(self.root)
                {
                    // A worker's .local is often a link to shared read-only fixtures.
                    return if path.starts_with(".local/fixtures") && resolved.is_file() {
                        Self::file(resolved).ok()
                    } else {
                        None
                    };
                }
                let mut files = BTreeSet::new();
                match self.root.join(path).symlink_metadata() {
                    Ok(meta) if meta.is_dir() => {
                        gui_receipts::collect_tree(
                            self.root,
                            &self.root.join(path),
                            &mut files,
                            true,
                        )
                        .ok()?;
                    }
                    Ok(meta) if meta.is_file() => {
                        files.insert(path.to_owned());
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        return fingerprint(self.root, [path], |_| Ok(())).ok();
                    }
                    _ => return None,
                }
                if path == Path::new("tools/code-render") {
                    // Test suites and the docs corpus are verifier inputs, not
                    // modules loaded by the renderer itself.
                    files.retain(|path| {
                        !path
                            .parent()
                            .is_some_and(|parent| parent == Path::new("tools/code-render"))
                            || !path.file_name().and_then(|name| name.to_str()).is_some_and(
                                |file| {
                                    file.ends_with(".test.mjs")
                                        || matches!(
                                            file,
                                            "motion-corpus.mjs" | "check-motion-corpus.mjs"
                                        )
                                },
                            )
                    });
                }
                if path == Path::new("docs") {
                    files.remove(Path::new("docs/parity.svg"));
                }
                fingerprint(self.root, files.iter().map(PathBuf::as_path), |sink| {
                    gui_receipts::hash_links(self.root, &files, sink)
                })
                .ok()
            })
            .clone()
            .with_context(|| format!("unavailable receipt inputs: {}", path.display()))
    }

    fn program(&mut self, name: &'static str) -> Result<String> {
        if let Some(value) = self.programs.get(name) {
            return value
                .clone()
                .with_context(|| format!("unavailable program: {name}"));
        }
        let search = self.environment.get("PATH").cloned();
        let chrome = self.environment.get("PLASTIC_CHROME").cloned();
        let home = self.environment.get("HOME").cloned();
        if name == "chromium" {
            if let Some(chrome) = &chrome {
                ensure!(
                    !chrome.is_empty() && Path::new(chrome).is_absolute(),
                    "PLASTIC_CHROME must be an absolute path"
                );
            } else {
                ensure!(
                    home.as_ref()
                        .is_some_and(|home| Path::new(home).is_absolute()),
                    "HOME must be absolute to resolve Chromium"
                );
            }
        }
        if let Some(search) = &search {
            ensure!(
                std::env::split_paths(search).all(|path| path.is_absolute()),
                "relative PATH entries cannot be fingerprinted safely"
            );
        }
        let program = if name == "chromium" {
            Some(plastic_media::code::resolve_chrome(
                chrome.as_deref(),
                home.as_deref(),
            ))
        } else {
            search.and_then(|search| {
                std::env::split_paths(&search)
                    .map(|dir| dir.join(name))
                    .find(|file| {
                        fs::metadata(file).is_ok_and(|metadata| {
                            metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
                        })
                    })
            })
        };
        let value = match program {
            Some(path)
                if name == "chromium"
                    && path.is_file()
                    && path.ends_with("chrome-headless-shell") =>
            {
                let dir = path
                    .canonicalize()?
                    .parent()
                    .context("Chromium has no parent")?
                    .to_owned();
                let mut files = BTreeSet::new();
                gui_receipts::collect_tree(&dir, &dir, &mut files, true)?;
                Some(fingerprint(
                    &dir,
                    files.iter().map(PathBuf::as_path),
                    |sink| gui_receipts::hash_links(&dir, &files, sink),
                )?)
            }
            Some(path) if self.root.join(&path).is_file() => {
                let selected = self.root.join(path);
                if name == "swiftc" && selected.canonicalize()? == Path::new("/usr/bin/swiftc") {
                    Some(Self::xcrun_swiftc_fingerprint(
                        &selected,
                        Path::new("/usr/bin/xcrun"),
                    )?)
                } else {
                    Some(Self::file(&selected)?)
                }
            }
            _ => Some("absent".to_owned()),
        };
        self.programs.insert(name, value.clone());
        value.with_context(|| format!("unavailable program: {name}"))
    }

    fn xcrun_swiftc_fingerprint(shim: &Path, xcrun: &Path) -> Result<String> {
        let resolved = Command::new(xcrun)
            .args(["--find", "swiftc"])
            .output()
            .context("resolve Xcode swiftc")?;
        ensure!(resolved.status.success(), "xcrun could not resolve swiftc");
        let compiler = PathBuf::from(String::from_utf8(resolved.stdout)?.trim());
        ensure!(
            compiler.is_absolute(),
            "xcrun returned a relative swiftc path"
        );
        Ok(format!("{}:{}", Self::file(shim)?, Self::file(&compiler)?))
    }

    fn file(path: &Path) -> Result<String> {
        let target = path.canonicalize()?;
        let dir = target.parent().context("input has no parent")?;
        let file = Path::new(target.file_name().context("input has no name")?);
        ensure!(target.is_file(), "input is not a file");
        let output = Command::new("git")
            .current_dir(dir)
            .args(["hash-object", "--no-filters", "--"])
            .arg(file)
            .output()?;
        ensure!(output.status.success(), "could not hash {}", path.display());
        Ok(format!(
            "{}:{}:{}",
            target.display(),
            fs::metadata(&target)?.permissions().mode() & 0o111,
            String::from_utf8(output.stdout)?.trim()
        ))
    }

    fn executable_override(path: Option<&Path>) -> Result<Option<String>> {
        path.map(|path| {
            ensure!(
                path.is_absolute(),
                "relative ESBUILD_BINARY_PATH cannot be fingerprinted"
            );
            Self::file(path)
        })
        .transpose()
    }

    fn cli(&self, variable: &str) -> Result<String> {
        let path = match self.environment.get(variable) {
            // The runner supplies the frozen copy only in the absence of an override.
            Some(path) => self.root.join(path),
            None => self
                .frozen
                .map_or_else(|| self.root.join(CLI_BINARY), |dir| dir.join("plastic")),
        };
        // The frozen copy lives at a different temporary path on every run.
        let dir = path.parent().context("CLI has no parent")?;
        let dir = dir.canonicalize()?;
        let file = Path::new(path.file_name().context("CLI has no name")?);
        ensure!(dir.join(file).is_file(), "CLI binary unavailable");
        fingerprint(&dir, [file], |_| Ok(()))
    }

    fn library_fixture(&self, file: &str, name: &str) -> Result<String> {
        // Resolve the same manifest the Node suites import, without running a
        // verifier. This also avoids coupling the Rust runner to bundle names.
        let crop = file.ends_with("/crop.test.mjs");
        let selection = if crop {
            "best-moments-vertical-reels"
        } else {
            name
        };
        ensure!(word(selection), "unknown library fixture");
        let manifest = capture(
            Command::new("node").current_dir(self.root).args([
                "--input-type=module", "-e",
                "import {projects} from './tools/library-proof/projects.mjs'; console.log(JSON.stringify(projects.find(([id]) => id === process.argv[1]) ?? null));",
                selection,
            ]).stderr(Stdio::piped()),
            Duration::from_secs(10),
        ).map_err(|error| anyhow::anyhow!("{}", error.receipt().detail))?;
        ensure!(
            manifest.status.success(),
            "library fixture manifest unavailable"
        );
        let row: Value = serde_json::from_slice(&manifest.stdout)?;
        let bundle_name = PathBuf::from(format!(
            "{}.bundle",
            row[1].as_str().context("unknown library bundle")?
        ));
        ensure!(
            bundle_name.components().count() == 1,
            "invalid library bundle name"
        );
        let bundle = private_directory(
            self.root,
            Path::new(".local/proofs/library")
                .join(selection)
                .join(bundle_name)
                .as_path(),
        )?;
        ensure!(
            bundle.join("project.json").is_file(),
            "library fixture unavailable"
        );
        let mut files = BTreeSet::new();
        gui_receipts::collect_tree(&bundle, &bundle, &mut files, false)?;
        // Owned nativePath entries are remapped to this same-name copy by
        // the importer. Do not carry an open bundle with other external
        // paths whose resolution or content the runner cannot bind.
        fn closed(value: &Value) -> bool {
            match value {
                Value::Object(obj) => obj.iter().all(|(key, value)| {
                    if matches!(
                        key.as_str(),
                        "nativePath" | "filePath" | "template" | "file"
                    ) {
                        if key == "nativePath"
                            && obj.get("ownedByBundle") == Some(&Value::Bool(true))
                        {
                            return true;
                        }
                        if let Some(path) = value.as_str() {
                            let path = Path::new(path);
                            return !path.is_absolute()
                                && !path
                                    .components()
                                    .any(|part| matches!(part, Component::ParentDir));
                        }
                    }
                    closed(value)
                }),
                Value::Array(values) => values.iter().all(closed),
                _ => true,
            }
        }
        ensure!(
            closed(&read_json(&bundle.join("project.json"))?),
            "library bundle has external paths"
        );
        let reference = if crop {
            let base = std::env::var_os("PLASTIC_LIBRARY_REFERENCES")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME")
                        .map(|home| PathBuf::from(home).join("Development/videos"))
                })
                .context("reference directory unavailable")?;
            Some(Self::file(&self.root.join(base).join(
                row[2].as_str().context("reference video unavailable")?,
            ))?)
        } else {
            None
        };
        fingerprint(
            &bundle.canonicalize()?,
            files.iter().map(PathBuf::as_path),
            |sink| {
                serde_json::to_writer(sink, &reference)?;
                Ok(())
            },
        )
    }

    fn node_modules(&mut self, file: &str) -> Result<Vec<String>> {
        repository_file(self.root, file)?;
        let renderer = self.root.join("tools/code-render");
        #[cfg(test)]
        let renderer = if renderer.join("node_modules/@babel/parser").is_dir() {
            renderer
        } else {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .find(|root| {
                    root.join("tools/code-render/node_modules/@babel/parser")
                        .is_dir()
                })
                .context("install the renderer's Node dependencies")?
                .join("tools/code-render")
        };
        let mut cmd = Command::new("node");
        cmd.current_dir(self.root)
            .args([
                "--input-type=module",
                "--eval",
                include_str!("../../../../parity/tools/node-inputs.mjs"),
                "--",
                file,
            ])
            .arg(renderer)
            .stderr(Stdio::null());
        let output = capture(&mut cmd, Duration::from_secs(10))
            .map_err(|error| anyhow::anyhow!("{}", error.receipt().detail))?;
        ensure!(
            output.status.success(),
            "could not resolve Node verifier imports"
        );
        let paths: Vec<PathBuf> = serde_json::from_slice(&output.stdout)?;
        paths.iter().map(|path| self.scope(path)).collect()
    }

    fn capture(
        &mut self,
        profile: Profile<'_>,
        cargo: Option<&cargo_inputs::Workspace>,
    ) -> Result<String> {
        let uses_js_renderer = match profile {
            Profile::Cargo(target, _) => {
                matches!(
                    target.package,
                    "plastic-cli" | "plastic-render" | "plastic-preview"
                ) && !(target.package == "plastic-render" && target.target == "av_sync")
            }
            Profile::CodeRender(_) | Profile::Library(..) => true,
            Profile::Node(file) => file.starts_with("tools/capture/"),
        };
        reject_unfingerprinted_node_overrides(&self.environment)?;
        let mut parts = Vec::new();
        let scopes: &[&str] = match profile {
            Profile::Cargo(target, uses_matte_helper) => {
                parts.push(self.cargo_context()?);
                parts.extend(cargo.context("Cargo metadata unavailable")?.scope(
                    self.root,
                    target,
                    &mut |path| self.scope(path),
                )?);
                for file in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo"] {
                    parts.push(self.scope(Path::new(file))?);
                }
                let overrides: &[&str] = match target.package {
                    "plastic-core" => &["PLASTIC_FIXTURE"],
                    "plastic-media" => &["PLASTIC_FIXTURE_MEDIA"],
                    "plastic-cli" => &["PLASTIC_FIXTURE_MEDIA", "PLASTIC_YT_DLP", "PLASTIC_BIN"],
                    "plastic-render" => &["PLASTIC_TRACKING_FIXTURE"],
                    _ => &[],
                };
                for name in overrides {
                    parts.extend(self.override_fixture(name)?);
                }
                match (target.package, target.target) {
                    ("plastic-cli", "bf4_retake_reasons") => {
                        const BIN: &str = "PLASTIC_BF4_TEST_BIN";
                        ensure!(self.environment.get(BIN).is_none_or(|path| Path::new(path).is_absolute()),
                            "relative {BIN} has undeclared proof inputs");
                        parts.extend(self.override_fixture(BIN)?);
                    }
                    ("plastic-cli", "r2_export_interchange") => {
                        // A custom DTD may include other files resolved by xmllint.
                        for name in ["PLASTIC_FCPXML_DTD", "PLASTIC_XMEML_DTD"] {
                            ensure!(
                                !self.environment.contains_key(name),
                                "{name} has undeclared proof inputs"
                            );
                        }
                        parts.push(self.program("xmllint")?);
                    }
                    ("plastic-render", "r1_render_benchmark") => {
                        for name in ["PYTHONPATH", "PYTHONHOME"] {
                            ensure!(
                                self.environment.get(name).is_none_or(|value| value.is_empty()),
                                "{name} cannot be fingerprinted safely"
                            );
                        }
                        parts.push(self.program("python3")?);
                    }
                    _ => {}
                }
                cargo_fixtures(target, uses_matte_helper)
            }
            Profile::Node(file) => {
                parts.extend(self.node_modules(file)?);
                match file {
                    "tools/capture/capture.test.mjs" | "tools/capture/r2_inspect.test.mjs" => {
                        &[NODE_HELPER, "tools/capture/capture.mjs"]
                    }
                    "tools/gui-proof/cleanup.test.mjs" => &[
                        NODE_HELPER,
                        "tools/gui-proof/test_lifecycle.py",
                        "tools/gui-proof/test_run.py",
                        "tools/gui-proof/run.py",
                    ],
                    _ => &[NODE_HELPER],
                }
            }
            Profile::CodeRender(file) => {
                parts.extend(self.node_modules(file)?);
                if file.ends_with("/docs.test.mjs") {
                    parts.push(self.cli("PLASTIC_BIN")?);
                    &[
                        "skills/plastic",
                        "tools/code-render/motion-corpus.mjs",
                        NODE_HELPER,
                    ]
                } else {
                    // An override can point to an arbitrary executable script
                    // with dependencies outside this profile.
                    ensure!(
                        std::env::var_os("PLASTIC_TEST_SIDECAR").is_none(),
                        "custom sidecar"
                    );
                    &[NODE_HELPER]
                }
            }
            Profile::Library(file, test) => {
                parts.extend(self.node_modules(file)?);
                parts.push(self.cli("PLASTIC_LIBRARY_PROOF_BIN")?);
                parts.push(self.library_fixture(file, test)?);
                &[
                    "tools/matte",
                    "tools/capture",
                    "tools/separate",
                    NODE_HELPER,
                ]
            }
        };
        let renderer: &[&str] = if uses_js_renderer {
            &[
                "tools/code-render",
                "tools/tsx-eval",
                "assets",
                "tools/format-ids.mjs",
            ]
        } else {
            &[]
        };
        if uses_js_renderer {
            ensure!(
                self.environment.get("PLASTIC_HOME").is_none_or(|path| {
                    fs::canonicalize(self.root.join(path)).is_ok_and(|path| path == self.root)
                }),
                "alternate PLASTIC_HOME has undeclared renderer inputs"
            );
            parts.push(
                Self::executable_override(self.esbuild_override.as_deref().map(Path::new))?
                    .unwrap_or_else(|| "default-esbuild-resolution".to_owned()),
            );
        }
        for &scope in scopes.iter().chain(renderer) {
            parts.push(self.scope(Path::new(scope))?);
        }
        let programs: &[&str] = if uses_js_renderer {
            &["node", "ffmpeg", "ffprobe", "chromium", "swiftc"]
        } else if matches!(profile, Profile::Node(_)) {
            &["node", "python3"]
        } else {
            &["ffmpeg", "ffprobe", "swiftc"]
        };
        for &name in programs {
            parts.push(self.program(name)?);
        }
        fingerprint(self.root, [], |sink| {
            serde_json::to_writer(sink, &(parts, self.environment_hash))?;
            Ok(())
        })
    }
}

// Runtime inputs outside the selected Cargo package and its path dependencies.
fn cargo_fixtures(target: CargoTarget<'_>, uses_matte_helper: bool) -> &'static [&'static str] {
    const SUPPORT: &str = "parity/contracts/support.rs";
    const MATTE_FRAME: &str = "crates/plastic-render/tests/fixtures/source-matte-person.png";
    match (target.package, target.target) {
        ("plastic-core", "parity_tsx") => &[
            "parity/contracts/tsx.toml",
            "parity/obligations/tsx.json",
            "tools/tsx-eval",
        ],
        ("plastic-core", "lib") => &["crates/plastic-core/tests/fixtures", "tools/tsx-eval"],
        ("plastic-core", "r1_render_match_cut") => &["recipes/match-cut"],
        ("plastic-preview", _) if uses_matte_helper => &[
            "crates/plastic-preview/tests",
            "crates/plastic-preview/assets",
            "docs",
            "skills/plastic-chat",
            MATTE_FRAME,
            "tools/matte",
        ],
        ("plastic-preview", _) => &[
            "crates/plastic-preview/tests",
            "crates/plastic-preview/assets",
            "docs",
            "skills/plastic-chat",
        ],
        ("plastic-render", "av_sync") => &["tools/delivery-proof"],
        ("plastic-render", "r1_render_benchmark") => &["tools/gui-proof/r1_render_idle_benchmark.py"],
        ("plastic-render", _) => &["crates/plastic-render/tests/fixtures", "tools/matte"],
        ("plastic-cli", "parity_tsx_render") => &[
            "parity/contracts/tsx.toml",
            "parity/obligations/tsx.json",
            MATTE_FRAME,
            "tools/matte",
        ],
        ("plastic-cli", "parity_docs_contract") => &[
            SUPPORT,
            "crates/plastic-cli/tests/parity_docs",
            "parity/contracts/docs.json",
            "parity/contracts/docs.d",
            "parity/obligations/docs.json",
            "skills/plastic",
            "recipes",
            "docs",
            MATTE_FRAME,
            "tools/matte",
            "tools/capture",
            "tools/separate",
        ],
        ("plastic-cli", "parity_mcp_contract") => &[
            SUPPORT,
            "crates/plastic-cli/tests/parity_media",
            "parity/contracts/mcp.json",
            "parity/contracts/mcp.d",
            "tools/gui-proof/drive.swift",
        ],
        ("plastic-cli", "parity_contract") => &[
            SUPPORT,
            "crates/plastic-cli/tests/parity_media",
            "parity/contracts/cli.json",
            "parity/contracts/cli.d",
            "parity/schema.json",
            NODE_HELPER,
            "tools/code-render/determinism.test.mjs",
        ],
        ("plastic-cli", "agent_surface") => &[
            "crates/plastic-core/tests/fixtures",
            "skills",
            "recipes",
            "docs",
            "tools/matte",
            "tools/capture",
            "tools/separate",
        ],
        ("plastic-cli", "bin/plastic") => &[
            "crates/plastic-core/tests/fixtures",
            "skills",
            "recipes",
            "docs",
            "tools/matte",
            "tools/capture",
            "tools/separate",
            "parity/tools/parity-tests.rs",
            "parity/tools/refresh-parity.sh",
            "parity/tools/refresh-parity.test.py",
            "parity/tools/publish-ledger.sh",
            "tools/gui-proof",
            "parity/schema.json",
        ],
        ("plastic-cli", "joins_regression") => &[
            ".local/fixtures/replay-prompting-habits/work/assets/cam_audio_proc.wav",
            "skills/plastic",
        ],
        ("plastic-cli", "cli2_core" | "r5_cli_capture") => {
            &[SUPPORT, "skills/plastic/commands", "tools/capture"]
        }
        (
            "plastic-cli",
            "cli2_media_guides" | "critical_media" | "r2_core_matte" | "r3_media_matte"
            | "gui2_code_matte",
        ) => &[
            SUPPORT,
            MATTE_FRAME,
            "tools/matte",
            "skills/plastic/commands",
        ],
        ("plastic-cli", "n1_matte" | "n6_audio_matte_media" | "n9_matte_defaults") => {
            &[SUPPORT, MATTE_FRAME, "tools/matte"]
        }
        ("plastic-cli", "r2_inspect") if uses_matte_helper => &[SUPPORT, "tools/matte"],
        ("plastic-cli", "x3_still_matte" | "f3_mcp_mattes") => &[SUPPORT, "tools/matte"],
        ("plastic-cli", "c1_cli_controls") => &[SUPPORT, "tools/gui-proof/critical-gui-record-reveal.c"],
        ("plastic-cli", "r5_cli_download") => &[SUPPORT, "skills/plastic/commands/download.md"],
        ("plastic-cli", _) => &[SUPPORT],
        _ => &[],
    }
}

#[cfg(test)]
#[path = "n9_matte_receipt_keys.rs"]
mod n9_matte_receipt_keys;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn esbuild_override_fingerprint_tracks_bytes_and_rejects_relative_paths() {
        let dir = Temp(std::env::temp_dir().join(format!(
            "plastic-esbuild-input-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
        fs::create_dir(&dir.0).unwrap();
        let path = dir.0.join("esbuild");
        fs::write(&path, b"first executable").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir_all(dir.0.join("tools/code-render")).unwrap();
        fs::write(
            dir.0.join("tools/code-render/determinism.test.mjs"),
            "// test fixture",
        )
        .unwrap();
        let root = dir.0.canonicalize().unwrap();
        let profile = Profile::CodeRender("tools/code-render/determinism.test.mjs");
        let capture = |override_path: &Path| {
            let mut digests = Digests::new(&root, None);
            // The fixture is its own renderer root, not the caller's checkout.
            digests.environment.remove("PLASTIC_HOME");
            digests.esbuild_override = Some(override_path.as_os_str().to_owned());
            digests.capture(profile, None)
        };
        let first = capture(&path).unwrap();
        fs::write(&path, b"different executable").unwrap();
        let second = capture(&path).unwrap();
        assert_ne!(first, second);
        let error = capture(Path::new("esbuild")).unwrap_err();
        assert!(error.to_string().contains("relative ESBUILD_BINARY_PATH"), "{error}");
    }

    #[test]
    fn node_module_overrides_fail_closed() {
        let mut environment = BTreeMap::new();
        environment.insert("NODE_OPTIONS".to_owned(), "--require=/tmp/hooks.js".into());
        assert!(reject_unfingerprinted_node_overrides(&environment).is_err());
        environment.clear();
        environment.insert("NODE_PATH".to_owned(), "/tmp/modules".into());
        assert!(reject_unfingerprinted_node_overrides(&environment).is_err());
        environment.clear();
        assert!(reject_unfingerprinted_node_overrides(&environment).is_ok());
    }

    #[test]
    fn library_profile_rejects_node_overrides_before_manifest_lookup() {
        let dir = Temp(std::env::temp_dir().join(format!(
            "plastic-node-profile-input-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
        fs::create_dir(&dir.0).unwrap();
        let root = dir.0.canonicalize().unwrap();
        let mut digests = Digests::new(&root, None);
        digests
            .environment
            .insert("NODE_OPTIONS".to_owned(), "--require=/tmp/hook.js".into());
        let error = digests
            .capture(
                Profile::Library("tools/library-proof/workflows.test.mjs", "proof"),
                None,
            )
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("NODE_OPTIONS cannot be fingerprinted safely")
        );
    }

    #[test]
    fn explicit_library_binary_override_uses_live_bytes_even_at_the_default_path() {
        const SELECTOR: &str = "PLASTIC_LIBRARY_PROOF_BIN";
        let checkout = GuiScratch::new("library-bin-checkout").unwrap();
        let frozen = GuiScratch::new("library-bin-frozen").unwrap();
        let live = checkout.path.join(CLI_BINARY);
        fs::create_dir_all(live.parent().unwrap()).unwrap();
        fs::write(&live, "first copy").unwrap();
        fs::write(frozen.path.join("plastic"), "first copy").unwrap();
        let mut digests = Digests::new(&checkout.path, Some(&frozen.path));
        digests.environment.remove(SELECTOR);
        let default_key = digests.cli(SELECTOR).unwrap();
        digests.environment.insert(SELECTOR.into(), live.clone().into_os_string());
        assert_eq!(digests.cli(SELECTOR).unwrap(), default_key);
        fs::write(&live, "replacement").unwrap();
        assert_ne!(digests.cli(SELECTOR).unwrap(), default_key);
        digests.environment.remove(SELECTOR);
        assert_eq!(digests.cli(SELECTOR).unwrap(), default_key);
    }

    #[test]
    fn empty_import_receipts_bind_the_cli_and_private_bundle() {
        let checkout = GuiScratch::new("empty-import-receipt").unwrap();
        let root = checkout.path.canonicalize().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .find(|path| path.join("tools/library-proof/projects.mjs").is_file())
            .unwrap();
        let library = root.join("tools/library-proof");
        fs::create_dir_all(&library).unwrap();
        for file in ["empty-import.test.mjs", "commands.mjs", "projects.mjs"] {
            fs::copy(source.join("tools/library-proof").join(file), library.join(file)).unwrap();
        }
        let helper = root.join(NODE_HELPER);
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        fs::copy(source.join(NODE_HELPER), &helper).unwrap();
        let format_ids = root.join("tools/format-ids.mjs");
        fs::create_dir_all(format_ids.parent().unwrap()).unwrap();
        fs::write(&format_ids, "format IDs before change").unwrap();
        for path in ["tools/matte", "tools/capture", "tools/separate"] {
            fs::create_dir_all(root.join(path)).unwrap();
        }
        let cli = root.join(CLI_BINARY);
        fs::create_dir_all(cli.parent().unwrap()).unwrap();
        for (slug, title) in [
            ("match-cut-sfx-edit", "Match-Cut SFX Edit"),
            ("untitled-project", "Untitled Project"),
        ] {
            let bundle = root
                .join(".local/proofs/library")
                .join(slug)
                .join(format!("{title}.bundle"));
            fs::create_dir_all(&bundle).unwrap();
            fs::write(&cli, format!("first CLI for {slug}")).unwrap();
            let project = bundle.join("project.json");
            fs::write(&project, br#"{"project":{"media":[]},"media":[]}"#).unwrap();
            let id = format!("node:tools/library-proof/empty-import.test.mjs::{slug}");
            let Some(profile @ Profile::Library(..)) = Profile::for_id(&id) else {
                panic!("empty-import verifier must use a library receipt profile: {id}");
            };
            let capture = || {
                let mut digests = Digests::new(&root, None);
                for name in [
                    "PLASTIC_HOME",
                    "PLASTIC_LIBRARY_PROOF_BIN",
                    "NODE_OPTIONS",
                    "NODE_PATH",
                    "ESBUILD_BINARY_PATH",
                ] {
                    digests.environment.remove(name);
                }
                digests.esbuild_override = None;
                for name in ["node", "ffmpeg", "ffprobe", "chromium", "swiftc"] {
                    digests.programs.insert(name, Some("fixture runtime".to_owned()));
                }
                digests.capture(profile, None).unwrap()
            };
            let first = capture();
            fs::write(&format_ids, format!("changed format identifiers for {slug}")).unwrap();
            let new_format_ids = capture();
            assert_ne!(first, new_format_ids, "{slug}: format IDs are renderer inputs");
            fs::write(&cli, format!("updated CLI for {slug}")).unwrap();
            let new_cli = capture();
            assert_ne!(new_format_ids, new_cli, "{slug}: CLI bytes are a verifier input");
            fs::write(&project, br#"{"project":{"media":["changed"]},"media":[]}"#).unwrap();
            let new_bundle = capture();
            assert_ne!(new_cli, new_bundle, "{slug}: private bundle bytes are a verifier input");
        }
    }

    #[test]
    fn new_cargo_verifiers_bind_their_external_files() {
        let cases = [
            ("cargo:plastic-render::r1_render_benchmark::r1_render_benchmark_dry_run_never_launches_an_editor_or_creates_output",
                "tools/gui-proof/r1_render_idle_benchmark.py"),
            ("cargo:plastic-cli::c1_cli_controls::project_reveal_requests_the_resolved_bundle_without_running_finder",
                "tools/gui-proof/critical-gui-record-reveal.c"),
            ("cargo:plastic-core::r1_render_match_cut::r1_render_match_cut_places_cues_framing_speech_and_black_tail",
                "recipes/match-cut"),
        ];
        let missing: Vec<_> = cases.into_iter().filter(|(id, path)| {
            let Some(Profile::Cargo(target, uses_matte_helper)) = Profile::for_id(id) else {
                panic!("missing Cargo profile for {id}");
            };
            !cargo_fixtures(target, uses_matte_helper).contains(path)
        }).collect();
        assert!(missing.is_empty(), "untracked external inputs: {missing:?}");
    }

    #[test]
    fn opt_in_cargo_proofs_account_for_active_overrides() {
        let scratch = GuiScratch::new("cargo-proof-overrides").unwrap();
        let root = scratch.path.canonicalize().unwrap();
        fs::create_dir(root.join("tests")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\n[package]\nname = \"plastic-cli\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        ).unwrap();
        fs::write(
            root.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"plastic-cli\"\nversion = \"0.0.0\"\n",
        ).unwrap();
        for target in ["bf4_retake_reasons", "r2_export_interchange"] {
            fs::write(root.join("tests").join(format!("{target}.rs")), "").unwrap();
        }
        let workspace = cargo_inputs::Workspace::load(&root).unwrap();
        let capture = |target: &str, name: &str, value: &Path| {
            let id = format!("cargo:plastic-cli::{target}::proof");
            let mut digests = Digests::new(&root, None);
            digests.cargo_context = Some("fixture".into());
            for tool in ["node", "ffmpeg", "ffprobe", "chromium", "swiftc", "xmllint"] {
                digests.programs.insert(tool, Some("fixture".into()));
            }
            digests.environment.clear();
            digests.esbuild_override = None;
            digests.environment.insert(name.into(), value.as_os_str().to_owned());
            digests.capture(Profile::for_id(&id).unwrap(), Some(&workspace))
        };
        let override_bin = root.join("fixture-plastic");
        fs::write(&override_bin, "first binary").unwrap();
        let bf4 = || capture("bf4_retake_reasons", "PLASTIC_BF4_TEST_BIN", &override_bin).unwrap();
        let first = bf4();
        fs::write(&override_bin, "second binary").unwrap();
        let changed = bf4();
        assert_ne!(first, changed);
        assert!(capture("bf4_retake_reasons", "PLASTIC_BF4_TEST_BIN", Path::new("plastic")).is_err());
        for name in ["PLASTIC_FCPXML_DTD", "PLASTIC_XMEML_DTD"] {
            assert!(capture("r2_export_interchange", name, Path::new("custom.dtd")).is_err());
        }
    }

    #[test]
    fn chromium_rejects_empty_or_relative_overrides() {
        let dir = Temp(std::env::temp_dir().join(format!(
            "plastic-chromium-input-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
        fs::create_dir(&dir.0).unwrap();
        let root = dir.0.canonicalize().unwrap();
        for value in ["", "relative/chrome"] {
            let mut digests = Digests::new(&root, None);
            digests
                .environment
                .insert("PLASTIC_CHROME".to_owned(), value.into());
            assert!(digests.program("chromium").is_err());
        }
    }

    #[test]
    fn swiftc_shim_fingerprint_tracks_the_xcode_compiler() {
        let dir = Temp(std::env::temp_dir().join(format!(
            "plastic-swiftc-input-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
        fs::create_dir(&dir.0).unwrap();
        let shim = dir.0.join("swiftc");
        let compiler = dir.0.join("xcode/swiftc");
        fs::create_dir_all(compiler.parent().unwrap()).unwrap();
        fs::write(&shim, b"system swiftc shim").unwrap();
        fs::write(&compiler, b"first Xcode compiler").unwrap();
        let xcrun = dir.0.join("xcrun");
        fs::write(
            &xcrun,
            format!("#!/bin/sh\nprintf '%s\\n' '{}'\n", compiler.display()),
        )
        .unwrap();
        fs::set_permissions(&xcrun, fs::Permissions::from_mode(0o700)).unwrap();
        let first = Digests::xcrun_swiftc_fingerprint(&shim, &xcrun).unwrap();
        fs::write(&compiler, b"replacement Xcode compiler").unwrap();
        let second = Digests::xcrun_swiftc_fingerprint(&shim, &xcrun).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn library_fixture_fingerprint_rejects_symlinked_private_ancestors() {
        let dir = Temp(std::env::temp_dir().join(format!(
            "plastic-library-input-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
        fs::create_dir_all(dir.0.join("actual/proofs/library/fixture/bundle")).unwrap();
        fs::create_dir(dir.0.join(".local")).unwrap();
        fs::remove_dir(dir.0.join(".local")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("actual"), dir.0.join(".local")).unwrap();
        assert!(
            private_directory(&dir.0, Path::new(".local/proofs/library/fixture/bundle")).is_err()
        );
    }
}

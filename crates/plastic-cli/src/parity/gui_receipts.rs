use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const DIRECTORY: &str = "parity/.receipts";
const VERSION: u8 = 5;

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct SourceRun {
    pub id: String,
    pub date: String,
    unix_seconds: u64,
}

impl SourceRun {
    fn new() -> Result<Self> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
        let output = Command::new("date")
            .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
            .output()?;
        ensure!(output.status.success(), "read full-run date");
        Ok(Self {
            id: format!("{}-{}", std::process::id(), now.as_nanos()),
            date: String::from_utf8(output.stdout)?.trim().to_owned(),
            unix_seconds: now.as_secs(),
        })
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct SharedHashes {
    editor_hash: String,
    editor_source_hash: String,
    harness_hash: String,
}

pub(super) struct Fingerprints {
    shared: SharedHashes,
    by_id: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Binding {
    command: String,
    declared_command: Option<String>,
    obligations: BTreeMap<String, Obligation>,
    input_fingerprint: String,
    source_run: SourceRun,
    receipt: Receipt,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FullRun {
    version: u8,
    source_run: SourceRun,
    hashes: Option<SharedHashes>,
    verifiers: BTreeMap<String, Binding>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Store<T> {
    full_run: T,
    checksum: String,
}

fn checksum(root: &Path, full_run: &FullRun) -> Result<String> {
    fingerprint(root, [], |sink| {
        serde_json::to_writer(sink, full_run)?;
        Ok(())
    })
}

fn path(root: &Path, create: bool) -> Result<PathBuf> {
    let dir = root.join(DIRECTORY);
    if create {
        match fs::create_dir(&dir) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.into()),
        }
    }
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "GUI receipt directory is not a directory"
    );
    let path = dir.join("gui.json");
    protect_ledger(root, &path, "GUI receipt store")?;
    Ok(path)
}

fn read(root: &Path) -> Result<FullRun> {
    let path = path(root, false).context("Open full-run GUI receipt store")?;
    let bytes = fs::read(path).context("Read full-run GUI receipt store")?;
    let raw: Value =
        serde_json::from_slice(&bytes).context("Corrupt full-run GUI receipt store")?;
    ensure!(
        raw["full_run"]["version"] == VERSION,
        "Unsupported receipt store version; run parity --full to seed GUI receipts"
    );
    let store: Store<FullRun> =
        serde_json::from_value(raw).context("Corrupt full-run GUI receipt store")?;
    let full = store.full_run;
    ensure!(
        full.version == VERSION,
        "Unsupported full-run GUI receipt version"
    );
    ensure!(
        !full.source_run.id.is_empty()
            && !full.source_run.date.is_empty()
            && full.verifiers.iter().all(|(id, binding)| {
                (if gui_step(id).is_some() {
                    full.hashes.is_some()
                } else {
                    receipt_inputs::Profile::for_id(id).is_some()
                }) && !binding.source_run.id.is_empty()
                    && !binding.source_run.date.is_empty()
                    && matches!(binding.receipt.outcome, Outcome::Passed | Outcome::Failed)
                    && binding.receipt.execution == Execution::Ran
                    && binding.receipt.receipt_age_seconds == Some(0)
                    && binding.receipt.carried_from.is_none()
            })
            && checksum(root, &full)? == store.checksum,
        "Corrupt full-run GUI receipt store"
    );
    Ok(full)
}

pub(super) fn collect_tree(
    root: &Path,
    dir: &Path,
    files: &mut BTreeSet<PathBuf>,
    internal_file_links: bool,
) -> Result<()> {
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "not a directory: {}",
        dir.display()
    );
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        let relative = path.strip_prefix(root)?;
        if relative.starts_with("tools")
            && (entry.file_name() == "__pycache__"
                || relative == Path::new("tools/code-render/node_modules/.cache"))
        {
            continue;
        }
        if kind.is_dir() {
            collect_tree(root, &path, files, internal_file_links)?;
        } else {
            if kind.is_symlink() && internal_file_links {
                let target = path.canonicalize()?;
                ensure!(
                    target.starts_with(root) && target.is_file(),
                    "renderer input link must refer to a file in the checkout: {}",
                    path.display()
                );
            } else {
                ensure!(kind.is_file(), "not a regular file: {}", path.display());
            }
            files.insert(relative.to_owned());
        }
    }
    Ok(())
}

pub(super) fn hash_links(
    root: &Path,
    files: &BTreeSet<PathBuf>,
    sink: &mut impl io::Write,
) -> Result<()> {
    for relative in files {
        let path = root.join(relative);
        if path.symlink_metadata()?.is_symlink() {
            // Links affect module resolution even when both targets have identical bytes.
            for path in [relative.as_path(), path.read_link()?.as_path()] {
                let name = path.as_os_str().as_bytes();
                sink.write_all(&(name.len() as u64).to_le_bytes())?;
                sink.write_all(name)?;
            }
        }
    }
    Ok(())
}

fn add_format_ids_to_harness(harness: &mut BTreeSet<PathBuf>) {
    harness.insert(Path::new("tools/format-ids.mjs").to_owned());
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Inputs {
    Default,
    RealProject,
    Layout,
}

impl Inputs {
    fn for_step(step: &str) -> Self {
        if uses_real_gui_fixture(step) {
            Self::RealProject
        } else if step == "layout-inspector-undo-redo-reopen" {
            Self::Layout
        } else {
            Self::Default
        }
    }

    fn fingerprint(self, root: &Path, frozen: Option<&Path>) -> Result<String> {
        let paths = [
            "crates/plastic-preview/tests/chat/fake-agent.sh",
            CLI_BINARY,
        ];
        fingerprint_inputs(root, paths.map(Path::new), frozen, None, |sink, _| {
            match self {
                Self::Default => (),
                Self::RealProject => hash_gui_fixture(root, &real_gui_project(root), sink, None)?,
                Self::Layout => {
                    let layout = std::env::var_os("PLASTIC_LAYOUT_PROOF_BUNDLE").map_or_else(
                        || root.join("crates/plastic-core/tests/fixtures/layout.bundle"),
                        |path| root.join(path),
                    );
                    let layout = layout.canonicalize()?;
                    let mut files = BTreeSet::new();
                    collect_tree(&layout, &layout, &mut files, false)?;
                    sink.write_all(
                        fingerprint(&layout, files.iter().map(PathBuf::as_path), |_| Ok(()))?
                            .as_bytes(),
                    )?;
                }
            }
            Ok(())
        })
    }
}

impl Fingerprints {
    pub(super) fn get(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).map(String::as_str)
    }

    pub(super) fn replace_keys(&mut self, keys: &BTreeMap<String, String>) {
        self.by_id.clone_from(keys);
    }

    pub(super) fn capture(
        root: &Path,
        frozen: Option<&Path>,
        ids: impl Iterator<Item = impl AsRef<str>>,
        expected: Option<&SharedHashes>,
    ) -> Result<Self> {
        let ids: Vec<_> = ids.collect();
        ensure!(!ids.is_empty(), "no GUI fingerprints requested");
        let editor_hash =
            fingerprint_inputs(root, [Path::new(PREVIEW_BINARY)], frozen, None, |_, _| {
                Ok(())
            })?;
        ensure!(
            expected.is_none_or(|hashes| hashes.editor_hash == editor_hash),
            "GUI editor binary hash changed"
        );
        let editor_source_hash =
            check_preview_build(root, frozen).context("GUI editor build unavailable")?;
        ensure!(
            expected.is_none_or(|hashes| hashes.editor_source_hash == editor_source_hash),
            "GUI editor source hash changed"
        );
        // The editor and release CLI load scripts and assets outside gui-proof.
        let mut harness = BTreeSet::new();
        let gui_dir = root.join("tools/gui-proof");
        ensure!(gui_dir.is_dir(), "GUI-proof harness unavailable");
        for name in [
            "run.py",
            "input_socket.py",
            "drive.swift",
            "ui_steps.py",
            "app_steps.py",
        ] {
            let path = Path::new("tools/gui-proof").join(name);
            if root.join(&path).exists() {
                harness.insert(path);
            }
        }
        for entry in fs::read_dir(&gui_dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if name.to_str().is_some_and(|name| {
                name.ends_with(".py") && !name.ends_with("_steps.py") && !name.starts_with("test_")
            }) {
                harness.insert(entry.path().strip_prefix(root)?.to_owned());
            }
        }
        let mut step_files = Vec::new();
        for entry in fs::read_dir(gui_dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|name| name.ends_with("_steps.py"))
                && !matches!(name.to_str(), Some("ui_steps.py" | "app_steps.py"))
            {
                let path = entry.path();
                let relative = path.strip_prefix(root)?;
                let input = repository_file(root, relative.to_str().context("GUI step path")?)?;
                step_files.push((relative.to_owned(), fs::read_to_string(input)?));
            }
        }
        step_files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        // Include installed renderer packages even when Git ignores them.
        // npm's .bin entries can be internal links to regular files.
        for name in [
            "tools/code-render",
            "tools/tsx-eval",
            "tools/matte",
            "tools/capture",
            "assets",
        ] {
            let dir = root.join(name);
            match dir.symlink_metadata() {
                Ok(_) => collect_tree(root, &dir, &mut harness, true)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error.into()),
            }
        }
        // Like the renderer folders above, a checkout without the file (test fixtures) skips it.
        if root.join("tools/format-ids.mjs").is_file() {
            add_format_ids_to_harness(&mut harness);
        }
        harness.retain(|path| {
            !path.starts_with("tools/code-render")
                || !path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| {
                        name.ends_with(".test.mjs")
                            || matches!(name, "motion-corpus.mjs" | "check-motion-corpus.mjs")
                    })
        });
        let harness_hash = fingerprint(root, harness.iter().map(PathBuf::as_path), |sink| {
            hash_links(root, &harness, sink)?;
            // These selectors can change which renderer dependencies run.
            let value = receipt_inputs::gui_runtime_fingerprint(root)?;
            sink.write_all(&(value.len() as u64).to_le_bytes())?;
            sink.write_all(value.as_bytes())?;
            Ok(())
        })?;
        ensure!(
            expected.is_none_or(|hashes| hashes.harness_hash == harness_hash),
            "GUI-proof harness hash changed"
        );
        // Real-project steps share a fixture that can contain GB of media.
        let shared = SharedHashes {
            editor_hash,
            editor_source_hash,
            harness_hash,
        };
        let mut groups = BTreeMap::new();
        let mut steps = BTreeMap::new();
        let mut by_id = BTreeMap::new();
        for id in ids {
            let id = id.as_ref();
            let Some(step) = gui_step(id) else { continue };
            let inputs = Inputs::for_step(step);
            let Some(hash) = groups
                .entry(inputs)
                .or_insert_with(|| inputs.fingerprint(root, frozen).ok())
            else {
                continue;
            };
            let double = format!("\"{step}\"");
            let single = format!("'{step}'");
            let mut paths: Vec<_> = step_files
                .iter()
                .filter(|(path, source)| {
                    source.contains(&double)
                        || source.contains(&single)
                        || (path.ends_with("inspector_steps.py")
                            && (step.starts_with("inspector-shader-")
                                || step.starts_with("export-")
                                || step == "timeline-context-clip-visibility"))
                })
                .map(|(path, _)| path.as_path())
                .collect();
            if paths
                .iter()
                .any(|path| path.ends_with("critical_gui_steps.py"))
            {
                paths.extend([
                    Path::new("tools/gui-proof/critical-gui-record-reveal.c"),
                    Path::new("tools/gui-proof/critical-gui-record-focus.sh"),
                ]);
            }
            if paths.iter().any(|path| {
                [
                    "caption_layer_steps.py",
                    "critical_gui_steps.py",
                    "relink_steps.py",
                ]
                .iter()
                .any(|name| path.ends_with(name))
            }) {
                paths.push(Path::new(
                    "crates/plastic-render/tests/fixtures/source-matte-person.png",
                ));
            }
            let key = steps
                .entry((inputs, paths))
                .or_insert_with_key(|(_, paths)| {
                    fingerprint(root, paths.iter().copied(), |sink| {
                        serde_json::to_writer(sink, &(&shared, hash))?;
                        Ok(())
                    })
                    .ok()
                });
            if let Some(key) = key {
                by_id.insert(id.to_owned(), key.clone());
            }
        }
        Ok(Self { shared, by_id })
    }
}

pub(super) struct Capture {
    path: PathBuf,
    _locks: Vec<fs::File>,
    run: FullRun,
    fresh: SourceRun,
}

impl Capture {
    pub(super) fn start(root: &Path, full: bool) -> Result<Self> {
        let path = path(root, true)?;
        // A concurrent live run must invalidate the old pass before executing
        // a test. An unlocked fallback could report failure and leave that
        // same old pass available for the next incremental run.
        let locks = lock_artifact_directories(&[&path])?;
        let fresh = SourceRun::new()?;
        let empty = || FullRun {
            version: VERSION,
            source_run: fresh.clone(),
            hashes: None,
            verifiers: BTreeMap::new(),
        };
        let capture = Self {
            path,
            _locks: locks,
            run: if full {
                empty()
            } else {
                read(root).unwrap_or_else(|_| empty())
            },
            fresh,
        };
        // The previous pass is no longer available once a full run starts.
        // Keep the store empty if this process stops or fails to publish.
        if full {
            capture.publish(root)?;
        }
        Ok(capture)
    }

    pub(super) fn select<'a>(
        &self,
        ledger: &[Obligation],
        specs: &Specs<'_>,
        input: impl Fn(&str) -> Option<&'a str>,
    ) -> BTreeMap<String, Receipt> {
        specs
            .iter()
            .filter_map(|(&id, commands)| {
                let binding = self.run.verifiers.get(id)?;
                let receipt = (input(id) == Some(binding.input_fingerprint.as_str())
                    && binding_matches(binding, ledger, id, commands, |cmd| {
                        verifier_command(id, cmd)
                    }))
                .then(|| carried_receipt(binding).ok())
                .flatten()?;
                Some((id.to_owned(), receipt))
            })
            .collect()
    }

    pub(super) fn invalidate(&mut self, root: &Path, specs: &Specs<'_>) -> Result<()> {
        let mut dirty = false;
        for &id in specs.keys() {
            dirty |= self.run.verifiers.remove(id).is_some();
        }
        // A stopped run must not make a superseded receipt visible again.
        if dirty {
            self.publish(root)?;
        }
        Ok(())
    }

    pub(super) fn prepare<'a>(
        &mut self,
        ledger: &[Obligation],
        specs: &Specs<'_>,
        receipts: &BTreeMap<String, Receipt>,
        input: impl Fn(&str) -> Option<&'a str>,
        gui: Option<&Fingerprints>,
    ) {
        if let Some(gui) = gui {
            self.run.hashes = Some(gui.shared.clone());
        }
        for (&id, commands) in specs {
            let Some(receipt) = receipts.get(id).filter(|receipt| {
                receipt.execution == Execution::Ran
                    && (receipt.outcome == Outcome::Failed || receipt.can_carry())
            }) else {
                continue;
            };
            let Some(input_fingerprint) = input(id) else {
                continue;
            };
            let declared = commands.first().copied();
            if commands.len() <= 1
                && let Ok(command) = verifier_command(id, declared)
            {
                self.run.verifiers.insert(
                    id.to_owned(),
                    Binding {
                        command,
                        declared_command: declared.map(str::to_owned),
                        obligations: bindings(ledger, id),
                        input_fingerprint: input_fingerprint.to_owned(),
                        source_run: self.fresh.clone(),
                        receipt: receipt.clone(),
                    },
                );
            }
        }
    }

    pub(super) fn publish(&self, root: &Path) -> Result<()> {
        let store = Store {
            checksum: checksum(root, &self.run)?,
            full_run: &self.run,
        };
        write_artifact(
            &self.path,
            &format!("{}\n", serde_json::to_string_pretty(&store)?),
        )
        .context("write full-run GUI receipt store")
    }
}

fn verifier_command(id: &str, declared: Option<&str>) -> Result<String> {
    if let Some(step) = gui_step(id) {
        check_cmd(declared, "python3", &gui_args(step))?;
        return Ok(command(step));
    }
    receipt_inputs::Profile::for_id(id)
        .context("unknown verifier runner")?
        .command(id, declared)
}

fn command(step: &str) -> String {
    format!("python3 {}", gui_args(step).join(" "))
}

pub(super) fn obligation_bindings<'a>(
    ledger: &'a [Obligation],
    id: &'a str,
) -> impl Iterator<Item = (&'a str, &'a Obligation)> {
    ledger
        .iter()
        .filter(move |row| {
            !row.status.decided() && row.verifiers.iter().any(|v| v.id == id)
        })
        .map(|row| (row.id.as_str(), row))
}

fn bindings(ledger: &[Obligation], id: &str) -> BTreeMap<String, Obligation> {
    obligation_bindings(ledger, id)
        .map(|(id, row)| (id.to_owned(), row.clone()))
        .collect()
}

fn same_obligations(binding: &Binding, ledger: &[Obligation], id: &str) -> bool {
    obligation_bindings(ledger, id).eq(binding
        .obligations
        .iter()
        .map(|(id, row)| (id.as_str(), row)))
}

fn binding_matches(
    binding: &Binding,
    ledger: &[Obligation],
    id: &str,
    commands: &BTreeSet<&str>,
    command: impl FnOnce(Option<&str>) -> Result<String>,
) -> bool {
    let declared = commands.first().copied();
    commands.len() <= 1
        && declared == binding.declared_command.as_deref()
        && command(declared).is_ok_and(|cmd| cmd == binding.command)
        && same_obligations(binding, ledger, id)
}

fn carried_receipt(binding: &Binding) -> Result<Receipt> {
    ensure!(
        binding.receipt.outcome == Outcome::Passed,
        "Previous verifier receipt did not pass"
    );
    let mut receipt = binding.receipt.clone();
    receipt.execution = Execution::Carried;
    receipt.receipt_age_seconds = Some(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)?
            .as_secs()
            .saturating_sub(binding.source_run.unix_seconds),
    );
    receipt.carried_from = Some(binding.source_run.clone());
    Ok(receipt)
}

pub(super) fn check_carried(
    root: &Path,
    ledger: &[Obligation],
    specs: &Specs<'_>,
    receipts: &BTreeMap<String, Receipt>,
    inputs: &receipt_inputs::Inputs,
) -> bool {
    let carried: Specs<'_> = specs
        .iter()
        .filter(|&(&id, _)| {
            gui_step(id).is_none()
                && receipts[id].outcome == Outcome::Passed
                && receipts[id].execution == Execution::Carried
        })
        .map(|(&id, commands)| (id, commands.clone()))
        .collect();
    if carried.is_empty() {
        return true;
    }
    let Ok(run) = read(root) else { return false };
    carried.iter().all(|(&id, commands)| {
        let Some(binding) = run.verifiers.get(id) else {
            return false;
        };
        let Some(profile) = receipt_inputs::Profile::for_id(id) else {
            return false;
        };
        inputs.get(id) == Some(binding.input_fingerprint.as_str())
            && binding_matches(binding, ledger, id, commands, |cmd| {
                profile.command(id, cmd)
            })
            && carried_receipt(binding).is_ok_and(|receipt| same_receipt(receipt, &receipts[id]))
    })
}

pub(super) fn same_receipt(mut observed: Receipt, expected: &Receipt) -> bool {
    // Age is a display value measured when parity generated the report.
    observed.receipt_age_seconds = expected.receipt_age_seconds;
    observed == *expected
}

pub(super) fn carry_gui(
    root: &Path,
    ledger: &[Obligation],
    specs: &Specs<'_>,
) -> BTreeMap<String, Receipt> {
    carry_gui_with_keys(root, ledger, specs).0
}

pub(super) fn carry_gui_with_keys(
    root: &Path,
    ledger: &[Obligation],
    specs: &Specs<'_>,
) -> (BTreeMap<String, Receipt>, BTreeMap<String, String>) {
    let ids = specs
        .keys()
        .copied()
        .filter(|id| gui_step(id).is_some())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return (BTreeMap::new(), BTreeMap::new());
    }
    let full = read(root);
    let current = full.as_ref().ok().and_then(|run| {
        let hashes = run.hashes.as_ref()?;
        Some(Fingerprints::capture(
            root,
            None,
            ids.iter()
                .copied()
                .filter(|id| run.verifiers.contains_key(*id)),
            Some(hashes),
        ))
    });
    let reuse = |id: &str| -> Result<Receipt> {
        let run = full
            .as_ref()
            .map_err(|error| anyhow::anyhow!("{error:#}"))?;
        let binding = run
            .verifiers
            .get(id)
            .context("No receipt for verifier in the last full run")?;
        let declared = &specs[id];
        ensure!(
            declared.len() <= 1
                && declared.first().copied() == binding.declared_command.as_deref()
                && binding.command == command(gui_step(id).expect("GUI verifier has a GUI step")),
            "GUI verifier command changed"
        );
        ensure!(
            same_obligations(binding, ledger, id),
            "GUI verifier obligation bindings changed"
        );
        let current = current
            .as_ref()
            .context("Current GUI fingerprints unavailable")?
            .as_ref()
            .map_err(|error| anyhow::anyhow!("{error:#}"))?;
        let fingerprint = current
            .by_id
            .get(id)
            .context("GUI verifier input fingerprint unavailable")?;
        ensure!(
            binding.input_fingerprint == *fingerprint,
            "GUI verifier input fingerprint changed"
        );
        carried_receipt(binding)
    };
    let mut receipts: BTreeMap<_, _> = ids
        .into_iter()
        .map(|id| {
            let receipt = reuse(id)
                .unwrap_or_else(|error| Receipt::new(Outcome::StaleGui, format!("{error:#}")));
            (id.to_owned(), receipt)
        })
        .collect();
    if receipts.values().any(Receipt::can_carry) {
        // A full run replaces the store when it starts. Check again after
        // hashing inputs so a superseded pass cannot survive that replacement.
        let latest = read(root);
        for (id, receipt) in receipts
            .iter_mut()
            .filter(|(_, receipt)| receipt.can_carry())
        {
            let unchanged =
                full.as_ref()
                    .ok()
                    .zip(latest.as_ref().ok())
                    .is_some_and(|(before, after)| {
                        before.source_run == after.source_run
                            && before.hashes == after.hashes
                            && before.verifiers.get(id) == after.verifiers.get(id)
                    });
            if !unchanged {
                *receipt = Receipt::new(
                    Outcome::StaleGui,
                    "GUI receipt store changed during validation",
                );
            }
        }
    }
    let keys = receipts
        .iter()
        .filter_map(|(id, receipt)| {
            if !receipt.can_carry() {
                return None;
            }
            let key = &full.as_ref().ok()?.verifiers.get(id)?.input_fingerprint;
            Some((id.clone(), key.clone()))
        })
        .collect();
    (receipts, keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn gui_harness_fingerprint_tracks_format_ids() {
        let path = std::env::temp_dir().join(format!(
            "plastic-gui-format-ids-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let scratch = Scratch(path);
        let format_ids = scratch.0.join("tools/format-ids.mjs");
        fs::create_dir_all(format_ids.parent().unwrap()).unwrap();
        fs::write(&format_ids, "first identifiers").unwrap();
        let root = scratch.0.canonicalize().unwrap();
        let mut harness = BTreeSet::new();
        add_format_ids_to_harness(&mut harness);
        assert!(harness.contains(Path::new("tools/format-ids.mjs")));
        let first = fingerprint(&root, harness.iter().map(PathBuf::as_path), |sink| {
            hash_links(&root, &harness, sink)
        })
        .unwrap();
        fs::write(&format_ids, "changed identifiers").unwrap();
        let changed = fingerprint(&root, harness.iter().map(PathBuf::as_path), |sink| {
            hash_links(&root, &harness, sink)
        })
        .unwrap();
        assert_ne!(first, changed);
    }
}

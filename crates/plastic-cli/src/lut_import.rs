use anyhow::{Context, Result, ensure};
use plastic_core::{
    color::{LutSource, is_known_preset, parse_cube},
    tsx::{Diagnostic, Tree},
};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Serialize)]
pub(crate) struct LutImport {
    source: PathBuf,
    pub(crate) path: PathBuf,
    #[serde(skip)]
    bytes: Vec<u8>,
}

pub(crate) fn report_rejected(error: anyhow::Error, imports: &[LutImport]) -> anyhow::Error {
    if imports.is_empty() {
        return error;
    }
    let mut report = format!("{error:#}");
    for import in imports {
        use std::fmt::Write as _;
        let name = import.source.file_name().unwrap_or(import.source.as_os_str());
        let _ = write!(report, "\nimported LUT: {} ({})", name.to_string_lossy(), import.path.display());
    }
    anyhow::anyhow!(report)
}

pub(crate) fn resolve(
    tree: &mut Tree,
    project: &Path,
    base: &Path,
) -> Result<(Vec<LutImport>, Vec<String>)> {
    let mut imports = BTreeMap::new();
    let mut errors = Vec::new();
    let project = project.canonicalize()?;
    let owned = project.join("luts");
    let canonical_owned = owned.canonicalize().ok();
    for item in tree.root.children.iter_mut().flat_map(|track| &mut track.children) {
        if !matches!(
            item.kind.as_str(),
            "clip" | "image" | "code" | "text" | "adjustment"
        ) {
            continue;
        }
        let Some(grade) = item.props.get_mut("colorGrade").and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(lut) = grade.get_mut("lut").and_then(Value::as_object_mut) else { continue };
        let mut warn = |field| tree.diagnostics.push(Diagnostic {
            severity: "warning",
            line: item.line,
            message: format!("malformed colorGrade.lut{field}; field ignored"),
        });
        if lut.get("preset").is_some_and(|p| !p.as_str().is_some_and(is_known_preset)) {
            lut.remove("preset");
            warn(".preset");
        }
        if lut.get("file").is_some_and(|file| !file.is_string()) {
            lut.remove("file");
            warn(".file");
        }
        if lut.contains_key("preset") {
            // A preset took precedence over a file before grade recovery.
            if lut.remove("file").is_some() {
                warn(".file");
            }
            continue;
        }
        let Some(raw) = lut.get("file").and_then(Value::as_str) else {
            grade.remove("lut");
            warn("");
            continue;
        };
        if tree.resolved_luts.contains_key(raw) {
            continue;
        }
        let resolved = (|| -> Result<()> {
            let relative = Path::new(raw).strip_prefix("luts").ok();
            let path = if let Some(relative) = relative {
                owned.join(relative)
            } else {
                base.join(crate::shellexpand_home(raw))
            };
            // Recognize the directory even if an alias changes its spelling or
            // the final file symlink leads somewhere else.
            let in_bundle = relative.or_else(|| {
                path.ancestors().find_map(|ancestor| {
                    let project_spelling = ancestor.file_name()? == "luts"
                        && ancestor.parent()?.canonicalize().ok().as_ref() == Some(&project);
                    let same_directory = canonical_owned
                        .as_ref()
                        .is_some_and(|dir| ancestor.canonicalize().ok().as_ref() == Some(dir));
                    if project_spelling || same_directory {
                        path.strip_prefix(ancestor).ok()
                    } else {
                        None
                    }
                })
            });
            if let Some(relative) = in_bundle {
                let mut parts = relative.components();
                ensure!(
                    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none(),
                    "LUT path must name a regular file in the project's luts folder: {raw}"
                );
            }
            let source = path
                .canonicalize()
                .with_context(|| format!("read LUT {}", path.display()))?;
            ensure!(
                source
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("cube")),
                "LUT must be a .cube file: {raw}"
            );
            let already_owned = in_bundle.is_some() || source.starts_with(&owned);
            if already_owned {
                ensure!(
                    source.parent() == Some(&owned) && path.symlink_metadata()?.is_file(),
                    "LUT path must name a regular file in the project's luts folder: {raw}"
                );
            }
            let bytes =
                fs::read(&source).with_context(|| format!("read LUT {}", source.display()))?;
            let mut parsed = parse_cube(std::str::from_utf8(&bytes)?)
                .with_context(|| format!("parse LUT {}", source.display()))?
                .source;
            let filename = if already_owned {
                source
                    .file_name()
                    .and_then(|name| name.to_str())
                    .context("LUT file name must be UTF-8")?
                    .to_owned()
            } else {
                format!("{}.cube", hex::encode(Sha256::digest(&bytes)))
            };
            let path = PathBuf::from("luts").join(&filename);
            if !already_owned {
                check_destination(&owned, &owned.join(filename), &bytes)?;
                imports.entry(path.clone()).or_insert_with(|| LutImport {
                    source,
                    path: path.clone(),
                    bytes,
                });
            }
            if let LutSource::Cube { file, .. } = &mut parsed {
                *file = Some(path);
            }
            tree.resolved_luts.insert(raw.to_owned(), parsed);
            Ok(())
        })();
        if let Err(error) = resolved {
            errors.push(format!("line {}: {error:#}", item.line));
        }
    }
    Ok((imports.into_values().collect(), errors))
}

fn check_destination(dir: &Path, dest: &Path, bytes: &[u8]) -> Result<()> {
    match dir.symlink_metadata() {
        Ok(meta) => ensure!(
            meta.is_dir(),
            "project's luts folder must be a directory, not a symlink"
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("check project's luts folder"),
    }
    match dest.symlink_metadata() {
        Ok(meta) => check_existing(dest, bytes, &meta),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("check LUT {}", dest.display())),
    }
}

fn check_existing(dest: &Path, bytes: &[u8], meta: &fs::Metadata) -> Result<()> {
    ensure!(
        meta.is_file() && fs::read(dest)? == bytes,
        "LUT already exists with different contents: {}",
        dest.display()
    );
    Ok(())
}

pub(crate) fn publish(project: &Path, imports: &[LutImport]) -> Result<()> {
    if imports.is_empty() {
        return Ok(());
    }
    let dir = project.join("luts");
    fs::create_dir_all(&dir)?;
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "project's luts folder must not be a symlink"
    );
    let stage = crate::TempDir::new_in(&dir)?;
    for import in imports {
        ensure!(
            fs::read(&import.source)? == import.bytes,
            "LUT changed during apply: {}",
            import.source.display()
        );
        let dest = project.join(&import.path);
        let staged = stage
            .0
            .join(import.path.file_name().context("LUT file name")?);
        fs::write(&staged, &import.bytes)?;
        match fs::hard_link(staged, &dest) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                check_existing(&dest, &import.bytes, &dest.symlink_metadata()?)?;
            }
            Err(error) => {
                return Err(error).with_context(|| format!("copy LUT to {}", dest.display()));
            }
        }
    }
    Ok(())
}

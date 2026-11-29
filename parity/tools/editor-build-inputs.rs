use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    ".cargo",
    "rust-toolchain.toml",
    "crates/plastic-core/src",
    "crates/plastic-core/Cargo.toml",
    "crates/plastic-core/build.rs",
    "crates/plastic-media/src",
    "crates/plastic-media/Cargo.toml",
    "crates/plastic-media/build.rs",
    "crates/plastic-render/src",
    "crates/plastic-render/Cargo.toml",
    "crates/plastic-render/build.rs",
    "crates/plastic-preview/src",
    "crates/plastic-preview/assets",
    "crates/plastic-preview/Cargo.toml",
    "crates/plastic-preview/build.rs",
    "assets/fonts",
    "parity/tools/editor-build-inputs.rs",
    "skills/plastic-chat",
    "tools/separate/separate.py",
    "tools/separate/requirements.txt",
];

pub fn fingerprint(root: &Path) -> io::Result<String> {
    fn collect(root: &Path, relative: &Path, files: &mut BTreeSet<PathBuf>) -> io::Result<()> {
        let path = root.join(relative);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                files.insert(relative.to_owned());
            }
            Ok(metadata) if metadata.is_dir() => {
                for entry in fs::read_dir(&path)? {
                    collect(root, &relative.join(entry?.file_name()), files)?;
                }
            }
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "not a regular build input: {}",
                    path.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        Ok(())
    }

    let mut files = BTreeSet::new();
    for input in INPUTS {
        collect(root, Path::new(input), &mut files)?;
    }
    let mut digest = Sha256::new();
    for relative in files {
        let name = relative.as_os_str().as_encoded_bytes();
        let data = fs::read(root.join(&relative))?;
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name);
        digest.update((data.len() as u64).to_le_bytes());
        digest.update(data);
    }
    let mut hex = String::with_capacity(64);
    for byte in digest.finalize() {
        write!(hex, "{byte:02x}").expect("write digest to String");
    }
    Ok(hex)
}

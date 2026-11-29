use std::{env, path::PathBuf};

#[path = "../../parity/tools/editor-build-inputs.rs"]
mod editor_build_inputs;

fn main() -> std::io::Result<()> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    for input in editor_build_inputs::INPUTS {
        let path = root.join(input);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let identity = editor_build_inputs::fingerprint(&root)?;
    println!("cargo:rustc-env=PLASTIC_WRITER_BUILD_ID={identity}");
    Ok(())
}

use std::{env, fs, path::PathBuf};

#[path = "../../parity/tools/editor-build-inputs.rs"]
mod editor_build_inputs;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets");
    let crate_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = crate_dir.join("../..");
    for input in editor_build_inputs::INPUTS {
        let path = root.join(input);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let fingerprint = editor_build_inputs::fingerprint(&root)?;
    println!("cargo:rustc-env=PLASTIC_EDITOR_BUILD_FINGERPRINT={fingerprint}");
    let fonts = [
        "Geist-Regular.ttf",
        "Geist-SemiBold.ttf",
        "GeistMono-Regular.ttf",
    ];
    let mut source = String::from("const GEIST_FONTS: &[&[u8]] = &[\n");
    for font in fonts {
        let path = crate_dir.join("assets/fonts").join(font);
        if path.is_file() {
            source.push_str(&format!(
                "    include_bytes!({:?}),\n",
                path.to_str().unwrap()
            ));
        }
    }
    source.push_str("];\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("fonts.rs"),
        source,
    )
}

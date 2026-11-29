use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("clean recovery test fixture");
    }
}

#[test]
fn f2_only_focused_corrupt_bundles_dispatch_recovery() -> anyhow::Result<()> {
    let root = std::env::temp_dir();
    let dir = Command::new("/usr/bin/mktemp")
        .current_dir(&root)
        .args(["-d", "f2_project_open.XXXXXXXX"])
        .output()?;
    assert!(dir.status.success());
    let scratch = Scratch(
        root.join(String::from_utf8(dir.stdout)?.trim())
            .canonicalize()?,
    );
    let root = &scratch.0;
    for name in ["home", "library"] {
        fs::create_dir(root.join(name))?;
    }
    let plastic = root.join("plastic");
    fs::hard_link(env!("CARGO_BIN_EXE_plastic"), &plastic)
        .or_else(|_| fs::copy(env!("CARGO_BIN_EXE_plastic"), &plastic).map(|_| ()))?;
    let preview = root.join("plastic-preview");
    fs::write(
        &preview,
        r#"#!/bin/zsh
set -euo pipefail
printf '%s\n' "$@" > "$F2_RECORD.tmp"
/bin/mv "$F2_RECORD.tmp" "$F2_RECORD"
"#,
    )?;
    fs::set_permissions(&preview, fs::Permissions::from_mode(0o700))?;
    let record = root.join("preview-args");
    let cli = || {
        let mut cmd = Command::new(&plastic);
        cmd.current_dir(root)
            .env("HOME", root.join("home"))
            .env("PLASTIC_LIBRARY", root.join("library"))
            .env("F2_RECORD", &record);
        cmd
    };
    let original = root.join("original.plastic");
    let created = cli()
        .args(["project", "create", "Original", "--out"])
        .arg(&original)
        .output()?;
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    let original_bytes = fs::read(original.join("project.json"))?;
    let copy = root.join("copy.plastic");
    fs::create_dir(&copy)?;
    let corrupt = b"{not JSON\n";
    fs::write(copy.join("project.json"), &original_bytes)?;
    fs::write(copy.join("project.json"), corrupt)?;

    let background = cli().args(["project", "open"]).arg(&copy).output()?;
    assert!(!background.status.success());
    assert!(String::from_utf8_lossy(&background.stderr).contains("parse project"));
    let package = root.join("invalid.plasticproj");
    fs::write(&package, b"not a ZIP file")?;
    let invalid = cli()
        .args(["project", "open", "--focus"])
        .arg(package)
        .output()?;
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("ZIP file"));
    assert!(!record.exists());

    let focused = cli()
        .args(["project", "open", "--focus", "--at", "1.25"])
        .arg(&copy)
        .output()?;
    assert!(
        focused.status.success(),
        "{}",
        String::from_utf8_lossy(&focused.stderr)
    );
    let report: Value = serde_json::from_slice(&focused.stdout)?;
    assert_eq!(report["project"], serde_json::json!(copy));
    assert_eq!(report["recovery"], true);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !record.is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let recorded = fs::read_to_string(record)?;
    let args: Vec<_> = recorded.lines().collect();
    assert_eq!(
        &args[..4],
        &[copy.to_str().unwrap(), "--at", "1.25", "--failed-cli-open"]
    );
    assert!(args[4].contains("project.json") && args[4].contains("parse project"));
    assert_eq!(fs::read(copy.join("project.json"))?, corrupt);
    assert!(
        !copy.join(".plastic").exists(),
        "recovery must not open the source as an editor"
    );
    assert_eq!(fs::read(original.join("project.json"))?, original_bytes);
    assert_eq!(fs::read_dir(root.join("library"))?.count(), 0);
    Ok(())
}

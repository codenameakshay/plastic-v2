#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::process::Command;
use support::{Scratch, passed, repo};

#[test]
fn capture_falls_back_to_bundled_chromium_after_a_failed_download() {
    let scratch = Scratch::new();
    let mut command = Command::new("node");
    command
        .env("R5_PLASTIC_BINARY", env!("CARGO_BIN_EXE_plastic"))
        .env("HOME", &scratch.0)
        .env("PLASTIC_LIBRARY", scratch.0.join("library"))
        .env("TMPDIR", &scratch.0)
        .current_dir(repo())
        .args([
            "--test",
            "--test-reporter=tap",
            "tools/capture/r5_cli_browser.test.mjs",
        ]);
    let report = passed(command.output().unwrap());
    assert!(report.contains("# pass 1"), "{report}");
}

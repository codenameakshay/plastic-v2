use crate::support::Fixture;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

pub fn executable(f: &Fixture, name: &str, script: &str) {
    f.write(name, script);
    fs::set_permissions(f.path(name), fs::Permissions::from_mode(0o700)).unwrap();
}

pub fn stub_preview(f: &Fixture) {
    fs::create_dir_all(f.path("bin")).unwrap();
    // macOS kills a signed binary that is overwritten in place after it has run.
    let _ = fs::remove_file(f.path("bin/plastic"));
    fs::copy(env!("CARGO_BIN_EXE_plastic"), f.path("bin/plastic")).unwrap();
    executable(
        f,
        "bin/plastic-preview",
        r#"#!/bin/bash
set -euo pipefail
# Supports --no-activate; never talks to the desktop.
printf '%s\n' "$@" > "$1/launch-args"
printf '%s' "$TMPDIR" > "$1/launch-tmpdir"
printf '{"pid":%s}\n' "$$" > "$1/.plastic/stub-state"
/bin/mv "$1/.plastic/stub-state" "$1/.plastic/app.json"
# Keep the same PID alive until the CLI has observed the published window.
i=0
while [ -d "$1" ] && [ "$i" -lt 200 ] && [ ! -f "$1/stub-stop" ]; do
    /bin/sleep 0.05
    i=$((i+1))
done
"#,
    );
}

pub fn stub_cli(f: &Fixture) -> Command {
    let mut command = Command::new(f.path("bin/plastic"));
    command
        .current_dir(&f.dir.0)
        .env("PATH", f.path("bin"))
        .env("HOME", f.path("home"))
        .env("PLASTIC_LIBRARY", f.path("library"))
        .env("PLASTIC_HOME", crate::support::repo())
        .env("TMPDIR", &f.dir.0);
    command
}

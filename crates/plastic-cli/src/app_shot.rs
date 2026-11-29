//! `plastic app screenshot`: a PNG of the open editor's window.

use anyhow::{Context, Result, bail};
use serde_json::json;
use std::path::Path;
use std::process::{Command, Stdio};

/// The editor window's id: tools/gui-proof/drive.swift prints "x y w h windowId" for a pid.
fn window_id(pid: i64) -> Result<u32> {
    let drive = crate::repo_root().join("tools/gui-proof/drive.swift");
    let found = Command::new("swift").arg(&drive).args(["bounds", &pid.to_string()]).stdin(Stdio::null()).output().context("run swift (install Xcode command line tools)")?;
    if !found.status.success() {
        bail!("no window for the editor (pid {pid}): {}", String::from_utf8_lossy(&found.stderr).trim());
    }
    String::from_utf8_lossy(&found.stdout).split_whitespace().last().and_then(|id| id.parse().ok()).with_context(|| format!("window id from {drive:?}"))
}

pub fn screenshot(project: &Path, out: &Path) -> Result<serde_json::Value> {
    let state = crate::app_windows::wake_if_asleep(project)?;
    let pid = state["pid"].as_i64().context("the editor's app.json has no pid")?;
    let id = window_id(pid)?;
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    let shot = Command::new("screencapture").args(["-x", "-o"]).arg(format!("-l{id}")).arg(out).stdin(Stdio::null()).output().context("run screencapture")?;
    if !shot.status.success() || !out.is_file() {
        bail!("screencapture wrote nothing (grant Screen Recording to this terminal in System Settings > Privacy & Security): {}", String::from_utf8_lossy(&shot.stderr).trim());
    }
    Ok(json!({ "out": out, "window": id, "pid": pid }))
}

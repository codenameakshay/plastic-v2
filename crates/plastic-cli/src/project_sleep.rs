use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Debug)]
pub struct Unavailable(pub(crate) String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unavailable {}

pub(crate) fn not_running() -> Unavailable {
    Unavailable(
        "Plastic is not running. Open the app, or use a command that works on the bundle instead."
            .into(),
    )
}

pub fn set(project: Option<PathBuf>, asleep: bool) -> Result<Value> {
    let project = super::app_windows::target(project)?;
    let cmd = if asleep { "sleep" } else { "wake" };
    let state = super::app_command(&project, json!({"cmd": cmd}))?;
    ensure!(
        state["asleep"].as_bool() == Some(asleep),
        "editor did not {cmd}: {}",
        state["status"]
            .as_str()
            .context("use an editor with sleep and wake support")?
    );
    Ok(json!({"project": project, "asleep": asleep, "resources": state["resources"]}))
}

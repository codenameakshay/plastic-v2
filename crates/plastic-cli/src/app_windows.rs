use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Window {
    pid: i64,
    project: PathBuf,
}

fn macos(args: &[&str]) -> Result<Vec<u8>> {
    let scratch = crate::TempDir::new()?;
    let file = scratch.0.join("windows.swift");
    std::fs::write(&file, include_str!("app_windows.swift"))?;
    let output = Command::new("swift").arg(file).args(args)
        .stdin(Stdio::null()).output().context("run Swift window adapter")?;
    ensure!(output.status.success(), "Plastic window adapter: {}", String::from_utf8_lossy(&output.stderr).trim());
    Ok(output.stdout)
}

fn windows() -> Result<Vec<(PathBuf, Value)>> {
    let found: Vec<Window> = serde_json::from_slice(&macos(&["list"])?)?;
    let mut result = Vec::new();
    for window in found {
        if !window.project.is_absolute() || result.iter().any(|(path, _)| path == &window.project) {
            continue;
        }
        if let Ok(mut state) = crate::app_state(&window.project)
            && state["pid"].as_i64() == Some(window.pid)
        {
            state["project"] = json!(window.project);
            state["front"] = json!(result.is_empty());
            result.push((window.project, state));
        }
    }
    Ok(result)
}

pub fn target(project: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(project) = project {
        let project = project.canonicalize()?;
        crate::app_state(&project).map_err(|_| crate::project_sleep::Unavailable(format!(
            "Project {} is not open in a window; run `plastic app open` first", project.display()
        )))?;
        return Ok(project);
    }
    windows()?.into_iter().next().map(|(path, _)| path)
        .ok_or_else(|| crate::project_sleep::not_running().into())
}

pub fn context(project: Option<PathBuf>) -> Result<Value> {
    if let Some(project) = project {
        return Ok(match crate::app_state(&project) {
            Ok(state) => {
                let mut state = if state["sleep_reason"] == "inactive" {
                    wake_if_asleep(&project)?
                } else { state };
                state["running"] = json!(true);
                state["project"] = json!(project);
                state
            }
            Err(_) => json!({"running": false, "project": project}),
        });
    }
    let windows: Vec<_> = windows()?.into_iter().map(|(_, state)| state).collect();
    Ok(match windows.first() {
        Some(front) => {
            let mut report = front.clone();
            report["running"] = json!(true);
            report["windows"] = json!(windows);
            report
        }
        None => json!({"running": false, "windows": []}),
    })
}

pub fn switch(project: &Path) -> Result<Value> {
    let path = target(Some(project.to_owned()))?;
    let state = wake_if_asleep(&path)?;
    focus(&path, &state)?;
    Ok(json!({"project": path, "pid": state["pid"], "focus_requested": true}))
}

pub fn wake_if_asleep(project: &Path) -> Result<Value> {
    let state = crate::app_state(project)?;
    if state["asleep"] != true {
        return Ok(state);
    }
    let state = crate::app_command(project, json!({"cmd": "wake"}))?;
    ensure!(state["asleep"] == false, "could not wake editor: {}", state["status"]);
    Ok(state)
}

pub fn focus(project: &Path, state: &Value) -> Result<()> {
    let project = project.canonicalize()?;
    let pid = state["pid"].as_i64().context("missing editor pid")?.to_string();
    macos(&["focus", &pid, project.to_str().context("project path is not UTF-8")?])?;
    Ok(())
}

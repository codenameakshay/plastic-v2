use super::{PROVIDERS, Provider};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

pub(crate) struct Settings(PathBuf);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Blocked {
    Disabled,
    Missing,
    SignIn,
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Disabled => "This agent is disabled. Enable it in Settings.",
            Self::Missing => "Plastic could not find this CLI. Install it in Settings.",
            Self::SignIn => "Sign in to this CLI from Terminal, then retry.",
        })
    }
}

impl std::error::Error for Blocked {}

impl Settings {
    pub(crate) fn current() -> Result<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        Self::at(home.as_deref())
    }

    pub(super) fn at(home: Option<&Path>) -> Result<Self> {
        let home = home
            .filter(|dir| dir.is_absolute())
            .context("Set HOME to read agent settings")?;
        Ok(Self(
            home.join("Library/Application Support/plastic/agents.json"),
        ))
    }

    pub(crate) fn enabled(&self) -> Result<[bool; 2]> {
        let data = self.read()?;
        let mut enabled = [true; 2];
        for provider in PROVIDERS {
            if let Some(setting) = data.get(provider.key()) {
                enabled[provider as usize] =
                    setting.as_bool().context("Invalid agent enablement")?;
            }
        }
        Ok(enabled)
    }

    pub(crate) fn set(&self, provider: Provider, on: bool) -> Result<()> {
        let mut data = self.read()?;
        data[provider.key()] = json!(on);
        crate::app::atomic_json(&self.0, &data).context("Save agent settings")
    }

    fn read(&self) -> Result<Value> {
        let meta = match fs::symlink_metadata(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(json!({})),
            result => result.context("Read agent settings")?,
        };
        ensure!(
            meta.is_file() && meta.len() <= 4096,
            "Invalid agent settings file"
        );
        let data: Value =
            serde_json::from_slice(&fs::read(&self.0)?).context("Read agent settings")?;
        ensure!(data.is_object(), "Invalid agent settings");
        Ok(data)
    }

    pub(super) fn dispatch<T>(
        &self,
        provider: Provider,
        start: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        if !self.enabled()?[provider as usize] {
            return Err(Blocked::Disabled.into());
        }
        start()
    }
}

pub(crate) fn login_command(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "claude auth login",
        Provider::Codex => "codex login",
    }
}

pub(crate) fn signed_in(provider: Provider, cli: &Path) -> Option<bool> {
    let mut cmd = Command::new(cli);
    cmd.args(match provider {
        Provider::Claude => &["auth", "status", "--json"][..],
        Provider::Codex => &["login", "status"][..],
    })
    .stdin(Stdio::null())
    .env_remove("CLAUDECODE");
    let output = super::supervisor::bounded_diagnostics(
        cmd,
        Duration::from_secs(3),
        provider == Provider::Codex,
    )?;
    match provider {
        Provider::Claude => {
            let status = serde_json::from_slice::<Value>(&output).ok()?;
            if status["apiProvider"]
                .as_str()
                .is_some_and(|provider| provider != "firstParty")
            {
                return None;
            }
            status["loggedIn"].as_bool()
        }
        Provider::Codex => {
            let output = String::from_utf8_lossy(&output);
            if output.lines().any(|line| line.trim() == "Not logged in") {
                Some(false)
            } else if output
                .lines()
                .any(|line| line.trim().starts_with("Logged in using "))
            {
                Some(true)
            } else {
                None
            }
        }
    }
}

pub(crate) fn brew() -> Option<PathBuf> {
    super::process::executable("brew")
}

pub(super) fn reconcile(
    providers: &[(Provider, PathBuf)],
    selected: Option<Provider>,
) -> Option<Provider> {
    selected
        .filter(|choice| providers.iter().any(|(provider, _)| provider == choice))
        .or_else(|| providers.first().map(|(provider, _)| *provider))
}

fn install_command(brew: &Path, provider: Provider) -> Command {
    let cask = match provider {
        Provider::Claude => "claude-code",
        Provider::Codex => "codex",
    };
    let mut command = Command::new(brew);
    command
        .args(["install", "--cask", cask])
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
        .stdin(Stdio::null());
    command
}

pub(crate) fn install(provider: Provider) -> Result<()> {
    let brew = brew().context("Install Homebrew to install this agent from Plastic")?;
    let output = install_command(&brew, provider)
        .output()
        .context("Start the Homebrew installer")?;
    ensure!(
        output.status.success(),
        "Homebrew could not install {}: {}",
        provider.label(),
        String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(400)
            .collect::<String>()
    );
    Ok(())
}

#[cfg(test)]
#[path = "f2_provider_settings_tests.rs"]
mod f2_provider_settings_tests;

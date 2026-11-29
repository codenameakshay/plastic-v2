use super::Provider;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Choice {
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Choice {
    pub fn read(value: &Value) -> Self {
        let field = |name: &str| {
            value[name]
                .as_str()
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .filter(|s| {
                    s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
                })
                .map(str::to_owned)
        };
        Self {
            model: field("model"),
            effort: field("effort"),
        }
    }

    pub fn json(&self) -> Value {
        json!({"model": self.model, "effort": self.effort})
    }
}

pub(super) struct Catalog {
    models: Vec<(String, Vec<String>)>,
    default_efforts: Vec<String>,
}

impl Catalog {
    pub fn fallback(provider: Provider) -> Self {
        let models = match provider {
            Provider::Claude => ["sonnet", "opus", "haiku"]
                .map(|id| (id.into(), vec![]))
                .into(),
            Provider::Codex => vec![],
        };
        Self {
            models,
            default_efforts: vec![],
        }
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.models.iter().map(|(id, _)| id.as_str())
    }

    pub fn efforts(&self, model: Option<&str>) -> &[String] {
        self.models
            .iter()
            .find(|(id, _)| Some(id.as_str()) == model)
            .map_or(&self.default_efforts, |(_, efforts)| efforts)
    }

    pub fn resolve(&self, mut choice: Choice) -> Choice {
        if choice
            .model
            .as_deref()
            .is_some_and(|model| !self.ids().any(|id| id == model))
        {
            return Choice::default();
        }
        choice.effort = choice
            .effort
            .filter(|effort| self.efforts(choice.model.as_deref()).contains(effort));
        choice
    }

    pub fn discover(provider: Provider, executable: &Path) -> Self {
        let mut fallback = Self::fallback(provider);
        let args: &[&str] = match provider {
            Provider::Claude => &["--help"],
            Provider::Codex => &["debug", "models", "--bundled"],
        };
        if let Some(output) = probe(executable, args) {
            match provider {
                Provider::Claude => {
                    let help = String::from_utf8_lossy(&output);
                    if let Some((_, detail)) = help.split_once("--effort <") {
                        let detail = detail.split("\n  --").next().unwrap_or_default();
                        let mut levels = ["low", "medium", "high", "xhigh", "max"]
                            .into_iter()
                            .filter(|level| {
                                detail
                                    .split(|c: char| !c.is_ascii_alphabetic())
                                    .any(|word| word == *level)
                            })
                            .map(str::to_owned)
                            .collect::<Vec<_>>();
                        if levels.is_empty() {
                            levels = ["low", "medium", "high"].map(str::to_owned).into();
                        }
                        fallback.default_efforts = levels.clone();
                        for (id, efforts) in &mut fallback.models {
                            if id != "haiku" {
                                efforts.clone_from(&levels);
                            }
                        }
                    }
                }
                Provider::Codex => {
                    if let Ok(value) = serde_json::from_slice::<Value>(&output)
                        && let Some(models) = value["models"].as_array()
                    {
                        let models: Vec<_> = models
                            .iter()
                            .filter_map(|model| {
                                if model["visibility"].as_str().is_some_and(|v| v != "list") {
                                    return None;
                                }
                                let id = Choice::read(&json!({"model": model["slug"]})).model?;
                                let efforts = model["supported_reasoning_levels"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|level| Choice::read(level).effort)
                                    .collect();
                                Some((id, efforts))
                            })
                            .collect();
                        if !models.is_empty() {
                            fallback.default_efforts = ["low", "medium", "high"]
                                .map(str::to_owned)
                                .into_iter()
                                .filter(|level| {
                                    models.iter().all(|(_, levels): &(String, Vec<String>)| {
                                        levels.contains(level)
                                    })
                                })
                                .collect();
                            fallback.models = models;
                        }
                    }
                }
            }
        }
        fallback
    }
}

fn probe(executable: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let mut command = Command::new(executable);
    command
        .args(args)
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    super::supervisor::bounded_output(command, Duration::from_secs(3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn persisted_choices_accept_identifiers_not_options() {
        assert_eq!(
            Choice::read(&json!({"model": "vendor/model-1.2", "effort": "high"})).json(),
            json!({"model": "vendor/model-1.2", "effort": "high"}),
        );
        for invalid in [
            "-option",
            "two words",
            " a",
            "quoted=\"value\"",
            "line\nbreak",
        ] {
            assert_eq!(
                Choice::read(&json!({"model": invalid, "effort": invalid})),
                Choice::default(),
            );
        }
    }

    #[test]
    fn a_missing_codex_catalog_does_not_guess_a_model_or_effort() {
        let scratch = super::super::tests::Scratch::new();
        let catalog = Catalog::discover(Provider::Codex, &scratch.0.join("missing"));
        assert_eq!(
            catalog.resolve(Choice::read(&json!({"model":"gpt-5.4","effort":"high"}))),
            Choice::default(),
        );
        assert_eq!(
            catalog.resolve(Choice::read(&json!({"effort":"high"}))),
            Choice::default(),
        );
    }

    #[test]
    fn a_slow_catalog_probe_does_not_leave_its_wrapper_helpers_running() {
        let scratch = super::super::tests::Scratch::new();
        let agent = scratch.0.join("slow-cli");
        fs::write(
            &agent,
            br#"#!/bin/sh
(
    touch "$1/ready"
    for attempt in 1 2 3 4 5 6 7 8 9 10; do
        if [ -f "$1/release" ]; then
            touch "$1/escaped"
            exit
        fi
        /bin/sleep 0.5
    done
) &
wait
"#,
        )
        .unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o700)).unwrap();
        let started = Instant::now();
        assert!(probe(&agent, &[scratch.0.to_str().unwrap()]).is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(scratch.0.join("ready").is_file());
        fs::write(scratch.0.join("release"), b"").unwrap();
        std::thread::sleep(Duration::from_secs(1));
        assert!(
            !scratch.0.join("escaped").exists(),
            "timed-out helper was still running"
        );
    }

    #[test]
    fn reads_the_cli_catalog_and_offers_only_listed_effort_levels() {
        let scratch = super::super::tests::Scratch::new();
        let agent = scratch.0.join("fake-cli");
        fs::write(&agent, br#"#!/bin/sh
case "$*" in
  "--help") printf '%s\n' '  --effort <level>  Effort level (low, high)' ;;
  "debug models --bundled") printf '%s\n' '{"models":[{"slug":"my-codex","visibility":"list","supported_reasoning_levels":[{"effort":"medium"}]},{"slug":"internal","visibility":"hide"}]}' ;;
  *) exit 1 ;;
esac
"#).unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o700)).unwrap();
        let codex = Catalog::discover(Provider::Codex, &agent);
        assert_eq!(codex.ids().collect::<Vec<_>>(), ["my-codex"]);
        assert_eq!(codex.efforts(Some("my-codex")), ["medium"]);
        let claude = Catalog::discover(Provider::Claude, &agent);
        assert_eq!(
            claude.ids().collect::<Vec<_>>(),
            ["sonnet", "opus", "haiku"]
        );
        assert_eq!(claude.efforts(Some("opus")), ["low", "high"]);
        assert_eq!(claude.efforts(Some("haiku")).len(), 0);
    }
}

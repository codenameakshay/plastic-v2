use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[path = "codex_config.rs"]
mod codex_config;
#[path = "agent_install_design.rs"]
mod design;
#[path = "agent_install_fs.rs"]
mod disk;
use disk::{Batch, Entry};

#[derive(Subcommand)]
pub enum InstallCmd {
    /// Install (or remove) agent integration for the current user.
    Install(InstallArgs),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Agent {
    Claude,
    Codex,
    Cursor,
    Agents,
    All,
}

#[derive(Args)]
pub struct InstallArgs {
    #[arg(long, value_enum, default_value = "all")]
    agent: Agent,
    /// Install the skill into these directories only.
    #[arg(long, num_args = 1.., conflicts_with = "agent")]
    dir: Vec<PathBuf>,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    uninstall: bool,
}

const CLIENTS: [Agent; 4] = [Agent::Claude, Agent::Codex, Agent::Cursor, Agent::Agents];
const SKILL_ASSETS: &[(&str, &[u8])] = &[(
    "techniques/previews/caption-presets.jpg",
    include_bytes!("../../../skills/plastic/techniques/previews/caption-presets.jpg"),
)];

struct Paths {
    home: PathBuf,
    claude_profile: Option<PathBuf>,
    codex: PathBuf,
    cursor: PathBuf,
    bin: PathBuf,
}

impl Paths {
    fn read() -> Result<Self> {
        let home = env_path("HOME").context("HOME is not set")?;
        ensure!(home.is_absolute(), "HOME must be an absolute path");
        Ok(Self {
            claude_profile: env_path("CLAUDE_CONFIG_DIR"),
            codex: env_path("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            cursor: home.join(".cursor"),
            bin: crate::executable()?,
            home,
        })
    }

    fn config(&self, agent: Agent) -> PathBuf {
        match agent {
            Agent::Claude => self
                .claude_profile
                .as_ref()
                .unwrap_or(&self.home)
                .join(".claude.json"),
            Agent::Codex => self.codex.join("config.toml"),
            Agent::Cursor => self.cursor.join("mcp.json"),
            _ => unreachable!(),
        }
    }

    fn skill(&self, agent: Agent) -> PathBuf {
        let root = match agent {
            Agent::Claude => self
                .claude_profile
                .clone()
                .unwrap_or_else(|| self.home.join(".claude")),
            Agent::Codex => self.codex.clone(),
            Agent::Cursor => self.cursor.clone(),
            Agent::Agents => self.home.join(".agents"),
            Agent::All => unreachable!(),
        };
        root.join("skills/plastic")
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

#[derive(Deserialize, Serialize)]
enum Receipt {
    File(String),
    Link(PathBuf),
    Json {
        server: Value,
        created: bool,
        container_created: bool,
    },
    Toml {
        suffix: String,
        created: bool,
    },
}

type Receipts = BTreeMap<String, Receipt>;

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn key(path: &Path) -> String {
    digest(path.as_os_str().as_encoded_bytes())
}

pub fn run(InstallCmd::Install(a): InstallCmd, mcp: bool) -> Result<Value> {
    run_with_paths(a, mcp, Paths::read()?)
}

fn run_with_paths(a: InstallArgs, mcp: bool, paths: Paths) -> Result<Value> {
    ensure!(!mcp || a.dir.is_empty(), "--dir only applies to skills install");
    let state = paths.home.join(".local/state/plastic");
    let _lock = (!a.dry_run).then(|| disk::lock(&state)).transpose()?;
    let state_path = (!a.dry_run)
        .then(|| disk::resolve(&state.join("install.json")))
        .transpose()?;
    let state_before = state_path
        .as_deref()
        .map(Entry::read)
        .transpose()?
        .flatten();
    let mut receipts: Receipts = state_before
        .as_ref()
        .map(|s| serde_json::from_slice(s.bytes()?).context("read Plastic installer receipts"))
        .transpose()?
        .unwrap_or_default();
    let mut batch = Batch::default();
    let selection = CLIENTS
        .into_iter()
        .filter(|&client| a.agent == Agent::All || a.agent == client);
    let bin_dir = paths.home.join(".local/bin");
    let link = bin_dir.join("plastic");
    let mut results = Vec::new();
    // Guides as text plus binary assets (the caption-preset gallery), shared by --dir and per-agent installs.
    let guides = crate::docs::skill_files();
    let files: Vec<_> = guides
        .into_iter()
        .map(|(path, body)| (path, body.as_bytes()))
        .chain(SKILL_ASSETS.iter().copied())
        .map(|(path, body)| (path, body, None))
        .chain(design::FILES.iter().copied())
        .collect();
    let explicit_dirs = !a.dir.is_empty();
    for dir in &a.dir {
        let dir = disk::resolve(dir)?;
        if !a.dry_run {
            for (relative, body, mode) in &files {
                skill_file(&dir.join(relative), body, *mode, a.uninstall, &mut receipts, &mut batch)?;
            }
        }
        results.push(json!({ "path": dir,
            "files": files.iter().map(|(path, _, _)| dir.join(path)).collect::<Vec<_>>() }));
    }
    let selection = selection.filter(|_| !explicit_dirs);
    for client in selection {
        let agent = format!("{client:?}").to_lowercase();
        if mcp {
            if client == Agent::Agents {
                if a.agent == Agent::Agents {
                    results.push(json!({ "agent": agent, "status": "skipped", "reason": "~/.agents is a skill directory, not an MCP client" }));
                }
                continue;
            }
            let path = paths.config(client);
            let status = if a.dry_run {
                "dry-run"
            } else {
                configure(
                    &path,
                    &paths.bin,
                    client,
                    a.uninstall,
                    &mut receipts,
                    &mut batch,
                )
                .with_context(|| format!("edit {}", path.display()))?
            };
            results.push(json!({ "agent": agent, "path": path, "status": status }));
        } else {
            let dir = paths.skill(client);
            if !a.dry_run {
                for (relative, body, mode) in &files {
                    skill_file(
                        &dir.join(relative),
                        body,
                        *mode,
                        a.uninstall,
                        &mut receipts,
                        &mut batch,
                    )?;
                }
            }
            results.push(json!({ "agent": agent, "path": dir,
                "files": files.iter().map(|(path, _, _)| dir.join(path)).collect::<Vec<_>>() }));
        }
    }
    let on_path = if !mcp && !explicit_dirs {
        if !a.dry_run && (!a.uninstall || !receipts.values().any(|r| matches!(r, Receipt::File(_))))
        {
            binary_link(&link, &paths.bin, a.uninstall, &mut receipts, &mut batch)?;
        }
        let found = std::env::var_os("PATH").as_ref().is_some_and(|path| {
            std::env::split_paths(path).any(|dir| {
                dir == bin_dir
                    || dir
                        .canonicalize()
                        .ok()
                        .zip(bin_dir.canonicalize().ok())
                        .is_some_and(|(a, b)| a == b)
            })
        });
        results.push(json!({ "binary": paths.bin, "link": link, "on_path": found, "path_hint": (!found).then_some("Add ~/.local/bin to PATH to run plastic by name.") }));
        Some(found)
    } else {
        None
    };
    if let Some(state_path) = state_path {
        let after = (!receipts.is_empty())
            .then(|| serde_json::to_vec(&receipts))
            .transpose()?
            .map(|bytes| Entry::file(state_before.as_ref(), bytes));
        batch.plan(state_path, state_before, after)?;
        batch.commit()?;
    }
    Ok(
        json!({ "action": if a.uninstall { "uninstall" } else { "install" }, "dry_run": a.dry_run, "on_path": on_path, "targets": results }),
    )
}

fn skill_file(
    path: &Path,
    body: &[u8],
    mode: Option<u32>,
    remove: bool,
    receipts: &mut Receipts,
    batch: &mut Batch,
) -> Result<()> {
    // Do not follow a symlink at the file itself: a linked guide is user-owned.
    let path = disk::resolve(path.parent().context("skill parent")?)?
        .join(path.file_name().context("skill file")?);
    let before = Entry::read(&path)?;
    let id = key(&path);
    let owned = matches!(
        (receipts.get(&id), before.as_ref()), (Some(Receipt::File(hash)), Some(Entry::File(bytes, _))) if digest(bytes) == *hash
    );
    if remove {
        receipts.remove(&id);
        if owned {
            batch.plan(path, before, None)?;
        }
    } else {
        let after = match (mode, before.as_ref()) {
            (Some(mode), None) => Entry::File(body.to_vec(), mode),
            _ => Entry::file(before.as_ref(), body.to_vec()),
        };
        if before.as_ref() != Some(&after) {
            ensure!(
                before.is_none() || owned,
                "{} is not an unmodified Plastic install; move it before installing",
                path.display()
            );
            receipts.insert(id, Receipt::File(digest(body)));
            batch.plan(path, before, Some(after))?;
        }
    }
    Ok(())
}

fn binary_link(
    link: &Path,
    bin: &Path,
    remove: bool,
    receipts: &mut Receipts,
    batch: &mut Batch,
) -> Result<()> {
    let link = disk::link_path(link)?;
    let before = Entry::read(&link)?;
    let id = key(&link);
    let owned = matches!(
        (receipts.get(&id), before.as_ref()), (Some(Receipt::Link(saved)), Some(Entry::Link(target))) if saved == target
    );
    if remove {
        receipts.remove(&id);
        if owned {
            batch.plan(link, before, None)?;
        }
    } else if link != bin && !link.canonicalize().is_ok_and(|p| p == bin) {
        ensure!(
            before.is_none() || owned,
            "{} already exists; move it before installing Plastic",
            link.display()
        );
        receipts.insert(id, Receipt::Link(bin.to_owned()));
        batch.plan(link, before, Some(Entry::Link(bin.to_owned())))?;
    }
    Ok(())
}

fn configure(
    path: &Path,
    bin: &Path,
    client: Agent,
    remove: bool,
    receipts: &mut Receipts,
    batch: &mut Batch,
) -> Result<&'static str> {
    let path = disk::resolve(path)?;
    let before = Entry::read(&path)?;
    let original = before.as_ref().map(Entry::bytes).transpose()?;
    let bin = bin.to_str().context("MCP needs a UTF-8 executable path")?;
    let id = key(&path);
    let receipt = receipts.get(&id);
    let (after, receipt) = if client == Agent::Codex {
        configure_toml(original, bin, remove, receipt)?
    } else {
        configure_json(original, bin, remove, receipt, client)?
    };
    let after = after.map(|bytes| Entry::file(before.as_ref(), bytes));
    let status = if after == before {
        "unchanged"
    } else if remove {
        "removed"
    } else {
        "registered"
    };
    match receipt {
        Some(r) => {
            receipts.insert(id, r);
        }
        None => {
            receipts.remove(&id);
        }
    }
    batch.plan(path, before, after)?;
    Ok(status)
}

fn configure_json(
    original: Option<&[u8]>,
    bin: &str,
    remove: bool,
    receipt: Option<&Receipt>,
    client: Agent,
) -> Result<(Option<Vec<u8>>, Option<Receipt>)> {
    // Keep unrelated values as their original JSON, including large numbers.
    type Object = BTreeMap<String, Box<RawValue>>;
    let mut root: Object = original
        .map(serde_json::from_slice)
        .transpose()
        .context("parse JSON config")?
        .unwrap_or_default();
    let container = root.get("mcpServers");
    let container_created = container.is_none();
    let mut servers: Object = container
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .context("mcpServers must contain an object")?
        .unwrap_or_default();
    let existing: Option<Value> = servers
        .get("plastic")
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()?;
    let ownership = match receipt {
        Some(Receipt::Json {
            server,
            created,
            container_created,
        }) if existing.as_ref() == Some(server) => Some((*created, *container_created)),
        _ => None,
    };
    if remove {
        let Some((created, container_created)) = ownership else {
            return Ok((original.map(<[u8]>::to_vec), None));
        };
        servers.remove("plastic");
        if servers.is_empty() && container_created {
            root.remove("mcpServers");
        } else {
            root.insert("mcpServers".into(), to_raw_value(&servers)?);
        }
        if root.is_empty() && created {
            return Ok((None, None));
        }
        return Ok((Some(pretty_json(&root)?), None));
    }
    let mut server = json!({ "command": bin, "args": ["mcp"] });
    if client == Agent::Claude {
        server["type"] = json!("stdio");
        server["env"] = json!({});
    }
    if existing.as_ref() == Some(&server) && ownership.is_none() {
        return Ok((original.map(<[u8]>::to_vec), None));
    }
    ensure!(
        existing.is_none() || ownership.is_some(),
        "plastic is already configured; remove or rename that entry before installing"
    );
    let (created, container_created) = ownership.unwrap_or((original.is_none(), container_created));
    let changed = existing.as_ref() != Some(&server);
    let after = if changed {
        servers.insert("plastic".into(), to_raw_value(&server)?);
        // Serialize the MCP container separately so its own keys remain readable.
        root.insert(
            "mcpServers".into(),
            RawValue::from_string(serde_json::to_string_pretty(&servers)?)?,
        );
        Some(pretty_json(&root)?)
    } else {
        original.map(<[u8]>::to_vec)
    };
    Ok((
        after,
        Some(Receipt::Json {
            server,
            created,
            container_created,
        }),
    ))
}

fn pretty_json(doc: &impl Serialize) -> Result<Vec<u8>> {
    let mut out = serde_json::to_vec_pretty(doc)?;
    out.push(b'\n');
    Ok(out)
}

fn configure_toml(
    original: Option<&[u8]>,
    bin: &str,
    remove: bool,
    receipt: Option<&Receipt>,
) -> Result<(Option<Vec<u8>>, Option<Receipt>)> {
    let old = std::str::from_utf8(original.unwrap_or_default())?;
    let (body, created) = match receipt {
        Some(Receipt::Toml { suffix, created }) => match codex_config::remove_owned(old, suffix)? {
            Some(body) => (body, *created),
            None if remove => return Ok((original.map(<[u8]>::to_vec), None)),
            None => (old.to_owned(), original.is_none()),
        },
        _ if remove => return Ok((original.map(<[u8]>::to_vec), None)),
        _ => (old.to_owned(), original.is_none()),
    };
    if remove {
        return Ok((
            (!created || !body.is_empty()).then(|| body.into_bytes()),
            None,
        ));
    }
    let Some(suffix) = codex_config::registration(&body, bin)? else {
        return Ok((original.map(<[u8]>::to_vec), None));
    };
    let next = format!("{body}{suffix}").into_bytes();
    Ok((Some(next), Some(Receipt::Toml { suffix, created })))
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    disk::atomic_write(path, bytes)
}

#[cfg(test)]
mod design_install_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn installs_the_complete_design_bundle() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let home = std::env::temp_dir().join(format!("plastic-design-install-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let scratch = Scratch(home);
        let install = scratch.0.join("installed-plastic");
        run_with_paths(
            InstallArgs { agent: Agent::All, dir: vec![install.clone()], dry_run: false, uninstall: false },
            false,
            Paths {
                home: scratch.0.clone(),
                claude_profile: None,
                codex: scratch.0.join(".codex"),
                cursor: scratch.0.join(".cursor"),
                bin: std::env::current_exe().unwrap(),
            },
        )
        .unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/plastic/design");
        let guide = fs::read_to_string(install.join("techniques/design-taste.md")).unwrap();
        let bundle = install.join("design");
        let sources = fs::read_to_string(bundle.join("SOURCES.md")).unwrap();
        let mut skills = 0;
        // Only the skill table: later sections (such as the motion faces) have their own tables.
        let skill_table = sources.split("\n## ").next().unwrap();
        for row in skill_table.lines().filter_map(|line| line.strip_prefix("| ")) {
            let mut fields = row.split('|').map(str::trim);
            let name = fields.next().unwrap();
            if matches!(name, "Skill" | "---") {
                continue;
            }
            let license = fields.nth(4).unwrap().rsplit('/').next().unwrap();
            let path = format!("{name}/SKILL.md");
            assert!(guide.contains(&format!("../design/{path}")), "{path}");
            assert!(bundle.join(&path).is_file(), "{path}");
            let license_path = bundle.join(name).join(license);
            assert!(!fs::read(&license_path).unwrap().is_empty(), "{license_path:?}");
            skills += 1;
        }
        assert_eq!(skills, 12);
        fn compare(source: &Path, installed: &Path) {
            for entry in fs::read_dir(source).unwrap() {
                let entry = entry.unwrap();
                let copy = installed.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    compare(&entry.path(), &copy);
                } else {
                    assert_eq!(fs::read(&copy).unwrap(), fs::read(entry.path()).unwrap(), "{copy:?}");
                    let executable = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o100;
                    assert_eq!(executable(&copy), executable(&entry.path()), "{copy:?}");
                }
            }
        }
        compare(&source, &bundle);
    }
}

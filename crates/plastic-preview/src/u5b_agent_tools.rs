use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("plastic settings {}", crate::u5_projects::unique_suffix()));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn installer(&self) -> PathBuf {
        let cli = self.0.join("plastic");
        fs::write(&cli, r#"#!/bin/sh
set -eu
dir=${0%/*}
[ "$#" -eq 5 ] || [ "$#" -eq 6 ]
[ "$2 $3 $4 $5" = 'install --agent all --json' ]
case "$1" in
    skills) target="$dir/skill" ;;
    mcp) target="$dir/mcp.json" ;;
    *) exit 2 ;;
esac
if [ -f "$dir/changed" ]; then target="$target.changed"; fi
if [ "$#" -eq 6 ]; then
    [ "$6" = '--dry-run' ]
    dry=true
else
    dry=false
    printf '%s\n' "$1" > "$target"
fi
printf '{"action":"install","dry_run":%s,"targets":[{"path":"%s"}]}\n' "$dry" "$target"
"#).unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        cli
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn u5b_install_agent_tools_only_after_confirmation() {
    let scratch = Scratch::new();
    let cli = scratch.installer();
    let skill = scratch.0.join("skill");
    let mcp = scratch.0.join("mcp.json");

    let canceled = InstallPlan::preview(cli.clone()).unwrap();
    assert_eq!(canceled.targets[0], std::slice::from_ref(&skill));
    assert_eq!(canceled.targets[1], std::slice::from_ref(&mcp));
    drop(canceled);
    assert!(!skill.exists() && !mcp.exists());

    let confirmed = InstallPlan::preview(cli).unwrap();
    confirmed.confirm().unwrap();
    assert_eq!(fs::read_to_string(skill).unwrap(), "skills\n");
    assert_eq!(fs::read_to_string(mcp).unwrap(), "mcp\n");
}

#[test]
fn u5b_changed_agent_tool_targets_require_another_preview() {
    let scratch = Scratch::new();
    let plan = InstallPlan::preview(scratch.installer()).unwrap();
    fs::write(scratch.0.join("changed"), "").unwrap();

    let error = plan.confirm().unwrap_err();
    assert!(error.to_string().contains("Preview"), "{error:#}");
    for file in ["skill", "skill.changed", "mcp.json", "mcp.json.changed"] {
        assert!(!scratch.0.join(file).exists(), "unexpected write: {file}");
    }
}

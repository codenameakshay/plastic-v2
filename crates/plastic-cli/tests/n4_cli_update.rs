#[path = "support/n4_cli_scratch.rs"]
mod scratch;

use scratch::{Scratch, json_output};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

struct Fixture {
    scratch: Scratch,
    remote_work: PathBuf,
    repo: PathBuf,
    install: PathBuf,
    path: std::ffi::OsString,
    first: String,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("/usr/bin/git")
        .current_dir(dir)
        .args(args)
        .env(
            "HOME",
            dir.ancestors()
                .find(|p| p.join("home").is_dir())
                .unwrap()
                .join("home"),
        )
        .env(
            "PLASTIC_LIBRARY",
            dir.ancestors()
                .find(|p| p.join("library").is_dir())
                .unwrap()
                .join("library"),
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

impl Fixture {
    fn new() -> Self {
        let scratch = Scratch::new();
        let base = scratch.path("");
        let remote_work = scratch.path("remote-work");
        let repo = scratch.path("checkout");
        fs::create_dir_all(remote_work.join("tools/code-render")).unwrap();
        git(&remote_work, &["init", "-q", "-b", "main"]);
        git(&remote_work, &["config", "user.name", "N4 fixture"]);
        git(
            &remote_work,
            &["config", "user.email", "n4@example.invalid"],
        );
        fs::write(
            remote_work.join(".gitignore"),
            "/tools/code-render/node_modules/\n",
        )
        .unwrap();
        fs::write(
            remote_work.join("tools/code-render/package-lock.json"),
            "{}\n",
        )
        .unwrap();
        fs::write(remote_work.join("build-id"), "version one").unwrap();
        git(&remote_work, &["add", "."]);
        git(&remote_work, &["commit", "-qm", "one"]);
        git(&remote_work, &["tag", "-am", "version one", "v1"]);
        let first = git(&remote_work, &["rev-parse", "HEAD"]);
        git(
            &base,
            &["clone", "-q", "--bare", "remote-work", "remote.git"],
        );
        git(&base, &["clone", "-q", "remote.git", "checkout"]);
        git(&remote_work, &["remote", "add", "origin", "../remote.git"]);

        // Stub toolchains, not Git, ref resolution, artifact installation, or worker launch.
        fs::create_dir(scratch.path("shims")).unwrap();
        for (name, script) in [
            (
                "npm",
                r#"#!/bin/bash
set -euo pipefail
mkdir -p node_modules
touch node_modules/.package-lock.json
printf '%s\n' npm >> "$HOME/builds"
"#,
            ),
            (
                "cargo",
                r#"#!/bin/bash
set -euo pipefail
printf '%s\n' cargo >> "$HOME/builds"
if [[ "${N4_FAIL_BUILD:-0}" == 1 ]]; then
  printf '%s\n' '{"reason":"compiler-message","message":{"rendered":"error: scratch compiler diagnostic\n"}}'
  exit 9
fi
if [[ "${N4_BLOCK_BUILD:-0}" == 1 ]]; then
  trap 'touch "$HOME/build-finished"' EXIT
  touch "$HOME/build-started"
  for ((i=0; i<150; i++)); do
    [[ ! -f "$HOME/build-release" ]] || break
    sleep 0.1
  done
  test -f "$HOME/build-release"
fi
rev=$(/usr/bin/git rev-parse HEAD)
version=$(/bin/cat build-id)
for name in plastic plastic-preview; do
  artifact_dir="${CARGO_TARGET_DIR:-$HOME/artifacts}"
  binary="$artifact_dir/$name"
  mkdir -p "$artifact_dir"
  printf '#!/bin/sh\n# %s %s %s\n' "$name" "$rev" "$version" > "$binary"
  chmod +x "$binary"
  printf '{"reason":"compiler-artifact","target":{"name":"%s"},"executable":"%s"}\n' "$name" "$binary"
done
"#,
            ),
        ] {
            let path = scratch.path(&format!("shims/{name}"));
            fs::write(&path, script).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::join_paths(
            std::iter::once(scratch.path("shims"))
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let install = scratch.path("home/Library/Application Support/plastic/bin");
        Self {
            scratch,
            remote_work,
            repo,
            install,
            path,
            first,
        }
    }

    fn advance(&self, branch: &str, version: &str) -> String {
        git(&self.remote_work, &["checkout", "-q", "-B", branch, "main"]);
        fs::write(self.remote_work.join("build-id"), version).unwrap();
        git(&self.remote_work, &["commit", "-qam", version]);
        git(&self.remote_work, &["push", "-q", "origin", branch]);
        git(&self.remote_work, &["rev-parse", "HEAD"])
    }

    fn cli(&self) -> Command {
        let mut cmd = self.scratch.cli();
        cmd.env("PATH", &self.path)
            .env("PLASTIC_HOME", &self.repo)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("CARGO_TARGET_DIR")
            .arg("update");
        cmd
    }

    fn update(&self, args: &[&str]) -> Value {
        json_output(self.cli().args(args).output().unwrap())
    }

    fn assert_bins(&self, revision: &str, version: &str) {
        for bin in ["plastic", "plastic-preview"] {
            let installed = self.install.join(bin);
            assert_eq!(
                fs::read_to_string(&installed).unwrap(),
                format!("#!/bin/sh\n# {bin} {revision} {version}\n")
            );
            assert_ne!(
                installed.metadata().unwrap().permissions().mode() & 0o111,
                0
            );
        }
    }
}

#[test]
fn check_compares_installed_commit_to_remote_main_without_installing() {
    let f = Fixture::new();
    let unrecorded = f.cli().arg("--check").output().unwrap();
    assert!(!unrecorded.status.success());
    assert!(String::from_utf8_lossy(&unrecorded.stderr).contains("no recorded revision"));
    assert!(!f.install.exists());
    f.update(&["--no-register", "--no-pull"]);
    assert_eq!(
        json_output(
            f.cli()
                .env_remove("PLASTIC_HOME")
                .arg("--check")
                .output()
                .unwrap()
        ),
        json!({ "installed_revision": f.first,
        "main_revision": f.first, "commits_available": 0, "update_available": false })
    );

    f.advance("main", "version two");
    git(&f.repo, &["pull", "-q", "--ff-only"]);
    let third = f.advance("main", "version three");
    let snapshot = |dir: &Path| {
        let mut files: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                (
                    path.file_name().unwrap().to_owned(),
                    fs::read(path).unwrap(),
                )
            })
            .collect();
        files.sort();
        files
    };
    let installed = snapshot(&f.install);
    let builds = fs::read(f.scratch.path("home/builds")).unwrap();
    let refs = git(&f.repo, &["show-ref"]);
    let fetch_head = fs::read(f.repo.join(".git/FETCH_HEAD")).unwrap();
    assert_eq!(
        f.update(&["--check"]),
        json!({ "installed_revision": f.first,
        "main_revision": third, "commits_available": 2, "update_available": true })
    );
    assert_eq!(snapshot(&f.install), installed);
    assert_eq!(fs::read(f.scratch.path("home/builds")).unwrap(), builds);
    assert_eq!(git(&f.repo, &["show-ref"]), refs);
    assert_eq!(
        fs::read(f.repo.join(".git/FETCH_HEAD")).unwrap(),
        fetch_head
    );
    assert_eq!(git(&f.repo, &["status", "--porcelain"]), "");
    f.assert_bins(&f.first, "version one");

    fs::write(f.install.join("plastic"), "different binary").unwrap();
    let bad = f.cli().arg("--check").output().unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("does not match its recorded revision"));
}

#[test]
fn default_update_does_not_publish_if_source_head_moves_during_build() {
    let f = Fixture::new();
    f.update(&["--no-register", "--no-pull"]);
    let previous_record = fs::read(f.install.join(".plastic-install.json")).unwrap();
    let updated = f.advance("main", "version two");
    let build = f
        .cli()
        .args(["--no-register"])
        .env("N4_BLOCK_BUILD", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for(|| f.scratch.path("home/build-started").is_file().then_some(()));

    git(&f.repo, &["checkout", "--detach", "-q", &f.first]);
    fs::write(f.scratch.path("home/build-release"), "ok").unwrap();
    let result = build.wait_with_output().unwrap();
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains("changed branches while the update was building")
    );

    f.assert_bins(&f.first, "version one");
    assert_eq!(
        fs::read(f.install.join(".plastic-install.json")).unwrap(),
        previous_record
    );
    git(&f.repo, &["checkout", "-q", "main"]);
    assert_eq!(git(&f.repo, &["branch", "--show-current"]), "main");
    let check = f.update(&["--check"]);
    assert_eq!(check["installed_revision"], f.first);
    assert_eq!(check["main_revision"], updated);
    assert_eq!(check["commits_available"], 1);
}

#[test]
fn update_prunes_deleted_remote_only_branches_before_resolving_them() {
    let f = Fixture::new();
    f.update(&["--no-register", "--no-pull"]);
    git(&f.repo, &["tag", "local-only"]);
    let topic = f.advance("topic", "topic update");
    git(&f.repo, &["fetch", "-q", "origin"]);
    assert_eq!(
        f.update(&["--no-register", "--to", "topic"])["revision"],
        &topic[..7]
    );
    f.assert_bins(&topic, "topic update");
    assert_eq!(git(&f.repo, &["rev-parse", "refs/tags/local-only"]), f.first);

    git(&f.remote_work, &["push", "-q", "origin", "--delete", "topic"]);
    let deleted = f
        .cli()
        .args(["--no-register", "--to", "topic"])
        .output()
        .unwrap();
    assert!(!deleted.status.success());
    assert!(
        String::from_utf8_lossy(&deleted.stderr).contains("resolve Git revision topic")
    );
    f.assert_bins(&topic, "topic update");
    assert_eq!(git(&f.repo, &["rev-parse", "refs/tags/local-only"]), f.first);
    f.update(&["--no-register", "--to", "local-only"]);
    f.assert_bins(&f.first, "version one");
}

#[test]
fn to_installs_a_tag_remote_branch_and_commit_without_switching_main() {
    let f = Fixture::new();
    let main = f.advance("main", "main update");
    let topic = f.advance("topic", "topic update");
    fs::write(f.repo.join("build-id"), "keep this local edit").unwrap();
    let refs = git(&f.repo, &["show-ref"]);
    for (reference, rev, version) in [
        ("topic", topic.as_str(), "topic update"),
        ("v1", &f.first, "version one"),
        (&main[..12], &main, "main update"),
    ] {
        let result = f.update(&["--no-register", "--to", reference]);
        f.assert_bins(rev, version);
        let worktree = Path::new(result["repo"].as_str().unwrap());
        assert_eq!(git(worktree, &["rev-parse", "HEAD"]), rev);
        assert_eq!(
            git(worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
            "HEAD"
        );
        assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), f.first);
        assert_eq!(git(&f.repo, &["branch", "--show-current"]), "main");
        assert_eq!(git(&f.repo, &["show-ref"]), refs);
        assert!(!f.repo.join(".git/FETCH_HEAD").exists());
        assert!(!f.repo.join(".git/worktrees").exists());
        assert_eq!(
            fs::read_to_string(f.repo.join("build-id")).unwrap(),
            "keep this local edit"
        );
    }
    let bad = f
        .cli()
        .args(["--no-register", "--to", "does-not-exist"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("does-not-exist"));
    f.assert_bins(&main, "main update");
}

#[test]
fn check_after_a_pin_can_compare_a_commit_absent_from_the_source_checkout() {
    let f = Fixture::new();
    let topic = f.advance("topic", "topic update");
    let main = f.advance("main", "main update");
    git(&f.repo, &["config", "remote.origin.url", "../remote.git"]);
    f.update(&["--no-register", "--to", "topic"]);
    assert_eq!(
        f.update(&["--check"]),
        json!({
            "installed_revision": topic, "main_revision": main,
            "commits_available": 1, "update_available": true
        })
    );
    git(
        &f.repo,
        &[
            "fetch",
            "origin",
            "refs/heads/topic:refs/remotes/origin/topic",
        ],
    );
    f.update(&["--no-register", "--no-pull", "--to", "topic"]);
    f.assert_bins(&topic, "topic update");
}

#[test]
fn to_treats_punctuation_as_part_of_a_ref_and_rejects_options() {
    let f = Fixture::new();
    let odd = "topic;touch${IFS}n4-tripwire";
    let topic = f.advance(odd, "topic update");
    f.update(&["--no-register", "--to", odd]);
    f.assert_bins(&topic, "topic update");
    let builds = fs::read(f.scratch.path("home/builds")).unwrap();
    for version in ["--help", "HEAD~0", "not a ref\nwith a newline"] {
        let bad = f
            .cli()
            .args(["--no-register", &format!("--to={version}")])
            .output()
            .unwrap();
        assert!(!bad.status.success(), "accepted {version:?}");
    }
    assert!(!f.repo.join("n4-tripwire").exists());
    assert!(!f.scratch.path("n4-tripwire").exists());
    assert_eq!(fs::read(f.scratch.path("home/builds")).unwrap(), builds);
    f.assert_bins(&topic, "topic update");
}

#[test]
fn install_record_failure_cannot_replace_either_binary() {
    let f = Fixture::new();
    f.update(&["--no-register", "--no-pull"]);
    let main = f.advance("main", "main update");
    let record = f.install.join(".plastic-install.json");
    let saved_record = f.scratch.path("previous-install-record");
    fs::rename(&record, &saved_record).unwrap();
    fs::create_dir(&record).unwrap();
    let helper = f.install.join("yt-dlp");
    fs::write(&helper, "keep this tool").unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
    let failed = f
        .cli()
        .args(["--no-register", "--to", &main])
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains(".plastic-install.json"));
    f.assert_bins(&f.first, "version one");
    fs::remove_dir(&record).unwrap();
    fs::rename(saved_record, record).unwrap();
    f.update(&["--no-register", "--to", &main]);
    f.assert_bins(&main, "main update");
    assert_eq!(fs::read(&helper).unwrap(), b"keep this tool");
    assert_eq!(f.update(&["--check"])["commits_available"], 0);
}

#[test]
fn failed_and_interrupted_pinned_builds_leave_the_old_install_runnable() {
    let f = Fixture::new();
    f.update(&["--no-register", "--no-pull"]);
    f.advance("main", "main update");
    let record = f.install.join(".plastic-install.json");
    let installed = fs::read(&record).unwrap();
    let build = || {
        let mut cmd = f.cli();
        cmd.args(["--no-register", "--to", "main"])
            .env("CARGO_TARGET_DIR", f.scratch.path("caller-target"));
        cmd
    };
    let failed = build().env("N4_FAIL_BUILD", "1").output().unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("cargo build failed"));
    assert!(String::from_utf8_lossy(&failed.stderr).contains("scratch compiler diagnostic"));
    let mut interrupted = build()
        .env("N4_BLOCK_BUILD", "1")
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    wait_for(|| f.scratch.path("home/build-started").is_file().then_some(()));
    interrupted.kill().unwrap();
    assert!(!interrupted.wait().unwrap().success());
    fs::write(f.scratch.path("home/build-release"), "ok").unwrap();
    wait_for(|| {
        f.scratch
            .path("home/build-finished")
            .is_file()
            .then_some(())
    });
    assert!(!f.scratch.path("caller-target").exists());
    f.assert_bins(&f.first, "version one");
    assert_eq!(fs::read(record).unwrap(), installed);
    assert!(
        f.scratch
            .command(f.install.join("plastic"))
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(git(&f.repo, &["status", "--porcelain"]), "");
}

fn wait_for<T>(mut read: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "background update did not reach the expected state"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn background_returns_before_install_and_logs_success_or_failure() {
    let f = Fixture::new();
    let mut parent = f
        .cli()
        .args(["--background", "--to", "v1", "--no-pull", "--no-register"])
        .env("N4_BLOCK_BUILD", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for(|| parent.try_wait().unwrap());
    let job = json_output(parent.wait_with_output().unwrap());
    assert_eq!(job["status"], "started");
    assert!(job["pid"].as_u64().unwrap() > 0);
    let log = Path::new(job["log"].as_str().unwrap());
    wait_for(|| f.scratch.path("home/build-started").is_file().then_some(()));
    assert!(log.is_file());
    assert!(!f.install.join("plastic").exists());
    let builds = fs::read(f.scratch.path("home/builds")).unwrap();
    let contender = f.update(&["--background", "--to", "v1", "--no-pull", "--no-register"]);
    let contender_log = Path::new(contender["log"].as_str().unwrap());
    assert_ne!(contender_log, log);
    wait_for(|| {
        fs::read_to_string(contender_log)
            .ok()?
            .contains("another Plastic update is running")
            .then_some(())
    });
    assert_eq!(fs::read(f.scratch.path("home/builds")).unwrap(), builds);
    assert!(!f.install.exists());
    fs::write(f.scratch.path("home/build-release"), "ok").unwrap();
    let result = wait_for(|| {
        fs::read_to_string(log)
            .ok()?
            .lines()
            .rev()
            .find_map(|line| {
                serde_json::from_str::<Value>(line)
                    .ok()
                    .filter(|v| v["installed"].is_array())
            })
    });
    assert_eq!(result["registered"], Value::Null);
    f.assert_bins(&f.first, "version one");

    let failed = f.update(&["--background", "--no-register", "--to", "invalid-version"]);
    let failed_log = Path::new(failed["log"].as_str().unwrap());
    assert_ne!(failed_log, log);
    wait_for(|| {
        fs::read_to_string(failed_log)
            .ok()?
            .contains("resolve Git revision invalid-version")
            .then_some(())
    });
    f.assert_bins(&f.first, "version one");

    let broken_build = json_output(
        f.cli()
            .args(["--background", "--no-register", "--no-pull", "--to", "v1"])
            .env("N4_FAIL_BUILD", "1")
            .output()
            .unwrap(),
    );
    let log = Path::new(broken_build["log"].as_str().unwrap());
    wait_for(|| {
        let content = fs::read_to_string(log).ok()?;
        (content.contains("scratch compiler diagnostic") && content.contains("cargo build failed"))
            .then_some(())
    });
    f.assert_bins(&f.first, "version one");
}

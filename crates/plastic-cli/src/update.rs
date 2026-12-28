//! `plastic update`: build and install the CLI and macOS app, then re-register the skill and MCP.

use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::{CString, c_char, c_int, c_uint};
use std::io::Read as _;
use std::os::fd::AsFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{fs, io};

#[derive(Args)]
pub struct UpdateArgs {
    /// Report commits on origin/main missing from the installed build and whether the app needs reinstalling. Do not install.
    #[arg(long, conflicts_with_all = ["to", "background", "no_pull", "no_register"])]
    pub check: bool,
    /// Build and install a Git tag, branch or commit without switching main.
    #[arg(long, value_name = "VERSION")]
    pub to: Option<String>,
    /// Run the update in a separate process and return the log path.
    #[arg(long)]
    pub background: bool,
    /// Use local Git refs without pulling or fetching.
    #[arg(long)]
    pub no_pull: bool,
    /// Do not re-register the skill and MCP with Claude Code, Codex, Cursor and ~/.agents.
    #[arg(long)]
    pub no_register: bool,
}

const BINS: [&str; 2] = ["plastic", "plastic-preview"];
const INSTALL_RECORD: &str = ".plastic-install.json";
const APP_NAME: &str = "Plastic.app";
const APP_ID: &str = "dev.plastic.editor";
const INFO_PLIST: &str = include_str!("../../../packaging/macos/Info.plist");
const BUILD_REVISION: Option<(&str, &str)> =
    include!(concat!(env!("OUT_DIR"), "/build_revision.rs"));

#[derive(Deserialize, Serialize)]
struct Installed {
    revision: String,
    source: PathBuf,
    #[serde(default)]
    pinned_checkout: Option<PathBuf>,
    sha256: String,
}

fn home_dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")?;
    ensure!(home.is_absolute(), "HOME must be an absolute path");
    Ok(home)
}

fn app_preview(bundle: &Path) -> PathBuf {
    bundle.join("Contents/MacOS").join(BINS[1])
}

fn app_metadata(bundle: &Path, key: &str) -> Result<String> {
    output(
        Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", &format!("Print :{key}")])
            .arg(bundle.join("Contents/Info.plist")),
        key,
    )
}

fn verify_signature(bundle: &Path) -> Result<()> {
    output(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(bundle),
        "verify the signature for Plastic.app",
    )?;
    Ok(())
}

fn app_is_current(bundle: &Path, bin: &Path, revision: &str) -> bool {
    bundle.symlink_metadata().is_ok_and(|meta| meta.is_dir())
        && app_preview(bundle).canonicalize().is_ok_and(|exe| {
            crate::agent_cli::is_executable(&exe)
                && bin.join(BINS[1]).canonicalize().is_ok_and(|bin| bin == exe)
        })
        && app_metadata(bundle, "CFBundleIdentifier").is_ok_and(|id| id == APP_ID)
        && app_metadata(bundle, "PlasticBuildRevision").is_ok_and(|value| value == revision)
        && verify_signature(bundle).is_ok()
}

fn status(cmd: &mut Command, what: &str) -> Result<()> {
    let stderr = std::io::stderr()
        .as_fd()
        .try_clone_to_owned()
        .context("duplicate stderr")?;
    let st = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::from(stderr))
        .status()
        .with_context(|| format!("run {what}"))?;
    ensure!(st.success(), "{what} failed ({st})");
    Ok(())
}

fn output(cmd: &mut Command, what: &str) -> Result<String> {
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("run {what}"))?;
    ensure!(
        out.status.success(),
        "{what} failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn git(repo: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(repo)
        .args(args)
        // Do not let a caller's repository-local environment redirect a scratch fetch.
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

fn digest(mut file: fs::File) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = [0; 16 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn open_running_binary(path: &Path) -> Result<fs::File> {
    use std::os::unix::fs::MetadataExt as _;

    // The fixed-width proc_regionwithpathinfo ABI in <sys/proc_info.h>.
    #[repr(C)]
    struct RegionPathInfo {
        _region: [u64; 12],
        dev: u32,
        _mode_and_links: u32,
        ino: u64,
        _rest: [u8; 1160],
    }
    const _: () = assert!(size_of::<RegionPathInfo>() == 1272);
    const PROC_PIDREGIONPATHINFO: c_int = 8;
    unsafe extern "C" {
        static _mh_execute_header: u8;
        fn proc_pidinfo(
            pid: c_int,
            flavor: c_int,
            arg: u64,
            buffer: *mut std::ffi::c_void,
            size: c_int,
        ) -> c_int;
    }

    let file = fs::File::open(path).context("open the running plastic binary")?;
    let meta = file.metadata().context("stat the running plastic binary")?;
    let mut info = std::mem::MaybeUninit::<RegionPathInfo>::zeroed();
    let size = size_of::<RegionPathInfo>() as c_int;
    // SAFETY: The Mach-O header lies in the loaded executable's file-backed region.
    // The buffer has the size and alignment required by proc_pidinfo for this flavor.
    let read = unsafe {
        proc_pidinfo(
            std::process::id() as c_int,
            PROC_PIDREGIONPATHINFO,
            &raw const _mh_execute_header as u64,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    ensure!(read == size, "could not identify the running plastic binary");
    // SAFETY: proc_pidinfo returned a complete RegionPathInfo.
    let info = unsafe { info.assume_init() };
    // current_exe can still name the original path after the running file was replaced.
    ensure!(
        (meta.dev() as u32, meta.ino()) == (info.dev, info.ino),
        "the running plastic path no longer names the running binary"
    );
    Ok(file)
}

fn read_installed(bin: &Path) -> Result<Installed> {
    let record = bin.join(INSTALL_RECORD);
    let file = match fs::File::open(&record) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return build_installed(bin, std::env::current_exe()?.as_path()).context(
                "the installed build has no recorded revision; run a foreground update to record it",
            );
        }
        Err(error) => return Err(error).with_context(|| format!("open {}", record.display())),
    };
    let installed: Installed =
        serde_json::from_reader(file).with_context(|| format!("read {}", record.display()))?;
    ensure!(
        matches!(installed.revision.len(), 40 | 64)
            && installed.revision.bytes().all(|b| b.is_ascii_hexdigit()),
        "{} does not contain a Git commit ID",
        record.display()
    );
    ensure!(
        installed.sha256 == digest(fs::File::open(bin.join(BINS[0]))?)?,
        "the installed binary does not match its recorded revision; reinstall it with plastic update"
    );
    Ok(installed)
}

/// Fallback for an install made before the install record existed: when the running binary is the
/// installed one, trust the commit it was built from.
fn build_installed(bin: &Path, running: &Path) -> Result<Installed> {
    let (revision, source) = BUILD_REVISION.context("this build has no embedded revision")?;
    let running = open_running_binary(running)?;
    let sha256 = digest(fs::File::open(bin.join(BINS[0]))?)?;
    ensure!(
        digest(running)? == sha256,
        "the running plastic is not the installed one"
    );
    Ok(Installed {
        revision: revision.to_owned(),
        source: PathBuf::from(source),
        pinned_checkout: None,
        sha256,
    })
}

fn revision(repo: &Path, reference: &str) -> Result<String> {
    output(
        &mut git(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{reference}^{{commit}}"),
            ],
        ),
        &format!("resolve Git revision {reference}"),
    )
}

fn check(bin: &Path, bundle: &Path, lock_path: &Path) -> Result<Value> {
    let lock = match fs::File::open(lock_path) {
        Ok(file) => {
            file.try_lock_shared()
                .context("another Plastic update is running or the update lock is unavailable")?;
            Some(file)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).context("open the update lock"),
    };
    let installed = read_installed(bin)?;
    let app_current = app_is_current(bundle, bin, &installed.revision);
    drop(lock);
    let repo = std::env::var_os("PLASTIC_HOME")
        .map(PathBuf::from)
        .unwrap_or(installed.source);
    let remote = origin(&repo)?;
    let objects = installed.pinned_checkout.as_deref().unwrap_or(&repo);
    let temp = crate::TempDir::new()?;
    let bare = temp.0.join("main.git");
    // Borrow local objects. Only the scratch repository receives new objects and refs.
    status(
        git(
            objects,
            &["clone", "--quiet", "--bare", "--shared", "--", "."],
        )
        .arg(&bare),
        "create update-check repository",
    )?;
    status(
        git(&repo, &[]).arg("--git-dir").arg(&bare).args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--",
            &remote,
            "+refs/heads/main:refs/plastic-update/main",
        ]),
        "fetch origin/main for update check",
    )?;
    let main = revision(&bare, "refs/plastic-update/main")?;
    let count = output(
        &mut git(
            &bare,
            &[
                "rev-list",
                "--count",
                &format!("{}..{main}", installed.revision),
            ],
        ),
        "compare the installed build with origin/main",
    )?
    .parse::<u64>()?;
    let mut report = json!({ "installed_revision": installed.revision, "main_revision": main,
        "commits_available": count, "update_available": count != 0 || !app_current });
    if !app_current {
        report["app_bundle_needs_reinstall"] = json!(bundle);
    }
    Ok(report)
}

fn background(a: UpdateArgs, root: &Path) -> Result<Value> {
    let logs = root.join("update-logs");
    fs::create_dir_all(&logs)?;
    let dir = crate::TempDir::new_in(&logs)?;
    let path = dir.0.join("update.log");
    let log = fs::File::create(&path)?;
    let mut worker = Command::new(crate::executable()?);
    worker.args(["--json", "update"]);
    if let Some(version) = a.to {
        worker.arg(format!("--to={version}"));
    }
    if a.no_pull {
        worker.arg("--no-pull");
    }
    if a.no_register {
        worker.arg("--no-register");
    }
    unsafe extern "C" {
        fn setsid() -> i32;
    }
    // SAFETY: setsid is async-signal-safe after fork. No other child setup
    // runs here, and the new session has no controlling terminal.
    unsafe {
        worker.pre_exec(|| {
            if setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let child = worker
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()
        .context("start detached update")?;
    dir.keep();
    Ok(json!({ "status": "started", "pid": child.id(), "log": path }))
}

fn require_clean(repo: &Path) -> Result<()> {
    let dirty = output(
        &mut git(repo, &["status", "--porcelain", "--untracked-files=normal"]),
        "git status",
    )?;
    ensure!(
        dirty.is_empty(),
        "{} has uncommitted changes; commit or stash them first",
        repo.display()
    );
    Ok(())
}

fn origin(repo: &Path) -> Result<String> {
    output(
        &mut git(repo, &["remote", "get-url", "origin"]),
        "read origin URL",
    )
}

fn pinned_checkout(
    repo: &Path,
    checkouts: &Path,
    version: &str,
    no_pull: bool,
) -> Result<(crate::TempDir, String)> {
    // Git validates the spelling of a literal ref; do not accept revision expressions.
    let qualified = version.starts_with("refs/");
    let refname = if qualified {
        version.to_owned()
    } else {
        format!("refs/heads/{version}")
    };
    ensure!(
        !version.starts_with('-')
            && git(repo, &["check-ref-format", &refname])
                .stdin(Stdio::null())
                .status()?
                .success(),
        "invalid update version {version:?}; pass a Git tag, branch or commit ID"
    );
    fs::create_dir_all(checkouts)?;
    let checkout = crate::TempDir::new_in(checkouts)?;
    let db = checkout.0.join(".git");
    // Copy local branches, tags and remote-tracking refs for --no-pull. This
    // checkout owns its objects and will not depend on source refs or Git GC.
    status(
        git(
            repo,
            &["clone", "--quiet", "--mirror", "--no-hardlinks", "--", "."],
        )
        .arg(&db),
        "copy Git refs for update",
    )?;
    status(
        &mut git(&checkout.0, &["config", "core.bare", "false"]),
        "configure version checkout",
    )?;
    if !no_pull {
        let remote = origin(repo)?;
        status(
            // Resolve a relative origin URL from the source checkout, but
            // update refs only in the private clone.
            git(repo, &["-c", "fetch.pruneTags=false"])
                .arg("--git-dir")
                .arg(&db)
                .args([
                    "fetch",
                    "--prune",
                    "--no-tags",
                    "--",
                    &remote,
                    "+refs/heads/*:refs/remotes/origin/*",
                ]),
            "git fetch",
        )?;
        status(
            git(repo, &[]).arg("--git-dir").arg(&db).args([
                "fetch",
                "--no-prune",
                "--",
                &remote,
                "+refs/tags/*:refs/tags/*",
            ]),
            "git fetch tags",
        )?;
    }
    let dir = &checkout.0;
    let commit = if qualified {
        revision(dir, version)?
    } else {
        revision(dir, &format!("refs/tags/{version}"))
            .or_else(|_| revision(dir, &format!("refs/remotes/origin/{version}")))
            .or_else(|_| revision(dir, &format!("refs/heads/{version}")))
            .or_else(|error| {
                if version.len() >= 4 && version.bytes().all(|b| b.is_ascii_hexdigit()) {
                    revision(dir, version)
                } else {
                    Err(error)
                }
            })
            .with_context(|| format!("resolve Git revision {version}"))?
    };
    status(
        &mut git(dir, &["checkout", "--detach", &commit, "--"]),
        "create version checkout",
    )?;
    Ok((checkout, commit))
}

fn install_bins(
    from: &[PathBuf; 2],
    to: &Path,
    bundle: &Path,
    mut record: Installed,
) -> Result<Vec<PathBuf>> {
    let stage =
        crate::TempDir::new_in(to.parent().context("the install has no parent directory")?)?;
    // Write managed files before preserving anything from the old install. A
    // case alias on macOS must fail to link, not redirect a write to the old inode.
    for src in from {
        ensure!(
            src.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0),
            "{} was not built as an executable",
            src.display()
        );
    }
    fs::copy(&from[0], stage.0.join(BINS[0]))
        .with_context(|| format!("copy {}", from[0].display()))?;
    std::os::unix::fs::symlink(app_preview(bundle), stage.0.join(BINS[1]))?;
    record.sha256 = digest(fs::File::open(stage.0.join(BINS[0]))?)?;
    fs::write(stage.0.join(INSTALL_RECORD), serde_json::to_vec(&record)?)?;

    let exists = match to.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.is_dir(),
                "{} is not an install directory",
                to.display()
            );
            for entry in fs::read_dir(to)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                let name = entry.file_name();
                let path = entry.path();
                ensure!(
                    kind.is_file() || kind.is_symlink(),
                    "{} is not a file",
                    path.display()
                );
                if BINS.iter().any(|bin| name == *bin) || name == INSTALL_RECORD {
                    continue;
                }
                let dest = stage.0.join(name);
                if kind.is_symlink() {
                    std::os::unix::fs::symlink(fs::read_link(&path)?, dest)
                        .with_context(|| format!("preserve {}", path.display()))?;
                } else {
                    fs::hard_link(&path, dest)
                        .with_context(|| format!("preserve {}", path.display()))?;
                }
            }
            fs::set_permissions(&stage.0, meta.permissions())?;
            true
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error).with_context(|| format!("inspect {}", to.display())),
    };
    let applications = bundle.parent().context("the bundle has no parent directory")?;
    fs::create_dir_all(applications)?;
    let bundle_exists = match bundle.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.is_dir()
                    && app_metadata(bundle, "CFBundleIdentifier").is_ok_and(|id| id == APP_ID),
                "refusing to replace {}: it is not a {APP_ID} bundle",
                bundle.display()
            );
            true
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error).with_context(|| format!("inspect {}", bundle.display())),
    };
    let app_stage = crate::TempDir::new_in(applications)?;
    let staged_bundle = app_stage.0.join(APP_NAME);
    stage_app(&staged_bundle, &stage.0.join(BINS[0]), &from[1], &record.revision)?;

    // Keep the compatibility link usable on a first install. Each directory is published in
    // one operation; --check detects a revision mismatch if the updater stops between them.
    publish_dir(&staged_bundle, bundle, bundle_exists)?;
    publish_dir(&stage.0, to, exists)?;
    Ok(BINS.iter().map(|name| to.join(name)).collect())
}

fn stage_app(bundle: &Path, cli: &Path, preview: &Path, revision: &str) -> Result<()> {
    let exe = app_preview(bundle);
    fs::create_dir_all(exe.parent().context("the app has no executable directory")?)?;
    fs::copy(preview, &exe).with_context(|| format!("copy {}", preview.display()))?;
    // Finder launches may not have Plastic on PATH. Keep the editor's sibling CLI available.
    fs::copy(cli, exe.with_file_name(BINS[0])).context("copy the app's CLI")?;
    let prefix = u32::from_str_radix(revision.get(..8).context("missing build revision")?, 16)?;
    // CFBundleVersion is numeric. Preserve the full commit separately for an exact comparison.
    let version = format!(
        "{}.{}.{}",
        1 + (prefix / 10_000) % 9_999,
        prefix / 100 % 100,
        prefix % 100
    );
    let plist = INFO_PLIST
        .replace("@PLASTIC_VERSION@", env!("CARGO_PKG_VERSION"))
        .replace("@PLASTIC_BUILD_VERSION@", &version)
        .replace("@PLASTIC_REVISION@", revision);
    fs::write(bundle.join("Contents/Info.plist"), plist).context("write the app's Info.plist")?;
    status(
        Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "-s", "-"])
            .arg(bundle),
        "sign Plastic.app",
    )?;
    verify_signature(bundle)
}

fn publish_dir(from: &Path, to: &Path, exists: bool) -> Result<()> {
    const RENAME_SWAP: c_uint = 0x00000002;
    const RENAME_EXCL: c_uint = 0x00000004;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let from = CString::new(from.as_os_str().as_encoded_bytes())?;
    let dest = CString::new(to.as_os_str().as_encoded_bytes())?;
    let flags = if exists { RENAME_SWAP } else { RENAME_EXCL };
    // SAFETY: Both paths are live, NUL-terminated strings. The swap leaves
    // the previous directory at the staging path for TempDir to clean up.
    if unsafe { renamex_np(from.as_ptr(), dest.as_ptr(), flags) } != 0 {
        return Err(io::Error::last_os_error())
            .with_context(|| format!("install {}", to.display()));
    }
    Ok(())
}

fn cargo_build_command(repo: &Path, target: Option<&Path>) -> Result<Command> {
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
    let path = std::env::join_paths(
        std::env::split_paths(&path).chain([PathBuf::from("/opt/homebrew/opt/rustup/bin")]),
    )?;
    let mut cargo = Command::new("cargo");
    if let Some(target) = target {
        // This folder is deleted after the update, so incremental files would never be reused.
        cargo
            .env("CARGO_TARGET_DIR", target)
            .env("CARGO_BUILD_BUILD_DIR", target)
            .env("CARGO_INCREMENTAL", "0");
    }
    cargo
        .args([
            "build",
            "--release",
            "-p",
            "plastic-cli",
            "-p",
            "plastic-preview",
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(repo)
        .env("PATH", path)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit());
    Ok(cargo)
}

fn build_bins(repo: &Path, target: Option<&Path>) -> Result<[PathBuf; 2]> {
    let out = cargo_build_command(repo, target)?
        .output()
        .context("run cargo build")?;
    // Use Cargo's artifact paths, including a configured target directory or target triple.
    let mut bins = [None, None];
    for line in out.stdout.split(|&byte| byte == b'\n') {
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if message["reason"] == "compiler-message"
            && let Some(diagnostic) = message["message"]["rendered"].as_str()
        {
            eprint!("{diagnostic}");
        }
        if message["reason"] == "compiler-artifact"
            && let Some(name) = message["target"]["name"].as_str()
            && let Some(index) = BINS.iter().position(|&bin| bin == name)
            && let Some(path) = message["executable"].as_str()
        {
            bins[index] = Some(repo.join(path));
        }
    }
    ensure!(out.status.success(), "cargo build failed ({})", out.status);
    let [cli, preview] = bins;
    Ok([
        cli.context("cargo did not build plastic")?,
        preview.context("cargo did not build plastic-preview")?,
    ])
}

pub fn run(a: UpdateArgs) -> Result<Value> {
    let home = home_dir()?;
    let bin = home.join("Library/Application Support/plastic/bin");
    let bundle = home.join("Applications").join(APP_NAME);
    let root = bin
        .parent()
        .context("the install has no parent directory")?;
    if a.background {
        return background(a, root);
    }
    let lock_path = root.join("update.lock");
    if a.check {
        return check(&bin, &bundle, &lock_path);
    }
    let checkouts = root.join("update-checkouts");
    fs::create_dir_all(root)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    lock.try_lock()
        .context("another Plastic update is running or the update lock is unavailable")?;
    let mut source = crate::repo_root()
        .canonicalize()
        .context("find the plastic checkout (set PLASTIC_HOME)")?;
    if std::env::var_os("PLASTIC_HOME").is_none()
        && checkouts
            .canonicalize()
            .is_ok_and(|dir| source.starts_with(dir))
    {
        source = read_installed(&bin)?.source;
    }
    ensure!(
        source.join(".git").exists(),
        "{} is not a plastic git checkout; set PLASTIC_HOME to one",
        source.display()
    );
    let (checkout, commit) = if let Some(version) = a.to.as_deref() {
        let (checkout, commit) = pinned_checkout(&source, &checkouts, version, a.no_pull)?;
        (Some(checkout), commit)
    } else {
        let branch = output(
            &mut git(&source, &["symbolic-ref", "--quiet", "HEAD"]),
            "git symbolic-ref",
        )
        .with_context(|| format!("{} is not on a branch; switch to main", source.display()))?;
        ensure!(
            branch == "refs/heads/main",
            "{} is not on main; switch to main",
            source.display()
        );
        require_clean(&source)?;
        if !a.no_pull {
            status(
                &mut git(&source, &["pull", "--ff-only", "origin", "refs/heads/main"]),
                "git pull",
            )?;
        }
        let commit = revision(&source, "HEAD")?;
        (None, commit)
    };
    let repo = checkout
        .as_ref()
        .map_or_else(|| source.clone(), |dir| dir.0.clone());
    let short = output(
        &mut git(&repo, &["rev-parse", "--short", "HEAD"]),
        "git rev-parse",
    )?;

    let renderer = repo.join("tools/code-render");
    let package_lock =
        fs::read(renderer.join("package-lock.json")).context("read renderer lockfile")?;
    let modules = renderer.join("node_modules");
    let stamp = modules.join(".plastic-package-lock.json");
    let stale = !modules.join(".package-lock.json").is_file()
        || !fs::read(&stamp).is_ok_and(|installed| installed == package_lock);
    if stale {
        status(
            Command::new("npm")
                .args(["ci", "--no-audit", "--no-fund"])
                .current_dir(&renderer),
            "npm ci",
        )?;
        fs::write(&stamp, package_lock).context("record renderer lockfile")?;
    }

    // A killed updater can leave Cargo alive. Never share the pinned build's
    // artifact directory with a later update or with the source checkout.
    let target = checkout
        .as_ref()
        .map(|_| crate::TempDir::new_in(root))
        .transpose()?;
    let bins = build_bins(&repo, target.as_ref().map(|dir| dir.0.as_path()))?;
    if checkout.is_none() {
        let branch_after_build = git(&source, &["symbolic-ref", "--quiet", "HEAD"])
            .stdin(Stdio::null())
            .output()
            .context("read update branch after build")?;
        ensure!(
            branch_after_build.status.success() && branch_after_build.stdout == b"refs/heads/main\n",
            "{} changed branches while the update was building; refusing to install",
            source.display()
        );
        ensure!(
            revision(&source, "HEAD")? == commit,
            "{} changed revisions while the update was building; refusing to install",
            source.display()
        );
        require_clean(&source)?;
    }
    let installed = install_bins(
        &bins,
        &bin,
        &bundle,
        Installed {
            revision: commit,
            source,
            pinned_checkout: checkout.as_ref().map(|dir| dir.0.clone()),
            sha256: String::new(),
        },
    )?;
    if let Some(checkout) = checkout {
        checkout.keep();
    }

    let mut registered = json!(null);
    if !a.no_register {
        let plastic = &installed[0];
        let register = |args: &[&str]| -> Result<Value> {
            Ok(serde_json::from_str(&output(
                Command::new(plastic).args(args),
                &args.join(" "),
            )?)?)
        };
        registered = json!({
            "skills": register(&["skills", "install", "--agent", "all", "--json"])?,
            "mcp": register(&["mcp", "install", "--agent", "all", "--json"])?,
        });
    }
    Ok(
        json!({ "repo": repo, "revision": short, "installed": installed, "app_bundle": bundle,
            "npm_ci": stale, "registered": registered }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn check_falls_back_to_the_embedded_revision_without_an_install_record() {
        let temp = crate::TempDir::new().unwrap();
        let running = std::env::current_exe().unwrap();
        let bin = temp.0.join(BINS[0]);
        fs::copy(&running, &bin).unwrap();
        let result = read_installed(&temp.0);
        let Some((revision, source)) = BUILD_REVISION else {
            let error = format!("{:#}", result.err().unwrap());
            assert!(error.contains("no recorded revision"), "{error}");
            assert!(error.contains("no embedded revision"), "{error}");
            return;
        };
        let installed = result.unwrap();
        assert_eq!(installed.revision, revision);
        assert_eq!(installed.source, Path::new(source));

        // An executable path that now names the copy must not stand in for the loaded image.
        let error = build_installed(&temp.0, &bin).err().unwrap();
        assert!(error.to_string().contains("no longer names the running binary"));

        // Change bytes without changing the size or the installed filename.
        fs::OpenOptions::new()
            .write(true)
            .open(&bin)
            .unwrap()
            .write_all(b"not this build")
            .unwrap();
        let Err(error) = read_installed(&temp.0) else {
            panic!("a different installed binary must not use the embedded revision")
        };
        let error = format!("{error:#}");
        assert!(error.contains("no recorded revision"), "{error}");
        assert!(error.contains("not the installed one"), "{error}");
    }

    #[test]
    fn install_record_takes_precedence_over_the_embedded_revision() {
        let temp = crate::TempDir::new().unwrap();
        let bin = temp.0.join(BINS[0]);
        fs::copy(std::env::current_exe().unwrap(), &bin).unwrap();
        let path = temp.0.join(INSTALL_RECORD);
        let record = Installed {
            revision: "1".repeat(40),
            source: temp.0.join("source"),
            pinned_checkout: Some(temp.0.join("pinned")),
            sha256: digest(fs::File::open(bin).unwrap()).unwrap(),
        };
        fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        let installed = read_installed(&temp.0).unwrap();
        assert_eq!(installed.revision, record.revision);
        assert_eq!(installed.source, record.source);
        assert_eq!(installed.pinned_checkout, record.pinned_checkout);
        fs::write(&path, b"invalid JSON").unwrap();
        let error = read_installed(&temp.0).err().unwrap();
        assert!(error.to_string().contains(&format!("read {}", path.display())));
    }

    #[test]
    fn cargo_embeds_head_and_tracks_git_metadata() {
        fn fixture(dir: &Path) {
            let package = dir.join("crates/probe");
            fs::create_dir_all(package.join("src")).unwrap();
            for subdir in ["commands", "techniques"] {
                let subdir = dir.join("skills/plastic").join(subdir);
                fs::create_dir_all(&subdir).unwrap();
                fs::write(subdir.join("example.md"), "").unwrap();
            }
            fs::write(dir.join("skills/plastic/SKILL.md"), "").unwrap();
            fs::write(
                package.join("Cargo.toml"),
                "[package]\nname = \"revision-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
            )
            .unwrap();
            fs::write(package.join("build.rs"), include_str!("../build.rs")).unwrap();
            fs::write(
                package.join("src/main.rs"),
                r#"fn main() {
                    let revision: Option<(&str, &str)> =
                        include!(concat!(env!("OUT_DIR"), "/build_revision.rs"));
                    if let Some((revision, source)) = revision {
                        println!("{revision}\n{source}");
                    }
                }"#,
            )
            .unwrap();
        }

        fn git_local(dir: &Path, args: &[&str]) {
            output(
                git(dir, &[])
                    .env("GIT_ALLOW_PROTOCOL", "file")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid"])
                    .args(args),
                &format!("git {}", args.join(" ")),
            )
            .unwrap();
        }

        let temp = crate::TempDir::new().unwrap();
        let repo = temp.0.join("source");
        fixture(&repo);
        let build = |source: &Path, target: &str, fresh: bool, expected: Option<&str>| {
            let target = temp.0.join(target);
            let result = Command::new(env!("CARGO"))
                .args(["build", "--offline", "--verbose", "-j", "1", "--target-dir"])
                .arg(&target)
                .current_dir(source.join("crates/probe"))
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&result.stderr);
            assert!(result.status.success(), "{log}");
            assert_eq!(log.contains("Fresh revision-probe"), fresh, "{log}");
            let actual = output(&mut Command::new(target.join("debug/revision-probe")), "probe")
                .unwrap();
            let expected = expected.map_or_else(String::new, |head| {
                format!("{head}\n{}", source.canonicalize().unwrap().display())
            });
            assert_eq!(actual, expected);
        };

        git_local(&repo, &["init", "-b", "main"]);
        git_local(&repo, &["add", "."]);
        git_local(&repo, &["commit", "-m", "initial"]);
        let first = revision(&repo, "HEAD").unwrap();
        fs::write(repo.join("skills/plastic/SKILL.md"), "uncommitted change").unwrap();
        build(&repo, "target-source", false, Some(&first));
        build(&repo, "target-source", true, Some(&first));

        git_local(&repo, &["commit", "--allow-empty", "-m", "advance loose ref"]);
        let second = revision(&repo, "HEAD").unwrap();
        build(&repo, "target-source", false, Some(&second));
        git_local(&repo, &["pack-refs", "--all"]);
        build(&repo, "target-source", false, Some(&second));
        build(&repo, "target-source", true, Some(&second));
        git_local(&repo, &["commit", "--allow-empty", "-m", "unpack current ref"]);
        let third = revision(&repo, "HEAD").unwrap();
        build(&repo, "target-source", false, Some(&third));
        build(&repo, "target-source", true, Some(&third));

        let linked = temp.0.join("linked worktree");
        git_local(
            &repo,
            &["worktree", "add", "-b", "linked", linked.to_str().unwrap()],
        );
        build(&linked, "target-linked", false, Some(&third));
        git_local(&linked, &["commit", "--allow-empty", "-m", "advance linked ref"]);
        let linked_head = revision(&linked, "HEAD").unwrap();
        build(&linked, "target-linked", false, Some(&linked_head));
        git_local(&linked, &["checkout", "--detach", &third]);
        build(&linked, "target-linked", false, Some(&third));
        git_local(&linked, &["checkout", "--detach", &first]);
        build(&linked, "target-linked", false, Some(&first));
        build(&linked, "target-linked", true, Some(&first));

        let shallow = temp.0.join("shallow");
        git_local(
            &temp.0,
            &[
                "clone",
                "--depth=1",
                &format!("file://{}", repo.display()),
                shallow.to_str().unwrap(),
            ],
        );
        assert!(shallow.join(".git/shallow").is_file());
        build(&shallow, "target-shallow", false, Some(&third));
        build(&shallow, "target-shallow", true, Some(&third));

        let non_git = repo.join("source-archive");
        fixture(&non_git);
        build(&non_git, "target-archive", false, None);
        build(&non_git, "target-archive", true, None);
    }

    #[test]
    fn installs_every_binary_by_rename_and_refuses_a_missing_one() {
        let root = crate::TempDir::new().unwrap();
        let (from, to) = (root.0.join("release"), root.0.join("bin"));
        let bundle = root.0.join(APP_NAME);
        fs::create_dir_all(&from).unwrap();
        let artifacts = BINS.map(|name| from.join(name));
        let record = || Installed {
            revision: "0".repeat(40),
            source: from.clone(),
            pinned_checkout: None,
            sha256: String::new(),
        };
        let artifact = |name, contents| {
            let path = from.join(name);
            fs::write(&path, contents).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        artifact("plastic", "new cli");
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("plastic"), "old cli").unwrap();
        fs::write(to.join("plastic-preview"), "old editor").unwrap();
        assert!(
            install_bins(&artifacts, &to, &bundle, record())
                .unwrap_err()
                .to_string()
                .contains("plastic-preview")
        );
        assert_eq!(fs::read_to_string(to.join("plastic")).unwrap(), "old cli");
        assert_eq!(
            fs::read_to_string(to.join("plastic-preview")).unwrap(),
            "old editor"
        );
        artifact("plastic-preview", "new editor");
        let installed = install_bins(&artifacts, &to, &bundle, record()).unwrap();
        assert_eq!(
            installed,
            vec![to.join("plastic"), to.join("plastic-preview")]
        );
        assert_eq!(fs::read_to_string(to.join("plastic")).unwrap(), "new cli");
        assert_eq!(
            fs::read_to_string(to.join("plastic-preview")).unwrap(),
            "new editor"
        );
        assert_eq!(read_installed(&to).unwrap().revision, "0".repeat(40));
        assert_eq!(fs::read_dir(to).unwrap().count(), 3);
    }

    #[test]
    fn staging_does_not_overwrite_a_case_alias() {
        let root = crate::TempDir::new().unwrap();
        let (from, to) = (root.0.join("release"), root.0.join("bin"));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        let alias = to.join("Plastic");
        fs::write(&alias, "old cli").unwrap();
        let casefolds = to.join("plastic").exists();
        let artifacts = BINS.map(|name| {
            let path = from.join(name);
            fs::write(&path, format!("new {name}")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        });
        let result = install_bins(
            &artifacts,
            &to,
            &root.0.join(APP_NAME),
            Installed {
                revision: "0".repeat(40),
                source: from,
                pinned_checkout: None,
                sha256: String::new(),
            },
        );
        assert_eq!(fs::read_to_string(alias).unwrap(), "old cli");
        if casefolds {
            assert!(result.unwrap_err().to_string().contains("preserve"));
            assert!(!to.join("plastic-preview").exists());
        } else {
            result.unwrap();
            assert_eq!(
                fs::read_to_string(to.join("plastic")).unwrap(),
                "new plastic"
            );
        }
    }

    #[test]
    fn pinned_build_disables_incremental_and_isolates_build_dir() {
        use std::collections::BTreeMap;
        use std::ffi::OsStr;

        let temp = crate::TempDir::new().unwrap();
        let repo = temp.0.join("repo");
        let pinned_target = temp.0.join("pinned-target");
        let caller_build = temp.0.join("caller-build");
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(
            repo.join("Cargo.toml"),
            "[package]\nname = \"inc-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n[profile.release]\nincremental = true\n",
        )
        .unwrap();
        fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();

        let source_cmd = cargo_build_command(&repo, None).unwrap();
        let source_envs: BTreeMap<_, _> = source_cmd.get_envs().collect();
        for key in [
            "CARGO_TARGET_DIR",
            "CARGO_BUILD_BUILD_DIR",
            "CARGO_INCREMENTAL",
        ] {
            assert!(
                !source_envs.contains_key(OsStr::new(key)),
                "source checkout build should not override {key}"
            );
        }

        let pinned_cmd = cargo_build_command(&repo, Some(&pinned_target)).unwrap();
        let pinned_envs: BTreeMap<_, _> = pinned_cmd.get_envs().collect();
        assert_eq!(
            pinned_envs.get(OsStr::new("CARGO_TARGET_DIR")),
            Some(&Some(pinned_target.as_os_str()))
        );
        assert_eq!(
            pinned_envs.get(OsStr::new("CARGO_BUILD_BUILD_DIR")),
            Some(&Some(pinned_target.as_os_str()))
        );
        assert_eq!(
            pinned_envs.get(OsStr::new("CARGO_INCREMENTAL")),
            Some(&Some(OsStr::new("0")))
        );

        let mut probe = Command::new(env!("CARGO"));
        probe
            .args(["build", "--release", "--offline", "-j", "1", "-vv"])
            .current_dir(&repo)
            .env("CARGO_INCREMENTAL", "1")
            .env("CARGO_PROFILE_RELEASE_INCREMENTAL", "true")
            .env("CARGO_BUILD_BUILD_DIR", &caller_build);
        for (key, value) in pinned_cmd.get_envs() {
            if key != OsStr::new("PATH")
                && let Some(value) = value
            {
                probe.env(key, value);
            }
        }
        let result = probe.output().unwrap();
        let log = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{log}");
        assert!(
            !log.contains("-C incremental="),
            "pinned release build should disable incremental compilation:\n{log}"
        );
        assert!(
            !caller_build.exists(),
            "pinned release build leaked intermediates into caller CARGO_BUILD_BUILD_DIR"
        );
        assert!(pinned_target.join("release/inc-probe").is_file());
    }
}

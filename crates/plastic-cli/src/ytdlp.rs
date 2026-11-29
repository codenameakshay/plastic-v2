//! plastic's own yt-dlp: the official standalone macOS build, kept in
//! `~/Library/Application Support/plastic/bin` and checked against the release's SHA2-256SUMS.
//! It is fetched on first use and refreshed after stale-extractor failures or by `plastic download --update`.

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
const ASSET: &str = "yt-dlp_macos";
const RETRY: &str = "Retry with `plastic download --update`.";

pub fn managed_path() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    home.is_absolute()
        .then(|| home.join("Library/Application Support/plastic/bin/yt-dlp"))
}

/// Report an executable path without running it or fetching anything.
pub fn detected() -> Option<PathBuf> {
    find(|_| true)
}

fn find(usable: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let path = std::env::var_os("PATH");
    let on_path = path
        .iter()
        .flat_map(std::env::split_paths)
        .map(|dir| dir.join("yt-dlp"));
    managed_path()
        .into_iter()
        .chain(on_path)
        .filter_map(|path| std::path::absolute(path).ok())
        .find(|path| crate::agent_cli::is_executable(path) && usable(path))
}

/// The yt-dlp to run, fetching plastic's own copy when none is installed.
pub fn resolve() -> Result<PathBuf> {
    match find(|path| version(path).is_ok()) {
        Some(path) => Ok(path),
        None => update().map(|(path, _)| path),
    }
}

/// Fetch the latest release into plastic's bin directory; returns its path and version.
pub fn update() -> Result<(PathBuf, String)> {
    let dest = managed_path().context("Set HOME to an absolute home directory to install yt-dlp, or add a working yt-dlp to PATH for downloads.")?;
    install_release(&latest_tag()?, &dest)
}

pub fn refresh_stale(program: &Path, stderr: &[u8]) -> Result<bool> {
    if managed_path().as_deref() != Some(program) || !stale_extractor(stderr) {
        return Ok(false);
    }
    let current = version(program)?;
    let tag = latest_tag()?;
    let parts = |version: &str| {
        let parts: Vec<u32> = version.split('.').map(str::parse).collect::<std::result::Result<_, _>>().ok()?;
        (parts.len() >= 3).then_some(parts)
    };
    if !matches!((parts(&tag), parts(&current)), (Some(latest), Some(current)) if latest > current) {
        return Ok(false);
    }
    install_release(&tag, program)?;
    Ok(true)
}

fn stale_extractor(stderr: &[u8]) -> bool {
    let stderr = String::from_utf8_lossy(stderr);
    let error = stderr.lines().rev().find_map(|line| line.trim().strip_prefix("ERROR:")).unwrap_or(&stderr).to_ascii_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|term| error.contains(term));
    !has(&["cookies", "login", "log in", "sign in", "signin", "private", "members-only", "age restrict", "age-restrict", "rate limit", "rate-limit"])
        && !has(&["http error", "timed out", "timeout", "connection refused", "connection reset", "network is unreachable",
            "name or service not known", "name resolution", "failed to resolve", "unable to download webpage",
            "certificate verify failed", "proxy error", "remote end closed"])
        && has(&["unable to extract", "failed to extract", "unsupported url", "signature extraction", "nsig", "player response", "requested format is not available"])
}

fn latest_tag() -> Result<String> {
    // Resolve `latest` once; a release can land between the two asset requests.
    let location = fetch(
        &format!("{RELEASES}/latest"),
        &[
            "--head",
            "--output",
            "/dev/null",
            "--write-out",
            "%{url_effective}",
        ],
    )?;
    std::str::from_utf8(&location)
        .ok()
        .and_then(|url| url.strip_prefix(&format!("{RELEASES}/tag/")))
        .filter(|tag| {
            !matches!(*tag, "" | "." | "..")
                && tag
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        .map(str::to_owned)
        .with_context(|| format!("GitHub did not return a yt-dlp release tag. {RETRY}"))
}

fn install_release(tag: &str, dest: &Path) -> Result<(PathBuf, String)> {
    install(&format!("{RELEASES}/download/{tag}"), dest, |url| {
        fetch(url, &[])
    })
}

fn curl() -> Command {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "-fsSL",
        "--globoff",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--retry",
        "2",
        "--max-time",
        "60",
        "--retry-max-time",
        "60",
    ])
    .stdin(Stdio::null());
    cmd
}

fn fetch(url: &str, options: &[&str]) -> Result<Vec<u8>> {
    let out = curl().args(options).args(["--", url]).output()
        .context("Could not run curl. Install curl or add it to PATH, then retry `plastic download --update`.")?;
    ensure!(
        out.status.success(),
        "Could not fetch {url}: {}. Check your connection to GitHub. {RETRY}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(out.stdout)
}

fn version(path: &Path) -> Result<String> {
    let out = Command::new(path)
        .args(["--ignore-config", "--version"])
        .stdin(Stdio::null())
        .output()?;
    ensure!(
        out.status.success(),
        "yt-dlp --version exited with {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    );
    let version = std::str::from_utf8(&out.stdout)?.trim();
    ensure!(!version.is_empty(), "yt-dlp --version returned no version");
    Ok(version.to_owned())
}

fn install(
    base: &str,
    dest: &Path,
    fetch: impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<(PathBuf, String)> {
    let sums = String::from_utf8(fetch(&format!("{base}/SHA2-256SUMS"))?)
        .with_context(|| format!("Could not read the yt-dlp release checksums. {RETRY}"))?;
    let want = sums
        .lines()
        .find_map(|line| line.strip_suffix(&format!("  {ASSET}")))
        .with_context(|| {
            format!("The yt-dlp release lists no checksum for the macOS build. {RETRY}")
        })?
        .trim()
        .to_ascii_lowercase();
    let bytes = fetch(&format!("{base}/{ASSET}"))?;
    let got = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    ensure!(
        got == want,
        "yt-dlp checksum mismatch: expected {want}, got {got}. Nothing was installed. {RETRY}"
    );
    let dir = dest
        .parent()
        .context("Set HOME to an absolute home directory and retry `plastic download --update`.")?;
    let install_error = || {
        format!(
            "Could not install yt-dlp in {}. Check directory permissions and free disk space. {RETRY}",
            dir.display()
        )
    };
    fs::create_dir_all(dir).with_context(install_error)?;
    let staging = crate::TempDir::new_in(dir).with_context(install_error)?;
    let tmp = staging.0.join("yt-dlp");
    fs::write(&tmp, &bytes).with_context(install_error)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).with_context(install_error)?;
    let version = version(&tmp).context("The downloaded yt-dlp did not run. Check macOS compatibility and security restrictions, or add a working yt-dlp to PATH for downloads.")?;
    fs::rename(&tmp, dest).with_context(install_error)?;
    Ok((dest.to_owned(), version))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_fixture(url: &str) -> Result<Vec<u8>> {
        let out = curl().args(["--proto", "=file", "--", url]).output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(out.stdout)
    }

    fn release(dir: &Path, script: &str, sum: Option<&str>) -> String {
        fs::write(dir.join(ASSET), script).unwrap();
        let real = Sha256::digest(script.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        fs::write(
            dir.join("SHA2-256SUMS"),
            format!(
                "{}  yt-dlp\n{}  {ASSET}\n",
                "0".repeat(64),
                sum.unwrap_or(&real)
            ),
        )
        .unwrap();
        format!("file://{}", dir.display())
    }

    #[test]
    fn installs_a_verified_build_and_refuses_a_mismatched_one() {
        let root = crate::TempDir::new().unwrap();
        let (rel, bin) = (root.0.join("release"), root.0.join("bin/yt-dlp"));
        fs::create_dir_all(&rel).unwrap();

        let bad = release(&rel, "#!/bin/sh\necho 1.0\n", Some(&"a".repeat(64)));
        let err = install(&bad, &bin, file_fixture).unwrap_err().to_string();
        assert!(err.contains("checksum mismatch"), "{err}");
        assert!(
            !bin.exists()
                && !bin
                    .parent()
                    .unwrap()
                    .read_dir()
                    .is_ok_and(|mut d| d.next().is_some())
        );

        let good = release(&rel, "#!/bin/sh\necho 2026.01.02\n", None);
        let (path, version) = install(&good, &bin, file_fixture).unwrap();
        assert_eq!(
            (path.as_path(), version.as_str()),
            (bin.as_path(), "2026.01.02")
        );
        assert!(crate::agent_cli::is_executable(&bin));

        let broken = release(&rel, "#!/bin/sh\nexit 3\n", None);
        let error = install(&broken, &bin, file_fixture)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("macOS compatibility") && error.contains("PATH"),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(&bin).unwrap(),
            "#!/bin/sh\necho 2026.01.02\n",
            "a failed update keeps the working copy"
        );
        assert_eq!(fs::read_dir(bin.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn curl_disallows_local_files_by_default_and_ignores_user_config() {
        let root = crate::TempDir::new().unwrap();
        let asset = root.0.join("asset");
        fs::write(&asset, "fixture bytes").unwrap();
        fs::write(root.0.join(".curlrc"), "write-out = extra-output\n").unwrap();
        let url = format!("file://{}", asset.display());
        let run = |protocol: &[&str]| {
            curl()
                .env("HOME", &root.0)
                .env("CURL_HOME", &root.0)
                .args(protocol)
                .args(["--", &url])
                .output()
                .unwrap()
        };
        let blocked = run(&[]);
        assert_eq!(blocked.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&blocked.stderr).contains("disabled"));
        let fixture = run(&["--proto", "=file"]);
        assert!(fixture.status.success());
        assert_eq!(fixture.stdout, b"fixture bytes");
    }
}

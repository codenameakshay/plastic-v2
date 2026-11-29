use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

/// Playwright detaches Chromium from Node's process group. Give it a
/// private profile root so a killed sidecar cannot orphan it.
pub struct BrowserScratch(PathBuf);

impl BrowserScratch {
    pub fn for_command(command: &mut Command) -> Result<Self> {
        let parent = command.get_envs()
            .find_map(|(key, value)| (key == "TMPDIR").then_some(value).flatten())
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .canonicalize()?;
        let scratch = Self::new(&parent)?;
        command.env("TMPDIR", &scratch.0);
        Ok(scratch)
    }

    fn new(parent: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = parent.join(format!(
                "plastic-chrome-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error).context("create Chrome scratch"),
            }
        }
    }

    fn targets(&self) -> Result<BTreeSet<i32>> {
        let output = Command::new("/bin/ps")
            .args(["-ww", "-axo", "pid=,pgid=,stat=,command="])
            .output()?;
        ensure!(output.status.success(), "list Chrome processes: {}", output.status);
        let prefix = format!(" --user-data-dir={}/", self.0.display());
        Ok(String::from_utf8_lossy(&output.stdout).lines().filter_map(|line| {
            let (process, profile) = line.split_once(&prefix)?;
            // A test may put its own temp directory between this guard and
            // Playwright's profile. The command must match the private root.
            let (parent, _) = profile.split_once("playwright_chromiumdev_profile-")?;
            if !parent.is_empty() && !parent.ends_with('/') {
                return None;
            }
            let mut fields = process.split_whitespace();
            let pid: i32 = fields.next()?.parse().ok()?;
            let group: i32 = fields.next()?.parse().ok()?;
            let state = fields.next()?;
            (pid > 1 && !state.starts_with('Z')).then_some(if pid == group { -group } else { pid })
        }).collect())
    }
}

impl Drop for BrowserScratch {
    fn drop(&mut self) {
        match self.targets() {
            Ok(targets) => {
                for target in targets {
                    let _ = Command::new("/bin/kill")
                        .args(["-KILL", "--", &target.to_string()])
                        .stderr(Stdio::null())
                        .status();
                }
            }
            Err(error) => eprintln!("Could not reap isolated Chrome: {error:#}"),
        }
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("Could not delete Chrome scratch {}: {error}", self.0.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::Child;
    use std::time::{Duration, Instant};

    struct FixtureBrowser(Child);

    impl Drop for FixtureBrowser {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    impl FixtureBrowser {
        fn start(guard: &BrowserScratch) -> Result<Self> {
            let profile = guard.0.join("playwright_chromiumdev_profile-test");
            let child = Command::new("node")
                .args(["-e", "setInterval(() => {}, 1000)", "--"])
                .arg(format!("--user-data-dir={}", profile.display()))
                .process_group(0)
                .spawn()?;
            Ok(Self(child))
        }

        fn assert_stopped(&mut self) -> Result<()> {
            let deadline = Instant::now() + Duration::from_secs(3);
            while self.0.try_wait()?.is_none() {
                assert!(Instant::now() < deadline, "browser {} survived", self.0.id());
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(())
        }
    }

    #[test]
    fn custom_browser_is_reaped_on_unwind() -> Result<()> {
        let mut command = Command::new("node");
        command.env("PLASTIC_CHROME", "custom-chromium");
        let guard = BrowserScratch::for_command(&mut command)?;
        let mut browser = FixtureBrowser::start(&guard)?;
        let path = guard.0.clone();
        assert!(std::panic::catch_unwind(move || {
            let _guard = guard;
            panic!("unwind through browser owner");
        }).is_err());
        browser.assert_stopped()?;
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn cancellation_reaps_browser_before_renderer_is_dropped() -> Result<()> {
        use super::super::{Cancel, CodeRenderer};

        let guard = BrowserScratch::new(&std::env::temp_dir().canonicalize()?)?;
        let mut browser = FixtureBrowser::start(&guard)?;
        let child = Command::new("node")
            .args(["-e", r#"console.log('{"ok":true,"ready":true}'); setInterval(() => {}, 1000);"#])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let cancel = Cancel::new();
        let renderer = CodeRenderer::attach_owned(child, &cancel, None, Some(guard))?;
        cancel.cancel();
        browser.assert_stopped()?;
        drop(renderer);
        Ok(())
    }

    #[test]
    #[ignore = "requires installed Google Chrome and npm ci in tools/code-render"]
    fn reaps_installed_chrome_after_abrupt_sidecar_exit() -> Result<()> {
        let chrome = Path::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/code-render");
        let mut command = Command::new("node");
        let guard = BrowserScratch::for_command(&mut command)?;
        let status = command.current_dir(root)
            .env("PLASTIC_CHROME", chrome)
            .args(["--input-type=module", "-e", r#"
                import { chromium } from "playwright-core";
                const browser = await chromium.launch({ executablePath: process.env.PLASTIC_CHROME });
                const page = await browser.newPage();
                await page.setContent("<title>Plastic disposable Chrome</title>");
                process.kill(process.pid, "SIGKILL");
            "#])
            .status()?;
        let targets = guard.targets()?;
        let path = guard.0.clone();
        drop(guard);
        assert_eq!(status.signal(), Some(9));
        assert!(targets.iter().any(|pid| *pid < 0), "no detached Chrome: {targets:?}");
        assert!(!path.exists());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let remaining = targets.iter().any(|target| {
                Command::new("/bin/kill")
                    .args(["-0", "--", &target.to_string()])
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|status| status.success())
            });
            if !remaining {
                break;
            }
            assert!(Instant::now() < deadline, "Chrome survived: {targets:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}

use anyhow::{Context, Result, anyhow, ensure};
use std::path::Path;
use std::process::Command;

/// Encode H.264 to a private staging file owned by the caller. Build a fresh
/// command (and reopen or rewind any file-backed input) for each attempt.
pub fn h264_file(staged: &Path, mut command: impl FnMut() -> Result<Command>) -> Result<()> {
    encode_file(
        staged,
        |_| command(),
        &[
            "-c:v",
            "h264_videotoolbox",
            "-profile:v",
            "high",
            "-q:v",
            "50",
        ],
        &["-c:v", "libx264"],
        |path| {
            ensure!(path.metadata()?.len() > 0, "conversion produced no media");
            Ok(())
        },
    )
}

pub(crate) fn prores_proxy_file(
    staged: &Path,
    command: impl FnMut(bool) -> Result<Command>,
    verify: impl FnMut(&Path) -> Result<()>,
) -> Result<()> {
    encode_file(
        staged,
        command,
        &[
            "-c:v",
            "prores_videotoolbox",
            "-profile:v",
            "0",
            "-pix_fmt",
            "p210le",
        ],
        &[
            "-c:v",
            "prores_ks",
            "-profile:v",
            "0",
            "-pix_fmt",
            "yuv422p10le",
            "-threads",
            "2",
        ],
        verify,
    )
}

fn encode_file(
    staged: &Path,
    mut command: impl FnMut(bool) -> Result<Command>,
    hardware: &[&str],
    software: &[&str],
    mut verify: impl FnMut(&Path) -> Result<()>,
) -> Result<()> {
    // Overwrite only the caller's private staging file. The caller owns
    // publication and cleanup, including when both attempts fail.
    let mut attempt = |encoder: &[&str], hardware: bool| -> Result<()> {
        let mut cmd = command(hardware)?;
        if hardware {
            cmd.arg("-xerror");
        }
        let out = cmd
            .args(encoder)
            .arg("-y")
            .arg(staged)
            .output()
            .context("start ffmpeg")?;
        ensure!(
            out.status.success(),
            "{}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
        verify(staged)
    };
    let hardware_error = if cfg!(target_os = "macos") {
        match attempt(hardware, true) {
            Ok(()) => return Ok(()),
            Err(error) => Some(error),
        }
    } else {
        None
    };
    match (attempt(software, false), hardware_error) {
        (Err(software), Some(hardware)) => Err(anyhow!(
            "software video encode failed: {software:#}; VideoToolbox failed: {hardware:#}"
        )),
        (result, _) => result,
    }
}

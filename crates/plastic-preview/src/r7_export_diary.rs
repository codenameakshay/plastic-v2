use super::*;
use plastic_core::model::{Content, Media, MediaKind};
use plastic_core::time::Time;
use plastic_media::encode::Codec;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::{fs, process::Command};

fn record_sidecar_pids(child: &mut Command, dir: &Path) -> Result<()> {
    let node = Command::new("/usr/bin/which").arg("node").output()?;
    anyhow::ensure!(node.status.success(), "cannot find Node");
    let bin = dir.join("bin");
    fs::create_dir(&bin)?;
    let shim = bin.join("node");
    fs::write(
        &shim,
        r#"#!/bin/bash
set -euo pipefail
case "${1-}" in
    */tools/code-render/render.mjs)
        printf '%s\n' "$$" >> "$PLASTIC_R7_SIDECAR_PIDS"
        ;;
esac
exec "$PLASTIC_R7_REAL_NODE" "$@"
"#,
    )?;
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o700))?;
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))?;
    child
        .env("PATH", path)
        .env(
            "PLASTIC_R7_REAL_NODE",
            std::str::from_utf8(&node.stdout)?.trim(),
        )
        .env("PLASTIC_R7_SIDECAR_PIDS", dir.join("sidecar-pids"));
    Ok(())
}

fn assert_sandbox_reaped(dir: &Path) -> Result<()> {
    let pids = fs::read_to_string(dir.join("sidecar-pids"))?;
    let mut pids = pids.lines();
    let node = pids.next().context("no render sidecar was started")?;
    assert!(node.parse::<u32>()? > 1);
    assert_eq!(pids.next(), None, "warm cache started another sidecar");
    let root = dir.join("tmp").canonicalize()?;
    let profile = format!(" --user-data-dir={}/plastic-chrome-", root.display());
    let processes = Command::new("/bin/ps")
        .args(["-ww", "-axo", "pid=,command="])
        .output()?;
    anyhow::ensure!(processes.status.success(), "cannot list sandbox processes");
    let processes = String::from_utf8_lossy(&processes.stdout);
    assert!(
        !processes.lines().any(|line| {
            let line = line.trim_start();
            line.split_whitespace().next() == Some(node) || line.contains(&profile)
        }),
        "the render sidecar or its private Chromium process survived export"
    );
    Ok(())
}

#[test]
fn r7_editor_diary_records_real_screenshot_retries_headlessly() -> Result<()> {
    // The sidecar reads its fault injection settings at startup. Scope them to
    // this test process rather than changing the environment of other tests.
    const CHILD: &str = "PLASTIC_R7_DIARY_CHILD";
    let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) else {
        let scratch = crate::PreviewCache::new(true)?;
        let dir = &scratch.path;
        for name in ["home", "library", "tmp"] {
            fs::create_dir(dir.join(name))?;
        }
        let name = format!(
            "{}::r7_editor_diary_records_real_screenshot_retries_headlessly",
            module_path!().split_once("::").unwrap().1
        );
        let mut child = Command::new(std::env::current_exe()?);
        child
            .args(["--exact", &name, "--nocapture"])
            .env(CHILD, dir)
            .env("HOME", dir.join("home"))
            .env("PLASTIC_LIBRARY", dir.join("library"))
            .env("TMPDIR", dir.join("tmp"))
            .env("PLASTIC_CODE_CACHE", dir.join("code-cache"))
            .env("NODE_ENV", "test")
            .env("PLASTIC_TEST_CAPTURE_TIMEOUTS", "2");
        record_sidecar_pids(&mut child, dir)?;
        if std::env::var_os("PLASTIC_CHROME").is_none() {
            let managed = std::env::var_os("HOME").map(PathBuf::from).map(|home| {
                home.join("Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell")
            });
            let chrome =
                PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
            if let Some(path) = managed.into_iter().chain([chrome]).find(|p| p.is_file()) {
                child.env("PLASTIC_CHROME", path);
            }
        }
        let output = child.output()?;
        anyhow::ensure!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return Ok(());
    };

    let mut project = crate::tests::project();
    (
        project.canvas.width,
        project.canvas.height,
        project.canvas.fps,
    ) = (64, 64, 30);
    // Reads `time`, so it stays on the per-frame capture path (a graphic that reads only its
    // size is captured once since the static-graphics reuse).
    let source = r#"export default function Graphic({ time, width, height }) {
        return <div style={{width, height, backgroundColor: 'red', opacity: time >= 0 ? 1 : 0}} />;
    }"#;
    project.media.insert(
        "title".into(),
        Media {
            name: "Title".into(),
            path: PathBuf::new(),
            kind: MediaKind::Code {
                source: source.into(),
                width: 64,
                height: 64,
                assets: Default::default(),
            },
        },
    );
    let item = &mut project.tracks[0].items[0];
    item.end = Time::from_millis(100);
    item.content = Content::Code {
        media: "title".into(),
        src_in: Time::ZERO,
        look: Default::default(),
    };

    for (name, expected_renders) in [("cold", 3), ("warm", 0)] {
        let out = dir.join(format!("{name}.mp4"));
        let cancel = Cancel::new();
        let diary = Diary::new();
        let mut stats = None;
        let result = run(&out, false, &cancel, |staged| {
            let opts = ExportOptions {
                out: staged.to_owned(),
                frames: Some(0..3),
                bitrate_mbps: 4,
                repo_root: crate::repo_root(),
                code_workers: 1,
                cancel: cancel.clone(),
                codec: Codec::H264,
                size: None,
                fps: None,
            };
            stats = Some(encode(
                &project,
                &dir,
                &opts,
                &Mutex::new(Progress::new(Instant::now())),
                &diary,
            )?);
            Ok(())
        });
        let rendered = stats.as_ref().map(|s| s.code_frames_rendered);
        let diagnostics = Diagnostics::write(&dir, &out, &result, stats, Codec::H264, diary);
        let log = fs::read_to_string(diagnostics.log.context("missing editor export diary")?)?;
        result.with_context(|| log.clone())?;
        assert_sandbox_reaped(&dir)?;
        assert!(out.metadata()?.len() > 0);
        assert_eq!(rendered, Some(expected_renders));
        assert!(
            log.contains("Encoder: H264") && log.ends_with("Export complete\n"),
            "{log}"
        );
        let elapsed = |line: &str| -> u64 {
            line.rsplit_once(" [at ")
                .unwrap()
                .1
                .strip_suffix(" ms]")
                .unwrap()
                .parse()
                .unwrap()
        };
        let phases: Vec<_> = log
            .lines()
            .filter(|line| line.starts_with("Stage: "))
            .collect();
        for (line, label) in
            phases
                .iter()
                .zip(["Preparing graphics", "Mixing audio", "Encoding video"])
        {
            assert!(line.starts_with(&format!("Stage: {label} [at ")), "{log}");
        }
        assert_eq!(phases.len(), 3, "{log}");
        assert!(
            phases
                .windows(2)
                .all(|pair| elapsed(pair[0]) <= elapsed(pair[1])),
            "{log}"
        );
        let events: Vec<Value> = log
            .lines()
            .filter_map(|line| line.strip_prefix("Sandbox: "))
            .map(|line| serde_json::from_str(line.rsplit_once(" [at ").unwrap().0))
            .collect::<serde_json::Result<_>>()?;
        if name == "cold" {
            assert_eq!(events.len(), 2, "{log}");
            assert_eq!(events[0]["event"], "export.code_sandbox.boot", "{log}");
            assert_eq!(events[0]["outcome"], "succeeded", "{log}");
            assert_eq!(
                events[1],
                json!({
                    "event": "export.code_sandbox.screenshot_retry", "media": "title",
                    "source_seconds": 0.0, "retries": 2,
                }),
                "{log}"
            );
        } else {
            assert!(events.is_empty(), "{log}");
        }
    }
    Ok(())
}

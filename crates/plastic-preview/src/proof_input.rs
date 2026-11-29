//! Optional, inherited socket for GUI proof. Events never leave this process.
use anyhow::{Context as _, Result, bail, ensure};
use gpui::{AsyncWindowContext, Keystroke, Modifiers, px, size};
use serde_json::Value;
use std::io::{ErrorKind, Read as _, Write as _};
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::ops::RangeInclusive;

pub fn watch_parent_lease(no_activate: bool, proof_window: bool) -> Result<()> {
    if !no_activate
        || !proof_window
        || std::env::var_os("PLASTIC_PROOF_STDIN_LEASE").as_deref() != Some(std::ffi::OsStr::new("1"))
    {
        return Ok(());
    }
    let group = std::process::id() as i32;
    unsafe extern "C" {
        fn getpgrp() -> i32;
        fn killpg(group: i32, signal: i32) -> i32;
    }
    // SAFETY: getpgrp takes no arguments.
    ensure!(
        unsafe { getpgrp() } == group,
        "proof editor needs its own process group"
    );
    std::thread::Builder::new()
        .name("plastic-proof-lease".into())
        .spawn(move || {
            // Like the MCP worker lease, EOF means the parent can no longer clean up.
            let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
            // SAFETY: The group was verified to be this editor's own group.
            unsafe { killpg(group, 9) };
            std::process::exit(1);
        })
        .context("watch the GUI proof runner's lifetime")?;
    Ok(())
}

pub struct Input {
    socket: UnixStream,
    pending: Vec<u8>,
}

impl Input {
    pub fn inherited(no_activate: bool) -> Result<Option<Self>> {
        let Some(fd) = std::env::var_os("PLASTIC_PROOF_INPUT_FD") else {
            return Ok(None);
        };
        ensure!(no_activate, "proof input requires --no-activate");
        let fd: RawFd = fd.to_str().context("invalid proof descriptor")?.parse()?;
        ensure!(fd >= 3, "proof input needs an inherited socket");
        unsafe extern "C" {
            fn dup(fd: RawFd) -> RawFd;
        }
        // dup checks that the descriptor is open before Rust assumes ownership.
        let duplicate = unsafe { dup(fd) };
        ensure!(
            duplicate >= 0,
            "cannot duplicate proof socket: {}",
            std::io::Error::last_os_error()
        );
        let socket = unsafe { UnixStream::from_raw_fd(duplicate) };
        // Clone through Rust to set CLOEXEC before starting any render workers.
        let socket = socket.try_clone()?;
        drop(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) });
        Self::require_private_socket(&socket)?;
        socket.set_nonblocking(true)?;
        Ok(Some(Self {
            socket,
            pending: Vec::new(),
        }))
    }

    fn require_private_socket(socket: &UnixStream) -> Result<()> {
        let peer = socket.peer_addr().context("proof input needs a connected Unix socket")?;
        ensure!(peer.is_unnamed() && socket.local_addr()?.is_unnamed(),
            "proof input needs a private socket pair");
        Ok(())
    }

    pub fn poll(&mut self, cx: &mut AsyncWindowContext) -> Result<()> {
        let mut chunk = [0; 4096];
        match self.socket.read(&mut chunk) {
            Ok(0) => bail!("proof socket closed"),
            Ok(n) => self.pending.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(e.into()),
        }
        ensure!(self.pending.len() <= 4096, "proof input frame too large");
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            let request = serde_json::from_slice(&self.pending[..end])
                .context("invalid proof input frame")
                .and_then(|value| dispatch(&value, cx));
            self.pending.drain(..=end);
            serde_json::to_writer(&mut self.socket, &request.err().map(|e| e.to_string()))?;
            self.socket.write_all(b"\n")?;
        }
        Ok(())
    }
}

fn number(input: &Value, field: &str, bounds: RangeInclusive<f32>) -> Result<f32> {
    input[field].as_f64().map(|v| v as f32)
        .filter(|v| bounds.contains(v))
        .with_context(|| format!("invalid proof {field}"))
}

fn window_size(input: &Value) -> Result<gpui::Size<gpui::Pixels>> {
    Ok(size(px(number(input, "width", 1.0..=4096.0)?), px(number(input, "height", 1.0..=4096.0)?)))
}

fn dispatch(input: &Value, cx: &mut AsyncWindowContext) -> Result<()> {
    #[cfg(target_os = "macos")]
    ensure!(
        !crate::background_window::is_key(),
        "proof window became key"
    );
    let mods = Modifiers {
        platform: input["cmd"] == true,
        shift: input["shift"] == true,
        alt: input["alt"] == true,
        control: input["ctrl"] == true,
        ..Default::default()
    };
    match input["event"].as_str() {
        Some("status") => {
            #[cfg(target_os = "macos")]
            ensure!(
                crate::background_window::is_click_through_accessory(),
                "proof window is available to desktop input"
            );
        }
        Some("native_menu") => {
            ensure!(crate::app::proof_build()
                && std::env::var("PLASTIC_GUI_INVISIBLE").as_deref() == Ok("1"),
                "menu dispatch requires an invisible proof build");
            let menu = input["menu"].as_str().context("missing menu group")?;
            let title = input["title"].as_str().context("missing menu item")?;
            cx.update(|window, cx| {
                let action = crate::native_menus::registered_editor_action(cx, menu, title)
                    .with_context(|| format!("no editor menu item {menu} > {title}"))?;
                window.dispatch_action(action, cx);
                Ok::<_, anyhow::Error>(())
            })??;
        }
        Some("insights_fixture") => {
            ensure!(crate::app::proof_build()
                && std::env::var("PLASTIC_GUI_INVISIBLE").as_deref() == Ok("1"),
                "Insights fixtures require an invisible proof build");
            let id = input["media"].as_str().context("missing fixture media id")?;
            cx.update_root(|view, _, cx| {
                let editor = view.downcast::<crate::Preview>().ok().context("not an editor window")?;
                editor.update(cx, |this, cx| {
                    this.proof_library_insights(id)?;
                    cx.notify();
                    Ok::<_, anyhow::Error>(())
                })
            })??;
        }
        Some("key") => {
            let key = input["key"].as_str().context("missing proof key")?;
            ensure!(!key.is_empty() && key.len() <= 32 && !key.chars().any(char::is_control),
                "invalid proof key");
            let text = input["text"].as_str();
            ensure!(text.is_none_or(|text| text.len() <= 16 && !text.chars().any(char::is_control)),
                "invalid proof key text");
            let keystroke = Keystroke {
                key: key.into(),
                key_char: text.map(str::to_owned),
                modifiers: mods,
            };
            cx.update(|window, cx| window.dispatch_keystroke(keystroke, cx))?;
            #[cfg(target_os = "macos")]
            crate::background_window::key_up(key, mods)?;
        }
        Some("resize") => {
            let size = window_size(input)?;
            cx.update(|window, _| window.resize(size))?;
        }
        #[cfg(target_os = "macos")]
        Some(event @ ("move" | "drag" | "down" | "up" | "right-down" | "right-up" | "scroll")) => {
            let clicks = input["clicks"].as_u64().unwrap_or(1).clamp(1, 2) as isize;
            let delta = if event == "scroll" {
                number(input, "delta", -4096.0..=4096.0)?
            } else {
                0.
            };
            crate::background_window::pointer(
                event,
                number(input, "x", -16384.0..=16384.0)?.into(),
                number(input, "y", -16384.0..=16384.0)?.into(),
                mods,
                clicks,
                delta as i32,
            )?;
        }
        _ => bail!("unknown proof input"),
    }
    #[cfg(target_os = "macos")]
    ensure!(
        !crate::background_window::is_key(),
        "proof window became key"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::DirBuilderExt;
    use std::path::PathBuf;

    struct SocketFixture(PathBuf);

    impl SocketFixture {
        fn new() -> Self {
            // macOS caps socket paths at 103 bytes. Parity can set a much longer TMPDIR.
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = PathBuf::from(format!("/tmp/plastic-proof-{}-{nonce}", std::process::id()));
            std::fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for SocketFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn proof_resizes_stay_within_the_supported_window_size() {
        assert_eq!(window_size(&json!({"width": 840, "height": 560})).unwrap(), size(px(840.), px(560.)));
        assert_eq!(window_size(&json!({"width": 5000, "height": 900})).unwrap_err().to_string(), "invalid proof width");
    }

    #[test]
    fn proof_only_accepts_an_unnamed_socket_pair() {
        let (a, b) = UnixStream::pair().unwrap();
        Input::require_private_socket(&a).unwrap();
        Input::require_private_socket(&b).unwrap();
        let root = SocketFixture::new();
        let path = root.0.join("s");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let client = UnixStream::connect(&path).unwrap();
        let (server, _) = listener.accept().unwrap();
        let errors = [&client, &server].map(|s| Input::require_private_socket(s).unwrap_err().to_string());
        assert_eq!(errors, ["proof input needs a private socket pair"; 2]);
    }
}

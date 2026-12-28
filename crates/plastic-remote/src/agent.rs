//! Runs the service at login, so the phone reaches this Mac without anyone opening Plastic.
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const LABEL: &str = "dev.plastic.remote";

fn plist() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(format!("Library/LaunchAgents/{LABEL}.plist")))
}

fn domain() -> String {
    format!("gui/{}", unsafe { libc::getuid() })
}

fn launchctl(args: &[&str]) -> Result<bool> {
    Ok(Command::new("/bin/launchctl").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?.success())
}

pub fn is_on() -> bool {
    plist().is_ok_and(|path| path.is_file())
}

/// The program the login item starts, so an update or a second copy can tell which build it is.
pub fn program() -> Option<PathBuf> {
    let text = std::fs::read_to_string(plist().ok()?).ok()?;
    let start = text.find("<array>\n<string>")? + "<array>\n<string>".len();
    Some(unescape(&text[start..start + text[start..].find("</string>")?]).into())
}

pub fn turn_on(editor: &Path) -> Result<()> {
    let editor = editor.canonicalize().context("find the Plastic app")?;
    let editor = editor.to_str().context("the path to Plastic is not UTF-8")?;
    let path = plist()?;
    let body = format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{LABEL}</string>
<key>ProgramArguments</key><array>
<string>{}</string><string>--remote-service</string></array>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><true/>
<key>ThrottleInterval</key><integer>5</integer>
<key>ProcessType</key><string>Interactive</string>
<key>LimitLoadToSessionType</key><string>Aqua</string>
</dict></plist>
"#, escape(editor));
    std::fs::create_dir_all(path.parent().context("LaunchAgents folder")?)?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, body)?;
    std::fs::rename(&temp, &path)?;
    let service = format!("{}/{LABEL}", domain());
    launchctl(&["bootout", &service])?;
    // launchd finishes the old job first and refuses the new one until then.
    for _ in 0..25 {
        if launchctl(&["bootstrap", &domain(), path.to_str().context("LaunchAgents path")?])? { return Ok(()); }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    anyhow::bail!("macOS did not start the remote service")
}

pub fn turn_off() -> Result<()> {
    let path = plist()?;
    launchctl(&["bootout", &format!("{}/{LABEL}", domain())])?;
    match std::fs::remove_file(&path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Checks an address the user adds for reaching this Mac from outside, such as a port forward.
pub fn check_address(text: &str) -> Result<()> {
    let ok = !text.is_empty() && text.len() <= 253
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'));
    ensure!(ok, "Enter a host name or address, optionally with a port, such as home.example.com:47625.");
    Ok(())
}

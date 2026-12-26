//! The network edge of Plastic's iPhone remote: who may connect, and nothing about editing.
//!
//! Every connection is TLS 1.3. The phone pins this Mac's certificate from the pairing code, and the
//! Mac accepts only client certificates it issued and still lists in `devices.json`. A device that is
//! not paired fails the handshake, except while a pairing code is on screen: then it can reach
//! `POST /v1/pair` and nothing else.

pub mod address;
pub mod agent;
pub mod devices;
pub mod identity;
pub mod pairing;
pub mod server;
pub mod settings;
mod store;
mod tls;

use std::path::PathBuf;

/// Where keys, devices and pairing state live. `PLASTIC_REMOTE_DIR` moves it for tests.
pub fn state_dir() -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    if let Some(dir) = std::env::var_os("PLASTIC_REMOTE_DIR") {
        return Ok(dir.into());
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/Application Support/plastic/remote"))
}

/// The default port. Any free port works; the phone learns it from the pairing code.
pub const PORT: u16 = 47_625;

//! The short time during which a new phone may introduce itself.
//!
//! Whoever can write this Mac user's private folder may open the door, so the window, the CLI and the
//! service need no other channel. The file holds a hash: reading it does not reveal the code on screen.
use crate::{address, devices::{Device, Devices}, identity::{self, MacIdentity}, settings::Settings, store};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const OPEN_SECONDS: u64 = 300;
const WRONG_CODES: u32 = 5;

#[derive(Serialize, Deserialize)]
struct Door {
    token_sha256: String,
    expires_at: u64,
    wrong: u32,
}

/// What the QR code carries. `link` opens the phone app directly.
pub struct Invitation {
    pub link: String,
    pub expires_at: u64,
}

#[derive(Deserialize)]
pub struct Introduction {
    token: String,
    /// X9.63 P-256 public key, base64url.
    key: String,
    name: String,
    #[serde(default)]
    model: String,
}

#[derive(Serialize)]
pub struct Welcome {
    pub device: String,
    /// The client certificate, DER in base64url.
    pub certificate: String,
}

fn file(dir: &Path) -> PathBuf {
    dir.join("pairing.json")
}

fn door(dir: &Path) -> Option<Door> {
    let door: Door = serde_json::from_slice(&store::read(&file(dir)).ok()??).ok()?;
    let now = store::now();
    (door.wrong < WRONG_CODES && now < door.expires_at && door.expires_at <= now + OPEN_SECONDS).then_some(door)
}

pub fn is_open(dir: &Path) -> bool {
    door(dir).is_some()
}

/// Opens the door for one phone and returns the code to show. A new code replaces the last one.
pub fn invite(dir: &Path, port: u16) -> Result<Invitation> {
    let identity = MacIdentity::open(dir)?;
    let token = URL_SAFE_NO_PAD.encode(store::random::<32>()?);
    let expires_at = store::now() + OPEN_SECONDS;
    store::locked(dir, || store::write(&file(dir), &serde_json::to_vec(&Door {
        token_sha256: hex::encode(Sha256::digest(token.as_bytes())), expires_at, wrong: 0,
    })?))?;
    let hosts = address::reachable(&Settings::read(dir)?.addresses);
    let link = format!("plastic://pair?v=1&f={}&t={token}&p={port}&n={}&a={}",
        URL_SAFE_NO_PAD.encode(identity.fingerprint()), address::escape(&address::mac_name()),
        hosts.iter().map(|host| address::escape(host)).collect::<Vec<_>>().join(","));
    Ok(Invitation { link, expires_at })
}

impl Invitation {
    /// The code as rows of dark modules, without the quiet border.
    pub fn qr(&self) -> Result<Vec<Vec<bool>>> {
        let code = qrcode::QrCode::with_error_correction_level(&self.link, qrcode::EcLevel::L)?;
        Ok(code.to_colors().chunks(code.width()).map(|row| row.iter().map(|c| *c == qrcode::Color::Dark).collect()).collect())
    }
}

pub fn close(dir: &Path) -> Result<()> {
    store::locked(dir, || match std::fs::remove_file(file(dir)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    })
}

/// Trades a correct code for a certificate. The code works once, and five wrong ones close the door.
pub fn accept(dir: &Path, identity: &MacIdentity, introduction: &Introduction) -> Result<Welcome> {
    let point = URL_SAFE_NO_PAD.decode(&introduction.key).context("read the phone's key")?;
    store::locked(dir, || {
        let mut door = door(dir).context("Pairing is closed. Show a new code on your Mac.")?;
        let given = hex::encode(Sha256::digest(introduction.token.as_bytes()));
        // Both sides are hashes of the secret, so an early exit in this comparison reveals nothing useful.
        if given != door.token_sha256 {
            door.wrong += 1;
            store::write(&file(dir), &serde_json::to_vec(&door)?)?;
            anyhow::bail!("That code is not correct. Show a new code on your Mac.");
        }
        let certificate = identity.issue(&point)?;
        let device = Device::new(&introduction.name, &introduction.model, identity::fingerprint(&certificate));
        ensure!(Devices::new(dir).list()?.len() < 32, "Too many devices are paired. Remove one on your Mac.");
        let id = device.id.clone();
        // Shut the door before the phone gets in: a crash here costs a new code, never a second phone.
        std::fs::remove_file(file(dir))?;
        Devices::new(dir).add_locked(device)?;
        Ok(Welcome { device: id, certificate: URL_SAFE_NO_PAD.encode(certificate) })
    })
}

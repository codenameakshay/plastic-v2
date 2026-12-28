//! The phones that may connect. The file is the only record: removing a row revokes the phone.
use crate::{identity::Fingerprint, store};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub model: String,
    /// SHA-256 of the client certificate this Mac issued, in hex.
    certificate: String,
    pub paired_at: u64,
    #[serde(default)]
    pub last_seen: u64,
}

impl Device {
    pub fn new(name: &str, model: &str, certificate: Fingerprint) -> Self {
        let clean = |text: &str, fallback: &str| {
            let text: String = text.chars().filter(|c| !c.is_control()).take(60).collect();
            if text.trim().is_empty() { fallback.to_owned() } else { text.trim().to_owned() }
        };
        Self {
            id: hex::encode(&certificate[..8]),
            name: clean(name, "iPhone"),
            model: clean(model, ""),
            certificate: hex::encode(certificate),
            paired_at: store::now(),
            last_seen: 0,
        }
    }
}

#[derive(Clone)]
pub struct Devices {
    dir: PathBuf,
}

impl Devices {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.to_owned() }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("devices.json")
    }

    pub fn list(&self) -> Result<Vec<Device>> {
        store::read(&self.file())?.map_or(Ok(vec![]), |bytes| serde_json::from_slice(&bytes).context("read the paired devices"))
    }

    /// An unreadable list lets nobody in.
    pub fn find(&self, certificate: &Fingerprint) -> Option<Device> {
        let wanted = hex::encode(certificate);
        self.list().ok()?.into_iter().find(|device| device.certificate == wanted)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.list().is_ok_and(|devices| devices.iter().any(|device| device.id == id))
    }

    pub(crate) fn add_locked(&self, device: Device) -> Result<()> {
        let mut devices = self.list()?;
        devices.retain(|other| other.id != device.id);
        devices.push(device);
        store::write(&self.file(), &serde_json::to_vec_pretty(&devices)?)
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Vec<Device>, usize)) -> Result<()> {
        store::locked(&self.dir, || {
            let mut devices = self.list()?;
            let at = devices.iter().position(|device| device.id == id).context("That device is not paired.")?;
            change(&mut devices, at);
            store::write(&self.file(), &serde_json::to_vec_pretty(&devices)?)
        })
    }

    pub fn revoke(&self, id: &str) -> Result<()> {
        self.change(id, |devices, at| { devices.remove(at); })
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(!name.is_empty() && name.chars().count() <= 60, "Enter a name of 1 to 60 characters.");
        self.change(id, |devices, at| devices[at].name = name.to_owned())
    }

    pub fn seen(&self, id: &str) -> Result<()> {
        self.change(id, |devices, at| devices[at].last_seen = store::now())
    }
}

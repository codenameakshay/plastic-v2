//! What the user can change about the service.
use crate::{agent, store};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Extra ways to reach this Mac from outside, such as a port forward or a tunnel.
    pub addresses: Vec<String>,
    /// Keeps the Mac awake while it has power, so a phone can connect at any time.
    pub stay_awake: bool,
    /// Lets phones look through this Mac's media folders and drives. Only this Mac can turn it on.
    pub browse: bool,
}

impl Settings {
    pub fn read(dir: &Path) -> Result<Self> {
        Ok(store::read(&dir.join("settings.json"))?.map_or_else(Default::default, |bytes| serde_json::from_slice(&bytes).unwrap_or_default()))
    }

    pub fn change(dir: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        store::locked(dir, || {
            let mut settings = Self::read(dir)?;
            change(&mut settings);
            settings.addresses.iter().try_for_each(|address| agent::check_address(address))?;
            store::write(&dir.join("settings.json"), &serde_json::to_vec_pretty(&settings)?)?;
            Ok(settings)
        })
    }
}
